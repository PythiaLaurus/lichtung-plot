//! Root-prepared ordered series, trajectories, and source-ordered paths.

use super::point_labels::{LabelAnchor, LabelGroup, PlacedLabels};
use crate::alpha::{
    marks::{fill_style, line_style, point_ink, push_point, ObservationAlpha},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::builder::PlotDescription;
use crate::coordinates::scale::SegmentPiece;
use crate::data::{category::CategoryKey, CollectivePair, GroupKey, PlotData};
use crate::decorations::legend::source::{FillRole, LayerLabelContext, LineRole, PointRole};
use crate::decorations::legend::GuideSourceKey;
use crate::elements::picking::ConnectionMembers;
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::{ElementRole, LayerSlot};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::PaintRole;
use crate::plots::connection::{
    clipped_edges, connection_piece, ConnectionCoordinate, ConnectionPoint, Projected,
    Sample as ConnectionSample,
};
use crate::plots::shared_x::prepared::categorical_index;
use crate::plots::{ConnectionTemplate, GapPolicy};
use crate::render::backend::{
    with_clip, with_paint, Backend, FillStyle, LineStyle, PlacedText, Point2D, PointStyle,
    TextAnchor,
};
use crate::spec::{LinePathStyle, PlotMeasureContext};
use crate::theme::{AccentColors, CategoryColors};
#[cfg(test)]
use crate::Plot;
use crate::{plots::PlotKind, Error};

mod dependence;
#[cfg(test)]
mod labels_tests;
pub(crate) mod normal_band;
mod ribbon;
mod stroke;
#[cfg(test)]
mod tests;

fn is_series_line(kind: PlotKind) -> bool {
    matches!(
        kind,
        PlotKind::PartialDependence | PlotKind::Line | PlotKind::Step
    )
}

#[derive(Debug)]
pub(crate) struct PreparedLine {
    pub(crate) mark_ranges: [(f64, f64); 2],
    groups: Vec<LineGroup>,
    layers: Vec<PointLayer>,
    primary_accent_slots: usize,
    levels: Vec<(usize, f64)>,
    temporal_divisors: [Option<u128>; 2],
    converters: [Option<crate::units::Converter>; 2],
    categorical_x: bool,
    has_normal_band: bool,
    pub(crate) dependence: Option<crate::plots::DependenceResult>,
    rug: Vec<f64>,
    sample_result: Option<crate::stats::SampleResult>,
}

#[derive(Debug)]
struct ConnectionPiece {
    start_index: usize,
    vertices: Vec<ConnectionSample>,
}

#[derive(Debug)]
struct LineGroup {
    key: Option<GroupKey>,
    identity: Option<CollectivePair>,
    points: Vec<LinePoint>,
    // A singleton may explain a complete band without painting a face.
    complete_band: bool,
    has_band_run: bool,
    normal_band_spans: Vec<normal_band::NormalBandSpan>,
    line_alpha: Option<ResolvedAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
}

#[derive(Debug, Clone)]
struct LinePoint {
    // The skipped observation is not a vertex, member or interpolation operand.
    break_before: bool,
    x: f64,
    source_x: Option<f64>,
    exact_x: Option<i128>,
    y: f64,
    source_y: Option<f64>,
    exact_y: Option<i128>,
    interval: Option<(f64, f64)>,
    hue_key: Option<CategoryKey>,
    alpha: ObservationAlpha,
}

fn prepared_temporal_divisor(
    data: PlotData<'_, '_>,
    chart: &crate::builder::PlotDescription,
    side: usize,
    family: &str,
) -> Result<u128, Error> {
    if let Some(axis) = data.temporal_axis(side) {
        return Ok(axis.divisor);
    }
    if let Some(axis) = chart.prepared_temporal_axis(side)? {
        return Ok(axis.divisor);
    }
    Err(Error::Data(
        format!("{family}: missing prepared temporal axis for side {side}").into(),
    ))
}

impl LineGroup {
    fn runs(&self) -> impl Iterator<Item = &[LinePoint]> {
        self.points.chunk_by(|_, next| !next.break_before)
    }

    fn stroke_runs(&self, closed_loop: bool) -> Vec<std::borrow::Cow<'_, [LinePoint]>> {
        let runs: Vec<&[LinePoint]> = self.runs().collect();
        if !closed_loop || runs.is_empty() {
            return runs.into_iter().map(std::borrow::Cow::Borrowed).collect();
        }
        if runs.len() == 1 {
            let run = runs[0];
            if run.len() >= 2 {
                let mut closed = Vec::with_capacity(run.len() + 1);
                closed.extend_from_slice(run);
                closed.push(run[0].clone());
                return vec![std::borrow::Cow::Owned(closed)];
            }
            return vec![std::borrow::Cow::Borrowed(run)];
        }
        let mut out = Vec::with_capacity(runs.len() - 1);
        for mid in &runs[1..runs.len() - 1] {
            out.push(std::borrow::Cow::Borrowed(*mid));
        }
        let last = runs[runs.len() - 1];
        let first = runs[0];
        let mut wrapped = Vec::with_capacity(last.len() + first.len());
        wrapped.extend_from_slice(last);
        wrapped.extend_from_slice(first);
        out.push(std::borrow::Cow::Owned(wrapped));
        out
    }
}

// Preserve strict diagnostics and dense storage for complete coordinates.
enum LineValues {
    Complete(Vec<f64>),
    WithGaps(Vec<Option<f64>>),
}

impl LineValues {
    fn read(data: PlotData<'_, '_>, column: &str, family: &str, gaps: bool) -> Result<Self, Error> {
        if gaps {
            crate::data::optional_finite_f64(data, column, family).map(Self::WithGaps)
        } else {
            crate::data::strict_finite_f64(data, column, family).map(Self::Complete)
        }
    }

    fn at(&self, row: usize) -> Option<f64> {
        match self {
            Self::Complete(values) => Some(values[row]),
            Self::WithGaps(values) => values[row],
        }
    }
}

fn line_connection_point<'a>(
    point: &LinePoint,
    order: crate::builder::AxisOrder,
    temporal_divisors: [Option<u128>; 2],
    converters: &'a [Option<crate::units::Converter>; 2],
    categorical_x: bool,
) -> ConnectionPoint<'a> {
    let x_side = order.pair([0, 1])[0];
    let coord = |side: usize, display: f64, source: Option<f64>, exact: Option<i128>| {
        if side == x_side && categorical_x {
            ConnectionCoordinate::categorical(display)
        } else {
            match (
                source,
                converters[side].as_ref(),
                exact,
                temporal_divisors[side],
            ) {
                (Some(source), Some(converter), _, _) => {
                    ConnectionCoordinate::converted_numeric(display, source, converter)
                }
                (_, _, Some(exact), Some(divisor)) => {
                    ConnectionCoordinate::temporal(display, exact, divisor)
                }
                _ => ConnectionCoordinate::numeric(display),
            }
        }
    };
    ConnectionPoint::new(
        coord(0, point.x, point.source_x, point.exact_x),
        coord(1, point.y, point.source_y, point.exact_y),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "threads axis order, temporal divisors, optional unit converters and categorical flag into connection_piece"
)]
fn group_connection_pieces(
    template: &ConnectionTemplate,
    order: crate::builder::AxisOrder,
    run: &[LinePoint],
    temporal_divisors: [Option<u128>; 2],
    converters: &[Option<crate::units::Converter>; 2],
    categorical_x: bool,
    project: &mut impl FnMut(f64, f64) -> Result<Projected, Error>,
    context: &str,
) -> Result<Vec<ConnectionPiece>, Error> {
    let mut pieces = Vec::new();
    crate::data::source::reserve_source(&mut pieces, run.len().saturating_sub(1))?;
    let mut previous = None;
    for (pair_index, pair) in run.windows(2).enumerate() {
        crate::operation::check()?;
        let from = line_connection_point(
            &pair[0],
            order,
            temporal_divisors,
            converters,
            categorical_x,
        );
        let to = line_connection_point(
            &pair[1],
            order,
            temporal_divisors,
            converters,
            categorical_x,
        );
        let vertices =
            connection_piece(template, order, from, to, previous, project).map_err(|error| {
                error.with_prefix(&format!(
                    "{context} segment {pair_index} (source slots {} -> {})",
                    pair[0].alpha.slot, pair[1].alpha.slot
                ))
            })?;
        previous = vertices.last().copied();
        pieces.push(ConnectionPiece {
            start_index: pair_index,
            vertices,
        });
    }
    Ok(pieces)
}

#[derive(Debug)]
struct PointLayer {
    visible: bool,
    points: Vec<(usize, (f64, f64))>,
    source_index: usize,
}

#[derive(Debug)]
pub(crate) struct LinePayload {
    clip: crate::layout::PixelRect,
    pub(crate) marks: Vec<LineMark>,
    // Includes routes with no drawable connector in this occurrence.
    routes: Vec<(Option<GroupKey>, usize)>,
    path_sources: Option<crate::input::series::CoordinateSources>,
    connections: std::collections::HashMap<Option<GroupKey>, std::sync::Arc<ConnectionMembers>>,
    rug: Vec<dependence::Rug>,
    layers: Vec<LineOverlayPayload>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

#[derive(Debug)]
struct LineOverlayPayload {
    source_index: usize,
    points: Vec<Point2D>,
    style: PointStyle,
    labels: LayerText,
    meta: Vec<crate::elements::drawn_store::ScatterPointMeta>,
}

#[derive(Debug)]
enum LayerText {
    Literal {
        text: Vec<PlacedText>,
        slots: Vec<usize>,
    },
    Bound {
        labels: PlacedLabels,
    },
}

/// Point layers are independent row sets, even in a selected Line overlay.
/// A shared range can expose rows outside the source's own requested window.
pub(crate) fn label_census(
    host: &crate::orchestrator::registration::PlotRegistration<'_>,
    reg: &crate::orchestrator::registration::PlotRegistration<'_>,
    filter: [bool; 2],
    mut push: impl FnMut(
        crate::elements::point_labels::LabelRecord,
        &crate::Text,
        &crate::theme::TextTheme,
    ) -> crate::Result<()>,
) -> crate::Result<()> {
    let crate::orchestrator::registration::PreparedFamily::Line { marks, .. } = &reg.family else {
        return Ok(());
    };
    if marks.layers.is_empty() {
        return Ok(());
    }
    let contains = super::point_labels::label_windows(host, reg, filter)?;
    for layer in &marks.layers {
        let index = layer.source_index;
        let source = &reg.source.point_layers()[index];
        if (source.literal_labels().is_none() && source.bound_labels().is_none()) || !layer.visible
        {
            continue;
        }
        let mut rows = Vec::new();
        for &(slot, (x, y)) in &layer.points {
            crate::operation::check()?;
            if contains(x, y) {
                crate::render::backend::reserve_text_records(&mut rows, 1)?;
                rows.push((slot, ()));
            }
        }
        if let Some(group) = LabelGroup::supplemental(reg, index) {
            group.census(rows, &mut push)?;
        } else if let Some(values) = source.literal_labels() {
            let role = source
                .label_appearance(&reg.appearance.typography.annotations.point_layer_label)?;
            let appearance =
                crate::text::TextAppearance::from(&role).layout(source.label_layout.as_ref());
            let eligible =
                crate::data::source::collect_source(rows.iter().map(|&(slot, ())| Ok(slot)))?;
            let panel = reg.scope.source_facet_path(reg.source);
            for &slot in &eligible {
                if appearance.includes(slot, &eligible)
                    && crate::elements::primary_emit::aux_slot_visible(
                        reg.source,
                        &source.identity,
                        panel.as_ref(),
                        slot,
                        None,
                    )
                {
                    let label = values
                        .get(slot)
                        .flatten()
                        .expect("prepared point layer label");
                    push(
                        crate::elements::point_labels::LabelRecord::new(None, slot),
                        &crate::Text::new(label),
                        &role,
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// Resolve one prepared path's painted hard span before parent allocation.
pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Line { marks, .. } => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Line intrinsic requires root-prepared paths".into()))?;

    let count = prepared.groups.iter().try_fold(0_u128, |total, group| {
        total
            .checked_add(group.points.len() as u128)
            .ok_or_else(|| Error::Render("Line primary vertex cardinality overflowed".into()))
    })?;
    if count == 0 {
        return Err(Error::Render(
            "Line has no prepared primary vertices".into(),
        ));
    }
    let path_style = if is_series_line(chart.kind()) {
        theme.marks.get_data_lines().get_series_line()
    } else {
        theme.marks.get_data_lines().get_path_line()
    }
    .backend_style((0, 0, 0));
    let mut path = 0.0_f64;
    for group in &prepared.groups {
        path = path.max(crate::render::geometry::line_ink_width(&line_style(
            group.line_alpha,
            path_style.clone(),
        ))?);
    }
    let points_visible = chart.kind() == PlotKind::Trajectory || chart.markers_visible();
    let mark = if points_visible {
        let radius = if is_series_line(chart.kind()) {
            theme.marks.get_points().get_radii().get_path()
        } else {
            theme.marks.get_points().get_radii().get_trajectory()
        };
        let point_style = chart.point_style(theme, (0, 0, 0), radius);
        point_ink(
            &point_style,
            prepared.groups.iter().flat_map(|group| {
                group
                    .points
                    .iter()
                    .map(|point| (point.x, point.y, point.alpha))
            }),
        )?
        .map_or((0.0, 0.0), crate::alpha::marks::PointInk::dimensions)
    } else {
        (0.0, 0.0)
    };
    let mut ribbon = (0.0_f64, 0.0_f64);
    if (chart.kind() == PlotKind::Line && chart.line_band_configured())
        || (chart.kind() == PlotKind::LinePath && chart.normal_band_configured())
    {
        for group in &prepared.groups {
            if !group.has_band_run {
                continue;
            }
            let ink = crate::render::geometry::rectangular_fill_ink_outset(&fill_style(
                group.fill_alpha,
                theme
                    .marks
                    .get_fills()
                    .get_bands()
                    .get_line_band()
                    .backend_style((0, 0, 0)),
            ))?;
            ribbon = (ribbon.0.max(ink.0), ribbon.1.max(ink.1));
        }
    }
    let raw_windows = registered.expect("prepared occurrence").raw_windows();
    Ok((
        if raw_windows[0].is_none() {
            mark.0.max(path).max(ribbon.0)
        } else {
            0.0
        },
        if raw_windows[1].is_none() {
            mark.1.max(path).max(ribbon.1)
        } else {
            0.0
        },
    ))
}

#[derive(Debug)]
pub(crate) enum LineMark {
    Ribbon {
        polygon: Vec<Point2D>,
        style: FillStyle,
        group_key: Option<GroupKey>,
        member_key: Option<Box<crate::elements::MemberKey>>,
        members: Option<std::sync::Arc<crate::data::SourceMembers>>,
        member_rows: Option<std::sync::Arc<crate::data::SourceRows>>,
    },
    Line {
        points: Vec<Point2D>,
        style: LineStyle,
        group_key: Option<GroupKey>,
        member: Option<Box<crate::elements::MemberKey>>,
        /// True only across a paint boundary on the same continuous route.
        continues: bool,
    },
    Points(
        Vec<Point2D>,
        PointStyle,
        Option<GroupKey>,
        Vec<crate::elements::drawn_store::ScatterPointMeta>,
    ),
}

fn subdivide_custom_segment(
    a: (f64, f64),
    b: (f64, f64),
    project: &impl Fn(f64, f64) -> Point2D,
) -> Vec<SegmentPiece<Vec<Point2D>>> {
    const TOL_SQ: f64 = 0.25 * 0.25;
    const MAX_DEPTH: u8 = 10;
    fn is_finite(p: Point2D) -> bool {
        p.x.is_finite() && p.y.is_finite()
    }
    fn point_seg_dist_sq(p: Point2D, a: Point2D, b: Point2D) -> f64 {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len_sq = dx * dx + dy * dy;
        if len_sq == 0.0 {
            let ex = p.x - a.x;
            let ey = p.y - a.y;
            return ex * ex + ey * ey;
        }
        let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0);
        let cx = a.x + t * dx;
        let cy = a.y + t * dy;
        let ex = p.x - cx;
        let ey = p.y - cy;
        ex * ex + ey * ey
    }
    fn rec(
        a: (f64, f64),
        pa: Point2D,
        b: (f64, f64),
        pb: Point2D,
        depth: u8,
        project: &impl Fn(f64, f64) -> Point2D,
        out: &mut Vec<Option<Point2D>>,
    ) {
        let mid = (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1));
        let pm = project(mid.0, mid.1);
        let finite_all = is_finite(pa) && is_finite(pb) && is_finite(pm);
        let need_split = if depth >= MAX_DEPTH {
            false
        } else if !finite_all {
            depth < 6
        } else if depth < 2 {
            true
        } else {
            point_seg_dist_sq(pm, pa, pb) > TOL_SQ
        };
        if need_split {
            rec(a, pa, mid, pm, depth + 1, project, out);
            rec(mid, pm, b, pb, depth + 1, project, out);
        } else {
            out.push(is_finite(pb).then_some(pb));
        }
    }
    let pa = project(a.0, a.1);
    let pb = project(b.0, b.1);
    let mut samples = vec![is_finite(pa).then_some(pa)];
    rec(a, pa, b, pb, 0, project, &mut samples);
    let mut runs = Vec::new();
    let mut cur = Vec::new();
    let mut from_start = true;
    for sample in samples {
        if let Some(pt) = sample {
            if cur.last().is_none_or(|prev: &Point2D| {
                prev.x.to_bits() != pt.x.to_bits() || prev.y.to_bits() != pt.y.to_bits()
            }) {
                cur.push(pt);
            }
        } else {
            if cur.len() >= 2 {
                runs.push(SegmentPiece {
                    points: std::mem::take(&mut cur),
                    from_start,
                    to_end: false,
                });
            } else {
                cur.clear();
            }
            from_start = false;
        }
    }
    // A wholly finite segment collapsed to one point still connects its
    // neighbors. Retain this fact until we decide which strokes to emit.
    if cur.len() >= 2 || (from_start && !cur.is_empty()) {
        runs.push(SegmentPiece {
            points: cur,
            from_start,
            to_end: true,
        });
    }
    runs
}

fn push_custom_runs(
    marks: &mut Vec<LineMark>,
    runs: Vec<SegmentPiece<Vec<Point2D>>>,
    style: &LineStyle,
    group_key: Option<&GroupKey>,
    connected: bool,
) -> Result<bool, Error> {
    if matches!(runs.as_slice(), [piece] if piece.points.len() == 1) {
        return Ok(connected);
    }
    crate::data::source::reserve_source(marks, runs.len())?;
    let reaches_end = runs.last().is_some_and(|last| last.to_end);
    for piece in runs {
        marks.push(LineMark::Line {
            member: None,
            points: piece.points,
            style: style.clone(),
            group_key: group_key.cloned(),
            continues: connected && piece.from_start,
        });
    }
    Ok(reaches_end)
}

/// Resolve the domain in the authored unit for a single preparation. Rendering
/// and the standalone result query must call the same sampler with the same units.
pub(crate) fn sample_curve(
    chart: &PlotDescription,
    host_window: Option<(f64, f64)>,
    owner: Option<&crate::elements::ElementRef>,
) -> crate::Result<crate::stats::SampleResult> {
    use crate::input::PlotInput;
    let [x, y] = chart.payload.axis_order.pair([0, 1]);
    let (x_unit, y_unit) = (chart.source_unit(x), chart.source_unit(y));
    match chart.input_ref() {
        PlotInput::LineFunction(input) => {
            let axis = &chart.payload.axes[x];
            let mut interval = None;
            if input.domain.is_host_axis() {
                interval = host_window.or_else(|| axis.window.map(|w| (w.lower, w.upper)));
                if let (Some(bounds), Some(src), Some(eff)) =
                    (interval, x_unit, axis.effective_unit())
                {
                    if !src.same_representation(eff) {
                        let inverse = eff.converter_in(src, chart.axis_equivalency(x))?;
                        interval = Some(inverse.convert_interval(bounds)?);
                    }
                }
            }
            crate::stats::curve::sample_univariate(
                &input.function,
                &input.domain,
                &input.sampling,
                interval,
                x_unit,
                y_unit,
                owner,
            )
        }
        PlotInput::LinePathFunction(input) => crate::stats::curve::sample_parametric(
            &input.function,
            &input.domain,
            &input.sampling,
            input.domain.get_unit(),
            x_unit,
            y_unit,
            owner,
        ),
        _ => Err(Error::Data(
            format!(
                "{}: sample_result requires a function-backed curve declaration",
                chart.kind().name()
            )
            .into(),
        )),
    }
}

fn sample_coordinate(
    values: &crate::NumericValues,
    index: usize,
    converter: Option<&crate::units::Converter>,
) -> crate::Result<(f64, Option<f64>)> {
    let raw = values
        .get(index)
        .flatten()
        .ok_or_else(|| Error::Render("defined sample point missing a coordinate".into()))?;
    let Some(converter) = converter else {
        return Ok((raw, None));
    };
    let value = converter.convert(raw)?;
    if !value.is_finite() {
        return Err(Error::Data(
            format!(
                "converted {} at sample index {index} is not finite",
                values.raw_name()
            )
            .into(),
        ));
    }
    Ok((value, Some(raw)))
}

type LinePreparation = (
    PreparedLine,
    [(f64, f64); 2],
    Option<crate::orchestrator::registration::PreparedCategorySource>,
    Vec<CategoryKey>,
);

fn axis_converter(
    chart: &PlotDescription,
    logical: usize,
    numeric: bool,
    column: Option<crate::data::DataColumn<'_>>,
) -> Result<Option<crate::units::Converter>, Error> {
    if !numeric {
        return Ok(None);
    }
    let display_side = chart.payload.axis_order.pair([0, 1])[logical];
    let col_unit = match column {
        Some(crate::data::DataColumn::Numeric(col)) => col.get_unit(),
        _ => None,
    };
    let from = col_unit.or_else(|| chart.source_unit(display_side));
    let to = chart.payload.axes[display_side].effective_unit();
    match (from, to) {
        (Some(from), Some(to)) if !from.same_representation(to) => Ok(Some(
            from.converter_in(to, chart.axis_equivalency(display_side))?,
        )),
        _ => Ok(None),
    }
}

fn point_layers(chart: &PlotDescription, data: PlotData<'_, '_>) -> crate::Result<Vec<PointLayer>> {
    let mut layers = Vec::new();
    crate::data::source::reserve_source(&mut layers, chart.point_layers().len())?;
    let panel = data.source_facet_path();
    for (index, layer) in chart.point_layers().iter().enumerate() {
        let mut buffer = [0_u8; 64];
        let mut cursor = std::io::Cursor::new(buffer.as_mut_slice());
        std::io::Write::write_fmt(&mut cursor, format_args!("line point layer {index}"))
            .expect("bounded layer index");
        let length = usize::try_from(cursor.position()).expect("bounded layer index");
        let context = std::str::from_utf8(&buffer[..length]).expect("ASCII layer index");
        let x = layer.x_values();
        let y = layer.y_values();
        if x.is_empty() || x.len() != y.len() {
            return Err(Error::Data(
                "line point layer: x and y columns must have equal non-zero lengths".into(),
            ));
        }
        let selected = layer.route.slots(panel.as_ref(), x.len())?;
        let points = crate::data::source::collect_source(selected.map(|row| {
            Ok((
                row,
                (
                    crate::data::strict_numeric_value(x, row, context)?,
                    crate::data::strict_numeric_value(y, row, context)?,
                ),
            ))
        }))?;
        let labels = layer.literal_labels();
        if let Some(values) = labels {
            for &(row, _) in &points {
                if values.get(row).flatten().is_none() {
                    return Err(Error::Data(
                        format!("{context}: label contains null at source row {row}").into(),
                    ));
                }
            }
        }
        if labels.is_some_and(|labels| labels.len() != x.len()) {
            return Err(Error::Data(
                "line point layer: labels must align one-to-one with x and y".into(),
            ));
        }
        if let Some(text) = layer.legend_content() {
            text.validate_content("point layer legend label")?;
        }
        layers.push(PointLayer {
            visible: crate::elements::primary_emit::resolve_aux_layer_visible(
                chart,
                &layer.identity,
                panel.as_ref(),
            ),
            points,
            source_index: index,
        });
    }
    Ok(layers)
}

fn point_ranges(groups: &[LineGroup], layers: &[PointLayer]) -> [(f64, f64); 2] {
    let mut ranges = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    for (x, y) in groups
        .iter()
        .flat_map(|g| g.points.iter().map(|p| (p.x, p.y)))
        .chain(
            layers
                .iter()
                .flat_map(|layer| layer.points.iter().map(|&(_, xy)| xy)),
        )
    {
        ranges[0] = (ranges[0].0.min(x), ranges[0].1.max(x));
        ranges[1] = (ranges[1].0.min(y), ranges[1].1.max(y));
    }
    ranges
}

impl PreparedLine {
    pub(crate) fn sample_result(&self) -> Option<&crate::stats::SampleResult> {
        self.sample_result.as_ref()
    }

    pub(crate) fn group_keys(&self) -> impl Iterator<Item = &GroupKey> {
        self.groups.iter().filter_map(|group| group.key.as_ref())
    }

    pub(crate) fn complete_band(&self) -> bool {
        !self.groups.is_empty() && self.groups.iter().all(|g| g.complete_band)
    }

    pub(crate) const fn has_normal_band(&self) -> bool {
        self.has_normal_band
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let line = if is_series_line(chart.kind()) {
            theme.marks.get_data_lines().get_series_line()
        } else {
            theme.marks.get_data_lines().get_path_line()
        };
        if self.dependence.is_some() {
            if let Some(group) = self.groups.iter().find(|g| g.key.is_some()) {
                guide.line(
                    AlphaGlyphRole::Line,
                    AlphaUnitKind::Single,
                    AlphaUnit::Single,
                    group.line_alpha,
                    line.backend_style((0, 0, 0)),
                    false,
                )?;
            }
            return Ok(());
        }
        let radius = if is_series_line(chart.kind()) {
            theme.marks.get_points().get_radii().get_path()
        } else {
            theme.marks.get_points().get_radii().get_trajectory()
        };
        let point = chart.legend_point_style(theme, (0, 0, 0), radius);
        let band = theme.marks.get_fills().get_bands().get_line_band();
        for group in &self.groups {
            let unit = AlphaUnit::series(chart, group.identity.as_ref())?;
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Series,
                unit.clone(),
                group.line_alpha,
                line.backend_style((0, 0, 0)),
                false,
            )?;
            if chart.kind() == PlotKind::Trajectory || chart.markers_visible() {
                for vertex in &group.points {
                    guide.point(AlphaGlyphRole::Primary, vertex.alpha, point.clone(), false)?;
                }
            }
            if ((chart.kind() == PlotKind::Line && chart.line_band_configured())
                || (chart.kind() == PlotKind::LinePath && chart.normal_band_configured()))
                && group.has_band_run
            {
                guide.fill(
                    AlphaGlyphRole::Fill,
                    AlphaUnitKind::Series,
                    unit,
                    group.fill_alpha,
                    band.backend_style((0, 0, 0)),
                    band.get_outline()
                        .is_some_and(|outline| outline.mapped_width().is_some()),
                )?;
            }
        }
        Ok(())
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<(std::sync::Arc<CategoryColors>, AccentColors), Error> {
        let map = binding.resolve(binding.values(), theme, resources)?;
        let slots = self
            .primary_accent_slots
            .checked_add(self.layers.len())
            .ok_or_else(|| Error::Render("Line accent slot count overflowed".into()))?;
        let accent = AccentColors::resolve(theme.marks.get_accents(), slots)?;
        Ok((map, accent))
    }

    fn group_color(
        chart: &crate::builder::PlotDescription,
        group: &LineGroup,
        theme: &crate::theme::ResolvedTheme,
        map: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<(u8, u8, u8), Error> {
        if chart.kind() == PlotKind::PartialDependence {
            return accent.color(usize::from(group.key.is_none()));
        }
        let hue_paths = chart.kind() == PlotKind::LinePath
            && chart.line_path_style_spec() == LinePathStyle::Hue;
        if is_series_line(chart.kind()) {
            if let Some(hue) = group
                .identity
                .as_ref()
                .and_then(|identity| identity.hue.as_deref())
            {
                map.color(hue)
            } else {
                accent.color(0)
            }
        } else if hue_paths {
            let hue = group
                .identity
                .as_ref()
                .and_then(|identity| identity.hue.as_deref())
                .ok_or_else(|| {
                    Error::Render("line path: hue-styled path has no resolved hue index".into())
                })?;
            map.color(hue)
        } else {
            Ok(theme.marks.get_neutral_paints().get_path().as_rgb())
        }
    }
    pub(crate) fn checked_primary_mark_count(&self) -> Result<u128, Error> {
        self.groups
            .iter()
            .try_fold(self.rug.len() as u128, |count, group| {
                count
                    .checked_add(group.points.len() as u128)
                    .ok_or_else(|| Error::Render("Line primary vertex count overflowed".into()))
            })
    }

    pub(crate) fn group_order(
        &self,
        chart: &crate::builder::PlotDescription,
        collectives: Option<&[crate::data::CollectivePair]>,
        groups: Option<&[String]>,
    ) -> Result<Vec<usize>, Error> {
        let collective = chart.line_uses_hue_partition();
        let mut order = crate::data::source::collect_source((0..self.groups.len()).map(Ok))?;
        crate::data::source::sort_source_by(&mut order, |a, b| {
            let key = |index: usize| {
                let group = &self.groups[index];
                group
                    .identity
                    .as_ref()
                    .and_then(|identity| {
                        if collective {
                            collectives
                                .and_then(|pairs| pairs.iter().position(|pair| pair == identity))
                        } else {
                            groups.and_then(|levels| {
                                levels
                                    .iter()
                                    .position(|level| Some(level) == identity.group.as_ref())
                            })
                        }
                    })
                    .unwrap_or(index)
            };
            (key(*a), *a).cmp(&(key(*b), *b))
        })?;
        Ok(order)
    }

    /// Exact legend glyphs from prepared semantic groups; no assigned panel,
    /// source reprojection, or font environment is needed.
    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[usize],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let (map, accent) = self.resolved_colors(binding, theme, operation)?;
        self.guide_entries_with_colors(chart, binding, theme, order, &map, &accent)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "builds collective, trajectory row-hue, and point-layer guide entries"
    )]
    fn guide_entries_with_colors(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,

        order: &[usize],
        map: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let mut entries = Vec::new();
        let marker_plan =
            chart.marker_plan(self.sample_result.as_ref().map(|r| r.parameters().len()))?;
        let hue_paths = chart.kind() == PlotKind::LinePath
            && chart.line_path_style_spec() == LinePathStyle::Hue;
        let use_auxiliary_pattern = map.uses_auxiliary_cue()
            && crate::orchestrator::registration::line_auxiliary_pattern_allowed(chart, theme);
        if let crate::input::PlotInput::PartialDependence(input) = chart.input_ref() {
            for average in [false, true] {
                if let Some(group) = self.groups.iter().find(|g| g.key.is_none() == average) {
                    let color = Self::group_color(chart, group, theme, map, accent)?;
                    let style = line_style(
                        group.line_alpha,
                        theme
                            .marks
                            .get_data_lines()
                            .get_series_line()
                            .backend_style(color),
                    );
                    let name = if average {
                        &input.average_name
                    } else {
                        &input.individual_name
                    };
                    entries.push(
                        GuideSourceKey::literal(
                            crate::decorations::legend::GuideEntryIdentity::dependence(
                                name, average,
                            )?,
                            crate::decorations::legend::source::LiteralDomain::Dependence,
                        )
                        .with_line(style, LineRole::SeriesLine),
                    );
                }
            }
            return Ok(entries);
        }
        for &index in order {
            let group = &self.groups[index];
            let color = Self::group_color(chart, group, theme, map, accent)?;
            let Some(identity) = group
                .identity
                .as_ref()
                .filter(|identity| identity.hue.is_some())
            else {
                continue;
            };

            let has_fill =
                matches!(chart.kind(), PlotKind::Line | PlotKind::LinePath) && group.complete_band;
            let (line, line_role) = if is_series_line(chart.kind()) {
                (
                    theme.marks.get_data_lines().get_series_line(),
                    LineRole::SeriesLine,
                )
            } else {
                (
                    theme.marks.get_data_lines().get_path_line(),
                    LineRole::PathLine,
                )
            };
            let mut line_style = line.backend_style(color);
            if use_auxiliary_pattern {
                if let Some(hue) = identity.hue.as_deref() {
                    if let Some(slot) = map.index_of_token(hue) {
                        line_style.pattern = CategoryColors::auxiliary_line_pattern(slot)?;
                    }
                }
            }
            crate::data::source::reserve_source(&mut entries, 1)?;
            let identity = chart.collective_legend_identity(identity)?;
            let mut key = GuideSourceKey::collective(identity, chart, false)?;
            let marker = chart.markers_visible()
                && group
                    .points
                    .iter()
                    .any(|p| marker_plan.includes(p.alpha.slot));
            if chart.payload.path_color.is_none() {
                key = key.with_line(line_style, line_role);
            } else if !has_fill && !marker {
                continue;
            }
            if use_auxiliary_pattern && chart.payload.path_color.is_none() {
                key = key.with_hue_auxiliary_line_pattern()?;
            }
            if marker {
                key = key.with_point(
                    chart.legend_point_style(
                        theme,
                        color,
                        if is_series_line(chart.kind()) {
                            theme.marks.get_points().get_radii().get_path()
                        } else {
                            theme.marks.get_points().get_radii().get_trajectory()
                        },
                    ),
                    PointRole::Primary,
                );
            }
            if has_fill {
                key = key.with_fill(
                    theme.marks.get_fills().get_bands().get_line_band(),
                    color,
                    FillRole::LineBand,
                );
            }
            entries.push(key);
        }
        if !is_series_line(chart.kind())
            && (chart.kind() == PlotKind::Trajectory || chart.markers_visible())
            && !hue_paths
        {
            let levels = binding.values();
            crate::data::source::reserve_source(&mut entries, levels.clone().count())?;
            for label in levels.filter(|label| {
                binding.local_values().any(|value| value == *label)
                    && (chart.payload.markers_at.is_none()
                        || self.groups.iter().flat_map(|g| &g.points).any(|p| {
                            marker_plan.includes(p.alpha.slot)
                                && p.hue_key
                                    .as_ref()
                                    .is_some_and(|k| k.as_ref().value == *label)
                        }))
            }) {
                entries.push(
                    GuideSourceKey::row_hue(chart.point_legend_identity(label)?)?.with_point(
                        chart.legend_point_style(
                            theme,
                            map.color(label)?,
                            theme.marks.get_points().get_radii().get_trajectory(),
                        ),
                        PointRole::Primary,
                    ),
                );
            }
        }
        for layer in self.layers.iter().filter(|layer| !layer.points.is_empty()) {
            let index = layer.source_index;
            let source = &chart.point_layers()[index];
            if !layer.visible {
                continue;
            }
            if let Some(label) = source.legend_content() {
                crate::data::source::reserve_source(&mut entries, 1)?;
                let style = source.point_style(
                    accent.color(self.primary_accent_slots + index)?,
                    theme.marks.get_points().get_supplemental(),
                );
                let key = GuideSourceKey::layer(
                    label,
                    LayerLabelContext::for_plot(chart),
                    crate::elements::LayerSlot::Added(chart.payload.point_layer_slots[index]),
                )?;
                entries.push(if source.get_color().is_some() {
                    key.with_exact_point(style, PointRole::Supplemental)
                } else {
                    key.with_point(style, PointRole::Supplemental)
                });
            }
        }
        Ok(entries)
    }

    pub(crate) fn new(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        conditions: Option<&[String]>,
        collectives: Option<&[crate::data::CollectivePair]>,
    ) -> Result<LinePreparation, Error> {
        Self::new_with_host_domain(chart, data, conditions, collectives, None)
    }

    pub(crate) fn new_with_host_domain(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        conditions: Option<&[String]>,
        collectives: Option<&[crate::data::CollectivePair]>,
        host_x_domain: Option<(f64, f64)>,
    ) -> Result<LinePreparation, Error> {
        if chart.kind() == PlotKind::PartialDependence {
            return Self::prepare_dependence(chart, data);
        }
        if chart.is_function_curve() {
            return Self::prepare_function(chart, data, host_x_domain);
        }
        let (mut prepared, ranges, conditions, hues) =
            Self::prepare_scientific(chart, data, conditions, collectives)?;
        let include_hue = chart.line_uses_hue_partition();
        let alpha = chart.prepare_collective_alpha(
            AlphaTarget::Line,
            AlphaUnitKind::Series,
            include_hue,
            data.facet_selector()?,
        )?;
        let fill_alpha = (chart.kind() == PlotKind::Line)
            .then(|| {
                chart.prepare_collective_alpha(
                    AlphaTarget::Fill,
                    AlphaUnitKind::Series,
                    true,
                    data.facet_selector()?,
                )
            })
            .transpose()?;
        for group in &mut prepared.groups {
            let identity = group.identity.as_ref().ok_or_else(|| {
                Error::Render("prepared line series has no scientific identity".into())
            })?;
            group.line_alpha = alpha.collective(chart, identity)?;
            if let Some(alpha) = fill_alpha
                .as_ref()
                .filter(|_| group.has_band_run || group.complete_band)
            {
                group.fill_alpha = alpha.collective(chart, identity)?;
            }
        }
        Ok((prepared, ranges, conditions, hues))
    }

    fn prepare_function(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        host_x_domain: Option<(f64, f64)>,
    ) -> Result<LinePreparation, Error> {
        let layers = point_layers(chart, data)?;
        let converters = [
            axis_converter(chart, 0, true, None)?,
            axis_converter(chart, 1, true, None)?,
        ];
        let sample = sample_curve(chart, host_x_domain, None)?;
        let fixed_alpha = |target| {
            chart
                .alpha_inputs()
                .get(target)
                .get_fixed()
                .map(|alpha| ResolvedAlpha { index: None, alpha })
        };
        let fixed_point_alpha = fixed_alpha(AlphaTarget::Point);
        let mut points = Vec::new();
        let total = sample.parameters().len();
        crate::data::source::reserve_source(&mut points, total)?;
        let mut break_before = false;
        for index in 0..total {
            crate::operation::check()?;
            if !sample.defined().get(index).flatten().unwrap_or(false) {
                break_before = true;
                continue;
            }
            let (x, source_x) = sample_coordinate(sample.x(), index, converters[0].as_ref())?;
            let (y, source_y) = sample_coordinate(sample.y(), index, converters[1].as_ref())?;
            points.push(LinePoint {
                break_before,
                x,
                y,
                source_x,
                source_y,
                exact_x: None,
                exact_y: None,
                interval: None,
                hue_key: None,
                alpha: ObservationAlpha {
                    slot: index,
                    source_row: index,
                    value: fixed_point_alpha,
                },
            });
            break_before = false;
        }
        let groups = vec![LineGroup {
            key: None,
            identity: None,
            points,
            complete_band: false,
            has_band_run: false,
            normal_band_spans: Vec::new(),
            line_alpha: fixed_alpha(AlphaTarget::Line),
            fill_alpha: None,
        }];
        let line = Self {
            mark_ranges: point_ranges(&groups, &layers),
            groups,
            layers,
            primary_accent_slots: 1,
            levels: Vec::new(),
            temporal_divisors: [None, None],
            converters,
            categorical_x: false,
            has_normal_band: false,
            dependence: None,
            rug: Vec::new(),
            sample_result: Some(sample),
        };
        line.finish(chart, data, None, Vec::new())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one preparation resolves grouped points, geometry, ranges and categorical sources"
    )]
    fn prepare_scientific(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        conditions: Option<&[String]>,
        collectives: Option<&[crate::data::CollectivePair]>,
    ) -> Result<LinePreparation, Error> {
        data.validate_row_source()?;
        let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
        let kind = chart.kind();
        let family = match kind {
            PlotKind::Line => "line",
            PlotKind::Step => "step",
            PlotKind::Trajectory => "trajectory",
            PlotKind::LinePath => "line path",
            _ => {
                return Err(Error::Data(
                    "line preparation requires a line family".into(),
                ))
            }
        };
        let x_col = chart
            .x_col()
            .ok_or_else(|| Error::Data(format!("{family}: x column not set").into()))?;
        let y_col = chart
            .y_col()
            .ok_or_else(|| Error::Data(format!("{family}: y column not set").into()))?;
        if kind == PlotKind::Trajectory && chart.group_col().is_none() {
            return Err(Error::Data(
                format!("{family}: explicit graphical group column not set").into(),
            ));
        }
        let channels = crate::data::observed_collectives(
            data,
            chart.group_col(),
            chart.hue_col(),
            None,
            family,
        )?;
        let hues = crate::data::source::collect_source(channels.hue_levels.iter().map(|label| {
            let source = chart.legend_hue_values().expect("prepared hue source");
            Ok(CategoryKey::from_raw(
                source.raw_field(),
                source.raw_category(label)?,
            ))
        }))?;
        chart.validate_categorical_colors(channels.hue_levels.iter().map(String::as_str))?;
        let raw_key_x = chart.automatic_axis_raw_keys(true);
        let x_column = if raw_key_x.is_some() {
            None
        } else {
            Some(data.column(x_col)?)
        };
        let y_column = data.column(y_col)?;
        let x_is_temporal = x_column.as_ref().is_some_and(|c| c.is_temporal());
        let x_is_numeric = x_column.as_ref().is_some_and(|c| c.is_numeric());
        let temporal_divisors = [
            if x_is_temporal {
                Some(prepared_temporal_divisor(data, chart, 0, family)?)
            } else {
                None
            },
            if y_column.is_temporal() {
                Some(prepared_temporal_divisor(data, chart, 1, family)?)
            } else {
                None
            },
        ];
        let allow_gaps = chart.gaps != GapPolicy::FamilyDefault;
        let y = LineValues::read(data, y_col, family, allow_gaps)?;
        let (x, conditions) = if x_is_numeric || x_is_temporal {
            // Only source order locates a missing x without inventing a coordinate.
            (
                LineValues::read(
                    data,
                    x_col,
                    family,
                    allow_gaps && kind == PlotKind::LinePath,
                )?,
                None,
            )
        } else if kind == PlotKind::Line {
            let crate::input::PlotInput::Line { x, .. } = chart.input_ref() else {
                return Err(Error::Render("line: inconsistent categorical input".into()));
            };
            let (positions, order) = crate::plots::shared_x::prepared::categorical_positions(
                chart,
                data,
                x,
                true,
                "line x",
                std::convert::identity,
            )?;
            (LineValues::Complete(positions), Some(order))
        } else if matches!(kind, PlotKind::Trajectory | PlotKind::Step) {
            if kind == PlotKind::Step && chart.step_where_spec() == crate::spec::StepWhere::Mid {
                return Err(Error::Data(
                    "step: where=\"mid\" requires a numeric or temporal x-axis that supports midpoints; use \"pre\" or \"post\" on a categorical axis"
                        .into(),
                ));
            }
            let labels = crate::data::strict_normalized_strings(data, x_col, family, "condition")?;
            let levels = if let Some(levels) = conditions {
                crate::data::source::collect_source(
                    levels
                        .iter()
                        .map(|label| crate::data::source::copy_source_string(label)),
                )?
            } else {
                crate::data::source::source_levels(&labels)?
            };
            let positions = crate::data::source::collect_source(labels.iter().map(|label| {
                let index = crate::data::source::source_position(&levels, |level| level == label)
                    .ok_or_else(|| {
                    Error::Data(
                        format!(
                            "{family}: condition {} is absent from global order",
                            chart.get_labels().describe_identity(label)
                        )
                        .into(),
                    )
                })?;
                Ok(categorical_index(index)? + 0.5)
            }))?;
            let (keys, source_displays) =
                crate::plots::shared_x::prepared::category_metadata_for_source(
                    chart, true, &levels,
                );
            (
                LineValues::Complete(positions),
                Some(crate::orchestrator::registration::PreparedCategorySource {
                    added_levels: 0,
                    raw: levels,
                    keys,
                    source_displays,
                    ticks: Vec::new(),
                }),
            )
        } else {
            return Err(Error::Data(format!("{family}: x must be numeric").into()));
        };
        let categorical_x = conditions.is_some();
        let converters = [
            axis_converter(chart, 0, x_is_numeric, chart.x_data_column())?,
            axis_converter(chart, 1, y_column.is_numeric(), chart.y_data_column())?,
        ];
        let height = data.height();
        if height == 0 || channels.rows.len() != height {
            return Err(Error::Data(
                format!("{family}: aligned columns must have equal non-zero lengths").into(),
            ));
        }
        let level_bands = if kind == PlotKind::Line {
            chart.line_band_levels()
        } else {
            None
        };
        if let Some(bands) = level_bands {
            let expected = chart.row_count();
            if bands.len() != expected {
                return Err(Error::Data(
                    format!(
                        "line: interval_bands observation length {} does not match line row count {expected}",
                        bands.len()
                    )
                    .into(),
                ));
            }
        }
        let mut levels = Vec::new();
        if let Some(bands) = level_bands {
            levels = crate::data::source::collect_source(
                bands.level_values()?.into_iter().enumerate().map(Ok),
            )?;
            crate::data::source::sort_source_by(&mut levels, |a, b| b.1.total_cmp(&a.1))?;
        }
        let bounds = if kind == PlotKind::Line {
            chart
                .interval_bound_cols()
                .map(|(lower, upper)| {
                    Ok::<_, Error>((
                        LineValues::read(data, lower, family, allow_gaps)?,
                        LineValues::read(data, upper, family, allow_gaps)?,
                    ))
                })
                .transpose()?
        } else {
            None
        };
        let hue_paths =
            kind == PlotKind::LinePath && chart.line_path_style_spec() == LinePathStyle::Hue;
        if hue_paths && chart.hue_col().is_none() {
            return Err(Error::Data(
                "line path: LinePathStyle::Hue requires a categorical hue column".into(),
            ));
        }
        let identities = collectives.unwrap_or(&channels.identities);
        let group_levels = &channels.group_levels;
        let collective = chart.line_uses_hue_partition();
        let exact_x = |row| {
            x_column
                .and_then(|c| c.exact_temporal_at(data.row_index(row)))
                .flatten()
        };
        let compare_x = |a, b| match (exact_x(a), exact_x(b)) {
            (Some(a), Some(b)) => a.cmp(&b),
            // All sorted coordinates are finite; signed zero is one condition.
            _ => x.at(a).partial_cmp(&x.at(b)).expect("finite predictor"),
        };
        if kind == PlotKind::Trajectory {
            let mut rows = crate::data::source::collect_source((0..height).map(Ok))?;
            crate::data::source::sort_source_by(&mut rows, |a, b| {
                channels.rows[*a]
                    .group
                    .cmp(&channels.rows[*b].group)
                    .then_with(|| compare_x(*a, *b))
                    .then_with(|| a.cmp(b))
            })?;

            if let Some(row) = rows
                .windows(2)
                .filter(|pair| {
                    channels.rows[pair[0]].group == channels.rows[pair[1]].group
                        && compare_x(pair[0], pair[1]).is_eq()
                })
                .map(|pair| pair[1])
                .min()
            {
                return Err(Error::Data(
                    format!(
                        "trajectory: duplicate normalized (group, condition) at source row {}",
                        data.source_row(row)
                    )
                    .into(),
                ));
            }
        }
        let count = if collective {
            identities.len()
        } else if chart.group_col().is_none() {
            1
        } else {
            group_levels.len()
        };
        let mut groups = Vec::new();
        crate::data::source::reserve_source(&mut groups, count)?;
        for index in 0..count {
            let mut rows = Vec::new();
            let (group, hue) = if collective {
                let identity = identities.get(index).expect("collective path position");
                (identity.group.as_deref(), identity.hue.as_deref())
            } else {
                (group_levels.get(index).map(String::as_str), None)
            };
            let belongs = |row: usize| {
                channels.rows[row].group.as_deref() == group
                    && (!collective || channels.rows[row].hue.as_deref() == hue)
            };

            let count = (0..height).filter(|row| belongs(*row)).count();
            crate::data::source::reserve_source(&mut rows, count)?;
            for row in 0..height {
                if belongs(row) {
                    rows.push(row);
                }
            }
            if rows.is_empty() {
                continue;
            }
            let identity = CollectivePair {
                group: group
                    .map(crate::data::source::copy_source_string)
                    .transpose()?,
                hue: hue
                    .map(crate::data::source::copy_source_string)
                    .transpose()?,
            };
            let hue_present = identity
                .hue
                .as_ref()
                .is_some_and(|hue| hues.iter().any(|key| key.as_ref().value == hue));
            if hue_paths && !hue_present {
                return Err(Error::Data(
                    "line path: hue is absent from the resolved hue order".into(),
                ));
            }
            if kind != PlotKind::LinePath {
                crate::data::source::sort_source_by(&mut rows, |a, b| compare_x(*a, *b))?;
                if is_series_line(kind)
                    && rows
                        .windows(2)
                        .any(|pair| compare_x(pair[0], pair[1]).is_eq())
                {
                    return Err(Error::Data(
                        format!(
                            "{family}: duplicate x value within series {}",
                            identity.description(channels.collapsed)
                        )
                        .into(),
                    ));
                }
            }

            let mut points = Vec::new();
            crate::data::source::reserve_source(&mut points, rows.len())?;
            let mut break_before = false;
            for &row in &rows {
                crate::operation::check()?;
                let coordinates = x.at(row).zip(y.at(row));
                let coordinates = match chart.normal_band_spec() {
                    Some(band) => normal_band::retained_position(
                        band,
                        data.row_index(row),
                        coordinates,
                        allow_gaps,
                    )?,
                    None => coordinates,
                };
                let Some((raw_x, raw_y)) = coordinates else {
                    break_before = chart.gaps == GapPolicy::Break;
                    continue;
                };
                let convert_coord = |raw: f64,
                                     converter: Option<&crate::units::Converter>,
                                     axis: &str|
                 -> Result<(f64, Option<f64>), Error> {
                    if let Some(converter) = converter {
                        let converted = converter.convert(raw)?;
                        if !converted.is_finite() {
                            return Err(Error::Data(
                                format!(
                                    "{family}: converted {axis} value at source row {} is not finite",
                                    data.source_row(row)
                                )
                                .into(),
                            ));
                        }
                        Ok((converted, Some(raw)))
                    } else {
                        Ok((raw, None))
                    }
                };
                let (display_x, source_x) = convert_coord(raw_x, converters[0].as_ref(), "x")?;
                let (display_y, source_y) = convert_coord(raw_y, converters[1].as_ref(), "y")?;
                let interval = if let Some((lower, upper)) = &bounds {
                    let (Some(lower), Some(upper)) = (lower.at(row), upper.at(row)) else {
                        return Err(Error::Data(
                            format!(
                            "line: missing band bound for a retained observation at source row {}",
                            data.source_row(row)
                        )
                            .into(),
                        ));
                    };
                    if lower > display_y || display_y > upper {
                        return Err(Error::Data(
                            format!(
                                "line: source row {} must satisfy lower <= y <= upper",
                                data.source_row(row)
                            )
                            .into(),
                        ));
                    }
                    Some((lower, upper))
                } else {
                    None
                };
                points.push(LinePoint {
                    break_before,
                    x: display_x,
                    source_x,
                    exact_x: exact_x(row),
                    y: display_y,
                    source_y,
                    exact_y: y_column.exact_temporal_at(data.row_index(row)).flatten(),
                    alpha: ObservationAlpha::resolve(data, &alpha, row)?,
                    interval,
                    hue_key: channels.rows[row]
                        .hue
                        .as_ref()
                        .and_then(|hue| hues.iter().find(|key| key.as_ref().value == hue).cloned()),
                });
                break_before = false;
            }
            if !is_series_line(kind) && points.len() < 2 {
                let units = if kind == PlotKind::Trajectory {
                    "conditions"
                } else {
                    "points"
                };
                return Err(Error::Data(
                    format!(
                        "{family}: {} requires at least two retained {units}",
                        identity.description(channels.collapsed)
                    )
                    .into(),
                ));
            }
            if points.is_empty() {
                return Err(Error::Data(
                    format!(
                        "{family}: no complete observations in series {}",
                        identity.description(channels.collapsed)
                    )
                    .into(),
                ));
            }
            // Every member of this actual collective has the same original
            // connection key. Use its aligned source slot before leaving
            // preparation, never the display label, path index or SourceRows ID.
            let key = if kind == PlotKind::Trajectory {
                chart.resolve_mark_group_key(None, group, None)
            } else {
                crate::elements::ops::primary_row_group_key(chart, data.row_index(rows[0]))
            };
            groups.push(LineGroup {
                key,
                identity: Some(identity),
                points,
                complete_band: false,
                has_band_run: false,
                normal_band_spans: Vec::new(),
                line_alpha: None,
                fill_alpha: None,
            });
        }
        let layers = point_layers(chart, data)?;
        let mut ranges = point_ranges(&groups, &layers);
        if let Some(cat_source) = &conditions {
            let upper = categorical_index(cat_source.raw.len())?;
            ranges[0] = (ranges[0].0.min(0.0), ranges[0].1.max(upper));
        }
        let mut has_normal_band = false;
        let normal_band = if kind == PlotKind::LinePath {
            chart.normal_band_spec()
        } else {
            None
        };
        if let Some(band) = normal_band {
            if !x_is_numeric || !y_column.is_numeric() {
                return Err(Error::Data(
                    format!(
                        "line path normal_band: requires numeric x and y coordinates under metric {}",
                        band.metric
                    )
                    .into(),
                ));
            }
            let x_side = chart.payload.axis_order.pair([0, 1])[0];
            let y_side = chart.payload.axis_order.pair([0, 1])[1];
            let x_unit = match chart.x_data_column() {
                Some(crate::data::DataColumn::Numeric(col)) => col.get_unit(),
                _ => None,
            }
            .or_else(|| chart.source_unit(x_side));
            let y_unit = match chart.y_data_column() {
                Some(crate::data::DataColumn::Numeric(col)) => col.get_unit(),
                _ => None,
            }
            .or_else(|| chart.source_unit(y_side));
            for group in &mut groups {
                let (spans, band_range) =
                    normal_band::compute_group_spans(band, group, &converters, x_unit, y_unit)?;
                if !spans.is_empty() {
                    group.has_band_run = true;
                    group.complete_band = true;
                    group.normal_band_spans = spans;
                    has_normal_band = true;
                }
                if let Some([rx, ry]) = band_range {
                    ranges[0] = (ranges[0].0.min(rx.0), ranges[0].1.max(rx.1));
                    ranges[1] = (ranges[1].0.min(ry.0), ranges[1].1.max(ry.1));
                }
            }
        }
        for group in &mut groups {
            if bounds.is_some() || level_bands.is_some() {
                // Single bounds were validated when each retained point was read.
                let mut complete = !group.points.is_empty();
                let mut has_run = false;
                for level in ribbon::levels(level_bands, &levels) {
                    if level_bands.is_some() && complete {
                        for point in &group.points {
                            crate::operation::check()?;
                            if level.get(point).is_none() {
                                complete = false;
                                break;
                            }
                        }
                    }
                    for run in level.runs(group) {
                        for point in run {
                            crate::operation::check()?;
                            let (lower, upper) = level.bounds(point);
                            ranges[1] = (ranges[1].0.min(lower), ranges[1].1.max(upper));
                        }
                        has_run = true;
                    }
                }
                group.has_band_run = has_run;
                group.complete_band = complete;
            }
        }
        let line = Self {
            mark_ranges: ranges,
            groups,
            layers,
            primary_accent_slots: usize::from(chart.hue_col().is_none()),
            levels,
            temporal_divisors,
            converters,
            categorical_x,
            has_normal_band,
            dependence: None,
            rug: Vec::new(),
            sample_result: None,
        };
        line.finish(chart, data, conditions, hues)
    }

    fn finish(
        mut self,
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        conditions: Option<crate::orchestrator::registration::PreparedCategorySource>,
        hues: Vec<CategoryKey>,
    ) -> Result<LinePreparation, Error> {
        let family = chart.kind().name();
        let mut ranges = self.mark_ranges;
        let Self {
            groups,
            layers,
            temporal_divisors,
            converters,
            categorical_x,
            ..
        } = &mut self;
        // Sort and connect in the logical predictor, then retain physical points
        // for clipping, marker metadata and label anchors.
        if chart.payload.axis_order == crate::builder::AxisOrder::Transposed {
            ranges.swap(0, 1);
            temporal_divisors.swap(0, 1);
            converters.swap(0, 1);
            for group in groups.iter_mut() {
                for point in &mut group.points {
                    std::mem::swap(&mut point.x, &mut point.y);
                    std::mem::swap(&mut point.source_x, &mut point.source_y);
                    std::mem::swap(&mut point.exact_x, &mut point.exact_y);
                }
                for span in &mut group.normal_band_spans {
                    for edge in &mut span.edges {
                        for point in edge {
                            point.display.swap(0, 1);
                            point.source.swap(0, 1);
                        }
                    }
                }
            }
            for layer in layers.iter_mut() {
                for (_, (x, y)) in &mut layer.points {
                    std::mem::swap(x, y);
                }
            }
        }
        if let Some(template) = chart.line_connection_spec() {
            for (side, range) in ranges.iter_mut().enumerate() {
                let Some(extent) = template.extrapolation(chart.payload.axis_order, side)? else {
                    continue;
                };
                for group in groups.iter() {
                    for span in &group.normal_band_spans {
                        for [a, b] in &span.edges {
                            extent.include(
                                a.coord(side, converters),
                                b.coord(side, converters),
                                Some(&data.primary_input(side).spec.scale),
                                |v| {
                                    range.0 = range.0.min(v);
                                    range.1 = range.1.max(v);
                                },
                            )?;
                        }
                    }
                    for pair in group.runs().flat_map(|run| run.windows(2)) {
                        let coord = |point| {
                            let p = line_connection_point(
                                point,
                                chart.payload.axis_order,
                                *temporal_divisors,
                                converters,
                                *categorical_x,
                            );
                            [p.x, p.y][side]
                        };
                        extent
                            .include(
                                coord(&pair[0]),
                                coord(&pair[1]),
                                Some(&data.primary_input(side).spec.scale),
                                |v| {
                                    range.0 = range.0.min(v);
                                    range.1 = range.1.max(v);
                                },
                            )
                            .map_err(|error| {
                                error.with_prefix(&format!(
                                    "{family} group {:?} source slots {} -> {}",
                                    group.key,
                                    chart.observation_slot(pair[0].alpha.slot),
                                    chart.observation_slot(pair[1].alpha.slot)
                                ))
                            })?;
                    }
                }
            }
        }
        self.mark_ranges = ranges;
        ranges[0] = if let Some(levels) = &conditions {
            (0.0, categorical_index(levels.raw.len())?)
        } else {
            data.primary_input(0).physical_range(ranges[0], "x-axis")?
        };
        ranges[1] = data.primary_input(1).physical_range(ranges[1], "y-axis")?;
        Ok((self, ranges, conditions, hues))
    }
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Line { marks, .. } => Some(marks),
        _ => None,
    })
    .ok_or_else(|| {
        Error::Render("line measurement requires root-prepared semantics for its component".into())
    })?;
    let theme = request;
    theme.text.prepared_font_environment()?;
    project(
        chart,
        prepared,
        context.registered.axes.categories(0).is_some(),
        layout,
        context,
        request,
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "selected projection retains series, ribbon, marker and label order without a backend"
)]
fn project(
    chart: &PlotDescription,
    prepared: &PreparedLine,
    categorical_x: bool,
    layout: &crate::layout::Layout,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let theme = request;
    let data = context.data()?;
    let scope = context.fit_scope();
    let originals = dependence::originals(context, prepared)?;
    let mut payload = LinePayload {
        rug: dependence::ticks(prepared, &originals, theme, layout)?,
        clip: layout.projection.panel_box(),
        marks: Vec::new(),
        routes: Vec::new(),
        connections: std::collections::HashMap::new(),
        path_sources: crate::input::series::CoordinateSources::for_picking(context)?,
        layers: Vec::new(),
        domain_expansions: [None; 2],
    };
    let project = |x, y| {
        let (x, y) = layout.projection.project(x, y);
        Point2D::new(x, y)
    };
    let hue_paths =
        chart.kind() == PlotKind::LinePath && chart.line_path_style_spec() == LinePathStyle::Hue;
    let order = prepared.group_order(
        chart,
        crate::orchestrator::registration::collective_pairs(Some(context.registered)),
        crate::orchestrator::registration::group_order_levels(Some(context.registered)),
    )?;
    let (map, accent) = prepared.resolved_colors(
        context
            .registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        theme,
        data.source_resources(),
    )?;

    let strokes = stroke::StrokeColors::prepare(chart, context, theme)?;
    let colored = chart.payload.path_color.is_some();
    let marker_plan = chart.marker_plan(
        prepared
            .sample_result
            .as_ref()
            .map(|r| r.parameters().len()),
    )?;
    let mut selected_markers = std::collections::HashSet::new();
    let ribbons = ribbon::Projector::new(chart, layout, context, &prepared.levels)?;
    let source_rows = chart.source_row_map();
    let is_function = chart.is_function_curve();
    let point_meta =
        |point: &LinePoint| -> crate::Result<crate::elements::drawn_store::ScatterPointMeta> {
            use crate::elements::drawn_store::ScatterPointMeta;
            let slot = point.alpha.slot;
            if is_function {
                // A parameter can occur more than once. The slot refers to the
                // owning sample grid, including gaps, and never to a source row.
                return Ok(ScatterPointMeta::default()
                    .with_member(Some(crate::elements::MemberKey::index([slot])?))
                    .with_data_pos(Some((point.x, point.y))));
            }
            Ok(
                ScatterPointMeta::row(slot, source_rows.and_then(|sr| sr.get(slot)))
                    .with_member(chart.input_ref().cell_member(slot)?),
            )
        };
    let in_break = |point: &LinePoint| {
        layout
            .projection
            .x_breaks()
            .iter()
            .any(|b| b.contains_open(point.x))
            || layout
                .projection
                .y_breaks()
                .iter()
                .any(|b| b.contains_open(point.y))
    };
    let custom_coords = layout.projection.has_custom_coordinates();
    if let Some((vals, _)) = chart.line_width_spec() {
        let row_count = chart.row_count();
        if vals.len() != row_count {
            return Err(crate::layout::fit::PlanError::Fatal(Error::Data(
                format!(
                    "line line_width length {} does not match observation row count {row_count}",
                    vals.len()
                )
                .into(),
            )));
        }
    }
    let line_width_spec = chart.line_width_spec().map(|(vals, scale)| {
        let dom = context
            .registered
            .scope
            .scales
            .numeric_domain(
                crate::elements::LayerSlot::Primary,
                crate::scales::ScaleChannel::LineWidth,
                None,
            )
            .or_else(|| chart.shared_channel_domain(crate::scales::ScaleChannel::LineWidth))
            .or_else(|| scale.get_domain())
            .or_else(|| crate::orchestrator::coordinates_extras::finite_numeric_domain(vals))
            .unwrap_or((0.0, 1.0));
        (vals, scale, dom)
    });
    // Every painted piece of a connector inherits the outgoing vertex's
    // aligned value. Its source row is an identity, not a column index.
    let segment_style = |base: &LineStyle, start: &LinePoint| {
        let mut style = base.clone();
        if let Some((values, scale, domain)) = line_width_spec {
            if let Some(width) = values
                .get(start.alpha.slot)
                .flatten()
                .filter(|v| v.is_finite())
            {
                #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
                {
                    style.width = scale.map(width, domain) as f32;
                }
            }
        }
        style
    };
    let use_auxiliary_pattern = map.uses_auxiliary_cue()
        && crate::orchestrator::registration::line_auxiliary_pattern_allowed(chart, theme);
    crate::data::source::reserve_source(&mut payload.routes, order.len())?;
    for &index in &order {
        let group = &prepared.groups[index];
        let group_key = &group.key;
        // A group's marks are contiguous, even across breaks and pen
        // changes. Keep empty ranges for groups without retained segments.
        payload
            .routes
            .push((group_key.clone(), payload.marks.len()));
        let color = PreparedLine::group_color(chart, group, theme, &map, &accent)?;
        let fill = fill_style(
            group.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_bands()
                .get_line_band()
                .backend_style(color),
        );

        let picking = data.source_resources().pick_collector.is_some()
            && (colored
                || chart.kind() == PlotKind::PartialDependence
                || chart.kind() == PlotKind::LinePath
                || chart.line_connection_spec().is_some()
                || chart.gaps != GapPolicy::FamilyDefault);
        let mut retained = Vec::new();
        let has_breaks =
            !layout.projection.x_breaks().is_empty() || !layout.projection.y_breaks().is_empty();
        if group.has_band_run {
            if group.normal_band_spans.is_empty() {
                ribbons.project(group, &fill, &mut payload.marks)?;
            } else {
                normal_band::project_group_spans(
                    chart,
                    context,
                    layout,
                    group,
                    &prepared.converters,
                    &fill,
                    &mut payload.marks,
                )?;
            }
        }
        let stroke_runs = group.stroke_runs(
            prepared
                .sample_result
                .as_ref()
                .is_some_and(crate::stats::SampleResult::closed),
        );
        for run in &stroke_runs {
            let run: &[LinePoint] = run.as_ref();
            if chart.markers_visible() && chart.payload.markers_at.is_some() {
                selected_markers.extend(marker_plan.run(run.iter().map(|p| {
                    let xy = if in_break(p) {
                        (f64::NAN, f64::NAN)
                    } else {
                        layout.projection.project(p.x, p.y)
                    };
                    (p.alpha.slot, xy)
                }))?);
            }
            let connection_pieces = if let Some(template) = chart.line_connection_spec() {
                let mut fit_project = |x, y| Projected::primary(&layout.projection, x, y);
                let context = format!("{} connection group {:?}", chart.kind().name(), group.key);
                Some(group_connection_pieces(
                    template,
                    chart.payload.axis_order,
                    run,
                    prepared.temporal_divisors,
                    &prepared.converters,
                    prepared.categorical_x,
                    &mut fit_project,
                    &context,
                )?)
            } else {
                None
            };
            let pair_slots = |piece: &ConnectionPiece| {
                [piece.start_index, piece.start_index + 1].map(|index| run[index].alpha.slot)
            };
            if picking && !has_breaks && !colored && line_width_spec.is_none() {
                if let Some(pieces) = &connection_pieces {
                    for piece in pieces.iter().filter(|p| p.vertices.len() > 1) {
                        crate::data::source::push_source(&mut retained, pair_slots(piece))?;
                    }
                } else if !custom_coords {
                    for pair in run.windows(2) {
                        crate::data::source::push_source(
                            &mut retained,
                            [pair[0].alpha.slot, pair[1].alpha.slot],
                        )?;
                    }
                }
            }
            // A mapped connector may disappear entirely when its paint is
            // missing. Record each pair once, after painting all of its fragments.
            let mut finish_edge = |marks: &mut Vec<LineMark>, first, slots| -> Result<(), Error> {
                strokes.paint(marks, first, slots, group.line_alpha)?;
                if picking && marks.len() > first {
                    crate::data::source::push_source(&mut retained, slots)?;
                }
                Ok(())
            };
            let points = if has_breaks {
                Vec::new()
            } else if let Some(pieces) = connection_pieces.as_ref().filter(|p| !p.is_empty()) {
                // The original endpoints also carry marker and distinctness checks.
                let first = pieces[0].vertices[0].css;
                crate::data::source::collect_source(
                    std::iter::once(first)
                        .chain(
                            pieces
                                .iter()
                                .map(|p| p.vertices.last().expect("connection start").css),
                        )
                        .map(|(x, y)| Ok(Point2D::new(x, y))),
                )?
            } else {
                crate::data::source::collect_source(
                    run.iter().map(|point| Ok(project(point.x, point.y))),
                )?
            };
            if has_breaks {
                let line = if is_series_line(chart.kind()) {
                    theme.marks.get_data_lines().get_series_line()
                } else {
                    theme.marks.get_data_lines().get_path_line()
                }
                .backend_style(color);
                let mut line = line_style(group.line_alpha, line);
                if use_auxiliary_pattern {
                    if let Some(hue) = group.identity.as_ref().and_then(|id| id.hue.as_deref()) {
                        if let Some(slot) = map.index_of_token(hue) {
                            line.pattern = CategoryColors::auxiliary_line_pattern(slot)?;
                        }
                    }
                }
                if let Some(w_fixed) = chart.line_width_fixed_spec() {
                    #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
                    {
                        line.width = w_fixed as f32;
                    }
                }
                let point_style = chart.point_style(
                    theme,
                    color,
                    if is_series_line(chart.kind()) {
                        theme.marks.get_points().get_radii().get_path()
                    } else {
                        theme.marks.get_points().get_radii().get_trajectory()
                    },
                );
                let mut connected = false;
                if let Some(connection_pieces) = &connection_pieces {
                    for source_piece in connection_pieces {
                        let seg_style = segment_style(&line, &run[source_piece.start_index]);
                        let first_mark = payload.marks.len();
                        clipped_edges(
                            &source_piece.vertices,
                            &layout.projection,
                            std::convert::identity,
                            |(x, y)| layout.projection.try_project(x, y),
                            &mut connected,
                            |a, b, continues| {
                                crate::data::source::reserve_source(&mut payload.marks, 1)?;
                                payload.marks.push(LineMark::Line {
                                    member: None,
                                    points: vec![Point2D::new(a.0, a.1), Point2D::new(b.0, b.1)],
                                    style: seg_style.clone(),
                                    group_key: group_key.clone(),
                                    continues,
                                });
                                Ok(())
                            },
                        )?;
                        finish_edge(&mut payload.marks, first_mark, pair_slots(source_piece))?;
                    }
                } else {
                    for pair in run.windows(2) {
                        let seg_style = segment_style(&line, &pair[0]);
                        let pieces = crate::coordinates::scale::split_segment_by_breaks(
                            (pair[0].x, pair[0].y),
                            (pair[1].x, pair[1].y),
                            layout.projection.x_breaks(),
                            layout.projection.y_breaks(),
                        )?;
                        let first_mark = payload.marks.len();
                        let previous = connected;
                        connected = false;
                        for piece in pieces {
                            let [a, b] = piece.points;
                            let continues = previous && piece.from_start;
                            if custom_coords {
                                connected = push_custom_runs(
                                    &mut payload.marks,
                                    subdivide_custom_segment(a, b, &project),
                                    &seg_style,
                                    group_key.as_ref(),
                                    continues,
                                )? && piece.to_end;
                            } else {
                                let points = [project(a.0, a.1), project(b.0, b.1)];
                                if points.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
                                    crate::data::source::reserve_source(&mut payload.marks, 1)?;
                                    payload.marks.push(LineMark::Line {
                                        member: None,
                                        points: points.to_vec(),
                                        style: seg_style.clone(),
                                        group_key: group_key.clone(),
                                        continues,
                                    });
                                    connected = piece.to_end;
                                }
                            }
                        }
                        finish_edge(
                            &mut payload.marks,
                            first_mark,
                            [pair[0].alpha.slot, pair[1].alpha.slot],
                        )?;
                    }
                }
                if is_series_line(chart.kind()) && chart.markers_visible() {
                    let mut markers = Vec::new();
                    let mut marker_metas: Vec<Vec<crate::elements::drawn_store::ScatterPointMeta>> =
                        Vec::new();
                    for (index, source) in run.iter().enumerate() {
                        if in_break(source)
                            || (chart.payload.markers_at.is_some()
                                && !selected_markers.contains(&source.alpha.slot))
                        {
                            continue;
                        }
                        let cached = connection_pieces.as_ref().and_then(|pieces| {
                            if index == 0 {
                                pieces.first()?.vertices.first()?.visible
                            } else {
                                pieces[index - 1].vertices.last()?.visible
                            }
                        });
                        let pt = cached.map_or_else(
                            || project(source.x, source.y),
                            |(x, y)| Point2D::new(x, y),
                        );
                        if pt.x.is_finite() && pt.y.is_finite() {
                            let prev = markers.len();
                            push_point(&mut markers, pt, source.alpha.point(point_style.clone()))?;
                            let meta = point_meta(source)?.with_group(group_key.clone());
                            if markers.len() > prev {
                                marker_metas.push(vec![meta]);
                            } else if let Some(last) = marker_metas.last_mut() {
                                last.push(meta);
                            }
                        }
                    }
                    crate::data::source::reserve_source(&mut payload.marks, markers.len())?;
                    payload
                        .marks
                        .extend(markers.into_iter().zip(marker_metas).map(
                            |((pts, style), metas)| {
                                LineMark::Points(pts, style, group_key.clone(), metas)
                            },
                        ));
                }
                continue;
            }
            if points.len() >= 2 {
                // Match canonical_line_points' global distinction rule, not just
                // adjacent segments. Keep source order and normalize signed zeros.
                let mut indices = crate::data::source::collect_source((0..points.len()).map(Ok))?;
                crate::data::source::sort_source_by(&mut indices, |a, b| {
                    let key = |index: usize| {
                        let point = points[index];
                        let bits = |value: f64| if value == 0.0 { 0 } else { value.to_bits() };
                        (bits(point.x), bits(point.y), index)
                    };
                    key(*a).cmp(&key(*b))
                })?;

                for pair in indices.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if points[a] != points[b] {
                        continue;
                    }
                    let (first, second) = (&run[a], &run[b]);
                    for (axis, source, projected) in [
                        (
                            crate::layout::AxisSide::Bottom,
                            (first.x, second.x),
                            (points[a].x, points[b].x),
                        ),
                        (
                            crate::layout::AxisSide::Left,
                            (first.y, second.y),
                            (points[a].y, points[b].y),
                        ),
                    ] {
                        layout.projection.validate_span(
                            axis,
                            source,
                            projected,
                            source.0.min(source.1) < source.0.max(source.1),
                            "line distinct source points",
                        )?;
                    }
                }
            }
            let line = if is_series_line(chart.kind()) {
                theme.marks.get_data_lines().get_series_line()
            } else {
                theme.marks.get_data_lines().get_path_line()
            }
            .backend_style(color);
            let mut line = line_style(group.line_alpha, line);
            if use_auxiliary_pattern {
                if let Some(hue) = group.identity.as_ref().and_then(|id| id.hue.as_deref()) {
                    if let Some(slot) = map.index_of_token(hue) {
                        line.pattern = CategoryColors::auxiliary_line_pattern(slot)?;
                    }
                }
            }
            if let Some(w_fixed) = chart.line_width_fixed_spec() {
                #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
                {
                    line.width = w_fixed as f32;
                }
            }
            let point_style = chart.point_style(
                theme,
                color,
                if is_series_line(chart.kind()) {
                    theme.marks.get_points().get_radii().get_path()
                } else {
                    theme.marks.get_points().get_radii().get_trajectory()
                },
            );
            let mut connection_marks = if let Some(connection_pieces) = &connection_pieces {
                let mut marks = Vec::new();
                if colored || line_width_spec.is_some() {
                    crate::data::source::reserve_source(&mut marks, connection_pieces.len())?;
                    for (piece_index, piece) in connection_pieces.iter().enumerate() {
                        crate::operation::check()?;
                        let seg_style = segment_style(&line, &run[piece.start_index]);
                        let pts = crate::data::source::collect_source(
                            piece
                                .vertices
                                .iter()
                                .map(|v| Ok(Point2D::new(v.css.0, v.css.1))),
                        )?;
                        if pts.len() >= 2 {
                            marks.push(LineMark::Line {
                                member: None,
                                points: pts,
                                style: seg_style,
                                group_key: group_key.clone(),
                                continues: piece_index != 0,
                            });
                            let first = marks.len() - 1;
                            finish_edge(&mut marks, first, pair_slots(piece))?;
                        }
                    }
                } else {
                    let mut pts: Vec<Point2D> = Vec::new();
                    for (piece_index, piece) in connection_pieces.iter().enumerate() {
                        crate::operation::check()?;
                        for v in piece.vertices.iter().skip(usize::from(piece_index != 0)) {
                            let projected = Point2D::new(v.css.0, v.css.1);
                            if pts.last() != Some(&projected) {
                                crate::data::source::push_source(&mut pts, projected)?;
                            }
                        }
                    }
                    if pts.len() >= 2 {
                        marks.push(LineMark::Line {
                            member: None,
                            points: pts,
                            style: line.clone(),
                            group_key: group_key.clone(),
                            continues: false,
                        });
                    }
                }
                Some(marks)
            } else {
                None
            };
            let mut push_line_marks = |marks: &mut Vec<LineMark>,
                                       pts: Vec<Point2D>,
                                       base: &LineStyle|
             -> Result<(), Error> {
                if run.len() < 2 {
                    return Ok(());
                }
                if custom_coords {
                    let mut connected = false;
                    for src_pair in run.windows(2) {
                        let seg_style = segment_style(base, &src_pair[0]);
                        let runs = subdivide_custom_segment(
                            (src_pair[0].x, src_pair[0].y),
                            (src_pair[1].x, src_pair[1].y),
                            &project,
                        );
                        let first_mark = marks.len();
                        connected = push_custom_runs(
                            marks,
                            runs,
                            &seg_style,
                            group_key.as_ref(),
                            connected,
                        )?;
                        finish_edge(
                            marks,
                            first_mark,
                            [src_pair[0].alpha.slot, src_pair[1].alpha.slot],
                        )?;
                    }
                    return Ok(());
                }
                if (colored || line_width_spec.is_some()) && pts.len() >= 2 {
                    crate::data::source::reserve_source(marks, pts.len() - 1)?;
                    for (index, (seg_pts, src_pair)) in
                        pts.windows(2).zip(run.windows(2)).enumerate()
                    {
                        let seg_style = segment_style(base, &src_pair[0]);
                        marks.push(LineMark::Line {
                            member: None,
                            points: seg_pts.to_vec(),
                            style: seg_style,
                            group_key: group_key.clone(),
                            continues: index != 0,
                        });
                        let first = marks.len() - 1;
                        finish_edge(
                            marks,
                            first,
                            [src_pair[0].alpha.slot, src_pair[1].alpha.slot],
                        )?;
                    }
                    return Ok(());
                }
                crate::data::source::reserve_source(marks, 1)?;
                marks.push(LineMark::Line {
                    member: None,
                    points: pts,
                    style: base.clone(),
                    group_key: group_key.clone(),
                    continues: false,
                });
                Ok(())
            };
            if is_series_line(chart.kind()) && chart.markers_visible() {
                let mut markers = Vec::new();
                let mut marker_metas: Vec<Vec<crate::elements::drawn_store::ScatterPointMeta>> =
                    Vec::new();
                for (point, source) in points.iter().zip(run) {
                    if chart.payload.markers_at.is_some()
                        && !selected_markers.contains(&source.alpha.slot)
                    {
                        continue;
                    }
                    let prev = markers.len();
                    push_point(
                        &mut markers,
                        *point,
                        source.alpha.point(point_style.clone()),
                    )?;
                    let meta = point_meta(source)?.with_group(group_key.clone());
                    if markers.len() > prev {
                        marker_metas.push(vec![meta]);
                    } else if let Some(last) = marker_metas.last_mut() {
                        last.push(meta);
                    }
                }
                if let Some(marks) = connection_marks.take() {
                    crate::data::source::reserve_source(&mut payload.marks, marks.len())?;
                    payload.marks.extend(marks);
                } else {
                    push_line_marks(&mut payload.marks, points, &line)?;
                }
                crate::data::source::reserve_source(&mut payload.marks, markers.len())?;
                payload
                    .marks
                    .extend(markers.into_iter().zip(marker_metas).map(
                        |((points, style), metas)| {
                            LineMark::Points(points, style, group_key.clone(), metas)
                        },
                    ));
            } else if let Some(marks) = connection_marks.take() {
                crate::data::source::reserve_source(&mut payload.marks, marks.len())?;
                payload.marks.extend(marks);
            } else {
                push_line_marks(&mut payload.marks, points, &line)?;
            }
        }
        if picking && !is_function {
            let members = ConnectionMembers::new(
                retained,
                group_key.as_ref(),
                source_rows,
                None,
                |slot| chart.observation_slot(slot),
                |slots| {
                    if let Some(result) = &prepared.dependence {
                        return dependence::members(
                            &originals,
                            result,
                            index,
                            group_key.is_some(),
                            slots,
                        );
                    }
                    payload
                        .path_sources
                        .as_ref()
                        .map_or(Ok(None), |source| source.members(slots))
                },
            )?;
            payload
                .connections
                .insert(group_key.clone(), crate::data::source::source_arc(members)?);
        }
    }
    // Trajectories and paths paint every connector before any point.
    if !is_series_line(chart.kind())
        && (chart.kind() == PlotKind::Trajectory || chart.markers_visible())
    {
        for &index in &order {
            let group = &prepared.groups[index];
            let group_key = &group.key;
            for point in &group.points {
                if in_break(point)
                    || (chart.payload.markers_at.is_some()
                        && !selected_markers.contains(&point.alpha.slot))
                {
                    continue;
                }
                let color = if hue_paths {
                    let hue = group
                        .identity
                        .as_ref()
                        .and_then(|identity| identity.hue.as_deref())
                        .ok_or_else(|| Error::Render("line path: missing hue index".into()))?;
                    map.color(hue)?
                } else if let Some(key) = &point.hue_key {
                    map.color(key.as_ref().value)?
                } else {
                    accent.color(0)?
                };
                let meta = point_meta(point)?;
                let (pt_group, meta) = if chart.kind() == PlotKind::Trajectory {
                    let paint = point
                        .hue_key
                        .as_ref()
                        .and_then(|key| {
                            chart.resolve_mark_group_key(Some(key.as_ref().value), None, None)
                        })
                        .or_else(|| group_key.clone());
                    (paint, meta)
                } else {
                    (group_key.clone(), meta.with_group(group_key.clone()))
                };
                crate::data::source::reserve_source(&mut payload.marks, 1)?;
                payload.marks.push(LineMark::Points(
                    crate::data::source::collect_source(std::iter::once(Ok(project(
                        point.x, point.y,
                    ))))?,
                    point.alpha.point(chart.point_style(
                        theme,
                        color,
                        theme.marks.get_points().get_radii().get_trajectory(),
                    )),
                    pt_group,
                    vec![meta],
                ));
            }
        }
    }
    crate::data::source::reserve_source(&mut payload.layers, prepared.layers.len())?;
    let mut label_source: Option<[(f64, f64); 2]> = None;
    for layer in &prepared.layers {
        if layer.points.is_empty() {
            continue;
        }
        let index = layer.source_index;
        let source = &chart.point_layers()[index];
        if !layer.visible {
            continue;
        }
        let style = source.point_style(
            accent.color(prepared.primary_accent_slots + index)?,
            theme.marks.get_points().get_supplemental(),
        );
        let points = crate::data::source::collect_source(
            layer.points.iter().map(|&(_, (x, y))| Ok(project(x, y))),
        )?;
        let bound = LabelGroup::supplemental(context.registered, index);
        // Picking and member edits address the independent source slots,
        // including on unlabelled and explicitly broadcast layers.
        let meta = crate::data::source::collect_source(layer.points.iter().map(|&(row, xy)| {
            Ok(
                crate::elements::drawn_store::ScatterPointMeta::row(row, None)
                    .with_data_pos(Some(xy)),
            )
        }))?;
        if let Some(group) = bound {
            let dimensions = context.assignment.local.dimensions;
            let (w, h) = dimensions.canvas_size().layout_dimensions()?;
            let frame =
                crate::coordinates::space::FrameContext::from_projection(&layout.projection, w, h)
                    .with_secondary_temporal(Some(&context.registered.secondary_temporal));
            let mut anchors = Vec::new();
            let projection = &layout.projection;
            let xr = projection.x_range();
            let yr = projection.y_range();
            for (&(row, (x, y)), &point) in layer.points.iter().zip(&points) {
                crate::operation::check()?;
                if x < xr.0
                    || x > xr.1
                    || y < yr.0
                    || y > yr.1
                    || projection.x_breaks().iter().any(|b| b.contains_open(x))
                    || projection.y_breaks().iter().any(|b| b.contains_open(y))
                    || !point.x.is_finite()
                    || !point.y.is_finite()
                {
                    continue;
                }
                crate::render::backend::reserve_text_records(&mut anchors, 1)?;
                anchors.push((
                    row,
                    LabelAnchor {
                        point,
                        data: (x, y),
                        radius: f64::from(style.radius),
                    },
                ));
            }
            let mut markers = super::point_labels::Markers::default();
            if group.repels() {
                // Supplemental markers apply member visibility at emission,
                // later than Scatter. Reserve only the rows it will paint.
                let panel = context.registered.scope.source_facet_path(chart);
                markers.native(&points, &style, &meta, h, |row| {
                    crate::elements::primary_emit::aux_slot_visible(
                        chart,
                        &source.identity,
                        panel.as_ref(),
                        row,
                        None,
                    )
                })?;
            }
            let labels = group.measure(
                anchors,
                markers,
                &theme.with_text_projection(context.registered, layout, dimensions),
                &frame,
                payload.clip,
                scope,
            )?;
            for label in labels.visible.iter().filter(|_| !group.repels()) {
                // The prepared anchor already follows the mounted axis order.
                let [x, y] = label.supplemental_anchor();
                let source = label_source.get_or_insert([(x, x), (y, y)]);
                source[0] = (source[0].0.min(x), source[0].1.max(x));
                source[1] = (source[1].0.min(y), source[1].1.max(y));
            }
            payload.layers.push(LineOverlayPayload {
                source_index: index,
                points,
                style,
                meta,
                labels: LayerText::Bound { labels },
            });
            continue;
        }
        let mut text = Vec::new();
        let mut label_indices = Vec::new();
        if let Some(labels) = source.literal_labels() {
            let appearance =
                source.label_appearance(&theme.typography.annotations.point_layer_label)?;
            let label_layout = source.label_layout.as_ref();
            let panel = context.registered.scope.source_facet_path(chart);
            crate::data::source::reserve_source(&mut text, points.len())?;
            crate::data::source::reserve_source(&mut label_indices, points.len())?;
            let x_range = layout.projection.x_range();
            let y_range = layout.projection.y_range();
            let eligible = crate::data::source::collect_source(
                layer
                    .points
                    .iter()
                    .filter(|(_, point)| {
                        point.0 >= x_range.0
                            && point.0 <= x_range.1
                            && point.1 >= y_range.0
                            && point.1 <= y_range.1
                    })
                    .map(|&(index, _)| Ok(index)),
            )?;
            let offset = f64::from(style.radius)
                + theme
                    .annotations
                    .point_label_gap_length(
                        theme
                            .typography
                            .annotations
                            .point_layer_label
                            .get_font_size(),
                    )?
                    .pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?;
            for (&(source_index, (x, y)), point) in layer.points.iter().zip(&points) {
                let label = labels
                    .get(source_index)
                    .flatten()
                    .expect("prepared point layer label");
                if x < x_range.0 || x > x_range.1 || y < y_range.0 || y > y_range.1 {
                    continue;
                }

                let mut buffer = [0_u8; 80];
                let mut cursor = std::io::Cursor::new(buffer.as_mut_slice());
                std::io::Write::write_fmt(
                    &mut cursor,
                    format_args!("line point layer {index} label"),
                )
                .expect("bounded layer index");
                let length = usize::try_from(cursor.position()).expect("bounded layer index");
                let owner = std::str::from_utf8(&buffer[..length]).expect("ASCII layer index");
                let selected = crate::text::TextAppearance::from(&appearance).layout(label_layout);
                let plan = if !crate::elements::primary_emit::aux_slot_visible(
                    chart,
                    &source.identity,
                    panel.as_ref(),
                    source_index,
                    None,
                ) || label_layout
                    .and_then(|request| request.instructions().visibility.as_ref())
                    .is_some_and(|policy| !policy.includes(source_index, &eligible))
                {
                    crate::layout::ResolvedTextPlan::hidden_source(
                        label,
                        selected,
                        crate::layout::PhysicalTextAlignment::Start,
                        owner,
                    )?
                } else {
                    let domain = label_source.get_or_insert([(x, x), (y, y)]);
                    domain[0] = (domain[0].0.min(x), domain[0].1.max(x));
                    domain[1] = (domain[1].0.min(y), domain[1].1.max(y));
                    theme.measure_appearance_text(
                        label,
                        selected,
                        crate::layout::PhysicalTextAlignment::Start,
                        owner,
                    )?
                };
                let position = if label_layout
                    .is_some_and(|request| request.instructions().offset.is_some())
                {
                    *point
                } else {
                    Point2D::new((point.x + offset).round(), (point.y + offset).round())
                };
                text.push(PlacedText::middle(plan, position, TextAnchor::Start, 0.0)?);
                label_indices.push(source_index);
            }
            crate::layout::text::font_fit::uniform_placed(theme, &mut text, scope)?;
            crate::layout::text::visibility::apply(
                &mut text,
                &label_indices,
                layout.projection.panel_box(),
                false,
                scope,
            )?;
        }
        payload.layers.push(LineOverlayPayload {
            source_index: index,
            points,
            style,
            meta,
            labels: LayerText::Literal {
                text,
                slots: label_indices,
            },
        });
    }
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    for tick in &payload.rug {
        geometry.line(&tick.points, &tick.style, Some(clip))?;
    }
    let mut label_ink = crate::render::geometry::GeometrySnapshot::new();
    for mark in &payload.marks {
        match mark {
            LineMark::Ribbon { polygon, style, .. } => {
                geometry.polygon(polygon, style, Some(clip))?;
            }
            LineMark::Line { points, style, .. } => geometry.line(points, style, Some(clip))?,
            LineMark::Points(points, style, _, _) => geometry.scatter(points, style, clip)?,
        }
    }
    for layer in &payload.layers {
        geometry.scatter(&layer.points, &layer.style, clip)?;
        match &layer.labels {
            LayerText::Literal { text, .. } => {
                for text in text {
                    label_ink.text(text.placement, &text.plan, None)?;
                    geometry.text(text.placement, &text.plan, Some(clip))?;
                }
            }
            LayerText::Bound { labels, .. } => {
                for label in &labels.visible {
                    if !labels.repelled() {
                        let text = label.text();
                        label_ink.text(text.placement, &text.plan, None)?;
                    }
                    label.record(&mut geometry, clip)?;
                }
            }
        }
    }
    let raw_windows = context.registered.raw_windows();
    if let (Some(source), Some(bounds)) = (
        label_source,
        label_ink
            .bounds()
            .iter()
            .copied()
            .reduce(crate::render::geometry::GeometryBox::union),
    ) {
        let automatic = [
            raw_windows[0].is_none() && !categorical_x,
            raw_windows[1].is_none(),
        ];
        let additional = crate::layout::interior::automatic_absolute_ink_expansions(
            source,
            &layout.projection,
            bounds,
            automatic,
            scope,
        )?;
        for (axis, (painted, containing)) in [
            ((bounds.left, bounds.right), (clip.x0, clip.x1)),
            ((bounds.bottom, bounds.top), (clip.y0, clip.y1)),
        ]
        .into_iter()
        .enumerate()
        {
            if (painted.0 < containing.0 || painted.1 > containing.1)
                && (!automatic[axis] || additional[axis].is_none())
            {
                return Err(scope
                    .failure(
                        crate::layout::fit::FitKind::OverlayCollision,
                        "required point-layer label ink exceeds its assigned plot panel",
                    )
                    .into());
            }
        }
        payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
            payload.domain_expansions,
            additional,
        );
    }
    let mut mark_ink = crate::render::geometry::GeometrySnapshot::new();

    for mark in &payload.marks {
        match mark {
            LineMark::Ribbon { polygon, style, .. } => mark_ink.polygon(polygon, style, None)?,
            LineMark::Line { points, style, .. } => mark_ink.line(points, style, None)?,
            LineMark::Points(points, style, _, _) => {
                mark_ink.scatter_with_clip(points, style, None)?;
            }
        }
    }
    for LineOverlayPayload { points, style, .. } in &payload.layers {
        mark_ink.scatter_with_clip(points, style, None)?;
    }
    if let Some(bounds) = mark_ink
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let additional = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.mark_ranges,
            &layout.projection,
            bounds,
            [
                raw_windows[0].is_none() && !categorical_x,
                raw_windows[1].is_none(),
            ],
            scope,
        )?;
        payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
            payload.domain_expansions,
            additional,
        );
    }
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Line(payload),
            geometry,
        })?,
    ))
}

/// A borrowed range of the actual projected marks, in paint order.
pub(crate) struct LineRoute<'a> {
    pub(crate) key: Option<&'a GroupKey>,
    marks: &'a [LineMark],
    first_mark: usize,
}

impl LineRoute<'_> {
    /// Adapt the chosen connector operands to the page-space baseline.
    /// No producer, data lookup, projection or style callback runs here.
    pub(crate) fn carrier(
        &self,
        height: f64,
        mut record: impl FnMut(usize, std::ops::Range<usize>) -> crate::Result<()>,
    ) -> Result<crate::elements::Path2D, Error> {
        use crate::elements::{Path2D, PathCommand};
        let mut path = Path2D::new();
        let mut has_length = false;
        for (index, mark) in self.marks.iter().enumerate() {
            crate::operation::check()?;
            let LineMark::Line {
                points, continues, ..
            } = mark
            else {
                continue;
            };
            if points.len() < 2 {
                continue;
            }
            // A style change reuses the previous vertex but still owns
            // both endpoints in its own backend operation.
            let start = path.commands().len() - usize::from(*continues);
            record(self.first_mark + index, start..start + points.len())?;
            for (i, p) in points.iter().enumerate() {
                crate::operation::checkpoint()?;
                if i == 0 && *continues {
                    continue;
                }
                has_length |= i > 0 && points[i - 1] != *p;
                let y = height - p.y;
                path.push_projected(if i == 0 {
                    PathCommand::MoveTo(p.x, y)
                } else {
                    PathCommand::LineTo(p.x, y)
                })?;
            }
        }
        if !has_length {
            return Err(Error::Render("no retained segments".into()));
        }
        Ok(path)
    }
}

impl LinePayload {
    pub(crate) fn routes(&self) -> impl Iterator<Item = LineRoute<'_>> {
        self.routes.iter().enumerate().map(|(i, (key, start))| {
            let end = self
                .routes
                .get(i + 1)
                .map_or(self.marks.len(), |(_, next)| *next);
            LineRoute {
                key: key.as_ref(),
                marks: &self.marks[*start..end],
                first_mark: *start,
            }
        })
    }

    pub(crate) fn route(
        &self,
        selected: Option<&GroupKey>,
        slot: crate::elements::LayerSlot,
        kind: PlotKind,
        panel: &crate::layout::PanelPath,
    ) -> Result<LineRoute<'_>, Error> {
        if let Some(key) = selected {
            return self.routes().find(|r| r.key == Some(key)).ok_or_else(|| {
                Error::Render(
                    format!(
                        "{slot:?} {kind:?} carrier group {key:?} has no route in panel {panel:?}"
                    )
                    .into(),
                )
            });
        }
        let route = self.routes().next().ok_or_else(|| {
            Error::Render(
                format!("{slot:?} {kind:?} carrier has no route in panel {panel:?}").into(),
            )
        })?;
        if self.routes.len() > 1 {
            return Err(Error::Render(format!(
                "ambiguous {slot:?} {kind:?} carrier: {} routes in panel {panel:?}; pathtext requires a single route; select an original key with ElementRef::group",
                self.routes.len()
            ).into()));
        }
        Ok(route)
    }

    fn draw_primary(
        &self,
        owner: &crate::layout::PanelPath,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        with_paint(
            backend,
            owner,
            PaintRole::Primary,
            Some(LayerSlot::Primary),
            |backend| {
                with_clip(backend, self.clip, |backend| {
                    for tick in &self.rug {
                        with_mark_tag(backend, &tick.tag, |b| {
                            b.draw_line(&tick.points, &tick.style)
                        })?;
                    }
                    for (index, mark) in self.marks.iter().enumerate() {
                        match mark {
                            LineMark::Ribbon {
                                polygon,
                                style,
                                group_key,
                                member_key,
                                members,
                                member_rows,
                            } => {
                                let mut tag = PrimaryMarkTag::role(ElementRole::Band)
                                    .with_group(group_key.clone());
                                if let Some(mk) = member_key {
                                    tag = tag.with_member((**mk).clone());
                                }
                                if let Some(m) = members {
                                    tag = tag.with_source_members(std::sync::Arc::clone(m));
                                }
                                if let Some(rows) = member_rows {
                                    tag.member_rows = Some(std::sync::Arc::clone(rows));
                                }
                                with_mark_tag(backend, &tag, |b| b.draw_polygon(polygon, style))?;
                            }
                            LineMark::Line {
                                points,
                                style,
                                group_key,
                                member,
                                ..
                            } => {
                                let mut tag = PrimaryMarkTag::role(ElementRole::Line)
                                    .with_connector(index, self.connections.get(group_key))
                                    .with_group(group_key.clone());
                                tag.member_key = member.as_deref().cloned();
                                with_mark_tag(backend, &tag, |b| b.draw_line(points, style))?;
                            }
                            LineMark::Points(points, style, group_key, metas) => {
                                let mut tag = PrimaryMarkTag::role(ElementRole::Point)
                                    .with_group(group_key.clone());
                                if let Some(sources) = &self.path_sources {
                                    // Path markers are emitted individually, after all connectors.
                                    let [meta] = metas.as_slice() else {
                                        return Err(Error::Render(
                                            "expected one path marker".into(),
                                        ));
                                    };
                                    let slot = meta.row_slot.ok_or_else(|| {
                                        Error::Render("missing path marker observation".into())
                                    })?;
                                    if let Some(members) = sources.members(&[slot])? {
                                        tag = tag.with_source_members(
                                            crate::data::source::source_arc(members)?,
                                        );
                                    }
                                }
                                with_mark_tag(backend, &tag, |b| {
                                    b.draw_scatter_tagged(points, style, metas)
                                })?;
                            }
                        }
                    }
                    Ok(())
                })
            },
        )
    }

    pub(crate) fn draw(
        &self,
        owner: &crate::layout::PanelPath,
        source: &PlotDescription,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        if source.primary_present_spec() {
            self.draw_primary(owner, backend)?;
        }
        if !self.layers.is_empty() {
            // These layers share the actual single closed clip. Its complete
            // group stays intact, including independently attached labels.
            let layer_slot = match self.layers.as_slice() {
                [layer] => source
                    .payload
                    .point_layer_slots
                    .get(layer.source_index)
                    .copied()
                    .or(Some(layer.source_index))
                    .map(LayerSlot::Added),
                _ => None,
            };
            with_paint(backend, owner, PaintRole::Overlay, layer_slot, |backend| {
                with_clip(backend, self.clip, |backend| {
                    for layer in &self.layers {
                        let slot = source
                            .payload
                            .point_layer_slots
                            .get(layer.source_index)
                            .copied()
                            .unwrap_or(layer.source_index);
                        let id = source
                            .payload
                            .point_layers
                            .get(layer.source_index)
                            .map(|pl| pl.identity.clone());
                        let pt_tag = match &id {
                            Some(id) => PrimaryMarkTag::auxiliary(
                                LayerSlot::Added(slot),
                                id.clone(),
                                ElementRole::Point,
                            ),
                            None => PrimaryMarkTag::chrome(),
                        };
                        let lbl_tag = match &id {
                            Some(id) => PrimaryMarkTag::auxiliary(
                                LayerSlot::Added(slot),
                                id.clone(),
                                ElementRole::DataLabel,
                            ),
                            None => PrimaryMarkTag::chrome(),
                        };
                        with_mark_tag(backend, &pt_tag, |b| {
                            b.draw_scatter_tagged(&layer.points, &layer.style, &layer.meta)
                        })?;
                        match &layer.labels {
                            LayerText::Literal { text, slots } => {
                                for (label, &row) in text.iter().zip(slots) {
                                    let tag = lbl_tag.clone().with_label_row(row, None);
                                    tag.draw_label(backend, label)?;
                                }
                            }
                            LayerText::Bound { labels } => {
                                labels.record_hidden(backend)?;
                                for label in &labels.visible {
                                    label.draw_leader(backend)?;
                                }
                                for label in &labels.visible {
                                    label.draw_in_panel(backend)?;
                                }
                            }
                        }
                    }
                    Ok(())
                })
            })?;
        }
        Ok(())
    }
}
