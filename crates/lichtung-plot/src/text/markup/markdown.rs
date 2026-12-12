//! CommonMark events retain original offsets; raw HTML uses the same allowlist.

use super::{
    code_style, Builder, FontStyle, Group, Literal, Located, Span, Tag, TextRunStyle, TextWeight,
};
use crate::Result;
use pulldown_cmark::{Event, Options, Parser, Tag as Md, TagEnd};

impl Builder<'_> {
    pub(super) fn markdown(&mut self) -> Result<()> {
        let source = self.input.source;
        let options = Options::ENABLE_SUBSCRIPT
            | Options::ENABLE_SUPERSCRIPT
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TABLES;
        let parser = Parser::new_ext(source, options);
        if let Some((_, def)) = parser
            .reference_definitions()
            .iter()
            .min_by_key(|(_, d)| d.span.start)
        {
            return Err(self.input.error(
                def.span.clone(),
                "Markdown reference definitions are unsupported",
            ));
        }
        let mut paragraphs = super::html::Paragraphs::default();
        let mut last = 0;
        let mut events = parser.into_offset_iter().peekable();
        while let Some((event, mut span)) = events.next() {
            match event {
                Event::Start(Md::Paragraph | Md::HtmlBlock) => {
                    if !self.stack.is_empty() {
                        return Err(self
                            .input
                            .error(span, "markup crosses a paragraph boundary"));
                    }
                    if last < span.start {
                        self.literal(&source[last..span.start], last..span.start)?;
                    }
                }
                Event::End(TagEnd::Paragraph | TagEnd::HtmlBlock) => {
                    if let Some(frame) = self.stack.last() {
                        return Err(self
                            .input
                            .error(frame.open.clone(), "unclosed inline element"));
                    }
                }
                Event::Start(tag) => {
                    let style = TextRunStyle::default();
                    let group = match tag {
                        Md::Emphasis => Group::Span(Some(style.font_style(FontStyle::Italic))),
                        Md::Strong => Group::Span(Some(style.weight(TextWeight::Bold))),
                        Md::Strikethrough => Group::Span(Some(style.strikethrough(true))),
                        Md::Subscript => Group::Subscript,
                        Md::Superscript => Group::Superscript,
                        _ => return Err(self.input.error(span, "unsupported Markdown structure")),
                    };
                    self.open(Tag::Markdown(tag.to_end()), group, span)?;
                }
                Event::End(end) => {
                    last = span.end;
                    self.close(&Tag::Markdown(end), span)?;
                }
                Event::Html(_) | Event::InlineHtml(_) => {
                    if span.start > last && &source[last..span.start] == "\r" {
                        span.start = last;
                    }
                    last = span.end;
                    self.html_fragment(span, &mut paragraphs)?;
                }
                Event::Text(value) if source[span.clone()] == *value => {
                    self.consume_escape(&mut span, last)?;
                    while let Some((Event::Text(next), r)) = events.peek() {
                        if span.end != r.start || source[r.clone()] != **next {
                            break;
                        }
                        span.end = r.end;
                        events.next();
                    }
                    last = span.end;
                    self.intraword(span)?;
                }
                Event::Text(value) => {
                    last = span.end;
                    self.literal(&value, span)?;
                }
                Event::Code(_) => {
                    last = span.end;
                    self.code(span)?;
                }
                Event::SoftBreak | Event::HardBreak => {
                    last = span.end;
                    let raw = &source[span.clone()];
                    let width = if raw.ends_with("\r\n") { 2 } else { 1 };
                    let start = last - width;
                    self.literal(&source[start..last], start..last)?;
                }
                _ => return Err(self.input.error(span, "unsupported Markdown event")),
            }
        }
        if last < source.len() {
            self.literal(&source[last..], last..source.len())?;
        }
        paragraphs.finish(self)
    }

    fn consume_escape(&mut self, span: &mut Span, last: usize) -> Result<()> {
        let source = self.input.source;
        if span.start > last
            && source.as_bytes()[span.start - 1] == b'\\'
            && source
                .as_bytes()
                .get(span.start)
                .is_some_and(u8::is_ascii_punctuation)
        {
            // The parser excludes the escape introducer from its
            // event. Only the first scalar belongs to that escape.
            self.literal(
                &source[span.start..=span.start],
                span.start - 1..span.start + 1,
            )?;
            span.start += 1;
        }

        Ok(())
    }

    // CommonMark's delimiter flanking rules leave intraword scripts such
    // as H~2~O and x^2^ unparsed. Only extend contiguous verbatim text,
    // never escaped punctuation, code, entity results or raw HTML.
    fn intraword(&mut self, range: Span) -> Result<()> {
        let source = self.input.source;
        let mut start = range.start;
        let mut markers = source[range.clone()].match_indices(['~', '^']).peekable();
        while let Some((index, mark)) = markers.next() {
            let left = range.start + index;
            if !source[start..left].ends_with(char::is_alphanumeric) {
                continue;
            }
            let Some(&(end, closing)) = markers.peek() else {
                break;
            };
            let right = range.start + end;
            let body = &source[left + 1..right];
            if closing != mark || body.is_empty() || body.contains(char::is_whitespace) {
                continue;
            }
            markers.next();
            self.literal(&source[start..left], start..left)?;
            let (tag, group) = if mark == "~" {
                (TagEnd::Subscript, Group::Subscript)
            } else {
                (TagEnd::Superscript, Group::Superscript)
            };
            self.open(Tag::Markdown(tag), group, left..left + 1)?;
            self.literal(body, left + 1..right)?;
            self.close(&Tag::Markdown(tag), right..right + 1)?;
            start = right + 1;
        }
        if start < range.end {
            self.literal(&source[start..range.end], start..range.end)?;
        }
        Ok(())
    }

    fn code(&mut self, span: Span) -> Result<()> {
        let source = self.input.source;
        let delimiter = source[span.clone()]
            .bytes()
            .take_while(|&b| b == b'`')
            .count();
        let mut start = span.start + delimiter;
        let mut end = span.end - delimiter;
        let body = &source[start..end];
        // Trim one paired space, retaining authored line endings verbatim.
        if body.starts_with(' ') && body.ends_with(' ') && !body.trim_matches(' ').is_empty() {
            start += 1;
            end -= 1;
        }
        let mut literal = Literal::default();
        literal.push(&source[start..end], start..end, true);
        let Located(run, loc) = literal.finish(span);
        self.push(Located(run.style(code_style()?), loc));
        Ok(())
    }
}
