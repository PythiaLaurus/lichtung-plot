//! Preset review heuristics and descriptive limitations.

use super::inspect::{BoldStatus, InspectionFlags, Observations};
use super::spec::{PublicationPreset, PublicationSpec};
use super::{
    FrozenColorScale, PublicationCheck, PublicationCoverage, PublicationFinding,
    PublicationScaleScope, PublicationSeverity, ScaleEvidence,
};

#[derive(Debug, Default)]
pub(in crate::output) struct ColorScaleReview {
    pub(in crate::output) coverage: PublicationCoverage,
    pub(in crate::output) findings: Vec<PublicationFinding>,
}

impl ColorScaleReview {
    pub(in crate::output) fn mapping(
        &mut self,
        mapping: &FrozenColorScale,
        placement: Option<usize>,
        owner: Option<usize>,
    ) -> crate::Result<()> {
        use ScaleEvidence::{Binned, Custom, Missing, Periodic, Unsupported};

        let (reason, message, counts) = match mapping.evidence {
            Periodic { open } => {
                self.coverage.measured += 1;
                if !open {
                    return Ok(());
                }
                ("open_periodic_seam", "The source colors approaching the two sides of the period differ. Use matching endpoint colors and alpha for a closed seam.", Some((1, 1)))
            }
            Binned { equal, checked } => {
                self.coverage.measured += 1;
                if equal == 0 {
                    return Ok(());
                }
                ("identical_adjacent_bins", "Adjacent bins have exactly the same source color. Give neighboring bins distinct source colors or revise the boundaries.", Some((equal, checked)))
            }
            Missing => ("missing_source_mapping", "No effective numeric color mapping was frozen for this channel.", None),
            Custom => ("custom_normalization", "The source mapping uses a custom normalization. Its behavior is unknown to this static check.", None),
            Unsupported => ("unsupported_source_mapping", "This check only covers periodic seam closure and exact adjacent bin colors. It does not assess sequential, diverging or combined color mappings.", None),
        };
        if counts.is_none() {
            self.coverage.unknown += 1;
        }
        crate::layout::fit::reserve_growth(&mut self.findings, 1, "color scale findings")?;
        self.findings.push(PublicationFinding {
            severity: if counts.is_some() {
                PublicationSeverity::Advisory
            } else {
                PublicationSeverity::Limitation
            },
            check: PublicationCheck::ColorScale,
            measured: None,
            unit: None,
            message: message.into(),
            site: None,
            scale_scope: Some(Box::new(PublicationScaleScope {
                panel: mapping.panel.clone(),
                layer: mapping.layer,
                channel: mapping.channel,
                placement,
                owner,
            })),
            local_counts: counts.or(Some((1, 1))),
            reason: Some(reason),
        });
        Ok(())
    }

    pub(super) fn assets_without_source(&mut self, count: usize) -> crate::Result<()> {
        if count == 0 {
            return Ok(());
        }
        self.coverage.unknown += count;
        crate::layout::fit::reserve_growth(&mut self.findings, 1, "color scale findings")?;
        self.findings.push(PublicationFinding {
            severity: PublicationSeverity::Limitation,
            check: PublicationCheck::ColorScale,
            measured: None,
            unit: None,
            message:
                "No effective source numeric color mapping is available for these embedded assets."
                    .into(),
            site: None,
            scale_scope: None,
            local_counts: Some((count, count)),
            reason: Some("asset_without_source_mapping"),
        });
        Ok(())
    }
}

const BOUND_EPS: f64 = 1e-3;
const TARGET_PT_TOL: f64 = 0.05;

fn push(
    findings: &mut Vec<PublicationFinding>,
    severity: PublicationSeverity,
    check: PublicationCheck,
    measured: Option<f64>,
    unit: Option<&'static str>,
    message: String,
) {
    findings.push(PublicationFinding {
        severity,
        check,
        measured,
        unit,
        message,
        site: None,
        scale_scope: None,
        local_counts: None,
        reason: None,
    });
}

fn has_lowercase_letters_only(text: &str) -> bool {
    let mut saw_alpha = false;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            saw_alpha = true;
            if !ch.is_lowercase() {
                return false;
            }
        }
    }
    saw_alpha
}

fn has_uppercase_letters_only(text: &str) -> bool {
    let mut saw_alpha = false;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            saw_alpha = true;
            if !ch.is_uppercase() {
                return false;
            }
        }
    }
    saw_alpha
}

pub(super) fn evaluate(spec: PublicationSpec, obs: &Observations) -> Vec<PublicationFinding> {
    let mut findings = Vec::new();
    match spec.preset() {
        PublicationPreset::Nature => evaluate_nature(obs, &mut findings),
        PublicationPreset::Science => evaluate_science(obs, &mut findings),
        PublicationPreset::Chi | PublicationPreset::Custom => {}
    }
    evaluate_raster(spec.preset(), obs, &mut findings);
    evaluate_common(spec.preset(), obs, &mut findings);
    findings
}

pub(super) fn evaluate_sample(
    sample: super::sample::Summary,
    findings: &mut Vec<PublicationFinding>,
) {
    match sample.max_contrast {
        Some(ratio) if ratio < 3.0 => push(
            findings,
            PublicationSeverity::Advisory,
            PublicationCheck::MarkContrast,
            Some(ratio),
            Some("ratio"),
            "No pair of pixels in the sampled page reaches 3:1 luminance contrast. Check fine marks at this size and increase their contrast against the background.".into(),
        ),
        None => push(
            findings,
            PublicationSeverity::Limitation,
            PublicationCheck::MarkContrast,
            None,
            None,
            format!(
                "{} pixel(s) retain transparency. Whole-page contrast depends on the background; specify the intended matte to assess it.",
                sample.non_opaque
            ),
        ),
        Some(_) => {}
    }
}

fn evaluate_nature(obs: &Observations, findings: &mut Vec<PublicationFinding>) {
    if obs.final_height_mm > 170.0 + BOUND_EPS {
        push(
            findings,
            PublicationSeverity::Warning,
            PublicationCheck::Height,
            Some(obs.final_height_mm),
            Some("mm"),
            format!(
                "proportional final height {:.2} mm exceeds Nature maximum height of 170 mm",
                obs.final_height_mm
            ),
        );
    }

    if let Some(min_pt) = obs.ordinary_text_min_pt {
        if min_pt < 5.0 - BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Warning,
                PublicationCheck::TextSize,
                Some(min_pt),
                Some("pt"),
                format!(
                    "smallest classified ordinary text is {min_pt:.2} pt, below Nature 5-7 pt range"
                ),
            );
        }
    }
    if let Some(max_pt) = obs.ordinary_text_max_pt {
        if max_pt > 7.0 + BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Warning,
                PublicationCheck::TextSize,
                Some(max_pt),
                Some("pt"),
                format!(
                    "largest classified ordinary text is {max_pt:.2} pt, above Nature 5-7 pt range (excluding 8 pt bold lowercase panel tags)"
                ),
            );
        }
    }

    evaluate_panel_tags(obs, findings, 8.0, true, "Nature", "8 pt bold lowercase");

    if let Some(min_stroke) = obs.min_stroke_pt {
        if min_stroke < 0.25 - BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Warning,
                PublicationCheck::StrokeWidth,
                Some(min_stroke),
                Some("pt"),
                format!(
                    "thinnest measured stroke is {min_stroke:.3} pt, below Nature 0.25-1 pt guidance"
                ),
            );
        }
    }
    if let Some(max_stroke) = obs.max_stroke_pt {
        if max_stroke > 1.0 + BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Warning,
                PublicationCheck::StrokeWidth,
                Some(max_stroke),
                Some("pt"),
                format!(
                    "thickest measured stroke is {max_stroke:.3} pt, above Nature 0.25-1 pt guidance"
                ),
            );
        }
    }
}

fn evaluate_science(obs: &Observations, findings: &mut Vec<PublicationFinding>) {
    if let Some(min_pt) = obs.ordinary_text_min_pt {
        if min_pt < 5.0 - BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Warning,
                PublicationCheck::TextSize,
                Some(min_pt),
                Some("pt"),
                format!(
                    "smallest classified ordinary text is {min_pt:.2} pt, below Science 5 pt minimum"
                ),
            );
        } else if min_pt < 6.0 - BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Advisory,
                PublicationCheck::TextSize,
                Some(min_pt),
                Some("pt"),
                format!(
                    "smallest classified ordinary text is {min_pt:.2} pt; meets the Science 5 pt minimum but falls below the recommended size of about 7 pt"
                ),
            );
        }
    }
    if let Some(max_pt) = obs.ordinary_text_max_pt {
        if max_pt > 8.0 + BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Advisory,
                PublicationCheck::TextSize,
                Some(max_pt),
                Some("pt"),
                format!(
                    "largest classified ordinary text is {max_pt:.2} pt, above Science ~7 pt ordinary label guidance"
                ),
            );
        }
    }

    evaluate_panel_tags(
        obs,
        findings,
        10.0,
        false,
        "Science",
        "10 pt bold uppercase",
    );

    if let Some(min_stroke) = obs.min_stroke_pt {
        if min_stroke < 0.5 - BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Warning,
                PublicationCheck::StrokeWidth,
                Some(min_stroke),
                Some("pt"),
                format!(
                    "thinnest measured stroke is {min_stroke:.3} pt, below Science 0.5 pt minimum"
                ),
            );
        }
    }

    if let Some(min_marker) = obs.min_marker_pt {
        if min_marker < 6.0 - BOUND_EPS {
            push(
                findings,
                PublicationSeverity::Warning,
                PublicationCheck::MarkerSize,
                Some(min_marker),
                Some("pt"),
                format!(
                    "smallest reliably measured marker is {min_marker:.2} pt, below Science 6 pt symbol guidance"
                ),
            );
        }
    }
}

fn evaluate_raster(
    preset: PublicationPreset,
    obs: &Observations,
    findings: &mut Vec<PublicationFinding>,
) {
    let Some(measured) = obs.min_raster_dpi else {
        return;
    };
    // Unit conversion, transformed extents and final scaling each round.
    // Allow 8 relative epsilons (about 9 ULP at 300 and 14 at 450) only
    // when comparing with a boundary. Keep the original measurement.
    let ppi = [300., 450.]
        .into_iter()
        .find(|&target| (measured - target).abs() <= 8. * f64::EPSILON * target)
        .unwrap_or(measured);
    let (severity, guidance) = match preset {
        PublicationPreset::Nature if ppi < 300.0 => (PublicationSeverity::Advisory,
            "If this is a photograph, check Nature's 300 PPI minimum. Use a higher-resolution source or reduce its placed size."),
        PublicationPreset::Nature if ppi < 450.0 => (PublicationSeverity::Advisory,
            "Check the source against Nature's 450 DPI main-figure image export checklist. Use editable vectors where possible."),
        PublicationPreset::Science if ppi < 300.0 => (PublicationSeverity::Warning,
            "Science calls for 300 PPI at final size. Use a higher-resolution source or reduce its placed size."),
        PublicationPreset::Chi if ppi < 300.0 => (PublicationSeverity::Advisory,
            "If this is a bitmap diagram, its resolution is below CHI's 300 PPI minimum. ACM TAPS recommends more than 300 PPI."),
        PublicationPreset::Chi if ppi <= 300.0 => (PublicationSeverity::Advisory,
            "ACM TAPS recommends more than 300 PPI."),
        _ => return,
    };
    push(
        findings,
        severity,
        PublicationCheck::RasterResolution,
        Some(measured),
        Some("ppi"),
        format!("Lowest effective embedded raster resolution: {ppi} PPI. {guidance}"),
    );
}

fn evaluate_panel_tags(
    obs: &Observations,
    findings: &mut Vec<PublicationFinding>,
    target_pt: f64,
    expect_lowercase: bool,
    preset_name: &str,
    expected_desc: &str,
) {
    if obs.panel_tags.is_empty() {
        return;
    }
    let mut off_size: Option<f64> = None;
    let mut off_size_count = 0usize;
    let mut non_bold_count = 0usize;
    let mut unknown_bold_count = 0usize;
    let mut wrong_case_count = 0usize;

    let mut sorted_ids: Vec<usize> = obs.panel_tags.keys().copied().collect();
    sorted_ids.sort_unstable();
    for id in sorted_ids {
        let tag = &obs.panel_tags[&id];
        if !tag.has_math && !tag.has_anisotropic {
            if let (Some(min_pt), Some(max_pt)) = (tag.min_pt, tag.max_pt) {
                let low_err = (target_pt - min_pt).max(0.0);
                let high_err = (max_pt - target_pt).max(0.0);
                if low_err > TARGET_PT_TOL || high_err > TARGET_PT_TOL {
                    off_size_count += 1;
                    let candidate = if low_err >= high_err { min_pt } else { max_pt };
                    off_size = Some(off_size.map_or(candidate, |cur| {
                        if (candidate - target_pt).abs() > (cur - target_pt).abs() {
                            candidate
                        } else {
                            cur
                        }
                    }));
                }
            }
            let text = tag.effective_text();
            let case_ok = if expect_lowercase {
                has_lowercase_letters_only(text)
            } else {
                has_uppercase_letters_only(text)
            };
            if !case_ok {
                wrong_case_count += 1;
            }
        }
        match tag.bold {
            BoldStatus::NonBold => non_bold_count += 1,
            BoldStatus::Unknown => unknown_bold_count += 1,
            BoldStatus::Unseen | BoldStatus::Bold => {}
        }
    }

    if let Some(measured) = off_size {
        push(
            findings,
            PublicationSeverity::Warning,
            PublicationCheck::PanelTag,
            Some(measured),
            Some("pt"),
            format!(
                "panel tags outside the target size: {off_size_count}; the size furthest from the target is {measured:.2} pt. {preset_name} recommends {expected_desc}"
            ),
        );
    }
    if non_bold_count > 0 {
        push(
            findings,
            PublicationSeverity::Warning,
            PublicationCheck::PanelTag,
            None,
            None,
            format!(
                "{non_bold_count} panel tag(s) use a non-bold face; {preset_name} expects {expected_desc}"
            ),
        );
    }
    if wrong_case_count > 0 {
        let case_word = if expect_lowercase {
            "lowercase"
        } else {
            "uppercase"
        };
        push(
            findings,
            PublicationSeverity::Warning,
            PublicationCheck::PanelTag,
            None,
            None,
            format!(
                "{wrong_case_count} panel tag(s) are not {case_word}; {preset_name} expects {expected_desc}"
            ),
        );
    }
    if unknown_bold_count > 0 {
        push(
            findings,
            PublicationSeverity::Limitation,
            PublicationCheck::PanelTag,
            None,
            None,
            format!("font weight could not be determined for {unknown_bold_count} panel tag(s)"),
        );
    }
}

fn evaluate_common(
    preset: PublicationPreset,
    obs: &Observations,
    findings: &mut Vec<PublicationFinding>,
) {
    evaluate_advisories(preset, obs, findings);
    evaluate_limitations(obs, findings);
}

fn evaluate_advisories(
    preset: PublicationPreset,
    obs: &Observations,
    findings: &mut Vec<PublicationFinding>,
) {
    let non_embeddable = obs.font_count.saturating_sub(obs.embeddable_font_count);
    if non_embeddable > 0 {
        push(
            findings,
            PublicationSeverity::Advisory,
            PublicationCheck::FontEmbedding,
            None,
            None,
            format!(
                "{non_embeddable} of {} visible native font face(s) lack editable/installable outline embedding flags; embedded-font export is unavailable and text must be outlined or switched to an embeddable face",
                obs.font_count
            ),
        );
    }
    let no_subset = obs
        .embeddable_font_count
        .saturating_sub(obs.subsettable_font_count);
    if no_subset > 0 {
        push(
            findings,
            PublicationSeverity::Advisory,
            PublicationCheck::FontEmbedding,
            None,
            None,
            format!(
                "{no_subset} embeddable native font face(s) disallow subsetting; subset-only embedded export requires outlines or another face"
            ),
        );
    }
    if obs.flags.has(InspectionFlags::VIEWER_FONT_SVG) {
        push(
            findings,
            PublicationSeverity::Advisory,
            PublicationCheck::FontEmbedding,
            None,
            None,
            "an embedded external SVG asset requires viewer fonts instead of self-contained outlines"
                .to_owned(),
        );
    }
    if obs.image_font_substitution_count > 0 {
        push(
            findings,
            PublicationSeverity::Advisory,
            PublicationCheck::FontEmbedding,
            None,
            None,
            format!(
                "{} font substitution(s) occurred while preparing external SVG image text",
                obs.image_font_substitution_count
            ),
        );
    }
    if obs.deferred_pixel_field_count > 0 {
        push(
            findings,
            PublicationSeverity::Advisory,
            PublicationCheck::RasterResolution,
            None,
            None,
            format!(
                "The resolution of {} image(s) depends on the DPI chosen at export.",
                obs.deferred_pixel_field_count
            ),
        );
    }
    if obs.math_run_count > 0
        && matches!(
            preset,
            PublicationPreset::Nature | PublicationPreset::Science
        )
    {
        if let Some(min_math) = obs.math_min_pt {
            if min_math < 5.0 - BOUND_EPS {
                push(
                    findings,
                    PublicationSeverity::Advisory,
                    PublicationCheck::MathText,
                    Some(min_math),
                    Some("pt"),
                    format!(
                        "mathematical text run(s) reach {min_math:.2} pt (below 5 pt); review script and symbol legibility at final size"
                    ),
                );
            }
        }
    }
}

fn push_limitation(
    findings: &mut Vec<PublicationFinding>,
    check: PublicationCheck,
    measured: Option<f64>,
    unit: Option<&'static str>,
    message: String,
) {
    push(
        findings,
        PublicationSeverity::Limitation,
        check,
        measured,
        unit,
        message,
    );
}

fn evaluate_limitations(obs: &Observations, findings: &mut Vec<PublicationFinding>) {
    if obs.math_run_count > 0 {
        let construction_note = if obs.flags.has(InspectionFlags::MATH_CONSTRUCTION) {
            " and assembled glyph constructions"
        } else {
            ""
        };
        push_limitation(
            findings,
            PublicationCheck::MathText,
            obs.math_min_pt,
            obs.math_min_pt.map(|_| "pt"),
            format!(
                "{} mathematical glyph run(s){construction_note} are reported descriptively and not hard-classified as ordinary prose",
                obs.math_run_count
            ),
        );
    }
    if obs.unknown_role_text_count > 0 {
        push_limitation(
            findings,
            PublicationCheck::UnknownRole,
            None,
            None,
            format!(
                "{} visible native text run(s) have no semantic owner role, preventing role-specific typography classification",
                obs.unknown_role_text_count
            ),
        );
    }
    if obs.flags.any(
        InspectionFlags::ANISOTROPIC_TEXT
            | InspectionFlags::ANISOTROPIC_STROKE
            | InspectionFlags::ANISOTROPIC_MARKER
            | InspectionFlags::SHEARED_RASTER,
    ) {
        push_limitation(
            findings,
            PublicationCheck::Transform,
            None,
            None,
            "non-uniform scaling or shear transforms affect painted marks, preventing exact scalar size or stroke classification"
                .to_owned(),
        );
    }
    if obs.flags.any(
        InspectionFlags::CLIPPED_TEXT
            | InspectionFlags::CLIPPED_MARKER
            | InspectionFlags::CLIPPED_STROKE,
    ) {
        push_limitation(
            findings,
            PublicationCheck::Clipping,
            None,
            None,
            "active clipping intersects painted marks (text, markers or strokes); verify visible geometry at final size"
                .to_owned(),
        );
    }
    if obs.flags.any(
        InspectionFlags::HOLLOW_FILL_PATH
            | InspectionFlags::HOLLOW_STROKE_PATH
            | InspectionFlags::PATTERN_TILE,
    ) {
        push_limitation(
            findings,
            PublicationCheck::PathClassification,
            None,
            None,
            "hollow or compound paths, stroked-only closed contours or pattern tiles are present and cannot be hard-classified as native text, filled-outline stroke width or scalar markers"
                .to_owned(),
        );
    }
    if obs.external_svg_count > 0 {
        push_limitation(
            findings,
            PublicationCheck::ExternalSvg,
            None,
            None,
            format!(
                "{} embedded external SVG asset(s) are not expanded into native marks; internal text, strokes, markers and nested rasters are not audited",
                obs.external_svg_count
            ),
        );
    }
    if obs.unknown_raster_count > 0 {
        push_limitation(
            findings,
            PublicationCheck::RasterResolution,
            None,
            None,
            format!(
                "{} embedded raster image(s) did not yield determinable effective PPI",
                obs.unknown_raster_count
            ),
        );
    }
}
