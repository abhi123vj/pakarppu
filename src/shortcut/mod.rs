//! The global keyboard shortcut, through the GlobalShortcuts portal.

mod conflicts;

use std::pin::Pin;

use ashpd::desktop::{
    Session,
    global_shortcuts::{Activated, BindShortcutsOptions, GlobalShortcuts, NewShortcut},
};
use futures_util::{Stream, StreamExt};
use gtk::gdk;

pub use conflicts::{Conflict, find_conflicts, release};

use crate::portal::{PortalError, register};

const SHORTCUT_ID: &str = "toggle";

/// Super+V, in the notation GTK and GNOME Settings use.
pub const DEFAULT_ACCELERATOR: &str = "<Super>v";
/// The same in the notation of the portal.
const DEFAULT_TRIGGER: &str = "LOGO+v";

/// A shortcut registered with the desktop. It works until it is closed.
pub struct Shortcut {
    session: Session<GlobalShortcuts>,
    /// Empty when the user did not choose a key.
    pub accelerator: String,
}

/// Yields an activation token for each key press.
pub type Presses = Pin<Box<dyn Stream<Item = Option<String>>>>;

/// Asks the desktop for the shortcut. GNOME shows a dialog the first time and
/// afterwards keeps the user's choice, ignoring `suggest_default`.
pub async fn bind(suggest_default: bool) -> Result<(Shortcut, Presses), PortalError> {
    register().await?;
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let presses = portal.receive_activated().await?;
    let wanted = NewShortcut::new(SHORTCUT_ID, "Open clipboard history")
        .preferred_trigger(suggest_default.then_some(DEFAULT_TRIGGER));
    let bound = portal
        .bind_shortcuts(&session, &[wanted], None, BindShortcutsOptions::default())
        .await
        .and_then(|request| request.response());
    let bound = match bound {
        Ok(bound) => bound,
        Err(error) => {
            let _ = session.close().await;
            return Err(match error {
                // GNOME reports a cancelled dialog this way.
                ashpd::Error::Response(_) => PortalError::Declined,
                error => error.into(),
            });
        }
    };
    let accelerator = bound
        .shortcuts()
        .iter()
        .find(|s| s.id() == SHORTCUT_ID)
        .map(|s| accelerator_in(s.trigger_description()))
        .unwrap_or_default();
    let presses = presses
        .filter(|a| std::future::ready(a.shortcut_id() == SHORTCUT_ID))
        .map(|a| activation_token(&a));
    let shortcut = Shortcut {
        session,
        accelerator,
    };
    Ok((shortcut, Box::pin(presses)))
}

impl Shortcut {
    pub async fn close(self) {
        // The session is gone already if the portal restarted.
        let _ = self.session.close().await;
    }
}

fn activation_token(activated: &Activated) -> Option<String> {
    let token = activated.options().get("activation_token")?;
    token.downcast_ref::<&str>().ok().map(str::to_owned)
}

/// GNOME describes triggers as translated text such as "Press <Super>v".
fn accelerator_in(description: &str) -> String {
    description
        .split_whitespace()
        .find(|word| word.starts_with('<') || parse(word).is_some_and(|(k, _)| is_special(k)))
        .unwrap_or_default()
        .to_owned()
}

/// Keys that make sense as a shortcut without a modifier.
fn is_special(key: gdk::Key) -> bool {
    key.to_unicode().is_none()
}

fn parse(accelerator: &str) -> Option<(gdk::Key, gdk::ModifierType)> {
    gtk::accelerator_parse(accelerator)
}

/// How an accelerator is shown to the user, for example "Super+V".
pub fn label(accelerator: &str) -> String {
    parse(accelerator).map_or_else(
        || accelerator.to_owned(),
        |(key, modifiers)| gtk::accelerator_get_label(key, modifiers).into(),
    )
}
