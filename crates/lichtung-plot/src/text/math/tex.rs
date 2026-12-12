//! Iterative operand reduction. Each open group/fence/cell owns its pending
//! prefix operations and the scripts of its last complete atom. Script pairs
//! are sealed together so no child can outlive or precede a missing base.

use super::table::Table;
use super::{
    append, commands, copy, operation, push, tokens, Accent, Alphabet, Class, Formula, Fraction,
    Id, Kind, Length, Level, Limits, Overlay, Pair, Result, Span,
};
use crate::Error;
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

pub(crate) fn parse(
    source: impl Into<std::sync::Arc<str>>,
    macros: &[(String, String)],
) -> Result<Formula> {
    let mut tree = Formula::new(source.into())?;
    tokens::expand(&mut tree, macros)?;
    Parser {
        tree,
        pos: 0,
        frame: Frame::new(End::Top, 0, 0),
        parents: Vec::new(),
    }
    .run()
}

enum End {
    Top,
    Group,
    Index,
    Fence(Option<char>),
    Table(Table),
}

enum Op {
    Alphabet(Alphabet),
    Radical(Option<Id>),
    Fraction(Fraction, Option<Id>),
    Set { upper: bool, mark: Option<Id> },
    Prescript(Pair),
    Accent(Accent),
    Overlay(Overlay),
    Script(bool),
}

struct Frame {
    end: End,
    start: usize,
    cell_start: usize,
    items: Vec<Id>,
    pending: Vec<(usize, Op)>,
    left: Pair,
    right: Pair,
    script_start: Option<usize>,
    awaiting_base: bool,
    limit_set: bool,
    prefix: bool,
}

impl Frame {
    fn new(end: End, start: usize, cell_start: usize) -> Self {
        Self {
            end,
            start,
            cell_start,
            items: Vec::new(),
            pending: Vec::new(),
            left: Pair::default(),
            right: Pair::default(),
            script_start: None,
            awaiting_base: false,
            limit_set: false,
            prefix: true,
        }
    }

    fn script_slot(&mut self, upper: bool) -> &mut Option<Id> {
        let pair = if self.awaiting_base {
            &mut self.left
        } else {
            &mut self.right
        };
        if upper {
            &mut pair.upper
        } else {
            &mut pair.lower
        }
    }
}

struct Parser {
    tree: Formula,
    pos: usize,
    frame: Frame,
    parents: Vec<Frame>,
}

impl Parser {
    fn run(mut self) -> Result<Formula> {
        loop {
            super::progress(self.pos)?;
            self.skip();
            let start = self.pos;
            if self.pos == self.tree.tokens.len() {
                break;
            }
            self.pos += 1;
            let word = self.word(start);
            match word {
                "{" => self.open(End::Group, start)?,
                "}" => self.close_group(start)?,
                "]" if matches!(self.frame.end, End::Index) => self.close_index(start)?,
                "^" | "_" | "'" | "′" => self.script(start)?,
                "&" | r"\\" => self.separator(start)?,
                "$" | "#" | "%" => {
                    return Err(self.error(start, "reserved character must be escaped"))
                }
                _ if word.starts_with('\\') => self.command(start)?,
                _ => {
                    let c = word.chars().next().unwrap();
                    self.symbol(start, c)?;
                }
            }
        }
        self.complete()?;
        self.tree.root = match &self.frame.end {
            End::Top => self.row(0, self.pos)?,
            End::Table(table) if table.name.is_empty() => self.finish_table(self.pos)?,
            End::Fence(_) => return Err(self.error(self.frame.start, "missing \\right")),
            End::Index => return Err(self.error(self.frame.start, "missing ] in root index")),
            End::Group => return Err(self.error(self.frame.start, "unclosed math group")),
            End::Table(_) => return Err(self.error(self.frame.start, "unclosed math environment")),
        };
        if !self.tree.nodes[self.tree.root].has_operand {
            return Err(self.tree.error(0..self.tree.source.len(), "empty formula"));
        }
        self.tree.nodes[self.tree.root].span = 0..self.tree.source.len();
        operation::checkpoint()?;
        Ok(self.tree)
    }

    fn word(&self, index: usize) -> &str {
        self.tree.spelling(&self.tree.tokens[index])
    }

    fn peek(&self) -> Option<&str> {
        self.tree
            .tokens
            .get(self.pos)
            .map(|t| self.tree.spelling(t))
    }

    fn skip(&mut self) {
        while self.peek().is_some_and(|word| word.trim().is_empty()) {
            self.pos += 1;
        }
    }

    fn span(&self, start: usize, end: usize) -> Span {
        let Some(first) = self.tree.tokens.get(start) else {
            return self.tree.source.len()..self.tree.source.len();
        };
        if start == end {
            return first.span.start..first.span.start;
        }
        let last = &self.tree.tokens[end - 1];
        first.span.start.min(last.span.start)..first.span.end.max(last.span.end)
    }

    fn error(&self, index: usize, message: impl Into<String>) -> Error {
        let mut error = self.tree.error(self.span(index, index + 1), message);
        if let Some(token) = self.tree.tokens.get(index) {
            if let Some(i) = token.definition {
                error = error.with_prefix(&format!(
                    "macro {} at bytes {:?}",
                    self.tree.definitions[i].name, token.spelling
                ));
            }
        }
        error
    }

    fn add(&mut self, start: usize, kind: Kind) -> Result<Id> {
        self.tree
            .add(kind, self.span(start, self.pos), start..self.pos)
    }

    fn row(&mut self, start: usize, end: usize) -> Result<Id> {
        let items = std::mem::take(&mut self.frame.items);
        self.tree
            .add(Kind::Row(items), self.span(start, end), start..end)
    }

    fn open(&mut self, end: End, start: usize) -> Result<()> {
        let parent = std::mem::replace(&mut self.frame, Frame::new(end, start, self.pos));
        push(&mut self.parents, parent)
    }

    fn close_group(&mut self, at: usize) -> Result<()> {
        match &self.frame.end {
            End::Group => {
                self.complete()?;
                let start = self.frame.start;
                // {}_Z^A introduces a left pair even in the middle of a
                // formula. Do not allocate a phantom base in the arena.
                if self.frame.items.is_empty()
                    && self
                        .parents
                        .last()
                        .is_some_and(|parent| parent.pending.is_empty())
                {
                    self.skip();
                    if matches!(self.peek(), Some("_" | "^")) {
                        self.frame = self.parents.pop().unwrap();
                        self.seal_scripts()?;
                        self.frame.script_start = Some(start);
                        self.frame.awaiting_base = true;
                        return Ok(());
                    }
                }
                let id = self.row(start, self.pos)?;
                self.frame = self.parents.pop().unwrap();
                self.feed(id)
            }
            End::Table(table) if table.name == "substack" => self.close_table(at),
            _ => Err(self.error(at, "unexpected }")),
        }
    }

    fn close_index(&mut self, at: usize) -> Result<()> {
        self.complete()?;
        let index = self.row(self.frame.cell_start, at)?;
        if !self.tree.nodes[index].has_operand {
            return Err(self.error(at, "empty root index"));
        }
        let start = self.frame.start;
        self.frame = self.parents.pop().unwrap();
        self.expect(start, Op::Radical(Some(index)))
    }

    fn expect(&mut self, start: usize, op: Op) -> Result<()> {
        push(&mut self.frame.pending, (start, op))
    }

    fn emit(&mut self, start: usize, kind: Kind) -> Result<()> {
        let id = self.add(start, kind)?;
        self.feed(id)
    }

    fn feed(&mut self, mut id: Id) -> Result<()> {
        while let Some((start, op)) = self.frame.pending.pop() {
            operation::check()?;
            let optional_slot = matches!(op, Op::Prescript(Pair { lower: None, .. }))
                && matches!(&self.tree.nodes[id].kind, Kind::Row(items) if items.is_empty());
            if !self.tree.nodes[id].has_operand && !optional_slot {
                return Err(self.error(start, "empty math operand"));
            }
            let kind = match op {
                Op::Alphabet(alphabet) => Kind::Alphabet { alphabet, body: id },
                Op::Radical(index) => Kind::Radical { index, body: id },
                Op::Accent(mark) => Kind::Accent { mark, body: id },
                Op::Overlay(mode) => Kind::Overlay { mode, body: id },
                Op::Fraction(options, None) => {
                    return self.expect(start, Op::Fraction(options, Some(id)))
                }
                Op::Fraction(options, Some(numerator)) => Kind::Fraction {
                    numerator,
                    denominator: id,
                    options,
                },
                Op::Set { upper, mark: None } => {
                    return self.expect(
                        start,
                        Op::Set {
                            upper,
                            mark: Some(id),
                        },
                    )
                }
                Op::Set { upper, mark } => Kind::UnderOver {
                    base: id,
                    marks: if upper {
                        Pair {
                            upper: mark,
                            lower: None,
                        }
                    } else {
                        Pair {
                            lower: mark,
                            upper: None,
                        }
                    },
                },
                Op::Prescript(mut left) => {
                    if left.upper.is_none() {
                        left.upper = Some(id);
                        return self.expect(start, Op::Prescript(left));
                    }
                    if left.lower.is_none() {
                        left.lower = Some(id);
                        return self.expect(start, Op::Prescript(left));
                    }
                    left.upper = left.upper.filter(|&i| self.tree.nodes[i].has_operand);
                    left.lower = left.lower.filter(|&i| self.tree.nodes[i].has_operand);
                    if left == Pair::default() {
                        return Err(self.error(start, "prescript requires at least one script"));
                    }
                    if self.frame.pending.is_empty() {
                        self.seal_scripts()?;
                        self.frame.left = left;
                        self.frame.script_start = Some(start);
                        self.frame.awaiting_base = true;
                        break;
                    }
                    Kind::Scripts {
                        base: id,
                        left,
                        right: Pair::default(),
                    }
                }
                Op::Script(upper) => {
                    *self.frame.script_slot(upper) = Some(id);
                    return Ok(());
                }
            };
            id = self.add(start, kind)?;
        }
        self.push_item(id)
    }

    fn push_item(&mut self, id: Id) -> Result<()> {
        if self.frame.awaiting_base {
            if !self.tree.nodes[id].script_base() {
                return Err(self.error(self.tree.nodes[id].tokens.start, "expected a script base"));
            }
            self.frame.awaiting_base = false;
        } else {
            self.seal_scripts()?;
        }
        self.frame.limit_set = false;
        match self.tree.nodes[id].kind {
            Kind::Atom { class, .. } => {
                self.frame.prefix = matches!(
                    class,
                    Class::Open
                        | Class::Relation
                        | Class::Binary
                        | Class::Unary
                        | Class::Punctuation
                        | Class::Function(_)
                        | Class::Operator(_)
                );
            }
            Kind::Space(_) | Kind::Style(_) | Kind::AllowBreak => {}
            Kind::Middle(_) => self.frame.prefix = true,
            _ => self.frame.prefix = false,
        }
        push(&mut self.frame.items, id)
    }

    fn seal_scripts(&mut self) -> Result<()> {
        if let Some(start) = self.frame.script_start.take() {
            if self.frame.awaiting_base {
                return Err(self.error(start, "missing script base"));
            }
            let Some(base) = self.frame.items.pop() else {
                return Err(self.error(start, "missing script base"));
            };
            let left = std::mem::take(&mut self.frame.left);
            let right = std::mem::take(&mut self.frame.right);
            let mut end = self.tree.nodes[base].tokens.end;
            for id in [right.lower, right.upper].into_iter().flatten() {
                end = end.max(self.tree.nodes[id].tokens.end);
            }
            let id = self.tree.add(
                Kind::Scripts { base, left, right },
                self.span(start, end),
                start..end,
            )?;
            push(&mut self.frame.items, id)?;
        }
        Ok(())
    }

    fn complete(&mut self) -> Result<()> {
        if let Some((start, _)) = self.frame.pending.last() {
            return Err(self.error(*start, "missing math operand"));
        }
        self.seal_scripts()
    }

    fn script(&mut self, start: usize) -> Result<()> {
        if !self.frame.pending.is_empty() {
            return Err(self.error(start, "expected operand before script"));
        }
        let prime = matches!(self.word(start), "'" | "′");
        let upper = self.word(start) != "_";
        let mut origin = start;
        if self.frame.awaiting_base || self.frame.items.is_empty() {
            if prime {
                return Err(self.error(start, "prime requires a base"));
            }
            self.frame.awaiting_base = true;
        } else if let Some(&base) = self.frame.items.last() {
            let node = &self.tree.nodes[base];
            if !node.script_base() {
                return Err(self.error(start, "script requires a base"));
            }
            origin = node.tokens.start;
        }
        if self.frame.script_slot(upper).is_some() {
            return Err(self.error(start, "duplicate script on the same side"));
        }
        self.frame.script_start.get_or_insert(origin);
        self.expect(start, Op::Script(upper))?;
        if prime {
            let mut text = copy("′")?;
            while matches!(self.peek(), Some("'" | "′")) {
                self.pos += 1;
                append(&mut text, "′")?;
            }
            self.emit(
                start,
                Kind::Atom {
                    text,
                    class: Class::Ordinary,
                },
            )?;
        }
        Ok(())
    }

    fn limits(&mut self, start: usize, mode: Limits) -> Result<()> {
        if self.frame.limit_set
            || self.frame.right != Pair::default()
            || !self.frame.pending.is_empty()
        {
            return Err(self.error(start, "misplaced or duplicate limits modifier"));
        }
        let Some(&base) = self.frame.items.last() else {
            return Err(self.error(start, "missing operator"));
        };
        let span = self.span(self.tree.nodes[base].tokens.start, self.pos);
        let node = &mut self.tree.nodes[base];
        let Kind::Atom {
            class: Class::Operator(limit) | Class::Function(limit),
            ..
        } = &mut node.kind
        else {
            return Err(self.error(start, "limits require an operator"));
        };
        *limit = mode;
        node.tokens.end = self.pos;
        node.span = span;
        self.frame.limit_set = true;
        Ok(())
    }

    fn symbol(&mut self, start: usize, c: char) -> Result<()> {
        let c = if c == '-' { '−' } else { c };
        let class = commands::classify(c, self.frame.prefix || !self.frame.pending.is_empty());
        let mut text = copy(c.encode_utf8(&mut [0; 4]))?;
        // A following mark belongs to this base, including when the base
        // came from a command. Scripts bind to the full unit.
        // Look through discretionary commands without consuming a genuine
        // opportunity after the last mark. Keep the intervening tokens in
        // this atom's original range, including macro expansion provenance.
        let mut look = self.pos;
        while let Some(token) = self.tree.tokens.get(look) {
            let word = self.tree.spelling(token);
            if word.starts_with(|c: char| c.general_category_group() == GeneralCategoryGroup::Mark)
            {
                append(&mut text, word)?;
                self.pos = look + 1;
            } else if word != r"\allowbreak" && !word.trim().is_empty() {
                break;
            }
            super::progress(look)?;
            look += 1;
        }
        self.emit(start, Kind::Atom { text, class })
    }

    fn command(&mut self, start: usize) -> Result<()> {
        let name = &self.word(start)[1..];
        if let Some(c) = commands::symbol(name) {
            return self.symbol(start, c);
        }
        if let Some(limits) = commands::function(name) {
            return self.emit(
                start,
                Kind::Atom {
                    text: copy(name)?,
                    class: Class::Function(limits),
                },
            );
        }
        if let Some(alphabet) = commands::alphabet(name) {
            return self.expect(start, Op::Alphabet(alphabet));
        }
        if let Some(mark) = commands::accent(name) {
            return self.expect(start, Op::Accent(mark));
        }
        if let Some(mode) = commands::overlay(name) {
            return self.expect(start, Op::Overlay(mode));
        }
        if let Some(level) = commands::level(name) {
            return self.modifier(start, Kind::Style(level));
        }
        if let Some(space) = commands::space(name) {
            return self.modifier(start, Kind::Space(space));
        }
        match name {
            "allowbreak" => self.modifier(start, Kind::AllowBreak),
            "limits" => self.limits(start, Limits::Always),
            "nolimits" => self.limits(start, Limits::Side),
            "prescript" => self.expect(start, Op::Prescript(Pair::default())),
            "overset" | "underset" => self.expect(
                start,
                Op::Set {
                    upper: name == "overset",
                    mark: None,
                },
            ),
            "text" | "operatorname" => self.text(start, name == "operatorname"),
            "hspace" => {
                let at = self.pos;
                let value = self.literal(false)?;
                let space = commands::length(&value, true)
                    .ok_or_else(|| self.error(at, "invalid math spacing length"))?;
                self.modifier(start, Kind::Space(space))
            }
            "sqrt" => {
                self.skip();
                if self.peek() == Some("[") {
                    self.pos += 1;
                    self.open(End::Index, start)
                } else {
                    self.expect(start, Op::Radical(None))
                }
            }
            "frac" | "tfrac" | "dfrac" | "binom" | "genfrac" => self.fraction(start),
            "left" | "right" | "middle" => self.fence(start),
            "begin" => self.begin(start),
            "end" => self.end(start),
            "substack" => {
                self.brace()?;
                let table = Table::new(&self.tree, self.span(start, self.pos), "substack", "")?;
                self.open(End::Table(table), start)
            }
            _ => Err(self.error(start, format!("unknown math command \\{name}"))),
        }
    }

    fn modifier(&mut self, start: usize, kind: Kind) -> Result<()> {
        if !self.frame.pending.is_empty() {
            return Err(self.error(start, "expected an operand"));
        }
        self.emit(start, kind)
    }

    fn brace(&mut self) -> Result<()> {
        self.skip();
        if self.peek() != Some("{") {
            return Err(self.error(self.pos, "expected {"));
        }
        self.pos += 1;
        Ok(())
    }

    /// Text mode keeps actual whitespace and hyphens. Structural arguments
    /// (column specifications, lengths, names) do not run a second parser.
    fn literal(&mut self, text: bool) -> Result<String> {
        self.brace()?;
        let start = self.pos - 1;
        let mut output = String::new();
        let mut depth = 1;
        while self.pos < self.tree.tokens.len() {
            operation::check()?;
            let at = self.pos;
            self.pos += 1;
            match self.word(at) {
                "}" => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(output);
                    }
                }
                "{" if text => depth += 1,
                "{" => return Err(self.error(at, "unexpected nested group")),
                word if text && word.starts_with('\\') => {
                    let escape = &word[1..];
                    if matches!(escape, "$" | "#" | "&" | "%" | "_" | "{" | "}" | " ") {
                        append(&mut output, escape)?;
                    } else if escape == "backslash" {
                        append(&mut output, "\\")?;
                    } else {
                        return Err(self.error(at, "unsupported text escape"));
                    }
                }
                word => append(&mut output, word)?,
            }
        }
        Err(self.error(start, "unclosed argument"))
    }

    fn text(&mut self, start: usize, operator: bool) -> Result<()> {
        self.skip();
        let class = if !operator {
            Class::Text
        } else if self.peek() == Some("*") {
            self.pos += 1;
            Class::Function(Limits::Display)
        } else {
            Class::Function(Limits::Side)
        };
        let text = self.literal(true)?;
        if operator && text.trim().is_empty() {
            return Err(self.error(start, "empty operator name"));
        }
        self.emit(start, Kind::Atom { text, class })
    }

    fn fraction(&mut self, start: usize) -> Result<()> {
        let mut options = Fraction::default();
        match self.word(start) {
            r"\tfrac" => options.level = Some(Level::Inline),
            r"\dfrac" => options.level = Some(Level::Display),
            r"\binom" => {
                options.left = Some('(');
                options.right = Some(')');
                options.rule = Some(Length::Em(0.));
            }
            r"\genfrac" => {
                options.left = self.fraction_delimiter()?;
                options.right = self.fraction_delimiter()?;
                let at = self.pos;
                let rule = self.literal(false)?;
                if !rule.trim().is_empty() {
                    options.rule = Some(
                        commands::length(&rule, false)
                            .ok_or_else(|| self.error(at, "invalid fraction rule thickness"))?,
                    );
                }
                let at = self.pos;
                options.level = match self.literal(false)?.trim() {
                    "" => None,
                    "0" => Some(Level::Display),
                    "1" => Some(Level::Inline),
                    "2" => Some(Level::Script),
                    "3" => Some(Level::ScriptScript),
                    _ => return Err(self.error(at, "fraction style must be empty or 0 through 3")),
                };
            }
            _ => {}
        }
        self.expect(start, Op::Fraction(options, None))
    }

    fn fraction_delimiter(&mut self) -> Result<Option<char>> {
        self.brace()?;
        self.skip();
        let value = if self.peek() == Some("}") {
            None
        } else {
            self.delimiter()?
        };
        self.skip();
        if self.peek() != Some("}") {
            return Err(self.error(self.pos, "expected one delimiter"));
        }
        self.pos += 1;
        Ok(value)
    }

    fn delimiter(&mut self) -> Result<Option<char>> {
        self.skip();
        if self.peek() == Some(".") {
            self.pos += 1;
            return Ok(None);
        }
        let delimiter = self
            .peek()
            .and_then(commands::delimiter)
            .ok_or_else(|| self.error(self.pos, "invalid or missing delimiter"))?;
        self.pos += 1;
        Ok(Some(delimiter))
    }

    fn fence(&mut self, start: usize) -> Result<()> {
        let delimiter = self.delimiter()?;
        if self.word(start) == r"\left" {
            return self.open(End::Fence(delimiter), start);
        }
        let End::Fence(left) = self.frame.end else {
            return Err(self.error(start, "expected matching \\left"));
        };
        self.complete()?;
        // A bare middle opens a new segment. A scripted visible middle is
        // itself an evaluation point and may finish the fenced expression.
        if !self
            .frame
            .items
            .iter()
            .rev()
            .map(|&id| &self.tree.nodes[id])
            .take_while(|node| !matches!(node.kind, Kind::Middle(_)))
            .any(|node| node.has_operand)
        {
            return Err(self.error(start, "empty delimiter segment"));
        }
        if self.word(start) == r"\middle" {
            return self.emit(start, Kind::Middle(delimiter));
        }
        let body = self.row(self.frame.cell_start, start)?;
        let origin = self.frame.start;
        self.frame = self.parents.pop().unwrap();
        self.emit(
            origin,
            Kind::Fenced {
                left,
                body,
                right: delimiter,
            },
        )
    }

    fn begin(&mut self, start: usize) -> Result<()> {
        let name = self.literal(false)?;
        if name.is_empty() || name == "substack" {
            return Err(self.error(start, "invalid environment name"));
        }
        let spec = if matches!(name.as_str(), "array" | "alignedat" | "alignat*") {
            self.literal(false)?
        } else {
            String::new()
        };
        let table = Table::new(&self.tree, self.span(start, self.pos), &name, &spec)?;
        self.open(End::Table(table), start)
    }

    fn end(&mut self, start: usize) -> Result<()> {
        let name = self.literal(false)?;
        if !matches!(&self.frame.end, End::Table(table) if !name.is_empty() && name != "substack" && table.name == name)
        {
            return Err(self.error(start, format!("unmatched end of {name}")));
        }
        self.close_table(start)
    }

    fn separator(&mut self, start: usize) -> Result<()> {
        let column = self.word(start) == "&";
        if !column && matches!(self.frame.end, End::Top) {
            self.frame.end =
                End::Table(Table::new(&self.tree, self.span(start, self.pos), "", "")?);
        }
        self.complete()?;
        let cell = self.row(self.frame.cell_start, start)?;
        let separator = column.then(|| self.span(start, self.pos));
        let End::Table(table) = &mut self.frame.end else {
            return Err(self.error(start, "unexpected alignment or row separator"));
        };
        table.cell(&self.tree, cell, separator)?;
        if !column {
            table.finish_row()?;
        }
        self.frame.cell_start = self.pos;
        self.frame.prefix = true;
        self.frame.limit_set = false;
        Ok(())
    }

    fn finish_table(&mut self, at: usize) -> Result<Id> {
        let End::Table(mut table) = std::mem::replace(&mut self.frame.end, End::Top) else {
            unreachable!()
        };
        if !table.row.is_empty() || !self.frame.items.is_empty() {
            let cell = self.row(self.frame.cell_start, at)?;
            table.cell(&self.tree, cell, None)?;
            table.finish_row()?;
        }
        if table.grid.rows.is_empty() {
            return Err(self.error(self.frame.start, "empty math environment"));
        }
        self.add(self.frame.start, Kind::Grid(table.grid))
    }

    fn close_table(&mut self, at: usize) -> Result<()> {
        self.complete()?;
        let id = self.finish_table(at)?;
        self.frame = self.parents.pop().unwrap();
        self.feed(id)
    }
}
