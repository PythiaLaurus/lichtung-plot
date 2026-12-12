//! Geometry is baseline-relative, y up. Keep the horizontal pen rational
//! through every nesting level; only the final absolute glyph origins round.
//! Vertical offsets are quantized once per constraint. Their intermediate
//! sums use i128 and are checked at each stored coordinate.

use super::{
    length, push, text, FontScale, Fragment, Length, Level, Op, Overlay, Placed, Program,
    Reference, Result, Rule, TextInkBounds, TextPlanError, TextSourceSpan, Q,
};
use super::{
    stretch::{Role, Selection},
    Attachment,
};
use crate::data::source::reserve_source;
mod constructs;
mod grid;

#[derive(Clone)]
struct Size {
    width: Q,
    // Typographical edges used for attachment and clearance, independent
    // of the nominal face intervals used for line leading.
    top: i128,
    bottom: i128,
    ascent: i128,
    descent: i128,
    edges: [Option<usize>; 2],
}

impl Size {
    fn empty() -> Self {
        Self {
            width: Q::ZERO,
            top: 0,
            bottom: 0,
            ascent: 0,
            descent: 0,
            edges: [None; 2],
        }
    }
    fn include(&mut self, child: &Self, y: i128) {
        self.top = self.top.max(child.top + y);
        self.bottom = self.bottom.min(child.bottom + y);
        self.ascent = self.ascent.max(child.ascent + y);
        self.descent = self.descent.max(child.descent - y);
    }
}

struct Slot {
    size: Size,
    parent: usize,
    x: Q,
    y: i64,
    hidden: bool,
    rules: Vec<Stroke>,
    selection: Option<Selection>,
    adjust: i64,
    ink_x: Option<(i64, i64)>,
}
struct Stroke {
    left: Q,
    right: Q,
    bottom: i64,
    top: i64,
}

fn narrow(value: i128) -> Result<i64> {
    i64::try_from(value).map_err(|_| TextPlanError::Arithmetic("math box coordinate"))
}

fn q(v: i64) -> Q {
    Q::Small(v.into(), 1)
}
fn add(a: &Q, b: &Q) -> Result<Q> {
    a.add(b, "math pen")
}
fn sub(a: &Q, b: &Q) -> Result<Q> {
    add(a, &b.negated()?)
}
fn half(a: &Q) -> Result<Q> {
    a.multiply(&Q::Small(1, 2))
}

struct Layout<'a> {
    program: &'a Program,
    block: FontScale<'a>,
    slots: Vec<Slot>,
}

impl Program {
    pub(super) fn place(
        &self,
        span: TextSourceSpan,
        bidi_level: u8,
        block: FontScale<'_>,
        x: &Q,
        y: &Q,
    ) -> Result<Placed> {
        let mut slots = Vec::new();
        reserve_source(&mut slots, self.nodes.len())?;
        slots.resize_with(self.nodes.len(), || Slot {
            size: Size::empty(),
            parent: 0,
            x: Q::ZERO,
            y: 0,
            hidden: false,
            rules: Vec::new(),
            selection: None,
            adjust: 0,
            ink_x: None,
        });
        let mut layout = Layout {
            program: self,
            block,
            slots,
        };
        for index in (0..self.nodes.len()).rev() {
            crate::operation::check()?;
            let size = layout.measure(index)?;
            narrow(size.ascent)?;
            narrow(size.descent)?;
            layout.slots[index].size = size;
        }
        layout.finish(span, bidi_level, x, y)
    }
}

impl Placed {
    fn paint_rules(
        &mut self,
        node: &super::Node,
        slot: &Slot,
        reference: &Reference,
    ) -> Result<()> {
        if slot.rules.is_empty() {
            return Ok(());
        }
        let (run, id) = match &node.op {
            Op::Grid(plan) => (&plan.run, plan.node),
            Op::Fraction { run, node, .. }
            | Op::Accent { run, node, .. }
            | Op::Radical { run, node, .. } => (run, *node),
            _ => unreachable!("rule owner"),
        };
        for rule in &slot.rules {
            crate::operation::check()?;
            let left = add(&slot.x, &rule.left)?.nearest_even_i64("math rule left")?;
            let right = if matches!(node.op, Op::Grid(_)) {
                // Quantize the separator origin once. At a half-quantum
                // tie, rounding both edges could change its thickness.
                let width = sub(&rule.right, &rule.left)?.nearest_even_i64("array rule width")?;
                narrow(i128::from(left) + i128::from(width))?
            } else {
                add(&slot.x, &rule.right)?.nearest_even_i64("math rule right")?
            };
            let bounds = TextInkBounds {
                left,
                right,
                top: narrow(i128::from(slot.y) + i128::from(rule.top))?,
                bottom: narrow(i128::from(slot.y) + i128::from(rule.bottom))?,
            };
            if bounds.right <= bounds.left || bounds.top <= bounds.bottom {
                return Err(reference.error("rule has no representable width or height"));
            }
            self.include(bounds);
            push(
                &mut self.rules,
                Rule {
                    before_run: self.runs.len(),
                    formula: run.clone(),
                    node: id,
                    face: reference.face,
                    paint: node.style.paint,
                    bounds,
                },
            )?;
        }

        Ok(())
    }

    fn image(
        &mut self,
        image: &std::sync::Arc<super::Graphic>,
        slot: &Slot,
        node: &super::Node,
        block: FontScale<'_>,
        reference: &Reference,
    ) -> Result<()> {
        let placed = image.place(&slot.x, slot.y, node.reading, self.runs.len())?;
        if let Some(bounds) = placed.support {
            self.include(bounds);
        }
        push(&mut self.images, placed)?;
        for (strike, active) in [(false, node.style.underline), (true, node.style.strike)] {
            if active {
                if let Some(bounds) = text::decoration(
                    node.style.scale(block),
                    &slot.x,
                    &q(slot.y),
                    &image.advance,
                    strike,
                )? {
                    self.include(bounds);
                    push(
                        &mut self.rules,
                        Rule {
                            before_run: self.runs.len(),
                            formula: image.declaration.clone(),
                            node: node.reading,
                            face: reference.face,
                            paint: node.style.paint,
                            bounds,
                        },
                    )?;
                }
            }
        }
        Ok(())
    }

    fn fragment(&mut self, fragment: Fragment) -> Result<()> {
        if let Some(bounds) = fragment.run.ink_quanta {
            self.include(bounds);
        }
        push(&mut self.runs, fragment)
    }
    fn include(&mut self, b: TextInkBounds) {
        self.ink = Some(self.ink.map_or(b, |a| TextInkBounds {
            left: a.left.min(b.left),
            right: a.right.max(b.right),
            top: a.top.max(b.top),
            bottom: a.bottom.min(b.bottom),
        }));
    }
}

impl Layout<'_> {
    fn set(&mut self, parent: usize, child: usize, x: Q, y: i128) -> Result<()> {
        if let Some((left, right)) = self.slots[child].ink_x {
            let offset = i128::from(x.nearest_even_i64("math child offset")?);
            self.extend(
                parent,
                narrow(offset + i128::from(left))?,
                narrow(offset + i128::from(right))?,
            );
        }
        let slot = &mut self.slots[child];
        slot.parent = parent;
        slot.x = x;
        slot.y = narrow(y)?;
        Ok(())
    }

    fn extend(&mut self, at: usize, left: i64, right: i64) {
        let span = &mut self.slots[at].ink_x;
        *span = Some(span.map_or((left, right), |(a, b)| (left.min(a), right.max(b))));
    }

    fn measure(&mut self, at: usize) -> Result<Size> {
        let node = &self.program.nodes[at];
        let scale = node.style.scale(self.block);
        let mut size = Size::empty();
        match &node.op {
            Op::Image(image) => {
                size.width = image.advance.clone();
                size.ascent = image.ascent.into();
                size.descent = image.descent.into();
                size.top = size.ascent;
                size.bottom = -size.descent;
                if let Some(ink) = image.support {
                    self.extend(at, ink.left, ink.right);
                    size.top = size.top.max(ink.top.into());
                    size.bottom = size.bottom.min(ink.bottom.into());
                }
            }
            Op::Empty(metrics) => {
                let (a, d) = text::scaled_metrics(*metrics, scale)?;
                size.ascent = a.into();
                size.descent = -i128::from(d);
            }
            Op::Space(value) => {
                size.width = length(*value, scale)?;
                let metrics = self.program.references[node.reference].nominal;
                let (a, d) = text::scaled_metrics(metrics, scale)?;
                size.ascent = a.into();
                size.descent = -i128::from(d);
            }
            Op::Glyphs(glyphs) => {
                let built = glyphs.scale(&node.style, self.block, &Q::ZERO, &Q::ZERO)?;
                size.width = built.advance_x;
                let run = built.plan;
                if let Some(ink) = run.ink_quanta {
                    self.extend(at, ink.left, ink.right);
                    size.top = ink.top.into();
                    size.bottom = ink.bottom.into();
                }
                size.ascent = (i128::from(run.ascender_quanta) + i128::from(run.shift_quanta.1))
                    .max(size.top);
                size.descent = (-i128::from(run.descender_quanta) - i128::from(run.shift_quanta.1))
                    .max(-size.bottom);
                size.edges = [Some(at); 2];
            }
            Op::Shift(body) => {
                let (dx, rise) = node.style.offsets(self.block)?;
                self.set(at, *body, q(dx), rise.into())?;
                size = self.slots[*body].size.clone();
                size.top += i128::from(rise);
                size.bottom += i128::from(rise);
                size.ascent += i128::from(rise);
                size.descent -= i128::from(rise);
            }
            Op::Row(items) => return self.row(at, items),
            Op::Grid(plan) => return self.grid(at, plan),
            Op::Stretch(symbol) if symbol.role == Role::Operator => return self.operator(at),
            Op::Stretch(_) => {} // target is supplied by the enclosing construct
            Op::Fence { body, ends } => return self.fence(at, *body, *ends),
            Op::Radical {
                run,
                sign,
                body,
                degree,
                ..
            } => return self.radical(at, *sign, *body, *degree, super::rtl(run)),
            Op::Accent {
                body, mark, symbol, ..
            } => return self.accent(at, *body, *mark, *symbol),
            Op::Scripts {
                base,
                sides,
                limits,
                ..
            } => return self.scripts(at, *base, *sides, *limits),
            Op::Fraction {
                numerator,
                denominator,
                rule,
                ..
            } => return self.fraction(at, *numerator, *denominator, *rule),
            Op::Overlay(mode, child) => {
                size = self.slots[*child].size.clone();
                self.set(
                    at,
                    *child,
                    if *mode == Overlay::LeftLap {
                        size.width.negated()?
                    } else {
                        Q::ZERO
                    },
                    0,
                )?;
                if *mode == Overlay::Phantom {
                    self.slots[*child].hidden = true;
                } else {
                    size.width = Q::ZERO;
                }
            }
        }
        Ok(size)
    }

    fn row(&mut self, at: usize, items: &[usize]) -> Result<Size> {
        let mut size = Size::empty();
        self.slots[at].ink_x = None;
        for &item in items {
            crate::operation::check()?;
            self.set(at, item, size.width.clone(), 0)?;
            let child = &self.slots[item].size;
            size.include(child, 0);
            size.width = add(&size.width, &child.width)?;
            if items.len() != 1
                && !matches!(self.program.nodes[item].op, Op::Glyphs(_) | Op::Stretch(_))
            {
                continue;
            }
            if items.first() == Some(&item) {
                size.edges[0] = child.edges[0];
            }
            if items.last() == Some(&item) {
                size.edges[1] = child.edges[1];
            }
        }
        Ok(size)
    }

    // Proposal and middle-ellipsis weights use the actual unbroken pen.
    // Assign an inseparable cluster once, to the piece carrying its base.
    // Re-shaping at a selected endpoint can change this estimate, so the
    // paragraph planner still measures each candidate line exactly.
    fn piece_widths(&self) -> Result<Vec<Q>> {
        let mut widths = Vec::new();
        for part in &self.program.contributions {
            crate::operation::check()?;
            let count = part.piece + part.inside.len() + 1;
            while widths.len() < count {
                push(&mut widths, Q::ZERO)?;
            }
            if part.inside.is_empty() {
                widths[part.piece] = add(&widths[part.piece], &self.slots[part.slot].size.width)?;
                continue;
            }
            // Only a native explicit cut can fall inside merged atoms.
            // These atom IDs increase in the parser's postorder arena.
            let mut slot = part.slot;
            if let Op::Scripts { base, .. } = self.program.nodes[slot].op {
                // A script attached to the final digit belongs entirely to
                // the last piece, even if a discretionary cut precedes it.
                let extra = sub(&self.slots[slot].size.width, &self.slots[base].size.width)?;
                widths[count - 1] = add(&widths[count - 1], &extra)?;
                slot = base;
            }
            let Op::Row(leaves) = &self.program.nodes[slot].op else {
                unreachable!("merged atoms")
            };
            for &index in leaves {
                let node = &self.program.nodes[index];
                let Op::Glyphs(g) = &node.op else {
                    unreachable!("atom glyphs")
                };
                let scale = node.style.scale(self.block);
                for glyph in &g.shaped.glyphs[g.range.clone()] {
                    crate::operation::check()?;
                    let byte = g.group.span.start_byte as usize + glyph.cluster as usize;
                    let at = g
                        .source
                        .atoms
                        .partition_point(|&(start, _, _)| start <= byte);
                    let id = g.source.atoms[at - 1].1;
                    let piece = part.piece + part.inside.partition_point(|&right| right <= id);
                    let advance = text::scale_design(
                        glyph.x_advance.into(),
                        scale,
                        g.shaped.metrics.units_per_em,
                    )?;
                    widths[piece] = add(&widths[piece], &advance)?;
                }
            }
        }
        Ok(widths)
    }

    fn finish(mut self, span: TextSourceSpan, bidi_level: u8, x: &Q, y: &Q) -> Result<Placed> {
        let root = &self.slots[0].size;
        let mut placed = Placed {
            span,
            pieces: 0..1,
            widths: self.piece_widths()?,
            before_run: 0,
            bidi_level,
            advance: root.width.clone(),
            ascent: narrow(root.ascent.max(0))?,
            descent: narrow(root.descent.max(0))?,
            ink: None,
            runs: Vec::new(),
            rules: Vec::new(),
            grids: Vec::new(),
            images: Vec::new(),
        };
        self.slots[0].x = x.clone();
        self.slots[0].y = y.nearest_even_i64("math baseline")?;
        for &index in &self.program.order {
            crate::operation::check()?;
            let node = &self.program.nodes[index];
            let (prefix, current) = self.slots.split_at_mut(index);
            let (slot, children) = current.split_first_mut().expect("program node");
            if index > 0 {
                let parent = &prefix[slot.parent];
                slot.hidden |= parent.hidden;
                slot.x = add(&slot.x, &parent.x)?;
                slot.y = narrow(i128::from(slot.y) + i128::from(parent.y))?;
            }
            if slot.hidden {
                continue;
            }
            if let Op::Grid(plan) = &node.op {
                push(
                    &mut placed.grids,
                    plan.placement(slot, children, index, placed.rules.len())?,
                )?;
            }
            placed.paint_rules(node, slot, &self.program.references[node.reference])?;
            match &node.op {
                Op::Image(image) => {
                    placed.image(
                        image,
                        slot,
                        node,
                        self.block,
                        &self.program.references[node.reference],
                    )?;
                }
                Op::Glyphs(glyphs) => {
                    let run = glyphs
                        .scale(&node.style, self.block, &slot.x, &q(slot.y))?
                        .plan;
                    placed.fragment(Fragment {
                        reading: node.reading,
                        source: glyphs.source.clone(),
                        node: index,
                        run,
                        construction: None,
                    })?;
                }
                Op::Stretch(symbol) => {
                    let selection = slot.selection.as_ref().ok_or_else(|| {
                        self.program.references[node.reference]
                            .error("unresolved math construction")
                    })?;
                    reserve_source(&mut placed.runs, selection.pieces.len())?;
                    let y = q(narrow(i128::from(slot.y) + i128::from(slot.adjust))?);
                    for piece in &selection.pieces {
                        crate::operation::check()?;
                        let run = symbol
                            .scale(piece, &node.style, self.block, &slot.x, &y)?
                            .plan;
                        placed.fragment(Fragment {
                            reading: node.reading,
                            source: symbol.source.clone(),
                            node: index,
                            run,
                            construction: Some(piece.origin),
                        })?;
                    }
                }
                _ => {}
            }
        }
        Ok(placed)
    }

    fn fraction(
        &mut self,
        at: usize,
        num: usize,
        den: usize,
        rule: Option<Length>,
    ) -> Result<Size> {
        let node = &self.program.nodes[at];
        let scale = node.style.scale(self.block);
        let reference = &self.program.references[node.reference];
        let display = node.level == Level::Display;
        let numerator = self.slots[num].size.clone();
        let denominator = self.slots[den].size.clone();
        let mut size = Size::empty();
        size.width = numerator.width.clone().max(denominator.width.clone());
        let dim = |f: fn(&super::metrics::Values) -> i16, default| {
            reference.dimension(scale, f, &default).map(i128::from)
        };
        let thickness = match rule {
            Some(value) => length(value, scale)?,
            None => reference.default_rule(
                scale,
                "fraction rule requires positive MATH or underline thickness",
            )?,
        };
        let (up, down) = if rule.is_some() && !thickness.greater(&Q::ZERO) {
            stacked_shifts(reference, scale, display, &numerator, &denominator)?
        } else {
            let axis = text::scale_design(1, scale, reference.upem)?.multiply(
                reference
                    .axis
                    .as_ref()
                    .ok_or_else(|| reference.error("fraction requires a math axis or x-height"))?,
            )?;
            let bottom =
                sub(&axis, &half(&thickness)?)?.nearest_even_i64("fraction rule bottom")?;
            let top = add(&axis, &half(&thickness)?)?.nearest_even_i64("fraction rule top")?;
            if bottom >= top {
                return Err(reference.error("fraction rule thickness is not representable"));
            }
            self.rule(at, Q::ZERO, size.width.clone(), bottom.into(), top.into())?;
            let default = thickness
                .multiply(&Q::Small(if display { 3 } else { 1 }, 1))?
                .ceil_i64("fraction gap")?;
            let clearance = |f: fn(&super::metrics::Values) -> i16| -> Result<i128> {
                let gap = if let Some(v) = &reference.values {
                    text::scale_design(i64::from(f(v)), scale, reference.upem)?
                        .ceil_i64("minimum fraction clearance")?
                } else {
                    default
                };
                Ok(i128::from(gap))
            };
            let above = clearance(if display {
                |v| v.fraction_num_display_style_gap_min
            } else {
                |v| v.fraction_numerator_gap_min
            })?;
            let below = clearance(if display {
                |v| v.fraction_denom_display_style_gap_min
            } else {
                |v| v.fraction_denominator_gap_min
            })?;
            let up = dim(
                if display {
                    |v| v.fraction_numerator_display_style_shift_up
                } else {
                    |v| v.fraction_numerator_shift_up
                },
                Q::ZERO,
            )?;
            let down = dim(
                if display {
                    |v| v.fraction_denominator_display_style_shift_down
                } else {
                    |v| v.fraction_denominator_shift_down
                },
                Q::ZERO,
            )?;
            size.top = top.into();
            size.bottom = bottom.into();
            (
                up.max(i128::from(top) + above - numerator.bottom),
                down.max(denominator.top + below - i128::from(bottom)),
            )
        };
        self.set(at, num, half(&sub(&size.width, &numerator.width)?)?, up)?;
        self.set(
            at,
            den,
            half(&sub(&size.width, &denominator.width)?)?,
            -down,
        )?;
        size.include(&numerator, up);
        size.include(&denominator, -down);
        Ok(size)
    }
    fn edge(&self, size: &Size, right: bool) -> Option<(&Attachment, FontScale<'_>, u16, i64)> {
        let at = size.edges[usize::from(right)]?;
        let node = &self.program.nodes[at];
        let (attachment, upem) = match &node.op {
            Op::Glyphs(g) => (
                if right { &g.last } else { &g.first },
                g.shaped.metrics.units_per_em,
            ),
            Op::Stretch(s) => (
                s.attachment(self.slots[at].selection.as_ref()?),
                s.template.metrics.units_per_em,
            ),
            _ => return None,
        };
        Some((
            attachment,
            node.style.scale(self.block),
            upem,
            self.slots[at].adjust,
        ))
    }

    fn italic(&self, size: &Size) -> Result<Q> {
        let Some((attachment, scale, upem, _)) = self.edge(size, true) else {
            return Ok(Q::ZERO);
        };
        text::scale_design(i64::from(attachment.italic), scale, upem)
    }

    /// OpenType MATH: sample both facing corners at the two bounding
    /// heights in each glyph's own coordinate system, take the lesser sum.
    fn kern(&self, base: &Size, mark: &Size, right: bool, upper: bool, shift: i128) -> Result<Q> {
        let correction = |size: &Size, right: bool, top: bool, height: i128| -> Result<Q> {
            let Some((attachment, scale, upem, adjust)) = self.edge(size, right) else {
                return Ok(Q::ZERO);
            };
            attachment.kern(
                right,
                top,
                narrow(height - i128::from(adjust))?,
                scale,
                upem,
            )
        };
        let at = |height| {
            add(
                &correction(base, right, upper, height)?,
                &correction(mark, !right, !upper, height - shift)?,
            )
        };
        let first = at(if upper { base.top } else { base.bottom })?;
        let second = at(shift + if upper { mark.bottom } else { mark.top })?;
        let kern = first.min(second);
        if right && upper {
            add(&kern, &self.italic(base)?)
        } else {
            Ok(kern)
        }
    }

    fn scripts(
        &mut self,
        at: usize,
        base: usize,
        mut sides: [[Option<usize>; 2]; 2],
        limits: Option<usize>,
    ) -> Result<Size> {
        let node = &self.program.nodes[at];
        let scale = node.style.scale(self.block);
        let font = &self.program.references[node.reference];
        let body = self.slots[base].size.clone();
        let mut size = body.clone();
        size.edges = [None; 2];
        let mut base_x = Q::ZERO;
        let mut attached = Vec::new();
        if let Some(side) = limits {
            let italic = half(&self.italic(&body)?)?;
            let mut left = Q::ZERO;
            let mut right = body.width.clone();
            for (i, index) in sides[side].iter_mut().enumerate() {
                if let Some(index) = index.take() {
                    let mark = &self.slots[index].size;
                    let x = half(&sub(&body.width, &mark.width)?)?;
                    let (x, y) = if i == 1 {
                        let gap =
                            font.dimension(scale, |v| v.upper_limit_gap_min, &Q::Small(1, 8))?;
                        let rise =
                            font.dimension(scale, |v| v.upper_limit_baseline_rise_min, &Q::ZERO)?;
                        (
                            add(&x, &italic)?,
                            i128::from(rise).max(body.top + i128::from(gap) - mark.bottom),
                        )
                    } else {
                        let gap =
                            font.dimension(scale, |v| v.lower_limit_gap_min, &Q::Small(1, 8))?;
                        let drop =
                            font.dimension(scale, |v| v.lower_limit_baseline_drop_min, &Q::ZERO)?;
                        (
                            sub(&x, &italic)?,
                            -i128::from(drop).max(mark.top + i128::from(gap) - body.bottom),
                        )
                    };
                    left = left.min(x.clone());
                    right = right.max(add(&x, &mark.width)?);
                    size.include(mark, y);
                    push(&mut attached, (index, x, y))?;
                }
            }
            base_x = left.negated()?;
            size.width = sub(&right, &left)?;
        }
        for (side, pair) in sides.into_iter().enumerate() {
            if pair == [None, None] {
                continue;
            }
            let marks = pair.map(|i| i.map(|i| &self.slots[i].size));
            let shifts = script_shifts(font, scale, node.cramped, &body, marks)?;
            let space = font.dimension(scale, |v| v.space_after_script, &Q::Small(1, 24))?;
            let mut width = Q::ZERO;
            for (i, index) in pair.into_iter().enumerate() {
                if let Some(index) = index {
                    let mark = &self.slots[index].size;
                    let y = shifts[i];
                    let kern = self.kern(&body, mark, side == 1, i == 1, y)?;
                    let extent = add(&kern, &mark.width)?;
                    width = width.max(extent.clone());
                    let x = if side == 0 {
                        extent.negated()?
                    } else {
                        add(&body.width, &kern)?
                    };
                    size.include(mark, y);
                    push(&mut attached, (index, x, y))?;
                }
            }
            let reserve = add(&width, &q(space))?;
            size.width = add(&size.width, &reserve)?;
            if side == 0 {
                base_x = add(&base_x, &reserve)?;
            }
        }
        for (index, x, y) in attached {
            self.set(at, index, add(&base_x, &x)?, y)?;
        }
        self.set(at, base, base_x, 0)?;
        Ok(size)
    }
}

fn script_shifts(
    font: &Reference,
    scale: FontScale<'_>,
    cramped: bool,
    base: &Size,
    marks: [Option<&Size>; 2],
) -> Result<[i128; 2]> {
    let dim = |f: fn(&super::metrics::Values) -> i16, n, d| {
        font.dimension(scale, f, &Q::Small(n, d)).map(i128::from)
    };
    let [subscript, superscript] = marks;
    let mut down = 0;
    let mut up = 0;
    if let Some(mark) = subscript {
        down = dim(|v| v.subscript_shift_down, 1, 5)?
            .max(mark.top - dim(|v| v.subscript_top_max, 2, 5)?)
            .max(dim(|v| v.subscript_baseline_drop_min, 0, 1)? - base.bottom);
    }
    if let Some(mark) = superscript {
        up = dim(
            if cramped {
                |v| v.superscript_shift_up_cramped
            } else {
                |v| v.superscript_shift_up
            },
            2,
            5,
        )?
        .max(dim(|v| v.superscript_bottom_min, 1, 8)? - mark.bottom)
        .max(base.top - dim(|v| v.superscript_baseline_drop_max, 1, 4)?);
    }
    if let [Some(lower), Some(upper)] = marks {
        let gap = dim(|v| v.sub_superscript_gap_min, 1, 5)?;
        let extra = (gap + lower.top - upper.bottom - up - down).max(0);
        let max_bottom = dim(|v| v.superscript_bottom_max_with_subscript, 2, 5)?;
        let raise = extra.min((max_bottom - up - upper.bottom).max(0));
        up += raise;
        down += extra - raise;
    }
    Ok([-down, up])
}

fn stacked_shifts(
    reference: &Reference,
    scale: FontScale<'_>,
    display: bool,
    numerator: &Size,
    denominator: &Size,
) -> Result<(i128, i128)> {
    let dim = |f: fn(&super::metrics::Values) -> i16, default| {
        reference.dimension(scale, f, &default).map(i128::from)
    };
    let mut up = dim(
        if display {
            |v| v.stack_top_display_style_shift_up
        } else {
            |v| v.stack_top_shift_up
        },
        Q::ZERO,
    )?;
    let mut down = dim(
        if display {
            |v| v.stack_bottom_display_style_shift_down
        } else {
            |v| v.stack_bottom_shift_down
        },
        Q::ZERO,
    )?;
    let gap = dim(
        if display {
            |v| v.stack_display_style_gap_min
        } else {
            |v| v.stack_gap_min
        },
        if display {
            Q::Small(7, 16)
        } else {
            Q::Small(3, 16)
        },
    )?;
    let extra = (gap + denominator.top - numerator.bottom - up - down).max(0);
    up += extra / 2;
    down += extra - extra / 2;
    Ok((up, down))
}
