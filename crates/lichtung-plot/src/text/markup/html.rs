//! A strict static HTML fragment grammar. No recovery, resource loading or DOM.

use super::{
    code_style, Builder, FontFamily, FontStack, FontStyle, Group, Input, Literal, Span, Tag,
    TextRunStyle, TextWeight,
};
use crate::{text::is_nonrendering_mandatory_break, Color, Result, TextRun};

// HTML can arrive in separate Markdown events. Keep each paragraph edge
// until both neighbours are known, without committing a trailing newline.
#[derive(Default)]
pub(super) struct Paragraphs(Vec<Paragraph>);

struct Paragraph {
    index: usize,
    open: Span,
    close: Span,
}

impl Paragraphs {
    pub(super) fn finish(self, builder: &mut Builder<'_>) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut paragraphs = self.0.into_iter().peekable();
        let mut pending = None;
        let mut needs_break = false;
        for (index, node) in std::mem::take(&mut builder.root).into_iter().enumerate() {
            let paragraph = paragraphs.next_if(|p| p.index == index);
            let first = edge(&node.0, true);
            // Empty inline groups are transparent. An authored empty paragraph
            // still takes its own line between neighbouring blocks.
            if first.is_some() || paragraph.is_some() {
                // Adjacent paragraphs share a boundary at the second <p>.
                if let Some(tag) = paragraph.as_ref().map(|p| p.open.clone()).or(pending) {
                    if needs_break && !first.is_some_and(is_nonrendering_mandatory_break) {
                        builder.literal("\n", tag)?;
                    }
                }
                pending = paragraph.map(|p| p.close);
                needs_break = !edge(&node.0, false).is_some_and(is_nonrendering_mandatory_break);
            }
            builder.root.push(node);
        }
        Ok(())
    }
}

fn edge(run: &TextRun, first: bool) -> Option<char> {
    if let Some(text) = run.get_source() {
        return if first {
            text.chars().next()
        } else {
            text.chars().next_back()
        };
    }
    let mut chars = run.children().iter().filter_map(|child| edge(child, first));
    if first {
        chars.next()
    } else {
        chars.next_back()
    }
}

impl Builder<'_> {
    pub(super) fn html(&mut self, range: Span) -> Result<()> {
        let mut paragraphs = Paragraphs::default();
        self.html_fragment(range, &mut paragraphs)?;
        paragraphs.finish(self)
    }

    pub(super) fn html_fragment(&mut self, range: Span, paragraphs: &mut Paragraphs) -> Result<()> {
        let source = self.input.source;
        let mut pos = range.start;
        while pos < range.end {
            if source.as_bytes()[pos] != b'<' {
                let end = source[pos..range.end]
                    .find('<')
                    .map_or(range.end, |len| pos + len);
                let value = self.input.html_text(pos..end)?;
                self.push(value.finish(pos..end));
                pos = end;
                continue;
            }
            let mut cursor = Cursor {
                input: self.input,
                pos: pos + 1,
                end: range.end,
            };
            let closing = cursor.take("/");
            let name = cursor.name()?;
            let mut style = None;
            let mut lang = None;
            while cursor.space() && !cursor.rest().starts_with(['>', '/']) {
                let start = cursor.pos;
                let key = cursor.name()?;
                if closing || name != "span" || !matches!(key.as_str(), "style" | "lang") {
                    return Err(self
                        .input
                        .error(start..cursor.pos, "unsupported HTML attribute"));
                }
                let target = if key == "style" {
                    &mut style
                } else {
                    &mut lang
                };
                if target.is_some() {
                    return Err(self
                        .input
                        .error(start..cursor.pos, "duplicate HTML attribute"));
                }
                *target = Some(cursor.attribute()?);
            }
            let empty = cursor.take("/");
            if !cursor.take(">") || (empty && name != "br") {
                return Err(self.input.error(pos..cursor.pos, "invalid HTML tag"));
            }
            let span = pos..cursor.pos;
            pos = cursor.pos;
            if closing {
                if let ("p", Some(frame)) = (name.as_str(), self.stack.last()) {
                    paragraphs.0.push(Paragraph {
                        index: self.root.len(),
                        open: frame.open.clone(),
                        close: span.clone(),
                    });
                }
                self.close(&Tag::Html(name), span)?;
                continue;
            }
            let mut local = TextRunStyle::default();
            let group = match name.as_str() {
                "br" => {
                    self.literal("\n", span)?;
                    continue;
                }
                "p" => {
                    if !self.stack.is_empty() {
                        return Err(self
                            .input
                            .error(span, "paragraph must be a top-level element"));
                    }
                    Group::Span(None)
                }
                "sub" => Group::Subscript,
                "sup" => Group::Superscript,
                "span" => {
                    let provided = style.is_some() || lang.is_some();
                    if let Some(range) = style {
                        local = self.input.css(range)?;
                    }
                    if let Some(range) = lang {
                        local = local
                            .language(self.input.html_text(range.clone())?.value)
                            .map_err(|_| self.input.error(range, "invalid language"))?;
                    }
                    Group::Span(provided.then_some(local))
                }
                "i" | "em" => Group::Span(Some(local.font_style(FontStyle::Italic))),
                "b" | "strong" => Group::Span(Some(local.weight(TextWeight::Bold))),
                "u" => Group::Span(Some(local.underline(true))),
                "s" | "del" => Group::Span(Some(local.strikethrough(true))),
                "code" => Group::Span(Some(code_style()?)),
                _ => {
                    return Err(self
                        .input
                        .error(span, format!("unsupported HTML tag <{name}>")))
                }
            };
            self.open(Tag::Html(name), group, span)?;
        }
        Ok(())
    }
}

struct Cursor<'a> {
    input: Input<'a>,
    pos: usize,
    end: usize,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        &self.input.source[self.pos..self.end]
    }
    fn take(&mut self, value: &str) -> bool {
        if !self.rest().starts_with(value) {
            return false;
        }
        self.pos += value.len();
        true
    }
    fn space(&mut self) -> bool {
        let before = self.pos;
        self.pos = self.end
            - self
                .rest()
                .trim_start_matches(|ch: char| ch.is_ascii_whitespace())
                .len();
        self.pos != before
    }
    fn name(&mut self) -> Result<String> {
        let start = self.pos;
        self.pos += self
            .rest()
            .bytes()
            .take_while(u8::is_ascii_alphanumeric)
            .count();
        if start == self.pos {
            return Err(self.error("expected HTML name"));
        }
        Ok(self.input.source[start..self.pos].to_ascii_lowercase())
    }
    fn attribute(&mut self) -> Result<Span> {
        self.space();
        if !self.take("=") {
            return Err(self.error("expected HTML attribute value"));
        }
        self.space();
        let quote = if self.take("\"") {
            '"'
        } else if self.take("'") {
            '\''
        } else {
            return Err(self.error("expected quoted HTML attribute"));
        };
        let start = self.pos;
        self.pos += self
            .rest()
            .find([quote, '<'])
            .ok_or_else(|| self.error("unclosed HTML attribute"))?;
        let end = self.pos;
        if !self.take(&quote.to_string()) {
            return Err(self.error("unexpected markup in attribute"));
        }
        Ok(start..end)
    }
    fn error(&self, message: &str) -> crate::Error {
        let width = self.rest().chars().next().map_or(0, char::len_utf8);
        self.input.error(self.pos..self.pos + width, message)
    }
}

impl Input<'_> {
    fn html_text(self, range: Span) -> Result<Literal> {
        let mut text = Literal::default();
        let mut pos = range.start;
        while let Some(index) = self.source[pos..range.end].find('&') {
            let start = pos + index;
            if pos < start {
                text.push(&self.source[pos..start], pos..start, true);
            }
            let tail = &self.source[start..range.end];
            let len = tail
                .find(';')
                .ok_or_else(|| self.error(start..start + 1, "unterminated HTML entity"))?
                + 1;
            let entity = &tail[..len];
            let invalid = || self.error(start..start + len, "invalid HTML entity");
            let decoded = quick_xml::escape::unescape(entity).map_err(|_| invalid())?;
            if decoded == entity || super::super::validate(&decoded).is_err() {
                return Err(invalid());
            }
            pos = start + len;
            text.push(&decoded, start..pos, false);
        }
        if pos < range.end {
            text.push(&self.source[pos..range.end], pos..range.end, true);
        }
        Ok(text)
    }

    fn css(self, range: Span) -> Result<TextRunStyle> {
        let mut style = TextRunStyle::default();
        let decoded = self.html_text(range.clone())?;
        let mut cursor = 0;
        let mut names = Vec::new();
        let mut quote = None;
        let mut fields = decoded
            .value
            .split(|ch| {
                match quote {
                    Some(open) if open == ch => quote = None,
                    None if matches!(ch, '\'' | '"') => quote = Some(ch),
                    None if ch == ';' => return true,
                    _ => {}
                }
                false
            })
            .peekable();
        while let Some(raw) = fields.next() {
            let field = raw.trim();
            if field.is_empty() && fields.peek().is_none() {
                break;
            }
            let start = cursor + raw.len() - raw.trim_start().len();
            let span = super::input_range(&decoded.pieces, start..start + field.len())
                .unwrap_or_else(|| range.clone());
            cursor += raw.len() + 1;
            let invalid = || {
                self.error(
                    span.clone(),
                    format!("invalid or unsupported CSS declaration: {field}"),
                )
            };
            let (name, value) = field.split_once(':').ok_or_else(invalid)?;
            let name = name.trim_end().to_ascii_lowercase();
            if names.contains(&name) {
                return Err(invalid());
            }
            let value = value.trim_start();
            let lower = value.to_ascii_lowercase();
            style = match name.as_str() {
                "color" => style.color(color(&lower).ok_or_else(invalid)?),
                "font-family" => style.family(family(value).ok_or_else(invalid)?),
                "font-size" => {
                    let (number, unit) = ["px", "em", "%"]
                        .into_iter()
                        .find_map(|unit| lower.strip_suffix(unit).map(|n| (n, unit)))
                        .ok_or_else(invalid)?;
                    if number.ends_with('.') || number.contains(".e") {
                        return Err(invalid());
                    }
                    let v = number.parse::<f64>().map_err(|_| invalid())?;
                    match unit {
                        "px" => style.font_size(v),
                        "em" => style.relative_size(v),
                        _ => style.relative_size(v / 100.0),
                    }
                    .map_err(|_| invalid())?
                }
                "font-weight" => style.weight(match lower.as_str() {
                    "400" | "normal" => TextWeight::Normal,
                    "600" => TextWeight::Semibold,
                    "700" | "bold" => TextWeight::Bold,
                    _ => return Err(invalid()),
                }),
                "font-style" => style.font_style(match lower.as_str() {
                    "normal" => FontStyle::Normal,
                    "italic" => FontStyle::Italic,
                    "oblique" => FontStyle::Oblique,
                    _ => return Err(invalid()),
                }),
                "text-decoration" => match lower.as_str() {
                    "none" => style.underline(false).strikethrough(false),
                    "underline" => style.underline(true),
                    "line-through" => style.strikethrough(true),
                    "underline line-through" | "line-through underline" => {
                        style.underline(true).strikethrough(true)
                    }
                    _ => return Err(invalid()),
                },
                _ => return Err(invalid()),
            };
            names.push(name);
        }
        Ok(style)
    }
}

fn color(value: &str) -> Option<Color> {
    if value == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    if value.starts_with("rgb(") || value.starts_with("rgba(") {
        let (function, channels) = value.strip_suffix(')')?.split_once('(')?;
        let mut components = channels.split(',').map(str::trim);
        let r = components.next()?.parse().ok()?;
        let g = components.next()?.parse().ok()?;
        let b = components.next()?.parse().ok()?;
        let alpha = if function == "rgba" {
            components.next()?.parse().ok()?
        } else {
            1.0
        };
        if components.next().is_some() {
            return None;
        }
        return Color::rgba(r, g, b, alpha).ok();
    }
    if let Some(hex) = value.strip_prefix('#') {
        if matches!(hex.len(), 3 | 4) && hex.is_ascii() {
            let expanded: String = hex.chars().flat_map(|c| [c, c]).collect();
            return Color::hex(&format!("#{expanded}")).ok();
        }
        return Color::hex(value).ok();
    }
    Color::named(&format!("css:{value}")).ok()
}

fn family(mut value: &str) -> Option<FontStack> {
    let mut families = Vec::new();
    loop {
        value = value.trim_start();
        let family = if let Some(quote @ ('"' | '\'')) = value.chars().next() {
            let end = value[1..].find(quote)? + 1;
            let name = &value[1..end];
            value = value[end + 1..].trim_start();
            FontFamily::named(name).ok()?
        } else {
            let end = value.find(',').unwrap_or(value.len());
            let name = value[..end].trim_end();
            if name.is_empty()
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    "inherit" | "initial" | "unset" | "revert" | "revert-layer"
                )
                || name.split_whitespace().any(|word| {
                    word == "-"
                        || word
                            .trim_start_matches('-')
                            .starts_with(|ch: char| ch.is_ascii_digit())
                        || !word
                            .chars()
                            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
                })
            {
                return None;
            }
            value = &value[end..];
            FontFamily::parse_selection(name).ok()?
        };
        families.push(family);
        if value.is_empty() {
            break;
        }
        value = value.strip_prefix(',')?;
    }
    FontStack::new(families).ok()
}
