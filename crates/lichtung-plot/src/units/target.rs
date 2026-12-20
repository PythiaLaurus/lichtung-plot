//! Target resolution operates on physical values before any text formatting.
use super::{parser, IntoUnit, QuantityKind, Result, Unit, UnitFormat};
use serde::{Deserialize, Serialize};

/// Which physical domain supplies the automatic scale selection.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitTargetDomain {
    /// All training observations.
    #[default]
    Training,
    /// Only the actual visible domain.
    Visible,
}

impl Unit {
    /// A mixed, degenerate domain has no magnitude from which to select a
    /// prefix. Recover the common family reference without relying on the
    /// spelling or insertion order of the first observation.
    pub(crate) fn family_reference(&self) -> Option<Self> {
        if self.0.terms.is_empty() || self.0.terms.iter().any(|t| t.atom.custom) {
            return None;
        }
        let mut terms = self.0.terms.clone();
        for term in &mut terms {
            if term.atom.prefixable {
                term.atom.prefix = if term.atom.base == "g" {
                    "k".into()
                } else {
                    String::new()
                };
            }
        }
        let spelling = parser::format_terms(&terms, UnitFormat::Unicode).ok()?;
        let base = Self::parse(&spelling).ok()?;
        self.converter_to(&base).ok()?;
        Some(base)
    }
}

/// A fixed physical target or an explicit automatic prefix policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum UnitTarget {
    /// One resolved unit.
    Fixed(Unit),
    /// Choose an admissible representation once for the specified domain.
    Automatic(UnitTargetDomain),
}
impl UnitTarget {
    /// Resolve an explicit target declaration.
    pub fn fixed(unit: impl IntoUnit) -> Result<Self> {
        Ok(Self::Fixed(unit.into_unit()?))
    }
    /// Use the complete training range by default.
    pub fn automatic() -> Self {
        Self::Automatic(UnitTargetDomain::Training)
    }
    /// Select the range for an automatic policy. Fixed targets are unchanged.
    #[must_use]
    pub fn domain(self, domain: UnitTargetDomain) -> Self {
        match self {
            Self::Fixed(_) => self,
            Self::Automatic(_) => Self::Automatic(domain),
        }
    }
    /// Selected range policy, if automatic.
    pub fn target_domain(&self) -> Option<UnitTargetDomain> {
        match self {
            Self::Fixed(_) => None,
            Self::Automatic(domain) => Some(*domain),
        }
    }
    /// Explicitly configured unit, if fixed.
    pub fn fixed_unit(&self) -> Option<&Unit> {
        match self {
            Self::Fixed(unit) => Some(unit),
            Self::Automatic(_) => None,
        }
    }
    /// Choose a real prefix on the first eligible atom. Prefer the smallest
    /// magnitude at least one, then the largest available sub-unit magnitude.
    /// Both finite endpoints must remain representable and distinct if
    /// originally distinct. Supply the endpoints in `source`.
    pub fn resolve(&self, source: &Unit, domain: (f64, f64)) -> Result<Unit> {
        if let Self::Fixed(unit) = self {
            source.converter_to(unit)?;
            return Ok(unit.clone());
        }
        let range = match (domain.0.is_finite(), domain.1.is_finite()) {
            (true, true) => (domain.0.min(domain.1), domain.0.max(domain.1)),
            (true, false) => (domain.0, domain.0),
            (false, true) => (domain.1, domain.1),
            (false, false) => return Ok(source.clone()),
        };
        if (range.0 == 0. && range.1 == 0.)
            || source.kind() == QuantityKind::Temperature
            || source.0.declaration.kind.is_some()
            || source.symbolic_factors().next().is_some()
            || source.0.terms.iter().any(|t| t.atom.custom)
        {
            return Ok(source.clone());
        }
        let mut terms = source.0.terms.clone();
        let Some(index) = terms.iter().position(eligible) else {
            return Ok(source.clone());
        };
        let registry = source.0.declaration.registry()?;
        let mut best = None;
        // Automatic choices are separate from parsing: only decimal
        // engineering steps on the listed scientific atoms. Each candidate
        // still has to resolve to the requested atom under the same profile.
        for symbol in [
            "q", "r", "y", "z", "a", "f", "p", "n", "µ", "m", "", "k", "M", "G", "T", "P", "E",
            "Z", "Y", "R", "Q",
        ] {
            crate::operation::check()?;
            terms[index].atom.prefix = symbol.into();
            let spelling = parser::format_terms(&terms, UnitFormat::Unicode)?;
            let Ok(candidate) = registry.parse(&spelling) else {
                continue;
            };
            if candidate.0.terms.len() != terms.len()
                || !candidate
                    .0
                    .terms
                    .iter()
                    .zip(&terms)
                    .all(|(actual, expected)| {
                        actual.power == expected.power
                            && actual.atom.base == expected.atom.base
                            && actual.atom.prefix == expected.atom.prefix
                            && actual.atom.delta == expected.atom.delta
                    })
            {
                continue;
            }
            let Ok(convert) = source.converter_to(&candidate) else {
                continue;
            };
            // Even when the largest magnitude fits, the other endpoint
            // may underflow or both may round to the same coordinate.
            let Ok((lo, hi)) = convert.convert_interval(range) else {
                continue;
            };
            let magnitude = lo.abs().max(hi.abs());
            let score = if magnitude >= 1. {
                (false, magnitude)
            } else {
                (true, -magnitude)
            };
            if best.as_ref().is_none_or(|(prior, _)| score < *prior) {
                best = Some((score, candidate));
            }
        }
        crate::operation::check()?;
        Ok(best.map_or_else(|| source.clone(), |(_, unit)| unit))
    }
}

fn eligible(t: &parser::Term) -> bool {
    t.atom.prefixable
        && *t.power.numer() != 0
        && matches!(
            t.atom.base.as_str(),
            "m" | "g"
                | "s"
                | "A"
                | "cd"
                | "mol"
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
                | "Wh"
                | "VA"
                | "bit"
                | "B"
        )
}

/// Accept a target policy or a unit as a fixed target.
pub trait IntoUnitTarget {
    /// Resolve the target declaration.
    fn into_unit_target(self) -> Result<UnitTarget>;
}
impl<T: IntoUnit> IntoUnitTarget for T {
    fn into_unit_target(self) -> Result<UnitTarget> {
        UnitTarget::fixed(self)
    }
}
impl IntoUnitTarget for UnitTarget {
    fn into_unit_target(self) -> Result<UnitTarget> {
        Ok(self)
    }
}
impl IntoUnitTarget for &UnitTarget {
    fn into_unit_target(self) -> Result<UnitTarget> {
        Ok(self.clone())
    }
}
