use super::*;
use crate::composition::{ImageAsset, ObjectFit, Placement};
use crate::coordinates::{DataClip, Transform2D};
use crate::elements::Path2D;
use crate::layout::{Rect, SizeUnit};
use crate::scales::SizeScale;
use crate::style::{FillRule, OpaqueColor};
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
    assert_eq!(n1.preset(), PublicationPreset::Nature);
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
    assert_eq!(s1.preset(), PublicationPreset::Science);
    assert_eq!(s1.width_mm().to_bits(), 57.0_f64.to_bits());
    assert_eq!(s2.width_mm().to_bits(), 121.0_f64.to_bits());
    assert_eq!(s3.width_mm().to_bits(), 184.0_f64.to_bits());
    assert_eq!(s1.max_height_mm(), None);
    assert!(PublicationSpec::science(0).is_err());
    assert!(PublicationSpec::science(4).is_err());

    let c1 = PublicationSpec::chi(1)?;
    let c2 = PublicationSpec::chi(2)?;
    assert_eq!(c1.preset(), PublicationPreset::Chi);
    assert_eq!(c1.width_in().to_bits(), 3.42_f64.to_bits());
    assert_eq!(c1.width_mm().to_bits(), 86.868_f64.to_bits());
    assert_eq!(c2.width_in().to_bits(), 7.0_f64.to_bits());
    assert_eq!(c2.width_mm().to_bits(), 177.8_f64.to_bits());
    assert_eq!(c1.max_height_mm(), None);
    assert!(PublicationSpec::chi(0).is_err());
    assert!(PublicationSpec::chi(3).is_err());

    let custom = PublicationSpec::custom(110.5)?;
    assert_eq!(custom.preset(), PublicationPreset::Custom);
    assert_eq!(custom.columns(), None);
    assert_eq!(custom.width_mm().to_bits(), 110.5_f64.to_bits());
    assert_eq!(custom.max_height_mm(), None);
    for spec in [n1, n2, s1, s2, s3, c1, c2, custom] {
        assert_eq!(spec.get_dpi(), Some(300.0));
        assert_eq!(spec.get_raster_width_px(), None);
        assert_eq!(spec.get_matte(), None);
        assert!(!spec.get_transparent());
        let fixed = spec.raster_width_px(750)?;
        assert_eq!(fixed.get_dpi(), None);
        assert_eq!(fixed.get_raster_width_px(), Some(750));
        assert_eq!(fixed.dpi(300.0)?, spec);
        assert_eq!(fixed.without_sampling(), spec.without_sampling());
    }
    for dpi in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(n1.dpi(dpi), Err(crate::Error::Data(_))));
    }
    assert!(matches!(n1.raster_width_px(0), Err(crate::Error::Data(_))));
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
    // Page width alone does not imply any preset-specific requirements.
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
    .point_shape(crate::style::PointShape::Diamond)
    .point_size(
        NumericValues::new("s", [1.0, 1.0]),
        SizeScale::radius(4.0, 4.0)?,
    )
    .point_size_legend(false)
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
    assert_eq!(uniform_report.marker_count(), 2);
    assert_close(uniform_report.min_marker_pt().unwrap(), 3.0, 0.05);
    assert_close(uniform_report.min_raster_dpi().unwrap(), 400.0, 2.0);
    let coarse = uniform.publication_report(spec.raster_width_px(80)?)?;
    assert_eq!(coarse.min_raster_dpi(), uniform_report.min_raster_dpi());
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
fn preflight_distinguishes_visible_ink_from_unsupported_or_clipped_content() -> Result<()> {
    let spec = PublicationSpec::nature(1)?;
    let clip =
        DataClip::path(Path2D::rect(10., 10., 40., 40.)?)?.transform(Transform2D::figure_px())?;
    let clipped = |value: &str, pt, x| -> Result<Element> {
        let text = Text::new(value).style(text_style(pt, TextWeight::Normal)?);
        Ok(
            Element::group([Element::text(text).at((x, 30.), Transform2D::figure_px())?])
                .clip(clip.clone()),
        )
    };
    // A filled hollow shape must not invent a stroke measurement.
    let ring = Path2D::rect(80., 20., 60., 60.)?
        .extend_path(&Path2D::rect(90., 30., 40., 40.)?)
        .fill_rule(FillRule::EvenOdd);
    let svg = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40" fill="black"/></svg>"#,
    )?;
    let page = Plot::drawing()
        .size_with_unit(spec.width_mm(), 60., SizeUnit::Millimeter)?
        .add(clipped("invisible", 2., 200.)?)?
        .add(clipped("crosses clip edge", 6., 45.)?)?
        .add(
            Element::text(Text::math(r"x_i^2").style(text_style(10., TextWeight::Normal)?))
                .at((120., 100.), Transform2D::figure_px())?,
        )?
        .add(
            Element::path(ring)
                .transform(Transform2D::figure_px())
                .fill_paint(Color::rgb(0, 0, 0))
                .no_stroke(),
        )?
        .render()?
        .compose([Placement::at(&svg, (200., 20.))?])?;
    let report = page.output().publication_report(spec)?;
    assert!(report.math_run_count() > 0);
    assert_close(report.ordinary_text_min_pt().unwrap(), 6., 0.01);
    assert_close(report.ordinary_text_max_pt().unwrap(), 6., 0.01);
    assert_eq!(report.stroke_count(), 0);
    assert_eq!(report.marker_count(), 0);
    assert_eq!(report.external_svg_count(), 1);
    assert_eq!(report.raster_image_count(), 0);
    for check in [
        PublicationCheck::MathText,
        PublicationCheck::PathClassification,
        PublicationCheck::Clipping,
        PublicationCheck::ExternalSvg,
    ] {
        assert!(
            report
                .findings()
                .iter()
                .any(|f| f.severity() == PublicationSeverity::Limitation && f.check() == check),
            "{check:?}"
        );
    }
    Ok(())
}

#[test]
fn non_embeddable_and_no_subset_fonts_trigger_font_embedding_advisory() {
    let mut obs = inspect::Observations {
        source_width_mm: 89.0,
        source_height_mm: 60.0,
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

#[test]
fn samples_use_final_width_and_exact_source_aspect_before_device_rounding() -> Result<()> {
    use crate::render::svg_backend::PNG_TARGET_PLAN_CALLS;
    let page = Plot::drawing()
        .size_with_unit(178., 114., SizeUnit::Millimeter)?
        .render()?;
    let spec = PublicationSpec::nature(1)?;
    for (request, width, height) in [
        (spec, 1051, 673),
        (spec.raster_width_px(1051)?, 1051, 674),
        (spec.dpi(300.5)?, 1053, 674),
        // Both dimensions land exactly on a half-pixel tie.
        (spec.dpi(63.5)?, 223, 143),
        (spec.dpi(63.5_f64.next_down())?, 222, 142),
    ] {
        let before = PNG_TARGET_PLAN_CALLS.get();
        let report = page.publication_report(request)?;
        assert_eq!(report.spec(), request);
        assert_eq!(report.sample_width_px(), Some(width));
        assert_eq!(report.sample_height_px(), Some(height));
        assert_eq!(PNG_TARGET_PLAN_CALLS.get(), before + 1);
        assert_close(report.scale(), 0.5, 0.);
    }
    // Seven inches give an exact tie; represented 3.42 inches times 25
    // is just below 85.5, even though binary64 multiplication rounds to 85.5.
    for (columns, dpi, width) in [(1, 25., 85), (2, 12.5, 88)] {
        let report = page.publication_report(PublicationSpec::chi(columns)?.dpi(dpi)?)?;
        assert_eq!(report.sample_width_px(), Some(width));
    }
    let before = PNG_TARGET_PLAN_CALLS.get();
    let report = page.publication_report(spec.without_sampling())?;
    assert_eq!(PNG_TARGET_PLAN_CALLS.get(), before);
    assert_eq!(report.sample_width_px(), None);
    assert_eq!(report.sample_height_px(), None);
    assert_eq!(report.non_opaque_pixel_count(), None);
    assert_eq!(report.max_pixel_contrast(), None);
    assert_close(report.final_height_mm(), 57., 0.);
    Ok(())
}

#[test]
fn sample_contrast_depends_on_actual_paper_matte_and_pixel_coverage() -> Result<()> {
    let page = Plot::drawing()
        .size(100, 100)
        .add(
            Element::path(Path2D::rect(20., 20., 50., 50.)?)
                .transform(Transform2D::figure_px())
                .fill_paint(Color::rgb(0, 0, 0))
                .no_stroke(),
        )?
        .render()?;
    let spec = PublicationSpec::custom(89.)?.raster_width_px(100)?;
    let transparent = spec.transparent(true);
    let black = Some(OpaqueColor::rgb(0, 0, 0));
    let white = Some(OpaqueColor::rgb(255, 255, 255));
    let unknown = page.publication_report(transparent)?;
    assert_eq!(unknown.non_opaque_pixel_count(), Some(7500));
    assert_eq!(unknown.max_pixel_contrast(), None);
    assert!(unknown
        .findings()
        .iter()
        .any(|f| f.check() == PublicationCheck::MarkContrast
            && f.severity() == PublicationSeverity::Limitation));
    let invisible = page.publication_report(transparent.matte(black))?;
    assert_eq!(invisible.non_opaque_pixel_count(), Some(0));
    assert_eq!(invisible.max_pixel_contrast(), Some(1.));
    assert!(invisible
        .findings()
        .iter()
        .any(|f| f.check() == PublicationCheck::MarkContrast
            && f.severity() == PublicationSeverity::Advisory
            && f.measured() == Some(1.)
            && f.unit() == Some("ratio")));
    let visible = page.publication_report(transparent.matte(white))?;
    assert_eq!(visible.max_pixel_contrast(), Some(21.));
    assert!(!visible
        .findings()
        .iter()
        .any(|f| f.check() == PublicationCheck::MarkContrast));
    assert_eq!(
        page.publication_report(spec.matte(black))?
            .max_pixel_contrast(),
        Some(21.)
    );
    Ok(())
}

#[test]
fn sample_device_limits_and_cancellation_leave_the_frozen_page_reusable() -> Result<()> {
    use crate::errors::{BudgetResource, DiagnosticKind, OperationPhase};
    use crate::operation::CancelToken;
    use crate::Error;
    let page = Plot::drawing().size(100, 100).render()?;
    let spec = PublicationSpec::custom(89.)?;
    for (width, expected) in [
        (32769, BudgetResource::RasterDimension),
        (10001, BudgetResource::Pixels),
    ] {
        assert!(matches!(
            page.publication_report(spec.raster_width_px(width)?),
            Err(Error::Render(d)) if matches!(d.kind(), DiagnosticKind::BudgetExceeded { resource, .. } if *resource == expected)
        ));
    }
    for dpi in [0.01, f64::MAX] {
        assert!(matches!(
            page.publication_report(spec.dpi(dpi)?),
            Err(Error::Render(_))
        ));
    }
    let token = CancelToken::new();
    let before = crate::scene::PNG_TARGET_VALIDATION_CALLS.get();
    let options = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |phase| {
            if phase == OperationPhase::Write
                && crate::scene::PNG_TARGET_VALIDATION_CALLS.get() > before
            {
                token.cancel();
            }
            Ok(())
        });
    let small = spec.raster_width_px(50)?;
    assert!(matches!(
        page.publication_report_with_operation(small, &options),
        Err(Error::Cancelled)
    ));
    assert_eq!(page.publication_report(small)?.sample_width_px(), Some(50));
    Ok(())
}
