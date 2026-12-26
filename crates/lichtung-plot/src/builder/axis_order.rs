//! Map producer coordinates to physical primary axes before training and layout.
//! A producer keeps its logical input, reducer, ordering and member identities.
//! Neither a projected pixel nor a text run is ever transposed.

use super::{description::AddedLayerContent, PlotDescription};
use crate::{
    coordinates::{Aspect, AxisRef, DataClip, Orientation, Transform2D},
    elements::{
        overlay::{infer_drawing_axis_kind, plot_axis_domain_kinds, AxisDomainKind},
        ElementKind,
    },
    layout::{AxisSide, Projection},
    plots::PlotKind,
    render::backend::Point2D,
    Error, Result,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AxisOrder {
    #[default]
    Direct,
    Transposed,
}

impl AxisOrder {
    fn transpose(&mut self) {
        *self = match self {
            Self::Direct => Self::Transposed,
            Self::Transposed => Self::Direct,
        };
    }

    /// Strip factories can exchange the axes of an XY or univariate
    /// producer. A continuous grouping axis still owns a family-specific
    /// orientation and is not an XY producer.
    pub(crate) fn supports_transposition(kind: PlotKind) -> bool {
        use crate::kind::Capability;
        kind != PlotKind::Marginal
            && !Capability::NativeScale.admits(kind)
            && Capability::NumericX.admits(kind)
            && Capability::NumericY.admits(kind)
    }

    /// The permutation is its own inverse (also maps physical windows back to a reducer).
    pub(crate) fn pair<T>(self, [a, b]: [T; 2]) -> [T; 2] {
        match self {
            Self::Direct => [a, b],
            Self::Transposed => [b, a],
        }
    }

    pub(crate) fn project(self, projection: &Projection, a: f64, b: f64) -> (f64, f64) {
        let [x, y] = self.pair([a, b]);
        projection.project(x, y)
    }

    pub(crate) fn span(
        self,
        logical: usize,
        start: &Point2D,
        end: &Point2D,
    ) -> (AxisSide, (f64, f64)) {
        self.pair([
            (AxisSide::Bottom, (start.x, end.x)),
            (AxisSide::Left, (start.y, end.y)),
        ])[logical]
    }
}

fn transpose_ref(axis: &mut AxisRef) -> Result<()> {
    *axis = match axis {
        AxisRef::X => AxisRef::Y,
        AxisRef::Y => AxisRef::X,
        _ => {
            return Err(Error::Data(
                "transposition requires primary axis references".into(),
            ))
        }
    };
    Ok(())
}

fn transpose_refs(x: &mut Option<AxisRef>, y: &mut Option<AxisRef>) -> Result<()> {
    for axis in x.iter_mut().chain(y.iter_mut()) {
        transpose_ref(axis)?;
    }
    std::mem::swap(x, y);
    Ok(())
}

impl PlotDescription {
    /// Resolve the factory's logical declarations exactly once, before applying
    /// physical panel edits. Scientific overlays are flattened at attachment.
    /// Return whether this acquisition actually exchanged the axes.
    pub(super) fn orient_measurement(&mut self, measurement: Orientation) -> Result<bool> {
        // Read the producer's logical value axis even for an already oriented
        // snapshot. Its physical axes and layers may already match the host.
        let logical_measurement = match self.kind() {
            PlotKind::Qq => Orientation::Vertical,
            PlotKind::Dotplot => self.payload.dotplot.orientation,
            PlotKind::Rugplot if !self.rug_side_spec().is_horizontal() => Orientation::Vertical,
            _ => Orientation::Horizontal,
        };
        let target = if logical_measurement == measurement {
            AxisOrder::Direct
        } else {
            AxisOrder::Transposed
        };
        if self.payload.axis_order == target {
            if target == AxisOrder::Transposed {
                self.validate_transposition()?;
            }
            return Ok(false);
        }
        self.transpose_primary()?;
        for entry in self.added_layers_mut() {
            match &mut entry.content {
                AddedLayerContent::Scientific(layer) => {
                    check_clip(layer.clip.as_ref())?;
                    transpose_refs(&mut layer.x_axis, &mut layer.y_axis)?;
                    layer.source.transpose_primary()?;
                }
                AddedLayerContent::Authored(layer) => transpose_layer(layer)?,
            }
        }
        Ok(true)
    }

    pub(crate) fn validate_transposition(&self) -> Result<()> {
        // Transpose the drawing's coordinates, including hidden dimensions.
        // An undeclared ruler says nothing about the type of the artwork.
        let kinds = if self.kind() == PlotKind::Drawing {
            [true, false].map(|horizontal| infer_drawing_axis_kind(self, horizontal))
        } else {
            plot_axis_domain_kinds(self)
        };
        if !AxisOrder::supports_transposition(self.kind())
            || !kinds
                .iter()
                .all(|kind| matches!(kind, AxisDomainKind::Numeric | AxisDomainKind::Any))
            || !self.coordinates_spec().is_cartesian()
            || !self.secondary_axes_spec().is_empty()
            || !self.floating_axes_spec().is_empty()
            || !self.payload.coordinate_grids.is_empty()
        {
            return Err(Error::Data(
                "transposition requires a Cartesian pair of numeric primary axes".into(),
            ));
        }
        Ok(())
    }

    fn transpose_primary(&mut self) -> Result<()> {
        self.validate_transposition()?;
        let p = self.payload_mut();
        p.axis_order.transpose();
        if let Aspect::Ratio(ratio) = p.aspect {
            p.aspect = Aspect::ratio(ratio.recip())?;
        }
        p.axes.swap(0, 1);
        p.text_layouts.ticks.swap(0, 1);
        std::mem::swap(&mut p.x_label, &mut p.y_label);
        for (_, axis, _) in &mut p.local_axis_overrides {
            transpose_ref(axis)?;
        }
        for axis in &mut p.drawing_axes {
            transpose_ref(axis)?;
        }
        Ok(())
    }
}

fn check_clip(clip: Option<&DataClip>) -> Result<()> {
    if matches!(clip, Some(DataClip::Path { .. })) {
        return Err(Error::Data("custom path clips cannot be transposed".into()));
    }
    Ok(())
}

fn check_transform(transform: Option<&Transform2D>) -> Result<()> {
    if transform.is_some_and(|t| *t != Transform2D::data()) {
        return Err(Error::Data(
            "transposed elements require primary data coordinates".into(),
        ));
    }
    Ok(())
}

fn transpose_layer(layer: &mut crate::elements::AuthoredLayer) -> Result<()> {
    use crate::{
        data::DataRole as R,
        text::position::{Coordinate, Position},
    };
    use std::mem::swap;
    check_clip(Some(&layer.clip))?;
    layer.axis_order.transpose();
    layer.coordinate_refs.clip.swap(0, 1);
    layer.coordinate_refs.clip_relations.swap(0, 1);
    layer.coordinate_refs.relations.swap(0, 1);
    check_transform(layer.transform.as_ref())?;
    for (x, y) in [(R::X, R::Y), (R::X0, R::Y0), (R::X1, R::Y1)] {
        let revisions = &mut layer.binding_revisions;
        let (a, b) = (revisions.remove(&x), revisions.remove(&y));
        if let Some(id) = a {
            revisions.insert(y, id);
        }
        if let Some(id) = b {
            revisions.insert(x, id);
        }
    }
    transpose_refs(&mut layer.x_axis, &mut layer.y_axis)?;
    swap(&mut layer.x, &mut layer.y);
    swap(&mut layer.x0, &mut layer.y0);
    swap(&mut layer.x1, &mut layer.y1);
    for element in &mut layer.elements {
        check_clip(element.clip.as_ref())?;
        if let Some(units) = &mut element.references {
            units.transpose();
        }
        if let Some(((x, y), transform)) = &mut element.at {
            check_transform(Some(transform))?;
            swap(x, y);
        }
        // A native rule or band spans the panel on its non-data axis.
        // Rebuild that blend from the exchanged geometry, never a custom one.
        if let ElementKind::Guide { guide } = &mut element.kind {
            if element.transform.as_ref() == Some(&guide.default_transform()) {
                guide.transpose_axes()?;
                element.transform = Some(guide.default_transform());
                continue;
            }
        }
        check_transform(element.transform.as_ref())?;
        match &mut element.kind {
            ElementKind::Point { x, y } | ElementKind::Line { x, y, .. } => swap(x, y),
            ElementKind::Bracket { spec } => {
                if let Some(pair) = &mut spec.endpoints {
                    for position in pair {
                        swap(&mut position.x, &mut position.y);
                    }
                }
            }
            ElementKind::Crossbar { spec } => {
                spec.orientation = match spec.orientation {
                    crate::coordinates::Orientation::Vertical => {
                        crate::coordinates::Orientation::Horizontal
                    }
                    crate::coordinates::Orientation::Horizontal => {
                        crate::coordinates::Orientation::Vertical
                    }
                };
            }
            ElementKind::Rects => {}
            ElementKind::Segment { x0, y0, x1, y1 } => {
                swap(x0, y0);
                swap(x1, y1);
            }
            ElementKind::Rect {
                x,
                y,
                width,
                height,
            } => {
                swap(x, y);
                swap(width, height);
            }
            ElementKind::Guide { guide } => guide.transpose_axes()?,
            ElementKind::Text { position, .. } => {
                if let Some(Position::Coordinates(x, y)) = position.as_deref_mut().map(|p| &mut p.0)
                {
                    if matches!(x.0, Coordinate::Data(_)) || matches!(y.0, Coordinate::Data(_)) {
                        swap(x, y);
                    }
                }
            }
            _ => {
                return Err(Error::Data(
                    "authored element lacks a numeric coordinate transposition".into(),
                ))
            }
        }
    }
    Ok(())
}
