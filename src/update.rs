//! Noticing that an update replaced this program, and restarting into it.
//!
//! An update only replaces the file. The application runs until the user logs
//! out, so it would stay on the old version unnoticed.

use std::{
    fs, io,
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

/// The file this process was started from, even if it was deleted since.
const RUNNING: &str = "/proc/self/exe";

static RESTART: AtomicBool = AtomicBool::new(false);

/// The path of this program, also after an update replaced its file.
pub fn program() -> io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    let text = path
        .to_str()
        .ok_or_else(|| io::Error::other("the program path is not valid text"))?;
    Ok(text.strip_suffix(" (deleted)").unwrap_or(text).into())
}

/// Whether another file has taken the place of this program. A program that
/// was only removed does not count.
pub fn is_installed() -> bool {
    program().is_ok_and(|program| differs(Path::new(RUNNING), &program))
}

fn differs(running: &Path, installed: &Path) -> bool {
    let identity = |path| fs::metadata(path).map(|m| (m.dev(), m.ino()));
    match (identity(running), identity(installed)) {
        (Ok(running), Ok(installed)) => running != installed,
        _ => false,
    }
}

/// Makes `restart_if_requested` start the new version.
pub fn request_restart() {
    RESTART.store(true, Ordering::Relaxed);
}

/// Replaces this process with the installed program if that was requested.
/// Only returns otherwise, or with an error. Call it after everything has been
/// shut down.
pub fn restart_if_requested() -> io::Result<()> {
    if !RESTART.load(Ordering::Relaxed) {
        return Ok(());
    }
    Err(Command::new(program()?).exec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_replaced_program_counts_as_an_update() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let (running, installed) = (dir.path().join("running"), dir.path().join("installed"));
        fs::write(&installed, "old")?;
        // Stands for the open file, which outlives its name.
        fs::hard_link(&installed, &running)?;
        assert!(!differs(&running, &installed));
        fs::remove_file(&installed)?;
        assert!(!differs(&running, &installed));
        fs::write(&installed, "new")?;
        assert!(differs(&running, &installed));
        Ok(())
    }
}
