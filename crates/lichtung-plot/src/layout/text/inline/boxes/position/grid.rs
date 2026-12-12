//! A grid is one atomic box in its paragraph. The table in the formula
//! owns its shape; the program stores only the roots of authored cells.
use super::super::{rtl, GridPlan, PlacedCell, PlacedGrid};
use super::{add, half, narrow, q, sub, text, Layout, Result, Size, Slot, Q};
use crate::data::source::reserve_source;
use crate::text::math::{Align, Environment, Grid};

struct Column {
    start: Q,
    width: Q,
}

impl Column {
    fn include(&mut self, width: &Q) -> Result<()> {
        // A fixed bp space can overtake an em-sized cell during fitting.
        // Observe the sign change in the trial's rounding certificate, but
        // retain the exact winning advance for alignment and the outer pen.
        if sub(width, &self.width)?.ceil_i64("grid width difference")? > 0 {
            self.width = width.clone();
        }
        Ok(())
    }

    fn position(&self, align: Align, advance: &Q) -> Result<Q> {
        match align {
            Align::Left => Ok(self.start.clone()),
            Align::Center => add(&self.start, &half(&sub(&self.width, advance)?)?),
            Align::Right => add(&self.start, &sub(&self.width, advance)?),
        }
    }
}

fn alignment(grid: &Grid, i: usize, rtl: bool) -> Align {
    // Explicit array l/r are physical. Aligned pairs and cases use the
    // logical edges of their columns instead.
    match grid.align[i % grid.align.len()] {
        Align::Left if rtl && grid.environment == Environment::Array => Align::Right,
        Align::Right if rtl && grid.environment == Environment::Array => Align::Left,
        align => align,
    }
}

// Matrix columns have a quad between them (a third in smallmatrix).
// An aligned pair meets at a relation space. Only aligned adds a quad
// between pairs; alignedat leaves that space up to the author.
fn gap(environment: Environment, boundary: usize, em: &Q) -> Result<Q> {
    use Environment::{Aligned, AlignedAt, SmallMatrix, Split};
    match environment {
        SmallMatrix => em.multiply(&Q::Small(1, 3)),
        Aligned | AlignedAt | Split if boundary % 2 == 1 => em.multiply(&Q::Small(5, 18)),
        AlignedAt => Ok(Q::ZERO),
        _ => Ok(em.clone()),
    }
}

impl Layout<'_> {
    pub(super) fn grid(&mut self, at: usize, plan: &GridPlan) -> Result<Size> {
        let grid = plan.source()?;
        let node = &self.program.nodes[at];
        let font = &self.program.references[node.reference];
        let scale = node.style.scale(self.block);
        let (ascender, descender) = text::scaled_metrics(font.nominal, scale)?;
        let leading = font.gap(
            scale,
            |v| v.math_leading,
            text::scale_design(1, scale, 5)?.ceil_i64("grid row spacing")?,
        )?;

        // The array spec itself creates physical columns (and may end in
        // rules). A pair limit on alignedat is never a physical allocation.
        let mut count = if grid.environment == Environment::Array {
            grid.align.len()
        } else {
            0
        };
        for row in &grid.rows {
            crate::operation::check()?;
            count = count.max(row.len());
        }
        let mut columns = Vec::new();
        reserve_source(&mut columns, count)?;
        columns.resize_with(count, || Column {
            start: Q::ZERO,
            width: Q::ZERO,
        });
        let mut baselines = Vec::new();
        reserve_source(&mut baselines, grid.rows.len())?;
        let mut height = 0_i128;
        let mut cells = plan.cells.clone();
        for row in &grid.rows {
            let mut above = 0;
            let mut below = 0;
            for (column, child) in columns.iter_mut().zip(cells.by_ref().take(row.len())) {
                crate::operation::check()?;
                let size = &self.slots[child].size;
                column.include(&size.width)?;
                above = above.max(size.ascent).max(size.top);
                below = below.max(size.descent).max(-size.bottom);
                if size.ascent == 0 && size.descent == 0 {
                    // An authored empty cell still has a real line strut.
                    above = above.max(i128::from(ascender));
                    below = below.max(-i128::from(descender));
                }
            }
            if !baselines.is_empty() {
                height += leading;
            }
            baselines.push(height + above);
            height += above + below;
            narrow(height)?;
        }
        let top = if baselines.len() == 1
            && matches!(
                grid.environment,
                Environment::Display
                    | Environment::Gathered
                    | Environment::Aligned
                    | Environment::AlignedAt
                    | Environment::Split
            ) {
            baselines[0]
        } else {
            // Bare grids can use a centered baseline when no axis is
            // available. The enclosing fence still requires its own axis.
            let axis = if font.axis.is_some() {
                font.axis_at(scale)?
            } else {
                0
            };
            i128::from(axis) + (height + 1) / 2
        };
        let bottom = top - height;
        let rtl = rtl(&plan.run);
        let width = self.grid_columns(at, grid, &mut columns, bottom, top, rtl)?;
        let mut cells = plan.cells.clone();
        for (row, baseline) in grid.rows.iter().zip(baselines) {
            for (i, child) in cells.by_ref().take(row.len()).enumerate() {
                crate::operation::check()?;
                let advance = &self.slots[child].size.width;
                let start = columns[i].position(alignment(grid, i, rtl), advance)?;
                let x = if rtl {
                    sub(&sub(&width, &start)?, advance)?
                } else {
                    start
                };
                self.set(at, child, x, top - baseline)?;
            }
        }
        Ok(Size {
            width,
            top,
            bottom,
            ascent: top.max(0),
            descent: (-bottom).max(0),
            edges: [None; 2],
        })
    }

    fn grid_columns(
        &mut self,
        at: usize,
        grid: &Grid,
        columns: &mut [Column],
        bottom: i128,
        top: i128,
        rtl: bool,
    ) -> Result<Q> {
        let node = &self.program.nodes[at];
        let font = &self.program.references[node.reference];
        let scale = node.style.scale(self.block);
        let em = text::scale_design(1, scale, 1)?;
        let mut x = Q::ZERO;
        let mut rules = grid.rules.iter().copied().peekable();
        let mut starts = Vec::new();
        reserve_source(&mut starts, grid.rules.len())?;
        let thickness = if grid.rules.is_empty() {
            Q::ZERO
        } else {
            q(font
                .default_rule(scale, "array separator requires positive rule thickness")?
                .nearest_even_i64("array separator thickness")?)
        };
        // One pass through ordered boundaries, including both outer edges.
        // Runs of bars have two rule thicknesses of clear space between
        // strokes, with half a quad on each side that borders a cell.
        let count = columns.len();
        for boundary in 0..=count {
            crate::operation::check()?;
            if rules.peek() == Some(&boundary) {
                if boundary != 0 {
                    x = add(&x, &half(&em)?)?;
                }
                while rules.peek() == Some(&boundary) {
                    rules.next();
                    crate::operation::check()?;
                    starts.push(x.clone());
                    x = add(&x, &thickness)?;
                    if rules.peek() == Some(&boundary) {
                        x = add(&x, &add(&thickness, &thickness)?)?;
                    }
                }
                if boundary != count {
                    x = add(&x, &half(&em)?)?;
                }
            } else if boundary != 0 && boundary != count {
                x = add(&x, &gap(grid.environment, boundary, &em)?)?;
            }
            if let Some(column) = columns.get_mut(boundary) {
                column.start = x.clone();
                x = add(&x, &column.width)?;
            }
        }
        for start in starts {
            let left = if rtl {
                sub(&sub(&x, &start)?, &thickness)?
            } else {
                start
            };
            self.rule(at, left.clone(), add(&left, &thickness)?, bottom, top)?;
        }
        Ok(x)
    }
}

impl GridPlan {
    // The parent has its absolute origin; its children still have relative
    // positions. Retain the same rounded origins the paint pass will use.
    pub(super) fn placement(
        &self,
        slot: &Slot,
        children: &[Slot],
        index: usize,
        first_rule: usize,
    ) -> Result<PlacedGrid> {
        let grid = self.source()?;
        let mut rows = Vec::new();
        reserve_source(&mut rows, grid.rows.len())?;
        let mut cells = self.cells.clone();
        for row in &grid.rows {
            let mut positioned = Vec::new();
            reserve_source(&mut positioned, row.len())?;
            for (&node, child) in row.iter().zip(&mut cells) {
                crate::operation::check()?;
                let cell = &children[child - index - 1];
                positioned.push(PlacedCell {
                    node,
                    x: add(&slot.x, &cell.x)?.nearest_even_i64("grid cell origin")?,
                    baseline: narrow(i128::from(slot.y) + i128::from(cell.y))?,
                    advance: cell.size.width.nearest_even_i64("grid cell advance")?,
                });
            }
            rows.push(positioned);
        }
        Ok(PlacedGrid {
            formula: self.run.clone(),
            node: self.node,
            first_rule,
            rows,
        })
    }
}
