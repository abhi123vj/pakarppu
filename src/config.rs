//! User settings, kept in a small TOML file.

use std::{
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

use gtk::glib;
use pakarppu::{clipboard::Rules, history::Retention};
use serde::{Deserialize, Serialize};
use tracing::warn;

const DIRECTORY: &str = "pakarppu";
pub const MIN_ENTRIES: u32 = 10;
pub const MAX_ENTRIES: u32 = 1000;

/// Key combination sent to the focused application to paste.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasteKeys {
    #[default]
    CtrlV,
    /// Understood by most terminals.
    CtrlShiftV,
    ShiftInsert,
}

impl PasteKeys {
    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlV => "Ctrl+V",
            Self::CtrlShiftV => "Ctrl+Shift+V",
            Self::ShiftInsert => "Shift+Insert",
        }
    }

    /// The name in the settings file, which the extension uses too.
    pub fn id(self) -> &'static str {
        match self {
            Self::CtrlV => "ctrl-v",
            Self::CtrlShiftV => "ctrl-shift-v",
            Self::ShiftInsert => "shift-insert",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    /// The user has set up the global shortcut.
    pub shortcut: bool,
    /// The user declined the offer to set it up.
    pub shortcut_declined: bool,
    pub auto_paste: bool,
    pub paste_keys: PasteKeys,
    pub max_entries: u32,
    /// Zero keeps entries regardless of their age.
    pub max_age_days: u32,
    /// Kept across restarts, so that recording never resumes unnoticed.
    pub paused: bool,
    pub excluded_apps: Vec<String>,
    /// Whether copied pictures are recorded.
    pub images: bool,
    pub tray: bool,
    pub theme: Theme,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: false,
            shortcut_declined: false,
            auto_paste: false,
            paste_keys: PasteKeys::default(),
            max_entries: Retention::default().max_entries,
            max_age_days: 0,
            paused: false,
            excluded_apps: Vec::new(),
            images: true,
            tray: true,
            theme: Theme::default(),
        }
    }
}

impl Settings {
    /// Reads the settings file. The second value tells the user what is wrong
    /// with it. The next save replaces a damaged file, so a copy is kept.
    pub fn load() -> (Self, Option<String>) {
        let path = settings_path();
        let (settings, invalid) = match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return (Self::default(), None);
            }
            Err(error) => {
                warn!(%error, "could not read settings");
                (Self::cautious(), vec!["the file".into()])
            }
        };
        if invalid.is_empty() {
            return (settings, None);
        }
        warn!(?invalid, "ignoring invalid settings");
        let copy = path.with_file_name("config.toml.invalid");
        if let Err(error) = fs::copy(&path, copy) {
            warn!(%error, "could not keep a copy of the invalid settings");
        }
        let problem = format!("Invalid settings: {}", invalid.join(", "));
        (settings, Some(problem))
    }

    /// Reads each setting on its own, so that a mistake in one does not reset
    /// the others. Returns the names of the invalid ones too.
    fn parse(text: &str) -> (Self, Vec<String>) {
        let Ok(table) = text.parse::<toml::Table>() else {
            return (Self::cautious(), vec!["the file".into()]);
        };
        let mut valid = toml::Table::new();
        let mut invalid = Vec::new();
        for (key, value) in table {
            let one = toml::Table::from_iter([(key.clone(), value.clone())]);
            if one.try_into::<Self>().is_ok() {
                valid.insert(key, value);
            } else {
                invalid.push(key);
            }
        }
        let mut settings: Self = valid.try_into().unwrap_or_else(|_| Self::cautious());
        let cautious = Self::cautious();
        for key in &invalid {
            match key.as_str() {
                "max-entries" => settings.max_entries = cautious.max_entries,
                "paused" | "excluded-apps" | "images" => settings.paused = cautious.paused,
                _ => {}
            }
        }
        (settings, invalid)
    }

    /// Used when the user's choice is unknown: records nothing and deletes as
    /// little as possible.
    fn cautious() -> Self {
        Self {
            paused: true,
            max_entries: MAX_ENTRIES,
            max_age_days: 0,
            ..Self::default()
        }
    }

    pub fn rules(&self) -> Rules {
        Rules {
            paused: self.paused,
            excluded: self.excluded_apps.clone(),
            images: self.images,
        }
    }

    pub fn retention(&self) -> Retention {
        const DAY: Duration = Duration::from_secs(24 * 60 * 60);
        Retention {
            max_entries: self.max_entries.clamp(MIN_ENTRIES, MAX_ENTRIES),
            max_age: (self.max_age_days > 0).then(|| DAY.saturating_mul(self.max_age_days)),
        }
    }

    pub fn save(&self) {
        let result = toml::to_string(self)
            .map_err(std::io::Error::other)
            .and_then(|text| write_private(&settings_path(), &text));
        if let Err(error) = result {
            warn!(%error, "could not save settings");
        }
    }
}

pub fn data_dir() -> PathBuf {
    glib::user_data_dir().join(DIRECTORY)
}

pub fn settings_path() -> PathBuf {
    glib::user_config_dir().join(DIRECTORY).join("config.toml")
}

/// Replaces a file in one step, readable only by the current user.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let temporary = path.with_extension("tmp");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temporary)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typing_mistake_cannot_erase_the_history() {
        let settings = Settings {
            max_entries: 0,
            ..Settings::default()
        };
        assert_eq!(settings.retention().max_entries, MIN_ENTRIES);
        assert_eq!(settings.retention().max_age, None);
    }

    #[test]
    fn one_invalid_setting_does_not_reset_the_others() {
        let (settings, invalid) = Settings::parse(
            "max-entries = 1000\npaused = true\nexcluded-apps = [\"keepassxc\"]\n\
             paste-keys = \"ctrl-b\"\nfrom-a-newer-version = 1\n",
        );
        assert_eq!(invalid, ["paste-keys"]);
        // Fewer entries would delete history at the start.
        assert_eq!(settings.retention().max_entries, 1000);
        assert!(settings.paused);
        assert_eq!(settings.excluded_apps, ["keepassxc"]);
        assert_eq!(settings.paste_keys, PasteKeys::default());
    }

    #[test]
    fn unreadable_settings_neither_delete_nor_record() {
        for text in [
            "max-entries = 1000\npaused = tru",
            "max-entries = \"many\"\nmax-age-days = -1\nexcluded-apps = \"x\"",
        ] {
            let (settings, invalid) = Settings::parse(text);
            assert!(!invalid.is_empty());
            assert!(settings.paused);
            assert_eq!(settings.retention().max_entries, MAX_ENTRIES);
            assert_eq!(settings.retention().max_age, None);
        }
        // Only a mistake in what is recorded stops the recording.
        assert!(!Settings::parse("max-entries = \"many\"").0.paused);
    }

    #[test]
    fn settings_round_trip_and_tolerate_missing_keys() -> Result<(), Box<dyn std::error::Error>> {
        let settings = Settings {
            auto_paste: true,
            paste_keys: PasteKeys::CtrlShiftV,
            ..Settings::default()
        };
        assert_eq!(
            toml::from_str::<Settings>(&toml::to_string(&settings)?)?,
            settings
        );
        let partial: Settings = toml::from_str("paste-keys = \"shift-insert\"")?;
        assert_eq!(partial.paste_keys, PasteKeys::ShiftInsert);
        assert!(!partial.auto_paste);
        assert_eq!(partial.max_entries, 200);
        assert!(partial.tray);
        Ok(())
    }
}
