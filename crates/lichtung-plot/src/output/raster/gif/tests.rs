use super::*;
use crate::{
    output::{Format, GifOptions, PixelFormat, PngSizing, RowOrder},
    recipe::codec::{Codec, Encode},
    style::OpaqueColor,
    Drawing,
};
use toml_edit::{DocumentMut, Item};

fn samples(values: &[[u8; 4]]) -> PixelBuffer {
    PixelBuffer::new(
        values.as_flattened().to_vec(),
        u32::try_from(values.len()).unwrap(),
        1,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    )
}

fn read(bytes: &[u8]) -> Frame<'static> {
    assert_eq!(&bytes[..6], b"GIF89a");
    assert!(!bytes.windows(11).any(|w| w == b"NETSCAPE2.0"));
    let mut decoder = gif::DecodeOptions::new();
    decoder.set_color_output(gif::ColorOutput::RGBA);
    let mut reader = decoder.read_info(bytes).unwrap();
    let frame = reader.read_next_frame().unwrap().unwrap().clone();
    assert_eq!(
        (frame.width, frame.height),
        (reader.width(), reader.height())
    );
    assert_eq!(frame.delay, 0);
    assert!(reader.read_next_frame().unwrap().is_none());
    frame
}

#[test]
fn exact_capacity_reserves_transparency_and_auto_quantizes_only_overflow() -> Result<()> {
    let exact = Gif {
        palette: GifPalette::Exact,
        ..Gif::default()
    };
    let mut colors: Vec<_> = (0..=255).map(|i| [i, 0, 0, 255]).collect();
    let opaque = read(&encode(&samples(&colors), &exact)?);
    assert_eq!(opaque.buffer.as_ref(), colors.as_flattened());
    assert!(opaque.transparent.is_none());
    colors[255] = [0; 4];
    let pixels = samples(&colors);
    let bytes = encode(&pixels, &exact)?;
    assert_eq!(bytes, encode(&pixels, &Gif::default())?);
    let frame = read(&bytes);
    assert_eq!(frame.buffer.as_ref(), colors.as_flattened());
    assert!(frame.transparent.is_some());
    colors.push([255, 0, 0, 255]);
    let pixels = samples(&colors);
    assert!(encode(&pixels, &exact).is_err());
    let auto = encode(&pixels, &Gif::default())?;
    assert_eq!(auto, encode(&pixels, &Gif::default())?);
    let frame = read(&auto);
    for (pixel, source) in frame.buffer.chunks_exact(4).zip(colors) {
        assert_eq!(pixel[3], source[3]);
    }
    Ok(())
}

#[test]
fn threshold_compares_actual_sample_opacity_and_diffusion_stops_at_holes() -> Result<()> {
    let pixels = samples(&[
        [100, 100, 100, 128],
        [100, 100, 100, 127],
        [100, 100, 100, 255],
        [100, 100, 100, 255],
    ]);
    assert!(encode(&pixels, &Gif::default()).is_err());
    let mut options = Gif {
        threshold: Some(128. / 255.),
        palette: GifPalette::Supplied(vec![
            OpaqueColor::rgb(0, 0, 0),
            OpaqueColor::rgb(255, 255, 255),
        ]),
        ..Gif::default()
    };
    let black = [0, 0, 0, 255];
    let clear = [0; 4];
    let white = [255; 4];
    assert_eq!(
        read(&encode(&pixels, &options)?).buffer.as_ref(),
        [black, clear, black, black].as_flattened()
    );
    options.dither = GifDither::FloydSteinberg;
    assert_eq!(
        read(&encode(&pixels, &options)?).buffer.as_ref(),
        [black, clear, black, white].as_flattened()
    );
    options.palette = GifPalette::Supplied(vec![OpaqueColor::rgb(0, 0, 0); 256]);
    assert!(encode(&pixels, &options).is_err());
    options.threshold = Some(0.);
    assert!(read(&encode(&samples(&[clear]), &options)?)
        .transparent
        .is_none());
    Ok(())
}

#[test]
fn publication_samples_native_size_and_writes_comment_subblocks() -> Result<()> {
    let out = Drawing::new().size(96, 48).render()?;
    let format = Format::from_path("drawing.GIF")?;
    assert_eq!(format.mime_type(), "image/gif");
    let frame = read(&out.encode(format)?);
    assert_eq!((frame.width, frame.height), (300, 150));
    let mut writer = vec![];
    let options = GifOptions::default()
        .sizing(PngSizing::Width(4))
        .transparent(true)
        .matte(OpaqueColor::rgb(1, 2, 3))
        .comment("x".repeat(256));
    out.write_to(&mut writer, options.clone())?;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("drawing.png.gif");
    out.gif_with_options(dir.path().join("drawing.png"), options.clone())?;
    assert_eq!(std::fs::read(&path).unwrap(), writer);
    assert!(out
        .gif_with_options(&path, GifOptions::default().threshold(2.))
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), writer);
    assert_eq!(writer.as_slice(), out.encode(options)?.as_ref());
    let mut comment = vec![0x21, 0xfe, 255];
    comment.extend([b'x'; 255]);
    comment.extend([1, b'x', 0]);
    assert!(writer.windows(comment.len()).any(|w| w == comment));
    let frame = read(&writer);
    assert_eq!((frame.width, frame.height), (4, 2));
    assert_eq!(frame.buffer.as_ref(), [1, 2, 3, 255].repeat(8));
    let clear = read(&out.encode(Format::gif().transparent(true))?);
    assert!(clear.buffer.chunks_exact(4).all(|px| px[3] == 0));
    Ok(())
}

#[test]
fn recipe_round_trip_and_static_validation_precede_stream_writes() -> Result<()> {
    let format = Format::from(
        GifOptions::default()
            .palette(GifPalette::Supplied(vec![OpaqueColor::rgb(0, 1, 2)]))
            .dither(GifDither::FloydSteinberg)
            .threshold(0.5)
            .comment("trace")
            .sizing(PngSizing::Scale(2.)),
    );
    assert_eq!(Format::decode(&Item::Value(format.encode()), None)?, format);
    for field in [
        "fps=1",
        "duration=1",
        "loop_count=1",
        "dpi=300",
        "palette=[]",
        "threshold=1.1",
        "threshold=0.5\nmatte='#ffffff'",
    ] {
        let doc = format!("device='gif'\n{field}")
            .parse::<DocumentMut>()
            .unwrap();
        assert!(Format::decode(doc.as_item(), None).is_err(), "{field}");
    }
    let out = Drawing::new().size(3, 2).render()?;
    let mut writer = Vec::new();
    for option in [
        GifOptions::default().threshold(f64::NAN),
        GifOptions::default()
            .threshold(0.)
            .matte(OpaqueColor::rgb(0, 0, 0)),
        GifOptions::default().sizing(PngSizing::Dpi(72.)),
        GifOptions::default().sizing(PngSizing::Height(0)),
        GifOptions::default().sizing(PngSizing::Width(65536)),
        GifOptions::default()
            .transparent(true)
            .palette(GifPalette::Supplied(vec![OpaqueColor::rgb(0, 0, 0); 256])),
    ] {
        assert!(out.write_to(&mut writer, option).is_err());
        assert!(writer.is_empty());
    }
    Ok(())
}
