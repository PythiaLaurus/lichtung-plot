//! Import-only positions live with the exact input, never on reusable runs.

use super::{
    FontFamily, FontStack, FontStyle, GenericFontFamily, TextRun, TextRunStyle, TextSyntax,
    TextWeight,
};
use crate::{
    errors::{parse_error, DiagnosticKind, TextSpan},
    Error, Result,
};
use std::ops::Range;

mod html;
mod markdown;

type Span = Range<usize>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Markup {
    pub(super) source: String,
    pub(super) syntax: TextSyntax,
    locations: Vec<Location>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Location {
    span: Span,
    pieces: Vec<Piece>,
    children: Vec<Self>,
}

// Ordinary runs need a single piece. Escape sequences and entities each
// map their complete decoded result to one input range.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    offset: usize,
    input: Span,
    verbatim: bool,
}

fn input_range(pieces: &[Piece], decoded: Span) -> Option<Span> {
    let first = pieces.get(
        pieces
            .partition_point(|p| p.offset <= decoded.start)
            .checked_sub(1)?,
    )?;
    let start = if first.verbatim {
        first.input.start + (decoded.start - first.offset)
    } else {
        first.input.start
    };
    if decoded.is_empty() {
        return Some(start..start);
    }
    let last = pieces.get(
        pieces
            .partition_point(|p| p.offset < decoded.end)
            .checked_sub(1)?,
    )?;
    let end = if last.verbatim {
        last.input.start + (decoded.end - last.offset)
    } else {
        last.input.end
    };
    Some(start..end)
}

impl Markup {
    fn location(&self, path: &[usize]) -> Option<&Location> {
        let (first, rest) = path.split_first()?;
        rest.iter()
            .try_fold(self.locations.get(*first)?, |loc, &i| loc.children.get(i))
    }
    pub(super) fn span(&self, path: &[usize]) -> Option<TextSpan> {
        let range = &self.location(path)?.span;
        TextSpan::new(&self.source, range.start, range.end).ok()
    }
    pub(super) fn character(&self, path: &[usize], byte: usize, width: usize) -> Option<TextSpan> {
        let pieces = &self.location(path)?.pieces;
        let span = input_range(pieces, byte..byte + width)?;
        TextSpan::new(&self.source, span.start, span.end).ok()
    }
}

struct Located(TextRun, Location);

#[derive(Default)]
struct Literal {
    value: String,
    pieces: Vec<Piece>,
}

impl Literal {
    fn push(&mut self, text: &str, input: Span, verbatim: bool) {
        self.pieces.push(Piece {
            offset: self.value.len(),
            input,
            verbatim,
        });
        self.value.push_str(text);
    }
    fn finish(self, span: Span) -> Located {
        Located(
            self.value.into(),
            Location {
                span,
                pieces: self.pieces,
                children: Vec::new(),
            },
        )
    }
}

#[derive(Clone, Copy)]
struct Input<'a> {
    source: &'a str,
    syntax: TextSyntax,
}

impl Input<'_> {
    fn formula(self, body: Span, span: Span, index: usize) -> Result<Located> {
        let syntax = if self.syntax == TextSyntax::Mathtext {
            TextSyntax::Math
        } else {
            self.syntax
        };
        let run = TextRun::import_formula(&self.source[body.clone()], syntax).map_err(|err| {
            // Parse an independent leaf, but locate import failures against
            // the complete original document, including prior delimiters.
            let prefix = format!("text run [{index}]");
            if self.syntax == TextSyntax::Mathtext {
                if let Error::Data(d) = &err {
                    if let DiagnosticKind::Parse { span, .. } = d.kind() {
                        return self
                            .error(
                                body.start + span.start()..body.start + span.end(),
                                d.message(),
                            )
                            .with_prefix(&prefix);
                    }
                }
            }
            err.with_prefix(&prefix)
        })?;
        Ok(Located(
            run,
            Location {
                span,
                pieces: vec![Piece {
                    offset: 0,
                    input: body,
                    verbatim: true,
                }],
                children: Vec::new(),
            },
        ))
    }

    fn error(self, span: Span, message: impl Into<String>) -> Error {
        parse_error(
            self.syntax.as_str(),
            self.source,
            span.start,
            span.end,
            message,
        )
    }

    fn mathtext(self) -> Result<Vec<Located>> {
        let s = self.source;
        let mut nodes = Vec::new();
        let mut plain = Literal::default();
        let mut start = 0;
        let mut cursor = 0;
        let mut opening = None;
        let mut escaped = false;
        for (i, byte) in s.bytes().enumerate() {
            if byte == b'\\' {
                escaped = !escaped;
                continue;
            }
            if byte == b'$' {
                if escaped {
                    if opening.is_none() {
                        if cursor < i - 1 {
                            plain.push(&s[cursor..i - 1], cursor..i - 1, true);
                        }
                        plain.push("$", i - 1..i + 1, false);
                        cursor = i + 1;
                    }
                } else if let Some(left) = opening.take() {
                    nodes.push(self.formula(left + 1..i, left..i + 1, nodes.len())?);
                    start = i + 1;
                    cursor = start;
                } else {
                    if cursor < i {
                        plain.push(&s[cursor..i], cursor..i, true);
                    }
                    if start < i {
                        nodes.push(std::mem::take(&mut plain).finish(start..i));
                    }
                    opening = Some(i);
                }
            }
            escaped = false;
        }
        if let Some(left) = opening {
            return Err(self.error(left..left + 1, "unclosed mathtext dollar delimiter"));
        }
        if cursor < s.len() {
            plain.push(&s[cursor..], cursor..s.len(), true);
        }
        if start < s.len() {
            nodes.push(plain.finish(start..s.len()));
        }
        Ok(nodes)
    }
}

pub(super) fn parse(source: String, syntax: TextSyntax) -> Result<(Vec<TextRun>, Markup)> {
    let input = Input {
        source: &source,
        syntax,
    };
    // XML permits indentation between elements. Validate actual decoded
    // token text, rather than treating markup whitespace as a visible run.
    if syntax != TextSyntax::Mathml {
        if let Err(e) = super::validate(&source) {
            return Err(input.error(e.start..e.end, e.to_string()));
        }
    }
    let nodes = match syntax {
        TextSyntax::Math | TextSyntax::Mathml => {
            vec![input.formula(0..source.len(), 0..source.len(), 0)?]
        }
        TextSyntax::Mathtext => input.mathtext()?,
        TextSyntax::Markdown | TextSyntax::Html => {
            let mut builder = Builder {
                input,
                root: Vec::new(),
                stack: Vec::new(),
            };
            if syntax == TextSyntax::Markdown {
                builder.markdown()?;
            } else {
                builder.html(0..source.len())?;
            }
            if let Some(frame) = builder.stack.last() {
                return Err(input.error(frame.open.clone(), "unclosed markup element"));
            }
            builder.root
        }
    };
    let (parts, locations) = split(nodes);
    Ok((
        parts,
        Markup {
            source,
            syntax,
            locations,
        },
    ))
}

fn split(nodes: Vec<Located>) -> (Vec<TextRun>, Vec<Location>) {
    nodes
        .into_iter()
        .map(|Located(run, loc)| (run, loc))
        .unzip()
}

#[derive(PartialEq, Eq)]
enum Tag {
    Html(String),
    Markdown(pulldown_cmark::TagEnd),
}

enum Group {
    Span(Option<TextRunStyle>),
    Subscript,
    Superscript,
}

struct Frame {
    tag: Tag,
    group: Group,
    open: Span,
    nodes: Vec<Located>,
}

struct Builder<'a> {
    input: Input<'a>,
    root: Vec<Located>,
    stack: Vec<Frame>,
}

impl Builder<'_> {
    fn push(&mut self, node: Located) {
        self.stack
            .last_mut()
            .map_or(&mut self.root, |frame| &mut frame.nodes)
            .push(node);
    }

    fn literal(&mut self, text: &str, range: Span) -> Result<()> {
        if let Err(e) = super::validate(text) {
            return Err(self.input.error(range, e.to_string()));
        }
        let mut literal = Literal::default();
        literal.push(
            text,
            range.clone(),
            self.input.source[range.clone()] == *text,
        );
        self.push(literal.finish(range));
        Ok(())
    }

    fn open(&mut self, tag: Tag, group: Group, open: Span) -> Result<()> {
        if self.stack.len() >= 128 {
            return Err(self
                .input
                .error(open, "inline markup nesting exceeds 128 levels"));
        }
        self.stack.push(Frame {
            tag,
            group,
            open,
            nodes: Vec::new(),
        });
        Ok(())
    }

    fn close(&mut self, tag: &Tag, close: Span) -> Result<()> {
        let Some(frame) = self.stack.pop().filter(|frame| frame.tag == *tag) else {
            return Err(self.input.error(close, "mismatched closing markup element"));
        };
        let span = frame.open.start..close.end;
        let (mut runs, mut children) = split(frame.nodes);
        let run = match frame.group {
            Group::Span(style) => {
                let span = TextRun::span(runs);
                if let Some(style) = style {
                    span.style(style)
                } else {
                    span
                }
            }
            Group::Subscript | Group::Superscript => {
                let child = if runs.len() == 1 {
                    runs.pop().expect("one child")
                } else {
                    let inside = match (children.first(), children.last()) {
                        (Some(first), Some(last)) => first.span.start..last.span.end,
                        _ => frame.open.end..frame.open.end,
                    };
                    children = vec![Location {
                        span: inside,
                        pieces: Vec::new(),
                        children,
                    }];
                    TextRun::span(runs)
                };
                if matches!(frame.group, Group::Subscript) {
                    TextRun::Subscript(child.into())
                } else {
                    TextRun::Superscript(child.into())
                }
            }
        };
        self.push(Located(
            run,
            Location {
                span,
                pieces: Vec::new(),
                children,
            },
        ));
        Ok(())
    }
}

fn code_style() -> Result<TextRunStyle> {
    let family = FontFamily::generic(GenericFontFamily::Monospace);
    Ok(TextRunStyle::default().family(FontStack::new([family])?))
}
