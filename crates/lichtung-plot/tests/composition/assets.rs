use super::*;
use lichtung_plot::{
    composition::{ImageAsset, ImageRendering, ObjectFit, ObjectPosition, PanelImage},
    layout::{LayoutRole, Rect, RectRef},
    output::{Format, PixelBuffer},
    Color, Output,
};

pub(super) fn rgba_png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

fn frame(output: &Output, column: usize) -> Rect {
    let report = output.layout_report().unwrap();
    let node = &report.nodes()[0].children()[0].children()[column];
    let frame = node
        .children()
        .iter()
        .find(|node| node.role() == LayoutRole::ObjectFrame)
        .unwrap();
    frame.allocated()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test samples lie inside the small assigned frame"
)]
pub(super) fn sample(pixels: &PixelBuffer, x: f64, y: f64) -> [u8; 4] {
    let offset = y as usize * pixels.stride() + x as usize * 4;
    pixels.as_bytes()[offset..offset + 4].try_into().unwrap()
}

#[test]
fn image_panel_contain_and_cover_use_the_actual_fixed_frame() -> lichtung_plot::Result<()> {
    let rows = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
    ];
    let data: Vec<_> = rows.into_iter().flat_map(|row| row.repeat(4)).collect();
    let asset = ImageAsset::from_png_bytes(&rgba_png(4, 4, &data))?;
    let image = PanelImage::new(asset).size(80., 60.);
    let cover = image
        .clone()
        .fit(ObjectFit::Cover)
        .position(ObjectPosition::bottom())
        .image_rendering(ImageRendering::CrispEdges);
    let output = Canvas::grid(1, 2)?
        .size(320, 120)
        .panel(0, 0, image.fit(ObjectFit::Contain))?
        .panel(0, 1, cover)?
        .render()?;
    let pixels = &output.pixels()?;
    let panel = |column| {
        let rect = frame(&output, column);
        assert_eq!((rect.width(), rect.height()), (80., 60.));
        move |x, y| sample(pixels, rect.left() + x, rect.top() + y)
    };
    // Auto centers a 60px square and blends across the first row boundary.
    let contain = panel(0);
    assert_eq!(contain(9., 5.), [255; 4]);
    assert_eq!(contain(10., 5.), rows[0]);
    assert_eq!(contain(70., 5.), [255; 4]);
    assert_eq!(contain(20., 14.), [136, 119, 0, 255]);

    // Bottom cover crops the first source row. Even the first visible
    // device pixel must be pure green, with no red from outside the clip.
    let cover = panel(1);
    assert_eq!(cover(5., -1.), [255; 4]);
    assert_eq!(cover(5., 0.), rows[1]);
    assert_eq!(cover(5., 59.), rows[3]);
    Ok(())
}

#[test]
fn svg_only_ratio_requires_a_real_constraint_and_local_dependencies_are_sealed(
) -> lichtung_plot::Result<()> {
    let folder = tempfile::tempdir()?;
    let base = folder.path();
    for dir in ["figure", "styles", "styles/nested", "art"] {
        std::fs::create_dir_all(base.join(dir))?;
    }
    std::fs::write(base.join("styles/main.css"), "@import 'nested/colors.css';")?;
    std::fs::write(
        base.join("styles/nested/colors.css"),
        ".sample { fill: #008000; }",
    )?;
    std::fs::write(base.join("art/blue.png"), rgba_png(1, 1, &[0, 0, 255, 255]))?;
    std::fs::write(
        base.join("art/child.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><image href="blue.png" width="20" height="20"/></svg>"#,
    )?;
    let svg = r#"<?xml-stylesheet type="text/css" href="../styles/main.css"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect class="sample" width="20" height="20"/><image href="../art/child.svg" x="20" width="20" height="20"/></svg>"#;
    let err = ImageAsset::from_svg_bytes(svg.as_bytes())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("SVG byte input must be self-contained"),
        "{err}"
    );
    let path = base.join("figure/page.svg");
    std::fs::write(&path, svg)?;
    let asset = ImageAsset::from_path(&path)?;
    folder.close()?;
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, asset)?;
    let err = canvas.clone().preflight().unwrap_err().to_string();
    assert!(err.contains("no intrinsic CSS width"), "{err}");
    let output = canvas.width(160).render()?;
    let rect = frame(&output, 0);
    assert!((rect.height() - rect.width() / 2.).abs() <= 1. / 1024.);
    let pixels = output.pixels()?;
    let at = |x| {
        sample(
            &pixels,
            rect.left() + x * rect.width(),
            rect.top() + rect.height() / 2.,
        )
    };
    assert_eq!(at(0.25), [0, 128, 0, 255]);
    assert_eq!(at(0.75), [0, 0, 255, 255]);
    Ok(())
}

#[test]
fn frozen_output_is_reused_as_fixed_content_without_native_layout_aliases() {
    let transparent = Color::rgba(0, 0, 0, 0.).unwrap();
    let theme = Theme::publication()
        .customize()
        .surfaces(lichtung_plot::theme::SurfaceTheme::new(transparent, transparent).unwrap())
        .build()
        .unwrap();
    let source = Canvas::grid(1, 1)
        .unwrap()
        .theme(theme)
        .size(380, 290)
        .panel(
            0,
            0,
            Plot::scatter(
                NumericValues::new("x", [0., 1.]),
                NumericValues::new("y", [2., 3.]),
            )
            .title("Frozen")
            .x_label("Text"),
        )
        .unwrap()
        .render()
        .unwrap();
    source
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area((0, 0)))
        .unwrap();
    let canvas = Canvas::grid(1, 2)
        .unwrap()
        .size(900, 360)
        .panel(0, 0, &source)
        .unwrap()
        .panel(0, 1, &source)
        .unwrap();
    let output = canvas.render().unwrap();
    assert_eq!(
        output.layout_report().unwrap().nodes()[0].children()[0].children()[0].role(),
        LayoutRole::FrozenPanel
    );
    assert!(output
        .layout_report()
        .unwrap()
        .rect(&RectRef::plot_area((0, 0)))
        .is_err());
    assert!(canvas
        .elements(lichtung_plot::elements::ElementQuery::root())
        .unwrap()
        .is_empty());
    let svg = output.encode(Format::svg().preserve_text(true)).unwrap();
    let svg = std::str::from_utf8(&svg).unwrap();
    assert_unique_svg_ids(svg);
    let doc = roxmltree::Document::parse(svg).unwrap();
    for word in ["Frozen", "Text"] {
        assert_eq!(
            doc.descendants()
                .filter(|n| n.has_tag_name("text") && n.text() == Some(word))
                .count(),
            2
        );
    }
}

fn embedded_image(svg: &[u8]) -> Vec<u8> {
    let svg = std::str::from_utf8(svg).unwrap();
    let document = roxmltree::Document::parse(svg).unwrap();
    let image = document
        .descendants()
        .find(|node| node.has_tag_name("image"))
        .unwrap();
    let uri = data_url::DataUrl::process(image.attribute("href").unwrap()).unwrap();
    uri.decode_to_vec().unwrap().0
}

#[test]
fn png_color_priority_and_alpha_are_device_local() {
    use png::SrgbRenderingIntent;
    let make = |cicp: [u8; 4]| {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(SrgbRenderingIntent::RelativeColorimetric);
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: 37800,
            yppu: 37800,
            unit: png::Unit::Meter,
        }));
        let mut writer = encoder.write_header().unwrap();
        writer.write_chunk(png::chunk::cICP, &cicp).unwrap();
        writer.write_image_data(&[128, 128, 128, 128]).unwrap();
        writer.finish().unwrap();
        bytes
    };
    let linear = ImageAsset::from_png_bytes(&make([1, 8, 0, 1])).unwrap();
    let pixels = linear.compose([]).unwrap().pixels().unwrap();
    assert_eq!(pixels.as_bytes(), [188, 188, 188, 128]);

    let bytes = make([9, 16, 0, 1]);
    let unsupported = ImageAsset::from_png_bytes(&bytes)
        .unwrap()
        .compose([])
        .unwrap();
    let svg = unsupported.encode(Format::svg()).unwrap();
    assert_eq!(embedded_image(&svg), bytes);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("refused.png");
    std::fs::write(&path, b"existing").unwrap();
    let err = unsupported.png_preview(&path).unwrap_err().to_string();
    assert!(
        err.contains("unsupported cICP primaries/transfer 9/16"),
        "{err}"
    );
    assert_eq!(std::fs::read(path).unwrap(), b"existing");

    // A zero-alpha PNG still allocates its frame but contributes no paint.
    let empty = ImageAsset::from_png_bytes(&rgba_png(1, 1, &[255, 0, 0, 0])).unwrap();
    let report = Canvas::grid(1, 1)
        .unwrap()
        .panel(0, 0, PanelImage::new(empty).size(40., 40.))
        .unwrap()
        .layout_report()
        .unwrap();
    let panel = &report.nodes()[0].children()[0].children()[0];
    let allocated = panel.children()[0].allocated();
    assert_eq!((allocated.width(), allocated.height()), (40., 40.));
    assert_eq!(panel.ink(), lichtung_plot::layout::InkExtent::Empty);
    assert!(report
        .paint_order()
        .iter()
        .all(|batch| batch.owner() != panel.owner()));
}

#[test]
fn local_fragment_keeps_vector_identity_and_its_own_definitions() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("symbols.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg"><style>rect { fill: url(#paint); }</style><defs><linearGradient id="paint"><stop offset="0" stop-color="#FF0000"/><stop offset="1" stop-color="#FF0000"/></linearGradient><symbol id="sample" viewBox="0 0 20 10"><rect width="20" height="10"/></symbol></defs></svg>"##).unwrap();
    let path = folder.path().join("figure.svg");
    std::fs::write(&path,
        r##"<svg xmlns="http://www.w3.org/2000/svg"><style>svg { width: 40px; height: 20px; } rect { fill: url(#paint); }</style><defs><linearGradient id="paint"><stop offset="0" stop-color="#0000FF"/><stop offset="1" stop-color="#0000FF"/></linearGradient></defs><rect width="20" height="20"/><use href="symbols.svg#sample" x="20" y="0" width="20" height="20"/></svg>"##).unwrap();
    let asset = ImageAsset::from_path(path).unwrap();
    folder.close().unwrap();
    let scene = asset.compose([]).unwrap();
    let svg = scene.encode(Format::svg().preserve_text(true)).unwrap();
    let bytes = embedded_image(&svg);
    let xml = std::str::from_utf8(&bytes).unwrap();
    let doc = roxmltree::Document::parse(xml).unwrap();
    assert_unique_svg_ids(xml);
    let gradients: std::collections::HashSet<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("linearGradient"))
        .map(|n| n.attribute("id").unwrap())
        .collect();
    assert_eq!(gradients.len(), 2);
    let id = doc
        .descendants()
        .find(|n| n.has_tag_name("use"))
        .unwrap()
        .attribute("href")
        .unwrap()
        .strip_prefix('#')
        .unwrap();
    assert!(doc
        .descendants()
        .any(|n| n.has_tag_name("symbol") && n.attribute("id") == Some(id)));
    let pixels = scene.pixels().unwrap();
    assert_eq!(sample(&pixels, 10., 10.), [0, 0, 255, 255]);
    assert_eq!(sample(&pixels, 30., 10.), [255, 0, 0, 255]);
}

#[test]
fn external_svg_text_reports_the_substitute_used_for_visible_ink() {
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="140" height="36"><text x="0" y="24" font-family="LichtungMissingExampleFont, sans-serif" font-size="18">Sample ABC</text></svg>"#).unwrap();
    let scene = asset.compose([]).unwrap();
    let preserved = scene.encode(Format::svg().preserve_text(true)).unwrap();
    let live = embedded_image(&preserved);
    let doc = roxmltree::Document::parse(std::str::from_utf8(&live).unwrap()).unwrap();
    let text = doc.descendants().find(|n| n.has_tag_name("text")).unwrap();
    assert_eq!(text.text(), Some("Sample ABC"));
    assert!(text
        .attribute("font-family")
        .unwrap()
        .contains("LichtungMissingExampleFont"));
    let outlined = embedded_image(&scene.encode(Format::svg()).unwrap());
    let doc = roxmltree::Document::parse(std::str::from_utf8(&outlined).unwrap()).unwrap();
    assert!(doc.descendants().any(|n| n.has_tag_name("path")));
    assert!(!doc.descendants().any(|n| n.has_tag_name("text")));
    let substitutions = scene.output().image_font_substitutions();
    assert!(substitutions.iter().any(|entry| entry
        .requested
        .contains("LichtungMissingExampleFont")
        && !entry.selected.is_empty()
        && entry.selected != "LichtungMissingExampleFont"));
    let pixels = scene.pixels().unwrap();
    assert!(pixels.as_bytes().chunks_exact(4).any(|pixel| pixel[3] > 0));
}

#[test]
fn png_icc_gamma_and_sixteen_bit_alpha_use_authored_samples() {
    let encode = |profile: Option<moxcms::ColorProfile>| {
        let mut info = png::Info::with_size(1, 1);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Sixteen;
        // The encoder emits this fallback gAMA alongside both declarations.
        info.source_gamma = Some(png::ScaledFloat::new(0.45455));
        if profile.is_none() {
            info.srgb = Some(png::SrgbRenderingIntent::RelativeColorimetric);
        }
        info.icc_profile = profile.map(|profile| profile.encode().unwrap().into());
        let mut bytes = Vec::new();
        let encoder = png::Encoder::with_info(&mut bytes, info).unwrap();
        let mut writer = encoder.write_header().unwrap();
        // The green sample vanishes if conversion discards the low byte;
        // alpha must round to 65 independently of the transfer curve.
        let rgba = [32768_u16, 128, 256, 0x40ff]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        writer.write_image_data(&rgba).unwrap();
        writer.finish().unwrap();
        bytes
    };
    let mut linear = moxcms::ColorProfile::new_srgb();
    linear.cicp = None;
    let curve = moxcms::ToneReprCurve::Parametric(vec![1.]);
    linear.red_trc = Some(curve.clone());
    linear.green_trc = Some(curve.clone());
    linear.blue_trc = Some(curve);
    for (bytes, expected) in [
        (encode(None), [128, 0, 1, 65]),
        (encode(Some(linear)), [188, 6, 13, 65]),
    ] {
        let image = ImageAsset::from_png_bytes(&bytes).unwrap();
        let pixels = image.compose([]).unwrap().pixels().unwrap();
        assert_eq!(pixels.as_bytes(), expected);
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_source_gamma(png::ScaledFloat::new(1.));
    encoder.set_source_chromaticities(png::SourceChromaticities::new(
        (0.3127, 0.3290),
        (0.68, 0.32),
        (0.265, 0.69),
        (0.15, 0.06),
    ));
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[128, 64, 32, 128]).unwrap();
    writer.finish().unwrap();
    let image = ImageAsset::from_png_bytes(&bytes).unwrap();
    let pixels = image.compose([]).unwrap().pixels().unwrap();
    // Linear Display P3 primaries -> linear sRGB -> sRGB transfer.
    let actual = pixels.as_bytes();
    assert_eq!(actual[3], 128);
    assert!(
        actual[..3]
            .iter()
            .zip([197u8, 135, 92])
            .all(|(a, b)| a.abs_diff(b) <= 1),
        "{actual:?}"
    );
}

#[test]
fn embedded_svg_filters_cross_native_tile_boundaries() {
    let bytes = br##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="80"><defs><filter id="blur" x="-1" y="-1" width="3" height="3"><feGaussianBlur stdDeviation="9"/></filter></defs><rect x="20" y="30" width="560" height="20" fill="#FF0000" filter="url(#blur)"/></svg>"##;
    let asset = ImageAsset::from_svg_bytes(bytes).unwrap();
    let pixels = asset.compose([]).unwrap().pixels().unwrap();
    let expected = sample(&pixels, 70., 40.);
    assert!(expected[3] > 0 && expected[3] < 255, "{expected:?}");
    let halo = sample(&pixels, 70., 26.);
    assert!(halo[3] > 0 && halo[3] < expected[3]);
    for x in [255., 256., 511., 512.] {
        assert_eq!(sample(&pixels, x, 40.), expected);
        assert_eq!(sample(&pixels, x, 26.), halo);
    }
}
