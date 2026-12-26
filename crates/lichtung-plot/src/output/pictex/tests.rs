use super::*;
use crate::{
    coordinates::Transform2D,
    elements::Path2D,
    output::{Pages, PictexOptions, PictexText, PngSizing},
    recipe::codec::{Codec, Encode},
    style::Stroke,
    text::{FontFamily, FontStack, GenericFontFamily, TextWeight},
    theme::TextTheme,
    Element, Plot, Text,
};

fn plate(width: u32, ink: Color) -> Result<Output> {
    let mut drawing = Plot::drawing().size(width, 72);
    for (y, weight) in [(16., 1.), (32., 3.)] {
        drawing = drawing.add(
            Element::path(Path2D::from_points([(8., y), (88., y)], false)?)
                .transform(Transform2D::figure_px())
                .no_fill()
                .stroke(Stroke::new(ink, weight)?),
        )?;
    }
    let style = TextTheme::new(
        FontStack::new([FontFamily::generic(GenericFontFamily::SansSerif)])?,
        Color::rgb(0, 0, 0),
        12.,
        TextWeight::Normal,
        1.2,
    )?;
    drawing
        .add(
            Element::text(Text::new("9%_#").style(style))
                .at((36., 54.), Transform2D::figure_px())?,
        )?
        .render()
}

#[test]
fn pictex_order_dimensions_ink_and_document_literals() -> Result<()> {
    let a = plate(96, Color::rgb(0, 0, 0))?;
    let b = plate(192, Color::rgb(0, 0, 0))?;
    let pages = Pages::new(&[&a, &b])?;
    let options = PictexOptions::default().text(PictexText::Document);
    let bytes = pages.encode(options)?;
    let tex = std::str::from_utf8(&bytes).unwrap();
    assert_eq!(tex.matches("\\beginpicture").count(), 2);
    assert_eq!(tex.matches("\\endpicture}%").count(), 2);
    assert!(tex.find("to 72.000000bp,").unwrap() < tex.find("to 144.000000bp,").unwrap());
    for height in ["0.750000", "2.250000"] {
        assert_eq!(
            tex.matches(&format!("width 60.000000bp height {height}bp"))
                .count(),
            2
        );
    }
    assert!(tex.contains(r"9\%\_\#"));
    assert!(!tex.contains("\\color"));
    Ok(())
}

#[test]
fn pictex_scoped_color_retry_and_alpha_failure() -> Result<()> {
    let a = plate(96, Color::rgb(0, 0, 0))?;
    let b = plate(96, Color::rgb(220, 20, 20))?;
    let pages = Pages::new(&[&a, &b])?;
    let mut stream = Vec::new();
    let error = pages
        .write_to(&mut stream, Format::pictex())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("PiCTeX page 2: item") && error.contains("color_package"),
        "{error}"
    );
    assert!(stream.is_empty());
    let options = PictexOptions::default().mode(PictexMode::ColorPackage);
    b.write_to(&mut stream, options.clone())?;
    let tex = std::str::from_utf8(&stream).unwrap();
    assert_eq!(
        tex.matches(r"\put {{\color[RGB]{220,20,20}\vrule").count(),
        2
    );
    assert!(tex.contains(r"\put {{\color[RGB]{0,0,0}\smash"));
    assert_eq!(
        tex.matches("}} [lb]").count(),
        tex.matches(r"\vrule").count()
    );
    assert!(tex.contains(r"\#}}}} [Bl]"));
    let alpha = plate(96, Color::rgba(0, 0, 0, 0.4)?)?;
    let err = alpha.encode(options.clone()).unwrap_err().to_string();
    assert!(
        err.contains("page 1: item") && err.contains("alpha"),
        "{err}"
    );
    let format = Format::from(options);
    let value = format.encode();
    assert_eq!(
        value
            .as_inline_table()
            .unwrap()
            .get("device")
            .unwrap()
            .as_str(),
        Some("pictex")
    );
    assert_eq!(
        Format::decode(&toml_edit::Item::Value(value), None)?,
        format
    );
    assert!(format.sizing(PngSizing::Source).validate().is_err());
    Ok(())
}

#[test]
fn pictex_region_clips_pen_and_excludes_color() -> Result<()> {
    let px = Transform2D::figure_px();
    let line = Element::path(Path2D::from_points([(0., 20.), (70., 20.)], false)?)
        .transform(px.clone())
        .no_fill()
        .stroke(Stroke::new(Color::rgb(0, 0, 0), 4.)?);
    let red = Element::path(Path2D::rect(10., 40., 15., 10.)?)
        .transform(px)
        .fill_paint(Color::rgb(255, 0, 0))
        .no_stroke();
    let out = Plot::drawing().size(96, 72).add(line)?.add(red)?.render()?;
    let region = crate::output::ExportRegion::rect(crate::layout::Rect::new(10., 10., 32., 10.)?);
    let bytes = out.encode(Format::pictex().region(region))?;
    let tex = std::str::from_utf8(&bytes).unwrap();
    assert!(tex.contains("width 24.000000bp height 1.500000bp"), "{tex}");
    assert!(tex.contains("[lb] at 0.000000bp 0.000000bp"));
    Ok(())
}

#[test]
fn pictex_cancellation_during_write_preserves_destination() -> Result<()> {
    use crate::{
        errors::OperationPhase,
        operation::{CancelToken, OperationOptions},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    let a = plate(96, Color::rgb(0, 0, 0))?;
    let pages = Pages::new(&[&a, &a])?;
    let token = CancelToken::new();
    let ticks = AtomicUsize::new(0);
    let options = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |phase| {
            if phase == OperationPhase::Write && ticks.fetch_add(1, Ordering::Relaxed) == 3 {
                token.cancel();
            }
            Ok(())
        });
    let mut stream = b"prior".to_vec();
    assert!(matches!(
        pages.write_to_with_operation(&mut stream, Format::pictex(), &options),
        Err(Error::Cancelled)
    ));
    assert_eq!(stream, b"prior");
    pages.write_to(&mut stream, Format::pictex())?;
    let delivered = std::str::from_utf8(stream.strip_prefix(b"prior").unwrap()).unwrap();
    assert_eq!(delivered.matches(r"\endpicture").count(), 2);
    Ok(())
}

#[test]
fn pictex_compound_fill_preserves_hole_and_dashed_curve() -> Result<()> {
    use crate::style::LinePattern;
    let ink = Color::rgb(0, 0, 0);
    let ring = Path2D::rect(0., 0., 40., 40.)?
        .extend_path(&Path2D::rect(8., 8., 24., 24.)?)
        .fill_rule(FillRule::EvenOdd);
    let px = Transform2D::figure_px();
    let drawing = Plot::drawing().size(96, 96).add(
        Element::path(ring)
            .transform(px.clone())
            .fill_paint(ink)
            .no_stroke(),
    )?;
    let curve = Path2D::new()
        .move_to(80., 16.)?
        .close()
        .move_to(8., 64.)?
        .quad_to(48., 40., 88., 64.)?
        .move_to(64., 16.)?
        .line_to(64., 16.)?;
    // At x = 12, 16, 20 the curve lies in a dash, its gap, and the
    // next dash. A solid curve also tests coincident subdivision levels.
    for (dashed, cap) in [
        (true, LineCap::Butt),
        (false, LineCap::Round),
        (true, LineCap::Round),
    ] {
        let mut pen = Stroke::new(ink, 2.)?.cap(cap);
        if dashed {
            pen = pen.pattern(LinePattern::dashes([8., 4.], 1.)?);
        }
        let bytes = drawing
            .clone()
            .add(
                Element::path(curve.clone())
                    .transform(px.clone())
                    .no_fill()
                    .stroke(pen),
            )?
            .encode(Format::pictex())?;
        let tex = std::str::from_utf8(&bytes).unwrap();
        let painted = |x: f64, y: f64| {
            let (x, y) = (x * 0.75, (96. - y) * 0.75);
            tex.lines().filter(|s| s.contains(r"\vrule")).any(|line| {
                let mut lengths = line
                    .split_whitespace()
                    .filter_map(|word| word.strip_suffix("bp"))
                    .map(|n| n.parse::<f64>().unwrap());
                let [w, h, left, bottom] = std::array::from_fn(|_| lengths.next().unwrap());
                (left..left + w).contains(&x) && (bottom..bottom + h).contains(&y)
            })
        };
        assert!(painted(4., 20.) && !painted(20., 20.) && painted(36., 20.));
        assert!(painted(12., 61.72) && painted(20., 57.88));
        assert_eq!(painted(16., 59.68), !dashed);
        assert!(!painted(48., 64.));
        // A true zero-length contour paints a round cap even next to a curve.
        assert_eq!(painted(64., 16.), cap == LineCap::Round);
        assert_eq!(painted(80., 16.), cap == LineCap::Round);
        assert!(!painted(64.9, 16.9));
    }
    Ok(())
}

#[test]
fn pictex_document_text_is_literal() -> Result<()> {
    let mut out = String::new();
    literal(&mut out, r"\input{a} %_#&$^~<>|")?;
    assert_eq!(
        out,
        r"\textbackslash{}input\{a\}\space{}\%\_\#\&\$\textasciicircum{}\textasciitilde{}\textless{}\textgreater{}\textbar{}"
    );
    assert!(literal(&mut out, "line\nbreak").is_err());
    assert!(literal(&mut out, "Ω").is_err());
    Ok(())
}

#[test]
fn pictex_rejects_incompatible_recipe_fields_and_bookmarks() -> Result<()> {
    for invalid in [
        r#"{device="pictex", mode="rgb"}"#,
        r#"{device="pictex", text="outline"}"#,
        r#"{device="pictex", scale=2}"#,
        r#"{device="pdf", mode="pure"}"#,
    ] {
        let item = toml_edit::Item::Value(invalid.parse().unwrap());
        assert!(Format::decode(&item, None).is_err(), "{invalid}");
    }
    let a = plate(96, Color::rgb(0, 0, 0))?;
    let pages = Pages::new(&[&a])?.bookmark(0, "Section")?;
    assert!(pages
        .encode(Format::pictex())
        .unwrap_err()
        .to_string()
        .contains("bookmarks"));
    Ok(())
}

#[test]
fn pictex_visible_image_failure_keeps_previous_file() -> Result<()> {
    use crate::composition::{compose, ImageAsset};
    let image = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="16"><rect width="24" height="16" fill="red"/></svg>"#)?;
    let output = compose(&image, [])?;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("figure.tex");
    std::fs::write(&file, b"previous")?;
    let err = output
        .save_with(
            &file,
            PictexOptions::default().mode(PictexMode::ColorPackage),
        )
        .err()
        .unwrap()
        .to_string();
    assert!(
        err.contains("page 1: item") && err.contains("image"),
        "{err}"
    );
    assert_eq!(std::fs::read(&file)?, b"previous");
    plate(96, Color::rgb(0, 0, 0))?.save_with(&file, Format::pictex())?;
    assert!(std::fs::read_to_string(file)?.contains("\\beginpicture"));
    Ok(())
}
