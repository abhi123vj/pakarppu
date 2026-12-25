//! Editing of a copied text. Nothing changes until the user saves.

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use gtk::{gdk, glib};

/// Opens the editor. `save` gets the new text and returns whether that worked;
/// otherwise the editor stays open. `closed` runs in any case and is told
/// whether the text was saved.
pub fn open<F: Future<Output = bool> + 'static>(
    parent: &impl IsA<gtk::Widget>,
    text: &str,
    save: impl Fn(String) -> F + 'static,
    closed: impl Fn(bool) + 'static,
) {
    let view = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(14)
        .right_margin(14)
        .css_classes(["editor"])
        .build();
    let buffer = view.buffer();
    buffer.set_enable_undo(false);
    buffer.set_text(text);
    buffer.set_enable_undo(true);
    buffer.set_modified(false);
    buffer.place_cursor(&buffer.start_iter());
    let scroller = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .child(&view)
        .build();

    let cancel = gtk::Button::with_label("Cancel");
    let save_button = gtk::Button::builder()
        .label("Save and Copy")
        .css_classes(["suggested-action"])
        .tooltip_text("Ctrl+Enter")
        .sensitive(false)
        .build();
    let header = adw::HeaderBar::builder()
        .show_end_title_buttons(false)
        .show_start_title_buttons(false)
        .build();
    header.pack_start(&cancel);
    header.pack_end(&save_button);
    let content = adw::ToolbarView::new();
    let failed = adw::Banner::new("Not saved and copied. Please try again.");
    content.add_top_bar(&header);
    content.add_top_bar(&failed);
    content.set_content(Some(&scroller));
    let dialog = adw::Dialog::builder()
        .title("Edit Text")
        .child(&content)
        .content_width(1600)
        .content_height(1600)
        .focus_widget(&view)
        .build();

    // Closing with changes asks first.
    buffer.connect_changed(glib::clone!(
        #[weak]
        save_button,
        #[weak]
        dialog,
        move |buffer| {
            let (start, end) = buffer.bounds();
            let is_blank = buffer.text(&start, &end, true).trim().is_empty();
            save_button.set_sensitive(!is_blank);
            dialog.set_can_close(false);
        }
    ));
    dialog.connect_close_attempt(confirm_discard);
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));
    let saving = Rc::new(Cell::new(false));
    let saved = Rc::new(Cell::new(false));
    save_button.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[weak]
        view,
        #[strong]
        saved,
        move |_| {
            // Ctrl+Enter can be pressed again meanwhile.
            if saving.replace(true) {
                return;
            }
            view.set_editable(false);
            let buffer = view.buffer();
            let (start, end) = buffer.bounds();
            let result = save(buffer.text(&start, &end, true).into());
            glib::spawn_future_local(glib::clone!(
                #[weak]
                failed,
                #[strong]
                saving,
                #[strong]
                saved,
                async move {
                    if result.await {
                        saved.set(true);
                        dialog.force_close();
                    } else {
                        failed.set_revealed(true);
                        view.set_editable(true);
                        saving.set(false);
                    }
                }
            ));
        }
    ));
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, state| {
        let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter);
        if enter && state.contains(gdk::ModifierType::CONTROL_MASK) {
            save_button.emit_clicked();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    view.add_controller(keys);
    dialog.connect_closed(move |_| closed(saved.get()));
    dialog.present(Some(parent));
}

fn confirm_discard(editor: &adw::Dialog) {
    let question = adw::AlertDialog::new(
        Some("Discard Changes?"),
        Some("The saved text stays as it was."),
    );
    question.add_responses(&[("keep", "Keep Editing"), ("discard", "Discard")]);
    question.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    question.set_default_response(Some("keep"));
    question.set_close_response("keep");
    question.connect_response(
        Some("discard"),
        glib::clone!(
            #[weak]
            editor,
            move |_, _| editor.force_close()
        ),
    );
    question.present(Some(editor));
}
