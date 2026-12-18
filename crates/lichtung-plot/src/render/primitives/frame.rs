//! Place the selected frame in the same top-down coordinates as its glyphs.
//! A single vector operand feeds replay, clipped ink and picking.

use super::CanonicalPoint;
use crate::{
    coordinates::Affine2D,
    elements::Path2D,
    layout::{text::frame::Measured, InkExtent, Rect},
    render::{
        ink::{self, geometry::ClipPath},
        vector::{CanonicalSvgPaint as Paint, CanonicalSvgStroke as Stroke, CanonicalVectorPath},
    },
    Result,
};

#[derive(Debug, PartialEq)]
pub(crate) struct PlacedFrame {
    path: Path2D,
    pub(crate) vector: CanonicalVectorPath,
}

impl Measured {
    pub(crate) fn ink(&self) -> Result<InkExtent> {
        frame_ink(
            &self.path,
            self.fill.is_some(),
            self.stroke.as_ref(),
            None,
            &[],
        )
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "anchor and reference are measured CSS quanta"
    )]
    pub(super) fn place(
        &self,
        center: CanonicalPoint,
        (sin, cos): (f64, f64),
        anchor: i64,
        reference: i64,
    ) -> Result<Box<PlacedFrame>> {
        let pivot = center.value();
        let x = anchor as f64 / 1024.;
        let y = reference as f64 / 1024.;
        let tf = Affine2D::matrix(
            cos,
            sin,
            -sin,
            cos,
            pivot.x - x * cos + y * sin,
            pivot.y - x * sin - y * cos,
        )?;
        let path = self.path.map_affine(|p| tf.apply(p));
        let mut vector = CanonicalVectorPath {
            svg_d: path.to_kurbo().to_svg(),
            fill_rule: path.get_fill_rule(),
            fill: self.fill.clone(),
            stroke: self.stroke.clone(),
        };
        let place_paint = |paint: &mut Paint| -> Result<()> {
            let bounds = self.bounds;
            if !paint.anchor(Some((
                bounds.left(),
                bounds.top(),
                bounds.left() + bounds.width(),
                bounds.top() + bounds.height(),
            )))? {
                return Ok(());
            }
            let transform = match paint {
                Paint::Solid(_) => return Ok(()),
                Paint::Linear { transform, .. }
                | Paint::Radial { transform, .. }
                | Paint::Hatch { transform, .. }
                | Paint::Tile { transform, .. } => transform,
            };
            *transform = Some(transform.unwrap_or_default().then(tf)?);
            Ok(())
        };
        if let Some(paint) = &mut vector.fill {
            place_paint(paint)?;
        }
        if let Some(stroke) = &mut vector.stroke {
            place_paint(&mut stroke.paint)?;
            if let Some(gap) = &mut stroke.gap_paint {
                place_paint(gap)?;
            }
        }
        Ok(Box::new(PlacedFrame { path, vector }))
    }
}

impl PlacedFrame {
    pub(crate) fn ink(&self, clip: Option<Rect>, masks: &[ClipPath]) -> Result<InkExtent> {
        let fill = self.vector.fill.is_some();
        let stroke = self.vector.stroke.as_ref();
        frame_ink(&self.path, fill, stroke, clip, masks)
    }
}

fn frame_ink(
    path: &Path2D,
    fill: bool,
    stroke: Option<&Stroke>,
    clip: Option<Rect>,
    masks: &[ClipPath],
) -> Result<InkExtent> {
    let masked = clip.filter(|_| !masks.is_empty());
    let mut result = match masked {
        Some(clip) => ink::frozen_path_masked(path, fill, None, clip, masks),
        None => ink::frozen_path(path, fill, None, clip),
    }?;
    let Some(stroke) = stroke else {
        return Ok(result);
    };
    stroke.visit_gap_pens(
        path,
        &mut crate::render::vector::GapStroke::default(),
        |pen| {
            let extent = match (pen.dasharray.as_deref(), masked) {
                (Some(array), Some(clip)) => {
                    ink::dashed_outline_masked(&path.to_kurbo(), pen, array, clip, masks)
                }
                (Some(array), None) => ink::dashed_outline_ink(&path.to_kurbo(), pen, array, clip),
                (None, Some(clip)) => ink::frozen_path_masked(path, false, Some(pen), clip, masks),
                (None, None) => ink::frozen_path(path, false, Some(pen), clip),
            }?;
            result = result.union(extent);
            Ok(())
        },
    )?;
    Ok(result)
}
