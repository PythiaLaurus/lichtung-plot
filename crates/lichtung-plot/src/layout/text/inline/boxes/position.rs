//! Geometry is baseline-relative, y up. Keep the horizontal pen rational
//! through every nesting level; only the final absolute glyph origins round.
//! Vertical offsets are quantized once per constraint. Their intermediate
//! sums use i128 and are checked at each stored coordinate.

use super::{
    length, push, text, FontScale, Fragment, Glyphs, Length, Level, Op, Overlay, Placed, Program,
    Reference, Result, Rule, TextInkBounds, TextPlanError, TextSourceSpan, Q,
};
use crate::data::source::reserve_source;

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
    rule: Option<(i64, i64)>,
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
            rule: None,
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
        let slot = &mut self.slots[child];
        slot.parent = parent;
        slot.x = x;
        slot.y = narrow(y)?;
        Ok(())
    }

    fn measure(&mut self, at: usize) -> Result<Size> {
        let node = &self.program.nodes[at];
        let scale = node.style.scale(self.block);
        let mut size = Size::empty();
        match &node.op {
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
            Op::Row(items) => {
                for &item in items {
                    self.set(at, item, size.width.clone(), 0)?;
                    let child = &self.slots[item].size;
                    size.include(child, 0);
                    size.width = add(&size.width, &child.width)?;
                    if items.len() == 1 {
                        size.edges = child.edges;
                    } else if matches!(self.program.nodes[item].op, Op::Glyphs(_)) {
                        if items.first() == Some(&item) {
                            size.edges[0] = child.edges[0];
                        }
                        if items.last() == Some(&item) {
                            size.edges[1] = child.edges[1];
                        }
                    }
                }
            }
            Op::Scripts {
                base,
                sides,
                limits,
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

    fn finish(mut self, span: TextSourceSpan, bidi_level: u8, x: &Q, y: &Q) -> Result<Placed> {
        let root = &self.slots[0].size;
        let mut placed = Placed {
            span,
            before_run: 0,
            bidi_level,
            advance: root.width.clone(),
            ascent: narrow(root.ascent.max(0))?,
            descent: narrow(root.descent.max(0))?,
            ink: None,
            runs: Vec::new(),
            rules: Vec::new(),
        };
        self.slots[0].x = x.clone();
        self.slots[0].y = y.nearest_even_i64("math baseline")?;
        for &index in &self.program.order {
            crate::operation::check()?;
            let node = &self.program.nodes[index];
            let (prefix, current) = self.slots.split_at_mut(index);
            let slot = &mut current[0];
            if index > 0 {
                let parent = &prefix[slot.parent];
                slot.hidden |= parent.hidden;
                slot.x = add(&slot.x, &parent.x)?;
                slot.y = narrow(i128::from(slot.y) + i128::from(parent.y))?;
            }
            if slot.hidden {
                continue;
            }
            match &node.op {
                Op::Glyphs(glyphs) => {
                    let run = glyphs
                        .scale(&node.style, self.block, &slot.x, &q(slot.y))?
                        .plan;
                    if let Some(bounds) = run.ink_quanta {
                        placed.include(bounds);
                    }
                    push(
                        &mut placed.runs,
                        Fragment {
                            source: glyphs.source.clone(),
                            node: index,
                            run,
                        },
                    )?;
                }
                Op::Fraction { run, node: id, .. } => {
                    let Some((bottom, top)) = slot.rule else {
                        continue;
                    };
                    let reference = &self.program.references[node.reference];
                    let bounds = TextInkBounds {
                        left: slot.x.nearest_even_i64("fraction left")?,
                        right: add(&slot.x, &slot.size.width)?
                            .nearest_even_i64("fraction right")?,
                        top: narrow(i128::from(slot.y) + i128::from(top))?,
                        bottom: narrow(i128::from(slot.y) + i128::from(bottom))?,
                    };
                    if bounds.right <= bounds.left {
                        return Err(reference.error("fraction rule has no representable width"));
                    }
                    placed.include(bounds);
                    push(
                        &mut placed.rules,
                        Rule {
                            formula: run.clone(),
                            node: *id,
                            face: reference.face,
                            paint: node.style.paint,
                            bounds,
                        },
                    )?;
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
            None => text::scale_design(
                i64::from(reference.thickness.ok_or_else(|| {
                    reference.error("fraction rule requires positive MATH or underline thickness")
                })?),
                scale,
                reference.upem,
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
            self.slots[at].rule = Some((bottom, top));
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
    fn edge(&self, size: &Size, right: bool) -> Option<(&Glyphs, FontScale<'_>)> {
        let node = &self.program.nodes[size.edges[usize::from(right)]?];
        let Op::Glyphs(glyphs) = &node.op else {
            return None;
        };
        Some((glyphs, node.style.scale(self.block)))
    }

    fn italic(&self, size: &Size) -> Result<Q> {
        let Some((run, scale)) = self.edge(size, true) else {
            return Ok(Q::ZERO);
        };
        text::scale_design(
            i64::from(run.last.italic),
            scale,
            run.shaped.metrics.units_per_em,
        )
    }

    /// OpenType MATH: sample both facing corners at the two bounding
    /// heights in each glyph's own coordinate system, take the lesser sum.
    fn kern(&self, base: &Size, mark: &Size, right: bool, upper: bool, shift: i128) -> Result<Q> {
        let correction = |size: &Size, right: bool, top: bool, height: i128| -> Result<Q> {
            let Some((run, scale)) = self.edge(size, right) else {
                return Ok(Q::ZERO);
            };
            let attachment = if right { &run.last } else { &run.first };
            attachment.kern(
                right,
                top,
                narrow(height)?,
                scale,
                run.shaped.metrics.units_per_em,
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
        limits: bool,
    ) -> Result<Size> {
        let node = &self.program.nodes[at];
        let scale = node.style.scale(self.block);
        let font = &self.program.references[node.reference];
        let body = self.slots[base].size.clone();
        let mut size = body.clone();
        size.edges = [None; 2];
        let mut base_x = Q::ZERO;
        let mut attached = Vec::new();
        if limits {
            let italic = half(&self.italic(&body)?)?;
            let mut left = Q::ZERO;
            let mut right = body.width.clone();
            for (i, index) in sides[1].iter_mut().enumerate() {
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
