//! Typed logarithmic ratios and levels. The reference is a captured linear
//! measurement; its scale is folded into the ordinary physical relation.
use super::{
    algebra::{Power, Scale},
    catalog, error, Quantity, QuantityKind, Result, Unit, UnitFormat, UnitRegistry, UnitSyntax,
};
use num_rational::BigRational as Q;
use num_traits::{One, ToPrimitive};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// The meaning of a logarithmic ratio or reference level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
    /// Power ratio, e.g. ten decibels per decade.
    Power,
    /// Field or amplitude ratio, e.g. twenty decibels per decade.
    Amplitude,
    /// A pure ratio, measured in decades.
    Ratio,
    /// A frequency ratio, measured in octaves.
    FrequencyRatio,
    /// RMS sound pressure level, relative to a specified positive pressure.
    RmsSoundPressure,
    /// RMS voltage relative to a specified positive voltage.
    RmsVoltage,
    /// Electric field strength relative to a specified positive field.
    ElectricFieldStrength,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub(super) enum Base {
    #[serde(rename = "10")]
    Ten,
    #[serde(rename = "2")]
    Two,
    #[serde(rename = "e")]
    Natural,
}

#[derive(Deserialize)]
pub(super) struct Record {
    pub spellings: Vec<String>,
    base: Base,
    factors: BTreeMap<LogKind, String>,
    #[serde(rename = "reference_W")]
    reference: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Additional {
    #[serde(default)]
    pub spellings: Vec<String>,
    base: Base,
    factor: String,
    reference: String,
    role: LogKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Log {
    pub base: Base,
    pub factor: Q,
    pub kind: LogKind,
    pub reference: Option<(u64, Unit)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    kind: LogKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<Reference>,
}

// Deliberately flat. Untrusted input cannot nest an arbitrary number of
// logarithmic Unit records or supply a scale, a log base or a coefficient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    bits: String,
    expression: String,
    syntax: UnitSyntax,
    kind: Option<QuantityKind>,
}

impl Declaration {
    pub fn replay(&self, registry: &UnitRegistry, expression: &str) -> Result<Unit> {
        if let Some(reference) = &self.reference {
            let mut unit = registry.parse_with(&reference.expression, reference.syntax)?;
            if let Some(kind) = reference.kind {
                unit = unit.with_kind(kind)?;
            }
            let value = u64::from_str_radix(&reference.bits, 16)
                .map_err(|_| error("invalid reference bits"))?;
            return build(
                expression,
                Some(self.kind),
                Some(Quantity::new(f64::from_bits(value), unit)?),
            );
        }
        Unit::log_ratio(expression, self.kind)
    }
}

pub(super) fn pressure_name(token: &str) -> bool {
    matches!(token, "SPL" | "dB_SPL" | "sound_pressure_level")
}

impl LogKind {
    pub(super) fn ratio(self) -> Self {
        match self {
            Self::RmsSoundPressure | Self::RmsVoltage | Self::ElectricFieldStrength => {
                Self::Amplitude
            }
            k => k,
        }
    }
    fn reference_unit(self) -> Option<&'static str> {
        match self {
            Self::RmsSoundPressure => Some("Pa"),
            Self::RmsVoltage => Some("V"),
            Self::ElectricFieldStrength => Some("V/m"),
            _ => None,
        }
    }
}

impl Additional {
    fn resolve(&self) -> Result<(LogKind, Q, Quantity)> {
        let (value, unit) = self
            .reference
            .split_once(' ')
            .ok_or_else(|| error("invalid level reference"))?;
        // A named reference is an exact table quantity. Keep its stated
        // unit (775 mV, for example), without a rounded conversion to SI.
        let exact: Q = value
            .parse()
            .map_err(|_| error("invalid reference magnitude"))?;
        let value = exact
            .to_f64()
            .filter(|&v| Q::from_float(v).as_ref() == Some(&exact))
            .ok_or_else(|| {
                error("reference magnitude is not exactly representable in its stated unit")
            })?;
        if self.role.reference_unit().is_none() {
            return Err(error("unsupported logarithmic reference role"));
        }
        Ok((
            self.role,
            self.factor
                .parse()
                .map_err(|_| error("invalid level factor"))?,
            Quantity::new(value, unit)?,
        ))
    }
}

// Only unreferenced rows supply coordinate units. A level must match
// one of these by convention, base and exact coefficient after dropping
// its origin. Keep the four measures independent even at equal slopes.
const MEASURES: [(LogKind, &str, &str); 4] = [
    (LogKind::Power, "log_power", "[power]"),
    (LogKind::Amplitude, "log_amplitude", "[amplitude]"),
    (LogKind::Ratio, "log_ratio", ""),
    (LogKind::FrequencyRatio, "log_frequency_ratio", ""),
];

pub(super) type Coordinate = (LogKind, Base, Q);

impl Record {
    pub(super) fn differences(
        &self,
    ) -> impl Iterator<Item = (Coordinate, catalog::Atom, [String; 2])> + '_ {
        MEASURES
            .into_iter()
            .filter_map(|(kind, dimension, qualifier)| {
                if self.reference.is_some() {
                    return None;
                }
                let factor: Q = self
                    .factors
                    .get(&kind)?
                    .parse()
                    .expect("reviewed logarithmic factor");
                let symbol = self.spellings.get(1).unwrap_or(&self.spellings[0]);
                let name = format!("{symbol}{qualifier}");
                let labels = [format!("Δ{name}"), format!("delta_{name}")];
                let mut form = super::Form::default();
                form.dimension.0 .0.insert(dimension.into(), Power::one());
                // dx = d(ln r) * factor / ln(base). One coordinate unit
                // represents ln(base) / factor in the natural coordinate.
                form.scale = Scale::rational(factor.recip());
                if self.base != Base::Natural {
                    form.scale.logarithms.0.insert(self.base, Power::one());
                }
                let atom = catalog::Atom {
                    base: labels[0].clone(),
                    prefix: String::new(),
                    delta: true,
                    form,
                    custom: false,
                    prefixable: false,
                };
                Some(((kind, self.base, factor), atom, labels))
            })
    }

    fn resolve(&self, kind: Option<LogKind>) -> Result<(LogKind, Q, Option<Quantity>)> {
        let role = kind
            .or_else(|| {
                (self.factors.len() == 1)
                    .then(|| self.factors.first_key_value().expect("one role").0)
                    .copied()
            })
            .ok_or_else(|| {
                error("logarithmic ratio requires an explicit power or amplitude convention")
            })?;
        let factor = self
            .factors
            .get(&role)
            .ok_or_else(|| error("incompatible logarithmic convention"))?
            .parse()
            .map_err(|_| error("invalid log factor"))?;
        let reference = match self.reference.as_deref() {
            None => None,
            Some("1") => Some(Quantity::new(1., "W")?),
            Some("1e-3") => Some(Quantity::new(1., "mW")?),
            Some("1e-6") => Some(Quantity::new(1., "µW")?),
            _ => return Err(error("unsupported power-level reference")),
        };
        Ok((role, factor, reference))
    }
}

fn validate_reference(q: &Quantity, kind: LogKind) -> Result<()> {
    let unit = q.unit();
    if q.value() <= 0.
        || unit.0.log.is_some()
        || MEASURES
            .iter()
            .any(|(_, key, _)| unit.dimension().exponent(key).0 != 0)
        || unit.may_be_temperature_point()
        || unit.dimension().iter().next().is_none()
    {
        return Err(error(
            "a level needs a positive, dimensioned linear reference",
        ));
    }
    if let Some(expected) = kind.reference_unit() {
        unit.converter_to(&Unit::parse(expected)?).map_err(|e| {
            e.with_prefix(&format!(
                "{kind:?} reference must be convertible to {expected}"
            ))
        })?;
    }
    if matches!(
        (unit.kind(), kind),
        (
            QuantityKind::Power | QuantityKind::ApparentPower,
            LogKind::Amplitude
        )
    ) || kind == LogKind::Power
        && (unit.is_compatible(&Unit::parse("V")?) || unit.is_compatible(&Unit::parse("Pa")?))
    {
        return Err(error(
            "reference conflicts with the power or amplitude convention",
        ));
    }
    Ok(())
}

pub(super) fn build(
    expression: &str,
    role: Option<LogKind>,
    reference: Option<Quantity>,
) -> Result<Unit> {
    crate::operation::check()?;
    let token = expression.trim();
    if token == "dBu" {
        return Err(error("ambiguous dBu: select dBu_audio, dBu_field or dBµW"));
    }
    let pressure = pressure_name(token);
    if pressure && reference.is_none() {
        return Err(error("RMS sound pressure level needs a reference: select dB_SPL_20uPa (20 µPa) or dB_SPL_1uPa (1 µPa), or supply an explicit positive RMS pressure"));
    }
    if pressure && role != Some(LogKind::RmsSoundPressure) {
        return Err(error("SPL requires the RMS sound pressure convention"));
    }
    let ratio_name = if pressure { "dB" } else { token };
    let (base, kind, factor, standard, mut canonical) =
        if let Some(row) = catalog::logarithm(ratio_name) {
            if role.is_some_and(|k| k.reference_unit().is_some())
                && (reference.is_none() || !matches!(ratio_name, "dB" | "decibel"))
            {
                return Err(error(
                    "a referenced level requires an explicit decibel reference",
                ));
            }
            let (kind, factor, standard) = row.resolve(role.map(LogKind::ratio))?;
            let kind = role.unwrap_or(kind);
            (
                row.base,
                kind,
                factor,
                standard,
                row.spellings.get(1).unwrap_or(&row.spellings[0]).clone(),
            )
        } else if let Some(row) = catalog::additional(token) {
            let (kind, factor, standard) = row.resolve()?;
            let name = if kind == LogKind::RmsSoundPressure {
                format!("dB re {}", row.reference)
            } else {
                row.spellings
                    .first()
                    .cloned()
                    .unwrap_or_else(|| token.into())
            };
            (row.base, kind, factor, Some(standard), name)
        } else {
            return Err(error(format!("unknown logarithmic unit {expression:?}")));
        };
    if role.is_some() && standard.is_some() {
        return Err(error(
            "a named level already specifies its own reference and role",
        ));
    }
    let explicit = role.map(|kind| Declaration {
        kind,
        reference: reference.as_ref().map(|q| Reference {
            bits: format!("{:016x}", q.value().to_bits()),
            expression: q.unit().expression().into(),
            syntax: q.unit().syntax(),
            kind: q.unit().0.declaration.kind,
        }),
    });
    if let Some(q) = &reference {
        if !matches!(ratio_name, "dB" | "decibel") {
            return Err(error("custom levels require a decibel reference"));
        }
        canonical = format!("dB re {} {}", q.value(), q.unit().canonical_expression());
    }
    let reference = reference.or(standard);
    let mut result = if let Some(q) = &reference {
        validate_reference(q, kind)?;
        q.unit().clone()
    } else {
        Unit::parse("1")?
    };
    let data = Arc::make_mut(&mut result.0);
    if let Some(q) = &reference {
        let magnitude = Q::from_float(q.value()).expect("finite reference");
        data.form
            .scale
            .multiply(&Scale::rational(magnitude), Power::one())?;
    }
    data.terms.clear();
    data.canonical = canonical;
    data.declaration.expression = crate::data::source::copy_source_string(expression)?;
    data.declaration.syntax = UnitSyntax::Scientific;
    data.declaration.kind = None;
    data.declaration.logarithm = explicit;
    data.log = Some(Log {
        base,
        kind,
        factor,
        reference: reference.map(|q| (q.value().to_bits(), q.unit)),
    });
    Ok(result)
}

impl Unit {
    /// Declare the physical convention of a ratio such as `dB` or `Np`.
    pub fn log_ratio(expression: &str, kind: LogKind) -> Result<Self> {
        build(expression, Some(kind), None)
    }
    /// Construct a decibel level relative to a positive linear quantity.
    /// For `SPL`, `dB_SPL` or `sound_pressure_level`, supply an RMS pressure
    /// and [`LogKind::RmsSoundPressure`]. Named levels fix their own reference.
    pub fn log_level(expression: &str, reference: Quantity, kind: LogKind) -> Result<Self> {
        build(expression, Some(kind), Some(reference))
    }
    pub(crate) fn is_log_position(&self) -> bool {
        self.0.log.is_some()
    }

    /// Convention of a level, ratio or single logarithmic coordinate difference.
    /// A difference has a linear scale and no reference.
    pub fn log_kind(&self) -> Option<LogKind> {
        self.0.log.as_ref().map(|log| log.kind).or_else(|| {
            let mut dimensions = self.dimension().iter();
            let (key, (1, 1)) = dimensions.next()? else {
                return None;
            };
            if dimensions.next().is_some() {
                return None;
            }
            MEASURES
                .iter()
                .find_map(|&(kind, dimension, _)| (dimension == key).then_some(kind))
        })
    }
    /// The captured physical reference of a logarithmic level.
    pub fn reference(&self) -> Option<Quantity> {
        self.0
            .log
            .as_ref()?
            .reference
            .as_ref()
            .map(|(bits, unit)| Quantity {
                value: f64::from_bits(*bits),
                unit: unit.clone(),
            })
    }
    pub(super) fn has_log_display_superscript(&self) -> bool {
        self.0.declaration.logarithm.is_some()
            && self
                .reference()
                .is_some_and(|q| q.unit().has_display_superscript())
    }
    pub(super) fn push_log_display_runs(
        &self,
        runs: &mut Vec<crate::TextRun>,
        plain: &mut String,
    ) -> Result<()> {
        if let Some(q) = self
            .reference()
            .filter(|_| self.0.declaration.logarithm.is_some())
        {
            let prefix = format!("dB re {} ", q.value());
            crate::data::source::reserve_source_string(plain, prefix.len())?;
            plain.push_str(&prefix);
            return q.unit().push_display_runs(runs, plain);
        }
        let name = self.canonical_expression();
        crate::data::source::reserve_source_string(plain, name.len())?;
        plain.push_str(name);
        Ok(())
    }
    pub(super) fn log_format(&self, format: UnitFormat) -> Result<String> {
        let name = self.canonical_expression();
        let show_reference = self.0.declaration.logarithm.is_some()
            || self.log_kind() == Some(LogKind::RmsSoundPressure);
        match format {
            UnitFormat::Ucum => Err(error(
                "no lossless UCUM code for this logarithmic declaration",
            )),
            UnitFormat::Unicode => Ok(name.into()),
            UnitFormat::Ascii => {
                if let Some(q) = self.reference().filter(|_| show_reference) {
                    return Ok(format!("dB re {} {}", q.value(), q.unit().format(format)?));
                }
                Ok(name.replace('µ', "u"))
            }
            UnitFormat::Latex => {
                if let Some(q) = self.reference().filter(|_| show_reference) {
                    return Ok(format!(
                        "\\mathrm{{dB\\ re}}\\,{}\\,{}",
                        q.value(),
                        q.unit().format(format)?
                    ));
                }
                Ok(format!(
                    "\\mathrm{{{}}}",
                    name.replace('_', "\\_").replace('µ', "\\mu ")
                ))
            }
        }
    }
}
