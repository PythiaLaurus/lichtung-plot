use super::*;
use lichtung_plot::{
    composition::{ImageAsset, ImageRendering, ObjectFit, ObjectPosition, PanelImage},
    layout::{LayoutRole, Rect, RectRef},
    Color, Output,
};
use std::io::Cursor;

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

fn frame(output: &Output) -> Rect {
    let report = output.layout_report().unwrap();
    let node = &report.nodes()[0].children()[0].children()[0];
    let frame = node
        .children()
        .iter()
        .find(|node| node.role() == LayoutRole::ObjectFrame)
        .unwrap();
    assert_eq!(
        report.rect(frame.rect_ref().unwrap()).unwrap(),
        frame.allocated()
    );
    frame.allocated()
}

pub(super) fn rgba_preview(output: &Output, directory: &std::path::Path) -> (u32, Vec<u8>) {
    let path = directory.join("preview.png");
    output.png_preview(&path).unwrap();
    let bytes = std::fs::read(path).unwrap();
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    (info.width, rgba)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test samples lie inside the small assigned frame"
)]
pub(super) fn sample((width, pixels): &(u32, Vec<u8>), x: f64, y: f64) -> [u8; 4] {
    let offset = ((y as usize) * *width as usize + x as usize) * 4;
    pixels[offset..offset + 4].try_into().unwrap()
}

#[test]
fn image_panel_contain_and_cover_use_the_actual_fixed_frame() {
    let data: Vec<u8> = (0..240)
        .flat_map(|row| {
            let color = if row < 60 {
                [255, 0, 0, 255]
            } else if row < 180 {
                [0, 255, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            color.repeat(320)
        })
        .collect();
    let png = rgba_png(320, 240, &data);
    let asset = ImageAsset::from_png_bytes(&png).unwrap();
    assert_eq!((asset.width(), asset.height()), (Some(320.), Some(240.)));
    let directory = tempfile::tempdir().unwrap();
    for (fit, position) in [
        (ObjectFit::Contain, ObjectPosition::center()),
        (ObjectFit::Cover, ObjectPosition::bottom()),
    ] {
        let canvas = Canvas::grid(1, 1)
            .unwrap()
            .size(420, 300)
            .panel(
                0,
                0,
                PanelImage::new(&asset)
                    .size(320., 180.)
                    .fit(fit)
                    .position(position)
                    .image_rendering(ImageRendering::CrispEdges),
            )
            .unwrap();
        let output = canvas.render().unwrap();
        let frame = frame(&output);
        assert_eq!((frame.width(), frame.height()), (320., 180.));
        let path = directory.path().join("panel.svg");
        output.svg(&path).unwrap();
        let svg = std::fs::read_to_string(path).unwrap();
        let document = roxmltree::Document::parse(&svg).unwrap();
        let image = document
            .descendants()
            .find(|node| node.has_tag_name("image"))
            .unwrap();
        let number = |name| image.attribute(name).unwrap().parse::<f64>().unwrap();
        let uri = data_url::DataUrl::process(image.attribute("href").unwrap()).unwrap();
        assert_eq!(uri.decode_to_vec().unwrap().0, png);
        let pixels = rgba_preview(&output, directory.path());
        if fit == ObjectFit::Contain {
            assert_eq!(
                (number("x"), number("y"), number("width"), number("height")),
                (frame.left() + 40., frame.top(), 240., 180.)
            );
            assert_eq!(
                sample(&pixels, frame.left() + 5., frame.top() + 20.),
                [255; 4]
            );
            assert_eq!(
                sample(&pixels, frame.left() + 50., frame.top() + 20.),
                [255, 0, 0, 255]
            );
        } else {
            assert_eq!(
                (number("x"), number("y"), number("width"), number("height")),
                (frame.left(), frame.top() - 60., 320., 240.)
            );
            assert_eq!(
                sample(&pixels, frame.left() + 10., frame.top() + 5.),
                [0, 255, 0, 255]
            );
            assert_eq!(
                sample(&pixels, frame.left() + 10., frame.top() + 175.),
                [0, 0, 255, 255]
            );
        }
        assert!(canvas.clone().size(300, 180).preflight().is_err());
    }
}

#[test]
fn svg_only_ratio_requires_a_real_constraint_and_local_dependencies_are_sealed() {
    let asset = ImageAsset::from_svg_bytes(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect width="40" height="20" fill="#FF0000"/></svg>"##).unwrap();
    assert_eq!(asset.width(), None);
    assert_eq!(asset.aspect_ratio(), Some(2.));
    let canvas = Canvas::grid(1, 1).unwrap().panel(0, 0, &asset).unwrap();
    assert!(canvas.clone().preflight().is_err());
    assert!(canvas.clone().size(160, 100).render().is_ok());
    assert!(canvas.width(160).render().is_ok());

    let folder = tempfile::tempdir().unwrap();
    let base = folder.path();
    for dir in ["figure", "styles", "styles/nested", "art"] {
        std::fs::create_dir_all(base.join(dir)).unwrap();
    }
    std::fs::write(base.join("styles/main.css"), "@import 'nested/colors.css';").unwrap();
    std::fs::write(
        base.join("styles/nested/colors.css"),
        ".sample { fill: #008000; }",
    )
    .unwrap();
    std::fs::write(base.join("art/blue.png"), rgba_png(1, 1, &[0, 0, 255, 255])).unwrap();
    std::fs::write(base.join("art/child.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><image href="blue.png" width="20" height="20"/></svg>"#).unwrap();
    let svg = r#"<?xml-stylesheet type="text/css" href="../styles/main.css"?><svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect class="sample" width="20" height="20"/><image href="../art/child.svg" x="20" width="20" height="20"/></svg>"#;
    assert!(ImageAsset::from_svg_bytes(svg.as_bytes()).is_err());
    let path = base.join("figure/page.svg");
    std::fs::write(&path, svg).unwrap();
    let asset = ImageAsset::from_path(&path).unwrap();
    folder.close().unwrap();
    let canvas = Canvas::grid(1, 1)
        .unwrap()
        .size(160, 100)
        .panel(0, 0, PanelImage::new(asset).size(80., 40.))
        .unwrap();
    let output = canvas.render().unwrap();
    let frame = frame(&output);
    let dir = tempfile::tempdir().unwrap();
    let pixels = rgba_preview(&output, dir.path());
    assert_eq!(
        sample(&pixels, frame.left() + 10., frame.top() + 10.),
        [0, 128, 0, 255]
    );
    assert_eq!(
        sample(&pixels, frame.left() + 70., frame.top() + 10.),
        [0, 0, 255, 255]
    );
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
        .size(240, 140)
        .panel(
            0,
            0,
            lichtung_plot::layout::TextPanel::new("Frozen", "Text").unwrap(),
        )
        .unwrap()
        .render()
        .unwrap();
    let canvas = Canvas::grid(1, 1)
        .unwrap()
        .size(320, 240)
        .panel(0, 0, &source)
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
    let dir = tempfile::tempdir().unwrap();
    let _pixels = rgba_preview(&output, dir.path());
    output.svg(dir.path().join("out.svg")).unwrap();
    let path = dir.path().join("text.svg");
    output.svg_preserve_text(&path).unwrap();
    let svg = std::fs::read_to_string(path).unwrap();
    assert!(svg.contains(">Frozen</text>"));
    assert!(svg.contains(">Text</text>"));
    assert_unique_svg_ids(&svg);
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
    let transparent = Color::rgba(0, 0, 0, 0.).unwrap();
    let theme = Theme::publication()
        .customize()
        .surfaces(lichtung_plot::theme::SurfaceTheme::new(transparent, transparent).unwrap())
        .build()
        .unwrap();
    let build = |bytes: &[u8]| {
        let asset = ImageAsset::from_png_bytes(bytes).unwrap();
        assert_eq!((asset.width(), asset.height()), (Some(1.), Some(1.)));
        Canvas::grid(1, 1)
            .unwrap()
            .theme(theme.clone())
            .size(100, 100)
            .panel(
                0,
                0,
                PanelImage::new(asset)
                    .size(40., 40.)
                    .image_rendering(ImageRendering::CrispEdges),
            )
            .unwrap()
            .render()
            .unwrap()
    };
    let linear = build(&make([1, 8, 0, 1]));
    let folder = tempfile::tempdir().unwrap();
    let pixels = rgba_preview(&linear, folder.path());
    let frame = frame(&linear);
    assert_eq!(
        sample(&pixels, frame.left() + 10., frame.top() + 10.),
        [188, 188, 188, 128]
    );

    let unsupported = build(&make([9, 16, 0, 1]));
    let path = folder.path().join("preserve.svg");
    unsupported.svg(&path).unwrap();
    let svg = std::fs::read_to_string(path).unwrap();
    let document = roxmltree::Document::parse(&svg).unwrap();
    let image = document
        .descendants()
        .find(|node| node.has_tag_name("image"))
        .unwrap();
    let uri = data_url::DataUrl::process(image.attribute("href").unwrap()).unwrap();
    assert_eq!(uri.decode_to_vec().unwrap().0, make([9, 16, 0, 1]));
    let path = folder.path().join("refused.png");
    std::fs::write(&path, b"existing").unwrap();
    assert!(unsupported
        .png_preview(&path)
        .unwrap_err()
        .to_string()
        .contains("cICP"));
    assert_eq!(std::fs::read(&path).unwrap(), b"existing");

    let empty_png = rgba_png(1, 1, &[255, 0, 0, 0]);
    let empty = build(&empty_png);
    let report = empty.layout_report().unwrap();
    assert!(report.paint_order().is_empty());
    assert_eq!(
        report.nodes()[0].ink(),
        lichtung_plot::layout::InkExtent::Empty
    );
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
    assert_eq!((asset.width(), asset.height()), (Some(40.), Some(20.)));
    folder.close().unwrap();
    let output = Canvas::grid(1, 1)
        .unwrap()
        .size(160, 100)
        .panel(0, 0, PanelImage::new(asset).size(80., 40.))
        .unwrap()
        .render()
        .unwrap();
    let bounds = frame(&output);
    let folder = tempfile::tempdir().unwrap();
    let pixels = rgba_preview(&output, folder.path());
    assert_eq!(
        sample(&pixels, bounds.left() + 10., bounds.top() + 20.),
        [0, 0, 255, 255]
    );
    assert_eq!(
        sample(&pixels, bounds.left() + 60., bounds.top() + 20.),
        [255, 0, 0, 255]
    );
}

#[test]
fn external_svg_text_fallback_is_frozen_and_reported() {
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="140" height="36"><text x="0" y="24" font-family="LichtungMissingExampleFont, sans-serif" font-size="18">Sample ABC</text></svg>"#).unwrap();
    let output = Canvas::grid(1, 1)
        .unwrap()
        .size(260, 120)
        .panel(0, 0, PanelImage::new(asset).size(140., 36.))
        .unwrap()
        .render()
        .unwrap();
    let substitutions = output.image_font_substitutions();
    assert!(substitutions.iter().any(|entry| entry
        .requested
        .contains("LichtungMissingExampleFont")
        && !entry.selected.is_empty()));
    let folder = tempfile::tempdir().unwrap();
    output.svg(folder.path().join("outlined.svg")).unwrap();
    output
        .svg_preserve_text(folder.path().join("preserved.svg"))
        .unwrap();
    let pixels = rgba_preview(&output, folder.path());
    assert!(pixels
        .1
        .chunks_exact(4)
        .any(|pixel| pixel[0] < 64 && pixel[1] < 64 && pixel[2] < 64));
    assert_eq!(output.image_font_substitutions(), substitutions);
}

#[test]
fn png_icc_gamma_and_sixteen_bit_alpha_use_authored_samples() {
    let encode = |profile: Option<moxcms::ColorProfile>, srgb: bool| {
        let mut info = png::Info::with_size(1, 1);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Sixteen;
        info.source_gamma = Some(png::ScaledFloat::new(if profile.is_some() {
            0.45455
        } else {
            1.
        }));
        if srgb {
            info.srgb = Some(png::SrgbRenderingIntent::RelativeColorimetric);
        }
        info.icc_profile = profile.map(|profile| profile.encode().unwrap().into());
        let mut bytes = Vec::new();
        let encoder = png::Encoder::with_info(&mut bytes, info).unwrap();
        let mut writer = encoder.write_header().unwrap();
        let rgba = [32768_u16, 32768, 32768, 32768]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        writer.write_image_data(&rgba).unwrap();
        writer.finish().unwrap();
        bytes
    };
    let transparent = Color::rgba(0, 0, 0, 0.).unwrap();
    let theme = Theme::publication()
        .customize()
        .surfaces(lichtung_plot::theme::SurfaceTheme::new(transparent, transparent).unwrap())
        .build()
        .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut linear = moxcms::ColorProfile::new_srgb();
    linear.cicp = None;
    let curve = moxcms::ToneReprCurve::Parametric(vec![1.]);
    linear.red_trc = Some(curve.clone());
    linear.green_trc = Some(curve.clone());
    linear.blue_trc = Some(curve);
    for (bytes, expected) in [
        (encode(None, false), 188),
        (encode(None, true), 128),
        (encode(Some(linear), false), 188),
    ] {
        let image = ImageAsset::from_png_bytes(&bytes).unwrap();
        let out = Canvas::grid(1, 1)
            .unwrap()
            .theme(theme.clone())
            .size(100, 100)
            .panel(0, 0, PanelImage::new(image).size(40., 40.))
            .unwrap()
            .render()
            .unwrap();
        let frame = frame(&out);
        let rgba = rgba_preview(&out, folder.path());
        assert_eq!(
            sample(&rgba, frame.left() + 10., frame.top() + 10.),
            [expected, expected, expected, 128]
        );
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
    let out = Canvas::grid(1, 1)
        .unwrap()
        .theme(theme)
        .size(100, 100)
        .panel(
            0,
            0,
            PanelImage::new(ImageAsset::from_png_bytes(&bytes).unwrap()).size(40., 40.),
        )
        .unwrap()
        .render()
        .unwrap();
    let bounds = frame(&out);
    let pixels = rgba_preview(&out, folder.path());
    // Linear Display P3 primaries -> linear sRGB -> sRGB transfer.
    let actual = sample(&pixels, bounds.left() + 10., bounds.top() + 10.);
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
    let transparent = Color::rgba(0, 0, 0, 0.).unwrap();
    let theme = Theme::publication()
        .customize()
        .surfaces(lichtung_plot::theme::SurfaceTheme::new(transparent, transparent).unwrap())
        .build()
        .unwrap();
    let out = Canvas::grid(1, 1)
        .unwrap()
        .theme(theme)
        .size(700, 160)
        .panel(0, 0, PanelImage::new(asset).size(600., 80.))
        .unwrap()
        .render()
        .unwrap();
    let frame = frame(&out);
    let folder = tempfile::tempdir().unwrap();
    let pixels = rgba_preview(&out, folder.path());
    let y = frame.top() + 40.;
    let expected = sample(&pixels, frame.left() + 70., y);
    assert!(expected[3] > 0 && expected[3] < 255, "{expected:?}");
    for x in 128..550 {
        assert_eq!(sample(&pixels, frame.left() + f64::from(x), y), expected);
    }
}

#[test]
fn nested_static_photographs_are_decoded_from_sealed_resources() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    // 16x16 solid sRGB (200,30,40) photograph, encoded as ordinary JPEG.
    let jpeg = STANDARD
        .decode(concat!(
            "/9j//gAQTGF2YzYwLjMxLjEwMgD/2wBDAAgEBAQEBAUFBQUFBQYGBgYGBgYGBgYGBgYHBwc",
            "ICAgHBwcGBgcHCAgICAkJCQgICAgJCQoKCgwMCwsODg4RERT/xABNAAEBAAAAAAAAAAAAAAAAA",
            "AAABgEBAQEAAAAAAAAAAAAAAAAAAAUHEAEAAAAAAAAAAAAAAAAAAAAAEQEAAAAAAAAAAAAAAAAAAAAA",
            "/8AAEQgAEAAQAwESAAISAAMSAP/aAAwDAQACEQMRAD8AkRHGqAAD/9k="
        ))
        .unwrap();
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("photo sample.jpg"), jpeg).unwrap();
    let mut webp = Vec::new();
    image_webp::WebPEncoder::new(&mut webp)
        .encode(&[10, 160, 20, 255], 1, 1, image_webp::ColorType::Rgba8)
        .unwrap();
    std::fs::write(folder.path().join("green.webp"), webp).unwrap();
    let mut gif = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut gif, 1, 1, &[0, 0, 255, 0, 0, 0]).unwrap();
        encoder
            .write_frame(&gif::Frame {
                width: 1,
                height: 1,
                buffer: std::borrow::Cow::Borrowed(&[0]),
                ..gif::Frame::default()
            })
            .unwrap();
    }
    std::fs::write(folder.path().join("blue.gif"), gif).unwrap();
    let path = folder.path().join("panel.svg");
    std::fs::write(&path, r#"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="20"><image href="photo%20sample.jpg" width="20" height="20"/><image href="green.webp" x="20" width="20" height="20"/><image href="blue.gif" x="40" width="20" height="20"/></svg>"#).unwrap();
    let asset = ImageAsset::from_path(path).unwrap();
    folder.close().unwrap();
    let out = Canvas::grid(1, 1)
        .unwrap()
        .size(200, 100)
        .panel(0, 0, PanelImage::new(asset).size(120., 40.))
        .unwrap()
        .render()
        .unwrap();
    let target = tempfile::tempdir().unwrap();
    let frame = frame(&out);
    let pixels = rgba_preview(&out, target.path());
    let photo = sample(&pixels, frame.left() + 20., frame.top() + 20.);
    assert!(
        photo[0].abs_diff(200) <= 4 && photo[1].abs_diff(30) <= 4 && photo[2].abs_diff(40) <= 4,
        "{photo:?}"
    );
    assert_eq!(
        sample(&pixels, frame.left() + 60., frame.top() + 20.),
        [10, 160, 20, 255]
    );
    assert_eq!(
        sample(&pixels, frame.left() + 100., frame.top() + 20.),
        [0, 0, 255, 255]
    );
}

#[test]
fn inline_png_tick_uses_alpha_support_and_keeps_a_sourceless_label() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef, output::Format, FormulaBox, Text, TextRun, TextTarget,
    };
    let mut samples = [0; 20];
    samples[8..12].copy_from_slice(&[255, 0, 0, 255]);
    let png = rgba_png(5, 1, &samples);
    let asset = ImageAsset::from_png_bytes(&png)?;
    let run = TextRun::formula(FormulaBox::from_asset_with_height(asset, 8., 10.)?);
    let label = Text::runs(vec![run]);
    assert_eq!(label.as_str(), "");
    let out = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
    .x_ticks(vec![(1.5, label)])
    .render()?;
    let metrics = out.text_metrics(TextTarget::tick_label(AxisRef::X, 0))?;
    let [(x, y), end] = metrics.lines()[0].page_baseline().unwrap();
    assert_eq!(end, (x + 50., y));
    // One colored sample plus the two half-pixel smooth-filter margins.
    assert_eq!(
        metrics.visible_bounds(),
        Some(Rect::new(x + 15., y - 8., 20., 10.)?)
    );
    let svg = out.encode(Format::svg())?;
    assert!(std::str::from_utf8(&svg)
        .unwrap()
        .contains("data:image/png;base64,"));
    Ok(())
}
