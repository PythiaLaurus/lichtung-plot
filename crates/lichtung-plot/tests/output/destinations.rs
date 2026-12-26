use lichtung_plot::{
    composition::{compose, ImageAsset},
    errors::{OperationEffect, OperationPhase},
    operation::{CancelToken, OperationOptions},
    output::{Format, PixelFormat, PixelOptions, PixelTarget, RowOrder},
    Error,
};
use std::io::{self, Write};

fn badge() -> lichtung_plot::composition::Composite {
    let asset=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="1" fill="red" fill-opacity="0.5"/><rect y="1" width="2" height="1" fill="blue"/></svg>"#).unwrap();
    compose(&asset, []).unwrap()
}

struct ShortWriter {
    bytes: Vec<u8>,
    fail_after: usize,
    interrupted: bool,
}
impl Write for ShortWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.interrupted && !self.bytes.is_empty() {
            self.interrupted = true;
            return Err(io::ErrorKind::Interrupted.into());
        }
        let limit = self.fail_after.saturating_sub(self.bytes.len()).min(3);
        if limit == 0 {
            return Err(io::Error::from_raw_os_error(28));
        }
        let count = limit.min(bytes.len());
        self.bytes.extend_from_slice(&bytes[..count]);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        panic!("publication must not flush the caller")
    }
}

#[test]
fn failed_short_stream_reports_its_actual_confirmed_prefix_and_retries() {
    let output = badge().output().clone();
    let format = Format::svg();
    let expected = output.encode(format.clone()).unwrap();
    let mut writer = ShortWriter {
        bytes: Vec::new(),
        interrupted: false,
        fail_after: 7,
    };
    let Error::Operation(failure) = output.write_to(&mut writer, format.clone()).unwrap_err()
    else {
        panic!("actual prefix required")
    };
    assert_eq!(failure.phase(), OperationPhase::Write);
    assert_eq!(
        *failure.effect(),
        OperationEffect::StreamPrefix {
            confirmed_bytes: 7,
            may_have_more: false
        }
    );
    assert!(matches!(failure.cause(), Error::Io(error) if error.raw_os_error()==Some(28)));
    assert_eq!(writer.bytes, expected[..7]);
    let mut retry = ShortWriter {
        bytes: Vec::new(),
        interrupted: false,
        fail_after: expected.len(),
    };
    output.write_to(&mut retry, format).unwrap();
    assert_eq!(retry.bytes, expected.as_ref());
}

#[test]
fn negative_stride_starts_at_the_last_row_and_skips_padding() {
    let mut bytes = [7; 20];
    let target = PixelTarget::rgba8(&mut bytes, 2, 2, -12).unwrap();
    badge().pixels_into(target).unwrap();
    assert_eq!(
        bytes,
        [0, 0, 255, 255, 0, 0, 255, 255, 7, 7, 7, 7, 255, 0, 0, 128, 255, 0, 0, 128,]
    );
}

#[test]
fn pixel_target_cancellation_after_first_row_reports_an_indeterminate_active_region() {
    let scene = badge();
    let token = CancelToken::new();
    let options = OperationOptions::default().cancellation(token.clone());
    let mut rows = Vec::new();
    let mut writer = |row, samples: &[u8], attempted: &mut bool| {
        *attempted = true;
        rows.push((row, samples.to_vec()));
        token.cancel();
        Ok(())
    };
    let target =
        PixelTarget::host_rows(2, 2, PixelFormat::Rgba8, RowOrder::TopDown, &mut writer).unwrap();
    let Error::Operation(failure) = scene
        .pixels_into_with_options_with_operation(target, PixelOptions::default(), &options)
        .unwrap_err()
    else {
        panic!("actual pixel effect required")
    };
    assert_eq!(*failure.effect(), OperationEffect::PixelTargetIndeterminate);
    assert!(matches!(failure.cause(), Error::Cancelled));
    assert_eq!(failure.phase(), OperationPhase::Write);
    assert_eq!(rows, [(0, vec![255, 0, 0, 128, 255, 0, 0, 128])]);
}
