//! Replay original closed native ranges and independently clipped placements.
//! The original serializer offsets remain the source of insertion order.

use super::*;
use crate::composition::{FrozenBase, FrozenComposition, FrozenPlacement};
use crate::layout::{Rect, RootSize};

impl FinalizedSvgOutput {
    pub(crate) fn from_composition(size: RootSize, plan: FrozenComposition) -> Result<Self, Error> {
        let mut count = CountBuffer::default();
        emit_composition(&mut count, size, &plan, ReplayPolicy::new(false))?;
        let mut output = WriteBuffer::default();
        output
            .text
            .try_reserve_exact(count.len())
            .map_err(|error| Error::Render(format!("composite SVG reservation: {error}").into()))?;
        output.fixed = true;
        emit_composition(&mut output, size, &plan, ReplayPolicy::new(false))?;
        if output.len() != count.len() {
            return Err(Error::Render(
                "composite SVG differs from counted tokens".into(),
            ));
        }
        Ok(Self {
            size,
            bytes: output.text.into_bytes().into(),
            outline_plan: SvgOutlinePlan::Composed(plan),
        })
    }
}

impl SvgOutlineSource {
    /// Alpha-only replay between two actual cuts of an already sealed base.
    pub(crate) fn closed_outline(
        &self,
        size: RootSize,
        range: Range<(usize, usize)>,
    ) -> Result<String, Error> {
        // Pick coordinates are already CSS pixels. Physical publication units
        // must not introduce another root conversion in each alpha fragment.
        let (width, height) = size.dimensions()?;
        let doc = self.document_str()?;
        let mut output = WriteBuffer::default();
        emit_svg_header(&mut output, RootSize::new(width, height))
            .map_err(|_| Error::Render("closed range SVG header emission failed".into()))?;
        let _ = output.write_str("<defs>\n");
        let _ = output.write_str(self.gradient_defs(doc));
        let _ = output.write_str(self.clip_defs(doc));
        let _ = output.write_str("</defs>\n");
        for (buffer, part) in self.buffers(doc).into_iter().enumerate() {
            if buffer < range.start.0 || buffer > range.end.0 {
                continue;
            }
            let start = if buffer == range.start.0 {
                range.start.1
            } else {
                0
            };
            let end = if buffer == range.end.0 {
                range.end.1
            } else {
                part.len()
            };
            self.emit_original_range(
                &mut output,
                doc,
                buffer,
                start..end,
                None,
                ReplayPolicy::new(true),
            )?;
        }
        let _ = output.write_str("</svg>\n");
        output.check()?;
        Ok(output.text)
    }

    pub(super) fn emit_original_range<S: SvgSink>(
        &self,
        output: &mut S,
        doc: &str,
        buffer: usize,
        range: Range<usize>,
        viewport: Option<Rect>,
        policy: ReplayPolicy<'_>,
    ) -> Result<(), Error> {
        if range.is_empty() || (!policy.paper && buffer < 2) {
            return Ok(());
        }
        let source = self.buffers(doc)[buffer];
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
        let mut cursor = range.start;
        for batch in policy.exclude.iter().filter(|batch| {
            batch.buffer == buffer && batch.range.start < range.end && batch.range.end > range.start
        }) {
            if batch.range.start < cursor || batch.range.end > range.end {
                return Err(Error::Render(
                    "excluded paint batch is not a closed range of this replay".into(),
                ));
            }
            self.emit_part(output, source, buffer, cursor..batch.range.start, policy)?;
            cursor = batch.range.end;
        }
        self.emit_part(output, source, buffer, cursor..range.end, policy)?;
        if viewport.is_some() {
            let _ = output.write_str("</svg>\n");
        }
        output.check()
    }

    fn emit_part<S: SvgSink>(
        &self,
        output: &mut S,
        source: &str,
        buffer: usize,
        range: Range<usize>,
        policy: ReplayPolicy<'_>,
    ) -> Result<(), Error> {
        if buffer >= 2
            && (policy.outline
                || !policy.paper
                || policy.sampling.is_some()
                || policy.ids.is_some())
        {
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
                policy,
            )?;
        } else {
            let _ = output.write_str(&source[range]);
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
    policy: ReplayPolicy<'_>,
) -> Result<(), Error> {
    crate::operation::checkpoint()?;
    let Some(clip) = item.clip() else {
        return Ok(());
    };
    if clip != extent {
        open_viewport(output, clip);
    }
    let namespace = format!("__lichtung_composite_{index}_");
    emit_fixed_scoped(
        output,
        &item.content,
        &format!("{namespace}image"),
        &namespace,
        policy.nested(),
    )?;
    if clip != extent {
        let _ = output.write_str("</svg>\n");
    }
    output.check()
}

pub(super) fn emit_composition<S: SvgSink>(
    output: &mut S,
    size: RootSize,
    plan: &FrozenComposition,
    policy: ReplayPolicy<'_>,
) -> Result<(), Error> {
    emit_svg_header(output, size)
        .map_err(|_| Error::Render("composite SVG header emission failed".into()))?;
    let items = plan.ordered_placements()?;
    let native = match &plan.base {
        FrozenBase::Native(base) => {
            let source = base.scene().native_outline_source()?;
            let doc = source.document_str()?;
            let gradient_defs = source.gradient_defs(doc);
            let clip_defs = source.clip_defs(doc);
            if !gradient_defs.is_empty() || !clip_defs.is_empty() {
                let _ = output.write_str("<defs>\n");
                let _ = output.write_str(gradient_defs);
                let _ = output.write_str(clip_defs);
                let _ = output.write_str("</defs>\n");
            }
            Some((source, doc))
        }
        FrozenBase::Image(_) => None,
    };
    let (x, y) = plan.origin();
    let _ = writeln!(output, "<g transform=\"translate({x} {y})\">");
    let mut items = items.into_iter().peekable();
    if let Some((source, doc)) = native {
        let viewport = (plan.original != plan.extent).then_some(plan.original);
        for (buffer, part) in source.buffers(doc).into_iter().enumerate() {
            let mut cursor = 0;
            while let Some((index, item)) = items
                .peek()
                .filter(|(_, item)| item.cut.is_some_and(|cut| cut.buffer == buffer))
            {
                let cut = item.cut.expect("filtered closed position");
                source.emit_original_range(
                    output,
                    doc,
                    buffer,
                    cursor..cut.offset,
                    viewport,
                    policy,
                )?;
                emit_item(output, item, *index, plan.extent, policy)?;
                cursor = cut.offset;
                items.next();
            }
            source.emit_original_range(
                output,
                doc,
                buffer,
                cursor..part.len(),
                viewport,
                policy,
            )?;
        }
    } else if let FrozenBase::Image(base) = &plan.base {
        emit_fixed_scoped(
            output,
            base,
            "__lichtung_composite_base_image",
            "__lichtung_composite_base_",
            policy.nested(),
        )?;
    }
    for (index, item) in items {
        if item.cut.is_some() {
            return Err(Error::Render(
                "composite lost a closed native paint insertion position".into(),
            ));
        }
        emit_item(output, item, index, plan.extent, policy)?;
    }
    let _ = output.write_str("</g>\n</svg>\n");
    output.check()
}
