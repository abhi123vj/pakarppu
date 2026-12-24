//! Icon in the top bar, on desktops that support StatusNotifierItem.

use async_channel::Sender;
use ksni::{
    MenuItem,
    blocking::{Handle, TrayMethods},
    menu::{CheckmarkItem, StandardItem},
};

use crate::app::APP_ID;

pub enum TrayEvent {
    /// With a token that lets the window take the focus.
    Open(Option<String>),
    TogglePause,
    Preferences,
    Quit,
}

pub struct Icon {
    paused: bool,
    events: Sender<TrayEvent>,
}

pub type TrayHandle = Handle<Icon>;

/// Shows the icon. It appears once the desktop is ready for it.
pub fn show(paused: bool, events: Sender<TrayEvent>) -> Result<TrayHandle, ksni::Error> {
    Icon { paused, events }.assume_sni_available(true).spawn()
}

pub fn set_paused(handle: &TrayHandle, paused: bool) {
    handle.update(|icon| icon.paused = paused);
}

impl Icon {
    fn send(&self, event: TrayEvent) {
        let _ = self.events.try_send(event);
    }
}

fn item(label: &str, event: fn() -> TrayEvent) -> MenuItem<Icon> {
    StandardItem {
        label: label.into(),
        activate: Box::new(move |icon: &mut Icon| icon.send(event())),
        ..Default::default()
    }
    .into()
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        "Pakarppu".into()
    }

    fn icon_name(&self) -> String {
        if self.paused {
            "media-playback-pause-symbolic"
        } else {
            "io.github.abhi123vj.Pakarppu-symbolic"
        }
        .into()
    }

    fn activate(&mut self, _: i32, _: i32) {
        self.send(TrayEvent::Open(ksni::current_xdg_activation_token()));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            item("Clipboard History", || {
                TrayEvent::Open(ksni::current_xdg_activation_token())
            }),
            CheckmarkItem {
                label: "Pause Recording".into(),
                checked: self.paused,
                activate: Box::new(|icon: &mut Icon| icon.send(TrayEvent::TogglePause)),
                ..Default::default()
            }
            .into(),
            item("Preferences…", || TrayEvent::Preferences),
            MenuItem::Separator,
            item("Quit", || TrayEvent::Quit),
        ]
    }
}
