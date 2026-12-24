mod app;
mod autostart;
mod companion;
mod config;
mod integration;
mod migration;
mod paste;
mod portal;
mod shortcut;
mod tray;
mod ui;

fn main() -> gtk::glib::ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    app::run()
}
