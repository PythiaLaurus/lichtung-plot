//! One deterministic gzip member wrapping the actual SVG publication.
use std::{
    io::{self, Write},
    sync::Arc,
};

use crate::{operation, Result};

#[derive(Default)]
struct Bytes(Vec<u8>);

impl Write for Bytes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.try_reserve(bytes.len()).map_err(io::Error::other)?;
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn encode(svg: &[u8], level: Option<u32>) -> Result<Arc<[u8]>> {
    let compression = level.map(flate2::Compression::new).unwrap_or_default();
    let mut gzip = flate2::GzBuilder::new()
        .mtime(0)
        .write(Bytes::default(), compression);
    for chunk in svg.chunks(64 * 1024) {
        operation::checkpoint()?;
        gzip.write_all(chunk)?;
    }
    let bytes = gzip.finish()?.0;
    operation::checkpoint()?;
    Ok(bytes.into())
}
