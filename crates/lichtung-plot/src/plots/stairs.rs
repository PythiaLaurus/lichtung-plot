//! Stepped interval plots defined by `n + 1` monotonic edges and `n` values.

use crate::alpha::{
    marks::{fill_style, line_style},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::builder::PlotDescription;
use crate::coordinates::AxisValue;
use crate::coordinates::{AxisInterval, Orientation};
use crate::data::{AxisValues, PlotData, QuantityValues};
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::ElementRole;
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::plots::Baseline;
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D};
use crate::spec::PlotMeasureContext;
use crate::Error;

#[derive(Debug)]
pub(crate) struct PreparedStairs {
    order: crate::builder::AxisOrder,
    orientation: Orientation,
    edges: Vec<f64>,
    values: Vec<f64>,
    baseline: Option<Vec<f64>>,
    row_ids: Vec<usize>,
    fill: bool,
    close_chord: bool,
    line_alpha: Option<ResolvedAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Stairs(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Stairs intrinsic requires root-prepared marks".into()))?;
    let color = crate::theme::AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;
    let stroke = line_style(
        prepared.line_alpha,
        theme
            .marks
            .get_data_lines()
            .get_density_line()
            .backend_style(color),
    );
    let ink = crate::render::geometry::line_ink_width(&stroke)?;
    let raw_windows = registered.expect("prepared occurrence").raw_windows();
    Ok((
        if raw_windows[0].is_none() { ink } else { 0.0 },
        if raw_windows[1].is_none() { ink } else { 0.0 },
    ))
}

impl PreparedStairs {
    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let color = crate::theme::AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;
        guide.line(
            AlphaGlyphRole::Line,
            AlphaUnitKind::Single,
            AlphaUnit::Single,
            self.line_alpha,
            theme
                .marks
                .get_data_lines()
                .get_density_line()
                .backend_style(color),
            false,
        )?;
        if self.fill {
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Single,
                AlphaUnit::Single,
                self.fill_alpha,
                theme
                    .marks
                    .get_fills()
                    .get_densities()
                    .get_density_area()
                    .backend_style(color),
                false,
            )?;
        }
        Ok(())
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.values.len() as u128
    }

    pub(crate) fn new(chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<Self, Error> {
        data.validate_row_source()?;
        let PlotInput::Stairs {
            edges: edge_input,
            values: value_input,
            ..
        } = chart.input_ref()
        else {
            return Err(Error::Render(
                "Stairs preparation requires Stairs input".into(),
            ));
        };

        let orientation = chart.stairs_orientation_spec();
        let fill = chart.stairs_fill_spec();
        let close_chord = chart.stairs_close_chord_spec();
        let n = value_input.len();
        if n == 0 {
            return Err(Error::Data(
                "stairs: values must contain at least one interval height".into(),
            ));
        }
        if edge_input.len() != n + 1 {
            return Err(Error::Data(
                format!(
                    "stairs: edges length {} does not match {} intervals (expected {} edges)",
                    edge_input.len(),
                    n,
                    n + 1
                )
                .into(),
            ));
        }

        let edge_logical = usize::from(orientation == Orientation::Horizontal);
        let edge_side = chart.payload.axis_order.pair([0, 1])[edge_logical];
        let edges = extract_edges(edge_input, data.temporal_axis(edge_side).cloned())?;
        let values = extract_values(value_input, "values")?;
        let baseline = extract_baseline(chart.bar_baseline_spec(), n)?;

        if fill && baseline.is_none() && !close_chord {
            return Err(Error::Data(
                "stairs: fill requires a baseline or explicit close_chord(true)".into(),
            ));
        }

        let mut row_ids = Vec::new();
        crate::data::source::reserve_source(&mut row_ids, n)?;
        for i in 0..n {
            crate::operation::check()?;
            row_ids.push(data.source_row(i));
        }

        let line_alpha = chart
            .prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Single, &[])?
            .single()?;
        let fill_alpha = chart
            .prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Single, &[])?
            .single()?;

        Ok(Self {
            order: chart.payload.axis_order,
            orientation,
            edges,
            values,
            baseline,
            row_ids,
            fill,
            close_chord,
            line_alpha,
            fill_alpha,
        })
    }

    pub(crate) fn mark_ranges(&self) -> [(f64, f64); 2] {
        let e0 = self.edges[0];
        let e1 = self.edges[self.edges.len() - 1];
        let edge_range = (e0.min(e1), e0.max(e1));

        let mut v_min = f64::INFINITY;
        let mut v_max = f64::NEG_INFINITY;
        for &v in &self.values {
            v_min = v_min.min(v);
            v_max = v_max.max(v);
        }
        if let Some(base) = &self.baseline {
            for &b in base {
                v_min = v_min.min(b);
                v_max = v_max.max(b);
            }
        }
        let value_range = (v_min, v_max);
        let logical = match self.orientation {
            Orientation::Vertical => [edge_range, value_range],
            Orientation::Horizontal => [value_range, edge_range],
        };
        self.order.pair(logical)
    }

    pub(crate) fn ranges(
        &self,
        windows: [Option<(f64, f64)>; 2],
    ) -> Result<[(f64, f64); 2], Error> {
        let ranges = self.mark_ranges();
        Ok([
            resolve_axis_range(ranges[0], windows[0], "x-axis")?,
            resolve_axis_range(ranges[1], windows[1], "y-axis")?,
        ])
    }

    fn to_logical(&self, edge: f64, value: f64) -> (f64, f64) {
        match self.orientation {
            Orientation::Vertical => (edge, value),
            Orientation::Horizontal => (value, edge),
        }
    }
}

fn extract_edges(
    edges: &AxisValues,
    temporal: Option<crate::coordinates::time::PreparedTemporalAxis>,
) -> Result<Vec<f64>, Error> {
    let len = edges.len();
    match edges {
        AxisValues::Numeric(col) => {
            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut out, len)?;
            for i in 0..len {
                crate::operation::check()?;
                let Some(v) = col.get(i).flatten() else {
                    return Err(Error::Data(
                        format!("stairs: edge at slot {i} is missing").into(),
                    ));
                };
                if !v.is_finite() {
                    return Err(Error::Data(
                        format!("stairs: edge at slot {i} must be finite, got {v}").into(),
                    ));
                }
                out.push(v);
            }
            check_strict_monotonic_f64(&out)?;
            Ok(out)
        }
        AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
            let axis = temporal.ok_or_else(|| {
                Error::Render("stairs: temporal edges require a prepared temporal axis".into())
            })?;
            let mut exact = Vec::new();
            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut exact, len)?;
            crate::data::source::reserve_source(&mut out, len)?;
            for i in 0..len {
                crate::operation::check()?;
                let raw = exact_temporal_at(edges, i)?;
                exact.push(raw);
                let display = axis.to_display(raw)?;
                if !display.is_finite() {
                    return Err(Error::Data(
                        format!("stairs: temporal edge at slot {i} is not finite on display axis")
                            .into(),
                    ));
                }
                out.push(display);
            }
            check_strict_monotonic_i128(&exact)?;
            Ok(out)
        }
        AxisValues::Category(_) | AxisValues::Keys(_) => Err(Error::Data(
            "stairs: edges must be numeric, date, instant, or duration values".into(),
        )),
    }
}

fn exact_temporal_at(edges: &AxisValues, slot: usize) -> Result<i128, Error> {
    let missing = || Error::Data(format!("stairs: edge at slot {slot} is missing").into());
    match edges {
        AxisValues::Date(col) => col
            .get(slot)
            .flatten()
            .map(|d| i128::from(d.days_since_epoch()))
            .ok_or_else(missing),
        AxisValues::Instant(col) => col
            .get(slot)
            .flatten()
            .map(crate::data::Timestamp::unix_ns)
            .ok_or_else(missing),
        AxisValues::Duration(col) => col
            .get(slot)
            .flatten()
            .map(crate::data::Duration::nanoseconds)
            .ok_or_else(missing),
        _ => unreachable!("checked temporal AxisValues"),
    }
}

fn check_strict_monotonic_f64(edges: &[f64]) -> Result<(), Error> {
    if edges.len() < 2 {
        return Err(Error::Data(
            "stairs: edges must contain at least 2 values".into(),
        ));
    }
    let dir = edges[1].partial_cmp(&edges[0]);
    match dir {
        Some(std::cmp::Ordering::Greater) => {
            for (i, pair) in edges.windows(2).enumerate() {
                if pair[0].partial_cmp(&pair[1]) != Some(std::cmp::Ordering::Less) {
                    return Err(Error::Data(
                        format!(
                            "stairs: edges must be strictly monotonic; non-increasing step at edge {i} ({} -> {})",
                            pair[0], pair[1]
                        )
                        .into(),
                    ));
                }
            }
            Ok(())
        }
        Some(std::cmp::Ordering::Less) => {
            for (i, pair) in edges.windows(2).enumerate() {
                if pair[0].partial_cmp(&pair[1]) != Some(std::cmp::Ordering::Greater) {
                    return Err(Error::Data(
                        format!(
                            "stairs: edges must be strictly monotonic; non-decreasing step at edge {i} ({} -> {})",
                            pair[0], pair[1]
                        )
                        .into(),
                    ));
                }
            }
            Ok(())
        }
        _ => Err(Error::Data(
            format!(
                "stairs: edges must be strictly monotonic; duplicate edge at slot 0 ({} == {})",
                edges[0], edges[1]
            )
            .into(),
        )),
    }
}

fn check_strict_monotonic_i128(edges: &[i128]) -> Result<(), Error> {
    if edges.len() < 2 {
        return Err(Error::Data(
            "stairs: edges must contain at least 2 values".into(),
        ));
    }
    match edges[1].cmp(&edges[0]) {
        std::cmp::Ordering::Greater => {
            for (i, pair) in edges.windows(2).enumerate() {
                if pair[0] >= pair[1] {
                    return Err(Error::Data(
                        format!(
                            "stairs: temporal edges must be strictly monotonic; violation at edge {i}"
                        )
                        .into(),
                    ));
                }
            }
            Ok(())
        }
        std::cmp::Ordering::Less => {
            for (i, pair) in edges.windows(2).enumerate() {
                if pair[0] <= pair[1] {
                    return Err(Error::Data(
                        format!(
                            "stairs: temporal edges must be strictly monotonic; violation at edge {i}"
                        )
                        .into(),
                    ));
                }
            }
            Ok(())
        }
        std::cmp::Ordering::Equal => Err(Error::Data(
            "stairs: temporal edges must be strictly monotonic; duplicate edge at slot 0".into(),
        )),
    }
}

fn extract_values(col: &crate::NumericValues, role: &str) -> Result<Vec<f64>, Error> {
    let mut out = Vec::new();
    crate::data::source::reserve_source(&mut out, col.len())?;
    for i in 0..col.len() {
        crate::operation::check()?;
        let Some(v) = col.get(i).flatten() else {
            return Err(Error::Data(
                format!("stairs: {role} at slot {i} is missing").into(),
            ));
        };
        if !v.is_finite() {
            return Err(Error::Data(
                format!("stairs: {role} at slot {i} must be finite, got {v}").into(),
            ));
        }
        out.push(v);
    }
    Ok(out)
}

fn extract_baseline(baseline: Option<&Baseline>, n: usize) -> Result<Option<Vec<f64>>, Error> {
    let Some(baseline) = baseline else {
        return Ok(None);
    };
    if let Some(constant) = baseline.get_constant() {
        let AxisValue::Numeric(b) = *constant else {
            return Err(Error::Data(
                format!(
                    "stairs: scalar baseline must be numeric, got {}",
                    constant.type_name()
                )
                .into(),
            ));
        };
        if !b.is_finite() {
            return Err(Error::Data(
                format!("stairs: scalar baseline must be finite, got {b}").into(),
            ));
        }
        let mut out = Vec::new();
        crate::data::source::reserve_source(&mut out, n)?;
        out.resize(n, b);
        return Ok(Some(out));
    }
    let Some(values) = baseline.get_values() else {
        return Ok(None);
    };
    match values {
        QuantityValues::Scalar(AxisValue::Numeric(b)) => {
            if !b.is_finite() {
                return Err(Error::Data(
                    format!("stairs: scalar baseline must be finite, got {b}").into(),
                ));
            }
            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut out, n)?;
            out.resize(n, *b);
            Ok(Some(out))
        }
        QuantityValues::Vector(AxisValues::Numeric(col)) => {
            if col.len() != n {
                return Err(Error::Data(
                    format!(
                        "stairs: baseline length {} does not match {n} intervals (expected {n} values)",
                        col.len()
                    )
                    .into(),
                ));
            }
            extract_values(col, "baseline").map(Some)
        }
        _ => Err(Error::Data(
            "stairs: baseline must be a finite numeric scalar or a numeric vector aligned to the n intervals".into(),
        )),
    }
}

fn resolve_axis_range(
    natural: (f64, f64),
    window: Option<(f64, f64)>,
    axis: &str,
) -> Result<(f64, f64), Error> {
    if let Some(explicit) = window {
        return Ok(explicit);
    }
    let (lo, hi) = natural;
    if !lo.is_finite() || !hi.is_finite() {
        return Err(Error::Data(
            format!("stairs: {axis} range is not finite").into(),
        ));
    }
    if (hi - lo).abs() == 0.0 {
        let pad = if lo.abs() > 0.0 { lo.abs() * 0.1 } else { 1.0 };
        let lower = if lo > 0.0 && lo - pad <= 0.0 {
            lo * 0.9
        } else {
            lo - pad
        };
        Ok((lower, hi + pad))
    } else {
        let pad = (hi - lo) * 0.05;
        let lower = if lo > 0.0 && lo - pad <= 0.0 {
            lo * 0.9
        } else {
            lo - pad
        };
        Ok((lower, hi + pad))
    }
}

#[derive(Debug)]
pub(crate) struct StairsAreaPiece {
    polygon: Vec<Point2D>,
    row: Option<(usize, usize)>,
}

#[derive(Debug)]
pub(crate) struct StairsLinePiece {
    points: Vec<Point2D>,
    row: Option<(usize, usize)>,
}

#[derive(Debug)]
pub(crate) struct StairsPayload {
    clip: crate::layout::PixelRect,
    areas: Vec<StairsAreaPiece>,
    lines: Vec<StairsLinePiece>,
    fill_style: FillStyle,
    line_style: LineStyle,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl StairsPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        with_clip(backend, self.clip, |backend| {
            for area in &self.areas {
                if area.polygon.len() >= 3 {
                    let mut tag = PrimaryMarkTag::role(ElementRole::Area);
                    if let Some((slot, id)) = area.row {
                        tag = tag.with_row(slot, Some(id));
                    }
                    with_mark_tag(backend, &tag, |b| {
                        b.draw_polygon(&area.polygon, &self.fill_style)
                    })?;
                }
            }
            for line in &self.lines {
                if line.points.len() >= 2 {
                    let mut tag = PrimaryMarkTag::role(ElementRole::Line);
                    if let Some((slot, id)) = line.row {
                        tag = tag.with_row(slot, Some(id));
                    }
                    with_mark_tag(backend, &tag, |b| {
                        b.draw_line(&line.points, &self.line_style)
                    })?;
                }
            }
            Ok(())
        })
    }
}

pub(crate) fn measure_marks(
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let crate::orchestrator::registration::FamilyRef::Stairs(prepared) = context.family()? else {
        return Err(Error::Render(
            "Stairs measurement requires root-prepared semantics for its component".into(),
        )
        .into());
    };
    request.text.prepared_font_environment()?;
    let projection = layout.projection.clone();
    let mut result = project(prepared, layout, request)?;
    let raw_windows = context.registered.raw_windows();
    let automatic = [raw_windows[0].is_none(), raw_windows[1].is_none()];
    let crate::layout::interior::MarkPayload::Stairs(payload) = &result.marks.payload else {
        unreachable!("Stairs selected its own mark payload")
    };
    let mut snapshot = crate::render::geometry::GeometrySnapshot::new();
    for area in &payload.areas {
        if area.polygon.len() >= 3 {
            snapshot.polygon(&area.polygon, &payload.fill_style, None)?;
        }
    }
    for line in &payload.lines {
        if line.points.len() >= 2 {
            snapshot.line(&line.points, &payload.line_style, None)?;
        }
    }
    if let Some(bounds) = snapshot
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let requests = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.mark_ranges(),
            &projection,
            bounds,
            automatic,
            context.fit_scope(),
        )?;
        let marks = std::sync::Arc::get_mut(&mut result.marks)
            .expect("newly selected Stairs marks have one owner");
        let crate::layout::interior::MarkPayload::Stairs(payload) = &mut marks.payload else {
            unreachable!("Stairs selected its own mark payload")
        };
        payload.domain_expansions = requests;
    }
    Ok(result)
}

fn project_pt(
    prepared: &PreparedStairs,
    layout: &Layout,
    edge: f64,
    value: f64,
) -> Result<Point2D, Error> {
    let (lx, ly) = prepared.to_logical(edge, value);
    let (px, py) = prepared.order.project(&layout.projection, lx, ly);
    if !px.is_finite() || !py.is_finite() {
        return Err(Error::Data(
            format!("stairs: coordinate ({edge}, {value}) cannot be projected on this axis scale")
                .into(),
        ));
    }
    Ok(Point2D::new(px, py))
}

fn clip_axis_intervals(a: f64, b: f64, breaks: &[AxisInterval]) -> Vec<(f64, f64)> {
    let (lo, hi) = (a.min(b), a.max(b));
    let reversed = a > b;
    let mut pieces = vec![(lo, hi)];
    for gap in breaks {
        let (b_lo, b_hi) = (gap.lower(), gap.upper());
        let mut next = Vec::new();
        for (p_lo, p_hi) in pieces {
            if b_hi <= p_lo || b_lo >= p_hi {
                next.push((p_lo, p_hi));
            } else {
                if p_lo < b_lo {
                    next.push((p_lo, b_lo));
                }
                if b_hi < p_hi {
                    next.push((b_hi, p_hi));
                }
            }
        }
        pieces = next;
    }
    if reversed {
        pieces.reverse();
        for piece in &mut pieces {
            std::mem::swap(&mut piece.0, &mut piece.1);
        }
    }
    pieces
}

#[derive(Clone, Copy)]
struct StairsBreaks<'a> {
    edge: &'a [AxisInterval],
    value: &'a [AxisInterval],
}

fn push_line(
    prepared: &PreparedStairs,
    layout: &Layout,
    breaks: StairsBreaks<'_>,
    start: (f64, f64),
    end: (f64, f64),
    row: Option<(usize, usize)>,
    out: &mut Vec<StairsLinePiece>,
) -> Result<(), Error> {
    for piece in
        crate::coordinates::scale::split_segment_by_breaks(start, end, breaks.edge, breaks.value)?
    {
        let [(x0, y0), (x1, y1)] = piece.points;
        out.push(StairsLinePiece {
            points: vec![
                project_pt(prepared, layout, x0, y0)?,
                project_pt(prepared, layout, x1, y1)?,
            ],
            row,
        });
    }
    Ok(())
}

// Intersect the closing chord with an interval edge or a value-axis boundary.
// Compute the ratio before rounding, including on very large opposite-signed axes.
fn interpolate_at(cut: f64, [start, end]: [f64; 2], [u, v]: [f64; 2]) -> Result<f64, Error> {
    use crate::numeric::binary::{units, SegmentParameter};
    let first = units(start)?;
    let origin = units(u)?;
    let fraction = SegmentParameter::new(units(cut)? - &first, units(end)? - first);
    fraction.interpolate(&origin, &(units(v)? - &origin))
}

// Split each interval where the chord crosses the step or enters a break.
// Within one resulting strip the upper and lower edges cannot exchange sides.
fn chord_faces(
    prepared: &PreparedStairs,
    layout: &Layout,
    breaks: StairsBreaks<'_>,
    areas: &mut Vec<StairsAreaPiece>,
) -> Result<(), Error> {
    let n = prepared.values.len();
    let span = [prepared.edges[0], prepared.edges[n]];
    let ends = [prepared.values[0], prepared.values[n - 1]];
    let mut cuts = Vec::new();
    crate::data::source::reserve_source(&mut cuts, 3 + 2 * breaks.value.len())?;
    for (i, &top) in prepared.values.iter().enumerate() {
        crate::operation::check()?;
        for (a, b) in clip_axis_intervals(prepared.edges[i], prepared.edges[i + 1], breaks.edge) {
            cuts.clear();
            cuts.push((a, interpolate_at(a, span, ends)?));
            cuts.push((b, interpolate_at(b, span, ends)?));
            for level in std::iter::once(top).chain(
                breaks
                    .value
                    .iter()
                    .flat_map(|gap| [gap.lower(), gap.upper()]),
            ) {
                if level > ends[0].min(ends[1]) && level < ends[0].max(ends[1]) {
                    let edge = interpolate_at(level, ends, span)?;
                    if edge > a.min(b) && edge < a.max(b) {
                        cuts.push((edge, level));
                    }
                }
            }
            cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            for pair in cuts.windows(2) {
                let [(left, u), (right, v)] = [pair[0], pair[1]];
                if left >= right {
                    continue;
                }
                for (lo, hi) in
                    clip_axis_intervals(top.min(u).min(v), top.max(u).max(v), breaks.value)
                {
                    if lo >= hi {
                        continue;
                    }
                    let y = top.clamp(lo, hi);
                    areas.push(StairsAreaPiece {
                        polygon: vec![
                            project_pt(prepared, layout, left, y)?,
                            project_pt(prepared, layout, right, y)?,
                            project_pt(prepared, layout, right, v.clamp(lo, hi))?,
                            project_pt(prepared, layout, left, u.clamp(lo, hi))?,
                        ],
                        row: Some((i, prepared.row_ids[i])),
                    });
                }
            }
        }
    }
    Ok(())
}

fn project_areas(
    prepared: &PreparedStairs,
    layout: &Layout,
    breaks: StairsBreaks<'_>,
) -> Result<Vec<StairsAreaPiece>, Error> {
    let mut areas = Vec::new();
    if !prepared.fill {
        return Ok(areas);
    }
    let n = prepared.values.len();
    if let Some(base) = &prepared.baseline {
        crate::data::source::reserve_source(&mut areas, n)?;
        for (i, &b) in base.iter().enumerate().take(n) {
            crate::operation::check()?;
            let (e0, e1) = (prepared.edges[i], prepared.edges[i + 1]);
            let v = prepared.values[i];
            let row = Some((i, prepared.row_ids[i]));
            for (ea, eb) in clip_axis_intervals(e0, e1, breaks.edge) {
                for (va, vb) in clip_axis_intervals(b, v, breaks.value) {
                    areas.push(StairsAreaPiece {
                        polygon: vec![
                            project_pt(prepared, layout, ea, va)?,
                            project_pt(prepared, layout, ea, vb)?,
                            project_pt(prepared, layout, eb, vb)?,
                            project_pt(prepared, layout, eb, va)?,
                        ],
                        row,
                    });
                }
            }
        }
    } else if prepared.close_chord {
        chord_faces(prepared, layout, breaks, &mut areas)?;
    }
    Ok(areas)
}

fn project_lines(
    prepared: &PreparedStairs,
    layout: &Layout,
    breaks: StairsBreaks<'_>,
) -> Result<Vec<StairsLinePiece>, Error> {
    let n = prepared.values.len();
    let mut lines = Vec::new();
    for i in 0..n {
        crate::operation::check()?;
        let row = Some((i, prepared.row_ids[i]));
        push_line(
            prepared,
            layout,
            breaks,
            (prepared.edges[i], prepared.values[i]),
            (prepared.edges[i + 1], prepared.values[i]),
            row,
            &mut lines,
        )?;
        if i + 1 < n {
            push_line(
                prepared,
                layout,
                breaks,
                (prepared.edges[i + 1], prepared.values[i]),
                (prepared.edges[i + 1], prepared.values[i + 1]),
                None,
                &mut lines,
            )?;
        }
    }
    if let Some(base) = &prepared.baseline {
        push_line(
            prepared,
            layout,
            breaks,
            (prepared.edges[0], base[0]),
            (prepared.edges[0], prepared.values[0]),
            Some((0, prepared.row_ids[0])),
            &mut lines,
        )?;
        push_line(
            prepared,
            layout,
            breaks,
            (prepared.edges[n], prepared.values[n - 1]),
            (prepared.edges[n], base[n - 1]),
            Some((n - 1, prepared.row_ids[n - 1])),
            &mut lines,
        )?;
        for (i, &b) in base.iter().enumerate().take(n) {
            crate::operation::check()?;
            let row = Some((i, prepared.row_ids[i]));
            push_line(
                prepared,
                layout,
                breaks,
                (prepared.edges[i], b),
                (prepared.edges[i + 1], b),
                row,
                &mut lines,
            )?;
            if i + 1 < n {
                push_line(
                    prepared,
                    layout,
                    breaks,
                    (prepared.edges[i + 1], b),
                    (prepared.edges[i + 1], base[i + 1]),
                    None,
                    &mut lines,
                )?;
            }
        }
    } else if prepared.fill && prepared.close_chord {
        push_line(
            prepared,
            layout,
            breaks,
            (prepared.edges[n], prepared.values[n - 1]),
            (prepared.edges[0], prepared.values[0]),
            None,
            &mut lines,
        )?;
    }
    Ok(lines)
}

pub(crate) fn project(
    prepared: &PreparedStairs,
    layout: &Layout,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, Error> {
    let color = crate::theme::AccentColors::resolve(request.marks.get_accents(), 1)?.color(0)?;
    let fill_style = fill_style(
        prepared.fill_alpha,
        request
            .marks
            .get_fills()
            .get_densities()
            .get_density_area()
            .backend_style(color),
    );
    let line_style = line_style(
        prepared.line_alpha,
        request
            .marks
            .get_data_lines()
            .get_density_line()
            .backend_style(color),
    );

    let logical_breaks = prepared
        .order
        .pair([layout.projection.x_breaks(), layout.projection.y_breaks()]);
    let breaks = match prepared.orientation {
        Orientation::Vertical => StairsBreaks {
            edge: logical_breaks[0],
            value: logical_breaks[1],
        },
        Orientation::Horizontal => StairsBreaks {
            edge: logical_breaks[1],
            value: logical_breaks[0],
        },
    };

    let areas = project_areas(prepared, layout, breaks)?;
    let lines = project_lines(prepared, layout, breaks)?;
    let payload = StairsPayload {
        clip: layout.projection.panel_box(),
        areas,
        lines,
        fill_style,
        line_style,
        domain_expansions: [None; 2],
    };

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = Some(crate::render::backend::validate_clip_region(payload.clip)?.panel());
    for area in &payload.areas {
        if area.polygon.len() >= 3 {
            geometry.polygon(&area.polygon, &payload.fill_style, clip)?;
        }
    }
    for line in &payload.lines {
        if line.points.len() >= 2 {
            geometry.line(&line.points, &payload.line_style, clip)?;
        }
    }

    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Stairs(payload),
            geometry,
        })?,
    ))
}
