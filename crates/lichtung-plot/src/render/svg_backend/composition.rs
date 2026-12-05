//! Replay original closed native ranges and independently clipped placements.
//! The original serializer offsets remain the source of insertion order.

use super::*;
use crate::composition::{FrozenBase, FrozenComposition, FrozenPlacement};
use crate::layout::{Rect, RootSize};

impl FinalizedSvgOutput {
    pub(crate) fn from_composition(size: RootSize, plan: FrozenComposition) -> Result<Self, Error> {
        let mut count = CountBuffer::default();
        emit_composition(&mut count, size, &plan, false)?;
        let mut output = WriteBuffer::default();
        output
            .text
            .try_reserve_exact(count.len())
            .map_err(|error| Error::Render(format!("composite SVG reservation: {error}").into()))?;
        output.fixed = true;
        emit_composition(&mut output, size, &plan, false)?;
        if output.len() != count.len() {
            return Err(Error::Render(
                "composite SVG differs from counted tokens".into(),
            ));
        }
        Ok(Self {
            size,
            bytes: output.text.into_bytes(),
            outline_plan: SvgOutlinePlan::Composed(plan),
        })
    }
}

impl SvgOutlineSource {
    fn buffers(&self) -> [&str; 4] {
        [
            &self.root_surfaces,
            &self.panel_surfaces,
            &self.grid,
            &self.body,
        ]
    }

    fn emit_original_range<S: SvgSink>(
        &self,
        output: &mut S,
        buffer: usize,
        range: Range<usize>,
        viewport: Option<Rect>,
        outline: bool,
    ) -> Result<(), Error> {
        if range.is_empty() {
            return Ok(());
        }
        let source = self.buffers()[buffer];
        if source.get(range.clone()).is_none() {
            return Err(Error::Render(
                "closed native paint range does not match its frozen buffer".into(),
            ));
        }
        // Preserve the original root scope only when the outer viewport has
        // changed. At the same viewport no extra compositing group is needed.
        if let Some(viewport) = viewport {
            open_viewport(output, viewport);
        }
        if outline && buffer >= 2 {
            apply_replacements(
                source,
                if buffer == 2 {
                    ReplacementBuffer::Grid
                } else {
                    ReplacementBuffer::Body
                },
                &self.replacements,
                self.fonts.as_deref(),
                range,
                output,
            )?;
        } else {
            let _ = output.write_str(&source[range]);
        }
        if viewport.is_some() {
            let _ = output.write_str("</svg>\n");
        }
        output.check()
    }
}

fn open_viewport(output: &mut impl fmt::Write, frame: Rect) {
    let (x, y, w, h) = (frame.left(), frame.top(), frame.width(), frame.height());
    let _ = writeln!(output, "<svg x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" viewBox=\"{x} {y} {w} {h}\" overflow=\"hidden\">");
}

fn emit_item<S: SvgSink>(
    output: &mut S,
    item: &FrozenPlacement,
    index: usize,
    extent: Rect,
    outline: bool,
) -> Result<(), Error> {
    crate::operation::checkpoint()?;
    if item.clip != extent {
        open_viewport(output, item.clip);
    }
    let namespace = format!("__lichtung_composite_{index}_");
    emit_fixed_scoped(
        output,
        &item.content,
        &format!("{namespace}image"),
        &namespace,
        outline,
    )?;
    if item.clip != extent {
        let _ = output.write_str("</svg>\n");
    }
    output.check()
}

pub(super) fn emit_composition<S: SvgSink>(
    output: &mut S,
    size: RootSize,
    plan: &FrozenComposition,
    outline: bool,
) -> Result<(), Error> {
    emit_svg_header(output, size)
        .map_err(|_| Error::Render("composite SVG header emission failed".into()))?;
    let mut items =
        crate::data::source::collect_source(plan.placements.iter().enumerate().map(Ok))?;
    items.sort_by_key(|(_, item)| (item.cut.is_none(), item.cut));
    let native = match &plan.base {
        FrozenBase::Native(base) => {
            let source = base.scene().native_outline_source()?;
            if !source.gradient_defs.is_empty() || !source.clip_defs.is_empty() {
                let _ = output.write_str("<defs>\n");
                let _ = output.write_str(&source.gradient_defs);
                let _ = output.write_str(&source.clip_defs);
                let _ = output.write_str("</defs>\n");
            }
            Some(source)
        }
        FrozenBase::Image(_) => None,
    };
    let (x, y) = plan.origin();
    let _ = writeln!(output, "<g transform=\"translate({x} {y})\">");
    let mut items = items.into_iter().peekable();
    if let Some(source) = native {
        let viewport = (plan.original != plan.extent).then_some(plan.original);
        for (buffer, part) in source.buffers().into_iter().enumerate() {
            let mut cursor = 0;
            while let Some((index, item)) = items
                .peek()
                .filter(|(_, item)| item.cut.is_some_and(|cut| cut.buffer == buffer))
            {
                let cut = item.cut.expect("filtered closed position");
                source.emit_original_range(
                    output,
                    buffer,
                    cursor..cut.offset,
                    viewport,
                    outline,
                )?;
                emit_item(output, item, *index, plan.extent, outline)?;
                cursor = cut.offset;
                items.next();
            }
            source.emit_original_range(output, buffer, cursor..part.len(), viewport, outline)?;
        }
    } else if let FrozenBase::Image(base) = &plan.base {
        emit_fixed_scoped(
            output,
            base,
            "__lichtung_composite_base_image",
            "__lichtung_composite_base_",
            outline,
        )?;
    }
    for (index, item) in items {
        if item.cut.is_some() {
            return Err(Error::Render(
                "composite lost a closed native paint insertion position".into(),
            ));
        }
        emit_item(output, item, index, plan.extent, outline)?;
    }
    let _ = output.write_str("</g>\n</svg>\n");
    output.check()
}
