use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader};
use std::fmt;
use std::io::{Cursor, ErrorKind, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Debug)]
pub struct Rejected(pub String);
impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

pub fn inspect(data: &[u8], min: u32) -> Result<(u32, u32, &'static str)> {
    let reader = || ImageReader::new(Cursor::new(data)).with_guessed_format();
    let check = || -> Result<_> {
        let format = reader()?.format().context("unknown artwork format")?;
        let ext = match format {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::WebP => "webp",
            _ => anyhow::bail!("unsupported artwork format"),
        };
        let (w, h) = reader()?.into_dimensions()?;
        ensure!(
            u64::from(w) * u64::from(h) <= 40_000_000,
            "artwork exceeds 40 megapixels"
        );
        ensure!(w.min(h) >= min, "artwork {w}x{h} below {min}px minimum");
        reader()?.decode().context("invalid image data")?;
        Ok((w, h, ext))
    };
    check().map_err(|e| Rejected(format!("{e:#}")).into())
}

pub fn save(
    bytes: &[u8],
    requested: &Path,
    ext: &str,
    overwrite: bool,
    suffix: bool,
) -> Result<PathBuf> {
    let path = if let Some(e) = requested.extension() {
        ensure!(
            e.eq_ignore_ascii_case(ext) || ext == "jpg" && e.eq_ignore_ascii_case("jpeg"),
            "output extension does not match {ext} artwork"
        );
        requested.to_owned()
    } else {
        requested.with_extension(ext)
    };
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    if overwrite {
        tmp.persist(&path)?;
        return Ok(path);
    }
    let mut dest = path.clone();
    let mut index = 0;
    loop {
        let failed = match tmp.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(failed) => failed,
        };
        tmp = failed.file;
        // Some mounted filesystems support hard links but not exclusive rename.
        // Link the complete staged image; dropping tmp removes only its staging name.
        let error = if failed.error.kind() == ErrorKind::Unsupported {
            match std::fs::hard_link(tmp.path(), &dest) {
                Ok(()) => return Ok(dest),
                Err(error) => error,
            }
        } else {
            failed.error
        };
        if suffix && error.kind() == ErrorKind::AlreadyExists {
            index += 1;
            let mut name = path
                .file_stem()
                .context("missing output filename")?
                .to_os_string();
            name.push(format!(" ({index}).{ext}"));
            dest = path.with_file_name(name);
        } else {
            return Err(error)
                .with_context(|| format!("writing {} (overwrite disabled)", dest.display()));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_does_not_clobber() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("cover");
        let original = save(b"one", &p, "png", false, false).unwrap();
        assert!(save(b"two", &p, "png", false, false).is_err());
        let next = save(b"two", &p, "png", false, true).unwrap();
        assert_eq!(std::fs::read(original).unwrap(), b"one");
        assert_eq!(next.file_name().unwrap(), "cover (1).png");
    }
    #[test]
    fn minimum_applies_to_actual_pixels() {
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(10, 20)
            .write_to(&mut data, ImageFormat::Png)
            .unwrap();
        assert_eq!(inspect(data.get_ref(), 10).unwrap(), (10, 20, "png"));
        assert!(inspect(data.get_ref(), 11).is_err());
        assert!(inspect(&data.get_ref()[..24], 1).is_err());
    }
}
