mod app;
mod autostart;
mod companion;
mod config;
mod graphics;
mod integration;
mod memory;
mod migration;
mod paste;
mod portal;
mod shortcut;
mod tray;
mod ui;
mod update;

fn main() -> gtk::glib::ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    // SAFETY: Nothing has started a thread yet.
    unsafe { graphics::skip_unused_driver() };
    let code = app::run();
    if let Err(error) = update::restart_if_requested() {
        tracing::error!(%error, "could not restart");
    }
    code
}
