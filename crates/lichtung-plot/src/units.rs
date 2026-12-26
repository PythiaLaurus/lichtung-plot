//! Scientific measurement units, local definitions and compiled conversions.
//!
//! Expressions use explicit multiplication (`*` or `·`), left-associative
//! division, grouping, and integer or parenthesized rational powers. Select
//! [`UnitSyntax::Ucum`] explicitly for the supported exchange codes.
//! Quantities retain the represented input until a conversion is requested.
//!
//! Named levels such as `dBm`, `dBW` and `dBV` include their
//! physical references. For `dB` and `Np` ratios choose [`LogKind`] explicitly.
//! `dB_SPL_20uPa` and `dB_SPL_1uPa` select RMS sound pressure references.
//! Use [`Unit::log_level`] to supply another positive RMS pressure.
//!
//! ```
//! use lichtung_plot::units::{LogKind, Quantity, Unit};
//! let level = Unit::log_level("SPL", Quantity::new(5., "µPa")?, LogKind::RmsSoundPressure)?;
//! assert_eq!(Quantity::new(50., "µPa")?.to(level)?.value(), 20.);
//! # Ok::<(), lichtung_plot::Error>(())
//! ```
//! Use [`Converter::convert_density`] for a continuous density and
//! [`Converter::convert_bin_density`] for a finite bin.
//!
//! ```
//! use lichtung_plot::units::{Quantity, UnitRegistry};
//! let registry = UnitRegistry::standard().define("step", Quantity::new(0.5, "mm")?)?;
//! let distance = Quantity::new(4., registry.parse("step")?)?;
//! assert_eq!(distance.to("mm")?.value(), 2.);
//! # Ok::<(), lichtung_plot::Error>(())
//! ```
mod algebra;
mod calculus;
mod catalog;
mod convert;
mod elapsed;
mod logarithmic;
mod math;
mod parser;
mod registry;
mod target;
#[cfg(test)]
mod tests;

use crate::{Error, Result};
use algebra::Form;
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub use algebra::{DimensionSignature, QuantityKind, UnitPower};
pub use catalog::Measurement;
pub use convert::{Converter, Equivalency};
pub use logarithmic::LogKind;
pub use registry::UnitRegistry;
pub use target::{IntoUnitTarget, UnitTarget, UnitTargetDomain};

fn error(message: impl Into<String>) -> Error {
    Error::Data(message.into().into())
}

/// The lexical profile of a unit declaration.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitSyntax {
    /// Case-sensitive scientific names, symbols and rational powers.
    #[default]
    Scientific,
    /// Supported case-sensitive UCUM exchange codes only.
    Ucum,
}

/// A textual representation of resolved scientific units.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitFormat {
    /// Scientific symbols and signed superscripts.
    #[default]
    Unicode,
    /// ASCII scientific expression.
    Ascii,
    /// Lossless UCUM code where supported.
    Ucum,
    /// Typeset mathematical notation.
    Latex,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UnitData {
    declaration: registry::Declaration,
    canonical: String,
    terms: Vec<parser::Term>,
    form: Form,
    log: Option<logarithmic::Log>,
}

/// An immutable scientific declaration with its resolved definition closure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit(Arc<UnitData>);

impl Unit {
    /// Parse a standard scientific expression.
    pub fn parse(expression: &str) -> Result<Self> {
        UnitRegistry::standard().parse(expression)
    }
    /// Parse a standard expression using an explicit lexical profile.
    pub fn parse_with(expression: &str, syntax: UnitSyntax) -> Result<Self> {
        UnitRegistry::standard().parse_with(expression, syntax)
    }
    /// Original spelling, including aliases and grouping.
    pub fn expression(&self) -> &str {
        &self.0.declaration.expression
    }
    /// The syntax used by the original declaration.
    pub fn syntax(&self) -> UnitSyntax {
        self.0.declaration.syntax
    }
    /// Normalized scientific spelling. Custom definitions and explicit kind
    /// constraints travel separately in the serialized declaration.
    pub fn canonical_expression(&self) -> &str {
        &self.0.canonical
    }
    /// Versioned identity of the embedded table and local definition closure.
    pub fn definition_identity(&self) -> String {
        self.0.declaration.identity()
    }
    /// Resolved physical and auxiliary dimensions.
    pub fn dimension(&self) -> &DimensionSignature {
        &self.0.form.dimension
    }
    /// Reviewed family of a single built-in atom, independent of its prefix.
    /// Compound expressions have no inferred family.
    pub fn family(&self) -> Option<&str> {
        match self.0.terms.as_slice() {
            [term] if term.power.is_one() && !term.atom.custom => term.atom.family(),
            _ => None,
        }
    }
    /// All unevaluated measurement or convention identities and their powers.
    /// An identity can cancel only against an exact match.
    pub fn symbolic_factors(&self) -> impl Iterator<Item = (&str, (i64, i64))> + '_ {
        self.0
            .form
            .scale
            .symbols
            .0
            .iter()
            .map(|(id, &p)| (id.as_str(), p.into()))
    }
    /// Context identifiers and descriptions that must cancel before evaluation.
    pub fn contexts(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.symbolic_factors()
            .filter_map(|(id, _)| Some((id, catalog::context(id)?)))
    }
    /// Uncancelled CODATA identities, metadata and exact rational exponents.
    pub fn measurements(&self) -> impl Iterator<Item = (&str, &Measurement, (i64, i64))> + '_ {
        self.0
            .form
            .scale
            .symbols
            .0
            .iter()
            .filter_map(|(id, &p)| Some((id.as_str(), catalog::measurement(id)?, p.into())))
    }
    /// Named quantity restriction for a simple measurement.
    pub fn kind(&self) -> QuantityKind {
        self.0.form.kind()
    }
    /// A sum may combine differences and linear quantities, never positions.
    pub(crate) fn is_additive(&self) -> bool {
        !self.is_log_position() && !self.may_be_temperature_point()
    }

    /// Whether a relative change `(v - r) / r` is physically well-defined on this scale.
    /// Rejects affine scales with nonzero origin (e.g. °C, °F), unresolved temperature roles,
    /// and logarithmic level/ratio positions (e.g. dBm, dBV, dB).
    pub(crate) fn is_ratio_scale(&self) -> bool {
        !self.is_log_position()
            && self.0.form.offset.is_zero()
            && self.kind() != QuantityKind::TemperatureUnspecified
    }

    /// Whether this unit needs a point or interval decision before addition.
    pub(crate) fn may_be_temperature_point(&self) -> bool {
        matches!(
            self.kind(),
            QuantityKind::Temperature | QuantityKind::TemperatureUnspecified
        )
    }

    /// Explicitly disambiguate a dimensionally matching expression, such
    /// as `N*m` interpreted as torque. Cannot override a known restriction.
    pub fn with_kind(mut self, kind: QuantityKind) -> Result<Self> {
        if self.0.log.is_some() {
            return Err(error("cannot override a logarithmic convention"));
        }
        if kind == self.kind() {
            return Ok(self);
        }
        if self.may_be_temperature_point() {
            if kind == QuantityKind::TemperatureDifference {
                return self.difference();
            }
            if matches!(
                kind,
                QuantityKind::Temperature | QuantityKind::TemperatureUnspecified
            ) {
                let data = Arc::make_mut(&mut self.0);
                // The spelling describes the scale. Only the unresolved role
                // needs an extra restriction when the declaration is replayed.
                data.declaration.kind =
                    (kind == QuantityKind::TemperatureUnspecified).then_some(kind);
                data.form.kinds.0.clear();
                data.form.kinds.add(kind, 1.into())?;
                return Ok(self);
            }
        }
        if !kind.matches(self.dimension())
            || !self.0.form.kinds.0.is_empty()
            || matches!(
                kind,
                QuantityKind::Temperature
                    | QuantityKind::TemperatureDifference
                    | QuantityKind::TemperatureUnspecified
            )
        {
            return Err(error(format!(
                "unit {:?} cannot represent {kind:?}",
                self.expression()
            )));
        }
        let data = Arc::make_mut(&mut self.0);
        data.declaration.kind = Some(kind);
        data.form.kinds.add(kind, 1.into())?;
        Ok(self)
    }
    /// A source declaration may resolve an unknown temperature role.
    /// Changing scale, origin or an already known role requires conversion.
    pub(crate) fn accepts_declaration(&self, declared: &Self) -> bool {
        self.same_representation(declared) || self.completes_temperature_with(declared)
    }

    pub(crate) fn completes_temperature_with(&self, declared: &Self) -> bool {
        // A difference retains the original degree size and drops the
        // point origin. Compare the forms directly, without reparsing units.
        self.kind() == QuantityKind::TemperatureUnspecified
            && self.0.log.is_none()
            && declared.0.log.is_none()
            && self.0.declaration.same_scope(&declared.0.declaration)
            && self.dimension() == declared.dimension()
            && self.0.form.scale == declared.0.form.scale
            && match declared.kind() {
                QuantityKind::Temperature => self.0.form.offset == declared.0.form.offset,
                QuantityKind::TemperatureDifference => declared.0.form.offset.is_zero(),
                _ => false,
            }
    }

    /// Encode the resolved units, refusing a lossy exchange code.
    pub fn format(&self, format: UnitFormat) -> Result<String> {
        if self.0.log.is_some() {
            return self.log_format(format);
        }
        if format == UnitFormat::Ucum && self.0.declaration.kind.is_some() {
            return Err(error("explicit quantity kind has no UCUM encoding"));
        }
        let text = parser::format_terms(&self.0.terms, format)?;
        if matches!(format, UnitFormat::Ucum | UnitFormat::Ascii) {
            let syntax = if format == UnitFormat::Ucum {
                UnitSyntax::Ucum
            } else {
                UnitSyntax::Scientific
            };
            let mut parsed = self.0.declaration.registry()?.parse_with(&text, syntax)?;
            if let Some(kind) = self.0.declaration.kind {
                parsed = parsed.with_kind(kind)?;
            }
            if !self.same_representation(&parsed) {
                return Err(error("ambiguous unit encoding"));
            }
        }
        Ok(text)
    }
    pub(crate) fn has_display_superscript(&self) -> bool {
        if self.0.log.is_some() {
            self.has_log_display_superscript()
        } else {
            parser::has_display_superscript(&self.0.terms)
        }
    }
    pub(crate) fn push_display_runs(
        &self,
        runs: &mut Vec<crate::TextRun>,
        plain: &mut String,
    ) -> Result<()> {
        if self.0.log.is_some() {
            self.push_log_display_runs(runs, plain)
        } else {
            parser::push_display_runs(&self.0.terms, runs, plain)
        }
    }
    /// Build rendered display text for this unit with optional surrounding literal text.
    /// Integer powers != 1 use structured `TextRun::Superscript` runs (`−` U+2212 and
    /// ASCII digits) with the canonical Unicode spelling retained as `alt_text`.
    /// Exponent-free units remain plain literal `Text`.
    pub(crate) fn display_text(&self, prefix: &str, suffix: &str) -> Result<crate::Text> {
        let canonical = self.canonical_expression();
        let len = prefix
            .len()
            .checked_add(canonical.len())
            .and_then(|n| n.checked_add(suffix.len()))
            .ok_or_else(|| error("unit display text length overflow"))?;
        let mut alt = String::new();
        crate::data::source::reserve_source_string(&mut alt, len)?;
        alt.push_str(prefix);
        alt.push_str(canonical);
        alt.push_str(suffix);
        if !self.has_display_superscript() {
            return Ok(crate::Text::new(alt));
        }
        let mut runs = Vec::new();
        let mut plain = crate::data::source::copy_source_string(prefix)?;
        self.push_display_runs(&mut runs, &mut plain)?;
        if !suffix.is_empty() {
            crate::data::source::reserve_source_string(&mut plain, suffix.len())?;
            plain.push_str(suffix);
        }
        if !plain.is_empty() {
            crate::data::source::reserve_source(&mut runs, 1)?;
            runs.push(crate::TextRun::from(plain));
        }
        Ok(crate::Text::runs(runs).alt_text(alt))
    }
    /// Format an automatic `name (unit)` or bare `unit` display title.
    pub(crate) fn display_title(&self, name: &str) -> Result<crate::Text> {
        if name.is_empty() {
            self.display_text("", "")
        } else {
            let mut prefix = crate::data::source::copy_source_string(name)?;
            crate::data::source::reserve_source_string(&mut prefix, 2)?;
            prefix.push_str(" (");
            self.display_text(&prefix, ")")
        }
    }
    /// Whether dimensions and quantity roles agree without an equivalency.
    /// Compile [`Self::converter_to`] to also check symbolic scale cancellation.
    pub fn is_compatible(&self, other: &Self) -> bool {
        // A change of origin is valid for points and wrong for intervals.
        // Unresolved temperatures may only change scale at the same origin.
        self.dimension() == other.dimension()
            && (self.0.declaration.kind != Some(QuantityKind::TemperatureUnspecified)
                || self.0.form.offset == other.0.form.offset)
            && self.0.form.kinds == other.0.form.kinds
            && match (&self.0.log, &other.0.log) {
                (Some(a), Some(b)) => a.kind == b.kind,
                _ => true,
            }
    }
    /// Same physical definition, scale, origin and quantity interpretation.
    /// Alternate spellings of the same definition are accepted.
    pub fn same_representation(&self, other: &Self) -> bool {
        self.0.form == other.0.form
            && self.0.declaration.same_scope(&other.0.declaration)
            && match (&self.0.log, &other.0.log) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    a.base == b.base
                        && a.factor == b.factor
                        && a.kind == b.kind
                        && a.reference.is_some() == b.reference.is_some()
                }
                _ => false,
            }
    }
    /// Compile the transformation once for a sequence of measurements.
    pub fn converter_to(&self, target: &Self) -> Result<Converter> {
        Converter::new(self, target, None)
    }
    /// Compile an explicitly selected physical equivalency.
    pub fn converter_to_with(&self, target: &Self, equivalency: Equivalency) -> Result<Converter> {
        Converter::new(self, target, Some(equivalency))
    }
    /// A display axis can contain both values requiring the selected
    /// physical relation and positions already authored in target units.
    pub(crate) fn converter_in(
        &self,
        target: &Self,
        relation: Option<Equivalency>,
    ) -> Result<Converter> {
        if let Some(relation) = relation.filter(|_| !self.is_compatible(target)) {
            self.converter_to_with(target, relation)
        } else {
            self.converter_to(target)
        }
    }
    /// Unit of a difference between readings. Offset temperature points
    /// lose their offset; linear measurements retain their unit. For a
    /// logarithmic level or ratio this returns a linear coordinate interval
    /// with the original base, factor and ratio convention, without an origin.
    ///
    /// ```
    /// use lichtung_plot::units::Unit;
    /// let width = Unit::parse("dBm")?.difference()?;
    /// let density = width.pow(-1)?;
    /// assert!(density.same_representation(&Unit::parse("1/ΔdB[power]")?));
    /// assert!(width.converter_to(&Unit::parse("1")?).is_err());
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    pub fn difference(&self) -> Result<Self> {
        if let Some(log) = &self.0.log {
            return Self::parse(catalog::log_difference(log)?);
        }
        if !self.may_be_temperature_point() {
            return Ok(self.clone());
        }
        let mut atom = self.0.terms[0].atom.clone();
        atom.delta = true;
        if let Some(delta) = atom.delta_name() {
            return Self::parse(delta);
        }
        // Prefixed kelvins have no admitted delta token. Keep the original
        // expression with an explicit difference role in the declaration.
        let mut result = self.clone();
        let data = Arc::make_mut(&mut result.0);
        data.declaration.kind = Some(QuantityKind::TemperatureDifference);
        data.form.kinds.0.clear();
        Ok(result)
    }
    fn restricted(&self) -> bool {
        self.0
            .declaration
            .kind
            .is_some_and(|k| k != QuantityKind::TemperatureDifference)
    }
    fn compound(&self, other: &Self, op: char) -> Result<Self> {
        if self.0.log.is_some() || other.0.log.is_some() {
            return Err(error("logarithmic units cannot be compounded"));
        }
        if self.restricted() || other.restricted() {
            return Err(error(
                "define a named unit before compounding an explicitly restricted kind",
            ));
        }
        self.0
            .declaration
            .registry()?
            .merged(&other.0.declaration)?
            .parse(&format!(
                "({}){op}({})",
                self.canonical_expression(),
                other.canonical_expression()
            ))
    }
    /// Form a product of linear units.
    pub fn mul(&self, other: &Self) -> Result<Self> {
        self.compound(other, '*')
    }
    /// Form a quotient of linear units.
    pub fn div(&self, other: &Self) -> Result<Self> {
        self.compound(other, '/')
    }
    /// Raise the unit to a checked integral or rational power, e.g. `(1, 2)`.
    pub fn pow(&self, power: impl Into<UnitPower>) -> Result<Self> {
        let power = power.into().ratio()?;
        if self.0.log.is_some() {
            return Err(error("logarithmic units cannot be exponentiated"));
        }
        if power.is_one() {
            return Ok(self.clone());
        }
        if self.restricted() {
            return Err(error(
                "define a named unit before exponentiating an explicitly restricted kind",
            ));
        }
        self.0
            .declaration
            .registry()?
            .parse(&format!("({})^({power})", self.canonical_expression()))
    }
}

/// Accept an already resolved unit or a scientific expression.
pub trait IntoUnit {
    /// Resolve this argument without discarding a captured definition.
    fn into_unit(self) -> Result<Unit>;
}
impl IntoUnit for Unit {
    fn into_unit(self) -> Result<Unit> {
        Ok(self)
    }
}
impl IntoUnit for &Unit {
    fn into_unit(self) -> Result<Unit> {
        Ok(self.clone())
    }
}
impl IntoUnit for &str {
    fn into_unit(self) -> Result<Unit> {
        Unit::parse(self)
    }
}
impl IntoUnit for String {
    fn into_unit(self) -> Result<Unit> {
        Unit::parse(&self)
    }
}
impl IntoUnit for &String {
    fn into_unit(self) -> Result<Unit> {
        Unit::parse(self)
    }
}

/// A finite scalar measurement with captured physical interpretation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Scalar", into = "Scalar")]
pub struct Quantity {
    value: f64,
    unit: Unit,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scalar {
    bits: String,
    unit: Unit,
}

impl From<Quantity> for Scalar {
    fn from(q: Quantity) -> Self {
        Self {
            bits: format!("{:016x}", q.value.to_bits()),
            unit: q.unit,
        }
    }
}
impl TryFrom<Scalar> for Quantity {
    type Error = Error;
    fn try_from(q: Scalar) -> Result<Self> {
        if q.bits.len() != 16 || !q.bits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(error("expected sixteen hexadecimal quantity digits"));
        }
        let bits = u64::from_str_radix(&q.bits, 16).map_err(|_| error("invalid quantity bits"))?;
        Self::new(f64::from_bits(bits), q.unit)
    }
}

impl Quantity {
    pub(crate) fn into_unit(self) -> Unit {
        self.unit
    }

    /// Capture the represented number in the supplied unit.
    pub fn new(value: f64, unit: impl IntoUnit) -> Result<Self> {
        if !value.is_finite() {
            return Err(error("quantity must be finite"));
        }
        Ok(Self {
            value,
            unit: unit.into_unit()?,
        })
    }
    /// Original represented number.
    pub fn value(&self) -> f64 {
        self.value
    }
    /// Captured unit.
    pub fn unit(&self) -> &Unit {
        &self.unit
    }
    /// Express this quantity in a compatible unit.
    pub fn to(&self, target: impl IntoUnit) -> Result<Self> {
        let unit = target.into_unit()?;
        Self::new(self.unit.converter_to(&unit)?.convert(self.value)?, unit)
    }
    /// Express this quantity using a selected physical relation.
    pub fn to_with(&self, target: impl IntoUnit, equivalency: Equivalency) -> Result<Self> {
        let unit = target.into_unit()?;
        Self::new(
            self.unit
                .converter_to_with(&unit, equivalency)?
                .convert(self.value)?,
            unit,
        )
    }
}
