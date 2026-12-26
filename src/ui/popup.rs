//! The clipboard history window.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, BoxedAnyObject, clone},
};
use pakarppu::{
    engine::{Engine, EngineError},
    history::{Entry, EntryKind, Filter, Query},
};
use tracing::error;

use crate::{companion::Companion, memory};

use super::{
    editor,
    item::{Group, Item, difference},
    preview,
    row::{NUMBERED, Row, details},
    thumbnails::{Rows, Thumbnails},
    time,
};

/// Search still covers entries beyond this many.
const MAX_SHOWN: usize = 1000;

/// How many entries the list gets at first. GTK would otherwise build about 200
/// rows at each opening, although only a few fit on the screen.
const FIRST_ROWS: u32 = 40;

const WIDTH: i32 = 500;
const MAX_HEIGHT: i32 = 620;

/// How long a deletion can be undone.
const UNDO_SECONDS: u32 = 6;

/// Longest side of an enlarged image, which bounds its memory.
const PREVIEW_PIXELS: u32 = 1600;

const FILTERS: [(Filter, &str, &str); 6] = [
    (Filter::All, "all", "All"),
    (Filter::Text, "text", "Text"),
    (Filter::Images, "images", "Images"),
    (Filter::Links, "links", "Links"),
    (Filter::Files, "files", "Files"),
    (Filter::Code, "code", "Code"),
];

/// Pressing the global shortcut can take the focus away before the press is
/// reported. Within this time, the press means "close", not "open again".
const TOGGLE_GRACE: Duration = Duration::from_millis(300);

/// Time for GTK to free the rows of a closed popup.
const RELEASE_DELAY: Duration = Duration::from_millis(300);

/// Time for the desktop to give the focus back after a menu closed.
const FOCUS_RETURN_DELAY: Duration = Duration::from_millis(200);

/// Which entry to select once the list has been reloaded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Select {
    /// The best match of a search.
    First,
    /// The newest one, which is below the pinned ones.
    Recent,
    /// The same entries, or their neighbour when they are gone.
    Current,
}

/// How a picked entry is used.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    Paste,
    /// Without formatting.
    PastePlain,
    /// Leaves pasting to the user.
    Copy,
}

/// A notice at the top of the popup.
pub struct Banner {
    pub text: String,
    /// Its label and action.
    pub button: Option<(&'static str, &'static str)>,
}

pub struct Popup {
    window: adw::ApplicationWindow,
    search: gtk::SearchEntry,
    filters: adw::ToggleGroup,
    banner: adw::Banner,
    toasts: adw::ToastOverlay,
    pages: gtk::Stack,
    empty: adw::StatusPage,
    scroller: gtk::ScrolledWindow,
    list: gtk::ListView,
    /// Everything found.
    entries: gio::ListStore,
    /// The part of `entries` that is in the list. It grows on the way down.
    listed: gtk::SliceListModel,
    /// Prevents checking twice whether the list has to grow.
    growing: Cell<bool>,
    selection: gtk::MultiSelection,
    rows: Rows,
    thumbnails: Rc<Thumbnails>,
    footer: Footer,
    engine: Arc<Engine>,
    companion: Companion,
    /// Identifies the newest reload, so slower earlier ones are discarded.
    reload: Cell<u64>,
    /// The search and filter that the list currently shows.
    shown: RefCell<Option<(String, Filter)>>,
    /// The last deletion, while it can be undone.
    deleted: Cell<Option<i64>>,
    /// Shown at the next opening.
    messages: RefCell<Vec<String>>,
    /// Losing the focus must not throw away an unsaved text.
    editing: Cell<bool>,
    /// When the popup last closed because it lost the focus.
    focus_lost: Cell<Option<Instant>>,
    opening: RefCell<Option<Box<dyn Fn()>>>,
    picked: RefCell<Option<Box<dyn Fn()>>>,
}

/// Explains the keys, or offers actions for several selected entries.
struct Footer {
    pages: gtk::Stack,
    paste: gtk::Label,
    selected: gtk::Label,
    pin: gtk::Button,
    delete: gtk::Button,
}

impl Popup {
    pub fn new(app: &adw::Application, engine: Arc<Engine>) -> Rc<Self> {
        load_style();
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search clipboard history")
            .hexpand(true)
            .search_delay(30)
            .css_classes(["search"])
            .build();
        let bar = gtk::Box::builder()
            .spacing(6)
            .margin_top(10)
            .margin_bottom(6)
            .margin_start(10)
            .margin_end(10)
            .build();
        let menu = gio::Menu::new();
        let section = |items: &[(&str, &str)]| {
            let section = gio::Menu::new();
            for (label, action) in items {
                section.append(Some(label), Some(action));
            }
            menu.append_section(None, &section);
        };
        section(&[
            ("Paste _Automatically", "app.auto-paste"),
            ("Pause _Recording", "app.pause"),
        ]);
        section(&[("_Clear History…", "win.clear")]);
        section(&[
            ("Keyboard _Shortcut…", "app.shortcut"),
            ("_Preferences…", "app.preferences"),
            ("_Quit", "app.quit"),
        ]);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Menu (F10)")
            .primary(true)
            .menu_model(&menu)
            .css_classes(["flat"])
            .build();
        bar.append(&search);
        bar.append(&menu_button);
        // The Tab key changes the filter, so the buttons need no focus.
        let filters = adw::ToggleGroup::builder()
            .can_focus(false)
            .halign(gtk::Align::Start)
            .margin_start(8)
            .margin_bottom(4)
            .css_classes(["filters", "flat"])
            .build();
        for (_, name, label) in FILTERS {
            filters.add(adw::Toggle::builder().name(name).label(label).build());
        }
        let banner = adw::Banner::new("");

        let entries = gio::ListStore::new::<BoxedAnyObject>();
        let listed = gtk::SliceListModel::new(Some(entries.clone()), 0, FIRST_ROWS);
        let selection = gtk::MultiSelection::new(Some(sectioned(&listed)));
        let list = gtk::ListView::builder()
            .model(&selection)
            .header_factory(&header_factory())
            .css_classes(["clipboard-list"])
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        let empty = adw::StatusPage::builder().css_classes(["compact"]).build();
        let pages = gtk::Stack::builder().vexpand(true).build();
        pages.add_named(&scroller, Some("list"));
        pages.add_named(&empty, Some("empty"));
        let rows = Rows::default();
        let thumbnails = Thumbnails::new(&scroller, &rows);
        let footer = Footer::new();

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        // Lets the window be moved without a title bar.
        content.append(&gtk::WindowHandle::builder().child(&bar).build());
        content.append(&filters);
        content.append(&banner);
        // Messages appear above the footer.
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&pages));
        content.append(&toasts);
        content.append(&footer.pages);
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Pakarppu")
            .default_width(WIDTH)
            .default_height(height())
            // A fixed-size window would show dialogs as separate windows. They
            // would take the focus, which closes the popup.
            .width_request(360)
            .height_request(360)
            .hide_on_close(true)
            .content(&content)
            .build();

        window.add_css_class("clipboard");

        let popup = Rc::new(Self {
            window,
            search,
            filters,
            banner,
            toasts,
            pages,
            empty,
            scroller,
            list,
            entries,
            listed,
            growing: Cell::default(),
            selection,
            rows,
            thumbnails,
            footer,
            engine,
            companion: Companion::new(app),
            reload: Cell::new(0),
            shown: RefCell::default(),
            deleted: Cell::default(),
            messages: RefCell::default(),
            editing: Cell::default(),
            focus_lost: Cell::default(),
            opening: RefCell::default(),
            picked: RefCell::default(),
        });
        popup.connect();
        popup
    }

    /// `token` proves to the desktop that a key press asked for the window.
    pub fn toggle(self: &Rc<Self>, token: Option<&str>) {
        let just_closed = self
            .focus_lost
            .take()
            .is_some_and(|at| at.elapsed() < TOGGLE_GRACE);
        if self.window.is_visible() && self.editing.get() {
            self.window.present();
        } else if self.window.is_visible() {
            self.hide();
        } else if !just_closed {
            if let Some(token) = token {
                self.window.set_startup_id(token);
            }
            self.show();
        }
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    /// Runs `callback` before the popup appears.
    pub fn connect_opening(&self, callback: impl Fn() + 'static) {
        self.opening.replace(Some(Box::new(callback)));
    }

    /// Runs `callback` after the user picked an entry and the popup closed.
    pub fn connect_picked(&self, callback: impl Fn() + 'static) {
        self.picked.replace(Some(Box::new(callback)));
    }

    pub fn set_banner(&self, content: Option<&Banner>) {
        if let Some(content) = content {
            self.banner.set_title(&content.text);
            let (label, action) = content.button.unzip();
            self.banner.set_button_label(label);
            self.banner.set_action_name(action);
        }
        self.banner.set_revealed(content.is_some());
    }

    /// Tells whether picking an entry also pastes it.
    pub fn set_pastes(&self, pastes: bool) {
        self.footer
            .paste
            .set_text(if pastes { "Paste" } else { "Copy" });
    }

    /// Shows a message now, or once at the next opening when nobody would see
    /// it.
    pub fn notify(&self, message: &str) {
        if self.window.is_visible() {
            self.toasts.add_toast(adw::Toast::new(message));
        } else {
            let mut messages = self.messages.borrow_mut();
            if !messages.iter().any(|m| m == message) {
                messages.push(message.to_owned());
            }
        }
    }

    /// Shows a dialog in the popup and returns the chosen response.
    pub async fn ask(self: &Rc<Self>, dialog: adw::AlertDialog) -> String {
        if !self.window.is_visible() {
            self.load_and_present().await;
        }
        dialog.choose_future(Some(&self.window)).await.into()
    }

    pub fn show_with_message(self: &Rc<Self>, message: &str) {
        self.show();
        self.toasts.dismiss_all();
        self.toasts.add_toast(adw::Toast::new(message));
    }

    fn finish_pick(self: &Rc<Self>, pick: Pick) {
        // The previous window has the focus again before anything is pasted.
        self.hide();
        if pick == Pick::Copy {
            return;
        }
        if let Some(callback) = &*self.picked.borrow() {
            callback();
        }
    }

    /// Opens the popup once its content is ready, so old entries never flash.
    pub fn show(self: &Rc<Self>) {
        if self.window.is_visible() {
            self.window.present();
            return;
        }
        let popup = Rc::clone(self);
        glib::spawn_future_local(async move { popup.load_and_present().await });
    }

    async fn load_and_present(self: &Rc<Self>) {
        self.search.set_text("");
        self.filters.set_active_name(Some("all"));
        if let Some(callback) = &*self.opening.borrow() {
            callback();
        }
        if !self.refresh(Select::Recent).await {
            // Another call is already opening the popup.
            return;
        }
        self.companion.prepare().await;
        self.window.present();
        self.focus_list();
        // The frames that `refresh` waited for can pass before the window is
        // shown, and the list then stays where it was when it was closed.
        self.scroll_after_layout(0.0);
        for message in self.messages.take() {
            self.toasts.add_toast(adw::Toast::new(&message));
        }
    }

    pub fn history_changed(self: &Rc<Self>) {
        if self.window.is_visible() {
            self.start_refresh(Select::Current);
        }
    }

    fn hide(self: &Rc<Self>) {
        if let Some(dialog) = self.window.visible_dialog() {
            dialog.force_close();
        }
        let was_visible = self.window.is_visible();
        // Otherwise the next opening shows the old position for a moment.
        self.scroller.vadjustment().set_value(0.0);
        self.window.set_visible(false);
        // Frees the images, and lets the next opening start afresh.
        self.reload.set(self.reload.get() + 1);
        self.shown.replace(None);
        self.entries.remove_all();
        self.listed.set_size(FIRST_ROWS);
        self.thumbnails.schedule();
        if was_visible {
            glib::timeout_add_local_once(
                RELEASE_DELAY,
                clone!(
                    #[weak(rename_to = popup)]
                    self,
                    move || {
                        if !popup.window.is_visible() {
                            memory::release();
                        }
                    }
                ),
            );
        }
    }

    fn connect(self: &Rc<Self>) {
        self.list.set_factory(Some(&self.row_factory()));
        self.list.connect_activate(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_, position| popup.restore_listed(Some(position), Pick::Paste)
        ));

        // Typing anywhere in the popup searches.
        self.search.set_key_capture_widget(Some(&self.window));
        self.search.connect_search_started(|search| {
            search.grab_focus();
        });
        self.search.connect_search_changed(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_| {
                popup.search_again();
            }
        ));
        self.filters.connect_active_name_notify(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_| popup.search_again()
        ));
        self.search.connect_activate(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_| popup.restore_listed(None, Pick::Paste)
        ));
        let clear = gio::SimpleAction::new("clear", None);
        clear.connect_activate(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_, _| popup.confirm_clear()
        ));
        self.window.add_action(&clear);
        let scrolled = clone!(
            #[weak(rename_to = popup)]
            self,
            move |_: &gtk::Adjustment| popup.grow_when_near_end()
        );
        let position = self.scroller.vadjustment();
        position.connect_value_changed(scrolled.clone());
        position.connect_changed(scrolled);
        self.selection.connect_selection_changed(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_, _, _| popup.update_footer()
        ));
        self.footer.pin.connect_clicked(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_| popup.toggle_pin(&popup.selected())
        ));
        self.footer.delete.connect_clicked(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_| popup.delete(&popup.selected())
        ));

        let style = adw::StyleManager::default();
        self.apply_theme(&style);
        style.connect_dark_notify(clone!(
            #[weak(rename_to = popup)]
            self,
            move |style| popup.apply_theme(style)
        ));

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = popup)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, state| popup.key_pressed(key, code, state)
        ));
        self.window.add_controller(keys);

        // Like a menu, the popup goes away when another window gets focus.
        self.window.connect_is_active_notify(clone!(
            #[weak(rename_to = popup)]
            self,
            move |window| {
                if !window.is_active() {
                    popup.focus_left();
                }
            }
        ));
    }

    fn apply_theme(&self, style: &adw::StyleManager) {
        if style.is_dark() {
            self.window.add_css_class("dark");
        } else {
            self.window.remove_css_class("dark");
        }
    }

    fn focus_left(self: &Rc<Self>) {
        if self.editing.get() {
            return;
        }
        // The popup's own menus take the focus too. Decide once they close.
        if let Some(menu) = open_popover(self.window.upcast_ref()) {
            let handler = Rc::new(Cell::new(None));
            let once = Rc::clone(&handler);
            let id = menu.connect_closed(clone!(
                #[weak(rename_to = popup)]
                self,
                move |menu| {
                    if let Some(id) = once.take() {
                        menu.disconnect(id);
                    }
                    glib::timeout_add_local_once(
                        FOCUS_RETURN_DELAY,
                        clone!(
                            #[weak]
                            popup,
                            move || {
                                if !popup.window.is_active() {
                                    popup.focus_left();
                                }
                            }
                        ),
                    );
                }
            ));
            handler.set(Some(id));
            return;
        }
        if self.window.is_visible() {
            self.focus_lost.set(Some(Instant::now()));
        }
        self.hide();
    }

    fn key_pressed(
        self: &Rc<Self>,
        key: gdk::Key,
        code: u32,
        state: gdk::ModifierType,
    ) -> glib::Propagation {
        if self.window.visible_dialog().is_some()
            || open_popover(self.window.upcast_ref()).is_some()
        {
            return glib::Propagation::Proceed;
        }
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
        let searching = self.search.has_focus() || self.search.focus_child().is_some();
        let has_text = !self.search.text().is_empty();
        let at_end = self.search.position() == self.search.text().chars().count() as i32
            && self.search.selection_bounds().is_none();
        match key.to_lower() {
            gdk::Key::Escape => self.hide(),
            gdk::Key::f if ctrl => {
                self.search.grab_focus();
            }
            gdk::Key::p if ctrl => self.toggle_pin(&self.selected()),
            gdk::Key::e if ctrl => self.edit(&self.selected()),
            gdk::Key::a if ctrl && !(searching && has_text) => {
                self.list_all();
                self.focus_list();
                self.selection.select_all();
            }
            gdk::Key::c if ctrl && !searching => self.restore_listed(None, Pick::Copy),
            gdk::Key::z if ctrl && self.deleted.get().is_some() => {
                if let Some(trash) = self.deleted.take() {
                    self.undo_delete(trash);
                }
            }
            // While editing a search, Delete edits the text if there is any
            // after the cursor.
            gdk::Key::Delete if !searching || at_end => self.delete(&self.selected()),
            gdk::Key::Down | gdk::Key::KP_Down if searching => {
                let next = self.selected().first().map_or(0, |p| p + 1);
                self.list.grab_focus();
                self.select(&[next], true);
            }
            gdk::Key::Up | gdk::Key::KP_Up if !searching && !shift && !ctrl => {
                // The search is above the first entry.
                if self.selected() != [0] {
                    return glib::Propagation::Proceed;
                }
                self.search.grab_focus();
                self.search.set_position(-1);
            }
            gdk::Key::End | gdk::Key::KP_End if !searching => {
                // GTK then moves to the last row of the list. It does not know
                // the height of new rows yet, so it can stop too early.
                if self.listed.size() < self.entries.n_items() {
                    self.list_all();
                    self.after_layout(|popup| {
                        if let Some(last) = popup.selection.n_items().checked_sub(1) {
                            popup.list.scroll_to(last, gtk::ListScrollFlags::NONE, None);
                        }
                    });
                }
                return glib::Propagation::Proceed;
            }
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab if !ctrl => {
                let count = self.filters.n_toggles();
                let step = if shift { count - 1 } else { 1 };
                self.filters
                    .set_active((self.filters.active() + step) % count);
            }
            gdk::Key::space if !searching => self.enlarge(&self.selected()),
            gdk::Key::Return | gdk::Key::KP_Enter if shift => {
                self.restore_listed(None, Pick::PastePlain);
            }
            _ => {
                let Some(position) = digit(key, code).filter(|_| ctrl) else {
                    return glib::Propagation::Proceed;
                };
                self.restore_listed(Some(position), Pick::Paste);
            }
        }
        glib::Propagation::Stop
    }

    // --- List ---------------------------------------------------------------

    fn row_factory(self: &Rc<Self>) -> gtk::SignalListItemFactory {
        let factory = gtk::SignalListItemFactory::new();
        let rows = Rc::clone(&self.rows);
        factory.connect_setup(clone!(
            #[weak(rename_to = popup)]
            self,
            #[strong]
            rows,
            move |_, item| {
                let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let row = Row::new();
                row.pin.connect_clicked(clone!(
                    #[weak]
                    popup,
                    #[weak]
                    item,
                    move |_| popup.toggle_pin(&[item.position()])
                ));
                row.delete.connect_clicked(clone!(
                    #[weak]
                    popup,
                    #[weak]
                    item,
                    move |_| popup.delete(&[item.position()])
                ));
                row.open.connect_clicked(clone!(
                    #[weak]
                    popup,
                    #[weak]
                    item,
                    move |_| {
                        // Each of them ignores the other kinds of entries.
                        popup.enlarge(&[item.position()]);
                        popup.edit(&[item.position()]);
                    }
                ));
                // GTK's own single-click mode also selects rows on hover, so
                // Delete could hit the row under a resting pointer.
                let click = gtk::GestureClick::new();
                click.connect_released(clone!(
                    #[weak]
                    popup,
                    #[weak]
                    item,
                    move |click, _, _, _| {
                        // With these keys, GTK selects several entries.
                        let several =
                            gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK;
                        if !click.current_event_state().intersects(several) {
                            popup.restore(item.position(), Pick::Paste);
                        }
                    }
                ));
                let weak_rows = Rc::downgrade(&popup.rows);
                item.connect_position_notify(move |item| {
                    if let Some(rows) = weak_rows.upgrade()
                        && let Ok(rows) = rows.try_borrow()
                        && let Some((_, row)) = rows.iter().find(|(i, _)| i == item)
                    {
                        row.show_number(item.position());
                    }
                });
                row.root.add_controller(click);
                item.set_child(Some(&row.root));
                rows.borrow_mut().push((item.clone(), row));
            }
        ));
        factory.connect_bind(clone!(
            #[strong]
            rows,
            #[strong(rename_to = thumbnails)]
            self.thumbnails,
            move |_, item| {
                let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let Some(content) = item.item().and_downcast::<BoxedAnyObject>() else {
                    return;
                };
                let content = content.borrow::<Item>();
                if let Some((_, row)) = rows.borrow().iter().find(|(i, _)| i == item) {
                    row.show(&content);
                    row.show_number(item.position());
                }
                item.set_accessible_label(&content.entry.preview);
                if content.entry.image.is_some() {
                    thumbnails.schedule();
                }
            }
        ));
        factory.connect_teardown(move |_, item| {
            rows.borrow_mut().retain(|(i, _)| i != item);
        });
        factory
    }

    fn start_refresh(self: &Rc<Self>, select: Select) {
        let popup = Rc::clone(self);
        glib::spawn_future_local(async move { popup.refresh(select).await });
    }

    /// Reloads the list for a changed search or filter.
    fn search_again(self: &Rc<Self>) {
        // Opening the popup resets both and loads the list on its own.
        if self.window.is_visible() && self.shown.borrow().as_ref() != Some(&self.wanted()) {
            let searching = !self.search.text().trim().is_empty();
            self.start_refresh(if searching {
                Select::First
            } else {
                Select::Recent
            });
        }
    }

    /// The search and filter the user has entered.
    fn wanted(&self) -> (String, Filter) {
        let (filter, ..) = FILTERS
            .get(self.filters.active() as usize)
            .unwrap_or(&FILTERS[0]);
        (self.search.text().trim().to_owned(), *filter)
    }

    /// Returns false when a newer reload took over.
    async fn refresh(self: &Rc<Self>, select: Select) -> bool {
        let ticket = self.reload.get() + 1;
        self.reload.set(ticket);
        let wanted = self.wanted();
        let (search, filter) = wanted.clone();
        let result = self
            .in_background(move |engine| engine.list(&search, filter, MAX_SHOWN))
            .await;
        if self.reload.get() != ticket {
            return false;
        }
        let Some(entries) = result else { return true };
        let new = items(entries, &wanted.0);

        // Keys must keep working when the focused row goes away.
        let had_focus = self.list.focus_child().is_some()
            || gtk::prelude::GtkWindowExt::focus(&self.window).is_none();
        let scrolled = self.scroller.vadjustment().value();
        let positions = match select {
            Select::First => vec![0],
            Select::Recent => {
                let newest = new.iter().enumerate();
                let newest = newest.max_by_key(|(_, i)| i.entry.last_used_at);
                vec![newest.map_or(0, |(p, _)| p as u32)]
            }
            Select::Current => {
                let old = self.selected();
                let ids = self.ids(&old);
                let kept: Vec<u32> = (0..)
                    .zip(&new)
                    .filter(|(_, item)| ids.contains(&item.entry.id))
                    .map(|(position, _)| position)
                    .collect();
                if kept.is_empty() {
                    vec![old.first().copied().unwrap_or(0)]
                } else {
                    kept
                }
            }
        };
        // The selected entries must be in the list, with some more below.
        let last = positions.last().copied().unwrap_or(0);
        let size = last.saturating_add(FIRST_ROWS);
        self.listed.set_size(match select {
            Select::First | Select::Recent => size,
            Select::Current => size.max(self.listed.size()),
        });
        let old: Vec<Item> = self
            .entries
            .iter::<BoxedAnyObject>()
            .filter_map(|o| Some(o.ok()?.borrow::<Item>().clone()))
            .collect();
        let (removed, added) = difference(&old, &new);
        let added: Vec<_> = new[added]
            .iter()
            .cloned()
            .map(BoxedAnyObject::new)
            .collect();
        if !removed.is_empty() || !added.is_empty() {
            self.entries
                .splice(removed.start as u32, removed.len() as u32, &added);
        }
        self.update_times();
        self.shown.replace(Some(wanted.clone()));

        if new.is_empty() {
            self.show_empty(!wanted.0.is_empty(), wanted.1);
            return true;
        }
        self.pages.set_visible_child_name("list");
        self.select(&positions, had_focus);
        // Replacing the entries moves the list slightly. Put it back, so that
        // the next click lands on the row the user is looking at.
        self.scroll_after_layout(match select {
            Select::First | Select::Recent => 0.0,
            Select::Current => scrolled,
        });
        self.thumbnails.schedule();
        true
    }

    fn list_all(&self) {
        self.listed.set_size(self.entries.n_items().max(FIRST_ROWS));
    }

    /// Lists more entries before the user reaches the last one.
    fn grow_when_near_end(self: &Rc<Self>) {
        if self.listed.size() >= self.entries.n_items() || self.growing.replace(true) {
            return;
        }
        // This can be called while GTK lays out the rows, which is no time to
        // change them.
        glib::idle_add_local_once(clone!(
            #[weak(rename_to = popup)]
            self,
            move || {
                popup.growing.set(false);
                let position = popup.scroller.vadjustment();
                let below = position.upper() - position.value() - position.page_size();
                let size = popup.listed.size();
                if below < 2.0 * position.page_size() && size < popup.entries.n_items() {
                    popup.listed.set_size(size.saturating_mul(2));
                }
            }
        ));
    }

    /// Rows that stay in the list also get older.
    fn update_times(&self) {
        let now = glib::real_time() / 1000;
        for (item, row) in self.rows.borrow().iter() {
            if let Some(content) = item.item().and_downcast::<BoxedAnyObject>() {
                row.show_time(&content.borrow::<Item>(), now);
            }
        }
    }

    fn show_empty(&self, searched: bool, filter: Filter) {
        let (icon, title, text) = match filter {
            _ if searched => (
                "edit-find-symbolic",
                "No Matches",
                "Try fewer letters or another filter",
            ),
            Filter::All => (
                "edit-paste-symbolic",
                "Nothing Copied Yet",
                "What you copy will appear here",
            ),
            Filter::Text => (
                "text-x-generic-symbolic",
                "No Text",
                "Copied text will appear here",
            ),
            Filter::Images => (
                "image-x-generic-symbolic",
                "No Images",
                "Copied pictures and screenshots will appear here",
            ),
            Filter::Links => (
                "insert-link-symbolic",
                "No Links",
                "Copied web addresses will appear here",
            ),
            Filter::Files => (
                "folder-symbolic",
                "No Files",
                "Copied files and paths will appear here",
            ),
            Filter::Code => (
                "utilities-terminal-symbolic",
                "No Code",
                "Copied code and commands will appear here",
            ),
        };
        self.empty.set_icon_name(Some(icon));
        self.empty.set_title(title);
        self.empty.set_description(Some(text));
        self.pages.set_visible_child_name("empty");
        self.update_footer();
    }

    /// Positions of the selected entries, from the top.
    fn selected(&self) -> Vec<u32> {
        let selected = self.selection.selection();
        (0..selected.size())
            .map(|n| selected.nth(n as u32))
            .collect()
    }

    fn ids(&self, positions: &[u32]) -> Vec<i64> {
        let entries = positions.iter().filter_map(|p| self.entry(*p));
        entries.map(|e| e.id).collect()
    }

    fn update_footer(&self) {
        let count = self.selection.selection().size();
        self.footer.selected.set_text(&format!("{count} selected"));
        self.footer
            .pages
            .set_visible_child_name(if count > 1 { "several" } else { "keys" });
    }

    /// Selects entries and scrolls to the first of them.
    fn select(&self, positions: &[u32], focus: bool) {
        let Some(last) = self.selection.n_items().checked_sub(1) else {
            return;
        };
        let Some((first, others)) = positions.split_first() else {
            return;
        };
        let mut flags = gtk::ListScrollFlags::SELECT;
        if focus {
            flags |= gtk::ListScrollFlags::FOCUS;
        }
        self.list.scroll_to((*first).min(last), flags, None);
        for position in others {
            self.selection.select_item(*position, false);
        }
        self.update_footer();
    }

    /// Scrolls to `value` once new rows have their final size, then as far as
    /// needed to show the selected entry.
    fn scroll_after_layout(self: &Rc<Self>, value: f64) {
        self.after_layout(move |popup| {
            let selected = popup.selected().first().copied().unwrap_or(0);
            // Scrolling to the first entry would hide its heading.
            popup
                .scroller
                .vadjustment()
                .set_value(if selected == 0 { 0.0 } else { value });
            if selected != 0 && selected < popup.selection.n_items() {
                popup
                    .list
                    .scroll_to(selected, gtk::ListScrollFlags::NONE, None);
            }
        });
    }

    /// Runs `work` once new rows have their final size.
    fn after_layout(self: &Rc<Self>, work: impl Fn(&Rc<Self>) + 'static) {
        // The second frame is the first one after the rows are laid out.
        let first_frame = Cell::new(true);
        self.scroller.add_tick_callback(clone!(
            #[weak(rename_to = popup)]
            self,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move |_, _| {
                if first_frame.replace(false) {
                    return glib::ControlFlow::Continue;
                }
                work(&popup);
                glib::ControlFlow::Break
            }
        ));
    }

    fn focus_list(&self) {
        if self.selection.n_items() == 0 {
            self.search.grab_focus();
        } else {
            let selected = self.selected();
            self.list.grab_focus();
            self.select(&selected, true);
        }
    }

    fn entry(&self, position: u32) -> Option<Entry> {
        let item = self.selection.item(position)?;
        let item = item.downcast_ref::<BoxedAnyObject>()?.borrow::<Item>();
        Some(item.entry.clone())
    }

    // --- Actions ------------------------------------------------------------

    fn restore(self: &Rc<Self>, position: u32, pick: Pick) {
        if let Some(entry) = self.entry(position) {
            self.restore_entry(entry.id, pick);
        }
    }

    fn restore_entry(self: &Rc<Self>, id: i64, pick: Pick) {
        self.run(
            move |engine| engine.restore(id, pick == Pick::PastePlain),
            move |popup, ()| popup.finish_pick(pick),
        );
    }

    /// Picks an entry by its position, or the selected one. A key can arrive
    /// before the results of a changed search or filter do. Then this looks the
    /// entry up again instead of trusting the list.
    fn restore_listed(self: &Rc<Self>, position: Option<u32>, pick: Pick) {
        let wanted = self.wanted();
        if self.shown.borrow().as_ref() == Some(&wanted) {
            match (position, &self.selected()[..]) {
                (Some(position), _) | (None, &[position]) => self.restore(position, pick),
                _ => {}
            }
            return;
        }
        let (search, filter) = wanted;
        self.run(
            move |engine| {
                let mut entries = engine.list(&search, filter, MAX_SHOWN)?.into_iter();
                let entry = match position {
                    Some(position) => entries.nth(position as usize),
                    // What `search_again` is about to select.
                    None if search.is_empty() => entries.max_by_key(|e| e.last_used_at),
                    None => entries.next(),
                };
                let Some(entry) = entry else {
                    return Ok(false);
                };
                let plain = pick == Pick::PastePlain;
                engine.restore(entry.id, plain).map(|()| true)
            },
            move |popup, restored| {
                if restored {
                    popup.finish_pick(pick);
                }
            },
        );
    }

    /// Pins entries, or unpins them if all of them are pinned.
    fn toggle_pin(self: &Rc<Self>, positions: &[u32]) {
        let entries: Vec<Entry> = positions.iter().filter_map(|p| self.entry(*p)).collect();
        if entries.is_empty() {
            return;
        }
        let pin = entries.iter().any(|e| !e.pinned);
        let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
        self.run(
            move |engine| engine.set_pinned(&ids, pin),
            |popup, ()| popup.start_refresh(Select::Current),
        );
    }

    fn delete(self: &Rc<Self>, positions: &[u32]) {
        let ids = self.ids(positions);
        if ids.is_empty() {
            return;
        }
        let text = match ids.len() {
            1 => "Item deleted".to_owned(),
            count => format!("{count} items deleted"),
        };
        self.run(
            move |engine| engine.trash(&ids),
            move |popup, trash| {
                // Otherwise an earlier deletion hid them and can be undone.
                if let Some(trash) = trash {
                    popup.offer_undo(&text, trash);
                }
            },
        );
    }

    fn offer_undo(self: &Rc<Self>, text: &str, trash: i64) {
        self.deleted.set(Some(trash));
        let toast = adw::Toast::builder()
            .title(text)
            .button_label("Undo")
            .timeout(UNDO_SECONDS)
            .build();
        toast.connect_button_clicked(clone!(
            #[weak(rename_to = popup)]
            self,
            move |_| popup.undo_delete(trash)
        ));
        self.toasts.dismiss_all();
        self.toasts.add_toast(toast.clone());
        // Also runs when the popup is closed meanwhile.
        glib::timeout_add_seconds_local_once(
            UNDO_SECONDS,
            clone!(
                #[weak(rename_to = popup)]
                self,
                move || {
                    // The pointer over a message keeps it open.
                    toast.dismiss();
                    if popup.deleted.get() == Some(trash) {
                        popup.deleted.set(None);
                    }
                    popup.run(move |engine| engine.empty_trash(Some(trash)), |_, ()| {});
                }
            ),
        );
        self.start_refresh(Select::Current);
    }

    fn undo_delete(self: &Rc<Self>, trash: i64) {
        self.deleted.set(None);
        self.toasts.dismiss_all();
        self.run(
            move |engine| engine.undo_trash(trash),
            |popup, ()| popup.start_refresh(Select::Current),
        );
    }

    /// Shows an image in a larger size.
    fn enlarge(self: &Rc<Self>, positions: &[u32]) {
        let [position] = *positions else { return };
        let Some(entry) = self.entry(position).filter(|e| e.kind == EntryKind::Image) else {
            return;
        };
        if entry.image.as_ref().is_none_or(|i| i.thumbnail.is_none()) {
            return self.notify("This picture is too large to show, but can be pasted");
        }
        let id = entry.id;
        let details = details(&entry, glib::real_time() / 1000).join(" · ");
        let show = preview::open(
            &self.window,
            &details,
            clone!(
                #[weak(rename_to = popup)]
                self,
                // Its position changes when something else is copied meanwhile.
                move || popup.restore_entry(id, Pick::Paste)
            ),
        );
        let popup = Rc::clone(self);
        glib::spawn_future_local(async move {
            let load = move |engine: &Engine| engine.picture(id, PREVIEW_PIXELS);
            show(popup.in_background(load).await);
        });
    }

    fn edit(self: &Rc<Self>, positions: &[u32]) {
        let [position] = *positions else { return };
        let Some(entry) = self.entry(position).filter(|e| e.kind == EntryKind::Text) else {
            return;
        };
        let id = entry.id;
        self.run(
            move |engine| engine.text(id),
            move |popup, text| match text {
                Some(text) => popup.open_editor(id, &text),
                None => popup.notify("Only plain text of up to 1 MB can be edited"),
            },
        );
    }

    fn open_editor(self: &Rc<Self>, id: i64, text: &str) {
        if !self.window.is_visible() {
            return;
        }
        self.editing.set(true);
        editor::open(
            &self.window,
            text,
            {
                let popup = Rc::downgrade(self);
                move |text| {
                    let popup = popup.clone();
                    async move {
                        let Some(popup) = popup.upgrade() else {
                            return false;
                        };
                        let save = move |engine: &Engine| engine.replace_text(id, &text);
                        popup.in_background(save).await.is_some()
                    }
                }
            },
            clone!(
                #[weak(rename_to = popup)]
                self,
                move |saved| {
                    popup.editing.set(false);
                    // The focus may have gone elsewhere during the editing.
                    if !popup.window.is_active() {
                        popup.focus_left();
                    }
                    if saved {
                        // An earlier attempt may have failed.
                        popup.toasts.dismiss_all();
                        popup.notify("Saved and copied");
                        if popup.window.is_visible() {
                            popup.start_refresh(Select::Recent);
                        }
                    }
                }
            ),
        );
    }

    fn confirm_clear(self: &Rc<Self>) {
        let dialog = adw::AlertDialog::new(
            Some("Clear History?"),
            Some("Pinned items are kept. This cannot be undone."),
        );
        dialog.add_responses(&[("cancel", "Cancel"), ("clear", "Clear")]);
        dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        dialog.connect_response(
            Some("clear"),
            clone!(
                #[weak(rename_to = popup)]
                self,
                move |_, _| popup.run(
                    |engine| engine.clear(true).map(drop),
                    |popup, ()| popup.start_refresh(Select::First),
                )
            ),
        );
        dialog.present(Some(&self.window));
    }

    /// Runs an engine call and, if it succeeds, `then`.
    fn run<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl FnOnce(&Engine) -> Result<T, EngineError> + Send + 'static,
        then: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        let popup = Rc::clone(self);
        glib::spawn_future_local(async move {
            if let Some(value) = popup.in_background(work).await {
                then(&popup, value);
            }
        });
    }

    /// Runs an engine call away from the UI thread. Failures are shown to the
    /// user and returned as `None`.
    async fn in_background<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Engine) -> Result<T, EngineError> + Send + 'static,
    ) -> Option<T> {
        let engine = Arc::clone(&self.engine);
        match gio::spawn_blocking(move || work(&engine)).await {
            Ok(Ok(value)) => return Some(value),
            Ok(Err(error)) => error!(%error, "clipboard action failed"),
            Err(_) => error!("clipboard action panicked"),
        }
        self.notify("Something went wrong. Please try again.");
        None
    }
}

/// Finds an open menu anywhere below `widget`.
fn open_popover(widget: &gtk::Widget) -> Option<gtk::Popover> {
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(popover) = current.downcast_ref::<gtk::Popover>()
            && popover.is_mapped()
        {
            return Some(popover.clone());
        }
        if let Some(found) = open_popover(&current) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

/// Adds what the rows need. Entries come pinned first, then newest first.
fn items(entries: Vec<Entry>, search: &str) -> Vec<Item> {
    let query = Rc::new(Query::new(search));
    let days = time::day_starts().unwrap_or_default();
    let group = |entry: &Entry| {
        if !query.is_empty() {
            Group::Results
        } else if entry.pinned {
            Group::Pinned
        } else {
            time::group(entry.last_used_at, days)
        }
    };
    let entries = entries.into_iter();
    entries
        .map(|entry| Item {
            group: group(&entry),
            entry,
            query: Rc::clone(&query),
        })
        .collect()
}

/// The position chosen with a number key. The key code covers layouts where
/// digits need Shift.
fn digit(key: gdk::Key, code: u32) -> Option<u32> {
    const FIRST_KEY: u32 = 10;
    let typed = key.to_unicode().and_then(|c| c.to_digit(10));
    let position = match typed {
        Some(digit) => digit.checked_sub(1)?,
        None => code.checked_sub(FIRST_KEY)?,
    };
    (position < NUMBERED).then_some(position)
}

/// At most three quarters of the smallest screen.
fn height() -> i32 {
    let monitors = gdk::Display::default().map(|d| d.monitors());
    let heights = monitors
        .iter()
        .flat_map(|m| m.iter::<gdk::Monitor>().flatten())
        .map(|m| m.geometry().height() * 3 / 4);
    heights.min().unwrap_or(MAX_HEIGHT).clamp(360, MAX_HEIGHT)
}

impl Footer {
    fn new() -> Self {
        let line = || {
            gtk::Box::builder()
                .spacing(6)
                .css_classes(["footer"])
                .build()
        };
        let keys = line();
        let hint = |key: &str, text: &str| {
            let key = gtk::Label::builder()
                .label(key)
                .css_classes(["key"])
                .valign(gtk::Align::Center)
                .build();
            let text = gtk::Label::builder().label(text).margin_end(8).build();
            keys.append(&key);
            keys.append(&text);
            text
        };
        let paste = hint("Enter", "Copy");
        hint("Ctrl 1–9", "Quick pick");
        hint("Tab", "Filter");
        hint("Ctrl P", "Pin");
        hint("Del", "Delete");

        let several = line();
        let selected = gtk::Label::builder().xalign(0.0).hexpand(true).build();
        let button = |label: &str| {
            gtk::Button::builder()
                .label(label)
                .valign(gtk::Align::Center)
                .focusable(false)
                .css_classes(["flat"])
                .build()
        };
        let (pin, delete) = (button("Pin or Unpin"), button("Delete"));
        several.append(&selected);
        several.append(&pin);
        several.append(&delete);

        let pages = gtk::Stack::new();
        pages.add_named(&keys, Some("keys"));
        pages.add_named(&several, Some("several"));
        Self {
            pages,
            paste,
            selected,
            pin,
            delete,
        }
    }
}

/// Splits the list into its groups.
fn sectioned(entries: &gtk::SliceListModel) -> gtk::SortListModel {
    let by_group = gtk::CustomSorter::new(|a, b| {
        let group = |o: &glib::Object| {
            o.downcast_ref::<BoxedAnyObject>()
                .map(|o| o.borrow::<Item>().group)
        };
        group(a).cmp(&group(b)).into()
    });
    gtk::SortListModel::builder()
        .model(entries)
        .section_sorter(&by_group)
        .build()
}

fn header_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, header| {
        if let Some(header) = header.downcast_ref::<gtk::ListHeader>() {
            let label = gtk::Label::builder()
                .xalign(0.0)
                .css_classes(["caption-heading", "dim-label"])
                .build();
            header.set_child(Some(&label));
        }
    });
    factory.connect_bind(|_, header| {
        let Some(header) = header.downcast_ref::<gtk::ListHeader>() else {
            return;
        };
        let item = header.item().and_downcast::<BoxedAnyObject>();
        if let Some(label) = header.child().and_downcast::<gtk::Label>()
            && let Some(item) = item
        {
            label.set_text(item.borrow::<Item>().group.title());
        }
    });
    factory
}

fn load_style() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}
