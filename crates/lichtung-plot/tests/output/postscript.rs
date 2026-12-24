mod tiles;

use lichtung_plot::{
    coordinates::Transform2D,
    elements::Path2D,
    layout::SizeUnit,
    output::{Format, Graphics, Pages, PrintText},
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
fn postscript_applies_group_opacity_only_once_in_the_overlap() -> Result<()> {
    let data = group()?.encode(Format::ps().raster_dpi(96.).transparent(true))?;
    let pixels = first_image(std::str::from_utf8(&data).unwrap());
    // The red children overlap at page x=52..76; the fallback starts at x=12.
    assert_eq!(&pixels[3 * 44..3 * 45], [128, 0, 128]);
    Ok(())
}

#[test]
fn postscript_restores_the_original_page_size_after_an_a4_insert() -> Result<()> {
    let a = Plot::drawing().size(144, 96);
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
    Ok(())
}

#[test]
fn translucent_eps_requires_a_matte_before_replacing_an_existing_file() -> Result<()> {
    let art = Plot::drawing()
        .size(48, 32)
        .add(block(4., 4., 16., 16., RED.alpha(0.5)?)?)?
        .render()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("prior.eps");
    std::fs::write(&path, b"before")?;
    let format = Format::eps().transparent(true);
    let error = art.save_with(&path, format.clone()).unwrap_err();
    assert!(error.to_string().contains("matte"), "{error}");
    assert_eq!(std::fs::read(&path)?, b"before");
    art.save_with(&path, format.matte(OpaqueColor::rgb(0, 0, 255)))?;
    let bytes = std::fs::read(path)?;
    let pixels = first_image(std::str::from_utf8(&bytes).unwrap());
    assert_eq!(&pixels[..3], [128, 0, 128]);
    Ok(())
}

#[test]
fn postscript_cannot_embed_a_subset_without_font_permission() -> Result<()> {
    let art = Plot::drawing()
        .size(160, 96)
        .add(Element::text("Print").at((42., 44.), Transform2D::figure_px())?)?
        .render()?;
    let page = art.publication_page()?;
    let embedded = art.encode(Format::ps().print_text(PrintText::Embedded));
    if page
        .fonts()
        .iter()
        .all(|f| f.embedding_bytes().is_some() && f.allows_subsetting())
    {
        let bytes = embedded?;
        assert!(std::str::from_utf8(&bytes).unwrap().contains("definefont"));
    } else {
        assert!(embedded.is_err());
    }
    Ok(())
}

#[test]
fn eps_mask_leaves_an_even_odd_clip_hole_unpainted() -> Result<()> {
    use lichtung_plot::coordinates::DataClip;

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
    let middle = &pixels[stride * 40..stride * 40 + 10];
    assert_eq!(middle[0], 0);
    assert_eq!(middle[5], 255);
    Ok(())
}

#[test]
fn eps_refuses_to_rasterize_text_requested_as_embedded() -> Result<()> {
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
fn a_radial_gradient_stays_vector_in_strict_postscript() -> Result<()> {
    use lichtung_plot::style::{ColorStop, Paint};
    let stops = [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?];
    let gradient = Paint::radial((0.5, 0.5), 0.5, stops)?;
    let bytes = Plot::drawing()
        .size(64, 64)
        .add(block(0., 0., 64., 64., RED)?.fill_paint(gradient))?
        .encode(Format::ps().graphics(Graphics::VectorOnly))?;
    assert!(std::str::from_utf8(&bytes)
        .unwrap()
        .contains("/ShadingType 3"));
    Ok(())
}
