//! Resolution of target-dependent boxes. All children already have physical
//! metrics except stretches, which take their target from the containing box.
use super::super::{metrics::Values, Accent};
use super::{
    add, half, narrow, q, sub, text, FontScale, Layout, Level, Op, Reference, Result, Role, Size,
    Stroke, Q,
};

impl Reference {
    pub(super) fn axis_at(&self, scale: FontScale<'_>) -> Result<i64> {
        text::scale_design(1, scale, self.upem)?
            .multiply(self.axis.as_ref().ok_or_else(|| {
                self.error("delimiter or operator requires a math axis or x-height")
            })?)?
            .nearest_even_i64("math axis")
    }

    fn thickness_at(
        &self,
        scale: FontScale<'_>,
        field: fn(&Values) -> i16,
        what: &str,
    ) -> Result<i64> {
        let units = self
            .values
            .as_ref()
            .map(field)
            .or(self.thickness)
            .filter(|&v| v > 0)
            .ok_or_else(|| self.error(what))?;
        let value = text::scale_design(i64::from(units), scale, self.upem)?
            .nearest_even_i64("math rule thickness")?;
        if value <= 0 {
            return Err(self.error(what));
        }
        Ok(value)
    }

    pub(super) fn gap(
        &self,
        scale: FontScale<'_>,
        field: fn(&Values) -> i16,
        fallback: i64,
    ) -> Result<i128> {
        let value = if let Some(values) = &self.values {
            text::scale_design(i64::from(field(values)), scale, self.upem)?
                .ceil_i64("minimum math clearance")?
        } else {
            fallback
        };
        Ok(i128::from(value.max(0)))
    }
}

impl Layout<'_> {
    // Give each actual outline one origin; bottom-to-top assemblies do not
    // move the surrounding horizontal pen once per part.
    fn stretch(&mut self, at: usize, target: &Q) -> Result<Size> {
        let node = &self.program.nodes[at];
        let Op::Stretch(symbol) = &node.op else {
            unreachable!()
        };
        let scale = node.style.scale(self.block);
        let units = target.covering_units(&symbol.unit(scale)?)?;
        let selection = symbol.select(units)?;
        let mut size = Size::empty();
        size.edges = [Some(at); 2];
        size.top = i128::MIN;
        size.bottom = i128::MAX;
        for piece in &selection.pieces {
            crate::operation::check()?;
            let built = symbol.scale(piece, &node.style, self.block, &Q::ZERO, &Q::ZERO)?;
            let ink = built.plan.ink_quanta.expect("verified math outline");
            self.extend(at, ink.left, ink.right);
            size.top = size.top.max(i128::from(ink.top));
            size.bottom = size.bottom.min(i128::from(ink.bottom));
            size.width = size.width.max(built.advance_x);
        }
        if matches!(symbol.role, Role::Accent(_))
            && matches!(
                selection.pieces[0].origin.record,
                super::super::stretch::Record::Part(_)
            )
        {
            size.width = text::scale_design(
                selection.extent,
                scale,
                symbol.template.metrics.units_per_em,
            )?;
        }
        size.ascent = size.top;
        size.descent = -size.bottom;
        self.slots[at].selection = Some(selection);
        Ok(size)
    }

    fn center(&mut self, at: usize, target: &Q, axis: i64) -> Result<Size> {
        let mut size = self.stretch(at, target)?;
        let dy = i128::from(axis) - (size.top + size.bottom).div_euclid(2);
        self.slots[at].adjust = narrow(dy)?;
        size.top += dy;
        size.bottom += dy;
        let node = &self.program.nodes[at];
        let Op::Stretch(symbol) = &node.op else {
            unreachable!()
        };
        let (a, d) = text::scaled_metrics(symbol.template.metrics, node.style.scale(self.block))?;
        size.ascent = size.top.max(i128::from(a));
        size.descent = (-size.bottom).max(-i128::from(d));
        self.slots[at].size = size.clone();
        Ok(size)
    }

    pub(super) fn operator(&mut self, at: usize) -> Result<Size> {
        let node = &self.program.nodes[at];
        let font = &self.program.references[node.reference];
        let scale = node.style.scale(self.block);
        let target = text::scale_design(i64::from(font.operator_min), scale, font.upem)?;
        if font.axis.is_none() && font.operator_min == 0 {
            let mut size = self.stretch(at, &target)?;
            let (a, d) = text::scaled_metrics(font.nominal, scale)?;
            size.ascent = size.top.max(i128::from(a));
            size.descent = (-size.bottom).max(-i128::from(d));
            return Ok(size);
        }
        self.center(at, &target, font.axis_at(scale)?)
    }

    // Middle delimiters are direct row members, possibly with their own
    // prescripts/postscripts. Measure the unstretched contents once, attach
    // each middle to that common target, then reflow just this row. Never
    // recurse into nested fences or feed a chosen variant back into itself.
    fn middle_bases(&self, body: usize) -> Result<Vec<(usize, usize)>> {
        let mut bases = Vec::new();
        if let Op::Row(items) = &self.program.nodes[body].op {
            for &item in items {
                crate::operation::check()?;
                let base = match self.program.nodes[item].op {
                    Op::Scripts { base, .. } => base,
                    _ => item,
                };
                if matches!(&self.program.nodes[base].op,Op::Stretch(s) if s.role==Role::Middle) {
                    super::push(&mut bases, (item, base))?;
                }
            }
        }
        Ok(bases)
    }

    pub(super) fn fence(
        &mut self,
        at: usize,
        body: usize,
        ends: [Option<usize>; 2],
    ) -> Result<Size> {
        let node = &self.program.nodes[at];
        let font = &self.program.references[node.reference];
        let scale = node.style.scale(self.block);
        let middles = self.middle_bases(body)?;
        if ends == [None, None] && middles.is_empty() {
            self.set(at, body, Q::ZERO, 0)?;
            return Ok(self.slots[body].size.clone());
        }
        let axis = font.axis_at(scale)?;
        let minimum = if node.level == Level::Display {
            text::scale_design(i64::from(font.delimiter_min), scale, font.upem)?
        } else {
            Q::ZERO
        };
        let content = &self.slots[body].size;
        let radius = (content.top - i128::from(axis)).max(i128::from(axis) - content.bottom);
        let target = q(narrow(2 * radius)?).max(minimum);
        if !middles.is_empty() {
            for (item, base) in middles {
                self.center(base, &target, axis)?;
                if item != base {
                    self.slots[item].ink_x = None;
                    self.slots[item].size = self.measure(item)?;
                }
            }
            let Op::Row(items) = &self.program.nodes[body].op else {
                unreachable!()
            };
            self.slots[body].size = self.row(body, items)?;
        }
        for end in ends.into_iter().flatten() {
            self.center(end, &target, axis)?;
        }
        let mut size = Size::empty();
        for child in [ends[0], Some(body), ends[1]].into_iter().flatten() {
            self.set(at, child, size.width.clone(), 0)?;
            let item = &self.slots[child].size;
            size.include(item, 0);
            size.width = add(&size.width, &item.width)?;
        }
        if let Some(right) = ends[1] {
            size.edges[1] = Some(right);
        }
        if let Some(left) = ends[0] {
            size.edges[0] = Some(left);
        }
        Ok(size)
    }

    fn span(&self, body: usize) -> (Q, Q) {
        let width = self.slots[body].size.width.clone();
        if let Some((l, r)) = self.slots[body].ink_x {
            (Q::ZERO.min(q(l)), width.max(q(r)))
        } else {
            (Q::ZERO, width)
        }
    }

    pub(super) fn rule(
        &mut self,
        at: usize,
        left: Q,
        right: Q,
        bottom: i128,
        top: i128,
    ) -> Result<()> {
        if !right.greater(&left) {
            let font = &self.program.references[self.program.nodes[at].reference];
            return Err(font.error(match self.program.nodes[at].op {
                Op::Grid(_) => "array separator requires positive rule width",
                Op::Fraction { .. } => "fraction requires positive rule width",
                Op::Radical { .. } => "radical requires positive rule width",
                _ => "overbar or underbar requires positive rule width",
            }));
        }
        self.extend(
            at,
            left.floor_i64("rule left")?,
            right.ceil_i64("rule right")?,
        );
        super::push(
            &mut self.slots[at].rules,
            Stroke {
                left,
                right,
                bottom: narrow(bottom)?,
                top: narrow(top)?,
            },
        )
    }

    pub(super) fn radical(
        &mut self,
        at: usize,
        sign: usize,
        body: usize,
        degree: Option<usize>,
        rtl: bool,
    ) -> Result<Size> {
        let node = &self.program.nodes[at];
        let font = &self.program.references[node.reference];
        let scale = node.style.scale(self.block);
        let thickness = font.thickness_at(
            scale,
            |v| v.radical_rule_thickness,
            "radical rule requires positive thickness",
        )?;
        let display = node.level == Level::Display;
        let fallback = if display && font.axis.is_some() {
            i128::from(thickness) + i128::from(font.axis_at(scale)?) / 2
        } else {
            i128::from(thickness) * 5 / 4
        };
        let gap = font.gap(
            scale,
            if display {
                |v| v.radical_display_style_vertical_gap
            } else {
                |v| v.radical_vertical_gap
            },
            narrow(fallback)?,
        )?;
        let extra = font.gap(scale, |v| v.radical_extra_ascender, thickness)?;
        let content = self.slots[body].size.clone();
        let bottom = content.top + gap;
        let top = bottom + i128::from(thickness);
        let radical = self.stretch(sign, &q(narrow(top - content.bottom)?))?;
        let y = top - radical.top;
        let mut size = Size::empty();
        let mut start = Q::ZERO;
        let (left, right) = self.span(body);
        let mut degree_position = None;
        if let Some(index) = degree {
            let degree = &self.slots[index].size;
            let before =
                font.dimension(scale, |v| v.radical_kern_before_degree, &Q::Small(5, 18))?;
            let after =
                font.dimension(scale, |v| v.radical_kern_after_degree, &Q::Small(-10, 18))?;
            start = add(&q(before), &add(&degree.width, &q(after))?.max(Q::ZERO))?;
            if !(0..=100).contains(&font.raise) {
                return Err(font.error("invalid radical degree raise percentage"));
            }
            let height = radical.top - radical.bottom;
            let raise = (height * i128::from(font.raise) + 50) / 100;
            let dy = radical.bottom + y + raise - degree.bottom;
            size.include(degree, dy);
            degree_position = Some((index, q(before), dy));
        }
        // The join clears the ink on the sign side of the radicand.
        // The far end of the rule covers any opposite overhang.
        let (sign_x, body_x) = if rtl {
            size.width = add(&add(&right, &radical.width)?, &start)?;
            (right.clone(), Q::ZERO)
        } else {
            let x = sub(&add(&start, &radical.width)?, &left)?;
            size.width = add(&x, &content.width)?;
            (start, x)
        };
        if let Some((index, mut x, dy)) = degree_position {
            if rtl {
                x = sub(&sub(&size.width, &x)?, &self.slots[index].size.width)?;
            }
            self.set(at, index, x, dy)?;
        }
        self.set(at, sign, sign_x, y)?;
        self.set(at, body, body_x.clone(), 0)?;
        size.include(&content, 0);
        size.include(&radical, y);
        size.ascent = size.ascent.max(top + extra);
        self.rule(at, add(&body_x, &left)?, add(&body_x, &right)?, bottom, top)?;
        Ok(size)
    }

    fn bar(&mut self, at: usize, body: usize, under: bool) -> Result<Size> {
        let node = &self.program.nodes[at];
        let font = &self.program.references[node.reference];
        let scale = node.style.scale(self.block);
        let thickness = font.thickness_at(
            scale,
            if under {
                |v| v.underbar_rule_thickness
            } else {
                |v| v.overbar_rule_thickness
            },
            "overbar or underbar rule requires positive thickness",
        )?;
        let gap = font.gap(
            scale,
            if under {
                |v| v.underbar_vertical_gap
            } else {
                |v| v.overbar_vertical_gap
            },
            narrow(3 * i128::from(thickness))?,
        )?;
        let extra = font.gap(
            scale,
            if under {
                |v| v.underbar_extra_descender
            } else {
                |v| v.overbar_extra_ascender
            },
            thickness,
        )?;
        let mut size = self.slots[body].size.clone();
        let (left, right) = self.span(body);
        let bottom = if under {
            size.bottom - gap - i128::from(thickness)
        } else {
            size.top + gap
        };
        let top = bottom + i128::from(thickness);
        self.rule(at, left, right, bottom, top)?;
        if under {
            size.bottom = bottom;
            size.descent = size.descent.max(extra - bottom);
        } else {
            size.top = top;
            size.ascent = size.ascent.max(top + extra);
        }
        Ok(size)
    }

    fn attachment(&self, size: &Size) -> Result<Q> {
        if let [Some(a), Some(b)] = size.edges {
            if a != b || matches!(&self.program.nodes[a].op,Op::Glyphs(g) if g.range.len()!=1) {
                return half(&size.width);
            }
            if let Some((attachment, scale, upem, _)) = self.edge(size, true) {
                if let Some(accent) = attachment.accent {
                    return text::scale_design(i64::from(accent), scale, upem);
                }
            }
            if !size.width.greater(&Q::ZERO) {
                if let Some((l, r)) = self.slots[a].ink_x {
                    return half(&add(&q(l), &q(r))?);
                }
            }
        }
        half(&size.width)
    }

    pub(super) fn accent(
        &mut self,
        at: usize,
        body: usize,
        mark: Accent,
        symbol: Option<usize>,
    ) -> Result<Size> {
        self.set(at, body, Q::ZERO, 0)?;
        let Some(symbol) = symbol else {
            return self.bar(at, body, mark == Accent::Underline);
        };
        let node = &self.program.nodes[at];
        let font = &self.program.references[node.reference];
        let scale = node.style.scale(self.block);
        let mut size = self.slots[body].size.clone();
        let (left, right) = self.span(body);
        let short = matches!(mark, Accent::Short(_));
        let target = if short { Q::ZERO } else { sub(&right, &left)? };
        let decoration = self.stretch(symbol, &target)?;
        let center = if short
            || matches!(mark, Accent::Wide('ˆ' | '˜' | '¯'))
                && size.edges[0].is_some()
                && size.edges[0] == size.edges[1]
        {
            self.attachment(&size)?
        } else {
            half(&add(&left, &right)?)?
        };
        let dx = sub(&center, &self.attachment(&decoration)?)?;
        let dy = match mark {
            Accent::Underbrace => {
                size.bottom
                    - font
                        .gap(scale, |v| v.stretch_stack_gap_above_min, 0)?
                        .max(1)
                    - decoration.top
            }
            Accent::Overbrace | Accent::Wide('→' | '←' | '↔') => {
                size.top
                    + font
                        .gap(scale, |v| v.stretch_stack_gap_below_min, 0)?
                        .max(1)
                    - decoration.bottom
            }
            _ => {
                let base = font.dimension(scale, |v| v.accent_base_height, &Q::Small(1, 2))?;
                // Preserve a font's designed accent gap on a lowercase base;
                // raise it with the ink of a taller or already accented box.
                let gap = (decoration.bottom - i128::from(base)).max(1);
                size.top + gap - decoration.bottom
            }
        };
        self.set(at, symbol, dx, dy)?;
        size.include(&decoration, dy);
        if matches!(mark, Accent::Overbrace | Accent::Underbrace) {
            size.edges = [None; 2];
        }
        Ok(size)
    }
}
