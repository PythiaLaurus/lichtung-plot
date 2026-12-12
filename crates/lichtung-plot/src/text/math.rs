//! Native math. Both grammars lower to the same postorder arena. Edges are
//! indices so constructing, comparing and dropping deep trees never recurses.

use std::ops::Range;
use std::sync::Arc;

use super::MathStyle as Level;
use crate::{operation, Error, Result};

mod commands;
mod linear;
mod mathml;
mod table;
mod tex;
mod tokens;

#[cfg(test)]
mod tests;

pub(crate) use mathml::parse_mathml;
pub(crate) use tex::parse;

pub(crate) type Id = usize;
type Span = Range<usize>;

/// All offsets are local to this immutable formula (or the indicated local
/// macro definition), never relative to an enclosing markup document.
#[derive(Debug, PartialEq)]
pub(crate) struct Formula {
    pub(crate) source: Arc<str>,
    pub(crate) initial_style: Option<Level>,
    pub(crate) initial_direction: super::MathDirection,
    pub(crate) definitions: Vec<Definition>,
    pub(crate) expansions: Vec<Expansion>,
    pub(crate) tokens: Vec<Token>,
    pub(crate) nodes: Vec<Node>,
    pub(crate) root: Id,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Definition {
    pub(crate) name: String,
    pub(crate) body: String,
    pub(crate) parameters: usize,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Expansion {
    pub(crate) definition: usize,
    pub(crate) call: Token,
    /// One source map per parameter in invocation order. Contiguous original
    /// spellings are kept as a single slice, including grouping braces.
    pub(crate) arguments: Vec<Vec<Token>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Token {
    /// Exact spelling, in the original leaf or a replacement body.
    pub(crate) spelling: Span,
    pub(crate) definition: Option<usize>,
    /// Call that emitted this token, including substituted parameters.
    pub(crate) expansion: Option<usize>,
    /// Original formula bytes to highlight. Substituted arguments retain
    /// their own locations; replacement-body tokens point at the call.
    pub(crate) span: Span,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Node {
    pub(crate) span: Span,
    /// Expanded token range, or one original spelling per decoded scalar
    /// for MathML atoms. XML containers use their element span directly.
    pub(crate) tokens: Range<usize>,
    pub(crate) kind: Kind,
    // Syntactic content, independent of ink or advance. Fold once while
    // reducing children so validating deep groups never revisits subtrees.
    has_operand: bool,
}

impl Node {
    fn script_base(&self) -> bool {
        match self.kind {
            Kind::Middle(delimiter) => delimiter.is_some(),
            Kind::Space(_) => false,
            _ => self.has_operand,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Kind {
    Row(Vec<Id>),
    Atom {
        text: String,
        class: Class,
    },
    Space(Length),
    AllowBreak,
    Style(Level),
    Alphabet {
        alphabet: Alphabet,
        body: Id,
    },
    Scripts {
        base: Id,
        left: Pair,
        right: Pair,
    },
    UnderOver {
        base: Id,
        marks: Pair,
    },
    Fraction {
        numerator: Id,
        denominator: Id,
        options: Fraction,
    },
    Radical {
        index: Option<Id>,
        body: Id,
    },
    Fenced {
        left: Option<char>,
        body: Id,
        right: Option<char>,
    },
    Middle(Option<char>),
    Accent {
        mark: Accent,
        body: Id,
    },
    Overlay {
        mode: Overlay,
        body: Id,
    },
    Grid(Grid),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Variable,
    Number,
    Text,
    Ordinary,
    Open,
    Close,
    Punctuation,
    Unary,
    Binary,
    Relation,
    Operator(Limits),
    Function(Limits),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limits {
    Side,
    Display,
    Always,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pair {
    pub(crate) lower: Option<Id>,
    pub(crate) upper: Option<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Alphabet {
    Roman,
    Italic,
    Bold,
    BoldSymbol,
    BoldItalic,
    Sans,
    Mono,
    Calligraphic,
    Script,
    DoubleStruck,
    Fraktur,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Length {
    Em(f64),
    Mu(f64),
    Pt(f64),
    Bp(f64),
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Fraction {
    pub(crate) left: Option<char>,
    pub(crate) right: Option<char>,
    /// None requests the font's rule, zero requests no rule.
    pub(crate) rule: Option<Length>,
    pub(crate) level: Option<Level>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Accent {
    Short(char),
    Wide(char),
    Overline,
    Underline,
    Overbrace,
    Underbrace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overlay {
    Phantom,
    LeftLap,
    RightLap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Environment {
    Matrix,
    SmallMatrix,
    Array,
    Cases,
    Aligned,
    AlignedAt,
    Gathered,
    Split,
    Display,
    Substack,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Grid {
    pub(crate) environment: Environment,
    pub(crate) left: Option<char>,
    pub(crate) right: Option<char>,
    pub(crate) columns: usize,
    /// Repeated pattern for implicit columns; exact spec for arrays.
    pub(crate) align: Vec<Align>,
    /// Positions between columns, including the outside edges.
    pub(crate) rules: Vec<usize>,
    /// Authored empty cells have real row nodes. Missing trailing cells
    /// through `columns` are implicit, without rectangular allocation.
    pub(crate) rows: Vec<Vec<Id>>,
}

impl Formula {
    fn new(source: Arc<str>) -> Result<Self> {
        operation::checkpoint()?;
        Ok(Self {
            source,
            initial_style: None,
            initial_direction: super::MathDirection::default(),
            definitions: Vec::new(),
            expansions: Vec::new(),
            tokens: Vec::new(),
            nodes: Vec::new(),
            root: 0,
        })
    }

    fn add(&mut self, kind: Kind, span: Span, tokens: Range<usize>) -> Result<Id> {
        let id = self.nodes.len();
        let has_operand = match &kind {
            Kind::Style(_) | Kind::AllowBreak | Kind::Middle(_) => false,
            Kind::Atom { text, .. } => !text.is_empty(),
            Kind::Row(items) => items.iter().any(|&i| self.nodes[i].has_operand),
            Kind::Alphabet { body, .. } => self.nodes[*body].has_operand,
            Kind::Grid(grid) => {
                matches!(
                    grid.environment,
                    Environment::Matrix
                        | Environment::SmallMatrix
                        | Environment::Array
                        | Environment::Cases
                ) || grid
                    .rows
                    .iter()
                    .flatten()
                    .any(|&i| self.nodes[i].has_operand)
            }
            // Explicit space, phantom and lap all have layout semantics.
            // The grammars validate required children before construction.
            _ => true,
        };
        push(
            &mut self.nodes,
            Node {
                span,
                tokens,
                kind,
                has_operand,
            },
        )?;
        Ok(id)
    }

    pub(crate) fn spelling(&self, token: &Token) -> &str {
        let source = token
            .definition
            .map_or(self.source.as_ref(), |i| &self.definitions[i].body);
        &source[token.spelling.clone()]
    }

    fn error(&self, span: Span, message: impl Into<String>) -> Error {
        crate::errors::parse_error("math", &self.source, span.start, span.end, message)
    }
}

fn storage(error: &std::collections::TryReserveError) -> Error {
    Error::Data(format!("math storage: {error}").into())
}

/// Sample the host as well as the native flag during long scans/expansions.
fn progress(position: usize) -> Result<()> {
    if position.is_multiple_of(1024) {
        operation::checkpoint()
    } else {
        operation::check()
    }
}

fn push<T>(items: &mut Vec<T>, item: T) -> Result<()> {
    items.try_reserve(1).map_err(|e| storage(&e))?;
    items.push(item);
    Ok(())
}

fn append(output: &mut String, text: &str) -> Result<()> {
    output.try_reserve(text.len()).map_err(|e| storage(&e))?;
    output.push_str(text);
    Ok(())
}

fn copy(text: &str) -> Result<String> {
    let mut output = String::new();
    append(&mut output, text)?;
    Ok(output)
}
