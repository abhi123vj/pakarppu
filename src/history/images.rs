//! Copied images, kept as files next to the database.

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs::{self, DirBuilder, OpenOptions},
    io::{Cursor, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use image::{ImageFormat, ImageReader};
use tracing::warn;

use super::HistoryError;

/// Twice the size shown in the popup, for high-resolution screens.
const THUMBNAIL_WIDTH: u32 = 440;
const THUMBNAIL_HEIGHT: u32 = 176;
const THUMBNAIL_SUFFIX: &str = ".thumb.png";

/// A decoded preview of an image.
pub(super) struct Thumbnail {
    pub width: u32,
    pub height: u32,
    png: Vec<u8>,
}

/// Returns `None` for data that is not a supported image.
pub(super) fn thumbnail(data: &[u8]) -> Option<Thumbnail> {
    let image = decode(data)?;
    let (width, height) = (image.width(), image.height());
    let small = if width > THUMBNAIL_WIDTH || height > THUMBNAIL_HEIGHT {
        image.thumbnail(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT)
    } else {
        image
    };
    let mut png = Cursor::new(Vec::new());
    small.to_rgba8().write_to(&mut png, ImageFormat::Png).ok()?;
    Some(Thumbnail {
        width,
        height,
        png: png.into_inner(),
    })
}

/// A decoded image, reduced to a size that suits a preview.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Red, green, blue and alpha, one byte each.
    pub rgba: Vec<u8>,
}

/// Decodes an image so that no side is longer than `longest`.
pub(crate) fn picture(data: &[u8], longest: u32) -> Option<Picture> {
    let image = decode(data)?;
    let small = if image.width().max(image.height()) > longest {
        image.thumbnail(longest, longest)
    } else {
        image
    };
    let rgba = small.into_rgba8();
    Some(Picture {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// The decoder limits its memory use, so a crafted image cannot exhaust it.
fn decode(data: &[u8]) -> Option<image::DynamicImage> {
    ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()
}

pub(super) struct ImageStore {
    directory: PathBuf,
}

impl ImageStore {
    pub fn open(directory: PathBuf) -> Result<Self, HistoryError> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&directory)?;
        Ok(Self { directory })
    }

    /// Writes an image and its thumbnail and returns the file name.
    pub fn write(
        &self,
        hash: &[u8; 32],
        data: &[u8],
        thumbnail: &Thumbnail,
    ) -> Result<String, HistoryError> {
        let name = Self::name(hash);
        write_private(&self.path(&name), data)?;
        write_private(&self.thumbnail(&name), &thumbnail.png)?;
        Ok(name)
    }

    /// The file name of the image with this hash.
    pub fn name(hash: &[u8; 32]) -> String {
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn is_complete(&self, name: &str) -> bool {
        self.size(name) > 0 && self.thumbnail(name).is_file()
    }

    /// Size of an original image, or zero when it is missing.
    pub fn size(&self, name: &str) -> u64 {
        fs::metadata(self.path(name)).map_or(0, |m| m.len())
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, HistoryError> {
        Ok(fs::read(self.path(name))?)
    }

    pub fn thumbnail(&self, name: &str) -> PathBuf {
        self.directory.join(format!("{name}{THUMBNAIL_SUFFIX}"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.join(name)
    }

    /// Deletes files that belong to none of the images in `used`. This also
    /// cleans up after a crash between writing files and the database. A file
    /// that cannot be deleted does not keep the others, and is reported last.
    pub fn retain(&self, used: &HashSet<String>) -> Result<(), HistoryError> {
        let mut result = Ok(());
        for file in fs::read_dir(&self.directory)? {
            let file = file?;
            // Only files are ours. A folder here must not stop the start.
            if file.file_type()?.is_dir() {
                continue;
            }
            let path = file.path();
            let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
            let image = name.strip_suffix(THUMBNAIL_SUFFIX).unwrap_or(name);
            if !used.contains(image)
                && let Err(error) = fs::remove_file(&path)
            {
                warn!(%error, path = %path.display(), "could not delete an unused image");
                result = Err(error.into());
            }
        }
        result
    }
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(data)
}

#[cfg(test)]
pub(super) fn sample_png(width: u32, height: u32) -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    let image = image::RgbaImage::from_fn(width, height, |x, y| {
        image::Rgba([x as u8, y as u8, 90, 255])
    });
    assert!(image.write_to(&mut png, ImageFormat::Png).is_ok());
    png.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_fit_and_keep_the_proportions() {
        let shown = thumbnail(&sample_png(2000, 1000));
        let size = shown.as_ref().map(|t| (t.width, t.height));
        assert_eq!(size, Some((2000, 1000)));
        let small = shown.and_then(|t| image::load_from_memory(&t.png).ok());
        assert_eq!(small.map(|i| (i.width(), i.height())), Some((352, 176)));
    }

    #[test]
    fn small_images_are_not_enlarged() {
        let small =
            thumbnail(&sample_png(16, 16)).and_then(|t| image::load_from_memory(&t.png).ok());
        assert_eq!(small.map(|i| (i.width(), i.height())), Some((16, 16)));
    }

    #[test]
    fn broken_images_are_refused() {
        assert!(thumbnail(b"not an image").is_none());
        let mut cut = sample_png(200, 200);
        cut.truncate(60);
        assert!(thumbnail(&cut).is_none());
    }
}
