//! Single-image encoders consume the same final samples as pixel reads.
use super::PixelBuffer;
use crate::{operation, Error, Result};

pub(super) mod bmp;
pub(super) mod density;
pub(super) mod gif;
pub(super) mod images;
pub(super) mod jpeg;
pub(super) mod ppm;
pub(super) mod sgi;
pub(super) mod tiff;
pub(super) mod timed;
pub(super) mod webp;

fn buffer(capacity: usize) -> Result<Vec<u8>> {
    operation::checkpoint()?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(capacity)
        .map_err(|e| Error::Render(format!("raster output reservation: {e}").into()))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod continuous_tests;
