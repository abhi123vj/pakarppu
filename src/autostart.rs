//! Starting at login, through the standard autostart directory.

use std::{fs, io, path::PathBuf};

use gtk::glib;

use crate::{app::APP_ID, config::write_private};

pub fn is_enabled() -> bool {
    path().is_file()
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    if enabled {
        return write_private(&path(), &entry(&program()?));
    }
    match fs::remove_file(path()) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn path() -> PathBuf {
    glib::user_config_dir()
        .join("autostart")
        .join(format!("{APP_ID}.desktop"))
}

/// The path of this program, also after an update replaced its file.
fn program() -> io::Result<String> {
    let path = std::env::current_exe()?;
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::other("the program path is not valid text"))?;
    Ok(path.strip_suffix(" (deleted)").unwrap_or(path).to_owned())
}

fn entry(program: &str) -> String {
    // Quoting rules of the desktop entry specification. Backslashes are
    // escaped twice, for the string and for the quoted argument.
    let mut quoted = String::new();
    for c in program.chars() {
        match c {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    // Makes the desktop skip the entry once the program is uninstalled.
    let plain = program.replace('\\', r"\\");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Pakarppu\n\
         Exec=\"{quoted}\" --background\n\
         TryExec={plain}\n\
         Icon={APP_ID}\n\
         NoDisplay=true\n"
    )
}

#[cfg(test)]
mod tests {
    use super::entry;

    #[test]
    fn unusual_paths_are_quoted() {
        assert!(
            entry("/opt/my apps/50%/x").contains("Exec=\"/opt/my apps/50%%/x\" --background\n")
        );
        assert!(entry("/opt/my apps/x").contains("\nTryExec=/opt/my apps/x\n"));
        assert!(entry("/a$b").contains(r#"Exec="/a\\$b" --background"#));
    }
}
