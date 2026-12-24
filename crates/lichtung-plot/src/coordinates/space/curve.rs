//! Continuous form of the separable CSS transform, before mark quantization.
//! Collapse affine portions on each side of the scales, never across them.

use super::{secondary::SecondaryProjection, Affine2D, CoordSpace, FrameContext, Transform2D};
use crate::coordinates::{AxisInterval, AxisRef, AxisScale, UnitTransform};
use crate::layout::AxisSide;
use crate::{Error, Result};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(crate) enum BranchInput {
    ScaleEdge(f64),
    BeforeInverse(f64),
}

pub(crate) struct CurveBranch {
    pub(crate) values: [BranchInput; 2],
    // Denominator signs proved on the original parameter interval.
    pub(crate) negative: [bool; 2],
}

pub(crate) struct CurveMap {
    pub(crate) before: Affine2D,
    pub(crate) scales: [AxisScale; 2],
    pub(crate) origins: [f64; 2],
    pub(crate) after: Affine2D,
    pub(crate) ranges: [Option<(f64, f64)>; 2],
    pub(crate) negative: [bool; 2],
    secondary: [Option<Rc<SecondaryProjection>>; 2],
}

impl CurveMap {
    pub(crate) fn gaps<'a>(&'a self, frame: &FrameContext<'a>) -> [&'a [AxisInterval]; 2] {
        std::array::from_fn(|i| {
            if let Some(SecondaryProjection::Independent { breaks, .. }) =
                self.secondary[i].as_deref()
            {
                return breaks.as_slice();
            }
            match frame.projection {
                Some(p) if self.ranges[i].is_some() => [p.x_breaks(), p.y_breaks()][i],
                _ => &[],
            }
        })
    }

    pub(crate) fn uses_secondary(&self) -> bool {
        self.secondary.iter().any(Option::is_some)
    }

    pub(crate) fn affine(&self) -> bool {
        self.scales.iter().all(AxisScale::is_linear)
            && !(0..2).any(|i| self.reciprocal(i).is_some())
    }

    pub(crate) fn reciprocal(&self, i: usize) -> Option<f64> {
        match self.secondary[i].as_deref()? {
            SecondaryProjection::Converted {
                transform: UnitTransform::Reciprocal { constant },
                ..
            } => Some(*constant),
            _ => None,
        }
    }

    // Keep the inverse distinct from the source matrix. In particular
    // (x - offset) / scale can be exactly zero where the rounded matrix
    // x * (1 / scale) - offset / scale is not.
    pub(crate) fn conversion(&self, i: usize) -> Option<(f64, f64)> {
        match self.secondary[i].as_deref()? {
            SecondaryProjection::Converted {
                transform: UnitTransform::Affine { scale, offset },
                ..
            } => Some((*scale, *offset)),
            _ => None,
        }
    }

    pub(crate) fn input(&self, i: usize, value: f64) -> Result<f64> {
        if let Some(SecondaryProjection::Converted { transform, .. }) = self.secondary[i].as_deref()
        {
            return transform
                .inverse(value)
                .map_err(|e| e.with_prefix(&format!("{} projection", ["x", "y"][i])));
        }
        Ok(value)
    }

    pub(crate) fn inputs(&self, p: (f64, f64)) -> Result<(f64, f64)> {
        let (x, y) = self.before.apply(p);
        Ok((self.input(0, x)?, self.input(1, y)?))
    }

    pub(crate) fn point(&self, p: (f64, f64)) -> Result<(f64, f64)> {
        let (x, y) = self.inputs(p)?;
        let scaled = (
            self.scales[0].forward(x)? - self.origins[0],
            self.scales[1].forward(y)? - self.origins[1],
        );
        let css = self.after.apply(scaled);
        if !css.0.is_finite() || !css.1.is_finite() {
            return Err(Error::Render("non-finite continuous CSS projection".into()));
        }
        Ok(css)
    }
}

fn compose(chain: &[Affine2D]) -> Result<Affine2D> {
    chain
        .iter()
        .copied()
        .try_fold(Affine2D::identity(), Affine2D::then)
}

// Blend children are separable by construction. Select only the requested
// row, including that child's own source and CSS transforms.
fn blend(x: Affine2D, y: Affine2D) -> Result<Affine2D> {
    let [a, _, _, _, tx, _] = x.coeffs();
    let [_, _, _, d, _, ty] = y.coeffs();
    Affine2D::matrix(a, 0., 0., d, tx, ty)
}

struct Component {
    before: Affine2D,
    scale: AxisScale,
    origin: f64,
    after: Affine2D,
    range: Option<(f64, f64)>,
    secondary: Option<Rc<SecondaryProjection>>,
}

// Only maps outside the certified model may use the pre-existing
// point-callback renderer. A failed bound on a supported map is an error.
enum MapError {
    Unsupported(Error),
    Failed(Error),
}

impl From<Error> for MapError {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

type MapResult<T> = std::result::Result<T, MapError>;

impl Transform2D {
    pub(crate) fn ink_map(&self, frame: &FrameContext<'_>) -> Result<Option<CurveMap>> {
        match self.build_curve_map(frame, None) {
            Ok(map) => Ok(Some(map)),
            Err(MapError::Unsupported(_)) => Ok(None),
            Err(MapError::Failed(error)) => Err(error),
        }
    }

    pub(crate) fn curve_map(
        &self,
        frame: &FrameContext<'_>,
        branch: Option<CurveBranch>,
    ) -> Result<CurveMap> {
        self.build_curve_map(frame, branch).map_err(|e| match e {
            MapError::Unsupported(error) | MapError::Failed(error) => error,
        })
    }

    fn build_curve_map(
        &self,
        frame: &FrameContext<'_>,
        branch: Option<CurveBranch>,
    ) -> MapResult<CurveMap> {
        let x = self.component(frame, false, branch.as_ref().map(|p| p.values[0]), None)?;
        let y = self.component(frame, true, branch.as_ref().map(|p| p.values[1]), None)?;
        let mut after = blend(x.after, y.after)?.then(compose(&self.after)?)?;
        if frame.local_shift != (0.0, 0.0) {
            after = after.then(Affine2D::translate(
                frame.local_shift.0,
                frame.local_shift.1,
            )?)?;
        }
        Ok(CurveMap {
            before: compose(&self.before)?.then(blend(x.before, y.before)?)?,
            scales: [x.scale, y.scale],
            origins: [x.origin, y.origin],
            after,
            ranges: [x.range, y.range],
            negative: branch.map_or([false; 2], |p| p.negative),
            secondary: [x.secondary, y.secondary],
        })
    }

    fn component(
        &self,
        frame: &FrameContext<'_>,
        vertical: bool,
        branch: Option<BranchInput>,
        inherited: Option<&AxisRef>,
    ) -> MapResult<Component> {
        let i = usize::from(vertical);
        // Match resolve_css_x/y: a blend child can explicitly replace
        // the binding supplied by the enclosing transform.
        let frame_default = if vertical {
            frame.default_y_axis
        } else {
            frame.default_x_axis
        };
        let axis = [self.get_x_axis(), self.get_y_axis()][i]
            .or(inherited)
            .or(frame_default);
        if let Some((x, y)) = self.blended_parts() {
            let child = [x, y][i];
            let mut c = child.component(frame, vertical, branch, axis)?;
            c.before = compose(&child.before)?.then(c.before)?;
            c.after = c.after.then(compose(&child.after)?)?;
            return Ok(c);
        }
        let left = [frame.panel_left, frame.panel_top][i];
        let size = [frame.panel_width, frame.panel_height][i];
        let (start, slope) = match self.base_space().expect("unblended component") {
            CoordSpace::Data => return data_component(frame, vertical, branch, axis),
            CoordSpace::Panel if vertical => (left + size, -size),
            CoordSpace::Panel => (left, size),
            CoordSpace::Figure if vertical => (frame.figure_height, -frame.figure_height),
            CoordSpace::Figure => (0., frame.figure_width),
            CoordSpace::PanelPx => (left, 1.),
            CoordSpace::FigurePx => (0., 1.),
            CoordSpace::Local => ([frame.local_origin.0, frame.local_origin.1][i], 1.),
        };
        Ok(Component {
            before: Affine2D::identity(),
            scale: AxisScale::Linear,
            origin: 0.,
            after: Affine2D::matrix(slope, 0., 0., slope, start, start)?,
            range: None,
            secondary: None,
        })
    }
}

fn binding(
    frame: &FrameContext<'_>,
    vertical: bool,
    axis: Option<&AxisRef>,
) -> MapResult<Option<Rc<SecondaryProjection>>> {
    let i = usize::from(vertical);
    let name = ["x", "y"][i];
    let error = |why: &str| Error::Render(format!("cannot bound {name} projection: {why}").into());

    let mut secondary = None;
    match axis {
        None => (),
        Some(AxisRef::X) if !vertical => (),
        Some(AxisRef::Y) if vertical => (),
        Some(id @ AxisRef::Secondary { side, index }) => {
            if side.is_horizontal() == vertical {
                return Err(error(&format!(
                    "secondary axis {side:?}[{index}] has wrong orientation"
                ))
                .into());
            }
            let resolve = frame
                .secondary
                .ok_or_else(|| error("missing secondary axis frame"))?;
            let binding =
                resolve(id, !vertical).map_err(|e| e.with_prefix(&format!("{name} projection")))?;
            if let SecondaryProjection::Converted {
                transform: UnitTransform::Function(_) | UnitTransform::Measured(_),
                ..
            } = binding.as_ref()
            {
                return Err(MapError::Unsupported(error(&format!(
                    "secondary axis {side:?}[{index}] Function inverse has no derivative bounds"
                ))));
            }
            secondary = Some(binding);
        }
        Some(other) => return Err(error(&format!("invalid axis binding {other:?}")).into()),
    }

    Ok(secondary)
}

fn data_component(
    frame: &FrameContext<'_>,
    vertical: bool,
    branch: Option<BranchInput>,
    axis: Option<&AxisRef>,
) -> MapResult<Component> {
    let i = usize::from(vertical);
    let name = ["x", "y"][i];
    let error = |why: &str| Error::Render(format!("cannot bound {name} projection: {why}").into());

    let (scale, range);
    let p = frame
        .projection
        .ok_or_else(|| error("missing scientific frame"))?;
    if p.has_custom_coordinates() {
        return Err(MapError::Unsupported(error("joint coordinates")));
    }
    let secondary = binding(frame, vertical, axis)?;
    let (scaled_range, reversed, pieces) = match secondary.as_deref() {
        Some(SecondaryProjection::Independent {
            scale: own,
            range: window,
            reversed,
            map,
            ..
        }) => {
            if matches!(own, AxisScale::Function(_)) {
                return Err(MapError::Unsupported(error(&format!(
                    "{axis:?} custom scale has no derivative bounds"
                ))));
            }
            scale = own.clone();
            range = Some(*window);
            (
                scale.validate_range(*window, "independent secondary axis")?,
                *reversed,
                map.as_ref(),
            )
        }
        // Converted coordinates use primary branches. Tick spacing is not
        // a second scale.
        Some(SecondaryProjection::Converted { .. }) | None => {
            if p.has_slot_remap(i) {
                return Err(MapError::Unsupported(error("piecewise category remap")));
            }
            let mapping = p.axis_mapping([AxisSide::Bottom, AxisSide::Left][i]);
            if matches!(mapping.scale, AxisScale::Function(_)) {
                return Err(MapError::Unsupported(error(
                    "custom scale has no derivative bounds",
                )));
            }
            scale = mapping.scale.clone();
            range = Some([p.x_range(), p.y_range()][i]);
            (
                mapping.scaled_range,
                [p.x_reversed(), p.y_reversed()][i],
                mapping.map,
            )
        }
    };
    let ((lo, hi), (start, end)) = if let (Some(map), Some(input)) = (pieces, branch) {
        // Only a broken axis needs an interior value. Inverting an
        // unselected pole tail before viewport clipping can overflow.
        let value = match (input, secondary.as_deref()) {
            (
                BranchInput::BeforeInverse(u),
                Some(SecondaryProjection::Converted { transform, .. }),
            ) => transform
                .inverse(u)
                .map_err(|e| e.with_prefix(&format!("{name} projection")))?,
            (BranchInput::BeforeInverse(x) | BranchInput::ScaleEdge(x), _) => x,
        };
        map.piece_at(scale.forward(value)?)
            .ok_or_else(|| error("cannot resolve continuous break branch"))?
    } else {
        (scaled_range, (0., 1.))
    };
    let origin = lo;
    let (x0, x1, y0, y1) = p.pixel_box();
    let (a, b) = [
        (x0, x1),
        (frame.figure_height - y0, frame.figure_height - y1),
    ][i];
    let (a, b) = if reversed { (b, a) } else { (a, b) };
    if !(hi - lo).is_finite() || hi <= lo {
        return Err(error("unrepresentable scale span").into());
    }
    let slope = (b - a) * (end - start) / (hi - lo);
    let start = a + start * (b - a);

    Ok(Component {
        before: Affine2D::identity(),
        scale,
        origin,
        after: Affine2D::matrix(slope, 0., 0., slope, start, start)?,
        range,
        secondary,
    })
}
