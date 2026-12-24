//! Native polylines connect in source space. Ink and each referencing label
//! use the same commands, including moves at missing coordinate pairs.
use super::{
    resolve_xy_pairs, AuthoredLayer, AuthoredLayerScaleContext, Element, ElementKind, FrameContext,
    Path2D, PlotDescription,
};
use crate::coordinates::time::TemporalKind;
use crate::coordinates::Transform2D;
use crate::data::{AxisValues, GroupKey, InstanceId};
use crate::elements::ops::polyline;
use crate::elements::LayerSlot;
use crate::plots::connection::{
    clipped_edges, connection_piece, ConnectionCoordinate, ConnectionPoint, ConnectionTemplate,
    Projected,
};
use crate::{Error, Result};
use std::{cell::OnceCell, collections::HashMap};

fn connection_axis_error(row: usize, axis: &str, detail: impl AsRef<str>) -> Error {
    Error::Data(format!("connection: row {row}, {axis}-axis: {}", detail.as_ref()).into())
}

fn connection_coordinate<'a>(
    values: &AxisValues,
    source_conv: Option<&'a (crate::NumericValues, crate::units::Converter)>,
    index: usize,
    frame: &FrameContext<'_>,
    is_x: bool,
    row: usize,
) -> Result<Option<ConnectionCoordinate<'a>>> {
    let side = usize::from(!is_x);
    let axis = if is_x { "x" } else { "y" };
    match values {
        AxisValues::Numeric(numbers) => Ok(numbers
            .get(index)
            .flatten()
            .filter(|value| value.is_finite())
            .map(|display| match source_conv {
                Some((src_col, converter)) => {
                    if let Some(source) = src_col.get(index).flatten().filter(|v| v.is_finite()) {
                        ConnectionCoordinate::converted_numeric(display, source, converter)
                    } else {
                        ConnectionCoordinate::numeric(display)
                    }
                }
                None => ConnectionCoordinate::numeric(display),
            })),
        AxisValues::Category(_) | AxisValues::Keys(_) => {
            if !super::axis_value_present(values, index) {
                return Ok(None);
            }
            if !is_x {
                return Err(connection_axis_error(
                    row,
                    axis,
                    "categorical values cannot be interpolated; supply the computed path instead",
                ));
            }
            super::axis_coord(values, index, frame, is_x)
                .map(ConnectionCoordinate::categorical)
                .map(Some)
                .ok_or_else(|| {
                    connection_axis_error(
                        row,
                        axis,
                        "the category key has no prepared display slot",
                    )
                })
        }
        AxisValues::Date(dates) => {
            let Some(raw) = dates.get(index).flatten() else {
                return Ok(None);
            };
            let raw = i128::from(raw.days_since_epoch());
            temporal_coordinate(frame, side, TemporalKind::Date, raw, row, axis).map(Some)
        }
        AxisValues::Instant(instants) => {
            let Some(value) = instants.get(index).flatten() else {
                return Ok(None);
            };
            temporal_coordinate(
                frame,
                side,
                TemporalKind::Instant,
                value.unix_ns(),
                row,
                axis,
            )
            .map(Some)
        }
        AxisValues::Duration(durations) => {
            let Some(value) = durations.get(index).flatten() else {
                return Ok(None);
            };
            temporal_coordinate(
                frame,
                side,
                TemporalKind::Duration,
                value.nanoseconds(),
                row,
                axis,
            )
            .map(Some)
        }
    }
}

fn temporal_coordinate(
    frame: &FrameContext<'_>,
    side: usize,
    kind: TemporalKind,
    raw: i128,
    row: usize,
    axis: &str,
) -> Result<ConnectionCoordinate<'static>> {
    let temporal = frame.host_temporal[side].ok_or_else(|| {
        connection_axis_error(
            row,
            axis,
            "temporal values cannot be interpolated without a matching prepared temporal axis",
        )
    })?;
    if temporal.kind != kind {
        return Err(connection_axis_error(
            row,
            axis,
            "temporal values do not match the prepared temporal axis type",
        ));
    }
    let display = temporal.to_display(raw).map_err(|error| {
        connection_axis_error(
            row,
            axis,
            format!("temporal display conversion failed: {error}"),
        )
    })?;
    if !display.is_finite() {
        return Err(connection_axis_error(
            row,
            axis,
            "temporal display coordinate is not finite",
        ));
    }
    Ok(ConnectionCoordinate::temporal(
        display,
        raw,
        temporal.divisor,
    ))
}

fn connection_coordinates<'a>(
    layer: &'a AuthoredLayer,
    frame: &FrameContext<'_>,
) -> Result<Vec<Option<ConnectionPoint<'a>>>> {
    let (Some(xv), Some(yv)) = (&layer.x, &layer.y) else {
        return Ok(Vec::new());
    };
    let n = xv.len().min(yv.len());
    let mut coordinates = Vec::new();
    crate::data::source::reserve_source(&mut coordinates, n)?;
    for row in 0..n {
        crate::operation::check()?;
        let x = connection_coordinate(
            xv,
            layer.connection_sources[0].as_ref(),
            row,
            frame,
            true,
            row,
        )?;
        let y = connection_coordinate(
            yv,
            layer.connection_sources[1].as_ref(),
            row,
            frame,
            false,
            row,
        )?;
        coordinates.push(match (x, y) {
            (Some(x), Some(y)) => Some(ConnectionPoint::new(x, y)),
            _ => None,
        });
    }
    Ok(coordinates)
}

/// Paint and path labels share the fitted CSS commands. Mixed and secondary
/// transforms with breaks retain source commands for the curve branch mapper.
struct ConnectionFit<'a> {
    order: crate::builder::AxisOrder,
    frame: &'a FrameContext<'a>,
    tf: &'a Transform2D,
    broken: Option<crate::coordinates::space::curve::CurveMap>,
    primary_breaks: Option<&'a crate::layout::Projection>,
}

impl<'a> ConnectionFit<'a> {
    fn new(
        frame: &'a FrameContext<'a>,
        tf: &'a Transform2D,
        order: crate::builder::AxisOrder,
    ) -> Result<Self> {
        use crate::coordinates::AxisRef;
        let primary_breaks = frame.projection.filter(|p| {
            tf.is_pure_data_space()
                && tf
                    .get_x_axis()
                    .or(frame.default_x_axis)
                    .is_none_or(|r| r == &AxisRef::X)
                && tf
                    .get_y_axis()
                    .or(frame.default_y_axis)
                    .is_none_or(|r| r == &AxisRef::Y)
                && (!p.x_breaks().is_empty() || !p.y_breaks().is_empty())
        });
        let broken = if primary_breaks.is_none() {
            tf.ink_map(frame)?
                .filter(|map| map.gaps(frame).iter().any(|g| !g.is_empty()))
        } else {
            None
        };
        Ok(Self {
            order,
            frame,
            tf,
            broken,
            primary_breaks,
        })
    }

    fn before(&self, p: (f64, f64)) -> (f64, f64) {
        self.tf
            .before_affines()
            .iter()
            .fold(p, |point, a| a.apply(point))
    }

    fn after(&self, (x, y): (f64, f64)) -> Result<(f64, f64)> {
        self.tf
            .finish_css((x, self.frame.figure_height - y), self.frame)
            .ok_or_else(|| Error::Data("connection: non-finite projected point".into()))
    }

    fn project(&self, x: f64, y: f64) -> Result<Projected> {
        if let Some(projection) = self.primary_breaks {
            let (x, y) = self.before((x, y));
            return Projected::primary(projection, x, y)?.transform(|p| self.after(p));
        }
        if let Some(map) = &self.broken {
            return map.point((x, y)).map(Projected::continuous);
        }
        let tf = self.tf;
        let fit_frame = self.frame;
        if let Some(css) = tf.resolve_css((x, y), fit_frame) {
            return Ok(Projected::continuous(css));
        }
        // Diagnose separable data-domain errors without re-running projection callbacks.
        if let Some(proj) = fit_frame
            .projection
            .filter(|p| !p.has_custom_coordinates() && tf.is_pure_data_space())
        {
            use crate::{coordinates::AxisRef, layout::AxisSide};
            let mut point = (x, y);
            for affine in tf.before_affines() {
                point = affine.apply(point);
            }
            for (reference, primary, side, coord, axis) in [
                (
                    tf.get_x_axis().or(fit_frame.default_x_axis),
                    AxisRef::X,
                    AxisSide::Bottom,
                    point.0,
                    "x-axis",
                ),
                (
                    tf.get_y_axis().or(fit_frame.default_y_axis),
                    AxisRef::Y,
                    AxisSide::Left,
                    point.1,
                    "y-axis",
                ),
            ] {
                if reference.is_none_or(|r| r == &primary) {
                    proj.precheck_axis_value(side, coord, axis)
                        .map_err(|e| e.with_prefix(axis))?;
                }
            }
        }
        Err(Error::Data(
            "connection: cannot project the interpolated x-axis and y-axis coordinates into the panel".into(),
        ))
    }

    fn retained(&self, vertices: &[crate::plots::connection::Sample]) -> Result<bool> {
        let Some(map) = &self.broken else {
            return Ok(vertices.len() > 1);
        };
        let [x, y] = map.gaps(self.frame);
        for pair in vertices.windows(2) {
            crate::operation::check()?;
            if !crate::coordinates::scale::split_segment_by_breaks(
                map.inputs(pair[0].data)?,
                map.inputs(pair[1].data)?,
                x,
                y,
            )?
            .is_empty()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn route(
        &self,
        rows: impl Iterator<Item = usize>,
        coordinates: &[Option<ConnectionPoint>],
        template: &ConnectionTemplate,
        context: &str,
    ) -> Result<Route> {
        let mut path = Path2D::new();
        let mut first = None;
        let mut previous: Option<(usize, ConnectionPoint)> = None;
        let mut last_sample = None;
        let mut endpoints = Vec::new();
        let projected = self.broken.is_none();
        let mut connected = false;
        for row in rows {
            crate::operation::check()?;
            let Some(point) = coordinates.get(row).copied().flatten() else {
                previous = None;
                last_sample = None;
                connected = false;
                continue;
            };
            if let Some((previous_row, previous_point)) = previous {
                let vertices = connection_piece(
                    template,
                    self.order,
                    previous_point,
                    point,
                    last_sample,
                    &mut |x, y| self.project(x, y),
                )
                .map_err(|error| {
                    error.with_prefix(&format!("{context} segment {previous_row}->{row}"))
                })?;
                let retained = if let Some(projection) = self.primary_breaks {
                    use crate::elements::PathCommand;
                    clipped_edges(
                        &vertices,
                        projection,
                        |p| self.before(p),
                        |(x, y)| self.after(projection.try_project(x, y)?),
                        &mut connected,
                        |a, b, continues| {
                            if !continues {
                                path.push_projected(PathCommand::MoveTo(a.0, a.1))?;
                            }
                            path.push_projected(PathCommand::LineTo(b.0, b.1))
                        },
                    )?
                } else {
                    for (idx, vertex) in vertices
                        .iter()
                        .enumerate()
                        .skip(usize::from(last_sample.is_some()))
                    {
                        crate::operation::check()?;
                        let (x, y) = if projected { vertex.css } else { vertex.data };
                        path = if idx == 0 {
                            path.move_to(x, y)?
                        } else {
                            path.line_to(x, y)?
                        };
                    }
                    self.retained(&vertices)?
                };
                if retained {
                    first.get_or_insert(previous_row);
                    crate::data::source::push_source(&mut endpoints, [previous_row, row])?;
                }
                last_sample = vertices.last().copied();
            }
            previous = Some((row, point));
        }
        Ok(Route {
            projected,
            has_segment: !endpoints.is_empty(),
            endpoints,
            path,
            first,
        })
    }
}

pub(super) struct Route {
    pub(super) projected: bool,
    pub(super) endpoints: Vec<[usize; 2]>,
    pub(super) path: Path2D,
    first: Option<usize>,
    has_segment: bool,
}

impl Route {
    pub(super) fn guide(&self) -> Result<&Path2D> {
        if self.has_segment {
            Ok(&self.path)
        } else {
            Err(Error::Render(
                "native polyline has no retained segments".into(),
            ))
        }
    }

    pub(super) fn layer_xy(
        layer: &AuthoredLayer,
        mask: Option<&[bool]>,
        frame: &FrameContext<'_>,
    ) -> Result<Path2D> {
        let route = Self::single(resolve_xy_pairs(None, None, Some(layer), frame), mask)?;
        route.guide()?;
        Ok(route.path)
    }

    fn single(coords: Vec<Option<(f64, f64)>>, mask: Option<&[bool]>) -> Result<Self> {
        Self::from_rows(
            coords
                .into_iter()
                .enumerate()
                .filter(|(i, _)| mask.is_none_or(|keep| keep.get(*i) == Some(&true))),
        )
    }

    fn from_rows(rows: impl Iterator<Item = (usize, Option<(f64, f64)>)>) -> Result<Self> {
        let mut path = Path2D::new();
        let mut first = None;
        let mut previous = None;
        let mut has_segment = false;
        for (index, pair) in rows {
            crate::operation::check()?;
            let Some((x, y)) = pair else {
                previous = None;
                continue;
            };
            first.get_or_insert(index);
            path = if let Some(prev) = previous.replace((x, y)) {
                has_segment |= prev != (x, y);
                path.line_to(x, y)?
            } else {
                path.move_to(x, y)?
            };
        }
        Ok(Self {
            projected: false,
            endpoints: Vec::new(),
            path,
            first,
            has_segment,
        })
    }
}

fn coordinates(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
) -> Vec<Option<(f64, f64)>> {
    let ElementKind::Line { x, y, .. } = &el.kind else {
        unreachable!("native polyline leaf")
    };
    resolve_xy_pairs(x.as_deref(), y.as_deref(), layer, frame)
}

/// Retained slots belong to the panel registration, before font admission.
/// Only actual native declarations referenced by a label need a saved partition.
#[derive(Default)]
pub(crate) struct Partitions(HashMap<InstanceId, Partition>);

struct Partition {
    rows: Vec<(Vec<usize>, Option<GroupKey>)>,
    by_key: HashMap<GroupKey, usize>,
    keyed: bool,
}

pub(super) use crate::elements::ops::polyline::partitions;

impl Partitions {
    pub(crate) fn prepare(
        source: &PlotDescription,
        cell: Option<&crate::layout::FacetCell>,
    ) -> Result<Self> {
        let mut partitions = Self::default();
        for owner in source
            .added_layers_spec()
            .iter()
            .filter_map(|entry| entry.as_authored())
        {
            for label in super::authored_declarations(&owner.elements) {
                let Some(reference) = super::label_ops::dependency(label) else {
                    continue;
                };
                if partitions.0.contains_key(reference.instance()) {
                    continue;
                }
                let Some(native) = super::label_ops::native_line(source, label) else {
                    continue;
                };
                let layer = native.layer;
                let mask = layer.row_mask(cell);
                let n = polyline::rows(layer, native.leaf);
                let mut by_key = HashMap::new();
                let mut rows = Vec::new();
                for (slots, key) in self::partitions(n, layer, mask.as_deref())? {
                    crate::operation::check()?;
                    if let Some(k) = &key {
                        by_key.insert(k.clone(), rows.len());
                    }
                    rows.push((slots, key));
                }
                partitions.0.insert(
                    native.leaf.id.clone(),
                    Partition {
                        rows,
                        by_key,
                        keyed: polyline::column(layer).is_some(),
                    },
                );
            }
        }
        Ok(partitions)
    }

    // Only a single retained route can alias a keyed selection. Anonymous
    // buckets count towards ambiguity, even if they produce no stroke.
    pub(super) fn single_key(&self, id: &InstanceId) -> Option<&GroupKey> {
        let [(_, key)] = self.0.get(id)?.rows.as_slice() else {
            return None;
        };
        key.as_ref()
    }

    pub(super) fn keys(&self, id: &InstanceId) -> Option<impl Iterator<Item = &GroupKey>> {
        Some(self.0.get(id)?.rows.iter().filter_map(|(_, k)| k.as_ref()))
    }
}

/// Coordinates depend on the current measurement's effective frame. Build
/// each leaf's source commands once, whether the label or the ink comes first.
pub(super) struct Sources<'a> {
    pub(super) partitions: &'a Partitions,
    paths: HashMap<InstanceId, OnceCell<Vec<Route>>>,
}

pub(super) struct Routes<'a> {
    partition: &'a Partition,
    routes: &'a [Route],
}

impl<'a> Routes<'a> {
    pub(super) fn projected(&self) -> bool {
        self.routes.first().is_some_and(|route| route.projected)
    }

    pub(super) fn keyed(&self) -> impl Iterator<Item = (&'a GroupKey, &'a Route)> {
        self.partition
            .rows
            .iter()
            .zip(self.routes)
            .filter_map(|((_, k), r)| Some((k.as_ref()?, r)))
    }

    pub(super) fn select(
        &self,
        key: Option<&GroupKey>,
        slot: LayerSlot,
        panel: &crate::layout::PanelPath,
    ) -> Result<(Option<&'a GroupKey>, &'a Route)> {
        let index = if let Some(key) = key {
            *self.partition.by_key.get(key).ok_or_else(|| {
                Error::Render(
                    format!(
                        "{slot:?} native polyline group {key:?} has no route in panel {panel:?}"
                    )
                    .into(),
                )
            })?
        } else {
            if self.routes.len() > 1 {
                return Err(Error::Render(format!("ambiguous {slot:?} native polyline: {} routes in panel {panel:?}; select an original group or repeat_groups", self.routes.len()).into()));
            }
            if self.routes.is_empty() || (self.partition.keyed && self.partition.by_key.is_empty())
            {
                return Err(Error::Render(
                    format!("{slot:?} native polyline has no addressable route in panel {panel:?}")
                        .into(),
                ));
            }
            0
        };
        let group = self.partition.rows[index].1.as_ref();
        self.routes[index]
            .guide()
            .map_err(|e| e.with_prefix(&format!("{slot:?} group {group:?} in panel {panel:?}")))?;
        Ok((group, &self.routes[index]))
    }
}

impl<'a> Sources<'a> {
    pub(super) fn new(partitions: &'a Partitions) -> Self {
        Self {
            partitions,
            paths: partitions
                .0
                .keys()
                .map(|id| (id.clone(), OnceCell::new()))
                .collect(),
        }
    }

    pub(super) fn routes(
        &self,
        el: &Element,
        layer: &AuthoredLayer,
        frame: &FrameContext<'_>,
        tf: &Transform2D,
    ) -> Result<Routes<'_>> {
        let partition =
            self.partitions.0.get(&el.id).ok_or_else(|| {
                Error::Render("missing native polyline carrier in this panel".into())
            })?;
        let slot = &self.paths[&el.id];
        if slot.get().is_none() {
            let routes = if let Some(template) = bound_connection(el) {
                let coords = connection_coordinates(layer, frame)?;
                let fit = ConnectionFit::new(frame, tf, layer.axis_order)?;
                let base = format!(
                    "native line {} connection",
                    layer.name.as_deref().unwrap_or("unnamed")
                );
                partition
                    .rows
                    .iter()
                    .map(|(rows, key)| {
                        let context = format!("{base} group {key:?}");
                        fit.route(rows.iter().copied(), &coords, template, &context)
                    })
                    .collect::<Result<Vec<_>>>()?
            } else {
                let coords = coordinates(el, Some(layer), frame);
                partition
                    .rows
                    .iter()
                    .map(|(rows, _)| Route::from_rows(rows.iter().map(|&i| (i, coords[i]))))
                    .collect::<Result<Vec<_>>>()?
            };
            slot.set(routes)
                .map_err(|_| Error::Render("duplicate native polyline preparation".into()))?;
        }
        Ok(Routes {
            partition,
            routes: slot.get().expect("prepared routes"),
        })
    }
}

fn bound_connection(el: &Element) -> Option<&ConnectionTemplate> {
    match &el.kind {
        ElementKind::Line {
            x: None,
            y: None,
            connection: Some(connection),
        } => Some(connection),
        _ => None,
    }
}

pub(super) fn visit(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    mask: Option<&[bool]>,
    frame: &FrameContext<'_>,
    tf: &Transform2D,
    mut draw: impl FnMut(&Route, usize, Option<GroupKey>) -> Result<()>,
) -> Result<()> {
    if let (Some(ctx), Some(layer)) = (scales, layer) {
        if ctx.lines.native.paths.contains_key(&el.id) {
            let routes = ctx.lines.native.routes(el, layer, frame, tf)?;
            for ((_, key), route) in routes.partition.rows.iter().zip(routes.routes) {
                crate::operation::check()?;
                if let Some(first) = route.first {
                    draw(route, first, key.clone())?;
                }
            }
            return Ok(());
        }
    }
    if let (Some(template), Some(layer)) = (bound_connection(el), layer) {
        let coords = connection_coordinates(layer, frame)?;
        let fit = ConnectionFit::new(frame, tf, layer.axis_order)?;
        let base = format!(
            "native line {} connection",
            layer.name.as_deref().unwrap_or("unnamed")
        );
        if polyline::column(layer).is_none() {
            let rows = (0..coords.len()).filter(|&i| mask.is_none_or(|m| m.get(i) == Some(&true)));
            let route = fit.route(rows, &coords, template, &base)?;
            if let Some(first) = route.first {
                draw(&route, first, None)?;
            }
        } else {
            for (indices, key) in partitions(coords.len(), layer, mask)? {
                crate::operation::check()?;
                let context = format!("{base} group {key:?}");
                let route = fit.route(indices.into_iter(), &coords, template, &context)?;
                if let Some(first) = route.first {
                    draw(&route, first, key)?;
                }
            }
        }
        return Ok(());
    }
    let coords = coordinates(el, layer, frame);
    if layer.is_none_or(|l| polyline::column(l).is_none()) {
        let route = Route::single(coords, mask)?;
        if let Some(first) = route.first {
            draw(&route, first, None)?;
        }
    } else {
        let layer = layer.expect("keyed line");
        for (indices, key) in partitions(coords.len(), layer, mask)? {
            let route = Route::from_rows(indices.into_iter().map(|i| (i, coords[i])))?;
            if let Some(first) = route.first {
                draw(&route, first, key)?;
            }
        }
    }
    Ok(())
}
