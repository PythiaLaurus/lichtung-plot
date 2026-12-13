//! One isolated paragraph object per selected interval. Each interval
//! uses the original expression and the same flat box constraints.

use super::super::{
    self as text, FaceIdentity, FontScale, PreparedFontEnvironment, ShapedTextRun, TextInkBounds,
    TextSourceSpan,
};
use super::{canonical, Style, TextPlanError, Q};
use crate::text::{
    math::{Alphabet, Class, Formula, Grid, Id, Kind, Length, Limits, Overlay},
    FontStyle, MathStyle as Level, TextWeight,
};
use crate::{Error, TextRun};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

mod alphabet;
mod breaks;
mod graphic;
pub(crate) use graphic::Graphic;
mod metrics;
mod mirror;
mod position;
mod prepare;
pub(crate) mod stretch;
use crate::text::math::Accent;
use metrics::{Attachment, Reference};
use stretch::Symbol;

type Result<T> = std::result::Result<T, TextPlanError>;

fn rtl(run: &TextRun) -> bool {
    run.get_math_direction() == Some(crate::MathDirection::RightToLeft)
}

fn push<T>(items: &mut Vec<T>, item: T) -> Result<()> {
    crate::operation::check()?;
    // The number of authored cells and descendants grows independently of
    // the declared column count. Grow the flat work queues geometrically.
    items
        .try_reserve(1)
        .map_err(|_| TextPlanError::Allocation("math box storage"))?;
    items.push(item);
    Ok(())
}

impl Style {
    pub(super) fn math_reference(&self) -> Self {
        let mut result = self.clone();
        if let Some(stack) = &self.math_stack {
            result.stack.clone_from(stack);
        }
        result.slant = FontStyle::Normal;
        result
    }

    fn undisplaced(&self) -> Self {
        Self {
            dx: Q::ZERO,
            rise_em: Q::ZERO,
            rise_px: Q::ZERO,
            ..self.clone()
        }
    }
}

/// The instance belongs to one Prose/operation. Ellipsis views share it.
pub(in crate::layout::text) struct Object {
    run: TextRun,
    style: Style,
    prepared: OnceLock<Program>,
    classes: Vec<Option<Class>>,
    edges: Vec<breaks::Edge>,
}

impl std::fmt::Debug for Object {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Object")
            .field("run", &self.run)
            .field("style", &self.style)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Object {
    fn eq(&self, other: &Self) -> bool {
        self.run == other.run && self.style == other.style
    }
}
impl Eq for Object {}

impl Object {
    pub(in crate::layout::text) fn fixed_advance(&self) -> bool {
        self.style.fixed || matches!(self.run, TextRun::Formula(_))
    }

    /// Sums, maxima, shifts and fixed advances preserve a nondecreasing
    /// horizontal pen. Height-dependent kern tables, variants and other
    /// constructions still need the full certified cell search.
    pub(in crate::layout::text) fn nondecreasing_advance(&self) -> bool {
        let program = self.prepared.get().expect("placed inline object");
        program.nodes.iter().all(|node| match &node.op {
            Op::Glyphs(g) => {
                g.shaped.glyphs[g.range.clone()]
                    .iter()
                    .all(|glyph| glyph.x_advance >= 0)
                    && g.first.simple_script_spacing()
                    && g.last.simple_script_spacing()
            }
            Op::Scripts { limits: None, .. } => program.references[node.reference]
                .values
                .as_ref()
                .is_none_or(|v| v.space_after_script >= 0),
            Op::Space(Length::Em(v) | Length::Mu(v)) => *v >= 0.,
            Op::Image(_)
            | Op::Space(_)
            | Op::Empty(_)
            | Op::Row(_)
            | Op::Shift(_)
            | Op::Fraction { .. }
            | Op::Overlay(..) => true,
            _ => false,
        })
    }

    pub(super) fn new(run: TextRun, style: Style, outer: bool) -> Result<Self> {
        let mut classes = Vec::new();
        let mut edges = Vec::new();
        if let TextRun::Math(leaf) = &run {
            let tree = leaf.formula()?;
            classes = prepare::classify(tree)?;
            if outer {
                edges = breaks::edges(
                    tree,
                    &classes,
                    run.get_math_style().unwrap(),
                    run.get_math_breaks().unwrap(),
                )?;
            }
        }
        Ok(Self {
            run,
            style,
            prepared: OnceLock::new(),
            classes,
            edges,
        })
    }

    pub(super) fn pieces(&self) -> usize {
        self.edges.len() + 1
    }

    pub(super) fn prepare(&self, env: &PreparedFontEnvironment) -> Result<()> {
        if self.prepared.get().is_none() {
            let program = prepare::compile(env, self, 0..self.pieces())?;
            self.prepared.get_or_init(|| program);
        }
        Ok(())
    }
    pub(in crate::layout::text) fn place(
        &self,
        env: &PreparedFontEnvironment,
        pieces: Range<usize>,
        span: TextSourceSpan,
        bidi_level: u8,
        block: FontScale<'_>,
        pen: (&Q, &Q),
    ) -> Result<Placed> {
        let program = self
            .prepared
            .get()
            .ok_or(TextPlanError::MissingPreparedPair)?;
        // Only the selected slice is lowered for a partial line. The
        // original tree, classes and indexed continuation state are shared.
        let slice;
        let selected = if pieces == (0..self.pieces()) {
            program
        } else {
            crate::operation::checkpoint()?;
            slice = prepare::compile(env, self, pieces.clone())?;
            &slice
        };
        let mut placed = selected.place(span, bidi_level, block, pen.0, pen.1)?;
        debug_assert_eq!(placed.advances().len(), pieces.len());
        placed.pieces = pieces;
        Ok(placed)
    }
}

impl Placed {
    pub(in crate::layout::text) fn advances(&self) -> &[Q] {
        if self.widths.is_empty() {
            std::slice::from_ref(&self.advance)
        } else {
            &self.widths
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) span: TextSourceSpan,
    /// Logical interval within the original typed declaration.
    pub(crate) pieces: Range<usize>,
    widths: Vec<Q>,
    /// Number of surrounding prose runs preceding the box in visual order.
    pub(crate) before_run: usize,
    pub(crate) bidi_level: u8,
    pub(in crate::layout::text) advance: Q,
    pub(crate) ascent: i64,
    pub(crate) descent: i64,
    pub(crate) ink: Option<TextInkBounds>,
    pub(crate) runs: Vec<Fragment>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) grids: Vec<PlacedGrid>,
    pub(crate) images: Vec<graphic::Image>,
}

/// Sparse, in authored order. A present empty cell has a position even
/// when it paints nothing. Implicit tail cells have no source node.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PlacedGrid {
    pub(crate) formula: TextRun,
    pub(crate) node: Id,
    /// Start of this grid's separators in Placed::rules, in spec order.
    pub(crate) first_rule: usize,
    pub(crate) rows: Vec<Vec<PlacedCell>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PlacedCell {
    pub(crate) node: Id,
    pub(crate) x: i64,
    pub(crate) baseline: i64,
    pub(crate) advance: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    pub(crate) before_run: usize,
    pub(crate) formula: TextRun,
    pub(crate) node: Id,
    pub(crate) face: FaceIdentity,
    pub(crate) paint: crate::Color,
    pub(crate) bounds: TextInkBounds,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Fragment {
    /// Logical traversal of the selected expression, independent of paint order.
    pub(crate) reading: usize,
    pub(crate) source: Arc<Source>,
    pub(crate) node: usize,
    pub(crate) run: ShapedTextRun,
    pub(crate) construction: Option<stretch::Origin>,
}

/// Clusters and run spans address this exact shaping string. Each mapped
/// scalar starts at the indicated byte and refers to the AST atom and the
/// decoded byte within it (including macro calls and MathML entity maps).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) declaration: TextRun,
    pub(crate) display: String,
    pub(crate) atoms: Vec<(usize, Id, usize)>,
    pub(crate) pairs: Vec<canonical::PairProvenance>,
}

struct Program {
    contributions: Vec<breaks::Contribution>,
    order: Vec<usize>,
    nodes: Vec<Node>,
    references: Vec<Reference>,
}

struct Node {
    reading: usize,
    op: Op,
    style: Arc<Style>,
    reference: usize,
    level: Level,
    cramped: bool,
}

struct GridPlan {
    run: TextRun,
    node: Id,
    /// Contiguous program roots for just the authored cells, row-major.
    cells: std::ops::Range<usize>,
}

impl GridPlan {
    fn source(&self) -> Result<&Grid> {
        let TextRun::Math(leaf) = &self.run else {
            unreachable!("formula grid")
        };
        let Kind::Grid(grid) = &leaf.formula()?.nodes[self.node].kind else {
            unreachable!("grid source")
        };
        Ok(grid)
    }
}

enum Op {
    Image(Arc<Graphic>),
    Grid(GridPlan),
    Row(Vec<usize>),
    Space(Length),
    Glyphs(Box<Glyphs>),
    Stretch(Box<Symbol>),
    Fence {
        body: usize,
        ends: [Option<usize>; 2],
    },
    Radical {
        run: TextRun,
        node: Id,
        sign: usize,
        body: usize,
        degree: Option<usize>,
    },
    Accent {
        run: TextRun,
        node: Id,
        body: usize,
        mark: Accent,
        symbol: Option<usize>,
    },
    Empty(canonical::DesignMetrics),
    Shift(usize),
    Scripts {
        base: usize,
        /// Physical left/right slots, each in lower/upper order.
        sides: [[Option<usize>; 2]; 2],
        /// Which physical side precedes the base in logical order.
        rtl: bool,
        /// The trailing pair, when placed above/below the operator.
        limits: Option<usize>,
    },
    Fraction {
        run: TextRun,
        node: Id,
        numerator: usize,
        denominator: usize,
        rule: Option<Length>,
    },
    Overlay(Overlay, usize),
}

struct Glyphs {
    source: Arc<Source>,
    shaped: Arc<canonical::ShapedRun>,
    group: text::ItemGroup,
    span: TextSourceSpan,
    range: std::ops::Range<usize>,
    bidi_level: u8,
    first: Attachment,
    last: Attachment,
}

impl Glyphs {
    fn scale(
        &self,
        style: &Arc<Style>,
        block: FontScale<'_>,
        x: &Q,
        y: &Q,
    ) -> Result<text::BuiltRun> {
        text::scale_run(
            &self.shaped,
            text::PaintPiece {
                group: self.group,
                span: self.span,
                style: Some(style),
                glyphs: &self.shaped.glyphs[self.range.clone()],
            },
            block,
            x,
            y,
            self.bidi_level,
        )
    }
}

const fn script(level: Level) -> Level {
    match level {
        Level::Display | Level::Inline => Level::Script,
        Level::Script | Level::ScriptScript => Level::ScriptScript,
    }
}

fn length(value: Length, scale: FontScale<'_>) -> Result<Q> {
    let em = text::scale_design(1, scale, 1)?;
    match value {
        Length::Em(v) => em.multiply(&super::number(v)?),
        Length::Mu(v) => em.multiply(&super::number(v)?)?.multiply(&Q::Small(1, 18)),
        Length::Pt(v) => super::number(v)?.multiply(&Q::new(1024 * 9600, 7227)?),
        Length::Bp(v) => super::number(v)?.multiply(&Q::new(1024 * 4, 3)?),
    }
}
