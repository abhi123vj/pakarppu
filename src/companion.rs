//! Talks to the optional GNOME Shell extension in `extension/`. Without it,
//! GNOME places the popup, and pasting goes through the portal.

use gtk::{
    gio::{self, prelude::*},
    glib::{self, Variant, VariantTy},
};
use tracing::{debug, warn};

use crate::config::PasteKeys;

const SHELL: &str = "org.gnome.Shell";
const PATH: &str = "/io/github/abhi123vj/Pakarppu/Companion";
const INTERFACE: &str = "io.github.abhi123vj.Pakarppu.Companion";
const VERSION: u32 = 1;
/// The popup must open soon, even if the shell is busy.
const PREPARE_TIMEOUT_MS: i32 = 200;
/// Longer than the extension waits for the focus and for held keys.
const PASTE_TIMEOUT_MS: i32 = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pasted,
    /// The window from before did not get the focus back, or keys were held.
    NotPasted,
    /// The extension is not running, so nothing was typed.
    Unavailable,
}

#[derive(Clone)]
pub struct Companion {
    /// The extension only answers the connection that owns the application ID.
    bus: Option<gio::DBusConnection>,
}

impl Companion {
    pub fn new(app: &impl IsA<gio::Application>) -> Self {
        Self {
            bus: app.dbus_connection(),
        }
    }

    pub async fn is_available(&self) -> bool {
        let version = self
            .call(
                "org.freedesktop.DBus.Properties",
                "Get",
                Some(&(INTERFACE, "Version").to_variant()),
                "(v)",
                PREPARE_TIMEOUT_MS,
            )
            .await
            .ok()
            .and_then(|reply| reply.child_value(0).as_variant()?.get::<u32>());
        version == Some(VERSION)
    }

    /// Notes the focused window and makes the popup, which must open next,
    /// appear at the mouse.
    pub async fn prepare(&self) {
        let reply = self
            .call(INTERFACE, "Prepare", None, "(sb)", PREPARE_TIMEOUT_MS)
            .await;
        match reply.map(|r| r.get::<(String, bool)>()) {
            Ok(Some((application, terminal))) => {
                debug!(application, terminal, "opening over an application");
            }
            Ok(None) => {}
            Err(error) => debug!(%error, "opening without the extension"),
        }
    }

    /// Presses the paste keys in the window noted by `prepare`. Terminals get
    /// their own keys.
    pub async fn paste(&self, keys: PasteKeys) -> Outcome {
        let keys = (keys.id(),).to_variant();
        let reply = self
            .call(INTERFACE, "Paste", Some(&keys), "(b)", PASTE_TIMEOUT_MS)
            .await;
        match reply {
            Ok(reply) if reply.get::<(bool,)>() == Some((true,)) => Outcome::Pasted,
            Ok(_) => Outcome::NotPasted,
            Err(error) if is_missing(&error) => Outcome::Unavailable,
            Err(error) => {
                // Something may have been typed, so do not try another way.
                warn!(%error, "the extension could not paste");
                Outcome::NotPasted
            }
        }
    }

    async fn call(
        &self,
        interface: &str,
        method: &str,
        parameters: Option<&Variant>,
        reply: &str,
        timeout_ms: i32,
    ) -> Result<Variant, glib::Error> {
        let Some(bus) = &self.bus else {
            return Err(glib::Error::new(gio::DBusError::Disconnected, "no bus"));
        };
        let reply = VariantTy::new(reply).ok();
        bus.call_future(
            Some(SHELL),
            PATH,
            interface,
            method,
            parameters,
            reply,
            gio::DBusCallFlags::NO_AUTO_START,
            timeout_ms,
        )
        .await
    }
}

fn is_missing(error: &glib::Error) -> bool {
    matches!(
        error.kind::<gio::DBusError>(),
        Some(
            gio::DBusError::UnknownMethod
                | gio::DBusError::UnknownObject
                | gio::DBusError::UnknownInterface
                | gio::DBusError::ServiceUnknown
                | gio::DBusError::NameHasNoOwner
                | gio::DBusError::Disconnected
                | gio::DBusError::AccessDenied
        )
    )
}
