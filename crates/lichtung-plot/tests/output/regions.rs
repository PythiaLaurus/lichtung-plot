use super::*;
use lichtung_plot::{
    composition::{compose, ComposeOptions, ImageAsset, Placement},
    layout::{Insets, Length, PaintRole, Rect, RectRef},
    output::{ExportRegion, Format, PixelOptions},
    style::OpaqueColor,
    theme::SurfaceTheme,
    Canvas, Color, Theme,
};

fn svg(source: &str) -> ImageAsset {
    ImageAsset::from_svg_bytes(source.as_bytes()).unwrap()
}

fn view_box(bytes: &[u8]) -> svgtypes::ViewBox {
    let doc = roxmltree::Document::parse(std::str::from_utf8(bytes).unwrap()).unwrap();
    doc.root_element()
        .attribute("viewBox")
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn explicit_rect_is_clipped_before_padding_and_matte_is_final_background() {
    let base = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="10"><rect width="10" height="10" fill="red"/><rect x="10" width="20" height="10" fill="blue"/></svg>"#,
    );
    let out = compose(base, []).unwrap();
    let region = ExportRegion::rect(Rect::new(0., 0., 10., 10.).unwrap())
        .pad(Insets::all(Length::px(2.).unwrap()));
    let buffer = out
        .pixels_with_options(
            PixelOptions::default()
                .region(region)
                .matte(OpaqueColor::rgb(255, 255, 255)),
        )
        .unwrap();
    assert_eq!((buffer.width(), buffer.height()), (14, 14));
    for y in 0..14 {
        for x in 0..14 {
            let index = (y * 14 + x) * 4;
            assert_eq!(
                &buffer.as_bytes()[index..index + 4],
                if (2..12).contains(&x) && (2..12).contains(&y) {
                    [255, 0, 0, 255]
                } else {
                    [255; 4]
                }
            );
        }
    }
}

#[test]
fn native_tight_uses_actual_paths_and_can_exclude_an_actual_closed_batch() {
    let (x, y) = fixture_values();
    let out = Plot::scatter(x, y)
        .size(640, 480)
        .title("Actual visible glyphs")
        .render()
        .unwrap();
    let tight = ExportRegion::tight().pad(Insets::zero());
    let format = Format::svg().preserve_text(true);
    let full = out.encode(format.clone().region(tight.clone())).unwrap();
    let report = out.layout_report().unwrap();
    let heading = report
        .paint_order()
        .iter()
        .find(|batch| batch.role() == PaintRole::RootProse)
        .unwrap();
    let omitted = out
        .encode(format.region(tight.exclude(heading.reference().clone())))
        .unwrap();
    assert!(view_box(&omitted).h < view_box(&full).h);
    // Exclusion affects the boundary, not the frozen content.
    assert!(std::str::from_utf8(&omitted)
        .unwrap()
        .contains("Actual visible glyphs"));
}

#[test]
fn transparent_primary_leaves_only_overlay_ink_and_picks() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{ElementEdit, LayerSlot};

    let points = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [1., 2.]),
    );
    let plot = points.clone().overlay(points)?;
    let primary = plot.element_ref(LayerSlot::Primary)?;
    let frame = plot
        .edit_elements([primary], ElementEdit::opacity(0.)?)?
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    assert!(!report
        .paint_order()
        .iter()
        .any(|b| b.role() == PaintRole::Primary));
    let hits = frame.hit_test(frame.project((1., 1.))?.unwrap())?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].layer_slot(), Some(LayerSlot::Added(0)));
    Ok(())
}

#[test]
fn structural_paper_is_selective_including_fixed_native_outputs_and_old_clips() {
    let theme = Theme::publication()
        .customize()
        .surfaces(SurfaceTheme::new(Color::rgb(20, 40, 60), Color::rgb(10, 20, 30)).unwrap())
        .build()
        .unwrap();
    let empty = Canvas::grid(1, 1)
        .unwrap()
        .theme(theme)
        .size(100, 80)
        .reserve(0, 0, (20., 20.))
        .unwrap()
        .render()
        .unwrap();
    let tight = ExportRegion::tight().pad(Insets::zero());
    let pad = ExportRegion::rect(Rect::new(0., 0., 10., 10.).unwrap())
        .pad(Insets::all(Length::px(2.).unwrap()));
    let pixels = empty
        .pixels_with_options(PixelOptions::default().region(pad))
        .unwrap();
    assert_eq!(pixels.as_bytes(), [20, 40, 60, 255].repeat(14 * 14));
    let white = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="white"/></svg>"#,
    );
    let flat = svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"/>"#);
    let composite = compose(
        flat,
        [
            Placement::at(&empty, (0., 0.)).unwrap(),
            Placement::at(white, (10., 20.)).unwrap(),
        ],
    )
    .unwrap();
    let pixels = composite
        .pixels_with_options(PixelOptions::default().region(tight).transparent(true))
        .unwrap();
    assert_eq!((pixels.width(), pixels.height()), (10, 10));
    assert_eq!(pixels.as_bytes(), [255; 4].repeat(100));

    let first=empty.compose([Placement::at(svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#),(-10.,0.)).unwrap()]).unwrap();
    let expanded=first.compose_with_options([Placement::at(svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="blue"/></svg>"#),(-20.,-10.)).unwrap()],ComposeOptions{expand_canvas:true}).unwrap();
    let rect = ExportRegion::rect(Rect::new(0., 0., 20., 20.).unwrap());
    let pixels = expanded
        .pixels_with_options(PixelOptions::default().region(rect).transparent(true))
        .unwrap();
    assert_eq!(&pixels.as_bytes()[0..4], [0, 0, 255, 255]);
    assert_eq!(&pixels.as_bytes()[15 * 20 * 4..15 * 20 * 4 + 4], [0; 4]);
    let by_reference = expanded
        .pixels_with_options(
            PixelOptions::default()
                .region(ExportRegion::rect(RectRef::viewport()))
                .transparent(true),
        )
        .unwrap();
    assert_eq!((by_reference.width(), by_reference.height()), (100, 80));
    assert_eq!(&by_reference.as_bytes()[0..4], [255, 0, 0, 255]);
}

#[test]
fn continuous_clip_holes_unknown_effects_and_explicit_sampled_coverage() {
    let circle = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><circle cx="20" cy="30" r="10" fill="none" stroke="red" stroke-width="4"/></svg>"#,
    );
    let out = compose(circle, []).unwrap();
    let tight = ExportRegion::tight().pad(Insets::zero());
    let pixels = out
        .pixels_with_options(PixelOptions::default().region(tight.clone()))
        .unwrap();
    assert_eq!((pixels.width(), pixels.height()), (24, 24));
    let hole = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><defs><clipPath id="hole" clip-rule="evenodd"><path d="M0 0H100V80H0Z M10 10H90V70H10Z"/></clipPath></defs><g clip-path="url(#hole)"><rect x="20" y="20" width="10" height="10" fill="red"/></g></svg>"#,
    );
    let out = compose(hole, []).unwrap();
    let pixels = out
        .pixels_with_options(PixelOptions::default().region(tight.clone()))
        .unwrap();
    assert_eq!((pixels.width(), pixels.height()), (100, 80));
    assert!(pixels.as_bytes().iter().all(|sample| *sample == 0));
    let triangle = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><defs><clipPath id="triangle"><polygon points="10,10 90,10 10,70"/></clipPath></defs><g clip-path="url(#triangle)"><rect x="30" y="20" width="40" height="40" fill="red"/></g></svg>"#,
    );
    let clipped = compose(triangle, [])
        .unwrap()
        .pixels_with_options(PixelOptions::default().region(tight.clone()))
        .unwrap();
    assert_eq!((clipped.width(), clipped.height()), (40, 35));
    let overridden=compose(svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><rect x="10" y="10" width="10" height="10" display="none" style="display:inline" fill="red"/></svg>"#),[]).unwrap();
    assert!(overridden
        .pixels()
        .unwrap()
        .as_bytes()
        .chunks_exact(4)
        .any(|pixel| pixel[3] != 0));
    assert!(overridden
        .encode(Format::svg().region(tight.clone()))
        .is_err());
    let blur = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><defs><filter id="blur"><feGaussianBlur stdDeviation="2"/></filter></defs><rect x="20" y="20" width="10" height="10" fill="red" filter="url(#blur)"/></svg>"#,
    );
    let out = compose(blur, []).unwrap();
    assert!(out.encode(Format::svg().region(tight.clone())).is_err());
    let pixels = out
        .pixels_with_options(
            PixelOptions::default().region(tight.pixel_coverage(PngSizing::Source)),
        )
        .unwrap();
    assert!(pixels.width() > 10 && pixels.width() < 100);
    assert!(pixels.height() > 10 && pixels.height() < 80);
}

#[test]
fn native_filled_distributions_and_transparent_native_paths_have_real_extents() {
    use lichtung_plot::{plots::RaincloudInput, CategoryValues};
    let category = || CategoryValues::new("category", ["A", "A", "A", "B", "B", "B"]).unwrap();
    let values = || NumericValues::new("value", [1., 2., 3., 4., 5., 6.]);
    let tight = ExportRegion::tight().pad(Insets::zero());
    let raincloud = Plot::raincloud(RaincloudInput::samples(category(), values()))
        .title("Native tight XY")
        .size(900, 700)
        .render()
        .unwrap();
    // The filled distribution used to leave its continuous support unresolved.
    let bounds = view_box(
        &raincloud
            .encode(Format::svg().region(tight.clone()))
            .unwrap(),
    );
    assert!(bounds.w < 900. && bounds.h < 700.);
    let paper = Color::rgba(0, 0, 0, 0.).unwrap();
    let theme = Theme::publication()
        .customize()
        .surfaces(SurfaceTheme::new(paper, paper).unwrap())
        .build()
        .unwrap();
    let out = Plot::scatter(
        values(),
        NumericValues::new("other", [2., 4., 3., 5., 7., 6.]),
    )
    .title("Transparent plot")
    .size(640, 480)
    .theme(theme)
    .render()
    .unwrap();
    let bytes = out.encode(Format::svg().region(tight)).unwrap();
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let frame = doc
        .root_element()
        .children()
        .find(|node| node.has_tag_name("svg"))
        .unwrap();
    let region = frame
        .attribute("viewBox")
        .unwrap()
        .parse::<svgtypes::ViewBox>()
        .unwrap();
    let base = svg(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"/>"#);
    let expanded = base
        .compose_with_options(
            [Placement::at(&out, (-640., -480.)).unwrap()],
            ComposeOptions {
                expand_canvas: true,
            },
        )
        .unwrap();
    let (x, y) = expanded.base_origin_in_output();
    assert!((640. - region.x - x).abs() <= 1. / 1024.);
    assert!((480. - region.y - y).abs() <= 1. / 1024.);
    assert!(x < 640. && y < 480.);
}

#[test]
fn padded_physical_viewport_keeps_exact_dpi_ties() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::SizeUnit;
    let out = Canvas::grid(1, 1)?
        .size_with_unit(769., 144., SizeUnit::Point)?
        .reserve(0, 0, (20., 20.))?
        .render()?;
    let region = ExportRegion::full().pad(Insets::all(Length::px(4.)?));
    let sizing = PngSizing::Dpi(180.);
    // 769 pt + 8 CSS px = 775 pt, exactly 1937.5 pixels at 180 DPI.
    let pixels = out.pixels_with_options(
        PixelOptions::default()
            .region(region.clone())
            .sizing(sizing),
    )?;
    assert_eq!((pixels.width(), pixels.height()), (1938, 375));
    let png = out.encode(Format::png().region(region.clone()).sizing(sizing))?;
    let reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().size(), (1938, 375));
    // Exact 31:6 aspect ratio: ceiling a rounded CSS ratio would give 7.
    let mut dst = [0; 31 * 6 * 4];
    out.pixels_into_with_options(
        lichtung_plot::output::PixelTarget::rgba8(&mut dst, 31, 6, 31 * 4)?,
        PixelOptions::default()
            .region(region.clone())
            .sizing(PngSizing::Width(31)),
    )?;
    let svg = out.encode(Format::svg().region(region))?;
    let page = view_box(&svg);
    assert_eq!((page.w, page.h), (3100. / 3., 200.));
    assert_eq!(
        out.physical_size().unwrap().width().to_bits(),
        769_f64.to_bits()
    );
    Ok(())
}
