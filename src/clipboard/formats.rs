//! Which of the formats offered by an application are captured.

use std::fmt;

/// Canonical MIME type under which plain text is stored.
pub const TEXT: &str = "text/plain;charset=utf-8";
pub const HTML: &str = "text/html";

/// Set by password managers to ask clipboard managers not to keep the content.
const PASSWORD_HINT: &str = "x-kde-passwordManagerHint";

/// Names for the same UTF-8 text, best first.
const TEXT_TARGETS: [&str; 4] = [
    TEXT,
    "UTF8_STRING",
    "text/plain;charset=UTF-8",
    "text/plain",
];

const RICH_TARGETS: [&str; 5] = [
    HTML,
    "text/rtf",
    "application/rtf",
    "text/uri-list",
    "x-special/gnome-copied-files",
];

/// Image types in order of preference. Lossless and widely accepted first.
const IMAGE_TARGETS: [&str; 6] = [
    "image/png",
    "image/webp",
    "image/jpeg",
    "image/gif",
    "image/tiff",
    "image/bmp",
];

pub fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// One representation of a clipboard item.
#[derive(Clone, PartialEq, Eq)]
pub struct Format {
    pub mime: String,
    pub data: Vec<u8>,
}

impl Format {
    pub fn new(mime: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            mime: mime.into(),
            data: data.into(),
        }
    }
}

// Clipboard content must never reach a log through `{:?}`.
impl fmt::Debug for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Format({}, {} bytes)", self.mime, self.data.len())
    }
}

/// A target to request and the MIME type to store it under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wanted {
    pub target: &'static str,
    pub mime: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Selection {
    Capture(Vec<Wanted>),
    /// Marked as a secret; its content must not be read.
    Sensitive,
    Unsupported,
}

pub(super) fn select(offered: &[String], images: bool) -> Selection {
    let has = |name: &str| offered.iter().any(|o| o == name);
    if has(PASSWORD_HINT) {
        return Selection::Sensitive;
    }
    let text = TEXT_TARGETS.into_iter().find(|t| has(t));
    // Office programs offer copied text as a picture too, which is not worth
    // keeping. Without text, the picture is what was copied.
    let image = IMAGE_TARGETS
        .into_iter()
        .find(|t| text.is_none() && has(t))
        .map(|t| Wanted { target: t, mime: t });
    if image.is_some() && !images {
        return Selection::Unsupported;
    }
    // The HTML of a picture alone would misrepresent it.
    if text.is_none() && image.is_none() && offered.iter().any(|o| is_image(o)) {
        return Selection::Unsupported;
    }
    let mut wanted: Vec<Wanted> = text
        .map(|target| Wanted { target, mime: TEXT })
        .into_iter()
        .chain(image)
        .collect();
    wanted.extend(
        RICH_TARGETS
            .into_iter()
            .filter(|t| has(t))
            .map(|t| Wanted { target: t, mime: t }),
    );
    if wanted.is_empty() {
        Selection::Unsupported
    } else {
        Selection::Capture(wanted)
    }
}

/// Names under which stored content of type `mime` is offered to applications.
pub(super) fn offered_targets(mime: &str) -> Vec<&str> {
    if mime == TEXT {
        TEXT_TARGETS.to_vec()
    } else {
        vec![mime]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select_names(names: &[&str]) -> Selection {
        select(
            &names.iter().map(|n| n.to_string()).collect::<Vec<_>>(),
            true,
        )
    }

    #[test]
    fn text_is_read_once_and_rich_formats_are_kept() {
        let got = select_names(&["TARGETS", "UTF8_STRING", "text/plain", "text/html"]);
        assert_eq!(
            got,
            Selection::Capture(vec![
                Wanted {
                    target: "UTF8_STRING",
                    mime: TEXT
                },
                Wanted {
                    target: HTML,
                    mime: HTML
                },
            ])
        );
    }

    #[test]
    fn password_hint_wins_over_everything() {
        assert_eq!(select_names(&[TEXT, PASSWORD_HINT]), Selection::Sensitive);
    }

    #[test]
    fn pictures_are_captured_once_in_the_best_format() {
        let got = select_names(&["image/bmp", "text/html", "image/png"]);
        let targets = match got {
            Selection::Capture(wanted) => wanted.iter().map(|w| w.target).collect(),
            _ => vec![],
        };
        assert_eq!(targets, ["image/png", "text/html"]);
    }

    #[test]
    fn pictures_can_be_turned_off_without_losing_text() {
        let names = ["image/png".to_owned(), HTML.to_owned()];
        assert_eq!(select(&names, false), Selection::Unsupported);
        let names = ["image/png".to_owned(), TEXT.to_owned()];
        assert!(matches!(select(&names, false), Selection::Capture(_)));
    }

    #[test]
    fn unsupported_pictures_are_not_reduced_to_html() {
        assert_eq!(
            select_names(&["image/x-unknown", "text/html"]),
            Selection::Unsupported
        );
    }

    #[test]
    fn text_with_a_rendered_image_is_still_text() {
        assert!(matches!(
            select_names(&["image/png", TEXT]),
            Selection::Capture(w) if w.len() == 1
        ));
    }

    #[test]
    fn debug_output_hides_content() {
        let shown = format!("{:?}", Format::new(TEXT, "hunter2"));
        assert!(!shown.contains("hunter2"));
    }
}
