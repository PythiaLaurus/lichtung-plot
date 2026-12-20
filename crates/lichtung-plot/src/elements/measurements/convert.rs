//! Resolve physical coordinates on the operation's private copy.
use super::{
    frame, inline, typed, AuthoredLayer, AxisValues, Coordinates, DataClip, Element, Frame,
    GuideGeometry, GuideSpec, Kind, NumericValues, Pair, PathTextCarrier, References, Result,
    Space, Unit,
};
use crate::{
    elements::{Geometry2D, InfiniteLineSpec, LineSpace, Path2D, PixelData},
    text::layout::Finite,
    units::Converter,
    Error,
};

#[derive(Clone, Copy)]
pub(crate) struct Plan<'a> {
    pub(crate) relations: [Option<crate::units::Equivalency>; 2],
    pub(crate) training: Option<usize>,
    pub(crate) sources: [Option<&'a Unit>; 2],
    pub(crate) targets: [Option<&'a Unit>; 2],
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
        let mut value = shape.to_path2d();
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
        Self {
            relations: [0, 1].map(|i| captured[i].or(self.relations[i])),
            ..*self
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
        if self.training.is_some_and(|axis| axis != i) || space == Space::OtherAxis {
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
        let (from, to) = match (unit, self.targets[i]) {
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
        let relation = self.relations[i];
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
                if self.training.is_some_and(|side| side != i) {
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
            Kind::Point { x, y } | Kind::Line { x, y } => {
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
            Kind::Polygon { geometry: g } => geometry(&at, g)?,
            Kind::PixelImage { pixels: image } => pixels(&at, image)?,
            _ => {}
        }
        Ok(())
    }

    fn column(&self, space: Space, i: usize, v: &mut NumericValues) -> Result<()> {
        if space != Space::Data {
            return Ok(());
        }
        if let Some(target) = self.targets[i] {
            let source = v
                .get_unit()
                .or(self.sources[i])
                .or_else(|| v.variable_units().map(|_| target))
                .ok_or_else(|| Error::Data(format!("{} has no source unit", v.name()).into()))?;
            *v = v.convert_in(source, target, self.relations[i])?;
        } else if self.training.is_none()
            && (v.get_unit().is_some() || v.variable_units().is_some())
        {
            return Err(Error::Data(
                format!("{} has no receiving measurement axis", v.name()).into(),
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
            config.transform(transform, axes)?;
            *pt = pair(&config.mapping(axes, &refs.at, false)?, *pt)?;
        }
        if let Some(DataClip::Path { shape, transform }) = &mut el.clip {
            let axes = transform.as_ref().map_or(tf, |t| frame(t, base));
            if let Some(t) = transform {
                config.transform(t, axes)?;
            }
            geometry(&config.mapping(axes, &refs.clip, false)?, shape)?;
        }
        typed(&mut el.kind, |i, n| {
            let c = config.converter(i, base[i], n.unit.as_ref(), false)?;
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
                    if let AxisValues::Numeric(v) = col {
                        self.column(tf[i], i, v)?;
                    }
                }
            }
            kind if inline(kind).0 => config.inline(tf, &refs.geometry, kind)?,
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn apply(&self, layer: &mut AuthoredLayer) -> Result<()> {
        let config = self.configured(layer.coordinate_refs.relations);
        let tf = layer.space();
        let base = layer.base();
        if let Some(t) = &mut layer.transform {
            config.transform(t, tf)?;
        }
        if let DataClip::Path { shape, transform } = &mut layer.clip {
            let axes = transform.as_ref().map_or(tf, |t| frame(t, base));
            if let Some(t) = transform {
                config.transform(t, axes)?;
            }
            geometry(
                &config.mapping(axes, &layer.coordinate_refs.clip, false)?,
                shape,
            )?;
        }
        self.check_bound_curves(layer, tf)?;
        self.arc_columns(layer, tf)?;
        for (i, cols) in [
            [&mut layer.x, &mut layer.x0, &mut layer.x1],
            [&mut layer.y, &mut layer.y0, &mut layer.y1],
        ]
        .into_iter()
        .enumerate()
        {
            for col in cols.into_iter().flatten() {
                if let AxisValues::Numeric(v) = col {
                    self.column(tf[i], i, v)?;
                }
            }
        }
        let reversed = self.ribbon_reversed(layer, tf[1])?;
        for v in [&mut layer.lower, &mut layer.upper].into_iter().flatten() {
            self.column(tf[1], 1, v)?;
        }
        if reversed {
            std::mem::swap(&mut layer.lower, &mut layer.upper);
        }
        super::walk(&mut layer.elements, tf, base, |el, tf, base| {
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
