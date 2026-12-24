//! Reviewed atoms and prefix products. No executable expressions or guessed
//! aliases: both complete names and the two parts of a split are allowlisted.
use super::{
    algebra::{DimensionSignature, Form, Power, Scale},
    error, logarithmic, QuantityKind, Result, UnitSyntax,
};
use num_rational::BigRational as Q;
use num_traits::{One, Zero};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Table {
    definitions: BTreeMap<String, Record>,
    prefixes: BTreeMap<String, Prefix>,
    reserved: BTreeSet<String>,
    prefix_exceptions: BTreeMap<String, serde_json::Value>,
    measurements: BTreeMap<String, Measurement>,
    contexts: BTreeMap<String, String>,
    logarithms: BTreeMap<String, logarithmic::Record>,
    additional_levels: BTreeMap<String, logarithmic::Additional>,
}

#[derive(Deserialize)]
struct Record {
    spellings: Vec<String>,
    #[serde(default)]
    delta_spellings: Vec<String>,
    prefix_forms: BTreeMap<String, Forms>,
    family: String,
    dimension: BTreeMap<String, i64>,
    kind: Option<QuantityKind>,
    #[serde(default)]
    kind_factors: BTreeMap<QuantityKind, i64>,
    scale: String,
    offset: String,
    symbol: Option<String>,
    symbols: BTreeMap<String, i64>,
}

#[derive(Deserialize)]
struct Forms {
    short: Vec<String>,
    long: Vec<String>,
}

#[derive(Deserialize)]
struct Prefix {
    family: String,
    #[serde(flatten)]
    forms: Forms,
    scale: String,
}

/// Published measurement metadata. Values are decimal strings in the indicated
/// SI reference units. The reviewed policy admits symbolic cancellation only.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Measurement {
    unit: String,
    nominal: String,
    standard_uncertainty: String,
    #[serde(rename = "use")]
    policy: String,
}
impl Measurement {
    /// Canonical source definition.
    pub fn unit(&self) -> &str {
        &self.unit
    }
    /// Published nominal value in SI.
    pub fn nominal(&self) -> &str {
        &self.nominal
    }
    /// Published standard uncertainty in SI.
    pub fn standard_uncertainty(&self) -> &str {
        &self.standard_uncertainty
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Atom {
    pub base: String,
    pub prefix: String,
    pub delta: bool,
    pub form: Form,
    pub custom: bool,
    pub prefixable: bool,
}

impl Atom {
    pub fn prefixed(mut self, prefix: &str, scale: &Q) -> Result<Self> {
        self.prefix = prefix.into();
        self.form
            .scale
            .multiply(&Scale::rational(scale.clone()), Power::one())?;
        Ok(self)
    }

    pub fn ucum(&self) -> Result<String> {
        if self.delta || self.custom {
            return Err(error("this declaration has no lossless UCUM code"));
        }
        let code = UCUM
            .iter()
            .find(|(_, base)| *base == self.base)
            .ok_or_else(|| error(format!("no UCUM code for {}", self.base)))?
            .0;
        let prefix = if self.prefix == "µ" {
            "u"
        } else {
            &self.prefix
        };
        if !ucum_prefix(prefix) {
            return Err(error("prefix outside the supported UCUM profile"));
        }
        Ok(format!("{prefix}{code}"))
    }
}

// Explicit exchange spellings. Neither scientific aliases nor UCUM's
// dimension projection are used to infer exchange identity.
const UCUM: &[(&str, &str)] = &[
    ("1", "1"),
    ("%", "%"),
    ("[ppm]", "ppm"),
    ("m", "m"),
    ("s", "s"),
    ("g", "g"),
    ("A", "A"),
    ("K", "K"),
    ("mol", "mol"),
    ("cd", "cd"),
    ("rad", "rad"),
    ("sr", "sr"),
    ("Hz", "Hz"),
    ("N", "N"),
    ("Pa", "Pa"),
    ("J", "J"),
    ("W", "W"),
    ("C", "C"),
    ("V", "V"),
    ("F", "F"),
    ("Ohm", "Ω"),
    ("S", "S"),
    ("Wb", "Wb"),
    ("T", "T"),
    ("H", "H"),
    ("lm", "lm"),
    ("lx", "lx"),
    ("Bq", "Bq"),
    ("Gy", "Gy"),
    ("Sv", "Sv"),
    ("kat", "kat"),
    ("L", "L"),
    ("l", "L"),
    ("bar", "bar"),
    ("atm", "atm"),
    ("t", "t"),
    ("min", "min"),
    ("h", "h"),
    ("d", "d"),
    ("deg", "°"),
    ("Cel", "°C"),
    ("[degF]", "°F"),
    ("[ft_i]", "ft"),
    ("[in_i]", "in"),
    ("[yd_i]", "yd"),
    ("[mi_i]", "mi"),
    ("[lb_av]", "lb"),
    ("bit", "bit"),
    ("By", "B"),
];

fn ucum_prefix(prefix: &str) -> bool {
    !matches!(prefix, "q" | "r" | "R" | "Q" | "Pi" | "Ei" | "Zi" | "Yi")
}

#[derive(Default)]
struct Catalog {
    names: BTreeMap<String, Atom>,
    // The index stores only the identity of a split. Materialize its exact
    // rational scale on resolution, not once for every product spelling.
    splits: BTreeMap<String, (String, String)>,
    scales: BTreeMap<String, Q>,
    prefixes: Vec<(String, String)>,
    blocked: BTreeSet<String>,
    labels: BTreeMap<(String, String, bool), Labels>,
    dimensions: BTreeMap<QuantityKind, DimensionSignature>,
    measurements: BTreeMap<String, Measurement>,
    families: BTreeMap<String, String>,
    contexts: BTreeMap<String, String>,
    logarithms: Vec<logarithmic::Record>,
    differences: BTreeMap<logarithmic::Coordinate, String>,
    additional_levels: BTreeMap<String, logarithmic::Additional>,
}

#[derive(Default)]
struct Labels {
    unicode: String,
    ascii: String,
}

impl Labels {
    fn admit(&mut self, token: &str, preferred: &str) {
        if self.unicode.is_empty() || token == preferred {
            self.unicode = token.into();
        }
        if token.is_ascii()
            && (self.ascii.is_empty() || token == preferred || token.len() < self.ascii.len())
        {
            self.ascii = token.into();
        }
    }
}

impl Atom {
    fn label(&self) -> Option<&'static Labels> {
        TABLE
            .labels
            .get(&(self.base.clone(), self.prefix.clone(), self.delta))
    }
    pub fn delta_name(&self) -> Option<&str> {
        self.label().map(|l| l.unicode.as_str())
    }
    pub fn scientific(&self) -> String {
        self.label().map_or_else(
            || format!("{}{}", self.prefix, self.base),
            |l| l.unicode.clone(),
        )
    }
    pub fn ascii(&self) -> Result<String> {
        let name = self.label().map_or_else(
            || format!("{}{}", self.prefix.replace('µ', "u"), self.base),
            |l| l.ascii.clone(),
        );
        if name.is_empty() || !name.is_ascii() {
            return Err(error("unit has no ASCII encoding"));
        }
        Ok(name)
    }
    pub fn family(&self) -> Option<&'static str> {
        TABLE.families.get(&self.base).map(String::as_str)
    }
}

impl Record {
    fn atom(&self, name: &str, measurements: &BTreeMap<String, Measurement>) -> Atom {
        let mut form = Form {
            scale: Scale::rational(self.scale.parse().expect("reviewed scale")),
            offset: self.offset.parse().expect("reviewed offset"),
            ..Form::default()
        };
        for (key, &power) in &self.symbols {
            if key == "pi" {
                form.scale.pi = Power::from_integer(power);
            } else {
                if let Some(measurement) = measurements.get(key) {
                    assert_eq!(measurement.policy, "cancel_only");
                }
                form.scale
                    .symbols
                    .0
                    .insert(key.clone(), Power::from_integer(power));
            }
        }
        for (key, &power) in &self.dimension {
            form.dimension
                .0
                 .0
                .insert(key.clone(), Power::from_integer(power));
        }
        let kind = match name {
            "katal" => Some(QuantityKind::CatalyticActivity),
            "planck_constant" => Some(QuantityKind::Action),
            _ if self.family == "temperature" => Some(QuantityKind::Temperature),
            _ => self.kind,
        };
        if let Some(kind) = kind {
            form.kinds.0.insert(kind, Power::one());
        }
        for (&key, &power) in &self.kind_factors {
            form.kinds.0.insert(key, Power::from_integer(power));
        }
        let symbol = match name {
            "liter" => Some("L"),
            "degree" => Some("°"),
            _ => self.symbol.as_deref(),
        };
        let base = symbol
            .filter(|s| self.spellings.iter().any(|token| s == token))
            .unwrap_or(&self.spellings[0]);
        Atom {
            base: base.into(),
            prefix: String::new(),
            delta: false,
            form,
            custom: false,
            prefixable: !self.prefix_forms.is_empty(),
        }
    }
}

impl Catalog {
    fn direct(&mut self, atom: &Atom, tokens: &[String]) {
        let preferred = if atom.delta { &tokens[0] } else { &atom.base };
        let label = self
            .labels
            .entry((atom.base.clone(), String::new(), atom.delta))
            .or_default();
        for token in tokens {
            assert!(
                self.names.insert(token.clone(), atom.clone()).is_none(),
                "duplicate spelling {token}"
            );
            label.admit(token, preferred);
        }
    }
    fn add_splits(&mut self, base: &str, record: &Record, prefixes: &BTreeMap<String, Prefix>) {
        for (family, forms) in &record.prefix_forms {
            for (name, prefix) in prefixes {
                if family == "column" {
                    if !matches!(name.as_str(), "milli" | "centi") {
                        continue;
                    }
                } else if family != &prefix.family {
                    continue;
                }
                let symbol = &prefix.forms.short[0];
                let preferred = format!("{symbol}{base}");
                for (parts, tails) in [
                    (&prefix.forms.short, &forms.short),
                    (&prefix.forms.long, &forms.long),
                ] {
                    for part in parts {
                        for tail in tails {
                            let token = format!("{part}{tail}");
                            if self.blocked.contains(&token) {
                                continue;
                            }
                            let key = (base.to_owned(), symbol.clone());
                            if let Some(previous) = self.splits.insert(token.clone(), key.clone()) {
                                assert_eq!(previous, key, "ambiguous split");
                            }
                            self.labels
                                .entry((base.into(), symbol.clone(), false))
                                .or_default()
                                .admit(&token, &preferred);
                        }
                    }
                }
            }
        }
    }

    fn load(table: Table) -> Self {
        let mut blocked = table.reserved;
        blocked.extend(table.prefix_exceptions.into_keys());
        for (name, row) in &table.additional_levels {
            blocked.insert(name.clone());
            blocked.extend(row.spellings.iter().cloned());
        }
        blocked.extend(
            table
                .logarithms
                .values()
                .flat_map(|row| row.spellings.iter().cloned()),
        );
        let mut result = Self {
            blocked,
            measurements: table.measurements,
            contexts: table.contexts,
            additional_levels: table.additional_levels,
            ..Self::default()
        };
        result.direct(
            &Atom {
                base: "1".into(),
                prefix: String::new(),
                delta: false,
                form: Form::default(),
                custom: false,
                prefixable: false,
            },
            &["1".into()],
        );
        for row in table.logarithms.into_values() {
            for (coordinate, atom, labels) in row.differences() {
                result.direct(&atom, &labels);
                assert!(result.differences.insert(coordinate, atom.base).is_none());
            }
            result.logarithms.push(row);
        }
        for prefix in table.prefixes.values() {
            let symbol = &prefix.forms.short[0];
            result.scales.insert(
                symbol.clone(),
                prefix.scale.parse().expect("reviewed prefix"),
            );
            for token in prefix.forms.short.iter().chain(&prefix.forms.long) {
                result.prefixes.push((token.clone(), symbol.clone()));
            }
        }
        for (name, record) in table.definitions {
            let atom = record.atom(&name, &result.measurements);
            result
                .families
                .insert(atom.base.clone(), record.family.clone());
            result.direct(&atom, &record.spellings);
            // Only a standalone kind establishes its dimension. A derived
            // atom such as Jy carries both power and inverse frequency.
            if let Some((&kind, power)) = atom
                .form
                .kinds
                .0
                .first_key_value()
                .filter(|_| atom.form.kinds.0.len() == 1)
            {
                assert!(power.is_one());
                if let Some(previous) = result.dimensions.insert(kind, atom.form.dimension.clone())
                {
                    assert_eq!(
                        previous, atom.form.dimension,
                        "inconsistent physical restriction {kind:?}"
                    );
                }
            }
            result.add_splits(&atom.base, &record, &table.prefixes);
            if !record.delta_spellings.is_empty() {
                let mut delta = atom;
                delta.delta = true;
                delta.form.offset = Q::zero();
                delta.form.kinds.0.clear();
                result.direct(&delta, &record.delta_spellings);
            }
        }
        result
    }
}

static TABLE: LazyLock<Catalog> = LazyLock::new(|| {
    Catalog::load(
        serde_json::from_str(include_str!("definitions.json")).expect("reviewed unit table"),
    )
});

pub(super) fn prefixes() -> impl Iterator<Item = (&'static str, &'static str, &'static Q)> {
    TABLE
        .prefixes
        .iter()
        .map(|(name, symbol)| (name.as_str(), symbol.as_str(), &TABLE.scales[symbol]))
}

pub(super) fn log_difference(log: &logarithmic::Log) -> Result<&'static str> {
    TABLE
        .differences
        .get(&(log.kind.ratio(), log.base, log.factor.clone()))
        .map(String::as_str)
        .ok_or_else(|| error("no reviewed difference for this logarithmic coordinate"))
}

pub(super) fn logarithm(token: &str) -> Option<&'static logarithmic::Record> {
    TABLE
        .logarithms
        .iter()
        .find(|r| r.spellings.iter().any(|s| s == token))
}
pub(super) fn additional(token: &str) -> Option<&'static logarithmic::Additional> {
    TABLE.additional_levels.iter().find_map(|(name, row)| {
        let admitted = if row.spellings.is_empty() {
            name == token
        } else {
            row.spellings.iter().any(|s| s == token)
        };
        admitted.then_some(row)
    })
}
pub(super) fn context(id: &str) -> Option<&'static str> {
    TABLE.contexts.get(id).map(String::as_str)
}

pub(super) fn blocked(token: &str) -> bool {
    TABLE.blocked.contains(token)
}
pub(super) fn measurement(key: &str) -> Option<&'static Measurement> {
    TABLE.measurements.get(key)
}

pub(super) fn matches_kind(kind: QuantityKind, dimension: &DimensionSignature) -> bool {
    let key = match kind {
        QuantityKind::TemperatureDifference | QuantityKind::TemperatureUnspecified => {
            QuantityKind::Temperature
        }
        QuantityKind::Torque => QuantityKind::Energy,
        _ => kind,
    };
    TABLE.dimensions.get(&key) == Some(dimension)
}

fn scientific(token: &str) -> Result<Atom> {
    if let Some(atom) = TABLE.names.get(token) {
        return Ok(atom.clone());
    }
    if let Some((name, prefix)) = TABLE.splits.get(token) {
        return TABLE.names[name]
            .clone()
            .prefixed(prefix, &TABLE.scales[prefix]);
    }
    Err(error(format!(
        "unknown, reserved or unsupported scientific unit {token:?}"
    )))
}

fn exchange(code: &str) -> Option<&'static str> {
    UCUM.iter()
        .find(|(token, _)| *token == code)
        .map(|(_, base)| *base)
}

pub(super) fn resolve(token: &str, syntax: UnitSyntax) -> Result<Atom> {
    if syntax == UnitSyntax::Scientific {
        return scientific(token);
    }
    if let Some(name) = exchange(token) {
        return scientific(name);
    }
    // UCUM ft is a femtotonne, equivalent to a nanogram. The scientific
    // profile does not permit prefixes on tonnes.
    if token == "ft" {
        return scientific("ng");
    }
    for (name, symbol, _) in prefixes() {
        if !ucum_prefix(name) || !(name == symbol && name != "µ" || name == "u") {
            continue;
        }
        let Some(base) = token.strip_prefix(name).and_then(exchange) else {
            continue;
        };
        if !TABLE.names[base].prefixable {
            continue;
        }
        if let Some(label) = TABLE.labels.get(&(base.into(), symbol.into(), false)) {
            return scientific(&label.unicode);
        }
    }
    Err(error(format!("unsupported UCUM code {token:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_si_dimensions_and_conditional_factors_keep_their_full_identity() {
        let mut row: Record = serde_json::from_str(
            r#"{
            "spellings":["local_sample"],"family":"sampling",
            "dimension":{"pixel":2,"symbol":1,"calendar_month":-1},
            "symbols":{"calibration:sample":1},"prefix_forms":{},
            "scale":"1","offset":"0"
        }"#,
        )
        .unwrap();
        let a = row.atom("local_sample", &BTreeMap::new());
        assert_eq!(a.form.dimension.exponent("calendar_month"), (-1, 1));
        assert_eq!(a.form.dimension.exponent("pixel"), (2, 1));
        assert_eq!(a.form.dimension.exponent("symbol"), (1, 1));
        assert!(a.form.scale.bounds(128).is_err());
        assert_eq!(
            a.form.scale.quotient(&a.form.scale).unwrap().as_rational(),
            Some(&Q::one())
        );
        row.symbols = BTreeMap::from([("calibration:other".into(), 1)]);
        let b = row.atom("other", &BTreeMap::new());
        assert!(a
            .form
            .scale
            .quotient(&b.form.scale)
            .unwrap()
            .bounds(128)
            .is_err());
    }
}
