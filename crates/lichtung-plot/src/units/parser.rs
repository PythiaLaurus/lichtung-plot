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

pub(super) fn parse(
    registry: &UnitRegistry,
    expression: &str,
    syntax: UnitSyntax,
) -> Result<(Vec<Term>, Form)> {
    if expression.len() > 4096 {
        return Err(error("unit expression exceeds 4096 bytes"));
    }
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
    let terms = parser.product(0)?;
    if !parser.rest.is_empty() {
        return Err(error(format!("unexpected unit suffix {:?}", parser.rest)));
    }
    let form = if terms.len() == 1 && terms[0].power.is_one() {
        terms[0].atom.form.clone()
    } else {
        let mut form = Form::default();
        for term in &terms {
            form.combine(&term.atom.form, term.power)?;
        }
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

    fn product(&mut self, depth: usize) -> Result<Vec<Term>> {
        if depth > 32 {
            return Err(error("unit expression exceeds 32 nested groups"));
        }
        let mut terms = Vec::new();
        let mut divide = self.syntax == UnitSyntax::Ucum && self.take("/");
        loop {
            self.rest = self.rest.trim_start();
            let root = self.syntax == UnitSyntax::Scientific && self.take("√");
            let sqrt = self.syntax == UnitSyntax::Scientific && self.take("sqrt(");
            let mut factors = if sqrt || self.take("(") {
                let group = self.product(depth + 1)?;
                if !self.take(")") {
                    return Err(error("unclosed unit group"));
                }
                group
            } else {
                let token = self.token()?;
                vec![Term {
                    atom: self.registry.atom(token, self.syntax)?,
                    power: Power::one(),
                }]
            };
            let mut power = self.exponent()?;
            if root || sqrt {
                power = checked(power / 2)?;
            }
            if divide {
                power = -power;
            }
            if terms.len() + factors.len() > 128 {
                return Err(error("unit expression exceeds 128 factors"));
            }
            for term in &mut factors {
                if !power.is_one() && !term.atom.form.offset.is_zero() {
                    return Err(error(
                        "temperature point cannot be raised to a power or used as a divisor",
                    ));
                }
                term.power = checked(term.power * power)?;
            }
            terms.append(&mut factors);
            self.rest = self.rest.trim_start();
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
                let digits = self.rest[..len]
                    .chars()
                    .map(|c| {
                        let i = SUPERSCRIPTS
                            .chars()
                            .position(|s| s == c)
                            .expect("superscript");
                        char::from(b"0123456789-+"[i])
                    })
                    .collect::<String>();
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

pub(super) fn format_terms(terms: &[Term], format: UnitFormat) -> Result<String> {
    let mut parts = Vec::new();
    for term in terms {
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
                    name = name
                        .replace('µ', "u")
                        .replace('Δ', "delta_")
                        .replace('°', "deg")
                        .replace('Ω', "ohm")
                        .replace('Å', "angstrom")
                        .replace('‰', "permille");
                    if !name.is_ascii() {
                        return Err(error("no ASCII spelling for unit"));
                    }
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
        parts.push(name);
    }
    Ok(parts.join(match format {
        UnitFormat::Unicode => "·",
        UnitFormat::Ascii => "*",
        UnitFormat::Ucum => ".",
        UnitFormat::Latex => "\\,",
    }))
}
