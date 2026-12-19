use std::{borrow::Cow, sync::Arc};

use super::{Error, Format, PngSizing, Result};

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ImageMetadata {
    pub icc: Option<Arc<[u8]>>,
    pub exif: Option<Arc<[u8]>>,
    pub xmp: Option<Arc<str>>,
}

impl ImageMetadata {
    pub(in crate::output) fn validate(&self) -> Result<()> {
        if let Some(bytes) = &self.icc {
            if bytes.len() < 128
                || bytes.len() > (u32::MAX - 128) as usize
                || bytes[16..20] != *b"RGB "
                || bytes[36..40] != *b"acsp"
                || u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize != bytes.len()
            {
                return Err(Error::Data("expected a complete RGB ICC profile".into()));
            }
            let profile = moxcms::ColorProfile::new_from_slice(bytes)
                .map_err(|e| Error::Data(format!("invalid RGB ICC profile: {e}").into()))?;
            if profile.cicp.is_some_and(|cicp| {
                matches!(
                    cicp.transfer_characteristics,
                    moxcms::TransferCharacteristics::Smpte2084
                        | moxcms::TransferCharacteristics::Hlg
                )
            }) {
                return Err(Error::Data(
                    "HDR ICC profile conflicts with sRGB image samples".into(),
                ));
            }
        }
        if let Some(bytes) = &self.exif {
            if bytes.len() > (u32::MAX - 4) as usize {
                return Err(Error::Data("AVIF Exif exceeds 32-bit item length".into()));
            }
            validate_exif(bytes.strip_prefix(b"Exif\0\0").unwrap_or(bytes))?;
        }
        if let Some(xml) = &self.xmp {
            if xml.len() > u32::MAX as usize {
                return Err(Error::Data("AVIF XMP exceeds 32-bit item length".into()));
            }
            roxmltree::Document::parse(xml)
                .map_err(|e| Error::Data(format!("invalid AVIF XMP XML: {e}").into()))?;
        }
        Ok(())
    }
}

// Check TIFF byte order, the entire first directory and out-of-line field
// ranges before passing Exif to libavif, which otherwise ignores parse failures.
fn validate_exif(tiff: &[u8]) -> Result<()> {
    let invalid = || Error::Data("invalid AVIF Exif TIFF directory or field".into());
    let le = match tiff.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return Err(invalid()),
    };
    let word = |b: &[u8]| {
        if le {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        }
    };
    let offset = |b: &[u8]| {
        let bytes = b[..4].try_into().unwrap();
        (if le {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }) as usize
    };
    let start = offset(tiff.get(4..8).ok_or_else(invalid)?);
    let directory = tiff
        .get(start..)
        .filter(|d| start >= 8 && d.len() >= 6)
        .ok_or_else(invalid)?;
    let end = 2 + usize::from(word(directory)) * 12;
    if directory.len() < end + 4 {
        return Err(invalid());
    }
    for entry in directory[2..end].chunks_exact(12) {
        let kind = word(&entry[2..]);
        let width = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return Err(invalid()),
        };
        let count = offset(&entry[4..]);
        let len = count.checked_mul(width).ok_or_else(invalid)?;
        let pos = offset(&entry[8..]);
        if len > 4 && (pos < 8 || pos > tiff.len() || len > tiff.len() - pos) {
            return Err(invalid());
        }
        if word(entry) == 0x112 && (kind != 3 || count != 1 || word(&entry[8..]) != 1) {
            return Err(Error::Data(
                "AVIF Exif orientation must match the rendered top-down image".into(),
            ));
        }
    }
    Ok(())
}

impl Format {
    pub(in crate::output) fn exif_bytes(&self) -> Result<Cow<'_, [u8]>> {
        if let Some(PngSizing::Dpi(dpi)) = self.sizing {
            return self.avif_exif(dpi).map(Cow::Owned);
        }
        Ok(Cow::Borrowed(
            self.image_metadata
                .as_ref()
                .and_then(|m| m.exif.as_deref())
                .unwrap_or_default(),
        ))
    }

    pub(in crate::output) fn avif_exif(&self, dpi: f64) -> Result<Vec<u8>> {
        if self
            .image_metadata
            .as_ref()
            .is_some_and(|m| m.exif.is_some())
        {
            return Err(Error::Data("AVIF explicit Exif conflicts with DPI".into()));
        }
        crate::output::raster::density::exif(dpi)
    }
}
