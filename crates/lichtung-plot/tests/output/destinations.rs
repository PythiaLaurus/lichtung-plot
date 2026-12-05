use super::*;
use lichtung_plot::{
    composition::{compose, ImageAsset},
    errors::{OperationEffect, OperationPhase},
    operation::{CancelToken, OperationOptions},
    output::{Format, PixelFormat, PixelOptions, PixelTarget, RowOrder},
    style::OpaqueColor,
    Error, Output,
};
use std::{
    io::{self, Write},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

fn badge() -> lichtung_plot::composition::Composite {
    let asset=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="1" fill="red" fill-opacity="0.5"/><rect y="1" width="2" height="1" fill="blue"/></svg>"#).unwrap();
    compose(&asset, []).unwrap()
}

#[test]
fn all_destinations_share_the_same_frozen_encoder_and_explicit_defaults() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let (x, y) = fixture_values();
    let plot = Plot::scatter(x, y).size(480, 360).x_tick_format(
        lichtung_plot::NumericFormat::default().value_function(move |context| {
            counter.fetch_add(1, Ordering::Relaxed);
            context.format_builtin()
        }),
    );
    let output = plot.render().unwrap();
    let initial = calls.load(Ordering::Relaxed);
    assert!(initial > 0);
    let directory = tempfile::tempdir().unwrap();
    for format in [
        Format::svg().preserve_text(true),
        Format::svg(),
        Format::png()
            .sizing(PngSizing::Width(240))
            .compression(PngCompression::Fast),
    ] {
        let path = directory.path().join(format!("image{}", format.suffix()));
        let bytes = output.encode(format.clone()).unwrap();
        let mut stream = ShortWriter {
            bytes: Vec::new(),
            fail_after: None,
        };
        output.write_to(&mut stream, format.clone()).unwrap();
        output.save_with(&path, format).unwrap();
        assert_eq!(bytes.as_ref(), stream.bytes);
        assert_eq!(bytes.as_ref(), std::fs::read(path).unwrap());
    }
    assert_eq!(calls.load(Ordering::Relaxed), initial);
    let same_a = output.encode(Format::svg()).unwrap();
    let same_b = output.encode(Format::svg()).unwrap();
    assert!(Arc::ptr_eq(&same_a, &same_b));
    assert!(output.encode(Format::png().preserve_text(false)).is_err());
    assert!(output
        .encode(Format::svg().sizing(PngSizing::Source))
        .is_err());

    let flat = badge();
    let bytes = flat.encode(Format::png()).unwrap();
    assert_eq!(png_dimensions(&bytes), (2, 2));
    assert_eq!(png_phys(&bytes), None);
    let bytes = flat.encode(Format::from(PngOptions::default())).unwrap();
    assert_eq!(png_dimensions(&bytes), (6, 6));
    assert_eq!(png_phys(&bytes), Some((11811, 11811, 1)));
    assert_eq!(bytes, flat.output().encode(Format::png()).unwrap());
}

struct ShortWriter {
    bytes: Vec<u8>,
    fail_after: Option<usize>,
}
impl Write for ShortWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let limit = self
            .fail_after
            .map_or(3, |limit| limit.saturating_sub(self.bytes.len()).min(3));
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
        fail_after: Some(7),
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
    let mut retry = Vec::new();
    output.write_to(&mut retry, format).unwrap();
    assert_eq!(retry, expected.as_ref());
}

#[test]
fn pixel_reads_keep_color_alpha_density_and_actual_storage_layout() {
    let scene = badge();
    let pixels = scene.pixels().unwrap();
    assert_eq!(
        (pixels.width(), pixels.height(), pixels.stride()),
        (2, 2, 8)
    );
    assert_eq!(pixels.pixel_format(), PixelFormat::Rgba8);
    assert_eq!(pixels.row_order(), RowOrder::TopDown);
    assert_eq!(pixels.dpi(), None);
    let red = [255, 0, 0, 128];
    let blue = [0, 0, 255, 255];
    assert_eq!(pixels.as_bytes(), [red, red, blue, blue].concat());
    let premultiplied = scene
        .pixels_with_options(
            PixelOptions::default()
                .pixel_format(PixelFormat::PremultipliedBgra8)
                .row_order(RowOrder::BottomUp),
        )
        .unwrap();
    assert_eq!(
        premultiplied.as_bytes(),
        [
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 128, 128],
            [0, 0, 128, 128]
        ]
        .concat()
    );
    assert!(scene
        .pixels_with_options(PixelOptions::default().pixel_format(PixelFormat::Rgb8))
        .is_err());
    let matte = scene
        .pixels_with_options(
            PixelOptions::default()
                .pixel_format(PixelFormat::Rgb8)
                .matte(OpaqueColor::rgb(255, 255, 255)),
        )
        .unwrap();
    assert_eq!(
        matte.as_bytes(),
        [[255, 127, 127], [255, 127, 127], [0, 0, 255], [0, 0, 255]].concat()
    );

    let mut target = [99; 24];
    scene
        .pixels_into(PixelTarget::rgba8(&mut target[2..22], 2, 2, 12).unwrap())
        .unwrap();
    assert_eq!(&target[2..10], &[red, red].concat());
    assert_eq!(&target[14..22], &[blue, blue].concat());
    assert_eq!(&target[..2], &[99; 2]);
    assert_eq!(&target[10..14], &[99; 4]);
    assert_eq!(&target[22..], &[99; 2]);
    let mut reversed = [7; 20];
    scene
        .pixels_into(PixelTarget::rgba8(&mut reversed, 2, 2, -12).unwrap())
        .unwrap();
    assert_eq!(&reversed[..8], &[blue, blue].concat());
    assert_eq!(&reversed[8..12], &[7; 4]);
    assert_eq!(&reversed[12..], &[red, red].concat());
    let mut short = [11; 19];
    assert!(PixelTarget::rgba8(&mut short, 2, 2, 12).is_err());
    assert_eq!(short, [11; 19]);
    let mut wrong = [12; 24];
    assert!(scene
        .pixels_into(PixelTarget::rgba8(&mut wrong, 3, 2, 12).unwrap())
        .is_err());
    assert_eq!(wrong, [12; 24]);

    let asset = ImageAsset::from_pixels(pixels.clone()).unwrap();
    let again = compose(asset, []).unwrap().pixels().unwrap();
    assert_eq!(again.as_bytes(), pixels.as_bytes());

    // A valid uniformly sampled pair need not equal either of the width or
    // height modes, whose companion dimension rounds outward.
    let tall = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="11"><rect width="2" height="11" fill="green"/></svg>"#).unwrap();
    let tall = compose(tall, []).unwrap();
    let sampled = tall
        .pixels_with_options(PixelOptions::default().sizing(PngSizing::Scale(0.7)))
        .unwrap();
    assert_eq!((sampled.width(), sampled.height()), (1, 8));
    let mut target = [0; 32];
    tall.pixels_into(PixelTarget::rgba8(&mut target, 1, 8, 4).unwrap())
        .unwrap();
    assert_eq!(target.as_slice(), sampled.as_bytes());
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
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, 0);
}

#[test]
fn a_large_vector_root_can_be_sampled_to_a_small_actual_target() {
    let (x, y) = fixture_values();
    let output: Output = Plot::scatter(x, y).size(12000, 9000).render().unwrap();
    let bytes = output
        .encode(Format::png().sizing(PngSizing::Width(800)))
        .unwrap();
    assert_eq!(png_dimensions(&bytes), (800, 600));
    assert!(output
        .encode(Format::png().sizing(PngSizing::Source))
        .is_err());
    assert_eq!((output.width(), output.height()), (12000., 9000.));
}
