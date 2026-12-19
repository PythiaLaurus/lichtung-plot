//! Account for a whole publication, including headers and trailers emitted
//! in separate calls. Only the caller owns the underlying stream.

use std::io::{self, Write};

use crate::{
    errors::{ErrorContext, OperationEffect, OperationFailure, OperationPhase},
    operation, Error, Result,
};

/// Mark an I/O error from a foreign writer whose failed call may already have
/// written bytes. Bindings use this for native host exceptions, not ordinary
/// conforming Rust `Write` implementations.
#[doc(hidden)]
pub fn unconfirmed_stream_write(cause: io::Error) -> io::Error {
    io::Error::other(UnconfirmedWrite(cause))
}

#[derive(Debug, thiserror::Error)]
#[error(transparent)]
struct UnconfirmedWrite(io::Error);

struct Stream<'a> {
    writer: &'a mut dyn Write,
    confirmed: u64,
    uncertain: bool,
}

impl Write for Stream<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let remaining = usize::try_from(u64::MAX - self.confirmed).unwrap_or(usize::MAX);
        if remaining == 0 {
            return Err(io::Error::other("stream position exceeds u64"));
        }
        let chunk = &bytes[..bytes.len().min(64 * 1024).min(remaining)];
        let count = operation::external(|| self.writer.write(chunk))
            .map_err(|error| self.writer_error(error))?;
        if count > chunk.len() {
            self.uncertain = true;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "writer reported more bytes than supplied",
            ));
        }
        self.confirmed += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        // The bridge has no buffering of its own. An encoder finishing its
        // buffers must not flush an enclosing application stream.
        Ok(())
    }
}

impl Stream<'_> {
    // Record uncertainty before the device can translate an exception or
    // attach its own context. Return the original cause to the device.
    fn writer_error(&mut self, error: io::Error) -> io::Error {
        if !error
            .get_ref()
            .is_some_and(<dyn std::error::Error + Send + Sync>::is::<UnconfirmedWrite>)
        {
            return error;
        }
        self.uncertain = true;
        error
            .into_inner()
            .expect("checked host I/O cause")
            .downcast::<UnconfirmedWrite>()
            .expect("checked host write failure")
            .0
    }

    fn failure(&self, cause: Error) -> Error {
        if self.confirmed == 0 && !self.uncertain {
            return cause;
        }
        let phase = operation::current_phase().unwrap_or(OperationPhase::Write);
        Error::Operation(Box::new(OperationFailure::new(
            phase,
            ErrorContext::new().with_operation(phase),
            OperationEffect::StreamPrefix {
                confirmed_bytes: self.confirmed,
                may_have_more: self.uncertain,
            },
            cause,
        )))
    }
}

pub(in crate::output) fn with_stream<T>(
    writer: &mut dyn Write,
    publish: impl FnOnce(&mut dyn Write) -> Result<T>,
) -> Result<T> {
    let mut stream = Stream {
        writer,
        confirmed: 0,
        uncertain: false,
    };
    publish(&mut stream).map_err(|cause| stream.failure(cause))
}

pub(crate) fn write_stream(writer: &mut dyn Write, mut bytes: &[u8]) -> Result<()> {
    with_stream(writer, |stream| {
        while !bytes.is_empty() {
            operation::checkpoint()?;
            match stream.write(bytes) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                Ok(count) => bytes = &bytes[count..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_translation_preserves_uncertainty_even_before_first_confirmation() {
        struct Foreign;
        impl Write for Foreign {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(unconfirmed_stream_write(io::Error::from_raw_os_error(28)))
            }
            fn flush(&mut self) -> io::Result<()> {
                unreachable!()
            }
        }
        let Err(Error::Operation(failure)) = with_stream(&mut Foreign, |stream| {
            let cause = stream.write_all(b"header").unwrap_err();
            assert_eq!(cause.raw_os_error(), Some(28));
            Err::<(), _>(Error::Render("device header failed".into()))
        }) else {
            panic!("a translated exception must not erase the possible write")
        };
        assert_eq!(
            failure.effect(),
            &OperationEffect::StreamPrefix {
                confirmed_bytes: 0,
                may_have_more: true
            }
        );
        assert!(matches!(failure.cause(), Error::Render(_)));
    }

    #[test]
    fn trailer_failure_reports_all_writes_in_the_finishing_phase() {
        let mut bytes = Vec::new();
        let failure = operation::run(&operation::OperationOptions::default(), || {
            with_stream(&mut bytes, |stream| {
                operation::phase(OperationPhase::Begin)?;
                stream.write_all(b"header")?;
                operation::phase(OperationPhase::Write)?;
                stream.write_all(b"page")?;
                operation::phase(OperationPhase::Finish)?;
                stream.write_all(b"end")?;
                Err::<(), _>(Error::Render("incomplete index".into()))
            })
        });
        let Err(Error::Operation(failure)) = failure else {
            panic!("missing external stream effect");
        };
        assert_eq!(bytes, b"headerpageend");
        assert_eq!(failure.phase(), OperationPhase::Finish);
        assert_eq!(
            *failure.effect(),
            OperationEffect::StreamPrefix {
                confirmed_bytes: 13,
                may_have_more: false,
            }
        );
        assert!(matches!(failure.cause(), Error::Render(_)));
    }
}
