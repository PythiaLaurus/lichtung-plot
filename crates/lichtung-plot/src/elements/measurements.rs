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
pub(crate) use convert::Plan;

pub(crate) type Pair = [Option<Unit>; 2];
pub(crate) type Relations = [Option<crate::units::Equivalency>; 2];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LayerReferences {
    pub(crate) clip: Pair,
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
    pub(crate) clip: Pair,
}

impl References {
    pub(crate) fn transpose(&mut self) {
        self.geometry.transpose();
        self.at.swap(0, 1);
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Space {
    Data,
    Device,
    OtherAxis,
}

type Frame = [Space; 2];
const LOCAL: Frame = [Space::Device; 2];

fn axis_space(axis: Option<&AxisRef>) -> Space {
    match axis {
        Some(AxisRef::Secondary { .. } | AxisRef::Floating(_)) => Space::OtherAxis,
        _ => Space::Data,
    }
}

fn frame(transform: &Transform2D, base: Frame) -> Frame {
    let mut axes = base;
    for (i, axis) in [transform.get_x_axis(), transform.get_y_axis()]
        .into_iter()
        .enumerate()
    {
        if axis.is_some() {
            axes[i] = axis_space(axis);
        }
    }
    if let Some((x, y)) = transform.blended_parts() {
        return [frame(x, axes)[0], frame(y, axes)[1]];
    }
    if !transform.uses_data_x() {
        axes[0] = Space::Device;
    }
    if !transform.uses_data_y() {
        axes[1] = Space::Device;
    }
    axes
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
        | Kind::Ribbon { x: Some(_), .. }
        | Kind::PixelImage { .. } => (true, false),
        Kind::PathText { guide, .. } if matches!(guide.carrier, PathTextCarrier::Path(_)) => {
            (true, false)
        }
        _ => (false, false),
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
    pub(crate) fn uses_primary_y(&self) -> bool {
        self.space()[1] == Space::Data
    }

    fn base(&self) -> Frame {
        [
            axis_space(self.x_axis.as_ref()),
            axis_space(self.y_axis.as_ref()),
        ]
    }
    fn space(&self) -> Frame {
        self.transform
            .as_ref()
            .map_or(self.base(), |tf| frame(tf, self.base()))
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
                &self.upper,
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
                        _ => false,
                    }
            })
    }

    /// Detached declarations keep the source in force when they left the host.
    /// While attached, bare columns must still follow edits to that source.
    pub(crate) fn freeze_sources(&mut self, host: &crate::builder::PlotDescription) {
        let source = [0, 1].map(|i| host.source_unit(i));
        if source == [None, None] {
            return;
        }
        let space = self.space();
        for (i, cols) in [
            [&mut self.x, &mut self.x0, &mut self.x1],
            [&mut self.y, &mut self.y0, &mut self.y1],
        ]
        .into_iter()
        .enumerate()
        {
            if space[i] == Space::Data {
                for col in cols.into_iter().flatten() {
                    inherit(col, source[i]);
                }
            }
        }
        if let Some(unit) = source[1].filter(|_| space[1] == Space::Data) {
            for v in [&mut self.lower, &mut self.upper].into_iter().flatten() {
                *v = v.with_default_unit(unit);
            }
        }
        let base = self.base();
        Self::freeze_markers(&mut self.elements, space, base, source);
    }

    fn freeze_markers(
        elements: &mut [Element],
        space: Frame,
        base: Frame,
        source: [Option<&Unit>; 2],
    ) {
        walk(elements, space, base, |el, tf, _| {
            if let Kind::Markers { x, y, .. } = &mut el.kind {
                for (i, col) in [x, y].into_iter().enumerate() {
                    if tf[i] == Space::Data {
                        inherit(col, source[i]);
                    }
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
        let source = [0, 1].map(|i| host.source_unit(i));
        if source != [None, None] {
            Self::freeze_markers(
                std::slice::from_mut(element),
                self.space(),
                self.base(),
                source,
            );
        }
    }

    /// A marker may override the frame of the layer containing it. Its
    /// single-marker role fallback must use that same frame on readback.
    pub(crate) fn marker_sources<'a>(
        &self,
        host: &'a crate::builder::PlotDescription,
        columns: [&AxisValues; 2],
    ) -> [Option<&'a Unit>; 2] {
        [0, 1].map(|i| {
            let source = host.source_unit(i)?;
            let mut primary = false;
            self.visit_axis_values(i == 0, &[AxisRef::X, AxisRef::Y][i], |v, _| {
                primary |= std::ptr::eq(v, columns[i]);
                Ok(())
            })
            .ok()?;
            primary.then_some(source)
        })
    }

    pub(crate) fn primary_sources<'a>(
        &self,
        host: &'a crate::builder::PlotDescription,
    ) -> [Option<&'a Unit>; 2] {
        let tf = self.space();
        [0, 1].map(|i| host.source_unit(i).filter(|_| tf[i] == Space::Data))
    }

    pub(crate) fn capture_coordinates(
        &mut self,
        reference: [Option<&Unit>; 2],
        relations: Relations,
    ) {
        if reference == [None, None] {
            return;
        }
        let space = self.space();
        let base = self.base();
        if let Some(t) = &mut self.transform {
            affine::capture(t, space, reference);
        }
        if let DataClip::Path { transform, .. } = &mut self.clip {
            let axes = transform.as_ref().map_or(space, |t| frame(t, base));
            if let Some(t) = transform {
                affine::capture(t, axes, reference);
            }
            for (i, axis) in axes.into_iter().enumerate() {
                if axis == Space::Data && self.coordinate_refs.clip[i].is_none() {
                    self.coordinate_refs.clip[i] = reference[i].cloned();
                }
            }
        }
        for (i, relation) in relations.into_iter().enumerate() {
            if self.coordinate_refs.clip[i].is_some()
                || self
                    .transform
                    .as_ref()
                    .is_some_and(|t| t.before_units[i].is_some())
            {
                self.coordinate_refs.relations[i] = self.coordinate_refs.relations[i].or(relation);
            }
        }
        walk(&mut self.elements, space, base, |el, tf, base| {
            capture_element(el, tf, base, reference, relations)
        })
        .unwrap_or_else(|never| match never {});
    }
}

fn capture_element(
    el: &mut Element,
    tf: Frame,
    base: Frame,
    reference: [Option<&Unit>; 2],
    relations: Relations,
) -> std::result::Result<(), std::convert::Infallible> {
    let capture = |slot: &mut Option<Unit>, i: usize| {
        if slot.is_none() {
            *slot = reference[i].cloned();
        }
    };
    let at = el.at.as_ref().map_or(LOCAL, |(_, t)| frame(t, base));
    let clip = match &el.clip {
        Some(DataClip::Path { transform, .. }) => transform.as_ref().map_or(tf, |t| frame(t, base)),
        _ => LOCAL,
    };
    if let Some(t) = &mut el.transform {
        affine::capture(t, tf, reference);
    }
    if let Some((_, t)) = &mut el.at {
        affine::capture(t, at, reference);
    }
    if let Some(DataClip::Path {
        transform: Some(t), ..
    }) = &mut el.clip
    {
        affine::capture(t, clip, reference);
    }
    let (first, second) = inline(&el.kind);
    for i in 0..2 {
        if at[i] == Space::Data && reference[i].is_some() {
            capture(
                &mut el.references.get_or_insert_with(Default::default).at[i],
                i,
            );
        }
        if clip[i] == Space::Data && reference[i].is_some() {
            capture(
                &mut el.references.get_or_insert_with(Default::default).clip[i],
                i,
            );
        }
        if let Some(r) = relations[i] {
            if (first && tf[i] == Space::Data)
                || at[i] == Space::Data
                || clip[i] == Space::Data
                || el
                    .transform
                    .as_ref()
                    .is_some_and(|t| t.before_units[i].is_some())
            {
                el.references
                    .get_or_insert_with(Default::default)
                    .geometry
                    .relations[i]
                    .get_or_insert(r);
            }
        }
        if tf[i] != Space::Data {
            continue;
        }
        if reference[i].is_none() {
            continue;
        }
        if first {
            let refs = &mut el.references.get_or_insert_with(Default::default).geometry;
            capture(&mut refs.start[i], i);
            if second {
                capture(&mut refs.end[i], i);
            }
        }
        if let Kind::Guide { guide } = &mut el.kind {
            if guide.anchors(i == 0).is_some() {
                guide.references.relations[i] = guide.references.relations[i].or(relations[i]);
                capture(&mut guide.references.start[i], i);
                if guide.uses_end() {
                    capture(&mut guide.references.end[i], i);
                }
            }
        }
    }
    typed(&mut el.kind, |i, n| {
        if base[i] == Space::Data {
            capture(&mut n.unit, i);
            if let Some(r) = relations[i] {
                el.references
                    .get_or_insert_with(Default::default)
                    .geometry
                    .relations[i]
                    .get_or_insert(r);
            }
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
