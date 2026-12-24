//! Presses the paste keys in the focused application, through the
//! RemoteDesktop portal.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use ashpd::desktop::{
    PersistMode, Session,
    remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions},
};
use gtk::{gdk, prelude::*};
use tracing::{info, warn};

use crate::{
    config::{PasteKeys, data_dir, write_private},
    portal::{PortalError, register},
};

/// A session normally opens much faster than this. A slower one means the user
/// was asked for permission, and the focus may have moved since.
const MAX_DELAY: Duration = Duration::from_secs(1);

// Linux input event codes.
const LEFT_CTRL: i32 = 29;
const LEFT_SHIFT: i32 = 42;
const INSERT: i32 = 110;
const V_ON_QWERTY: i32 = 47;

/// Asks for permission to press keys. Later sessions need no confirmation.
pub async fn authorize() -> Result<(), PortalError> {
    let (_, session) = open().await?;
    let _ = session.close().await;
    Ok(())
}

/// Without it, pasting would make GNOME ask.
pub fn has_permission() -> bool {
    token_path().exists()
}

pub fn forget_permission() {
    let _ = fs::remove_file(token_path());
}

/// Sends the paste keys. The clipboard must already hold the content.
pub async fn paste(keys: PasteKeys) -> Result<(), PortalError> {
    let started = Instant::now();
    let (portal, session) = open().await?;
    let result = if started.elapsed() > MAX_DELAY {
        info!("skipped pasting because the permission took too long");
        Ok(())
    } else {
        press(&portal, &session, &sequence(keys)).await
    };
    let _ = session.close().await;
    result
}

async fn open() -> Result<(RemoteDesktop, Session<RemoteDesktop>), PortalError> {
    register().await?;
    let portal = RemoteDesktop::new().await?;
    let session = portal.create_session(Default::default()).await?;
    match start(&portal, &session).await {
        Ok(()) => Ok((portal, session)),
        Err(error) => {
            let _ = session.close().await;
            Err(error)
        }
    }
}

async fn start(
    portal: &RemoteDesktop,
    session: &Session<RemoteDesktop>,
) -> Result<(), PortalError> {
    let token = fs::read_to_string(token_path()).ok();
    let options = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token.as_deref());
    portal.select_devices(session, options).await?.response()?;
    let selected = portal
        .start(session, None, Default::default())
        .await?
        .response()?;
    if selected.devices() & DeviceType::KEYBOARD != DeviceType::KEYBOARD {
        return Err(PortalError::Declined);
    }
    // Each token works once, so the new one replaces it.
    match selected.restore_token() {
        Some(token) => {
            if let Err(error) = write_private(&token_path(), token) {
                warn!(%error, "could not save the paste permission");
            }
        }
        None => forget_permission(),
    }
    Ok(())
}

async fn press(
    portal: &RemoteDesktop,
    session: &Session<RemoteDesktop>,
    keys: &[i32],
) -> Result<(), PortalError> {
    let mut result = Ok(());
    let mut pressed = 0;
    for key in keys {
        result = portal
            .notify_keyboard_keycode(session, *key, KeyState::Pressed, Default::default())
            .await;
        if result.is_err() {
            break;
        }
        pressed += 1;
    }
    // Release even after a failure, so that no key stays down.
    for key in keys[..pressed].iter().rev() {
        let released = portal
            .notify_keyboard_keycode(session, *key, KeyState::Released, Default::default())
            .await;
        result = result.and(released);
    }
    Ok(result?)
}

fn sequence(keys: PasteKeys) -> Vec<i32> {
    match keys {
        PasteKeys::CtrlV => vec![LEFT_CTRL, v_key()],
        PasteKeys::CtrlShiftV => vec![LEFT_CTRL, LEFT_SHIFT, v_key()],
        PasteKeys::ShiftInsert => vec![LEFT_SHIFT, INSERT],
    }
}

/// The physical key that types "v" in the current keyboard layouts.
fn v_key() -> i32 {
    gdk::Display::default()
        .and_then(|display| display.map_keyval(gdk::Key::v))
        .and_then(|keys| keys.into_iter().find(|k| k.level() == 0))
        // XKB key codes are the Linux ones plus 8.
        .and_then(|key| i32::try_from(key.keycode()).ok()?.checked_sub(8))
        .unwrap_or(V_ON_QWERTY)
}

fn token_path() -> PathBuf {
    data_dir().join("paste-permission")
}
