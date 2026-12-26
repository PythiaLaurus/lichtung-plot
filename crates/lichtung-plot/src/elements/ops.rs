#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::field_reassign_with_default,
    clippy::type_complexity,
    reason = "object-model dispatch, family role enumeration, and atomic batch ops"
)]
//! Scientific object-model traversal, metadata (`ElementInfo`), local property
//! readback (`ElementProperties`), owning snapshots (`read_element`), and atomic
//! batch operations (`edit_elements`, `replace_element`, `move_elements`,
//! `remove_elements`) (`02`).

pub(crate) mod local;
pub(crate) mod membership;
pub(crate) mod path_text;
pub(crate) mod polyline;
pub(crate) mod record;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::alpha::{AlphaEncoding, AlphaTarget};
use crate::builder::alpha::AlphaRoleOwnership;
use crate::builder::description::{
    primary_single_point_role, LineWidthDeclaration, PointSizeDeclaration,
};
use crate::builder::{AddedLayerEntry, PlotDescription};
use crate::data::group_key::StatisticalGroups;
use crate::data::{
    DataValue, DomainSlot, GroupDimension, GroupDimensionRef, GroupKey, InstanceId, RawKey,
};
use crate::elements::model::{
    ElementEdit, ElementEditField, ElementEditValue, ElementInfo, ElementProperties, ElementRole,
    ElementSelection, ElementSide, GeometryKind, LayerAnchor, LayerOrder, LocalEditRecord,
    MemberKind, OverrideKey,
};
use crate::elements::scene::{AuthoredLayer, ClosedElementEnv, Element, ElementKind};
use crate::elements::{
    AncestorChain, BarPointLayer, ElementQuery, ElementRef, ElementScope, ElementSnapshot, Layer,
    LayerDeclaration, LayerSlot, PointLayer,
};
use crate::errors::{
    Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext, OperationPhase,
};
use crate::input::PlotInput;
use crate::layout::PanelPath;
use crate::plots::HistogramComposite;
use crate::scales::ColorChannel;
use crate::spec::{PlotKind, QqLine, RawOverlay, RegressionBand};
use crate::style::Paint;
use crate::style::StyleOverride;
use crate::{CategoryValues, Error, Result};

// ── Active scientific primary child roles ────────────────────────────────────

fn has_not_estimable_status(desc: &PlotDescription) -> bool {
    desc.payload
        .estimate_status
        .as_ref()
        .is_some_and(|statuses| {
            statuses
                .statuses()
                .contains(&crate::spec::EstimateStatus::NotEstimable)
        })
}

fn heatmap_has_missing_cells(desc: &PlotDescription) -> bool {
    let PlotInput::Heatmap { fill, .. } = desc.payload.input.as_ref() else {
        return false;
    };
    (0..fill.len()).any(|i| fill.get(i).flatten().is_none())
}

fn interaction_has_multi_cell_trace(desc: &PlotDescription) -> bool {
    let PlotInput::Interaction {
        condition, group, ..
    } = desc.payload.input.as_ref()
    else {
        return false;
    };
    let hue = desc.payload.hue.as_ref();
    let len = condition.len().min(group.len());
    let mut counts: HashMap<(Option<RawKey>, Option<RawKey>), usize> = HashMap::new();
    for i in 0..len {
        let key = (group.key_at(i), hue.and_then(|h| h.key_at(i)));
        let entry = counts.entry(key).or_insert(0);
        *entry += 1;
        if *entry > 1 {
            return true;
        }
    }
    false
}

pub(crate) fn active_primary_children(
    desc: &PlotDescription,
) -> Vec<(ElementRole, Option<ElementSide>, usize)> {
    active_primary_children_in(desc, &[])
}

pub(crate) fn active_primary_children_in(
    desc: &PlotDescription,
    rel_panel_steps: &[crate::layout::PanelStep],
) -> Vec<(ElementRole, Option<ElementSide>, usize)> {
    use crate::layout::MarginalRegion;
    use crate::layout::PanelStep;
    use ElementRole as R;
    use ElementSide as S;
    let p = &desc.payload;
    if !p.primary_present {
        return Vec::new();
    }
    let mut out = Vec::new();
    match desc.kind {
        PlotKind::Scatter | PlotKind::Strip => {
            if !desc.is_label_collection() {
                out.push((R::Point, None, 0));
            }
            if p.point_labels.is_some() {
                out.push((R::DataLabel, None, 0));
            }
        }
        PlotKind::Beeswarm => {
            out.push((R::Point, None, 0));
            if p.zero_line {
                out.push((R::ReferenceLine, None, 0));
            }
        }
        PlotKind::Histogram => {
            out.push((R::Bin, None, 0));
            if let PlotInput::Histogram { input } = p.input.as_ref() {
                if let Some(geom) = input.get_geometry() {
                    if geom.get_kde().is_some() {
                        out.push((R::DensityCurve, None, 0));
                    }
                    if geom.get_rug().is_some() {
                        out.push((R::Rug, None, 0));
                    }
                } else {
                    let composite = matches!(
                        p.histogram_composite.as_ref(),
                        HistogramComposite::KdeAndRug(_)
                    );
                    if composite || p.histogram_kde_overlay.is_some() {
                        out.push((R::DensityCurve, None, 0));
                    }
                    if composite {
                        out.push((R::Rug, None, 0));
                    }
                }
            }
        }
        PlotKind::Density => {
            out.push((R::DensityCurve, None, 0));
            out.push((R::DensityFill, None, 0));
        }
        PlotKind::Ecdf => out.push((R::Line, None, 0)),
        PlotKind::Rugplot => out.push((R::Rug, None, 0)),
        PlotKind::Eventplot => out.push((R::Event, None, 0)),
        PlotKind::Timeline => out.push((R::TimelineSpan, None, 0)),
        PlotKind::DataEllipse | PlotKind::CovarianceEllipse => out.push((R::Ellipse, None, 0)),
        PlotKind::Ohlc => {
            out.push((R::Wick, None, 0));
            match desc.ohlc_style_spec() {
                crate::plots::OhlcStyle::Candle => out.push((R::CandleBody, None, 0)),
                crate::plots::OhlcStyle::Ticks => {
                    out.push((R::OpenTick, None, 0));
                    out.push((R::CloseTick, None, 0));
                }
            }
        }
        PlotKind::Dotplot => out.push((R::Point, None, 0)),
        PlotKind::Horizon => {
            out.push((R::ReferenceLine, None, 0));
            out.push((R::Area, None, 0));
        }
        PlotKind::Stackplot | PlotKind::Area | PlotKind::FillBetween => {
            out.push((R::Area, None, 0));
        }
        PlotKind::Ribbon => out.push((R::Band, None, 0)),
        PlotKind::Qq => {
            out.push((R::Point, None, 0));
            if p.qq_line != QqLine::Hidden {
                out.push((R::ReferenceLine, None, 0));
            }
        }
        PlotKind::PointInterval => {
            out.push((R::Point, None, 0));
            out.push((R::ErrorBar, None, 0));
            if desc.interval_bands().is_none() {
                out.push((R::ErrorCap, None, 0));
            }
            if p.zero_line {
                out.push((R::ReferenceLine, None, 0));
            }
            if has_not_estimable_status(desc) {
                out.push((R::StatusLabel, None, 0));
            }
        }
        PlotKind::Errorbar => {
            let spec = desc.errorbar_spec();
            if spec.center.draws_line() {
                out.push((R::Line, None, 0));
            }
            if spec.center.draws_points() {
                out.push((R::Point, None, 0));
            }
            if let Some(arms) = desc.errorbar_arms() {
                for (ord, range) in [(0_usize, arms.get_x()), (1_usize, arms.get_y())] {
                    let Some(range) = range else { continue };
                    out.push((R::ErrorBar, None, ord));
                    if spec.caps != crate::plots::ErrorbarCaps::None {
                        out.push((R::ErrorCap, Some(S::Lower), ord));
                        out.push((R::ErrorCap, Some(S::Upper), ord));
                    }
                    if range.get_lower_only().is_some() {
                        out.push((R::LimitMarker, Some(S::Lower), ord));
                    }
                    if range.get_upper_only().is_some() {
                        out.push((R::LimitMarker, Some(S::Upper), ord));
                    }
                }
            }
        }
        PlotKind::Line => {
            out.push((R::Line, None, 0));
            if p.markers_visible {
                out.push((R::Point, None, 0));
            }
            if p.line_band.is_some() {
                out.push((R::Band, None, 0));
            }
        }
        PlotKind::PartialDependence => {
            if let PlotInput::PartialDependence(input) = p.input.as_ref() {
                if input.display() != crate::plots::DependenceDisplay::Average {
                    out.push((R::Line, None, 0));
                }
                if input.display() != crate::plots::DependenceDisplay::Individual {
                    out.push((R::Line, None, 1));
                }
                if input.rug.is_some() {
                    out.push((R::Rug, None, 0));
                }
            }
        }
        PlotKind::SummaryLine => {
            out.push((R::Line, None, 0));
            if p.markers_visible {
                out.push((R::Point, None, 0));
            }
            if !matches!(
                p.summary_line_spec.interval,
                crate::stats::DisplayInterval::None
            ) {
                out.push((R::Band, None, 0));
            }
        }
        PlotKind::Stairs => {
            out.push((R::Line, None, 0));
            if p.stairs_fill {
                out.push((R::Area, None, 0));
            }
        }
        PlotKind::Step => {
            out.push((R::Line, None, 0));
            if p.markers_visible {
                out.push((R::Point, None, 0));
            }
        }
        PlotKind::LinePath => {
            out.push((R::Line, None, 0));
            if p.markers_visible {
                out.push((R::Point, None, 0));
            }
            if p.normal_band.is_some() {
                out.push((R::Band, None, 0));
            }
        }
        PlotKind::Trajectory => {
            out.push((R::Line, None, 0));
            out.push((R::Point, None, 0));
        }
        PlotKind::Interaction => {
            if desc.interaction_connectors != Some(false) && interaction_has_multi_cell_trace(desc)
            {
                out.push((R::Line, None, 0));
            }
            if p.markers_visible {
                out.push((R::Point, None, 0));
            }
            out.push((R::ErrorBar, None, 0));
        }
        PlotKind::Coefficient => {
            out.push((R::Point, None, 0));
            let has_bounds = matches!(
                p.input.as_ref(),
                PlotInput::Coefficient { input, .. } if input.bounds().is_some()
            );
            if has_bounds {
                out.push((R::ErrorBar, None, 0));
            }
            // Coefficient always renders its reference line (explicit value or default 0.0).
            out.push((R::ReferenceLine, None, 0));
            if p.estimate_labels {
                out.push((R::DataLabel, None, 0));
            }
            if has_not_estimable_status(desc) {
                out.push((R::StatusLabel, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::Forest => {
            out.push((R::Point, None, 0));
            out.push((R::ErrorBar, None, 0));
            // Forest always renders its model reference line.
            out.push((R::ReferenceLine, None, 0));
            if has_not_estimable_status(desc) {
                out.push((R::StatusLabel, None, 0));
            }
        }
        PlotKind::Dumbbell => {
            out.push((R::Connector, None, 0));
            out.push((R::Endpoint, Some(S::Left), 0));
            out.push((R::Endpoint, Some(S::Right), 0));
        }
        PlotKind::Stem => {
            out.push((R::Stem, None, 0));
            if p.stem_head != crate::plots::StemHead::None {
                out.push((R::StemHead, None, 0));
            }
            if p.zero_line {
                out.push((R::ReferenceLine, None, 0));
            }
        }
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
            out.push((R::Cell, None, 0));
            if desc.heatmap_annotations_spec() {
                out.push((R::DataLabel, None, 0));
            }
            if heatmap_has_missing_cells(desc) {
                out.push((R::MissingMark, None, 0));
            }
            if !p.heatmap_null_row_annotations.is_empty() {
                out.push((R::MissingRow, None, 0));
            }
        }
        PlotKind::CalendarHeatmap => {
            out.push((R::Cell, None, 0));
            if p.calendar_show_values {
                out.push((R::DataLabel, None, 0));
            }
            if p.calendar_month_borders {
                out.push((R::Path, None, 0));
            }
        }
        PlotKind::Bar => {
            out.push((R::Bar, None, 0));
            let has_intervals = match p.input.as_ref() {
                PlotInput::Bar { input, .. } => {
                    input.bounds().is_some()
                        || input.error_bar().is_some_and(|eb| {
                            !matches!(eb.kind(), crate::spec::ErrorBarKind::Hidden)
                        })
                }
                _ => false,
            };
            if has_intervals {
                out.push((R::ErrorBar, None, 0));
                out.push((R::ErrorCap, None, 0));
            }
            if p.bar_labels.is_some() {
                out.push((R::DataLabel, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::HorizontalBar => {
            out.push((R::Bar, None, 0));
            let has_intervals = match p.input.as_ref() {
                PlotInput::HorizontalBar { input, .. } => {
                    input.bounds().is_some()
                        || input.error_bar().is_some_and(|eb| {
                            !matches!(eb.kind(), crate::spec::ErrorBarKind::Hidden)
                        })
                }
                _ => false,
            };
            if has_intervals {
                out.push((R::ErrorBar, None, 0));
                out.push((R::ErrorCap, None, 0));
            }
            if p.zero_line {
                out.push((R::ReferenceLine, None, 0));
            }
            if p.bar_labels.is_some() {
                out.push((R::DataLabel, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::StackedBar => {
            out.push((R::Bar, None, 0));
            if p.bar_labels.is_some() {
                out.push((R::DataLabel, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::StackedHorizontalBar => {
            out.push((R::Bar, None, 0));
            if p.zero_line {
                out.push((R::ReferenceLine, None, 0));
            }
            if p.bar_labels.is_some() {
                out.push((R::DataLabel, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::Boxplot => {
            out.push((R::BoxBody, None, 0));
            out.push((R::Whisker, Some(S::Lower), 0));
            out.push((R::Whisker, Some(S::Upper), 0));
            out.push((R::WhiskerCap, Some(S::Lower), 0));
            out.push((R::WhiskerCap, Some(S::Upper), 0));
            out.push((R::Median, None, 0));
            if p.boxplot.show_means {
                out.push((R::Mean, None, 0));
            }
            if desc.raw_overlay == RawOverlay::Hidden {
                if p.boxplot.show_fliers()
                    && desc
                        .boxplot_summary_input()
                        .is_none_or(|s| s.get_outliers().is_some())
                {
                    out.push((R::Outlier, None, 0));
                }
            } else {
                out.push((R::RawPoint, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::Boxenplot => {
            out.push((R::BoxBody, None, 0));
            out.push((R::Median, None, 0));
            if p.boxenplot.show_fliers
                && desc
                    .boxenplot_summary_input()
                    .is_none_or(|s| s.get_outliers().is_some())
            {
                out.push((R::Outlier, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::Ridgeline => {
            out.push((R::DensityFill, None, 0));
        }
        PlotKind::Violin => {
            use crate::plots::ViolinInner;
            out.push((R::ViolinBody, None, 0));
            let spec = desc.violin_spec();
            let inner = match spec.inner {
                ViolinInner::Auto
                    if desc
                        .supplied_profiles_input()
                        .is_some_and(|p| p.get_summaries().is_none()) =>
                {
                    ViolinInner::None
                }
                ViolinInner::Auto => ViolinInner::Box,
                other => other,
            };
            if inner == ViolinInner::Box {
                out.push((R::Whisker, None, 0));
                out.push((R::WhiskerCap, Some(S::Lower), 0));
                out.push((R::WhiskerCap, Some(S::Upper), 0));
                out.push((R::BoxBody, None, 0));
            }
            if matches!(inner, ViolinInner::Box | ViolinInner::Quartiles) || spec.show_medians {
                out.push((R::Median, None, 0));
            }
            if inner == ViolinInner::Quartiles || !spec.quantiles.is_empty() {
                out.push((R::Quantile, None, 0));
            }
            if spec.show_means {
                out.push((R::Mean, None, 0));
            }
            if spec.show_extrema {
                out.push((R::Extrema, None, 0));
                out.push((R::Extrema, Some(S::Lower), 0));
                out.push((R::Extrema, Some(S::Upper), 0));
            }
            if inner == ViolinInner::Points {
                out.push((R::InnerPoint, None, 0));
            }
            if inner == ViolinInner::Stick {
                out.push((R::InnerStick, None, 0));
            }
            if desc.raw_overlay != RawOverlay::Hidden {
                out.push((R::RawPoint, None, 0));
            }
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::Raincloud => {
            out.push((R::ViolinBody, None, 0));
            out.push((R::BoxBody, None, 0));
            out.push((R::Median, None, 0));
            out.push((R::StripPoint, None, 0));
            if !p.significance.is_empty() {
                out.push((R::Significance, None, 0));
            }
        }
        PlotKind::Regression => {
            out.push((R::Point, None, 0));
            out.push((R::FitLine, None, 0));
            if desc.regression_band != RegressionBand::Hidden {
                out.push((R::Band, None, 0));
            }
        }
        PlotKind::Marginal => match rel_panel_steps.last() {
            Some(PanelStep::Marginal(MarginalRegion::Joint)) => {
                out.push((R::Point, None, 0));
            }
            Some(PanelStep::Marginal(MarginalRegion::Top | MarginalRegion::Right)) => {
                out.push((R::DensityFill, None, 0));
            }
            _ => {
                out.push((R::Point, None, 0));
                out.push((R::DensityFill, None, 0));
            }
        },
        PlotKind::Matrix => match rel_panel_steps.last() {
            Some(PanelStep::Matrix(xv, yv))
                if xv == yv
                    && desc
                        .matrix_variables()
                        .expect("Matrix")
                        .cell(xv, yv)
                        .is_ok_and(|(i, _)| desc.matrix_density(i)) =>
            {
                out.push((R::DensityFill, None, 0));
            }
            Some(PanelStep::Matrix(_, _)) => {
                out.push((R::Point, None, 0));
            }
            _ => {
                if desc.matrix_has_points() {
                    out.push((R::Point, None, 0));
                }
                if desc.matrix_has_density() {
                    out.push((R::DensityFill, None, 0));
                }
            }
        },
        PlotKind::Waffle => out.push((R::Cell, None, 0)),
        PlotKind::Waterfall => {
            out.push((R::Bar, None, 0));
            if desc.row_count() > 1 {
                out.push((R::Connector, None, 0));
            }
            // Waterfall always draws base and terminal reference lines and labels.
            out.push((R::ReferenceLine, None, 0));
            out.push((R::DataLabel, None, 0));
        }
        PlotKind::Euler => {
            out.push((R::Polygon, None, 0));
            out.push((R::Path, None, 0));
            if matches!(desc.payload.input.as_ref(),crate::input::PlotInput::Euler{spec,..} if spec.region_labels)
            {
                out.push((R::DataLabel, None, 0));
            }
        }
        PlotKind::Upset => {
            out.push((R::Bar, Some(ElementSide::Upper), 0));
            out.push((R::Bar, Some(ElementSide::Left), 0));
            out.push((R::Point, None, 0));
            out.push((R::Connector, None, 0));
        }
        PlotKind::StageFunnel => {
            out.push((R::FunnelStage, None, 0));
            if desc.stage_funnel_connectors() && desc.row_count() > 1 {
                out.push((R::Connector, None, 0));
            }
            if desc.stage_funnel_show_values() || !desc.stage_funnel_percent_labels().is_empty() {
                out.push((R::DataLabel, None, 0));
            }
        }
        PlotKind::Indicator => {
            if let Some(input) = desc.indicator_input() {
                if input.has_number() {
                    out.push((R::IndicatorNumber, None, 0));
                }
                if input.has_delta() {
                    out.push((R::IndicatorDelta, None, 0));
                }
            }
        }
        PlotKind::Drawing | PlotKind::Table => {}
    }
    out
}

pub(crate) fn sort_fields(fields: &mut Vec<ElementEditField>) {
    fields.sort_by_key(|f| f.rank());
    fields.dedup();
}

pub(crate) fn editable_fields_for_role(role: ElementRole) -> Vec<ElementEditField> {
    use ElementEditField as F;
    use ElementRole as R;
    let mut fields = match role {
        R::Point
        | R::RawPoint
        | R::InnerPoint
        | R::StripPoint
        | R::Outlier
        | R::Endpoint
        | R::Mean
        | R::StemHead => vec![
            F::PointColor,
            F::PointSize,
            F::PointShape,
            F::PointAlpha,
            F::PointOutline,
            F::EdgeColor,
            F::EdgeWidth,
            F::EdgeAlpha,
            F::Rotation,
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::PlacementAnchor,
            F::PlacementOffset,
            F::Clip,
        ],
        R::Path => vec![
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::LineAlpha,
            F::Fill,
            F::FillColor,
            F::FillPattern,
            F::FillAlpha,
            F::HatchSpacing,
            F::Visible,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::FillRule,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Arrow,
            F::Transform,
            F::Clip,
        ],
        R::Bracket => {
            let mut fields = editable_fields_for_role(R::Segment);
            fields.retain(|f| *f != F::Arrow);
            fields.extend([F::BracketDepthPx, F::BracketOffsetPx]);
            fields.extend(
                editable_fields_for_role(R::Text)
                    .into_iter()
                    .filter(|f| record::bracket_text_field(*f)),
            );
            fields
        }
        R::Segment => vec![
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::LineAlpha,
            F::Visible,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Arrow,
            F::Transform,
            F::Clip,
        ],
        R::Line
        | R::FitLine
        | R::DensityCurve
        | R::InnerStick
        | R::Quantile
        | R::Extrema
        | R::Whisker
        | R::WhiskerCap
        | R::Median
        | R::MiddleLine
        | R::ErrorBar
        | R::ErrorCap
        | R::LimitMarker
        | R::Connector
        | R::Stem
        | R::Rug
        | R::Event
        | R::Wick => vec![
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::LineAlpha,
            F::Visible,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::Clip,
        ],
        R::ReferenceLine | R::ScaleBar => vec![
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::Visible,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::Clip,
        ],
        R::TimelineSpan => vec![
            F::Fill,
            F::FillColor,
            F::FillPattern,
            F::FillAlpha,
            F::Outline,
            F::EdgeColor,
            F::EdgeWidth,
            F::EdgeAlpha,
            F::HatchSpacing,
            F::FillRule,
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::LineAlpha,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::Clip,
        ],
        R::Ellipse => {
            let mut fields = editable_fields_for_role(R::Polygon);
            fields.extend(editable_fields_for_role(R::Line));
            fields.extend([
                F::PointColor,
                F::PointSize,
                F::PointShape,
                F::PointAlpha,
                F::PointOutline,
            ]);
            fields
        }
        R::CandleBody => vec![
            F::Fill,
            F::FillColor,
            F::FillPattern,
            F::FillAlpha,
            F::Outline,
            F::EdgeColor,
            F::EdgeWidth,
            F::EdgeAlpha,
            F::HatchSpacing,
            F::FillRule,
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::LineAlpha,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::BarWidth,
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::Clip,
        ],
        R::OpenTick | R::CloseTick => vec![
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::LineAlpha,
            F::BarWidth,
            F::Visible,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::Clip,
        ],
        R::Bar => vec![
            F::Fill,
            F::FillColor,
            F::FillPattern,
            F::FillAlpha,
            F::Outline,
            F::EdgeColor,
            F::EdgeWidth,
            F::EdgeAlpha,
            F::HatchSpacing,
            F::Visible,
            F::FillRule,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::BarWidth,
            F::Transform,
            F::Clip,
        ],
        R::BoxBody | R::ViolinBody => vec![
            F::Fill,
            F::FillColor,
            F::FillPattern,
            F::FillAlpha,
            F::Outline,
            F::EdgeColor,
            F::EdgeWidth,
            F::EdgeAlpha,
            F::HatchSpacing,
            F::Visible,
            F::FillRule,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::BodyWidth,
            F::Transform,
            F::Clip,
        ],
        R::Bin
        | R::Cell
        | R::Rectangle
        | R::Polygon
        | R::Area
        | R::Band
        | R::DensityFill
        | R::ReferenceBand
        | R::FunnelStage => {
            vec![
                F::Fill,
                F::FillColor,
                F::FillPattern,
                F::FillAlpha,
                F::Outline,
                F::EdgeColor,
                F::EdgeWidth,
                F::EdgeAlpha,
                F::HatchSpacing,
                F::Visible,
                F::FillRule,
                F::PathEffects,
                F::Opacity,
                F::Blend,
                F::Transform,
                F::Clip,
            ]
        }
        R::MissingMark => vec![
            F::Stroke,
            F::LineColor,
            F::LineWidth,
            F::LinePattern,
            F::LineCap,
            F::LineJoin,
            F::MiterLimit,
            F::Fill,
            F::FillColor,
            F::FillAlpha,
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::Clip,
        ],
        R::MissingRow => vec![
            F::Fill,
            F::FillColor,
            F::FillPattern,
            F::FillAlpha,
            F::Outline,
            F::EdgeColor,
            F::EdgeWidth,
            F::EdgeAlpha,
            F::HatchSpacing,
            F::TextColor,
            F::TextAlpha,
            F::FontSize,
            F::TextStyle,
            F::Family,
            F::Weight,
            F::LineHeight,
            F::TextLayout,
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::Clip,
        ],
        R::Text | R::PanelTag | R::PathText => vec![
            F::TextColor,
            F::TextAlpha,
            F::FontSize,
            F::Rotation,
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::TextStyle,
            F::Family,
            F::Weight,
            F::LineHeight,
            F::TextLayout,
            F::Text,
            F::TextAnchor,
            F::TextOffset,
            F::Transform,
            F::PlacementAnchor,
            F::PlacementOffset,
            F::Clip,
        ],
        R::DataLabel | R::StatusLabel | R::IndicatorNumber | R::IndicatorDelta => vec![
            F::TextColor,
            F::TextAlpha,
            F::FontSize,
            F::Rotation,
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::TextStyle,
            F::Family,
            F::Weight,
            F::LineHeight,
            F::TextLayout,
            F::TextAnchor,
            F::TextOffset,
            F::Transform,
            F::Clip,
        ],
        R::Significance => vec![
            F::Visible,
            F::SignificanceMarkStyle,
            F::TextLayout,
            F::Rotation,
            F::TextAnchor,
            F::TextOffset,
        ],
        R::Image | R::Frozen => vec![
            F::Visible,
            F::Opacity,
            F::Blend,
            F::Transform,
            F::PlacementAnchor,
            F::PlacementOffset,
            F::Clip,
        ],
        R::Group | R::Layer => vec![
            F::Visible,
            F::PathEffects,
            F::Opacity,
            F::Blend,
            F::Isolation,
            F::Transform,
            F::PlacementAnchor,
            F::PlacementOffset,
            F::Clip,
        ],
        R::Custom => vec![F::Visible, F::Opacity, F::Blend, F::Transform, F::Clip],
    };
    if role == R::PathText {
        fields.retain(|field| {
            !matches!(
                field,
                F::Rotation | F::TextAnchor | F::TextOffset | F::PlacementAnchor | F::PathEffects
            )
        });
    }
    sort_fields(&mut fields);
    fields
}

pub(crate) fn editable_fields_for_primary_role(
    desc: &PlotDescription,
    role: ElementRole,
    is_member_selected: bool,
) -> Vec<ElementEditField> {
    use ElementEditField as F;
    let mut fields = if desc.kind == PlotKind::Histogram
        && role == ElementRole::Bin
        && desc.histogram_element_spec() != crate::spec::HistogramElement::Bars
    {
        editable_fields_for_role(ElementRole::Line)
    } else if role == ElementRole::Mean
        && desc.boxplot_spec().mean_style == crate::spec::BoxMeanStyle::Line
    {
        editable_fields_for_role(ElementRole::Median)
    } else {
        editable_fields_for_role(role)
    };
    if role == ElementRole::DataLabel && desc.payload.point_labels.is_some() {
        fields.push(F::Text);
        fields.retain(|f| *f != F::PathEffects);
    }
    if role == ElementRole::DataLabel
        && desc
            .bar_labels_spec()
            .is_some_and(crate::plots::BarLabels::has_authored_text)
    {
        fields.push(F::Text);
    }
    // Primary scientific points do not own box/point-placement anchors.
    if matches!(
        role,
        ElementRole::Point
            | ElementRole::RawPoint
            | ElementRole::InnerPoint
            | ElementRole::StripPoint
            | ElementRole::Outlier
            | ElementRole::Endpoint
            | ElementRole::Mean
            | ElementRole::StemHead
    ) {
        fields.retain(|f| *f != F::PlacementAnchor);
    }
    // Primary `Line` roles on scientific plots never carry line_alpha unless admitted, and
    // constructor-owned color sources protect declaration-level color replacement.
    if !is_member_selected {
        if desc.kind.uses_heatmap() && role == ElementRole::Cell {
            fields.retain(|f| {
                !matches!(f, F::Fill | F::FillColor | F::FillPattern | F::HatchSpacing)
            });
        }
        if desc.kind == PlotKind::Beeswarm
            && role == ElementRole::Point
            && matches!(
                desc.payload.input.as_ref(),
                PlotInput::Beeswarm {
                    color: Some(crate::scales::ColorSource::Numeric(_)),
                    ..
                }
            )
        {
            fields.retain(|f| *f != F::PointColor);
        }
    }
    if matches!(desc.kind, PlotKind::Waterfall | PlotKind::StageFunnel)
        && role == ElementRole::Connector
    {
        fields.retain(|f| *f != F::LineAlpha);
    }
    if desc.kind == PlotKind::Qq && role == ElementRole::ReferenceLine {
        // QQ reference line admits scalar LineAlpha per DF16_ELEMENT_EDITS §2.7.
        fields.push(F::LineAlpha);
    }
    sort_fields(&mut fields);
    fields
}

fn geometry_kinds_for_primary_role(desc: &PlotDescription, role: ElementRole) -> Vec<GeometryKind> {
    if desc.kind == PlotKind::Histogram && role == ElementRole::Bin {
        return match desc.histogram_element_spec() {
            crate::spec::HistogramElement::Bars => vec![GeometryKind::Rectangle],
            crate::spec::HistogramElement::Step
            | crate::spec::HistogramElement::FrequencyPolygon => vec![GeometryKind::Line],
        };
    }
    if role == ElementRole::Mean
        && desc.boxplot_spec().mean_style == crate::spec::BoxMeanStyle::Line
    {
        return vec![GeometryKind::Line];
    }
    geometry_kinds_for_role(role)
}

fn geometry_kinds_for_role(role: ElementRole) -> Vec<GeometryKind> {
    use ElementRole as R;
    use GeometryKind as G;
    match role {
        R::Point
        | R::RawPoint
        | R::InnerPoint
        | R::StripPoint
        | R::Outlier
        | R::Endpoint
        | R::Mean
        | R::StemHead => {
            vec![G::Point]
        }
        R::Line | R::FitLine | R::DensityCurve => vec![G::Line],
        R::Segment
        | R::InnerStick
        | R::Quantile
        | R::Extrema
        | R::Whisker
        | R::WhiskerCap
        | R::Median
        | R::MiddleLine
        | R::ErrorBar
        | R::ErrorCap
        | R::ReferenceLine
        | R::Rug
        | R::Event
        | R::Connector
        | R::Stem
        | R::Wick
        | R::OpenTick
        | R::CloseTick => vec![G::Segment],
        R::Path | R::MissingMark | R::LimitMarker => vec![G::Path],
        R::Bar | R::Bin | R::BoxBody | R::Cell | R::Rectangle | R::ReferenceBand => {
            vec![G::Rectangle]
        }
        R::Ellipse => vec![G::Polygon, G::Line, G::Segment, G::Point],
        R::TimelineSpan | R::CandleBody => vec![G::Rectangle, G::Segment],
        R::Polygon | R::ViolinBody | R::Area | R::Band | R::DensityFill | R::FunnelStage => {
            vec![G::Polygon]
        }
        R::Text
        | R::PanelTag
        | R::PathText
        | R::DataLabel
        | R::StatusLabel
        | R::IndicatorNumber
        | R::IndicatorDelta => vec![G::Text],
        R::MissingRow => vec![G::Polygon, G::Text],
        R::ScaleBar => vec![G::Segment, G::Text],
        R::Bracket | R::Significance => vec![G::Path, G::Text],
        R::Image => vec![G::Image],
        R::Group | R::Layer | R::Custom | R::Frozen => Vec::new(),
    }
}

pub(crate) fn member_kinds_for_primary(
    desc: &PlotDescription,
    role: ElementRole,
) -> Vec<MemberKind> {
    use ElementRole as R;
    use MemberKind as M;
    match (desc.kind(), role) {
        (PlotKind::Horizon, R::Area) => desc
            .payload
            .horizon
            .width
            .map(|_| M::Level)
            .into_iter()
            .collect(),
        (PlotKind::Stackplot | PlotKind::Area | PlotKind::FillBetween, R::Area)
        | (PlotKind::Ribbon, R::Band) => vec![M::Segment],
        (
            PlotKind::Heatmap | PlotKind::ConfusionMatrix | PlotKind::CalendarHeatmap,
            R::Cell | R::DataLabel | R::MissingMark,
        )
        | (PlotKind::Upset, R::Point) => vec![M::Cell],
        (PlotKind::Histogram, R::Bin) => vec![M::Bin],
        (PlotKind::Waffle, R::Cell) => match desc.input_ref() {
            PlotInput::Waffle(crate::plots::WaffleInput::Counts { .. }) => {
                vec![M::Aggregate, M::Repeat]
            }
            _ => vec![M::Aggregate],
        },
        (PlotKind::Dotplot, R::Point) => vec![M::Repeat, M::Level, M::Index, M::Bin],
        (PlotKind::Boxenplot, R::BoxBody) | (PlotKind::Violin, R::Quantile) => vec![M::Level],
        (PlotKind::DataEllipse | PlotKind::CovarianceEllipse, R::Ellipse)
        | (PlotKind::Boxplot, R::Mean)
        | (PlotKind::Violin, R::Mean | R::Extrema)
        | (PlotKind::Boxenplot, R::Median)
        | (PlotKind::Ridgeline, R::DensityFill)
        | (
            PlotKind::Boxplot | PlotKind::Violin | PlotKind::Raincloud,
            R::BoxBody | R::ViolinBody | R::Median | R::Whisker | R::WhiskerCap,
        )
        | (PlotKind::Euler, R::Polygon | R::Path | R::DataLabel)
        | (PlotKind::Upset, R::Bar | R::Connector) => vec![M::Aggregate],
        (
            PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar,
            R::Bar | R::DataLabel,
        ) => {
            vec![M::Aggregate, M::Index]
        }
        (PlotKind::Waterfall, R::Bar | R::Connector)
        | (PlotKind::StageFunnel, R::FunnelStage | R::Connector | R::DataLabel) => vec![M::Stage],
        (PlotKind::PointInterval, R::ErrorBar) => {
            vec![M::Level, M::Interval, M::Index]
        }
        (PlotKind::PointInterval, R::ErrorCap)
        | (PlotKind::Coefficient | PlotKind::Forest, R::ErrorBar | R::ErrorCap) => {
            vec![M::Interval, M::Index]
        }
        (
            PlotKind::Line
            | PlotKind::PartialDependence
            | PlotKind::SummaryLine
            | PlotKind::Step
            | PlotKind::LinePath
            | PlotKind::Trajectory,
            R::Line,
        ) => {
            vec![M::Path, M::Segment]
        }
        (PlotKind::Line | PlotKind::SummaryLine, R::Band) => vec![M::Level, M::Interval],
        (PlotKind::LinePath, R::Band) => vec![M::Segment, M::Interval],
        (PlotKind::Regression, R::Band) => vec![M::Interval],
        (PlotKind::Heatmap | PlotKind::ConfusionMatrix, R::MissingRow) => vec![M::Level, M::Index],
        (PlotKind::Interaction, R::Line) => vec![M::Path, M::Segment],
        (PlotKind::Waterfall, R::DataLabel) | (_, R::ReferenceLine | R::ReferenceBand) => {
            vec![M::Level]
        }
        _ => vec![M::Index],
    }
}

// ── Group keys & domain revision helpers ─────────────────────────────────────

pub(crate) fn primary_obs_revision(desc: &PlotDescription, placement: &InstanceId) -> InstanceId {
    desc.payload
        .domain_revisions
        .get(&DomainSlot::Observations)
        .cloned()
        .unwrap_or_else(|| placement.clone())
}

pub(crate) fn collect_group_keys(
    hue: Option<&CategoryValues>,
    group: Option<&CategoryValues>,
    series: Option<&CategoryValues>,
) -> (Vec<GroupDimensionRef>, Vec<GroupKey>) {
    let mut cols: Vec<(GroupDimensionRef, &CategoryValues)> = Vec::new();
    if let Some(s) = series {
        cols.push((GroupDimensionRef::from(GroupDimension::Series), s));
    }
    if let Some(h) = hue {
        cols.push((GroupDimensionRef::from(GroupDimension::Hue), h));
    }
    if let Some(g) = group {
        cols.push((GroupDimensionRef::from(GroupDimension::Group), g));
    }
    observed_group_keys(&cols)
}

fn observed_group_keys(
    cols: &[(GroupDimensionRef, &CategoryValues)],
) -> (Vec<GroupDimensionRef>, Vec<GroupKey>) {
    if cols.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let dims: Vec<GroupDimensionRef> = cols.iter().map(|(d, _)| d.clone()).collect();
    let len = cols.iter().map(|(_, c)| c.len()).min().unwrap_or(0);
    let mut seen: HashSet<GroupKey> = HashSet::new();
    let mut keys = Vec::new();
    for i in 0..len {
        let gk = if cols.len() == 1 {
            let Some(k) = cols[0].1.key_at(i) else {
                continue;
            };
            GroupKey::single(k)
        } else {
            let mut tuple = Vec::with_capacity(cols.len());
            let mut ok = true;
            for (_, c) in cols {
                if let Some(k) = c.key_at(i) {
                    tuple.push(k);
                } else {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            GroupKey::tuple(tuple)
        };
        if seen.insert(gk.clone()) {
            keys.push(gk);
        }
    }
    (dims, keys)
}

fn primary_group_columns(
    desc: &PlotDescription,
) -> (
    Option<&CategoryValues>,
    Option<&CategoryValues>,
    Option<&CategoryValues>,
) {
    if matches!(
        desc.kind(),
        PlotKind::Line
            | PlotKind::Step
            | PlotKind::LinePath
            | PlotKind::Horizon
            | PlotKind::Area
            | PlotKind::Ribbon
            | PlotKind::FillBetween
    ) {
        let (hue, group) = desc.line_group_columns();
        return (hue, group, None);
    }
    if desc.input_ref().supplied_series().is_some() {
        return (None, None, desc.legend_group_values());
    }
    let series = desc
        .payload
        .series
        .as_ref()
        .or_else(|| desc.payload.input.required_series());
    let hue = desc.payload.hue.as_ref();
    let group = desc
        .payload
        .group
        .as_ref()
        .or_else(|| desc.payload.input.required_group());
    (hue, group, series)
}

/// Observation and distribution marks and authored selections all use the
/// same (group, hue) order, folding two roles bound to one actual variable.
fn sample_groups(desc: &PlotDescription) -> Option<StatisticalGroups<'_>> {
    matches!(
        desc.kind(),
        PlotKind::Scatter
            | PlotKind::Strip
            | PlotKind::Histogram
            | PlotKind::Density
            | PlotKind::Ecdf
            | PlotKind::Rugplot
            | PlotKind::Eventplot
            | PlotKind::Dotplot
            | PlotKind::DataEllipse
            | PlotKind::CovarianceEllipse
            | PlotKind::Timeline
            | PlotKind::SummaryLine
    )
    .then(|| StatisticalGroups::new(desc.legend_group_values(), desc.legend_hue_values()))
}

impl AuthoredLayer {
    pub(crate) fn statistical_groups(&self) -> Option<StatisticalGroups<'_>> {
        (self.stat.is_some() || self.mapped_result.is_some()).then(|| {
            let hue = if self.stat.as_ref().is_some_and(|s| s.rank_spec().is_some()) {
                None
            } else {
                self.hue.as_ref()
            };
            StatisticalGroups::new(self.group.as_ref(), hue)
        })
    }

    pub(crate) fn authored_group_keys(&self) -> (Vec<GroupDimensionRef>, Vec<GroupKey>) {
        if let Some(groups) = self.statistical_groups() {
            return observed_group_keys(&groups.columns());
        }
        collect_group_keys(self.hue.as_ref(), self.group.as_ref(), None)
    }
}

fn child_group_keys(
    desc: &PlotDescription,
    role: ElementRole,
) -> (Vec<GroupDimensionRef>, Vec<GroupKey>) {
    let PlotInput::Euler { membership, .. } = desc.input_ref() else {
        return primary_group_keys(desc);
    };
    let keys = membership.set_keys();
    if keys.len() > 10 {
        return (vec![], vec![]);
    }
    let (name, groups) = if role == ElementRole::Path {
        (
            "set",
            keys.iter()
                .flatten()
                .cloned()
                .map(GroupKey::single)
                .collect(),
        )
    } else {
        let groups = (1..1usize << keys.len())
            .map(|mask| {
                let subset = keys
                    .iter()
                    .enumerate()
                    .filter_map(|(i, k)| {
                        if mask & (1 << i) == 0 {
                            None
                        } else {
                            k.cloned()
                        }
                    })
                    .collect();
                GroupKey::single(RawKey::Tuple(subset))
            })
            .collect();
        ("region", groups)
    };
    (vec![GroupDimensionRef::Named(RawKey::from(name))], groups)
}

pub(crate) fn primary_group_keys(
    desc: &PlotDescription,
) -> (Vec<GroupDimensionRef>, Vec<GroupKey>) {
    if let PlotInput::PartialDependence(input) = desc.input_ref() {
        if let Some(ice) = &input.ice {
            return (
                vec![GroupDimensionRef::from(ice.row_ids().name())],
                (0..ice.shape()[0])
                    .map(|i| GroupKey::single(ice.key(i)))
                    .collect(),
            );
        }
    }
    if let Some(groups) = sample_groups(desc) {
        return observed_group_keys(&groups.columns());
    }
    if let Some(profiles) = desc.supplied_profiles_input() {
        let dims = profiles.groups().dimensions().to_vec();
        let mut keys = Vec::new();
        let mut seen = HashSet::new();
        for key in profiles.groups().keys() {
            if seen.insert(key) {
                keys.push(key.clone());
            }
        }
        return (dims, keys);
    }
    if let PlotInput::Ridgeline { category, .. } = desc.payload.input.as_ref() {
        let cat_values = category.values();
        let cat_dim = GroupDimensionRef::Named(match cat_values {
            crate::data::AxisValues::Category(c) => c.original_field(),
            _ => RawKey::from(cat_values.name()),
        });
        let series = desc.series_values();
        let mut dims = vec![cat_dim];
        if series.is_some() {
            dims.push(crate::data::GroupDimension::Series.into());
        }
        let mut seen = HashSet::new();
        let keys = (0..cat_values.len())
            .filter_map(|row| desc.distribution_aggregate_key(row))
            .filter(|key| seen.insert(key.clone()))
            .collect();
        return (dims, keys);
    }
    let [hue, group, series] = group_key_columns(desc);
    collect_group_keys(hue, group, series)
}

fn group_key_columns(desc: &PlotDescription) -> [Option<&CategoryValues>; 3] {
    let (hue, group, series) = primary_group_columns(desc);
    if hue.is_some() || group.is_some() || series.is_some() {
        return [hue, group, series];
    }
    let category = match desc.payload.input.as_ref() {
        PlotInput::Boxplot { category, .. }
        | PlotInput::BoxplotSummary { category, .. }
        | PlotInput::Boxenplot { category, .. }
        | PlotInput::BoxenplotSummary { category, .. }
        | PlotInput::Violin { category, .. }
        | PlotInput::ViolinCurves { category, .. }
        | PlotInput::Ridgeline { category, .. }
        | PlotInput::RidgelineCurves { category, .. }
        | PlotInput::Bar { category, .. }
        | PlotInput::HorizontalBar { category, .. } => {
            category.groups(desc.payload.native_scale).ok()
        }
        PlotInput::Raincloud { input } => input
            .samples_input()
            .and_then(|(cat, _)| cat.groups(desc.payload.native_scale).ok())
            .or_else(|| {
                input
                    .geometry_input()
                    .and_then(|g| g.data.category.groups(desc.payload.native_scale).ok())
            }),
        _ => None,
    };
    [None, category, None]
}

pub(crate) fn validate_primary_member_key(
    desc: &PlotDescription,
    role: ElementRole,
    row_count: usize,
    group_keys: &[GroupKey],
    mk: &crate::elements::MemberKey,
    panel: &[crate::layout::PanelStep],
) -> Result<()> {
    let dummy = ResolvedTarget::PrimaryChild {
        role,
        side: None,
        instance: desc.identity.clone(),
        order: 0,
    };
    validate_member_key_payload(desc, &dummy, row_count, group_keys, mk, panel)
}

fn validate_member_key_payload(
    desc: &PlotDescription,
    target: &ResolvedTarget,
    row_count: usize,
    group_keys: &[GroupKey],
    mk: &crate::elements::MemberKey,
    panel: &[crate::layout::PanelStep],
) -> Result<()> {
    use crate::elements::MemberKeyValue as V;
    let src_desc_for_member = || match target {
        ResolvedTarget::PrimaryChild { .. } | ResolvedTarget::PrimaryRoot => Some(desc),
        ResolvedTarget::ScientificChild { vec_index, .. }
        | ResolvedTarget::ScientificRoot { vec_index, .. } => desc.payload.added_layers[*vec_index]
            .as_scientific()
            .map(|s| &s.source),
        _ => None,
    };
    let is_distribution_level = matches!(mk.value(), V::Level(_))
        && src_desc_for_member()
            .is_some_and(|s| matches!(s.kind(), PlotKind::Boxenplot | PlotKind::Violin));
    if !is_distribution_level {
        if let Some(gk) = mk.group_key() {
            if !group_keys.is_empty() && !group_keys.contains(gk) {
                return Err(unknown_key_error(format!(
                    "unknown member group key {gk:?} on target declaration"
                )));
            }
        }
    }
    match mk.value() {
        V::Index(indices) => {
            let subject = match target {
                ResolvedTarget::PrimaryChild {
                    role: ElementRole::Point,
                    ..
                } => Some(desc),
                ResolvedTarget::ScientificChild {
                    role: ElementRole::Point,
                    vec_index,
                    ..
                } => desc.payload.added_layers[*vec_index]
                    .as_scientific()
                    .map(|s| &s.source),
                _ => None,
            };
            if let Some((source, shape)) =
                subject.and_then(|s| s.input_ref().paired_shape().map(|shape| (s, shape)))
            {
                if indices.len() != 2
                    || indices[0] >= shape[0]
                    || indices[1] >= shape[1]
                    || source
                        .observation_index(indices[0] * shape[1] + indices[1])
                        .is_none()
                {
                    return Err(unknown_key_error(format!(
                        "cell {indices:?} outside coordinate shape {shape:?}"
                    )));
                }
                return Ok(());
            }
            if indices.is_empty() {
                return Err(unknown_key_error("member index tuple must not be empty"));
            }
            if indices.len() == 1 && row_count > 0 && indices[0] >= row_count {
                return Err(unknown_key_error(format!(
                    "member index {} is out of range for {row_count} items",
                    indices[0]
                )));
            }
        }
        V::Cell(row_key, col_key) => {
            let src_desc = match target {
                ResolvedTarget::PrimaryChild { .. } => Some(desc),
                ResolvedTarget::ScientificChild { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_scientific()
                    .map(|s| &s.source),
                _ => None,
            };
            if let Some(src) = src_desc {
                if let PlotInput::Heatmap { x, y, .. } = src.payload.input.as_ref() {
                    let len = x.len().min(y.len());
                    let found = (0..len).any(|i| {
                        y.key_at(i).as_ref() == Some(row_key)
                            && x.key_at(i).as_ref() == Some(col_key)
                    });
                    if !found {
                        return Err(unknown_key_error(format!(
                            "heatmap cell ({row_key:?}, {col_key:?}) is not present in bound input"
                        )));
                    }
                }
            }
        }
        V::Stage(stage_key) => {
            let src_desc = match target {
                ResolvedTarget::PrimaryChild { .. } => Some(desc),
                ResolvedTarget::ScientificChild { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_scientific()
                    .map(|s| &s.source),
                _ => None,
            };
            if let Some(src) = src_desc {
                if let PlotInput::Waterfall { input } = src.payload.input.as_ref() {
                    let labels = input.category();
                    let found =
                        (0..labels.len()).any(|i| labels.key_at(i).as_ref() == Some(stage_key));
                    if !found {
                        return Err(unknown_key_error(format!(
                            "waterfall stage {stage_key:?} is not present in bound labels"
                        )));
                    }
                } else if let PlotInput::StageFunnel { stage, series, .. } =
                    src.payload.input.as_ref()
                {
                    let found = (0..stage.len()).any(|i| {
                        stage.key_at(i).as_ref() == Some(stage_key)
                            && mk.group_key().is_none_or(|group| {
                                series
                                    .as_ref()
                                    .and_then(|s| s.key_at(i))
                                    .map(GroupKey::single)
                                    .as_ref()
                                    == Some(group)
                            })
                    });
                    if !found {
                        return Err(unknown_key_error(format!(
                            "stage_funnel stage {stage_key:?} is not present in bound stages"
                        )));
                    }
                }
            }
        }
        V::Aggregate(gk) => {
            let subject = match target {
                ResolvedTarget::PrimaryChild { .. } => Some(desc),
                ResolvedTarget::ScientificChild { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_scientific()
                    .map(|s| &s.source),
                _ => None,
            };
            if let Some(PlotInput::Euler { membership, .. }) =
                subject.map(PlotDescription::input_ref)
            {
                let boundary = matches!(
                    target,
                    ResolvedTarget::PrimaryChild {
                        role: ElementRole::Path,
                        ..
                    } | ResolvedTarget::ScientificChild {
                        role: ElementRole::Path,
                        ..
                    }
                );
                let known = match gk.get_single() {
                    Some(k) if boundary => membership.set_keys().iter().any(|v| v == Some(k)),
                    Some(RawKey::Tuple(parts)) if !parts.is_empty() => {
                        let mut ordered = membership.set_keys().iter();
                        parts.iter().all(|part| ordered.any(|v| v == Some(part)))
                    }
                    _ => false,
                };
                if !known {
                    return Err(unknown_key_error(format!(
                        "unknown Euler set or region {gk:?}"
                    )));
                }
            }
            if let Some(PlotInput::Waffle(input)) = subject.map(PlotDescription::input_ref) {
                if gk.get_single().is_some_and(|key| {
                    (0..input.len()).any(|i| input.categories().key_at(i).as_ref() == Some(key))
                }) {
                    return Ok(());
                }
                return Err(Error::Data(
                    format!("waffle: unknown category {gk:?}").into(),
                ));
            }
            let known = if let Some(source) = subject.filter(|s| {
                matches!(
                    s.input_ref(),
                    PlotInput::Boxplot { .. }
                        | PlotInput::BoxplotSummary { .. }
                        | PlotInput::Boxenplot { .. }
                        | PlotInput::BoxenplotSummary { .. }
                        | PlotInput::Violin { .. }
                )
            }) {
                let mut found = false;
                for slot in 0..row_count {
                    crate::operation::check()?;
                    if source.distribution_aggregate_key(slot).as_ref() == Some(gk)
                        && mk.group_key().is_none_or(|group| {
                            primary_row_group_key(source, slot).as_ref() == Some(group)
                        })
                    {
                        found = true;
                        break;
                    }
                }
                found
            } else {
                group_keys.is_empty() || group_keys.contains(gk)
            };
            if !known {
                return Err(unknown_key_error(format!(
                    "aggregate member key {gk:?} is not present in bound groups"
                )));
            }
        }
        V::Bin(lo, hi) => {
            let src_desc = match target {
                ResolvedTarget::PrimaryChild { .. } => Some(desc),
                ResolvedTarget::ScientificChild { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_scientific()
                    .map(|s| &s.source),
                _ => None,
            };
            if let Some(src) = src_desc {
                if let PlotInput::Histogram { input } = src.payload.input.as_ref() {
                    if let Some(geom) = input.get_geometry() {
                        let bins = geom.get_bins();
                        let found = (0..bins.bin_lower().len()).any(|i| {
                            let l = bins.bin_lower().get(i).flatten();
                            let u = bins.bin_upper().get(i).flatten();
                            matches!((l, u, lo, hi), (Some(lv), Some(uv), RawKey::Float(lk), RawKey::Float(uk)) if (lv - *lk).abs() == 0.0 && (uv - *uk).abs() == 0.0)
                        });
                        if !found {
                            return Err(unknown_key_error(format!(
                                "histogram bin ({lo:?}, {hi:?}) is not present in supplied bins"
                            )));
                        }
                    }
                }
            }
        }
        V::Path(k) => {
            if !group_keys.is_empty() && !group_keys.contains(&GroupKey::single(k.clone())) {
                return Err(unknown_key_error(format!(
                    "path member key {k:?} is not present in bound groups"
                )));
            }
        }
        V::Level(lv) => {
            let src_desc = match target {
                ResolvedTarget::PrimaryChild { .. } | ResolvedTarget::PrimaryRoot => Some(desc),
                ResolvedTarget::ScientificChild { vec_index, .. }
                | ResolvedTarget::ScientificRoot { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_scientific()
                    .map(|s| &s.source),
                _ => None,
            };
            if let Some(src) = src_desc.filter(|s| s.kind() == PlotKind::Horizon) {
                if !src.payload.horizon.contains(lv)
                    || src.group_col().is_some() != mk.group_key().is_some()
                    || mk
                        .group_key()
                        .is_some_and(|group| !group_keys.contains(group))
                {
                    return Err(unknown_key_error("horizon: select a declared (sign, lower magnitude, upper magnitude) level with its original group; automatic boundaries are preparation-only"));
                }
            } else if let Some(src) = src_desc.filter(|s| s.kind() == PlotKind::Violin) {
                let spec = src.violin_spec();
                let Some(gk) = mk.group_key() else {
                    return Err(unknown_key_error(
                        "qualify the violin quantile with the actual group key",
                    ));
                };
                if !matches!(lv, RawKey::Float(p) if spec.has_quantile(*p))
                    || !(0..src.row_count())
                        .any(|row| src.distribution_aggregate_key(row).as_ref() == Some(gk))
                {
                    return Err(unknown_key_error(
                        "select an actual violin group and requested quantile",
                    ));
                }
            } else if let Some(src) = src_desc.filter(|s| s.kind() == PlotKind::Boxenplot) {
                let Some(gk) = mk.group_key() else {
                    return Err(unknown_key_error(
                        "qualify the boxenplot layer level with the actual group key",
                    ));
                };
                let facets = src.facet_spec();
                let selected = match (facets, panel.first()) {
                    (Some(_), Some(crate::layout::PanelStep::Facet(cell))) => Some(cell),
                    _ => None,
                };
                match src.payload.input.as_ref() {
                    PlotInput::BoxenplotSummary { summary, .. } => {
                        let layers = summary.get_layers();
                        let found = layers
                            .groups()
                            .keys()
                            .iter()
                            .zip(layers.levels().iter())
                            .any(|(layer_gk, level)| layer_gk == gk && level.key() == lv);
                        let in_panel = selected.is_none_or(|cell| {
                            summary
                                .get_centers()
                                .groups()
                                .keys()
                                .iter()
                                .position(|k| k == gk)
                                .and_then(|slot| facets?.original_cell_at(slot))
                                .as_ref()
                                == Some(cell)
                        });
                        if !found || !in_panel {
                            return Err(unknown_key_error(format!(
                                "boxenplot layer ({gk:?}, {lv:?}) is not present in supplied LetterValues"
                            )));
                        }
                    }
                    PlotInput::Boxenplot { value, .. } => {
                        let mut panel_counts = HashMap::new();
                        for row in 0..value.len() {
                            if row % 1024 == 0 {
                                crate::operation::checkpoint()?;
                            }
                            if !value.get(row).flatten().is_some_and(f64::is_finite) {
                                continue;
                            }
                            if src.distribution_aggregate_key(row).as_ref() != Some(gk) {
                                continue;
                            }
                            let cell = facets.and_then(|f| f.original_cell_at(row));
                            if (facets.is_some() && cell.is_none())
                                || selected.is_some_and(|key| Some(key) != cell.as_ref())
                            {
                                continue;
                            }
                            *panel_counts.entry(cell).or_insert(0_usize) += 1;
                        }
                        if panel_counts.is_empty() {
                            return Err(unknown_key_error(format!(
                                "unknown boxenplot group key {gk:?} on target declaration"
                            )));
                        }
                        let k_depth = src.boxenplot_spec().effective_k_depth();
                        let mut level_found = false;
                        for &panel_n in panel_counts.values() {
                            if crate::plots::boxenplot::stats::sample_has_level_key(
                                panel_n, k_depth, lv,
                            )? {
                                level_found = true;
                                break;
                            }
                        }
                        if !level_found {
                            return Err(unknown_key_error(format!(
                                "boxenplot layer ({gk:?}, {lv:?}) is not present in sampled groups"
                            )));
                        }
                    }
                    _ => {}
                }
            }
            if let Some(src) = src_desc.filter(|s| s.kind() == PlotKind::SummaryLine) {
                let crate::stats::DisplayInterval::Levels(levels) =
                    &src.summary_line_spec().interval
                else {
                    return Err(unknown_key_error(
                        "level member selection requires multi-level intervals",
                    ));
                };
                if !matches!(lv, RawKey::Float(p) if levels.levels().contains(p)) {
                    return Err(unknown_key_error("select an actual interval level"));
                }
                if !group_keys.is_empty() && mk.group_key().is_none() {
                    return Err(unknown_key_error(
                        "qualify the interval level with the actual group key",
                    ));
                }
            } else if let Some(src) =
                src_desc.filter(|s| matches!(s.kind(), PlotKind::Line | PlotKind::PointInterval))
            {
                let Some(bands) = src.interval_bands() else {
                    return Err(unknown_key_error(
                        "level member selection requires multi-level IntervalBands",
                    ));
                };
                if !bands.level_keys.iter().flatten().any(|key| key == lv) {
                    return Err(unknown_key_error("select an actual interval level"));
                }
                if src.kind() == PlotKind::Line
                    && !group_keys.is_empty()
                    && mk.group_key().is_none()
                {
                    return Err(unknown_key_error(
                        "qualify the interval level with the actual group key",
                    ));
                }
            } else if let Some(src) = src_desc.filter(|s| s.kind() == PlotKind::Dotplot) {
                let valid = match src.input_ref() {
                    PlotInput::Dotplot(crate::input::dotplot::DotplotInput::Samples { .. })
                        if src.payload.dotplot.quantiles.is_some() =>
                    {
                        let k = src.payload.dotplot.quantiles.expect("quantile count");
                        #[expect(
                            clippy::cast_precision_loss,
                            reason = "k <= 1_000_000 is exact in f64"
                        )]
                        let kf = k as f64;
                        let tol = (16.0 * f64::EPSILON).min(0.25 / kf);
                        matches!(lv, RawKey::Float(p) if (0..k).any(|i| {
                            #[expect(clippy::cast_precision_loss, reason = "i < k <= 1_000_000")]
                            let expected = (i as f64 + 0.5) / kf;
                            (p - expected).abs() <= tol
                        }))
                    }
                    PlotInput::Dotplot(crate::input::dotplot::DotplotInput::Quantiles {
                        probabilities,
                        ..
                    }) => {
                        matches!(lv, RawKey::Float(p) if (0..probabilities.len()).any(|i| {
                            probabilities.get(i).flatten().is_some_and(|v| (v - *p).abs() <= 16.0 * f64::EPSILON)
                        }))
                    }
                    _ => {
                        return Err(unknown_key_error(
                            "level member selection on dotplot requires equal-probability quantile mode",
                        ));
                    }
                };
                if !valid {
                    return Err(unknown_key_error(format!(
                        "quantile probability level {lv:?} is not present in this dotplot"
                    )));
                }
            }
        }
        V::Repeat(base, ordinal) => {
            let src_desc = match target {
                ResolvedTarget::PrimaryChild { .. } | ResolvedTarget::PrimaryRoot => Some(desc),
                ResolvedTarget::ScientificChild { vec_index, .. }
                | ResolvedTarget::ScientificRoot { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_scientific()
                    .map(|s| &s.source),
                _ => None,
            };
            if let Some(PlotInput::Waffle(input)) = src_desc.map(PlotDescription::input_ref) {
                let key = match base {
                    crate::elements::RepeatBase::Member(m) if m.group_key().is_none() => {
                        match m.value() {
                            V::Aggregate(g) => g.get_single(),
                            _ => None,
                        }
                    }
                    crate::elements::RepeatBase::RowId(_)
                    | crate::elements::RepeatBase::Member(_) => None,
                };
                if key
                    .and_then(|k| input.exact_count_for_key(k))
                    .transpose()?
                    .is_none_or(|n| *ordinal >= n)
                {
                    return Err(Error::Data(format!("waffle: repeat {ordinal} requires a supplied count and an in-range category ordinal").into()));
                }
            }
            if let Some(src) = src_desc.filter(|s| s.kind() == PlotKind::Dotplot) {
                validate_dotplot_repeat_key(src, base, *ordinal)?;
            }
        }
        V::Segment(start, end)
            if src_desc_for_member().is_some_and(|src| src.payload.path_color.is_some()) =>
        {
            let src = src_desc_for_member().expect("path source");
            let key = |i| {
                RawKey::from(
                    src.source_row_map()
                        .and_then(|rows| rows.get(i))
                        .unwrap_or_else(|| src.observation_slot(i)),
                )
            };
            if !src.path_pairs()?.iter().any(|&[a, b]| {
                key(a) == *start
                    && key(b) == *end
                    && mk
                        .group_key()
                        .is_none_or(|group| primary_row_group_key(src, a).as_ref() == Some(group))
            }) {
                return Err(unknown_key_error(format!(
                    "unknown path segment {start:?} to {end:?}"
                )));
            }
        }
        V::Interval(_, _) | V::Segment(_, _) => {}
    }
    Ok(())
}

fn validate_dotplot_repeat_key(
    src: &PlotDescription,
    base: &crate::elements::RepeatBase,
    ordinal: usize,
) -> Result<()> {
    use crate::elements::{MemberKeyValue as V, RepeatBase};
    use crate::input::dotplot::{checked_exact_count, checked_numeric_frequency, DotplotInput};
    let PlotInput::Dotplot(input) = src.input_ref() else {
        return Ok(());
    };
    match input {
        DotplotInput::Samples {
            weights: Some(weights),
            ..
        } if src.payload.dotplot.quantiles.is_none() => {
            let slot = match base {
                RepeatBase::RowId(id) => src
                    .source_row_map()
                    .and_then(|sr| sr.as_slice().iter().position(|&v| v == *id))
                    .ok_or_else(|| {
                        unknown_key_error(format!("repeat base row ID {id} is not present"))
                    })?,
                RepeatBase::Member(member) => match member.value() {
                    V::Index(indices) if indices.len() == 1 && indices[0] < weights.len() => {
                        indices[0]
                    }
                    _ => {
                        return Err(unknown_key_error(format!(
                            "repeat base {member:?} is not a valid sample slot key"
                        )));
                    }
                },
            };
            let freq = match weights {
                crate::stats::FitWeights::Frequency(ints) => {
                    let v = ints
                        .get(slot)
                        .flatten()
                        .ok_or_else(|| unknown_key_error("missing frequency at slot"))?;
                    checked_exact_count(v, "dotplot repeat")?
                }
                crate::stats::FitWeights::Numeric(nums) => {
                    let v = nums
                        .get(slot)
                        .flatten()
                        .ok_or_else(|| unknown_key_error("missing weight at slot"))?;
                    checked_numeric_frequency(v, "dotplot repeat")?
                }
            };
            if ordinal >= freq {
                return Err(unknown_key_error(format!(
                    "repeat ordinal {ordinal} is out of range for frequency {freq}"
                )));
            }
            Ok(())
        }
        DotplotInput::BinCenters { counts, .. } => {
            let RepeatBase::Member(member) = base else {
                return Err(unknown_key_error(
                    "supplied bin dotplot uses MemberKey::index([bin]) as repeat base, not RowId",
                ));
            };
            let V::Index(indices) = member.value() else {
                return Err(unknown_key_error(
                    "supplied center bins use MemberKey::index([bin]) as repeat base",
                ));
            };
            if indices.len() != 1 || indices[0] >= counts.len() {
                return Err(unknown_key_error(format!(
                    "supplied bin index {indices:?} is out of range"
                )));
            }
            let raw = counts
                .get(indices[0])
                .flatten()
                .ok_or_else(|| unknown_key_error("missing bin count"))?;
            let count = checked_exact_count(raw, "dotplot_bins")?;
            if ordinal >= count {
                return Err(unknown_key_error(format!(
                    "repeat ordinal {ordinal} is out of range for bin count {count}"
                )));
            }
            Ok(())
        }
        DotplotInput::BinEdges { edges, counts } => {
            let RepeatBase::Member(member) = base else {
                return Err(unknown_key_error(
                    "supplied bin_edges dotplot uses MemberKey::bin(lo, hi) as repeat base, not RowId",
                ));
            };
            let V::Bin(RawKey::Float(lo), RawKey::Float(hi)) = member.value() else {
                return Err(unknown_key_error(
                    "supplied bin_edges dotplot uses MemberKey::bin(lo, hi) as repeat base",
                ));
            };
            let bin = (0..counts.len())
                .find(|&i| {
                    matches!(
                        (edges.get(i).flatten(), edges.get(i + 1).flatten()),
                        (Some(l), Some(u)) if (l - *lo).abs() == 0.0 && (u - *hi).abs() == 0.0
                    )
                })
                .ok_or_else(|| {
                    unknown_key_error(format!(
                        "supplied bin ({lo}, {hi}) is not present in dotplot_bin_edges"
                    ))
                })?;
            let raw = counts
                .get(bin)
                .flatten()
                .ok_or_else(|| unknown_key_error("missing bin count"))?;
            let count = checked_exact_count(raw, "dotplot_bin_edges")?;
            if ordinal >= count {
                return Err(unknown_key_error(format!(
                    "repeat ordinal {ordinal} is out of range for bin count {count}"
                )));
            }
            Ok(())
        }
        _ => Err(unknown_key_error(
            "repeat member selection requires frequency-weighted samples or supplied bins",
        )),
    }
}

// ── AuthoredLayer data_values readback ───────────────────────────────────────

fn authored_leaf_data(
    layer: &AuthoredLayer,
    el: &Element,
    owner: &ElementRef,
    host: &PlotDescription,
) -> Vec<DataValue> {
    let mut values = authored_layer_data(layer, owner, Some(host));
    if layer.elements.len() != 1 || layer.elements.first().is_some_and(|leaf| leaf.id != el.id) {
        values.extend(crate::builder::data_access::inline_geometry(
            el,
            Some(owner),
            layer.source_rows.as_ref(),
        ));
    }
    values
}

pub(crate) fn authored_layer_data(
    layer: &AuthoredLayer,
    owner: &ElementRef,
    host: Option<&PlotDescription>,
) -> Vec<DataValue> {
    crate::builder::data_access::authored_layer_data(layer, owner, host)
}

pub(crate) fn grouped_indices<K: Clone + Eq + std::hash::Hash>(
    n: usize,
    mask: Option<&[bool]>,
    key_at: impl Fn(usize) -> Option<K>,
) -> crate::Result<Vec<(Vec<usize>, Option<K>)>> {
    let mut by_key = std::collections::HashMap::new();
    let mut groups = Vec::new();
    for i in 0..n {
        crate::operation::check()?;
        if mask.is_some_and(|m| !m.get(i).copied().unwrap_or(false)) {
            continue;
        }
        let key = key_at(i);
        let index = *by_key.entry(key.clone()).or_insert_with(|| {
            groups.push((Vec::new(), key));
            groups.len() - 1
        });
        groups[index].0.push(i);
    }
    Ok(groups)
}

// ── Resolved declaration node descriptor ─────────────────────────────────────

#[derive(Clone)]
pub(crate) enum ResolvedTarget {
    PrimaryRoot,
    PrimaryChild {
        role: ElementRole,
        side: Option<ElementSide>,
        instance: InstanceId,
        order: usize,
    },
    PointLayer {
        vec_index: usize,
        slot: usize,
        order: usize,
    },
    BarPointLayer {
        vec_index: usize,
        slot: usize,
        order: usize,
    },
    AuthoredRoot {
        vec_index: usize,
        slot: usize,
        order: usize,
    },
    AuthoredElement {
        vec_index: usize,
        slot: usize,
        /// Path of child indices from `AuthoredLayer::elements` (non-empty).
        path: Vec<usize>,
        order: usize,
    },
    ScientificRoot {
        vec_index: usize,
        slot: usize,
        order: usize,
    },
    ScientificChild {
        vec_index: usize,
        slot: usize,
        role: ElementRole,
        side: Option<ElementSide>,
        instance: InstanceId,
        order: usize,
    },
}

fn find_point_layer_by_slot(desc: &PlotDescription, slot: usize) -> Option<usize> {
    desc.payload
        .point_layer_slots
        .iter()
        .position(|&s| s == slot)
}

fn find_bar_point_layer_by_slot(desc: &PlotDescription, slot: usize) -> Option<usize> {
    desc.payload
        .bar_point_layer_slots
        .iter()
        .position(|&s| s == slot)
}

fn find_authored_layer_by_slot(desc: &PlotDescription, slot: usize) -> Option<usize> {
    desc.payload
        .added_layers
        .iter()
        .position(|e| e.slot == slot)
}

fn element_at_path<'a>(layer: &'a AuthoredLayer, path: &[usize]) -> Option<&'a Element> {
    let (&first, rest) = path.split_first()?;
    let mut cur = layer.elements.get(first)?;
    for &idx in rest {
        let ElementKind::Group { children } = &cur.kind else {
            return None;
        };
        cur = children.get(idx)?;
    }
    Some(cur)
}

fn element_at_path_mut<'a>(
    layer: &'a mut AuthoredLayer,
    path: &[usize],
) -> Option<&'a mut Element> {
    let (&first, rest) = path.split_first()?;
    descendant_mut(layer.elements.get_mut(first)?, rest)
}

fn descendant_mut<'a>(mut cur: &'a mut Element, path: &[usize]) -> Option<&'a mut Element> {
    for &idx in path {
        let ElementKind::Group { children } = &mut cur.kind else {
            return None;
        };
        cur = children.get_mut(idx)?;
    }
    Some(cur)
}

/// Real authored declarations in tree order. A marker symbol is not a
/// child declaration: it can be stamped many times from one prototype.
pub(crate) fn authored_declarations(mut elements: &[Element]) -> impl Iterator<Item = &Element> {
    let mut siblings = Vec::new();
    std::iter::from_fn(move || {
        while elements.is_empty() {
            elements = siblings.pop()?;
        }
        let (el, rest) = elements.split_first()?;
        elements = rest;
        if let ElementKind::Group { children } = &el.kind {
            if !rest.is_empty() {
                siblings.push(rest);
            }
            elements = children;
        }
        Some(el)
    })
}

/// Preorder with branch-local state. A visitor can skip a whole branch by
/// returning None. Save only pending siblings, never a copy of the subtree.
pub(crate) fn visit_authored<'a, S: Copy>(
    mut elements: &'a [Element],
    mut state: S,
    mut visit: impl FnMut(&'a Element, S) -> Result<Option<S>>,
) -> Result<()> {
    let mut pending = Vec::new();
    loop {
        while let Some((el, rest)) = elements.split_first() {
            crate::operation::check()?;
            elements = rest;
            if let (Some(next), ElementKind::Group { children }) = (visit(el, state)?, &el.kind) {
                if !rest.is_empty() {
                    crate::layout::fit::reserve_growth(&mut pending, 1, "authored siblings")?;
                    pending.push((rest, state));
                }
                state = next;
                elements = children;
            }
        }
        let Some(saved) = pending.pop() else {
            return Ok(());
        };
        (elements, state) = saved;
    }
}

/// Visit a declaration before taking its (possibly edited) children.
/// Marker prototypes are not declarations in the enclosing layer.
pub(crate) fn visit_authored_mut(
    mut elements: &mut [Element],
    mut visit: impl FnMut(&mut Element) -> Result<()>,
) -> Result<()> {
    let mut pending = Vec::new();
    loop {
        let Some((el, rest)) = elements.split_first_mut() else {
            let Some(saved) = pending.pop() else {
                return Ok(());
            };
            elements = saved;
            continue;
        };
        crate::operation::check()?;
        visit(el)?;
        if let ElementKind::Group { children } = &mut el.kind {
            if !rest.is_empty() {
                crate::layout::fit::reserve_growth(&mut pending, 1, "authored siblings")?;
                pending.push(rest);
            }
            elements = children;
        } else {
            elements = rest;
        }
    }
}

fn collect_element_subtree_ids(el: &Element, out: &mut HashSet<InstanceId>) {
    out.extend(authored_declarations(std::slice::from_ref(el)).map(|e| e.id.clone()));
}

pub(crate) fn collect_layer_subtree_ids(layer: &AuthoredLayer, out: &mut HashSet<InstanceId>) {
    out.insert(layer.id.clone());
    out.extend(authored_declarations(&layer.elements).map(|el| el.id.clone()));
}

pub(crate) fn collect_added_content_subtree_ids(
    content: &crate::builder::AddedLayerContent,
    out: &mut HashSet<InstanceId>,
) {
    match content {
        crate::builder::AddedLayerContent::Authored(layer) => collect_layer_subtree_ids(layer, out),
        crate::builder::AddedLayerContent::Scientific(sci) => {
            out.insert(sci.source.identity.clone());
            out.extend(sci.source.payload.primary_child_ids.all_ids());
        }
    }
}

fn find_element_path_by_id(elements: &[Element], id: &InstanceId) -> Result<Vec<usize>> {
    let mut path = Vec::new();
    let mut parents = Vec::new();
    let mut siblings = elements.iter().enumerate();
    loop {
        if let Some((index, el)) = siblings.next() {
            crate::operation::check()?;
            if &el.id == id {
                crate::layout::fit::reserve_growth(&mut path, 1, "authored path")?;
                path.push(index);
                return Ok(path);
            }
            if let ElementKind::Group { children } = &el.kind {
                crate::layout::fit::reserve_growth(&mut path, 1, "authored path")?;
                crate::layout::fit::reserve_growth(&mut parents, 1, "authored parents")?;
                path.push(index);
                parents.push(siblings);
                siblings = children.iter().enumerate();
            }
        } else if let Some(saved) = parents.pop() {
            siblings = saved;
            path.pop();
        } else {
            return Ok(path);
        }
    }
}

impl ElementScope<'_> {
    fn scientific_owner(
        self,
        host: &PlotDescription,
        slot: LayerSlot,
        source: &PlotDescription,
    ) -> ElementRef {
        let id = &source.identity;
        let revision = Some(primary_obs_revision(source, id));
        let mount = host.layer_mount(slot);
        if host.has_element_root() && source.is_label_collection() {
            let role = ElementRole::DataLabel;
            let label = source
                .payload
                .primary_child_ids
                .get(role, None, 0)
                .expect("installed label collection");
            return ElementRef::child(
                self.root,
                self.ancestors,
                self.placement,
                id,
                label,
                mount,
                role,
                None,
                self.active_panel,
                self.declaring_panel,
                revision,
            )
            .with_direct_mount(true);
        }
        ElementRef::layer(
            self.root,
            self.ancestors,
            self.placement,
            id,
            mount,
            self.active_panel,
            self.declaring_panel,
        )
        .with_domain_revision(revision)
        .with_line_domain(source.line_group_domain())
    }

    /// Binding roles belong to the real declaration, including when the
    /// layer exists solely to prepare a single directly mounted Element.
    pub(crate) fn authored_owner(
        self,
        desc: &PlotDescription,
        slot: LayerSlot,
        layer: &AuthoredLayer,
    ) -> ElementRef {
        let mount = desc.layer_mount(slot);
        if desc.has_element_root() {
            return self.authored_element(desc, mount, layer, &layer.id, &layer.elements[0]);
        }
        ElementRef::layer(
            self.root,
            self.ancestors,
            self.placement,
            &layer.id,
            mount,
            self.active_panel,
            self.declaring_panel,
        )
        .with_domain_revision(Some(layer.id.clone()))
        .with_authored_layer(desc, Some(layer))
    }
}

/// Enumerate actual declaration roots in current draw order.
pub(crate) fn root_layer_refs(
    desc: &PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    panel: &PanelPath,
) -> Vec<(ElementRef, Option<String>)> {
    let mut out = Vec::new();
    let obs_rev = Some(primary_obs_revision(desc, placement));
    for &slot in &desc.payload.layer_draw_order {
        match slot {
            LayerSlot::Primary if desc.payload.primary_present => {
                let r = ElementRef::layer(
                    root,
                    ancestors,
                    placement,
                    placement,
                    LayerSlot::Primary,
                    panel,
                    declaring_panel,
                )
                .with_domain_revision(obs_rev.clone())
                .with_line_domain(desc.line_group_domain());
                out.push((r, None));
            }
            LayerSlot::Added(s) => {
                if let Some(i) = find_point_layer_by_slot(desc, s) {
                    let layer = &desc.payload.point_layers[i];
                    let r = ElementRef::layer(
                        root,
                        ancestors,
                        placement,
                        &layer.identity,
                        slot,
                        panel,
                        declaring_panel,
                    )
                    .with_domain_revision(Some(layer.identity.clone()));
                    out.push((r, None));
                } else if let Some(i) = find_bar_point_layer_by_slot(desc, s) {
                    let layer = &desc.payload.bar_point_layers[i];
                    let r = ElementRef::layer(
                        root,
                        ancestors,
                        placement,
                        &layer.identity,
                        slot,
                        panel,
                        declaring_panel,
                    )
                    .with_domain_revision(Some(layer.identity.clone()));
                    out.push((r, None));
                } else if let Some(i) = find_authored_layer_by_slot(desc, s) {
                    let entry = &desc.payload.added_layers[i];
                    let scope = ElementScope {
                        root,
                        ancestors,
                        placement,
                        declaring_panel,
                        active_panel: panel,
                    };
                    let (reference, name) = match &entry.content {
                        crate::builder::AddedLayerContent::Authored(layer) => {
                            let name = if desc.has_element_root() {
                                layer.elements[0].name.clone()
                            } else {
                                layer.name.clone()
                            };
                            (scope.authored_owner(desc, slot, layer), name)
                        }
                        crate::builder::AddedLayerContent::Scientific(sci) => {
                            let reference = scope.scientific_owner(desc, slot, &sci.source);
                            (reference, sci.name.clone())
                        }
                    };
                    out.push((reference, name));
                }
            }
            _ => {}
        }
    }
    out
}

pub(crate) fn stale_ref_error(reference: &ElementRef) -> Error {
    Error::Data(
        Diagnostic::new(
            DiagnosticKind::StaleReference {
                reference: Box::new(DiagnosticReference::Element(reference.clone())),
                current: None,
            },
            "element reference is foreign, stale, or no longer bound",
        )
        .with_context(
            ErrorContext::new()
                .with_operation(OperationPhase::Check)
                .with_element(reference.clone()),
        ),
    )
}

pub(crate) fn unknown_key_error(msg: impl Into<String>) -> Error {
    Error::Data(
        Diagnostic::new(DiagnosticKind::UnknownKey { key: None }, msg.into())
            .with_context(ErrorContext::new().with_operation(OperationPhase::Check)),
    )
}

fn check_reference_owner(
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    reference: &ElementRef,
) -> Result<()> {
    if reference.root_id() != root
        || reference.ancestors() != ancestors
        || reference.placement_id() != placement
        || reference.declaring_panel() != declaring_panel
    {
        return Err(stale_ref_error(reference));
    }
    Ok(())
}

/// Resolve a live `ElementRef` against `desc` (verifying root, ancestors, placement, parent, instance, role, side, declaring panel, and panel validity).
pub(crate) fn resolve_ref(
    desc: &PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    reference: &ElementRef,
) -> Result<(ResolvedTarget, ElementRef)> {
    check_reference_owner(root, ancestors, placement, declaring_panel, reference)?;
    let rel_steps = reference
        .panel()
        .steps()
        .strip_prefix(declaring_panel.steps())
        .ok_or_else(|| stale_ref_error(reference))?;
    // An installed component's occurrence was resolved against its enclosing
    // Plot by read_host. The private training host has no facet partition.
    if desc.component_birth().is_none() {
        desc.check_panel(rel_steps)
            .map_err(|_| stale_ref_error(reference))?;
    }

    // Only the training host routes a panel reference to an internal entry.
    // Never interpret a public LayerSlot as a layout address (or vice versa).
    let slot = match (&desc.panel_root, reference.attachment()) {
        (None, super::ElementAttachment::Scientific) => reference.scientific_slot()?,
        (Some(_), super::ElementAttachment::Panel | super::ElementAttachment::Component)
            if desc.component_birth() == reference.component_root() =>
        {
            let entry = desc
                .payload
                .added_layers
                .first()
                .ok_or_else(|| stale_ref_error(reference))?;
            LayerSlot::Added(entry.slot)
        }
        _ => return Err(stale_ref_error(reference)),
    };
    let obs_rev = Some(primary_obs_revision(desc, placement));
    match slot {
        LayerSlot::Primary => {
            if !desc.payload.primary_present {
                return Err(stale_ref_error(reference));
            }
            let domain = desc.line_group_domain();
            if let Some(ElementSelection::Group(key)) = reference.selection() {
                if reference.line_group_domain() != domain.as_deref() {
                    return Err(stale_ref_error(reference)
                        .with_prefix(&format!("stale primary Line group domain for key {key:?}")));
                }
            }
            if reference.parent_id().is_none() {
                if reference.instance() != placement || reference.role() != ElementRole::Layer {
                    return Err(stale_ref_error(reference));
                }
                let canonical = ElementRef::layer(
                    root,
                    ancestors,
                    placement,
                    placement,
                    LayerSlot::Primary,
                    reference.panel(),
                    declaring_panel,
                )
                .with_domain_revision(obs_rev)
                .with_line_domain(domain);
                return Ok((ResolvedTarget::PrimaryRoot, canonical));
            }
            if reference.parent_id() != Some(placement) {
                return Err(stale_ref_error(reference));
            }
            let children = active_primary_children_in(desc, rel_steps);
            for (order, (role, side, ordinal)) in children.into_iter().enumerate() {
                if let Some(id) = desc.payload.primary_child_ids.get(role, side, ordinal) {
                    if id == reference.instance()
                        && role == reference.role()
                        && side == reference.side()
                    {
                        let axis =
                            crate::elements::model::primary_child_axis(desc.kind, role, ordinal);
                        let canonical = ElementRef::child(
                            root,
                            ancestors,
                            placement,
                            placement,
                            id,
                            LayerSlot::Primary,
                            role,
                            side,
                            reference.panel(),
                            declaring_panel,
                            obs_rev,
                        )
                        .with_axis(axis)
                        .with_line_domain(domain);
                        return Ok((
                            ResolvedTarget::PrimaryChild {
                                role,
                                side,
                                instance: id.clone(),
                                order,
                            },
                            canonical,
                        ));
                    }
                }
            }
            Err(stale_ref_error(reference))
        }
        LayerSlot::Added(s) => {
            let root_order = desc
                .payload
                .layer_draw_order
                .iter()
                .position(|&x| x == slot)
                .ok_or_else(|| stale_ref_error(reference))?;
            if let Some(vec_index) = find_point_layer_by_slot(desc, s) {
                let layer = &desc.payload.point_layers[vec_index];
                if reference.parent_id().is_none()
                    && reference.instance() == &layer.identity
                    && reference.role() == ElementRole::Layer
                {
                    let canonical = ElementRef::layer(
                        root,
                        ancestors,
                        placement,
                        &layer.identity,
                        slot,
                        reference.panel(),
                        declaring_panel,
                    )
                    .with_domain_revision(Some(layer.identity.clone()));
                    return Ok((
                        ResolvedTarget::PointLayer {
                            vec_index,
                            slot: s,
                            order: root_order,
                        },
                        canonical,
                    ));
                }
                return Err(stale_ref_error(reference));
            }
            if let Some(vec_index) = find_bar_point_layer_by_slot(desc, s) {
                let layer = &desc.payload.bar_point_layers[vec_index];
                if reference.parent_id().is_none()
                    && reference.instance() == &layer.identity
                    && reference.role() == ElementRole::Layer
                {
                    let canonical = ElementRef::layer(
                        root,
                        ancestors,
                        placement,
                        &layer.identity,
                        slot,
                        reference.panel(),
                        declaring_panel,
                    )
                    .with_domain_revision(Some(layer.identity.clone()));
                    return Ok((
                        ResolvedTarget::BarPointLayer {
                            vec_index,
                            slot: s,
                            order: root_order,
                        },
                        canonical,
                    ));
                }
                return Err(stale_ref_error(reference));
            }
            if let Some(vec_index) = find_authored_layer_by_slot(desc, s) {
                let entry = &desc.payload.added_layers[vec_index];
                match &entry.content {
                    crate::builder::AddedLayerContent::Authored(layer) => {
                        if !desc.has_element_root() && reference.parent_id().is_none() {
                            if reference.instance() == &layer.id
                                && reference.role() == ElementRole::Layer
                            {
                                let canonical = ElementRef::layer(
                                    root,
                                    ancestors,
                                    placement,
                                    &layer.id,
                                    desc.layer_mount(slot),
                                    reference.panel(),
                                    declaring_panel,
                                )
                                .with_domain_revision(Some(layer.id.clone()))
                                .with_authored_layer(desc, Some(layer));
                                if !reference.matches_group_domain(&canonical)
                                    || !reference.matches_row_delegate(&canonical)
                                {
                                    return Err(stale_ref_error(reference));
                                }
                                return Ok((
                                    ResolvedTarget::AuthoredRoot {
                                        vec_index,
                                        slot: s,
                                        order: root_order,
                                    },
                                    canonical,
                                ));
                            }
                            return Err(stale_ref_error(reference));
                        }
                        let path = if let Some(root) = &desc.panel_root {
                            root.readback().index.layer_path(layer, reference)?
                        } else {
                            find_element_path_by_id(&layer.elements, reference.instance())?
                        };
                        if !path.is_empty() {
                            let expected_parent = if path.len() == 1 {
                                &layer.id
                            } else {
                                &element_at_path(layer, &path[..path.len() - 1])
                                    .expect("parent element")
                                    .id
                            };
                            let el = element_at_path(layer, &path).expect("resolved element");
                            let scope = ElementScope {
                                root,
                                ancestors,
                                placement,
                                declaring_panel,
                                active_panel: reference.panel(),
                            };
                            let canonical = scope.authored_element(
                                desc,
                                desc.layer_mount(slot),
                                layer,
                                expected_parent,
                                el,
                            );
                            if reference.same_declaration(&canonical) {
                                let order = *path.last().expect("non-empty path");
                                if !reference.matches_group_domain(&canonical) {
                                    return Err(stale_ref_error(reference));
                                }
                                return Ok((
                                    ResolvedTarget::AuthoredElement {
                                        vec_index,
                                        slot: s,
                                        path,
                                        order,
                                    },
                                    canonical,
                                ));
                            }
                        }
                    }
                    crate::builder::AddedLayerContent::Scientific(sci) => {
                        let sid = &sci.source.identity;
                        let obs_rev = Some(primary_obs_revision(&sci.source, sid));
                        let domain = sci.source.line_group_domain();
                        if matches!(reference.selection(), Some(ElementSelection::Group(_)))
                            && reference.line_group_domain() != domain.as_deref()
                        {
                            return Err(stale_ref_error(reference)
                                .with_prefix("stale installed Line group domain"));
                        }
                        if !desc.has_element_root() && reference.parent_id().is_none() {
                            if reference.instance() == sid && reference.role() == ElementRole::Layer
                            {
                                let canonical = ElementRef::layer(
                                    root,
                                    ancestors,
                                    placement,
                                    sid,
                                    desc.layer_mount(slot),
                                    reference.panel(),
                                    declaring_panel,
                                )
                                .with_domain_revision(obs_rev)
                                .with_line_domain(domain);
                                return Ok((
                                    ResolvedTarget::ScientificRoot {
                                        vec_index,
                                        slot: s,
                                        order: root_order,
                                    },
                                    canonical,
                                ));
                            }
                            return Err(stale_ref_error(reference));
                        }
                        if reference.parent_id() != (!desc.has_element_root()).then_some(sid) {
                            return Err(stale_ref_error(reference));
                        }
                        let children = active_primary_children(&sci.source);
                        for (order, (role, side, ordinal)) in children.into_iter().enumerate() {
                            if let Some(id) = sci
                                .source
                                .payload
                                .primary_child_ids
                                .get(role, side, ordinal)
                            {
                                if id == reference.instance()
                                    && role == reference.role()
                                    && side == reference.side()
                                {
                                    let axis = crate::elements::model::primary_child_axis(
                                        sci.source.kind,
                                        role,
                                        ordinal,
                                    );
                                    let canonical = ElementRef::child(
                                        root,
                                        ancestors,
                                        placement,
                                        sid,
                                        id,
                                        desc.layer_mount(slot),
                                        role,
                                        side,
                                        reference.panel(),
                                        declaring_panel,
                                        obs_rev,
                                    )
                                    .with_axis(axis)
                                    .with_direct_mount(desc.has_element_root())
                                    .with_line_domain(domain);
                                    return Ok((
                                        ResolvedTarget::ScientificChild {
                                            vec_index,
                                            slot: s,
                                            role,
                                            side,
                                            instance: id.clone(),
                                            order,
                                        },
                                        canonical,
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            Err(stale_ref_error(reference))
        }
    }
}

// Resolve reads and dependency checks by installation. Writes go through
// the Placement, never through an added slot on the enclosing Plot.
pub(crate) fn read_host<'a>(
    desc: &'a PlotDescription,
    reference: &ElementRef,
) -> Result<(&'a PlotDescription, Option<usize>)> {
    match reference
        .component_root()
        .and_then(|id| desc.scientific_component(id))
    {
        Some((order, host)) => {
            if reference.is_occurrence_restricted() {
                let declaring = reference.declaring_panel();
                let panel = reference.panel();
                let steps = panel
                    .steps()
                    .strip_prefix(declaring.steps())
                    .ok_or_else(|| stale_ref_error(reference))?;
                if !desc.component_at_panel(desc.component_order_spec()[order], panel, declaring)
                    || desc.check_panel(steps).is_err()
                {
                    return Err(stale_ref_error(reference));
                }
            }
            Ok((host, Some(order)))
        }
        None => Ok((desc, None)),
    }
}

/// Query declarations within one `PlotDescription` (roots or direct children of `query.parent`).
pub(crate) fn query_elements(
    desc: &PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    panel: &PanelPath,
    query: &ElementQuery,
) -> Result<Vec<ElementRef>> {
    let mut candidates: Vec<(ElementRef, Option<String>)> = if let Some(parent) = &query.parent {
        if parent.selection().is_some() {
            return Err(Error::Data(
                "cannot query children of a member-selected reference; call .declaration() first"
                    .into(),
            ));
        }
        let (desc, _) = read_host(desc, parent)?;
        if let Some(tree) =
            local::LocalTree::component(desc, root, ancestors, placement, declaring_panel, parent)?
        {
            return tree.query(query);
        }
        let (target, _) = resolve_ref(desc, root, ancestors, placement, declaring_panel, parent)?;
        let child_panel = parent.panel();
        let scope = ElementScope {
            root,
            ancestors,
            placement,
            declaring_panel,
            active_panel: child_panel,
        };
        let obs_rev = Some(primary_obs_revision(desc, placement));
        match target {
            ResolvedTarget::PrimaryRoot => {
                let rel_steps = child_panel
                    .steps()
                    .strip_prefix(declaring_panel.steps())
                    .unwrap_or(&[]);
                active_primary_children_in(desc, rel_steps)
                    .into_iter()
                    .filter_map(|(role, side, ordinal)| {
                        let id = desc.payload.primary_child_ids.get(role, side, ordinal)?;
                        let axis =
                            crate::elements::model::primary_child_axis(desc.kind, role, ordinal);
                        Some((
                            ElementRef::child(
                                root,
                                ancestors,
                                placement,
                                placement,
                                id,
                                LayerSlot::Primary,
                                role,
                                side,
                                child_panel,
                                declaring_panel,
                                obs_rev.clone(),
                            )
                            .with_axis(axis)
                            .with_line_domain(desc.line_group_domain()),
                            None,
                        ))
                    })
                    .collect()
            }
            ResolvedTarget::AuthoredRoot {
                vec_index, slot, ..
            } => {
                let layer = desc.payload.added_layers[vec_index]
                    .as_authored()
                    .expect("authored layer entry");
                layer
                    .elements
                    .iter()
                    .map(|el| {
                        (
                            scope.authored_element(
                                desc,
                                desc.layer_mount(LayerSlot::Added(slot)),
                                layer,
                                &layer.id,
                                el,
                            ),
                            el.name.clone(),
                        )
                    })
                    .collect()
            }
            ResolvedTarget::ScientificRoot {
                vec_index, slot, ..
            } => {
                let sci = desc.payload.added_layers[vec_index]
                    .as_scientific()
                    .expect("scientific layer entry");
                let sid = &sci.source.identity;
                let srev = Some(primary_obs_revision(&sci.source, sid));
                active_primary_children(&sci.source)
                    .into_iter()
                    .filter_map(|(role, side, ordinal)| {
                        let id = sci
                            .source
                            .payload
                            .primary_child_ids
                            .get(role, side, ordinal)?;
                        let axis = crate::elements::model::primary_child_axis(
                            sci.source.kind,
                            role,
                            ordinal,
                        );
                        Some((
                            ElementRef::child(
                                root,
                                ancestors,
                                placement,
                                sid,
                                id,
                                desc.layer_mount(LayerSlot::Added(slot)),
                                role,
                                side,
                                child_panel,
                                declaring_panel,
                                srev.clone(),
                            )
                            .with_axis(axis)
                            .with_line_domain(sci.source.line_group_domain()),
                            None,
                        ))
                    })
                    .collect()
            }
            ResolvedTarget::AuthoredElement {
                vec_index,
                slot,
                path,
                ..
            } => {
                let layer = desc.payload.added_layers[vec_index]
                    .as_authored()
                    .expect("authored layer entry");
                let el = element_at_path(layer, &path).expect("resolved element");
                match &el.kind {
                    ElementKind::Group { children } => children
                        .iter()
                        .map(|c| {
                            (
                                scope.authored_element(
                                    desc,
                                    desc.layer_mount(LayerSlot::Added(slot)),
                                    layer,
                                    &el.id,
                                    c,
                                ),
                                c.name.clone(),
                            )
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            }
            ResolvedTarget::PrimaryChild { .. }
            | ResolvedTarget::ScientificChild { .. }
            | ResolvedTarget::PointLayer { .. }
            | ResolvedTarget::BarPointLayer { .. } => Vec::new(),
        }
    } else {
        root_layer_refs(desc, root, ancestors, placement, declaring_panel, panel)
    };

    candidates.retain(|(r, name)| query.matches(r, name.as_deref()));
    let mut out = candidates.into_iter().map(|(r, _)| r).collect::<Vec<_>>();
    if query.parent.is_none()
        && query.slot.is_none()
        && (panel == declaring_panel || desc.has_facets())
    {
        let scope = crate::elements::ElementScope {
            root,
            ancestors,
            placement,
            declaring_panel,
            active_panel: panel,
        };
        for &entry in desc.component_order_spec() {
            crate::operation::check()?;
            if !desc.component_at_panel(entry, panel, declaring_panel) {
                continue;
            }
            if let crate::builder::description::ComponentOrder::Placement(index) = entry {
                if let Some(host) = desc.floating_components_spec()[index]
                    .placement
                    .scientific_host()
                {
                    for (reference, name) in
                        root_layer_refs(host, root, ancestors, placement, declaring_panel, panel)
                    {
                        if query.matches(&reference, name.as_deref()) {
                            crate::layout::fit::reserve_growth(
                                &mut out,
                                1,
                                "Plot scientific component roots",
                            )?;
                            out.push(reference);
                        }
                    }
                    continue;
                }
            }
            let Some(source) = desc.component_source(entry) else {
                continue;
            };
            let el = source.root();
            let reference = scope.element(source.mount.clone(), None, el);
            if query.matches(&reference, el.name.as_deref()) {
                crate::layout::fit::reserve_growth(&mut out, 1, "Plot Element component roots")?;
                out.push(reference);
            }
        }
    }
    Ok(out)
}

impl ElementQuery {
    pub(crate) fn matches(&self, reference: &ElementRef, name: Option<&str>) -> bool {
        self.slot.is_none_or(|s| reference.layer_slot() == Some(s))
            && self.name.as_deref().is_none_or(|n| name == Some(n))
            && self.role.is_none_or(|role| reference.role() == role)
            && self.side.is_none_or(|side| reference.side() == Some(side))
            && self
                .axis
                .as_ref()
                .is_none_or(|axis| reference.axis() == Some(axis))
    }
}

// ── Local property assembly (`ElementProperties`) ────────────────────────────

const fn alpha_target_for_field(field: ElementEditField) -> Option<AlphaTarget> {
    match field {
        ElementEditField::PointAlpha => Some(AlphaTarget::Point),
        ElementEditField::LineAlpha => Some(AlphaTarget::Line),
        ElementEditField::FillAlpha => Some(AlphaTarget::Fill),
        _ => None,
    }
}

fn count_authored_kind(elements: &[Element], is_match: fn(&ElementKind) -> bool) -> usize {
    authored_declarations(elements)
        .filter(|el| is_match(&el.kind))
        .count()
}

fn is_authored_point_kind(kind: &ElementKind) -> bool {
    matches!(kind, ElementKind::Point { .. })
}

fn is_authored_line_kind(kind: &ElementKind) -> bool {
    matches!(kind, ElementKind::Line { .. })
}

pub(crate) fn is_unique_authored_point_owner(layer: &AuthoredLayer, el: &Element) -> bool {
    is_authored_point_kind(&el.kind)
        && count_authored_kind(&layer.elements, is_authored_point_kind) == 1
}

pub(crate) fn is_unique_authored_line_owner(layer: &AuthoredLayer, el: &Element) -> bool {
    is_authored_line_kind(&el.kind)
        && count_authored_kind(&layer.elements, is_authored_line_kind) == 1
}

fn overlay_element_direct_fields(rec: &mut LocalEditRecord, el: &Element) {
    rec.visible = el.visible;
    rec.transform.clone_from(&el.transform);
    rec.placement_anchor = el.anchor;
    rec.placement_offset = el.offset;
    rec.clip.clone_from(&el.clip);
    rec.opacity = el.opacity;
    rec.blend = el.blend;
    rec.isolation = el.isolation;
    rec.path_effects = (!el.path_effects.is_empty()).then(|| el.path_effects.clone());
    rec.fill.clone_from(&el.fill);
    rec.fill_rule = el.fill_rule;
    rec.stroke.clone_from(&el.stroke);
    if let Some(guide) = el.get_guide() {
        if guide.is_band() {
            if matches!(el.fill, StyleOverride::Inherited) {
                rec.fill_alpha = rec
                    .fill_alpha
                    .take()
                    .or_else(|| guide.get_alpha().and_then(|a| AlphaEncoding::fixed(a).ok()));
                rec.fill_color = rec.fill_color.take().or_else(|| {
                    guide
                        .get_fill()
                        .or_else(|| guide.get_color())
                        .map(ColorChannel::fixed)
                });
            }
            if matches!(el.stroke, StyleOverride::Inherited)
                && matches!(rec.outline, StyleOverride::Inherited)
            {
                rec.edge_color = rec
                    .edge_color
                    .take()
                    .or_else(|| guide.get_color().map(ColorChannel::fixed));
                rec.edge_width = rec.edge_width.or_else(|| guide.get_width().map(f64::from));
            }
        } else if matches!(el.stroke, StyleOverride::Inherited) {
            rec.line_alpha = rec
                .line_alpha
                .take()
                .or_else(|| guide.get_alpha().and_then(|a| AlphaEncoding::fixed(a).ok()));
            rec.line_color = rec
                .line_color
                .take()
                .or_else(|| guide.get_color().map(ColorChannel::fixed));
            rec.line_width = rec.line_width.or_else(|| guide.get_width().map(f64::from));
            rec.line_pattern = rec.line_pattern.take().or_else(|| guide.get_pattern());
        }
    }
    rec.point_shape.clone_from(&el.point_shape);
    rec.point_size = el.point_radius;
    rec.point_outline.clone_from(&el.point_outline);
    if let Some(spec) = el.get_bracket() {
        rec.bracket_depth_px = spec.bracket_depth_px;
        rec.bracket_offset_px = spec.bracket_offset_px;
    }
    rec.arrow = el.arrow;
    if let Some(text) = el.kind.declared_text() {
        rec.text = text.provided().cloned();
        rec.text_style = text.get_style().cloned();
        rec.text_layout = text.get_layout().cloned();
    } else {
        rec.rotation = el.rotation;
    }
}

fn authored_element_record(
    layer: &AuthoredLayer,
    cache: Option<&super::reference::PanelReadback>,
    el: &Element,
    override_rec: Option<&LocalEditRecord>,
) -> LocalEditRecord {
    let mut rec = override_rec.cloned().unwrap_or_default();
    overlay_element_direct_fields(&mut rec, el);
    match &el.kind {
        ElementKind::Point { .. } => {
            let unique = || is_unique_authored_point_owner(layer, el);
            if cache.map_or_else(unique, |c| *c.unique_point.get_or_init(unique)) {
                rec.point_color = layer.point_color.clone().or_else(|| match &el.fill {
                    StyleOverride::Set(Paint::Solid(c)) => Some(ColorChannel::Fixed(*c)),
                    _ => None,
                });
                if let Some((vals, sc)) = &layer.point_size {
                    rec.point_size = None;
                    rec.point_size_mapped = Some((vals.clone(), sc.clone()));
                } else {
                    rec.point_size = el.point_radius;
                    rec.point_size_mapped = None;
                }
            } else {
                rec.point_color = match &el.fill {
                    StyleOverride::Set(Paint::Solid(c)) => Some(ColorChannel::Fixed(*c)),
                    _ => None,
                };
                rec.point_size = el.point_radius;
                rec.point_size_mapped = None;
            }
        }
        ElementKind::Markers { .. } => {
            rec.point_color = match &el.fill {
                StyleOverride::Set(Paint::Solid(c)) => Some(ColorChannel::Fixed(*c)),
                _ => None,
            };
            rec.point_size = el.point_radius;
            rec.point_size_mapped = None;
        }
        ElementKind::Line { .. } => {
            let unique = || is_unique_authored_line_owner(layer, el);
            if cache.map_or_else(unique, |c| *c.unique_line.get_or_init(unique)) {
                if let Some((vals, sc)) = &layer.line_width {
                    rec.line_width = None;
                    rec.line_width_mapped = Some((vals.clone(), sc.clone()));
                } else {
                    rec.line_width_mapped = None;
                }
            } else {
                rec.line_width_mapped = None;
            }
        }
        _ => {}
    }
    rec
}

pub(crate) fn authored_fields(el: &Element) -> Vec<ElementEditField> {
    let mut fields = editable_fields_for_role(el.role());
    if el.get_connector().is_some() {
        fields.retain(|f| *f != ElementEditField::Transform);
        fields.push(ElementEditField::Arrow);
    }
    if let Some(guide) = el.get_guide() {
        if guide.is_scale_bar() {
            fields.retain(|f| *f != ElementEditField::Transform);
        } else {
            fields.push(ElementEditField::PlacementOffset);
        }
        if !guide.is_band() {
            fields.push(ElementEditField::LineAlpha);
        }
    }
    if path_text::contains_dependency(el) {
        fields.retain(|f| !path_text::placement_field(*f));
    } else if el.get_at().is_some() {
        fields.retain(|f| {
            !matches!(
                f,
                ElementEditField::Transform | ElementEditField::PlacementAnchor
            )
        });
    }
    fields
}

fn authored_element_properties(
    desc: &PlotDescription,
    layer: &AuthoredLayer,
    el: &Element,
    override_rec: Option<&LocalEditRecord>,
) -> ElementProperties {
    let role = el.role();
    let cache = desc.panel_root.as_ref().map(super::PanelRoot::readback);
    ElementProperties {
        label: format!("element role '{}'", role.as_str()),
        supported: authored_fields(el),
        ambiguous: HashMap::new(),
        record: authored_element_record(layer, cache, el, override_rec),
    }
}

// A selection reads only its own directives, never inherited declaration values.
fn selected_element_properties(el: &Element) -> ElementProperties {
    ElementProperties {
        label: format!("element role '{}'", el.role().as_str()),
        supported: authored_fields(el),
        ambiguous: HashMap::new(),
        record: LocalEditRecord::default(),
    }
}

pub(crate) fn element_own_properties(
    el: &Element,
    override_rec: Option<&LocalEditRecord>,
) -> ElementProperties {
    ElementProperties {
        label: format!("element role '{}'", el.role().as_str()),
        supported: authored_fields(el),
        ambiguous: HashMap::new(),
        record: direct_record(el, override_rec),
    }
}

pub(crate) fn direct_record(
    el: &Element,
    override_rec: Option<&LocalEditRecord>,
) -> LocalEditRecord {
    let mut rec = override_rec.cloned().unwrap_or_default();
    overlay_element_direct_fields(&mut rec, el);
    if matches!(
        el.kind,
        ElementKind::Point { .. } | ElementKind::Markers { .. }
    ) {
        if let StyleOverride::Set(Paint::Solid(c)) = &el.fill {
            rec.point_color = Some(ColorChannel::Fixed(*c));
        }
    }
    rec
}

fn primary_child_record(
    desc: &PlotDescription,
    role: ElementRole,
    side: Option<ElementSide>,
    instance: &InstanceId,
) -> LocalEditRecord {
    let p = &desc.payload;
    let mut rec = p
        .element_overrides
        .get(&OverrideKey {
            instance: instance.clone(),
            occurrence: None,
            selection: None,
        })
        .cloned()
        .unwrap_or_default();

    // Authoritative native alpha channels for single-role owners.
    if desc.alpha_role_ownership(AlphaTarget::Point) == AlphaRoleOwnership::SingleRole(role) {
        let enc = p.alpha.get(AlphaTarget::Point);
        rec.point_alpha = (!enc.is_theme()).then(|| enc.clone());
    }
    if desc.alpha_role_ownership(AlphaTarget::Line) == AlphaRoleOwnership::SingleRole(role)
        && !(desc.kind == PlotKind::PartialDependence
            && p.primary_child_ids.get(role, side, 1) == Some(instance))
    {
        let enc = p.alpha.get(AlphaTarget::Line);
        rec.line_alpha = (!enc.is_theme()).then(|| enc.clone());
    }
    if desc.alpha_role_ownership(AlphaTarget::Fill) == AlphaRoleOwnership::SingleRole(role) {
        let enc = p.alpha.get(AlphaTarget::Fill);
        rec.fill_alpha = (!enc.is_theme()).then(|| enc.clone());
    }

    if role == ElementRole::DataLabel {
        if let Some(labels) = &p.point_labels {
            apply_label_defaults(&mut rec, &labels.options);
        }
    }

    if role == ElementRole::Line && rec.line_color.is_none() {
        rec.line_color = p.path_color.as_ref().map(|input| input.channel().clone());
    }
    // Authoritative Scatter point channels and sole-child path effects.
    if matches!(desc.kind, PlotKind::Scatter | PlotKind::Strip) && role == ElementRole::Point {
        rec.point_color.clone_from(&p.point_color);
        match &p.point_size {
            None => {
                rec.point_size = None;
                rec.point_size_mapped = None;
            }
            Some(PointSizeDeclaration::Fixed(r)) => {
                rec.point_size = Some(*r);
                rec.point_size_mapped = None;
            }
            Some(PointSizeDeclaration::Mapped(vals, sc)) => {
                rec.point_size = None;
                rec.point_size_mapped = Some((vals.clone(), sc.clone()));
            }
        }
        rec.path_effects =
            (!p.primary_path_effects.is_empty()).then(|| p.primary_path_effects.clone());
    }

    // Authoritative Beeswarm non-numeric fixed point_color.
    if desc.kind == PlotKind::Beeswarm && role == ElementRole::Point {
        if let PlotInput::Beeswarm { color, .. } = p.input.as_ref() {
            rec.point_color = match color {
                Some(crate::scales::ColorSource::Fixed(c)) => Some(ColorChannel::Fixed(*c)),
                None | Some(crate::scales::ColorSource::Numeric(_)) => None,
            };
        }
    }

    // Authoritative Dumbbell constructor-owned endpoint colors.
    if desc.kind == PlotKind::Dumbbell && role == ElementRole::Endpoint {
        if let PlotInput::Dumbbell { endpoints, .. } = p.input.as_ref() {
            match side {
                Some(ElementSide::Left) => {
                    rec.point_color = Some(ColorChannel::Fixed(endpoints.left_color()));
                }
                Some(ElementSide::Right) => {
                    rec.point_color = Some(ColorChannel::Fixed(endpoints.right_color()));
                }
                _ => {}
            }
        }
    }

    // Authoritative single-point role shape and outline (preserving local edge subfields).
    if primary_single_point_role(desc.kind, desc.raw_overlay) == Some(role) {
        rec.point_shape.clone_from(&p.point_shape_override);
        rec.point_outline = if !matches!(p.point_outline_stroke, StyleOverride::Inherited) {
            p.point_outline_stroke.clone()
        } else if !p.point_outline_visible {
            StyleOverride::Disabled
        } else {
            StyleOverride::Inherited
        };
    }

    // Authoritative Line line_width channel.
    if desc.kind == PlotKind::Line && role == ElementRole::Line {
        match &p.line_width {
            None => {
                rec.line_width = None;
                rec.line_width_mapped = None;
            }
            Some(LineWidthDeclaration::Fixed(w)) => {
                rec.line_width = Some(*w);
                rec.line_width_mapped = None;
            }
            Some(LineWidthDeclaration::Mapped(vals, sc)) => {
                rec.line_width = None;
                rec.line_width_mapped = Some((vals.clone(), sc.clone()));
            }
        }
    }

    // Authoritative Significance mark style.
    if role == ElementRole::Significance {
        rec.significance_mark_style = desc.significance_mark_style;
    }

    rec
}

struct PrimaryRootFieldPlan {
    children_meta: Vec<(ElementRole, Option<ElementSide>, usize)>,
    supported: Vec<ElementEditField>,
    ambiguous: HashMap<ElementEditField, Vec<ElementRole>>,
    delegates: HashMap<ElementEditField, usize>,
    joint_alpha: Vec<ElementEditField>,
}

fn primary_root_field_plan(desc: &PlotDescription) -> PrimaryRootFieldPlan {
    use ElementEditField as F;
    let own = editable_fields_for_role(ElementRole::Layer);
    let children_meta = active_primary_children(desc);
    let child_fields: Vec<(ElementRole, Vec<ElementEditField>)> = children_meta
        .iter()
        .map(|&(r, _, _)| (r, editable_fields_for_primary_role(desc, r, false)))
        .collect();
    let (mut supported, mut ambiguous, mut delegates) =
        aggregate_container_fields(&own, &child_fields);
    let mut joint_alpha = Vec::new();
    for (target, field) in [
        (AlphaTarget::Point, F::PointAlpha),
        (AlphaTarget::Line, F::LineAlpha),
        (AlphaTarget::Fill, F::FillAlpha),
    ] {
        if desc.alpha_role_ownership(target) == AlphaRoleOwnership::JointRoot
            && child_fields.iter().any(|(_, fs)| fs.contains(&field))
        {
            ambiguous.remove(&field);
            delegates.remove(&field);
            if !supported.contains(&field) {
                supported.push(field);
            }
            joint_alpha.push(field);
        }
    }
    sort_fields(&mut supported);
    PrimaryRootFieldPlan {
        children_meta,
        supported,
        ambiguous,
        delegates,
        joint_alpha,
    }
}

fn aggregate_container_fields(
    own_fields: &[ElementEditField],
    children: &[(ElementRole, Vec<ElementEditField>)],
) -> (
    Vec<ElementEditField>,
    HashMap<ElementEditField, Vec<ElementRole>>,
    HashMap<ElementEditField, usize>,
) {
    let mut field_owners: HashMap<ElementEditField, Vec<(usize, ElementRole)>> = HashMap::new();
    for (idx, (role, fields)) in children.iter().enumerate() {
        for &f in fields {
            if own_fields.contains(&f) {
                continue;
            }
            field_owners.entry(f).or_default().push((idx, *role));
        }
    }
    let mut supported: Vec<ElementEditField> = own_fields.to_vec();
    let mut ambiguous: HashMap<ElementEditField, Vec<ElementRole>> = HashMap::new();
    let mut unique_delegate: HashMap<ElementEditField, usize> = HashMap::new();
    for (field, owners) in field_owners {
        if owners.len() == 1 {
            supported.push(field);
            unique_delegate.insert(field, owners[0].0);
        } else {
            let roles = owners.into_iter().map(|(_, r)| r).collect();
            ambiguous.insert(field, roles);
        }
    }
    sort_fields(&mut supported);
    (supported, ambiguous, unique_delegate)
}

fn copy_field(dst: &mut LocalEditRecord, src: &LocalEditRecord, field: ElementEditField) {
    use ElementEditField as F;
    match field {
        F::PointColor => dst.point_color.clone_from(&src.point_color),
        F::PointSize => {
            dst.point_size = src.point_size;
            dst.point_size_mapped.clone_from(&src.point_size_mapped);
        }
        F::PointShape => dst.point_shape.clone_from(&src.point_shape),
        F::PointAlpha => dst.point_alpha.clone_from(&src.point_alpha),
        F::PointOutline => dst.point_outline.clone_from(&src.point_outline),
        F::Stroke => dst.stroke.clone_from(&src.stroke),
        F::LineColor => dst.line_color.clone_from(&src.line_color),
        F::LineWidth => {
            dst.line_width = src.line_width;
            dst.line_width_mapped.clone_from(&src.line_width_mapped);
        }
        F::LinePattern => dst.line_pattern.clone_from(&src.line_pattern),
        F::LineAlpha => dst.line_alpha.clone_from(&src.line_alpha),
        F::Fill => dst.fill.clone_from(&src.fill),
        F::FillColor => dst.fill_color.clone_from(&src.fill_color),
        F::FillPattern => dst.fill_pattern.clone_from(&src.fill_pattern),
        F::FillAlpha => dst.fill_alpha.clone_from(&src.fill_alpha),
        F::Outline => dst.outline.clone_from(&src.outline),
        F::EdgeColor => dst.edge_color.clone_from(&src.edge_color),
        F::EdgeWidth => dst.edge_width = src.edge_width,
        F::EdgeAlpha => dst.edge_alpha.clone_from(&src.edge_alpha),
        F::TextColor => dst.text_color.clone_from(&src.text_color),
        F::TextAlpha => dst.text_alpha.clone_from(&src.text_alpha),
        F::FontSize => dst.font_size = src.font_size,
        F::Rotation => dst.rotation = src.rotation,
        F::HatchSpacing => dst.hatch_spacing = src.hatch_spacing,
        F::Visible => dst.visible = src.visible,
        F::LineCap => dst.line_cap = src.line_cap,
        F::LineJoin => dst.line_join = src.line_join,
        F::MiterLimit => dst.miter_limit = src.miter_limit,
        F::FillRule => dst.fill_rule = src.fill_rule,
        F::PathEffects => dst.path_effects.clone_from(&src.path_effects),
        F::Opacity => dst.opacity = src.opacity,
        F::Blend => dst.blend = src.blend,
        F::Isolation => dst.isolation = src.isolation,
        F::TextStyle => dst.text_style.clone_from(&src.text_style),
        F::Family => dst.family.clone_from(&src.family),
        F::Weight => dst.weight = src.weight,
        F::LineHeight => dst.line_height = src.line_height,
        F::TextLayout => dst.text_layout.clone_from(&src.text_layout),
        F::PointLayerColor => dst.point_layer_color = src.point_layer_color,
        F::PointLayerRadius => dst.point_layer_radius = src.point_layer_radius,
        F::PointLayerAlpha => dst.point_layer_alpha = src.point_layer_alpha,
        F::SignificanceMarkStyle => dst
            .significance_mark_style
            .clone_from(&src.significance_mark_style),
        F::BarWidth => dst.bar_width = src.bar_width,
        F::BodyWidth => dst.body_width = src.body_width,
        F::Arrow => dst.arrow = src.arrow,
        F::BracketDepthPx => dst.bracket_depth_px = src.bracket_depth_px,
        F::BracketOffsetPx => dst.bracket_offset_px = src.bracket_offset_px,
        F::Text => dst.text.clone_from(&src.text),
        F::TextAnchor => dst.text_anchor = src.text_anchor,
        F::TextOffset => dst.text_offset = src.text_offset,
        F::Transform => dst.transform.clone_from(&src.transform),
        F::PlacementAnchor => dst.placement_anchor = src.placement_anchor,
        F::PlacementOffset => dst.placement_offset = src.placement_offset,
        F::Clip => dst.clip.clone_from(&src.clip),
    }
}

fn apply_label_defaults(rec: &mut LocalEditRecord, options: &super::PointLabels) {
    if rec.text_style.is_none() && rec.text_color.is_none() {
        rec.text_color = options.get_color().map(ColorChannel::Fixed);
    }
    if rec.text_alpha.is_none() {
        rec.text_alpha = options
            .get_alpha()
            .map(|a| AlphaEncoding::fixed(a).expect("checked label alpha"));
    }
    if rec.text_layout.is_none() {
        rec.text_layout = options.get_layout().cloned();
    }
}

pub(crate) fn point_layer_fields(layer: &PointLayer, scoped: bool) -> Vec<ElementEditField> {
    use ElementEditField as F;
    let mut supported = vec![F::Visible];
    if !scoped {
        supported.extend([F::PointLayerColor, F::PointLayerRadius, F::PointLayerAlpha]);
    }
    if !scoped || layer.get_point_labels().is_some() {
        supported.push(F::TextLayout);
    }
    if layer.get_point_labels().is_some() {
        supported.extend([
            F::Text,
            F::TextStyle,
            F::TextColor,
            F::TextAlpha,
            F::FontSize,
            F::Family,
            F::Weight,
            F::LineHeight,
            F::Rotation,
            F::TextAnchor,
            F::TextOffset,
        ]);
    }
    sort_fields(&mut supported);
    supported
}

fn point_layer_properties(layer: &PointLayer, ov: Option<&LocalEditRecord>) -> ElementProperties {
    let mut rec = ov.cloned().unwrap_or_default();
    rec.point_layer_color = layer.color;
    rec.point_layer_radius = layer.radius;
    rec.point_layer_alpha = layer.alpha;
    if let Some(options) = layer.get_point_labels() {
        apply_label_defaults(&mut rec, options);
    }
    if rec.text_layout.is_none() {
        rec.text_layout.clone_from(&layer.label_layout);
    }
    ElementProperties {
        label: "point layer".to_string(),
        supported: point_layer_fields(layer, false),
        ambiguous: HashMap::new(),
        record: rec,
    }
}

pub(crate) fn bar_point_layer_fields(scoped: bool) -> Vec<ElementEditField> {
    use ElementEditField as F;
    let mut supported = vec![F::Visible];
    if !scoped {
        supported.extend([F::PointLayerColor, F::PointLayerRadius]);
    }
    sort_fields(&mut supported);
    supported
}

fn bar_point_layer_properties(
    layer: &BarPointLayer,
    ov: Option<&LocalEditRecord>,
) -> ElementProperties {
    let mut rec = ov.cloned().unwrap_or_default();
    rec.point_layer_color = layer.color;
    rec.point_layer_radius = layer.radius;
    let supported = bar_point_layer_fields(false);
    ElementProperties {
        label: "bar point layer".to_string(),
        supported,
        ambiguous: HashMap::new(),
        record: rec,
    }
}

fn primary_root_properties(desc: &PlotDescription, placement: &InstanceId) -> ElementProperties {
    let plan = primary_root_field_plan(desc);
    let mut rec = desc
        .payload
        .element_overrides
        .get(&OverrideKey {
            instance: placement.clone(),
            occurrence: None,
            selection: None,
        })
        .cloned()
        .unwrap_or_default();
    rec.visible = desc.primary_visible_override();
    rec.path_effects = (!desc.payload.primary_path_effects.is_empty())
        .then(|| desc.payload.primary_path_effects.clone());
    for field in &plan.joint_alpha {
        if let Some(target) = alpha_target_for_field(*field) {
            let enc = desc.payload.alpha.get(target);
            let val = (!enc.is_theme()).then(|| enc.clone());
            match target {
                AlphaTarget::Point => rec.point_alpha = val,
                AlphaTarget::Line => rec.line_alpha = val,
                AlphaTarget::Fill => rec.fill_alpha = val,
            }
        }
    }
    let child_records: Vec<LocalEditRecord> = plan
        .children_meta
        .iter()
        .map(|&(r, s, o)| {
            desc.payload
                .primary_child_ids
                .get(r, s, o)
                .map(|id| primary_child_record(desc, r, s, id))
                .unwrap_or_default()
        })
        .collect();
    for (field, idx) in plan.delegates {
        copy_field(&mut rec, &child_records[idx], field);
    }
    ElementProperties {
        label: format!("primary layer ({:?})", desc.kind),
        supported: plan.supported,
        ambiguous: plan.ambiguous,
        record: rec,
    }
}

/// A referenced label inside a visual group is still a real text owner.
/// Count competing texts across groups, but do not delegate arbitrary nested
/// geometry or the group's own placement/compositing fields to the layer.
struct AuthoredFieldPlan<'a> {
    supported: Vec<ElementEditField>,
    ambiguous: HashMap<ElementEditField, Vec<ElementRole>>,
    delegates: HashMap<ElementEditField, &'a Element>,
}

fn authored_field_plan(layer: &AuthoredLayer) -> AuthoredFieldPlan<'_> {
    let mut own = editable_fields_for_role(ElementRole::Layer);
    if layer.panel_annotation().is_some() {
        // One semantic position: delegate the terminal offset to its text leaf.
        own.retain(|f| {
            !matches!(
                f,
                ElementEditField::Transform
                    | ElementEditField::PlacementAnchor
                    | ElementEditField::PlacementOffset
            )
        });
    }
    let mut candidates: Vec<_> = layer.elements.iter().collect();
    let live = path_text::has_reference(layer);
    if live {
        for el in &layer.elements {
            if let ElementKind::Group { children } = &el.kind {
                candidates.extend(
                    authored_declarations(children).filter(|c| c.kind.declared_text().is_some()),
                );
            }
        }
    }
    let fields: Vec<_> = candidates
        .iter()
        .map(|el| (el.role(), authored_fields(el)))
        .collect();
    let (mut supported, ambiguous, indices) = aggregate_container_fields(&own, &fields);
    if live {
        supported.retain(|f| !path_text::placement_field(*f));
    }
    let delegates = indices
        .into_iter()
        .map(|(field, i)| (field, candidates[i]))
        .collect();
    AuthoredFieldPlan {
        supported,
        ambiguous,
        delegates,
    }
}

/// A panel-local text edit through an authored layer belongs to the
/// same leaf as an unscoped edit. Keep visual fields on the layer and
/// group selections at their original layer/leaf addresses.
fn scoped_label_fields(
    desc: &PlotDescription,
    target: &ResolvedTarget,
    key: &OverrideKey,
) -> HashMap<ElementEditField, InstanceId> {
    if let ResolvedTarget::AuthoredRoot { vec_index, .. } = target {
        let layer = desc.payload.added_layers[*vec_index]
            .as_authored()
            .expect("authored layer");
        if key.occurrence.is_some() && key.selection.is_none() && path_text::has_reference(layer) {
            return authored_field_plan(layer)
                .delegates
                .into_iter()
                .filter(|(_, el)| path_text::dependency(el).is_some())
                .map(|(field, el)| (field, el.id.clone()))
                .collect();
        }
    }
    HashMap::new()
}

fn authored_root_properties(
    layer: &AuthoredLayer,
    overrides: Option<&HashMap<OverrideKey, LocalEditRecord>>,
) -> ElementProperties {
    let AuthoredFieldPlan {
        supported,
        ambiguous,
        delegates,
    } = authored_field_plan(layer);
    let mut rec = overrides
        .and_then(|map| {
            map.get(&OverrideKey {
                instance: layer.id.clone(),
                occurrence: None,
                selection: None,
            })
        })
        .cloned()
        .unwrap_or_default();
    rec.visible = if layer.visible {
        rec.visible
    } else {
        Some(false)
    };
    rec.transform.clone_from(&layer.transform);
    rec.clip = Some(layer.clip.clone());
    rec.point_color.clone_from(&layer.point_color);
    if let Some((vals, sc)) = &layer.point_size {
        rec.point_size_mapped = Some((vals.clone(), sc.clone()));
    }
    if let Some((vals, sc)) = &layer.line_width {
        rec.line_width_mapped = Some((vals.clone(), sc.clone()));
    }
    for (field, el) in delegates {
        let child_ov = overrides.and_then(|map| {
            map.get(&OverrideKey {
                instance: el.id.clone(),
                occurrence: None,
                selection: None,
            })
        });
        let child_rec =
            authored_element_record(layer, None, el, child_ov.or_else(|| el.local_record()));
        if field == ElementEditField::PointColor && child_rec.point_color.is_none() {
            continue;
        }
        if field == ElementEditField::PointSize
            && child_rec.point_size.is_none()
            && child_rec.point_size_mapped.is_none()
        {
            continue;
        }
        if field == ElementEditField::LineWidth
            && child_rec.line_width.is_none()
            && child_rec.line_width_mapped.is_none()
        {
            continue;
        }
        copy_field(&mut rec, &child_rec, field);
    }
    ElementProperties {
        label: "authored layer".to_string(),
        supported,
        ambiguous,
        record: rec,
    }
}

pub(crate) fn layer_properties(layer: &Layer) -> ElementProperties {
    match &layer.declaration {
        LayerDeclaration::Primary(desc, ..) => {
            primary_root_properties(desc, layer.reference.placement_id())
        }
        LayerDeclaration::Points(snapshot) => {
            point_layer_properties(&snapshot.layer, snapshot.shared())
        }
        LayerDeclaration::BarPoints(snapshot) => {
            bar_point_layer_properties(&snapshot.layer, snapshot.shared())
        }
        LayerDeclaration::Authored(al) => authored_root_properties(al, None),
    }
}

// ── Selection validation ─────────────────────────────────────────────────────

fn validate_group_key(keys: &[GroupKey], key: &GroupKey) -> Result<()> {
    if !keys.contains(key) {
        return Err(unknown_key_error(format!(
            "unknown group key {key:?} on target declaration"
        )));
    }
    Ok(())
}

fn repeated_groups(
    desc: &PlotDescription,
    target: &ResolvedTarget,
) -> Option<(Vec<GroupDimensionRef>, Vec<GroupKey>)> {
    let label = match target {
        ResolvedTarget::AuthoredRoot { vec_index, .. } => {
            path_text::label(desc.payload.added_layers[*vec_index].as_authored()?)?
        }
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => element_at_path(desc.payload.added_layers[*vec_index].as_authored()?, path)?,
        _ => return None,
    };
    if let Some(source) = path_text::line_source(desc, label) {
        return Some(primary_group_keys(source));
    }
    let path = path_text::native_line(desc, label)?;
    Some(polyline::groups(path.layer, Some(path.leaf)))
}

fn interval_tracks<'a>(
    desc: &'a PlotDescription,
    target: &ResolvedTarget,
) -> Option<(&'a AuthoredLayer, &'a [f64])> {
    let (layer, element) = match target {
        ResolvedTarget::AuthoredRoot { vec_index, .. } => {
            let layer = desc.payload.added_layers[*vec_index].as_authored()?;
            (layer, None)
        }
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => {
            let layer = desc.payload.added_layers[*vec_index].as_authored()?;
            (layer, Some(element_at_path(layer, path)?))
        }
        _ => return None,
    };
    let crate::stats::DisplayInterval::Levels(spec) = layer.stat.as_ref()?.get_interval()? else {
        return None;
    };
    let band = |el: &Element| {
        matches!(el.kind, crate::elements::ElementKind::Ribbon { .. }) && el.uses_intervals()
    };
    element
        .map_or_else(|| layer.elements.iter().any(band), band)
        .then_some((layer, spec.levels()))
}

pub(crate) fn validate_selection(
    desc: &PlotDescription,
    placement: &InstanceId,
    target: &ResolvedTarget,
    reference: &ElementRef,
) -> Result<()> {
    let Some(sel) = reference.selection() else {
        return Ok(());
    };
    reference.check_record_domain()?;
    if let ElementSelection::Member(key) = sel {
        if let Some((layer, levels)) = interval_tracks(desc, target) {
            if !matches!(key.value(),crate::elements::MemberKeyValue::Level(RawKey::Float(p)) if levels.contains(p))
            {
                return Err(unknown_key_error("select an actual interval level"));
            }
            let groups = layer.authored_group_keys().1;
            return match key.group_key() {
                Some(group) => validate_group_key(&groups, group),
                None if groups.is_empty() => Ok(()),
                None => Err(unknown_key_error(
                    "qualify the interval level with the actual group key",
                )),
            };
        }
    }
    if let Some((layer, el)) = record::owner(desc, target) {
        if !matches!(sel, ElementSelection::Group(_)) {
            return record::selected(layer, el, reference).map(|_| ());
        }
    }
    if let Some((layer, line)) = polyline::owner(desc, target) {
        let ElementSelection::Group(key) = sel else {
            return Err(Error::Data(
                "a native polyline is a collective; select its original connection group".into(),
            ));
        };
        return validate_group_key(&polyline::groups(layer, line).1, key);
    }
    if reference.is_repeated_label() {
        let ElementSelection::Group(key) = sel else {
            return Err(Error::Data(
                "repeated pathtext accepts only an original connection group, not a row or member"
                    .into(),
            ));
        };
        let (_, keys) = repeated_groups(desc, target).ok_or_else(|| stale_ref_error(reference))?;
        return validate_group_key(&keys, key);
    }
    let (source_rows, row_count, expected_rev, group_keys, member_kinds) = match target {
        ResolvedTarget::PrimaryRoot => (
            desc.source_row_map(),
            desc.row_count(),
            primary_obs_revision(desc, placement),
            primary_group_keys(desc).1,
            vec![MemberKind::Index],
        ),
        ResolvedTarget::PrimaryChild { role, instance, .. } => (
            desc.source_row_map(),
            desc.row_count(),
            primary_obs_revision(desc, placement),
            primary_child_groups(desc, *role, instance).1,
            member_kinds_for_primary(desc, *role),
        ),
        ResolvedTarget::PointLayer { vec_index, .. } => {
            let l = &desc.payload.point_layers[*vec_index];
            (
                None,
                l.x_values().len(),
                l.identity.clone(),
                Vec::new(),
                vec![MemberKind::Index],
            )
        }
        ResolvedTarget::BarPointLayer { vec_index, .. } => {
            let l = &desc.payload.bar_point_layers[*vec_index];
            let (_, gk) = collect_group_keys(None, None, l.series_values());
            (
                None,
                l.values().len(),
                l.identity.clone(),
                gk,
                vec![MemberKind::Index],
            )
        }
        ResolvedTarget::AuthoredRoot { vec_index, .. } => {
            let l = desc.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer entry");
            let (_, gk) = l.authored_group_keys();
            let sr = l
                .source_rows
                .as_ref()
                .or_else(|| l.single_markers().and_then(|(_, _, msr)| msr));
            (
                sr,
                l.row_count().unwrap_or(0),
                l.id.clone(),
                gk,
                vec![MemberKind::Index, MemberKind::Path, MemberKind::Segment],
            )
        }
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => {
            let l = desc.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer entry");
            let (_, gk) = l.authored_group_keys();
            let marker = l.markers_at_path(path);
            let sr = marker
                .and_then(|(_, _, msr)| msr)
                .or(l.source_rows.as_ref());
            let count = marker
                .map(|(x, _, _)| x.len())
                .or_else(|| l.row_count())
                .unwrap_or(0);
            (
                sr,
                count,
                l.id.clone(),
                gk,
                vec![MemberKind::Index, MemberKind::Path, MemberKind::Segment],
            )
        }
        ResolvedTarget::ScientificRoot { vec_index, .. } => {
            let sci = desc.payload.added_layers[*vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            (
                sci.source.source_row_map(),
                sci.source.row_count(),
                primary_obs_revision(&sci.source, &sci.source.identity),
                primary_group_keys(&sci.source).1,
                vec![MemberKind::Index],
            )
        }
        ResolvedTarget::ScientificChild {
            vec_index,
            role,
            instance,
            ..
        } => {
            let sci = desc.payload.added_layers[*vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            (
                sci.source.source_row_map(),
                sci.source.row_count(),
                primary_obs_revision(&sci.source, &sci.source.identity),
                primary_child_groups(&sci.source, *role, instance).1,
                member_kinds_for_primary(&sci.source, *role),
            )
        }
    };

    let (source_rows, row_count) = independent_observations(desc, target)
        .map_or((source_rows, row_count), |points| {
            (points.source_rows(), points.values().len())
        });
    match sel {
        ElementSelection::RowId(id) => {
            let Some(rows) = source_rows else {
                return Err(unknown_key_error(format!(
                    "row_id({id}) requires bound source_rows on this layer"
                )));
            };
            if rows.slot(*id).is_none() {
                return Err(unknown_key_error(format!(
                    "source row id {id} is not present in bound source_rows"
                )));
            }
        }
        ElementSelection::RowSlot(slot) => {
            if reference.domain_revision() != Some(&expected_rev) {
                return Err(Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::StaleReference {
                            reference: Box::new(DiagnosticReference::Element(reference.clone())),
                            current: None,
                        },
                        format!(
                            "row_slot({slot}) is stale after observation-domain rebind; re-query the element or use row_id()"
                        ),
                    )
                    .with_context(
                        ErrorContext::new()
                            .with_operation(OperationPhase::Check)
                            .with_element(reference.clone()),
                    ),
                ));
            }
            if selection_row_slot(desc, target, sel).is_none_or(|index| index >= row_count) {
                return Err(unknown_key_error(format!(
                    "row_slot({slot}) is absent from the {row_count} bound rows"
                )));
            }
        }
        ElementSelection::Group(gk) => validate_group_key(&group_keys, gk)?,
        ElementSelection::Member(mk) => {
            if !member_kinds.contains(&mk.kind()) {
                return Err(Error::Data(
                    format!(
                        "member kind '{}' is not supported on target declaration",
                        mk.kind().as_str()
                    )
                    .into(),
                ));
            }
            let relative = reference
                .panel()
                .steps()
                .strip_prefix(reference.declaring_panel().steps())
                .ok_or_else(|| stale_ref_error(reference))?;
            validate_member_key_payload(desc, target, row_count, &group_keys, mk, relative)?;
        }
    }
    Ok(())
}

// ── Public info / properties / read_element dispatch ─────────────────────────

pub(crate) fn element_info(
    desc: &PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    reference: &ElementRef,
) -> Result<ElementInfo> {
    let (desc, component_order) = read_host(desc, reference)?;
    if let Some(tree) =
        local::LocalTree::component(desc, root, ancestors, placement, declaring_panel, reference)?
    {
        return Ok(tree.resolve(reference)?.info(reference));
    }
    let (target, canonical) =
        resolve_ref(desc, root, ancestors, placement, declaring_panel, reference)?;
    validate_selection(desc, placement, &target, reference)?;
    let props = element_properties_resolved(desc, placement, &target, reference);
    let occurrence = reference.local_occurrence();
    let supplemental_visible = |id: &InstanceId| {
        use super::primary_emit::{
            aux_layer_override, aux_slot_visible, resolve_aux_layer_visible,
        };
        let panel = occurrence.as_ref();
        resolve_aux_layer_visible(desc, id, panel)
            && match reference.selection() {
                Some(ElementSelection::RowSlot(slot)) => aux_slot_visible(
                    desc,
                    id,
                    panel,
                    *slot,
                    selection_row_group(desc, &target, *slot).as_ref(),
                ),
                Some(ElementSelection::Group(key)) => {
                    aux_layer_override(desc, id, None, Some(key), panel).visible != Some(false)
                }
                _ => true,
            }
    };
    let decl_ref = canonical.declaration();
    let label_groups = decl_ref
        .is_repeated_label()
        .then(|| repeated_groups(desc, &target))
        .flatten();
    let authored_members = |layer: &AuthoredLayer| {
        if interval_tracks(desc, &target).is_some() {
            let (dims, keys) = layer.authored_group_keys();
            return (dims, keys, vec![MemberKind::Level]);
        }
        if let Some((owner, line)) = polyline::owner(desc, &target) {
            let (dims, keys) = polyline::groups(owner, line);
            (dims, keys, Vec::new())
        } else if let Some((dims, keys)) = label_groups {
            (dims, keys, Vec::new())
        } else if record::owner(desc, &target).is_some() {
            let (dims, keys) = layer.authored_group_keys();
            (dims, keys, Vec::new())
        } else {
            let (dims, keys) = layer.authored_group_keys();
            (
                dims,
                keys,
                vec![MemberKind::Index, MemberKind::Path, MemberKind::Segment],
            )
        }
    };
    let (
        parent,
        name,
        order,
        geometry_kinds,
        visible,
        group_dims,
        group_keys,
        member_kinds,
        data_roles,
    ) = match &target {
        ResolvedTarget::PrimaryRoot => {
            let order = desc
                .payload
                .layer_draw_order
                .iter()
                .position(|&s| s == LayerSlot::Primary)
                .unwrap_or(0);
            let (dims, keys) = primary_group_keys(desc);
            let mut gkinds = Vec::new();
            for (r, _, _) in active_primary_children(desc) {
                for g in geometry_kinds_for_primary_role(desc, r) {
                    if !gkinds.contains(&g) {
                        gkinds.push(g);
                    }
                }
            }
            let roles = desc
                .primary_layer_data(&decl_ref)
                .into_iter()
                .map(|v| v.info().clone())
                .collect();
            (
                None,
                None,
                order,
                gkinds,
                props
                    .record
                    .visible
                    .unwrap_or_else(|| desc.primary_visible_spec()),
                dims,
                keys,
                vec![MemberKind::Index],
                roles,
            )
        }
        ResolvedTarget::PrimaryChild {
            role,
            instance,
            order,
            ..
        } => {
            let parent_ref = ElementRef::layer(
                root,
                ancestors,
                placement,
                placement,
                LayerSlot::Primary,
                reference.panel(),
                declaring_panel,
            )
            .with_domain_revision(Some(primary_obs_revision(desc, placement)))
            .with_line_domain(desc.line_group_domain());
            let (dims, keys) = primary_child_groups(desc, *role, instance);
            let child_vis = desc
                .payload
                .element_overrides
                .get(&OverrideKey {
                    instance: instance.clone(),
                    occurrence: occurrence.clone(),
                    selection: reference.selection().cloned(),
                })
                .and_then(|r| r.visible)
                .or_else(|| {
                    desc.payload
                        .element_overrides
                        .get(&OverrideKey {
                            instance: instance.clone(),
                            occurrence: None,
                            selection: None,
                        })
                        .and_then(|r| r.visible)
                })
                .unwrap_or_else(|| desc.primary_visible_spec());
            let roles = primary_child_data(
                desc,
                instance,
                *role,
                reference.side(),
                &parent_ref.declaration(),
            )
            .into_iter()
            .map(|v| v.info().clone())
            .collect();
            (
                Some(parent_ref),
                None,
                *order,
                geometry_kinds_for_primary_role(desc, *role),
                child_vis,
                dims,
                keys,
                member_kinds_for_primary(desc, *role),
                roles,
            )
        }
        ResolvedTarget::PointLayer {
            vec_index, order, ..
        } => {
            let layer = &desc.payload.point_layers[*vec_index];
            let vis = supplemental_visible(&layer.identity);
            let roles = crate::builder::data_access::point_layer_data(layer, &decl_ref)
                .into_iter()
                .map(|v| v.info().clone())
                .collect();
            (
                None,
                None,
                *order,
                if layer.bound_labels().is_some() || layer.literal_labels().is_some() {
                    vec![GeometryKind::Point, GeometryKind::Text]
                } else {
                    vec![GeometryKind::Point]
                },
                vis,
                Vec::new(),
                Vec::new(),
                vec![MemberKind::Index],
                roles,
            )
        }
        ResolvedTarget::BarPointLayer {
            vec_index, order, ..
        } => {
            let layer = &desc.payload.bar_point_layers[*vec_index];
            let (dims, keys) = collect_group_keys(None, None, layer.series_values());
            let vis = supplemental_visible(&layer.identity);
            let roles = crate::builder::data_access::bar_point_layer_data(layer, &decl_ref)
                .into_iter()
                .map(|v| v.info().clone())
                .collect();
            (
                None,
                None,
                *order,
                vec![GeometryKind::Point],
                vis,
                dims,
                keys,
                vec![MemberKind::Index],
                roles,
            )
        }
        ResolvedTarget::AuthoredRoot {
            vec_index, order, ..
        } => {
            let layer = desc.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer entry");
            let (dims, keys, kinds) = authored_members(layer);
            let mut gkinds = Vec::new();
            for el in &layer.elements {
                for g in geometry_kinds_for_role(el.role()) {
                    if !gkinds.contains(&g) {
                        gkinds.push(g);
                    }
                }
            }
            let roles = authored_layer_data(layer, &decl_ref, Some(desc))
                .into_iter()
                .map(|v| v.info().clone())
                .collect();
            (
                None,
                layer.name.clone(),
                *order,
                gkinds,
                layer.visible,
                dims,
                keys,
                kinds,
                roles,
            )
        }
        ResolvedTarget::ScientificRoot {
            vec_index, order, ..
        } => {
            let sci = desc.payload.added_layers[*vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            let (dims, keys) = primary_group_keys(&sci.source);
            let mut gkinds = Vec::new();
            for (r, _, _) in active_primary_children(&sci.source) {
                for g in geometry_kinds_for_primary_role(&sci.source, r) {
                    if !gkinds.contains(&g) {
                        gkinds.push(g);
                    }
                }
            }
            let roles = sci
                .source
                .primary_layer_data(&decl_ref)
                .into_iter()
                .map(|v| v.info().clone())
                .collect();
            (
                None,
                sci.name.clone(),
                *order,
                gkinds,
                sci.visible,
                dims,
                keys,
                vec![MemberKind::Index],
                roles,
            )
        }
        ResolvedTarget::ScientificChild {
            vec_index,
            slot,
            role,
            instance,
            order,
            ..
        } => {
            let sci = desc.payload.added_layers[*vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            let sid = &sci.source.identity;
            let parent_ref = ElementRef::layer(
                root,
                ancestors,
                placement,
                sid,
                desc.layer_mount(LayerSlot::Added(*slot)),
                reference.panel(),
                declaring_panel,
            )
            .with_domain_revision(Some(primary_obs_revision(&sci.source, sid)))
            .with_line_domain(sci.source.line_group_domain());
            let (dims, keys) = primary_child_groups(&sci.source, *role, instance);
            let child_vis = sci
                .source
                .payload
                .element_overrides
                .get(&OverrideKey {
                    instance: instance.clone(),
                    occurrence: occurrence.clone(),
                    selection: reference.selection().cloned(),
                })
                .and_then(|r| r.visible)
                .or_else(|| {
                    sci.source
                        .payload
                        .element_overrides
                        .get(&OverrideKey {
                            instance: instance.clone(),
                            occurrence: None,
                            selection: None,
                        })
                        .and_then(|r| r.visible)
                })
                .unwrap_or(sci.visible);
            let roles = primary_child_data(
                &sci.source,
                instance,
                *role,
                reference.side(),
                &parent_ref.declaration(),
            )
            .into_iter()
            .map(|v| v.info().clone())
            .collect();
            (
                (!desc.has_element_root()).then_some(parent_ref),
                if desc.has_element_root() {
                    sci.name.clone()
                } else {
                    None
                },
                *order,
                geometry_kinds_for_primary_role(&sci.source, *role),
                child_vis,
                dims,
                keys,
                member_kinds_for_primary(&sci.source, *role),
                roles,
            )
        }
        ResolvedTarget::AuthoredElement {
            vec_index,
            slot,
            path,
            order,
        } => {
            let layer = desc.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer entry");
            let el = element_at_path(layer, path).expect("resolved element");
            let scope = ElementScope {
                root,
                ancestors,
                placement,
                declaring_panel,
                active_panel: reference.panel(),
            };
            let slot = LayerSlot::Added(*slot);
            let parent_ref = if path.len() == 1 {
                (!desc.has_element_root()).then(|| scope.authored_owner(desc, slot, layer))
            } else {
                let parent_el =
                    element_at_path(layer, &path[..path.len() - 1]).expect("parent element");
                let gp_id = if path.len() == 2 {
                    &layer.id
                } else {
                    &element_at_path(layer, &path[..path.len() - 2])
                        .expect("grandparent")
                        .id
                };
                Some(scope.authored_element(desc, desc.layer_mount(slot), layer, gp_id, parent_el))
            };
            let (dims, keys, kinds) = authored_members(layer);
            let layer_decl = ElementScope {
                active_panel: declaring_panel,
                ..scope
            }
            .authored_owner(desc, slot, layer);
            let roles = authored_leaf_data(layer, el, &layer_decl, desc)
                .into_iter()
                .map(|v| v.info().clone())
                .collect();
            let vis = el.visible.unwrap_or(layer.visible);
            (
                parent_ref,
                el.name.clone(),
                *order,
                geometry_kinds_for_role(el.role()),
                vis,
                dims,
                keys,
                kinds,
                roles,
            )
        }
    };

    let order = if parent.is_none() {
        component_order.unwrap_or(order)
    } else {
        order
    };
    Ok(ElementInfo {
        reference: reference.clone(),
        parent,
        role: reference.role(),
        name,
        order,
        panel: declaring_panel.clone(),
        occurrence: reference
            .is_occurrence_restricted()
            .then(|| reference.panel().clone()),
        geometry_kinds,
        axis: reference.axis().cloned(),
        side: reference.side(),
        visible,
        selection: reference.selection().cloned(),
        group_keys,
        group_dimensions: group_dims,
        member_kinds,
        editable_fields: props.supported,
        data_roles,
    })
}

/// Compare edits by the declaration that actually receives a field. A
/// layer and its sole delegate must not produce competing recipe entries.
pub(crate) fn declaration_edit_instance(
    desc: &PlotDescription,
    reference: &ElementRef,
    field: ElementEditField,
) -> InstanceId {
    let instance = override_instance(desc, reference);
    if reference.role() != ElementRole::Layer
        || reference.selection().is_some()
        || reference.is_occurrence_restricted()
    {
        return instance;
    }
    let source = match reference.layer_slot() {
        Some(LayerSlot::Primary) => desc,
        Some(LayerSlot::Added(slot)) => {
            let Some(entry) = desc.added_layers_spec().iter().find(|e| e.slot == slot) else {
                return instance;
            };
            match &entry.content {
                crate::builder::AddedLayerContent::Scientific(layer) => &layer.source,
                crate::builder::AddedLayerContent::Authored(layer) => {
                    return authored_field_plan(layer)
                        .delegates
                        .get(&field)
                        .map_or_else(|| instance.clone(), |el| el.id.clone())
                }
            }
        }
        None => return instance,
    };
    let plan = primary_root_field_plan(source);
    plan.delegates
        .get(&field)
        .and_then(|&i| {
            let (role, side, ordinal) = plan.children_meta[i];
            source.payload.primary_child_ids.get(role, side, ordinal)
        })
        .cloned()
        .unwrap_or(instance)
}

// The public primary root identifies a placement. Scoped edits belong to
// that mount's own scientific source, also used for measurement and detached
// snapshots. Keep the facet restriction in OverrideKey::occurrence.
fn override_instance(desc: &PlotDescription, reference: &ElementRef) -> InstanceId {
    if reference.instance() == reference.placement_id() {
        desc.identity.clone()
    } else {
        reference.instance().clone()
    }
}

fn element_properties_resolved(
    desc: &PlotDescription,
    placement: &InstanceId,
    target: &ResolvedTarget,
    reference: &ElementRef,
) -> ElementProperties {
    let occurrence = reference.local_occurrence();
    // When reading a member-selected or occurrence-restricted ref, return ONLY the local directives
    // authored at that exact member/occurrence address (so inherited fields read as `None` / `Inherited`!).
    if reference.selection().is_some() || occurrence.is_some() {
        let mut base_meta = match target {
            ResolvedTarget::PrimaryRoot => primary_root_properties(desc, placement),
            ResolvedTarget::PrimaryChild { role, .. } => ElementProperties {
                label: format!("element role '{}'", role.as_str()),
                supported: editable_fields_for_primary_role(
                    desc,
                    *role,
                    reference.selection().is_some(),
                ),
                ambiguous: HashMap::new(),
                record: LocalEditRecord::default(),
            },
            ResolvedTarget::PointLayer { vec_index, .. } => {
                let mut properties =
                    point_layer_properties(&desc.payload.point_layers[*vec_index], None);
                properties.supported =
                    point_layer_fields(&desc.payload.point_layers[*vec_index], true);
                properties
            }
            ResolvedTarget::BarPointLayer { vec_index, .. } => {
                let mut properties =
                    bar_point_layer_properties(&desc.payload.bar_point_layers[*vec_index], None);
                properties.supported = bar_point_layer_fields(true);
                properties
            }
            ResolvedTarget::AuthoredRoot { vec_index, .. } => authored_root_properties(
                desc.payload.added_layers[*vec_index]
                    .as_authored()
                    .expect("authored layer entry"),
                None,
            ),
            ResolvedTarget::AuthoredElement {
                vec_index, path, ..
            } => {
                let layer = desc.payload.added_layers[*vec_index]
                    .as_authored()
                    .expect("authored layer entry");
                let el = element_at_path(layer, path).expect("resolved element");
                selected_element_properties(el)
            }
            ResolvedTarget::ScientificRoot { vec_index, .. } => {
                let sci = desc.payload.added_layers[*vec_index]
                    .as_scientific()
                    .expect("scientific layer entry");
                primary_root_properties(&sci.source, &sci.source.identity)
            }
            ResolvedTarget::ScientificChild {
                vec_index, role, ..
            } => {
                let sci = desc.payload.added_layers[*vec_index]
                    .as_scientific()
                    .expect("scientific layer entry");
                ElementProperties {
                    label: format!("element role '{}'", role.as_str()),
                    supported: editable_fields_for_primary_role(
                        &sci.source,
                        *role,
                        reference.selection().is_some(),
                    ),
                    ambiguous: HashMap::new(),
                    record: LocalEditRecord::default(),
                }
            }
        };
        if matches!(reference.selection(), Some(ElementSelection::Group(_))) {
            if let Some((layer, line)) = polyline::owner(desc, target) {
                if line.is_none() {
                    let children: Vec<_> = authored_declarations(&layer.elements)
                        .filter(|el| polyline::leaf(el))
                        .map(|el| (el.role(), authored_fields(el)))
                        .collect();
                    (base_meta.supported, base_meta.ambiguous, _) =
                        aggregate_container_fields(&[ElementEditField::Visible], &children);
                }
                base_meta.supported.retain(|f| polyline::member_field(*f));
            } else if let ResolvedTarget::AuthoredRoot { vec_index, .. } = target {
                let layer = desc.payload.added_layers[*vec_index]
                    .as_authored()
                    .expect("authored layer");
                if !polyline::shared(layer) {
                    let plan = authored_field_plan(layer);
                    base_meta
                        .supported
                        .retain(|f| !plan.delegates.get(f).is_some_and(|el| polyline::leaf(el)));
                }
            }
        }
        if let Some((_, el)) =
            record::owner(desc, target).filter(|_| reference.selection().is_some())
        {
            if reference.is_row() && matches!(target, ResolvedTarget::AuthoredRoot { .. }) {
                // The row belongs to its unique record leaf even through visual groups.
                base_meta.supported = authored_fields(el);
                base_meta.ambiguous.clear();
            }
            base_meta.supported.retain(|f| record::member_field(el, *f));
        }
        if reference.is_repeated_label() && reference.selection().is_some() {
            // Group members own text and visibility. Clip and compositing
            // scopes belong to the containing declaration.
            use ElementEditField as F;
            base_meta.supported.retain(|f| {
                matches!(
                    f,
                    F::Visible
                        | F::Text
                        | F::TextStyle
                        | F::TextColor
                        | F::TextAlpha
                        | F::FontSize
                        | F::Family
                        | F::Weight
                        | F::LineHeight
                        | F::TextLayout
                )
            });
        }
        let key = OverrideKey {
            instance: override_instance(desc, reference),
            occurrence,
            selection: reference.selection().cloned(),
        };
        let overrides_map = match target {
            ResolvedTarget::ScientificRoot { vec_index, .. }
            | ResolvedTarget::ScientificChild { vec_index, .. } => {
                &desc.payload.added_layers[*vec_index]
                    .as_scientific()
                    .expect("scientific layer entry")
                    .source
                    .payload
                    .element_overrides
            }
            _ => &desc.payload.element_overrides,
        };
        let mut record = overrides_map.get(&key).cloned().unwrap_or_default();
        for (field, instance) in scoped_label_fields(desc, target, &key) {
            if let Some(local) = overrides_map.get(&OverrideKey {
                instance,
                ..key.clone()
            }) {
                copy_field(&mut record, local, field);
            }
        }
        return ElementProperties {
            label: base_meta.label,
            supported: base_meta.supported,
            ambiguous: base_meta.ambiguous,
            record,
        };
    }

    match target {
        ResolvedTarget::PrimaryRoot => primary_root_properties(desc, placement),
        ResolvedTarget::PrimaryChild {
            role,
            side,
            instance,
            ..
        } => ElementProperties {
            label: format!("element role '{}'", role.as_str()),
            supported: editable_fields_for_primary_role(desc, *role, false),
            ambiguous: HashMap::new(),
            record: primary_child_record(desc, *role, *side, instance),
        },
        ResolvedTarget::PointLayer { vec_index, .. } => {
            let l = &desc.payload.point_layers[*vec_index];
            let ov = desc.payload.element_overrides.get(&OverrideKey {
                instance: l.identity.clone(),
                occurrence: None,
                selection: None,
            });
            point_layer_properties(l, ov)
        }
        ResolvedTarget::BarPointLayer { vec_index, .. } => {
            let l = &desc.payload.bar_point_layers[*vec_index];
            let ov = desc.payload.element_overrides.get(&OverrideKey {
                instance: l.identity.clone(),
                occurrence: None,
                selection: None,
            });
            bar_point_layer_properties(l, ov)
        }
        ResolvedTarget::AuthoredRoot { vec_index, .. } => authored_root_properties(
            desc.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer entry"),
            Some(&desc.payload.element_overrides),
        ),
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => {
            let layer = desc.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer entry");
            let el = element_at_path(layer, path).expect("resolved element");
            let ov = desc.payload.element_overrides.get(&OverrideKey {
                instance: el.id.clone(),
                occurrence: None,
                selection: None,
            });
            authored_element_properties(desc, layer, el, ov)
        }
        ResolvedTarget::ScientificRoot { vec_index, .. } => {
            let sci = desc.payload.added_layers[*vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            let mut props = primary_root_properties(&sci.source, &sci.source.identity);
            props.record.visible = sci
                .source
                .primary_visible_override()
                .or((!sci.visible).then_some(false));
            props.record.clip.clone_from(&sci.clip);
            props
        }
        ResolvedTarget::ScientificChild {
            vec_index,
            role,
            side,
            instance,
            ..
        } => {
            let sci = desc.payload.added_layers[*vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            ElementProperties {
                label: format!("element role '{}'", role.as_str()),
                supported: editable_fields_for_primary_role(&sci.source, *role, false),
                ambiguous: HashMap::new(),
                record: primary_child_record(&sci.source, *role, *side, instance),
            }
        }
    }
}

pub(crate) fn element_properties(
    desc: &PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    reference: &ElementRef,
) -> Result<ElementProperties> {
    let (desc, _) = read_host(desc, reference)?;
    if let Some(tree) =
        local::LocalTree::component(desc, root, ancestors, placement, declaring_panel, reference)?
    {
        return Ok(tree.resolve(reference)?.properties(reference));
    }
    let (target, _) = resolve_ref(desc, root, ancestors, placement, declaring_panel, reference)?;
    validate_selection(desc, placement, &target, reference)?;
    Ok(element_properties_resolved(
        desc, placement, &target, reference,
    ))
}

fn apply_local_record_to_snapshot_element(
    el: &mut Element,
    rec: &LocalEditRecord,
    default_theme: Option<&crate::theme::ResolvedTheme>,
) {
    el.apply_bracket_record(rec);
    if let Some(v) = rec.visible {
        el.visible = Some(v);
    }
    if let Some(ps) = &rec.point_shape {
        el.point_shape = Some(ps.clone());
    }
    if let Some(r) = rec.point_size {
        el.point_radius = Some(r);
    }
    if !matches!(rec.point_outline, StyleOverride::Inherited) {
        el.point_outline = rec.point_outline.clone();
    }
    if !matches!(rec.outline, StyleOverride::Inherited) {
        el.stroke = rec.outline.clone();
    }
    if !matches!(rec.stroke, StyleOverride::Inherited) {
        el.stroke = rec.stroke.clone();
    }
    if rec.line_color.is_some()
        || rec.line_width.is_some()
        || rec.line_pattern.is_some()
        || rec.line_cap.is_some()
        || rec.line_join.is_some()
        || rec.miter_limit.is_some()
    {
        let mut s = match &el.stroke {
            StyleOverride::Set(st) => st.clone(),
            StyleOverride::Inherited | StyleOverride::Disabled => {
                crate::style::Stroke::new(crate::Color::rgb(20, 40, 60), 1.5)
                    .expect("valid default stroke")
            }
        };
        if let Some(c) = rec.line_color.as_ref().and_then(ColorChannel::fixed_color) {
            s = s.paint(c);
        }
        if let Some(w) = rec.line_width {
            if let Ok(updated) = s.clone().width(w) {
                s = updated;
            }
        }
        if let Some(pat) = &rec.line_pattern {
            s = s.pattern(pat.clone());
        }
        if let Some(cap) = rec.line_cap {
            s = s.cap(cap);
        }
        if let Some(join) = rec.line_join {
            s = s.join(join);
        }
        if let Some(ml) = rec.miter_limit {
            if let Ok(updated) = s.clone().miter_limit(ml) {
                s = updated;
            }
        }
        el.stroke = StyleOverride::Set(s);
    }
    if rec.edge_color.is_some() || rec.edge_width.is_some() {
        let mut s = match &el.point_outline {
            StyleOverride::Set(st) => st.clone(),
            StyleOverride::Inherited | StyleOverride::Disabled => {
                crate::style::Stroke::new(crate::Color::rgb(255, 255, 255), 1.0)
                    .expect("valid default outline")
            }
        };
        if let Some(c) = rec.edge_color.as_ref().and_then(ColorChannel::fixed_color) {
            s = s.paint(c);
        }
        if let Some(w) = rec.edge_width {
            if let Ok(updated) = s.clone().width(w) {
                s = updated;
            }
        }
        el.point_outline = StyleOverride::Set(s);
    }
    if !matches!(rec.fill, StyleOverride::Inherited) {
        el.fill = rec.fill.clone();
    }
    if let Some(c) = rec
        .fill_color
        .as_ref()
        .or(rec.point_color.as_ref())
        .and_then(ColorChannel::fixed_color)
    {
        el.fill = StyleOverride::Set(crate::style::Paint::solid(c));
    }
    if let Some(fp) = &rec.fill_pattern {
        el.fill = StyleOverride::Set(fp.clone());
    }
    if let Some(fr) = rec.fill_rule {
        el.fill_rule = Some(fr);
    }
    if let Some(pe) = &rec.path_effects {
        el.path_effects.clone_from(pe);
    }
    if let Some(op) = rec.opacity {
        el.opacity = Some(op);
    }
    if let Some(bl) = rec.blend {
        el.blend = Some(bl);
    }
    if let Some(iso) = rec.isolation {
        el.isolation = Some(iso);
    }
    if let Some(tf) = &rec.transform {
        el.transform = Some(tf.clone());
    }
    if let Some(cl) = &rec.clip {
        el.clip = Some(cl.clone());
    }
    if let Some(off) = rec.placement_offset {
        el.offset = Some(off);
    }
    if let Some(ar) = rec.arrow {
        el.arrow = Some(ar);
    }
    crate::orchestrator::elements_draw::apply_text_record_to_element(el, rec, default_theme);
}

fn apply_snapshot_element_overrides(
    layer_id: &InstanceId,
    elements: &mut [Element],
    overrides: &HashMap<OverrideKey, LocalEditRecord>,
    default_theme: Option<&crate::theme::ResolvedTheme>,
) -> Result<()> {
    if overrides.is_empty() {
        return Ok(());
    }
    // Index only sparse member directives, never expand a complete row domain.
    let mut members = HashMap::<_, Vec<_>>::new();
    for el in authored_declarations(elements) {
        crate::operation::check()?;
        if el.get_bracket().is_some() {
            members
                .try_reserve(2)
                .map_err(|e| Error::Render(format!("snapshot members: {e}").into()))?;
            members.entry(layer_id.clone()).or_default();
            members.insert(el.id.clone(), Vec::new());
        }
    }
    if !members.is_empty() {
        for (key, record) in overrides {
            crate::operation::check()?;
            if let (None, Some(selection), Some(rows)) = (
                &key.occurrence,
                &key.selection,
                members.get_mut(&key.instance),
            ) {
                crate::layout::fit::reserve_growth(rows, 1, "snapshot members")?;
                rows.push((selection, record));
            }
        }
    }
    visit_authored_mut(elements, |el| {
        if el.get_bracket().is_some() {
            for (is_layer, rows) in [(true, members.get(layer_id)), (false, members.get(&el.id))] {
                for &(selection, rec) in rows.into_iter().flatten() {
                    crate::operation::check()?;
                    el.snapshot_member(is_layer, selection, rec)?;
                }
            }
        }
        if let Some(rec) = overrides.get(&OverrideKey {
            instance: el.id.clone(),
            occurrence: None,
            selection: None,
        }) {
            if el.get_guide().is_some() {
                el.snapshot_guide_record(rec);
            } else {
                apply_local_record_to_snapshot_element(el, rec, default_theme);
            }
        }
        Ok(())
    })
}

/// After assigning fresh identities, return detached requests to
/// the same map used for host edits, clears and portable recipe addresses.
pub(crate) fn install_snapshot_edits(
    layer: &InstanceId,
    elements: &mut [Element],
    overrides: &mut HashMap<OverrideKey, LocalEditRecord>,
) -> Result<()> {
    visit_authored_mut(elements, |el| {
        if el.get_bracket().is_some() {
            el.install_bracket_members(layer, overrides)?;
        } else if let Some(record) = el.take_guide_record() {
            overrides.insert(
                OverrideKey {
                    instance: el.id.clone(),
                    occurrence: None,
                    selection: None,
                },
                record,
            );
        }
        Ok(())
    })
}

fn primary_child_groups(
    desc: &PlotDescription,
    role: ElementRole,
    instance: &InstanceId,
) -> (Vec<GroupDimensionRef>, Vec<GroupKey>) {
    if desc.kind == PlotKind::PartialDependence
        && desc
            .payload
            .primary_child_ids
            .get(ElementRole::Line, None, 0)
            != Some(instance)
    {
        return (Vec::new(), Vec::new());
    }
    child_group_keys(desc, role)
}

fn primary_child_data(
    desc: &PlotDescription,
    instance: &InstanceId,
    role: ElementRole,
    side: Option<ElementSide>,
    owner: &ElementRef,
) -> Vec<crate::data::DataValue> {
    let values = desc.primary_layer_data(owner);
    if let PlotInput::PartialDependence(input) = desc.input_ref() {
        use crate::data::DataRole as R;
        let individual = desc
            .payload
            .primary_child_ids
            .get(ElementRole::Line, None, 0)
            == Some(instance);
        return values
            .into_iter()
            .filter(|value| match value.info().role() {
                Some(R::RugValues) => role == ElementRole::Rug,
                Some(R::Mean | R::Weights) => role == ElementRole::Line && !individual,
                Some(R::Individual) => {
                    role == ElementRole::Line && (individual || input.mean.is_none())
                }
                Some(R::LineAlpha) => individual,
                _ => role == ElementRole::Line,
            })
            .collect();
    }
    if desc.payload.point_labels.is_some() {
        scope_primary_child_data(desc.kind, role, side, values)
    } else {
        values
    }
}

fn scope_primary_child_data(
    kind: PlotKind,
    role: ElementRole,
    side: Option<ElementSide>,
    all: Vec<crate::data::DataValue>,
) -> Vec<crate::data::DataValue> {
    use crate::data::DataRole as R;
    let keep = |r: R| -> bool {
        match (kind, role) {
            (PlotKind::Scatter | PlotKind::Strip, ElementRole::Point) => r != R::Labels,
            (PlotKind::Scatter | PlotKind::Strip, ElementRole::DataLabel) => matches!(
                r,
                R::Labels
                    | R::X
                    | R::Y
                    | R::Category
                    | R::Value
                    | R::Group
                    | R::Hue
                    | R::FacetRow
                    | R::FacetColumn
                    | R::FacetWrap
            ),
            (PlotKind::Line | PlotKind::LinePath, ElementRole::Point) => r != R::LineColor,
            (PlotKind::Line, ElementRole::Band) => matches!(
                r,
                R::X | R::Lower
                    | R::Upper
                    | R::Intervals
                    | R::Hue
                    | R::Series
                    | R::Group
                    | R::FillAlpha
                    | R::FacetRow
                    | R::FacetColumn
            ),
            (PlotKind::LinePath, ElementRole::Band) => matches!(
                r,
                R::X | R::Y
                    | R::NormalError
                    | R::Normals
                    | R::Hue
                    | R::Group
                    | R::FillAlpha
                    | R::FacetRow
                    | R::FacetColumn
                    | R::FacetWrap
            ),
            (PlotKind::SummaryLine, ElementRole::Band) => matches!(
                r,
                R::X | R::Value
                    | R::Weights
                    | R::SamplingUnits
                    | R::Hue
                    | R::Group
                    | R::FillAlpha
                    | R::FacetRow
                    | R::FacetColumn
                    | R::FacetWrap
            ),
            (PlotKind::Dumbbell, ElementRole::Endpoint) => match side {
                Some(ElementSide::Left) => {
                    matches!(r, R::Category | R::Left | R::FacetRow | R::FacetColumn)
                }
                Some(ElementSide::Right) => {
                    matches!(r, R::Category | R::Right | R::FacetRow | R::FacetColumn)
                }
                _ => true,
            },
            (
                PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest,
                ElementRole::Point,
            ) => matches!(
                r,
                R::Estimate
                    | R::Category
                    | R::Term
                    | R::Hue
                    | R::Group
                    | R::Series
                    | R::PointAlpha
                    | R::FacetRow
                    | R::FacetColumn
            ),
            (PlotKind::Coefficient | PlotKind::Forest, ElementRole::ErrorBar) => matches!(
                r,
                R::Lower
                    | R::Upper
                    | R::Category
                    | R::Term
                    | R::Hue
                    | R::Group
                    | R::Series
                    | R::LineAlpha
                    | R::FacetRow
                    | R::FacetColumn
            ),
            (PlotKind::Errorbar, ElementRole::Point | ElementRole::Line) => matches!(
                r,
                R::X | R::Y
                    | R::Group
                    | R::Hue
                    | R::PointAlpha
                    | R::LineAlpha
                    | R::FacetRow
                    | R::FacetColumn
                    | R::FacetWrap
            ),
            (
                PlotKind::Errorbar,
                ElementRole::ErrorBar | ElementRole::ErrorCap | ElementRole::LimitMarker,
            ) => matches!(
                r,
                R::X | R::Y
                    | R::ErrorArms
                    | R::Group
                    | R::Hue
                    | R::LineAlpha
                    | R::FacetRow
                    | R::FacetColumn
                    | R::FacetWrap
            ),
            (
                PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest,
                ElementRole::ErrorBar | ElementRole::ErrorCap,
            ) => matches!(
                r,
                R::Lower
                    | R::Upper
                    | R::Intervals
                    | R::Category
                    | R::Term
                    | R::Hue
                    | R::Group
                    | R::Series
                    | R::FacetRow
                    | R::FacetColumn
            ),
            _ => true,
        }
    };
    let filtered: Vec<_> = all
        .iter()
        .filter(|v| v.info().role().is_none_or(keep))
        .cloned()
        .collect();
    if filtered.is_empty() {
        all
    } else {
        filtered
    }
}

fn extract_interval_layer(
    mut l: AuthoredLayer,
    role: ElementRole,
    category: crate::data::AxisValues,
    estimate: &crate::NumericValues,
    bounds: &crate::data::Bounds,
    hue: Option<CategoryValues>,
) -> (Element, AuthoredLayer) {
    l.hue = hue;
    if role == ElementRole::Point {
        l.x = Some(estimate.clone().into());
        l.y = Some(category);
        (Element::point(), l)
    } else {
        l.x0 = Some(bounds.lower().clone().into());
        l.x1 = Some(bounds.upper().clone().into());
        l.y0 = Some(category.clone());
        l.y1 = Some(category);
        (Element::segment_template(), l)
    }
}

/// Build an independently consumable `(Element, AuthoredLayer)` ONLY when the primary child
/// represents a true closed identity mark with complete raw input bindings. Statistically
/// derived or layout-coupled parts return `Err(dependency_message)` rather than fabricating
/// empty templates or re-interpreting raw points as fitted curves.
fn build_closed_primary_child(
    desc: &PlotDescription,
    role: ElementRole,
    side: Option<ElementSide>,
) -> std::result::Result<(Element, AuthoredLayer), String> {
    let p = &desc.payload;
    let observation_layer = || {
        let mut layer = AuthoredLayer::new(Vec::new());
        layer.source_rows = desc.source_row_map().cloned();
        layer.overlay_row_mask.clone_from(&p.overlay_row_mask);
        layer
    };
    let point = |x, y| {
        let mut l = observation_layer();
        l.x = Some(x);
        l.y = Some(y);
        l.hue.clone_from(&p.hue);
        l.group.clone_from(&p.group);
        l.point_color.clone_from(&p.point_color);
        l.point_size = p
            .point_size
            .as_ref()
            .and_then(PointSizeDeclaration::mapped)
            .map(|(v, s)| (v.clone(), s.clone()));
        let mut el = Element::point();
        if let Some(r) = p.point_size.as_ref().and_then(PointSizeDeclaration::fixed) {
            el.point_radius = Some(r);
        }
        if let Some(sh) = &p.point_shape_override {
            el.point_shape = Some(sh.clone());
        }
        if !matches!(p.point_outline_stroke, StyleOverride::Inherited) {
            el.point_outline = p.point_outline_stroke.clone();
        } else if !p.point_outline_visible {
            el.point_outline = StyleOverride::Disabled;
        }
        if !p.primary_path_effects.is_empty() {
            el.path_effects.clone_from(&p.primary_path_effects);
        }
        (el, l)
    };
    match (p.input.as_ref(), role) {
        (PlotInput::Scatter { .. } | PlotInput::Strip { .. }, ElementRole::DataLabel) => Err("labels_at needs its scientific projection; attach the collection directly rather than flattening it into an authored layer".into()),
        (PlotInput::Scatter { x, y, .. }, ElementRole::Point) => Ok(point(x.clone(), y.clone())),
        (PlotInput::Strip { category, value, orientation }, ElementRole::Point) => {
            let axis = category.axis(p.native_scale).map_err(|e| e.to_string())?;
            let value = value.clone().into();
            Ok(match orientation {
                crate::coordinates::Orientation::Vertical => point(axis, value),
                crate::coordinates::Orientation::Horizontal => point(value, axis),
            })
        }
        (PlotInput::Line { x, y }, ElementRole::Line | ElementRole::Point) => {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.y = Some(y.clone());
            l.hue.clone_from(&p.hue);
            l.group = p.group.clone().or_else(|| p.series.clone());
            let el = if role == ElementRole::Line {
                l.line_width = p
                    .line_width
                    .as_ref()
                    .and_then(LineWidthDeclaration::mapped)
                    .map(|(v, s)| (v.clone(), s.clone()));
                let mut el = Element::line();
                if let Some(connection) = desc.line_connection_spec() {
                    el = el
                        .connection(connection.clone())
                        .map_err(|error| error.to_string())?;
                }
                el
            } else {
                Element::point()
            };
            Ok((el, l))
        }
        (
            PlotInput::LineFunction(_) | PlotInput::LinePathFunction(_),
            ElementRole::Line | ElementRole::Point,
        ) => {
            let l = observation_layer();
            let el = if role == ElementRole::Line {
                let mut el = Element::line();
                if let Some(connection) = desc.line_connection_spec() {
                    el = el
                        .connection(connection.clone())
                        .map_err(|error| error.to_string())?;
                }
                el
            } else {
                Element::point()
            };
            Ok((el, l))
        }
        (PlotInput::Line { x, .. }, ElementRole::Band) => {
            let Some(crate::input::SuppliedIntervals::Single(band)) = p.line_band.as_ref() else {
                return Err(
                    "Line::Band requires single lower/upper band values to form a closed ribbon declaration"
                        .to_owned(),
                );
            };
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.lower = Some(band.lower().clone());
            l.upper = Some(band.upper().clone());
            l.hue.clone_from(&p.hue);
            l.group = p.group.clone().or_else(|| p.series.clone());
            Ok((Element::ribbon_template(), l))
        }
        (
            PlotInput::Ribbon {
                x,
                lower,
                upper,
                mask: None,
            },
            ElementRole::Band,
        ) if p.fill_orientation == crate::coordinates::Orientation::Vertical
            && p.fill_interpolate == crate::plots::FillInterpolate::Linear =>
        {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.lower = Some(lower.clone());
            l.upper = Some(upper.clone());
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::ribbon_template(), l))
        }
        (PlotInput::Trajectory { x, y, group }, ElementRole::Line | ElementRole::Point) => {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.y = Some(y.clone());
            l.hue.clone_from(&p.hue);
            l.group = Some(group.clone());
            let el = if role == ElementRole::Line {
                Element::line()
            } else {
                Element::point()
            };
            Ok((el, l))
        }
        (PlotInput::Step { x, y }, ElementRole::Line | ElementRole::Point) => {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.y = Some(y.clone().into());
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            let el = if role == ElementRole::Line {
                let mut el = Element::line();
                if let Some(connection) = desc.line_connection_spec() {
                    el = el
                        .connection(connection.clone())
                        .map_err(|error| error.to_string())?;
                }
                el
            } else {
                Element::point()
            };
            Ok((el, l))
        }
        (PlotInput::LinePath { x, y, group, .. }, ElementRole::Line | ElementRole::Point) => {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.y = Some(y.clone());
            l.hue.clone_from(&p.hue);
            l.group.clone_from(group);
            let el = if role == ElementRole::Line {
                let mut el = Element::line();
                if let Some(connection) = desc.line_connection_spec() {
                    el = el
                        .connection(connection.clone())
                        .map_err(|error| error.to_string())?;
                }
                el
            } else {
                Element::point()
            };
            Ok((el, l))
        }
        (PlotInput::Regression { x, y }, ElementRole::Point) => {
            let mut l = observation_layer();
            l.x = Some(x.clone().into());
            l.y = Some(y.clone().into());
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::point(), l))
        }
        (PlotInput::Dumbbell { category, left, right, .. }, ElementRole::Connector) => {
            let mut l = observation_layer();
            l.x0 = Some(left.clone().into());
            l.x1 = Some(right.clone().into());
            l.y0 = Some(category.axis(p.native_scale).map_err(|e| e.to_string())?);
            l.y1 = Some(category.axis(p.native_scale).map_err(|e| e.to_string())?);
            Ok((Element::segment_template(), l))
        }
        (PlotInput::Dumbbell { category, left, right, .. }, ElementRole::Endpoint) => {
            let vals = match side {
                Some(ElementSide::Right) => right.clone(),
                _ => left.clone(),
            };
            let mut l = observation_layer();
            l.x = Some(vals.into());
            l.y = Some(category.axis(p.native_scale).map_err(|e| e.to_string())?);
            Ok((Element::point(), l))
        }
        (
            PlotInput::Rugplot { values, side },
            ElementRole::Rug,
        ) => {
            let mut l = observation_layer();
            match side {
                crate::coordinates::AxisSide::Bottom | crate::coordinates::AxisSide::Top => {
                    l.x0 = Some(values.clone());
                    l.x1 = Some(values.clone());
                }
                crate::coordinates::AxisSide::Left | crate::coordinates::AxisSide::Right => {
                    l.y0 = Some(values.clone());
                    l.y1 = Some(values.clone());
                }
            }
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::segment_template(), l))
        }
        (
            PlotInput::Eventplot {
                times, orientation, ..
            },
            ElementRole::Event,
        ) => {
            let mut l = observation_layer();
            match orientation {
                crate::coordinates::Orientation::Horizontal => {
                    l.x0 = Some(times.clone());
                    l.x1 = Some(times.clone());
                }
                crate::coordinates::Orientation::Vertical => {
                    l.y0 = Some(times.clone());
                    l.y1 = Some(times.clone());
                }
            }
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::segment_template(), l))
        }
        (
            PlotInput::Stem {
                position,
                value,
                orientation,
            },
            ElementRole::Stem,
        ) => {
            let mut l = observation_layer();
            match orientation {
                crate::coordinates::Orientation::Vertical => {
                    l.x0 = Some(position.clone());
                    l.x1 = Some(position.clone());
                    l.y1 = Some(value.clone().into());
                }
                crate::coordinates::Orientation::Horizontal => {
                    l.x1 = Some(value.clone().into());
                    l.y0 = Some(position.clone());
                    l.y1 = Some(position.clone());
                }
            }
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::segment_template(), l))
        }
        (
            PlotInput::Stem {
                position,
                value,
                orientation,
            },
            ElementRole::StemHead,
        ) => {
            let mut l = observation_layer();
            match orientation {
                crate::coordinates::Orientation::Vertical => {
                    l.x = Some(position.clone());
                    l.y = Some(value.clone().into());
                }
                crate::coordinates::Orientation::Horizontal => {
                    l.x = Some(value.clone().into());
                    l.y = Some(position.clone());
                }
            }
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::point(), l))
        }
        (PlotInput::Errorbar { x, y, .. }, ElementRole::Point) => {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.y = Some(y.clone());
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::point(), l))
        }
        (PlotInput::Errorbar { x, y, .. }, ElementRole::Line) => {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.y = Some(y.clone());
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::line(), l))
        }
        (
            PlotInput::Errorbar { x, y, .. },
            ElementRole::ErrorBar | ElementRole::ErrorCap | ElementRole::LimitMarker,
        ) => {
            let mut l = observation_layer();
            l.x = Some(x.clone());
            l.y = Some(y.clone());
            l.hue.clone_from(&p.hue);
            l.group.clone_from(&p.group);
            Ok((Element::segment_template(), l))
        }
        (
            PlotInput::PointInterval {
                estimate,
                category,
                bounds,
            },
            ElementRole::Point | ElementRole::ErrorBar,
        ) => {
            let category = category.axis(p.native_scale).map_err(|e| e.to_string())?;
            match bounds {
                crate::input::SuppliedIntervals::Single(bounds) => Ok(extract_interval_layer(
                    observation_layer(),
                    role,
                    category,
                    estimate,
                    bounds,
                    p.hue.clone(),
                )),
                crate::input::SuppliedIntervals::Levels(_) => {
                    if role == ElementRole::Point {
                        let mut l = observation_layer();
                        l.x = Some(estimate.clone().into());
                        l.y = Some(category);
                        l.hue.clone_from(&p.hue);
                        Ok((Element::point(), l))
                    } else {
                        Err("PointInterval::ErrorBar with multi-level IntervalBands cannot be flattened into a single segment declaration".to_owned())
                    }
                }
            }
        }
        (PlotInput::Forest {estimate,term,bounds,..},ElementRole::Point | ElementRole::ErrorBar) => {
            Ok(extract_interval_layer(observation_layer(), role, term.clone().into(), estimate, bounds, p.hue.clone()))
        }
        (PlotInput::Coefficient { input, term }, ElementRole::Point) => {
            let mut l = observation_layer();
            l.x = Some(input.values().clone().into());
            l.y = Some(term.clone().into());
            l.hue.clone_from(&p.hue);
            Ok((Element::point(), l))
        }
        (PlotInput::Coefficient { input, term }, ElementRole::ErrorBar) => {
            let Some(bounds) = input.bounds() else {
                return Err(
                    "Coefficient::ErrorBar has no interval bounds on this point-only coefficient declaration"
                        .to_owned(),
                );
            };
            let mut l = observation_layer();
            l.x0 = Some(bounds.lower().clone().into());
            l.x1 = Some(bounds.upper().clone().into());
            l.y0 = Some(term.clone().into());
            l.y1 = Some(term.clone().into());
            l.hue.clone_from(&p.hue);
            Ok((Element::segment_template(), l))
        }
        _ => Err(format!(
            "{}::{} is a derived or layout-coupled scientific sub-element that depends on its owning {} declaration and cannot be attached independently; reuse the owning primary Layer, inspect computed geometry via render_with_results(), or extract frozen vector content via output.drawn_element(ref)",
            desc.kind().name(),
            role.as_str(),
            desc.kind().name()
        )),
    }
}

pub(crate) fn read_element(
    desc: &PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    reference: &ElementRef,
) -> Result<ElementSnapshot> {
    if reference.selection().is_some() {
        return Err(Error::Data(
            "read_element() requires a declaration-level reference, not a member selection; call .declaration() first"
                .into(),
        ));
    }
    let (desc, _) = read_host(desc, reference)?;
    if let Some(tree) =
        local::LocalTree::component(desc, root, ancestors, placement, declaring_panel, reference)?
    {
        return Ok(ElementSnapshot::Element(
            tree.resolve(reference)?.element.try_snapshot()?,
        ));
    }
    let (target, canonical) =
        resolve_ref(desc, root, ancestors, placement, declaring_panel, reference)?;
    let snapshot: Result<_> = match target {
        ResolvedTarget::PrimaryRoot => Ok(ElementSnapshot::Layer(Layer {
            declaration: LayerDeclaration::Primary(desc.primary_snapshot(placement), None, None),
            reference: canonical,
        })),
        ResolvedTarget::PointLayer { vec_index, .. } => {
            let mut pl = desc.payload.point_layers[vec_index].clone();
            if let Some(rec) = desc.payload.element_overrides.get(&OverrideKey {
                instance: pl.identity.clone(),
                occurrence: None,
                selection: None,
            }) {
                if let Some(c) = rec
                    .point_layer_color
                    .or_else(|| rec.point_color.as_ref().and_then(ColorChannel::fixed_color))
                {
                    pl.color = Some(c);
                }
                if let Some(r) = rec.point_layer_radius {
                    pl.radius = Some(r);
                } else if let Some(r) = rec.point_size {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "clamped positive point layer radius"
                    )]
                    {
                        pl.radius = Some(r.round().max(1.0) as u32);
                    }
                }
                if let Some(a) = rec.point_layer_alpha.or(rec.opacity) {
                    pl.alpha = Some(a);
                }
            }
            Ok(ElementSnapshot::Layer(Layer {
                declaration: LayerDeclaration::Points(
                    super::reference::PointLayerSnapshot::capture(pl, desc)?,
                ),
                reference: canonical,
            }))
        }
        ResolvedTarget::BarPointLayer { vec_index, .. } => Ok(ElementSnapshot::Layer(Layer {
            declaration: LayerDeclaration::BarPoints(
                super::reference::PointLayerSnapshot::capture(
                    desc.payload.bar_point_layers[vec_index].clone(),
                    desc,
                )?,
            ),
            reference: canonical,
        })),
        ResolvedTarget::AuthoredRoot { vec_index, .. } => {
            let mut cloned = desc.payload.added_layers[vec_index]
                .as_authored()
                .expect("authored layer entry")
                .try_snapshot()?;
            let resolved_theme = (!desc.payload.element_overrides.is_empty())
                .then(|| desc.resolve_theme().ok())
                .flatten();
            if let Some(rec) = desc.payload.element_overrides.get(&OverrideKey {
                instance: cloned.id.clone(),
                occurrence: None,
                selection: None,
            }) {
                if let Some(v) = rec.visible {
                    cloned.visible = v;
                }
                if let Some(tf) = &rec.transform {
                    cloned.transform = Some(tf.clone());
                }
                if let Some(cl) = &rec.clip {
                    cloned.clip = cl.clone();
                }
                for child in &mut cloned.elements {
                    apply_local_record_to_snapshot_element(child, rec, resolved_theme.as_ref());
                }
            }
            apply_snapshot_element_overrides(
                &cloned.id,
                &mut cloned.elements,
                &desc.payload.element_overrides,
                resolved_theme.as_ref(),
            )?;
            cloned.freeze_sources(desc);
            cloned.from_read_element = true;
            Ok(ElementSnapshot::Layer(Layer {
                declaration: LayerDeclaration::Authored(Box::new(cloned)),
                reference: canonical,
            }))
        }
        ResolvedTarget::PrimaryChild {
            role, ref instance, ..
        } => {
            let side = canonical.side();
            let owner = ElementRef::layer(
                root,
                ancestors,
                placement,
                placement,
                LayerSlot::Primary,
                declaring_panel,
                declaring_panel,
            )
            .with_domain_revision(Some(primary_obs_revision(desc, placement)))
            .with_line_domain(desc.line_group_domain());
            let data_values = if desc.kind == PlotKind::PartialDependence {
                primary_child_data(desc, instance, role, side, &owner)
            } else {
                scope_primary_child_data(desc.kind, role, side, desc.primary_layer_data(&owner))
            };
            let props = element_properties_resolved(desc, placement, &target, &canonical);
            let rec = primary_child_record(desc, role, side, instance);
            let (mut el, authored_layer, dependency_error) =
                match build_closed_primary_child(desc, role, side) {
                    Ok((el, layer)) => (el, Some(Arc::new(layer)), None),
                    Err(dep_msg) => {
                        let placeholder = match role {
                            ElementRole::Line
                            | ElementRole::FitLine
                            | ElementRole::DensityCurve => Element::line(),
                            ElementRole::Segment
                            | ElementRole::Connector
                            | ElementRole::Stem
                            | ElementRole::InnerStick
                            | ElementRole::Quantile
                            | ElementRole::Extrema
                            | ElementRole::Whisker
                            | ElementRole::WhiskerCap
                            | ElementRole::Median
                            | ElementRole::ErrorBar
                            | ElementRole::ErrorCap
                            | ElementRole::LimitMarker
                            | ElementRole::ReferenceLine
                            | ElementRole::Rug
                            | ElementRole::Event => Element::segment_template(),
                            ElementRole::Band | ElementRole::Area | ElementRole::DensityFill => {
                                Element::ribbon_template()
                            }
                            ElementRole::DataLabel if desc.payload.point_labels.is_some() => {
                                Element::text("")
                            }
                            _ => Element::point(),
                        };
                        (placeholder, None, Some(dep_msg))
                    }
                };
            let resolved_theme = (!desc.payload.element_overrides.is_empty())
                .then(|| desc.resolve_theme().ok())
                .flatten();
            apply_local_record_to_snapshot_element(&mut el, &rec, resolved_theme.as_ref());
            el.closed_env = Some(Arc::new(ClosedElementEnv {
                data_values,
                properties: props,
                label_collection: desc.label_collection(role, placement),
                authored_layer,
                role_override: Some(role),
                dependency_error,
            }));
            Ok(ElementSnapshot::Element(el))
        }
        ResolvedTarget::ScientificRoot { vec_index, .. } => {
            let sci = desc.payload.added_layers[vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            let mut cloned = sci.source.primary_snapshot(&sci.source.identity);
            cloned.set_primary_visible(
                sci.source
                    .primary_visible_override()
                    .or((!sci.visible).then_some(false)),
            );
            Ok(ElementSnapshot::Layer(Layer {
                declaration: LayerDeclaration::Primary(
                    cloned,
                    sci.name.clone(),
                    sci.source_view.clone(),
                ),
                reference: canonical,
            }))
        }
        ResolvedTarget::ScientificChild {
            vec_index,
            slot,
            role,
            ref instance,
            ..
        } => {
            let sci = desc.payload.added_layers[vec_index]
                .as_scientific()
                .expect("scientific layer entry");
            let side = canonical.side();
            let sid = &sci.source.identity;
            let owner = ElementRef::layer(
                root,
                ancestors,
                placement,
                sid,
                desc.layer_mount(LayerSlot::Added(slot)),
                declaring_panel,
                declaring_panel,
            )
            .with_domain_revision(Some(primary_obs_revision(&sci.source, sid)))
            .with_line_domain(sci.source.line_group_domain());
            let data_values = if sci.source.kind == PlotKind::PartialDependence {
                primary_child_data(&sci.source, instance, role, side, &owner)
            } else {
                scope_primary_child_data(
                    sci.source.kind,
                    role,
                    side,
                    sci.source.primary_layer_data(&owner),
                )
            };
            let props = element_properties_resolved(desc, placement, &target, &canonical);
            let rec = primary_child_record(&sci.source, role, side, instance);
            let (mut el, authored_layer, dependency_error) =
                match build_closed_primary_child(&sci.source, role, side) {
                    Ok((el, mut layer)) => {
                        if let Some(cell) = &sci.source_view {
                            let spec = sci.source.facet_spec().ok_or_else(|| {
                                Error::Data(
                                    "source_view requires its original facet columns".into(),
                                )
                            })?;
                            layer.overlay_row_mask = super::overlay::RetainedRows::with_facet(
                                layer.overlay_row_mask.as_ref(),
                                spec,
                                cell,
                            )?;
                        }
                        (el, Some(Arc::new(layer)), None)
                    }
                    Err(dep_msg) => {
                        let placeholder = match role {
                            ElementRole::Line
                            | ElementRole::FitLine
                            | ElementRole::DensityCurve => Element::line(),
                            ElementRole::Segment
                            | ElementRole::Connector
                            | ElementRole::Stem
                            | ElementRole::InnerStick
                            | ElementRole::Quantile
                            | ElementRole::Extrema
                            | ElementRole::Whisker
                            | ElementRole::WhiskerCap
                            | ElementRole::Median
                            | ElementRole::ErrorBar
                            | ElementRole::ErrorCap
                            | ElementRole::LimitMarker
                            | ElementRole::ReferenceLine
                            | ElementRole::Rug
                            | ElementRole::Event => Element::segment_template(),
                            ElementRole::Band | ElementRole::Area | ElementRole::DensityFill => {
                                Element::ribbon_template()
                            }
                            ElementRole::DataLabel if sci.source.payload.point_labels.is_some() => {
                                Element::text("")
                            }
                            _ => Element::point(),
                        };
                        (placeholder, None, Some(dep_msg))
                    }
                };
            let resolved_theme = sci.source.resolve_theme().ok();
            apply_local_record_to_snapshot_element(&mut el, &rec, resolved_theme.as_ref());
            el.closed_env = Some(Arc::new(ClosedElementEnv {
                data_values,
                properties: props,
                label_collection: sci.source.label_collection(role, sid).map(|mut labels| {
                    labels.view.clone_from(&sci.source_view);
                    labels
                }),
                authored_layer,
                role_override: Some(role),
                dependency_error,
            }));
            Ok(ElementSnapshot::Element(el))
        }
        ResolvedTarget::AuthoredElement {
            vec_index,
            slot,
            ref path,
            ..
        } => {
            let layer = desc.payload.added_layers[vec_index]
                .as_authored()
                .expect("authored layer entry");
            let mut el = element_at_path(layer, path)
                .expect("resolved element")
                .try_snapshot()?;
            // Check non-isolated ancestor groups: inherit transform/clip, and detect
            // isolated multi-sibling blend coupling that prevents lossless extraction.
            let mut dependency_error = None;
            let mut inherited_transform = None;
            let mut siblings = layer.elements.as_slice();
            for &index in &path[..path.len() - 1] {
                crate::operation::check()?;
                let anc = &siblings[index];
                siblings = anc.get_elements().expect("resolved ancestor group");
                let is_isolated_blend = anc
                    .blend
                    .is_some_and(|b| b != crate::style::BlendMode::Normal)
                    || anc.isolation == Some(crate::style::Isolation::Isolate);
                let multi_sibling =
                    matches!(&anc.kind, ElementKind::Group { children: kids } if kids.len() > 1);
                if is_isolated_blend && multi_sibling {
                    dependency_error = Some(
                            "element belongs to an isolated/blended multi-sibling Group and cannot be extracted independently without breaking compositing; read the owning Group or Layer instead"
                                .to_owned(),
                        );
                    break;
                }
                // A complete inner transform replaces the outer frame.
                inherited_transform = anc.get_transform().or(inherited_transform);
                if el.clip.is_none() {
                    el.clip.clone_from(&anc.clip);
                }
            }
            if el.transform.is_none() {
                el.transform = inherited_transform.cloned();
            }
            let resolved_theme = (!desc.payload.element_overrides.is_empty())
                .then(|| desc.resolve_theme().ok())
                .flatten();
            apply_snapshot_element_overrides(
                &layer.id,
                std::slice::from_mut(&mut el),
                &desc.payload.element_overrides,
                resolved_theme.as_ref(),
            )?;
            let owner = ElementScope {
                root,
                ancestors,
                placement,
                declaring_panel,
                active_panel: declaring_panel,
            }
            .authored_owner(desc, LayerSlot::Added(slot), layer);
            let data_values = authored_leaf_data(layer, &el, &owner, desc);
            let props = element_properties_resolved(desc, placement, &target, &canonical);
            layer.freeze_element_sources(&mut el, desc);
            let bindings = || {
                let mut closed = layer.closed_bindings();
                if closed.stat.is_some() {
                    closed.refresh_stat();
                } else {
                    closed.freeze_columns(layer.binding_sources(desc));
                }
                if layer.panel_annotation().is_some() {
                    closed.facet_target.clone_from(&layer.facet_target);
                }
                Arc::new(closed)
            };
            let closed_layer = match &desc.panel_root {
                Some(root) => Arc::clone(root.readback().bindings.get_or_init(bindings)),
                None => bindings(),
            };
            el.closed_env = Some(Arc::new(ClosedElementEnv {
                data_values,
                properties: props,
                label_collection: None,
                authored_layer: Some(closed_layer),
                role_override: None,
                dependency_error,
            }));
            Ok(ElementSnapshot::Element(el))
        }
    };
    let mut snapshot = snapshot?;
    // Source-row identities can renew the observation domain without
    // replacing the Line leaf. Return the same current ref as a fresh query.
    path_text::bind_installed_snapshot(
        desc,
        path_text::Scope {
            root,
            ancestors,
            placement,
            declaring_panel,
        },
        &mut snapshot,
    )?;
    Ok(snapshot)
}

// ── Atomic batch edit validation & execution ─────────────────────────────────

pub(crate) fn validate_edit_batch_shape(edits: &[ElementEdit]) -> Result<()> {
    if edits.is_empty() {
        return Err(Error::Data(
            "edit_elements() requires at least one explicit edit field".into(),
        ));
    }
    let mut seen: Vec<ElementEditField> = Vec::with_capacity(edits.len());
    let mut text_has_style = false;
    let mut text_has_layout = false;
    for edit in edits {
        let f = edit.field;
        if f == ElementEditField::FillPattern {
            if let ElementEditValue::Paint(paint) = &edit.value {
                if !matches!(paint, crate::style::Paint::Hatch(_)) {
                    return Err(Error::Data(
                        "fill_pattern only accepts a Paint::hatch value; use fill for solid, gradient, or tile paints"
                            .into(),
                    ));
                }
            }
        }
        if f == ElementEditField::Text {
            if let ElementEditValue::Text(t) = &edit.value {
                t.validate_content("element text edit")?;
                text_has_style = t.get_style().is_some();
                text_has_layout = t.get_layout().is_some();
            }
        }
        if seen.contains(&f) {
            return Err(Error::Data(
                format!("duplicate edit field '{}' in atomic edit batch", f.as_str()).into(),
            ));
        }
        for &prev in &seen {
            if prev.conflicts_with(f) {
                return Err(Error::Data(
                    format!(
                        "conflicting edit fields '{}' and '{}' cannot appear in the same atomic edit batch",
                        prev.as_str(),
                        f.as_str()
                    )
                    .into(),
                ));
            }
        }
        seen.push(f);
    }
    if text_has_style {
        for &f in &seen {
            if matches!(
                f,
                ElementEditField::TextStyle
                    | ElementEditField::TextColor
                    | ElementEditField::FontSize
                    | ElementEditField::Family
                    | ElementEditField::Weight
                    | ElementEditField::LineHeight
            ) {
                return Err(Error::Data(
                    format!(
                        "conflicting edit fields 'text' (with explicit style) and '{}' cannot appear in the same atomic edit batch",
                        f.as_str()
                    )
                    .into(),
                ));
            }
        }
    }
    if text_has_layout {
        for &f in &seen {
            if matches!(
                f,
                ElementEditField::TextLayout
                    | ElementEditField::Rotation
                    | ElementEditField::TextAnchor
                    | ElementEditField::TextOffset
            ) {
                return Err(Error::Data(
                    format!(
                        "conflicting edit fields 'text' (with explicit layout) and '{}' cannot appear in the same atomic edit batch",
                        f.as_str()
                    )
                    .into(),
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn edit_is_mapped(edit: &ElementEdit) -> bool {
    is_mapped_value(&edit.value)
}

fn is_mapped_value(val: &ElementEditValue) -> bool {
    match val {
        ElementEditValue::ColorChannel(ch) => !matches!(ch, ColorChannel::Fixed(_)),
        ElementEditValue::SizeMapped(_, _) | ElementEditValue::WidthMapped(_, _) => true,
        ElementEditValue::Alpha(a) => !a.is_theme() && a.get_fixed().is_none(),
        _ => false,
    }
}

fn ancestry_ids(
    desc: &PlotDescription,
    placement: &InstanceId,
    target: &ResolvedTarget,
) -> Vec<InstanceId> {
    match target {
        ResolvedTarget::PrimaryRoot => vec![placement.clone()],
        ResolvedTarget::PrimaryChild { instance, .. } => vec![placement.clone(), instance.clone()],
        ResolvedTarget::PointLayer { vec_index, .. } => {
            vec![desc.payload.point_layers[*vec_index].identity.clone()]
        }
        ResolvedTarget::BarPointLayer { vec_index, .. } => {
            vec![desc.payload.bar_point_layers[*vec_index].identity.clone()]
        }
        ResolvedTarget::AuthoredRoot { vec_index, .. }
        | ResolvedTarget::ScientificRoot { vec_index, .. } => {
            vec![desc.payload.added_layers[*vec_index].id().clone()]
        }
        ResolvedTarget::ScientificChild {
            vec_index,
            instance,
            ..
        } => {
            vec![
                desc.payload.added_layers[*vec_index].id().clone(),
                instance.clone(),
            ]
        }
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => {
            let layer = desc.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer entry");
            let mut ids = vec![layer.id.clone()];
            for len in 1..=path.len() {
                ids.push(
                    element_at_path(layer, &path[..len])
                        .expect("ancestor")
                        .id
                        .clone(),
                );
            }
            ids
        }
    }
}

fn clear_decl_override(
    map: &mut HashMap<OverrideKey, LocalEditRecord>,
    instance: &InstanceId,
    clear_fn: impl FnOnce(&mut LocalEditRecord),
) {
    let key = OverrideKey {
        instance: instance.clone(),
        occurrence: None,
        selection: None,
    };
    if let Some(rec) = map.get_mut(&key) {
        clear_fn(rec);
        if rec.is_empty() {
            map.remove(&key);
        }
    }
}

fn apply_decl_override(
    map: &mut HashMap<OverrideKey, LocalEditRecord>,
    instance: &InstanceId,
    edit: &ElementEdit,
) {
    let key = OverrideKey {
        instance: instance.clone(),
        occurrence: None,
        selection: None,
    };
    if matches!(edit.value, ElementEditValue::Clear) {
        if let Some(rec) = map.get_mut(&key) {
            rec.apply(edit);
            if rec.is_empty() {
                map.remove(&key);
            }
        }
        return;
    }
    let rec = map.entry(key.clone()).or_default();
    rec.apply(edit);
    if rec.is_empty() {
        map.remove(&key);
    }
}

fn clear_record_stroke_subfields(rec: &mut LocalEditRecord) {
    rec.line_color = None;
    rec.line_width = None;
    rec.line_width_mapped = None;
    rec.line_pattern = None;
    rec.line_cap = None;
    rec.line_join = None;
    rec.miter_limit = None;
}

fn clear_record_text_style_subfields(rec: &mut LocalEditRecord) {
    rec.text_style = None;
    rec.text_color = None;
    rec.font_size = None;
    rec.family = None;
    rec.weight = None;
    rec.line_height = None;
}

fn clear_record_text_layout_subfields(rec: &mut LocalEditRecord) {
    rec.text_layout = None;
    rec.rotation = None;
    rec.text_anchor = None;
    rec.text_offset = None;
}

fn validate_color_channel_len(
    field: ElementEditField,
    ch: &ColorChannel,
    expected_len: usize,
) -> Result<()> {
    match ch {
        ColorChannel::Fixed(_) => Ok(()),
        ColorChannel::Literal(v) => {
            if v.len() != expected_len {
                return Err(Error::Data(
                    format!(
                        "mapped '{}' length ({}) does not match target row count ({expected_len})",
                        field.as_str(),
                        v.len()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        ColorChannel::Numeric { values, .. } => {
            if values.len() != expected_len {
                return Err(Error::Data(
                    format!(
                        "mapped '{}' length ({}) does not match target row count ({expected_len})",
                        field.as_str(),
                        values.len()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        ColorChannel::Categorical(cats) => {
            if cats.len() != expected_len {
                return Err(Error::Data(
                    format!(
                        "mapped '{}' length ({}) does not match target row count ({expected_len})",
                        field.as_str(),
                        cats.len()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        ColorChannel::Components { values, scale, .. } => {
            if values.len() != scale.arity() {
                return Err(Error::Data(
                    format!(
                        "mapped '{}' component count ({}) does not match scale arity ({})",
                        field.as_str(),
                        values.len(),
                        scale.arity()
                    )
                    .into(),
                ));
            }
            for col in values {
                if col.len() != expected_len {
                    return Err(Error::Data(
                        format!(
                            "mapped '{}' component length ({}) does not match target row count ({expected_len})",
                            field.as_str(),
                            col.len()
                        )
                        .into(),
                    ));
                }
            }
            Ok(())
        }
    }
}

pub(crate) fn validate_primary_child_edit(
    desc: &PlotDescription,
    role: ElementRole,
    edit: &ElementEdit,
) -> Result<()> {
    use ElementEditField as F;
    use ElementEditValue as V;
    match (edit.field, &edit.value) {
        (F::EdgeAlpha | F::TextAlpha, V::Alpha(enc))
            if !enc.is_theme() && enc.get_fixed().is_none() =>
        {
            Err(Error::Data(
                format!(
                    "'{}' does not own a native mapped alpha channel; pass a fixed alpha or Theme",
                    edit.field.as_str()
                )
                .into(),
            ))
        }
        (F::PointAlpha | F::LineAlpha | F::FillAlpha, V::Alpha(enc)) => {
            let target = alpha_target_for_field(edit.field).expect("alpha field");
            match desc.alpha_role_ownership(target) {
                AlphaRoleOwnership::SingleRole(owner) if owner == role => {
                    desc.validate_alpha_encoding_atomic(target, enc)
                }
                AlphaRoleOwnership::JointRoot => {
                    if !enc.is_theme() && enc.get_fixed().is_none() {
                        return Err(Error::Data(
                            format!(
                                "mapped '{}' on {} is jointly owned across multiple roles; edit the owning layer root for mapped alpha or pass a fixed alpha for role '{}'",
                                edit.field.as_str(),
                                desc.kind().name(),
                                role.as_str()
                            )
                            .into(),
                        ));
                    }
                    Ok(())
                }
                _ => {
                    if !enc.is_theme() && enc.get_fixed().is_none() {
                        return Err(Error::Data(
                            format!(
                                "role '{}' on {} does not own a native mapped '{}' channel; pass a fixed alpha",
                                role.as_str(),
                                desc.kind().name(),
                                edit.field.as_str()
                            )
                            .into(),
                        ));
                    }
                    Ok(())
                }
            }
        }
        (F::LineColor | F::FillColor | F::EdgeColor | F::TextColor, V::ColorChannel(ch))
            if !matches!(ch, ColorChannel::Fixed(_)) =>
        {
            Err(Error::Data(
                format!(
                    "'{}' does not own a native mapped color channel; pass a fixed color",
                    edit.field.as_str()
                )
                .into(),
            ))
        }
        (F::PointColor, V::Clear)
            if desc.kind == PlotKind::Dumbbell && role == ElementRole::Endpoint =>
        {
            Err(Error::Data(
                "dumbbell endpoint 'point_color' is a required constructor color and cannot be cleared on the whole declaration; pass a fixed color or edit a member selection"
                    .into(),
            ))
        }
        (F::PointColor, V::ColorChannel(ch)) if !matches!(ch, ColorChannel::Fixed(_)) => {
            if !matches!(desc.kind, PlotKind::Scatter | PlotKind::Strip)
                || role != ElementRole::Point
            {
                return Err(Error::Data(
                    format!(
                        "role '{}' on {} does not own a native mapped 'point_color' channel; pass a fixed color",
                        role.as_str(),
                        desc.kind().name()
                    )
                    .into(),
                ));
            }
            validate_color_channel_len(edit.field, ch, desc.row_count())
        }
        (F::PointSize, V::SizeMapped(vals, _)) => {
            if !matches!(desc.kind, PlotKind::Scatter | PlotKind::Strip)
                || role != ElementRole::Point
            {
                return Err(Error::Data(
                    format!(
                        "role '{}' on {} does not own a native mapped 'point_size' channel; pass a fixed size",
                        role.as_str(),
                        desc.kind().name()
                    )
                    .into(),
                ));
            }
            if vals.len() != desc.row_count() {
                return Err(Error::Data(
                    format!(
                        "mapped 'point_size' length ({}) does not match target row count ({})",
                        vals.len(),
                        desc.row_count()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        (F::LineWidth, V::WidthMapped(vals, _)) => {
            if desc.kind != PlotKind::Line || role != ElementRole::Line {
                return Err(Error::Data(
                    format!(
                        "role '{}' on {} does not own a native mapped 'line_width' channel; pass a fixed width",
                        role.as_str(),
                        desc.kind().name()
                    )
                    .into(),
                ));
            }
            if vals.len() != desc.row_count() {
                return Err(Error::Data(
                    format!(
                        "mapped 'line_width' length ({}) does not match target row count ({})",
                        vals.len(),
                        desc.row_count()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(crate) fn validate_primary_root_edit(desc: &PlotDescription, edit: &ElementEdit) -> Result<()> {
    let plan = primary_root_field_plan(desc);
    if plan.joint_alpha.contains(&edit.field) {
        if let ElementEditValue::Alpha(enc) = &edit.value {
            let target = alpha_target_for_field(edit.field).expect("joint alpha field");
            return desc.validate_alpha_encoding_atomic(target, enc);
        }
        return Ok(());
    }
    if let Some(&child_idx) = plan.delegates.get(&edit.field) {
        let (c_role, _, _) = plan.children_meta[child_idx];
        return validate_primary_child_edit(desc, c_role, edit);
    }
    Ok(())
}

fn validate_authored_element_edit(
    layer: &AuthoredLayer,
    el: &Element,
    edit: &ElementEdit,
) -> Result<()> {
    use ElementEditField as F;
    use ElementEditValue as V;
    match (edit.field, &edit.value) {
        (
            F::PointAlpha | F::LineAlpha | F::FillAlpha | F::EdgeAlpha | F::TextAlpha,
            V::Alpha(enc),
        ) if !enc.is_theme() && enc.get_fixed().is_none() => Err(Error::Data(
            format!(
                "authored layer element '{}' does not own a native mapped '{}' channel; pass a fixed alpha or Theme",
                el.role().as_str(),
                edit.field.as_str()
            )
            .into(),
        )),
        (F::LineColor | F::FillColor | F::EdgeColor | F::TextColor, V::ColorChannel(ch))
            if !matches!(ch, ColorChannel::Fixed(_)) =>
        {
            Err(Error::Data(
                format!(
                    "'{}' does not own a native mapped color channel; pass a fixed color",
                    edit.field.as_str()
                )
                .into(),
            ))
        }
        (F::PointColor, V::ColorChannel(ch)) if !matches!(ch, ColorChannel::Fixed(_)) => {
            if !is_unique_authored_point_owner(layer, el) {
                return Err(Error::Data(
                    "mapped 'point_color' on an authored layer requires a single Point element in that layer"
                        .into(),
                ));
            }
            let Some(exp) = layer.row_count() else {
                return Err(Error::Data(
                    "mapped 'point_color' requires row-oriented data on the owning authored layer"
                        .into(),
                ));
            };
            validate_color_channel_len(edit.field, ch, exp)
        }
        (F::PointSize, V::SizeMapped(vals, _)) => {
            if !is_unique_authored_point_owner(layer, el) {
                return Err(Error::Data(
                    "mapped 'point_size' on an authored layer requires a single Point element in that layer"
                        .into(),
                ));
            }
            let Some(exp) = layer.row_count() else {
                return Err(Error::Data(
                    "mapped 'point_size' requires row-oriented data on the owning authored layer"
                        .into(),
                ));
            };
            if vals.len() != exp {
                return Err(Error::Data(
                    format!(
                        "mapped 'point_size' length ({}) does not match target row count ({exp})",
                        vals.len()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        (F::LineWidth, V::WidthMapped(vals, _)) => {
            if !is_unique_authored_line_owner(layer, el) {
                return Err(Error::Data(
                    "mapped 'line_width' on an authored layer requires a single Line element in that layer"
                        .into(),
                ));
            }
            let Some(exp) = layer.row_count() else {
                return Err(Error::Data(
                    "mapped 'line_width' requires row-oriented data on the owning authored layer"
                        .into(),
                ));
            };
            if vals.len() != exp {
                return Err(Error::Data(
                    format!(
                        "mapped 'line_width' length ({}) does not match target row count ({exp})",
                        vals.len()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        (F::Text, V::Clear) if el.get_bracket().is_some() => Ok(()),
        (F::Text, V::Clear) if el.kind.declared_text().is_some() => Err(Error::Data(
            "required 'text' content on a Text element cannot be cleared to None".into(),
        )),
        (F::Text, V::Text(t)) if el.kind.declared_text().is_some() => {
            if !t.is_provided() {
                return Err(Error::Data(
                    "text replacement requires non-unset display source".into(),
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(crate) fn apply_primary_child_edit(
    desc: &mut PlotDescription,
    role: ElementRole,
    side: Option<ElementSide>,
    instance: &InstanceId,
    edit: &ElementEdit,
) -> Result<()> {
    use ElementEditField as F;
    use ElementEditValue as V;
    match (edit.field, &edit.value) {
        (F::PointAlpha | F::LineAlpha | F::FillAlpha, val) => {
            let target = alpha_target_for_field(edit.field).expect("alpha field");
            if desc.alpha_role_ownership(target) == AlphaRoleOwnership::SingleRole(role)
                && !(desc.kind == PlotKind::PartialDependence
                    && desc.payload.primary_child_ids.get(role, side, 1) == Some(instance))
            {
                let enc = match val {
                    V::Alpha(a) => a.clone(),
                    _ => AlphaEncoding::theme(),
                };
                desc.replace_alpha(target, enc);
                clear_decl_override(&mut desc.payload_mut().element_overrides, instance, |rec| {
                    match target {
                        AlphaTarget::Point => rec.point_alpha = None,
                        AlphaTarget::Line => rec.line_alpha = None,
                        AlphaTarget::Fill => rec.fill_alpha = None,
                    }
                });
                return Ok(());
            }
        }
        (F::PointColor, val)
            if matches!(desc.kind, PlotKind::Scatter | PlotKind::Strip)
                && role == ElementRole::Point =>
        {
            match val {
                V::Clear => desc.set_point_color(None),
                V::ColorChannel(c) => desc.set_point_color(Some(c.clone())),
                _ => {}
            }
            clear_decl_override(&mut desc.payload_mut().element_overrides, instance, |rec| {
                rec.point_color = None;
            });
            return Ok(());
        }
        (F::PointColor, val) if desc.kind == PlotKind::Beeswarm && role == ElementRole::Point => {
            let p = desc.payload_mut();
            let input = Arc::make_mut(&mut p.input);
            if let PlotInput::Beeswarm { color, .. } = input {
                if !matches!(color, Some(crate::scales::ColorSource::Numeric(_))) {
                    match val {
                        V::Clear => *color = None,
                        V::ColorChannel(ColorChannel::Fixed(c)) => {
                            *color = Some(crate::scales::ColorSource::Fixed(*c));
                        }
                        _ => {}
                    }
                    clear_decl_override(&mut p.element_overrides, instance, |rec| {
                        rec.point_color = None;
                    });
                    desc.renew_role(crate::data::DataRole::PointColor);
                    return Ok(());
                }
            }
        }
        (F::PointColor, val)
            if desc.kind == PlotKind::Dumbbell && role == ElementRole::Endpoint =>
        {
            if matches!(val, V::Clear) {
                return Err(Error::Data(
                    "dumbbell endpoint 'point_color' is a required constructor color and cannot be cleared on the whole declaration"
                        .into(),
                ));
            }
            if let V::ColorChannel(ColorChannel::Fixed(c)) = val {
                let p = desc.payload_mut();
                let input = Arc::make_mut(&mut p.input);
                if let PlotInput::Dumbbell { endpoints, .. } = input {
                    match side {
                        Some(ElementSide::Left) => endpoints.set_left_color(*c),
                        Some(ElementSide::Right) => endpoints.set_right_color(*c),
                        _ => {}
                    }
                    clear_decl_override(&mut p.element_overrides, instance, |rec| {
                        rec.point_color = None;
                    });
                    return Ok(());
                }
            }
        }
        (F::PointSize, val)
            if matches!(desc.kind, PlotKind::Scatter | PlotKind::Strip)
                && role == ElementRole::Point =>
        {
            match val {
                V::Clear => desc.set_point_size(None),
                V::Float(r) => desc.set_point_size(Some(PointSizeDeclaration::Fixed(*r))),
                V::SizeMapped(vals, sc) => {
                    desc.set_point_size(Some(PointSizeDeclaration::Mapped(
                        vals.clone(),
                        sc.clone(),
                    )));
                }
                _ => {}
            }
            clear_decl_override(&mut desc.payload_mut().element_overrides, instance, |rec| {
                rec.point_size = None;
                rec.point_size_mapped = None;
            });
            return Ok(());
        }
        (F::PointShape, val)
            if primary_single_point_role(desc.kind, desc.raw_overlay) == Some(role) =>
        {
            match val {
                V::Clear => desc.set_primary_point_shape(None),
                V::PointShape(s) => desc.set_primary_point_shape(Some(s.clone())),
                _ => {}
            }
            clear_decl_override(&mut desc.payload_mut().element_overrides, instance, |rec| {
                rec.point_shape = None;
            });
            return Ok(());
        }
        (F::PointOutline, val)
            if primary_single_point_role(desc.kind, desc.raw_overlay) == Some(role) =>
        {
            match val {
                V::Clear => desc.set_primary_point_outline(StyleOverride::Inherited),
                V::StrokeOverride(st) => desc.set_primary_point_outline(st.clone()),
                _ => {}
            }
            return Ok(());
        }
        (F::PathEffects, val)
            if matches!(desc.kind, PlotKind::Scatter | PlotKind::Strip)
                && role == ElementRole::Point =>
        {
            match val {
                V::Clear => desc.set_primary_path_effects(Vec::new()),
                V::PathEffects(list) => desc.set_primary_path_effects(list.clone()),
                _ => {}
            }
            clear_decl_override(&mut desc.payload_mut().element_overrides, instance, |rec| {
                rec.path_effects = None;
            });
            return Ok(());
        }
        (F::LineWidth, val) if desc.kind == PlotKind::Line && role == ElementRole::Line => {
            match val {
                V::Clear => desc.set_line_width(None),
                V::Float(w) => desc.set_line_width(Some(LineWidthDeclaration::Fixed(*w))),
                V::WidthMapped(vals, sc) => {
                    desc.set_line_width(Some(LineWidthDeclaration::Mapped(
                        vals.clone(),
                        sc.clone(),
                    )));
                }
                _ => {}
            }
            clear_decl_override(&mut desc.payload_mut().element_overrides, instance, |rec| {
                rec.line_width = None;
                rec.line_width_mapped = None;
            });
            return Ok(());
        }
        (F::Stroke, _) if desc.kind == PlotKind::Line && role == ElementRole::Line => {
            desc.set_line_width(None);
        }
        (F::SignificanceMarkStyle, val) if role == ElementRole::Significance => {
            match val {
                V::Clear => desc.set_significance_mark_style(None),
                V::SignificanceMarkStyle(st) => desc.set_significance_mark_style(Some(*st)),
                _ => {}
            }
            clear_decl_override(&mut desc.payload_mut().element_overrides, instance, |rec| {
                rec.significance_mark_style = None;
            });
            return Ok(());
        }
        _ => {}
    }
    apply_decl_override(&mut desc.payload_mut().element_overrides, instance, edit);
    Ok(())
}

pub(crate) fn apply_primary_root_edit(
    desc: &mut PlotDescription,
    placement: &InstanceId,
    edit: &ElementEdit,
) -> Result<()> {
    use ElementEditField as F;
    use ElementEditValue as V;
    let plan = primary_root_field_plan(desc);
    if plan.joint_alpha.contains(&edit.field) {
        let target = alpha_target_for_field(edit.field).expect("joint alpha field");
        let enc = match &edit.value {
            V::Alpha(a) => a.clone(),
            _ => AlphaEncoding::theme(),
        };
        desc.replace_alpha(target, enc);
        clear_decl_override(
            &mut desc.payload_mut().element_overrides,
            placement,
            |rec| match target {
                AlphaTarget::Point => rec.point_alpha = None,
                AlphaTarget::Line => rec.line_alpha = None,
                AlphaTarget::Fill => rec.fill_alpha = None,
            },
        );
        return Ok(());
    }
    if let Some(&child_idx) = plan.delegates.get(&edit.field) {
        let (c_role, c_side, c_ord) = plan.children_meta[child_idx];
        let cid = desc
            .payload
            .primary_child_ids
            .get(c_role, c_side, c_ord)
            .expect("seeded child id")
            .clone();
        return apply_primary_child_edit(desc, c_role, c_side, &cid, edit);
    }
    match (edit.field, &edit.value) {
        (F::Visible, V::Bool(b)) => {
            desc.set_primary_visible(Some(*b));
            clear_decl_override(
                &mut desc.payload_mut().element_overrides,
                placement,
                |rec| {
                    rec.visible = None;
                },
            );
        }
        (F::Visible, V::Clear) => {
            desc.set_primary_visible(None);
            clear_decl_override(
                &mut desc.payload_mut().element_overrides,
                placement,
                |rec| {
                    rec.visible = None;
                },
            );
        }
        (F::PathEffects, V::Clear) => {
            desc.set_primary_path_effects(Vec::new());
            clear_decl_override(
                &mut desc.payload_mut().element_overrides,
                placement,
                |rec| {
                    rec.path_effects = None;
                },
            );
        }
        (F::PathEffects, V::PathEffects(pe)) => {
            desc.set_primary_path_effects(pe.clone());
            clear_decl_override(
                &mut desc.payload_mut().element_overrides,
                placement,
                |rec| {
                    rec.path_effects = None;
                },
            );
        }
        _ => {
            apply_decl_override(&mut desc.payload_mut().element_overrides, placement, edit);
        }
    }
    Ok(())
}

pub(crate) fn apply_point_layer_edit(
    desc: &mut PlotDescription,
    vec_index: usize,
    edit: &ElementEdit,
) {
    use ElementEditField as F;
    use ElementEditValue as V;
    let id = desc.payload.point_layers[vec_index].identity.clone();
    let p = desc.payload_mut();
    let pl = &mut p.point_layers[vec_index];
    match (edit.field, &edit.value) {
        (F::PointLayerColor, V::Clear) => {
            pl.color = None;
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_color = None;
            });
        }
        (F::PointLayerColor, V::Color(c)) => {
            pl.color = Some(*c);
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_color = None;
            });
        }
        (F::PointLayerRadius, V::Clear) => {
            pl.radius = None;
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_radius = None;
            });
        }
        (F::PointLayerRadius, V::U32(u)) => {
            pl.radius = Some(*u);
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_radius = None;
            });
        }
        (F::PointLayerAlpha, V::Clear) => {
            pl.alpha = None;
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_alpha = None;
            });
        }
        (F::PointLayerAlpha, V::Float(a)) => {
            pl.alpha = Some(*a);
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_alpha = None;
            });
        }
        (F::TextLayout, V::Clear) if pl.bound_labels().is_none() => {
            pl.label_layout = None;
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                clear_record_text_layout_subfields(r);
            });
        }
        (F::TextLayout, V::TextLayout(tl)) if pl.bound_labels().is_none() => {
            pl.label_layout = Some(tl.clone());
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                clear_record_text_layout_subfields(r);
            });
        }
        _ => {
            apply_decl_override(&mut p.element_overrides, &id, edit);
        }
    }
}

pub(crate) fn apply_bar_point_layer_edit(
    desc: &mut PlotDescription,
    vec_index: usize,
    edit: &ElementEdit,
) {
    use ElementEditField as F;
    use ElementEditValue as V;
    let id = desc.payload.bar_point_layers[vec_index].identity.clone();
    let p = desc.payload_mut();
    let bpl = &mut p.bar_point_layers[vec_index];
    match (edit.field, &edit.value) {
        (F::PointLayerColor, V::Clear) => {
            bpl.color = None;
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_color = None;
            });
        }
        (F::PointLayerColor, V::Color(c)) => {
            bpl.color = Some(*c);
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_color = None;
            });
        }
        (F::PointLayerRadius, V::Clear) => {
            bpl.radius = None;
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_radius = None;
            });
        }
        (F::PointLayerRadius, V::U32(u)) => {
            bpl.radius = Some(*u);
            clear_decl_override(&mut p.element_overrides, &id, |r| {
                r.point_layer_radius = None;
            });
        }
        _ => {
            apply_decl_override(&mut p.element_overrides, &id, edit);
        }
    }
}

pub(crate) fn apply_authored_element_edit(
    desc: &mut PlotDescription,
    vec_index: usize,
    path: &[usize],
    edit: &ElementEdit,
) -> Result<()> {
    use ElementEditField as F;
    use ElementEditValue as V;
    let p = desc.payload_mut();
    let layer = p.added_layers[vec_index]
        .as_authored_mut()
        .expect("authored layer entry");
    let el = element_at_path(layer, path).expect("resolved element");
    let eid = el.id.clone();
    let unique_point = is_unique_authored_point_owner(layer, el);
    let unique_line = is_unique_authored_line_owner(layer, el);
    // Only a scientific layer can own a mapped channel. Fixed directives
    // otherwise write the very same Element slots as local panel edits.
    match (edit.field, &edit.value) {
        (F::PointColor, V::Clear) if unique_point => {
            layer.point_color = None;
            layer.bump_role(crate::data::DataRole::PointColor);
            element_at_path_mut(layer, path).expect("el").fill = StyleOverride::Inherited;
            clear_decl_override(&mut p.element_overrides, &eid, |r| r.point_color = None);
        }
        (F::PointColor, V::ColorChannel(c)) if unique_point => {
            layer.point_color = Some(c.clone());
            layer.bump_role(crate::data::DataRole::PointColor);
            element_at_path_mut(layer, path).expect("el").fill = StyleOverride::Inherited;
            clear_decl_override(&mut p.element_overrides, &eid, |r| r.point_color = None);
        }
        (F::PointSize, V::SizeMapped(v, s)) if unique_point => {
            element_at_path_mut(layer, path).expect("el").point_radius = None;
            layer.point_size = Some((v.clone(), s.clone()));
            layer.bump_role(crate::data::DataRole::PointSize);
            clear_decl_override(&mut p.element_overrides, &eid, |r| {
                r.point_size = None;
                r.point_size_mapped = None;
            });
        }
        (F::LineWidth, V::WidthMapped(v, s)) if unique_line => {
            layer.line_width = Some((v.clone(), s.clone()));
            layer.bump_role(crate::data::DataRole::LineWidth);
            clear_decl_override(&mut p.element_overrides, &eid, |r| {
                r.line_width = None;
                r.line_width_mapped = None;
            });
        }
        _ => {
            if unique_line
                && matches!(edit.field, F::Stroke | F::LineWidth)
                && layer.line_width.take().is_some()
            {
                layer.bump_role(crate::data::DataRole::LineWidth);
            }
            if unique_point && edit.field == F::PointSize && layer.point_size.take().is_some() {
                layer.bump_role(crate::data::DataRole::PointSize);
            }
            let key = OverrideKey {
                instance: eid,
                occurrence: None,
                selection: None,
            };
            let mut record = p.element_overrides.remove(&key).unwrap_or_default();
            let el = element_at_path_mut(layer, path).expect("resolved element");
            apply_element_field(el, &mut record, edit)?;
            if !record.is_empty() {
                p.element_overrides.insert(key, record);
            }
        }
    }
    Ok(())
}

/// Keep native optional paints sparse, so a width edit does not freeze a
/// donor's theme color or replace the original dash pattern on extraction.
fn edit_guide_field(el: &mut Element, record: &mut LocalEditRecord, edit: &ElementEdit) -> bool {
    use ElementEditField as F;
    use ElementEditValue as V;
    let ElementKind::Guide { guide } = &mut el.kind else {
        return false;
    };
    let native_fill = matches!(el.fill, StyleOverride::Inherited) && record.fill_pattern.is_none();
    let native_stroke = matches!(el.stroke, StyleOverride::Inherited);
    let native_alpha = if guide.is_band() {
        native_fill
    } else {
        native_stroke
    };
    let mut color = guide.get_color();
    let mut width = guide.get_width();
    let mut pattern = guide.get_pattern();
    let mut fill = guide.get_fill();
    let mut alpha = guide.get_alpha();
    match (edit.field, &edit.value) {
        (F::LineColor, V::ColorChannel(ColorChannel::Fixed(c))) if native_stroke => {
            color = Some(*c);
        }
        (F::LineColor, V::Clear) if native_stroke => color = None,
        (F::LinePattern, V::LinePattern(p)) if native_stroke => pattern = Some(p.clone()),
        (F::LinePattern, V::Clear) if native_stroke => pattern = None,
        (F::LineWidth, V::Float(w)) if native_stroke => {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "only exactly representable widths occupy the f32 guide slot"
            )]
            let narrow = *w as f32;
            if f64::from(narrow).to_bits() != w.to_bits() {
                return false;
            }
            width = Some(narrow);
            record.line_width = None;
        }
        (F::LineWidth, V::Clear) if native_stroke => {
            width = None;
            record.line_width = None;
        }
        (F::FillColor, V::ColorChannel(ColorChannel::Fixed(c))) if native_fill => fill = Some(*c),
        (F::FillColor, V::Clear) if native_fill => fill = None,
        (F::LineAlpha | F::FillAlpha, value) if native_alpha => {
            alpha = match value {
                V::Clear => None,
                V::Alpha(a) => a.get_fixed(),
                _ => return false,
            };
        }
        _ => return false,
    }
    guide.replace_visual(color, width, pattern, fill, alpha);
    true
}

fn apply_element_field(
    el: &mut Element,
    r: &mut LocalEditRecord,
    edit: &ElementEdit,
) -> Result<()> {
    use ElementEditField as F;
    use ElementEditValue as V;
    if edit_guide_field(el, r, edit) {
        return Ok(());
    }
    if let ElementKind::Crossbar { spec } = &mut el.kind {
        if edit.field == F::BodyWidth {
            match &edit.value {
                V::Float(v) => {
                    spec.body_width = Some(crate::plots::MarkWidth::slot(*v)?);
                    r.body_width = Some(*v);
                }
                V::Clear => {
                    spec.body_width = None;
                    r.body_width = None;
                }
                _ => unreachable!("validated body_width"),
            }
            return Ok(());
        }
    }
    if let ElementKind::Bracket { spec } = &mut el.kind {
        if matches!((edit.field, &edit.value), (F::Text, V::Clear)) {
            spec.text = spec.text.appearance_only();
            r.text = None;
            return Ok(());
        }
        let target = match edit.field {
            F::BracketDepthPx => Some(&mut spec.bracket_depth_px),
            F::BracketOffsetPx => Some(&mut spec.bracket_offset_px),
            _ => None,
        };
        if let Some(target) = target {
            *target = match &edit.value {
                V::Float(v) => Some(*v),
                V::Clear => None,
                _ => unreachable!("validated bracket dimension"),
            };
            return Ok(());
        }
    }
    let is_text = el.kind.declared_text().is_some();
    let is_point_or_markers = matches!(
        el.kind,
        ElementKind::Point { .. } | ElementKind::Markers { .. }
    );
    match (edit.field, &edit.value) {
        (F::Visible, V::Clear) => {
            el.visible = None;
            r.visible = None;
        }
        (F::Visible, V::Bool(b)) => {
            el.visible = Some(*b);
            r.visible = None;
        }
        (F::Opacity, V::Clear) => {
            el.opacity = None;
            r.opacity = None;
        }
        (F::Opacity, V::Float(v)) => {
            el.opacity = Some(*v);
            r.opacity = None;
        }
        (F::Blend, V::Clear) => {
            el.blend = None;
            r.blend = None;
        }
        (F::Blend, V::Blend(b)) => {
            el.blend = Some(*b);
            r.blend = None;
        }
        (F::Isolation, V::Clear) => {
            el.isolation = None;
            r.isolation = None;
        }
        (F::Isolation, V::Isolation(i)) => {
            el.isolation = Some(*i);
            r.isolation = None;
        }
        (F::PathEffects, V::Clear) => {
            el.path_effects.clear();
            r.path_effects = None;
        }
        (F::PathEffects, V::PathEffects(list)) => {
            el.path_effects.clone_from(list);
            r.path_effects = None;
        }
        (F::Fill, V::Clear) => {
            el.fill = StyleOverride::Inherited;
            r.fill = StyleOverride::Inherited;
            r.fill_color = None;
            r.fill_pattern = None;
            r.hatch_spacing = None;
        }
        (F::Fill, V::PaintOverride(paint)) => {
            el.fill = paint.clone();
            r.fill = StyleOverride::Inherited;
            r.fill_color = None;
            r.fill_pattern = None;
            r.hatch_spacing = None;
        }
        (F::FillRule, V::Clear) => {
            el.fill_rule = None;
            r.fill_rule = None;
        }
        (F::FillRule, V::FillRule(fr)) => {
            el.fill_rule = Some(*fr);
            r.fill_rule = None;
        }
        (F::Stroke, V::Clear) => {
            el.stroke = StyleOverride::Inherited;
            r.stroke = StyleOverride::Inherited;
            clear_record_stroke_subfields(r);
        }
        (F::Stroke, V::StrokeOverride(st)) => {
            el.stroke = st.clone();
            r.stroke = StyleOverride::Inherited;
            clear_record_stroke_subfields(r);
        }
        (F::PointShape, V::Clear) => {
            el.point_shape = None;
            r.point_shape = None;
        }
        (F::PointShape, V::PointShape(s)) => {
            el.point_shape = Some(s.clone());
            r.point_shape = None;
        }
        (F::PointColor, V::Clear) if is_point_or_markers => {
            el.fill = StyleOverride::Inherited;
            r.point_color = None;
        }
        (F::PointColor, V::ColorChannel(ColorChannel::Fixed(c))) if is_point_or_markers => {
            el.fill = StyleOverride::Set(Paint::Solid(*c));
            r.point_color = None;
        }
        (F::PointSize, V::Clear) => {
            el.point_radius = None;
            r.point_size = None;
            r.point_size_mapped = None;
        }
        (F::PointSize, V::Float(rad)) => {
            el.point_radius = Some(*rad);
            r.point_size = None;
            r.point_size_mapped = None;
        }
        (F::PointOutline, V::Clear) => {
            el.point_outline = StyleOverride::Inherited;
            r.point_outline = StyleOverride::Inherited;
            r.edge_color = None;
            r.edge_width = None;
        }
        (F::PointOutline, V::StrokeOverride(s)) => {
            el.point_outline = s.clone();
            r.point_outline = StyleOverride::Inherited;
            r.edge_color = None;
            r.edge_width = None;
        }
        (F::Arrow, V::Clear) => {
            el.arrow = None;
            r.arrow = None;
        }
        (F::Arrow, V::Arrow(a)) => {
            el.arrow = Some(*a);
            r.arrow = None;
        }
        (F::Rotation, V::Clear) if !is_text => {
            el.rotation = None;
            r.rotation = None;
        }
        (F::Rotation, V::Float(deg)) if !is_text => {
            el.rotation = Some(*deg);
            r.rotation = None;
        }
        (F::Transform, V::Clear) => {
            el.transform = None;
            el.offset = None;
            r.transform = None;
            r.placement_offset = None;
        }
        (F::Transform, V::Transform(t)) => {
            el.transform = Some(t.clone());
            el.offset = None;
            r.transform = None;
            r.placement_offset = None;
        }
        (F::PlacementAnchor, V::Clear) => {
            el.anchor = None;
            r.placement_anchor = None;
        }
        (F::PlacementAnchor, V::Anchor(a)) => {
            el.anchor = Some(*a);
            r.placement_anchor = None;
        }
        (F::PlacementOffset, V::Clear) => {
            el.offset = None;
            r.placement_offset = None;
        }
        (F::PlacementOffset, V::Offset(o)) => {
            el.offset = Some(*o);
            r.placement_offset = None;
        }
        (F::Clip, V::Clear) => {
            el.clip = None;
            if let Some(refs) = &mut el.references {
                refs.clip = [None, None];
                refs.clip_relations = [None; 2];
            }
            r.clip = None;
        }
        (F::Clip, V::Clip(c)) => {
            el.clip = Some(c.clone());
            if let Some(refs) = &mut el.references {
                refs.clip = [None, None];
                refs.clip_relations = [None; 2];
            }
            r.clip = None;
        }
        (F::Text, V::Clear) if is_text => {
            return Err(Error::Data(
                "required 'text' content on a Text element cannot be cleared to None".into(),
            ));
        }
        (F::Text, V::Text(t)) if is_text => {
            let has_style = t.get_style().is_some();
            let has_layout = t.get_layout().is_some();
            if let Some(text) = el.kind.declared_text_mut() {
                text.replace_from(t.clone())?;
            }
            r.text = None;
            if has_style {
                clear_record_text_style_subfields(r);
            }
            if has_layout {
                clear_record_text_layout_subfields(r);
            }
        }
        (F::TextStyle, V::Clear) if is_text => {
            if let Some(text) = el.kind.declared_text_mut() {
                text.edit_clear_style();
            }
            clear_record_text_style_subfields(r);
        }
        (F::TextStyle, V::TextStyle(ts)) if is_text => {
            if let Some(text) = el.kind.declared_text_mut() {
                text.edit_style(ts.clone());
            }
            clear_record_text_style_subfields(r);
        }
        (F::TextLayout, V::Clear) if is_text => {
            if let Some(text) = el.kind.declared_text_mut() {
                text.edit_clear_layout();
            }
            clear_record_text_layout_subfields(r);
        }
        (F::TextLayout, V::TextLayout(tl)) if is_text => {
            if let Some(text) = el.kind.declared_text_mut() {
                text.edit_layout(tl.clone());
            }
            clear_record_text_layout_subfields(r);
        }
        _ => r.apply(edit),
    }
    Ok(())
}

pub(crate) fn apply_authored_root_edit(
    desc: &mut PlotDescription,
    vec_index: usize,
    edit: &ElementEdit,
) -> Result<()> {
    use ElementEditField as F;
    use ElementEditValue as V;
    let layer = desc.payload.added_layers[vec_index]
        .as_authored()
        .expect("authored layer entry");
    if let Some(el) = authored_field_plan(layer).delegates.get(&edit.field) {
        let path = find_element_path_by_id(&layer.elements, &el.id)?;
        if path.is_empty() {
            return Err(Error::Data("missing delegated authored element".into()));
        }
        return apply_authored_element_edit(desc, vec_index, &path, edit);
    }
    let layer_id = desc.payload.added_layers[vec_index].id().clone();
    let p = desc.payload_mut();
    let layer_mut = p.added_layers[vec_index]
        .as_authored_mut()
        .expect("authored layer entry");
    match (edit.field, &edit.value) {
        (F::Visible, V::Bool(b)) => {
            layer_mut.visible = *b;
            clear_decl_override(&mut p.element_overrides, &layer_id, |r| r.visible = None);
        }
        (F::Visible, V::Clear) => {
            layer_mut.visible = true;
            clear_decl_override(&mut p.element_overrides, &layer_id, |r| r.visible = None);
        }
        (F::Transform, V::Transform(t)) => {
            layer_mut.transform = Some(t.clone());
            clear_decl_override(&mut p.element_overrides, &layer_id, |r| {
                r.transform = None;
                r.placement_offset = None;
            });
        }
        (F::Transform, V::Clear) => {
            layer_mut.transform = None;
            clear_decl_override(&mut p.element_overrides, &layer_id, |r| {
                r.transform = None;
                r.placement_offset = None;
            });
        }
        (F::Clip, V::Clip(c)) => {
            layer_mut.clip = c.clone();
            layer_mut.coordinate_refs.clip = [None, None];
            layer_mut.coordinate_refs.clip_relations = [None; 2];
            clear_decl_override(&mut p.element_overrides, &layer_id, |r| r.clip = None);
        }
        (F::Clip, V::Clear) => {
            layer_mut.clip = crate::coordinates::DataClip::Panel;
            layer_mut.coordinate_refs.clip = [None, None];
            layer_mut.coordinate_refs.clip_relations = [None; 2];
            clear_decl_override(&mut p.element_overrides, &layer_id, |r| r.clip = None);
        }
        _ => {
            apply_decl_override(&mut p.element_overrides, &layer_id, edit);
        }
    }
    Ok(())
}

fn effective_record_for_validation(
    desc: &PlotDescription,
    placement: &InstanceId,
    target: &ResolvedTarget,
    reference: &ElementRef,
) -> LocalEditRecord {
    let decl_ref = reference.declaration();
    let mut eff = element_properties_resolved(desc, placement, target, &decl_ref).record;
    if reference.selection().is_none() && !reference.is_occurrence_restricted() {
        return eff;
    }
    let map = match target {
        ResolvedTarget::ScientificRoot { vec_index, .. }
        | ResolvedTarget::ScientificChild { vec_index, .. } => {
            &desc.payload.added_layers[*vec_index]
                .as_scientific()
                .expect("scientific layer entry")
                .source
                .payload
                .element_overrides
        }
        _ => &desc.payload.element_overrides,
    };
    if reference.is_occurrence_restricted() {
        if let Some(ov) = map.get(&OverrideKey {
            instance: override_instance(desc, reference),
            occurrence: reference.local_occurrence(),
            selection: None,
        }) {
            eff.merge_from(ov);
        }
    }
    if let Some(sel) = reference.selection() {
        if let Some(ov) = map.get(&OverrideKey {
            instance: override_instance(desc, reference),
            occurrence: None,
            selection: Some(sel.clone()),
        }) {
            eff.merge_from(ov);
        }
        if reference.is_occurrence_restricted() {
            if let Some(ov) = map.get(&OverrideKey {
                instance: override_instance(desc, reference),
                occurrence: reference.local_occurrence(),
                selection: Some(sel.clone()),
            }) {
                eff.merge_from(ov);
            }
        }
    }
    eff
}

fn is_clear_or_theme(val: &ElementEditValue) -> bool {
    match val {
        ElementEditValue::Clear => true,
        ElementEditValue::Alpha(enc) => enc.is_theme(),
        _ => false,
    }
}

fn validate_final_structural_state(
    desc: &PlotDescription,
    placement: &InstanceId,
    target: &ResolvedTarget,
    reference: &ElementRef,
    edits: &[ElementEdit],
) -> Result<()> {
    let eff = effective_record_for_validation(desc, placement, target, reference);
    validate_effective_fields(&eff, edits)
}

fn validate_effective_fields(eff: &LocalEditRecord, edits: &[ElementEdit]) -> Result<()> {
    use ElementEditField as F;
    for edit in edits {
        if is_clear_or_theme(&edit.value) {
            continue;
        }
        match edit.field {
            F::LineColor
            | F::LineWidth
            | F::LinePattern
            | F::LineAlpha
            | F::LineCap
            | F::LineJoin
            | F::MiterLimit
                if matches!(eff.stroke, StyleOverride::Disabled) =>
            {
                return Err(Error::Data(
                    format!(
                        "cannot edit '{}' while 'stroke' is disabled; enable or clear 'stroke' first",
                        edit.field.as_str()
                    )
                    .into(),
                ));
            }
            F::EdgeColor | F::EdgeWidth | F::EdgeAlpha
                if matches!(eff.point_outline, StyleOverride::Disabled)
                    || matches!(eff.outline, StyleOverride::Disabled) =>
            {
                let block = if matches!(eff.point_outline, StyleOverride::Disabled) {
                    "point_outline"
                } else {
                    "outline"
                };
                return Err(Error::Data(
                    format!(
                        "cannot edit '{}' while '{block}' is disabled; enable or clear '{block}' first",
                        edit.field.as_str()
                    )
                    .into(),
                ));
            }
            F::FillColor | F::FillPattern | F::FillAlpha
                if matches!(eff.fill, StyleOverride::Disabled) =>
            {
                return Err(Error::Data(
                    format!(
                        "cannot edit '{}' while 'fill' is disabled; enable or clear 'fill' first",
                        edit.field.as_str()
                    )
                    .into(),
                ));
            }
            F::HatchSpacing => {
                if matches!(eff.fill, StyleOverride::Disabled) {
                    return Err(Error::Data(
                        "cannot edit 'hatch_spacing' while 'fill' is disabled; set a hatch fill first"
                            .into(),
                    ));
                }
                if eff.fill_pattern.is_none() {
                    let explicitly_non_hatch = eff.fill_color.is_some()
                        || matches!(&eff.fill, StyleOverride::Set(p) if !matches!(p, Paint::Hatch(_)));
                    if explicitly_non_hatch {
                        return Err(Error::Data(
                            "cannot edit 'hatch_spacing' when local fill is explicitly non-hatch; set a Paint::hatch fill first"
                                .into(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Atomically apply `edits` to all `refs` inside `desc` (commits ONLY if every single check passes).
pub(crate) fn edit_elements(
    desc: &mut PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    refs: &[ElementRef],
    edits: &[ElementEdit],
) -> Result<()> {
    // Always validate batch edit syntax/conflicts even when `refs` is empty (`02` invariant).
    validate_edit_batch_shape(edits).map_err(|error| {
        let [reference] = refs else { return error };
        if !edits.iter().any(|e| e.field == ElementEditField::Text) {
            return error;
        }
        let Ok((target, _)) =
            resolve_ref(desc, root, ancestors, placement, declaring_panel, reference)
        else {
            return error;
        };
        if let ResolvedTarget::PointLayer { vec_index, .. } = target {
            if desc.payload.point_layers[vec_index]
                .bound_labels()
                .is_some()
            {
                let slot = reference
                    .selection()
                    .and_then(|s| selection_row_slot(desc, &target, s));
                return crate::elements::point_labels::label_error(error, None, slot);
            }
        }
        if reference.role() != ElementRole::DataLabel {
            return error;
        }
        let source = match &target {
            ResolvedTarget::PrimaryChild { .. } => desc,
            ResolvedTarget::ScientificChild { vec_index, .. } => {
                &desc.payload.added_layers[*vec_index]
                    .as_scientific()
                    .expect("scientific layer")
                    .source
            }
            _ => return error,
        };
        if source.payload.point_labels.is_none() {
            return error;
        }
        let slot = reference
            .selection()
            .and_then(|sel| selection_row_slot(desc, &target, sel));
        crate::elements::point_labels::label_error(error, source.source_row_map(), slot)
    })?;
    install_edits(
        desc,
        root,
        ancestors,
        placement,
        declaring_panel,
        refs,
        edits,
    )
}

/// A recipe supplies a complete state in dependency order, so a block
/// and its explicit subfields can coexist. Check each typed value and
/// validate the resulting declaration once, without weakening public batches.
pub(crate) fn restore_properties(
    desc: &mut PlotDescription,
    target: &ElementRef,
    edits: &[ElementEdit],
) -> Result<()> {
    for edit in edits {
        validate_edit_batch_shape(std::slice::from_ref(edit))?;
    }
    install_edits(
        desc,
        target.root_id(),
        target.ancestors(),
        target.placement_id(),
        target.declaring_panel(),
        std::slice::from_ref(target),
        edits,
    )
}

fn install_edits(
    desc: &mut PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    refs: &[ElementRef],
    edits: &[ElementEdit],
) -> Result<()> {
    if refs.is_empty() {
        return Ok(());
    }
    if refs.len() > 1 && edits.iter().any(edit_is_mapped) {
        return Err(Error::Data(
            "mapped channel edits must target a single owning declaration".into(),
        ));
    }

    let mut staged = desc.clone();
    let mut resolved: Vec<(ResolvedTarget, Vec<InstanceId>, &ElementRef)> =
        Vec::with_capacity(refs.len());

    let scope = path_text::Scope {
        root,
        ancestors,
        placement,
        declaring_panel,
    };
    let mut components = local::component::Batch::default();
    for r in refs {
        if components.collect(desc, scope, r, Some(edits))? {
            continue;
        }
        let (target, _) = resolve_ref(&staged, root, ancestors, placement, declaring_panel, r)?;
        validate_selection(&staged, placement, &target, r)?;
        let anc = ancestry_ids(&staged, placement, &target);
        resolved.push((target, anc, r));
    }
    components.edit(&mut staged, scope, edits)?;
    if resolved.is_empty() {
        *desc = staged;
        return Ok(());
    }

    // Check duplicate targets and ancestor/descendant (or declaration/member) overlaps.
    for i in 0..resolved.len() {
        for j in (i + 1)..resolved.len() {
            let ri = resolved[i].2;
            let rj = resolved[j].2;
            if ri.same_declaration(rj) {
                let same_or_overlapping_panel = ri.panel() == rj.panel()
                    || !ri.is_occurrence_restricted()
                    || !rj.is_occurrence_restricted();
                if same_or_overlapping_panel {
                    if ri.panel() == rj.panel() && ri.selection() == rj.selection() {
                        return Err(Error::Data(
                            "duplicate target element reference in atomic edit_elements batch"
                                .into(),
                        ));
                    }
                    if ri.selection().is_none() || rj.selection().is_none() {
                        return Err(Error::Data(
                            "overlapping declaration and member-selected or occurrence-restricted target in the same atomic edit_elements batch"
                                .into(),
                        ));
                    }
                    if selections_overlap(&staged, &resolved[i].0, ri.selection(), rj.selection()) {
                        return Err(Error::Data(
                            "overlapping member selections pointing to the same row or group in the same atomic edit_elements batch"
                                .into(),
                        ));
                    }
                }
                continue;
            }
            let ai = &resolved[i].1;
            let aj = &resolved[j].1;
            let i_is_anc_of_j = ai.len() < aj.len() && aj.starts_with(ai);
            let j_is_anc_of_i = aj.len() < ai.len() && ai.starts_with(aj);
            if i_is_anc_of_j || j_is_anc_of_i {
                return Err(Error::Data(
                    "overlapping ancestor and descendant targets cannot be edited together in one atomic edit_elements batch"
                        .into(),
                ));
            }
        }
    }

    // Validate every edit against every target (permissions, ownership, source alignment/keys)
    // before mutating any state.
    for (target, _, r) in &resolved {
        let props = element_properties_resolved(&staged, placement, target, r);
        let is_scoped = r.selection().is_some() || r.is_occurrence_restricted();
        for edit in edits {
            if path_text::placement_field(edit.field) {
                let conflict = match target {
                    ResolvedTarget::AuthoredRoot { vec_index, .. } => staged.payload.added_layers
                        [*vec_index]
                        .as_authored()
                        .is_some_and(path_text::has_reference),
                    ResolvedTarget::AuthoredElement {
                        vec_index, path, ..
                    } => staged.payload.added_layers[*vec_index]
                        .as_authored()
                        .and_then(|layer| element_at_path(layer, path))
                        .is_some_and(path_text::contains_dependency),
                    _ => false,
                };
                if conflict {
                    return Err(path_text::placement_error());
                }
            }
            props.check(edit.field)?;
            if is_scoped {
                if is_mapped_value(&edit.value) {
                    return Err(Error::Data(
                        format!(
                            "mapped channel for '{}' is not allowed on a member-selected or occurrence-restricted reference; use a fixed value or edit the whole declaration",
                            edit.field.as_str()
                        )
                        .into(),
                    ));
                }
                continue;
            }
            match target {
                ResolvedTarget::PrimaryRoot => validate_primary_root_edit(&staged, edit)?,
                ResolvedTarget::PrimaryChild { role, .. } => {
                    validate_primary_child_edit(&staged, *role, edit)?;
                }
                ResolvedTarget::ScientificRoot { vec_index, .. } => {
                    let sci = staged.payload.added_layers[*vec_index]
                        .as_scientific()
                        .expect("scientific layer entry");
                    validate_primary_root_edit(&sci.source, edit)?;
                }
                ResolvedTarget::ScientificChild {
                    vec_index, role, ..
                } => {
                    let sci = staged.payload.added_layers[*vec_index]
                        .as_scientific()
                        .expect("scientific layer entry");
                    validate_primary_child_edit(&sci.source, *role, edit)?;
                }
                ResolvedTarget::AuthoredRoot { vec_index, .. } => {
                    let layer = staged.payload.added_layers[*vec_index]
                        .as_authored()
                        .expect("authored layer entry");
                    if let Some(el) = authored_field_plan(layer).delegates.get(&edit.field) {
                        validate_authored_element_edit(layer, el, edit)?;
                    }
                }
                ResolvedTarget::AuthoredElement {
                    vec_index, path, ..
                } => {
                    let layer = staged.payload.added_layers[*vec_index]
                        .as_authored()
                        .expect("authored layer entry");
                    let el = element_at_path(layer, path).expect("resolved element");
                    validate_authored_element_edit(layer, el, edit)?;
                }
                ResolvedTarget::PointLayer { .. } if edit_is_mapped(edit) => {
                    return Err(Error::Data(
                        "a supplemental label requires fixed text paint".into(),
                    ));
                }
                ResolvedTarget::PointLayer { .. } | ResolvedTarget::BarPointLayer { .. } => {}
            }
        }
    }

    // Track whether any whole-declaration scale/alpha channel changed for scale-group validation.
    let touches_scale_channel = resolved
        .iter()
        .any(|(_, _, r)| r.selection().is_none() && !r.is_occurrence_restricted())
        && edits.iter().any(|e| {
            matches!(
                e.field,
                ElementEditField::PointColor
                    | ElementEditField::PointSize
                    | ElementEditField::LineWidth
                    | ElementEditField::PointAlpha
                    | ElementEditField::LineAlpha
                    | ElementEditField::FillAlpha
            )
        });

    // All pre-checks passed: apply mutations into `staged`.
    for (target, _, r) in &resolved {
        let occurrence = r.local_occurrence();
        let selection = r.selection().cloned();
        if selection.is_some() || occurrence.is_some() {
            let key = OverrideKey {
                instance: override_instance(&staged, r),
                occurrence,
                selection,
            };
            let delegates = scoped_label_fields(&staged, target, &key);
            let records = match target {
                ResolvedTarget::ScientificRoot { vec_index, .. }
                | ResolvedTarget::ScientificChild { vec_index, .. } => {
                    &mut staged.payload_mut().added_layers[*vec_index]
                        .as_scientific_mut()
                        .expect("scientific layer entry")
                        .source
                        .payload_mut()
                        .element_overrides
                }
                _ => &mut staged.payload_mut().element_overrides,
            };
            if delegates.is_empty() {
                let entry = records.entry(key).or_default();
                for edit in edits {
                    entry.apply(edit);
                }
            } else {
                for edit in edits {
                    let instance = delegates.get(&edit.field).unwrap_or(&key.instance).clone();
                    records
                        .entry(OverrideKey {
                            instance,
                            ..key.clone()
                        })
                        .or_default()
                        .apply(edit);
                }
            }
            continue;
        }

        match target {
            ResolvedTarget::PrimaryRoot => {
                for edit in edits {
                    apply_primary_root_edit(&mut staged, placement, edit)?;
                }
            }
            ResolvedTarget::PrimaryChild {
                role,
                side,
                instance,
                ..
            } => {
                for edit in edits {
                    apply_primary_child_edit(&mut staged, *role, *side, instance, edit)?;
                }
            }
            ResolvedTarget::PointLayer { vec_index, .. } => {
                for edit in edits {
                    apply_point_layer_edit(&mut staged, *vec_index, edit);
                }
            }
            ResolvedTarget::BarPointLayer { vec_index, .. } => {
                for edit in edits {
                    apply_bar_point_layer_edit(&mut staged, *vec_index, edit);
                }
            }
            ResolvedTarget::ScientificRoot { vec_index, .. } => {
                for edit in edits {
                    let sci = staged.payload_mut().added_layers[*vec_index]
                        .as_scientific_mut()
                        .expect("scientific layer entry");
                    let sid = sci.source.identity.clone();
                    match (edit.field, &edit.value) {
                        (ElementEditField::Visible, ElementEditValue::Bool(b)) => {
                            sci.set_visible(Some(*b));
                            clear_decl_override(
                                &mut sci.source.payload_mut().element_overrides,
                                &sid,
                                |rec| rec.visible = None,
                            );
                        }
                        (ElementEditField::Visible, ElementEditValue::Clear) => {
                            sci.set_visible(None);
                            clear_decl_override(
                                &mut sci.source.payload_mut().element_overrides,
                                &sid,
                                |rec| rec.visible = None,
                            );
                        }
                        (ElementEditField::Clip, ElementEditValue::Clip(c)) => {
                            sci.clip = Some(c.clone());
                            clear_decl_override(
                                &mut sci.source.payload_mut().element_overrides,
                                &sid,
                                |rec| rec.clip = None,
                            );
                        }
                        (ElementEditField::Clip, ElementEditValue::Clear) => {
                            sci.clip = None;
                            clear_decl_override(
                                &mut sci.source.payload_mut().element_overrides,
                                &sid,
                                |rec| rec.clip = None,
                            );
                        }
                        _ => {
                            apply_primary_root_edit(&mut sci.source, &sid, edit)?;
                        }
                    }
                }
            }
            ResolvedTarget::ScientificChild {
                vec_index,
                role,
                side,
                instance,
                ..
            } => {
                let sci = staged.payload_mut().added_layers[*vec_index]
                    .as_scientific_mut()
                    .expect("scientific layer entry");
                for edit in edits {
                    apply_primary_child_edit(&mut sci.source, *role, *side, instance, edit)?;
                }
            }
            ResolvedTarget::AuthoredRoot { vec_index, .. } => {
                for edit in edits {
                    apply_authored_root_edit(&mut staged, *vec_index, edit)?;
                }
            }
            ResolvedTarget::AuthoredElement {
                vec_index, path, ..
            } => {
                for edit in edits {
                    apply_authored_element_edit(&mut staged, *vec_index, path, edit)?;
                }
            }
        }
    }

    // Prune empty override entries so clearing (`None`) leaves zero stale overrides.
    staged
        .payload_mut()
        .element_overrides
        .retain(|_, rec| !rec.is_empty());
    for entry in &mut staged.payload_mut().added_layers {
        if let Some(sci) = entry.as_scientific_mut() {
            sci.source
                .payload_mut()
                .element_overrides
                .retain(|_, rec| !rec.is_empty());
        }
    }

    // A replacement clip or pre-projection transform acquires the reference
    // in force at this edit. Validate against the unpublished owner.
    if edits.iter().any(|e| {
        matches!(
            e.field,
            ElementEditField::Transform | ElementEditField::Clip | ElementEditField::TextLayout
        )
    }) && resolved.iter().any(|(target, _, _)| {
        matches!(
            target,
            ResolvedTarget::AuthoredRoot { .. } | ResolvedTarget::AuthoredElement { .. }
        )
    }) {
        staged.capture_edited_coordinates();
        if !staged.secondary_axes_spec().is_empty() {
            staged.measured_copy()?;
        }
    }
    // Validate full final local state and intra-plot scale groups atomically before commit.
    for (target, _, r) in &resolved {
        validate_final_structural_state(&staged, placement, target, r, edits)?;
        if let ResolvedTarget::AuthoredRoot { vec_index, .. }
        | ResolvedTarget::AuthoredElement { vec_index, .. } = target
        {
            let layer = staged.payload.added_layers[*vec_index]
                .as_authored()
                .expect("authored layer");
            path_text::validate_placement(&staged, layer)?;
        }
    }
    if touches_scale_channel && !staged.payload.scale_groups.is_empty() {
        crate::scales::resolve::refresh_plot_scale_groups(&mut staged)?;
    }

    *desc = staged;
    Ok(())
}

/// Auxiliary observations have their own order and IDs.
fn independent_observations<'a>(
    desc: &'a PlotDescription,
    target: &ResolvedTarget,
) -> Option<&'a crate::data::GroupedObservations> {
    let (source, role) = match target {
        ResolvedTarget::PrimaryChild { role, .. } => (desc, *role),
        ResolvedTarget::ScientificChild {
            role, vec_index, ..
        } => (
            &desc.payload.added_layers[*vec_index]
                .as_scientific()?
                .source,
            *role,
        ),
        _ => return None,
    };
    match (source.input_ref(), role) {
        (PlotInput::BoxplotSummary { summary, .. }, ElementRole::Outlier) => summary.get_outliers(),
        (PlotInput::BoxenplotSummary { summary, .. }, ElementRole::Outlier) => {
            summary.get_outliers()
        }
        (
            PlotInput::ViolinCurves { profiles, .. },
            ElementRole::InnerPoint | ElementRole::InnerStick | ElementRole::RawPoint,
        ) => profiles.get_observations(),
        _ => None,
    }
}

fn selection_row_slot(
    desc: &PlotDescription,
    target: &ResolvedTarget,
    sel: &ElementSelection,
) -> Option<usize> {
    if let Some(points) = independent_observations(desc, target) {
        return match sel {
            ElementSelection::RowSlot(s) => (*s < points.values().len()).then_some(*s),
            ElementSelection::RowId(id) => points.source_rows()?.slot(*id),
            _ => None,
        };
    }
    match sel {
        ElementSelection::RowSlot(s) => match target {
            ResolvedTarget::PrimaryRoot | ResolvedTarget::PrimaryChild { .. } => {
                desc.observation_index(*s)
            }
            ResolvedTarget::ScientificRoot { vec_index, .. }
            | ResolvedTarget::ScientificChild { vec_index, .. } => desc.payload.added_layers
                [*vec_index]
                .as_scientific()?
                .source
                .observation_index(*s),
            _ => Some(*s),
        },
        ElementSelection::RowId(id) => {
            let sr = match target {
                ResolvedTarget::PrimaryRoot | ResolvedTarget::PrimaryChild { .. } => {
                    desc.source_row_map()?
                }
                ResolvedTarget::AuthoredRoot { vec_index, .. }
                | ResolvedTarget::AuthoredElement { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_authored()?
                    .source_rows
                    .as_ref()?,
                ResolvedTarget::ScientificRoot { vec_index, .. }
                | ResolvedTarget::ScientificChild { vec_index, .. } => desc.payload.added_layers
                    [*vec_index]
                    .as_scientific()?
                    .source
                    .source_row_map()?,
                ResolvedTarget::PointLayer { .. } | ResolvedTarget::BarPointLayer { .. } => {
                    return None;
                }
            };
            sr.slot(*id)
        }
        _ => None,
    }
}

pub(crate) fn authored_row_group_key(
    layer: &AuthoredLayer,
    row_slot: usize,
) -> Option<crate::data::GroupKey> {
    if let Some(groups) = layer.statistical_groups() {
        return groups.key_at(row_slot);
    }
    let mut keys = Vec::new();
    if let Some(h) = &layer.hue {
        keys.push(h.key_at(row_slot)?);
    }
    if let Some(g) = &layer.group {
        keys.push(g.key_at(row_slot)?);
    }
    match keys.len() {
        0 => None,
        1 => Some(crate::data::GroupKey::single(keys.pop().expect("one key"))),
        _ => Some(crate::data::GroupKey::tuple(keys)),
    }
}

/// Apply fixed record edits in the same order for axis migration, ink and labels.
pub(crate) fn authored_row_override(
    overrides: &HashMap<OverrideKey, LocalEditRecord>,
    panel: Option<&PanelPath>,
    el_id: &InstanceId,
    layer: Option<&AuthoredLayer>,
    row_idx: usize,
) -> Option<LocalEditRecord> {
    authored_row_override_with_marker_id(overrides, panel, el_id, layer, row_idx, None)
}

pub(crate) fn authored_row_override_with_marker_id(
    overrides: &HashMap<OverrideKey, LocalEditRecord>,
    panel: Option<&PanelPath>,
    el_id: &InstanceId,
    layer: Option<&AuthoredLayer>,
    row_idx: usize,
    marker_row_id: Option<usize>,
) -> Option<LocalEditRecord> {
    if overrides.is_empty() {
        return None;
    }
    let layer_id = layer.map(|l| &l.id);
    let layer_row_id = layer
        .and_then(|l| l.source_rows.as_ref())
        .and_then(|sr| sr.get(row_idx));
    let group = layer
        .and_then(|l| authored_row_group_key(l, row_idx))
        .map(ElementSelection::Group);
    let mut merged = LocalEditRecord::default();
    for instance in layer_id.into_iter().chain(std::iter::once(el_id)) {
        let row_id = if instance == el_id {
            marker_row_id.or(layer_row_id)
        } else {
            layer_row_id.or(marker_row_id)
        };
        let row = layer
            .map_or(Some(row_idx), |l| l.original_record(row_idx))
            .map(ElementSelection::RowSlot);
        let row_id = row_id.map(ElementSelection::RowId);
        for occurrence in std::iter::once(None).chain(panel.map(Some)) {
            for selection in group.iter().chain(row.iter()).chain(row_id.iter()) {
                if let Some(rec) = overrides.get(&OverrideKey {
                    instance: instance.clone(),
                    occurrence: occurrence.cloned(),
                    selection: Some(selection.clone()),
                }) {
                    merged.merge_from(rec);
                }
            }
        }
    }
    (!merged.is_empty()).then_some(merged)
}

fn selection_row_group(
    desc: &PlotDescription,
    target: &ResolvedTarget,
    row_slot: usize,
) -> Option<GroupKey> {
    if let Some(points) = independent_observations(desc, target) {
        let groups = points.groups();
        if !matches!(
            target,
            ResolvedTarget::PrimaryChild {
                role: ElementRole::Outlier,
                ..
            } | ResolvedTarget::ScientificChild {
                role: ElementRole::Outlier,
                ..
            }
        ) {
            return groups.keys().get(row_slot).cloned();
        }
        let column =
            crate::plots::violin::curves::series_dim_index(groups.dimensions()).unwrap_or(0);
        return Some(GroupKey::single(
            groups.columns()[column].position_key(row_slot)?,
        ));
    }
    match target {
        ResolvedTarget::PrimaryRoot | ResolvedTarget::PrimaryChild { .. } => {
            primary_row_group_key(desc, row_slot)
        }
        ResolvedTarget::AuthoredRoot { vec_index, .. }
        | ResolvedTarget::AuthoredElement { vec_index, .. } => {
            let l = desc.payload.added_layers[*vec_index].as_authored()?;
            authored_row_group_key(l, row_slot)
        }
        ResolvedTarget::ScientificRoot { vec_index, .. }
        | ResolvedTarget::ScientificChild { vec_index, .. } => {
            let sci = desc.payload.added_layers[*vec_index].as_scientific()?;
            primary_row_group_key(&sci.source, row_slot)
        }
        ResolvedTarget::BarPointLayer { vec_index, .. } => desc.payload.bar_point_layers
            [*vec_index]
            .series_values()
            .and_then(|s| s.key_at(row_slot))
            .map(GroupKey::single),
        ResolvedTarget::PointLayer { .. } => None,
    }
}

fn selections_overlap(
    desc: &PlotDescription,
    target: &ResolvedTarget,
    a: Option<&ElementSelection>,
    b: Option<&ElementSelection>,
) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return true;
    };
    if a == b {
        return true;
    }
    if let (Some(sa), Some(sb)) = (
        selection_row_slot(desc, target, a),
        selection_row_slot(desc, target, b),
    ) {
        return sa == sb;
    }
    match (a, b) {
        (ElementSelection::Group(gk), other) | (other, ElementSelection::Group(gk)) => {
            selection_row_slot(desc, target, other)
                .and_then(|slot| selection_row_group(desc, target, slot))
                .as_ref()
                == Some(gk)
        }
        _ => false,
    }
}

/// Only the real root's attachment name follows a placement. The new
/// declaration supplies its own binding domain and gets a fresh subtree.
pub(crate) fn replace_placement_root(
    host: &mut PlotDescription,
    scope: path_text::Scope<'_>,
    reference: &ElementRef,
    replacement: ElementSnapshot,
    layout_panel: bool,
) -> Result<()> {
    let path_text::Scope {
        root,
        ancestors,
        placement,
        declaring_panel,
    } = scope;
    let (target, _) = resolve_ref(host, root, ancestors, placement, declaring_panel, reference)?;
    if reference.selection().is_some()
        || reference.is_occurrence_restricted()
        || reference.parent_id().is_some()
    {
        return Err(Error::Data(
            "replace_element requires a declaration root, not a member or occurrence".into(),
        ));
    }
    let name = match (target, &replacement) {
        (
            ResolvedTarget::AuthoredRoot { vec_index, .. }
            | ResolvedTarget::ScientificRoot { vec_index, .. },
            ElementSnapshot::Layer(_),
        ) => host.added_layers_spec()[vec_index].name(),
        (ResolvedTarget::ScientificChild { vec_index, .. }, ElementSnapshot::Element(_))
            if host.has_element_root() =>
        {
            host.added_layers_spec()[vec_index].name()
        }
        (ResolvedTarget::AuthoredElement { vec_index, .. }, ElementSnapshot::Element(_)) => host
            .added_layers_spec()[vec_index]
            .as_authored()
            .and_then(|layer| layer.elements.first())
            .and_then(Element::get_name),
        _ => {
            return Err(Error::Data(
                "replace a placed declaration with a root of the same type".into(),
            ))
        }
    };
    *host = crate::canvas::panel_host_named(replacement, name.map(str::to_owned), layout_panel)?;
    Ok(())
}

/// Atomically replace one declaration root (`Layer` for `Layer`) or child element (`Element` for `Element`),
/// keeping the outer `LayerSlot` and exact sibling draw order while minting fresh identities so old
/// references and descendants become stale immediately (`02`).
pub(crate) fn replace_element(
    desc: &mut PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    reference: &ElementRef,
    mut replacement: ElementSnapshot,
) -> Result<ElementRef> {
    if reference.selection().is_some() || reference.is_occurrence_restricted() {
        return Err(Error::Data(
            "replace_element() requires a declaration-level reference; call .declaration() first"
                .into(),
        ));
    }
    let mut staged = desc.clone();
    let scope = path_text::Scope {
        root,
        ancestors,
        placement,
        declaring_panel,
    };
    if let Some((order, _)) = reference
        .component_root()
        .and_then(|id| desc.scientific_component(id))
    {
        let fresh = local::component::replace_scientific(
            &mut staged,
            scope,
            order,
            reference,
            replacement,
        )?;
        *desc = staged;
        return Ok(fresh);
    }
    if let Some(tree) =
        local::LocalTree::component(desc, root, ancestors, placement, declaring_panel, reference)?
    {
        let fresh = local::component::replace(&mut staged, &tree, reference, replacement)?;
        *desc = staged;
        return Ok(fresh);
    }
    let (target, _) = resolve_ref(
        &staged,
        root,
        ancestors,
        placement,
        declaring_panel,
        reference,
    )?;
    let mut dead_ids: HashSet<InstanceId> = HashSet::new();

    path_text::bind_snapshot(desc, scope, &mut replacement)?;
    let new_ref = match target {
        ResolvedTarget::PrimaryRoot => {
            if !staged.payload.drawing_editable {
                return Err(Error::Data(
                    "cannot replace the Primary layer on an exact plot family; convert with into_drawing() / as_drawing() first"
                        .into(),
                ));
            }
            let ElementSnapshot::Layer(new_layer) = replacement else {
                return Err(Error::Data(
                    "replacing a layer declaration requires a Layer value".into(),
                ));
            };
            let mut fresh = new_layer.into_added_content(0)?.with_fresh_identity();
            staged.payload_mut().install_snapshot_edits(&mut fresh)?;
            if let crate::builder::AddedLayerContent::Scientific(ref sci) = fresh {
                crate::elements::overlay::validate_scientific_overlay_compatibility(
                    &staged,
                    &sci.source,
                    &crate::elements::Overlay::default(),
                )?;
            }
            let new_id = fresh.id().clone();
            dead_ids.insert(placement.clone());
            dead_ids.insert(staged.identity.clone());
            dead_ids.extend(staged.payload.primary_child_ids.all_ids());
            let slot = staged.payload.next_added_slot;
            staged.payload_mut().next_added_slot = slot
                .checked_add(1)
                .ok_or_else(|| Error::Data("added layer slot counter overflow".into()))?;
            staged.payload_mut().primary_present = false;
            staged.payload_mut().added_layers.push(AddedLayerEntry {
                slot,
                content: fresh,
            });
            for entry in &mut staged.payload_mut().layer_draw_order {
                if *entry == LayerSlot::Primary {
                    *entry = LayerSlot::Added(slot);
                }
            }
            ElementRef::layer(
                root,
                ancestors,
                placement,
                &new_id,
                LayerSlot::Added(slot),
                declaring_panel,
                declaring_panel,
            )
            .with_domain_revision(Some(new_id))
        }
        ResolvedTarget::PrimaryChild { .. } | ResolvedTarget::ScientificChild { .. } => {
            return Err(Error::Data(
                "cannot structurally replace an individual role child of an exact scientific family; edit its properties or replace the whole layer"
                    .into(),
            ));
        }
        ResolvedTarget::PointLayer {
            vec_index, slot, ..
        } => {
            let ElementSnapshot::Layer(new_layer) = replacement else {
                return Err(Error::Data(
                    "replacing a layer declaration requires a Layer value".into(),
                ));
            };
            dead_ids.insert(staged.payload.point_layers[vec_index].identity.clone());
            if let LayerDeclaration::Points(snapshot) = new_layer.declaration {
                let pl = snapshot.attach(&mut staged)?;
                let new_id = pl.identity.clone();
                staged.payload_mut().point_layers[vec_index] = pl;
                ElementRef::layer(
                    root,
                    ancestors,
                    placement,
                    &new_id,
                    LayerSlot::Added(slot),
                    declaring_panel,
                    declaring_panel,
                )
                .with_domain_revision(Some(new_id))
            } else {
                let mut fresh = new_layer.into_added_content(0)?.with_fresh_identity();
                staged.payload_mut().install_snapshot_edits(&mut fresh)?;
                if let crate::builder::AddedLayerContent::Scientific(ref sci) = fresh {
                    crate::elements::overlay::validate_scientific_overlay_compatibility(
                        &staged,
                        &sci.source,
                        &crate::elements::Overlay::default(),
                    )?;
                }
                let new_id = fresh.id().clone();
                staged.payload_mut().point_layers.remove(vec_index);
                staged.payload_mut().point_layer_slots.remove(vec_index);
                staged.payload_mut().added_layers.push(AddedLayerEntry {
                    slot,
                    content: fresh,
                });
                ElementRef::layer(
                    root,
                    ancestors,
                    placement,
                    &new_id,
                    LayerSlot::Added(slot),
                    declaring_panel,
                    declaring_panel,
                )
                .with_domain_revision(Some(new_id))
            }
        }
        ResolvedTarget::BarPointLayer {
            vec_index, slot, ..
        } => {
            let ElementSnapshot::Layer(new_layer) = replacement else {
                return Err(Error::Data(
                    "replacing a layer declaration requires a Layer value".into(),
                ));
            };
            dead_ids.insert(staged.payload.bar_point_layers[vec_index].identity.clone());
            match new_layer.declaration {
                LayerDeclaration::BarPoints(snapshot) => {
                    let bpl = snapshot.attach(&mut staged)?;
                    let new_id = bpl.identity.clone();
                    staged.payload_mut().bar_point_layers[vec_index] = bpl;
                    ElementRef::layer(
                        root,
                        ancestors,
                        placement,
                        &new_id,
                        LayerSlot::Added(slot),
                        declaring_panel,
                        declaring_panel,
                    )
                    .with_domain_revision(Some(new_id))
                }
                _ => {
                    return Err(Error::Data(
                        "bar point layer can only be replaced by another BarPointLayer".into(),
                    ));
                }
            }
        }
        ResolvedTarget::AuthoredRoot {
            vec_index, slot, ..
        }
        | ResolvedTarget::ScientificRoot {
            vec_index, slot, ..
        } => {
            let ElementSnapshot::Layer(new_layer) = replacement else {
                return Err(Error::Data(
                    "replacing a layer declaration requires a Layer value".into(),
                ));
            };
            let mut fresh = new_layer.into_added_content(0)?.with_fresh_identity();
            staged.payload_mut().install_snapshot_edits(&mut fresh)?;
            // Replacing an authored declaration retains the destination attachment
            // unless the replacement explicitly supplies a different directive.
            if let (Some(old), crate::builder::AddedLayerContent::Authored(new)) = (
                staged.payload.added_layers[vec_index].as_authored(),
                &mut fresh,
            ) {
                if new.name.is_none() {
                    new.name.clone_from(&old.name);
                }
                if new.x_axis.is_none() {
                    new.x_axis.clone_from(&old.x_axis);
                }
                if new.y_axis.is_none() {
                    new.y_axis.clone_from(&old.y_axis);
                }
            }
            if let crate::builder::AddedLayerContent::Scientific(ref sci) = fresh {
                crate::elements::overlay::validate_scientific_overlay_compatibility(
                    &staged,
                    &sci.source,
                    &crate::elements::Overlay::default(),
                )?;
            }
            if let Some(name) = fresh.name() {
                if staged
                    .payload
                    .added_layers
                    .iter()
                    .enumerate()
                    .any(|(i, e)| i != vec_index && e.name() == Some(name))
                {
                    return Err(Error::Data(
                        format!("duplicate sibling layer name {name:?}").into(),
                    ));
                }
            }
            collect_added_content_subtree_ids(
                &staged.payload.added_layers[vec_index].content,
                &mut dead_ids,
            );
            let new_id = fresh.id().clone();
            staged.payload_mut().added_layers[vec_index].content = fresh;
            ElementRef::layer(
                root,
                ancestors,
                placement,
                &new_id,
                staged.layer_mount(LayerSlot::Added(slot)),
                declaring_panel,
                declaring_panel,
            )
            .with_domain_revision(Some(new_id))
            .with_line_domain(
                staged.payload.added_layers[vec_index]
                    .as_scientific()
                    .and_then(|sci| sci.source.line_group_domain()),
            )
            .with_authored_layer(
                &staged,
                staged.payload.added_layers[vec_index].as_authored(),
            )
        }
        ResolvedTarget::AuthoredElement {
            vec_index,
            slot,
            path,
            ..
        } => {
            let ElementSnapshot::Element(new_el) = replacement else {
                return Err(Error::Data(
                    "replacing a child element declaration requires an Element value".into(),
                ));
            };
            if let Some(dep_err) = new_el
                .closed_env
                .as_ref()
                .and_then(|env| env.dependency_error.as_deref())
            {
                return Err(Error::Data(dep_err.into()));
            }
            let mut fresh = new_el.with_fresh_identity();
            fresh.closed_env = None;
            let layer_id = staged.payload.added_layers[vec_index].id().clone();
            install_snapshot_edits(
                &layer_id,
                std::slice::from_mut(&mut fresh),
                &mut staged.payload_mut().element_overrides,
            )?;
            let layer_ref = staged.payload.added_layers[vec_index]
                .as_authored()
                .expect("authored layer entry");
            let parent_id = if path.len() == 1 {
                layer_id.clone()
            } else {
                element_at_path(layer_ref, &path[..path.len() - 1])
                    .expect("parent element")
                    .id
                    .clone()
            };
            let old_el = element_at_path(layer_ref, &path).expect("old element");
            if staged.panel_root.is_some() {
                fresh.name.clone_from(&old_el.name);
            }
            collect_element_subtree_ids(old_el, &mut dead_ids);
            let slot_mut = element_at_path_mut(
                staged.payload_mut().added_layers[vec_index]
                    .as_authored_mut()
                    .expect("authored layer entry"),
                &path,
            )
            .expect("element slot");
            *slot_mut = fresh;
            let layer = staged.payload.added_layers[vec_index]
                .as_authored()
                .expect("authored layer");
            ElementScope {
                root,
                ancestors,
                placement,
                declaring_panel,
                active_panel: declaring_panel,
            }
            .authored_element(
                &staged,
                staged.layer_mount(LayerSlot::Added(slot)),
                layer,
                &parent_id,
                element_at_path(layer, &path).expect("replacement"),
            )
        }
    };

    finish_structure(desc, &mut staged, scope, &dead_ids)?;
    *desc = staged;
    Ok(new_ref)
}

pub(crate) fn finish_structure(
    before: &PlotDescription,
    after: &mut PlotDescription,
    scope: path_text::Scope<'_>,
    dead: &HashSet<InstanceId>,
) -> Result<()> {
    after
        .payload_mut()
        .element_overrides
        .retain(|key, _| !dead.contains(&key.instance));
    path_text::prune_delegated_edits(before, after);
    path_text::validate_change(before, after, scope, dead)?;
    crate::scales::resolve::refresh_plot_scale_groups(after)
}

fn reorder_indices(
    len: usize,
    selected_set: &HashSet<usize>,
    insert_pos: ReorderTarget,
) -> Vec<usize> {
    let mut moved = Vec::with_capacity(selected_set.len());
    let mut remaining = Vec::with_capacity(len - selected_set.len());
    for idx in 0..len {
        if selected_set.contains(&idx) {
            moved.push(idx);
        } else {
            remaining.push(idx);
        }
    }
    match insert_pos {
        ReorderTarget::Start => {
            moved.extend(remaining);
            moved
        }
        ReorderTarget::End => {
            remaining.extend(moved);
            remaining
        }
        ReorderTarget::Before(anchor) => {
            let pos = remaining
                .iter()
                .position(|&i| i == anchor)
                .expect("anchor in remaining");
            let mut out = Vec::with_capacity(len);
            out.extend_from_slice(&remaining[..pos]);
            out.extend(moved);
            out.extend_from_slice(&remaining[pos..]);
            out
        }
        ReorderTarget::After(anchor) => {
            let pos = remaining
                .iter()
                .position(|&i| i == anchor)
                .expect("anchor in remaining");
            let mut out = Vec::with_capacity(len);
            out.extend_from_slice(&remaining[..=pos]);
            out.extend(moved);
            out.extend_from_slice(&remaining[pos + 1..]);
            out
        }
    }
}

#[derive(Clone, Copy)]
enum ReorderTarget {
    Start,
    End,
    Before(usize),
    After(usize),
}

fn reorder_siblings<T>(
    siblings: &mut [T],
    selected: &HashSet<usize>,
    position: ReorderTarget,
) -> bool {
    reorder_siblings_with(siblings.len(), selected, position, |a, b| {
        siblings.swap(a, b);
    })
}

fn reorder_siblings_with(
    len: usize,
    selected: &HashSet<usize>,
    position: ReorderTarget,
    mut swap: impl FnMut(usize, usize),
) -> bool {
    // perm[destination] is the original source. Follow its cycles in place:
    // even a wide group only needs scratch indices, not another Element list.
    let mut perm = reorder_indices(len, selected, position);
    let mut changed = false;
    for start in 0..perm.len() {
        let mut dst = start;
        loop {
            let src = std::mem::replace(&mut perm[dst], dst);
            if src == start {
                break;
            }
            swap(dst, src);
            changed = true;
            dst = src;
        }
    }
    changed
}

pub(crate) fn validate_move_anchor(
    desc: &PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    anchor: &ElementRef,
) -> Result<()> {
    if anchor.selection().is_some() || anchor.is_occurrence_restricted() {
        return Err(Error::Data(
            "move_elements() anchor must be a declaration-level reference".into(),
        ));
    }
    let (desc, _) = read_host(desc, anchor)?;
    if let Some(tree) =
        local::LocalTree::component(desc, root, ancestors, placement, declaring_panel, anchor)?
    {
        tree.declaration(anchor)?;
    } else {
        resolve_ref(desc, root, ancestors, placement, declaring_panel, anchor)?;
    }
    Ok(())
}

/// Atomically reorder sibling declarations sharing one immediate parent (`02`).
///
/// Preserves current relative order among moved siblings and never renumbers `LayerSlot::Added(i)`.
pub(crate) fn move_elements(
    desc: &mut PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    refs: &[ElementRef],
    order: &LayerOrder,
) -> Result<()> {
    if refs.is_empty() {
        // Still validate explicit anchor ref if provided.
        if let LayerOrder::Before(LayerAnchor::Ref(a)) | LayerOrder::After(LayerAnchor::Ref(a)) =
            order
        {
            validate_move_anchor(desc, root, ancestors, placement, declaring_panel, a)?;
        }
        return Ok(());
    }
    let mut staged = desc.clone();
    if refs[0].component_root().is_some() && desc.component_birth().is_none() {
        let scope = path_text::Scope {
            root,
            ancestors,
            placement,
            declaring_panel,
        };
        local::component::move_elements(&mut staged, scope, refs, order)?;
        *desc = staged;
        return Ok(());
    }
    let mut resolved = Vec::with_capacity(refs.len());
    let mut seen_ids: HashSet<InstanceId> = HashSet::new();
    for r in refs {
        if r.selection().is_some() || r.is_occurrence_restricted() {
            return Err(Error::Data(
                "move_elements() requires declaration-level references; call .declaration() first"
                    .into(),
            ));
        }
        let (t, _) = resolve_ref(&staged, root, ancestors, placement, declaring_panel, r)?;
        if !seen_ids.insert(r.instance().clone()) {
            return Err(Error::Data(
                "duplicate target reference in atomic move_elements batch".into(),
            ));
        }
        resolved.push((t, r));
    }

    let first_parent = resolved[0].1.parent_id().cloned();
    if first_parent.is_none() && staged.panel_root.is_some() {
        return Err(Error::Data(
            "a direct Canvas root has no sibling declaration order; move its panel instead".into(),
        ));
    }
    for (_, r) in &resolved[1..] {
        if r.parent_id() != first_parent.as_ref() {
            return Err(Error::Data(
                "move_elements() requires all targets to be direct siblings under the same parent"
                    .into(),
            ));
        }
    }

    match &resolved[0].0 {
        ResolvedTarget::PrimaryRoot
        | ResolvedTarget::PointLayer { .. }
        | ResolvedTarget::BarPointLayer { .. }
        | ResolvedTarget::AuthoredRoot { .. }
        | ResolvedTarget::ScientificRoot { .. } => {
            let draw_order = &staged.payload.layer_draw_order;
            let mut selected_idx = HashSet::new();
            for (_, r) in &resolved {
                let pos = draw_order
                    .iter()
                    .position(|&s| Some(s) == r.layer_slot())
                    .expect("live layer slot in draw order");
                selected_idx.insert(pos);
            }
            let target_pos = match order {
                LayerOrder::Above => ReorderTarget::End,
                LayerOrder::Below => ReorderTarget::Start,
                LayerOrder::Before(anchor) | LayerOrder::After(anchor) => {
                    let anchor_slot = match anchor {
                        LayerAnchor::Slot(s) => {
                            if !draw_order.contains(s) {
                                return Err(Error::Data(
                                    format!("anchor layer slot {s:?} is not present").into(),
                                ));
                            }
                            *s
                        }
                        LayerAnchor::Ref(ar) => {
                            if ar.selection().is_some() || ar.is_occurrence_restricted() {
                                return Err(Error::Data(
                                    "move_elements() anchor must be a declaration-level reference"
                                        .into(),
                                ));
                            }
                            let _ = resolve_ref(
                                &staged,
                                root,
                                ancestors,
                                placement,
                                declaring_panel,
                                ar,
                            )?;
                            if ar.parent_id().is_some() {
                                return Err(Error::Data(
                                    "move_elements() anchor must be a sibling root layer".into(),
                                ));
                            }
                            ar.scientific_slot()?
                        }
                    };
                    let apos = draw_order
                        .iter()
                        .position(|&s| s == anchor_slot)
                        .expect("anchor slot");
                    if selected_idx.contains(&apos) {
                        return Err(Error::Data(
                            "move_elements() anchor cannot be one of the moved elements".into(),
                        ));
                    }
                    if matches!(order, LayerOrder::Before(_)) {
                        ReorderTarget::Before(apos)
                    } else {
                        ReorderTarget::After(apos)
                    }
                }
            };
            let perm = reorder_indices(draw_order.len(), &selected_idx, target_pos);
            let next: Vec<LayerSlot> = perm.into_iter().map(|i| draw_order[i]).collect();
            staged.payload_mut().layer_draw_order = next;
        }
        ResolvedTarget::PrimaryChild { .. } | ResolvedTarget::ScientificChild { .. } => {
            return Err(Error::Data(
                "cannot reorder fixed role children inside a scientific plot layer".into(),
            ));
        }
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => {
            let parent_vec_index = *vec_index;
            let parent_path = path[..path.len() - 1].to_vec();
            let mut selected_idx = HashSet::new();
            for (t, _) in &resolved {
                if let ResolvedTarget::AuthoredElement { order, .. } = t {
                    selected_idx.insert(*order);
                }
            }
            let target_pos = match order {
                LayerOrder::Above => ReorderTarget::End,
                LayerOrder::Below => ReorderTarget::Start,
                LayerOrder::Before(anchor) | LayerOrder::After(anchor) => {
                    let LayerAnchor::Ref(ar) = anchor else {
                        return Err(Error::Data(
                            "LayerSlot anchor is only valid when moving root layers".into(),
                        ));
                    };
                    if ar.selection().is_some() || ar.is_occurrence_restricted() {
                        return Err(Error::Data(
                            "move_elements() anchor must be a declaration-level reference".into(),
                        ));
                    }
                    let (at, _) =
                        resolve_ref(&staged, root, ancestors, placement, declaring_panel, ar)?;
                    if ar.parent_id() != first_parent.as_ref() {
                        return Err(Error::Data(
                            "move_elements() anchor must share the same immediate parent".into(),
                        ));
                    }
                    let ResolvedTarget::AuthoredElement { order: apos, .. } = at else {
                        return Err(Error::Data(
                            "move_elements() anchor must be a sibling element".into(),
                        ));
                    };
                    if selected_idx.contains(&apos) {
                        return Err(Error::Data(
                            "move_elements() anchor cannot be one of the moved elements".into(),
                        ));
                    }
                    if matches!(order, LayerOrder::Before(_)) {
                        ReorderTarget::Before(apos)
                    } else {
                        ReorderTarget::After(apos)
                    }
                }
            };
            let layer_mut = staged.payload_mut().added_layers[parent_vec_index]
                .as_authored_mut()
                .expect("authored layer entry");
            let siblings: &mut Vec<Element> = if parent_path.is_empty() {
                &mut layer_mut.elements
            } else {
                let ElementKind::Group { children } =
                    &mut element_at_path_mut(layer_mut, &parent_path)
                        .expect("parent group")
                        .kind
                else {
                    unreachable!("parent of nested AuthoredElement must be Group");
                };
                children
            };
            reorder_siblings(siblings, &selected_idx, target_pos);
        }
    }

    *desc = staged;
    Ok(())
}

/// Atomically remove one or more declaration-level elements or layers (`02`).
pub(crate) fn remove_elements(
    desc: &mut PlotDescription,
    root: &InstanceId,
    ancestors: &AncestorChain,
    placement: &InstanceId,
    declaring_panel: &PanelPath,
    refs: &[ElementRef],
) -> Result<()> {
    if refs.is_empty() {
        return Ok(());
    }
    let mut staged = desc.clone();
    let mut seen_ids: HashSet<InstanceId> = HashSet::new();
    let mut resolved = Vec::with_capacity(refs.len());
    let scope = path_text::Scope {
        root,
        ancestors,
        placement,
        declaring_panel,
    };
    let mut components = local::component::Batch::default();
    for r in refs {
        if components.collect(desc, scope, r, None)? {
            continue;
        }
        if r.selection().is_some() || r.is_occurrence_restricted() {
            return Err(Error::Data(
                "remove_elements() requires declaration-level references; call .declaration() first"
                    .into(),
            ));
        }
        let (t, _) = resolve_ref(&staged, root, ancestors, placement, declaring_panel, r)?;
        if !seen_ids.insert(r.instance().clone()) {
            return Err(Error::Data(
                "duplicate target reference in atomic remove_elements batch".into(),
            ));
        }
        resolved.push((t, r));
    }
    if staged.panel_root.is_some() && resolved.len() > 1 {
        for (target, _) in &resolved {
            let ids = ancestry_ids(&staged, placement, target);
            if ids.iter().rev().skip(1).any(|id| seen_ids.contains(id)) {
                return Err(Error::Data(
                    "cannot remove overlapping ancestor and descendant declarations".into(),
                ));
            }
        }
    }
    components.remove(&mut staged, scope)?;
    if resolved.is_empty() {
        *desc = staged;
        return Ok(());
    }

    let mut remove_primary = false;
    let mut remove_slots: HashSet<usize> = HashSet::new();
    let mut remove_element_ids: HashSet<InstanceId> = HashSet::new();
    let mut dead_ids: HashSet<InstanceId> = HashSet::new();

    for (target, _) in &resolved {
        match target {
            ResolvedTarget::PrimaryRoot => {
                if !staged.payload.drawing_editable {
                    return Err(Error::Data(
                        "cannot remove the Primary layer from an exact plot family; convert with into_drawing() / as_drawing() first"
                            .into(),
                    ));
                }
                remove_primary = true;
                dead_ids.insert(placement.clone());
                dead_ids.insert(staged.identity.clone());
                dead_ids.extend(staged.payload.primary_child_ids.all_ids());
            }
            ResolvedTarget::PrimaryChild { .. } | ResolvedTarget::ScientificChild { .. } => {
                return Err(Error::Data(
                    "cannot remove a fixed role child from a scientific plot layer; hide it with visible=False instead"
                        .into(),
                ));
            }
            ResolvedTarget::PointLayer {
                vec_index, slot, ..
            } => {
                remove_slots.insert(*slot);
                dead_ids.insert(staged.payload.point_layers[*vec_index].identity.clone());
            }
            ResolvedTarget::BarPointLayer {
                vec_index, slot, ..
            } => {
                remove_slots.insert(*slot);
                dead_ids.insert(staged.payload.bar_point_layers[*vec_index].identity.clone());
            }
            ResolvedTarget::AuthoredRoot {
                vec_index, slot, ..
            }
            | ResolvedTarget::ScientificRoot {
                vec_index, slot, ..
            } => {
                remove_slots.insert(*slot);
                collect_added_content_subtree_ids(
                    &staged.payload.added_layers[*vec_index].content,
                    &mut dead_ids,
                );
            }
            ResolvedTarget::AuthoredElement {
                vec_index,
                slot,
                path,
                ..
            } if staged.has_element_root() && path.len() == 1 => {
                remove_slots.insert(*slot);
                collect_added_content_subtree_ids(
                    &staged.payload.added_layers[*vec_index].content,
                    &mut dead_ids,
                );
            }
            ResolvedTarget::AuthoredElement {
                vec_index, path, ..
            } => {
                let layer = staged.payload.added_layers[*vec_index]
                    .as_authored()
                    .expect("authored layer entry");
                let el = element_at_path(layer, path).expect("resolved element");
                remove_element_ids.insert(el.id.clone());
                collect_element_subtree_ids(el, &mut dead_ids);
            }
        }
    }

    if remove_primary {
        let p = staged.payload_mut();
        p.primary_present = false;
        p.scale_targets
            .retain(|(key, _)| key.slot() != LayerSlot::Primary);
        p.layer_draw_order.retain(|&s| s != LayerSlot::Primary);
        p.scale_color_formats
            .retain(|sref, _| sref.slot() != LayerSlot::Primary);
    }

    if !remove_slots.is_empty() {
        let p = staged.payload_mut();
        p.scale_targets.retain(
            |(key, _)| !matches!(key.slot(),LayerSlot::Added(id) if remove_slots.contains(&id)),
        );
        p.scale_color_formats.retain(|sref, _| match sref.slot() {
            LayerSlot::Added(n) => !remove_slots.contains(&n),
            LayerSlot::Primary => true,
        });
        p.layer_draw_order.retain(|s| match s {
            LayerSlot::Added(n) => !remove_slots.contains(n),
            LayerSlot::Primary => true,
        });
        let mut retained_points = Vec::new();
        let mut retained_point_slots = Vec::new();
        for (l, s) in p.point_layers.drain(..).zip(p.point_layer_slots.drain(..)) {
            if !remove_slots.contains(&s) {
                retained_points.push(l);
                retained_point_slots.push(s);
            }
        }
        p.point_layers = retained_points;
        p.point_layer_slots = retained_point_slots;

        let mut retained_bars = Vec::new();
        let mut retained_bar_slots = Vec::new();
        for (l, s) in p
            .bar_point_layers
            .drain(..)
            .zip(p.bar_point_layer_slots.drain(..))
        {
            if !remove_slots.contains(&s) {
                retained_bars.push(l);
                retained_bar_slots.push(s);
            }
        }
        p.bar_point_layers = retained_bars;
        p.bar_point_layer_slots = retained_bar_slots;

        p.added_layers.retain(|e| !remove_slots.contains(&e.slot));
    }

    if !remove_element_ids.is_empty() {
        for entry in &mut staged.payload_mut().added_layers {
            let Some(layer) = entry.as_authored_mut() else {
                continue;
            };
            let had_any = !layer.elements.is_empty();
            prune_elements_by_id(&mut layer.elements, &remove_element_ids)?;
            if had_any && layer.elements.is_empty() {
                return Err(Error::Data(
                    "cannot remove the last element from an authored Layer; remove the Layer itself instead"
                        .into(),
                ));
            }
        }
    }

    finish_structure(desc, &mut staged, scope, &dead_ids)?;
    *desc = staged;
    Ok(())
}

fn prune_elements_by_id(list: &mut Vec<Element>, remove: &HashSet<InstanceId>) -> Result<()> {
    list.retain(|el| !remove.contains(&el.id));
    visit_authored_mut(list, |el| {
        if let ElementKind::Group { children } = &mut el.kind {
            children.retain(|child| !remove.contains(&child.id));
        }
        Ok(())
    })
}

// ── Per-row override resolution helper for renderers ─────────────────────────

/// Compute the merged local override record for one primary scientific mark
/// in precedence order: `declaration` < `group` < `member` < `row_slot` < `row_id`,
/// checking both primary-root delegated overrides (`placement` / `desc.identity`)
/// and child-role overrides (`role`, `side`).
#[must_use]
pub(crate) fn resolve_primary_mark_override(
    desc: &PlotDescription,
    placement: Option<&InstanceId>,
    role: ElementRole,
    side: Option<ElementSide>,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    group_key: Option<&GroupKey>,
    member_key: Option<&crate::elements::MemberKey>,
    facet_panel: Option<&PanelPath>,
) -> LocalEditRecord {
    resolve_primary_mark_override_on(
        desc,
        placement,
        role,
        side,
        None,
        row_slot,
        row_id,
        group_key,
        member_key,
        facet_panel,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "resolves declaration, axis-qualified child, occurrence, and member overrides in one pass"
)]
pub(crate) fn resolve_primary_mark_override_on(
    desc: &PlotDescription,
    placement: Option<&InstanceId>,
    role: ElementRole,
    side: Option<ElementSide>,
    axis: Option<&crate::coordinates::AxisRef>,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    group_key: Option<&GroupKey>,
    member_key: Option<&crate::elements::MemberKey>,
    facet_panel: Option<&PanelPath>,
) -> LocalEditRecord {
    let mut merged = LocalEditRecord::default();
    let map = &desc.payload.element_overrides;
    if map.is_empty() {
        return merged;
    }
    let ordinal =
        crate::elements::model::primary_child_ordinal(desc.kind, role, axis, group_key.is_some());
    let child_id = desc.payload.primary_child_ids.get(role, side, ordinal);
    let root_id = placement.unwrap_or(&desc.identity);
    let apply_for = |acc: &mut LocalEditRecord,
                     inst: &InstanceId,
                     occ: Option<&PanelPath>,
                     sel: Option<ElementSelection>| {
        if let Some(rec) = map.get(&OverrideKey {
            instance: inst.clone(),
            occurrence: occ.cloned(),
            selection: sel,
        }) {
            acc.merge_from(rec);
        }
    };
    let apply_layer =
        |acc: &mut LocalEditRecord, occ: Option<&PanelPath>, sel: Option<ElementSelection>| {
            apply_for(acc, root_id, occ, sel.clone());
            if root_id != &desc.identity {
                apply_for(acc, &desc.identity, occ, sel.clone());
            }
            if let Some(cid) = child_id {
                apply_for(acc, cid, occ, sel);
            }
        };
    // 1. Declaration-level (child shared, then root occurrence, then child occurrence so
    //    more specific child occurrence always overrides root occurrence).
    if let Some(cid) = child_id {
        apply_for(&mut merged, cid, None, None);
    }
    if let Some(occ) = facet_panel {
        // A facet's primary batch already owns the enclosing group and clip.
        // Inherit delegated mark fields, not a second copy of those effects.
        let child_effects = matches!(occ.steps().last(), Some(crate::layout::PanelStep::Facet(_)))
            .then(|| {
                (
                    merged.opacity,
                    merged.blend,
                    merged.isolation,
                    merged.clip.take(),
                )
            });
        apply_for(&mut merged, root_id, Some(occ), None);
        if root_id != &desc.identity {
            apply_for(&mut merged, &desc.identity, Some(occ), None);
        }
        if let Some(effects) = child_effects {
            (merged.opacity, merged.blend, merged.isolation, merged.clip) = effects;
        }
        if let Some(cid) = child_id {
            apply_for(&mut merged, cid, Some(occ), None);
        }
    }
    // 2. Group selection.
    if let Some(gk) = group_key {
        let sel = ElementSelection::Group(gk.clone());
        apply_layer(&mut merged, None, Some(sel.clone()));
        if let Some(occ) = facet_panel {
            apply_layer(&mut merged, Some(occ), Some(sel));
        }
    }
    // 3. Explicit MemberKey selection.
    if desc.kind == PlotKind::Waffle {
        if let Some(crate::elements::MemberKeyValue::Repeat(
            crate::elements::RepeatBase::Member(base),
            _,
        )) = member_key.map(crate::elements::MemberKey::value)
        {
            let sel = ElementSelection::Member((**base).clone());
            apply_layer(&mut merged, None, Some(sel.clone()));
            if let Some(occ) = facet_panel {
                apply_layer(&mut merged, Some(occ), Some(sel));
            }
        }
    }
    if let Some(mk) = member_key {
        if desc.kind == PlotKind::StageFunnel && mk.group_key().is_some() {
            if let crate::elements::MemberKeyValue::Stage(stage_key) = mk.value() {
                if let Ok(unqualified) = crate::elements::MemberKey::stage(stage_key.clone()) {
                    let sel = ElementSelection::Member(unqualified);
                    apply_layer(&mut merged, None, Some(sel.clone()));
                    if let Some(occ) = facet_panel {
                        apply_layer(&mut merged, Some(occ), Some(sel));
                    }
                }
            }
        }
        let sel = ElementSelection::Member(mk.clone());
        apply_layer(&mut merged, None, Some(sel.clone()));
        if let Some(occ) = facet_panel {
            apply_layer(&mut merged, Some(occ), Some(sel));
        }
    }
    // 4. Positional RowSlot selection.
    if let Some(slot) = row_slot {
        let sel = ElementSelection::RowSlot(desc.observation_slot(slot));
        apply_layer(&mut merged, None, Some(sel.clone()));
        if let Some(occ) = facet_panel {
            apply_layer(&mut merged, Some(occ), Some(sel));
        }
    }
    // 5. Stable RowId selection (highest precedence).
    if let Some(id) = row_id {
        let sel = ElementSelection::RowId(id);
        apply_layer(&mut merged, None, Some(sel.clone()));
        if let Some(occ) = facet_panel {
            apply_layer(&mut merged, Some(occ), Some(sel));
        }
    }
    merged
}

/// Compute the merged local override record for one primary observation mark
/// in precedence order: `declaration` < `group` < `row_slot` < `row_id`.
#[must_use]
pub(crate) fn resolve_primary_observation_override(
    desc: &PlotDescription,
    role: ElementRole,
    side: Option<ElementSide>,
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<&GroupKey>,
    facet_panel: Option<&PanelPath>,
) -> LocalEditRecord {
    resolve_primary_mark_override(
        desc,
        None,
        role,
        side,
        Some(row_slot),
        row_id,
        group_key,
        None,
        facet_panel,
    )
}

/// True if any override exists on a primary child role or on the primary root (member/occurrence/layer).
#[must_use]
pub(crate) fn has_primary_child_overrides(
    desc: &PlotDescription,
    role: ElementRole,
    side: Option<ElementSide>,
) -> bool {
    if desc.payload.element_overrides.is_empty() {
        return false;
    }
    let child_id = desc.payload.primary_child_ids.get(role, side, 0);
    desc.payload.element_overrides.keys().any(|k| {
        child_id.is_some_and(|cid| &k.instance == cid)
            || (k.instance == desc.identity && (k.selection.is_some() || k.occurrence.is_some()))
            || (!is_known_child_or_added(desc, &k.instance)
                && (k.selection.is_some() || k.occurrence.is_some()))
    })
}

fn is_known_child_or_added(desc: &PlotDescription, id: &InstanceId) -> bool {
    desc.payload.primary_child_ids.all_ids().any(|c| &c == id)
        || desc.payload.point_layers.iter().any(|l| &l.identity == id)
        || desc
            .payload
            .bar_point_layers
            .iter()
            .any(|l| &l.identity == id)
        || desc.payload.added_layers.iter().any(|e| {
            let mut ids = HashSet::new();
            collect_added_content_subtree_ids(&e.content, &mut ids);
            ids.contains(id)
        })
}

/// True if any non-empty override targets the primary layer or any primary child role.
#[must_use]
pub(crate) fn has_any_primary_overrides(desc: &PlotDescription) -> bool {
    if desc.payload.element_overrides.is_empty() {
        return false;
    }
    desc.payload.element_overrides.keys().any(|k| {
        desc.payload
            .primary_child_ids
            .all_ids()
            .any(|c| c == k.instance)
            || !desc
                .payload
                .point_layers
                .iter()
                .any(|l| l.identity == k.instance)
                && !desc
                    .payload
                    .bar_point_layers
                    .iter()
                    .any(|l| l.identity == k.instance)
                && !desc.payload.added_layers.iter().any(|e| {
                    let mut ids = HashSet::new();
                    collect_added_content_subtree_ids(&e.content, &mut ids);
                    ids.contains(&k.instance)
                })
    })
}

/// Look up the effective group key for observation `row_slot` on `desc`.
#[must_use]
pub(crate) fn primary_row_group_key(desc: &PlotDescription, row_slot: usize) -> Option<GroupKey> {
    if let Some(groups) = sample_groups(desc) {
        return groups.key_at(row_slot);
    }
    if desc.supplied_profiles_input().is_some() || desc.kind() == PlotKind::Ridgeline {
        return desc.distribution_aggregate_key(row_slot);
    }
    let mut keys: Vec<RawKey> = Vec::new();
    let (hue, group, series) = primary_group_columns(desc);
    if let Some(s) = series {
        keys.push(s.key_at(row_slot)?);
    }
    if let Some(h) = hue {
        keys.push(h.key_at(row_slot)?);
    }
    if let Some(g) = group {
        keys.push(g.key_at(row_slot)?);
    }
    if keys.is_empty() {
        let cat = match desc.payload.input.as_ref() {
            PlotInput::Boxplot { category, .. }
            | PlotInput::BoxplotSummary { category, .. }
            | PlotInput::Boxenplot { category, .. }
            | PlotInput::BoxenplotSummary { category, .. }
            | PlotInput::Violin { category, .. }
            | PlotInput::ViolinCurves { category, .. }
            | PlotInput::Bar { category, .. }
            | PlotInput::HorizontalBar { category, .. } => {
                category.groups(desc.payload.native_scale).ok()
            }
            PlotInput::Raincloud { input } => input
                .samples_input()
                .and_then(|(cat, _)| cat.groups(desc.payload.native_scale).ok())
                .or_else(|| {
                    input
                        .geometry_input()
                        .and_then(|g| g.data.point_category.groups(desc.payload.native_scale).ok())
                }),
            _ => None,
        };
        if let Some(c) = cat {
            return c.key_at(row_slot).map(GroupKey::single);
        }
    }
    match keys.len() {
        0 => None,
        1 => Some(GroupKey::single(keys.pop().expect("one key"))),
        _ => Some(GroupKey::tuple(keys)),
    }
}
