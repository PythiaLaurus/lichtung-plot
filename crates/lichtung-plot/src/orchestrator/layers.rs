//! Validation and rendering for supplemental numeric geometry, infinite reference lines and shaded bands.

use crate::builder::PlotDescription;
use crate::coordinates::scale::{split_segment_by_breaks, PiecewiseBreakMap, SegmentPiece};
use crate::coordinates::AxisScale;
use crate::elements::{GuideGeometry, GuideSpec, InfiniteLineSpec, LineSpace};
use crate::layout::{FacetCell, Projection};
use crate::numeric::binary::SegmentParameter;
use crate::render::backend::{FillStyle, LineStyle, Point2D};
use crate::spec::PlotKind;
use crate::{Color, Error};
use num_bigint::BigInt;

impl PlotDescription {
    pub(crate) fn forest_log(&self) -> bool {
        self.kind() == PlotKind::Forest && self.axis_scale_spec() == AxisScale::Log10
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
        for (index, guide) in self.guides().enumerate() {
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

/// Projected pieces of one reference declaration, in bottom-up panel coordinates.
#[derive(Default)]
pub(crate) struct GuideSnapshot {
    pub(crate) pieces: Vec<GuidePiece>,
}

pub(crate) fn guide_matches_facet(guide: &GuideSpec, facet: Option<&FacetCell>) -> bool {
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
    /// Reuse the projected pieces for the same collision geometry used by
    /// automatic legend layout. Replay and capture use the native paths.
    pub(crate) fn record(
        &self,
        guide: &GuideSpec,
        theme: &crate::Theme,
        panel: crate::layout::PixelRect,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> Result<(), Error> {
        let clip = Some(crate::render::backend::validate_clip_region(panel)?.panel());
        if guide.is_band() {
            let style = resolved_band_style(guide, theme);
            for piece in &self.pieces {
                geometry.polygon(&piece.points, &style, clip)?;
            }
        } else {
            let style = resolved_line_style(guide, theme);
            for piece in &self.pieces {
                geometry.line(&piece.points, &style, clip)?;
            }
        }
        Ok(())
    }

    pub(crate) fn measure(
        guide: &GuideSpec,
        projection: &Projection,
        forest_log: bool,
    ) -> Result<Self, Error> {
        validate_guide_source(guide, projection, forest_log)?;
        let mut snapshot = Self::default();
        project_guide(forest_log, guide, projection, &mut snapshot.pieces)?;
        Ok(snapshot)
    }
}

type Segment = [(f64, f64); 2];
pub(crate) type GuidePiece = SegmentPiece<Vec<Point2D>>;

fn whole(points: Vec<Point2D>) -> GuidePiece {
    GuidePiece {
        points,
        from_start: true,
        to_end: true,
    }
}

/// Validate before viewport clipping, against the actual receiving scales.
/// A frozen panel has no PlotDescription, and selected axes may differ from
/// the primary plot's axes. Never evaluate a perpendicular scale here.
fn validate_guide_source(
    guide: &GuideSpec,
    projection: &Projection,
    forest_log: bool,
) -> Result<(), Error> {
    if matches!(guide.geometry(), GuideGeometry::Infinite { .. }) {
        // Infinite definitions are validated in their requested line space.
        return Ok(());
    }
    for (horizontal, name, scale) in [
        (true, "x", projection.x_scale()),
        (false, "y", projection.y_scale()),
    ] {
        let Some((a, b)) = guide.anchors(horizontal) else {
            continue;
        };
        for value in [Some(a), (a.to_bits() != b.to_bits()).then_some(b)]
            .into_iter()
            .flatten()
        {
            if !value.is_finite() {
                return Err(Error::Data(
                    format!("guide requires finite {name} coordinates").into(),
                ));
            }
            if horizontal && forest_log {
                if value <= 0.0 {
                    return Err(Error::Data(
                        "guide x coordinate must be strictly positive on a logarithmic scale"
                            .into(),
                    ));
                }
            } else {
                scale
                    .forward(value)
                    .map_err(|e| Error::Data(format!("guide {name} coordinate: {e}").into()))?;
            }
        }
    }
    Ok(())
}

impl GuideSpec {
    pub(crate) fn paints(
        &self,
        theme: &crate::Theme,
        edge_requested: bool,
    ) -> (Option<Color>, Option<crate::style::Stroke>) {
        use crate::style::{LineCap, LineJoin, Stroke};
        if self.is_band() {
            let band = resolved_band_style(self, theme);
            // A sparse edge request creates an outline even on a fill-only
            // band. Its missing color comes from this host's band paint.
            let edge = (band.stroke_width > 0. || edge_requested).then(|| {
                let width = self.get_width().map_or(1., f64::from);
                Stroke::new(band.stroke, width)
                    .expect("validated band width")
                    .cap(LineCap::Butt)
                    .join(LineJoin::Miter)
            });
            (Some(band.color), edge)
        } else {
            let line = resolved_line_style(self, theme);
            let stroke = Stroke::new(line.color, f64::from(line.width))
                .expect("validated reference width")
                .pattern(line.pattern)
                .cap(LineCap::Round)
                .join(LineJoin::Round);
            (None, Some(stroke))
        }
    }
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
    nonlinear: bool,
    polylines: &mut Vec<GuidePiece>,
) -> Result<(), Error> {
    for SegmentPiece {
        points: piece,
        from_start,
        to_end,
    } in split_segment_by_breaks(seg[0], seg[1], projection.x_breaks(), projection.y_breaks())?
    {
        if nonlinear {
            let (x0, y0) = piece[0];
            let (x1, y1) = piece[1];
            let chunks = crate::orchestrator::coordinates_extras::sample_curve_split(
                0.0,
                1.0,
                |t| {
                    let (x, y) = if t <= 0. {
                        piece[0]
                    } else if t >= 1. {
                        piece[1]
                    } else {
                        (x0 + t * (x1 - x0), y0 + t * (y1 - y0))
                    };
                    let (px, py) = projection.project(x, y);
                    (px.is_finite() && py.is_finite()).then_some(Point2D::new(px, py))
                },
                0.2,
            );
            for pts in chunks {
                if pts.len() >= 2 {
                    polylines.push(GuidePiece {
                        points: pts,
                        from_start,
                        to_end,
                    });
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
            polylines.push(GuidePiece {
                points: vec![Point2D::new(start.0, start.1), Point2D::new(end.0, end.1)],
                from_start,
                to_end,
            });
        }
    }
    Ok(())
}

/// A panel span is already measured. Do not re-evaluate a perpendicular
/// scale (which can be categorical, temporal, or a user callback).
fn rule(
    projection: &Projection,
    vertical: bool,
    value: f64,
    pieces: &mut Vec<GuidePiece>,
) -> Result<(), Error> {
    use crate::layout::AxisSide;
    let panel = projection.panel_box();
    // Paint a single path through the span. Its visible branches are clips,
    // not new stroke endpoints or dash origins.
    let (start, end, reversed) = if vertical {
        let x = projection.try_project_axis(AxisSide::Bottom, value)?;
        (
            Point2D::new(x, panel.y0),
            Point2D::new(x, panel.y1),
            projection.y_reversed(),
        )
    } else {
        let y = projection.try_project_axis(AxisSide::Left, value)?;
        (
            Point2D::new(panel.x0, y),
            Point2D::new(panel.x1, y),
            projection.x_reversed(),
        )
    };
    pieces.push(whole(if reversed {
        vec![end, start]
    } else {
        vec![start, end]
    }));
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "single projection dispatch across horizontal, vertical, finite segment, infinite line and band guides"
)]
fn project_guide(
    forest_log: bool,
    guide: &GuideSpec,
    projection: &Projection,
    polylines: &mut Vec<GuidePiece>,
) -> Result<(), Error> {
    let project_x = |x: f64| {
        if forest_log {
            crate::numeric::log10(x)
        } else {
            Ok(x)
        }
    };
    let x_range = projection.x_range();
    let y_range = projection.y_range();
    let x_scale = projection.x_scale();
    let y_scale = projection.y_scale();
    let nonlinear = x_scale.is_nonlinear() || y_scale.is_nonlinear();

    match *guide.geometry() {
        GuideGeometry::Horizontal { y } => {
            if y < y_range.0
                || y > y_range.1
                || projection.y_breaks().iter().any(|b| b.contains_open(y))
            {
                return Ok(());
            }
            if !projection.has_custom_coordinates() {
                return rule(projection, false, y, polylines);
            }
            emit_data_segment(
                [(x_range.0, y), (x_range.1, y)],
                projection,
                false,
                polylines,
            )?;
        }
        GuideGeometry::Vertical { x } => {
            let x = project_x(x)?;
            if x < x_range.0
                || x > x_range.1
                || projection.x_breaks().iter().any(|b| b.contains_open(x))
            {
                return Ok(());
            }
            if !projection.has_custom_coordinates() {
                return rule(projection, true, x, polylines);
            }
            emit_data_segment(
                [(x, y_range.0), (x, y_range.1)],
                projection,
                false,
                polylines,
            )?;
        }
        GuideGeometry::Segment { start, end } => {
            let s0 = (project_x(start.0)?, start.1);
            let s1 = (project_x(end.0)?, end.1);
            if same_coordinate(s0.0, s1.0) && same_coordinate(s0.1, s1.1) {
                return Err(Error::Data("guide endpoints must be distinct".into()));
            }
            let Some(clipped) = clip_segment([s0, s1], [x_range, y_range])? else {
                return Ok(());
            };
            let prev_len = polylines.len();
            emit_data_segment(clipped, projection, nonlinear, polylines)?;
            if polylines.len() == prev_len
                && projection.x_breaks().is_empty()
                && projection.y_breaks().is_empty()
            {
                return Err(Error::Render(
                    "guide: nonzero clipped segment collapses at 1/1024 CSS-pixel coordinate precision"
                    .into(),
                ));
            }
        }
        GuideGeometry::XBand { lower, upper } | GuideGeometry::YBand { lower, upper } => {
            use crate::layout::AxisSide;
            let vertical = matches!(guide.geometry(), GuideGeometry::XBand { .. });
            let (lo, hi, breaks, side) = if vertical {
                (
                    project_x(lower)?.max(x_range.0),
                    project_x(upper)?.min(x_range.1),
                    projection.x_breaks(),
                    AxisSide::Bottom,
                )
            } else {
                (
                    lower.max(y_range.0),
                    upper.min(y_range.1),
                    projection.y_breaks(),
                    AxisSide::Left,
                )
            };
            if lo >= hi {
                return Ok(());
            }
            let panel = projection.panel_box();
            // The closed perimeter is the band's, not one new outline
            // on each side of a cut. Trim endpoints that fall inside breaks.
            let spans = split_segment_by_breaks((lo, 0.), (hi, 0.), breaks, &[])?;
            if let (Some(first), Some(last)) = (spans.first(), spans.last()) {
                let a = first.points[0].0;
                let b = last.points[1].0;
                let ((x0, y0), (x1, y1)) = if projection.has_custom_coordinates() {
                    if vertical {
                        (
                            projection.project(a, y_range.0),
                            projection.project(b, y_range.1),
                        )
                    } else {
                        (
                            projection.project(x_range.0, a),
                            projection.project(x_range.1, b),
                        )
                    }
                } else {
                    let start = projection.try_project_axis(side, a)?;
                    let end = projection.try_project_axis(side, b)?;
                    if vertical {
                        ((start, panel.y0), (end, panel.y1))
                    } else {
                        ((panel.x0, start), (panel.x1, end))
                    }
                };
                let (left, right) = (x0.min(x1), x0.max(x1));
                let (bot, top) = (y0.min(y1), y0.max(y1));
                if [left, right, bot, top].iter().all(|v| v.is_finite())
                    && right > left
                    && top > bot
                {
                    let mut points = vec![
                        Point2D::new(left, bot),
                        Point2D::new(right, bot),
                        Point2D::new(right, top),
                        Point2D::new(left, top),
                    ];
                    // For a trimmed band put the lower limit on the
                    // closing edge and the upper limit opposite it.
                    if !first.from_start || !last.to_end {
                        let lower_edge = if vertical {
                            if x0 < x1 {
                                3
                            } else {
                                1
                            }
                        } else if y0 < y1 {
                            0
                        } else {
                            2
                        };
                        points.rotate_left((lower_edge + 1) % 4);
                    }
                    polylines.push(GuidePiece {
                        points,
                        from_start: first.from_start,
                        to_end: last.to_end,
                    });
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
                    "guide: bare slope/direction on a nonlinear coordinate system is ambiguous; specify space='data' or space='projected'"
                    .into(),
                ));
            }
            let forest_prelogged = forest_log && x_scale == AxisScale::Log10;
            match effective_space {
                LineSpace::Data => {
                    let anchor_x = project_x(anchor.0)?;
                    let _ = y_scale
                        .forward(anchor.1)
                        .map_err(|e| Error::Data(format!("guide y coordinate: {e}").into()))?;
                    let Some(clipped) = clip_infinite_line(
                        (anchor_x, anchor.1),
                        match definition {
                            InfiniteLineSpec::Through(other) => {
                                let _ = y_scale.forward(other.1).map_err(|e| {
                                    Error::Data(format!("guide y coordinate: {e}").into())
                                })?;
                                InfiniteLineSpec::Through((project_x(other.0)?, other.1))
                            }
                            other => other,
                        },
                        [x_range, y_range],
                    )?
                    else {
                        return Ok(());
                    };
                    emit_data_segment(clipped, projection, nonlinear_any, polylines)?;
                }
                LineSpace::Projected => {
                    use crate::layout::AxisSide::{Bottom, Left};
                    let ax = if forest_prelogged {
                        project_x(anchor.0)?
                    } else {
                        x_scale.forward(project_x(anchor.0)?)?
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
                                    project_x(other.0)?
                                } else {
                                    x_scale.forward(project_x(other.0)?)?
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
                                polylines.push(whole(vec![
                                    Point2D::new(p0.0, p0.1),
                                    Point2D::new(p1.0, p1.1),
                                ]));
                            }
                        }
                        return Ok(());
                    }
                    let visible_range = |side| {
                        let axis = projection.axis_mapping(side);
                        axis.map
                            .map_or(axis.scaled_range, PiecewiseBreakMap::retained_range)
                    };
                    let proj_def = match definition {
                        InfiniteLineSpec::Through(other) => {
                            let bx = if forest_prelogged {
                                project_x(other.0)?
                            } else {
                                x_scale.forward(project_x(other.0)?)?
                            };
                            let by = y_scale.forward(other.1)?;
                            InfiniteLineSpec::Through((bx, by))
                        }
                        InfiniteLineSpec::Slope(m) => InfiniteLineSpec::Slope(m),
                        InfiniteLineSpec::Direction(d) => InfiniteLineSpec::Direction(d),
                    };
                    let Some(clipped_s) = clip_infinite_line(
                        (ax, ay),
                        proj_def,
                        [visible_range(Bottom), visible_range(Left)],
                    )?
                    else {
                        return Ok(());
                    };
                    // Use the selected mapping directly. Inverting gap
                    // edges and rescaling can place them inside an open cut.
                    let gaps = |side| {
                        projection
                            .axis_scaled_gaps(side)
                            .map(|(lo, hi)| crate::coordinates::AxisInterval::open(lo, hi))
                            .collect::<crate::Result<Vec<_>>>()
                    };
                    let x_scaled_breaks = gaps(Bottom)?;
                    let y_scaled_breaks = gaps(Left)?;
                    let project = |(x, y)| -> crate::Result<Point2D> {
                        Ok(Point2D::new(
                            projection.try_project_scaled_axis(Bottom, x)?,
                            projection.try_project_scaled_axis(Left, y)?,
                        ))
                    };
                    for SegmentPiece {
                        points: piece,
                        from_start,
                        to_end,
                    } in split_segment_by_breaks(
                        clipped_s[0],
                        clipped_s[1],
                        &x_scaled_breaks,
                        &y_scaled_breaks,
                    )? {
                        let start = project(piece[0])?;
                        let end = project(piece[1])?;
                        if !(same_coordinate(start.x, end.x) && same_coordinate(start.y, end.y)) {
                            polylines.push(GuidePiece {
                                points: vec![start, end],
                                from_start,
                                to_end,
                            });
                        }
                    }
                }
            }
        }
    }
    Ok(())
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

pub(crate) fn clip_segment(
    endpoints: Segment,
    ranges: [(f64, f64); 2],
) -> Result<Option<Segment>, Error> {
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
