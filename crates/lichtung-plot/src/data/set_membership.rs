//! Ordered multi-set membership inputs, exact set algebra, and Möbius inversion.

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    sync::Arc,
};

use num_bigint::{BigInt, BigUint};
use num_traits::{Signed, Zero};

use super::{
    arrays::NdArray, source::reserve_source, ExactInteger, IntegerValues, RawKey, RawKeyValues,
};
use crate::{
    numeric::binary::{signed_ratio, units as f64_to_binary_units},
    units::{IntoUnit, Unit},
    BooleanValues, Error, NumericValues, Result,
};

/// Exact binary64 subnormal exponent shift (`2^-1074`).
const BINARY64_UNIT_SHIFT: usize = 1074;

/// Convert an exact mass in `2^-1074` units to `f64` with a single nearest-even rounding.
fn exact_mass_to_f64(mass_units: &BigInt, overflow_msg: &str) -> Result<f64> {
    let val = signed_ratio(
        mass_units.clone(),
        BigUint::from(1_u8) << BINARY64_UNIT_SHIFT,
    )
    .map_err(|_| Error::Data(overflow_msg.into()))?;
    Ok(if val == 0.0 { 0.0 } else { val })
}

/// Maximum number of sets admitted for full powerset materialization
/// (complete inclusive Möbius inversion or `include_empty_subsets`).
/// `2^16 = 65_536` keeps worst-case subset enumeration bounded while allowing
/// sparse exclusive or indicator inputs to declare arbitrarily many sets.
pub(crate) const MAX_POWERSET_SETS: usize = 16;

/// Maximum distinct combinations materialized during sparse inclusive expansion.
pub(crate) const MAX_COMBINATION_BUDGET: usize = 1usize << MAX_POWERSET_SETS;

/// Active input branch of [`SetMembership`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetMembershipKind {
    /// Individual observation rows with an `[n, k]` boolean membership matrix.
    Indicators,
    /// Supplied exact integer intersection counts.
    Counts,
    /// Supplied nonnegative real-valued intersection masses (optionally unit-bearing).
    Mass,
}

impl SetMembershipKind {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Indicators => "indicators",
            Self::Counts => "counts",
            Self::Mass => "mass",
        }
    }

    /// Parse a canonical lowercase spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "indicators" => Ok(Self::Indicators),
            "counts" => Ok(Self::Counts),
            "mass" => Ok(Self::Mass),
            _ => Err(Error::Data(
                format!(
                    "unknown set membership kind {name:?}; expected \"indicators\", \"counts\", or \"mass\""
                )
                .into(),
            )),
        }
    }
}

/// Semantics of supplied intersection entries in [`SetMembership::counts`] and [`SetMembership::mass`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CountMode {
    /// Supplied entries represent mutually exclusive combinations; omitted combinations are zero.
    #[default]
    Exclusive,
    /// Supplied entries represent inclusive supersets; every non-empty combination must be supplied
    /// so exclusive regions can be recovered via exact superset Möbius inversion.
    /// An optional empty key `()` supplies the total population.
    Inclusive,
}

impl CountMode {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exclusive => "exclusive",
            Self::Inclusive => "inclusive",
        }
    }

    /// Parse a canonical lowercase spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "exclusive" => Ok(Self::Exclusive),
            "inclusive" => Ok(Self::Inclusive),
            _ => Err(Error::Data(
                format!("unknown count mode {name:?}; expected \"exclusive\" or \"inclusive\"")
                    .into(),
            )),
        }
    }
}

/// Display and aggregation semantics for UpSet intersections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IntersectionMode {
    /// Display mutually exclusive combinations (members of listed sets only).
    #[default]
    Exclusive,
    /// Display inclusive combinations (members of all listed sets regardless of remaining sets).
    Inclusive,
}

impl IntersectionMode {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exclusive => "exclusive",
            Self::Inclusive => "inclusive",
        }
    }

    /// Parse a canonical lowercase spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "exclusive" => Ok(Self::Exclusive),
            "inclusive" => Ok(Self::Inclusive),
            _ => Err(Error::Data(
                format!(
                    "unknown intersection mode {name:?}; expected \"exclusive\" or \"inclusive\""
                )
                .into(),
            )),
        }
    }
}

/// Ordering rule for displayed UpSet intersections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IntersectionSort {
    /// Preserve original input/first-seen ordering.
    Input,
    /// Order by descending intersection cardinality (count or mass), breaking ties by canonical key.
    #[default]
    Cardinality,
    /// Order by descending intersection degree (number of sets), breaking ties by canonical key.
    Degree,
}

impl IntersectionSort {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Cardinality => "cardinality",
            Self::Degree => "degree",
        }
    }

    /// Parse a canonical lowercase spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "input" => Ok(Self::Input),
            "cardinality" => Ok(Self::Cardinality),
            "degree" => Ok(Self::Degree),
            _ => Err(Error::Data(
                format!(
                    "unknown intersection sort {name:?}; expected \"input\", \"cardinality\", or \"degree\""
                )
                .into(),
            )),
        }
    }
}

/// Handling of null indicators (or null weights) in observation-level [`SetMembership`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SetMissingPolicy {
    /// Reject any row containing a null indicator or null weight (default).
    #[default]
    Reject,
    /// Omit rows containing any null indicator or null weight and report them in `UpsetResult`.
    OmitNull,
}

impl SetMissingPolicy {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reject => "reject",
            Self::OmitNull => "omit_null",
        }
    }

    /// Parse a canonical lowercase spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "reject" => Ok(Self::Reject),
            "omit_null" => Ok(Self::OmitNull),
            _ => Err(Error::Data(
                format!("unknown missing policy {name:?}; expected \"reject\" or \"omit_null\"")
                    .into(),
            )),
        }
    }
}

/// Nonnegative display threshold for filtering intersections without altering set totals.
#[derive(Debug, Clone, PartialEq)]
pub enum SetThreshold {
    /// Exact nonnegative integer threshold.
    Integer(ExactInteger),
    /// Finite nonnegative floating-point threshold.
    Float(f64),
}

impl SetThreshold {
    /// Validate that the threshold is nonnegative and finite.
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Integer(v) => {
                if v.is_negative() {
                    return Err(Error::Data("min_intersection must be nonnegative".into()));
                }
                Ok(())
            }
            Self::Float(v) => {
                if !v.is_finite() || *v < 0.0 {
                    return Err(Error::Data(
                        format!("min_intersection must be finite and nonnegative, got {v}").into(),
                    ));
                }
                Ok(())
            }
        }
    }

    pub(crate) fn admits_count(&self, count: &BigInt) -> bool {
        match self {
            Self::Integer(threshold) => count >= &threshold.to_bigint(),
            Self::Float(threshold) => {
                if *threshold <= 0.0 {
                    return !count.is_negative();
                }
                f64_to_binary_units(*threshold)
                    .is_ok_and(|t_units| (count << BINARY64_UNIT_SHIFT) >= t_units)
            }
        }
    }

    pub(crate) fn admits_mass_units(&self, mass_units: &BigInt) -> bool {
        match self {
            Self::Float(threshold) => {
                f64_to_binary_units(*threshold).is_ok_and(|t_units| mass_units >= &t_units)
            }
            Self::Integer(threshold) => {
                mass_units >= &(threshold.to_bigint() << BINARY64_UNIT_SHIFT)
            }
        }
    }

    pub(crate) fn admits_mass(&self, mass: f64) -> bool {
        f64_to_binary_units(mass).is_ok_and(|m_units| self.admits_mass_units(&m_units))
    }
}

impl From<ExactInteger> for SetThreshold {
    fn from(value: ExactInteger) -> Self {
        Self::Integer(value)
    }
}

impl From<usize> for SetThreshold {
    fn from(value: usize) -> Self {
        Self::Integer(ExactInteger::from(value))
    }
}

impl From<u64> for SetThreshold {
    fn from(value: u64) -> Self {
        Self::Integer(ExactInteger::from(value))
    }
}

impl From<u128> for SetThreshold {
    fn from(value: u128) -> Self {
        Self::Integer(ExactInteger::from(value))
    }
}

impl From<i64> for SetThreshold {
    fn from(value: i64) -> Self {
        Self::Integer(ExactInteger::from(value))
    }
}

impl From<i32> for SetThreshold {
    fn from(value: i32) -> Self {
        Self::Integer(ExactInteger::from(value))
    }
}

impl From<f64> for SetThreshold {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

#[derive(Debug, Clone)]
pub(crate) enum SetMembershipPayload {
    Indicators {
        flags: NdArray<bool, 2>,
        /// Original per-set columns when constructed from selected table columns.
        columns: Option<Arc<[BooleanValues]>>,
    },
    Counts {
        intersection_keys: RawKeyValues,
        /// Canonical set-index tuples for each supplied entry.
        canonical_subsets: Arc<[Arc<[usize]>]>,
        counts: IntegerValues,
        count_mode: CountMode,
    },
    Mass {
        intersection_keys: RawKeyValues,
        /// Canonical set-index tuples for each supplied entry.
        canonical_subsets: Arc<[Arc<[usize]>]>,
        mass: NumericValues,
        count_mode: CountMode,
    },
}

/// Ordered multi-set membership input shared by UpSet and set-intersection families.
///
/// Preserves exact original `set_keys` (distinguishing keys with identical text
/// but different types) and keeps observation-level indicators, exact integer
/// intersection counts, and nonnegative floating-point masses as separate native
/// branches without converting counts through floating point.
#[derive(Debug, Clone)]
pub struct SetMembership {
    set_keys: RawKeyValues,
    payload: SetMembershipPayload,
}

impl PartialEq for SetMembership {
    fn eq(&self, other: &Self) -> bool {
        if self.set_keys.len() != other.set_keys.len()
            || !self
                .set_keys
                .iter()
                .zip(other.set_keys.iter())
                .all(|(a, b)| a == b)
        {
            return false;
        }
        match (&self.payload, &other.payload) {
            (
                SetMembershipPayload::Indicators { flags: a, .. },
                SetMembershipPayload::Indicators { flags: b, .. },
            ) => a == b,
            (
                SetMembershipPayload::Counts {
                    intersection_keys: ka,
                    counts: ca,
                    count_mode: ma,
                    ..
                },
                SetMembershipPayload::Counts {
                    intersection_keys: kb,
                    counts: cb,
                    count_mode: mb,
                    ..
                },
            ) => {
                ma == mb
                    && ka == kb
                    && ca.len() == cb.len()
                    && ca.iter().zip(cb.iter()).all(|(x, y)| x == y)
            }
            (
                SetMembershipPayload::Mass {
                    intersection_keys: ka,
                    mass: va,
                    count_mode: ma,
                    ..
                },
                SetMembershipPayload::Mass {
                    intersection_keys: kb,
                    mass: vb,
                    count_mode: mb,
                    ..
                },
            ) => ma == mb && ka == kb && va == vb,
            _ => false,
        }
    }
}

fn validate_set_keys(set_keys: &RawKeyValues) -> Result<HashMap<RawKey, usize>> {
    set_keys.validate_discrete_keys("set_membership")?;
    let k = set_keys.len();
    if k == 0 {
        return Err(Error::Data(
            "set_membership requires at least one set key".into(),
        ));
    }
    let mut index = HashMap::new();
    index
        .try_reserve(k)
        .map_err(|e| Error::Data(format!("set_membership key index: {e}").into()))?;
    for (i, key) in set_keys.iter().enumerate() {
        crate::operation::check()?;
        let Some(key) = key else {
            return Err(Error::Data(
                format!("set_membership: set key at index {i} is null").into(),
            ));
        };
        if index.insert(key.clone(), i).is_some() {
            return Err(Error::Data(
                format!("set_membership: duplicate set key {}", format_raw_key(key)).into(),
            ));
        }
    }
    Ok(index)
}

type CanonicalEntries = (RawKeyValues, Arc<[Arc<[usize]>]>);

fn canonicalize_entries(
    set_keys: &RawKeyValues,
    key_index: &HashMap<RawKey, usize>,
    raw_entries: Vec<Vec<RawKey>>,
) -> Result<CanonicalEntries> {
    let mut seen_subsets: HashSet<Vec<usize>> = HashSet::new();
    seen_subsets
        .try_reserve(raw_entries.len())
        .map_err(|e| Error::Data(format!("set_membership entry set: {e}").into()))?;
    let mut intersection_keys = Vec::new();
    let mut canonical_subsets: Vec<Arc<[usize]>> = Vec::new();
    reserve_source(&mut intersection_keys, raw_entries.len())?;
    reserve_source(&mut canonical_subsets, raw_entries.len())?;

    for (entry_idx, subset_raw) in raw_entries.into_iter().enumerate() {
        crate::operation::check()?;
        let mut set_positions = Vec::new();
        reserve_source(&mut set_positions, subset_raw.len())?;
        for key in &subset_raw {
            crate::operation::check()?;
            let Some(&set_idx) = key_index.get(key) else {
                return Err(Error::Data(
                    format!(
                        "set_membership: entry {entry_idx} references unknown set key {}",
                        format_raw_key(key)
                    )
                    .into(),
                ));
            };
            set_positions.push(set_idx);
        }
        super::source::sort_source_by(&mut set_positions, Ord::cmp)?;
        if set_positions.windows(2).any(|w| w[0] == w[1]) {
            return Err(Error::Data(
                format!(
                    "set_membership: entry {entry_idx} contains duplicate set key in subset {}",
                    format_key_tuple(&subset_raw)
                )
                .into(),
            ));
        }
        let canonical_keys = super::source::collect_source(set_positions.iter().map(|&idx| {
            Ok(set_keys
                .get(idx)
                .flatten()
                .expect("validated set key")
                .clone())
        }))?;
        if !seen_subsets.insert(set_positions.clone()) {
            return Err(Error::Data(
                format!(
                    "set_membership: duplicate intersection {} at entry {entry_idx}",
                    format_key_tuple(&canonical_keys)
                )
                .into(),
            ));
        }
        intersection_keys.push(RawKey::Tuple(canonical_keys));
        canonical_subsets.push(set_positions.into());
    }

    // A bound key field has one source identity across data access,
    // statistical results and picking, just like its count or mass field.
    let keys = RawKeyValues::new("intersection_keys", intersection_keys)?;
    Ok((keys, canonical_subsets.into()))
}

fn validate_supplied_counts_algebra(
    set_keys: &RawKeyValues,
    canonical_subsets: &[Arc<[usize]>],
    counts: &IntegerValues,
    count_mode: CountMode,
) -> Result<()> {
    if counts.len() != canonical_subsets.len() {
        return Err(Error::Data(
            format!(
                "set_membership: counts length {} does not match {} intersection entries",
                counts.len(),
                canonical_subsets.len()
            )
            .into(),
        ));
    }
    for (idx, val) in counts.iter().enumerate() {
        crate::operation::check()?;
        let Some(v) = val else {
            return Err(Error::Data(
                format!("set_membership: null count at entry {idx}").into(),
            ));
        };
        if v.is_negative() {
            return Err(Error::Data(
                format!("set_membership: negative count at entry {idx}").into(),
            ));
        }
    }
    if count_mode == CountMode::Inclusive {
        let _ = invert_inclusive_counts(set_keys, canonical_subsets, counts)?;
    }
    Ok(())
}

fn validate_mass_unit(values: &NumericValues, role: &str) -> Result<()> {
    if values.variable_units().is_some() {
        return Err(Error::Data(
            format!("set_membership: {role} require one common additive unit").into(),
        ));
    }
    if let Some(unit) = values.get_unit().filter(|unit| !unit.is_additive()) {
        return Err(Error::Data(
            format!(
                "set_membership: {role} require an additive unit, got {:?}",
                unit.expression()
            )
            .into(),
        ));
    }
    Ok(())
}

fn validate_supplied_mass_algebra(
    set_keys: &RawKeyValues,
    canonical_subsets: &[Arc<[usize]>],
    mass: &NumericValues,
    count_mode: CountMode,
) -> Result<()> {
    validate_mass_unit(mass, "intersection masses")?;
    if mass.len() != canonical_subsets.len() {
        return Err(Error::Data(
            format!(
                "set_membership: mass length {} does not match {} intersection entries",
                mass.len(),
                canonical_subsets.len()
            )
            .into(),
        ));
    }
    for (idx, val) in mass.iter().enumerate() {
        crate::operation::check()?;
        let Some(v) = val else {
            return Err(Error::Data(
                format!("set_membership: null mass at entry {idx}").into(),
            ));
        };
        if !v.is_finite() || v < 0.0 {
            return Err(Error::Data(
                format!(
                    "set_membership: mass at entry {idx} must be finite and nonnegative, got {v}"
                )
                .into(),
            ));
        }
    }
    if count_mode == CountMode::Inclusive {
        let inv = invert_inclusive_mass(set_keys, canonical_subsets, mass)?;
        // Verify that every derived exclusive quantity, union, set total, and population
        // fits within finite binary64 after single rounding.
        for val in inv.exclusive.iter().skip(usize::from(!inv.has_population)) {
            let _ = exact_mass_to_f64(
                val,
                "set_membership: inclusive Möbius inversion overflowed finite f64 range",
            )?;
        }
        let _ = exact_mass_to_f64(
            &inv.union,
            "set_membership: exclusive mass union overflowed finite f64 range",
        )?;
        for total in &inv.set_totals {
            let _ = exact_mass_to_f64(
                total,
                "set_membership: inclusive set mass overflowed finite f64 range",
            )?;
        }
        if let Some(pop) = &inv.population {
            let _ = exact_mass_to_f64(
                pop,
                "set_membership: inclusive population mass overflowed finite f64 range",
            )?;
        }
    } else {
        // Check exact total mass in 2^-1074 units so overflow is order-independent.
        let mut total = BigInt::zero();
        for val in mass.iter().flatten() {
            crate::operation::check()?;
            total += f64_to_binary_units(val)?;
        }
        let _ = exact_mass_to_f64(
            &total,
            "set_membership: supplied exclusive mass sum overflowed finite f64 range",
        )?;
    }
    Ok(())
}

fn check_powerset_budget(k: usize, reason: &str) -> Result<usize> {
    if k > MAX_POWERSET_SETS {
        return Err(Error::Data(
            format!(
                "set_membership: {reason} requires 2^{k} combinations, exceeding combinatorial budget ({MAX_COMBINATION_BUDGET}; max {MAX_POWERSET_SETS} sets)"
            )
            .into(),
        ));
    }
    Ok(1usize << k)
}

fn subset_to_mask(subset: &[usize]) -> usize {
    subset
        .iter()
        .fold(0usize, |mask, &bit| mask | (1usize << bit))
}

fn mask_to_keys(set_keys: &RawKeyValues, mask: usize) -> Vec<RawKey> {
    let mut keys = Vec::new();
    for i in 0..set_keys.len() {
        if (mask & (1usize << i)) != 0 {
            if let Some(k) = set_keys.get(i).flatten() {
                keys.push(k.clone());
            }
        }
    }
    keys
}

fn mask_to_indices(k: usize, mask: usize) -> Vec<usize> {
    (0..k).filter(|&i| (mask & (1usize << i)) != 0).collect()
}

struct InvertedBigInt {
    exclusive: Vec<BigInt>,
    has_population: bool,
    population: Option<BigInt>,
    union: BigInt,
    set_totals: Vec<BigInt>,
}

/// Shared exact `BigInt` superset Möbius inversion for both exact counts and exact
/// `2^-1074`-scaled masses, guaranteeing order-independent detection of negative regions.
fn invert_inclusive_bigint(
    set_keys: &RawKeyValues,
    canonical_subsets: &[Arc<[usize]>],
    values: &[BigInt],
    is_mass: bool,
) -> Result<InvertedBigInt> {
    let k = set_keys.len();
    let total_masks = check_powerset_budget(k, "complete inclusive Möbius inversion")?;
    let mut inclusive: Vec<Option<BigInt>> = Vec::new();
    reserve_source(&mut inclusive, total_masks)?;
    inclusive.resize(total_masks, None);

    for (entry_idx, subset) in canonical_subsets.iter().enumerate() {
        crate::operation::check()?;
        let mask = subset_to_mask(subset);
        inclusive[mask] = Some(values[entry_idx].clone());
    }

    let kind_label = if is_mass { "mass" } else { "counts" };
    for (mask, slot) in inclusive.iter().enumerate().skip(1) {
        if slot.is_none() {
            let missing_keys = mask_to_keys(set_keys, mask);
            return Err(Error::Data(
                format!(
                    "set_membership: incomplete inclusive {kind_label}; missing required combination {}",
                    format_key_tuple(&missing_keys)
                )
                .into(),
            ));
        }
    }

    let has_population = inclusive[0].is_some();
    let population = inclusive[0].clone();
    let mut exclusive: Vec<BigInt> = Vec::new();
    reserve_source(&mut exclusive, total_masks)?;
    exclusive.push(population.clone().unwrap_or_else(BigInt::zero));
    for slot in inclusive.iter().skip(1) {
        exclusive.push(slot.clone().expect("verified complete inclusive slot"));
    }

    let start_mask = usize::from(!has_population);
    for bit in 0..k {
        let step = 1usize << bit;
        for mask in start_mask..total_masks {
            crate::operation::check()?;
            if (mask & step) == 0 {
                let sup = exclusive[mask | step].clone();
                exclusive[mask] -= sup;
            }
        }
        crate::operation::check()?;
    }

    let noun = if is_mass { "mass" } else { "count" };
    for (mask, val) in exclusive.iter().enumerate().skip(start_mask) {
        crate::operation::check()?;
        if val.is_negative() {
            let keys = mask_to_keys(set_keys, mask);
            let label = if mask == 0 {
                "() (outside / population minus union)".to_owned()
            } else {
                format_key_tuple(&keys)
            };
            let display_val = if is_mass {
                signed_ratio(val.clone(), BigUint::from(1_u8) << BINARY64_UNIT_SHIFT)
                    .map_or_else(|_| "<overflow>".to_owned(), |v| format!("{v}"))
            } else {
                val.to_string()
            };
            return Err(Error::Data(
                format!(
                    "set_membership: inclusive Möbius inversion produced negative exclusive {noun} ({display_val}) for combination {label}"
                )
                .into(),
            ));
        }
    }

    let mut union = BigInt::zero();
    for val in exclusive.iter().skip(1) {
        union += val;
    }
    let mut set_totals = vec![BigInt::zero(); k];
    for (set_idx, total) in set_totals.iter_mut().enumerate() {
        *total = inclusive[1usize << set_idx]
            .clone()
            .expect("singleton inclusive value");
    }

    Ok(InvertedBigInt {
        exclusive,
        has_population,
        population,
        union,
        set_totals,
    })
}

fn invert_inclusive_counts(
    set_keys: &RawKeyValues,
    canonical_subsets: &[Arc<[usize]>],
    counts: &IntegerValues,
) -> Result<InvertedBigInt> {
    let mut values = Vec::new();
    reserve_source(&mut values, canonical_subsets.len())?;
    for entry_idx in 0..canonical_subsets.len() {
        crate::operation::check()?;
        let value = counts.get(entry_idx).flatten().ok_or_else(|| {
            Error::Data(format!("set_membership: null count at entry {entry_idx}").into())
        })?;
        values.push(value.to_bigint());
    }
    invert_inclusive_bigint(set_keys, canonical_subsets, &values, false)
}

fn invert_inclusive_mass(
    set_keys: &RawKeyValues,
    canonical_subsets: &[Arc<[usize]>],
    mass: &NumericValues,
) -> Result<InvertedBigInt> {
    let mut values = Vec::new();
    reserve_source(&mut values, canonical_subsets.len())?;
    for row_pos in 0..canonical_subsets.len() {
        crate::operation::check()?;
        let value = mass.get(row_pos).flatten().ok_or_else(|| {
            Error::Data(format!("set_membership: null mass at entry {row_pos}").into())
        })?;
        values.push(f64_to_binary_units(value)?);
    }
    invert_inclusive_bigint(set_keys, canonical_subsets, &values, true)
}

impl SetMembership {
    /// Construct observation-level boolean set membership from ordered `set_keys`
    /// and a `[n, k]` boolean indicator array (nullable cells are preserved and
    /// validated according to the plot's missing policy).
    pub fn indicators(set_keys: RawKeyValues, flags: NdArray<bool, 2>) -> Result<Self> {
        let _ = validate_set_keys(&set_keys)?;
        let [_, cols] = flags.shape();
        if cols != set_keys.len() {
            return Err(Error::Data(
                format!(
                    "set_membership: indicator matrix has {cols} columns, expected {} for set_keys",
                    set_keys.len()
                )
                .into(),
            ));
        }
        Ok(Self {
            set_keys,
            payload: SetMembershipPayload::Indicators {
                flags,
                columns: None,
            },
        })
    }

    /// Construct observation-level boolean set membership from ordered selected
    /// boolean columns, preserving per-column provenance and source slots.
    pub fn from_indicator_columns(
        set_keys: RawKeyValues,
        columns: Vec<BooleanValues>,
    ) -> Result<Self> {
        let _ = validate_set_keys(&set_keys)?;
        let k = set_keys.len();
        if columns.len() != k {
            return Err(Error::Data(
                format!(
                    "set_membership: expected {k} boolean columns for set_keys, got {}",
                    columns.len()
                )
                .into(),
            ));
        }
        let n = columns[0].len();
        for (i, col) in columns.iter().enumerate().skip(1) {
            if col.len() != n {
                return Err(Error::Data(
                    format!(
                        "set_membership: boolean column {i} has {} rows, expected {n}",
                        col.len()
                    )
                    .into(),
                ));
            }
        }
        let total = n
            .checked_mul(k)
            .ok_or_else(|| Error::Data("set_membership: indicator cell count overflow".into()))?;
        let mut flat = Vec::new();
        reserve_source(&mut flat, total)?;
        for row in 0..n {
            crate::operation::check()?;
            for col in &columns {
                flat.push(col.get(row).flatten());
            }
        }
        let flags = NdArray::nullable([n, k], flat)?;
        Ok(Self {
            set_keys,
            payload: SetMembershipPayload::Indicators {
                flags,
                columns: Some(columns.into()),
            },
        })
    }

    /// Construct supplied exact integer intersection counts.
    ///
    /// Integer counts are preserved with arbitrary precision and never pass
    /// through floating point.
    pub fn counts<I, K, V>(
        set_keys: RawKeyValues,
        entries: I,
        count_mode: CountMode,
    ) -> Result<Self>
    where
        I: IntoIterator<Item = (K, V)>,
        K: IntoIterator<Item = RawKey>,
        V: Into<ExactInteger>,
    {
        let mut keys_vec = Vec::new();
        let mut counts_vec = Vec::new();
        for (subset, count) in entries {
            crate::operation::check()?;
            let subset_keys: Vec<RawKey> = subset.into_iter().collect();
            keys_vec.push(subset_keys);
            counts_vec.push(count.into());
        }
        let counts = IntegerValues::new("count", counts_vec)?;
        Self::counts_from_values(set_keys, keys_vec, counts, count_mode)
    }

    /// Construct supplied exact integer intersection counts from a captured
    /// [`IntegerValues`] column, preserving source provenance.
    pub fn counts_from_values(
        set_keys: RawKeyValues,
        intersection_keys: Vec<Vec<RawKey>>,
        counts: IntegerValues,
        count_mode: CountMode,
    ) -> Result<Self> {
        let key_index = validate_set_keys(&set_keys)?;
        let (canonical_keys, canonical_subsets) =
            canonicalize_entries(&set_keys, &key_index, intersection_keys)?;
        validate_supplied_counts_algebra(&set_keys, &canonical_subsets, &counts, count_mode)?;
        Ok(Self {
            set_keys,
            payload: SetMembershipPayload::Counts {
                intersection_keys: canonical_keys,
                canonical_subsets,
                counts,
                count_mode,
            },
        })
    }

    /// Construct supplied nonnegative floating-point intersection masses.
    pub fn mass<I, K>(set_keys: RawKeyValues, entries: I, count_mode: CountMode) -> Result<Self>
    where
        I: IntoIterator<Item = (K, f64)>,
        K: IntoIterator<Item = RawKey>,
    {
        let mut keys_vec = Vec::new();
        let mut mass_vec = Vec::new();
        for (subset, value) in entries {
            crate::operation::check()?;
            keys_vec.push(subset.into_iter().collect());
            mass_vec.push(value);
        }
        let mass = NumericValues::new("mass", mass_vec);
        Self::mass_from_values(set_keys, keys_vec, mass, count_mode)
    }

    /// Construct supplied nonnegative intersection masses from a captured
    /// [`NumericValues`] column, preserving its unit and source provenance.
    pub fn mass_from_values(
        set_keys: RawKeyValues,
        intersection_keys: Vec<Vec<RawKey>>,
        mass: NumericValues,
        count_mode: CountMode,
    ) -> Result<Self> {
        let key_index = validate_set_keys(&set_keys)?;
        let (canonical_keys, canonical_subsets) =
            canonicalize_entries(&set_keys, &key_index, intersection_keys)?;
        validate_supplied_mass_algebra(&set_keys, &canonical_subsets, &mass, count_mode)?;
        Ok(Self {
            set_keys,
            payload: SetMembershipPayload::Mass {
                intersection_keys: canonical_keys,
                canonical_subsets,
                mass,
                count_mode,
            },
        })
    }

    /// Attach an additive unit to a supplied `Mass` [`SetMembership`].
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        let unit = unit.into_unit()?;
        match &mut self.payload {
            SetMembershipPayload::Mass { mass, .. } => {
                *mass = mass.clone().unit(unit)?;
                validate_mass_unit(mass, "intersection masses")?;
                Ok(self)
            }
            SetMembershipPayload::Indicators { .. } | SetMembershipPayload::Counts { .. } => {
                Err(Error::Data(
                    "set_membership.unit() is only valid for mass inputs; attach unit-bearing weights to indicator plots instead".into(),
                ))
            }
        }
    }

    pub(crate) fn validate_weights(&self, weights: &NumericValues) -> Result<()> {
        let Some(expected) = self.observation_count() else {
            return Err(Error::Data(
                "set_membership: only indicators can have observation weights".into(),
            ));
        };
        if weights.len() != expected {
            return Err(Error::Data(
                format!(
                    "set_membership: weights length {} does not match {expected} indicator observations",
                    weights.len()
                )
                .into(),
            ));
        }
        validate_mass_unit(weights, "observation weights")
    }

    /// Active input branch (`Indicators`, `Counts`, or `Mass`).
    #[must_use]
    pub const fn kind(&self) -> SetMembershipKind {
        match self.payload {
            SetMembershipPayload::Indicators { .. } => SetMembershipKind::Indicators,
            SetMembershipPayload::Counts { .. } => SetMembershipKind::Counts,
            SetMembershipPayload::Mass { .. } => SetMembershipKind::Mass,
        }
    }

    /// Ordered, unique original set keys.
    #[must_use]
    pub const fn set_keys(&self) -> &RawKeyValues {
        &self.set_keys
    }

    /// Number of declared sets (`k`).
    #[must_use]
    pub fn set_count(&self) -> usize {
        self.set_keys.len()
    }

    /// Number of observation rows (`n`) when constructed from indicators; `None` for supplied counts/mass.
    #[must_use]
    pub fn observation_count(&self) -> Option<usize> {
        match &self.payload {
            SetMembershipPayload::Indicators { flags, .. } => Some(flags.shape()[0]),
            SetMembershipPayload::Counts { .. } | SetMembershipPayload::Mass { .. } => None,
        }
    }

    /// Number of supplied intersection entries (`m`) for counts/mass; `None` for indicators.
    #[must_use]
    pub fn entry_count(&self) -> Option<usize> {
        match &self.payload {
            SetMembershipPayload::Indicators { .. } => None,
            SetMembershipPayload::Counts {
                intersection_keys, ..
            }
            | SetMembershipPayload::Mass {
                intersection_keys, ..
            } => Some(intersection_keys.len()),
        }
    }

    /// Borrow the `[n, k]` boolean indicator array when `kind == Indicators`.
    #[must_use]
    pub fn get_indicators(&self) -> Option<&NdArray<bool, 2>> {
        match &self.payload {
            SetMembershipPayload::Indicators { flags, .. } => Some(flags),
            SetMembershipPayload::Counts { .. } | SetMembershipPayload::Mass { .. } => None,
        }
    }

    /// Borrow the exact integer counts column when `kind == Counts`.
    #[must_use]
    pub fn get_counts(&self) -> Option<&IntegerValues> {
        match &self.payload {
            SetMembershipPayload::Counts { counts, .. } => Some(counts),
            SetMembershipPayload::Indicators { .. } | SetMembershipPayload::Mass { .. } => None,
        }
    }

    /// Borrow the nonnegative mass column when `kind == Mass`.
    #[must_use]
    pub fn get_mass(&self) -> Option<&NumericValues> {
        match &self.payload {
            SetMembershipPayload::Mass { mass, .. } => Some(mass),
            SetMembershipPayload::Indicators { .. } | SetMembershipPayload::Counts { .. } => None,
        }
    }

    /// Non-null intersection key tuples in supplied entry order, with each
    /// tuple ordered by the set axis. Absent for indicator observations.
    #[must_use]
    pub fn intersection_keys(&self) -> Option<&RawKeyValues> {
        match &self.payload {
            SetMembershipPayload::Counts {
                intersection_keys, ..
            }
            | SetMembershipPayload::Mass {
                intersection_keys, ..
            } => Some(intersection_keys),
            SetMembershipPayload::Indicators { .. } => None,
        }
    }

    /// Supplied `CountMode` when `kind` is `Counts` or `Mass`; `None` for `Indicators`.
    #[must_use]
    pub const fn count_mode(&self) -> Option<CountMode> {
        match &self.payload {
            SetMembershipPayload::Counts { count_mode, .. }
            | SetMembershipPayload::Mass { count_mode, .. } => Some(*count_mode),
            SetMembershipPayload::Indicators { .. } => None,
        }
    }

    /// Declared unit for a `Mass` input, when present.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        self.get_mass().and_then(NumericValues::get_unit)
    }

    pub(crate) fn indicator_columns(&self) -> Option<&[BooleanValues]> {
        match &self.payload {
            SetMembershipPayload::Indicators { columns, .. } => columns.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn canonical_subsets(&self) -> Option<&[Arc<[usize]>]> {
        match &self.payload {
            SetMembershipPayload::Counts {
                canonical_subsets, ..
            }
            | SetMembershipPayload::Mass {
                canonical_subsets, ..
            } => Some(canonical_subsets),
            SetMembershipPayload::Indicators { .. } => None,
        }
    }
}

/// Exact integer or finite floating-point quantity produced by the set algebra kernel.
#[derive(Debug, Clone)]
pub(crate) enum SetQuantity {
    Count(BigInt),
    Mass(f64),
}

impl SetQuantity {
    pub(crate) fn is_positive(&self) -> bool {
        match self {
            Self::Count(v) => v.is_positive(),
            Self::Mass(v) => *v > 0.0,
        }
    }

    pub(crate) fn cmp_descending(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Count(a), Self::Count(b)) => b.cmp(a),
            (Self::Mass(a), Self::Mass(b)) => b.total_cmp(a),
            _ => Ordering::Equal,
        }
    }

    pub(crate) fn meets_threshold(&self, threshold: &SetThreshold) -> bool {
        match self {
            Self::Count(v) => threshold.admits_count(v),
            Self::Mass(v) => threshold.admits_mass(*v),
        }
    }

    pub(crate) fn ratio_to_max(&self, max: &Self) -> Result<f64> {
        match (self, max) {
            (Self::Count(v), Self::Count(m)) => bigint_ratio_to_f64(v, m),
            (Self::Mass(v), Self::Mass(m)) => {
                if *m <= 0.0 || !m.is_finite() || *v <= 0.0 {
                    Ok(0.0)
                } else {
                    crate::numeric::mapping::normalized_fraction((0.0, *m), *v)
                }
            }
            _ => Ok(0.0),
        }
    }
}

/// Convert `BigInt` to `ExactInteger` without passing through floating point.
pub(crate) fn bigint_to_exact(value: &BigInt) -> Result<ExactInteger> {
    let (sign, bytes) = value.to_bytes_be();
    ExactInteger::from_parts(sign == num_bigint::Sign::Minus, &bytes)
}

/// Compute `value / max` as a correctly rounded `f64` in `[0.0, 1.0]` using
/// `crate::numeric::binary::signed_ratio`, without precision truncation or `f64` overflow.
pub(crate) fn bigint_ratio_to_f64(value: &BigInt, max: &BigInt) -> Result<f64> {
    if !max.is_positive() || !value.is_positive() {
        return Ok(0.0);
    }
    if value >= max {
        return Ok(1.0);
    }
    let denom = max.to_biguint().ok_or_else(|| {
        Error::Render("positive integer maximum has no unsigned magnitude".into())
    })?;
    let ratio = crate::numeric::binary::signed_ratio(value.clone(), denom)?;
    Ok(ratio.clamp(0.0, 1.0))
}

/// Format a `RawKey` cleanly for diagnostic messages and default display labels.
pub(crate) fn format_raw_key(key: &RawKey) -> String {
    match key {
        RawKey::String(s) => s.clone(),
        RawKey::Integer(i) => i.to_bigint().to_string(),
        RawKey::Boolean(b) => b.to_string(),
        RawKey::Float(f) => format!("{f}"),
        RawKey::Tuple(parts) => format_key_tuple(parts),
        RawKey::Date(d) => format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()),
        RawKey::Instant(t) => format!("{}ns", t.unix_ns()),
        RawKey::Duration(d) => format!("{}ns", d.nanoseconds()),
        RawKey::LocalTimestamp(l) => {
            let d = l.date();
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                d.year(),
                d.month(),
                d.day(),
                l.hour(),
                l.minute(),
                l.second()
            )
        }
        RawKey::Interval(iv) => format!("{},{:?}", format_raw_key(iv.left()), iv.closed()),
        RawKey::Unavailable(_) => "<unavailable>".to_owned(),
    }
}

pub(crate) fn format_key_tuple(keys: &[RawKey]) -> String {
    if keys.is_empty() {
        return "()".to_owned();
    }
    let inner = keys
        .iter()
        .map(format_raw_key)
        .collect::<Vec<_>>()
        .join(", ");
    format!("({inner})")
}

/// Display label for an intersection tuple (used in attribute panel category display).
pub(crate) fn format_intersection_label(keys: &[RawKey]) -> String {
    if keys.is_empty() {
        return "∅".to_owned();
    }
    keys.iter()
        .map(format_raw_key)
        .collect::<Vec<_>>()
        .join(" ∩ ")
}

/// One exclusive subset bucket produced by [`SetMembership::evaluate_exclusive`].
#[derive(Debug, Clone)]
pub(crate) struct ExclusiveBucket {
    pub(crate) subset: Vec<usize>,
    pub(crate) quantity: SetQuantity,
    /// Exact mass in `2^-1074` units when `is_mass` is true, preserving full precision
    /// across downstream inclusive summations, sorting, and threshold filtering.
    exact_mass: Option<BigInt>,
    /// Original observation row indices (present ONLY for `Indicators`).
    pub(crate) member_rows: Option<Vec<usize>>,
}

/// Complete exclusive set-algebra decomposition (reusable by UpSet and Euler).
#[derive(Debug, Clone)]
pub(crate) struct ExclusiveSetAlgebra {
    pub(crate) is_mass: bool,
    pub(crate) has_individuals: bool,
    pub(crate) mass_unit: Option<Unit>,
    pub(crate) set_count: usize,
    /// Non-empty exclusive buckets in input/first-seen order (or mask order after inversion).
    pub(crate) buckets: Vec<ExclusiveBucket>,
    /// Exclusive outside (`()`) quantity when known (`None` for inclusive input without `()`).
    pub(crate) outside: Option<SetQuantity>,
    /// Exact outside mass in `2^-1074` units when `is_mass` and `outside` is known.
    outside_exact_mass: Option<BigInt>,
    /// Original observation rows in the outside (`()`) bucket (only for `Indicators`).
    pub(crate) outside_rows: Option<Vec<usize>>,
    /// Total marginal count/mass per set `0..k` (full dataset, independent of display filter).
    pub(crate) set_totals: Vec<SetQuantity>,
    /// Input slots per marginal. Supplied entries are attached after inversion.
    pub(crate) set_member_rows: Option<Vec<Vec<usize>>>,
    /// Union count/mass (sum of all non-empty exclusive buckets).
    pub(crate) union: SetQuantity,
    /// Total population (`union + outside`) when known.
    pub(crate) population: Option<SetQuantity>,
    /// Original observation rows omitted under `SetMissingPolicy::OmitNull`.
    pub(crate) omitted_rows: Vec<usize>,
}

/// One evaluated intersection candidate in the active `IntersectionMode` and `IntersectionSort`.
#[derive(Debug, Clone)]
pub(crate) struct EvaluatedIntersection {
    pub(crate) subset: Vec<usize>,
    pub(crate) keys: Arc<[RawKey]>,
    pub(crate) quantity: SetQuantity,
    /// Observation or supplied entry slots, according to the input domain.
    pub(crate) member_rows: Option<Vec<usize>>,
    pub(crate) displayed: bool,
}

/// Complete evaluated UpSet state (full statistics + display-filtered intersections).
#[derive(Debug, Clone)]
pub(crate) struct EvaluatedSetMembership {
    pub(crate) algebra: ExclusiveSetAlgebra,
    pub(crate) intersection_mode: IntersectionMode,
    pub(crate) sort_by: IntersectionSort,
    pub(crate) intersections: Vec<EvaluatedIntersection>,
}

/// Cost of expanding the same row into multiple inclusive intersections.
/// The result carries member addresses for each contributing input field.
struct InclusiveBudget {
    fields: usize,
    remaining_members: usize,
    remaining_visits: usize,
}

impl InclusiveBudget {
    fn new(fields: usize) -> Self {
        Self {
            fields,
            remaining_members: 1 << 20,
            remaining_visits: 1 << 24,
        }
    }

    fn visit(&mut self, count: usize) -> Result<()> {
        self.remaining_visits = self.remaining_visits.checked_sub(count).ok_or_else(|| {
            Error::Data("upset: inclusive subset traversal exceeds work budget".into())
        })?;
        Ok(())
    }

    fn members(&mut self, rows: usize, copies: usize) -> Result<()> {
        self.remaining_members = rows
            .checked_mul(copies)
            .and_then(|n| n.checked_mul(self.fields))
            .and_then(|n| self.remaining_members.checked_sub(n))
            .ok_or_else(|| {
                Error::Data("set membership: member associations exceed source budget".into())
            })?;
        Ok(())
    }

    fn preflight(&mut self, algebra: &ExclusiveSetAlgebra, dense: bool) -> Result<()> {
        if dense {
            check_powerset_budget(algebra.set_count, "include_empty_subsets")?;
        }
        for bucket in &algebra.buckets {
            crate::operation::check()?;
            if !dense && !bucket.quantity.is_positive() {
                continue;
            }
            let copies = check_powerset_budget(
                bucket.subset.len(),
                "inclusive expansion of high-degree intersection",
            )? - 1;
            if !dense {
                self.visit(copies)?;
            }
            if let Some(rows) = &bucket.member_rows {
                self.members(rows.len(), copies)?;
            }
        }
        Ok(())
    }
}

type InclusiveEntry = (Vec<usize>, BigInt, Option<Vec<usize>>);

/// A zero-mass row contributes no new positive subset, but remains an
/// observation in every positive intersection for which it qualifies.
fn attach_zero_mass_rows(
    buckets: &[ExclusiveBucket],
    index: &HashMap<Vec<usize>, usize>,
    entries: &mut [InclusiveEntry],
    budget: &mut InclusiveBudget,
) -> Result<()> {
    for bucket in buckets {
        crate::operation::check()?;
        if bucket.quantity.is_positive() {
            continue;
        }
        let Some(rows) = &bucket.member_rows else {
            continue;
        };
        visit_retained_subsets(&bucket.subset, index, budget, |i, remaining| {
            remaining.members(rows.len(), 1)?;
            let members = entries[i].2.get_or_insert_default();
            members.try_reserve(rows.len()).map_err(|err| {
                Error::Render(format!("upset: inclusive member storage: {err}").into())
            })?;
            members.extend_from_slice(rows);
            Ok(())
        })?;
    }
    Ok(())
}

// Only visit nonempty combinations that actually have a result. For a wide
// source with small output, intersect with the retained keys without trying
// to represent the source powerset in a machine word.
fn visit_retained_subsets(
    keys: &[usize],
    index: &HashMap<Vec<usize>, usize>,
    budget: &mut InclusiveBudget,
    mut visit: impl FnMut(usize, &mut InclusiveBudget) -> Result<()>,
) -> Result<()> {
    if keys.len() <= MAX_POWERSET_SETS && (1usize << keys.len()) <= index.len() {
        let masks = 1usize << keys.len();
        budget.visit(masks - 1)?;
        for mask in 1..masks {
            crate::operation::check()?;
            if let Some(&i) = index.get(&subset_of(keys, mask)) {
                visit(i, budget)?;
            }
        }
    } else {
        budget.visit(index.len())?;
        for (subset, &i) in index {
            crate::operation::check()?;
            if !subset.is_empty() && subset.iter().all(|key| keys.binary_search(key).is_ok()) {
                visit(i, budget)?;
            }
        }
    }
    Ok(())
}

type Candidate = (EvaluatedIntersection, Option<BigInt>);

// Record the support of the exact linear combination, including supplied
// zeros. Each source slot is visited once in input order. These addresses
// reference authored entries and never count as individual observations.
fn attach_supplied_entries(
    source: &[Arc<[usize]>],
    input: CountMode,
    output: IntersectionMode,
    sets: &mut [Vec<usize>],
    candidates: &mut [Candidate],
) -> Result<()> {
    let mut index = HashMap::new();
    index
        .try_reserve(candidates.len())
        .map_err(|err| Error::Render(format!("set entry index: {err}").into()))?;
    for (i, (item, _)) in candidates.iter().enumerate() {
        crate::operation::check()?;
        index.insert(item.subset.clone(), i);
    }
    let inclusive = input == CountMode::Inclusive;
    let transform = inclusive != (output == IntersectionMode::Inclusive);
    // Both the intersection key and its count/mass field identify a slot.
    let mut budget = InclusiveBudget::new(2);
    for (slot, keys) in source.iter().enumerate() {
        crate::operation::check()?;
        if !inclusive || keys.len() == 1 {
            budget.members(keys.len(), 1)?;
            for &key in keys.iter() {
                crate::operation::check()?;
                super::source::push_source(&mut sets[key], slot)?;
            }
        }
        let mut record = |i: usize, remaining: &mut InclusiveBudget| {
            remaining.members(1, 1)?;
            super::source::push_source(candidates[i].0.member_rows.get_or_insert_default(), slot)
        };
        // The inclusive empty input is the population. Its displayed
        // counterpart is always the exclusive complement of the union.
        if let Some(&i) = index.get(&[][..]).filter(|_| inclusive || keys.is_empty()) {
            record(i, &mut budget)?;
        }
        if keys.is_empty() {
            continue;
        }
        if transform {
            visit_retained_subsets(keys, &index, &mut budget, record)?;
        } else if let Some(&i) = index.get(keys.as_ref()) {
            record(i, &mut budget)?;
        }
    }
    Ok(())
}

fn order_by_input(input: &SetMembership, candidates: &mut [Candidate]) -> Result<()> {
    let mut order = HashMap::new();
    if let Some(entries) = input.canonical_subsets() {
        order
            .try_reserve(entries.len())
            .map_err(|err| Error::Render(format!("set input order: {err}").into()))?;
        for (i, subset) in entries.iter().enumerate() {
            crate::operation::check()?;
            if !subset.is_empty() || input.count_mode() == Some(CountMode::Exclusive) {
                order.insert(subset.as_ref(), i);
            }
        }
    }
    let rank = |item: &EvaluatedIntersection| {
        let supplied = order.get(item.subset.as_slice()).copied();
        let first = item
            .member_rows
            .as_ref()
            .and_then(|rows| rows.first())
            .copied();
        (
            supplied.is_none(),
            supplied.or(first).unwrap_or(usize::MAX),
            item.subset.len(),
        )
    };
    super::source::sort_source_by(candidates, |(a, _), (b, _)| {
        rank(a).cmp(&rank(b)).then_with(|| a.subset.cmp(&b.subset))
    })
}

// Each input slot belongs to exactly one exclusive bucket, and reaches a
// given superset sum once. Sort by slot, retaining repeated observations.
fn ordered_inclusive_rows(mut rows: Option<Vec<usize>>) -> Result<Option<Vec<usize>>> {
    if let Some(slots) = &mut rows {
        crate::data::source::sort_source_by(slots, Ord::cmp)?;
    }
    Ok(rows)
}

fn subset_of(keys: &[usize], mask: usize) -> Vec<usize> {
    keys.iter()
        .copied()
        .enumerate()
        .filter_map(|(bit, key)| ((mask & (1usize << bit)) != 0).then_some(key))
        .collect()
}

impl SetMembership {
    /// Compute the exact exclusive set-algebra decomposition (reusable across set-intersection families).
    #[expect(
        clippy::too_many_lines,
        reason = "single validated decomposition across indicators, exclusive, and inclusive inputs"
    )]
    pub(crate) fn evaluate_exclusive(
        &self,
        weights: Option<&NumericValues>,
        missing: SetMissingPolicy,
    ) -> Result<ExclusiveSetAlgebra> {
        let k = self.set_keys.len();
        match &self.payload {
            SetMembershipPayload::Indicators { flags, .. } => {
                let [n, cols] = flags.shape();
                debug_assert_eq!(cols, k);
                if let Some(w) = weights {
                    self.validate_weights(w)?;
                }
                let is_mass = weights.is_some();
                let mass_unit = weights.and_then(NumericValues::get_unit).cloned();

                let mut bucket_index: HashMap<Vec<usize>, usize> = HashMap::new();
                let mut buckets: Vec<ExclusiveBucket> = Vec::new();
                let mut bucket_exact: Vec<BigInt> = Vec::new();
                let mut outside_count = BigInt::zero();
                let mut outside_mass = BigInt::zero();
                let mut outside_rows = Vec::new();
                let mut union_count = BigInt::zero();
                let mut union_mass = BigInt::zero();
                let mut set_counts = vec![BigInt::zero(); k];
                let mut set_masses = vec![BigInt::zero(); k];
                let mut set_member_rows: Vec<Vec<usize>> = vec![Vec::new(); k];
                let mut omitted_rows = Vec::new();

                for row in 0..n {
                    crate::operation::check()?;
                    let mut null_col: Option<usize> = None;
                    let mut subset = Vec::new();
                    for col in 0..k {
                        match flags.get([row, col]).expect("in-bounds flag") {
                            Some(true) => subset.push(col),
                            Some(false) => {}
                            None => {
                                null_col = Some(col);
                                break;
                            }
                        }
                    }
                    let row_weight = if let Some(w) = weights {
                        match w.get(row).expect("in-bounds weight") {
                            Some(val) => {
                                if !val.is_finite() || val < 0.0 {
                                    return Err(Error::Data(
                                        format!(
                                            "upset: weight at row {row} must be finite and nonnegative, got {val}"
                                        )
                                        .into(),
                                    ));
                                }
                                Some(f64_to_binary_units(val)?)
                            }
                            None => None,
                        }
                    } else {
                        Some(BigInt::zero())
                    };

                    if null_col.is_some() || row_weight.is_none() {
                        match missing {
                            SetMissingPolicy::Reject => {
                                if let Some(col) = null_col {
                                    let set_label = self
                                        .set_keys
                                        .get(col)
                                        .flatten()
                                        .map_or_else(|| col.to_string(), format_raw_key);
                                    return Err(Error::Data(
                                        format!(
                                            "upset: null boolean indicator at row {row}, set {set_label:?}; set missing=\"omit_null\" to omit incomplete rows"
                                        )
                                        .into(),
                                    ));
                                }
                                return Err(Error::Data(
                                    format!(
                                        "upset: null weight at row {row}; set missing=\"omit_null\" to omit incomplete rows"
                                    )
                                    .into(),
                                ));
                            }
                            SetMissingPolicy::OmitNull => {
                                omitted_rows.push(row);
                                continue;
                            }
                        }
                    }

                    let w_units = row_weight.expect("checked non-null weight");

                    for &col in &subset {
                        if is_mass {
                            set_masses[col] += &w_units;
                        } else {
                            set_counts[col] += 1u8;
                        }
                        set_member_rows[col].push(row);
                    }

                    if subset.is_empty() {
                        if is_mass {
                            outside_mass += &w_units;
                        } else {
                            outside_count += 1u8;
                        }
                        outside_rows.push(row);
                    } else {
                        if is_mass {
                            union_mass += &w_units;
                        } else {
                            union_count += 1u8;
                        }
                        if let Some(&idx) = bucket_index.get(&subset) {
                            let bucket = &mut buckets[idx];
                            if is_mass {
                                bucket_exact[idx] += &w_units;
                            } else if let SetQuantity::Count(c) = &mut bucket.quantity {
                                *c += 1u8;
                            }
                            bucket
                                .member_rows
                                .as_mut()
                                .expect("indicator rows")
                                .push(row);
                        } else {
                            let idx = buckets.len();
                            bucket_index.insert(subset.clone(), idx);
                            if is_mass {
                                bucket_exact.push(w_units);
                            }
                            let quantity = if is_mass {
                                SetQuantity::Mass(0.0)
                            } else {
                                SetQuantity::Count(BigInt::from(1u8))
                            };
                            buckets.push(ExclusiveBucket {
                                subset,
                                quantity,
                                exact_mass: None,
                                member_rows: Some(vec![row]),
                            });
                        }
                    }
                }

                let (outside, outside_exact_mass, union, population, set_totals) = if is_mass {
                    for (bucket, exact) in buckets.iter_mut().zip(bucket_exact) {
                        let rounded = exact_mass_to_f64(
                            &exact,
                            "upset: weighted intersection mass overflowed finite f64 range",
                        )?;
                        bucket.quantity = SetQuantity::Mass(rounded);
                        bucket.exact_mass = Some(exact);
                    }
                    let mut totals = Vec::with_capacity(k);
                    for exact in &set_masses {
                        totals.push(SetQuantity::Mass(exact_mass_to_f64(
                            exact,
                            "upset: weighted set mass overflowed finite f64 range",
                        )?));
                    }
                    let outside_f = exact_mass_to_f64(
                        &outside_mass,
                        "upset: weighted outside mass overflowed finite f64 range",
                    )?;
                    let union_f = exact_mass_to_f64(
                        &union_mass,
                        "upset: weighted union mass overflowed finite f64 range",
                    )?;
                    let pop_exact = &union_mass + &outside_mass;
                    let pop_f = exact_mass_to_f64(
                        &pop_exact,
                        "upset: weighted population mass overflowed finite f64 range",
                    )?;
                    (
                        Some(SetQuantity::Mass(outside_f)),
                        Some(outside_mass),
                        SetQuantity::Mass(union_f),
                        Some(SetQuantity::Mass(pop_f)),
                        totals,
                    )
                } else {
                    let pop = &union_count + &outside_count;
                    (
                        Some(SetQuantity::Count(outside_count)),
                        None,
                        SetQuantity::Count(union_count),
                        Some(SetQuantity::Count(pop)),
                        set_counts.into_iter().map(SetQuantity::Count).collect(),
                    )
                };

                Ok(ExclusiveSetAlgebra {
                    is_mass,
                    has_individuals: true,
                    mass_unit,
                    set_count: k,
                    buckets,
                    outside,
                    outside_exact_mass,
                    outside_rows: Some(outside_rows),
                    set_totals,
                    set_member_rows: Some(set_member_rows),
                    union,
                    population,
                    omitted_rows,
                })
            }
            SetMembershipPayload::Counts {
                canonical_subsets,
                counts,
                count_mode,
                ..
            } => {
                if weights.is_some() {
                    return Err(Error::Data(
                        "upset: observation weights cannot be attached to supplied counts".into(),
                    ));
                }
                match count_mode {
                    CountMode::Exclusive => {
                        let mut buckets = Vec::new();
                        let mut outside = BigInt::zero();
                        let mut union = BigInt::zero();
                        let mut set_counts = vec![BigInt::zero(); k];

                        for (entry_idx, subset) in canonical_subsets.iter().enumerate() {
                            crate::operation::check()?;
                            let val = counts
                                .get(entry_idx)
                                .flatten()
                                .expect("validated count")
                                .to_bigint();
                            if subset.is_empty() {
                                outside = val;
                            } else {
                                union += &val;
                                for &s in subset.iter() {
                                    set_counts[s] += &val;
                                }
                                buckets.push(ExclusiveBucket {
                                    subset: subset.to_vec(),
                                    quantity: SetQuantity::Count(val),
                                    exact_mass: None,
                                    member_rows: None,
                                });
                            }
                        }
                        let pop = &union + &outside;
                        Ok(ExclusiveSetAlgebra {
                            is_mass: false,
                            has_individuals: false,
                            mass_unit: None,
                            set_count: k,
                            buckets,
                            outside: Some(SetQuantity::Count(outside)),
                            outside_exact_mass: None,
                            outside_rows: None,
                            set_totals: set_counts.into_iter().map(SetQuantity::Count).collect(),
                            set_member_rows: None,
                            union: SetQuantity::Count(union),
                            population: Some(SetQuantity::Count(pop)),
                            omitted_rows: Vec::new(),
                        })
                    }
                    CountMode::Inclusive => {
                        let inv =
                            invert_inclusive_counts(&self.set_keys, canonical_subsets, counts)?;
                        let mut buckets = Vec::new();
                        for (mask, val) in inv.exclusive.into_iter().enumerate().skip(1) {
                            if val.is_positive() {
                                buckets.push(ExclusiveBucket {
                                    subset: mask_to_indices(k, mask),
                                    quantity: SetQuantity::Count(val),
                                    exact_mass: None,
                                    member_rows: None,
                                });
                            }
                        }
                        let outside = inv.has_population.then(|| {
                            let pop = inv.population.as_ref().expect("population");
                            SetQuantity::Count(pop - &inv.union)
                        });
                        Ok(ExclusiveSetAlgebra {
                            is_mass: false,
                            has_individuals: false,
                            mass_unit: None,
                            set_count: k,
                            buckets,
                            outside,
                            outside_exact_mass: None,
                            outside_rows: None,
                            set_totals: inv
                                .set_totals
                                .into_iter()
                                .map(SetQuantity::Count)
                                .collect(),
                            set_member_rows: None,
                            union: SetQuantity::Count(inv.union),
                            population: inv.population.map(SetQuantity::Count),
                            omitted_rows: Vec::new(),
                        })
                    }
                }
            }
            SetMembershipPayload::Mass {
                canonical_subsets,
                mass,
                count_mode,
                ..
            } => {
                if weights.is_some() {
                    return Err(Error::Data(
                        "upset: observation weights cannot be attached to supplied mass".into(),
                    ));
                }
                let mass_unit = mass.get_unit().cloned();
                match count_mode {
                    CountMode::Exclusive => {
                        let mut buckets = Vec::new();
                        let mut outside_exact = BigInt::zero();
                        let mut union_exact = BigInt::zero();
                        let mut set_masses = vec![BigInt::zero(); k];

                        for (entry_idx, subset) in canonical_subsets.iter().enumerate() {
                            crate::operation::check()?;
                            let val = mass.get(entry_idx).flatten().expect("validated mass");
                            let exact = f64_to_binary_units(val)?;
                            if subset.is_empty() {
                                outside_exact = exact;
                            } else {
                                union_exact += &exact;
                                for &s in subset.iter() {
                                    set_masses[s] += &exact;
                                }
                                buckets.push(ExclusiveBucket {
                                    subset: subset.to_vec(),
                                    quantity: SetQuantity::Mass(if val == 0.0 { 0.0 } else { val }),
                                    exact_mass: Some(exact),
                                    member_rows: None,
                                });
                            }
                        }
                        let outside_f = exact_mass_to_f64(
                            &outside_exact,
                            "upset: supplied exclusive outside mass overflowed finite f64 range",
                        )?;
                        let union_f = exact_mass_to_f64(
                            &union_exact,
                            "upset: supplied exclusive mass union overflowed finite f64 range",
                        )?;
                        let pop_exact = &union_exact + &outside_exact;
                        let pop_f = exact_mass_to_f64(
                            &pop_exact,
                            "upset: supplied exclusive population mass overflowed finite f64 range",
                        )?;
                        let mut set_totals = Vec::with_capacity(k);
                        for exact in &set_masses {
                            set_totals.push(SetQuantity::Mass(exact_mass_to_f64(
                                exact,
                                "upset: supplied exclusive set mass overflowed finite f64 range",
                            )?));
                        }
                        Ok(ExclusiveSetAlgebra {
                            is_mass: true,
                            has_individuals: false,
                            mass_unit,
                            set_count: k,
                            buckets,
                            outside: Some(SetQuantity::Mass(outside_f)),
                            outside_exact_mass: Some(outside_exact),
                            outside_rows: None,
                            set_totals,
                            set_member_rows: None,
                            union: SetQuantity::Mass(union_f),
                            population: Some(SetQuantity::Mass(pop_f)),
                            omitted_rows: Vec::new(),
                        })
                    }
                    CountMode::Inclusive => {
                        let inv = invert_inclusive_mass(&self.set_keys, canonical_subsets, mass)?;
                        let mut buckets = Vec::new();
                        for (mask, exact) in inv.exclusive.into_iter().enumerate().skip(1) {
                            if exact.is_positive() {
                                let rounded = exact_mass_to_f64(
                                    &exact,
                                    "upset: inclusive Möbius inversion overflowed finite f64 range",
                                )?;
                                buckets.push(ExclusiveBucket {
                                    subset: mask_to_indices(k, mask),
                                    quantity: SetQuantity::Mass(rounded),
                                    exact_mass: Some(exact),
                                    member_rows: None,
                                });
                            }
                        }
                        let (outside, outside_exact_mass) = if inv.has_population {
                            let pop = inv.population.as_ref().expect("population");
                            let out_exact = pop - &inv.union;
                            let out_f = exact_mass_to_f64(
                                &out_exact,
                                "upset: inclusive outside mass overflowed finite f64 range",
                            )?;
                            (Some(SetQuantity::Mass(out_f)), Some(out_exact))
                        } else {
                            (None, None)
                        };
                        let mut set_totals = Vec::with_capacity(k);
                        for exact in &inv.set_totals {
                            set_totals.push(SetQuantity::Mass(exact_mass_to_f64(
                                exact,
                                "upset: inclusive set mass overflowed finite f64 range",
                            )?));
                        }
                        let union_f = exact_mass_to_f64(
                            &inv.union,
                            "upset: exclusive mass union overflowed finite f64 range",
                        )?;
                        let population = inv
                            .population
                            .as_ref()
                            .map(|pop| {
                                exact_mass_to_f64(
                                    pop,
                                    "upset: inclusive population mass overflowed finite f64 range",
                                )
                                .map(SetQuantity::Mass)
                            })
                            .transpose()?;
                        Ok(ExclusiveSetAlgebra {
                            is_mass: true,
                            has_individuals: false,
                            mass_unit,
                            set_count: k,
                            buckets,
                            outside,
                            outside_exact_mass,
                            outside_rows: None,
                            set_totals,
                            set_member_rows: None,
                            union: SetQuantity::Mass(union_f),
                            population,
                            omitted_rows: Vec::new(),
                        })
                    }
                }
            }
        }
    }

    /// Evaluate the full UpSet statistics, candidate intersections, sort order,
    /// and display filters (keeping marginal set totals, union, and population
    /// invariant to display filtering).
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "single end-to-end UpSet evaluation separating full algebra from display filtering"
    )]
    pub(crate) fn evaluate(
        &self,
        weights: Option<&NumericValues>,
        missing: SetMissingPolicy,
        intersection_mode: IntersectionMode,
        sort_by: IntersectionSort,
        min_intersection: Option<&SetThreshold>,
        max_intersections: Option<usize>,
        include_outside: bool,
        include_empty_subsets: bool,
    ) -> Result<EvaluatedSetMembership> {
        if let Some(threshold) = min_intersection {
            threshold.validate()?;
        }
        if max_intersections == Some(0) {
            return Err(Error::Data(
                "upset: max_intersections must be positive (at least 1)".into(),
            ));
        }

        let mut algebra = self.evaluate_exclusive(weights, missing)?;
        let k = self.set_keys.len();

        if include_outside && algebra.population.is_none() {
            return Err(Error::Data(
                "upset: include_outside=true requires a known total population; supply the empty intersection key () in inclusive mode".into(),
            ));
        }

        let keys_for_subset = |subset: &[usize]| -> Arc<[RawKey]> {
            subset
                .iter()
                .map(|&idx| {
                    self.set_keys
                        .get(idx)
                        .flatten()
                        .expect("validated set key")
                        .clone()
                })
                .collect::<Vec<_>>()
                .into()
        };

        let mut candidates: Vec<Candidate> = Vec::new();

        match intersection_mode {
            IntersectionMode::Exclusive => {
                let mut present_subsets: HashSet<Vec<usize>> = HashSet::new();
                for bucket in &algebra.buckets {
                    crate::operation::check()?;
                    let is_pos = if let Some(exact) = &bucket.exact_mass {
                        exact.is_positive()
                    } else {
                        bucket.quantity.is_positive()
                    };
                    if is_pos || include_empty_subsets {
                        present_subsets.insert(bucket.subset.clone());
                        candidates.push((
                            EvaluatedIntersection {
                                keys: keys_for_subset(&bucket.subset),
                                subset: bucket.subset.clone(),
                                quantity: bucket.quantity.clone(),
                                member_rows: bucket.member_rows.clone(),
                                displayed: false,
                            },
                            bucket.exact_mass.clone(),
                        ));
                    }
                }
                if include_empty_subsets {
                    let total_masks = check_powerset_budget(k, "include_empty_subsets")?;
                    for mask in 1..total_masks {
                        crate::operation::check()?;
                        let subset = mask_to_indices(k, mask);
                        if present_subsets.insert(subset.clone()) {
                            let (zero, exact) = if algebra.is_mass {
                                (SetQuantity::Mass(0.0), Some(BigInt::zero()))
                            } else {
                                (SetQuantity::Count(BigInt::zero()), None)
                            };
                            candidates.push((
                                EvaluatedIntersection {
                                    keys: keys_for_subset(&subset),
                                    subset,
                                    quantity: zero,
                                    member_rows: algebra.has_individuals.then(Vec::new),
                                    displayed: false,
                                },
                                exact,
                            ));
                        }
                    }
                }
                if include_outside {
                    let outside_qty = algebra
                        .outside
                        .clone()
                        .expect("verified known outside quantity");
                    candidates.push((
                        EvaluatedIntersection {
                            subset: Vec::new(),
                            keys: Arc::from([]),
                            quantity: outside_qty,
                            member_rows: algebra.outside_rows.clone(),
                            displayed: false,
                        },
                        algebra.outside_exact_mass.clone(),
                    ));
                }
            }
            IntersectionMode::Inclusive => {
                let fields = self.indicator_columns().map_or(1, <[BooleanValues]>::len)
                    + usize::from(weights.is_some());
                let mut budget = InclusiveBudget::new(fields);
                budget.preflight(&algebra, include_empty_subsets)?;
                if include_empty_subsets {
                    let total_masks = check_powerset_budget(k, "include_empty_subsets")?;
                    let mut inclusive_vals: Vec<BigInt> = vec![BigInt::zero(); total_masks];
                    let mut rows_by_mask: Option<Vec<Vec<usize>>> = algebra
                        .has_individuals
                        .then(|| vec![Vec::new(); total_masks]);

                    for bucket in &algebra.buckets {
                        crate::operation::check()?;
                        let mask = subset_to_mask(&bucket.subset);
                        if let Some(exact) = &bucket.exact_mass {
                            inclusive_vals[mask] += exact;
                        } else if let SetQuantity::Count(c) = &bucket.quantity {
                            inclusive_vals[mask] += c;
                        }
                        if let (Some(target), Some(rows)) =
                            (rows_by_mask.as_mut(), bucket.member_rows.as_ref())
                        {
                            target[mask].extend_from_slice(rows);
                        }
                    }
                    // Superset Zeta transform: I(A) = sum_{B supseteq A} e(B) in exact BigInt.
                    for bit in 0..k {
                        let step = 1usize << bit;
                        for mask in 1..total_masks {
                            crate::operation::check()?;
                            if (mask & step) == 0 {
                                let sup = inclusive_vals[mask | step].clone();
                                inclusive_vals[mask] += sup;
                                if let Some(rows_map) = rows_by_mask.as_mut() {
                                    let (lower, upper) = rows_map.split_at_mut(mask | step);
                                    lower[mask].extend_from_slice(&upper[0]);
                                }
                            }
                        }
                        crate::operation::check()?;
                    }
                    for (mask, val) in inclusive_vals.into_iter().enumerate().skip(1) {
                        crate::operation::check()?;
                        let subset = mask_to_indices(k, mask);
                        let (quantity, exact) = if algebra.is_mass {
                            let rounded = exact_mass_to_f64(
                                &val,
                                "upset: inclusive mass sum overflowed finite f64 range",
                            )?;
                            (SetQuantity::Mass(rounded), Some(val))
                        } else {
                            (SetQuantity::Count(val), None)
                        };
                        let member_rows = ordered_inclusive_rows(
                            rows_by_mask.as_mut().map(|m| std::mem::take(&mut m[mask])),
                        )?;
                        candidates.push((
                            EvaluatedIntersection {
                                keys: keys_for_subset(&subset),
                                subset,
                                quantity,
                                member_rows,
                                displayed: false,
                            },
                            exact,
                        ));
                    }
                } else {
                    // Sparse inclusive expansion: enumerate non-empty subsets of each positive
                    // exclusive bucket while enforcing the combinatorial budget.
                    let mut idx_by_subset: HashMap<Vec<usize>, usize> = HashMap::new();
                    let mut acc: Vec<InclusiveEntry> = Vec::new();
                    for bucket in &algebra.buckets {
                        let bucket_val = if let Some(exact) = &bucket.exact_mass {
                            exact
                        } else if let SetQuantity::Count(c) = &bucket.quantity {
                            c
                        } else {
                            unreachable!("consistent count/mass mode");
                        };
                        if !bucket_val.is_positive() {
                            continue;
                        }
                        let deg = bucket.subset.len();
                        let sub_masks = check_powerset_budget(
                            deg,
                            "inclusive expansion of high-degree intersection",
                        )?;
                        for sub_mask in 1..sub_masks {
                            crate::operation::check()?;
                            let sub = subset_of(&bucket.subset, sub_mask);
                            if let Some(&pos) = idx_by_subset.get(&sub) {
                                acc[pos].1 += bucket_val;
                                if let (Some(dst), Some(src)) =
                                    (acc[pos].2.as_mut(), bucket.member_rows.as_ref())
                                {
                                    dst.extend_from_slice(src);
                                }
                            } else {
                                if acc.len() >= MAX_COMBINATION_BUDGET {
                                    return Err(Error::Data(
                                        format!(
                                            "upset: inclusive intersections exceed combinatorial budget ({MAX_COMBINATION_BUDGET})"
                                        )
                                        .into(),
                                    ));
                                }
                                let pos = acc.len();
                                idx_by_subset.insert(sub.clone(), pos);
                                acc.push((sub, bucket_val.clone(), bucket.member_rows.clone()));
                            }
                        }
                    }
                    if weights.is_some() {
                        attach_zero_mass_rows(
                            &algebra.buckets,
                            &idx_by_subset,
                            &mut acc,
                            &mut budget,
                        )?;
                    }
                    for (subset, val, member_rows) in acc {
                        crate::operation::check()?;
                        let (quantity, exact) = if algebra.is_mass {
                            let rounded = exact_mass_to_f64(
                                &val,
                                "upset: inclusive mass sum overflowed finite f64 range",
                            )?;
                            (SetQuantity::Mass(rounded), Some(val))
                        } else {
                            (SetQuantity::Count(val), None)
                        };
                        let member_rows = ordered_inclusive_rows(member_rows)?;
                        candidates.push((
                            EvaluatedIntersection {
                                keys: keys_for_subset(&subset),
                                subset,
                                quantity,
                                member_rows,
                                displayed: false,
                            },
                            exact,
                        ));
                    }
                }
                if include_outside {
                    let outside_qty = algebra.outside.clone().expect("verified known outside");
                    candidates.push((
                        EvaluatedIntersection {
                            subset: Vec::new(),
                            keys: Arc::from([]),
                            quantity: outside_qty,
                            member_rows: algebra.outside_rows.clone(),
                            displayed: false,
                        },
                        algebra.outside_exact_mass.clone(),
                    ));
                }
            }
        }

        if let (Some(entries), Some(input)) = (self.canonical_subsets(), self.count_mode()) {
            let mut sets = vec![Vec::new(); k];
            attach_supplied_entries(
                entries,
                input,
                intersection_mode,
                &mut sets,
                &mut candidates,
            )?;
            algebra.set_member_rows = Some(sets);
        }

        // Apply requested sort order with deterministic canonical tie-breaking
        // (comparing exact BigInt masses before single rounding).
        match sort_by {
            IntersectionSort::Input => order_by_input(self, &mut candidates)?,
            IntersectionSort::Cardinality => {
                super::source::sort_source_by(&mut candidates, |(a, a_exact), (b, b_exact)| {
                    let ord = match (a_exact, b_exact) {
                        (Some(ae), Some(be)) => be.cmp(ae),
                        _ => a.quantity.cmp_descending(&b.quantity),
                    };
                    ord.then_with(|| a.subset.cmp(&b.subset))
                })?;
            }
            IntersectionSort::Degree => {
                super::source::sort_source_by(&mut candidates, |(a, _), (b, _)| {
                    b.subset
                        .len()
                        .cmp(&a.subset.len())
                        .then_with(|| a.subset.cmp(&b.subset))
                })?;
            }
        }

        // Apply display filters without altering full set totals, union, or population,
        // comparing exact BigInt quantities against the typed threshold.
        let mut shown = 0usize;
        for (entry, exact_mass) in &mut candidates {
            let meets_min = min_intersection.is_none_or(|threshold| {
                if let Some(exact) = exact_mass {
                    threshold.admits_mass_units(exact)
                } else {
                    entry.quantity.meets_threshold(threshold)
                }
            });
            let within_max = max_intersections.is_none_or(|limit| shown < limit);
            if meets_min && within_max {
                entry.displayed = true;
                shown += 1;
            }
        }

        Ok(EvaluatedSetMembership {
            algebra,
            intersection_mode,
            sort_by,
            intersections: candidates.into_iter().map(|(e, _)| e).collect(),
        })
    }
}
