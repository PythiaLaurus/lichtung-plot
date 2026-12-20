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

pub(crate) struct Plan<'a> {
    pub(crate) training: Option<usize>,
    pub(crate) sources: [Option<&'a Unit>; 2],
    pub(crate) targets: [Option<&'a Unit>; 2],
}

type Mapping = [Option<Converter>; 2];

fn map(convert: Option<&Converter>, value: f64) -> Result<f64> {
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
    fn converter(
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
        let convert = if difference {
            from.difference()?.converter_to(&to.difference()?)
        } else {
            from.converter_to(to)
        };
        convert
            .map(Some)
            .map_err(|e| e.with_prefix(&format!("authored {axis} coordinate")))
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
            G::Horizontal { y } => *y = map(at[1].as_ref(), *y)?,
            G::Vertical { x } => *x = map(at[0].as_ref(), *x)?,
            G::XBand { lower, upper } | G::YBand { lower, upper } => {
                let i = band_side;
                if self.training.is_some_and(|side| side != i) {
                    return Ok(());
                }
                *lower = map(at[i].as_ref(), *lower)?;
                *upper = map(end()?[i].as_ref(), *upper)?;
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
                        *d = pair(&self.mapping(tf, &refs.end, true)?, *d)?;
                    }
                    InfiniteLineSpec::Slope(slope) => {
                        // Keep both components, avoiding a possibly overflowing ratio.
                        let diff = self.mapping(tf, &refs.end, true)?;
                        if diff.iter().any(Option::is_some) {
                            *definition = InfiniteLineSpec::Direction(pair(&diff, (1., *slope))?);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn inline(&self, tf: Frame, refs: &Coordinates, kind: &mut Kind) -> Result<()> {
        let at = self.mapping(tf, &refs.start, false)?;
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
                (*x, *y) = pair(&at, (*x, *y))?;
                (*width, *height) = pair(&self.mapping(tf, &refs.end, true)?, (*width, *height))?;
            }
            Kind::Ribbon { x, lower, upper } => {
                vector(at[0].as_ref(), x)?;
                vector(at[1].as_ref(), lower)?;
                vector(at[1].as_ref(), upper)?;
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
            *v = v.convert_measurements(source, target)?;
        }
        Ok(())
    }

    fn element(&self, el: &mut Element, tf: Frame, base: Frame) -> Result<()> {
        crate::operation::check()?;
        if let Some(t) = &mut el.transform {
            self.transform(t, tf)?;
        }
        let empty = References::default();
        let refs = el.references.as_deref().unwrap_or(&empty);
        if let Some((pt, transform)) = &mut el.at {
            let axes = frame(transform, base);
            self.transform(transform, axes)?;
            *pt = pair(&self.mapping(axes, &refs.at, false)?, *pt)?;
        }
        if let Some(DataClip::Path { shape, transform }) = &mut el.clip {
            let axes = transform.as_ref().map_or(tf, |t| frame(t, base));
            if let Some(t) = transform {
                self.transform(t, axes)?;
            }
            geometry(&self.mapping(axes, &refs.clip, false)?, shape)?;
        }
        typed(&mut el.kind, |i, n| {
            let c = self.converter(i, base[i], n.unit.as_ref(), false)?;
            if let Some(c) = c {
                n.value = Finite::new(c.convert(n.get())?)?;
                n.unit = Some(c.target().clone());
            }
            Ok::<_, Error>(())
        })?;
        match &mut el.kind {
            Kind::Guide { guide } => self.guide(tf, guide)?,
            Kind::Markers { x, y, .. } => {
                for (i, col) in [x, y].into_iter().enumerate() {
                    if let AxisValues::Numeric(v) = col {
                        self.column(tf[i], i, v)?;
                    }
                }
            }
            kind if inline(kind).0 => self.inline(tf, &refs.geometry, kind)?,
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn apply(&self, layer: &mut AuthoredLayer) -> Result<()> {
        let tf = layer.space();
        let base = layer.base();
        if let Some(t) = &mut layer.transform {
            self.transform(t, tf)?;
        }
        if let DataClip::Path { shape, transform } = &mut layer.clip {
            let axes = transform.as_ref().map_or(tf, |t| frame(t, base));
            if let Some(t) = transform {
                self.transform(t, axes)?;
            }
            geometry(&self.mapping(axes, &layer.clip_units, false)?, shape)?;
        }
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
        for v in [&mut layer.lower, &mut layer.upper].into_iter().flatten() {
            self.column(tf[1], 1, v)?;
        }
        if let Some(radius) = &mut layer.arc_radius {
            let units = [0, 1].map(|i| radius.get_unit().or(self.sources[i]).cloned());
            let diff = self.mapping(tf, &units, true)?;
            if self.training.is_none() {
                ensure_radius(&diff)?;
            }
            if let Some(c) = &diff[self.training.unwrap_or(0)] {
                *radius = radius.convert_measurements(c.source(), c.target())?;
            }
        }
        super::walk(&mut layer.elements, tf, base, |el, tf, base| {
            self.element(el, tf, base)
        })
    }
}

fn ensure_radius(diff: &Mapping) -> Result<()> {
    if map(diff[0].as_ref(), 1.)?.to_bits() != map(diff[1].as_ref(), 1.)?.to_bits() {
        return Err(Error::Data(
            "a circular arc needs equal x and y radius scaling".into(),
        ));
    }
    Ok(())
}
