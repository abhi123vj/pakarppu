//! One history entry in the list.

use std::{cell::RefCell, path::PathBuf};

use adw::prelude::*;
use gtk::{gdk, gio, glib, pango};
use pakarppu::history::{Content, Entry, EntryKind, Query, link_host};

use super::{item::Item, time};

/// Shown for pictures that are too large to decode.
const NO_THUMBNAIL: &str = "Too large for a preview";

/// Half of the stored thumbnail size.
const MAX_WIDTH: u32 = 220;
const MAX_HEIGHT: u32 = 88;

const PREVIEW_LINES: usize = 3;
/// Longer texts show their length.
const LONG_TEXT: i64 = 200;
/// A match further into the text than this could be cut off.
const VISIBLE_START: usize = 150;
/// How many rows have a number to pick them with.
pub const NUMBERED: u32 = 9;

/// The widgets of a row. Rows are reused for different entries.
pub struct Row {
    pub root: gtk::Box,
    pub pin: gtk::Button,
    pub delete: gtk::Button,
    /// Edits a text or enlarges an image.
    pub open: gtk::Button,
    icon: gtk::Image,
    title: gtk::Label,
    preview: gtk::Label,
    picture: gtk::Picture,
    /// Limits the picture to its real size.
    frame: adw::Clamp,
    details: gtk::Label,
    number: gtk::Label,
    thumbnail: RefCell<Option<PathBuf>>,
}

impl Row {
    pub fn new() -> Self {
        let icon = gtk::Image::builder()
            .valign(gtk::Align::Start)
            .margin_top(2)
            .css_classes(["quiet"])
            .build();
        let title = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::Middle)
            .css_classes(["title"])
            .build();
        let preview = gtk::Label::builder()
            .xalign(0.0)
            .wrap_mode(pango::WrapMode::WordChar)
            .build();
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .css_classes(["thumbnail"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        let frame = adw::Clamp::builder()
            .child(&picture)
            .halign(gtk::Align::Start)
            .margin_bottom(3)
            .build();
        let details = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["caption", "dim-label"])
            .build();
        let number = gtk::Label::builder()
            .width_chars(1)
            .css_classes(["number"])
            .build();
        // Buttons stay out of the focus order: keys do the same, and the arrow
        // keys should move between entries.
        let button = |icon: &str, tooltip: &str| {
            gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(tooltip)
                .css_classes(["flat"])
                .focusable(false)
                .build()
        };
        let open = button("document-edit-symbolic", "");
        let pin = button("view-pin-symbolic", "");
        let delete = button("user-trash-symbolic", "Delete (Del)");
        let actions = gtk::Box::builder().css_classes(["actions"]).build();
        actions.append(&open);
        actions.append(&pin);
        actions.append(&delete);

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        footer.append(&details);
        footer.append(&actions);
        footer.append(&number);
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(1)
            .hexpand(true)
            .build();
        body.append(&title);
        body.append(&preview);
        body.append(&frame);
        body.append(&footer);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 11);
        root.add_css_class("entry");
        root.append(&icon);
        root.append(&body);
        Self {
            root,
            pin,
            delete,
            open,
            icon,
            title,
            preview,
            picture,
            frame,
            details,
            number,
            thumbnail: RefCell::default(),
        }
    }

    pub fn show(&self, item: &Item) {
        let entry = &item.entry;
        let shown = Shown::new(entry, &item.query);
        self.icon.set_icon_name(Some(shown.icon));
        set_text(&self.title, &shown.title, &item.query);
        set_text(&self.preview, &shown.preview, &item.query);
        let is_code = entry.content == Content::Code;
        let is_prose = entry.content == Content::Text;
        // Without wrapping, each line of code is shortened on its own.
        self.preview.set_wrap(is_prose);
        self.preview
            .set_lines(if is_prose { PREVIEW_LINES as i32 } else { -1 });
        self.preview.set_ellipsize(if is_prose || is_code {
            pango::EllipsizeMode::End
        } else {
            pango::EllipsizeMode::Middle
        });
        set_class(&self.preview, "code", is_code);
        set_class(&self.preview, "quiet", !(is_code || is_prose));

        let thumbnail = entry.image.as_ref().and_then(|i| i.thumbnail.clone());
        self.frame.set_visible(thumbnail.is_some());
        self.picture.set_paintable(None::<&gdk::Paintable>);
        if let Some(image) = &entry.image {
            let (width, height) = shown_size(image.width, image.height);
            self.frame.set_maximum_size(width);
            self.frame.set_tightening_threshold(width);
            self.picture.set_size_request(width, height);
        }
        let can_open = entry.kind == EntryKind::Text || thumbnail.is_some();
        self.thumbnail.replace(thumbnail);

        self.show_time(item, glib::real_time() / 1000);
        self.open.set_visible(can_open);
        let (icon, tooltip) = if entry.kind == EntryKind::Image {
            ("image-x-generic-symbolic", "Enlarge (Space)")
        } else {
            ("document-edit-symbolic", "Edit (Ctrl+E)")
        };
        self.open.set_icon_name(icon);
        self.open.set_tooltip_text(Some(tooltip));
        set_class(&self.pin, "pinned", entry.pinned);
        self.pin.set_tooltip_text(Some(if entry.pinned {
            "Unpin (Ctrl+P)"
        } else {
            "Pin (Ctrl+P)"
        }));
    }

    pub fn show_time(&self, item: &Item, now: i64) {
        let details = details(&item.entry, now);
        self.details.set_text(&details.join(" · "));
    }

    pub fn show_number(&self, position: u32) {
        // Rows that are not in use have a position far outside of the list.
        let is_numbered = position < NUMBERED;
        self.number.set_visible(is_numbered);
        if is_numbered {
            self.number.set_text(&(position + 1).to_string());
        }
    }

    /// The image file to show, if there is one.
    pub fn thumbnail(&self) -> Option<PathBuf> {
        self.thumbnail.borrow().clone()
    }

    pub fn set_texture(&self, texture: Option<&gdk::Texture>) {
        self.picture.set_paintable(texture);
    }
}

/// How an entry is presented.
struct Shown {
    icon: &'static str,
    title: String,
    preview: String,
}

impl Shown {
    fn new(entry: &Entry, query: &Query) -> Self {
        let text = entry.preview.as_str();
        let (icon, title, preview) = match entry.content {
            Content::Image => {
                let has_thumbnail = entry.image.as_ref().is_some_and(|i| i.thumbnail.is_some());
                let preview = if has_thumbnail { "" } else { NO_THUMBNAIL };
                ("image-x-generic-symbolic", String::new(), preview.into())
            }
            Content::Link => (
                "insert-link-symbolic",
                link_host(text).unwrap_or_default().to_owned(),
                text.to_owned(),
            ),
            Content::Path => (path_icon(text), file_name(text), text.to_owned()),
            Content::Files => {
                let paths = file_paths(text);
                let is_cut = entry
                    .chars
                    .is_some_and(|c| c > text.chars().count() as i64 + 1);
                match paths.as_slice() {
                    [path] => (path_icon(path), file_name(path), path.clone()),
                    _ => (
                        "folder-documents-symbolic",
                        if is_cut {
                            "Many files".into()
                        } else {
                            format!("{} files", paths.len())
                        },
                        paths
                            .iter()
                            .map(|p| file_name(p))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                }
            }
            Content::Code => (
                "utilities-terminal-symbolic",
                String::new(),
                excerpt(text, query),
            ),
            Content::Text => (
                "text-x-generic-symbolic",
                String::new(),
                excerpt(text, query),
            ),
        };
        Self {
            icon,
            title,
            preview,
        }
    }
}

/// Everything worth knowing about an entry in a few words.
pub fn details(entry: &Entry, now: i64) -> Vec<String> {
    let mut details = vec![time::relative(entry.last_used_at, now)];
    if let Some(image) = &entry.image {
        details.push(format!("{} × {}", image.width, image.height));
        details.push(glib::format_size(image.bytes).into());
    }
    if let Some(chars) = entry.chars.filter(|c| *c > LONG_TEXT) {
        details.push(format!("{} characters", with_separators(chars)));
    }
    details.extend(entry.source_app.clone());
    details
}

fn with_separators(number: i64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}

/// Shows a text with the matches of the search marked, or hides the label.
fn set_text(label: &gtk::Label, text: &str, query: &Query) {
    label.set_visible(!text.is_empty());
    label.set_text(text);
    // Pango cannot use the colours of the style sheet.
    let (red, green, blue) = if adw::StyleManager::default().is_dark() {
        (0x7c, 0xc9, 0xba)
    } else {
        (0x23, 0x69, 0x5d)
    };
    let attributes = pango::AttrList::new();
    for range in query.highlights(text) {
        let color = pango::AttrColor::new_foreground(red * 257, green * 257, blue * 257);
        let bold = pango::AttrInt::new_weight(pango::Weight::Bold);
        let underline = pango::AttrInt::new_underline(pango::Underline::Single);
        for mut attribute in [color.upcast(), bold.upcast(), underline.upcast()] {
            attribute.set_start_index(range.start as u32);
            attribute.set_end_index(range.end as u32);
            attributes.insert(attribute);
        }
    }
    label.set_attributes(Some(&attributes));
}

/// Nothing is looked up on the disk, which could be slow or gone.
fn path_icon(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or_default();
    if name.is_empty() || !name.trim_start_matches('.').contains('.') {
        "folder-symbolic"
    } else {
        "text-x-generic-symbolic"
    }
}

fn file_name(path: &str) -> String {
    let path = path.trim_end_matches('/');
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.is_empty() { "/" } else { name }.to_owned()
}

/// The paths in the text of copied files, one in each line.
fn file_paths(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !matches!(*l, "" | "copy" | "cut"))
        .map(|line| {
            line.starts_with("file://")
                .then(|| gio::File::for_uri(line).path())
                .flatten()
                .map_or_else(|| line.to_owned(), |p| p.to_string_lossy().into_owned())
        })
        .collect()
}

/// Large thumbnails have twice the shown size. Small images keep theirs.
fn shown_size(width: u32, height: u32) -> (i32, i32) {
    let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scale = (f64::from(MAX_WIDTH) / width)
        .min(f64::from(MAX_HEIGHT) / height)
        .min(1.0);
    let scaled = |length: f64| ((length * scale).round() as i32).max(1);
    (scaled(width), scaled(height))
}

/// The part of a preview to show: its start, or the surroundings of the first
/// match when that would be out of sight.
fn excerpt(preview: &str, query: &Query) -> String {
    let first = query.highlights(preview).first().map_or(0, |r| r.start);
    let before = &preview[..first];
    let line = before.rfind('\n').map_or(0, |i| i + 1);
    let lines_before = before[..line]
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    if first <= VISIBLE_START && lines_before < PREVIEW_LINES {
        return compact(preview);
    }
    let start = if first - line <= VISIBLE_START {
        line
    } else {
        // A few words before the match.
        let near = before.ceil_char_boundary(first - 40);
        before[near..].find(' ').map_or(near, |i| near + i + 1)
    };
    format!("… {}", compact(&preview[start..]))
}

/// Drops blank lines and shared indentation, which waste the few lines shown.
fn compact(preview: &str) -> String {
    let lines: Vec<&str> = preview.lines().filter(|l| !l.trim().is_empty()).collect();
    let indent = lines
        .iter()
        .skip(1)
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .take(PREVIEW_LINES)
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                l.trim()
            } else {
                l.get(indent..).unwrap_or(l).trim_end()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_lose_blank_lines_and_shared_indentation() {
        assert_eq!(
            compact("fn a() {\n\n        let x;\n          y\n    }"),
            "fn a() {\n    let x;\n      y"
        );
        assert_eq!(compact("one line"), "one line");
        // The shared width can fall inside a wide space.
        assert_eq!(compact("a\n\u{3000}b\n c"), "a\n\u{3000}b\nc");
    }

    #[test]
    fn excerpts_show_the_match() {
        let query = Query::new("needle");
        let lines = "1\n2\n3\n4\n5 needle\n6";
        assert_eq!(excerpt(lines, &query), "… 5 needle\n6");
        assert_eq!(excerpt(lines, &Query::default()), "1\n2\n3");
        assert_eq!(excerpt("1\n2\n3\nneedle", &query), "… needle");
        assert_eq!(excerpt("1\n\n2\nneedle\n4", &query), "1\n2\nneedle");
        let long = format!("{}needle", "é word ".repeat(40));
        let shown = excerpt(&long, &query);
        assert!(shown.starts_with("… ") && shown.ends_with("needle") && shown.len() < 80);
        assert!(excerpt(&format!("{}needle", "é".repeat(200)), &query).contains("needle"));
    }

    #[test]
    fn copied_files_are_listed_by_path() {
        assert_eq!(
            file_paths("copy\nfile:///tmp/a%20b\n/tmp/c"),
            ["/tmp/a b", "/tmp/c"]
        );
        assert_eq!(file_name("/home/me/"), "me");
        assert_eq!(file_name("/"), "/");
        assert_eq!(path_icon("/etc/hosts.d/"), "folder-symbolic");
        assert_eq!(path_icon("/a/b.txt"), "text-x-generic-symbolic");
    }

    #[test]
    fn sizes_are_readable() {
        assert_eq!(with_separators(1_234_567), "1,234,567");
        assert_eq!(with_separators(999), "999");
        assert_eq!(shown_size(1600, 800), (176, 88));
        assert_eq!(shown_size(0, 5), (1, 5));
    }
}
