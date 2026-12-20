use super::*;
use crate::composition::{ImageAsset, ObjectFit, Placement};
use crate::coordinates::{DataClip, Transform2D};
use crate::elements::Path2D;
use crate::layout::{Rect, SizeUnit};
use crate::scales::SizeScale;
use crate::style::{FillRule, Stroke};
use crate::text::{FontFamily, FontStack, GenericFontFamily, TextWeight};
use crate::theme::TextTheme;
use crate::{Color, Element, NumericValues, Plot, Result, Text};

fn text_style(pt: f64, weight: TextWeight) -> Result<TextTheme> {
    TextTheme::new(
        FontStack::new([FontFamily::generic(GenericFontFamily::SansSerif)])?,
        Color::rgb(0, 0, 0),
        pt * (4.0 / 3.0),
        weight,
        1.2,
    )
}

fn png_asset(width: u32, height: u32) -> Result<ImageAsset> {
    let pixels = vec![120_u8; (width as usize) * (height as usize) * 4];
    let uri = crate::render::pixel_field::encode_rgba8_png_data_uri(width, height, &pixels)?;
    let (_, bytes) = crate::composition::read_data_uri(&uri)?;
    ImageAsset::from_png_bytes(&bytes)
}

fn stroke_line(y: f64, width_pt: f64) -> Result<Element> {
    Ok(
        Element::path(Path2D::from_points([(20.0, y), (140.0, y)], false)?)
            .transform(Transform2D::figure_px())
            .no_fill()
            .stroke(Stroke::new(Color::rgb(0, 0, 0), width_pt * (4.0 / 3.0))?),
    )
}

fn assert_close(actual: f64, expected: f64, tol: f64) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected} ± {tol}, got {actual}"
    );
}

#[test]
fn publication_spec_presets_and_validation() -> Result<()> {
    let n1 = PublicationSpec::nature(1)?;
    let n2 = PublicationSpec::nature(2)?;
    assert_eq!(n1.venue(), PublicationVenue::Nature);
    assert_eq!(n1.columns(), Some(1));
    assert_eq!(n1.width_mm().to_bits(), 89.0_f64.to_bits());
    assert_eq!(n2.width_mm().to_bits(), 183.0_f64.to_bits());
    assert_eq!(
        n1.max_height_mm().map(f64::to_bits),
        Some(170.0_f64.to_bits())
    );
    assert!(PublicationSpec::nature(0).is_err());
    assert!(PublicationSpec::nature(3).is_err());

    let s1 = PublicationSpec::science(1)?;
    let s2 = PublicationSpec::science(2)?;
    let s3 = PublicationSpec::science(3)?;
    assert_eq!(s1.venue(), PublicationVenue::Science);
    assert_eq!(s1.width_mm().to_bits(), 57.0_f64.to_bits());
    assert_eq!(s2.width_mm().to_bits(), 121.0_f64.to_bits());
    assert_eq!(s3.width_mm().to_bits(), 184.0_f64.to_bits());
    assert_eq!(s1.max_height_mm(), None);
    assert!(PublicationSpec::science(0).is_err());
    assert!(PublicationSpec::science(4).is_err());

    let c1 = PublicationSpec::chi(1)?;
    let c2 = PublicationSpec::chi(2)?;
    assert_eq!(c1.venue(), PublicationVenue::Chi);
    assert_eq!(c1.width_in().to_bits(), 3.42_f64.to_bits());
    assert_eq!(c1.width_mm().to_bits(), 86.868_f64.to_bits());
    assert_eq!(c2.width_in().to_bits(), 7.0_f64.to_bits());
    assert_eq!(c2.width_mm().to_bits(), 177.8_f64.to_bits());
    assert_eq!(c1.max_height_mm(), None);
    assert!(PublicationSpec::chi(0).is_err());
    assert!(PublicationSpec::chi(3).is_err());

    let custom = PublicationSpec::custom(110.5)?;
    assert_eq!(custom.venue(), PublicationVenue::Custom);
    assert_eq!(custom.columns(), None);
    assert_eq!(custom.width_mm().to_bits(), 110.5_f64.to_bits());
    assert_eq!(custom.max_height_mm(), None);
    for invalid in [
        0.0,
        -5.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e-300,
        1e200,
    ] {
        assert!(
            PublicationSpec::custom(invalid).is_err(),
            "expected custom({invalid}) to fail"
        );
    }
    Ok(())
}

fn warnings(spec: PublicationSpec, obs: &inspect::Observations) -> Vec<PublicationCheck> {
    rules::evaluate(spec, obs)
        .iter()
        .filter(|f| f.severity() == PublicationSeverity::Warning)
        .map(PublicationFinding::check)
        .collect()
}

fn tagged_observations(letter: &str, size: f64) -> inspect::Observations {
    let tag = inspect::PanelTagObservation {
        text: letter.into(),
        min_pt: Some(size),
        max_pt: Some(size),
        bold: inspect::BoldStatus::Bold,
        ..Default::default()
    };
    inspect::Observations {
        ordinary_text_min_pt: Some(5.),
        ordinary_text_max_pt: Some(7.),
        panel_tags: [(0, tag)].into(),
        ..Default::default()
    }
}

#[test]
fn nature_limits_are_inclusive_and_distinguish_lowercase_panel_letters() -> Result<()> {
    let spec = PublicationSpec::nature(1)?;
    let mut obs = tagged_observations("a", 8.);
    obs.final_height_mm = 170.;
    obs.min_stroke_pt = Some(0.25);
    obs.max_stroke_pt = Some(1.);
    assert!(warnings(spec, &obs).is_empty());

    obs.final_height_mm = 180.;
    obs.min_stroke_pt = Some(0.15);
    obs.max_stroke_pt = Some(1.5);
    obs.ordinary_text_min_pt = Some(4.);
    obs.ordinary_text_max_pt = Some(9.);
    let tag = obs.panel_tags.get_mut(&0).unwrap();
    tag.text = "A".into();
    tag.bold = inspect::BoldStatus::NonBold;
    tag.min_pt = Some(6.);
    let concerns = warnings(spec, &obs);
    assert!(concerns.contains(&PublicationCheck::Height));
    for (check, count) in [
        (PublicationCheck::PanelTag, 3),
        (PublicationCheck::TextSize, 2),
        (PublicationCheck::StrokeWidth, 2),
    ] {
        assert_eq!(concerns.iter().filter(|&&c| c == check).count(), count);
    }
    Ok(())
}

#[test]
fn science_limits_apply_to_final_marker_size_and_raster_resolution() -> Result<()> {
    let spec = PublicationSpec::science(2)?;
    let mut obs = tagged_observations("A", 10.);
    obs.min_stroke_pt = Some(0.5);
    obs.min_marker_pt = Some(6.);
    obs.min_raster_dpi = Some(300.);
    assert!(warnings(spec, &obs).is_empty());

    obs.ordinary_text_min_pt = Some(4.);
    obs.min_stroke_pt = Some(0.3);
    obs.min_marker_pt = Some(3.);
    obs.min_raster_dpi = Some(100.);
    obs.panel_tags.get_mut(&0).unwrap().text = "a".into();
    let concerns = warnings(spec, &obs);
    for check in [
        PublicationCheck::TextSize,
        PublicationCheck::StrokeWidth,
        PublicationCheck::MarkerSize,
        PublicationCheck::RasterResolution,
        PublicationCheck::PanelTag,
    ] {
        assert!(concerns.contains(&check), "{check:?}");
    }
    // Page width alone does not imply any venue-specific requirements.
    assert!(warnings(PublicationSpec::chi(1)?, &obs).is_empty());
    assert!(warnings(PublicationSpec::custom(121.)?, &obs).is_empty());
    Ok(())
}

#[test]
fn nested_transforms_scale_measurements_and_flag_anisotropy() -> Result<()> {
    let spec = PublicationSpec::nature(2)?; // 183 mm
    let child = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .size_with_unit(183.0, 100.0, SizeUnit::Millimeter)?
    .point_size(
        NumericValues::new("s", [1.0, 1.0]),
        SizeScale::radius(4.0, 4.0)?,
    )
    .point_size_legend(false)
    .add(
        Element::text(Text::new("label").style(text_style(12.0, TextWeight::Normal)?))
            .at((200.0, 100.0), Transform2D::figure_px())?,
    )?
    .add(stroke_line(140.0, 1.0)?)?
    .render()?;
    let png = png_asset(200, 200)?;
    let child_with_img = child
        .compose(
            [Placement::boxed(&png, Rect::new(20.0, 20.0, 96.0, 96.0)?)?.fit(ObjectFit::Fill)],
        )?
        .output()
        .clone();

    // Place child at half width and half height inside a 183 x 100 mm parent.
    let parent = Plot::drawing()
        .size_with_unit(183.0, 100.0, SizeUnit::Millimeter)?
        .render()?;
    let half_w = child_with_img.width() * 0.5;
    let half_h = child_with_img.height() * 0.5;
    let uniform = parent
        .compose([
            Placement::boxed(&child_with_img, Rect::new(10.0, 10.0, half_w, half_h)?)?
                .fit(ObjectFit::Fill),
        ])?
        .output()
        .clone();
    let uniform_report = uniform.publication_report(spec)?;
    assert_close(uniform_report.min_marker_pt().unwrap(), 3.0, 0.05);
    assert_close(uniform_report.min_raster_dpi().unwrap(), 400.0, 2.0);
    assert!(!uniform_report
        .findings()
        .iter()
        .any(|f| f.check() == PublicationCheck::Transform));

    // Place child with non-uniform (anisotropic) scale: 0.5x width, 1.0x height.
    let aniso = parent
        .compose([Placement::boxed(
            &child_with_img,
            Rect::new(10.0, 10.0, half_w, child_with_img.height())?,
        )?
        .fit(ObjectFit::Fill)])?
        .output()
        .clone();
    let aniso_report = aniso.publication_report(spec)?;
    assert!(aniso_report.has_limitations());
    assert!(aniso_report
        .findings()
        .iter()
        .any(|f| f.severity() == PublicationSeverity::Limitation
            && f.check() == PublicationCheck::Transform));
    // Anisotropic markers must not be hard-classified as reliable scalar markers.
    assert_eq!(aniso_report.marker_count(), 0);
    assert_eq!(aniso_report.min_marker_pt(), None);
    Ok(())
}

#[test]
fn math_hollow_paths_clipping_and_external_svg_surface_limitations() -> Result<()> {
    let spec = PublicationSpec::nature(1)?;

    // Math runs: descriptive measurements + MathText limitation, not hard-classified as ordinary prose.
    let math_out = Plot::drawing()
        .size_with_unit(spec.width_mm(), 60.0, SizeUnit::Millimeter)?
        .add(
            Element::text(Text::math(r"x_i^2").style(text_style(6.0, TextWeight::Normal)?))
                .at((120.0, 100.0), Transform2D::figure_px())?,
        )?
        .render()?;
    let math_report = math_out.publication_report(spec)?;
    assert!(math_report.math_run_count() > 0);
    assert!(math_report.min_text_pt().is_some());
    assert_eq!(math_report.ordinary_text_min_pt(), None);
    assert!(math_report
        .findings()
        .iter()
        .any(|f| f.severity() == PublicationSeverity::Limitation
            && f.check() == PublicationCheck::MathText));

    // Hollow compound EvenOdd ring: PathClassification limitation, no invented stroke or marker.
    let ring = Path2D::rect(20.0, 20.0, 60.0, 60.0)?
        .extend_path(&Path2D::rect(30.0, 30.0, 40.0, 40.0)?)
        .fill_rule(FillRule::EvenOdd);
    let hollow_out = Plot::drawing()
        .size_with_unit(spec.width_mm(), 60.0, SizeUnit::Millimeter)?
        .add(
            Element::path(ring)
                .transform(Transform2D::figure_px())
                .fill_paint(Color::rgb(0, 0, 0))
                .no_stroke(),
        )?
        .render()?;
    let hollow_report = hollow_out.publication_report(spec)?;
    assert_eq!(hollow_report.stroke_count(), 0);
    assert_eq!(hollow_report.marker_count(), 0);
    assert!(hollow_report
        .findings()
        .iter()
        .any(|f| f.severity() == PublicationSeverity::Limitation
            && f.check() == PublicationCheck::PathClassification));

    // Clipping: completely clipped-out text is ignored; partially clipped text emits Clipping limitation.
    let clip_box = DataClip::path(Path2D::rect(10.0, 10.0, 40.0, 40.0)?)?
        .transform(Transform2D::figure_px())?;
    let clipped_out = Plot::drawing()
        .size_with_unit(spec.width_mm(), 60.0, SizeUnit::Millimeter)?
        .add(
            Element::group([Element::text(
                Text::new("invisible").style(text_style(2.0, TextWeight::Normal)?),
            )
            .at((200.0, 150.0), Transform2D::figure_px())?])
            .clip(clip_box.clone()),
        )?
        .render()?;
    let clipped_out_report = clipped_out.publication_report(spec)?;
    assert_eq!(clipped_out_report.text_run_count(), 0);
    assert_eq!(clipped_out_report.min_text_pt(), None);

    let partially_clipped = Plot::drawing()
        .size_with_unit(spec.width_mm(), 60.0, SizeUnit::Millimeter)?
        .add(
            Element::group([Element::text(
                Text::new("Long label crossing clip edge")
                    .style(text_style(6.0, TextWeight::Normal)?),
            )
            .at((45.0, 30.0), Transform2D::figure_px())?])
            .clip(clip_box),
        )?
        .render()?;
    let partial_report = partially_clipped.publication_report(spec)?;
    assert!(partial_report.text_run_count() > 0);
    assert!(partial_report
        .findings()
        .iter()
        .any(|f| f.severity() == PublicationSeverity::Limitation
            && f.check() == PublicationCheck::Clipping));

    // External SVG asset: ExternalSvg limitation.
    let svg = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40" fill="black"/></svg>"#,
    )?;
    let with_svg = Plot::drawing()
        .size_with_unit(spec.width_mm(), 60.0, SizeUnit::Millimeter)?
        .render()?
        .compose([Placement::at(&svg, (20.0, 20.0))?])?
        .output()
        .clone();
    let svg_report = with_svg.publication_report(spec)?;
    assert_eq!(svg_report.external_svg_count(), 1);
    assert_eq!(svg_report.raster_image_count(), 0);
    assert!(svg_report
        .findings()
        .iter()
        .any(|f| f.severity() == PublicationSeverity::Limitation
            && f.check() == PublicationCheck::ExternalSvg));
    Ok(())
}

#[test]
fn non_embeddable_and_no_subset_fonts_trigger_font_embedding_advisory() {
    let mut obs = inspect::Observations {
        source_width_mm: 89.0,
        source_height_mm: 60.0,
        final_width_mm: 89.0,
        final_height_mm: 60.0,
        scale: 1.0,
        font_count: 2,
        embeddable_font_count: 1,
        subsettable_font_count: 0,
        unknown_role_text_count: 1,
        deferred_pixel_field_count: 1,
        ..inspect::Observations::default()
    };
    let findings = rules::evaluate(PublicationSpec::chi(1).unwrap(), &obs);
    assert_eq!(
        findings
            .iter()
            .filter(|f| f.severity() == PublicationSeverity::Advisory
                && f.check() == PublicationCheck::FontEmbedding)
            .count(),
        2
    );
    assert!(findings
        .iter()
        .any(|f| f.severity() == PublicationSeverity::Limitation
            && f.check() == PublicationCheck::UnknownRole));
    assert!(findings
        .iter()
        .any(|f| f.severity() == PublicationSeverity::Advisory
            && f.check() == PublicationCheck::RasterResolution));

    obs.font_count = 0;
    obs.embeddable_font_count = 0;
    obs.subsettable_font_count = 0;
    obs.unknown_role_text_count = 0;
    obs.deferred_pixel_field_count = 0;
    assert!(rules::evaluate(PublicationSpec::custom(100.0).unwrap(), &obs).is_empty());
}

#[test]
fn principal_scales_follow_rotation_and_shear() {
    let rot = kurbo::Affine::rotate(0.7);
    let (rotation_max, rotation_min) = inspect::singular_values(rot);
    assert_close(rotation_max, 1.0, 1e-12);
    assert_close(rotation_min, 1.0, 1e-12);
    let shear = kurbo::Affine::new([1.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
    let (shear_max, shear_min) = inspect::singular_values(shear);
    assert_close(shear_max * shear_min, 1.0, 1e-12);
    assert!(shear_max > 1.6 && shear_min < 0.65);
}
