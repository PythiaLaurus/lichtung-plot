//! Flat, dependency-ordered declarations. Deserialization always replays the
//! public checks against the exact version of the embedded definition table.
use super::{
    algebra::Scale,
    catalog::{self, Atom},
    error, logarithmic, parser, Quantity, QuantityKind, Result, Unit, UnitData, UnitFormat,
    UnitSyntax,
};
use num_rational::BigRational as Q;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    sync::{Arc, LazyLock},
};

static PROFILE: LazyLock<String> = LazyLock::new(|| {
    format!(
        "scientific-1:{:x}",
        Sha256::digest(include_bytes!("definitions.json"))
    )
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    name: String,
    aliases: Vec<String>,
    prefixes: bool,
    magnitude_bits: u64,
    expression: String,
    kind: Option<QuantityKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    profile: String,
    definitions: Vec<Definition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Declaration {
    pub expression: String,
    pub syntax: UnitSyntax,
    pub kind: Option<QuantityKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logarithm: Option<logarithmic::Declaration>,
    scope: Snapshot,
}

impl Declaration {
    pub fn identity(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(&self.scope).expect("unit declaration"));
        format!("{}:{:x}", self.scope.profile, hash.finalize())
    }
    pub fn registry(&self) -> Result<UnitRegistry> {
        self.scope.clone().try_into()
    }

    pub fn same_scope(&self, other: &Self) -> bool {
        self.scope == other.scope
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    definition: Definition,
    atom: Atom,
    dependencies: BTreeSet<String>,
}

/// An immutable, local collection of unit definitions. Adding a definition
/// returns another registry; captured units retain only their dependencies.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnitRegistry(Arc<Vec<Entry>>);

impl UnitRegistry {
    /// The built-in scientific and exchange profiles.
    pub fn standard() -> Self {
        Self::default()
    }

    /// Parse a scientific expression in this scope.
    pub fn parse(&self, expression: &str) -> Result<Unit> {
        self.parse_with(expression, UnitSyntax::Scientific)
    }

    /// Resolve a declaration with exactly the selected syntax.
    pub fn parse_with(&self, expression: &str, syntax: UnitSyntax) -> Result<Unit> {
        crate::operation::check()?;
        if syntax == UnitSyntax::Scientific
            && (expression.trim() == "dBu"
                || logarithmic::pressure_name(expression.trim())
                || catalog::logarithm(expression.trim()).is_some()
                || catalog::additional(expression.trim()).is_some())
        {
            return logarithmic::build(expression, None, None);
        }
        let (terms, form) = parser::parse(self, expression, syntax)
            .map_err(|e| e.with_prefix(&format!("unit {expression:?}")))?;
        let mut used = BTreeSet::new();
        for term in &terms {
            if term.atom.custom {
                let entry = self
                    .0
                    .iter()
                    .find(|e| e.definition.name == term.atom.base)
                    .expect("resolved atom");
                used.extend(entry.dependencies.iter().cloned());
                used.insert(term.atom.base.clone());
            }
        }
        let scope = self.snapshot(Some(&used));
        let canonical = parser::format_terms(&terms, UnitFormat::Unicode)?;
        let declaration = Declaration {
            expression: crate::data::source::copy_source_string(expression)?,
            syntax,
            kind: None,
            logarithm: None,
            scope,
        };
        Ok(Unit(Arc::new(UnitData {
            declaration,
            canonical,
            terms,
            form,
            log: None,
        })))
    }

    /// Define one local unit as a positive multiple of an existing linear unit.
    pub fn define(&self, name: &str, quantity: Quantity) -> Result<Self> {
        self.define_with(name, quantity, &[], false)
    }

    /// Define a unit with explicit aliases and optional decimal SI prefixes.
    pub fn define_with(
        &self,
        name: &str,
        quantity: Quantity,
        aliases: &[&str],
        prefixes: bool,
    ) -> Result<Self> {
        let Quantity { value, unit } = quantity;
        let mut registry = self.merged(&unit.0.declaration)?;
        let definition = Definition {
            name: crate::data::source::copy_source_string(name)?,
            aliases: crate::data::source::collect_source(
                aliases
                    .iter()
                    .map(|s| crate::data::source::copy_source_string(s)),
            )?,
            prefixes,
            magnitude_bits: value.to_bits(),
            expression: unit.canonical_expression().into(),
            kind: unit.0.declaration.kind,
        };
        registry.insert(definition)?;
        Ok(registry)
    }

    pub(super) fn merged(&self, other: &Declaration) -> Result<Self> {
        let mut result = self.clone();
        for definition in &other.scope.definitions {
            if let Some(entry) = result
                .0
                .iter()
                .find(|e| e.definition.name == definition.name)
            {
                if &entry.definition != definition {
                    return Err(error(format!(
                        "conflicting definition for {}",
                        definition.name
                    )));
                }
            } else {
                result.insert(definition.clone())?;
            }
        }
        Ok(result)
    }

    fn insert(&mut self, definition: Definition) -> Result<()> {
        let mut spellings = BTreeSet::new();
        for name in std::iter::once(&definition.name).chain(&definition.aliases) {
            crate::operation::check()?;
            if !name.starts_with(|c: char| c.is_ascii_alphabetic())
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || name.starts_with("delta_")
                || matches!(
                    name.as_str(),
                    "sqrt" | "pH" | "dB" | "dBm" | "dBW" | "dBV" | "dB_SPL"
                )
            {
                return Err(error(format!("invalid or reserved unit name {name:?}")));
            }
            let mut check = |s: String| -> Result<()> {
                if logarithmic::pressure_name(&s)
                    || catalog::blocked(&s)
                    || self.atom(&s, UnitSyntax::Scientific).is_ok()
                    || !spellings.insert(s.clone())
                {
                    return Err(error(format!("ambiguous unit name {s:?}")));
                }
                Ok(())
            };
            check(name.clone())?;
            if definition.prefixes {
                for (prefix, symbol, _) in catalog::prefixes() {
                    if !symbol.ends_with('i') {
                        check(format!("{prefix}{name}"))?;
                    }
                }
            }
        }
        let factor = f64::from_bits(definition.magnitude_bits);
        if !factor.is_finite() || factor <= 0. {
            return Err(error("custom unit scale must be positive and finite"));
        }
        let mut unit = self.parse(&definition.expression)?;
        if let Some(kind) = definition.kind {
            unit = unit.with_kind(kind)?;
        }
        if unit.0.log.is_some() {
            return Err(error("a custom ratio cannot use a logarithmic reference"));
        }
        if unit.kind() == QuantityKind::Temperature {
            return Err(error(
                "custom ratios require a temperature difference, not a point",
            ));
        }
        let mut form = unit.0.form.clone();
        form.scale.multiply(
            &Scale::rational(Q::from_float(factor).expect("finite factor")),
            1.into(),
        )?;
        let atom = Atom {
            base: definition.name.clone(),
            prefix: String::new(),
            delta: false,
            form,
            custom: true,
            prefixable: definition.prefixes,
        };
        let dependencies = unit
            .0
            .declaration
            .scope
            .definitions
            .iter()
            .map(|d| d.name.clone())
            .collect();
        let entries = Arc::make_mut(&mut self.0);
        crate::data::source::reserve_source(entries, 1)?;
        entries.push(Entry {
            definition,
            atom,
            dependencies,
        });
        Ok(())
    }

    pub(super) fn atom(&self, token: &str, syntax: UnitSyntax) -> Result<Atom> {
        if syntax == UnitSyntax::Scientific && !self.0.is_empty() {
            let find = |name: &str| {
                self.0.iter().find(|entry| {
                    entry.definition.name == name
                        || entry.definition.aliases.iter().any(|alias| alias == name)
                })
            };
            if let Some(entry) = find(token) {
                return Ok(entry.atom.clone());
            }
            for (prefix, symbol, scale) in catalog::prefixes() {
                if let Some(entry) = token.strip_prefix(prefix).and_then(find) {
                    if !symbol.ends_with('i') && entry.definition.prefixes {
                        return entry.atom.clone().prefixed(symbol, scale);
                    }
                }
            }
        }
        catalog::resolve(token, syntax)
    }

    fn snapshot(&self, used: Option<&BTreeSet<String>>) -> Snapshot {
        Snapshot {
            profile: PROFILE.clone(),
            definitions: self
                .0
                .iter()
                .filter(|e| used.is_none_or(|names| names.contains(&e.definition.name)))
                .map(|e| e.definition.clone())
                .collect(),
        }
    }
}

impl TryFrom<Snapshot> for UnitRegistry {
    type Error = crate::Error;
    fn try_from(snapshot: Snapshot) -> Result<Self> {
        if snapshot.profile != *PROFILE {
            return Err(error("unit definition version mismatch"));
        }
        let mut result = Self::standard();
        for definition in snapshot.definitions {
            result.insert(definition)?;
        }
        Ok(result)
    }
}
impl Serialize for UnitRegistry {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.snapshot(None).serialize(s)
    }
}
impl<'de> Deserialize<'de> for UnitRegistry {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Snapshot::deserialize(d)?
            .try_into()
            .map_err(serde::de::Error::custom)
    }
}
impl Serialize for Unit {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.0.declaration.serialize(s)
    }
}
impl<'de> Deserialize<'de> for Unit {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let declaration = Declaration::deserialize(d)?;
        let replay = || -> Result<Self> {
            let registry = declaration.registry()?;
            let mut unit = if let Some(logarithm) = &declaration.logarithm {
                logarithm.replay(&registry, &declaration.expression)?
            } else {
                registry.parse_with(&declaration.expression, declaration.syntax)?
            };
            if let Some(kind) = declaration.kind {
                unit = unit.with_kind(kind)?;
            }
            if unit.0.declaration != declaration {
                return Err(error("unit includes unused or inconsistent definitions"));
            }
            Ok(unit)
        };
        replay().map_err(serde::de::Error::custom)
    }
}
