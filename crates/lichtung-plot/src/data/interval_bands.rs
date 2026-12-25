//! Supplied multi-level interval bounds aligned to an observation axis.

use std::collections::HashSet;

use super::arrays::NdArray;
use super::binding::VectorSource;
use super::{AxisValues, Date, Duration, KeyValues, RawKey, Timestamp};
use crate::units::{Equivalency, IntoUnit, Unit};
use crate::{Error, NumericValues, Result};

/// Exact typed join key for long-form interval table alignment.
///
/// Uses original typed values (never internal category tokens), rejects
/// non-finite floats, and normalizes `-0.0` to `0.0`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum LongJoinKey {
    Numeric(u64),
    Raw(RawKey),
    Date(Date),
    Instant(Timestamp),
    Duration(Duration),
}

impl LongJoinKey {
    fn from_axis(axis: &AxisValues, index: usize, side: &str) -> Result<Self> {
        match axis {
            AxisValues::Numeric(v) => {
                let Some(x) = v.get(index).flatten() else {
                    return Err(Error::Data(
                        format!("interval_bands: null {side} key at row {index}").into(),
                    ));
                };
                if !x.is_finite() {
                    return Err(Error::Data(
                        format!("interval_bands: non-finite {side} key ({x}) at row {index}")
                            .into(),
                    ));
                }
                let norm = if x == 0.0 { 0.0_f64 } else { x };
                Ok(Self::Numeric(norm.to_bits()))
            }
            AxisValues::Category(v) => match v.key_values() {
                KeyValues::Strings(s) => s
                    .get(index)
                    .flatten()
                    .map(|val| Self::Raw(RawKey::String(val.to_owned())))
                    .ok_or_else(|| {
                        Error::Data(
                            format!("interval_bands: null {side} key at row {index}").into(),
                        )
                    }),
                KeyValues::Raw(r) => {
                    r.get(index)
                        .flatten()
                        .cloned()
                        .map(Self::Raw)
                        .ok_or_else(|| {
                            Error::Data(
                                format!("interval_bands: null {side} key at row {index}").into(),
                            )
                        })
                }
            },
            AxisValues::Keys(v) => {
                v.get(index)
                    .flatten()
                    .cloned()
                    .map(Self::Raw)
                    .ok_or_else(|| {
                        Error::Data(
                            format!("interval_bands: null {side} key at row {index}").into(),
                        )
                    })
            }
            AxisValues::Date(v) => v.get(index).flatten().map(Self::Date).ok_or_else(|| {
                Error::Data(format!("interval_bands: null {side} key at row {index}").into())
            }),
            AxisValues::Instant(v) => v
                .get(index)
                .flatten()
                .cloned()
                .map(Self::Instant)
                .ok_or_else(|| {
                    Error::Data(format!("interval_bands: null {side} key at row {index}").into())
                }),
            AxisValues::Duration(v) => {
                v.get(index).flatten().map(Self::Duration).ok_or_else(|| {
                    Error::Data(format!("interval_bands: null {side} key at row {index}").into())
                })
            }
        }
    }
}

fn check_key_axis_compatibility(
    left: &AxisValues,
    right: &AxisValues,
    col_idx: usize,
    context: &str,
) -> Result<()> {
    match (left, right) {
        (AxisValues::Numeric(a), AxisValues::Numeric(b)) => match (a.get_unit(), b.get_unit()) {
            (None, None) => Ok(()),
            (Some(ua), Some(ub)) if ua.same_representation(ub) => Ok(()),
            (Some(ua), Some(ub)) => Err(Error::Data(
                format!(
                    "interval_bands: {context} key column {col_idx} unit {:?} does not match {:?}",
                    ub.expression(),
                    ua.expression()
                )
                .into(),
            )),
            (Some(u), None) | (None, Some(u)) => Err(Error::Data(
                format!(
                    "interval_bands: {context} key column {col_idx} mixes unitless and unit-bearing ({:?}) keys",
                    u.expression()
                )
                .into(),
            )),
        },
        (
            AxisValues::Category(_) | AxisValues::Keys(_),
            AxisValues::Category(_) | AxisValues::Keys(_),
        )
        | (AxisValues::Date(_), AxisValues::Date(_))
        | (AxisValues::Instant(_), AxisValues::Instant(_))
        | (AxisValues::Duration(_), AxisValues::Duration(_)) => Ok(()),
        _ => Err(Error::Data(
            format!("interval_bands: {context} key column {col_idx} value type mismatch").into(),
        )),
    }
}

/// Captured source provenance of [`IntervalBands`], preserving original
/// matrix, wide-column, or keyed long-table identity without duplicating values.
#[derive(Debug, Clone)]
pub(crate) enum IntervalBandsProvenance {
    /// Direct or 2D array `[k, n]` endpoint matrices paired with `[k]` levels.
    Matrix,
    /// Aligned wide per-level lower/upper columns (`from_level_columns`).
    Wide(Vec<WideLevelColumns>),
    /// Keyed long-form table joined onto observations (`from_long_table`),
    /// preserving the original `m`-row table columns and nullable `[k, n]`
    /// source-row map (absent `(level, observation)` stays `None`).
    Long(Box<LongTableProvenance>),
}

#[derive(Debug, Clone)]
pub(crate) struct WideLevelColumns {
    pub(crate) lower_name: String,
    pub(crate) lower_field: Option<RawKey>,
    pub(crate) lower_source: VectorSource,
    pub(crate) lower_has_nulls: bool,
    pub(crate) upper_name: String,
    pub(crate) upper_field: Option<RawKey>,
    pub(crate) upper_source: VectorSource,
    pub(crate) upper_has_nulls: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct LongTableProvenance {
    pub(crate) center_keys: Vec<AxisValues>,
    pub(crate) key_columns: Vec<AxisValues>,
    pub(crate) level_column: NumericValues,
    pub(crate) lower_column: NumericValues,
    pub(crate) upper_column: NumericValues,
    pub(crate) row_map: NdArray<usize, 2>,
}

/// Supplied multi-level interval bounds for an ordered or categorical series.
///
/// Stores ordered unique probability levels of length `[k]` strictly in `(0, 1]`
/// (dimensionless) and aligned nullable `[k, n]` matrices `lower` and `upper`.
/// A missing `(level, observation)` pair is represented by `None` in both `lower`
/// and `upper` (never fabricated). Non-nested supplied levels are preserved as
/// authored without clamping.
#[derive(Debug, Clone)]
pub struct IntervalBands {
    levels: NumericValues,
    lower: NdArray<f64, 2>,
    upper: NdArray<f64, 2>,
    unit: Option<Unit>,
    provenance: IntervalBandsProvenance,
}

impl PartialEq for IntervalBands {
    fn eq(&self, other: &Self) -> bool {
        self.levels == other.levels
            && self.lower == other.lower
            && self.upper == other.upper
            && self.unit == other.unit
    }
}

impl IntervalBands {
    /// Construct validated multi-level interval bounds from `[k]` probability
    /// levels and `[k, n]` nullable lower/upper endpoint matrices.
    #[expect(
        clippy::too_many_lines,
        reason = "single complete construction pass validating levels, shapes, and per-cell bounds"
    )]
    pub fn new(
        levels: NumericValues,
        lower: NdArray<f64, 2>,
        upper: NdArray<f64, 2>,
    ) -> Result<Self> {
        let k = levels.len();
        if k == 0 {
            return Err(Error::Data(
                "interval_bands: levels must contain at least one probability level".into(),
            ));
        }
        if let Some(unit) = levels.get_unit() {
            if unit.dimension().iter().next().is_some() {
                return Err(Error::Data(
                    format!(
                        "interval_bands: levels must be dimensionless probabilities, got unit {:?}",
                        unit.expression()
                    )
                    .into(),
                ));
            }
        }
        let mut seen = HashSet::new();
        seen.try_reserve(k)
            .map_err(|e| Error::Data(format!("interval_bands level set: {e}").into()))?;
        let mut level_vals = Vec::new();
        super::source::reserve_source(&mut level_vals, k)?;
        for idx in 0..k {
            let Some(p) = levels.get(idx).flatten() else {
                return Err(Error::Data(
                    format!("interval_bands: level at index {idx} is null").into(),
                ));
            };
            if !p.is_finite() || p <= 0.0 || p > 1.0 {
                return Err(Error::Data(
                    format!(
                        "interval_bands: level at index {idx} must be finite and in (0, 1], got {p}"
                    )
                    .into(),
                ));
            }
            if !seen.insert(p.to_bits()) {
                return Err(Error::Data(
                    format!("interval_bands: duplicate probability level {p}").into(),
                ));
            }
            level_vals.push(p);
        }

        let lo_shape = lower.shape();
        let hi_shape = upper.shape();
        if lo_shape != hi_shape {
            return Err(Error::Data(
                format!(
                    "interval_bands: lower shape {lo_shape:?} does not match upper shape {hi_shape:?}"
                )
                .into(),
            ));
        }
        if lo_shape[0] != k {
            return Err(Error::Data(
                format!(
                    "interval_bands: levels length {k} does not match bound row count {}",
                    lo_shape[0]
                )
                .into(),
            ));
        }
        let n = lo_shape[1];
        if n == 0 {
            return Err(Error::Data(
                "interval_bands: lower and upper must have at least one observation column".into(),
            ));
        }

        for (li, &p) in level_vals.iter().enumerate() {
            for obs in 0..n {
                let lo = lower.get([li, obs]).flatten().copied();
                let hi = upper.get([li, obs]).flatten().copied();
                match (lo, hi) {
                    (None, None) => {}
                    (Some(_), None) | (None, Some(_)) => {
                        return Err(Error::Data(
                            format!(
                                "interval_bands: level {p} at row {obs} has only one bound present; both lower and upper must be present or both null"
                            )
                            .into(),
                        ));
                    }
                    (Some(a), Some(b)) => {
                        if !a.is_finite() || !b.is_finite() {
                            return Err(Error::Data(
                                format!(
                                    "interval_bands: non-finite bound at level {p}, row {obs}: lower={a}, upper={b}"
                                )
                                .into(),
                            ));
                        }
                        if a > b {
                            return Err(Error::Data(
                                format!(
                                    "interval_bands: inverted bounds at level {p}, row {obs}: lower ({a}) > upper ({b})"
                                )
                                .into(),
                            ));
                        }
                    }
                }
            }
        }

        Ok(Self {
            levels,
            lower,
            upper,
            unit: None,
            provenance: IntervalBandsProvenance::Matrix,
        })
    }

    /// Construct validated multi-level interval bounds from aligned per-level
    /// lower and upper [`NumericValues`] columns.
    pub fn from_level_columns(
        levels: NumericValues,
        lowers: &[NumericValues],
        uppers: &[NumericValues],
    ) -> Result<Self> {
        let k = levels.len();
        if lowers.len() != k || uppers.len() != k {
            return Err(Error::Data(
                format!(
                    "interval_bands: levels length {k} must match lower ({}) and upper ({}) column counts",
                    lowers.len(),
                    uppers.len()
                )
                .into(),
            ));
        }
        if k == 0 {
            return Err(Error::Data(
                "interval_bands: levels must contain at least one probability level".into(),
            ));
        }
        let n = lowers[0].len();
        let mut common_unit: Option<Unit> = None;
        for (li, (lo, hi)) in lowers.iter().zip(uppers).enumerate() {
            if lo.len() != n || hi.len() != n {
                return Err(Error::Data(
                    format!(
                        "interval_bands: level index {li} column lengths ({}, {}) do not match observation length {n}",
                        lo.len(),
                        hi.len()
                    )
                    .into(),
                ));
            }
            for col in [lo, hi] {
                if let Some(u) = col.get_unit() {
                    match &common_unit {
                        None => common_unit = Some(u.clone()),
                        Some(prev) if prev.same_representation(u) => {}
                        Some(prev) => {
                            return Err(Error::Data(
                                format!(
                                    "interval_bands: conflicting units {:?} and {:?} across level columns",
                                    prev.expression(),
                                    u.expression()
                                )
                                .into(),
                            ));
                        }
                    }
                }
            }
        }
        if let Some(ref u) = common_unit {
            for col in lowers.iter().chain(uppers.iter()) {
                if col.get_unit().is_none() {
                    return Err(Error::Data(
                        format!(
                            "interval_bands: mixed unitless and unit-bearing ({:?}) level columns are not allowed",
                            u.expression()
                        )
                        .into(),
                    ));
                }
            }
        }
        let total = k
            .checked_mul(n)
            .ok_or_else(|| Error::Data("interval_bands: matrix size overflow".into()))?;
        let mut lo_flat = Vec::new();
        let mut hi_flat = Vec::new();
        super::source::reserve_source(&mut lo_flat, total)?;
        super::source::reserve_source(&mut hi_flat, total)?;
        for (lo, hi) in lowers.iter().zip(uppers) {
            for obs in 0..n {
                lo_flat.push(lo.get(obs).flatten());
                hi_flat.push(hi.get(obs).flatten());
            }
        }
        let lower = NdArray::nullable([k, n], lo_flat)?;
        let upper = NdArray::nullable([k, n], hi_flat)?;
        let mut bands = Self::new(levels, lower, upper)?;
        bands.unit = common_unit;
        let mut wide = Vec::new();
        super::source::reserve_source(&mut wide, k)?;
        for (lo, hi) in lowers.iter().zip(uppers) {
            wide.push(WideLevelColumns {
                lower_name: lo.name().to_owned(),
                lower_field: lo.field_key().cloned(),
                lower_source: lo.vector_source().clone(),
                lower_has_nulls: lo.has_nulls(),
                upper_name: hi.name().to_owned(),
                upper_field: hi.field_key().cloned(),
                upper_source: hi.vector_source().clone(),
                upper_has_nulls: hi.has_nulls(),
            });
        }
        bands.provenance = IntervalBandsProvenance::Wide(wide);
        Ok(bands)
    }

    /// Construct validated multi-level interval bounds by joining a keyed
    /// long-form table onto `center_keys` inside core, retaining original
    /// long-table columns, original units, and exact source-row positions
    /// (`None` for missing `(level, observation)` entries).
    #[expect(
        clippy::too_many_lines,
        reason = "single complete validation and key-join pass building validated [k, n] matrices and exact row map"
    )]
    pub fn join_long_table(
        center_keys: &[AxisValues],
        key_columns: Vec<AxisValues>,
        level_column: NumericValues,
        lower_column: NumericValues,
        upper_column: NumericValues,
    ) -> Result<Self> {
        use std::collections::HashMap;

        if center_keys.is_empty() {
            return Err(Error::Data(
                "interval_bands: long-table join requires at least one center key column".into(),
            ));
        }
        if key_columns.len() != center_keys.len() {
            return Err(Error::Data(
                format!(
                    "interval_bands: expected {} long-table key column(s) matching center keys, got {}",
                    center_keys.len(),
                    key_columns.len()
                )
                .into(),
            ));
        }
        let n = center_keys[0].len();
        if n == 0 || center_keys.iter().any(|k| k.len() != n) {
            return Err(Error::Data(
                "interval_bands: center key columns must have equal non-zero lengths".into(),
            ));
        }
        let m = level_column.len();
        if m == 0 {
            return Err(Error::Data(
                "interval_bands: long-form interval table is empty".into(),
            ));
        }
        if lower_column.len() != m
            || upper_column.len() != m
            || key_columns.iter().any(|k| k.len() != m)
        {
            return Err(Error::Data(
                "interval_bands: long-table key/level/lower/upper columns must have equal lengths"
                    .into(),
            ));
        }
        for (col_idx, (ck, lk)) in center_keys.iter().zip(&key_columns).enumerate() {
            check_key_axis_compatibility(ck, lk, col_idx, "long-table join")?;
        }
        if let Some(unit) = level_column.get_unit() {
            if unit.dimension().iter().next().is_some() {
                return Err(Error::Data(
                    format!(
                        "interval_bands: long-table level column must be dimensionless probabilities, got unit {:?}",
                        unit.expression()
                    )
                    .into(),
                ));
            }
        }
        let common_unit = match (lower_column.get_unit(), upper_column.get_unit()) {
            (Some(lu), Some(hu)) => {
                if !lu.same_representation(hu) {
                    return Err(Error::Data(
                        format!(
                            "interval_bands: conflicting units {:?} and {:?} in long-table lower/upper columns",
                            lu.expression(),
                            hu.expression()
                        )
                        .into(),
                    ));
                }
                Some(lu.clone())
            }
            (Some(u), None) | (None, Some(u)) => {
                return Err(Error::Data(
                    format!(
                        "interval_bands: mixed unitless and unit-bearing ({:?}) long-table lower/upper columns are not allowed",
                        u.expression()
                    )
                    .into(),
                ));
            }
            (None, None) => None,
        };

        let mut center_index: HashMap<Vec<LongJoinKey>, usize> = HashMap::new();
        center_index
            .try_reserve(n)
            .map_err(|e| Error::Data(format!("interval_bands center index: {e}").into()))?;
        for i in 0..n {
            crate::operation::check()?;
            let mut key = Vec::with_capacity(center_keys.len());
            for ck in center_keys {
                key.push(LongJoinKey::from_axis(ck, i, "center")?);
            }
            if center_index.insert(key, i).is_some() {
                return Err(Error::Data(
                    format!("interval_bands: duplicate center key at observation {i}").into(),
                ));
            }
        }

        let mut first_level_rows: Vec<usize> = Vec::new();
        let mut level_pos: HashMap<u64, usize> = HashMap::new();
        for r in 0..m {
            crate::operation::check()?;
            let Some(p) = level_column.get(r).flatten() else {
                return Err(Error::Data(
                    format!("interval_bands: null level at long-table row {r}").into(),
                ));
            };
            if !p.is_finite() || p <= 0.0 || p > 1.0 {
                return Err(Error::Data(
                    format!("interval_bands: invalid probability level {p} at long-table row {r}")
                        .into(),
                ));
            }
            let bits = p.to_bits();
            if let std::collections::hash_map::Entry::Vacant(e) = level_pos.entry(bits) {
                e.insert(first_level_rows.len());
                super::source::reserve_source(&mut first_level_rows, 1)?;
                first_level_rows.push(r);
            }
        }
        let k = first_level_rows.len();
        let levels = level_column.select(&first_level_rows)?;

        let total = k
            .checked_mul(n)
            .ok_or_else(|| Error::Data("interval_bands: matrix size overflow".into()))?;
        let mut lo_flat: Vec<Option<f64>> = Vec::new();
        let mut hi_flat: Vec<Option<f64>> = Vec::new();
        let mut row_map_flat: Vec<Option<usize>> = Vec::new();
        super::source::reserve_source(&mut lo_flat, total)?;
        super::source::reserve_source(&mut hi_flat, total)?;
        super::source::reserve_source(&mut row_map_flat, total)?;
        lo_flat.resize(total, None);
        hi_flat.resize(total, None);
        row_map_flat.resize(total, None);

        let mut seen_cells: HashSet<(usize, usize)> = HashSet::new();
        seen_cells
            .try_reserve(m)
            .map_err(|e| Error::Data(format!("interval_bands cell set: {e}").into()))?;
        for r in 0..m {
            crate::operation::check()?;
            let p = level_column.get(r).flatten().expect("validated level");
            let li = level_pos[&p.to_bits()];
            let mut row_key = Vec::with_capacity(key_columns.len());
            for ax in &key_columns {
                row_key.push(LongJoinKey::from_axis(ax, r, "long-table")?);
            }
            let Some(&obs) = center_index.get(&row_key) else {
                return Err(Error::Data(
                    format!("interval_bands: unknown center key at long-table row {r}").into(),
                ));
            };
            if !seen_cells.insert((li, obs)) {
                return Err(Error::Data(
                    format!(
                        "interval_bands: duplicate (level={p}, key) entry at long-table row {r}"
                    )
                    .into(),
                ));
            }
            lo_flat[li * n + obs] = lower_column.get(r).flatten();
            hi_flat[li * n + obs] = upper_column.get(r).flatten();
            row_map_flat[li * n + obs] = Some(r);
        }

        let lower = NdArray::nullable([k, n], lo_flat)?;
        let upper = NdArray::nullable([k, n], hi_flat)?;
        let row_map = NdArray::nullable([k, n], row_map_flat)?;
        let mut bands = Self::new(levels, lower, upper)?;
        bands.unit = common_unit;
        bands.provenance = IntervalBandsProvenance::Long(Box::new(LongTableProvenance {
            center_keys: center_keys.to_vec(),
            key_columns,
            level_column,
            lower_column,
            upper_column,
            row_map,
        }));
        Ok(bands)
    }

    pub(crate) fn provenance(&self) -> &IntervalBandsProvenance {
        &self.provenance
    }

    pub(crate) const fn has_long_center_keys(&self) -> bool {
        matches!(self.provenance, IntervalBandsProvenance::Long(_))
    }

    /// Verify that a long-table-joined [`IntervalBands`] matches the target
    /// plot's actual center keys in order, type, unit, and value at every slot.
    pub(crate) fn validate_center_keys(&self, actual_keys: &[AxisValues]) -> Result<()> {
        let IntervalBandsProvenance::Long(long) = &self.provenance else {
            return Ok(());
        };
        if long.center_keys.len() != actual_keys.len() {
            return Err(Error::Data(
                format!(
                    "interval_bands: long-table join was built with {} center key column(s), but plot has {}",
                    long.center_keys.len(),
                    actual_keys.len()
                )
                .into(),
            ));
        }
        let n = self.len();
        for (col_idx, (expected, actual)) in long.center_keys.iter().zip(actual_keys).enumerate() {
            if actual.len() != n {
                return Err(Error::Data(
                    format!(
                        "interval_bands: plot center key column {col_idx} length {} does not match interval length {n}",
                        actual.len()
                    )
                    .into(),
                ));
            }
            check_key_axis_compatibility(expected, actual, col_idx, "plot center")?;
            for row in 0..n {
                crate::operation::check()?;
                let exp_key = LongJoinKey::from_axis(expected, row, "interval_bands center")?;
                let act_key = LongJoinKey::from_axis(actual, row, "plot center")?;
                if exp_key != act_key {
                    return Err(Error::Data(
                        format!(
                            "interval_bands: long-table center key mismatch at column {col_idx}, observation {row}; re-join against the target plot's actual keys"
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Attach a physical measurement unit to the lower and upper endpoints.
    ///
    /// Rejects conflicting with an existing source unit rather than overwriting it.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        let parsed = unit.into_unit()?;
        if let Some(existing) = &self.unit {
            if !existing.same_representation(&parsed) {
                return Err(Error::Data(
                    format!(
                        "interval_bands: unit {:?} conflicts with existing source unit {:?}",
                        parsed.expression(),
                        existing.expression()
                    )
                    .into(),
                ));
            }
            return Ok(self);
        }
        self.unit = Some(parsed);
        Ok(self)
    }

    /// Borrow the physical measurement unit of the lower and upper endpoints, if set.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }

    /// Borrow the `[k]` probability levels.
    #[must_use]
    pub const fn levels(&self) -> &NumericValues {
        &self.levels
    }

    /// Borrow the `[k, n]` nullable lower endpoint matrix.
    #[must_use]
    pub const fn lower(&self) -> &NdArray<f64, 2> {
        &self.lower
    }

    /// Borrow the `[k, n]` nullable upper endpoint matrix.
    #[must_use]
    pub const fn upper(&self) -> &NdArray<f64, 2> {
        &self.upper
    }

    /// Number of probability levels `k`.
    #[must_use]
    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// Number of aligned observations `n`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lower.shape()[1]
    }

    /// Whether there are zero aligned observations.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Query whether `(level_index, observation)` has a present interval.
    #[must_use]
    pub fn is_valid(&self, level_index: usize, observation: usize) -> Option<bool> {
        self.lower.is_valid([level_index, observation])
    }

    /// Read the `(lower, upper)` pair at `(level_index, observation)`.
    /// Returns `None` if out of bounds, `Some(None)` if missing/null, or `Some(Some((lo, hi)))`.
    #[must_use]
    pub fn bounds_at(&self, level_index: usize, observation: usize) -> Option<Option<(f64, f64)>> {
        let lo = self.lower.get([level_index, observation])?;
        let hi = self.upper.get([level_index, observation])?;
        Some(lo.copied().zip(hi.copied()))
    }

    /// Return the validated finite probability levels as `f64` values in authored order.
    pub(crate) fn level_values(&self) -> Result<Vec<f64>> {
        let k = self.levels.len();
        let mut out = Vec::new();
        super::source::reserve_source(&mut out, k)?;
        for idx in 0..k {
            let p =
                self.levels.get(idx).flatten().ok_or_else(|| {
                    Error::Render("interval_bands: validated level missing".into())
                })?;
            out.push(p);
        }
        Ok(out)
    }

    /// Whether any `(level, observation)` cell is missing/null.
    pub(crate) fn has_nulls(&self) -> bool {
        self.lower.has_nulls()
    }

    /// Reconstruct per-level nullable [`NumericValues`] columns for wide-column
    /// provenance, retaining original column names, field keys, and sources.
    pub(crate) fn wide_numeric_columns(
        &self,
    ) -> Result<Option<Vec<(NumericValues, NumericValues)>>> {
        let IntervalBandsProvenance::Wide(cols) = &self.provenance else {
            return Ok(None);
        };
        let n = self.len();
        let mut out = Vec::new();
        super::source::reserve_source(&mut out, cols.len())?;
        for (li, c) in cols.iter().enumerate() {
            let mut lo_vals = Vec::new();
            let mut hi_vals = Vec::new();
            super::source::reserve_source(&mut lo_vals, n)?;
            super::source::reserve_source(&mut hi_vals, n)?;
            for obs in 0..n {
                lo_vals.push(self.lower.get([li, obs]).flatten().copied());
                hi_vals.push(self.upper.get([li, obs]).flatten().copied());
            }
            let mut lo = NumericValues::nullable(c.lower_name.clone(), lo_vals)
                .with_vector_source(c.lower_source.clone());
            let mut hi = NumericValues::nullable(c.upper_name.clone(), hi_vals)
                .with_vector_source(c.upper_source.clone());
            if let Some(fk) = &c.lower_field {
                lo = lo.with_field_key(fk.clone(), c.lower_name.clone());
            }
            if let Some(fk) = &c.upper_field {
                hi = hi.with_field_key(fk.clone(), c.upper_name.clone());
            }
            if let Some(unit) = &self.unit {
                lo = lo.unit(unit.clone())?;
                hi = hi.unit(unit.clone())?;
            }
            out.push((lo, hi));
        }
        Ok(Some(out))
    }

    /// Select a subset/reordering of observations by slot indices.
    #[expect(
        clippy::too_many_lines,
        reason = "slices bounds matrices and preserves Matrix, Wide, or Long provenance in one pass"
    )]
    pub fn select_observations(&self, slots: &[usize]) -> Result<Self> {
        let k = self.level_count();
        let n = slots.len();
        let total = k
            .checked_mul(n)
            .ok_or_else(|| Error::Data("interval_bands: selected matrix size overflow".into()))?;
        let mut lo_flat = Vec::new();
        let mut hi_flat = Vec::new();
        super::source::reserve_source(&mut lo_flat, total)?;
        super::source::reserve_source(&mut hi_flat, total)?;
        for li in 0..k {
            for &slot in slots {
                let lo = self
                    .lower
                    .get([li, slot])
                    .ok_or_else(|| {
                        Error::Data(
                            format!(
                                "interval_bands: observation slot {slot} out of bounds for length {}",
                                self.len()
                            )
                            .into(),
                        )
                    })?
                    .copied();
                let hi = self
                    .upper
                    .get([li, slot])
                    .ok_or_else(|| {
                        Error::Data(
                            format!(
                                "interval_bands: observation slot {slot} out of bounds for length {}",
                                self.len()
                            )
                            .into(),
                        )
                    })?
                    .copied();
                lo_flat.push(lo);
                hi_flat.push(hi);
            }
        }
        let lower = NdArray::nullable([k, n], lo_flat)?;
        let upper = NdArray::nullable([k, n], hi_flat)?;
        let provenance = match &self.provenance {
            IntervalBandsProvenance::Matrix => IntervalBandsProvenance::Matrix,
            IntervalBandsProvenance::Wide(cols) => {
                let mut gathered = Vec::new();
                super::source::reserve_source(&mut gathered, cols.len())?;
                for (li, c) in cols.iter().enumerate() {
                    let lo_slots: Vec<usize> =
                        slots.iter().map(|&s| c.lower_source.slot(s)).collect();
                    let hi_slots: Vec<usize> =
                        slots.iter().map(|&s| c.upper_source.slot(s)).collect();
                    let lo_src =
                        VectorSource::gathered(c.lower_source.info().clone(), lo_slots, n)?
                            .with_original_validity(n, c.lower_has_nulls, |obs| {
                                lower.is_valid([li, obs]).unwrap_or(false)
                            })?;
                    let hi_src =
                        VectorSource::gathered(c.upper_source.info().clone(), hi_slots, n)?
                            .with_original_validity(n, c.upper_has_nulls, |obs| {
                                upper.is_valid([li, obs]).unwrap_or(false)
                            })?;
                    gathered.push(WideLevelColumns {
                        lower_name: c.lower_name.clone(),
                        lower_field: c.lower_field.clone(),
                        lower_source: lo_src,
                        lower_has_nulls: c.lower_has_nulls,
                        upper_name: c.upper_name.clone(),
                        upper_field: c.upper_field.clone(),
                        upper_source: hi_src,
                        upper_has_nulls: c.upper_has_nulls,
                    });
                }
                IntervalBandsProvenance::Wide(gathered)
            }
            IntervalBandsProvenance::Long(long) => {
                let mut map_flat = Vec::new();
                super::source::reserve_source(&mut map_flat, total)?;
                for li in 0..k {
                    for &slot in slots {
                        map_flat.push(long.row_map.get([li, slot]).flatten().copied());
                    }
                }
                let mut sliced_centers = Vec::with_capacity(long.center_keys.len());
                for ck in &long.center_keys {
                    let payload = crate::stats::select_axis(ck, slots)?;
                    let ax = payload.as_axis().ok_or_else(|| {
                        Error::Render("interval_bands: failed to slice long center keys".into())
                    })?;
                    sliced_centers.push(ax);
                }
                IntervalBandsProvenance::Long(Box::new(LongTableProvenance {
                    center_keys: sliced_centers,
                    key_columns: long.key_columns.clone(),
                    level_column: long.level_column.clone(),
                    lower_column: long.lower_column.clone(),
                    upper_column: long.upper_column.clone(),
                    row_map: NdArray::nullable([k, n], map_flat)?,
                }))
            }
        };
        Ok(Self {
            levels: self.levels.clone(),
            lower,
            upper,
            unit: self.unit.clone(),
            provenance,
        })
    }

    /// Convert endpoint positions to `target` unit using `source` as the fallback
    /// when `self.unit` is unset. Handles order-reversing conversions (e.g. nm -> THz)
    /// by swapping lower and upper endpoints (along with their provenance), restricts
    /// conversion to `rows` when provided, and rejects interval collapse.
    pub(crate) fn convert_positions(
        &mut self,
        source: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
        rows: Option<&[usize]>,
    ) -> Result<()> {
        let from = self.unit.as_ref().unwrap_or(source);
        if from.same_representation(target) {
            self.unit = Some(target.clone());
            return Ok(());
        }
        let converter = from.converter_in(target, relation)?;
        let decreasing = converter.is_decreasing();
        let [k, n] = self.lower.shape();
        let active: Option<Vec<bool>> = rows.map(|selected| {
            let mut mask = vec![false; n];
            for &slot in selected {
                if slot < n {
                    mask[slot] = true;
                }
            }
            mask
        });
        let total = k * n;
        let mut new_lo = Vec::new();
        let mut new_hi = Vec::new();
        super::source::reserve_source(&mut new_lo, total)?;
        super::source::reserve_source(&mut new_hi, total)?;
        let level_vals = self.level_values()?;
        for (li, &p) in level_vals.iter().enumerate() {
            for obs in 0..n {
                crate::operation::check()?;
                if active.as_ref().is_some_and(|mask| !mask[obs]) {
                    new_lo.push(None);
                    new_hi.push(None);
                    continue;
                }
                match self.bounds_at(li, obs).flatten() {
                    None => {
                        new_lo.push(None);
                        new_hi.push(None);
                    }
                    Some((a, b)) => {
                        let ca = converter.convert(a)?;
                        let cb = converter.convert(b)?;
                        if !ca.is_finite() || !cb.is_finite() {
                            return Err(Error::Data(
                                format!(
                                    "interval_bands: converted bound at level {p}, row {obs} is not finite"
                                )
                                .into(),
                            ));
                        }
                        if a.partial_cmp(&b) != Some(std::cmp::Ordering::Equal)
                            && ca.partial_cmp(&cb) == Some(std::cmp::Ordering::Equal)
                        {
                            return Err(Error::Data(
                                format!(
                                    "interval_bands: interval at level {p}, row {obs} collapses converting {} to {}",
                                    from.expression(),
                                    target.expression()
                                )
                                .into(),
                            ));
                        }
                        if decreasing {
                            new_lo.push(Some(cb));
                            new_hi.push(Some(ca));
                        } else {
                            new_lo.push(Some(ca));
                            new_hi.push(Some(cb));
                        }
                    }
                }
            }
        }
        let old_lo_src = self.lower.get_source().clone();
        let old_hi_src = self.upper.get_source().clone();
        if decreasing {
            self.lower = NdArray::nullable([k, n], new_lo)?.with_source(old_hi_src);
            self.upper = NdArray::nullable([k, n], new_hi)?.with_source(old_lo_src);
            match &mut self.provenance {
                IntervalBandsProvenance::Matrix => {}
                IntervalBandsProvenance::Wide(cols) => {
                    for c in cols {
                        std::mem::swap(&mut c.lower_name, &mut c.upper_name);
                        std::mem::swap(&mut c.lower_field, &mut c.upper_field);
                        std::mem::swap(&mut c.lower_source, &mut c.upper_source);
                        std::mem::swap(&mut c.lower_has_nulls, &mut c.upper_has_nulls);
                    }
                }
                IntervalBandsProvenance::Long(long) => {
                    std::mem::swap(&mut long.lower_column, &mut long.upper_column);
                }
            }
        } else {
            self.lower = NdArray::nullable([k, n], new_lo)?.with_source(old_lo_src);
            self.upper = NdArray::nullable([k, n], new_hi)?.with_source(old_hi_src);
        }
        self.unit = Some(target.clone());
        Ok(())
    }
}
