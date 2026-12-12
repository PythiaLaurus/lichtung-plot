//! Fixed graphics use the same pen, object shifts and final rounding as glyphs.
//! Keep the captured view, viewport and support separate from the logical box.
use super::{Result, TextInkBounds, TextPlanError, TextRun, Q};
use crate::composition::PreparedImage;
use crate::layout::{
    kernel::{ceil_spatial_quanta as ceil, nearest_spatial_quanta as nearest},
    InkExtent, Rect,
};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Graphic {
    pub(crate) declaration: TextRun,
    pub(crate) content: PreparedImage,
    pub(super) advance: Q,
    pub(super) ascent: i64,
    pub(super) descent: i64,
    viewport: TextInkBounds,
    pub(super) support: Option<TextInkBounds>,
    pub(crate) unknown: bool,
}

impl PartialEq for Graphic {
    fn eq(&self, other: &Self) -> bool {
        self.declaration == other.declaration
            && self.support == other.support
            && self.unknown == other.unknown
    }
}
impl Eq for Graphic {}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Image {
    pub(crate) graphic: Arc<Graphic>,
    pub(crate) before_run: usize,
    pub(crate) reading: usize,
    pub(crate) viewport: TextInkBounds,
    pub(crate) support: Option<TextInkBounds>,
}

fn shifted(b: TextInkBounds, x: i64, y: i64) -> Result<TextInkBounds> {
    let overflow = || TextPlanError::Arithmetic("inline image position");
    Ok(TextInkBounds {
        left: b.left.checked_add(x).ok_or_else(overflow)?,
        right: b.right.checked_add(x).ok_or_else(overflow)?,
        top: b.top.checked_add(y).ok_or_else(overflow)?,
        bottom: b.bottom.checked_add(y).ok_or_else(overflow)?,
    })
}

impl Graphic {
    pub(super) fn prepare(run: &TextRun, value: &crate::FormulaBox) -> Result<Arc<Self>> {
        let rect = value.viewport();
        let width = nearest(rect.width())?;
        let height = nearest(rect.height())?;
        let pixels = |q| crate::render::coordinates::CanonicalCoordinate::from_quanta(q).value();
        let frame = Rect::new(0., 0., pixels(width), pixels(height))?;
        let content = PreparedImage::new(value.asset(), frame)?;
        let ink = content.exact_ink(frame)?;
        let x = nearest(rect.left())?;
        let y = nearest(-rect.top())?;
        let viewport = shifted(
            TextInkBounds {
                left: 0,
                right: width,
                top: 0,
                bottom: -height,
            },
            x,
            y,
        )?;
        let support = match ink {
            InkExtent::Empty => None,
            InkExtent::Bounds(b) => Some(shifted(
                TextInkBounds {
                    left: -ceil(-b.left())?,
                    right: ceil(b.left() + b.width())?,
                    top: ceil(-b.top())?,
                    bottom: -ceil(b.top() + b.height())?,
                },
                x,
                y,
            )?),
            // A preserve-only foreign SVG may not have a provable outline.
            // Reserve space without reporting this envelope as measured ink.
            InkExtent::Unknown => Some(viewport),
        };
        Ok(Arc::new(Self {
            declaration: run.clone(),
            content,
            advance: super::super::number(value.advance())?.multiply(&Q::Small(1024, 1))?,
            ascent: nearest(value.ascent())?,
            descent: nearest(value.descent())?,
            viewport,
            support,
            unknown: ink == InkExtent::Unknown,
        }))
    }

    pub(super) fn place(
        self: &Arc<Self>,
        pen: &Q,
        y: i64,
        reading: usize,
        before_run: usize,
    ) -> Result<Image> {
        let x = pen.nearest_even_i64("formula pen")?;
        Ok(Image {
            graphic: self.clone(),
            before_run,
            reading,
            viewport: shifted(self.viewport, x, y)?,
            support: self.support.map(|b| shifted(b, x, y)).transpose()?,
        })
    }
}
