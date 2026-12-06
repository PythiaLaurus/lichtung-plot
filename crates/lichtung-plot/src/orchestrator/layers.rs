//! Validation and rendering for supplemental numeric geometry, infinite reference lines and shaded bands.

use crate::builder::PlotDescription;
use crate::coordinates::scale::split_segment_by_breaks;
use crate::coordinates::AxisScale;
use crate::elements::{GuideGeometry, GuideSpec, InfiniteLineSpec, LineSpace};
use crate::layout::{AxisTick, FacetCell, Projection};
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D};
use crate::spec::{PlotKind, PlotRenderResult};
use crate::{Color, Error};
use num_bigint::BigInt;

impl PlotDescription {
    pub(crate) fn projected_explicit_x_ticks(&self) -> Result<Option<Vec<f64>>, Error> {
        self.explicit_x_ticks()
            .map(|ticks| projected_x_ticks(self, ticks))
            .transpose()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "validates supplemental ticks, point layers, and all six guide geometry kinds together"
    )]
    pub(crate) fn validate_supplemental_configuration(&self, kind: PlotKind) -> Result<(), Error> {
        let non_guide_configured = self.explicit_x_ticks().is_some()
            || self.explicit_y_ticks().is_some()
            || !self.point_layers().is_empty()
            || !self.bar_point_layers().is_empty();
        if non_guide_configured && self.has_facets() {
            return Err(Error::Data(
                "explicit numeric ticks and point layers are not supported with faceting in this focused phase"
                    .into(),
            ));
        }

        let (numeric_x, numeric_y) = numeric_axes(self, kind);
        if self.explicit_x_ticks().is_some() && !numeric_x {
            return Err(Error::Data(
                format!("{kind:?}: explicit numeric x ticks require a numeric x axis").into(),
            ));
        }
        if self.explicit_y_ticks().is_some() && !numeric_y {
            return Err(Error::Data(
                format!("{kind:?}: explicit numeric y ticks require a numeric y axis").into(),
            ));
        }
        let x_scale = self.x_axis_spec().scale.clone();
        let y_scale = self.y_axis_spec().scale.clone();
        let nonlinear = x_scale.is_nonlinear()
            || y_scale.is_nonlinear()
            || !self.coordinates_spec().is_cartesian();
        for (index, guide) in self.guides().iter().enumerate() {
            if let Some(key) = guide.get_facet() {
                if let Some(spec) = self.facet_spec() {
                    let cell = if let crate::data::RawKey::Tuple(parts) = key {
                        if parts.len() == 2
                            && spec.row_values().is_some()
                            && spec.column_values().is_some()
                        {
                            crate::layout::FacetCell::grid(parts[0].clone(), parts[1].clone())
                        } else {
                            crate::layout::FacetCell::single(key.clone())
                        }
                    } else {
                        crate::layout::FacetCell::single(key.clone())
                    };
                    crate::elements::overlay::validate_facet_cell_exists(
                        spec,
                        &cell,
                        &format!("guide {index}"),
                    )?;
                } else {
                    return Err(Error::Data(
                        format!("guide {index}: facet key {key:?} requires a faceted host plot")
                            .into(),
                    ));
                }
            }
            match guide.geometry() {
                GuideGeometry::Horizontal { .. } | GuideGeometry::YBand { .. } if !numeric_y => {
                    return Err(Error::Data(
                        format!("{kind:?}: a horizontal guide or y-band requires a numeric y axis")
                            .into(),
                    ));
                }
                GuideGeometry::Vertical { .. } | GuideGeometry::XBand { .. } if !numeric_x => {
                    return Err(Error::Data(
                        format!("{kind:?}: a vertical guide or x-band requires a numeric x axis")
                            .into(),
                    ));
                }
                GuideGeometry::Segment { .. } | GuideGeometry::Infinite { .. }
                    if !numeric_x || !numeric_y =>
                {
                    return Err(Error::Data(
                        format!(
                            "{kind:?}: a segment or infinite guide requires numeric x and y axes"
                        )
                        .into(),
                    ));
                }
                GuideGeometry::Infinite {
                    anchor,
                    definition,
                    space,
                } => {
                    if !anchor.0.is_finite() || !anchor.1.is_finite() {
                        return Err(Error::Data(
                            format!("guide {index}: infinite line anchor must be finite").into(),
                        ));
                    }
                    if matches!(
                        definition,
                        InfiniteLineSpec::Slope(_) | InfiniteLineSpec::Direction(_)
                    ) && space.is_none()
                        && nonlinear
                    {
                        return Err(Error::Data(
                            format!(
                                "guide {index}: bare slope/direction on a nonlinear coordinate system is ambiguous; specify space='data' or space='projected'"
                            )
                            .into(),
                        ));
                    }
                    let effective_space = space.unwrap_or(LineSpace::Projected);
                    if effective_space == LineSpace::Projected {
                        let _ = x_scale.forward(anchor.0).map_err(|e| {
                            Error::Data(format!("guide {index} anchor x: {e}").into())
                        })?;
                        let _ = y_scale.forward(anchor.1).map_err(|e| {
                            Error::Data(format!("guide {index} anchor y: {e}").into())
                        })?;
                        if let InfiniteLineSpec::Through(other) = definition {
                            let _ = x_scale.forward(other.0).map_err(|e| {
                                Error::Data(format!("guide {index} second point x: {e}").into())
                            })?;
                            let _ = y_scale.forward(other.1).map_err(|e| {
                                Error::Data(format!("guide {index} second point y: {e}").into())
                            })?;
                        }
                    }
                }
                _ => {}
            }
        }

        if !self.point_layers().is_empty() && kind != PlotKind::Line {
            return Err(Error::Data(
                format!("{kind:?}: borrowed point layers are supported only by Line").into(),
            ));
        }
        if !self.bar_point_layers().is_empty()
            && !matches!(kind, PlotKind::Bar | PlotKind::HorizontalBar)
        {
            return Err(Error::Data(
                format!(
                    "{kind:?}: bar point layers are supported only by ordinary Bar and HorizontalBar"
                )
                .into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct GuideSnapshot {
    clip: crate::layout::PixelRect,
    domain_clip_d: Option<String>,
    bands: Vec<([Point2D; 4], FillStyle)>,
    polylines: Vec<(Vec<Point2D>, LineStyle)>,
}

fn guide_matches_facet(guide: &GuideSpec, facet: Option<&FacetCell>) -> bool {
    let Some(target) = guide.get_facet() else {
        return true;
    };
    let Some(cell) = facet else {
        return false;
    };
    if let Some(single) = cell.get_single() {
        return single == target;
    }
    if let Some((r, c)) = cell.get_grid() {
        return matches!(
            target,
            crate::data::RawKey::Tuple(parts) if parts.len() == 2 && &parts[0] == r && &parts[1] == c
        );
    }
    false
}

impl GuideSnapshot {
    pub(crate) fn validate_sources(
        chart: &PlotDescription,
        ranges: [(f64, f64); 2],
    ) -> Result<(), Error> {
        for (index, guide) in chart.guides().iter().enumerate() {
            validate_guide_source(chart, guide, index, ranges[0], ranges[1])?;
        }
        Ok(())
    }

    pub(crate) fn measure(
        chart: &PlotDescription,
        result: &PlotRenderResult,
        theme: &crate::Theme,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
        facet: Option<&FacetCell>,
        root_height: f64,
    ) -> Result<Self, Error> {
        let projection = &result.layout.projection;
        if chart.explicit_x_ticks().is_some() {
            crate::layout::Axis::validate_ticks(
                &result.layout.x_axis.ticks,
                projection.x_range(),
                "x-axis",
            )?;
        }
        if chart.explicit_y_ticks().is_some() {
            crate::layout::Axis::validate_ticks(
                &result.layout.y_axis.ticks,
                projection.y_range(),
                "y-axis",
            )?;
        }
        let clip = projection.panel_box();
        let canonical_clip = crate::render::backend::validate_clip_region(clip)?.panel();
        let mut bands = Vec::new();
        let mut polylines = Vec::new();
        for (index, guide) in chart.guides().iter().enumerate() {
            if !guide_matches_facet(guide, facet) {
                continue;
            }
            project_guide(
                chart,
                guide,
                index,
                projection,
                theme,
                &mut bands,
                &mut polylines,
            )?;
        }
        for (quad, style) in &bands {
            geometry.polygon(quad, style, Some(canonical_clip))?;
        }
        for (points, style) in &polylines {
            geometry.line(points, style, Some(canonical_clip))?;
        }
        let domain_clip_d = crate::orchestrator::coordinates_extras::host_domain_clip_svg_d(
            projection,
            root_height,
        );
        Ok(Self {
            clip,
            domain_clip_d,
            bands,
            polylines,
        })
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        if self.bands.is_empty() && self.polylines.is_empty() {
            return Ok(());
        }
        with_clip(backend, self.clip, |backend| {
            if let Some(svg_d) = &self.domain_clip_d {
                backend.begin_path_clip(svg_d, crate::style::FillRule::EvenOdd)?;
            }
            let drawn: Result<(), Error> = (|| {
                for (quad, style) in &self.bands {
                    backend.draw_polygon(quad, style)?;
                }
                for (points, style) in &self.polylines {
                    backend.draw_line(points, style)?;
                }
                Ok(())
            })();
            if self.domain_clip_d.is_some() {
                let end = backend.end_clip();
                drawn?;
                end?;
            } else {
                drawn?;
            }
            Ok(())
        })
    }
}

fn projected_x_ticks(chart: &PlotDescription, ticks: &[AxisTick]) -> Result<Vec<f64>, Error> {
    let forest_log10 =
        chart.kind() == PlotKind::Forest && chart.axis_scale_spec() == AxisScale::Log10;
    crate::data::source::collect_source(ticks.iter().enumerate().map(|(index, tick)| {
        let position = if forest_log10 {
            if tick.position <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "x-axis explicit tick {index} position must be strictly positive on a logarithmic scale; got {}",
                        tick.position
                    )
                    .into(),
                ));
            }
            crate::numeric::log10(tick.position)?
        } else {
            let _ = chart.x_axis_spec().scale.forward(tick.position).map_err(|e| {
                Error::Data(format!("x-axis explicit tick {index}: {e}").into())
            })?;
            tick.position
        };
        Ok(position)
    }))
}

type Segment = [(f64, f64); 2];

fn forest_x_transform(chart: &PlotDescription, x: f64, index: usize) -> Result<f64, Error> {
    if !x.is_finite() {
        return Err(Error::Data(
            format!("guide {index} requires finite x coordinates").into(),
        ));
    }
    if chart.kind() == PlotKind::Forest && chart.axis_scale_spec() == AxisScale::Log10 {
        if x <= 0.0 {
            return Err(Error::Data(
                format!(
                    "guide {index} x coordinate must be strictly positive on a logarithmic scale"
                )
                .into(),
            ));
        }
        crate::numeric::log10(x)
    } else {
        let _ = chart
            .x_axis_spec()
            .scale
            .forward(x)
            .map_err(|e| Error::Data(format!("guide {index} x coordinate: {e}").into()))?;
        Ok(x)
    }
}

fn validate_guide_source(
    chart: &PlotDescription,
    guide: &GuideSpec,
    index: usize,
    _x_range: (f64, f64),
    _y_range: (f64, f64),
) -> Result<(), Error> {
    let y_scale = &chart.y_axis_spec().scale;
    match *guide.geometry() {
        GuideGeometry::Horizontal { y } => {
            if !y.is_finite() {
                return Err(Error::Data(
                    format!("guide {index} requires finite y coordinate").into(),
                ));
            }
            let _ = y_scale
                .forward(y)
                .map_err(|e| Error::Data(format!("guide {index} y coordinate: {e}").into()))?;
        }
        GuideGeometry::Vertical { x } => {
            let _ = forest_x_transform(chart, x, index)?;
        }
        GuideGeometry::Segment { start, end } => {
            let x0 = forest_x_transform(chart, start.0, index)?;
            let x1 = forest_x_transform(chart, end.0, index)?;
            if !start.1.is_finite() || !end.1.is_finite() {
                return Err(Error::Data(
                    format!("guide {index} endpoints must contain finite coordinates").into(),
                ));
            }
            let _ = y_scale
                .forward(start.1)
                .map_err(|e| Error::Data(format!("guide {index} y coordinate: {e}").into()))?;
            let _ = y_scale
                .forward(end.1)
                .map_err(|e| Error::Data(format!("guide {index} y coordinate: {e}").into()))?;
            if same_coordinate(x0, x1) && same_coordinate(start.1, end.1) {
                return Err(Error::Data(
                    format!("guide {index} endpoints must be distinct").into(),
                ));
            }
        }
        GuideGeometry::XBand { lower, upper } => {
            let a = forest_x_transform(chart, lower, index)?;
            let b = forest_x_transform(chart, upper, index)?;
            if a >= b {
                return Err(Error::Data(
                    format!("guide {index} x_band requires lower < upper").into(),
                ));
            }
        }
        GuideGeometry::YBand { lower, upper } => {
            if !lower.is_finite() || !upper.is_finite() || lower >= upper {
                return Err(Error::Data(
                    format!("guide {index} y_band requires finite lower < upper").into(),
                ));
            }
            let _ = y_scale.forward(lower)?;
            let _ = y_scale.forward(upper)?;
        }
        GuideGeometry::Infinite {
            anchor,
            definition,
            space,
        } => {
            let x_scale = &chart.x_axis_spec().scale;
            let nonlinear = x_scale.is_nonlinear() || y_scale.is_nonlinear();
            if matches!(definition, InfiniteLineSpec::Slope(_)) && space.is_none() && nonlinear {
                return Err(Error::Data(
                    format!(
                        "guide {index}: bare slope on a nonlinear axis is ambiguous; specify space='data' or space='projected'"
                    )
                    .into(),
                ));
            }
            if !anchor.0.is_finite() || !anchor.1.is_finite() {
                return Err(Error::Data(
                    format!("guide {index} anchor must be finite").into(),
                ));
            }
            if space.unwrap_or(LineSpace::Projected) == LineSpace::Projected {
                let _ = forest_x_transform(chart, anchor.0, index)?;
                let _ = y_scale
                    .forward(anchor.1)
                    .map_err(|e| Error::Data(format!("guide {index} anchor y: {e}").into()))?;
                if let InfiniteLineSpec::Through(other) = definition {
                    let _ = forest_x_transform(chart, other.0, index)?;
                    let _ = y_scale.forward(other.1).map_err(|e| {
                        Error::Data(format!("guide {index} second point y: {e}").into())
                    })?;
                }
            }
        }
    }
    Ok(())
}

fn resolved_line_style(guide: &GuideSpec, theme: &crate::Theme) -> LineStyle {
    let mut style = guide.line_style(theme);
    if let Some(alpha) = guide.get_alpha() {
        let base = style.color;
        if let Ok(updated) = Color::rgba(
            base.red(),
            base.green(),
            base.blue(),
            base.get_alpha() * alpha,
        ) {
            style.color = updated;
        }
    }
    style
}

fn resolved_band_style(guide: &GuideSpec, theme: &crate::Theme) -> FillStyle {
    let base = guide
        .get_fill()
        .or_else(|| guide.get_color())
        .unwrap_or_else(|| {
            theme
                .marks
                .get_strokes()
                .get_references()
                .get_estimate_reference()
                .get_color()
        });
    let alpha = guide.get_alpha().unwrap_or(0.15);
    let fill = Color::rgba(
        base.red(),
        base.green(),
        base.blue(),
        (base.get_alpha() * alpha).clamp(0.0, 1.0),
    )
    .unwrap_or(base);
    let stroke = guide.get_color().unwrap_or(fill);
    let stroke_width = guide.get_width().unwrap_or(0.0);
    FillStyle::new(fill, stroke, stroke_width)
}

fn emit_data_segment(
    seg: Segment,
    projection: &Projection,
    style: &LineStyle,
    nonlinear: bool,
    polylines: &mut Vec<(Vec<Point2D>, LineStyle)>,
) {
    for piece in
        split_segment_by_breaks(seg[0], seg[1], projection.x_breaks(), projection.y_breaks())
    {
        if nonlinear {
            let (x0, y0) = piece[0];
            let (x1, y1) = piece[1];
            let chunks = crate::orchestrator::coordinates_extras::sample_curve_split(
                0.0,
                1.0,
                |t| {
                    let (px, py) = projection.project(x0 + t * (x1 - x0), y0 + t * (y1 - y0));
                    (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
                },
                0.2,
            );
            for pts in chunks {
                if pts.len() >= 2 {
                    polylines.push((pts, style.clone()));
                }
            }
        } else {
            let start = projection.project(piece[0].0, piece[0].1);
            let end = projection.project(piece[1].0, piece[1].1);
            if !start.0.is_finite()
                || !start.1.is_finite()
                || !end.0.is_finite()
                || !end.1.is_finite()
            {
                continue;
            }
            if same_coordinate(start.0, end.0) && same_coordinate(start.1, end.1) {
                continue;
            }
            polylines.push((
                vec![Point2D::new(start.0, start.1), Point2D::new(end.0, end.1)],
                style.clone(),
            ));
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "single projection dispatch across horizontal, vertical, finite segment, infinite line and band guides"
)]
fn project_guide(
    chart: &PlotDescription,
    guide: &GuideSpec,
    index: usize,
    projection: &Projection,
    theme: &crate::Theme,
    bands: &mut Vec<([Point2D; 4], FillStyle)>,
    polylines: &mut Vec<(Vec<Point2D>, LineStyle)>,
) -> Result<(), Error> {
    let x_range = projection.x_range();
    let y_range = projection.y_range();
    let x_scale = projection.x_scale();
    let y_scale = projection.y_scale();
    let nonlinear = x_scale.is_nonlinear() || y_scale.is_nonlinear();
    let style = resolved_line_style(guide, theme);

    match *guide.geometry() {
        GuideGeometry::Horizontal { y } => {
            if y < y_range.0
                || y > y_range.1
                || projection.y_breaks().iter().any(|b| b.contains_open(y))
            {
                return Ok(());
            }
            emit_data_segment(
                [(x_range.0, y), (x_range.1, y)],
                projection,
                &style,
                false,
                polylines,
            );
        }
        GuideGeometry::Vertical { x } => {
            let x = forest_x_transform(chart, x, index)?;
            if x < x_range.0
                || x > x_range.1
                || projection.x_breaks().iter().any(|b| b.contains_open(x))
            {
                return Ok(());
            }
            emit_data_segment(
                [(x, y_range.0), (x, y_range.1)],
                projection,
                &style,
                false,
                polylines,
            );
        }
        GuideGeometry::Segment { start, end } => {
            let s0 = (forest_x_transform(chart, start.0, index)?, start.1);
            let s1 = (forest_x_transform(chart, end.0, index)?, end.1);
            if same_coordinate(s0.0, s1.0) && same_coordinate(s0.1, s1.1) {
                return Err(Error::Data(
                    format!("guide {index} endpoints must be distinct").into(),
                ));
            }
            let Some(clipped) = clip_segment([s0, s1], [x_range, y_range])? else {
                return Ok(());
            };
            let prev_len = polylines.len();
            emit_data_segment(clipped, projection, &style, nonlinear, polylines);
            if polylines.len() == prev_len
                && projection.x_breaks().is_empty()
                && projection.y_breaks().is_empty()
            {
                return Err(Error::Render(
                    format!(
                        "guide {index}: nonzero clipped segment collapses at 1/1024 CSS-pixel coordinate precision"
                    )
                    .into(),
                ));
            }
        }
        GuideGeometry::XBand { lower, upper } => {
            let lo = forest_x_transform(chart, lower, index)?.max(x_range.0);
            let hi = forest_x_transform(chart, upper, index)?.min(x_range.1);
            if lo >= hi {
                return Ok(());
            }
            let fill_style = resolved_band_style(guide, theme);
            let y_mid = 0.5 * (y_range.0 + y_range.1);
            for piece in
                split_segment_by_breaks((lo, y_mid), (hi, y_mid), projection.x_breaks(), &[])
            {
                let x_lo = piece[0].0;
                let x_hi = piece[1].0;
                let p00 = projection.project(x_lo, y_range.0);
                let p11 = projection.project(x_hi, y_range.1);
                if p00.0.is_finite() && p11.0.is_finite() && p00.1.is_finite() && p11.1.is_finite()
                {
                    let (left, right) = if p00.0 <= p11.0 {
                        (p00.0, p11.0)
                    } else {
                        (p11.0, p00.0)
                    };
                    let (bot, top) = if p00.1 <= p11.1 {
                        (p00.1, p11.1)
                    } else {
                        (p11.1, p00.1)
                    };
                    if right > left && top > bot {
                        bands.push((
                            [
                                Point2D::new(left, bot),
                                Point2D::new(right, bot),
                                Point2D::new(right, top),
                                Point2D::new(left, top),
                            ],
                            fill_style.clone(),
                        ));
                    }
                }
            }
        }
        GuideGeometry::YBand { lower, upper } => {
            let lo = lower.max(y_range.0);
            let hi = upper.min(y_range.1);
            if lo >= hi {
                return Ok(());
            }
            let fill_style = resolved_band_style(guide, theme);
            let x_mid = 0.5 * (x_range.0 + x_range.1);
            for piece in
                split_segment_by_breaks((x_mid, lo), (x_mid, hi), &[], projection.y_breaks())
            {
                let y_lo = piece[0].1;
                let y_hi = piece[1].1;
                let p00 = projection.project(x_range.0, y_lo);
                let p11 = projection.project(x_range.1, y_hi);
                if p00.0.is_finite() && p11.0.is_finite() && p00.1.is_finite() && p11.1.is_finite()
                {
                    let (left, right) = if p00.0 <= p11.0 {
                        (p00.0, p11.0)
                    } else {
                        (p11.0, p00.0)
                    };
                    let (bot, top) = if p00.1 <= p11.1 {
                        (p00.1, p11.1)
                    } else {
                        (p11.1, p00.1)
                    };
                    if right > left && top > bot {
                        bands.push((
                            [
                                Point2D::new(left, bot),
                                Point2D::new(right, bot),
                                Point2D::new(right, top),
                                Point2D::new(left, top),
                            ],
                            fill_style.clone(),
                        ));
                    }
                }
            }
        }
        GuideGeometry::Infinite {
            anchor,
            definition,
            space,
        } => {
            let effective_space = space.unwrap_or(LineSpace::Projected);
            let nonlinear_any = nonlinear || projection.has_custom_coordinates();
            if matches!(
                definition,
                InfiniteLineSpec::Slope(_) | InfiniteLineSpec::Direction(_)
            ) && space.is_none()
                && nonlinear_any
            {
                return Err(Error::Data(
                    format!(
                        "guide {index}: bare slope/direction on a nonlinear coordinate system is ambiguous; specify space='data' or space='projected'"
                    )
                    .into(),
                ));
            }
            let forest_prelogged = chart.kind() == PlotKind::Forest
                && chart.axis_scale_spec() == AxisScale::Log10
                && x_scale == AxisScale::Log10;
            match effective_space {
                LineSpace::Data => {
                    let anchor_x = forest_x_transform(chart, anchor.0, index)?;
                    let _ = y_scale.forward(anchor.1).map_err(|e| {
                        Error::Data(format!("guide {index} y coordinate: {e}").into())
                    })?;
                    let Some(clipped) = clip_infinite_line(
                        (anchor_x, anchor.1),
                        match definition {
                            InfiniteLineSpec::Through(other) => {
                                let _ = y_scale.forward(other.1).map_err(|e| {
                                    Error::Data(format!("guide {index} y coordinate: {e}").into())
                                })?;
                                InfiniteLineSpec::Through((
                                    forest_x_transform(chart, other.0, index)?,
                                    other.1,
                                ))
                            }
                            other => other,
                        },
                        [x_range, y_range],
                    )?
                    else {
                        return Ok(());
                    };
                    emit_data_segment(clipped, projection, &style, nonlinear_any, polylines);
                }
                LineSpace::Projected => {
                    let ax = if forest_prelogged {
                        forest_x_transform(chart, anchor.0, index)?
                    } else {
                        x_scale.forward(forest_x_transform(chart, anchor.0, index)?)?
                    };
                    let ay = y_scale.forward(anchor.1)?;
                    if let (Some(coords), Some((prx, pry))) = (
                        projection.coordinates(),
                        projection.coord_projected_ranges(),
                    ) {
                        let [pax, pay] = coords.forward([ax, ay])?;
                        let plane_def = match definition {
                            InfiniteLineSpec::Through(other) => {
                                let bx = if forest_prelogged {
                                    forest_x_transform(chart, other.0, index)?
                                } else {
                                    x_scale.forward(forest_x_transform(chart, other.0, index)?)?
                                };
                                let by = y_scale.forward(other.1)?;
                                let [pbx, pby] = coords.forward([bx, by])?;
                                InfiniteLineSpec::Through((pbx, pby))
                            }
                            InfiniteLineSpec::Slope(m) => InfiniteLineSpec::Slope(m),
                            InfiniteLineSpec::Direction(d) => InfiniteLineSpec::Direction(d),
                        };
                        let Some(clipped_p) =
                            clip_infinite_line((pax, pay), plane_def, [prx, pry])?
                        else {
                            return Ok(());
                        };
                        if let (Some(p0), Some(p1)) = (
                            projection.project_plane_point(clipped_p[0].0, clipped_p[0].1),
                            projection.project_plane_point(clipped_p[1].0, clipped_p[1].1),
                        ) {
                            if !(same_coordinate(p0.0, p1.0) && same_coordinate(p0.1, p1.1)) {
                                polylines.push((
                                    vec![Point2D::new(p0.0, p0.1), Point2D::new(p1.0, p1.1)],
                                    style.clone(),
                                ));
                            }
                        }
                        return Ok(());
                    }
                    let x_scaled_range = (x_scale.forward(x_range.0)?, x_scale.forward(x_range.1)?);
                    let y_scaled_range = (y_scale.forward(y_range.0)?, y_scale.forward(y_range.1)?);
                    let proj_def = match definition {
                        InfiniteLineSpec::Through(other) => {
                            let bx = if forest_prelogged {
                                forest_x_transform(chart, other.0, index)?
                            } else {
                                x_scale.forward(forest_x_transform(chart, other.0, index)?)?
                            };
                            let by = y_scale.forward(other.1)?;
                            InfiniteLineSpec::Through((bx, by))
                        }
                        InfiniteLineSpec::Slope(m) => InfiniteLineSpec::Slope(m),
                        InfiniteLineSpec::Direction(d) => InfiniteLineSpec::Direction(d),
                    };
                    let Some(clipped_s) =
                        clip_infinite_line((ax, ay), proj_def, [x_scaled_range, y_scaled_range])?
                    else {
                        return Ok(());
                    };
                    // Convert scale-space breaks so straight projected segments split cleanly at exact gap bounds.
                    let x_scaled_breaks = projection
                        .x_breaks()
                        .iter()
                        .filter_map(|b| {
                            let lo = x_scale.forward(b.lower()).ok()?;
                            let hi = x_scale.forward(b.upper()).ok()?;
                            crate::coordinates::AxisInterval::open(lo, hi).ok()
                        })
                        .collect::<Vec<_>>();
                    let y_scaled_breaks = projection
                        .y_breaks()
                        .iter()
                        .filter_map(|b| {
                            let lo = y_scale.forward(b.lower()).ok()?;
                            let hi = y_scale.forward(b.upper()).ok()?;
                            crate::coordinates::AxisInterval::open(lo, hi).ok()
                        })
                        .collect::<Vec<_>>();
                    for piece in split_segment_by_breaks(
                        clipped_s[0],
                        clipped_s[1],
                        &x_scaled_breaks,
                        &y_scaled_breaks,
                    ) {
                        let d0 = (x_scale.inverse(piece[0].0)?, y_scale.inverse(piece[0].1)?);
                        let d1 = (x_scale.inverse(piece[1].0)?, y_scale.inverse(piece[1].1)?);
                        let p0 = projection.project(d0.0, d0.1);
                        let p1 = projection.project(d1.0, d1.1);
                        if p0.0.is_finite()
                            && p0.1.is_finite()
                            && p1.0.is_finite()
                            && p1.1.is_finite()
                            && !(same_coordinate(p0.0, p1.0) && same_coordinate(p0.1, p1.1))
                        {
                            polylines.push((
                                vec![Point2D::new(p0.0, p0.1), Point2D::new(p1.0, p1.1)],
                                style.clone(),
                            ));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

struct SegmentParameter {
    numerator: BigInt,
    denominator: BigInt,
}

impl SegmentParameter {
    fn new(mut numerator: BigInt, mut denominator: BigInt) -> Self {
        if denominator < BigInt::ZERO {
            numerator = -numerator;
            denominator = -denominator;
        }
        Self {
            numerator,
            denominator,
        }
    }

    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        (&self.numerator * &other.denominator).cmp(&(&other.numerator * &self.denominator))
    }

    fn interpolate(&self, first: &BigInt, delta: &BigInt) -> Result<f64, Error> {
        let numerator = first * &self.denominator + delta * &self.numerator;
        crate::numeric::binary::signed_ratio(numerator, self.denominator.magnitude() << 1074_usize)
    }
}

/// Exact overflow-safe clipping of an unbounded line `anchor + t * dir` against `[x_range, y_range]`.
pub(crate) fn clip_infinite_line(
    anchor: (f64, f64),
    definition: InfiniteLineSpec,
    ranges: [(f64, f64); 2],
) -> Result<Option<Segment>, Error> {
    let ax = crate::numeric::binary::units(anchor.0)?;
    let ay = crate::numeric::binary::units(anchor.1)?;
    let (dx, dy) = match definition {
        InfiniteLineSpec::Through(other) => (
            crate::numeric::binary::units(other.0)? - &ax,
            crate::numeric::binary::units(other.1)? - &ay,
        ),
        InfiniteLineSpec::Slope(slope) => (
            crate::numeric::binary::units(1.0)?,
            crate::numeric::binary::units(slope)?,
        ),
        InfiniteLineSpec::Direction((vx, vy)) => (
            crate::numeric::binary::units(vx)?,
            crate::numeric::binary::units(vy)?,
        ),
    };
    if dx == BigInt::ZERO && dy == BigInt::ZERO {
        return Err(Error::Data("guide infinite line direction is zero".into()));
    }
    let axes = [(ax, dx), (ay, dy)];
    let mut start: Option<SegmentParameter> = None;
    let mut end: Option<SegmentParameter> = None;
    for ((first, delta), (low, high)) in axes.iter().zip(ranges) {
        let lo = crate::numeric::binary::units(low)?;
        let hi = crate::numeric::binary::units(high)?;
        if *delta == BigInt::ZERO {
            if first < &lo || first > &hi {
                return Ok(None);
            }
            continue;
        }
        let mut t_lo = SegmentParameter::new(lo - first, delta.clone());
        let mut t_hi = SegmentParameter::new(hi - first, delta.clone());
        if t_lo.compare(&t_hi).is_gt() {
            std::mem::swap(&mut t_lo, &mut t_hi);
        }
        start = Some(match start {
            Some(prev) if prev.compare(&t_lo).is_ge() => prev,
            _ => t_lo,
        });
        end = Some(match end {
            Some(prev) if prev.compare(&t_hi).is_le() => prev,
            _ => t_hi,
        });
    }
    let (Some(start), Some(end)) = (start, end) else {
        return Ok(None);
    };
    if start.compare(&end).is_ge() {
        return Ok(None);
    }
    let p0 = (
        start.interpolate(&axes[0].0, &axes[0].1)?,
        start.interpolate(&axes[1].0, &axes[1].1)?,
    );
    let p1 = (
        end.interpolate(&axes[0].0, &axes[0].1)?,
        end.interpolate(&axes[1].0, &axes[1].1)?,
    );
    Ok(Some([p0, p1]))
}

fn clip_segment(endpoints: Segment, ranges: [(f64, f64); 2]) -> Result<Option<Segment>, Error> {
    let coordinates = [
        [endpoints[0].0, endpoints[1].0],
        [endpoints[0].1, endpoints[1].1],
    ];
    if coordinates.iter().zip(ranges).any(|(axis, (low, high))| {
        axis.iter().all(|&value| value < low) || axis.iter().all(|&value| value > high)
    }) {
        return Ok(None);
    }
    if coordinates
        .iter()
        .zip(ranges)
        .all(|(axis, (low, high))| axis.iter().all(|&value| (low..=high).contains(&value)))
    {
        return Ok(Some(endpoints));
    }

    let mut start = SegmentParameter::new(0.into(), 1.into());
    let mut end = SegmentParameter::new(1.into(), 1.into());
    let mut axes = Vec::with_capacity(2);
    for (axis, (low, high)) in coordinates.into_iter().zip(ranges) {
        let first = crate::numeric::binary::units(axis[0])?;
        let delta = crate::numeric::binary::units(axis[1])? - &first;
        if delta != BigInt::ZERO {
            let mut lower =
                SegmentParameter::new(crate::numeric::binary::units(low)? - &first, delta.clone());
            let mut upper =
                SegmentParameter::new(crate::numeric::binary::units(high)? - &first, delta.clone());
            if lower.compare(&upper).is_gt() {
                std::mem::swap(&mut lower, &mut upper);
            }
            if lower.compare(&start).is_gt() {
                start = lower;
            }
            if upper.compare(&end).is_lt() {
                end = upper;
            }
        }
        axes.push((first, delta));
    }
    if start.compare(&end).is_ge() {
        return Ok(None);
    }
    let point = |parameter: &SegmentParameter| -> Result<(f64, f64), Error> {
        Ok((
            parameter.interpolate(&axes[0].0, &axes[0].1)?,
            parameter.interpolate(&axes[1].0, &axes[1].1)?,
        ))
    };
    Ok(Some([point(&start)?, point(&end)?]))
}

fn same_coordinate(left: f64, right: f64) -> bool {
    left.to_bits() == right.to_bits() || (left == 0.0 && right == 0.0)
}

fn numeric_axes(chart: &PlotDescription, kind: PlotKind) -> (bool, bool) {
    let (base_x, base_y) = match kind {
        PlotKind::Scatter
        | PlotKind::Histogram
        | PlotKind::Density
        | PlotKind::Qq
        | PlotKind::Regression
        | PlotKind::Marginal
        | PlotKind::Line
        | PlotKind::LinePath
        | PlotKind::Drawing => (true, true),
        PlotKind::Trajectory => {
            let numeric_x = chart
                .x_col()
                .and_then(|column| chart.data_column(column))
                .is_some_and(crate::data::DataColumn::is_numeric);
            (numeric_x, true)
        }
        PlotKind::PointInterval
        | PlotKind::Coefficient
        | PlotKind::Forest
        | PlotKind::Dumbbell
        | PlotKind::HorizontalBar
        | PlotKind::StackedHorizontalBar
        | PlotKind::Beeswarm
        | PlotKind::Waterfall => (true, false),
        PlotKind::Interaction
        | PlotKind::Bar
        | PlotKind::StackedBar
        | PlotKind::Boxplot
        | PlotKind::Violin
        | PlotKind::Raincloud => (false, true),
        PlotKind::Heatmap | PlotKind::Matrix => (false, false),
    };
    (
        base_x && chart.temporal_axis_kind(true).is_none(),
        base_y && chart.temporal_axis_kind(false).is_none(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_guide_clipping_handles_finite_extreme_endpoints_and_infinite_lines() {
        let diagonal = clip_segment(
            [(-f64::MAX, -f64::MAX), (f64::MAX, f64::MAX)],
            [(-1., 1.), (-2., 2.)],
        )
        .unwrap()
        .unwrap();
        assert_eq!(diagonal, [(-1., -1.), (1., 1.)]);
        let horizontal =
            clip_segment([(-f64::MAX, 0.5), (f64::MAX, 0.5)], [(0., 1.), (0., 1.)]).unwrap();
        assert_eq!(horizontal, Some([(0., 0.5), (1., 0.5)]));
        assert!(
            clip_segment([(0., f64::MAX), (1., f64::MAX)], [(0., 1.), (0., 1.)])
                .unwrap()
                .is_none()
        );
        assert!(clip_segment([(-1., 2.), (2., 5.)], [(0., 1.), (0., 1.)])
            .unwrap()
            .is_none());

        // Spec 21 counterexample: window [0,4]x[0,5], anchor (-1,-1), slope 2 -> (0,1)->(2,5).
        let inf = clip_infinite_line(
            (-1.0, -1.0),
            InfiniteLineSpec::Slope(2.0),
            [(0., 4.), (0., 5.)],
        )
        .unwrap()
        .unwrap();
        assert_eq!(inf, [(0.0, 1.0), (2.0, 5.0)]);

        // Extreme opposite anchors never overflow intermediate differences.
        let huge = clip_infinite_line(
            (-f64::MAX, -f64::MAX),
            InfiniteLineSpec::Through((f64::MAX, f64::MAX)),
            [(-2., 3.), (-1., 4.)],
        )
        .unwrap()
        .unwrap();
        assert_eq!(huge, [(-1.0, -1.0), (3.0, 3.0)]);
    }

    #[test]
    fn authored_optional_layer_properties_and_series_length_are_validated() {
        use crate::{
            elements::BarPointLayer, plots::BarInput, CategoryValues, Color, NumericValues, Plot,
        };
        let guide = GuideSpec::horizontal(1.);
        assert!(
            guide.get_color().is_none()
                && guide.get_width().is_none()
                && guide.get_pattern().is_none()
        );
        assert!(guide.width(f32::INFINITY).is_err());
        let layer = BarPointLayer::new(
            CategoryValues::new("category", ["A"]).unwrap(),
            NumericValues::new("value", [1.5]),
        );
        assert!(layer.get_color().is_none() && layer.get_radius().is_none());
        let layer = layer
            .color(Color::rgba(5, 6, 7, 0.).unwrap())
            .radius(3)
            .unwrap();
        assert_eq!(
            layer.get_color().unwrap().get_alpha().to_bits(),
            0.0_f64.to_bits()
        );
        let plot = Plot::bar(
            CategoryValues::new("category", ["A", "A"]).unwrap(),
            BarInput::estimates(NumericValues::new("value", [1., 2.])),
        )
        .series(CategoryValues::new("series", ["S1", "S2"]).unwrap())
        .point_layer(layer.series(CategoryValues::new("series", ["S1", "S2"]).unwrap()));
        assert!(matches!(plot.preflight(), Err(Error::Data(_))));
    }
}
