//! Supplied multi-level interval bounds aligned to an observation axis.

use std::collections::HashSet;

use super::arrays::NdArray;
use super::binding::VectorSource;
use crate::units::{Equivalency, IntoUnit, Unit};
use crate::{Error, NumericValues, Result};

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
    /// Optional per-level `(lower_name, lower_source, upper_name, upper_source)`
    /// captured when constructed from named/adapter columns so recipes can
    /// preserve original source bindings without duplicating values.
    source_columns: Option<Vec<(String, VectorSource, String, VectorSource)>>,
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
            source_columns: None,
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
        // If any column has a unit, ensure all columns carry a compatible unit or none.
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
        let mut sources = Vec::new();
        super::source::reserve_source(&mut sources, k)?;
        for (lo, hi) in lowers.iter().zip(uppers) {
            sources.push((
                lo.name().to_owned(),
                lo.vector_source().clone(),
                hi.name().to_owned(),
                hi.vector_source().clone(),
            ));
        }
        bands.source_columns = Some(sources);
        Ok(bands)
    }

    /// Attach a physical measurement unit to the lower and upper endpoints.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        self.unit = Some(unit.into_unit()?);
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
        self.lower.iter().any(|v| v.is_none())
    }

    /// Reconstruct per-level nullable [`NumericValues`] columns (preserving
    /// original column provenance when available) for recipe capture.
    pub(crate) fn level_numeric_columns(&self) -> Result<Vec<(f64, NumericValues, NumericValues)>> {
        let levels = self.level_values()?;
        let n = self.len();
        let mut out = Vec::new();
        super::source::reserve_source(&mut out, levels.len())?;
        for (li, &p) in levels.iter().enumerate() {
            let mut lo_vals = Vec::new();
            let mut hi_vals = Vec::new();
            super::source::reserve_source(&mut lo_vals, n)?;
            super::source::reserve_source(&mut hi_vals, n)?;
            for obs in 0..n {
                lo_vals.push(self.lower.get([li, obs]).flatten().copied());
                hi_vals.push(self.upper.get([li, obs]).flatten().copied());
            }
            let (lo_name, lo_src, hi_name, hi_src) = self
                .source_columns
                .as_ref()
                .and_then(|s| s.get(li))
                .map_or_else(
                    || ("lower".to_owned(), None, "upper".to_owned(), None),
                    |(ln, ls, hn, hs)| (ln.clone(), Some(ls.clone()), hn.clone(), Some(hs.clone())),
                );
            let mut lo = NumericValues::nullable(lo_name, lo_vals);
            let mut hi = NumericValues::nullable(hi_name, hi_vals);
            if let Some(src) = lo_src {
                lo = lo.with_vector_source(src);
            }
            if let Some(src) = hi_src {
                hi = hi.with_vector_source(src);
            }
            if let Some(unit) = &self.unit {
                lo = lo.unit(unit.clone())?;
                hi = hi.unit(unit.clone())?;
            }
            out.push((p, lo, hi));
        }
        Ok(out)
    }

    /// Select a subset/reordering of observations by slot indices.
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
        Ok(Self {
            levels: self.levels.clone(),
            lower,
            upper,
            unit: self.unit.clone(),
            source_columns: None,
        })
    }

    /// Convert endpoint positions to `target` unit using `source` as the fallback
    /// when `self.unit` is unset. Handles order-reversing conversions (e.g. nm -> THz)
    /// by swapping lower and upper endpoints, and rejects interval collapse.
    pub(crate) fn convert_positions(
        &mut self,
        source: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
    ) -> Result<()> {
        let from = self.unit.as_ref().unwrap_or(source);
        if from.same_representation(target) {
            self.unit = Some(target.clone());
            return Ok(());
        }
        let converter = from.converter_in(target, relation)?;
        let decreasing = converter.is_decreasing();
        let [k, n] = self.lower.shape();
        let total = k * n;
        let mut new_lo = Vec::new();
        let mut new_hi = Vec::new();
        super::source::reserve_source(&mut new_lo, total)?;
        super::source::reserve_source(&mut new_hi, total)?;
        let level_vals = self.level_values()?;
        for (li, &p) in level_vals.iter().enumerate() {
            for obs in 0..n {
                crate::operation::check()?;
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
        self.lower = NdArray::nullable([k, n], new_lo)?;
        self.upper = NdArray::nullable([k, n], new_hi)?;
        self.unit = Some(target.clone());
        Ok(())
    }
}
