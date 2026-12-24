//! Loads thumbnails for the rows on screen only. GTK keeps up to 200 rows
//! ready, and decoding all of their images would block the popup.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
};

use gtk::{gdk, gio, glib, prelude::*};

use super::row::Row;

/// Row widgets by list item, which GTK keeps for the life of the row.
pub type Rows = Rc<RefCell<Vec<(gtk::ListItem, Row)>>>;

pub struct Thumbnails {
    scroller: gtk::ScrolledWindow,
    rows: Rows,
    /// Images on or near the screen. `None` while one is being loaded.
    loaded: RefCell<HashMap<PathBuf, Option<gdk::Texture>>>,
    scheduled: Cell<bool>,
}

impl Thumbnails {
    pub fn new(scroller: &gtk::ScrolledWindow, rows: &Rows) -> Rc<Self> {
        let this = Rc::new(Self {
            scroller: scroller.clone(),
            rows: Rc::clone(rows),
            loaded: RefCell::default(),
            scheduled: Cell::default(),
        });
        let update = glib::clone!(
            #[weak]
            this,
            move |_: &gtk::Adjustment| this.schedule()
        );
        scroller.vadjustment().connect_value_changed(update.clone());
        scroller.vadjustment().connect_changed(update);
        this
    }

    /// Updates the images once the rows are at their places.
    pub fn schedule(self: &Rc<Self>) {
        if !self.scheduled.replace(true) {
            let this = Rc::clone(self);
            glib::idle_add_local_once(move || {
                this.scheduled.set(false);
                this.update();
            });
        }
    }

    fn update(self: &Rc<Self>) {
        let mut near = Vec::new();
        for (_, row) in self.rows.borrow().iter() {
            let Some(path) = row.thumbnail() else {
                continue;
            };
            if !self.is_near(row) {
                row.set_texture(None);
                continue;
            }
            let texture = self.loaded.borrow().get(&path).cloned();
            match texture {
                Some(texture) => row.set_texture(texture.as_ref()),
                None => self.load(path.clone()),
            }
            near.push(path);
        }
        self.loaded
            .borrow_mut()
            .retain(|path, _| near.contains(path));
    }

    /// Whether a row is on screen or less than one page away.
    fn is_near(&self, row: &Row) -> bool {
        let page = self.scroller.height() as f32;
        row.root.is_mapped()
            && row
                .root
                .compute_bounds(&self.scroller)
                .is_some_and(|b| b.y() + b.height() > -page && b.y() < 2.0 * page)
    }

    fn load(self: &Rc<Self>, path: PathBuf) {
        self.loaded.borrow_mut().insert(path.clone(), None);
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            let file = path.clone();
            let texture = gio::spawn_blocking(move || gdk::Texture::from_filename(file)).await;
            let Ok(Ok(texture)) = texture else { return };
            // The row may have been scrolled away meanwhile.
            if let Some(slot) = this.loaded.borrow_mut().get_mut(&path) {
                *slot = Some(texture);
                this.schedule();
            }
        });
    }
}
