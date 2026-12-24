//! Carries history and settings over from the application's earlier name.
//!
//! The old files are only read, so they remain as a backup.

use std::{
    error::Error,
    fs::{self, DirBuilder},
    io::ErrorKind,
    os::unix::fs::DirBuilderExt,
    path::Path,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{gio, glib};
use rusqlite::{Connection, OpenFlags};
use tracing::{info, warn};

use crate::{
    autostart,
    config::{data_dir, settings_path, write_private},
};

const OLD_ID: &str = "io.github.UbuntuClipboard";
const OLD_PATH: &str = "/io/github/UbuntuClipboard";
const OLD_DIRECTORY: &str = "ubuntu-clipboard";
/// Closing the graphics driver can take the old application a few seconds.
const QUIT_TIMEOUT: Duration = Duration::from_secs(8);
/// The desktop granted these to the old application ID only.
const PERMISSIONS: [&str; 3] = ["shortcut", "shortcut-declined", "auto-paste"];

/// Does nothing unless this is the first start and there is an old history.
pub fn run(app: &adw::Application) -> Result<(), Box<dyn Error>> {
    let old = glib::user_data_dir().join(OLD_DIRECTORY);
    if data_dir().exists() || !old.join("history.db").exists() {
        return Ok(());
    }
    // It would otherwise keep recording to the old place until the logout.
    if let Some(bus) = app.dbus_connection()
        && let Err(error) = quit_old(&bus)
    {
        warn!(%error, "could not stop the application under its old name");
    }
    copy_settings(
        &glib::user_config_dir()
            .join(OLD_DIRECTORY)
            .join("config.toml"),
        &settings_path(),
    )?;
    copy_history(&old, &data_dir())?;
    let entry = glib::user_config_dir()
        .join("autostart")
        .join(format!("{OLD_ID}.desktop"));
    if entry.is_file()
        && let Err(error) = autostart::set_enabled(true).and_then(|()| fs::remove_file(entry))
    {
        warn!(%error, "could not carry over starting at login");
    }
    info!("carried over the history and settings");
    Ok(())
}

fn quit_old(bus: &gio::DBusConnection) -> Result<(), glib::Error> {
    if !is_running(bus)? {
        return Ok(());
    }
    let no_values = glib::VariantDict::new(None).end();
    let parameters = glib::Variant::tuple_from_iter([
        "quit".to_variant(),
        Vec::<glib::Variant>::new().to_variant(),
        no_values,
    ]);
    bus.call_sync(
        Some(OLD_ID),
        OLD_PATH,
        "org.gtk.Actions",
        "Activate",
        Some(&parameters),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        3000,
        gio::Cancellable::NONE,
    )?;
    let start = Instant::now();
    while is_running(bus)? {
        if start.elapsed() > QUIT_TIMEOUT {
            warn!("the application under its old name is still running");
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn is_running(bus: &gio::DBusConnection) -> Result<bool, glib::Error> {
    let reply = bus.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&(OLD_ID,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
    )?;
    Ok(reply.get::<(bool,)>().is_some_and(|(owned,)| owned))
}

/// Copies the settings, except for what has to be allowed again.
fn copy_settings(old: &Path, new: &Path) -> Result<(), Box<dyn Error>> {
    let text = match fs::read_to_string(old) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        text => text?,
    };
    // A damaged file is copied as it is, and reported when it is loaded.
    let text = match text.parse::<toml::Table>() {
        Ok(mut table) => {
            table.retain(|key, _| !PERMISSIONS.contains(&key));
            toml::to_string(&table)?
        }
        Err(_) => text,
    };
    write_private(new, &text)?;
    Ok(())
}

/// Copies the history. `new` appears only once it is complete, so that a
/// failed attempt is repeated at the next start.
fn copy_history(old: &Path, new: &Path) -> Result<(), Box<dyn Error>> {
    let partial = new.with_extension("partial");
    match fs::remove_dir_all(&partial) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let images = partial.join("images");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&images)?;
    // Unlike a copy of the file, this is consistent even while it is in use.
    let database = Connection::open_with_flags(
        old.join("history.db"),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    database.busy_timeout(Duration::from_secs(3))?;
    let target = partial.join("history.db");
    let target = target.to_str().ok_or("the data path is not valid text")?;
    database.execute("VACUUM INTO ?1", [target])?;
    match fs::read_dir(old.join("images")) {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        files => {
            for file in files? {
                let file = file?;
                if file.file_type()?.is_file() {
                    fs::copy(file.path(), images.join(file.file_name()))?;
                }
            }
        }
    }
    fs::rename(partial, new)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    type Result = std::result::Result<(), Box<dyn Error>>;

    #[test]
    fn history_is_copied_and_the_original_kept() -> Result {
        let home = tempfile::tempdir()?;
        let (old, new) = (home.path().join("old"), home.path().join("new"));
        fs::create_dir_all(old.join("images"))?;
        fs::write(old.join("images/a"), "picture")?;
        let database = Connection::open(old.join("history.db"))?;
        database.execute_batch(
            "PRAGMA user_version = 3; CREATE TABLE t (id INTEGER PRIMARY KEY, x);
             INSERT INTO t VALUES (7, 'kept');",
        )?;
        // Left by an attempt that was interrupted.
        fs::create_dir(home.path().join("new.partial"))?;
        fs::write(home.path().join("new.partial/history.db"), "half")?;

        copy_history(&old, &new)?;
        let copy = Connection::open(new.join("history.db"))?;
        let row: (i64, String) =
            copy.query_row("SELECT id, x FROM t", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        assert_eq!(row, (7, "kept".into()));
        let version: i64 = copy.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        assert_eq!(version, 3);
        assert_eq!(fs::read_to_string(new.join("images/a"))?, "picture");
        assert!(old.join("history.db").exists() && old.join("images/a").exists());
        assert!(!home.path().join("new.partial").exists());
        Ok(())
    }

    #[test]
    fn a_failed_copy_leaves_nothing_that_looks_complete() -> Result {
        let home = tempfile::tempdir()?;
        let (old, new) = (home.path().join("old"), home.path().join("new"));
        fs::create_dir(&old)?;
        fs::write(old.join("history.db"), "this is not a database at all")?;
        assert!(copy_history(&old, &new).is_err());
        assert!(!new.exists());
        Ok(())
    }

    #[test]
    fn settings_are_copied_without_the_permissions() -> Result {
        let home = tempfile::tempdir()?;
        let (old, new) = (home.path().join("old"), home.path().join("new"));
        fs::write(
            &old,
            "shortcut = true\nauto-paste = true\npaused = true\nmax-entries = 900\n",
        )?;
        copy_settings(&old, &new)?;
        let text = fs::read_to_string(&new)?;
        assert!(text.contains("paused = true") && text.contains("max-entries = 900"));
        assert!(!text.contains("shortcut") && !text.contains("auto-paste"));

        fs::write(&old, "paused = tru")?;
        copy_settings(&old, &new)?;
        assert_eq!(fs::read_to_string(&new)?, "paused = tru");
        Ok(())
    }
}
