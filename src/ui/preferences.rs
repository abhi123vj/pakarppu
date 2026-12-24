//! The preferences window. It only holds widgets; `Integration` applies them.

use adw::prelude::*;

use crate::config::{MAX_ENTRIES, MIN_ENTRIES, PasteKeys, Settings, Theme};

const PASTE_KEYS: [PasteKeys; 3] = [
    PasteKeys::CtrlV,
    PasteKeys::CtrlShiftV,
    PasteKeys::ShiftInsert,
];

const THEMES: [(Theme, &str); 3] = [
    (Theme::System, "Same as System"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
];

const AGES: [(u32, &str); 5] = [
    (0, "Never"),
    (1, "After 1 day"),
    (7, "After 7 days"),
    (30, "After 30 days"),
    (90, "After 90 days"),
];

pub struct Preferences {
    pub dialog: adw::PreferencesDialog,
    pub autostart: adw::SwitchRow,
    pub tray: adw::SwitchRow,
    pub auto_paste: adw::SwitchRow,
    pub shortcut: adw::ActionRow,
    pub images: adw::SwitchRow,
    pub paused: adw::SwitchRow,
    theme: adw::ComboRow,
    pub excluded: adw::EntryRow,
    pub delete_all: adw::ButtonRow,
    paste_keys: adw::ComboRow,
    max_entries: adw::SpinRow,
    max_age: adw::ComboRow,
    /// The age from the settings file, which may be none of the choices.
    initial_age: u32,
}

impl Preferences {
    pub fn new(settings: &Settings, autostart: bool, keys: &str) -> Self {
        let switch = |title: &str, subtitle: &str, active| {
            adw::SwitchRow::builder()
                .title(title)
                .subtitle(subtitle)
                .active(active)
                .build()
        };
        let autostart = switch("Start at Login", "", autostart);
        let tray = switch("Show Icon in Top Bar", "", settings.tray);
        let theme = combo(
            "Theme",
            "",
            &THEMES.map(|(_, name)| name),
            THEMES.iter().position(|(t, _)| *t == settings.theme),
        );
        let shortcut = adw::ActionRow::builder()
            .title("Keyboard Shortcut")
            .activatable(true)
            .build();
        let keys = if keys.is_empty() { "Not set up" } else { keys };
        shortcut.add_suffix(
            &gtk::Label::builder()
                .label(keys)
                .css_classes(["dim-label"])
                .build(),
        );
        shortcut.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let auto_paste = switch(
            "Paste Automatically",
            "Types picked items into the current application",
            settings.auto_paste,
        );
        let paste_keys = combo(
            "Paste With",
            "Most terminals need Ctrl+Shift+V",
            &PASTE_KEYS.map(PasteKeys::label),
            PASTE_KEYS
                .iter()
                .position(|keys| *keys == settings.paste_keys),
        );
        let max_entries = adw::SpinRow::with_range(MIN_ENTRIES.into(), MAX_ENTRIES.into(), 10.0);
        max_entries.set_title("Items to Keep");
        max_entries.set_subtitle("Pinned items are always kept");
        max_entries.set_value(settings.max_entries.into());
        let max_age = combo(
            "Delete Old Items",
            "",
            &AGES.map(|(_, name)| name),
            AGES.iter().position(|(d, _)| *d == settings.max_age_days),
        );
        let images = switch("Save Pictures", "", settings.images);
        let paused = switch(
            "Pause Recording",
            "New copies are not saved",
            settings.paused,
        );
        let excluded = adw::EntryRow::builder()
            .title("Ignored programs, separated by commas")
            .text(settings.excluded_apps.join(", "))
            .show_apply_button(true)
            .build();
        let delete_all = adw::ButtonRow::builder()
            .title("Delete All History…")
            .build();
        delete_all.add_css_class("destructive-action");

        let page = adw::PreferencesPage::new();
        let group = |title: &str, description: &str, rows: &[&gtk::Widget]| {
            let group = adw::PreferencesGroup::builder()
                .title(title)
                .description(description)
                .build();
            for row in rows {
                group.add(*row);
            }
            page.add(&group);
        };
        group(
            "",
            "",
            &[
                autostart.upcast_ref(),
                tray.upcast_ref(),
                theme.upcast_ref(),
                shortcut.upcast_ref(),
            ],
        );
        group(
            "Pasting",
            "",
            &[auto_paste.upcast_ref(), paste_keys.upcast_ref()],
        );
        group(
            "History",
            "Limits apply when this window closes.",
            &[
                max_entries.upcast_ref(),
                max_age.upcast_ref(),
                images.upcast_ref(),
            ],
        );
        group("Privacy", "", &[paused.upcast_ref()]);
        group(
            "",
            "Only X11 programs can be ignored, because Wayland does not reveal where a copy \
             came from. Known password managers and copies they mark as secret are always \
             skipped.",
            &[excluded.upcast_ref()],
        );
        group("", "", &[delete_all.upcast_ref()]);

        let dialog = adw::PreferencesDialog::builder()
            .title("Preferences")
            .content_width(480)
            .content_height(640)
            .build();
        dialog.add(&page);
        Self {
            dialog,
            autostart,
            tray,
            auto_paste,
            shortcut,
            images,
            paused,
            theme,
            excluded,
            delete_all,
            paste_keys,
            max_entries,
            max_age,
            initial_age: settings.max_age_days,
        }
    }

    pub fn connect_paste_keys(&self, changed: impl Fn(PasteKeys) + 'static) {
        self.paste_keys.connect_selected_notify(move |row| {
            if let Some(keys) = PASTE_KEYS.get(row.selected() as usize) {
                changed(*keys);
            }
        });
    }

    pub fn connect_theme(&self, changed: impl Fn(Theme) + 'static) {
        self.theme.connect_selected_notify(move |row| {
            if let Some((theme, _)) = THEMES.get(row.selected() as usize) {
                changed(*theme);
            }
        });
    }

    /// The chosen number of entries and age in days.
    pub fn limits(&self) -> (u32, u32) {
        let age = AGES
            .get(self.max_age.selected() as usize)
            .map_or(self.initial_age, |(days, _)| *days);
        (self.max_entries.value() as u32, age)
    }

    pub fn excluded_apps(&self) -> Vec<String> {
        self.excluded
            .text()
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

fn combo(title: &str, subtitle: &str, names: &[&str], selected: Option<usize>) -> adw::ComboRow {
    adw::ComboRow::builder()
        .title(title)
        .subtitle(subtitle)
        .model(&gtk::StringList::new(names))
        .selected(
            selected
                .and_then(|i| u32::try_from(i).ok())
                .unwrap_or(gtk::INVALID_LIST_POSITION),
        )
        .build()
}
