//! Both lexical profiles produce the same ordered, signed atomic powers.
use super::{
    algebra::{checked, Form, Power},
    catalog::Atom,
    error, Result, UnitFormat, UnitPower, UnitRegistry, UnitSyntax,
};
use num_traits::{One, Zero};
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Term {
    pub atom: Atom,
    pub power: Power,
}

fn push<T>(values: &mut Vec<T>, value: T) -> Result<()> {
    values
        .try_reserve(1)
        .map_err(|e| error(format!("unit expression storage: {e}")))?;
    values.push(value);
    Ok(())
}

pub(super) fn parse(
    registry: &UnitRegistry,
    expression: &str,
    syntax: UnitSyntax,
) -> Result<(Vec<Term>, Form)> {
    crate::operation::check()?;
    if syntax == UnitSyntax::Ucum
        && (!expression.is_ascii() || expression.contains(char::is_whitespace))
    {
        return Err(error("UCUM codes require ASCII without spaces"));
    }
    let mut parser = Parser {
        rest: expression.trim(),
        registry,
        syntax,
    };
    let terms = parser.product()?;
    if !parser.rest.is_empty() {
        return Err(error(format!("unexpected unit suffix {:?}", parser.rest)));
    }
    let form = if terms.len() == 1 && terms[0].power.is_one() {
        terms[0].atom.form.clone()
    } else {
        let mut form = Form::default();
        for term in &terms {
            crate::operation::check()?;
            form.combine(&term.atom.form, term.power)?;
        }
        form.scale.cancel_factors()?;
        form
    };
    Ok((terms, form))
}

struct Parser<'a> {
    rest: &'a str,
    registry: &'a UnitRegistry,
    syntax: UnitSyntax,
}

const SUPERSCRIPTS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁻⁺";
fn superscript(c: char) -> bool {
    SUPERSCRIPTS.contains(c)
}

impl<'a> Parser<'a> {
    fn take(&mut self, token: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    // Groups are stored in opening order. During parsing, parent indices
    // form an explicit stack; one forward pass then propagates all powers.
    // Even nested products never copy or rescan a group's descendants.
    fn product(&mut self) -> Result<Vec<Term>> {
        struct Group {
            parent: Option<usize>,
            power: Power,
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut owners = Vec::new();
        let mut terms = Vec::new();
        let mut parent = None;
        let mut divide = self.syntax == UnitSyntax::Ucum && self.take("/");
        loop {
            crate::operation::check()?;
            self.rest = self.rest.trim_start();
            let root = self.syntax == UnitSyntax::Scientific && self.take("√");
            let sqrt = !root && self.syntax == UnitSyntax::Scientific && self.take("sqrt(");
            let scale = Power::new(
                if divide { -1 } else { 1 },
                if root || sqrt { 2 } else { 1 },
            );
            if sqrt || self.take("(") {
                push(
                    &mut groups,
                    Group {
                        parent,
                        power: scale,
                    },
                )?;
                parent = Some(groups.len() - 1);
                divide = self.syntax == UnitSyntax::Ucum && self.take("/");
                continue;
            }
            let token = self.token()?;
            let atom = self.registry.atom(token, self.syntax)?;
            push(
                &mut terms,
                Term {
                    atom,
                    power: checked(scale * self.exponent()?)?,
                },
            )?;
            push(&mut owners, parent)?;
            self.rest = self.rest.trim_start();
            while self.take(")") {
                crate::operation::check()?;
                let index = parent.ok_or_else(|| error("unmatched closing unit parenthesis"))?;
                let group = &mut groups[index];
                parent = group.parent;
                group.power = checked(group.power * self.exponent()?)?;
                self.rest = self.rest.trim_start();
            }
            divide = self.take("/");
            if !divide
                && !match self.syntax {
                    UnitSyntax::Scientific => self.take("*") || self.take("·"),
                    UnitSyntax::Ucum => self.take("."),
                }
            {
                break;
            }
        }
        if parent.is_some() {
            return Err(error("unclosed unit group"));
        }
        for index in 0..groups.len() {
            crate::operation::check()?;
            if let Some(p) = groups[index].parent {
                groups[index].power = checked(groups[index].power * groups[p].power)?;
            }
        }
        for (term, owner) in terms.iter_mut().zip(owners) {
            crate::operation::check()?;
            if let Some(index) = owner {
                term.power = checked(term.power * groups[index].power)?;
            }
            if !term.power.is_one() && !term.atom.form.offset.is_zero() {
                return Err(error(
                    "temperature point cannot be raised to a power or used as a divisor",
                ));
            }
        }
        Ok(terms)
    }
    fn token(&mut self) -> Result<&'a str> {
        let length = if self.syntax == UnitSyntax::Ucum && self.rest.starts_with('[') {
            self.rest.find(']').map_or(0, |n| n + 1)
        } else if self.rest.starts_with('1') {
            1
        } else {
            self.rest
                .find(|c: char| {
                    c.is_whitespace()
                        || "*/·.()^".contains(c)
                        || superscript(c)
                        || (self.syntax == UnitSyntax::Ucum
                            && (c.is_ascii_digit() || "+-".contains(c)))
                })
                .unwrap_or(self.rest.len())
        };
        if length == 0 {
            return Err(error(format!("expected unit near {:?}", self.rest)));
        }
        let (token, rest) = self.rest.split_at(length);
        self.rest = rest;
        Ok(token)
    }

    fn exponent(&mut self) -> Result<Power> {
        if self.syntax == UnitSyntax::Scientific {
            if self.take("^") || self.take("**") {
                let group = self.take("(");
                let n = self.integer()?;
                let d = if group && self.take("/") {
                    self.integer()?
                } else {
                    1
                };
                if group && !self.take(")") {
                    return Err(error("unclosed unit exponent"));
                }
                return UnitPower(n, d).ratio();
            }
            if self.rest.starts_with(superscript) {
                let len = self
                    .rest
                    .find(|c| !superscript(c))
                    .unwrap_or(self.rest.len());
                let mut digits = String::new();
                crate::data::source::reserve_source_string(&mut digits, len)?;
                digits.extend(self.rest[..len].chars().map(|c| {
                    let i = SUPERSCRIPTS
                        .chars()
                        .position(|s| s == c)
                        .expect("superscript");
                    char::from(b"0123456789-+"[i])
                }));
                self.rest = &self.rest[len..];
                return UnitPower(
                    digits
                        .parse()
                        .map_err(|_| error("invalid superscript exponent"))?,
                    1,
                )
                .ratio();
            }
        } else if self
            .rest
            .starts_with(|c: char| c.is_ascii_digit() || "+-".contains(c))
        {
            return UnitPower(self.integer()?, 1).ratio();
        }
        Ok(Power::one())
    }

    fn integer(&mut self) -> Result<i32> {
        let start = self.rest;
        let _ = self.take("-") || self.take("+");
        self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        start[..start.len() - self.rest.len()]
            .parse()
            .map_err(|_| error("invalid or oversized unit exponent"))
    }
}

pub(super) fn has_display_superscript(terms: &[Term]) -> bool {
    terms
        .iter()
        .any(|term| term.power.is_integer() && !term.power.is_one())
}

pub(super) fn push_display_runs(
    terms: &[Term],
    runs: &mut Vec<crate::TextRun>,
    plain: &mut String,
) -> Result<()> {
    for (index, term) in terms.iter().enumerate() {
        crate::operation::check()?;
        let name = term.atom.scientific();
        let extra = name
            .len()
            .checked_add(if index > 0 { "·".len() } else { 0 })
            .ok_or_else(|| error("unit spelling length overflow"))?;
        crate::data::source::reserve_source_string(plain, extra)?;
        if index > 0 {
            plain.push('·');
        }
        plain.push_str(&name);
        let p = term.power;
        if p.is_one() {
            continue;
        }
        if p.is_integer() {
            if !plain.is_empty() {
                crate::data::source::reserve_source(runs, 1)?;
                runs.push(crate::TextRun::from(std::mem::take(plain)));
            }
            let n = *p.numer();
            let digits = n.unsigned_abs().to_string();
            let mut exponent = String::new();
            let len = digits
                .len()
                .checked_add(if n < 0 { '−'.len_utf8() } else { 0 })
                .ok_or_else(|| error("unit exponent length overflow"))?;
            crate::data::source::reserve_source_string(&mut exponent, len)?;
            if n < 0 {
                exponent.push('−');
            }
            exponent.push_str(&digits);
            crate::data::source::reserve_source(runs, 1)?;
            runs.push(crate::TextRun::Superscript(exponent.into()));
        } else {
            let frac = format!("^({p})");
            crate::data::source::reserve_source_string(plain, frac.len())?;
            plain.push_str(&frac);
        }
    }
    Ok(())
}

pub(super) fn format_terms(terms: &[Term], format: UnitFormat) -> Result<String> {
    let mut output = String::new();
    let separator = match format {
        UnitFormat::Unicode => "·",
        UnitFormat::Ascii => "*",
        UnitFormat::Ucum => ".",
        UnitFormat::Latex => "\\,",
    };
    for term in terms {
        crate::operation::check()?;
        let mut name = term.atom.scientific();
        let p = term.power;
        match format {
            UnitFormat::Ucum => {
                if !p.is_integer() {
                    return Err(error("fractional powers have no UCUM encoding"));
                }
                name = term.atom.ucum()?;
                if !p.is_one() {
                    name.push_str(&p.to_string());
                }
            }
            UnitFormat::Latex => {
                name = format!(
                    "\\mathrm{{{}}}",
                    name.replace('_', "\\_")
                        .replace('%', "\\%")
                        .replace('µ', "\\mu ")
                        .replace('Ω', "\\Omega ")
                        .replace('Δ', "\\Delta ")
                        .replace('°', "{}^{\\circ}")
                );
                if !p.is_one() {
                    write!(name, "^{{{p}}}").expect("string write");
                }
            }
            UnitFormat::Unicode if p.is_integer() => {
                if !p.is_one() {
                    for digit in p.to_string().bytes() {
                        let index = if digit == b'-' {
                            10
                        } else {
                            usize::from(digit - b'0')
                        };
                        name.push(
                            SUPERSCRIPTS
                                .chars()
                                .nth(index)
                                .expect("decimal superscript"),
                        );
                    }
                }
            }
            UnitFormat::Unicode | UnitFormat::Ascii => {
                if format == UnitFormat::Ascii {
                    name = term.atom.ascii()?;
                }
                if !p.is_one() {
                    if p.is_integer() {
                        write!(name, "^{p}")
                    } else {
                        write!(name, "^({p})")
                    }
                    .expect("string write");
                }
            }
        }
        output
            .try_reserve(
                name.len()
                    .checked_add(separator.len())
                    .ok_or_else(|| error("unit spelling length overflow"))?,
            )
            .map_err(|e| error(format!("unit spelling: {e}")))?;
        if !output.is_empty() {
            output.push_str(separator);
        }
        output.push_str(&name);
    }
    Ok(output)
}
