//! Resolve physical coordinates on the operation's private copy.
use super::{
    frame, inline, typed, AuthoredLayer, AxisValues, Coordinates, DataClip, Element, Frame,
    GuideGeometry, GuideSpec, Kind, NumericValues, Pair, PathTextCarrier, References, Result,
    Space, Unit,
};
use crate::{
    coordinates::AxisRef,
    elements::{Geometry2D, InfiniteLineSpec, LineSpace, Path2D, PixelData},
    text::layout::Finite,
    units::{Converter, Equivalency},
    Error,
};

/// A physical axis can provide a coordinate without owning observations.
#[derive(Default)]
pub(crate) struct AxisMeasurement {
    pub(crate) source: Option<Unit>,
    pub(crate) target: Option<Unit>,
    pub(crate) relation: Option<Equivalency>,
    pub(crate) converted: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Plan<'a> {
    relations: super::Relations,
    captured: super::Relations,
    pub(super) training: Option<usize>,
    owner: Space,
    frozen: Option<Frame>,
    sources: [Option<&'a Unit>; 2],
    targets: [Option<&'a Unit>; 2],
    secondary: &'a [(AxisRef, AxisMeasurement)],
}

impl<'a> Plan<'a> {
    pub(crate) fn new(
        sources: [Option<&'a Unit>; 2],
        targets: [Option<&'a Unit>; 2],
        relations: super::Relations,
    ) -> Self {
        Self {
            sources,
            targets,
            relations,
            captured: [None; 2],
            training: None,
            owner: Space::Data,
            frozen: None,
            secondary: &[],
        }
    }

    pub(crate) fn with_secondary(mut self, axes: &'a [(AxisRef, AxisMeasurement)]) -> Self {
        self.secondary = axes;
        self
    }

    pub(crate) fn on_frozen_panel(mut self, defaults: [Option<&AxisRef>; 2]) -> Self {
        self.frozen = Some(defaults.map(super::axis_space));
        self
    }

    pub(super) fn defaults(&self) -> Frame {
        self.frozen.unwrap_or([Space::Data; 2])
    }

    pub(crate) fn training(mut self, side: usize, key: Option<&AxisRef>) -> Self {
        self.training = Some(side);
        self.owner = super::axis_space(key);
        self
    }

    pub(super) fn active(&self, i: usize, space: Space) -> bool {
        self.training
            .is_none_or(|side| side == i && space == self.owner)
    }

    fn secondary(&self, space: Space) -> Option<&'a AxisMeasurement> {
        let Space::Secondary(side, index) = space else {
            return None;
        };
        let key = AxisRef::secondary(side, index);
        self.secondary
            .iter()
            .find(|(axis, _)| *axis == key)
            .map(|(_, axis)| axis)
    }

    pub(super) fn source(&self, i: usize, space: Space) -> Option<&'a Unit> {
        if space == Space::Data {
            self.sources[i]
        } else {
            self.secondary(space)?.source.as_ref()
        }
    }

    pub(super) fn target(&self, i: usize, space: Space) -> Option<&'a Unit> {
        if !self.active(i, space) {
            return None;
        }
        if space == Space::Data {
            self.targets[i]
        } else {
            self.secondary(space)?.target.as_ref()
        }
    }

    pub(super) fn relation(&self, i: usize, space: Space) -> Option<Equivalency> {
        self.captured[i].or_else(|| {
            if space == Space::Data {
                self.relations[i]
            } else {
                self.secondary(space)?.relation
            }
        })
    }

    pub(super) fn references(&self, tf: Frame) -> [Option<&'a Unit>; 2] {
        [0, 1].map(|i| self.target(i, tf[i]))
    }
}

pub(super) type Mapping = [Option<Converter>; 2];

pub(super) fn map(convert: Option<&Converter>, value: f64) -> Result<f64> {
    match convert {
        Some(c) if value.is_finite() => c.convert(value),
        _ => Ok(value),
    }
}

pub(super) fn pair(mapping: &Mapping, point: (f64, f64)) -> Result<(f64, f64)> {
    Ok((
        map(mapping[0].as_ref(), point.0)?,
        map(mapping[1].as_ref(), point.1)?,
    ))
}

/// A directed difference can be zero or negative even when the
/// corresponding observation has a strictly positive physical domain.
/// These converters have already been compiled between difference units.
pub(super) fn displacement(mapping: &Mapping, (x, y): (f64, f64)) -> Result<(f64, f64)> {
    let component = |i: usize, v: f64| -> Result<f64> {
        if v == 0. {
            return Ok(v);
        }
        Ok(map(mapping[i].as_ref(), v.abs())?.copysign(v))
    };
    Ok((component(0, x)?, component(1, y)?))
}

fn vector(convert: Option<&Converter>, values: &mut Option<Vec<f64>>) -> Result<()> {
    if convert.is_some() {
        for value in values.iter_mut().flatten() {
            crate::operation::check()?;
            *value = map(convert, *value)?;
        }
    }
    Ok(())
}

fn path(mapping: &Mapping, path: &mut Path2D) -> Result<()> {
    if mapping.iter().any(Option::is_some) {
        if mapping.iter().flatten().any(|c| !c.is_affine()) {
            return Err(Error::Data(
                "path requires an affine coordinate conversion".into(),
            ));
        }
        *path = path.try_map_affine(|p| pair(mapping, p), |_| crate::operation::check())?;
    }
    Ok(())
}

fn geometry(mapping: &Mapping, shape: &mut Geometry2D) -> Result<()> {
    if mapping.iter().any(Option::is_some) {
        if let Geometry2D::Paths(items) = shape {
            for item in std::sync::Arc::make_mut(items) {
                crate::operation::check()?;
                path(mapping, item)?;
            }
            return Ok(());
        }
        if matches!(shape, Geometry2D::Polygons(_)) {
            if mapping.iter().flatten().any(|c| !c.is_affine()) {
                return Err(Error::Data(
                    "polygon requires an affine coordinate conversion".into(),
                ));
            }
            return shape.map_faces(|p| pair(mapping, p));
        }
        let mut value = shape.to_path2d()?;
        path(mapping, &mut value)?;
        *shape = Geometry2D::Path(value);
    }
    Ok(())
}

fn pixels(mapping: &Mapping, image: &mut PixelData) -> Result<()> {
    if mapping.iter().all(Option::is_none) {
        return Ok(());
    }
    if mapping.iter().flatten().any(|c| !c.is_affine()) {
        return Err(Error::Data(
            "a regular pixel grid requires affine coordinate conversion".into(),
        ));
    }
    let (x0, x1, y0, y1) = image.resolved_extent();
    let (x0, y0) = pair(mapping, (x0, y0))?;
    let (x1, y1) = pair(mapping, (x1, y1))?;
    if x0 >= x1 || y0 >= y1 {
        return Err(Error::Data(
            "physical pixel extent collapsed or reversed".into(),
        ));
    }
    match image {
        PixelData::Scalar { extent, .. }
        | PixelData::Rgba8 { extent, .. }
        | PixelData::Components { extent, .. } => *extent = Some((x0, x1, y0, y1)),
    }
    Ok(())
}

impl Plan<'_> {
    // Captured relations are local to configuration. Bound observations
    // always use the active relation of the receiving axis.
    fn configured(&self, captured: super::Relations) -> Self {
        // Relations captured on the donor cannot authorize conversion on
        // another panel. Only its own axis policy may do so.
        if self.frozen.is_some() {
            *self
        } else {
            Self { captured, ..*self }
        }
    }

    pub(super) fn converter(
        &self,
        i: usize,
        space: Space,
        unit: Option<&Unit>,
        difference: bool,
    ) -> Result<Option<Converter>> {
        let axis = ["x", "y"][i];
        if !self.active(i, space) {
            return Ok(None);
        }
        if space == Space::Device {
            if unit.is_some() {
                return Err(Error::Data(
                    format!("{axis} Quantity requires a data coordinate").into(),
                ));
            }
            return Ok(None);
        }
        let (from, to) = match (unit, self.target(i, space)) {
            (None, None) => return Ok(None),
            (None, Some(_)) => {
                return Err(Error::Data(format!(
                    "ambiguous {axis} coordinate; provide a Quantity or set a fixed {axis}_target_unit"
                ).into()));
            }
            (Some(_), None) => {
                return Err(Error::Data(
                    format!("{axis} coordinate has no measurement axis").into(),
                ));
            }
            (Some(a), Some(b)) => (a, b),
        };
        if from.same_representation(to) {
            return Ok(None);
        }
        let relation = self.relation(i, space);
        let convert = if difference {
            from.difference()?.converter_in(&to.difference()?, relation)
        } else {
            from.converter_in(to, relation)
        }
        .map_err(|e| e.with_prefix(&format!("authored {axis} coordinate")))?;
        if difference && !convert.is_affine() {
            return Err(Error::Data(
                format!("a constant {axis} difference requires an affine conversion").into(),
            ));
        }
        Ok(Some(convert))
    }

    pub(super) fn mapping(&self, tf: Frame, units: &Pair, delta: bool) -> Result<Mapping> {
        let get = |i: usize| self.converter(i, tf[i], units[i].as_ref(), delta);
        Ok([get(0)?, get(1)?])
    }

    fn guide(&self, tf: Frame, guide: &mut GuideSpec) -> Result<()> {
        use GuideGeometry as G;
        let band_side = usize::from(matches!(guide.geometry, G::YBand { .. }));
        let tf = [0, 1].map(|i| {
            if guide.anchors(i == 0).is_some() {
                tf[i]
            } else {
                Space::Device
            }
        });
        let refs = &guide.references;
        let at = self.mapping(tf, &refs.start, false)?;
        let end = || self.mapping(tf, &refs.end, false);
        match &mut guide.geometry {
            // Lengths are differences evaluated at the final projected anchor.
            G::ScaleBar { .. } => {}
            G::Horizontal { y } => *y = map(at[1].as_ref(), *y)?,
            G::Vertical { x } => *x = map(at[0].as_ref(), *x)?,
            G::XBand { lower, upper } | G::YBand { lower, upper } => {
                let i = band_side;
                if !self.active(i, tf[i]) {
                    return Ok(());
                }
                let to = end()?;
                let decreasing = at[i].as_ref().is_some_and(Converter::is_decreasing);
                if decreasing != to[i].as_ref().is_some_and(Converter::is_decreasing) {
                    return Err(Error::Data(
                        "guide band endpoints have different physical orientations".into(),
                    ));
                }
                *lower = map(at[i].as_ref(), *lower)?;
                *upper = map(to[i].as_ref(), *upper)?;
                if decreasing {
                    std::mem::swap(lower, upper);
                }
                if *lower >= *upper {
                    return Err(Error::Data(
                        "physical guide band requires lower < upper".into(),
                    ));
                }
            }
            G::Segment { start, end: stop } => {
                *start = pair(&at, *start)?;
                *stop = pair(&end()?, *stop)?;
            }
            G::Infinite {
                anchor,
                definition,
                space,
            } => {
                *anchor = pair(&at, *anchor)?;
                if *space == Some(LineSpace::Projected)
                    && !matches!(definition, InfiniteLineSpec::Through(_))
                {
                    if refs.end != [None, None] {
                        return Err(Error::Data(
                            "a projected direction cannot carry data units".into(),
                        ));
                    }
                    return Ok(());
                }
                match definition {
                    InfiniteLineSpec::Through(point) => {
                        *point = pair(&end()?, *point)?;
                        if self.training.is_none() && point == anchor {
                            return Err(Error::Data(
                                "guide line endpoints coincide after conversion".into(),
                            ));
                        }
                    }
                    InfiniteLineSpec::Direction(d) => {
                        *d = displacement(&self.mapping(tf, &refs.end, true)?, *d)?;
                    }
                    InfiniteLineSpec::Slope(slope) => {
                        // Keep both components, avoiding a possibly overflowing ratio.
                        let diff = self.mapping(tf, &refs.end, true)?;
                        if diff.iter().any(Option::is_some) {
                            *definition =
                                InfiniteLineSpec::Direction(displacement(&diff, (1., *slope))?);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn inline(&self, tf: Frame, refs: &Coordinates, kind: &mut Kind) -> Result<()> {
        let at = self.mapping(tf, &refs.start, false)?;
        if let Kind::Curve { shape, .. } = kind {
            if shape.get_space() == LineSpace::Data && self.training.is_none() {
                super::interval::check_curve([&at, &self.mapping(tf, &refs.end, false)?])?;
            }
        }
        match kind {
            Kind::Point { x, y } | Kind::Line { x, y, .. } => {
                vector(at[0].as_ref(), x)?;
                vector(at[1].as_ref(), y)?;
            }
            Kind::Segment { x0, y0, x1, y1 } | Kind::Curve { x0, y0, x1, y1, .. } => {
                let end = self.mapping(tf, &refs.end, false)?;
                vector(at[0].as_ref(), x0)?;
                vector(at[1].as_ref(), y0)?;
                vector(end[0].as_ref(), x1)?;
                vector(end[1].as_ref(), y1)?;
            }
            Kind::Rect {
                x,
                y,
                width,
                height,
            } => {
                for (i, (origin, span)) in [(x, width), (y, height)].into_iter().enumerate() {
                    self.extent(i, tf[i], at[i].as_ref(), refs.end[i].as_ref(), origin, span)?;
                }
            }
            Kind::Ribbon { x, lower, upper } => {
                vector(at[0].as_ref(), x)?;
                vector(at[1].as_ref(), lower)?;
                vector(at[1].as_ref(), upper)?;
                if at[1].as_ref().is_some_and(Converter::is_decreasing) {
                    std::mem::swap(lower, upper);
                }
            }
            Kind::Arc { cx, cy, radius, .. } => {
                vector(at[0].as_ref(), cx)?;
                vector(at[1].as_ref(), cy)?;
                let diff = self.mapping(tf, &refs.start, true)?;
                if self.training.is_none() {
                    ensure_radius(&diff)?;
                }
                vector(diff[self.training.unwrap_or(0)].as_ref(), radius)?;
            }
            Kind::Path { path: p } => path(&at, p)?,
            Kind::PathText { guide, .. } => {
                if let PathTextCarrier::Path(p) = &mut guide.carrier {
                    path(&at, p)?;
                }
            }
            Kind::Polygon { geometry: g } | Kind::Geometry { geometry: g } => geometry(&at, g)?,
            Kind::PixelImage { pixels: image } => pixels(&at, image)?,
            _ => {}
        }
        Ok(())
    }

    fn axis_column(&self, space: Space, i: usize, col: &mut AxisValues) -> Result<()> {
        if let AxisValues::Numeric(v) = col {
            self.column(space, i, v)?;
        } else if self.active(i, space) && self.secondary(space).is_some_and(|axis| axis.converted)
        {
            return Err(Error::Data(
                format!("converted axis {space:?} cannot own observations").into(),
            ));
        }
        Ok(())
    }

    fn column(&self, space: Space, i: usize, v: &mut NumericValues) -> Result<()> {
        if !self.active(i, space) {
            return Ok(());
        }
        if self.secondary(space).is_some_and(|axis| axis.converted) {
            return Err(Error::Data(
                format!(
                    "converted axis {space:?} cannot own observations from {}",
                    v.name()
                )
                .into(),
            ));
        }
        if let Some(target) = self.target(i, space) {
            let relation = self.relation(i, space);
            *v = match v.get_unit().or(self.source(i, space)) {
                Some(source) => v.convert_in(source, target, relation)?,
                None => match relation {
                    Some(r) => v.converted_with(target, r)?,
                    None => v.converted(target)?,
                },
            };
        } else if self.training.is_none()
            && (v.get_unit().is_some() || v.variable_units().is_some())
        {
            return Err(Error::Data(
                format!(
                    "{} requires a physical measurement axis ({space:?})",
                    v.name()
                )
                .into(),
            ));
        }
        Ok(())
    }

    fn element(&self, el: &mut Element, tf: Frame, base: Frame) -> Result<()> {
        crate::operation::check()?;
        let empty = References::default();
        let refs = el.references.as_deref().unwrap_or(&empty);
        let config = self.configured(refs.geometry.relations);
        if let Some(t) = &mut el.transform {
            config.transform(t, tf)?;
        }
        if let Some((pt, transform)) = &mut el.at {
            let axes = frame(transform, base);
            let config = self.configured(refs.at_relations);
            config.transform(transform, axes)?;
            *pt = pair(&config.mapping(axes, &refs.at, false)?, *pt)?;
        }
        if let Some(DataClip::Path { shape, transform }) = &mut el.clip {
            let config = self.configured(refs.clip_relations);
            let axes = transform.as_ref().map_or(tf, |t| frame(t, base));
            if let Some(t) = transform {
                config.transform(t, axes)?;
            }
            path(&config.mapping(axes, &refs.clip, false)?, shape)?;
        }
        let typed_axes = super::typed_frame(&el.kind, tf, base);
        typed(&mut el.kind, |i, n| {
            let c = config.converter(i, typed_axes[i], n.unit.as_ref(), false)?;
            if let Some(c) = c {
                n.value = Finite::new(c.convert(n.get())?)?;
                n.unit = Some(c.target().clone());
            }
            Ok::<_, Error>(())
        })?;
        match &mut el.kind {
            Kind::Guide { guide } => self
                .configured(guide.references.relations)
                .guide(tf, guide)?,
            Kind::Markers { x, y, .. } => {
                for (i, col) in [x, y].into_iter().enumerate() {
                    self.axis_column(tf[i], i, col)?;
                }
            }
            kind if inline(kind).0 => config.inline(tf, &refs.geometry, kind)?,
            _ => {}
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "authored layer conversion handles vertical and horizontal interval/crossbar axes"
    )]
    pub(crate) fn apply(&self, layer: &mut AuthoredLayer) -> Result<()> {
        let config = self.configured(layer.coordinate_refs.relations);
        let base = layer.base_in(self.defaults());
        let tf = layer.space_in(base);
        if let Some(t) = &mut layer.transform {
            config.transform(t, tf)?;
        }
        if let DataClip::Path { shape, transform } = &mut layer.clip {
            let config = self.configured(layer.coordinate_refs.clip_relations);
            let axes = transform.as_ref().map_or(tf, |t| frame(t, base));
            if let Some(t) = transform {
                config.transform(t, axes)?;
            }
            path(
                &config.mapping(axes, &layer.coordinate_refs.clip, false)?,
                shape,
            )?;
        }
        let binding = layer.binding_frame_in(base)?;
        self.check_bound_curves(layer, binding)?;
        self.arc_columns(layer, binding)?;
        if layer.has_connected_line() {
            for (i, col) in [layer.x.as_ref(), layer.y.as_ref()].into_iter().enumerate() {
                if let Some(AxisValues::Numeric(v)) = col {
                    if self.active(i, binding[i]) {
                        if let Some(target) = self.target(i, binding[i]) {
                            let source = v.get_unit().or(self.source(i, binding[i]));
                            if let Some(source) = source {
                                if !source.same_representation(target) {
                                    let conv = source
                                        .converter_in(target, self.relation(i, binding[i]))?;
                                    layer.connection_sources[i] = Some((v.clone(), conv));
                                }
                            }
                        }
                    }
                }
            }
        }
        let horizontal_crossbar_only =
            super::super::ops::authored_declarations(&layer.elements).any(|el| {
                matches!(
                    &el.kind,
                    Kind::Crossbar { spec }
                        if !spec.has_inline_data()
                            && spec.orientation == crate::coordinates::Orientation::Horizontal
                )
            }) && !super::super::ops::authored_declarations(&layer.elements).any(|el| {
                matches!(
                    &el.kind,
                    Kind::Point { x: None, .. }
                        | Kind::Line { x: None, .. }
                        | Kind::Ribbon { x: None, .. }
                        | Kind::Arc { cx: None, .. }
                        | Kind::Custom { .. }
                ) || matches!(
                    &el.kind,
                    Kind::Crossbar { spec }
                        if !spec.has_inline_data()
                            && spec.orientation == crate::coordinates::Orientation::Vertical
                )
            });
        if horizontal_crossbar_only {
            if let Some(col) = &mut layer.x {
                self.axis_column(binding[1], 1, col)?;
            }
            for col in [&mut layer.x0, &mut layer.x1].into_iter().flatten() {
                self.axis_column(binding[0], 0, col)?;
            }
            for col in [&mut layer.y, &mut layer.y0, &mut layer.y1]
                .into_iter()
                .flatten()
            {
                self.axis_column(binding[1], 1, col)?;
            }
            for v in [
                &mut layer.lower,
                &mut layer.middle,
                &mut layer.upper,
                &mut layer.notch_lower,
                &mut layer.notch_upper,
            ]
            .into_iter()
            .flatten()
            {
                self.column(binding[0], 0, v)?;
            }
        } else {
            for (i, cols) in [
                [&mut layer.x, &mut layer.x0, &mut layer.x1],
                [&mut layer.y, &mut layer.y0, &mut layer.y1],
            ]
            .into_iter()
            .enumerate()
            {
                for col in cols.into_iter().flatten() {
                    self.axis_column(binding[i], i, col)?;
                }
            }
            let reversed = self.ribbon_reversed(layer, binding[1])?;
            for v in [
                &mut layer.lower,
                &mut layer.middle,
                &mut layer.upper,
                &mut layer.notch_lower,
                &mut layer.notch_upper,
            ]
            .into_iter()
            .flatten()
            {
                self.column(binding[1], 1, v)?;
            }
            if reversed {
                std::mem::swap(&mut layer.lower, &mut layer.upper);
                std::mem::swap(&mut layer.notch_lower, &mut layer.notch_upper);
            }
        }
        super::walk(&mut layer.elements, tf, base, |el, tf, base| {
            if let Kind::Crossbar { spec } = &mut el.kind {
                let (pos_side, val_side) = match spec.orientation {
                    crate::coordinates::Orientation::Vertical => (0, 1),
                    crate::coordinates::Orientation::Horizontal => (1, 0),
                };
                if let Some(x) = &mut spec.x {
                    self.axis_column(tf[pos_side], pos_side, x)?;
                }
                for v in [
                    &mut spec.lower,
                    &mut spec.middle,
                    &mut spec.upper,
                    &mut spec.notch_lower,
                    &mut spec.notch_upper,
                ]
                .into_iter()
                .flatten()
                {
                    self.column(tf[val_side], val_side, v)?;
                }
            }
            self.element(el, tf, base)
        })
    }
}

pub(super) fn ensure_radius(diff: &Mapping) -> Result<()> {
    if map(diff[0].as_ref(), 1.)?.to_bits() != map(diff[1].as_ref(), 1.)?.to_bits() {
        return Err(Error::Data(
            "a circular arc needs equal x and y radius scaling".into(),
        ));
    }
    Ok(())
}
