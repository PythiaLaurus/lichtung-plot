//! Independent publication width presets and frozen final-size preflight review.
//!
//! Preflight reports measure frozen [`crate::output::PublicationPage`] marks
//! scaled proportionally to a target publication width. Reports assist human
//! review and never certify publisher, typographic or font-licence compliance.

pub(in crate::output) mod color;
mod inspect;
mod local;
pub(super) mod rules;
mod sample;
mod spec;
#[cfg(test)]
mod tests;

use crate::operation::OperationOptions;
use crate::{Output, Result};

pub use spec::{PublicationPreset, PublicationSpec};

/// Review severity of one preflight finding.
///
/// Findings support manual review and never certify compliance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PublicationSeverity {
    /// Measured value conflicts with a documented target preset heuristic.
    Warning,
    /// Descriptive review note requiring author judgement.
    Advisory,
    /// Factor preventing complete or hard classification from frozen marks.
    Limitation,
}

impl PublicationSeverity {
    /// Stable lowercase severity identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Advisory => "advisory",
            Self::Limitation => "limitation",
        }
    }
}

/// Subject area of a publication preflight finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PublicationCheck {
    /// Proportional final page height at the target width.
    Height,
    /// Ordinary native text size.
    TextSize,
    /// Panel tag size, weight or letter case.
    PanelTag,
    /// Mathematical text runs or assembled glyph constructions.
    MathText,
    /// Native pen stroke width.
    StrokeWidth,
    /// Reliably identified scatter/point marker size.
    MarkerSize,
    /// Contrast at measured native text sites.
    TextContrast,
    /// Contrast at measured mark sites, or the page-wide upper bound.
    MarkContrast,
    /// Evidence of visible or hidden ink at frozen paint occurrences.
    MarkVisibility,
    /// Static evidence of numeric color mappings in the frozen figure.
    ColorScale,
    /// Static perceptual separation of discrete, binned or diverging color mappings.
    ColorSeparation,
    /// Static mark-to-guide appearance consistency for bound color guides.
    GuideMatch,
    /// Embedded raster image effective resolution in PPI.
    RasterResolution,
    /// Native font embedding or external SVG font availability.
    FontEmbedding,
    /// Non-uniform or sheared transform limiting scalar classification.
    Transform,
    /// Active clipping intersecting painted marks.
    Clipping,
    /// Hollow or compound filled paths, stroked-only closed contours or pattern tiles.
    PathClassification,
    /// Native text whose semantic role could not be determined.
    UnknownRole,
    /// Embedded external SVG asset opaque to native mark inspection.
    ExternalSvg,
}

impl PublicationCheck {
    /// Stable lowercase check identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Height => "height",
            Self::TextSize => "text_size",
            Self::PanelTag => "panel_tag",
            Self::MathText => "math_text",
            Self::StrokeWidth => "stroke_width",
            Self::MarkerSize => "marker_size",
            Self::TextContrast => "text_contrast",
            Self::MarkContrast => "mark_contrast",
            Self::MarkVisibility => "mark_visibility",
            Self::ColorScale => "color_scale",
            Self::ColorSeparation => "color_separation",
            Self::GuideMatch => "guide_match",
            Self::RasterResolution => "raster_resolution",
            Self::FontEmbedding => "font_embedding",
            Self::Transform => "transform",
            Self::Clipping => "clipping",
            Self::PathClassification => "path_classification",
            Self::UnknownRole => "unknown_role",
            Self::ExternalSvg => "external_svg",
        }
    }
}

/// Representative paint occurrence and site of a local finding.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicationSite {
    /// Panel of the frozen accessibility owner, when available.
    pub panel: Option<crate::layout::PanelPath>,
    /// Role of that owner, when available.
    pub role: Option<super::AccessibilityRole>,
    /// Actual layer slot of the frozen accessibility owner, when available.
    pub layer: Option<crate::elements::LayerSlot>,
    /// Nearest composition placement ordinal, local to its parent figure.
    pub placement: Option<usize>,
    /// Index of the accessibility owner occurrence in this page, when known.
    pub owner: Option<usize>,
    /// Zero-based item index in the full frozen publication page.
    pub item: usize,
    /// Site in top-down CSS pixels. For static findings, the bounds center.
    pub position_css_px: (f64, f64),
}

/// The source mapping owner of a static color-scale finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationScaleScope {
    /// Panel of the selected mapping, relative to the native figure.
    pub panel: crate::layout::PanelPath,
    /// Actual layer slot in the panel, when present.
    pub layer: Option<crate::elements::LayerSlot>,
    /// Aesthetic channel using the mapping.
    pub channel: crate::scales::ScaleChannel,
    /// Nearest placement ordinal, local to its enclosing figure.
    pub placement: Option<usize>,
    /// Accessibility node of the enclosing figure or placement in this page.
    pub owner: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FrozenSurfaceStack {
    pub(crate) canvas: crate::Color,
    pub(crate) panel: crate::Color,
    pub(crate) legend_frame: Option<crate::Color>,
    pub(crate) legend_inside: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct FrozenColorSummary {
    pub(crate) surfaces: FrozenSurfaceStack,
    pub(crate) has_guide: bool,
    pub(crate) mark_alpha: Option<f64>,
    pub(crate) guide_alpha: Option<f64>,
    pub(crate) has_independent_alpha: bool,
    pub(crate) kind: FrozenColorKind,
}

#[derive(Debug, Clone)]
pub(crate) enum FrozenColorKind {
    Categorical {
        colors: Vec<crate::style::OpaqueColor>,
        has_auxiliary_cue: bool,
        auxiliary_cue_count: Option<usize>,
    },
    Binned {
        bins: Vec<crate::Color>,
    },
    Diverging {
        poles: [crate::Color; 3],
    },
    Continuous {
        samples: Vec<crate::Color>,
        non_injective: bool,
    },
    Component {
        samples: Vec<crate::Color>,
        adjacent_pairs: Vec<(crate::Color, crate::Color)>,
        capped: bool,
    },
}

#[derive(Debug)]
pub(crate) struct FrozenColorScale {
    pub(crate) panel: crate::layout::PanelPath,
    pub(crate) layer: Option<crate::elements::LayerSlot>,
    pub(crate) channel: crate::scales::ScaleChannel,
    pub(crate) evidence: Option<ScaleEvidence>,
    pub(crate) summary: Option<FrozenColorSummary>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ScaleEvidence {
    Periodic { open: bool },
    Binned { equal: usize, checked: usize },
    Missing,
    Custom,
    Unsupported,
}
/// Coverage of a local appearance check. Counts partition its candidates.
/// For color scales the candidates are mapping occurrences, not pixel sites.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PublicationCoverage {
    /// Occurrences with attributed pixel sites or measured static source evidence.
    pub measured: usize,
    /// Measured occurrences with at least one attempted but unattributed site.
    /// This is a subset of `measured`.
    pub partial: usize,
    /// Occurrences with insufficient evidence for the check.
    pub unknown: usize,
    /// Occurrences for which sampling was disabled.
    pub disabled: usize,
    /// Occurrences proved invisible by clipping or opaque overpaint.
    pub invisible: usize,
    /// Local sites attempted.
    pub attempted_sites: usize,
    /// Sites with comparable sampled witnesses.
    pub measured_sites: usize,
    /// Measured sites below the engineering threshold (contrast checks only).
    pub weak_sites: usize,
}

/// One structured finding produced by final-size preflight review.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicationFinding {
    severity: PublicationSeverity,
    check: PublicationCheck,
    measured: Option<f64>,
    unit: Option<&'static str>,
    message: String,
    site: Option<PublicationSite>,
    scale_scope: Option<Box<PublicationScaleScope>>,
    local_counts: Option<(usize, usize)>,
    reason: Option<&'static str>,
}

impl PublicationFinding {
    /// Review severity.
    #[must_use]
    pub const fn severity(&self) -> PublicationSeverity {
        self.severity
    }

    /// Subject area of this finding.
    #[must_use]
    pub const fn check(&self) -> PublicationCheck {
        self.check
    }

    /// Concrete measured quantity associated with this finding, when numeric.
    #[must_use]
    pub const fn measured(&self) -> Option<f64> {
        self.measured
    }

    /// Unit of [`Self::measured`] (`"mm"`, `"pt"`, `"ppi"`, `"ratio"` or `"oklab"`), when applicable.
    #[must_use]
    pub const fn unit(&self) -> Option<&'static str> {
        self.unit
    }

    /// Representative measured or geometric site for a local finding.
    #[must_use]
    pub const fn site(&self) -> Option<&PublicationSite> {
        self.site.as_ref()
    }

    /// Source owner of a static numeric mapping finding, when known.
    #[must_use]
    pub fn scale_scope(&self) -> Option<&PublicationScaleScope> {
        self.scale_scope.as_deref()
    }

    /// Stable identifier of the local condition, if applicable.
    #[must_use]
    pub const fn reason(&self) -> Option<&'static str> {
        self.reason
    }

    /// Affected occurrences or source comparisons in the finding's group.
    #[must_use]
    pub fn affected(&self) -> Option<usize> {
        self.local_counts.map(|(affected, _)| affected)
    }

    /// Occurrences or source comparisons considered for this finding's condition.
    #[must_use]
    pub fn checked(&self) -> Option<usize> {
        self.local_counts.map(|(_, checked)| checked)
    }

    /// Concrete human-readable review explanation.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Typed final-size preflight report over one frozen [`Output`].
///
/// Missing optional measurements (`None`) and zero measured mark counts
/// indicate missing evidence. A zero [non-opaque pixel count](Self::non_opaque_pixel_count)
/// means the sampled image is fully opaque.
/// An empty [`Self::findings`] slice does not certify publisher, typographic
/// or font-licence compliance.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicationReport {
    spec: PublicationSpec,
    sample: Option<sample::Summary>,
    local: [PublicationCoverage; 3],
    color_scales: PublicationCoverage,
    color_separation: PublicationCoverage,
    guide_match: PublicationCoverage,
    source_width_mm: f64,
    source_height_mm: f64,
    final_height_mm: f64,
    scale: f64,
    min_text_pt: Option<f64>,
    max_text_pt: Option<f64>,
    text_run_count: usize,
    ordinary_text_min_pt: Option<f64>,
    ordinary_text_max_pt: Option<f64>,
    panel_tag_min_pt: Option<f64>,
    panel_tag_max_pt: Option<f64>,
    panel_tag_count: usize,
    math_run_count: usize,
    min_stroke_pt: Option<f64>,
    max_stroke_pt: Option<f64>,
    stroke_count: usize,
    min_raster_dpi: Option<f64>,
    max_raster_dpi: Option<f64>,
    raster_image_count: usize,
    external_svg_count: usize,
    min_marker_pt: Option<f64>,
    max_marker_pt: Option<f64>,
    marker_count: usize,
    font_count: usize,
    embeddable_font_count: usize,
    subsettable_font_count: usize,
    findings: Vec<PublicationFinding>,
}

impl PublicationReport {
    /// Target specification used for this preflight report.
    #[must_use]
    pub const fn spec(&self) -> PublicationSpec {
        self.spec
    }

    /// Actual full-page sample width in pixels, or `None` if disabled.
    pub fn sample_width_px(&self) -> Option<u32> {
        self.sample.map(|s| s.width)
    }

    /// Actual full-page sample height in pixels, or `None` if disabled.
    pub fn sample_height_px(&self) -> Option<u32> {
        self.sample.map(|s| s.height)
    }

    /// Pixels with residual transparency out of the entire sampled grid.
    /// Returns `None` if sampling was disabled.
    pub fn non_opaque_pixel_count(&self) -> Option<usize> {
        self.sample.map(|s| s.non_opaque)
    }

    /// Largest sRGB luminance contrast ratio between any two sampled pixels.
    /// Returns `None` if sampling was disabled or any pixel needs a backdrop.
    /// This upper bound cannot establish local contrast or mark visibility.
    pub fn max_pixel_contrast(&self) -> Option<f64> {
        self.sample.and_then(|s| s.max_contrast)
    }

    /// Evidence coverage for local appearance and static color checks.
    /// The mark contrast coverage describes local measurements only.
    #[must_use]
    pub fn local_coverage(&self, check: PublicationCheck) -> Option<PublicationCoverage> {
        let index = match check {
            PublicationCheck::TextContrast => 0,
            PublicationCheck::MarkContrast => 1,
            PublicationCheck::MarkVisibility => 2,
            PublicationCheck::ColorScale => return Some(self.color_scales),
            PublicationCheck::ColorSeparation => return Some(self.color_separation),
            PublicationCheck::GuideMatch => return Some(self.guide_match),
            _ => return None,
        };
        Some(self.local[index])
    }

    /// Source page width in millimeters before scaling to the target [`PublicationSpec::width_mm`].
    #[must_use]
    pub const fn source_width_mm(&self) -> f64 {
        self.source_width_mm
    }

    /// Source page height in millimeters before scaling to the target [`PublicationSpec::width_mm`].
    #[must_use]
    pub const fn source_height_mm(&self) -> f64 {
        self.source_height_mm
    }

    /// Actual proportional final height in millimeters at the target [`PublicationSpec::width_mm`].
    #[must_use]
    pub const fn final_height_mm(&self) -> f64 {
        self.final_height_mm
    }

    /// Proportional linear scale factor (`spec.width_mm() / source_width_mm`).
    #[must_use]
    pub const fn scale(&self) -> f64 {
        self.scale
    }

    /// Minimum final em size in points across measured visible native text runs,
    /// or `None` when no visible native text runs were measured.
    #[must_use]
    pub const fn min_text_pt(&self) -> Option<f64> {
        self.min_text_pt
    }

    /// Maximum final em size in points across measured visible native text runs,
    /// or `None` when no visible native text runs were measured.
    #[must_use]
    pub const fn max_text_pt(&self) -> Option<f64> {
        self.max_text_pt
    }

    /// Number of visible native glyph runs measured (excluding assembled math
    /// construction parts). Zero indicates no native text evidence.
    #[must_use]
    pub const fn text_run_count(&self) -> usize {
        self.text_run_count
    }

    /// Minimum final em size in points of classified ordinary native text
    /// (non-math, non-panel-tag, known semantic role, uniform transform).
    #[must_use]
    pub const fn ordinary_text_min_pt(&self) -> Option<f64> {
        self.ordinary_text_min_pt
    }

    /// Maximum final em size in points of classified ordinary native text.
    #[must_use]
    pub const fn ordinary_text_max_pt(&self) -> Option<f64> {
        self.ordinary_text_max_pt
    }

    /// Minimum final em size in points across measured visible panel tags,
    /// or `None` when no panel tags were observed.
    #[must_use]
    pub const fn panel_tag_min_pt(&self) -> Option<f64> {
        self.panel_tag_min_pt
    }

    /// Maximum final em size in points across measured visible panel tags,
    /// or `None` when no panel tags were observed.
    #[must_use]
    pub const fn panel_tag_max_pt(&self) -> Option<f64> {
        self.panel_tag_max_pt
    }

    /// Number of distinct visible panel tags observed.
    #[must_use]
    pub const fn panel_tag_count(&self) -> usize {
        self.panel_tag_count
    }

    /// Number of visible mathematical glyph runs or assembled glyph constructions.
    #[must_use]
    pub const fn math_run_count(&self) -> usize {
        self.math_run_count
    }

    /// Minimum final stroke width in points across measured visible strokes,
    /// or `None` when no visible strokes were measured.
    #[must_use]
    pub const fn min_stroke_pt(&self) -> Option<f64> {
        self.min_stroke_pt
    }

    /// Maximum final stroke width in points across measured visible strokes,
    /// or `None` when no visible strokes were measured.
    #[must_use]
    pub const fn max_stroke_pt(&self) -> Option<f64> {
        self.max_stroke_pt
    }

    /// Number of visible stroke operations measured.
    #[must_use]
    pub const fn stroke_count(&self) -> usize {
        self.stroke_count
    }

    /// Lowest effective PPI among fixed raster placements at the target size.
    /// Each placement contributes the lower of its horizontal and vertical
    /// pixels per inch, independent of whole-page sampling and export DPI.
    /// Returns `None` when no placement could be measured.
    #[must_use]
    pub const fn min_raster_dpi(&self) -> Option<f64> {
        self.min_raster_dpi
    }

    /// Highest of the per-placement effective PPI values defined by [`Self::min_raster_dpi`].
    /// Returns `None` when no placement could be measured.
    #[must_use]
    pub const fn max_raster_dpi(&self) -> Option<f64> {
        self.max_raster_dpi
    }

    /// Number of visible embedded fixed raster placements with known effective PPI.
    #[must_use]
    pub const fn raster_image_count(&self) -> usize {
        self.raster_image_count
    }

    /// Number of visible embedded external SVG placements.
    #[must_use]
    pub const fn external_svg_count(&self) -> usize {
        self.external_svg_count
    }

    /// Minimum final size in points across reliably identified native markers,
    /// or `None` when no reliable marker measurements were available.
    #[must_use]
    pub const fn min_marker_pt(&self) -> Option<f64> {
        self.min_marker_pt
    }

    /// Maximum final size in points across reliably identified native markers,
    /// or `None` when no reliable marker measurements were available.
    #[must_use]
    pub const fn max_marker_pt(&self) -> Option<f64> {
        self.max_marker_pt
    }

    /// Number of reliably measured visible native markers.
    #[must_use]
    pub const fn marker_count(&self) -> usize {
        self.marker_count
    }

    /// Number of distinct native font faces used by visible text.
    #[must_use]
    pub const fn font_count(&self) -> usize {
        self.font_count
    }

    /// Number of visible native faces declaring editable or installable outline embedding.
    ///
    /// Embedding flags do not replace publisher or author licence verification.
    #[must_use]
    pub const fn embeddable_font_count(&self) -> usize {
        self.embeddable_font_count
    }

    /// Number of visible native faces permitting font subsetting.
    #[must_use]
    pub const fn subsettable_font_count(&self) -> usize {
        self.subsettable_font_count
    }

    /// Structured warnings, advisories and inspection limitations for review.
    #[must_use]
    pub fn findings(&self) -> &[PublicationFinding] {
        &self.findings
    }

    /// Whether any finding has [`PublicationSeverity::Warning`].
    #[must_use]
    pub fn has_warnings(&self) -> bool {
        self.findings
            .iter()
            .any(|f| f.severity == PublicationSeverity::Warning)
    }

    /// Whether any finding has [`PublicationSeverity::Limitation`].
    #[must_use]
    pub fn has_limitations(&self) -> bool {
        self.findings
            .iter()
            .any(|f| f.severity == PublicationSeverity::Limitation)
    }
}

impl Output {
    /// Inspect this frozen output at the target publication width without
    /// repeating layout, shaping or callbacks. By default, this includes one
    /// whole-page raster conversion subject to the usual pixel device limits.
    /// Use [`PublicationSpec::without_sampling`] to skip that conversion.
    ///
    /// The returned [`PublicationReport`] provides descriptive final-size
    /// measurements and structured findings for human review. It does not
    /// certify publisher or font-licence compliance.
    pub fn publication_report(&self, spec: PublicationSpec) -> Result<PublicationReport> {
        self.publication_report_with_operation(spec, &OperationOptions::default())
    }

    /// Inspect this frozen output at the target publication width under the
    /// supplied operation options.
    pub fn publication_report_with_operation(
        &self,
        spec: PublicationSpec,
        options: &OperationOptions,
    ) -> Result<PublicationReport> {
        crate::operation::run(options, || self.publication_report_inner(spec))
    }

    pub(crate) fn publication_report_inner(
        &self,
        spec: PublicationSpec,
    ) -> Result<PublicationReport> {
        crate::operation::phase(crate::errors::OperationPhase::Check)?;
        let mut obs = inspect::inspect(self, spec)?;
        let mut findings = rules::evaluate(spec, &obs);
        findings.append(&mut obs.color_review.findings);
        let (sample, local) = sample::inspect(self, spec, &obs.local, &mut findings)?;
        if let Some(summary) = sample {
            rules::evaluate_sample(summary, &mut findings);
        }
        crate::operation::checkpoint()?;
        Ok(PublicationReport {
            spec,
            sample,
            local,
            color_scales: obs.color_review.color_scale,
            color_separation: obs.color_review.color_separation,
            guide_match: obs.color_review.guide_match,
            source_width_mm: obs.source_width_mm,
            source_height_mm: obs.source_height_mm,
            final_height_mm: obs.final_height_mm,
            scale: obs.scale,
            min_text_pt: obs.min_text_pt,
            max_text_pt: obs.max_text_pt,
            text_run_count: obs.text_run_count,
            ordinary_text_min_pt: obs.ordinary_text_min_pt,
            ordinary_text_max_pt: obs.ordinary_text_max_pt,
            panel_tag_min_pt: obs.panel_tag_min_pt,
            panel_tag_max_pt: obs.panel_tag_max_pt,
            panel_tag_count: obs.panel_tags.len(),
            math_run_count: obs.math_run_count,
            min_stroke_pt: obs.min_stroke_pt,
            max_stroke_pt: obs.max_stroke_pt,
            stroke_count: obs.stroke_count,
            min_raster_dpi: obs.min_raster_dpi,
            max_raster_dpi: obs.max_raster_dpi,
            raster_image_count: obs.raster_image_count,
            external_svg_count: obs.external_svg_count,
            min_marker_pt: obs.min_marker_pt,
            max_marker_pt: obs.max_marker_pt,
            marker_count: obs.marker_count,
            font_count: obs.font_count,
            embeddable_font_count: obs.embeddable_font_count,
            subsettable_font_count: obs.subsettable_font_count,
            findings,
        })
    }
}
