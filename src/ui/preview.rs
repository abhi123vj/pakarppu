//! A larger view of a copied image.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};
use pakarppu::history::Picture;

/// Opens the preview. `pick` runs when the user chooses the image. The
/// returned function shows the image once it is decoded, or an error.
pub fn open(
    parent: &impl IsA<gtk::Widget>,
    details: &str,
    pick: impl Fn() + 'static,
) -> impl FnOnce(Option<Picture>) + 'static {
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::ScaleDown)
        .css_classes(["large-picture"])
        .vexpand(true)
        .build();
    let pages = gtk::Stack::builder().vexpand(true).build();
    pages.add_named(&adw::Spinner::new(), Some("loading"));
    pages.add_named(&picture, Some("picture"));
    let failed = adw::StatusPage::builder()
        .icon_name("image-x-generic-symbolic")
        .title("Cannot Show This Picture")
        .css_classes(["compact"])
        .build();
    pages.add_named(&failed, Some("failed"));
    let text = gtk::Label::builder()
        .label(details)
        .css_classes(["caption", "dim-label"])
        .margin_top(6)
        .margin_bottom(10)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&pages);
    content.append(&text);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content));
    let dialog = adw::Dialog::builder()
        .title("Picture")
        .child(&view)
        // As large as the popup allows.
        .content_width(1600)
        .content_height(1600)
        .build();

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let pick = Rc::new(pick);
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        dialog,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            match key {
                gdk::Key::space => {
                    dialog.close();
                }
                gdk::Key::Return | gdk::Key::KP_Enter => pick(),
                gdk::Key::Escape | gdk::Key::Tab | gdk::Key::ISO_Left_Tab => {
                    return glib::Propagation::Proceed;
                }
                // Anything else would be typed into the search behind.
                _ => {}
            }
            glib::Propagation::Stop
        }
    ));
    dialog.add_controller(keys);
    dialog.present(Some(parent));

    move |decoded| {
        let Some(decoded) = decoded else {
            pages.set_visible_child_name("failed");
            return;
        };
        let stride = decoded.width as usize * 4;
        let texture = gdk::MemoryTexture::new(
            decoded.width as i32,
            decoded.height as i32,
            gdk::MemoryFormat::R8g8b8a8,
            &glib::Bytes::from_owned(decoded.rgba),
            stride,
        );
        picture.set_paintable(Some(&texture));
        pages.set_visible_child_name("picture");
    }
}
