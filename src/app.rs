//! Application lifetime: one background process that owns the engine and popup.

use std::{
    cell::RefCell,
    error::Error,
    rc::Rc,
    sync::{Arc, mpsc},
};

use adw::prelude::*;
use gtk::{gio, glib};
use pakarppu::{
    clipboard::{SizeLimits, x11::X11Backend},
    engine::{Change, Engine},
    history::open_or_replace,
};
use tracing::error;

use crate::{
    config::{Settings, data_dir},
    integration::Integration,
    migration,
    ui::Popup,
};

pub const APP_ID: &str = "io.github.abhi123vj.Pakarppu";

struct Running {
    popup: Rc<Popup>,
    /// Kept alive for the shortcut and the menu actions.
    _integration: Rc<Integration>,
}

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.add_main_option(
        "toggle",
        b't'.into(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Open or close the clipboard history",
        None,
    );
    app.add_main_option(
        "background",
        b'b'.into(),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Start without opening the history",
        None,
    );

    let running: Rc<RefCell<Option<Running>>> = Rc::default();
    let failure: RefCell<Option<adw::AlertDialog>> = RefCell::default();

    // Runs in the first process; later invocations are forwarded to it.
    app.connect_command_line(move |app, invocation| {
        let mut slot = running.borrow_mut();
        let popup = match &*slot {
            Some(running) => &running.popup,
            None => {
                // The message of an earlier attempt, if it is still open.
                let earlier = failure.take();
                let started = start(app);
                if let Err(error) = &started {
                    error!(%error, "could not start");
                    failure.replace(Some(show_failure(app, error.as_ref())));
                }
                if let Some(dialog) = earlier {
                    dialog.force_close();
                }
                match started {
                    Ok(started) => &slot.insert(started).popup,
                    Err(_) => return glib::ExitCode::FAILURE,
                }
            }
        };
        let options = invocation.options_dict();
        if options.contains("toggle") {
            popup.toggle(None);
        } else if !options.contains("background") {
            popup.show();
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

/// Tells the user, who would otherwise only see that nothing opens. The
/// application ends when the message is closed.
fn show_failure(app: &adw::Application, error: &dyn Error) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(
        Some("Pakarppu Could Not Start"),
        Some(&format!(
            "Copies are not recorded until this is solved.\n\n{error}"
        )),
    );
    dialog.add_response("close", "Close");
    let hold = RefCell::new(Some(app.hold()));
    dialog.connect_closed(move |_| drop(hold.take()));
    dialog.present(None::<&gtk::Widget>);
    dialog
}

fn start(app: &adw::Application) -> Result<Running, Box<dyn Error>> {
    migration::run(app)?;
    let (settings, problem) = Settings::load();
    let database = data_dir().join("history.db");
    let (repository, replaced) = open_or_replace(&database)?;
    let (capture, captures) = mpsc::channel();
    let (changed, changes) = async_channel::unbounded();
    let engine = Engine::start(
        repository,
        Box::new(X11Backend::spawn(
            capture,
            SizeLimits::default(),
            settings.rules(),
        )?),
        captures,
        settings.retention(),
        move |change| {
            let _ = changed.try_send(change);
        },
    )?;
    let engine = Arc::new(engine);
    let popup = Popup::new(app, Arc::clone(&engine));
    let weak = Rc::downgrade(&popup);
    glib::spawn_future_local(async move {
        while let Ok(change) = changes.recv().await {
            let Some(popup) = weak.upgrade() else { break };
            match change {
                Change::Stored => popup.history_changed(),
                Change::TooLarge => popup.notify("A copied picture was too large to keep"),
                Change::Failed => popup.notify("A copy could not be saved"),
            }
        }
    });
    if replaced {
        popup.notify("Damaged history replaced. Old files were kept.");
    }
    if let Some(problem) = problem {
        popup.notify(&problem);
    }
    let integration = Integration::start(app, &popup, engine, settings);
    Ok(Running {
        popup,
        _integration: integration,
    })
}
