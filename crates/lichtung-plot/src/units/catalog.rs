//! Resolve only reviewed names and prefix families. The upstream expression
//! strings are provenance, never executable input.
use super::{
    algebra::{Form, Power, Scale},
    error, QuantityKind, Result, UnitSyntax,
};
use num_rational::BigRational as Q;
use num_traits::{One, Zero};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize)]
struct Table {
    definitions: BTreeMap<String, Record>,
    prefixes: BTreeMap<String, Prefix>,
}

#[derive(Deserialize)]
struct Record {
    aliases: Vec<String>,
    dimension: BTreeMap<String, i64>,
    kind: Option<QuantityKind>,
    scale: String,
    offset: String,
    symbol: Option<String>,
    symbols: BTreeMap<String, i64>,
}

#[derive(Deserialize)]
struct Prefix {
    symbol: String,
    aliases: Vec<String>,
    scale: String,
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
    pub fn scientific(&self) -> String {
        format!(
            "{}{}{}",
            if self.delta { "Δ" } else { "" },
            self.prefix,
            self.base
        )
    }

    pub fn prefixed(mut self, prefix: &str, scale: &Q) -> Result<Self> {
        self.prefix = prefix.into();
        self.form
            .scale
            .multiply(&Scale::rational(scale.clone()), Power::one())?;
        Ok(self)
    }

    pub fn difference(mut self) -> Result<Self> {
        if self.form.kind() != QuantityKind::Temperature {
            return Err(error("delta requires a temperature point"));
        }
        self.delta = true;
        self.form.offset = Q::zero();
        self.form.kinds.0.clear();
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

struct Catalog {
    names: BTreeMap<String, Atom>,
    prefixes: Vec<(String, String, Q)>,
}

fn prefixable(base: &str) -> bool {
    matches!(
        base,
        "m" | "s"
            | "g"
            | "A"
            | "K"
            | "mol"
            | "cd"
            | "rad"
            | "sr"
            | "Hz"
            | "N"
            | "Pa"
            | "J"
            | "W"
            | "C"
            | "V"
            | "F"
            | "Ω"
            | "S"
            | "Wb"
            | "T"
            | "H"
            | "lm"
            | "lx"
            | "Bq"
            | "Gy"
            | "Sv"
            | "kat"
            | "L"
            | "eV"
            | "Da"
            | "bar"
            | "M"
            | "bit"
            | "B"
            | "Wh"
            | "VA"
            | "t"
            | "b"
            | "P"
            | "St"
            | "cal"
    )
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

static TABLE: LazyLock<Catalog> = LazyLock::new(|| {
    let table: Table =
        serde_json::from_str(include_str!("definitions.json")).expect("reviewed unit table");
    let mut names = BTreeMap::new();
    names.insert(
        "1".into(),
        Atom {
            base: "1".into(),
            prefix: String::new(),
            form: Form::default(),
            delta: false,
            custom: false,
            prefixable: false,
        },
    );
    for (name, record) in table.definitions {
        if matches!(
            name.as_str(),
            "pi" | "speed_of_light"
                | "planck_constant"
                | "atomic_mass_constant"
                | "avogadro_number"
                | "avogadro_constant"
                | "boltzmann_constant"
                | "elementary_charge"
                | "standard_gravity"
        ) {
            continue;
        }
        let mut form = Form {
            scale: Scale::rational(record.scale.parse().expect("reviewed scale")),
            offset: record.offset.parse().expect("reviewed offset"),
            ..Form::default()
        };
        for (symbol, power) in record.symbols {
            match symbol.as_str() {
                "pi" => form.scale.pi = Power::from_integer(power),
                "CODATA-2022:m_u" => form.scale.mass = Power::from_integer(power),
                _ => panic!("unreviewed symbolic coefficient {symbol}"),
            }
        }
        for (key, power) in record.dimension {
            form.dimension.0 .0.insert(key, Power::from_integer(power));
        }
        let kind = if form.dimension.iter().eq([("K", (1, 1))]) {
            Some(QuantityKind::Temperature)
        } else {
            record.kind
        };
        if let Some(kind) = kind {
            form.kinds.0.insert(kind, Power::one());
        }
        let base = match name.as_str() {
            "liter" => "L".to_owned(),
            "degree" => "°".to_owned(),
            _ => record.symbol.unwrap_or_else(|| name.clone()),
        };
        let atom = Atom {
            prefixable: prefixable(&base),
            base: base.clone(),
            prefix: String::new(),
            form,
            delta: false,
            custom: false,
        };
        for token in record.aliases.into_iter().chain([name, base]) {
            if let Some(previous) = names.insert(token, atom.clone()) {
                assert_eq!(previous, atom, "ambiguous built-in spelling");
            }
        }
    }
    let mut prefixes = Vec::new();
    for (name, prefix) in table.prefixes {
        let symbol = if name == "micro" {
            "µ".to_owned()
        } else {
            prefix.symbol
        };
        let scale: Q = prefix.scale.parse().expect("reviewed prefix scale");
        for token in prefix.aliases.into_iter().chain([name]) {
            if !matches!(token.as_str(), "mu" | "mc") {
                prefixes.push((token, symbol.clone(), scale.clone()));
            }
        }
    }
    prefixes.sort_by_key(|(name, _, _)| std::cmp::Reverse(name.len()));
    Catalog { names, prefixes }
});

pub(super) fn prefixes() -> impl Iterator<Item = (&'static str, &'static str, &'static Q)> {
    TABLE
        .prefixes
        .iter()
        .map(|(name, symbol, scale)| (name.as_str(), symbol.as_str(), scale))
}

fn lookup(token: &str, syntax: UnitSyntax) -> Option<Atom> {
    let key = match syntax {
        UnitSyntax::Scientific => token,
        UnitSyntax::Ucum => UCUM.iter().find(|(code, _)| *code == token)?.1,
    };
    TABLE.names.get(key).cloned()
}

pub(super) fn resolve(token: &str, syntax: UnitSyntax) -> Result<Atom> {
    let scientific = syntax == UnitSyntax::Scientific;
    if scientific && matches!(token, "pH" | "dB" | "dBm" | "dBW" | "dBV" | "dB_SPL") {
        return Err(error(format!(
            "special unit {token:?} requires an admitted reference and quantity kind"
        )));
    }
    let difference = scientific && (token.starts_with('Δ') || token.starts_with("delta_"));
    let token = if difference {
        token
            .strip_prefix('Δ')
            .or_else(|| token.strip_prefix("delta_"))
            .expect("checked delta")
    } else {
        token
    };
    let mut found = lookup(token, syntax);
    if found.is_none() {
        for (name, symbol, scale) in prefixes() {
            if !scientific
                && (!ucum_prefix(name) || !(name == symbol && name != "µ" || name == "u"))
            {
                continue;
            }
            let Some(tail) = token.strip_prefix(name) else {
                continue;
            };
            let Some(base) = lookup(tail, syntax) else {
                continue;
            };
            if !base.prefixable
                || symbol.ends_with('i') && !matches!(base.base.as_str(), "B" | "bit")
            {
                continue;
            }
            if scientific && name.len() > 2 && tail == base.base && !matches!(tail, "bit" | "bar") {
                continue;
            }
            found = Some(base.prefixed(symbol, scale)?);
            break;
        }
    }
    let atom =
        found.ok_or_else(|| error(format!("unknown or unsupported {syntax:?} unit {token:?}")))?;
    if difference {
        atom.difference()
    } else {
        Ok(atom)
    }
}
