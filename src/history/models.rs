use sha2::{Digest, Sha256};

use super::{Content, images::Thumbnail};
use crate::clipboard::{Capture, HTML, TEXT, is_image};

pub(super) const PREVIEW_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Text,
    Files,
    Image,
}

impl EntryKind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Files => "files",
            Self::Image => "image",
        }
    }

    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "files" => Some(Self::Files),
            "image" => Some(Self::Image),
            _ => None,
        }
    }
}

/// A history item without its full content.
#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub kind: EntryKind,
    pub preview: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    pub last_used_at: i64,
    pub pinned: bool,
    /// Unknown for Wayland applications.
    pub source_app: Option<String>,
    pub content: Content,
    /// Length of the whole text, of which `preview` may be only the start.
    pub chars: Option<i64>,
    pub image: Option<ImageInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    /// Small PNG version. Images that are too large to decode have none.
    pub thumbnail: Option<std::path::PathBuf>,
    pub width: u32,
    pub height: u32,
    /// Size of the original file.
    pub bytes: u64,
}

// Previews are clipboard content, so they stay out of debug output.
impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("pinned", &self.pinned)
            .finish_non_exhaustive()
    }
}

/// What is derived from a capture before it is stored.
pub(super) struct Summary {
    pub kind: EntryKind,
    pub hash: [u8; 32],
    pub preview: String,
    pub chars: Option<i64>,
}

/// The preview of an image, which is also what a search finds.
pub(super) fn describe_image(thumbnail: &Thumbnail) -> String {
    format!("Image {} × {}", thumbnail.width, thumbnail.height)
}

/// Reads the size from the preview of an image.
pub(super) fn image_size(preview: &str) -> Option<(u32, u32)> {
    let (width, height) = preview.strip_prefix("Image ")?.split_once(" × ")?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// Returns `None` when there is nothing visible to keep.
pub(super) fn summarize(capture: &Capture) -> Option<Summary> {
    let find = |mime: &str| capture.formats.iter().find(|f| f.mime == mime);
    let is_files = find("x-special/gnome-copied-files").is_some()
        || find("text/uri-list").is_some_and(|f| f.data.starts_with(b"file://"));
    let kind = if is_files {
        EntryKind::Files
    } else if capture.formats.iter().any(|f| is_image(&f.mime)) {
        EntryKind::Image
    } else {
        EntryKind::Text
    };
    // Text identifies an item, so the same words copied with and without
    // formatting are one entry.
    // Copied files can come with a picture of them, which is not the content.
    let main = find(TEXT)
        .or_else(|| {
            let lists = ["text/uri-list", "x-special/gnome-copied-files"];
            lists.into_iter().filter(|_| is_files).find_map(find)
        })
        .or_else(|| capture.formats.iter().find(|f| is_image(&f.mime)))
        .or_else(|| capture.formats.first())?;
    let mut hasher = Sha256::new();
    hasher.update(kind.as_str());
    hasher.update([0]);
    hasher.update(main.mime.as_bytes());
    hasher.update([0]);
    hasher.update(&main.data);
    let hash = hasher.finalize().into();
    if kind == EntryKind::Image {
        // Described once the image has been decoded.
        return Some(Summary {
            kind,
            hash,
            preview: String::new(),
            chars: None,
        });
    }
    let content = String::from_utf8_lossy(&main.data);
    let visible = if main.mime == HTML {
        strip_tags(&content)
    } else {
        content.into_owned()
    };
    let chars = Some(visible.chars().count() as i64);
    let preview = preview(&visible);
    if preview.is_empty() {
        return None;
    }
    Some(Summary {
        kind,
        hash,
        preview,
        chars,
    })
}

/// Trims and shortens text. Line breaks are kept for the popup to lay out.
fn preview(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(PREVIEW_CHARS)
        .collect()
}

/// Rough text of an HTML fragment, used only for previews and the search.
pub(super) fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::Format;

    fn summary(formats: Vec<Format>) -> Option<Summary> {
        summarize(&Capture {
            formats,
            source_app: None,
        })
    }

    #[test]
    fn blank_content_is_ignored() {
        assert!(summary(vec![Format::new(TEXT, " \n\t")]).is_none());
        assert!(summary(vec![]).is_none());
    }

    #[test]
    fn preview_is_cut_on_character_boundaries() {
        let got = summary(vec![Format::new(TEXT, "é".repeat(1000))]).map(|s| s.preview);
        assert_eq!(got, Some("é".repeat(PREVIEW_CHARS)));
    }

    #[test]
    fn html_only_items_get_a_readable_preview() {
        let got = summary(vec![Format::new(HTML, "<p>Hello <b>world</b></p>")]);
        assert_eq!(got.map(|s| s.preview), Some("Hello world".into()));
    }

    #[test]
    fn a_file_with_a_picture_is_described_by_its_path() {
        for list in ["text/uri-list", "x-special/gnome-copied-files"] {
            let got = summary(vec![
                Format::new("image/png", b"\x89PNG".to_vec()),
                Format::new(list, "file:///home/me/cat.png"),
                Format::new("text/uri-list", "file:///home/me/cat.png"),
            ]);
            assert_eq!(got.as_ref().map(|s| s.kind), Some(EntryKind::Files));
            assert_eq!(
                got.map(|s| s.preview),
                Some("file:///home/me/cat.png".into())
            );
        }
    }

    #[test]
    fn a_file_and_its_path_as_text_are_different_items() {
        let text = Format::new(TEXT, "/tmp/a");
        let file = summary(vec![
            text.clone(),
            Format::new("text/uri-list", "file:///tmp/a"),
        ]);
        let plain = summary(vec![text]);
        assert_eq!(file.as_ref().map(|s| s.kind), Some(EntryKind::Files));
        assert_ne!(file.map(|s| s.hash), plain.map(|s| s.hash));
    }
}
