//! Single-image encoders consume the same final samples as pixel reads.
use super::PixelBuffer;
use crate::{operation, Error, Result};

pub(super) mod bmp;
pub(super) mod ppm;
pub(super) mod sgi;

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
