mod tiles;

use lichtung_plot::{
    coordinates::Transform2D,
    elements::Path2D,
    layout::{Insets, Length, Rect, SizeUnit},
    output::{ExportRegion, Format, Graphics, Pages, PrintOptions, PrintText},
    style::{BlendMode, FillRule, OpaqueColor},
    Color, Element, Output, Plot, Result,
};

const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

fn block(x: f64, y: f64, w: f64, h: f64, color: Color) -> Result<Element> {
    Ok(Element::path(Path2D::rect(x, y, w, h)?)
        .transform(Transform2D::figure_px())
        .fill_paint(color)
        .no_stroke())
}

fn group() -> Result<Output> {
    let red = Element::group([
        block(12., 10., 64., 48., RED)?,
        block(52., 10., 56., 48., RED)?,
    ])
    .composite(0.5, BlendMode::Normal)?;
    Plot::drawing()
        .size(144, 96)
        .add(block(8., 8., 104., 54., BLUE)?)?
        .add(red)?
        .add(block(60., 20., 10., 12., Color::rgb(0, 255, 0))?)?
        .render()
}

fn first_image(ps: &str) -> Vec<u8> {
    let hex = ps
        .split_once(" image\n")
        .unwrap()
        .1
        .split_once('>')
        .unwrap()
        .0;
    let compact = hex.split_whitespace().collect::<String>();
    (0..compact.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&compact[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn postscript_replays_the_actual_prefix_and_applies_group_alpha_once() -> Result<()> {
    let figure = group()?;
    let opts = PrintOptions::default().raster_dpi(192.).transparent(true);
    for format in [opts.clone().ps(), opts.clone().eps()] {
        let data = figure.encode(format.clone())?;
        let ps = std::str::from_utf8(&data).unwrap();
        assert!(ps.contains("/Width 192 /Height 96"));
        assert_eq!(ps.matches(" image\n").count(), 1);
        let pixels = first_image(ps);
        assert_eq!(pixels.len(), 192 * 96 * 3);
        assert!(pixels.chunks_exact(3).all(|p| p == [128, 0, 128]));
        assert!(ps
            .split_once(" image\n")
            .unwrap()
            .1
            .contains("0 1 0 setrgbcolor"));
        let mut bytes = Vec::new();
        figure.write_to(&mut bytes, format)?;
        assert_eq!(&*data, bytes);
    }
    let dir = tempfile::tempdir()?;
    let saved = figure.eps_with_options(dir.path().join("art"), opts.clone())?;
    assert_eq!(
        std::fs::read(dir.path().join("art.eps"))?,
        &*saved.encode(opts.eps())?
    );
    Ok(())
}

#[test]
fn postscript_resolves_each_physical_frame_and_clips_before_padding() -> Result<()> {
    let a = group()?;
    let b = Plot::drawing().size_with_unit(210., 297., SizeUnit::Millimeter)?;
    let pages = Pages::new(&[&a, &b, &a])?;
    let bytes = pages.encode(Format::ps())?;
    let ps = std::str::from_utf8(&bytes).unwrap();
    let sizes = ps
        .lines()
        .filter_map(|s| s.strip_prefix("<< /PageSize ["))
        .map(|s| s.split_once(']').unwrap().0)
        .collect::<Vec<_>>();
    let a4 = format!("{} {}", 75_600. / 127., 106_920. / 127.);
    assert_eq!(sizes, ["108 72", &a4, "108 72"]);
    assert_eq!(ps.matches("showpage").count(), 3);
    assert!(ps.ends_with("%%EOF\n"));
    assert!(ps.contains("/Width 300 /Height 150"));
    let dir = tempfile::tempdir()?;
    pages.ps(dir.path().join("book"))?;
    assert_eq!(std::fs::read(dir.path().join("book.ps"))?, &*bytes);
    let region =
        ExportRegion::rect(Rect::new(20., 15., 32., 16.)?).pad(Insets::all(Length::px(2.)?));
    let data = a.encode(Format::eps().region(region).raster_dpi(192.))?;
    let eps = std::str::from_utf8(&data).unwrap();
    assert!(eps.starts_with("%!PS-Adobe-3.0 EPSF-3.0"));
    assert!(eps.contains("%%HiResBoundingBox: 0 0 27 15"));
    assert!(!eps.contains("setpagedevice"));
    assert!(eps.contains("20 15 32 16 rectclip"));
    assert!(eps.contains("/Width 64 /Height 32"));
    Ok(())
}

#[test]
fn postscript_rejects_before_touching_any_destination() -> Result<()> {
    let front = Plot::drawing().size(144, 96).render()?;
    let art = Plot::drawing()
        .size(144, 96)
        .add(block(10., 12., 45., 55., RED.alpha(0.5)?)?.name("wash")?)?
        .render()?;
    let pages = Pages::new(&[&front, &art])?;
    let mut stream = b"before".to_vec();
    for (format, reason) in [
        (Format::ps().transparent(true), "matte"),
        (Format::ps().graphics(Graphics::VectorOnly), "vector_only"),
    ] {
        let err = pages.write_to(&mut stream, format).unwrap_err().to_string();
        assert!(err.contains("page 2") && err.contains(reason), "{err}");
    }
    assert!(pages.write_to(&mut stream, Format::eps()).is_err());
    assert!(Pages::new(&[&art])?
        .write_to(&mut stream, Format::eps())
        .is_err());
    assert!(pages
        .clone()
        .bookmark(1, "first")?
        .write_to(&mut stream, Format::ps())
        .is_err());
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("prior.eps");
    std::fs::write(&path, b"before")?;
    assert!(art
        .save_with(&path, Format::eps().transparent(true))
        .is_err());
    assert_eq!(std::fs::read(&path)?, b"before");
    for bad in [
        Format::eps()
            .graphics(Graphics::VectorOnly)
            .raster_dpi(192.),
        Format::ps().raster_dpi(f64::NAN),
        Format::eps().preserve_text(true),
        Format::pdf().print_text(PrintText::Embedded),
    ] {
        assert!(art.write_to(&mut stream, bad).is_err());
    }
    assert_eq!(stream, b"before");
    art.encode(
        Format::eps()
            .graphics(Graphics::VectorOnly)
            .region(ExportRegion::rect(Rect::new(80., 0., 60., 64.)?)),
    )?;
    let data = art.encode(
        Format::eps()
            .transparent(true)
            .matte(OpaqueColor::rgb(0, 0, 255)),
    )?;
    assert!(first_image(std::str::from_utf8(&data).unwrap())
        .chunks_exact(3)
        .all(|p| p == [128, 0, 128]));
    Ok(())
}

#[test]
fn postscript_retains_outlines_and_prints_permitted_embedded_subsets() -> Result<()> {
    let path = Path2D::rect(0., 0., 25., 25.)?
        .extend_path(&Path2D::rect(5., 5., 15., 15.)?)
        .fill_rule(FillRule::EvenOdd);
    let art = Plot::drawing()
        .size(160, 96)
        .add(
            Element::path(path)
                .transform(Transform2D::figure_px())
                .fill_paint(BLUE)
                .no_stroke(),
        )?
        .add(Element::text("Print").at((42., 44.), Transform2D::figure_px())?)?
        .render()?;
    for format in [Format::ps(), Format::eps()] {
        let format = format.graphics(Graphics::VectorOnly);
        let bytes = art.encode(format.clone())?;
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains("eofill") && text.contains("curveto"));
        assert!(!text.contains(" image") && !text.contains("definefont"));
        let page = art.publication_page()?;
        let embedded = art.encode(format.print_text(PrintText::Embedded));
        if page
            .fonts()
            .iter()
            .all(|f| f.embedding_bytes().is_some() && f.allows_subsetting())
        {
            let bytes = embedded?;
            let ps = std::str::from_utf8(&bytes).unwrap();
            assert!(
                ps.contains("/FontType 3") && ps.contains("definefont") && ps.contains(" show ")
            );
        } else {
            assert!(embedded.is_err());
        }
    }
    Ok(())
}

#[test]
fn postscript_mixes_overlapping_layers_and_keeps_mask_holes_clear() -> Result<()> {
    use lichtung_plot::coordinates::DataClip;
    let art = Plot::drawing()
        .size(96, 96)
        .add(block(10., 10., 48., 48., RED.alpha(0.5)?)?)?
        .add(block(30., 10., 48., 48., BLUE.alpha(0.5)?)?)?
        .render()?;
    let data = art.encode(
        Format::eps()
            .transparent(true)
            .matte(OpaqueColor::rgb(255, 255, 255))
            .raster_dpi(96.),
    )?;
    let ps = std::str::from_utf8(&data).unwrap();
    assert_eq!(ps.matches(" image\n").count(), 1);
    let pixels = first_image(ps);
    assert_eq!(pixels.len(), 68 * 48 * 3);
    assert_eq!(&pixels[3..6], &[255, 128, 128]);
    assert_eq!(&pixels[75..78], &[128, 64, 191]);
    assert_eq!(&pixels[180..183], &[128, 128, 255]);

    let ring = Path2D::rect(8., 8., 80., 80.)?
        .extend_path(&Path2D::rect(28., 28., 40., 40.)?)
        .fill_rule(FillRule::EvenOdd);
    let clip = DataClip::path(ring.clone())?.transform(Transform2D::figure_px())?;
    let art = Plot::drawing()
        .size(96, 96)
        .add(
            Element::path(ring)
                .transform(Transform2D::figure_px())
                .fill_paint(BLUE)
                .no_stroke(),
        )?
        .add(block(0., 0., 96., 96., RED.alpha(0.5)?)?.clip(clip))?
        .render()?;
    let data = art.encode(Format::eps().transparent(true).raster_dpi(96.))?;
    let ps = std::str::from_utf8(&data).unwrap();
    assert!(ps.contains("/ImageType 3 /InterleaveType 2"));
    let pixels = first_image(ps);
    let stride = 80 * 3 + 10;
    assert_eq!(pixels.len(), stride * 80);
    assert_eq!(&pixels[..10], &[0; 10]);
    assert_eq!(
        &pixels[stride * 40..stride * 40 + 10],
        &[0, 0, 15, 255, 255, 255, 255, 240, 0, 0]
    );
    Ok(())
}

#[test]
fn postscript_blends_against_the_actual_backdrop_and_rejects_rasterized_embedded_text() -> Result<()>
{
    let art = Plot::drawing()
        .size(96, 96)
        .add(block(0., 0., 96., 96., BLUE)?)?
        .add(block(12., 12., 40., 40., RED)?.composite(0.5, BlendMode::Multiply)?)?
        .render()?;
    let data = art.encode(Format::ps().transparent(true).raster_dpi(192.))?;
    let pixels = first_image(std::str::from_utf8(&data).unwrap());
    assert_eq!(pixels.len(), 80 * 80 * 3);
    assert!(pixels.chunks_exact(3).all(|p| p == [0, 0, 128]));
    let text = Element::text("Ink").at((40., 40.), Transform2D::figure_px())?;
    let art = Plot::drawing()
        .size(96, 96)
        .add(Element::group([text]).opacity(0.5)?)?
        .render()?;
    let mut stream = Vec::new();
    let e = art
        .write_to(&mut stream, Format::eps().print_text(PrintText::Embedded))
        .unwrap_err();
    assert!(e.to_string().contains("embedded"), "{e}");
    assert!(stream.is_empty());
    Ok(())
}

#[test]
fn postscript_preserves_opaque_shadings_and_hatch_in_strict_output() -> Result<()> {
    use lichtung_plot::style::{ColorStop, Paint};
    let stops = [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?];
    let mut plot = Plot::drawing().size(192, 64);
    for (x, paint) in [
        (0., Paint::linear((0., 0.), (1., 0.), stops)?),
        (64., Paint::radial((0.5, 0.5), 0.5, stops)?),
        (128., Paint::hatch(0., 16., 8., RED)?.background(BLUE)?),
    ] {
        plot = plot.add(
            Element::path(Path2D::rect(x, 0., 64., 64.)?)
                .no_stroke()
                .fill_paint(paint)
                .transform(Transform2D::figure_px()),
        )?;
    }
    let bytes = plot.encode(Format::ps().graphics(Graphics::VectorOnly))?;
    let ps = std::str::from_utf8(&bytes).unwrap();
    assert!(ps.contains("/ShadingType 2") && ps.contains("/ShadingType 3"));
    assert!(ps.contains("/PatternType 1"));
    assert!(!ps.contains(" image"));
    Ok(())
}
