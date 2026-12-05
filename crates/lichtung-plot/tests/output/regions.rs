use super::*;
use lichtung_plot::{
    composition::{compose, ComposeOptions, ImageAsset, Placement},
    layout::{Insets, Length, PaintRole, PanelPath, Rect, RectRef},
    output::{ExportRegion, Format, PixelOptions, PixelTarget},
    style::OpaqueColor,
    theme::SurfaceTheme,
    Canvas, Color, Theme,
};

fn svg(source: &str) -> ImageAsset {
    ImageAsset::from_svg_bytes(source.as_bytes()).unwrap()
}

fn insets() -> Insets {
    Insets::zero()
        .left(Length::px(2.).unwrap())
        .right(Length::px(3.).unwrap())
        .top(Length::px(1.).unwrap())
        .bottom(Length::px(4.).unwrap())
}

#[test]
fn publication_frame_and_padding_are_identical_across_destinations() {
    let base = svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><rect x="10" y="20" width="40" height="20" fill="red"/></svg>"#,
    );
    let out = compose(base, []).unwrap();
    let region = ExportRegion::tight().pad(insets());
    let format = Format::png()
        .region(region.clone())
        .sizing(PngSizing::Scale(2.));
    let bytes = out.encode(format.clone()).unwrap();
    assert_eq!(png_dimensions(&bytes), (90, 50));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crop.png");
    let returned = out.save_with(&path, format.clone()).unwrap();
    let mut stream = Vec::new();
    out.write_to(&mut stream, format).unwrap();
    assert_eq!(&*bytes, &stream);
    assert_eq!(&*bytes, std::fs::read(path).unwrap());
    assert_eq!((returned.width(), returned.height()), (100., 80.));
    let pixels = out
        .pixels_with_options(PixelOptions::default().region(region.clone()))
        .unwrap();
    assert_eq!((pixels.width(), pixels.height()), (45, 25));
    let sample = |x: usize, y: usize| &pixels.as_bytes()[(y * 45 + x) * 4..(y * 45 + x) * 4 + 4];
    assert_eq!(sample(0, 0), [0; 4]);
    assert_eq!(sample(2, 1), [255, 0, 0, 255]);
    assert_eq!(sample(41, 20), [255, 0, 0, 255]);
    assert_eq!(sample(42, 20), [0; 4]);
    assert_eq!(sample(41, 21), [0; 4]);
    let svg = out.encode(Format::svg().region(region.clone())).unwrap();
    let tree = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert_eq!(tree.root_element().attribute("viewBox"), Some("0 0 45 25"));
    let mut target = vec![11; 25 * 184];
    out.pixels_into_with_options(
        PixelTarget::rgba8(&mut target, 45, 25, 184).unwrap(),
        PixelOptions::default().region(region),
    )
    .unwrap();
    for (actual, expected) in target
        .chunks_exact(184)
        .zip(pixels.as_bytes().chunks_exact(180))
    {
        assert_eq!(&actual[..180], expected);
        assert_eq!(&actual[180..], [11; 4]);
    }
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
                .region(region.clone())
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
    let bytes = out
        .encode(
            Format::svg()
                .region(region)
                .matte(OpaqueColor::rgb(255, 255, 255)),
        )
        .unwrap();
    let republished = compose(ImageAsset::from_svg_bytes(&bytes).unwrap(), [])
        .unwrap()
        .pixels()
        .unwrap();
    assert_eq!(republished.as_bytes(), buffer.as_bytes());
}

#[test]
fn native_tight_uses_actual_paths_and_can_exclude_an_actual_closed_batch() {
    let (x, y) = fixture_values();
    let out = Plot::scatter(x, y)
        .size(640, 480)
        .title("Actual visible glyphs")
        .render()
        .unwrap();
    let full = out.pixels().unwrap();
    let tight = ExportRegion::tight().pad(Insets::zero());
    let tight_pixels = out
        .pixels_with_options(PixelOptions::default().region(tight.clone()))
        .unwrap();
    assert!(tight_pixels.width() < full.width());
    assert!(tight_pixels.height() < full.height());
    let report = out.layout_report().unwrap();
    let heading = report
        .paint_order()
        .iter()
        .find(|batch| batch.role() == PaintRole::RootProse)
        .unwrap();
    let omitted = out
        .pixels_with_options(
            PixelOptions::default().region(tight.exclude(heading.reference().clone())),
        )
        .unwrap();
    assert!(omitted.height() < tight_pixels.height());
    let area = report.rect(&RectRef::plot_area(PanelPath::root())).unwrap();
    let cropped = out
        .encode(Format::svg().region(ExportRegion::rect(RectRef::plot_area(PanelPath::root()))))
        .unwrap();
    let document = roxmltree::Document::parse(std::str::from_utf8(&cropped).unwrap()).unwrap();
    assert_eq!(
        document.root_element().attribute("viewBox").unwrap(),
        format!("0 0 {} {}", area.width(), area.height())
    );
    assert_eq!((out.width(), out.height()), (640., 480.));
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
    assert_eq!(
        empty
            .pixels_with_options(PixelOptions::default().region(tight.clone()))
            .unwrap()
            .as_bytes(),
        empty.pixels().unwrap().as_bytes()
    );
    let transparent = empty
        .pixels_with_options(PixelOptions::default().transparent(true))
        .unwrap();
    assert!(transparent.as_bytes().iter().all(|sample| *sample == 0));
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
    assert!(out.encode(Format::svg().preserve_text(true)).is_ok());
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
    for plot in [
        Plot::violin(category(), values()).erase(),
        Plot::raincloud(RaincloudInput::samples(category(), values())).erase(),
    ] {
        let family = plot.kind();
        let out = plot
            .title("Native tight XY")
            .size(900, 700)
            .render()
            .unwrap();
        let pixels = out
            .pixels_with_options(PixelOptions::default().region(tight.clone()))
            .unwrap();
        assert!(pixels.width() < 900 && pixels.height() < 700, "{family:?}");
    }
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
fn layout_padding_and_included_empty_slots_use_actual_allocations() {
    let base = Theme::publication();
    let appearance = base.composition().clone().root_padding(insets()).unwrap();
    let theme = base.customize().composition(appearance).build().unwrap();
    let (x, y) = fixture_values();
    let canvas = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, Plot::scatter(x, y))
        .unwrap()
        .reserve(0, 1, (180., 120.))
        .unwrap()
        .theme(theme)
        .title("A separate title")
        .size(840, 480);
    let output = canvas.render().unwrap();
    let reference = RectRef::slot(0, 1);
    let slot = output.layout_report().unwrap().rect(&reference).unwrap();
    let ordinary = output
        .encode(Format::svg().region(ExportRegion::tight().pad(Insets::zero())))
        .unwrap();
    let included = output
        .encode(
            Format::svg().region(
                ExportRegion::tight()
                    .include(reference.clone())
                    .pad(Insets::zero()),
            ),
        )
        .unwrap();
    let width = |xml: &[u8]| {
        let document = roxmltree::Document::parse(std::str::from_utf8(xml).unwrap()).unwrap();
        document
            .root_element()
            .attribute("width")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(width(&included) > width(&ordinary));
    let region = ExportRegion::rect(reference).pad_layout();
    let bytes = output.encode(Format::svg().region(region)).unwrap();
    let document = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let size = document
        .root_element()
        .attribute("viewBox")
        .unwrap()
        .parse::<svgtypes::ViewBox>()
        .unwrap();
    assert_eq!(size.w.to_bits(), (slot.width() + 5.).to_bits());
    assert_eq!(size.h.to_bits(), (slot.height() + 5.).to_bits());
}
