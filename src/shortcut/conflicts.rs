//! Finds other uses of a key combination in GNOME's settings.
//!
//! The portal reports success even when GNOME already uses the keys for
//! something else, and the shortcut then never fires.

use gtk::{
    gio::{self, prelude::*},
    glib::Variant,
};

use super::parse;

const SCHEMAS: [&str; 7] = [
    "org.gnome.shell.keybindings",
    "org.gnome.desktop.wm.keybindings",
    "org.gnome.mutter.keybindings",
    "org.gnome.mutter.wayland.keybindings",
    "org.gnome.settings-daemon.plugins.media-keys",
    "org.gnome.shell.extensions.dash-to-dock",
    "org.gnome.shell.extensions.tiling-assistant",
];
const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";

pub struct Conflict {
    /// What the keys currently do, for display.
    pub name: String,
    settings: gio::Settings,
    key: String,
    /// The setting without the conflicting keys.
    replacement: Variant,
}

/// Previous values of changed settings.
pub struct Released(Vec<(gio::Settings, String, Option<Variant>)>);

pub fn find_conflicts(accelerator: &str) -> Vec<Conflict> {
    let Some(wanted) = parse(accelerator) else {
        return Vec::new();
    };
    let Some(source) = gio::SettingsSchemaSource::default() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    // Opening a schema that is not installed would abort the process.
    for id in SCHEMAS {
        let Some(schema) = source.lookup(id, true) else {
            continue;
        };
        let settings = gio::Settings::new(id);
        for key in schema.list_keys() {
            let Some(bindings) = settings.value(&key).get::<Vec<String>>() else {
                continue;
            };
            let kept: Vec<&String> = bindings
                .iter()
                .filter(|b| parse(b) != Some(wanted))
                .collect();
            if kept.len() < bindings.len() {
                found.push(Conflict {
                    name: describe(&key, schema.key(&key).summary().as_deref()),
                    replacement: kept.to_variant(),
                    settings: settings.clone(),
                    key: key.into(),
                });
            }
        }
    }
    if source.lookup(MEDIA_KEYS, true).is_some() && source.lookup(CUSTOM, true).is_some() {
        for path in gio::Settings::new(MEDIA_KEYS).strv("custom-keybindings") {
            let settings = gio::Settings::with_path(CUSTOM, &path);
            if parse(&settings.string("binding")) == Some(wanted) {
                found.push(Conflict {
                    name: settings.string("name").into(),
                    settings,
                    key: "binding".into(),
                    replacement: "".to_variant(),
                });
            }
        }
    }
    found
}

/// Takes the keys away from their current uses.
pub fn release(conflicts: &[Conflict]) -> Released {
    let previous = conflicts
        .iter()
        .map(|c| {
            let old = c.settings.user_value(&c.key);
            if let Err(error) = c.settings.set_value(&c.key, &c.replacement) {
                tracing::warn!(%error, key = c.key, "could not change a shortcut");
            }
            (c.settings.clone(), c.key.clone(), old)
        })
        .collect();
    gio::Settings::sync();
    Released(previous)
}

impl Released {
    pub fn undo(self) {
        for (settings, key, old) in self.0 {
            match old {
                Some(value) => drop(settings.set_value(&key, &value)),
                None => settings.reset(&key),
            }
        }
        gio::Settings::sync();
    }
}

fn describe(key: &str, summary: Option<&str>) -> String {
    if key == "toggle-message-tray" {
        return "Show the notification list".into();
    }
    summary
        .filter(|s| !s.is_empty())
        .map_or_else(|| key.replace('-', " "), str::to_owned)
}
