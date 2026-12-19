//! Keep every frame, including a lone frame, and specify each ANMF delay
//! directly. Static WebP supplies the compressed, word-padded image chunks.
use super::{Error, PixelBuffer, Result};

pub(super) struct Animation {
    bytes: Vec<u8>,
    exif: Vec<u8>,
}

fn size_error() -> Error {
    Error::Data("WebP animation exceeds the RIFF size limit".into())
}

impl Animation {
    pub(super) fn new(first: &PixelBuffer, count: u16) -> Self {
        let mut bytes = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0".to_vec();
        for n in [first.width(), first.height()] {
            bytes.extend(&(n - 1).to_le_bytes()[..3]);
        }
        bytes.extend(b"ANIM\x06\0\0\0\0\0\0\0");
        bytes.extend(count.to_le_bytes());
        Self {
            bytes,
            exif: Vec::new(),
        }
    }

    pub(super) fn push(&mut self, encoded: &[u8], ms: u32) -> Result<()> {
        let bytes = &mut self.bytes;
        let start = bytes.len();
        bytes.extend(b"ANMF\0\0\0\0");
        bytes.extend([0; 6]); // x, y
        bytes.extend_from_within(24..30); // canvas width and height minus one
        bytes.extend(&ms.to_le_bytes()[..3]);
        bytes.push(2); // replace, including transparent samples; no disposal

        let invalid = || Error::Render("unexpected static WebP chunk layout".into());
        let mut rest = encoded.get(12..).ok_or_else(invalid)?;
        let mut image = false;
        while !rest.is_empty() {
            let length = u32::from_le_bytes(rest.get(4..8).ok_or_else(invalid)?.try_into().unwrap())
                as usize;
            let padded = length.checked_add(8 + length % 2).ok_or_else(invalid)?;
            let (chunk, tail) = rest.split_at_checked(padded).ok_or_else(invalid)?;
            rest = tail;
            match &chunk[..4] {
                b"VP8X" => continue,
                b"EXIF" => {
                    if self.exif.is_empty() {
                        self.exif.extend(chunk);
                        bytes[20] |= 0x08;
                    }
                    continue;
                }
                b"ALPH" => bytes[20] |= 0x10,
                b"VP8 " => image = true,
                b"VP8L" => {
                    image = true;
                    // Lossless bitstream: signature, 14+14 dimension bits, alpha bit.
                    bytes[20] |= chunk.get(12).ok_or_else(invalid)? & 0x10;
                }
                _ => return Err(invalid()),
            }
            check_size(bytes.len(), chunk.len())?;
            bytes.extend(chunk);
        }
        if !image {
            return Err(invalid());
        }
        let size = u32::try_from(bytes.len() - start - 8).map_err(|_| size_error())?;
        bytes[start + 4..start + 8].copy_from_slice(&size.to_le_bytes());
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Vec<u8>> {
        let size = check_size(self.bytes.len(), self.exif.len())?;
        self.bytes.extend(self.exif);
        self.bytes[4..8].copy_from_slice(&size.to_le_bytes());
        Ok(self.bytes)
    }
}

// WebP limits RIFF File Size (excluding the first eight bytes) to 2^32 - 10.
fn check_size(current: usize, add: usize) -> Result<u32> {
    current
        .checked_add(add)
        .and_then(|n| u32::try_from(n - 8).ok())
        .filter(|&n| n <= u32::MAX - 9)
        .ok_or_else(size_error)
}
