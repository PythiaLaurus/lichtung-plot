//! Link selected line-local geometry to its immutable shaped sources. Keep
//! visual paint order and logical reading order as indices into the same data.
use super::{
    storage, CanonicalBox, CanonicalCoordinate as Coord, CanonicalPoint, Color, Error, FinalStage,
};
use crate::layout::text::{
    inline::boxes::Fragment, ResolvedTextStyle, ShapedTextRun, TextInkBounds, TextLinePlan,
};

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalTextRun {
    pub(crate) origin: Option<CanonicalPoint>,
    pub(crate) glyphs: Vec<CanonicalPoint>,
    pub(crate) font_size: f64,
    pub(crate) family: Option<String>,
    source: Source,
}

#[derive(Debug, PartialEq, Copy, Clone)]
enum Source {
    Prose(usize),
    Object(usize, usize),
}

impl CanonicalTextRun {
    pub(crate) fn fragment<'a>(&self, line: &'a TextLinePlan) -> Option<&'a Fragment> {
        match self.source {
            Source::Prose(_) => None,
            Source::Object(i, j) => Some(&line.objects[i].runs[j]),
        }
    }

    pub(crate) fn shaped<'a>(&self, line: &'a TextLinePlan) -> &'a ShapedTextRun {
        match self.source {
            Source::Prose(i) => &line.runs[i],
            Source::Object(i, j) => &line.objects[i].runs[j].run,
        }
    }

    fn reading_key(&self, line: &TextLinePlan) -> (u32, usize, usize) {
        match self.source {
            Source::Prose(i) => (line.runs[i].source_span.start_byte, 0, 0),
            Source::Object(i, j) => (
                line.objects[i].span.start_byte,
                line.objects[i].runs[j].reading,
                j,
            ),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalRule {
    pub(crate) before_run: usize,
    pub(crate) bounds: CanonicalBox,
    pub(crate) paint: Color,
}

#[derive(Debug, PartialEq)]
pub(crate) struct CanonicalTextLine {
    pub(crate) origin: CanonicalPoint,
    pub(crate) runs: Vec<CanonicalTextRun>,
    pub(crate) rules: Vec<CanonicalRule>,
    pub(crate) order: Vec<usize>,
    pub(crate) isolate_runs: bool,
}

fn overflow() -> Error {
    Error::Render("planned text absolute placement overflowed".into())
}

impl CanonicalTextLine {
    pub(super) fn new(
        line: &TextLinePlan,
        style: &ResolvedTextStyle,
        x: i64,
        baseline: i64,
        height: f64,
        mut stage: Option<&mut FinalStage<'_>>,
    ) -> Result<Self, Error> {
        let origin = CanonicalPoint {
            x: Coord::from_quanta(x),
            y: Coord::from_quanta(baseline),
        }
        .inverted(height)?;
        let count = line
            .objects
            .iter()
            .try_fold(line.runs.len(), |count, obj| {
                count.checked_add(obj.runs.len()).ok_or_else(overflow)
            })?;
        let rule_count = line
            .runs
            .iter()
            .chain(
                line.objects
                    .iter()
                    .flat_map(|o| o.runs.iter().map(|f| &f.run)),
            )
            .try_fold(0usize, |count, r| {
                count
                    .checked_add(r.rules.iter().flatten().count())
                    .ok_or_else(overflow)
            })?;
        let rule_count = line.objects.iter().try_fold(rule_count, |count, obj| {
            count.checked_add(obj.rules.len()).ok_or_else(overflow)
        })?;
        let mut result = Self {
            origin,
            runs: storage(count, stage.as_deref_mut(), "prepared text runs")?,
            rules: storage(rule_count, stage.as_deref_mut(), "prepared text rules")?,
            order: storage(count, stage.as_deref_mut(), "prepared text run order")?,
            isolate_runs: line.selected_soft_hyphen.is_some()
                || count > 1
                || line
                    .runs
                    .iter()
                    .any(|run| run.bidi_level > 1 || run.direction != line.base_direction),
        };
        let mut objects = line.objects.iter().enumerate().peekable();
        for i in 0..=line.runs.len() {
            while let Some((index, object)) = objects.next_if(|(_, obj)| obj.before_run == i) {
                let mut rules = object.rules.iter().peekable();
                for j in 0..=object.runs.len() {
                    while let Some(rule) = rules.next_if(|r| r.before_run == j) {
                        result.rule(rule.bounds, rule.paint)?;
                    }
                    if let Some(fragment) = object.runs.get(j) {
                        result.run(
                            &fragment.run,
                            Source::Object(index, j),
                            style,
                            stage.as_deref_mut(),
                        )?;
                    }
                }
            }
            if let Some(run) = line.runs.get(i) {
                result.run(run, Source::Prose(i), style, stage.as_deref_mut())?;
            }
        }
        result.order.extend(0..count);
        result
            .order
            .sort_unstable_by_key(|&i| result.runs[i].reading_key(line));
        Ok(result)
    }

    fn point(&self, x: i64, y: i64) -> Result<CanonicalPoint, Error> {
        Ok(CanonicalPoint {
            x: Coord::from_quanta(self.origin.x.units().checked_add(x).ok_or_else(overflow)?),
            y: Coord::from_quanta(self.origin.y.units().checked_sub(y).ok_or_else(overflow)?),
        })
    }

    fn rule(&mut self, bounds: TextInkBounds, paint: Color) -> Result<(), Error> {
        crate::operation::check()?;
        let start = self.point(bounds.left, bounds.top)?;
        self.point(bounds.right, bounds.bottom)?;
        self.rules.push(CanonicalRule {
            before_run: self.runs.len(),
            paint,
            bounds: CanonicalBox {
                x: start.x,
                y: start.y,
                width: Coord::from_quanta(
                    bounds.right.checked_sub(bounds.left).ok_or_else(overflow)?,
                ),
                height: Coord::from_quanta(
                    bounds.top.checked_sub(bounds.bottom).ok_or_else(overflow)?,
                ),
            },
        });
        Ok(())
    }

    fn run(
        &mut self,
        run: &ShapedTextRun,
        source: Source,
        style: &ResolvedTextStyle,
        stage: Option<&mut FinalStage<'_>>,
    ) -> Result<(), Error> {
        let origin = run
            .glyphs
            .first()
            .map(|first| {
                self.point(
                    first
                        .glyph_origin_x_quanta
                        .checked_sub(first.x_offset_quanta)
                        .ok_or_else(overflow)?,
                    first
                        .glyph_origin_y_quanta
                        .checked_sub(first.y_offset_quanta)
                        .ok_or_else(overflow)?,
                )
            })
            .transpose()?;
        let mut glyphs = storage(run.glyphs.len(), stage, "prepared text glyph origins")?;
        for glyph in &run.glyphs {
            crate::operation::check()?;
            glyphs.push(self.point(glyph.glyph_origin_x_quanta, glyph.glyph_origin_y_quanta)?);
        }
        let (font_size, family, paint) = if let Some(local) = &run.style {
            (
                local.font_size(style.font_size)?,
                Some(local.stack.css()?),
                local.paint,
            )
        } else {
            (style.font_size, None, style.paint)
        };
        self.runs.push(CanonicalTextRun {
            origin,
            glyphs,
            font_size,
            family,
            source,
        });
        for &rule in run.rules.iter().flatten() {
            self.rule(rule, paint)?;
        }
        Ok(())
    }
}
