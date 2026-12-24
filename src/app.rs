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
    history::Repository,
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

    // Runs in the first process; later invocations are forwarded to it.
    app.connect_command_line(move |app, invocation| {
        let mut slot = running.borrow_mut();
        let popup = match &*slot {
            Some(running) => &running.popup,
            None => match start(app) {
                Ok(started) => &slot.insert(started).popup,
                Err(error) => {
                    error!(%error, "could not start");
                    app.quit();
                    return glib::ExitCode::FAILURE;
                }
            },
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

fn start(app: &adw::Application) -> Result<Running, Box<dyn Error>> {
    migration::run(app)?;
    let (settings, problem) = Settings::load();
    let database = data_dir().join("history.db");
    let (capture, captures) = mpsc::channel();
    let (changed, changes) = async_channel::unbounded();
    let engine = Engine::start(
        Repository::open(&database)?,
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
                Change::Failed => popup.notify("A copy could not be saved"),
            }
        }
    });
    if let Some(problem) = problem {
        popup.notify(&problem);
    }
    let integration = Integration::start(app, &popup, engine, settings);
    Ok(Running {
        popup,
        _integration: integration,
    })
}
