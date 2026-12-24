//! Starting over when the database is damaged, without losing the old files.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use tracing::error;

use super::{HistoryError, Repository};

/// Opens the history like `Repository::open`. A damaged one is set aside
/// together with its images and replaced by an empty one. Returns whether that
/// happened. Any other problem is an error and changes nothing.
pub fn open_or_replace(path: &Path) -> Result<(Repository, bool), HistoryError> {
    match Repository::open(path) {
        Err(error) if is_damage(&error) => {
            let kept = set_aside(path)?;
            error!(%error, kept = %kept.display(), "the history was damaged and has been replaced");
            Ok((Repository::open(path)?, true))
        }
        result => Ok((result?, false)),
    }
}

fn is_damage(error: &HistoryError) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    match error {
        HistoryError::Damaged(_) => true,
        HistoryError::Database(error) => matches!(
            error.sqlite_error_code(),
            Some(DatabaseCorrupt | NotADatabase)
        ),
        _ => false,
    }
}

/// Renames the files of the history and returns the new path of the database.
fn set_aside(path: &Path) -> Result<PathBuf, HistoryError> {
    let images = path.with_file_name("images");
    let mut number = 1;
    let (kept, kept_images) = loop {
        let suffix = format!(".damaged-{number}");
        let kept = (with_suffix(path, &suffix), with_suffix(&images, &suffix));
        if !kept.0.try_exists()? && !kept.1.try_exists()? {
            break kept;
        }
        number += 1;
    };
    // The database goes last. If this is interrupted before, it is still found
    // damaged at the next start. SQLite would apply a journal that stays
    // behind to the new database.
    rename_if_present(&images, &kept_images)?;
    rename_if_present(
        &with_suffix(path, "-journal"),
        &with_suffix(&kept, "-journal"),
    )?;
    fs::rename(path, &kept)?;
    Ok(kept)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn rename_if_present(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;
    use crate::{
        clipboard::{Capture, Format, TEXT},
        history::{Filter, images::sample_png},
    };

    type TestResult = Result<(), Box<dyn Error>>;

    fn capture(format: Format) -> Capture {
        Capture {
            formats: vec![format],
            source_app: None,
        }
    }

    /// A history with many entries and a picture. Returns the file content.
    fn filled(path: &Path) -> Result<Vec<u8>, Box<dyn Error>> {
        let mut repository = Repository::open(path)?;
        for i in 0..150 {
            let text = format!("{i} {}", "x".repeat(300));
            repository.add(capture(Format::new(TEXT, text)))?;
        }
        repository.add(capture(Format::new("image/png", sample_png(4, 4))))?;
        drop(repository);
        Ok(fs::read(path)?)
    }

    fn count(repository: &Repository) -> Result<usize, HistoryError> {
        Ok(repository.list("", Filter::All, usize::MAX)?.len())
    }

    #[test]
    fn a_healthy_history_is_kept() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        filled(&path)?;
        let (repository, replaced) = open_or_replace(&path)?;
        assert!(!replaced);
        assert_eq!(count(&repository)?, 151);
        Ok(())
    }

    #[test]
    fn a_damaged_history_is_set_aside_and_replaced() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        for number in 1..=2 {
            let mut data = filled(&path)?;
            if number == 1 {
                data[..100].fill(0x55);
            } else {
                let half = data.len() / 2;
                data[4096..half].fill(0x55);
            }
            fs::write(&path, &data)?;

            let (mut repository, replaced) = open_or_replace(&path)?;
            assert!(replaced);
            assert_eq!(count(&repository)?, 0);
            repository.add(capture(Format::new(TEXT, "recording goes on")))?;
            assert_eq!(count(&repository)?, 1);

            let kept = |name: &str| dir.path().join(name.replace('#', &number.to_string()));
            assert!(fs::read(kept("history.db.damaged-#"))? == data);
            assert_eq!(fs::read_dir(kept("images.damaged-#"))?.count(), 2);
        }
        Ok(())
    }

    /// Most of these pages are not read by opening or listing.
    #[test]
    fn damage_to_any_page_leaves_a_usable_history() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let good = filled(&path)?;
        for page in 0..good.len() / 4096 {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("history.db");
            let mut data = good.clone();
            data[page * 4096..(page + 1) * 4096].fill(0x55);
            fs::write(&path, &data)?;
            let (mut repository, replaced) =
                open_or_replace(&path).map_err(|error| format!("page {page}: {error}"))?;
            let entries =
                count(&repository).map_err(|error| format!("list, page {page}: {error}"))?;
            assert_eq!(entries, if replaced { 0 } else { 151 }, "page {page}");
            repository
                .add(capture(Format::new(TEXT, "new")))
                .map_err(|error| format!("add, page {page}: {error}"))?;
        }
        Ok(())
    }

    #[test]
    fn a_journal_goes_with_its_database() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        fs::write(&path, "damaged")?;
        fs::write(dir.path().join("history.db-journal"), "journal")?;
        let kept = set_aside(&path)?;
        assert_eq!(fs::read(with_suffix(&kept, "-journal"))?, b"journal");
        assert_eq!(fs::read(kept)?, b"damaged");
        assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn other_problems_change_nothing() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        filled(&path)?;
        rusqlite::Connection::open(&path)?.execute_batch("PRAGMA user_version = 99")?;
        let result = open_or_replace(&path);
        assert!(matches!(result, Err(HistoryError::NewerSchema(99))));
        assert!(!dir.path().join("history.db.damaged-1").exists());
        Ok(())
    }
}
