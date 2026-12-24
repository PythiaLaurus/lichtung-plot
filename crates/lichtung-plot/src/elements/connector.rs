//! A layout connector has two independent targets and no source rows.
use super::{CurveShape, Element, ElementKind, LineSpace, Path2D};
use crate::{layout::PlacePoint, Error, Result};
use kurbo::{ParamCurve, ParamCurveArclen, PathSeg};

/// Original layout targets and shaping parameters. Stroke and arrow directives
/// belong to the containing [`Element`] just as they do on an open path.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectorSpec {
    /// First target, before shrinking.
    pub start: PlacePoint,
    /// Last target, before shrinking.
    pub end: PlacePoint,
    /// Arc length removed at the start, in CSS pixels.
    pub shrink_start_px: f64,
    /// Arc length removed at the end, in CSS pixels.
    pub shrink_end_px: f64,
    /// Projected curvature, or `None` for a straight line.
    pub curve: Option<CurveShape>,
    // Populated on the per-render copy only. Never attached to the owner.
    pub(crate) resolved: Option<Path2D>,
}

impl Element {
    /// Connect two targets in a common layout's CSS frame.
    ///
    /// `start` and `end` each accept [`PlacePoint`] or a finite `(f64, f64)` CSS-pixel
    /// coordinate pair (converted via [`PlacePoint::xy`]).
    pub fn connector(
        start: impl TryInto<PlacePoint, Error: Into<Error>>,
        end: impl TryInto<PlacePoint, Error: Into<Error>>,
    ) -> Result<Self> {
        let start = start.try_into().map_err(Into::into)?;
        let end = end.try_into().map_err(Into::into)?;
        Ok(Self::new(ElementKind::Connector {
            spec: Box::new(ConnectorSpec {
                start,
                end,
                shrink_start_px: 0.,
                shrink_end_px: 0.,
                curve: None,
                resolved: None,
            }),
        }))
    }

    /// Borrow the original dual-target declaration.
    #[must_use]
    pub fn get_connector(&self) -> Option<&ConnectorSpec> {
        match &self.kind {
            ElementKind::Connector { spec } => Some(spec),
            _ => None,
        }
    }

    fn connector_mut(&mut self) -> Result<&mut ConnectorSpec> {
        match &mut self.kind {
            ElementKind::Connector { spec } => Ok(spec),
            _ => Err(Error::Data(
                "expected an Element::connector declaration".into(),
            )),
        }
    }

    /// Replace both original targets while keeping the shape and paint.
    ///
    /// `start` and `end` each accept [`PlacePoint`] or a finite `(f64, f64)` CSS-pixel
    /// coordinate pair (converted via [`PlacePoint::xy`]).
    pub fn with_endpoints(
        mut self,
        start: impl TryInto<PlacePoint, Error: Into<Error>>,
        end: impl TryInto<PlacePoint, Error: Into<Error>>,
    ) -> Result<Self> {
        let start = start.try_into().map_err(Into::into)?;
        let end = end.try_into().map_err(Into::into)?;
        let spec = self.connector_mut()?;
        spec.start = start;
        spec.end = end;
        Ok(self)
    }

    /// Trim the final path by two nonnegative CSS arc lengths.
    pub fn shrink_px(mut self, start: f64, end: f64) -> Result<Self> {
        let spec = self.connector_mut()?;
        if ![start, end].into_iter().all(|v| v.is_finite() && v >= 0.) {
            return Err(Error::Data(
                "connector shrink lengths must be finite and nonnegative".into(),
            ));
        }
        spec.shrink_start_px = start;
        spec.shrink_end_px = end;
        Ok(self)
    }

    /// Shape a connector in projected space. The endpoints need not share axes.
    pub fn with_curve(mut self, curve: CurveShape) -> Result<Self> {
        let spec = self.connector_mut()?;
        if curve.get_space() != LineSpace::Projected {
            return Err(Error::Data(
                "connector curvature requires LineSpace::Projected".into(),
            ));
        }
        spec.curve = Some(curve);
        Ok(self)
    }

    pub(crate) fn validate_connector(&self) -> Result<&ConnectorSpec> {
        let spec = self
            .get_connector()
            .ok_or_else(|| Error::Data("expected an Element::connector declaration".into()))?;
        if self.at.is_some()
            || self.anchor.is_some()
            || self.transform.is_some()
            || self.offset.is_some()
            || self.viewport.is_some()
            || self.rotation.is_some()
            || self.range_effect.is_some()
            || matches!(self.fill, crate::style::StyleOverride::Set(_))
            || !crate::orchestrator::elements_draw::element_local_fields_valid(self)
        {
            return Err(Error::Data("a connector requires local stroke paint and two independent PlacePoint targets; set offsets on the endpoints".into()));
        }
        Ok(spec)
    }

    pub(crate) fn resolve_connector(
        &mut self,
        resolve: impl Fn(&PlacePoint) -> Result<(f64, f64)>,
    ) -> Result<()> {
        let spec = self.connector_mut()?;
        let endpoint = |name: &str, point: &PlacePoint| {
            resolve(point).map_err(|e| e.with_prefix(&format!("connector {name} {point:?}")))
        };
        let a = endpoint("start", &spec.start)?;
        let b = endpoint("end", &spec.end)?;
        spec.resolved = Some(spec.path(a, b).map_err(|e| {
            e.with_prefix(&format!(
                "connector {:?} at {a:?} -> {:?} at {b:?}",
                spec.start, spec.end
            ))
        })?);
        Ok(())
    }
}

impl ConnectorSpec {
    pub(crate) fn check_paths(
        &self,
        check: impl Fn(&crate::layout::PanelPath, bool) -> Result<()>,
    ) -> Result<()> {
        for (name, point) in [("start", &self.start), ("end", &self.end)] {
            let mut result = Ok(());
            point.visit_panel_paths(&mut |path| {
                if result.is_ok() {
                    result = check(path, point.projected_target().is_some());
                }
            });
            result.map_err(|e| e.with_prefix(&format!("connector {name} {point:?}")))?;
        }
        Ok(())
    }

    fn path(&self, a: (f64, f64), b: (f64, f64)) -> Result<Path2D> {
        Self::projected_path(a, b, self.curve, self.shrink_start_px, self.shrink_end_px)
    }

    /// Common geometry once both layout-owned targets have been projected.
    pub(crate) fn projected_path(
        a: (f64, f64),
        b: (f64, f64),
        curve: Option<CurveShape>,
        start: f64,
        end: f64,
    ) -> Result<Path2D> {
        const ACCURACY: f64 = 1e-9;
        let path = match curve {
            Some(shape) => shape.screen_path(a, b)?,
            None => Path2D::from_points([a, b], false)?,
        };
        let total = path.arc_length();
        if !total.is_finite() || start + end >= total {
            return Err(Error::Data(
                format!("arc length {total} is insufficient for shrink ({start}, {end})").into(),
            ));
        }
        if start == 0. && end == 0. {
            return Ok(path);
        }
        // Cut the original quadratic spans directly. Neither the public sample
        // points nor the chord give the correct tip position or tangent.
        let stop = total - end;
        let mut cursor = 0.;
        let mut trimmed = Path2D::new();
        for segment in path.to_kurbo().segments() {
            crate::operation::check()?;
            let length = segment.arclen(ACCURACY);
            let next = cursor + length;
            if start < next && stop > cursor && length > 0. {
                let t0 = if start <= cursor {
                    0.
                } else {
                    segment.inv_arclen(start - cursor, ACCURACY)
                };
                let t1 = if stop >= next {
                    1.
                } else {
                    segment.inv_arclen(stop - cursor, ACCURACY)
                };
                let piece = segment.subsegment(t0..t1);
                if trimmed.is_empty() {
                    let p = piece.start();
                    trimmed = trimmed.move_to(p.x, p.y)?;
                }
                trimmed = match piece {
                    PathSeg::Line(line) => trimmed.line_to(line.p1.x, line.p1.y)?,
                    PathSeg::Quad(q) => trimmed.quad_to(q.p1.x, q.p1.y, q.p2.x, q.p2.y)?,
                    PathSeg::Cubic(_) => unreachable!("CurveShape emits only quadratic spans"),
                };
            }
            cursor = next;
            if cursor >= stop {
                break;
            }
        }
        if trimmed.is_empty() || trimmed.arc_length() <= 0. {
            return Err(Error::Data(
                "connector has no representable length after shrink".into(),
            ));
        }
        Ok(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::PathCommand;

    #[test]
    fn shrink_cuts_the_quadratic_at_arc_distance_and_keeps_its_tangent() -> Result<()> {
        // Q(t) = (100t, 100(t²-t)). Integral of speed from 0 to 1/2.
        let half = 25. * (2_f64.sqrt() + 1_f64.asinh());
        let link = Element::connector(PlacePoint::xy(0., 0.)?, PlacePoint::xy(100., 0.)?)?
            .with_curve(CurveShape::new(1., 90., 1)?)?
            .shrink_px(half, 8.)?;
        let path = link.get_connector().unwrap().path((0., 0.), (100., 0.))?;
        let [PathCommand::MoveTo(x, y), PathCommand::QuadTo(cx, cy, ..)] = path.commands() else {
            panic!("the retained span must still be quadratic")
        };
        assert!((x - 50.).abs() < 1e-7 && (y + 25.).abs() < 1e-7);
        assert!(cx > x && (cy - y).abs() < 1e-7);
        assert!((path.arc_length() - (half - 8.)).abs() < 1e-7);
        Ok(())
    }
}
