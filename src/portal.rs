//! Shared access to the desktop portals.

use std::cell::Cell;

use ashpd::desktop::ResponseError;
use tracing::warn;

use crate::app::APP_ID;

thread_local! {
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

#[derive(Debug, thiserror::Error)]
pub enum PortalError {
    #[error("the request was declined")]
    Declined,
    /// Without its desktop file the portal would attribute requests to
    /// whichever program started this one.
    #[error("the application is not installed: {0}")]
    NotInstalled(ashpd::Error),
    #[error("{0}")]
    Failed(ashpd::Error),
}

impl From<ashpd::Error> for PortalError {
    fn from(error: ashpd::Error) -> Self {
        match error {
            ashpd::Error::Response(ResponseError::Cancelled) => Self::Declined,
            error => Self::Failed(error),
        }
    }
}

/// Tells the portal which application this is. Must come before other calls.
pub async fn register() -> Result<(), PortalError> {
    if REGISTERED.get() {
        return Ok(());
    }
    let id = APP_ID.parse().map_err(PortalError::Failed)?;
    ashpd::register_host_app(id)
        .await
        .map_err(PortalError::NotInstalled)?;
    REGISTERED.set(true);
    Ok(())
}

/// A restarted portal has forgotten the registration.
pub fn portal_vanished() {
    if REGISTERED.replace(false) {
        warn!("the desktop portal stopped");
    }
}
