//! Clipboard access, independent of storage and UI.

mod formats;
pub mod x11;

pub use formats::{Format, HTML, TEXT, is_image};

/// Everything one copy operation offered that is worth keeping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub formats: Vec<Format>,
    /// Program that owns the content. Unknown for Wayland applications.
    pub source_app: Option<String>,
}

/// A copied picture was larger than `SizeLimits` allows, so it is not recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

/// Larger formats are not captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeLimits {
    pub text: usize,
    pub image: usize,
}

impl Default for SizeLimits {
    fn default() -> Self {
        Self {
            text: 16 * 1024 * 1024,
            image: 64 * 1024 * 1024,
        }
    }
}

/// What may be recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// While paused, clipboard content is not read at all.
    pub paused: bool,
    /// Content from these programs is not read, as far as they can be told
    /// apart.
    pub excluded: Vec<String>,
    /// Without this, pictures are not read.
    pub images: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            paused: false,
            excluded: Vec::new(),
            images: true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    #[error("the clipboard connection is not available")]
    Disconnected,
    #[error("another application took the clipboard")]
    OwnershipLost,
    #[error("the clipboard backend could not start: {0}")]
    Start(#[from] std::io::Error),
}

/// A desktop-specific clipboard implementation. Captures are delivered on the
/// channel given to the backend when it is created, as are pictures it left out.
pub trait ClipboardBackend: Send + Sync {
    /// Makes `formats` the current clipboard content. The backend must stay
    /// alive to keep serving it.
    fn set_contents(&self, formats: Vec<Format>) -> Result<(), ClipboardError>;

    /// Replaces all rules at once. Does not block.
    fn set_rules(&self, rules: Rules) -> Result<(), ClipboardError>;

    /// False when the clipboard cannot be read. Short interruptions, such as
    /// at the start, do not count. Does not block.
    fn is_connected(&self) -> bool;
}
