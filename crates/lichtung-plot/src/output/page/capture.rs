//! Retain the actual admitted operands at the final writer, including direct
//! fragment writers. Offsets are only used to merge closed composition cuts.
//! Counting reserves the four streams without duplicating operand payloads.

use crate::composition::PlacedContent;
use crate::render::coordinates::{CanonicalBox, CanonicalPoint, CanonicalRoundedBox};
use crate::render::primitives::{
    CanonicalFillStyle, CanonicalGradientFill, CanonicalLineStyle, CanonicalPlannedText,
    CanonicalScatter,
};
use crate::render::vector::{CanonicalInlineImage, CanonicalVectorPath};
use crate::style::{BlendMode, FillRule, Isolation};
use crate::{Color, Error, Result};

pub(crate) enum Command {
    Layer(String),
    Group(f64, BlendMode, Isolation),
    Transform([f64; 6]),
    Clip(CanonicalBox),
    PathClip(std::sync::Arc<crate::elements::Path2D>, FillRule),
    End,
    Surface(crate::layout::Rect, Color),
    Path(Box<CanonicalVectorPath>),
    Image(Box<CanonicalInlineImage>),
    Fixed(Box<PlacedContent>),
    Text(CanonicalPlannedText),
    Scatter(Box<CanonicalScatter>),
    Line(Vec<CanonicalPoint>, Box<CanonicalLineStyle>),
    Polygon(Vec<CanonicalPoint>, CanonicalFillStyle),
    Rounded(CanonicalRoundedBox),
    Gradient(Box<CanonicalGradientFill>),
    Bracket(Box<[CanonicalPoint; 4]>, Color, f64),
}

#[derive(Default)]
pub(crate) struct Commands {
    counts: [usize; 4],
    pub(in crate::output) buffers: [Vec<(usize, Command)>; 4],
}

impl Commands {
    pub(crate) fn prepare(
        mut self,
        stage: &mut crate::layout::kernel::FinalStage<'_>,
    ) -> Result<Self> {
        for (buffer, count) in self.buffers.iter_mut().zip(self.counts) {
            if count != 0 {
                stage.reserve_final(buffer, count, "publication commands")?;
            }
        }
        Ok(self)
    }

    pub(crate) fn record(
        &mut self,
        counting: bool,
        fixed: bool,
        index: usize,
        offset: usize,
        make: impl FnOnce() -> Command,
    ) -> Result<()> {
        if counting {
            self.counts[index] = self.counts[index]
                .checked_add(1)
                .ok_or_else(|| Error::Render("publication command count overflow".into()))?;
        } else {
            let buffer = &mut self.buffers[index];
            if fixed && buffer.len() >= self.counts[index] {
                return Err(Error::Render(
                    "publication exceeded reserved commands".into(),
                ));
            }
            buffer
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("publication commands: {e}").into()))?;
            buffer.push((offset, make()));
        }
        Ok(())
    }
}
