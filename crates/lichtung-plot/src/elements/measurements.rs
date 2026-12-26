//! Physical references are part of the declaration and travel with it when
//! moved or read back. Only data coordinates participate, independently per
//! axis. Bound columns retain the source of their observations.
use super::{
    AuthoredLayer, Element, ElementKind as Kind, GuideGeometry, GuideSpec, PathTextCarrier,
};
use crate::{
    coordinates::{AxisRef, DataClip, DataPosition, Transform2D},
    data::AxisValues,
    text::{
        position::{Coordinate, DataValue, Position},
        TextOrientation,
    },
    units::Unit,
    NumericValues, Result,
};

mod affine;
mod convert;
mod interval;
pub(crate) use convert::{AxisMeasurement, Plan};

pub(crate) type Pair = [Option<Unit>; 2];
pub(crate) type Relations = [Option<crate::units::Equivalency>; 2];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LayerReferences {
    pub(crate) clip: Pair,
    pub(crate) clip_relations: Relations,
    pub(crate) relations: Relations,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Coordinates {
    pub(crate) relations: Relations,
    pub(crate) start: Pair,
    pub(crate) end: Pair,
}

impl Coordinates {
    pub(crate) fn transpose(&mut self) {
        self.relations.swap(0, 1);
        self.start.swap(0, 1);
        self.end.swap(0, 1);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct References {
    pub(crate) geometry: Coordinates,
    pub(crate) at: Pair,
    pub(crate) at_relations: Relations,
    pub(crate) clip: Pair,
    pub(crate) clip_relations: Relations,
}

impl References {
    pub(crate) fn transpose(&mut self) {
        self.geometry.transpose();
        self.at.swap(0, 1);
        self.at_relations.swap(0, 1);
        self.clip_relations.swap(0, 1);
        self.clip.swap(0, 1);
    }
}

impl Element {
    pub(crate) fn has_physical_coordinates(&self) -> bool {
        self.references.is_some() || typed_units(&self.kind)
    }

    pub(super) fn with_units(mut self, start: Pair, end: Pair) -> Self {
        let geometry = Coordinates {
            start,
            end,
            ..Default::default()
        };
        if geometry != Coordinates::default() {
            self.references = Some(Box::new(References {
                geometry,
                ..Default::default()
            }));
        }
        self
    }

    /// Captured x and y units of an explicit `at` anchor, in that order.
    #[must_use]
    pub fn get_at_units(&self) -> [Option<&Unit>; 2] {
        [0, 1].map(|i| self.references.as_ref()?.at[i].as_ref())
    }

    /// Units for inline geometry, grouped by x and y. Each pair describes
    /// the first coordinate and the optional second coordinate or extent.
    #[must_use]
    pub fn get_geometry_units(&self) -> [[Option<&Unit>; 2]; 2] {
        if let Kind::Guide { guide } = &self.kind {
            return guide.get_geometry_units();
        }
        [0, 1].map(|i| {
            self.references.as_ref().map_or([None; 2], |r| {
                [r.geometry.start[i].as_ref(), r.geometry.end[i].as_ref()]
            })
        })
    }
}

impl GuideSpec {
    /// Original physical units for each axis, ordered by endpoint.
    #[must_use]
    pub fn get_geometry_units(&self) -> [[Option<&Unit>; 2]; 2] {
        [0, 1].map(|i| {
            [
                self.references.start[i].as_ref(),
                self.references.end[i].as_ref(),
            ]
        })
    }

    pub(crate) fn uses_end(&self) -> bool {
        if let GuideGeometry::Infinite {
            space: Some(super::LineSpace::Projected),
            definition,
            ..
        } = self.geometry
        {
            return matches!(definition, super::InfiniteLineSpec::Through(_));
        }
        matches!(
            self.geometry,
            GuideGeometry::XBand { .. }
                | GuideGeometry::YBand { .. }
                | GuideGeometry::Segment { .. }
                | GuideGeometry::Infinite { .. }
        )
    }
}

pub(crate) fn ordered(
    lower: f64,
    upper: f64,
    lo: Option<&Unit>,
    hi: Option<&Unit>,
) -> Result<bool> {
    if !lower.is_finite() || !upper.is_finite() {
        return Ok(false);
    }
    Ok(match (lo, hi) {
        (Some(a), Some(b)) => lower < b.converter_to(a)?.convert(upper)?,
        (None, None) => lower < upper,
        _ => true, // mixed bare and explicit: compare once both references are known
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Space {
    Data,
    Device,
    Secondary(crate::coordinates::AxisSide, usize),
    Floating,
}

type Frame = [Space; 2];
const LOCAL: Frame = [Space::Device; 2];

fn axis_space(axis: Option<&AxisRef>) -> Space {
    match axis {
        Some(AxisRef::Secondary { side, index }) => Space::Secondary(*side, *index),
        Some(AxisRef::Floating(_)) => Space::Floating,
        _ => Space::Data,
    }
}

impl Space {
    pub(super) fn matches(self, key: &AxisRef) -> bool {
        self == axis_space(Some(key))
    }

    fn source(self, host: &crate::builder::PlotDescription, i: usize) -> Option<&Unit> {
        match self {
            Self::Data => host.source_unit(i),
            Self::Secondary(side, index) => {
                host.authored_secondary_source(&AxisRef::secondary(side, index))
            }
            _ => None,
        }
    }
}

pub(super) fn frame(transform: &Transform2D, base: Frame) -> Frame {
    [0, 1].map(|i| {
        if ![transform.uses_data_x(), transform.uses_data_y()][i] {
            return Space::Device;
        }
        let mut tf = transform;
        let mut selected = base[i];
        loop {
            if let Some(axis) = [tf.get_x_axis(), tf.get_y_axis()][i] {
                selected = axis_space(Some(axis));
            }
            let Some((x, y)) = tf.blended_parts() else {
                return selected;
            };
            tf = [x, y][i];
        }
    })
}

pub(crate) fn inline(kind: &Kind) -> (bool, bool) {
    match kind {
        Kind::Rect { .. } | Kind::Segment { x0: Some(_), .. } | Kind::Curve { x0: Some(_), .. } => {
            (true, true)
        }
        Kind::Point { x: Some(_), .. }
        | Kind::Line { x: Some(_), .. }
        | Kind::Path { .. }
        | Kind::Arc { cx: Some(_), .. }
        | Kind::Polygon { .. }
        | Kind::Geometry { .. }
        | Kind::Ribbon { x: Some(_), .. }
        | Kind::PixelImage { .. } => (true, false),
        Kind::PathText { guide, .. } if matches!(guide.carrier, PathTextCarrier::Path(_)) => {
            (true, false)
        }
        _ => (false, false),
    }
}

// Panel annotations resolve their own data coordinates against the
// selected layer axes. Brackets use the element transform.
fn typed_frame(kind: &Kind, tf: Frame, base: Frame) -> Frame {
    if matches!(
        kind,
        Kind::Text {
            position: Some(_),
            ..
        }
    ) {
        base
    } else {
        tf
    }
}

fn typed<E>(
    kind: &mut Kind,
    mut visit: impl FnMut(usize, &mut crate::text::position::Number) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    if let Kind::Text {
        position: Some(position),
        ..
    } = kind
    {
        if let Position::Coordinates(x, y) = &mut position.0 {
            for (i, c) in [x, y].into_iter().enumerate() {
                if let Coordinate::Data(d) = &mut c.0 {
                    if let DataValue::Numeric(n) = &mut d.0 {
                        visit(i, n)?;
                    }
                }
            }
        }
    }
    let mut point = |p: &mut DataPosition| {
        for (i, c) in [&mut p.x, &mut p.y].into_iter().enumerate() {
            if let DataValue::Numeric(n) = &mut c.0 {
                visit(i, n)?;
            }
        }
        Ok(())
    };
    if let Kind::Bracket { spec } = kind {
        if let Some(pair) = &mut spec.endpoints {
            for p in pair {
                point(p)?;
            }
        }
    }
    if let Some(text) = kind.declared_text_mut() {
        if let Some(layout) = text.get_layout() {
            if let Some((a, b)) = layout
                .get_orientation()
                .and_then(TextOrientation::get_data_direction)
            {
                let (mut a, mut b) = (a.clone(), b.clone());
                point(&mut a)?;
                point(&mut b)?;
                text.edit_layout(
                    layout
                        .clone()
                        .orientation(TextOrientation::data_direction(a, b)),
                );
            }
        }
    }
    Ok(())
}

fn typed_units(kind: &Kind) -> bool {
    let measured =
        |p: &DataPosition| p.get_x().get_unit().is_some() || p.get_y().get_unit().is_some();
    if kind
        .declared_text()
        .and_then(crate::Text::get_layout)
        .and_then(crate::text::TextLayout::get_orientation)
        .and_then(TextOrientation::get_data_direction)
        .is_some_and(|(a, b)| measured(a) || measured(b))
    {
        return true;
    }
    match kind {
        Kind::Text {
            position: Some(position),
            ..
        } => match &position.0 {
            Position::Coordinates(x, y) => [x, y]
                .iter()
                .any(|c| matches!(&c.0,Coordinate::Data(d) if d.get_unit().is_some())),
            Position::Corner(_) => false,
        },
        Kind::Bracket { spec } => spec
            .endpoints
            .as_ref()
            .is_some_and(|pair| pair.iter().any(measured)),
        _ => false,
    }
}

fn inherit(value: &mut AxisValues, unit: Option<&Unit>) {
    if let (AxisValues::Numeric(v), Some(unit)) = (value, unit) {
        *v = v.with_default_unit(unit);
    }
}

impl AuthoredLayer {
    pub(super) fn base(&self) -> Frame {
        self.base_in([Space::Data; 2])
    }

    fn base_in(&self, defaults: Frame) -> Frame {
        let axes = [self.x_axis.as_ref(), self.y_axis.as_ref()];
        [0, 1].map(|i| axes[i].map_or(defaults[i], |key| axis_space(Some(key))))
    }

    pub(super) fn space(&self) -> Frame {
        self.space_in(self.base())
    }

    fn space_in(&self, base: Frame) -> Frame {
        let Some(tf) = &self.transform else {
            return base;
        };
        // Projection installs layer axes on the root transform; an explicit
        // component inside a blend still overrides the root.
        let mut axes = frame(tf, base);
        for (i, key) in [&self.x_axis, &self.y_axis].iter().enumerate() {
            if key.is_some() && axes[i] != Space::Device {
                axes[i] = tf
                    .blended_parts()
                    .map_or(base[i], |(x, y)| frame([x, y][i], base)[i]);
            }
        }
        axes
    }

    pub(crate) fn owns_observations(&self) -> bool {
        self.x.is_some()
            || self.y.is_some()
            || self.x0.is_some()
            || self.y0.is_some()
            || self.lower.is_some()
            || self.upper.is_some()
            || super::ops::authored_declarations(&self.elements)
                .any(|el| matches!(el.kind, Kind::Markers { .. }))
    }

    pub(crate) fn uses_axis(&self, side: usize, key: &AxisRef) -> Result<bool> {
        Ok(self.binding_frame()?[side].matches(key))
    }

    /// A shared layer column is converted once. Resolve its owner from
    /// consumers, ignoring independent inline geometry and marker prototypes.
    pub(super) fn binding_frame(&self) -> Result<Frame> {
        self.binding_frame_in(self.base())
    }

    fn binding_frame_in(&self, base: Frame) -> Result<Frame> {
        let root = self.space_in(base);
        if !self.owns_observations() {
            return Ok(root);
        }
        let mut owner = None;
        self.visit_frames(base, |el, tf| {
            let bound = match &el.kind {
                Kind::Point { x: None, .. }
                | Kind::Line { x: None, .. }
                | Kind::Arc { cx: None, .. }
                | Kind::Rects
                | Kind::Segment { x0: None, .. }
                | Kind::Curve { x0: None, .. }
                | Kind::Ribbon { x: None, .. }
                | Kind::Custom { .. } => true,
                Kind::Bracket { spec } => spec.endpoints.is_none(),
                Kind::Text { position: None, .. } => el.at.is_none(),
                kind => kind.layer_xy_guide(),
            };
            if bound && owner.replace(tf).is_some_and(|prior| prior != tf) {
                return Err(crate::Error::Data(
                    "a shared layer column cannot serve different coordinate axes".into(),
                ));
            }
            Ok(())
        })?;
        Ok(owner.unwrap_or(root))
    }

    fn visit_frames<'a>(
        &'a self,
        base: Frame,
        mut visit: impl FnMut(&'a Element, Frame) -> Result<()>,
    ) -> Result<()> {
        super::ops::visit_authored(
            &self.elements,
            (self.space_in(base), false),
            |el, (parent, local)| {
                let tf = el
                    .transform
                    .as_ref()
                    .map_or(if local { LOCAL } else { parent }, |t| frame(t, base));
                visit(el, tf)?;
                Ok(Some((tf, local || el.at.is_some())))
            },
        )
    }

    pub(crate) fn has_measurements(&self) -> bool {
        let unit = |v: &NumericValues| v.get_unit().is_some() || v.variable_units().is_some();
        self.coordinate_refs != LayerReferences::default()
            || [&self.x, &self.y, &self.x0, &self.x1, &self.y0, &self.y1]
                .into_iter()
                .flatten()
                .filter_map(AxisValues::as_numeric)
                .any(unit)
            || [
                &self.lower,
                &self.middle,
                &self.upper,
                &self.notch_lower,
                &self.notch_upper,
                &self.arc_radius,
                &self.arc_start,
                &self.arc_end,
            ]
            .into_iter()
            .flatten()
            .any(unit)
            || super::ops::authored_declarations(&self.elements).any(|el| {
                el.has_physical_coordinates()
                    || match &el.kind {
                        Kind::Guide { guide } => guide.references != Coordinates::default(),
                        Kind::Markers { x, y, .. } => [x, y]
                            .into_iter()
                            .filter_map(AxisValues::as_numeric)
                            .any(unit),
                        Kind::Crossbar { spec } => {
                            spec.x
                                .as_ref()
                                .and_then(AxisValues::as_numeric)
                                .is_some_and(unit)
                                || [
                                    &spec.lower,
                                    &spec.middle,
                                    &spec.upper,
                                    &spec.notch_lower,
                                    &spec.notch_upper,
                                ]
                                .into_iter()
                                .flatten()
                                .any(unit)
                        }
                        _ => false,
                    }
            })
    }

    /// Detached declarations keep the source in force when they left the host.
    /// While attached, bare columns must still follow edits to that source.
    pub(crate) fn freeze_sources(&mut self, host: &crate::builder::PlotDescription) {
        if self.stat.is_none() {
            self.freeze_columns(self.binding_sources(host));
        }
        let base = self.base();
        let space = self.space();
        Self::freeze_markers(&mut self.elements, space, base, host);
    }

    pub(super) fn freeze_columns(&mut self, source: [Option<&Unit>; 2]) {
        for (i, cols) in [
            [&mut self.x, &mut self.x0, &mut self.x1],
            [&mut self.y, &mut self.y0, &mut self.y1],
        ]
        .into_iter()
        .enumerate()
        {
            if source[i].is_some() {
                for col in cols.into_iter().flatten() {
                    inherit(col, source[i]);
                }
            }
        }
        if let Some(unit) = source[1] {
            for v in [&mut self.lower, &mut self.upper].into_iter().flatten() {
                *v = v.with_default_unit(unit);
            }
        }
    }

    fn freeze_markers(
        elements: &mut [Element],
        space: Frame,
        base: Frame,
        host: &crate::builder::PlotDescription,
    ) {
        walk(elements, space, base, |el, tf, _| {
            if let Kind::Markers { x, y, .. } = &mut el.kind {
                for (i, col) in [x, y].into_iter().enumerate() {
                    inherit(col, tf[i].source(host, i));
                }
            }
            Ok::<_, std::convert::Infallible>(())
        })
        .unwrap_or_else(|never| match never {});
    }

    pub(crate) fn freeze_element_sources(
        &self,
        element: &mut Element,
        host: &crate::builder::PlotDescription,
    ) {
        Self::freeze_markers(
            std::slice::from_mut(element),
            self.space(),
            self.base(),
            host,
        );
    }

    pub(crate) fn marker_sources<'a>(
        &self,
        host: &'a crate::builder::PlotDescription,
        columns: [&AxisValues; 2],
    ) -> [Option<&'a Unit>; 2] {
        let mut sources = [None; 2];
        if self
            .visit_frames(self.base(), |el, tf| {
                if let Kind::Markers { x, y, .. } = &el.kind {
                    if std::ptr::eq(x, columns[0]) && std::ptr::eq(y, columns[1]) {
                        sources = [0, 1].map(|i| tf[i].source(host, i));
                    }
                }
                Ok(())
            })
            .is_err()
        {
            return [None; 2];
        }
        sources
    }

    pub(crate) fn binding_sources<'a>(
        &self,
        host: &'a crate::builder::PlotDescription,
    ) -> [Option<&'a Unit>; 2] {
        let Ok(tf) = self.binding_frame() else {
            return [None; 2];
        };
        [0, 1].map(|i| tf[i].source(host, i))
    }

    pub(crate) fn capture_coordinates(&mut self, plan: &Plan<'_>) {
        self.capture_references(plan, true);
    }

    // A later policy edit can resolve a pending coordinate, but cannot
    // grant an already attached quantity a relation after that edit is cleared.
    pub(crate) fn capture_pending_coordinates(&mut self, plan: &Plan<'_>) {
        self.capture_references(plan, false);
    }

    fn capture_references(&mut self, plan: &Plan<'_>, installing: bool) {
        let base = self.base_in(plan.defaults());
        let space = self.space_in(base);
        if let Some(t) = &mut self.transform {
            if t.has_before() {
                for (i, axis) in space.into_iter().enumerate() {
                    if installing || t.before_units[i].is_none() {
                        self.coordinate_refs.relations[i] =
                            self.coordinate_refs.relations[i].or(plan.relation(i, axis));
                    }
                }
            }
            affine::capture(t, plan.references(space));
        }
        if let DataClip::Path { transform, .. } = &mut self.clip {
            let axes = transform.as_ref().map_or(space, |t| frame(t, base));
            if let Some(t) = transform {
                affine::capture(t, plan.references(axes));
            }
            for (i, axis) in axes.into_iter().enumerate() {
                if installing || self.coordinate_refs.clip[i].is_none() {
                    capture(&mut self.coordinate_refs.clip[i], plan.target(i, axis));
                    self.coordinate_refs.clip_relations[i] =
                        self.coordinate_refs.clip_relations[i].or(plan.relation(i, axis));
                }
            }
        }
        walk(&mut self.elements, space, base, |el, tf, base| {
            capture_element(el, tf, base, plan, installing)
        })
        .unwrap_or_else(|never| match never {});
    }
}

fn capture(slot: &mut Option<Unit>, reference: Option<&Unit>) {
    if slot.is_none() {
        *slot = reference.cloned();
    }
}

fn capture_element(
    el: &mut Element,
    tf: Frame,
    base: Frame,
    plan: &Plan<'_>,
    installing: bool,
) -> std::result::Result<(), std::convert::Infallible> {
    let at = el.at.as_ref().map_or(LOCAL, |(_, t)| frame(t, base));
    let clip = match &el.clip {
        Some(DataClip::Path { transform, .. }) => transform.as_ref().map_or(tf, |t| frame(t, base)),
        _ => LOCAL,
    };
    if let Some(t) = &mut el.transform {
        affine::capture(t, plan.references(tf));
    }
    if let Some((_, t)) = &mut el.at {
        affine::capture(t, plan.references(at));
    }
    if let Some(DataClip::Path {
        transform: Some(t), ..
    }) = &mut el.clip
    {
        affine::capture(t, plan.references(clip));
    }
    let (first, second) = inline(&el.kind);
    for i in 0..2 {
        for (space, is_at) in [(at[i], true), (clip[i], false)] {
            if let Some(unit) = plan.target(i, space) {
                let refs = el.references.get_or_insert_with(Default::default);
                let (slot, relations) = if is_at {
                    (&mut refs.at[i], &mut refs.at_relations)
                } else {
                    (&mut refs.clip[i], &mut refs.clip_relations)
                };
                if installing || slot.is_none() {
                    capture(slot, Some(unit));
                    relations[i] = relations[i].or(plan.relation(i, space));
                }
            }
        }
        let Some(unit) = plan.target(i, tf[i]) else {
            continue;
        };
        let relation = plan.relation(i, tf[i]);
        if first
            || el
                .transform
                .as_ref()
                .is_some_and(|t| t.before_units[i].is_some())
        {
            let refs = &mut el.references.get_or_insert_with(Default::default).geometry;
            if installing || refs.start[i].is_none() {
                refs.relations[i] = refs.relations[i].or(relation);
            }
            if first {
                capture(&mut refs.start[i], Some(unit));
                if second {
                    capture(&mut refs.end[i], Some(unit));
                }
            }
        }
        if let Kind::Guide { guide } = &mut el.kind {
            if guide.anchors(i == 0).is_some() {
                if installing || guide.references.start[i].is_none() {
                    guide.references.relations[i] = guide.references.relations[i].or(relation);
                }
                capture(&mut guide.references.start[i], Some(unit));
                if guide.uses_end() {
                    capture(&mut guide.references.end[i], Some(unit));
                }
            }
        }
    }
    let tf = typed_frame(&el.kind, tf, base);
    typed(&mut el.kind, |i, n| {
        if !installing && n.unit.is_some() {
            return Ok(());
        }
        capture(&mut n.unit, plan.target(i, tf[i]));
        if let Some(r) = plan.relation(i, tf[i]) {
            el.references
                .get_or_insert_with(Default::default)
                .geometry
                .relations[i]
                .get_or_insert(r);
        }
        Ok(())
    })
}

// A group placed at a scientific anchor has a local symbol below it.
// Marker prototypes are local by construction and are never traversed.
fn walk<E>(
    elements: &mut [Element],
    space: Frame,
    base: Frame,
    mut visit: impl FnMut(&mut Element, Frame, Frame) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    let mut stack = vec![(elements, space, false)];
    while let Some((siblings, parent, local)) = stack.pop() {
        let Some((el, rest)) = siblings.split_first_mut() else {
            continue;
        };
        if !rest.is_empty() {
            stack.push((rest, parent, local));
        }
        let tf = el
            .transform
            .as_ref()
            .map_or(if local { LOCAL } else { parent }, |tf| frame(tf, base));
        visit(el, tf, base)?;
        if let Kind::Group { children } = &mut el.kind {
            stack.push((children, tf, local || el.at.is_some()));
        }
    }
    Ok(())
}
