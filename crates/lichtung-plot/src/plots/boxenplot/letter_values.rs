//! Scientific result and caller-supplied representation for boxenplot letter values.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::data::{
    AxisValues, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, GroupDimensionRef,
    GroupKey, GroupKeys, GroupedObservations, MemberAddress, RawKey, RawKeyValues, SourceMembers,
    SourceRows,
};
use crate::elements::ElementRef;
use crate::stats::results::ResultDomains;
use crate::{Error, NumericValues, Result};

/// One letter-value quantile layer identity with its paired tail probabilities in `[0, 1]`.
#[derive(Debug, Clone, PartialEq)]
pub struct LetterLevel {
    key: RawKey,
    lower_probability: f64,
    upper_probability: f64,
}

impl LetterLevel {
    /// Construct a letter level from paired quantile probabilities `0 <= lower < upper <= 1`.
    pub fn probabilities(lower: f64, upper: f64) -> Result<Self> {
        validate_probabilities(lower, upper)?;
        let key = RawKey::Tuple(vec![RawKey::Float(lower), RawKey::Float(upper)]);
        Ok(Self {
            key,
            lower_probability: lower,
            upper_probability: upper,
        })
    }

    /// Construct a letter level with an explicit caller-owned layer key and paired probabilities.
    pub fn keyed(key: impl Into<RawKey>, lower: f64, upper: f64) -> Result<Self> {
        validate_probabilities(lower, upper)?;
        Ok(Self {
            key: key.into(),
            lower_probability: lower,
            upper_probability: upper,
        })
    }

    /// Original layer key.
    #[must_use]
    pub const fn key(&self) -> &RawKey {
        &self.key
    }

    /// Lower tail probability in `[0, 1)`.
    #[must_use]
    pub const fn lower_probability(&self) -> f64 {
        self.lower_probability
    }

    /// Upper tail probability in `(0, 1]`.
    #[must_use]
    pub const fn upper_probability(&self) -> f64 {
        self.upper_probability
    }

    /// Probability mass enclosed by this layer (`upper - lower`).
    #[must_use]
    pub fn mass(&self) -> f64 {
        self.upper_probability - self.lower_probability
    }
}

fn validate_probabilities(lower: f64, upper: f64) -> Result<()> {
    if !(lower.is_finite() && upper.is_finite() && 0.0 <= lower && lower < upper && upper <= 1.0) {
        return Err(Error::Data(
            format!(
                "letter level: probabilities must satisfy 0 <= lower < upper <= 1, got ({lower}, {upper})"
            )
            .into(),
        ));
    }
    Ok(())
}

/// Group-level median centers for a [`LetterValues`] summary.
#[derive(Debug, Clone, PartialEq)]
pub struct LetterValueCenters {
    groups: GroupKeys,
    median: NumericValues,
}

impl LetterValueCenters {
    pub(crate) const fn from_parts(groups: GroupKeys, median: NumericValues) -> Self {
        Self { groups, median }
    }

    /// Original group keys for each center row.
    #[must_use]
    pub const fn groups(&self) -> &GroupKeys {
        &self.groups
    }

    /// Actual group median values aligned to [`Self::groups`].
    #[must_use]
    pub const fn median(&self) -> &NumericValues {
        &self.median
    }

    /// Number of summary groups.
    #[must_use]
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    /// Whether the center table is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

/// Nested quantile layers for a [`LetterValues`] summary.
#[derive(Debug, Clone, PartialEq)]
pub struct LetterValueLayers {
    groups: GroupKeys,
    levels: Arc<[LetterLevel]>,
    lower: NumericValues,
    upper: NumericValues,
}

impl LetterValueLayers {
    pub(crate) fn from_parts(
        groups: GroupKeys,
        levels: Vec<LetterLevel>,
        lower: NumericValues,
        upper: NumericValues,
    ) -> Self {
        Self {
            groups,
            levels: Arc::from(levels),
            lower,
            upper,
        }
    }

    /// Original group keys for each layer row (aligned to center groups).
    #[must_use]
    pub const fn groups(&self) -> &GroupKeys {
        &self.groups
    }

    /// Layer level identities and paired probabilities aligned to [`Self::groups`].
    #[must_use]
    pub fn levels(&self) -> &[LetterLevel] {
        &self.levels
    }

    /// Lower quantile endpoints aligned to [`Self::groups`].
    #[must_use]
    pub const fn lower(&self) -> &NumericValues {
        &self.lower
    }

    /// Upper quantile endpoints aligned to [`Self::groups`].
    #[must_use]
    pub const fn upper(&self) -> &NumericValues {
        &self.upper
    }

    /// Number of layer rows across all groups.
    #[must_use]
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    /// Whether the layer table is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

#[derive(Debug)]
struct LetterValuesData {
    centers: LetterValueCenters,
    layers: LetterValueLayers,
    outliers: Option<GroupedObservations>,
    flat_center_rows: Option<Arc<[Vec<usize>]>>,
    flat_median: Option<NumericValues>,
    domains: ResultDomains,
}

/// Validate that two group dimension lists have identical roles and length.
///
/// Dimension 0 allows different `Named` column names across tables/adapters;
/// non-position roles and dimensions `1..` must match identically.
pub(crate) fn check_compatible_group_dimensions(
    expected: &[GroupDimensionRef],
    actual: &[GroupDimensionRef],
    context: &str,
) -> Result<()> {
    if expected.len() != actual.len() {
        return Err(Error::Data(
            format!(
                "{context}: group dimension count ({}) differs from centers ({})",
                actual.len(),
                expected.len()
            )
            .into(),
        ));
    }
    for (idx, (exp, act)) in expected.iter().zip(actual.iter()).enumerate() {
        let compatible = if idx == 0 {
            matches!(
                (exp, act),
                (GroupDimensionRef::Named(_), GroupDimensionRef::Named(_))
            ) || exp == act
        } else {
            exp == act
        };
        if !compatible {
            return Err(Error::Data(
                format!(
                    "{context}: group dimension {idx} ({act:?}) does not match centers ({exp:?})"
                )
                .into(),
            ));
        }
    }
    Ok(())
}

/// Build an affine unit converter from `col`'s unit to `base` (when units are present).
pub(crate) fn common_unit_converter(
    base: Option<&crate::units::Unit>,
    col: &NumericValues,
    context: &str,
) -> Result<Option<crate::units::Converter>> {
    match (base, col.get_unit()) {
        (None, None) => Ok(None),
        (Some(b), Some(u)) => {
            if u.same_representation(b) {
                Ok(None)
            } else {
                u.converter_to(b).map(Some)
            }
        }
        (Some(b), None) => Err(Error::Data(
            format!("{context}: cannot mix unitless column with unit {b:?}").into(),
        )),
        (None, Some(u)) => Err(Error::Data(
            format!("{context}: cannot mix unit {u:?} with unitless column").into(),
        )),
    }
}

fn convert_opt(conv: Option<&crate::units::Converter>, v: f64) -> Result<f64> {
    match conv {
        Some(c) => c.convert(v),
        None => Ok(v),
    }
}

/// Scientific result and caller-supplied summary for deep-quantile boxenplots.
///
/// Retains three independent domains:
/// 1. Group centers (`groups`, `median`) of length `s`,
/// 2. Nested quantile layers (`groups`, `levels`, `lower`, `upper`) of length `l`,
/// 3. Optional outlier observations (`GroupedObservations`) of length `o`.
#[derive(Debug, Clone)]
pub struct LetterValues(Arc<LetterValuesData>);

impl PartialEq for LetterValues {
    fn eq(&self, other: &Self) -> bool {
        let outliers_eq = match (&self.0.outliers, &other.0.outliers) {
            (None, None) => true,
            (Some(a), Some(b)) => a.groups() == b.groups() && a.values() == b.values(),
            _ => false,
        };
        self.0.centers == other.0.centers && self.0.layers == other.0.layers && outliers_eq
    }
}

impl LetterValues {
    /// Construct caller-supplied letter values from explicit center and layer domains.
    pub fn from_layers(
        center_keys: GroupKeys,
        median: NumericValues,
        layer_keys: GroupKeys,
        levels: Vec<LetterLevel>,
        lower: NumericValues,
        upper: NumericValues,
    ) -> Result<Self> {
        Self::build_validated(
            center_keys,
            median,
            layer_keys,
            levels,
            lower,
            upper,
            None,
            None,
        )
    }

    /// Construct caller-supplied letter values from a flat layer table with repeated per-group medians.
    ///
    /// Repeated medians for the same group must be identical; conflicting values
    /// are rejected with an error identifying the group.
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(
        category: impl Into<AxisValues>,
        levels: Vec<LetterLevel>,
        lower: NumericValues,
        upper: NumericValues,
        median: NumericValues,
    ) -> Result<Self> {
        let category = category.into();
        let l = category.len();
        if l == 0 {
            return Err(Error::Data(
                "letter values require at least one layer row".into(),
            ));
        }
        if median.len() != l {
            return Err(Error::Data(
                format!(
                    "letter values: median length ({}) differs from layer row count ({l})",
                    median.len()
                )
                .into(),
            ));
        }
        let dim = GroupDimensionRef::Named(RawKey::from(category.name()));
        let layer_keys = GroupKeys::new(vec![dim.clone()], vec![category.clone()])?;

        let mut center_first_rows: Vec<usize> = Vec::new();
        let mut center_source_rows: Vec<Vec<usize>> = Vec::new();
        let mut center_values: Vec<f64> = Vec::new();
        let mut key_to_center: HashMap<GroupKey, usize> = HashMap::new();

        for row in 0..l {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let mv = median.get(row).flatten().ok_or_else(|| {
                Error::Data(format!("letter values: missing median at row {row}").into())
            })?;
            if !mv.is_finite() {
                return Err(Error::Data(
                    format!("letter values: non-finite median {mv} at row {row}").into(),
                ));
            }
            let gk = &layer_keys.keys()[row];
            if let Some(&c_idx) = key_to_center.get(gk) {
                let prev = center_values[c_idx];
                if prev.to_bits() != mv.to_bits() && !(prev == 0.0 && mv == 0.0) {
                    let label = category.position_key(row).map_or_else(
                        || format!("row {row}"),
                        |k| crate::labels::format_raw_key_display(&k),
                    );
                    return Err(Error::Data(
                        format!(
                            "letter values: conflicting repeated median for group {label:?} \
                             ({prev} vs {mv} at row {row})"
                        )
                        .into(),
                    ));
                }
                crate::data::source::reserve_source(&mut center_source_rows[c_idx], 1)?;
                center_source_rows[c_idx].push(row);
            } else {
                let c_idx = center_first_rows.len();
                key_to_center.insert(gk.clone(), c_idx);
                crate::data::source::reserve_source(&mut center_first_rows, 1)?;
                crate::data::source::reserve_source(&mut center_source_rows, 1)?;
                crate::data::source::reserve_source(&mut center_values, 1)?;
                center_first_rows.push(row);
                center_source_rows.push(vec![row]);
                center_values.push(mv);
            }
        }

        let center_cat = category.select_positions(&center_first_rows)?;
        let center_keys = GroupKeys::new(vec![dim], vec![center_cat])?;
        let center_median = median.select(&center_first_rows)?;

        Self::build_validated(
            center_keys,
            center_median,
            layer_keys,
            levels,
            lower,
            upper,
            Some(Arc::from(center_source_rows)),
            Some(median),
        )
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn build_validated(
        center_keys: GroupKeys,
        median: NumericValues,
        layer_keys: GroupKeys,
        levels: Vec<LetterLevel>,
        lower: NumericValues,
        upper: NumericValues,
        flat_center_rows: Option<Arc<[Vec<usize>]>>,
        flat_median: Option<NumericValues>,
    ) -> Result<Self> {
        let s = center_keys.len();
        if s == 0 {
            return Err(Error::Data(
                "letter values require at least one center group".into(),
            ));
        }
        if median.len() != s {
            return Err(Error::Data(
                format!(
                    "letter values: median length ({}) differs from center groups ({s})",
                    median.len()
                )
                .into(),
            ));
        }
        let l = layer_keys.len();
        if l == 0 {
            return Err(Error::Data(
                "letter values require at least one layer".into(),
            ));
        }
        if levels.len() != l || lower.len() != l || upper.len() != l {
            return Err(Error::Data(
                format!(
                    "letter values: layer lengths must match ({l}): levels={}, lower={}, upper={}",
                    levels.len(),
                    lower.len(),
                    upper.len()
                )
                .into(),
            ));
        }
        check_compatible_group_dimensions(
            center_keys.dimensions(),
            layer_keys.dimensions(),
            "letter values layers",
        )?;

        // Align all value columns into a common authored unit for validation while
        // preserving the original unmodified NumericValues columns and their units.
        let base_unit = [median.get_unit(), lower.get_unit(), upper.get_unit()]
            .into_iter()
            .flatten()
            .next();
        let med_conv = common_unit_converter(base_unit, &median, "letter values median")?;
        let lo_conv = common_unit_converter(base_unit, &lower, "letter values lower")?;
        let hi_conv = common_unit_converter(base_unit, &upper, "letter values upper")?;

        let mut center_map: HashMap<GroupKey, (usize, f64)> = HashMap::new();
        let mut center_medians_common: Vec<f64> = Vec::new();
        crate::data::source::reserve_source(&mut center_medians_common, s)?;
        for row in 0..s {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let mv_raw = median.get(row).flatten().ok_or_else(|| {
                Error::Data(format!("letter values: missing median at center row {row}").into())
            })?;
            if !mv_raw.is_finite() {
                return Err(Error::Data(
                    format!("letter values: non-finite median {mv_raw} at center row {row}").into(),
                ));
            }
            let mv = convert_opt(med_conv.as_ref(), mv_raw)?;
            if !mv.is_finite() {
                return Err(Error::Data(
                    format!(
                        "letter values: converted median {mv} is non-finite at center row {row}"
                    )
                    .into(),
                ));
            }
            if center_map
                .insert(center_keys.keys()[row].clone(), (row, mv))
                .is_some()
            {
                return Err(Error::Data(
                    format!("letter values: duplicate center group key at row {row}").into(),
                ));
            }
            center_medians_common.push(mv);
        }

        let mut per_center_layers: Vec<Vec<(usize, &LetterLevel, f64, f64)>> = Vec::new();
        crate::data::source::reserve_source(&mut per_center_layers, s)?;
        for _ in 0..s {
            per_center_layers.push(Vec::new());
        }
        let mut seen_layer_keys: HashSet<(usize, RawKey)> = HashSet::new();
        let mut seen_prob_pairs: HashSet<(usize, u64, u64)> = HashSet::new();

        for (row, lv) in levels.iter().enumerate() {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let gk = &layer_keys.keys()[row];
            let Some(&(c_idx, _)) = center_map.get(gk) else {
                return Err(Error::Data(
                    format!("letter values: layer at row {row} references unknown center group")
                        .into(),
                ));
            };
            validate_probabilities(lv.lower_probability, lv.upper_probability)?;
            if !seen_layer_keys.insert((c_idx, lv.key.clone())) {
                return Err(Error::Data(
                    format!("letter values: duplicate layer key in group at layer row {row}")
                        .into(),
                ));
            }
            if !seen_prob_pairs.insert((
                c_idx,
                lv.lower_probability.to_bits(),
                lv.upper_probability.to_bits(),
            )) {
                return Err(Error::Data(
                    format!(
                        "letter values: duplicate probability pair ({}, {}) in group at layer row {row}",
                        lv.lower_probability, lv.upper_probability
                    )
                    .into(),
                ));
            }
            let lo_raw = lower.get(row).flatten().ok_or_else(|| {
                Error::Data(format!("letter values: missing lower endpoint at row {row}").into())
            })?;
            let hi_raw = upper.get(row).flatten().ok_or_else(|| {
                Error::Data(format!("letter values: missing upper endpoint at row {row}").into())
            })?;
            if !lo_raw.is_finite() || !hi_raw.is_finite() {
                return Err(Error::Data(
                    format!(
                        "letter values: non-finite endpoints ({lo_raw}, {hi_raw}) at layer row {row}"
                    )
                    .into(),
                ));
            }
            let lo = convert_opt(lo_conv.as_ref(), lo_raw)?;
            let hi = convert_opt(hi_conv.as_ref(), hi_raw)?;
            if !lo.is_finite() || !hi.is_finite() {
                return Err(Error::Data(
                    format!(
                        "letter values: converted endpoints ({lo}, {hi}) are non-finite at layer row {row}"
                    )
                    .into(),
                ));
            }
            if lo > hi {
                return Err(Error::Data(
                    format!("letter values: inverted endpoints ({lo}, {hi}) at layer row {row}")
                        .into(),
                ));
            }
            crate::data::source::reserve_source(&mut per_center_layers[c_idx], 1)?;
            per_center_layers[c_idx].push((row, lv, lo, hi));
        }

        // Validate that every center has at least one layer, layers within each group are nested,
        // and the median lies inside every layer enclosing probability 0.5 (all in common units).
        for (c_idx, group_layers) in per_center_layers.iter_mut().enumerate() {
            if c_idx % 256 == 0 {
                crate::operation::checkpoint()?;
            }
            if group_layers.is_empty() {
                return Err(Error::Data(
                    format!("letter values: center group at row {c_idx} has no layers").into(),
                ));
            }
            crate::data::source::sort_source_by(group_layers, |a, b| {
                a.1.mass()
                    .total_cmp(&b.1.mass())
                    .then_with(|| b.1.lower_probability.total_cmp(&a.1.lower_probability))
                    .then_with(|| a.1.upper_probability.total_cmp(&b.1.upper_probability))
            })?;
            let med = center_medians_common[c_idx];
            for pair in group_layers.windows(2) {
                let (r_in, lv_in, inner_lo, inner_hi) = pair[0];
                let (r_out, lv_out, outer_lo, outer_hi) = pair[1];
                if lv_out.lower_probability > lv_in.lower_probability
                    || lv_out.upper_probability < lv_in.upper_probability
                {
                    return Err(Error::Data(
                        format!(
                            "letter values: crossing probability intervals ({}, {}) at row {r_in} \
                             and ({}, {}) at row {r_out}",
                            lv_in.lower_probability,
                            lv_in.upper_probability,
                            lv_out.lower_probability,
                            lv_out.upper_probability
                        )
                        .into(),
                    ));
                }
                if outer_lo > inner_lo || outer_hi < inner_hi {
                    return Err(Error::Data(
                        format!(
                            "letter values: crossing layer endpoints [{inner_lo}, {inner_hi}] (row {r_in}) \
                             and [{outer_lo}, {outer_hi}] (row {r_out})"
                        )
                        .into(),
                    ));
                }
            }
            for &(row, lv, lo, hi) in group_layers.iter() {
                if lv.lower_probability <= 0.5
                    && 0.5 <= lv.upper_probability
                    && (med < lo || med > hi)
                {
                    return Err(Error::Data(
                        format!(
                            "letter values: median {med} falls outside enclosing layer [{lo}, {hi}] at row {row}"
                        )
                        .into(),
                    ));
                }
            }
        }

        let centers = LetterValueCenters {
            groups: center_keys,
            median,
        };
        let layers = LetterValueLayers {
            groups: layer_keys,
            levels: Arc::from(levels),
            lower,
            upper,
        };
        Ok(Self(crate::data::source::source_arc(LetterValuesData {
            centers,
            layers,
            outliers: None,
            flat_center_rows,
            flat_median,
            domains: ResultDomains::default(),
        })?))
    }

    /// Attach or replace independent outlier observations keyed to center groups.
    pub fn outliers(&self, groups: GroupKeys, values: NumericValues) -> Result<Self> {
        self.outliers_with_source_rows(groups, values, None)
    }

    /// Attach or replace independent outlier observations with optional explicit source row IDs.
    pub fn outliers_with_source_rows(
        &self,
        groups: GroupKeys,
        values: NumericValues,
        source_rows: Option<SourceRows>,
    ) -> Result<Self> {
        let obs = GroupedObservations::new(groups, values, source_rows)?;
        check_compatible_group_dimensions(
            self.0.centers.groups.dimensions(),
            obs.groups().dimensions(),
            "letter values outliers",
        )?;
        let base_unit = [
            self.0.centers.median.get_unit(),
            self.0.layers.lower.get_unit(),
            self.0.layers.upper.get_unit(),
        ]
        .into_iter()
        .flatten()
        .next();
        let _ = common_unit_converter(base_unit, obs.values(), "letter values outliers")?;
        let known: HashSet<&GroupKey> = self.0.centers.groups.keys().iter().collect();
        for (idx, key) in obs.groups().keys().iter().enumerate() {
            if idx % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            if !known.contains(key) {
                return Err(Error::Data(
                    format!(
                        "letter values outliers: outlier at row {idx} references unknown center group"
                    )
                    .into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(LetterValuesData {
            centers: self.0.centers.clone(),
            layers: self.0.layers.clone(),
            outliers: Some(obs),
            flat_center_rows: self.0.flat_center_rows.clone(),
            flat_median: self.0.flat_median.clone(),
            domains: ResultDomains::default(),
        })?))
    }

    pub(crate) fn flat_center_rows(&self) -> Option<&[Vec<usize>]> {
        self.0.flat_center_rows.as_deref()
    }

    pub(crate) fn flat_median(&self) -> Option<&NumericValues> {
        self.0.flat_median.as_ref()
    }

    /// Borrow the group-level median centers.
    #[must_use]
    pub fn get_centers(&self) -> &LetterValueCenters {
        &self.0.centers
    }

    /// Borrow the nested quantile layers.
    #[must_use]
    pub fn get_layers(&self) -> &LetterValueLayers {
        &self.0.layers
    }

    /// Borrow optional independent outlier observations.
    #[must_use]
    pub fn get_outliers(&self) -> Option<&GroupedObservations> {
        self.0.outliers.as_ref()
    }

    /// Actual center, layer, and optional outlier result domains.
    #[must_use]
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }

    /// Read an original relation from a specified result domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }

    /// Read a member when there is one actual domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_result(
        owner: &ElementRef,
        centers: LetterValueCenters,
        layers: LetterValueLayers,
        center_members: Vec<Option<SourceMembers>>,
        layer_members: Vec<Option<SourceMembers>>,
        outliers: Option<GroupedObservations>,
    ) -> Result<Self> {
        let mut center_components = centers.groups.components()?;
        crate::data::source::reserve_source(&mut center_components, 1)?;
        center_components.push(DataComponentInfo::scientific(
            "median",
            &DataPayload::Numeric(centers.median.clone()),
        )?);
        let center_info = DataDomainInfo::bound(
            DataDomainRef::scientific(owner, None),
            centers.len(),
            None,
            center_components,
        )
        .with_keys(&centers.groups.member_keys()?);

        let mut layer_components = layers.groups.components()?;
        crate::data::source::reserve_source(&mut layer_components, 2)?;
        layer_components.push(DataComponentInfo::scientific(
            "lower",
            &DataPayload::Numeric(layers.lower.clone()),
        )?);
        layer_components.push(DataComponentInfo::scientific(
            "upper",
            &DataPayload::Numeric(layers.upper.clone()),
        )?);
        let mut layer_member_keys = Vec::new();
        crate::data::source::reserve_source(&mut layer_member_keys, layers.len())?;
        for (gk, lv) in layers.groups.keys().iter().zip(layers.levels.iter()) {
            let mut parts: Vec<RawKey> = gk.keys().to_vec();
            parts.push(lv.key().clone());
            layer_member_keys.push(RawKey::Tuple(parts));
        }
        let layer_key_values = RawKeyValues::new("layer", layer_member_keys)?;
        let layer_info = DataDomainInfo::bound(
            DataDomainRef::scientific(owner, None),
            layers.len(),
            None,
            layer_components,
        )
        .with_keys(&layer_key_values);

        let mut domains = ResultDomains::default();
        domains.push_info(center_info, center_members)?;
        domains.push_info(layer_info, layer_members)?;
        if let Some(outliers) = &outliers {
            domains.extend(outliers.result_domains())?;
        }
        Ok(Self(crate::data::source::source_arc(LetterValuesData {
            centers,
            layers,
            outliers,
            flat_center_rows: None,
            flat_median: None,
            domains,
        })?))
    }
}
