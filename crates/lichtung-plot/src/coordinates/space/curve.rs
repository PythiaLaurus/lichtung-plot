//! Continuous form of the separable CSS transform, before mark quantization.
//! Collapse affine portions on each side of the scales, never across them.

use super::{Affine2D, CoordSpace, FrameContext, Transform2D};
use crate::coordinates::{AxisRef, AxisScale};
use crate::layout::AxisSide;
use crate::{Error, Result};

pub(crate) struct CurveMap {
    pub(crate) before: Affine2D,
    pub(crate) scales: [AxisScale; 2],
    pub(crate) origins: [f64; 2],
    pub(crate) after: Affine2D,
}

impl CurveMap {
    pub(crate) fn affine(&self) -> bool {
        self.scales.iter().all(AxisScale::is_linear)
    }

    pub(crate) fn point(&self, p: (f64, f64)) -> Result<(f64, f64)> {
        let (x, y) = self.before.apply(p);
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
}

impl Transform2D {
    pub(crate) fn curve_map(
        &self,
        frame: &FrameContext<'_>,
        branch: Option<[f64; 2]>,
    ) -> Result<CurveMap> {
        let x = self.component(frame, false, branch.map(|p| p[0]))?;
        let y = self.component(frame, true, branch.map(|p| p[1]))?;
        Ok(CurveMap {
            before: compose(&self.before)?.then(blend(x.before, y.before)?)?,
            scales: [x.scale, y.scale],
            origins: [x.origin, y.origin],
            after: blend(x.after, y.after)?.then(compose(&self.after)?)?,
        })
    }

    fn component(
        &self,
        frame: &FrameContext<'_>,
        vertical: bool,
        branch: Option<f64>,
    ) -> Result<Component> {
        let i = usize::from(vertical);
        let name = ["x", "y"][i];
        let error =
            |why: &str| Error::Render(format!("cannot bound {name} projection: {why}").into());
        let data = [self.uses_data_x(), self.uses_data_y()][i];
        let primary = if vertical {
            matches!(self.get_y_axis(), None | Some(AxisRef::Y))
        } else {
            matches!(self.get_x_axis(), None | Some(AxisRef::X))
        };
        if data && !primary {
            return Err(error("secondary axis"));
        }
        if let Some((x, y)) = self.blended_parts() {
            let child = [x, y][i];
            let mut c = child.component(frame, vertical, branch)?;
            c.before = compose(&child.before)?.then(c.before)?;
            c.after = c.after.then(compose(&child.after)?)?;
            return Ok(c);
        }
        let left = [frame.panel_left, frame.panel_top][i];
        let size = [frame.panel_width, frame.panel_height][i];
        let mut scale = AxisScale::Linear;
        let mut origin = 0.;
        let (start, slope) = match self.base_space().expect("unblended component") {
            CoordSpace::Data => {
                let p = frame
                    .projection
                    .ok_or_else(|| error("missing scientific frame"))?;
                if p.has_custom_coordinates() {
                    return Err(error("joint coordinates"));
                }
                if p.has_slot_remap(i) {
                    return Err(error("piecewise category remap"));
                }
                let mapping = p.axis_mapping([AxisSide::Bottom, AxisSide::Left][i]);
                if matches!(mapping.scale, AxisScale::Function(_)) {
                    return Err(error("custom scale has no derivative bounds"));
                }
                scale = mapping.scale.clone();
                let ((lo, hi), (start, end)) =
                    if let (Some(map), Some(value)) = (mapping.map, branch) {
                        map.piece_at(scale.forward(value)?)
                            .ok_or_else(|| error("cannot resolve continuous break branch"))?
                    } else {
                        (mapping.scaled_range, (0., 1.))
                    };
                origin = lo;
                let (x0, x1, y0, y1) = p.pixel_box();
                let (a, b) = [
                    (x0, x1),
                    (frame.figure_height - y0, frame.figure_height - y1),
                ][i];
                let (a, b) = if [p.x_reversed(), p.y_reversed()][i] {
                    (b, a)
                } else {
                    (a, b)
                };
                if !(hi - lo).is_finite() || hi <= lo {
                    return Err(error("unrepresentable scale span"));
                }
                (a + start * (b - a), (b - a) * (end - start) / (hi - lo))
            }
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
            scale,
            origin,
            after: Affine2D::matrix(slope, 0., 0., slope, start, start)?,
        })
    }
}
