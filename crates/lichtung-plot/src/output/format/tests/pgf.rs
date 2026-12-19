use std::{
    fs,
    io::{Cursor, Read},
};

use super::{dims, field, strip};
use crate::{
    composition::{ImageAsset, Placement},
    coordinates::{Affine2D, DataClip, Transform2D},
    elements::Path2D,
    layout::Rect,
    output::{ExportRegion, Format, Graphics, PdfText, PgfOptions, PgfText, PngSizing},
    recipe::codec::{Codec, Encode},
    render::pixel_field::encode_rgba8_png,
    style::{BlendMode, ColorStop, FillRule, LineCap, LinePattern, Paint, SpreadMode, Stroke},
    text::{TextLayout, TextRotation},
    Color, Drawing, Element, Output, Result, Text,
};

fn picture() -> Result<Output> {
    let px = Transform2D::figure_px();
    let shape = |x| -> Result<Element> {
        Ok(Element::path(Path2D::rect(x, 15., 34., 30.)?)
            .transform(px.clone())
            .fill_paint(Color::rgb(255, 0, 0))
            .no_stroke())
    };
    let clip = Path2D::rect(8., 12., 72., 38.)?
        .extend_path(&Path2D::rect(20., 20., 8., 8.)?)
        .fill_rule(FillRule::EvenOdd);
    let group = Element::group([shape(1.)?, shape(30.)?])
        .composite(0.5, BlendMode::Multiply)?
        .clip(DataClip::path(clip)?.transform(px.clone())?);
    let pen = Stroke::new(Color::rgba(0, 0, 255, 0.75)?, 2.)?
        .cap(LineCap::Round)
        .pattern(LinePattern::dashes([4., 2.], 1.)?);
    let line = Element::path(Path2D::new().move_to(5., 55.)?.line_to(89., 55.)?)
        .transform(px.clone())
        .no_fill()
        .stroke(pen);
    let label =
        Text::from(r"%_#&${}~").layout(TextLayout::default().rotation(TextRotation::degrees(30.)?));
    Drawing::new()
        .size(96, 192)
        .add(group)?
        .add(line)?
        .add(Element::text(label).at((48., 80.), px.clone())?)?
        .add(Element::text(r"\input^^41").at((48., 105.), px.clone())?)?
        .add(
            Element::text(Text::math(r"\frac{\alpha_i}{2}").alt_text(r"\evil"))
                .at((48., 139.), px)?,
        )?
        .render()
}

#[test]
fn frozen_marks_are_scoped_and_only_declared_math_is_typeset() -> Result<()> {
    let out = picture()?;
    let result = out.encode(Format::pgf().graphics(Graphics::VectorOnly))?;
    let src = std::str::from_utf8(&result).unwrap();
    assert!(src.contains(r"\pgfqpoint{72bp}{144bp}"));
    assert!(src.ends_with("\\end{pgfpicture}%\n"));
    assert!(src.contains(r"\pgfusepath{use as bounding box}"));
    assert!(src.matches(r"\pgfusepath{clip}").count() >= 2);
    assert!(src.contains(r"\pgfseteorule"));
    assert!(src.contains(r"\pgfsetblendmode{multiply}"));
    assert!(src.contains(r"\pgfsetfillopacity{0.5}"));
    assert!(src.contains(r"\pgfsetstrokeopacity{0.75}"));
    assert!(src.contains(r"\pgfsetdash{{3bp}{1.5bp}}{0.75bp}"));
    let group = src
        .split_once(r"\begin{pgftransparencygroup}[isolated=true]")
        .unwrap()
        .1
        .split_once(r"\end{pgftransparencygroup}")
        .unwrap()
        .0;
    assert_eq!(group.matches(r"\pgfusepath{fill}").count(), 2);
    assert!(src.contains("curveto"));
    assert!(!src.contains(r"\pgftext"));
    let options = PgfOptions::default().text(PgfText::Document);
    let doc = out.encode(options.clone())?;
    let text = std::str::from_utf8(&doc).unwrap();
    for s in [
        r"\pgftext[left,base]",
        r"\%\_\#\&\$\{\}\textasciitilde{}",
        r"\textbackslash{}input",
        r"\textasciicircum{}",
        r"\ensuremath{",
        r"\alpha{}",
        r"\pgftransformcm{0.866",
    ] {
        assert!(text.contains(s), "missing {s}: {text}");
    }
    for s in [r"\input", r"\evil", r"^^", r"\frac"] {
        assert!(!text.contains(s));
    }
    let dir = tempfile::tempdir()?;
    out.pgf_with_options(dir.path().join("doc"), options)?;
    assert_eq!(fs::read(dir.path().join("doc.pgf"))?, doc.as_ref());
    out.pgf(dir.path().join("outline"))?;
    assert_eq!(fs::read(dir.path().join("outline.pgf"))?, result.as_ref());
    Ok(())
}

fn member(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut data = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut data).unwrap();
    data
}

#[test]
fn relocatable_bundle_keeps_alpha_and_reuses_the_original_bytes() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let png = encode_rgba8_png(2, 1, &[20, 30, 40, 140, 50, 60, 70, 0])?;
    let file = folder.path().join("source %.png");
    fs::write(&file, &png)?;
    let image = ImageAsset::from_path(&file)?;
    let base = Drawing::new()
        .size(120, 96)
        .add(Element::text("title").at((45., 37.), Transform2D::figure_px())?)?
        .render()?;
    let comp = base.compose([
        Placement::at(&image, (10., 10.))?,
        Placement::at(&image, (60., 65.))?,
    ])?;
    fs::remove_file(file)?;
    let target = folder.path().join("paper.zip");
    fs::write(&target, b"old")?;
    let mut writer = Vec::new();
    for device in [
        Format::pgf(),
        Format::pgf_bundle().graphics(Graphics::VectorOnly),
    ] {
        let reason = comp
            .write_to(&mut writer, device.clone())
            .unwrap_err()
            .to_string();
        assert!(
            reason.contains("page 1") && reason.contains("image/png"),
            "{reason}"
        );
        if device.suffix() == ".pgf" {
            assert!(reason.contains("pgf_bundle"));
        } else {
            assert!(reason.contains("graphics=mixed"));
            assert!(comp.save_with(&target, device).is_err());
            assert_eq!(fs::read(&target)?, b"old");
        }
        assert!(writer.is_empty());
    }
    let bytes = comp.encode(Format::pgf_bundle())?;
    let src = String::from_utf8(member(&bytes, "figure.pgf")).unwrap();
    assert_eq!(src.matches("resources/asset-1.png").count(), 2);
    assert!(!src.contains("source %"));
    assert!(src.contains("curveto"));
    assert_eq!(member(&bytes, "resources/asset-1.png"), png);
    let zip = zip::ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
    assert_eq!(zip.len(), 2);
    comp.write_to(&mut writer, Format::pgf_bundle())?;
    assert_eq!(writer, bytes.as_ref());
    comp.pgf_bundle(&target)?;
    assert_eq!(fs::read(&target)?, writer);
    assert_eq!(fs::read_dir(folder.path())?.count(), 1);
    let crop = ExportRegion::rect(Rect::new(35., 20., 50., 30.)?);
    for device in [
        Format::pgf(),
        Format::pgf_bundle().graphics(Graphics::VectorOnly),
    ] {
        comp.encode(device.region(crop.clone()))?;
    }
    Ok(())
}

#[test]
fn bundle_samples_only_the_local_field_and_preserves_the_vector_stream() -> Result<()> {
    let px = Transform2D::figure_px();
    let output = Drawing::new()
        .size(168, 100)
        .add(field(px.clone())?)?
        .add(Element::text("outside").at((125., 68.), px)?)?
        .render()?;
    let options = PgfOptions::default()
        .text(PgfText::Document)
        .graphics(Graphics::Mixed);
    let initial = output.encode(options.clone().bundle())?;
    let selected = output.encode(options.raster_dpi(192.).bundle())?;
    assert_eq!(dims(&member(&initial, "resources/asset-1.png")), (300, 150));
    assert_eq!(dims(&member(&selected, "resources/asset-1.png")), (192, 96));
    let src = member(&selected, "figure.pgf");
    assert_eq!(src, member(&initial, "figure.pgf"));
    assert!(String::from_utf8(src).unwrap().contains("outside"));
    let strict = Format::pgf_bundle().graphics(Graphics::VectorOnly);
    let err = strip()?.encode(strict).unwrap_err().to_string();
    assert!(
        err.contains("detector") && err.contains("pixel field"),
        "{err}"
    );
    Ok(())
}

#[test]
fn device_and_recipe_retain_text_graphics_and_bundle_identity() -> Result<()> {
    assert_eq!(Format::from_path("X.PGF")?, Format::pgf());
    assert_eq!(Format::pgf_bundle().suffix(), ".zip");
    assert_eq!(Format::pgf_bundle().mime_type(), "application/zip");
    assert_eq!("document".parse::<PgfText>()?, PgfText::Document);
    for format in [Format::pgf(), Format::pgf_bundle()] {
        let options = format
            .clone()
            .pgf_text(PgfText::Document)
            .raster_dpi(192.)
            .graphics(Graphics::Mixed);
        let item = options.encode();
        if format.suffix() == ".zip" {
            assert!(item.to_string().contains("pgf_bundle"));
        }
        assert_eq!(Format::decode(&item.into(), None)?, options);
        assert!(options.graphics(Graphics::VectorOnly).validate().is_err());
        assert!(format.clone().text(PdfText::Embedded).validate().is_err());
        assert!(format.sizing(PngSizing::Scale(2.)).validate().is_err());
    }
    assert!(Format::pdf().pgf_text(PgfText::Outline).validate().is_err());
    Ok(())
}

#[test]
fn external_svg_is_sampled_only_in_a_mixed_bundle() -> Result<()> {
    let asset = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"><rect width="8" height="8" fill="red"/></svg>"#,
    )?;
    let base = Drawing::new().size(96, 96).render()?;
    let comp = base.compose([Placement::at(&asset, (10., 20.))?])?;
    for device in [Format::pgf(), Format::pgf_bundle()] {
        let err = comp
            .encode(device.graphics(Graphics::VectorOnly))
            .unwrap_err()
            .to_string();
        assert!(err.contains("SVG asset") && err.contains("page 1"), "{err}");
    }
    let bytes = comp.encode(Format::pgf_bundle().raster_dpi(192.))?;
    let (width, height, rgba) =
        crate::composition::decode_raster_rgba8("png", &member(&bytes, "resources/asset-1.png"))?;
    assert_eq!((width, height), (32, 16));
    assert_eq!(&rgba[..4], &[255, 0, 0, 255]);
    assert_eq!(rgba[width * 4 - 1], 0);
    Ok(())
}

#[test]
fn a_padded_crop_changes_the_sheet_without_moving_the_frozen_page() -> Result<()> {
    use crate::layout::{Insets, Length};
    let out = Drawing::new().size(96, 192).render()?;
    let region =
        ExportRegion::rect(Rect::new(10., 20., 40., 20.)?).pad(Insets::all(Length::px(2.)?));
    let options = PgfOptions::default().region(region).transparent(true);
    let bytes = out.encode(options.clone())?;
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(text.contains(r"\pgfqpoint{33bp}{18bp}"));
    assert!(text.contains(r"\pgfpathrectangle{\pgfqpoint{1.5bp}{1.5bp}}{\pgfqpoint{30bp}{15bp}}"));
    assert!(!text.contains(r"\pgfusepath{fill}"));
    let archive = out.encode(options.bundle())?;
    assert_eq!(member(&archive, "figure.pgf"), bytes.as_ref());
    assert_eq!(out.publication_page()?.size_css_px(), (96., 192.));
    Ok(())
}

const RED: Color = Color::rgb(255, 0, 0);
const GREEN: Color = Color::rgb(0, 255, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

fn swatch(x: f64, y: f64, w: f64, h: f64, paint: impl Into<Paint>) -> Result<Element> {
    Ok(Element::path(Path2D::rect(x, y, w, h)?)
        .fill_paint(paint)
        .no_stroke()
        .transform(Transform2D::figure_px()))
}

fn paint_page() -> Result<Output> {
    let stops = [
        ColorStop::new(0., RED)?,
        ColorStop::new(0.5, BLUE)?,
        ColorStop::new(0.5, GREEN.alpha(0.)?)?,
        ColorStop::new(1., BLUE)?,
    ];
    let axial = Paint::linear((0., 0.), (1., 0.), stops)?
        .transform(Affine2D::matrix(0., 1., -1., 0., 1., 0.)?)?;
    let mut radial = Paint::radial(
        (0.5, 0.5),
        0.5,
        [
            ColorStop::new(0., RED.alpha(0.5)?)?,
            ColorStop::new(1., BLUE.alpha(0.5)?)?,
        ],
    )?;
    if let Paint::Radial(ref mut gradient) = radial {
        gradient.focal = Some((0.25, 0.5));
    }
    let hatch = Paint::hatch(90., 16., 6., RED.alpha(0.5)?)?
        .background(BLUE.alpha(0.25)?)?
        .origin((5., 0.))?;
    let child = Element::group([
        Element::rect(-4., 0., 12., 16.)?
            .fill_paint(GREEN)
            .no_stroke(),
        Element::rect(4., 4., 8., 8.)?
            .fill_paint(BLUE.alpha(0.5)?)
            .no_stroke(),
    ]);
    let tile = Paint::tile_element(child, (16., 16.))?
        .origin((3., 5.))?
        .transform(Affine2D::matrix(1.5, 0., 0., 1., 2., 1.)?)?;
    let inner = Element::group([
        swatch(16., 144., 48., 40., GREEN)?,
        swatch(40., 144., 40., 40., BLUE)?,
    ])
    .opacity(0.5)?;
    let outer = Element::group([swatch(8., 136., 80., 48., RED)?, inner]).opacity(0.5)?;
    let rings = Paint::radial((0.5, 0.5), 0.5, stops)?;
    Drawing::new()
        .size(192, 192)
        .add(swatch(0., 0., 96., 64., axial)?)?
        .add(swatch(96., 0., 96., 64., radial)?)?
        .add(swatch(0., 64., 96., 64., hatch)?)?
        .add(swatch(96., 64., 96., 64., tile)?)?
        .add(outer)?
        .add(swatch(96., 128., 96., 64., rings)?)?
        .render()
}

#[test]
fn native_shadings_and_cells_preserve_breaks_groups_and_transforms() -> Result<()> {
    let page = paint_page()?;
    let bytes = page.encode(Format::pgf().graphics(Graphics::VectorOnly))?;
    assert_eq!(bytes, page.encode(Format::pgf().raster_dpi(192.))?);
    for mode in [Graphics::Mixed, Graphics::VectorOnly] {
        let zip = page.encode(Format::pgf_bundle().graphics(mode))?;
        assert_eq!(member(&zip, "figure.pgf"), bytes.as_ref());
        assert_eq!(
            zip::ZipArchive::new(Cursor::new(&zip[..])).unwrap().len(),
            1
        );
    }
    let src = std::str::from_utf8(&bytes).unwrap();
    assert!(!src.contains("includegraphics"));
    assert!(src.contains(r"\pgfdeclarehorizontalshading"));
    assert!(src.contains(r"\pgfdeclareradialshading"));
    assert!(src.contains(r"\pgfdeclarefading"));
    assert!(src.contains("rgb(100bp)=(0,0,1)") && src.contains("rgb(0bp)=(0,1,0)"));
    assert!(src.contains(r"\pgfpathcircle"));
    for shading in src.split(r"\pgfdeclareradialshading").skip(1) {
        assert!(shading.lines().nth(1).unwrap().starts_with("rgb(0bp)="));
    }
    assert!(src.contains(r"\pgfsetfillopacity{0.25}"));
    assert!(src.contains(r"\pgftransformcm{1.5}{0}"));
    assert!(src.matches(r"\copy\lichtungcellbox").count() > 1);
    assert_eq!(src.matches(r"\begin{pgftransparencygroup}").count(), 2);
    Ok(())
}

fn dense() -> Result<Output> {
    let gradient = Paint::linear(
        (0., 0.),
        (1., 0.),
        [
            ColorStop::new(0., RED.alpha(0.25)?)?,
            ColorStop::new(0.5, GREEN)?,
            ColorStop::new(0.500_000_01, BLUE)?,
            ColorStop::new(1., BLUE)?,
        ],
    )?;
    Drawing::new()
        .size(192, 192)
        .add(swatch(16., 20., 96., 48., gradient)?.name("narrow")?)?
        .add(swatch(16., 100., 96., 48., GREEN)?)?
        .render()
}

#[test]
fn unresolved_stops_require_a_local_mixed_bundle_before_writing() -> Result<()> {
    let page = dense()?;
    for device in [
        Format::pgf(),
        Format::pgf().graphics(Graphics::VectorOnly),
        Format::pgf_bundle().graphics(Graphics::VectorOnly),
    ] {
        let mut writer = b"before".to_vec();
        let err = page.write_to(&mut writer, device).unwrap_err().to_string();
        for token in [
            "page 1",
            "narrow",
            "gradient",
            "resolution",
            "pgf_bundle",
            "graphics=mixed",
        ] {
            assert!(err.contains(token), "{err}");
        }
        assert_eq!(writer, b"before");
    }
    let archive = page.encode(Format::pgf_bundle().raster_dpi(192.))?;
    let source = String::from_utf8(member(&archive, "figure.pgf")).unwrap();
    assert_eq!(source.matches("includegraphics").count(), 1);
    assert!(source.contains("{0,255,0}"));
    let (w, h, rgba) =
        crate::composition::decode_raster_rgba8("png", &member(&archive, "resources/asset-1.png"))?;
    assert_eq!((w, h), (192, 96));
    assert_eq!(&rgba[..4], &[254, 1, 0, 65]);
    assert_eq!(&rgba[w * 4 - 4..w * 4], &[0, 0, 255, 255]);
    Ok(())
}

fn pens() -> Result<Output> {
    let gradient = Paint::linear(
        (0., 0.),
        (0.25, 0.),
        [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?],
    )?
    .spread(SpreadMode::Reflect)?;
    let child = Element::rect(0., 0., 16., 16.)?
        .fill_paint(gradient)
        .no_stroke();
    let tile = Paint::tile_element(child, (16., 16.))?;
    let stroke = Stroke::new(tile, 24.)?
        .pattern(LinePattern::dashes([32., 16.], 0.)?.gap_paint(Paint::hatch(0., 8., 4., GREEN)?));
    let el = Element::path(Path2D::new().move_to(8., 32.)?.line_to(184., 32.)?)
        .no_fill()
        .stroke(stroke)
        .transform(Transform2D::figure_px());
    Drawing::new().size(192, 192).add(el)?.render()
}

#[test]
fn dashed_tile_pen_keeps_its_reflected_shading_and_hatched_gaps() -> Result<()> {
    let bytes = pens()?.encode(Format::pgf().graphics(Graphics::VectorOnly))?;
    let src = std::str::from_utf8(&bytes).unwrap();
    assert!(src.contains("rgb(25bp)=(0,0,1)") && src.contains("rgb(50bp)=(1,0,0)"));
    assert!(src.contains("{0,255,0}"));
    assert!(src.contains(r"\copy\lichtungcellbox"));
    assert!(!src.contains("includegraphics"));
    Ok(())
}

fn photo_cell() -> Result<Output> {
    let png = encode_rgba8_png(2, 1, &[255, 0, 0, 128, 0, 0, 255, 255])?;
    let tile = Paint::tile_image(ImageAsset::from_png_bytes(&png)?, (16., 8.))?;
    Drawing::new()
        .size(192, 192)
        .add(swatch(32., 16., 96., 64., tile)?.name("sensor")?)?
        .render()
}

#[test]
fn sealed_image_cell_is_a_single_mixed_resource_and_obeys_crop() -> Result<()> {
    let png = encode_rgba8_png(2, 1, &[255, 0, 0, 128, 0, 0, 255, 255])?;
    let page = photo_cell()?;
    let mut stream = Vec::new();
    for format in [
        Format::pgf(),
        Format::pgf_bundle().graphics(Graphics::VectorOnly),
    ] {
        let err = page
            .write_to(&mut stream, format.clone())
            .unwrap_err()
            .to_string();
        for token in ["page 1", "sensor", "pattern tile", "image/png"] {
            assert!(err.contains(token), "{err}");
        }
        assert!(stream.is_empty());
        page.encode(format.region(ExportRegion::rect(Rect::new(0., 0., 20., 96.)?)))?;
    }
    let zip = page.encode(Format::pgf_bundle())?;
    assert_eq!(member(&zip, "resources/asset-1.png"), png);
    let src = String::from_utf8(member(&zip, "figure.pgf")).unwrap();
    assert_eq!(src.matches("includegraphics").count(), 1);
    assert!(src.matches(r"\copy\lichtungcellbox").count() > 1);
    Ok(())
}

#[test]
fn repeat_preserves_both_limits_at_period_boundaries() -> Result<()> {
    let stops = [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?];
    let paint = Paint::linear((0., 0.), (0.25, 0.), stops)?.spread(SpreadMode::Repeat)?;
    let out = Drawing::new()
        .size(192, 192)
        .add(swatch(0., 0., 128., 48., paint)?)?
        .render()?;
    let bytes = out.encode(Format::pgf().graphics(Graphics::VectorOnly))?;
    let src = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(src.matches(r"\pgfdeclarehorizontalshading").count(), 4);
    assert_eq!(src.matches("rgb(0bp)=(1,0,0)").count(), 4);
    assert_eq!(src.matches("rgb(100bp)=(0,0,1)").count(), 4);
    Ok(())
}

#[test]
fn undefined_paint_transform_fails_before_writing_in_every_delivery() -> Result<()> {
    let paint = Paint::linear(
        (0., 0.),
        (1., 0.),
        [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?],
    )?
    .transform(Affine2D::scale(0., 1.)?)?;
    let output = Drawing::new()
        .size(192, 192)
        .add(swatch(32., 16., 96., 48., paint)?.name("collapsed")?)?
        .render()?;
    for device in [Format::pgf(), Format::pgf_bundle()] {
        for mode in [Graphics::Mixed, Graphics::VectorOnly] {
            let mut writer = b"before".to_vec();
            let error = output
                .write_to(&mut writer, device.clone().graphics(mode))
                .unwrap_err()
                .to_string();
            for token in ["page 1", "collapsed", "linear gradient", "non-invertible"] {
                assert!(error.contains(token), "{error}");
            }
            assert_eq!(writer, b"before");
        }
    }
    Ok(())
}

#[test]
fn pgf_bundle_finishes_before_install_and_uses_the_recipe_device_name() -> Result<()> {
    use crate::{errors::OperationPhase, operation::OperationOptions, Error};

    let format = Format::from_path("submission.ZIP")?;
    assert_eq!(format, Format::pgf_bundle());
    assert_eq!(format.name(), "pgf_bundle");
    assert!(format.validate_pages().is_err());
    let operation = OperationOptions::default().with_interrupt_check(|phase| {
        if phase == OperationPhase::Finish {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    });
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("submission.zip");
    fs::write(&file, b"existing")?;
    let output = picture()?;
    assert!(matches!(
        output.save_with_operation(&file, format, &operation),
        Err(Error::Cancelled)
    ));
    assert_eq!(fs::read(file)?, b"existing");
    Ok(())
}
