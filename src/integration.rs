//! Connects the popup to the global shortcut and to automatic pasting.
//!
//! Nothing here asks for permission or changes a setting unless the user
//! started it from the popup.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use adw::prelude::*;
use futures_util::StreamExt;
use gtk::{
    gio,
    glib::{self, clone},
};
use pakarppu::engine::{Engine, EngineError};
use tracing::{info, warn};

use crate::{
    autostart,
    companion::{Companion, Outcome},
    config::{Settings, Theme},
    paste,
    portal::{PortalError, portal_vanished},
    shortcut::{self, Conflict, DEFAULT_ACCELERATOR, Shortcut},
    tray::{self, TrayEvent, TrayHandle},
    ui::{Banner, Popup, Preferences},
    update,
};

const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop";
/// Lets GNOME Shell apply a changed setting before the keys are requested.
const SETTINGS_DELAY: Duration = Duration::from_millis(400);
const PORTAL_RESTART_DELAY: Duration = Duration::from_secs(1);
/// How often entries over the age limit are looked for without any copies.
const PRUNE_INTERVAL: Duration = Duration::from_secs(60 * 60);

struct Active {
    shortcut: Shortcut,
    listener: glib::JoinHandle<()>,
}

pub struct Integration {
    app: adw::Application,
    popup: Rc<Popup>,
    engine: Arc<Engine>,
    companion: Companion,
    settings: RefCell<Settings>,
    active: RefCell<Option<Active>>,
    /// Prevents a restarting portal from causing two requests.
    restoring: Cell<bool>,
    auto_paste: gio::SimpleAction,
    pause: gio::SimpleAction,
    preferences: RefCell<Option<Rc<Preferences>>>,
    tray: RefCell<Option<TrayHandle>>,
    tray_events: async_channel::Sender<TrayEvent>,
}

impl Integration {
    pub fn start(
        app: &adw::Application,
        popup: &Rc<Popup>,
        engine: Arc<Engine>,
        settings: Settings,
    ) -> Rc<Self> {
        let (tray_events, events) = async_channel::unbounded();
        let this = Rc::new(Self {
            app: app.clone(),
            engine,
            companion: Companion::new(app),
            pause: gio::SimpleAction::new_stateful("pause", None, &settings.paused.to_variant()),
            preferences: RefCell::default(),
            tray: RefCell::default(),
            tray_events,
            popup: Rc::clone(popup),
            auto_paste: gio::SimpleAction::new_stateful(
                "auto-paste",
                None,
                &settings.auto_paste.to_variant(),
            ),
            settings: RefCell::new(settings),
            active: RefCell::default(),
            restoring: Cell::default(),
        });

        let set_up = gio::SimpleAction::new("shortcut", None);
        set_up.connect_activate(clone!(
            #[weak]
            this,
            move |_, _| this.spawn(|this| async move { this.set_up_shortcut().await })
        ));
        app.add_action(&set_up);
        this.auto_paste.connect_activate(clone!(
            #[weak]
            this,
            move |_, _| this.spawn(|this| async move { this.toggle_auto_paste().await })
        ));
        app.add_action(&this.auto_paste);
        this.pause.connect_activate(clone!(
            #[weak]
            this,
            move |_, _| {
                let paused = this.settings.borrow().paused;
                this.set_paused(!paused);
            }
        ));
        app.add_action(&this.pause);
        let preferences = gio::SimpleAction::new("preferences", None);
        preferences.connect_activate(clone!(
            #[weak]
            this,
            move |_, _| this.open_preferences()
        ));
        app.add_action(&preferences);
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(clone!(
            #[weak]
            this,
            move |_, _| this.quit()
        ));
        app.add_action(&quit);
        let restart = gio::SimpleAction::new("restart", None);
        restart.connect_activate(clone!(
            #[weak]
            this,
            move |_, _| {
                update::request_restart();
                this.quit();
            }
        ));
        app.add_action(&restart);

        set_theme(this.settings.borrow().theme);
        this.popup.set_pastes(this.settings.borrow().auto_paste);
        // The first search for conflicts loads many settings, which would
        // delay the first opening.
        glib::idle_add_local_once(|| drop(shortcut::find_conflicts(DEFAULT_ACCELERATOR)));
        glib::timeout_add_local(
            PRUNE_INTERVAL,
            clone!(
                #[weak]
                this,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if this.settings.borrow().max_age_days > 0 {
                        this.with_engine(Engine::prune);
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );

        let tray_shown = this.settings.borrow().tray;
        this.show_tray(tray_shown);
        let weak = Rc::downgrade(&this);
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                let Some(this) = weak.upgrade() else { return };
                match event {
                    TrayEvent::Open(token) => this.popup.toggle(token.as_deref()),
                    TrayEvent::TogglePause => this.pause.activate(None),
                    TrayEvent::Preferences => this.open_preferences(),
                    TrayEvent::Quit => this.quit(),
                }
            }
        });

        popup.connect_opening(clone!(
            #[weak]
            this,
            move || this.update_banner()
        ));
        popup.connect_picked(clone!(
            #[weak]
            this,
            move || {
                if this.settings.borrow().auto_paste {
                    this.spawn(|this| async move { this.paste().await });
                }
            }
        ));

        // Also covers a portal that starts late.
        gio::bus_watch_name(
            gio::BusType::Session,
            PORTAL_NAME,
            gio::BusNameWatcherFlags::AUTO_START,
            clone!(
                #[weak]
                this,
                move |_, _, _| {
                    if this.settings.borrow().shortcut {
                        this.spawn(|this| async move { this.restore_shortcut().await });
                    }
                }
            ),
            clone!(
                #[weak]
                this,
                move |_, _| {
                    portal_vanished();
                    if let Some(active) = this.active.take() {
                        active.listener.abort();
                        this.spawn(|this| async move {
                            // The request also starts the portal again.
                            glib::timeout_future(PORTAL_RESTART_DELAY).await;
                            this.restore_shortcut().await;
                        });
                    }
                }
            ),
        );
        this
    }

    fn spawn<F: Future<Output = ()> + 'static>(self: &Rc<Self>, work: impl FnOnce(Rc<Self>) -> F) {
        glib::spawn_future_local(work(Rc::clone(self)));
    }

    fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.borrow_mut();
        change(&mut settings);
        settings.save();
    }

    /// Runs an engine call away from the UI thread.
    fn with_engine(
        self: &Rc<Self>,
        work: impl FnOnce(&Engine) -> Result<(), EngineError> + Send + 'static,
    ) {
        let engine = Arc::clone(&self.engine);
        self.spawn(|this| async move {
            match gio::spawn_blocking(move || work(&engine)).await {
                Ok(Ok(())) => this.popup.history_changed(),
                Ok(Err(error)) => {
                    warn!(%error, "could not apply a setting");
                    this.tell("Something went wrong. Please try again.");
                }
                Err(_) => {
                    warn!("applying a setting panicked");
                    this.tell("Something went wrong. Please try again.");
                }
            }
        });
    }

    fn tell(&self, message: &str) {
        match &*self.preferences.borrow() {
            Some(window) => window.dialog.add_toast(adw::Toast::new(message)),
            None => self.popup.notify(message),
        }
    }

    /// Changes settings that decide what is recorded.
    fn change_rules(&self, change: impl FnOnce(&mut Settings)) {
        self.change_settings(change);
        let rules = self.settings.borrow().rules();
        if let Err(error) = self.engine.set_rules(rules) {
            warn!(%error, "could not change what is recorded");
            self.tell("Recording has stopped. Please restart the application.");
        }
    }

    fn quit(&self) {
        if let Some(tray) = self.tray.take() {
            tray.shutdown();
        }
        // What was deleted a moment ago must not stay on the disk.
        if let Err(error) = self.engine.empty_trash(None) {
            warn!(%error, "could not remove deleted entries");
        }
        self.app.quit();
    }

    // --- Recording and tray -------------------------------------------------

    fn set_paused(self: &Rc<Self>, paused: bool) {
        self.change_rules(|s| s.paused = paused);
        self.pause.set_state(&paused.to_variant());
        if let Some(tray) = &*self.tray.borrow() {
            tray::set_paused(tray, paused);
        }
        self.update_banner();
    }

    fn show_tray(self: &Rc<Self>, shown: bool) {
        if !shown {
            if let Some(tray) = self.tray.take() {
                tray.shutdown();
            }
            return;
        }
        if self.tray.borrow().is_some() {
            return;
        }
        let paused = self.settings.borrow().paused;
        match tray::show(paused, self.tray_events.clone()) {
            Ok(tray) => drop(self.tray.replace(Some(tray))),
            Err(error) => warn!(%error, "no icon in the top bar"),
        }
    }

    // --- Preferences --------------------------------------------------------

    fn open_preferences(self: &Rc<Self>) {
        let open = self.preferences.borrow().clone();
        if let Some(open) = open {
            // GNOME does not raise a window that is already open, so it would
            // stay behind the popup. A window that appears gets the focus.
            let window = open.dialog.root().and_downcast::<gtk::Window>();
            if let Some(window) = window.filter(|w| !w.is_active()) {
                window.set_visible(false);
            }
            open.dialog.present(None::<&gtk::Widget>);
            return;
        }
        let window = Rc::new(Preferences::new(
            &self.settings.borrow(),
            autostart::is_enabled(),
            &self
                .accelerator()
                .map(|a| shortcut::label(&a))
                .unwrap_or_default(),
        ));
        window.autostart.connect_active_notify(|row| {
            let wanted = row.is_active();
            if wanted == autostart::is_enabled() {
                return;
            }
            if let Err(error) = autostart::set_enabled(wanted) {
                warn!(%error, "could not change starting at login");
                row.set_active(!wanted);
            }
        });
        window.tray.connect_active_notify(clone!(
            #[weak(rename_to = this)]
            self,
            move |row| {
                this.change_settings(|s| s.tray = row.is_active());
                this.show_tray(row.is_active());
            }
        ));
        follow(&window.auto_paste, &self.auto_paste);
        follow(&window.paused, &self.pause);
        window.connect_paste_keys(clone!(
            #[weak(rename_to = this)]
            self,
            move |keys| this.change_settings(|s| s.paste_keys = keys)
        ));
        window.connect_theme(clone!(
            #[weak(rename_to = this)]
            self,
            move |theme| {
                this.change_settings(|s| s.theme = theme);
                set_theme(theme);
            }
        ));
        window.images.connect_active_notify(clone!(
            #[weak(rename_to = this)]
            self,
            move |row| this.change_rules(|s| s.images = row.is_active())
        ));
        window.shortcut.connect_activated(clone!(
            #[weak(rename_to = this)]
            self,
            #[weak]
            window,
            move |_| {
                window.dialog.close();
                this.spawn(|this| async move { this.set_up_shortcut().await });
            }
        ));
        window.excluded.connect_apply(clone!(
            #[weak(rename_to = this)]
            self,
            #[weak]
            window,
            move |_| {
                let apps = window.excluded_apps();
                this.change_rules(|s| s.excluded_apps = apps);
            }
        ));
        window.delete_all.connect_activated(clone!(
            #[weak(rename_to = this)]
            self,
            #[weak]
            window,
            move |_| this.confirm_delete_all(&window)
        ));
        // Applied only now, because typing "50" passes through "5", which
        // would already delete most of the history.
        window.dialog.connect_closed(clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                let Some(window) = this.preferences.take() else {
                    return;
                };
                let (max_entries, max_age_days) = window.limits();
                this.change_settings(|s| {
                    s.max_entries = max_entries;
                    s.max_age_days = max_age_days;
                });
                let retention = this.settings.borrow().retention();
                this.with_engine(move |engine| engine.set_retention(retention));
            }
        ));
        window.dialog.present(None::<&gtk::Widget>);
        self.preferences.replace(Some(window));
    }

    fn confirm_delete_all(self: &Rc<Self>, window: &Preferences) {
        let dialog = adw::AlertDialog::new(
            Some("Delete All History?"),
            Some("This includes pinned items and cannot be undone."),
        );
        dialog.add_responses(&[("cancel", "Cancel"), ("delete", "Delete All")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(
            Some("delete"),
            clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _| this.with_engine(|engine| engine.clear(false).map(drop))
            ),
        );
        dialog.present(Some(&window.dialog));
    }

    // --- Shortcut -----------------------------------------------------------

    fn accelerator(&self) -> Option<String> {
        self.active
            .borrow()
            .as_ref()
            .map(|a| a.shortcut.accelerator.clone())
    }

    /// Conflicts are looked up on each opening, because other applications can
    /// take the keys at any time.
    fn update_banner(&self) {
        if self.settings.borrow().paused {
            return self.popup.set_banner(Some(&Banner {
                text: "Recording is paused".into(),
                button: Some(("Resume", "app.pause")),
            }));
        }
        if update::is_installed() {
            return self.popup.set_banner(Some(&Banner {
                text: "Pakarppu was updated".into(),
                button: Some(("Restart", "app.restart")),
            }));
        }
        if !self.engine.is_connected() {
            return self.popup.set_banner(Some(&Banner {
                text: "Copies are not recorded: no connection to the clipboard".into(),
                button: None,
            }));
        }
        if hides_copies() {
            return self.popup.set_banner(Some(&Banner {
                text: "Most copies are not recorded: Pakarppu does not support this desktop yet"
                    .into(),
                button: None,
            }));
        }
        let default = shortcut::label(DEFAULT_ACCELERATOR);
        let banner = match self.accelerator() {
            Some(accelerator) => {
                let conflicts = shortcut::find_conflicts(&accelerator);
                (!conflicts.is_empty()).then(|| {
                    let keys = shortcut::label(&accelerator);
                    (
                        format!("{keys} is also used by {}", names(&conflicts)),
                        "Fix…",
                    )
                })
            }
            None => {
                let settings = self.settings.borrow();
                (!settings.shortcut && !settings.shortcut_declined)
                    .then(|| (format!("Open this from anywhere with {default}"), "Set Up…"))
            }
        };
        let banner = banner.map(|(text, button)| Banner {
            text,
            button: Some((button, "app.shortcut")),
        });
        self.popup.set_banner(banner.as_ref());
    }

    /// Registers the shortcut again after a login or a portal restart.
    async fn restore_shortcut(self: &Rc<Self>) {
        if self.restoring.get() || self.active.borrow().is_some() {
            return;
        }
        self.restoring.set(true);
        match shortcut::bind(true).await {
            Ok((shortcut, presses)) => {
                info!("global shortcut ready");
                self.listen(shortcut, presses);
            }
            Err(error) => warn!(%error, "global shortcut not available"),
        }
        self.restoring.set(false);
    }

    fn listen(self: &Rc<Self>, shortcut: Shortcut, mut presses: shortcut::Presses) {
        let popup = Rc::downgrade(&self.popup);
        let listener = glib::spawn_future_local(async move {
            while let Some(token) = presses.next().await {
                let Some(popup) = popup.upgrade() else { return };
                popup.toggle(token.as_deref());
            }
        });
        if let Some(old) = self.active.replace(Some(Active { shortcut, listener })) {
            old.listener.abort();
        }
    }

    async fn set_up_shortcut(self: &Rc<Self>) {
        let current = self
            .accelerator()
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| DEFAULT_ACCELERATOR.into());
        let keys = shortcut::label(&current);
        let conflicts = shortcut::find_conflicts(&current);
        let is_set_up = self.active.borrow().is_some();

        if conflicts.is_empty() && is_set_up {
            self.explain(
                &format!("{keys} Opens the Clipboard"),
                "To use other keys, open GNOME Settings and look for Pakarppu under Apps.",
            )
            .await;
            return;
        }
        let mut suggest_default = true;
        let mut released = None;
        if !conflicts.is_empty() {
            let dialog = adw::AlertDialog::new(
                Some(&format!("{keys} Is Already in Use")),
                Some(&format!(
                    "It is currently used by {}. You can take it over for the clipboard history.",
                    names(&conflicts)
                )),
            );
            dialog.add_responses(&[("replace", "Use for Clipboard")]);
            if !is_set_up {
                dialog.add_responses(&[("other", "Choose Other Keys")]);
            }
            dialog.add_responses(&[("cancel", "Not Now")]);
            dialog.set_response_appearance("replace", adw::ResponseAppearance::Suggested);
            dialog.set_close_response("cancel");
            match self.popup.ask(dialog).await.as_str() {
                "replace" => released = Some(shortcut::release(&conflicts)),
                "other" => suggest_default = false,
                _ => {
                    // The dialog also closes when another window gets the
                    // focus, which is no answer.
                    if !is_set_up && self.popup.is_visible() {
                        self.change_settings(|s| s.shortcut_declined = true);
                        self.update_banner();
                    }
                    return;
                }
            }
        }

        // The keys are only requested when a session starts, so an existing
        // one has to be replaced.
        let old = self.active.take();
        if let Some(old) = old {
            old.listener.abort();
            old.shortcut.close().await;
        }
        if released.is_some() {
            glib::timeout_future(SETTINGS_DELAY).await;
        }
        let message = match shortcut::bind(suggest_default).await {
            Ok((shortcut, presses)) => {
                let accelerator = shortcut.accelerator.clone();
                self.listen(shortcut, presses);
                self.change_settings(|s| s.shortcut = true);
                if accelerator.is_empty() {
                    "No keys chosen yet".to_owned()
                } else {
                    format!("{} now opens this", shortcut::label(&accelerator))
                }
            }
            Err(error) => {
                if let Some(released) = released {
                    released.undo();
                }
                if is_set_up {
                    self.restore_shortcut().await;
                }
                return self.report(&error, "Shortcut not set up").await;
            }
        };
        self.popup.show_with_message(&message);
    }

    // --- Automatic paste ----------------------------------------------------

    async fn toggle_auto_paste(self: &Rc<Self>) {
        if self.settings.borrow().auto_paste {
            self.set_auto_paste(false);
            return;
        }
        if self.companion.is_available().await {
            self.set_auto_paste(true);
            self.tell("Automatic paste is on");
            return;
        }
        let keys = self.settings.borrow().paste_keys.label();
        let dialog = adw::AlertDialog::new(
            Some("Paste Automatically?"),
            Some(&format!(
                "Picked items are typed into the application you were using, with {keys}.\n\n\
                 GNOME asks once for permission under the name “Remote Desktop”. \
                 Turn on “Allow Remote Interaction” there and choose Share.",
            )),
        );
        dialog.add_responses(&[("cancel", "Cancel"), ("continue", "Continue")]);
        dialog.set_response_appearance("continue", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        if self.popup.ask(dialog).await != "continue" {
            return;
        }
        match paste::authorize().await {
            Ok(()) => {
                self.set_auto_paste(true);
                self.popup.show_with_message("Automatic paste is on");
            }
            Err(error) => self.report(&error, "Automatic paste stays off").await,
        }
    }

    fn set_auto_paste(&self, enabled: bool) {
        if !enabled {
            paste::forget_permission();
        }
        self.change_settings(|s| s.auto_paste = enabled);
        self.auto_paste.set_state(&enabled.to_variant());
        self.popup.set_pastes(enabled);
    }

    /// The picked item is already on the clipboard, so after a failure the
    /// user can still paste it by hand.
    async fn paste(self: &Rc<Self>) {
        let keys = self.settings.borrow().paste_keys;
        match self.companion.paste(keys).await {
            Outcome::Pasted => return,
            Outcome::NotPasted => {
                info!("nothing was pasted, because the focus did not return");
                return;
            }
            Outcome::Unavailable => {}
        }
        if !paste::has_permission() {
            // Turned on with the extension, which is gone now.
            self.popup
                .notify("To paste automatically, turn it off and on again");
            return;
        }
        match paste::paste(keys).await {
            Ok(()) => {}
            Err(PortalError::Declined) => {
                info!("automatic pasting was declined and is now off");
                self.set_auto_paste(false);
            }
            Err(error) => warn!(%error, "could not paste automatically"),
        }
    }

    async fn report(self: &Rc<Self>, error: &PortalError, outcome: &str) {
        self.popup.show_with_message(outcome);
        let reason = match error {
            PortalError::Declined => return,
            PortalError::NotInstalled(_) => {
                "GNOME does not know this application yet. Install it and try again."
            }
            PortalError::Failed(_) => "GNOME reported a problem. Please try again.",
        };
        warn!(%error, "portal request failed");
        self.explain(outcome, reason).await;
    }

    async fn explain(&self, title: &str, text: &str) {
        let dialog = adw::AlertDialog::new(Some(title), Some(text));
        dialog.add_responses(&[("close", "Close")]);
        dialog.set_close_response("close");
        self.popup.ask(dialog).await;
    }
}

fn set_theme(theme: Theme) {
    adw::StyleManager::default().set_color_scheme(match theme {
        Theme::System => adw::ColorScheme::Default,
        Theme::Light => adw::ColorScheme::ForceLight,
        Theme::Dark => adw::ColorScheme::ForceDark,
    });
}

/// Makes a switch show and toggle an action. The action decides, because it may
/// need a permission first.
fn follow(row: &adw::SwitchRow, action: &gio::SimpleAction) {
    let state = |action: &gio::SimpleAction| {
        action
            .state()
            .and_then(|s| s.get::<bool>())
            .unwrap_or(false)
    };
    row.connect_active_notify(clone!(
        #[weak]
        action,
        move |row| {
            let current = state(&action);
            if row.is_active() != current {
                row.set_active(current);
                action.activate(None);
            }
        }
    ));
    action.connect_state_notify(clone!(
        #[weak]
        row,
        move |action| row.set_active(state(action))
    ));
}

fn names(conflicts: &[Conflict]) -> String {
    conflicts
        .iter()
        .map(|c| format!("“{}”", c.name))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether the desktop shows copies from Wayland applications to X11 programs
/// only while one of those has the focus. The clipboard connection works then,
/// but misses most copies. KDE Plasma, Sway and Hyprland do this. They can be
/// told by a protocol for clipboard managers, which GNOME does not have.
fn hides_copies() -> bool {
    const PROTOCOLS: [&str; 2] = [
        "ext_data_control_manager_v1",
        "zwlr_data_control_manager_v1",
    ];
    gtk::gdk::Display::default()
        .and_downcast::<gdk_wayland::WaylandDisplay>()
        .is_some_and(|display| PROTOCOLS.iter().any(|p| display.query_registry(p)))
}
