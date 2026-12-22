use super::*;
use crate::composition::{ImageAsset, ObjectFit, Placement};
use crate::coordinates::{DataClip, Transform2D};
use crate::elements::Path2D;
use crate::layout::{Rect, SizeUnit};
use crate::render::svg_backend::PNG_TARGET_PLAN_CALLS;
use crate::scales::SizeScale;
use crate::style::FillRule;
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
        let default = if [n1, n2, c1, c2].contains(&spec) {
            450.
        } else {
            300.
        };
        assert_eq!(spec.get_dpi(), Some(default));
        assert_eq!(spec.get_raster_width_px(), None);
        assert_eq!(spec.get_matte(), None);
        assert!(!spec.get_transparent());
        let fixed = spec.raster_width_px(750)?;
        assert_eq!(fixed.get_dpi(), None);
        assert_eq!(fixed.get_raster_width_px(), Some(750));
        assert_eq!(fixed.dpi(default)?, spec);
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
    obs.min_raster_dpi = Some(673. * 25.4 / 57.);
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
fn fixed_raster_guidance_depends_on_preset_and_placement_only() -> Result<()> {
    let nature = PublicationSpec::nature(1)?;
    let chi = PublicationSpec::chi(1)?;
    for (spec, ppi, expected) in [
        (nature, 299., Some("photograph")),
        (nature, 300., Some("checklist")),
        (nature, 3242. * 25.4 / 183., Some("checklist")),
        (nature, 450., None),
        (chi, 300., Some("TAPS")),
        (chi, 301., None),
        (PublicationSpec::custom(89.)?, 90., None),
    ] {
        let obs = inspect::Observations {
            min_raster_dpi: Some(ppi),
            ..Default::default()
        };
        for request in [
            spec,
            spec.dpi(600.)?,
            spec.raster_width_px(90)?,
            spec.without_sampling(),
        ] {
            let findings = rules::evaluate(request, &obs);
            let mut raster = findings
                .iter()
                .filter(|f| f.check() == PublicationCheck::RasterResolution);
            if let Some(text) = expected {
                let f = raster.next().unwrap();
                assert!(f.message().contains(text));
                assert_eq!(f.measured(), Some(ppi));
                assert_eq!(f.severity(), PublicationSeverity::Advisory);
            }
            assert!(raster.next().is_none());
        }
    }
    Ok(())
}

#[test]
fn raster_thresholds_absorb_placement_roundoff_but_preserve_measurements() -> Result<()> {
    let nature = PublicationSpec::nature(1)?;
    let science = PublicationSpec::science(1)?;
    let chi = PublicationSpec::chi(2)?;
    let checklist = Some("checklist");
    // Last representable offsets inside the relative tolerance, in ULP.
    for (spec, target, edge, below, equal, above) in [
        (science, 300_f64, 9., Some("Science"), None, None),
        (
            chi,
            300.,
            9.,
            Some("If this is a bitmap diagram"),
            Some("TAPS"),
            None,
        ),
        (nature, 300., 9., Some("photograph"), checklist, checklist),
        (nature, 450., 14., checklist, None, None),
    ] {
        let ulp = target.next_up() - target;
        for (offset, expected) in [
            (-edge - 1., below),
            (-edge, equal),
            (-1., equal),
            (0., equal),
            (1., equal),
            (edge, equal),
            (edge + 1., above),
        ] {
            let measured = target + offset * ulp;
            let obs = inspect::Observations {
                min_raster_dpi: Some(measured),
                ..Default::default()
            };
            let findings = rules::evaluate(spec, &obs);
            let mut raster = findings
                .iter()
                .filter(|f| f.check() == PublicationCheck::RasterResolution);
            if let Some(hint) = expected {
                let finding = raster.next().unwrap();
                assert!(finding.message().contains(hint), "{}", finding.message());
                assert_eq!(finding.unit(), Some("ppi"));
                assert_eq!(finding.measured(), Some(measured));
                if spec == chi {
                    assert_eq!(finding.severity(), PublicationSeverity::Advisory);
                    assert!(finding
                        .message()
                        .contains("TAPS recommends more than 300 PPI"));
                    if offset < -edge {
                        assert!(finding.message().contains("below CHI's 300 PPI minimum"));
                    } else {
                        assert!(!finding.message().contains("CHI"));
                    }
                }
                let shown = if offset.abs() <= edge {
                    target
                } else {
                    measured
                };
                assert!(finding.message().contains(&format!("{shown} PPI.")));
            }
            assert!(raster.next().is_none(), "{spec:?} at {measured}");
        }
    }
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
    // Diamond uses optical axial scale 1.20 * r: r=4 -> 9.6 px extent -> 0.5x -> 3.6 pt.
    assert_close(uniform_report.min_marker_pt().unwrap(), 3.6, 0.05);
    assert_close(uniform_report.min_raster_dpi().unwrap(), 400.0, 2.0);
    let coarse = uniform.publication_report(spec.raster_width_px(80)?)?;
    for report in [
        &coarse,
        &uniform_report,
        &uniform.publication_report(spec.without_sampling())?,
    ] {
        assert_eq!(report.min_raster_dpi(), uniform_report.min_raster_dpi());
        assert!(report
            .findings()
            .iter()
            .any(|f| f.check() == PublicationCheck::RasterResolution
                && f.severity() == PublicationSeverity::Advisory
                && f.measured() == report.min_raster_dpi()));
    }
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
    let before = PNG_TARGET_PLAN_CALLS.get();
    let report = page.output().publication_report(spec)?;
    assert_eq!(PNG_TARGET_PLAN_CALLS.get(), before + 1);
    let disabled = page.output().publication_report(spec.without_sampling())?;
    assert_eq!(PNG_TARGET_PLAN_CALLS.get(), before + 1);
    let coverage = disabled
        .local_coverage(PublicationCheck::MarkVisibility)
        .unwrap();
    assert!(coverage.invisible >= 1 && coverage.disabled >= 1);
    assert_eq!(coverage.attempted_sites, 0);
    assert!(disabled
        .findings()
        .iter()
        .any(|finding| finding.reason() == Some("clipped_out")
            && finding.site().is_some_and(|site| site.panel.is_some())
            && finding
                .affected()
                .zip(finding.checked())
                .is_some_and(|(affected, checked)| (1..=checked).contains(&affected))));
    assert!(
        report
            .local_coverage(PublicationCheck::MarkVisibility)
            .unwrap()
            .unknown
            >= 1
    );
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
fn final_dimensions_round_exact_source_aspect_at_requested_width() -> Result<()> {
    let size = crate::layout::RootSize::with_unit(178., 114., SizeUnit::Millimeter)?;
    let spec = PublicationSpec::nature(1)?;
    for (request, width, height) in [
        (spec, 1577, 1010),
        (spec.dpi(300.)?, 1051, 673),
        (PublicationSpec::custom(89.)?, 1051, 673),
        (spec.raster_width_px(1051)?, 1051, 674),
        (spec.dpi(300.5)?, 1053, 674),
        // Both dimensions land exactly on a half-pixel tie.
        (spec.dpi(63.5)?, 223, 143),
        (spec.dpi(63.5_f64.next_down())?, 222, 142),
    ] {
        assert_eq!(sample::dimensions(size, request)?, Some((width, height)));
    }
    // Seven inches give an exact tie; represented 3.42 inches times 25
    // is just below 85.5, even though binary64 multiplication rounds to 85.5.
    for (columns, dpi, width) in [(1, 25., 85), (2, 12.5, 88)] {
        let request = PublicationSpec::chi(columns)?.dpi(dpi)?;
        assert_eq!(sample::dimensions(size, request)?.unwrap().0, width);
    }
    assert_eq!(sample::dimensions(size, spec.without_sampling())?, None);
    Ok(())
}

#[test]
fn rgba_contrast_tracks_linear_luminance_and_residual_alpha_across_blocks() {
    let mut stats = sample::PixelStats::default();
    stats.observe(&[[0, 0, 0, 255]; 2]);
    let black = stats.summary(2, 1);
    assert_eq!(black.max_contrast, Some(1.));
    let mut findings = Vec::new();
    rules::evaluate_sample(black, &mut findings);
    assert_eq!(findings[0].severity(), PublicationSeverity::Advisory);
    assert_eq!(findings[0].measured(), Some(1.));
    assert_eq!(findings[0].unit(), Some("ratio"));
    stats.observe(&[[128, 128, 128, 255]]);
    assert_close(
        stats.summary(3, 1).max_contrast.unwrap(),
        5.317_210_002_277_984,
        1e-12,
    );
    stats.observe(&[[255, 255, 255, 255]]);
    let clear = stats.summary(4, 1);
    assert_eq!(clear.max_contrast, Some(21.));
    assert_eq!(clear.non_opaque, 0);
    findings.clear();
    rules::evaluate_sample(clear, &mut findings);
    assert!(findings.is_empty());
    stats.observe(&[[0, 0, 0, 254], [255, 255, 255, 0], [1, 2, 3, 255]]);
    let unknown = stats.summary(7, 1);
    assert_eq!(unknown.non_opaque, 2);
    assert_eq!(unknown.max_contrast, None);
    rules::evaluate_sample(unknown, &mut findings);
    assert_eq!(findings[0].severity(), PublicationSeverity::Limitation);
    assert_eq!(findings[0].check(), PublicationCheck::MarkContrast);
}

#[test]
fn static_color_scale_checks_limits_and_exact_bin_paint() -> Result<()> {
    use crate::theme::{
        ColorSpace, ContinuousColorScale, ContinuousColors, Normalization, OpaqueColor,
        SequentialGradient,
    };
    use ScaleEvidence::{Binned, Custom, Periodic};

    let red = OpaqueColor::rgb(180, 20, 40);
    let blue = OpaqueColor::rgb(20, 80, 180);
    let ramp = SequentialGradient::blend([red, blue], ColorSpace::Oklab)?;
    let open = ContinuousColorScale::cyclic(10., 5., Some(ramp.clone()))?;
    assert_eq!(open.map_value(Some(10.))?, open.map_value(Some(15.))?);
    assert!(matches!(
        ContinuousColors::source_evidence(&open, None)?,
        Periodic { open: true }
    ));

    let wrapped = ContinuousColorScale::sequential(Some(ramp.clone().with_cyclic(true)), None)?;
    assert!(matches!(
        ContinuousColors::source_evidence(&wrapped, None)?,
        Periodic { open: true }
    ));

    let loop_ramp = SequentialGradient::blend([red, blue, red], ColorSpace::Oklab)?;
    let closed = ContinuousColorScale::sequential(Some(loop_ramp), None)?
        .normalization(Normalization::cyclic(10., 5.)?)?;
    assert!(matches!(
        ContinuousColors::source_evidence(&closed, None)?,
        Periodic { open: false }
    ));
    let alpha_seam = closed.alpha_range(Some((0.5, 1.)))?;
    assert!(matches!(
        ContinuousColors::source_evidence(&alpha_seam, None)?,
        Periodic { open: true }
    ));

    let bins = ContinuousColorScale::binned(
        [0., 1., 2., 3.],
        true,
        Some(SequentialGradient::blend(
            [red, red, blue],
            ColorSpace::Oklab,
        )?),
    )?;
    for paint in [
        None,
        Some(ContinuousColors::selected((0., 3.), &bins)?.guide_paint([])?),
    ] {
        assert!(matches!(
            ContinuousColors::source_evidence(&bins, paint.as_ref())?,
            Binned {
                equal: 1,
                checked: 2
            }
        ));
    }
    let custom = ContinuousColorScale::sequential(Some(ramp), None)?.normalization(
        Normalization::function(
            |_| panic!("static audit called forward"),
            |_| panic!("static audit called inverse"),
        ),
    )?;
    assert!(matches!(
        ContinuousColors::source_evidence(&custom, None)?,
        Custom
    ));
    Ok(())
}

#[test]
fn color_separation_checks_collisions_auxiliary_cues_and_transparent_backdrop() -> Result<()> {
    use crate::scales::{CategoricalColorScale, QualitativePalette};
    use crate::style::OpaqueColor;
    use crate::CategoryValues;

    let spec = PublicationSpec::custom(89.0)?.without_sampling();
    let x = NumericValues::new("x", [1.0, 2.0, 3.0, 4.0]);
    let y = NumericValues::new("y", [1.0, 2.0, 1.5, 2.5]);
    let hue = CategoryValues::new("group", ["a", "b", "a", "b"])?;

    // Explicit identical categorical colors without an auxiliary cue trigger a Warning.
    let same = OpaqueColor::rgb(0, 114, 178);
    let colliding = Plot::scatter(x.clone(), y.clone())
        .hue(hue.clone())
        .categorical_color_scale(CategoricalColorScale::from_palette(
            QualitativePalette::fixed([same, same])?,
        ))
        .render()?;
    let report = colliding.publication_report(spec)?;
    let cov = report
        .local_coverage(PublicationCheck::ColorSeparation)
        .unwrap();
    assert_eq!((cov.measured, cov.unknown, cov.attempted_sites), (1, 0, 0));
    let finding = report
        .findings()
        .iter()
        .find(|f| f.check() == PublicationCheck::ColorSeparation)
        .expect("collision finding");
    assert_eq!(finding.severity(), PublicationSeverity::Warning);
    assert_eq!(finding.reason(), Some("color_collision"));
    assert_eq!(finding.unit(), Some("oklab"));
    assert_eq!(finding.measured(), Some(0.0));
    assert_eq!((finding.affected(), finding.checked()), (Some(1), Some(1)));
    assert!(finding.scale_scope().is_some());

    // Transparent backdrop without matte must report unknown_backdrop; supplying matte resolves it.
    let transparent = colliding.publication_report(spec.transparent(true))?;
    assert_eq!(
        transparent
            .local_coverage(PublicationCheck::ColorSeparation)
            .unwrap()
            .unknown,
        1
    );
    assert!(transparent.findings().iter().any(|f| {
        f.check() == PublicationCheck::ColorSeparation
            && f.severity() == PublicationSeverity::Limitation
            && f.reason() == Some("unknown_backdrop")
    }));
    let matted = colliding.publication_report(
        spec.transparent(true)
            .matte(Some(OpaqueColor::rgb(255, 255, 255))),
    )?;
    assert_eq!(
        matted
            .local_coverage(PublicationCheck::ColorSeparation)
            .unwrap()
            .measured,
        1
    );
    assert!(matted.findings().iter().any(|f| {
        f.check() == PublicationCheck::ColorSeparation
            && f.severity() == PublicationSeverity::Warning
            && f.reason() == Some("color_collision")
    }));

    // Automatic assisted palette (where CVD/grayscale triggers auxiliary point shapes) suppresses Warning.
    let five_x = NumericValues::new("x", [1.0, 2.0, 3.0, 4.0, 5.0]);
    let five_y = NumericValues::new("y", [1.0, 2.0, 3.0, 2.0, 1.0]);
    let five_g = CategoryValues::new("g", ["g1", "g2", "g3", "g4", "g5"])?;
    let assisted = Plot::scatter(five_x, five_y).hue(five_g).render()?;
    let assisted_report = assisted.publication_report(spec)?;
    assert_eq!(
        assisted_report
            .local_coverage(PublicationCheck::ColorSeparation)
            .unwrap()
            .measured,
        1
    );
    assert!(!assisted_report.findings().iter().any(|f| {
        f.check() == PublicationCheck::ColorSeparation
            && f.severity() == PublicationSeverity::Warning
    }));
    Ok(())
}

#[test]
fn guide_match_checks_translucent_mismatch_opaque_pass_and_independent_alpha() -> Result<()> {
    use crate::scales::{AlphaEncoding, AlphaValues, ColorChannel};

    let spec = PublicationSpec::custom(89.0)?.without_sampling();
    let x = NumericValues::new("x", [1.0, 2.0, 3.0]);
    let y = NumericValues::new("y", [1.0, 2.0, 1.5]);
    let z = NumericValues::new("z", [0.0, 0.5, 1.0]);

    // Default opaque numeric scatter matches opaque colorbar cleanly.
    let opaque = Plot::scatter(x.clone(), y.clone())
        .point_color(ColorChannel::numeric(z.clone()))
        .render()?;
    let opaque_report = opaque.publication_report(spec)?;
    let opaque_cov = opaque_report
        .local_coverage(PublicationCheck::GuideMatch)
        .unwrap();
    assert_eq!((opaque_cov.measured, opaque_cov.unknown), (1, 0));
    assert!(!opaque_report
        .findings()
        .iter()
        .any(|f| f.check() == PublicationCheck::GuideMatch));

    // Author-explicit translucent point alpha (209/255) vs opaque colorbar triggers Warning.
    let translucent = Plot::scatter(x.clone(), y.clone())
        .point_color(ColorChannel::numeric(z.clone()))
        .point_alpha(AlphaEncoding::fixed(209.0 / 255.0)?)?
        .render()?;
    let mismatch_report = translucent.publication_report(spec)?;
    assert_eq!(
        mismatch_report
            .local_coverage(PublicationCheck::GuideMatch)
            .unwrap()
            .measured,
        1
    );
    let mismatch = mismatch_report
        .findings()
        .iter()
        .find(|f| f.check() == PublicationCheck::GuideMatch)
        .expect("guide mismatch finding");
    assert_eq!(mismatch.severity(), PublicationSeverity::Warning);
    assert_eq!(mismatch.reason(), Some("mark_guide_appearance_mismatch"));
    assert_eq!(mismatch.unit(), Some("oklab"));
    assert!(mismatch.measured().is_some_and(|shift| shift > 0.04));
    assert!(mismatch.scale_scope().is_some());

    // Independent data-mapped point_alpha reports Limitation instead of guessing.
    let alpha_vals = AlphaValues::linear(
        NumericValues::new("conf", [0.2, 0.6, 1.0]),
        (0.2, 1.0),
        (0.2, 1.0),
    )?;
    let variable = Plot::scatter(x, y)
        .point_color(ColorChannel::numeric(z))
        .point_alpha(AlphaEncoding::observations(alpha_vals))?
        .render()?;
    let variable_report = variable.publication_report(spec)?;
    assert_eq!(
        variable_report
            .local_coverage(PublicationCheck::GuideMatch)
            .unwrap()
            .unknown,
        1
    );
    assert!(variable_report.findings().iter().any(|f| {
        f.check() == PublicationCheck::GuideMatch
            && f.severity() == PublicationSeverity::Limitation
            && f.reason() == Some("independent_alpha_ambiguity")
    }));
    Ok(())
}

#[test]
fn frozen_color_summary_shares_across_placements_and_stays_constant_with_row_count() -> Result<()> {
    use crate::scales::{CategoricalColorScale, QualitativePalette};
    use crate::style::OpaqueColor;
    use crate::CategoryValues;

    let build_cat = |rows: u32| -> Result<Output> {
        let xs: Vec<f64> = (0..rows).map(f64::from).collect();
        let ys: Vec<f64> = (0..rows).map(|i| f64::from(i % 7)).collect();
        let gs: Vec<&str> = (0..rows)
            .map(|i| match i % 3 {
                0 => "a",
                1 => "b",
                _ => "c",
            })
            .collect();
        let same = OpaqueColor::rgb(20, 90, 160);
        Plot::scatter(NumericValues::new("x", xs), NumericValues::new("y", ys))
            .hue(CategoryValues::new("g", gs)?)
            .categorical_color_scale(CategoricalColorScale::from_palette(
                QualitativePalette::fixed([same, same, OpaqueColor::rgb(210, 90, 0)])?,
            ))
            .render()
    };

    let small = build_cat(10)?;
    let large = build_cat(2000)?;
    let small_scales = small.scene().color_scales.as_ref().expect("small scales");
    let large_scales = large.scene().color_scales.as_ref().expect("large scales");
    assert_eq!(small_scales.len(), 1);
    assert_eq!(large_scales.len(), 1);
    let cat_len = |s: &FrozenColorScale| match &s.summary.as_ref().unwrap().kind {
        FrozenColorKind::Categorical { colors, .. } => colors.len(),
        _ => panic!("expected categorical summary"),
    };
    assert_eq!(cat_len(&small_scales[0]), 3);
    assert_eq!(cat_len(&large_scales[0]), 3);

    // Repeated placements share the Arc summary while reporting independent placement ordinals.
    let sheet = Plot::drawing().size(660, 260).render()?;
    let composed = sheet
        .compose([
            Placement::boxed(&small, Rect::new(0.0, 0.0, 320.0, 240.0)?)?.fit(ObjectFit::Fill),
            Placement::boxed(&small, Rect::new(330.0, 0.0, 320.0, 240.0)?)?.fit(ObjectFit::Fill),
        ])?
        .output()
        .clone();
    let plan = composed.scene().composition().expect("frozen composition");
    let placed: Vec<_> = plan
        .ordered_placements()?
        .into_iter()
        .map(|(_, p)| p.content.native_output().expect("native child"))
        .collect();
    assert!(std::sync::Arc::ptr_eq(
        placed[0].scene().color_scales.as_ref().unwrap(),
        placed[1].scene().color_scales.as_ref().unwrap(),
    ));
    let spec = PublicationSpec::custom(89.0)?.without_sampling();
    let report = composed.publication_report(spec)?;
    assert_eq!(
        report
            .local_coverage(PublicationCheck::ColorSeparation)
            .unwrap()
            .measured,
        2
    );
    let findings: Vec<_> = report
        .findings()
        .iter()
        .filter(|f| f.check() == PublicationCheck::ColorSeparation)
        .collect();
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].scale_scope().unwrap().placement, Some(0));
    assert_eq!(findings[1].scale_scope().unwrap().placement, Some(1));
    assert_ne!(
        findings[0].scale_scope().unwrap().owner,
        findings[1].scale_scope().unwrap().owner
    );
    Ok(())
}

#[test]
fn color_separation_exempts_distinct_auxiliary_shapes_and_flags_same_shape_collisions() -> Result<()>
{
    use crate::output::audit::color::ColorScopeReview;
    use crate::output::audit::{
        FrozenColorKind, FrozenColorScale, FrozenColorSummary, FrozenSurfaceStack,
    };
    use crate::scales::ScaleChannel;
    use crate::style::OpaqueColor;
    use crate::Color;

    let spec = PublicationSpec::custom(89.0)?.without_sampling();
    let white = Color::rgb(255, 255, 255);
    let surfaces = FrozenSurfaceStack {
        canvas: white,
        panel: white,
        legend_frame: None,
        legend_inside: false,
    };
    let check_colors =
        |colors: Vec<OpaqueColor>, cues: Option<usize>| -> Result<ColorScopeReview> {
            let mut review = ColorScopeReview::new(spec);
            review.mapping(
                &FrozenColorScale {
                    panel: crate::layout::PanelPath::root(),
                    layer: None,
                    channel: ScaleChannel::PointColor,
                    evidence: None,
                    summary: Some(FrozenColorSummary {
                        surfaces,
                        has_guide: true,
                        mark_alpha: Some(1.0),
                        guide_alpha: Some(1.0),
                        has_independent_alpha: false,
                        kind: FrozenColorKind::Categorical {
                            colors,
                            has_auxiliary_cue: cues.is_some(),
                            auxiliary_cue_count: cues,
                        },
                    }),
                },
                None,
                None,
            )?;
            Ok(review)
        };

    let base_11 = vec![
        OpaqueColor::rgb(0, 70, 140),
        OpaqueColor::rgb(190, 60, 0),
        OpaqueColor::rgb(0, 120, 80),
        OpaqueColor::rgb(130, 50, 140),
        OpaqueColor::rgb(150, 110, 0),
        OpaqueColor::rgb(20, 120, 150),
        OpaqueColor::rgb(180, 30, 90),
        OpaqueColor::rgb(70, 100, 20),
        OpaqueColor::rgb(90, 70, 180),
        OpaqueColor::rgb(140, 80, 40),
        OpaqueColor::rgb(40, 40, 40),
    ];

    // 1. Slots 0 & 1 have distinct shapes (Circle vs Plus): collision -> Advisory, NOT Warning.
    let mut colliding_distinct = base_11.clone();
    colliding_distinct[1] = colliding_distinct[0];
    let review = check_colors(colliding_distinct, Some(11))?;
    assert_eq!(review.findings.len(), 1);
    assert_eq!(review.findings[0].severity(), PublicationSeverity::Advisory);
    assert_eq!(
        review.findings[0].reason(),
        Some("assisted_by_auxiliary_cue")
    );

    // 2. Slot 11 shares Circle with slot 0 (0 % 11 == 11 % 11): collision -> Warning.
    let mut colliding_same = base_11.clone();
    colliding_same.push(base_11[0]);
    let review = check_colors(colliding_same, Some(11))?;
    let warning = review
        .findings
        .iter()
        .find(|f| f.severity() == PublicationSeverity::Warning)
        .expect("slot 0 vs slot 11 collision must emit Warning");
    assert_eq!(warning.reason(), Some("color_collision"));
    assert_eq!(warning.affected(), Some(1));

    // 3. Equiluminant hues on distinct shapes (0, 1) are exempted when (0, 11) is well separated.
    let mut weak_distinct = base_11.clone();
    weak_distinct[0] = OpaqueColor::rgb(0, 100, 180);
    weak_distinct[1] = OpaqueColor::rgb(190, 42, 42);
    weak_distinct.push(OpaqueColor::rgb(220, 190, 20));
    assert!(check_colors(weak_distinct, Some(11))?.findings.is_empty());

    // 4. Equiluminant hues on same-shape pair (0, 11) MUST be flagged.
    let mut weak_same = base_11;
    weak_same[0] = OpaqueColor::rgb(0, 100, 180);
    weak_same.push(OpaqueColor::rgb(190, 42, 42));
    let review = check_colors(weak_same, Some(11))?;
    assert!(review
        .findings
        .iter()
        .any(|f| f.reason() == Some("weak_grayscale_separation") && f.affected() == Some(1)));

    assert_eleven_category_scatter_auxiliary_cues(spec)
}

fn assert_eleven_category_scatter_auxiliary_cues(spec: PublicationSpec) -> Result<()> {
    use crate::output::audit::FrozenColorKind;
    use crate::CategoryValues;

    let xs: Vec<f64> = (0..11).map(|i| f64::from(i + 1)).collect();
    let ys: Vec<f64> = (0..11).map(|i| f64::from((i * 3) % 11 + 1)).collect();
    let gs: Vec<String> = (0..11).map(|i| format!("cat_{i:02}")).collect();
    let eleven = Plot::scatter(NumericValues::new("x", xs), NumericValues::new("y", ys))
        .hue(CategoryValues::new("cat", gs)?)
        .render()?;
    let scales = eleven.scene().color_scales.as_ref().expect("color scales");
    let FrozenColorKind::Categorical {
        colors,
        has_auxiliary_cue,
        auxiliary_cue_count,
    } = &scales[0].summary.as_ref().unwrap().kind
    else {
        panic!("expected categorical summary");
    };
    assert_eq!(colors.len(), 11);
    assert!(*has_auxiliary_cue);
    assert_eq!(*auxiliary_cue_count, Some(11));

    let report = eleven.publication_report(spec)?;
    assert!(!report
        .findings()
        .iter()
        .any(|f| f.check() == PublicationCheck::ColorSeparation));
    assert_six_hatch_bar_auxiliary_cues(spec)
}

#[expect(
    clippy::too_many_lines,
    reason = "verifies 6-hatch per-pair audit rules, 5-backend export, picking, and zero spurious audit warnings"
)]
fn assert_six_hatch_bar_auxiliary_cues(spec: PublicationSpec) -> Result<()> {
    use crate::output::audit::color::ColorScopeReview;
    use crate::output::audit::{
        FrozenColorKind, FrozenColorScale, FrozenColorSummary, FrozenSurfaceStack,
    };
    use crate::output::page::{PublicationItem, PublicationPaint};
    use crate::output::Format;
    use crate::plots::BarInput;
    use crate::scales::ScaleChannel;
    use crate::style::OpaqueColor;
    use crate::{CategoryValues, Color};

    let white = Color::rgb(255, 255, 255);
    let surfaces = FrozenSurfaceStack {
        canvas: white,
        panel: white,
        legend_frame: None,
        legend_inside: false,
    };
    let check_area = |colors: Vec<OpaqueColor>, cues: Option<usize>| -> Result<ColorScopeReview> {
        let mut review = ColorScopeReview::new(spec);
        review.mapping(
            &FrozenColorScale {
                panel: crate::layout::PanelPath::root(),
                layer: None,
                channel: ScaleChannel::FillColor,
                evidence: None,
                summary: Some(FrozenColorSummary {
                    surfaces,
                    has_guide: true,
                    mark_alpha: Some(1.0),
                    guide_alpha: Some(1.0),
                    has_independent_alpha: false,
                    kind: FrozenColorKind::Categorical {
                        colors,
                        has_auxiliary_cue: cues.is_some(),
                        auxiliary_cue_count: cues,
                    },
                }),
            },
            None,
            None,
        )?;
        Ok(review)
    };

    let base_6 = vec![
        OpaqueColor::rgb(0, 70, 140),
        OpaqueColor::rgb(190, 60, 0),
        OpaqueColor::rgb(0, 120, 80),
        OpaqueColor::rgb(130, 50, 140),
        OpaqueColor::rgb(150, 110, 0),
        OpaqueColor::rgb(20, 120, 150),
    ];

    // Distinct hatch pairs (0 vs 1): collision downgraded to Advisory, NOT Warning.
    let mut colliding_distinct = base_6.clone();
    colliding_distinct[1] = colliding_distinct[0];
    let review = check_area(colliding_distinct, Some(6))?;
    assert_eq!(review.findings.len(), 1);
    assert_eq!(review.findings[0].severity(), PublicationSeverity::Advisory);
    assert_eq!(
        review.findings[0].reason(),
        Some("assisted_by_auxiliary_cue")
    );

    // Same-hatch pair (0 vs 6, 0 % 6 == 6 % 6): collision MUST emit Warning.
    let mut colliding_same = base_6.clone();
    colliding_same.push(base_6[0]);
    let review = check_area(colliding_same, Some(6))?;
    let warning = review
        .findings
        .iter()
        .find(|f| f.severity() == PublicationSeverity::Warning)
        .expect("slot 0 vs slot 6 same-hatch collision must emit Warning");
    assert_eq!(warning.reason(), Some("color_collision"));
    assert_eq!(warning.affected(), Some(1));

    // Equiluminant hues on distinct hatches (0, 1) are exempted when (0, 6) is well separated.
    let mut weak_distinct = base_6.clone();
    weak_distinct[0] = OpaqueColor::rgb(0, 100, 180);
    weak_distinct[1] = OpaqueColor::rgb(190, 42, 42);
    weak_distinct.push(OpaqueColor::rgb(220, 190, 20));
    assert!(check_area(weak_distinct, Some(6))?.findings.is_empty());

    // Equiluminant hues on same-hatch pair (0, 6) MUST be flagged.
    let mut weak_same = base_6;
    weak_same[0] = OpaqueColor::rgb(0, 100, 180);
    weak_same.push(OpaqueColor::rgb(190, 42, 42));
    let review = check_area(weak_same, Some(6))?;
    assert!(review
        .findings
        .iter()
        .any(|f| f.reason() == Some("weak_grayscale_separation") && f.affected() == Some(1)));

    // 12-category stacked bar and 12-category horizontal bar:
    // verify Paint::Hatch across PublicationPage, SVG, PDF, PGF, PostScript, PNG + audit.
    let mut cats = Vec::new();
    let mut series = Vec::new();
    let mut vals = Vec::new();
    for g in ["G1", "G2"] {
        for s in 0..12_u32 {
            cats.push(g.to_owned());
            series.push(format!("S{s:02}"));
            vals.push(f64::from((s % 4) + 2));
        }
    }
    let stacked = Plot::stacked_bar(
        CategoryValues::new("group", cats.clone())?,
        NumericValues::new("value", vals.clone()),
        CategoryValues::new("series", series.clone())?,
    )
    .size(720, 460)
    .render()?;

    let horiz = Plot::horizontal_bar(
        CategoryValues::new("group", cats)?,
        BarInput::estimates(NumericValues::new("value", vals)),
    )
    .series(CategoryValues::new("series", series)?)
    .size(720, 560)
    .render()?;

    for (label, out) in [("stacked_bar", &stacked), ("horizontal_bar", &horiz)] {
        let scales = out.scene().color_scales.as_ref().expect("bar color scales");
        let FrozenColorKind::Categorical {
            colors,
            has_auxiliary_cue,
            auxiliary_cue_count,
        } = &scales[0].summary.as_ref().unwrap().kind
        else {
            panic!("{label}: expected categorical summary");
        };
        assert_eq!(colors.len(), 12, "{label}");
        assert!(*has_auxiliary_cue, "{label}");
        assert_eq!(*auxiliary_cue_count, Some(6), "{label}");

        // PublicationPage retains PublicationPaint::Hatch for both bars (20 hatched) and legend swatches (10 hatched).
        let page = out.publication_page()?;
        let hatch_count = page
            .items()
            .filter(|item| {
                matches!(
                    item,
                    PublicationItem::Fill {
                        paint: PublicationPaint::Hatch { .. },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            hatch_count, 30,
            "{label}: 2*10 hatched bars + 10 hatched swatches"
        );

        // All 5 export formats render cleanly with native hatch pattern definitions.
        let svg_bytes = out.encode(Format::svg())?;
        let svg = std::str::from_utf8(&svg_bytes).expect("valid utf-8 svg");
        assert!(
            svg.contains("<pattern id=\"paint-"),
            "{label} SVG missing <pattern>"
        );

        let pdf = out.encode(Format::pdf())?;
        assert!(pdf.starts_with(b"%PDF-"), "{label} invalid PDF");
        assert!(
            pdf.windows(b"/PatternType 1".len())
                .any(|w| w == b"/PatternType 1"),
            "{label} PDF missing tiling pattern"
        );

        let pgf = out.encode(Format::pgf())?;
        let pgf_str = std::str::from_utf8(&pgf).expect("valid utf-8 pgf");
        assert!(
            pgf_str.contains(r"\pgfusepath{fill}"),
            "{label} PGF missing fill"
        );

        let eps = out.encode(Format::eps())?;
        let eps_str = std::str::from_utf8(&eps).expect("valid utf-8 eps");
        assert!(eps_str.starts_with("%!PS-Adobe-"), "{label} invalid EPS");
        assert!(
            eps_str.contains("makepattern setpattern"),
            "{label} EPS missing pattern"
        );

        let png = out.encode(Format::png())?;
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{label} invalid PNG");

        // Audit reports zero spurious PathClassification limitations (from inset separator rings)
        // and zero hard ColorSeparation warnings.
        let report = out.publication_report(spec)?;
        assert!(
            !report
                .findings()
                .iter()
                .any(|f| f.check() == PublicationCheck::PathClassification),
            "{label}: unexpected PathClassification limitation: {:?}",
            report.findings()
        );
        assert!(
            !report.findings().iter().any(|f| {
                f.check() == PublicationCheck::ColorSeparation
                    && f.severity() == PublicationSeverity::Warning
            }),
            "{label}: unexpected ColorSeparation warning: {:?}",
            report.findings()
        );
    }

    // Sampled audit on 12-category stacked bar produces zero PathClassification or MarkContrast
    // unknown_attribution limitations on the hatched bars, and clears Nature(2) double-column
    // stroke_width limits (<= 1.0 pt) with zero StrokeWidth warnings.
    let sampled_spec = PublicationSpec::custom(160.0)?;
    let sampled_report = stacked.publication_report(sampled_spec)?;
    assert!(
        !sampled_report
            .findings()
            .iter()
            .any(|f| f.check() == PublicationCheck::PathClassification),
        "sampled stacked bar had PathClassification limitation: {:?}",
        sampled_report.findings()
    );
    let mut nature_cats = Vec::new();
    let mut nature_series = Vec::new();
    let mut nature_vals = Vec::new();
    for g in ["G1", "G2"] {
        for s in 0..12_u32 {
            nature_cats.push(g.to_owned());
            nature_series.push(format!("S{s:02}"));
            nature_vals.push(f64::from((s % 4) + 2));
        }
    }
    let nature_stacked = Plot::stacked_bar(
        CategoryValues::new("group", nature_cats)?,
        NumericValues::new("value", nature_vals),
        CategoryValues::new("series", nature_series)?,
    )
    .theme(crate::Theme::nature())
    .size(1040, 520)
    .render()?;
    let nature_report =
        nature_stacked.publication_report(PublicationSpec::nature(2)?.without_sampling())?;
    assert!(
        !nature_report
            .findings()
            .iter()
            .any(|f| f.check() == PublicationCheck::StrokeWidth),
        "12-category Nature(2) stacked bar triggered StrokeWidth finding: {:?}",
        nature_report.findings()
    );
    Ok(())
}
