//! Copied images, kept as files next to the database.

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Cursor, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use image::{DynamicImage, ImageError, ImageFormat, ImageReader, Limits};
use tracing::warn;

use super::HistoryError;

/// Twice the size shown in the popup, for high-resolution screens.
const THUMBNAIL_WIDTH: u32 = 440;
const THUMBNAIL_HEIGHT: u32 = 176;
const THUMBNAIL_SUFFIX: &str = ".thumb.png";
/// Ends the names of files that are not completely written.
const PARTIAL_SUFFIX: &str = ".partial";

/// Memory for decoding one image: about 40 megapixels with 8 bits per colour,
/// which is more than an 8K screen has.
const DECODER_MEMORY: u64 = 160 * 1024 * 1024;

/// The size of an image and a small version of it.
pub(super) struct Thumbnail {
    pub width: u32,
    pub height: u32,
    /// `None` when decoding the image would take too much memory.
    png: Option<Vec<u8>>,
}

/// Returns `None` for data that is not a supported image.
pub(super) fn thumbnail(data: &[u8]) -> Option<Thumbnail> {
    let image = match decode(data) {
        Ok(image) => image,
        Err(ImageError::Limits(_)) => {
            let (width, height) = reader(data).ok()?.into_dimensions().ok()?;
            return Some(Thumbnail {
                width,
                height,
                png: None,
            });
        }
        Err(_) => return None,
    };
    let (width, height) = (image.width(), image.height());
    let small = if width > THUMBNAIL_WIDTH || height > THUMBNAIL_HEIGHT {
        image.thumbnail(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT)
    } else {
        image
    };
    let mut png = Cursor::new(Vec::new());
    small
        .into_rgba8()
        .write_to(&mut png, ImageFormat::Png)
        .ok()?;
    Some(Thumbnail {
        width,
        height,
        png: Some(png.into_inner()),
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
    let image = decode(data).ok()?;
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

fn decode(data: &[u8]) -> Result<DynamicImage, ImageError> {
    reader(data)?.decode()
}

/// The decoder limits its memory use, so a crafted image cannot exhaust it.
fn reader(data: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>, ImageError> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODER_MEMORY);
    reader.limits(limits);
    Ok(reader)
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

    /// Writes an image and its thumbnail and returns the file name. Both are
    /// safely on the disk afterwards, before the database refers to them.
    pub fn write(
        &self,
        hash: &[u8; 32],
        data: &[u8],
        thumbnail: &Thumbnail,
    ) -> Result<String, HistoryError> {
        let name = Self::name(hash);
        write_whole(&self.path(&name), data)?;
        if let Some(png) = &thumbnail.png {
            write_whole(&self.thumbnail_path(&name), png)?;
        }
        File::open(&self.directory)?.sync_all()?;
        Ok(name)
    }

    /// The file name of the image with this hash.
    pub fn name(hash: &[u8; 32]) -> String {
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Whether an image of this size is stored with its thumbnail. An image
    /// without one is stored again, which is cheap as it is not decoded.
    pub fn is_complete(&self, name: &str, size: usize) -> bool {
        self.size(name) == size as u64 && self.thumbnail(name).is_some()
    }

    /// Size of an original image, or zero when it is missing.
    pub fn size(&self, name: &str) -> u64 {
        fs::metadata(self.path(name)).map_or(0, |m| m.len())
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, HistoryError> {
        Ok(fs::read(self.path(name))?)
    }

    /// The small version of an image, if there is one.
    pub fn thumbnail(&self, name: &str) -> Option<PathBuf> {
        Some(self.thumbnail_path(name)).filter(|path| path.is_file())
    }

    fn thumbnail_path(&self, name: &str) -> PathBuf {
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

/// Writes a file that only the user can read. A crash leaves the old file or
/// the new one, but never a part of it.
fn write_whole(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(PARTIAL_SUFFIX);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&partial)?;
    file.write_all(data)?;
    file.sync_all()?;
    fs::rename(partial, path)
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
        let small = shown.and_then(|t| image::load_from_memory(&t.png?).ok());
        assert_eq!(small.map(|i| (i.width(), i.height())), Some((352, 176)));
    }

    #[test]
    fn small_images_are_not_enlarged() {
        let small =
            thumbnail(&sample_png(16, 16)).and_then(|t| image::load_from_memory(&t.png?).ok());
        assert_eq!(small.map(|i| (i.width(), i.height())), Some((16, 16)));
    }

    #[test]
    fn broken_images_are_refused() {
        assert!(thumbnail(b"not an image").is_none());
        let mut cut = sample_png(200, 200);
        cut.truncate(60);
        assert!(thumbnail(&cut).is_none());
    }

    #[test]
    fn an_image_that_needs_too_much_memory_keeps_its_size() {
        // One colour channel, so that the test itself stays small.
        let mut png = Cursor::new(Vec::new());
        let image = image::GrayImage::new(13_000, 13_000);
        assert!(image.write_to(&mut png, ImageFormat::Png).is_ok());
        let png = png.into_inner();
        let shown = thumbnail(&png);
        assert!(shown.is_some_and(|t| (t.width, t.height) == (13_000, 13_000) && t.png.is_none()));
        assert!(picture(&png, 1600).is_none());
    }
}
