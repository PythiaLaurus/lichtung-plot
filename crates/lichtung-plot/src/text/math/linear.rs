//! A logical reading of the actual tree, independent of paint, glyph order,
//! TeX spelling, or XML tag names.

use super::{append, operation, push, Accent, Formula, Id, Kind, Length, Overlay, Pair, Result};

enum Event<'a> {
    Node(Id),
    Text(&'a str),
    Char(char),
}

impl Formula {
    pub(crate) fn linear(&self) -> Result<String> {
        let mut output = String::new();
        let mut work = vec![Event::Node(self.root)];
        while let Some(event) = work.pop() {
            operation::check()?;
            match event {
                Event::Text(s) => append(&mut output, s)?,
                Event::Char(c) => append(&mut output, c.encode_utf8(&mut [0; 4]))?,
                Event::Node(id) => self.schedule(id, &mut work)?,
            }
        }
        Ok(output)
    }

    fn schedule<'a>(&'a self, id: Id, work: &mut Vec<Event<'a>>) -> Result<()> {
        use Event::{Char, Node, Text};
        match &self.nodes[id].kind {
            Kind::Row(items) => {
                for &item in items.iter().rev() {
                    push(work, Node(item))?;
                }
            }
            Kind::Atom { text, .. } => push(work, Text(text))?,
            Kind::AllowBreak | Kind::Style(_) | Kind::Space(_) | Kind::Middle(None) => {}
            Kind::Alphabet { body, .. }
            | Kind::Overlay {
                mode: Overlay::LeftLap | Overlay::RightLap,
                body,
            } => push(work, Node(*body))?,
            Kind::Overlay {
                mode: Overlay::Phantom,
                body,
            } => wrap(work, "phantom(", *body)?,
            Kind::Scripts { base, left, right } => {
                pair(work, *right, "_(", "^(")?;
                let compound = match &self.nodes[*base].kind {
                    Kind::Row(items) => items
                        .iter()
                        .filter(|&&id| !matches!(self.nodes[id].kind, Kind::AllowBreak))
                        .nth(1)
                        .is_some(),
                    _ => false,
                };
                if compound {
                    wrap(work, "(", *base)?;
                } else {
                    push(work, Node(*base))?;
                }
                pair(work, *left, "left_sub(", "left_sup(")?;
            }
            Kind::UnderOver { base, marks } => under_over(work, *base, *marks)?,
            Kind::Fraction {
                numerator,
                denominator,
                options,
            } => {
                let stack = matches!(
                    options.rule,
                    Some(Length::Em(0.) | Length::Mu(0.) | Length::Pt(0.) | Length::Bp(0.))
                );
                if let Some(c) = options.right {
                    push(work, Char(c))?;
                }
                push(work, Text(")"))?;
                push(work, Node(*denominator))?;
                push(work, Text(if stack { ", " } else { ")/(" }))?;
                push(work, Node(*numerator))?;
                push(work, Text(if stack { "stack(" } else { "(" }))?;
                if let Some(c) = options.left {
                    push(work, Char(c))?;
                }
            }
            Kind::Radical {
                index: Some(index),
                body,
            } => {
                push(work, Text(")"))?;
                push(work, Node(*body))?;
                push(work, Text(", "))?;
                push(work, Node(*index))?;
                push(work, Text("root("))?;
            }
            Kind::Radical { index: None, body } => wrap(work, "sqrt(", *body)?,
            Kind::Fenced { left, body, right } => {
                if let Some(c) = right {
                    push(work, Char(*c))?;
                }
                push(work, Node(*body))?;
                if let Some(c) = left {
                    push(work, Char(*c))?;
                }
            }
            Kind::Middle(Some(c)) => push(work, Char(*c))?,
            Kind::Accent { mark, body } => match mark {
                Accent::Short(c) | Accent::Wide(c) => {
                    wrap(work, "(", *body)?;
                    push(work, Char(*c))?;
                }
                Accent::Overline => wrap(work, "overline(", *body)?,
                Accent::Underline => wrap(work, "underline(", *body)?,
                Accent::Overbrace => wrap(work, "overbrace(", *body)?,
                Accent::Underbrace => wrap(work, "underbrace(", *body)?,
            },
            Kind::Grid(grid) => matrix(work, &grid.rows)?,
        }
        Ok(())
    }
}

fn matrix(work: &mut Vec<Event<'_>>, rows: &[Vec<Id>]) -> Result<()> {
    push(work, Event::Text("]"))?;
    for (i, row) in rows.iter().enumerate().rev() {
        for (j, &cell) in row.iter().enumerate().rev() {
            push(work, Event::Node(cell))?;
            if j != 0 {
                push(work, Event::Text(", "))?;
            }
        }
        if i != 0 {
            push(work, Event::Text("; "))?;
        }
    }
    push(work, Event::Text("["))
}

fn wrap<'a>(work: &mut Vec<Event<'a>>, prefix: &'a str, body: Id) -> Result<()> {
    push(work, Event::Text(")"))?;
    push(work, Event::Node(body))?;
    push(work, Event::Text(prefix))
}

fn pair<'a>(work: &mut Vec<Event<'a>>, pair: Pair, lower: &'a str, upper: &'a str) -> Result<()> {
    if let Some(id) = pair.upper {
        wrap(work, upper, id)?;
    }
    if let Some(id) = pair.lower {
        wrap(work, lower, id)?;
    }
    Ok(())
}

fn under_over(work: &mut Vec<Event<'_>>, base: Id, marks: Pair) -> Result<()> {
    use Event::{Node, Text};
    push(work, Text(")"))?;
    if let Some(id) = marks.upper {
        push(work, Node(id))?;
        push(work, Text(", "))?;
    }
    if let Some(id) = marks.lower {
        push(work, Node(id))?;
        push(work, Text(", "))?;
    }
    push(work, Node(base))?;
    push(
        work,
        Text(match (marks.lower, marks.upper) {
            (Some(_), Some(_)) => "underover(",
            (Some(_), None) => "under(",
            _ => "over(",
        }),
    )?;
    Ok(())
}
