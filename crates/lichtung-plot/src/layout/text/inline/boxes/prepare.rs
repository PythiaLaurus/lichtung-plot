//! Lower the already validated AST to shaped leaves and box constraints.
//! Every edge points forward. Neither pass uses the call stack for nesting.

use super::super::{self as inline, Pairs, Styles};
use super::breaks::{Contribution, Edge};
use super::{
    alphabet, mirror, push, rtl, script, text, Alphabet, Attachment, Class, Error, Formula, Glyphs,
    Id, Kind, Length, Level, Limits, Node, Object, Op, PreparedFontEnvironment, Program, Reference,
    Result, Source, Style, TextPlanError, TextRun, TextSourceSpan, Q,
};
use super::{
    stretch::{Outline, Role},
    Accent, GridPlan, Symbol,
};
use crate::data::source::reserve_source;
use crate::font::canonical::{self, ShapingDirection};
use crate::text::math::{Environment, Pair};
use std::{ops::Range, sync::Arc};
use unicode_bidi::{BidiClass, BidiDataSource, ParagraphBidiInfo};
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

struct Expression<'a> {
    tree: &'a Formula,
    run: &'a TextRun,
    parent: &'a Style,
    classes: &'a [Option<Class>],
    selection: Range<usize>,
    edges: &'a [Edge],
}
impl Expression<'_> {
    // A discretionary command has no shaping presence. In particular it
    // must not turn a single ligature or kerned run into adjacent boxes.
    fn group_end(
        &self,
        items: &[Id],
        start: usize,
        level: Level,
        last: &mut Option<Class>,
    ) -> Result<usize> {
        let mut end = start + 1;
        let rtl = rtl(self.run);
        if mergeable(&self.tree.nodes[items[start]].kind, rtl) {
            for (i, &id) in items.iter().enumerate().skip(end) {
                crate::operation::check()?;
                let kind = &self.tree.nodes[id].kind;
                if matches!(kind, Kind::AllowBreak) {
                    continue;
                }
                if !mergeable(kind, rtl) {
                    if rtl && self.ends_number(items[end - 1], kind) {
                        *last = Some(Class::Number);
                        end = i + 1;
                    }
                    break;
                }
                let class = self.classes[id].expect("atom");
                if spacing(*last, class, level) != 0 {
                    break;
                }
                *last = Some(class);
                end = i + 1;
            }
        }
        Ok(end)
    }

    // TeX attaches the trailing scripts to the last digit. In RTL, shape
    // that digit with the preceding number before placing the scripts on
    // the left, retaining the individual atom IDs and any internal cuts.
    fn ends_number(&self, previous: Id, kind: &Kind) -> bool {
        let Kind::Scripts { base, left, .. } = kind else {
            return false;
        };
        let number = |id: Id| {
            matches!(
                self.tree.nodes[id].kind,
                Kind::Atom {
                    class: Class::Number,
                    ..
                }
            )
        };
        *left == Pair::default()
            && number(*base)
            && (number(previous)
                || matches!(&self.tree.nodes[previous].kind, Kind::Atom { text,.. } if text == "."))
    }
}

struct Builder<'a> {
    env: &'a PreparedFontEnvironment,
    program: Program,
    partial: bool,
    pending: Vec<(usize, Arc<Object>, Level)>,
}

#[derive(Clone, Copy)]
struct Context {
    level: Level,
    cramped: bool,
    alphabet: Option<Alphabet>,
}

// Compact stacks establish script style, including in an operator limit:
// they must not apply the script scale twice. Preserve a smaller context.
fn grid_level(environment: Environment, level: Level, raw_lines: bool) -> Level {
    use Environment::{
        Aligned, AlignedAt, Array, Cases, Display, Gathered, Matrix, SmallMatrix, Split, Substack,
    };
    if matches!(level, Level::Script | Level::ScriptScript) || raw_lines {
        return level;
    }
    match environment {
        Matrix | Array | Cases => Level::Inline,
        Aligned | AlignedAt | Gathered | Split | Display => Level::Display,
        SmallMatrix | Substack => Level::Script,
    }
}

impl Context {
    fn cramped(self) -> Self {
        Self {
            cramped: true,
            ..self
        }
    }
    fn degree(self) -> Self {
        Self {
            level: Level::ScriptScript,
            ..self
        }
    }
}

impl Style {
    fn construction(&self) -> Self {
        // A connector isn't an independent text decoration.
        Self {
            underline: false,
            strike: false,
            ..self.math_reference()
        }
    }
}

pub(super) fn compile(
    env: &PreparedFontEnvironment,
    object: &Object,
    pieces: Range<usize>,
) -> Result<Program> {
    let mut builder = Builder {
        env,
        partial: pieces != (0..object.pieces()),
        program: Program {
            contributions: Vec::new(),
            nodes: Vec::new(),
            order: Vec::new(),
            references: Vec::new(),
        },
        pending: Vec::new(),
    };
    let root = builder.alloc(0, Arc::new(object.style.clone()), Level::Inline, false)?;
    builder.object(root, object, Level::Inline, pieces)?;
    while let Some((index, nested, level)) = builder.pending.pop() {
        crate::operation::check()?;
        builder.object(index, &nested, level, 0..1)?;
    }
    let nodes = &mut builder.program.nodes;
    builder.program.order = traversal(nodes, false)?;
    for (rank, index) in traversal(nodes, true)?.into_iter().enumerate() {
        nodes[index].reading = rank;
    }
    Ok(builder.program)
}

impl Builder<'_> {
    fn alloc(
        &mut self,
        reference: usize,
        style: Arc<Style>,
        level: Level,
        cramped: bool,
    ) -> Result<usize> {
        let index = self.program.nodes.len();
        push(
            &mut self.program.nodes,
            Node {
                // Expression siblings are scheduled in declaration order.
                // Paragraph siblings instead use their logical byte offset.
                reading: index,
                op: Op::Row(Vec::new()),
                style,
                reference,
                level,
                cramped,
            },
        )?;
        Ok(index)
    }

    fn reference(&mut self, style: &Style) -> Result<usize> {
        let style = style.math_reference();
        self.env
            .admit_text(&style.stack, style.request(), "", None)?;
        let face = self
            .env
            .prepared_pair(&style.stack, style.request())?
            .ok_or(TextPlanError::MissingPreparedPair)?
            .primary;
        if let Some(index) = self.program.references.iter().position(|r| r.face == face) {
            return Ok(index);
        }
        let index = self.program.references.len();
        push(
            &mut self.program.references,
            Reference::read(self.env, face)?,
        )?;
        Ok(index)
    }

    fn object(
        &mut self,
        index: usize,
        object: &Object,
        inherited: Level,
        pieces: Range<usize>,
    ) -> Result<()> {
        let reference = self.reference(&object.style)?;
        self.program.nodes[index].reference = reference;
        let style = object.style.undisplaced();
        let body = self.alloc(reference, Arc::new(style.clone()), inherited, false)?;
        self.program.nodes[index].op = Op::Shift(body);
        let run = &object.run;
        if let Some(value) = run.get_formula() {
            self.program.nodes[body].op = Op::Image(super::Graphic::prepare(run, value)?);
            return Ok(());
        }
        if let TextRun::Math(leaf) = run {
            let level = run.get_math_style().expect("formula");
            let mut parent = style;
            if matches!(inherited, Level::Script | Level::ScriptScript) {
                parent.size = parent.size.multiply(&reciprocal(
                    &self.program.references[reference].factor(inherited)?,
                )?)?;
            }
            let level = if level == Level::Inline {
                inherited
            } else {
                level
            };
            let tree = leaf.formula()?;
            let first = pieces.start.checked_sub(1).map(|i| object.edges[i]);
            let end = object.edges.get(pieces.end - 1).map_or_else(
                || match &tree.nodes[tree.root].kind {
                    Kind::Row(items) => items.len(),
                    _ => 0,
                },
                |e| e.item,
            );
            let expression = Expression {
                tree,
                run,
                parent: &parent,
                classes: &object.classes,
                selection: first.map_or(0, |e| e.item)..end,
                edges: &object.edges[pieces.start..pieces.end - 1],
            };
            return self.formula(
                body,
                &expression,
                first.map_or(level, |e| e.level),
                reference,
            );
        }
        let mut child = |run: &TextRun, level| -> Result<usize> {
            let mut parent = style.clone();
            let font = &self.program.references[reference];
            if level != inherited {
                parent.size = parent
                    .size
                    .multiply(&font.factor(level)?)?
                    .multiply(&reciprocal(&font.factor(inherited)?)?)?;
            }
            let mut source = Source {
                declaration: run.clone(),
                display: String::new(),
                atoms: Vec::new(),
                pairs: Vec::new(),
            };
            let mut spans = Vec::new();
            inline::append(run, &parent, &mut source.display, &mut spans, false)?;
            let root = Arc::new(parent);
            let styles = Styles::new(root.clone(), spans, &source.display)?;
            let at = self.alloc(reference, root, level, false)?;
            self.paragraph(at, source, &styles, Flow::Prose)?;
            Ok(at)
        };
        let base = child(run.get_base().expect("script base"), inherited)?;
        let mut sides = [[None; 2]; 2];
        for (side, pair) in sides.iter_mut().zip([
            [run.get_left_subscript(), run.get_left_superscript()],
            [run.get_subscript(), run.get_superscript()],
        ]) {
            for (slot, value) in side.iter_mut().zip(pair) {
                if let Some(value) = value {
                    *slot = Some(child(value, script(inherited))?);
                }
            }
        }
        self.program.nodes[body].op = Op::Scripts {
            base,
            sides,
            rtl: false,
            limits: None,
        };
        Ok(())
    }

    fn formula(
        &mut self,
        root: usize,
        expression: &Expression<'_>,
        level: Level,
        reference: usize,
    ) -> Result<()> {
        let Expression {
            tree, run, parent, ..
        } = *expression;
        let mut work = Vec::new();
        push(
            &mut work,
            (
                root,
                tree.root,
                Context {
                    level,
                    alphabet: None,
                    cramped: false,
                },
            ),
        )?;
        while let Some((at, id, mut ctx)) = work.pop() {
            crate::operation::check()?;
            let kind = &tree.nodes[id].kind;
            let ends = match kind {
                Kind::Fraction { options, .. } => {
                    ctx.level = options.level.unwrap_or(ctx.level);
                    (options.left, options.right)
                }
                Kind::Grid(grid) => {
                    // Only a top-level explicit row break makes the grid
                    // itself the root (named environments live in a row).
                    ctx.level = grid_level(grid.environment, ctx.level, id == tree.root);
                    (grid.left, grid.right)
                }
                _ => (None, None),
            };
            let style = self.scaled(parent, reference, ctx.level)?;
            let node = &mut self.program.nodes[at];
            node.level = ctx.level;
            node.cramped = ctx.cramped;
            node.style = style.clone();
            if let Kind::Atom { text, class } = kind {
                if matches!(class, Class::Operator(_))
                    && ctx.level == Level::Display
                    && text.chars().count() == 1
                {
                    let (c, style) = alphabet::select(
                        self.env,
                        &style,
                        *class,
                        ctx.alphabet,
                        text.chars().next().unwrap(),
                    )?;
                    self.env
                        .admit_text(&style.stack, style.request(), "", None)?;
                    let symbol = Symbol::prepare(self.env, &style, run, id, Role::Operator, c)?;
                    self.program.nodes[at].style = Arc::new(style);
                    self.program.nodes[at].op = Op::Stretch(Box::new(symbol));
                } else {
                    self.atoms(at, expression, &[id], ctx, &mut work)?;
                }
                continue;
            }
            let inner = if ends == (None, None) {
                at
            } else {
                let body = self.alloc(reference, style.clone(), ctx.level, ctx.cramped)?;
                self.program.nodes[at].op = self.fence(at, run, id, body, ends.0, ends.1)?;
                body
            };
            self.program.nodes[inner].op = if let Kind::Grid(grid) = kind {
                // All roots precede their descendants. No padding through
                // grid.columns: alignedat may declare enormous unused tails.
                let start = self.program.nodes.len();
                for &cell in grid.rows.iter().flatten() {
                    let child = self.alloc(reference, style.clone(), ctx.level, ctx.cramped)?;
                    push(&mut work, (child, cell, ctx))?;
                }
                Op::Grid(GridPlan {
                    run: run.clone(),
                    node: id,
                    cells: start..self.program.nodes.len(),
                })
            } else {
                self.expression_node(inner, id, ctx, expression, &mut work)?
            };
        }
        Ok(())
    }

    fn symbol(&mut self, at: usize, run: &TextRun, id: Id, role: Role, c: char) -> Result<usize> {
        let node = &self.program.nodes[at];
        let style = node.style.construction();
        let symbol = Symbol::prepare(self.env, &style, run, id, role, c)?;
        let index = self.alloc(node.reference, Arc::new(style), node.level, node.cramped)?;
        self.program.nodes[index].op = Op::Stretch(Box::new(symbol));
        Ok(index)
    }

    fn fence(
        &mut self,
        at: usize,
        run: &TextRun,
        id: Id,
        body: usize,
        left: Option<char>,
        right: Option<char>,
    ) -> Result<Op> {
        let left = left
            .map(|c| self.symbol(at, run, id, Role::Left, c))
            .transpose()?;
        let right = right
            .map(|c| self.symbol(at, run, id, Role::Right, c))
            .transpose()?;
        let ends = if rtl(run) {
            [right, left]
        } else {
            [left, right]
        };
        Ok(Op::Fence { body, ends })
    }

    fn expression_node(
        &mut self,
        at: usize,
        id: Id,
        ctx: Context,
        expression: &Expression<'_>,
        work: &mut Vec<(usize, Id, Context)>,
    ) -> Result<Op> {
        let Expression {
            run, tree, classes, ..
        } = *expression;
        let kind = &tree.nodes[id].kind;
        let node = &self.program.nodes[at];
        let reference = node.reference;
        let style = node.style.clone();
        let mut schedule = |child, context| -> Result<usize> {
            let index = self.alloc(reference, style.clone(), ctx.level, false)?;
            push(work, (index, child, context))?;
            Ok(index)
        };
        Ok(match kind {
            Kind::Row(items) => self.row(at, items, ctx, expression, work, id == tree.root)?,
            Kind::Alphabet { alphabet, body } => Op::Shift(schedule(
                *body,
                Context {
                    alphabet: Some(*alphabet),
                    ..ctx
                },
            )?),
            Kind::Space(value) => Op::Space(*value),
            Kind::Overlay { mode, body } => Op::Overlay(*mode, schedule(*body, ctx)?),
            Kind::Scripts { base, .. } | Kind::UnderOver { base, .. } => {
                let class = match tree.nodes[*base].kind {
                    Kind::Accent {
                        mark: Accent::Overbrace | Accent::Underbrace,
                        ..
                    } => Some(Class::Operator(Limits::Always)),
                    _ => classes[*base],
                };
                math_scripts(
                    kind,
                    schedule(*base, ctx)?,
                    class,
                    ctx,
                    rtl(run),
                    &mut schedule,
                )?
            }
            Kind::Radical { body, index } => {
                let body = schedule(*body, ctx.cramped())?;
                let degree = index.map(|i| schedule(i, ctx.degree())).transpose()?;
                let sign = self.symbol(at, run, id, Role::Radical, '√')?;
                Op::Radical {
                    run: run.clone(),
                    node: id,
                    body,
                    degree,
                    sign,
                }
            }
            Kind::Accent { mark, body } => {
                let inner = if matches!(mark, Accent::Underline | Accent::Underbrace) {
                    ctx
                } else {
                    ctx.cramped()
                };
                let body = schedule(*body, inner)?;
                let symbol = accent_char(*mark)
                    .map(|c| self.symbol(at, run, id, Role::Accent(*mark), c))
                    .transpose()?;
                Op::Accent {
                    run: run.clone(),
                    node: id,
                    body,
                    mark: *mark,
                    symbol,
                }
            }
            Kind::Fenced { left, body, right } => {
                let body = schedule(*body, ctx)?;
                self.fence(at, run, id, body, *left, *right)?
            }
            Kind::Middle(Some(c)) => {
                let style = style.construction();
                let symbol = Symbol::prepare(self.env, &style, run, id, Role::Middle, *c)?;
                self.program.nodes[at].style = Arc::new(style);
                Op::Stretch(Box::new(symbol))
            }
            Kind::Middle(None) => Op::Row(Vec::new()),
            Kind::Fraction {
                numerator,
                denominator,
                options,
            } => fraction(
                run,
                id,
                ctx,
                (*numerator, *denominator),
                options.rule,
                &mut schedule,
            )?,
            _ => {
                return Err(Error::Data(
                    format!("unsupported math construct at {:?}", tree.nodes[id].span).into(),
                )
                .into())
            }
        })
    }
    fn row(
        &mut self,
        at: usize,
        items: &[Id],
        mut ctx: Context,
        expression: &Expression<'_>,
        work: &mut Vec<(usize, Id, Context)>,
        outer: bool,
    ) -> Result<Op> {
        let reference = self.program.nodes[at].reference;
        let Expression {
            tree,
            run,
            parent,
            classes,
            ..
        } = *expression;
        let offset = if outer { expression.selection.start } else { 0 };
        let items = if outer {
            &items[expression.selection.clone()]
        } else {
            items
        };
        let cuts = if outer { expression.edges } else { &[] };
        let mut piece = 0;
        let mut row = Vec::new();
        let mut previous = None;
        let mut start = 0;
        while start < items.len() {
            crate::operation::check()?;
            let next = items[start];
            if matches!(tree.nodes[next].kind, Kind::AllowBreak) {
                start += 1;
                continue;
            }
            while cuts
                .get(piece)
                .is_some_and(|edge| edge.item <= offset + start)
            {
                piece += 1;
            }
            if let Kind::Style(level) = tree.nodes[next].kind {
                ctx.level = level;
                start += 1;
                continue;
            }
            let current = classes[next];
            let style = self.scaled(parent, reference, ctx.level)?;
            if let Some(class) = current {
                let gap = spacing(previous, class, ctx.level);
                if gap != 0 {
                    let space = self.alloc(reference, style.clone(), ctx.level, false)?;
                    self.program.nodes[space].op = Op::Space(Length::Mu(f64::from(gap)));
                    if !cuts.is_empty() {
                        push(
                            &mut self.program.contributions,
                            Contribution {
                                slot: space,
                                piece,
                                inside: Vec::new(),
                            },
                        )?;
                    }
                    push(&mut row, space)?;
                }
                previous = Some(class);
            }
            let end = expression.group_end(items, start, ctx.level, &mut previous)?;
            let index = self.alloc(reference, style, ctx.level, ctx.cramped)?;
            if end > start + 1 {
                self.atoms(index, expression, &items[start..end], ctx, work)?;
            } else {
                push(work, (index, next, ctx))?;
            }
            if !cuts.is_empty() {
                let mut contribution = Contribution {
                    slot: index,
                    piece,
                    inside: Vec::new(),
                };
                while let Some(edge) = cuts.get(piece).filter(|edge| edge.item < offset + end) {
                    let right = match tree.nodes[edge.right].kind {
                        Kind::Scripts { base, .. } => base,
                        _ => edge.right,
                    };
                    push(&mut contribution.inside, right)?;
                    piece += 1;
                }
                push(&mut self.program.contributions, contribution)?;
            }
            push(&mut row, index)?;
            start = end;
        }
        // The slots are now physical, including implicit glue. Break edges,
        // contributions and the expression remain in logical order.
        if rtl(run) {
            row.reverse();
        }
        Ok(Op::Row(row))
    }

    fn scaled(&self, parent: &Style, reference: usize, level: Level) -> Result<Arc<Style>> {
        let mut style = parent.clone();
        style.size = style
            .size
            .multiply(&self.program.references[reference].factor(level)?)?;
        Ok(Arc::new(style))
    }

    fn atoms(
        &mut self,
        mut at: usize,
        expression: &Expression<'_>,
        items: &[Id],
        ctx: Context,
        work: &mut Vec<(usize, Id, Context)>,
    ) -> Result<()> {
        let Expression { tree, run, .. } = *expression;
        let mut source = Source {
            declaration: run.clone(),
            display: String::new(),
            atoms: Vec::new(),
            pairs: Vec::new(),
        };
        let mut spans = Vec::new();
        let parent = self.program.nodes[at].style.clone();
        let mut flow = Flow::Token;
        let mut base_style: Option<Arc<Style>> = None;
        for &item in items {
            crate::operation::check()?;
            let kind = &tree.nodes[item].kind;
            let id = if let Kind::Scripts { base, .. } = kind {
                let reference = self.program.nodes[at].reference;
                let digits = self.alloc(reference, parent.clone(), ctx.level, ctx.cramped)?;
                self.program.nodes[at].op = math_scripts(
                    kind,
                    digits,
                    Some(Class::Number),
                    ctx,
                    true,
                    &mut |child, context| {
                        let index =
                            self.alloc(reference, parent.clone(), context.level, context.cramped)?;
                        push(work, (index, child, context))?;
                        Ok(index)
                    },
                )?;
                at = digits;
                *base
            } else {
                item
            };
            let Kind::Atom { text, class } = &tree.nodes[id].kind else {
                // Explicit opportunities are transparent to shaping.
                debug_assert!(matches!(tree.nodes[id].kind, Kind::AllowBreak));
                continue;
            };
            flow = Flow::for_atom(*class, text, rtl(run));
            for (byte, c) in text.char_indices() {
                crate::operation::check()?;
                let (c, style) = if let Some(base) = base_style.as_ref().filter(|_| {
                    c.general_category_group() == GeneralCategoryGroup::Mark
                        || crate::text::is_nonpainting_control(c)
                }) {
                    (c, base.clone())
                } else {
                    let (c, style) = alphabet::select(self.env, &parent, *class, ctx.alphabet, c)?;
                    let style = Arc::new(style);
                    base_style = Some(style.clone());
                    (c, style)
                };
                let c = if flow == Flow::Paired {
                    mirror::paired(c).unwrap_or(c)
                } else {
                    c
                };
                push(&mut source.atoms, (source.display.len(), id, byte))?;
                source
                    .display
                    .try_reserve(c.len_utf8())
                    .map_err(|_| TextPlanError::Allocation("math atom display"))?;
                source.display.push(c);
                inline::push(&mut spans, source.display.len(), style, None)?;
            }
        }
        let styles = Styles::new(parent, spans, &source.display)?;
        self.paragraph(at, source, &styles, flow)
    }

    fn paragraph(
        &mut self,
        at: usize,
        mut source: Source,
        styles: &Styles,
        flow: Flow,
    ) -> Result<()> {
        let value = &source.display;
        if value
            .chars()
            .any(crate::text::is_nonrendering_mandatory_break)
        {
            return Err(Error::Data(
                "explicit line break inside an atomic script or math token".into(),
            )
            .into());
        }
        let span = TextSourceSpan::new(0, value.len())?;
        // Admission stores source strings. All units in a candidate
        // already belong to the full formula; retaining every trial
        // substring would cost quadratic space for shrinking views.
        if !self.partial {
            styles.admit(value, self.env, None, false)?;
        }
        let pairs = Pairs::admitted(self.env, styles)?;
        if value.is_empty() {
            self.program.nodes[at].op =
                Op::Empty(self.env.face_metrics(pairs.at(Some(styles), 0).primary)?);
            return Ok(());
        }
        let (bidi, target) = flow.paragraph(value);
        let (items, _) = text::selected_paragraph_items(&pairs, value, 0, Some(styles))?;
        source.pairs =
            crate::data::source::collect_source(pairs.pairs.into_iter().map(|p| Ok(p.provenance)))?;
        let source = Arc::new(source);
        let value = &source.display;
        let (levels, visual) = text::line_visual_runs(&bidi, value, span.range())?;
        let mut row = Vec::new();
        let level = self.program.nodes[at].level;
        let reference = self.program.nodes[at].reference;
        for range in visual {
            let embedding = levels[range.start];
            let rtl = embedding.is_rtl();
            let mut groups = text::itemize_bidi_run(&items, 0, range)?;
            if rtl {
                groups.reverse();
            }
            let direction = if rtl {
                ShapingDirection::RightToLeft
            } else {
                ShapingDirection::LeftToRight
            };
            for group in groups {
                let range = group.span.range();
                if let Some(object) = styles.object(range.start) {
                    let index =
                        self.alloc(reference, Arc::new(object.style.clone()), level, false)?;
                    self.program.nodes[index].reading = range.start;
                    push(&mut self.pending, (index, object.clone(), level))?;
                    push(&mut row, index)?;
                    continue;
                }
                let shaped = text::shape_group(
                    self.env,
                    value,
                    span,
                    group,
                    direction,
                    Some(styles),
                    target,
                )?;
                if matches!(target, text::ShapeTarget::Math) {
                    verify_math_glyphs(
                        self.env,
                        &shaped,
                        &value[range.clone()],
                        styles.style(range.start),
                    )?;
                }
                let shaped = Arc::new(shaped);
                let mut cursor = if rtl { range.end } else { range.start };
                let mut first = 0;
                while cursor != if rtl { range.start } else { range.end } {
                    let piece = text::paint_piece(value, group, &shaped, Some(styles), cursor)?;
                    cursor = if rtl {
                        piece.span.range().start
                    } else {
                        piece.span.range().end
                    };
                    let style = piece.style.expect("styled box").clone();
                    let end = first + piece.glyphs.len();
                    let glyphs = Glyphs::from_piece(
                        self.env,
                        source.clone(),
                        shaped.clone(),
                        &piece,
                        first..end,
                        embedding.number(),
                    )?;
                    let index = self.alloc(reference, style, level, false)?;
                    self.program.nodes[index].reading = piece.span.range().start;
                    self.program.nodes[index].op = Op::Glyphs(Box::new(glyphs));
                    push(&mut row, index)?;
                    first = end;
                }
            }
        }
        self.program.nodes[at].op = Op::Row(row);
        Ok(())
    }
}

fn accent_char(mark: Accent) -> Option<char> {
    match mark {
        Accent::Short(c) | Accent::Wide(c) => Some(c),
        Accent::Overbrace => Some('⏞'),
        Accent::Underbrace => Some('⏟'),
        Accent::Overline | Accent::Underline => None,
    }
}

fn fraction(
    run: &TextRun,
    id: Id,
    ctx: Context,
    (numerator, denominator): (Id, Id),
    rule: Option<Length>,
    schedule: &mut impl FnMut(Id, Context) -> Result<usize>,
) -> Result<Op> {
    let level = if ctx.level == Level::Display {
        Level::Inline
    } else {
        script(ctx.level)
    };
    Ok(Op::Fraction {
        run: run.clone(),
        node: id,
        numerator: schedule(numerator, Context { level, ..ctx })?,
        denominator: schedule(
            denominator,
            Context {
                level,
                cramped: true,
                ..ctx
            },
        )?,
        rule,
    })
}

fn math_scripts(
    kind: &Kind,
    base: usize,
    class: Option<Class>,
    ctx: Context,
    rtl: bool,
    schedule: &mut impl FnMut(Id, Context) -> Result<usize>,
) -> Result<Op> {
    let (left, right, limits) = match kind {
        Kind::Scripts { left, right, .. } => {
            let limits = match class {
                Some(Class::Operator(l) | Class::Function(l)) => {
                    l == Limits::Always || (l == Limits::Display && ctx.level == Level::Display)
                }
                _ => false,
            };
            (*left, *right, limits)
        }
        Kind::UnderOver { marks, .. } => (Pair::default(), *marks, true),
        _ => unreachable!(),
    };
    let mut sides = [[None; 2]; 2];
    for (side, pair) in sides.iter_mut().zip([left, right]) {
        for (i, child) in [pair.lower, pair.upper].into_iter().enumerate() {
            if let Some(child) = child {
                side[i] = Some(schedule(
                    child,
                    Context {
                        level: script(ctx.level),
                        cramped: i == 0 || ctx.cramped,
                        ..ctx
                    },
                )?);
            }
        }
    }
    if rtl {
        sides.swap(0, 1);
    }
    Ok(Op::Scripts {
        base,
        sides,
        rtl,
        limits: limits.then_some(usize::from(!rtl)),
    })
}

fn reciprocal(factor: &Q) -> Result<Q> {
    let Q::Small(n, d) = factor else {
        unreachable!("bounded script percentages")
    };
    Q::new(*d, *n)
}

// A run of adjacent variables is a product in math order, not a Latin
// word. Keep normal Unicode handling for numbers, separators, marks and
// controls. Paired operators are separate, already resolved tokens.
struct RtlMath;

impl BidiDataSource for RtlMath {
    fn bidi_class(&self, c: char) -> BidiClass {
        match unicode_bidi::bidi_class(c) {
            BidiClass::L if c.general_category_group() == GeneralCategoryGroup::Number => {
                BidiClass::EN
            }
            BidiClass::L => BidiClass::R,
            class => class,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Prose,
    Token,
    Paired,
    RtlAtoms,
}

impl Flow {
    fn for_atom(class: Class, value: &str, rtl: bool) -> Self {
        if class == Class::Text {
            return Self::Prose;
        }
        if !rtl || matches!(class, Class::Function(_)) {
            return Self::Token;
        }
        // A multi-letter MathML identifier is one name, unlike the
        // variables in a product. Preserve the name's internal order.
        if class == Class::Ordinary
            && value
                .starts_with(|c: char| c.general_category_group() == GeneralCategoryGroup::Letter)
            && value.chars().nth(1).is_some()
        {
            return Self::Token;
        }
        if value.starts_with(|c: char| mirror::paired(c).is_some()) {
            Self::Paired
        } else {
            Self::RtlAtoms
        }
    }

    fn paragraph(self, value: &str) -> (text::ParagraphBidiData, text::ShapeTarget) {
        let info = match self {
            Self::Prose => ParagraphBidiInfo::new(value, None),
            Self::RtlAtoms => ParagraphBidiInfo::new_with_data_source(
                &RtlMath,
                value,
                Some(unicode_bidi::Level::rtl()),
            ),
            // Paired glyphs were resolved before face admission. Do not
            // ask the RTL shaper to mirror the substituted scalar again.
            Self::Token | Self::Paired => {
                ParagraphBidiInfo::new(value, Some(unicode_bidi::Level::ltr()))
            }
        };
        let target = if self == Self::Prose {
            text::ShapeTarget::Prose(None)
        } else {
            text::ShapeTarget::Math
        };
        (text::ParagraphBidiData::from(info), target)
    }
}

fn mergeable(kind: &Kind, rtl: bool) -> bool {
    let Kind::Atom { text, class } = kind else {
        return false;
    };
    matches!(class, Class::Variable | Class::Ordinary | Class::Number)
        && (!rtl || Flow::for_atom(*class, text, rtl) == Flow::RtlAtoms)
}

pub(super) fn classify(tree: &Formula) -> Result<Vec<Option<Class>>> {
    let mut classes = Vec::new();
    reserve_source(&mut classes, tree.nodes.len())?;
    for node in &tree.nodes {
        crate::operation::check()?;
        classes.push(match &node.kind {
            Kind::Atom { class, .. } => Some(*class),
            Kind::Scripts { base, .. }
            | Kind::UnderOver { base, .. }
            | Kind::Alphabet { body: base, .. } => classes[*base],
            Kind::Middle(Some(_)) => Some(Class::Relation),
            Kind::Middle(None) | Kind::Space(_) | Kind::Style(_) | Kind::AllowBreak => None,
            _ => Some(Class::Ordinary),
        });
    }
    Ok(classes)
}

// TeX atom spacing in eighteenth-em units. Negative entries are suppressed
// at script levels. Unary signs are ordinary atoms.
fn spacing(previous: Option<Class>, next: Class, level: Level) -> i8 {
    const GLUE: [[i8; 7]; 7] = [
        [0, 3, -4, -5, 0, 0, 0],
        [3, 3, 0, -5, 0, 0, 0],
        [-4, -4, 0, 0, -4, 0, 0],
        [-5, -5, 0, 0, -5, 0, 0],
        [0, 0, 0, 0, 0, 0, 0],
        [0, 3, -4, -5, 0, 0, 0],
        [-3, -3, 0, -3, -3, -3, -3],
    ];
    let rank = |class| match class {
        Class::Operator(_) | Class::Function(_) => 1,
        Class::Binary => 2,
        Class::Relation => 3,
        Class::Open => 4,
        Class::Close => 5,
        Class::Punctuation => 6,
        _ => 0,
    };
    let Some(prev) = previous else { return 0 };
    let amount = GLUE[rank(prev)][rank(next)];
    if matches!(level, Level::Script | Level::ScriptScript) {
        amount.max(0)
    } else {
        amount.abs()
    }
}

// A cmap entry alone is not proof of usable mathematical ink. Check the
// selected outlines on retained bytes.
fn verify_math_glyphs(
    env: &PreparedFontEnvironment,
    shaped: &canonical::ShapedRun,
    value: &str,
    style: &Style,
) -> Result<()> {
    env.inspect_face(shaped.identity, |face| {
        if style.native_alphabet.is_some() && !face.is_bold() && face.weight().to_number() < 700 {
            return Err(Error::Render(
                format!(
                    "mathematical bold {value:?} requires a real bold glyph in {:?}",
                    shaped.identity
                )
                .into(),
            )
            .into());
        }
        // Invisible placeholders have been removed by the shaper. A leading
        // control can now share a cluster with the following visible glyph.
        // Check the complete source interval once per cluster in logical order.
        let mut clusters = shaped.glyphs.chunk_by(|a, b| a.cluster == b.cluster);
        let mut next = || match shaped.direction {
            ShapingDirection::LeftToRight => clusters.next(),
            ShapingDirection::RightToLeft => clusters.next_back(),
        };
        let mut current = next();
        while let Some(glyphs) = current {
            crate::operation::check()?;
            current = next();
            let end = current.map_or(value.len(), |g| g[0].cluster as usize);
            if !value[glyphs[0].cluster as usize..end]
                .chars()
                .any(|c| !c.is_whitespace() && !crate::text::is_nonpainting_control(c))
            {
                continue;
            }
            for glyph in glyphs {
                crate::operation::check()?;
                if face
                    .outline_glyph(ttf_parser::GlyphId(glyph.glyph_id), &mut Outline)
                    .is_none()
                {
                    return Err(Error::Render(
                        format!(
                            "math glyph {} for {value:?} has no outline in {:?}",
                            glyph.glyph_id, shaped.identity
                        )
                        .into(),
                    )
                    .into());
                }
            }
        }
        Ok(())
    })?
}

// Preparation order is not painting order: a row can schedule its children
// in any order. Preserve bidi order within rows and a deterministic order
// for superposed material (including lapping boxes).
fn traversal(nodes: &[Node], logical: bool) -> Result<Vec<usize>> {
    let mut order = Vec::new();
    let mut pending = Vec::new();
    reserve_source(&mut order, nodes.len())?;
    push(&mut pending, 0)?;
    while let Some(index) = pending.pop() {
        crate::operation::check()?;
        order.push(index);
        let children = pending.len();
        match &nodes[index].op {
            Op::Grid(plan) => {
                for child in plan.cells.clone().rev() {
                    push(&mut pending, child)?;
                }
            }
            Op::Row(items) => {
                reserve_source(&mut pending, items.len())?;
                pending.extend(items.iter().rev().copied());
            }
            Op::Overlay(_, body) | Op::Shift(body) => push(&mut pending, *body)?,
            Op::Scripts {
                base, sides, rtl, ..
            } if logical => {
                // Match semantic_text: leading lower/upper, base, trailing
                // lower/upper. Physical slots are mirrored for RTL math.
                for &child in sides[usize::from(!rtl)].iter().flatten().rev() {
                    push(&mut pending, child)?;
                }
                push(&mut pending, *base)?;
                for &child in sides[usize::from(*rtl)].iter().flatten().rev() {
                    push(&mut pending, child)?;
                }
            }
            Op::Scripts { base, sides, .. } => {
                for &child in sides.iter().flatten().flatten().rev() {
                    push(&mut pending, child)?;
                }
                push(&mut pending, *base)?;
            }
            Op::Fraction {
                numerator,
                denominator,
                ..
            } => {
                push(&mut pending, *denominator)?;
                push(&mut pending, *numerator)?;
            }
            Op::Fence { body, ends } => {
                let mut ends = *ends;
                if logical
                    && ends.iter().flatten().any(
                        |&i| matches!(&nodes[i].op, Op::Stretch(s) if rtl(&s.source.declaration)),
                    )
                {
                    ends.reverse();
                }
                if let Some(end) = ends[1] {
                    push(&mut pending, end)?;
                }
                push(&mut pending, *body)?;
                if let Some(start) = ends[0] {
                    push(&mut pending, start)?;
                }
            }
            Op::Radical {
                body, degree, sign, ..
            } => {
                push(&mut pending, *body)?;
                push(&mut pending, *sign)?;
                if let Some(degree) = degree {
                    push(&mut pending, *degree)?;
                }
            }
            Op::Accent { body, symbol, .. } => {
                if let Some(symbol) = symbol {
                    push(&mut pending, *symbol)?;
                }
                push(&mut pending, *body)?;
            }
            Op::Image(_) | Op::Stretch(_) | Op::Glyphs(_) | Op::Space(_) | Op::Empty(_) => {}
        }
        if logical && matches!(nodes[index].op, Op::Row(_)) {
            pending[children..].sort_unstable_by_key(|&i| std::cmp::Reverse(nodes[i].reading));
        }
    }
    Ok(order)
}

impl Glyphs {
    fn from_piece(
        env: &PreparedFontEnvironment,
        source: Arc<Source>,
        shaped: Arc<canonical::ShapedRun>,
        piece: &text::PaintPiece<'_>,
        range: std::ops::Range<usize>,
        bidi_level: u8,
    ) -> Result<Self> {
        let attachment =
            |g: &canonical::ShapedGlyph| Attachment::read(env, shaped.identity, g.glyph_id);
        let first = piece
            .glyphs
            .first()
            .map(attachment)
            .transpose()?
            .unwrap_or_default();
        let last = piece
            .glyphs
            .last()
            .map(attachment)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            source,
            shaped,
            group: piece.group,
            span: piece.span,
            range,
            bidi_level,
            first,
            last,
        })
    }
}
