//! Presentation MathML. XML decoding and namespace handling are provided by
//! roxmltree; only the listed presentation elements have mathematical meaning.

use super::table::Table;
use super::{
    append, commands, copy, operation, push, Alphabet, Class, Formula, Fraction, Id, Kind, Level,
    Pair, Result, Span, Token,
};
use crate::{errors::parse_error, Error, MathDirection};
use roxmltree::{Document, Node as Xml};

fn error(source: &str, span: Span, message: impl Into<String>) -> Error {
    parse_error("mathml", source, span.start, span.end, message)
}

// roxmltree 0.20 calls parse_element -> parse_content -> parse_element
// recursively. Bound only that parser's live call depth, never the number of
// nodes, siblings, bytes, or work done. DTDs remain disabled in the XML parser.
fn xml_depth(source: &str) -> Result<()> {
    const XML_NESTING: usize = 128;
    let mut depth = 0usize;
    let mut pos = 0;
    while let Some(offset) = source[pos..].find('<') {
        operation::check()?;
        let start = pos + offset;
        let tag = &source[start..];
        let terminator = if tag.starts_with("<!--") {
            Some("-->")
        } else if tag.starts_with("<![CDATA[") {
            Some("]]>")
        } else if tag.starts_with("<?") {
            Some("?>")
        } else {
            None
        };
        if let Some(end) = terminator {
            let Some(len) = tag.find(end) else { break };
            pos = start + len + end.len();
            continue;
        }
        if tag.starts_with("<!") {
            return Err(error(
                source,
                start..start + 2,
                "unsupported XML declaration",
            ));
        }
        let mut quote = None;
        let mut closed = false;
        for (i, c) in tag.char_indices().skip(1) {
            match c {
                '\'' | '"' if quote.is_none() => quote = Some(c),
                _ if quote == Some(c) => quote = None,
                '>' if quote.is_none() => {
                    pos = start + i + 1;
                    if tag.starts_with("</") {
                        depth = depth.saturating_sub(1);
                    } else if !tag[..i].ends_with('/') {
                        depth += 1;
                        if depth > XML_NESTING {
                            return Err(error(
                                source,
                                start..pos,
                                "MathML exceeds XML parser nesting depth",
                            ));
                        }
                    }
                    closed = true;
                    break;
                }
                _ => {}
            }
        }
        if !closed {
            break;
        }
    }
    Ok(())
}

fn malformed(source: &str, cause: &roxmltree::Error) -> Error {
    let pos = cause.pos();
    let mut line = 1;
    let mut column = 1;
    for (offset, ch) in source.char_indices() {
        if line == pos.row && column == pos.col {
            return error(source, offset..offset + ch.len_utf8(), cause.to_string());
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    error(source, source.len()..source.len(), cause.to_string())
}

pub(crate) fn parse_mathml(source: impl Into<std::sync::Arc<str>>) -> Result<Formula> {
    let source = source.into();
    let mut tree = Formula::new(source.clone())?;
    let source = source.as_ref();
    xml_depth(source)?;
    let doc = Document::parse(source).map_err(|cause| malformed(source, &cause))?;
    let root = doc.root_element();
    // Reversed preorder lets the parent pop its children in logical order.
    let mut stack = Vec::new();
    for (i, node) in doc.descendants().rev().enumerate() {
        super::progress(i)?;
        if node.is_pi() {
            return Err(error(
                source,
                node.range(),
                "unsupported processing instruction",
            ));
        }
        if !node.is_element() {
            continue;
        }
        let name = node.tag_name().name();
        let parent = node.parent_element().map(|p| p.tag_name().name());
        if node
            .tag_name()
            .namespace()
            .is_some_and(|ns| ns != "http://www.w3.org/1998/Math/MathML")
        {
            return Err(error(source, node.range(), "unsupported MathML namespace"));
        }
        if (name == "mtr") != (parent == Some("mtable"))
            || (name == "mtd") != (parent == Some("mtr"))
            || (name == "math" && node != root)
        {
            return Err(error(source, node.range(), "misplaced MathML element"));
        }
        let mut alphabet = None;
        for attr in node.attributes() {
            match (name, attr.namespace(), attr.name(), attr.value()) {
                ("math", None, "dir", value) => {
                    tree.initial_direction = match value {
                        "ltr" => MathDirection::LeftToRight,
                        "rtl" => MathDirection::RightToLeft,
                        _ => {
                            return Err(error(
                                source,
                                attr.range(),
                                "expected MathML dir to be ltr or rtl",
                            ))
                        }
                    };
                }
                ("math", None, "display", "block") => tree.initial_style = Some(Level::Display),
                ("math", None, "display", "inline") => tree.initial_style = Some(Level::Inline),
                ("mi" | "mn" | "mo" | "mtext", None, "mathvariant", value) => {
                    alphabet =
                        Some(variant(value).ok_or_else(|| {
                            error(source, attr.range(), "unsupported mathvariant")
                        })?);
                }
                _ => return Err(error(source, attr.range(), "unsupported MathML attribute")),
            }
        }
        if matches!(name, "mi" | "mn" | "mo" | "mtext") {
            let mut id = atom(&mut tree, source, node)?;
            if let Some(alphabet) = alphabet {
                id = tree.add(Kind::Alphabet { alphabet, body: id }, node.range(), 0..0)?;
            }
            push(&mut stack, Part::Node(id))?;
        } else {
            let part = container(&mut tree, source, node, &mut stack)?;
            push(&mut stack, part)?;
        }
    }
    let Some(Part::Node(id)) = stack.pop() else {
        return Err(error(
            source,
            root.range(),
            "expected one MathML expression",
        ));
    };
    if !tree.nodes[id].has_operand {
        return Err(error(source, root.range(), "empty MathML expression"));
    }
    tree.root = id;
    operation::checkpoint()?;
    Ok(tree)
}

fn variant(value: &str) -> Option<Alphabet> {
    Some(match value {
        "normal" => Alphabet::Roman,
        "italic" => Alphabet::Italic,
        "bold" => Alphabet::Bold,
        "bold-italic" => Alphabet::BoldItalic,
        "sans-serif" => Alphabet::Sans,
        "monospace" => Alphabet::Mono,
        "script" => Alphabet::Script,
        "double-struck" => Alphabet::DoubleStruck,
        "fraktur" => Alphabet::Fraktur,
        _ => return None,
    })
}

// roxmltree decodes entities and coalesces adjacent CDATA/text nodes. Walk
// the spelling of each decoded scalar so even an entity in the middle of
// a token maps back to the full reference, not to the enclosing element.
fn map_text(tree: &mut Formula, source: &str, child: Xml<'_, '_>, value: &str) -> Result<()> {
    let mut pos = child.range().start;
    let mut cdata = false;
    for scalar in value.chars() {
        operation::check()?;
        loop {
            if !cdata && source[pos..].starts_with("<![CDATA[") {
                pos += "<![CDATA[".len();
                cdata = true;
            } else if cdata && source[pos..].starts_with("]]>") {
                pos += 3;
                cdata = false;
            } else {
                break;
            }
        }
        let start = pos;
        let tail = &source[start..];
        if !cdata && tail.starts_with('&') {
            pos += tail
                .find(';')
                .ok_or_else(|| error(source, child.range(), "invalid entity"))?
                + 1;
        } else if tail.starts_with("\r\n") {
            pos += 2;
        } else if tail.starts_with(scalar) || scalar == '\n' && tail.starts_with('\r') {
            pos += scalar.len_utf8();
        } else {
            return Err(error(
                source,
                child.range(),
                "invalid XML character mapping",
            ));
        }
        if super::super::is_unsupported_control(scalar) {
            return Err(error(
                source,
                start..pos,
                "unsupported control in MathML token",
            ));
        }
        push(
            &mut tree.tokens,
            Token {
                spelling: start..pos,
                definition: None,
                expansion: None,
                span: start..pos,
            },
        )?;
    }
    Ok(())
}

fn atom(tree: &mut Formula, source: &str, node: Xml<'_, '_>) -> Result<Id> {
    let mut text = String::new();
    let start = tree.tokens.len();
    for child in node.children() {
        if child.is_comment() {
            continue;
        }
        if !child.is_text() {
            return Err(error(source, child.range(), "expected token text"));
        }
        let value = child.text().unwrap_or_default();
        map_text(tree, source, child, value)?;
        append(&mut text, value)?;
    }
    let mut tokens = start..tree.tokens.len();
    if node.tag_name().name() != "mtext" {
        if text.trim().is_empty() {
            return Err(error(source, node.range(), "empty MathML token"));
        }
        tokens.start += text.chars().take_while(|c| c.is_whitespace()).count();
        tokens.end -= text.chars().rev().take_while(|c| c.is_whitespace()).count();
        text = copy(text.trim())?;
    }
    let class = match node.tag_name().name() {
        "mi" if text.chars().count() == 1 => Class::Variable,
        "mi" => Class::Ordinary,
        "mn" => Class::Number,
        "mo" => {
            if text == "-" {
                text = copy("−")?;
            }
            let prefix = node.prev_sibling_element().is_none_or(|prev| {
                prev.tag_name().name() == "mo"
                    && prev
                        .text()
                        .and_then(|s| s.trim().chars().next())
                        .is_some_and(|c| {
                            matches!(
                                commands::classify(c, false),
                                Class::Binary | Class::Relation | Class::Punctuation | Class::Open
                            )
                        })
            });
            commands::classify(text.chars().next().unwrap(), prefix)
        }
        _ => Class::Text,
    };
    tree.add(Kind::Atom { text, class }, node.range(), tokens)
}

enum Part {
    Node(Id),
    Row(Vec<Id>),
}

fn container(
    tree: &mut Formula,
    source: &str,
    node: Xml<'_, '_>,
    stack: &mut Vec<Part>,
) -> Result<Part> {
    let name = node.tag_name().name();
    let mut children = Vec::new();
    let mut rows = Vec::new();
    for child in node.children() {
        if child.is_element() {
            match stack.pop().unwrap() {
                Part::Node(id) => push(&mut children, id)?,
                Part::Row(row) => push(&mut rows, row)?,
            }
        } else if child.is_text() && child.text().is_some_and(|s| !s.trim().is_empty()) {
            return Err(error(
                source,
                child.range(),
                "expected MathML element, found text",
            ));
        }
    }
    // Fixed-arity elements require an operand in each slot. In contrast,
    // msqrt has one inferred row and mtd may be an authored empty cell.
    if matches!(
        name,
        "mfrac" | "mroot" | "msub" | "msup" | "msubsup" | "munder" | "mover" | "munderover"
    ) {
        if let Some(empty) = children
            .iter()
            .map(|&id| &tree.nodes[id])
            .find(|n| !n.has_operand)
        {
            return Err(error(source, empty.span.clone(), "empty MathML operand"));
        }
    }
    let kind = match (name, children.as_slice()) {
        ("mtd", _) | ("math" | "mrow", [_, ..]) => Kind::Row(children),
        ("mtr", [_, ..]) => return Ok(Part::Row(children)),
        ("mtable", []) if !rows.is_empty() => {
            let mut grid = Table::new(tree, node.range(), "matrix", "")?.grid;
            grid.columns = rows.iter().map(Vec::len).max().unwrap();
            grid.rows = rows;
            Kind::Grid(grid)
        }
        ("mfrac", &[numerator, denominator]) => Kind::Fraction {
            numerator,
            denominator,
            options: Fraction::default(),
        },
        ("msqrt", [_, ..]) => {
            let body = tree.add(Kind::Row(children), node.range(), 0..0)?;
            if !tree.nodes[body].has_operand {
                return Err(error(source, node.range(), "empty MathML radicand"));
            }
            Kind::Radical { index: None, body }
        }
        ("mroot", &[body, index]) => Kind::Radical {
            index: Some(index),
            body,
        },
        ("msub" | "munder", &[base, lower]) => attachment(
            name,
            base,
            Pair {
                lower: Some(lower),
                upper: None,
            },
        ),
        ("msup" | "mover", &[base, upper]) => attachment(
            name,
            base,
            Pair {
                lower: None,
                upper: Some(upper),
            },
        ),
        ("msubsup" | "munderover", &[base, lower, upper]) => attachment(
            name,
            base,
            Pair {
                lower: Some(lower),
                upper: Some(upper),
            },
        ),
        _ => {
            return Err(error(
                source,
                node.range(),
                format!("unsupported MathML element or incorrect arity: {name}"),
            ))
        }
    };
    Ok(Part::Node(tree.add(kind, node.range(), 0..0)?))
}

fn attachment(name: &str, base: Id, marks: Pair) -> Kind {
    if name.starts_with("ms") {
        Kind::Scripts {
            base,
            left: Pair::default(),
            right: marks,
        }
    } else {
        Kind::UnderOver { base, marks }
    }
}
