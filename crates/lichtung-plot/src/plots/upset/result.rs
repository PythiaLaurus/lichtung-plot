//! Same-operation UpSet scientific result readback (`UpsetResult`).

use std::{collections::HashMap, sync::Arc};

use crate::{
    builder::PlotDescription,
    data::{
        set_membership::{
            bigint_to_exact, format_key_tuple, format_raw_key, EvaluatedSetMembership,
            IntersectionMode, IntersectionSort, SetMembership, SetMembershipKind, SetQuantity,
        },
        DataRole, ExactInteger, IntegerValues, RawKey, RawKeyValues, SourceMembers,
    },
    elements::ElementRef,
    units::Unit,
    BooleanValues, Error, NumericValues, Result,
};

/// Same-operation scientific result of a prepared UpSet plot.
///
/// Separates full dataset set totals, union, and population from display-filtered
/// intersections (`displayed`), preserves exact arbitrary-precision integer counts
/// without passing through floating point, and keeps original member relations.
#[derive(Debug, Clone)]
pub struct UpsetResult(Arc<UpsetResultInner>);

#[derive(Debug)]
struct UpsetResultInner {
    set_keys: RawKeyValues,
    intersection_keys: Arc<[Arc<[RawKey]>]>,
    intersection_counts: Option<IntegerValues>,
    intersection_mass: Option<NumericValues>,
    set_counts: Option<IntegerValues>,
    set_mass: Option<NumericValues>,
    population_count: Option<ExactInteger>,
    population_mass: Option<f64>,
    union_count: Option<ExactInteger>,
    union_mass: Option<f64>,
    outside_count: Option<ExactInteger>,
    outside_mass: Option<f64>,
    member_counts: Option<IntegerValues>,
    displayed: BooleanValues,
    members: Arc<[Option<SourceMembers>]>,
    set_members: Arc<[Option<SourceMembers>]>,
    omitted_members: Option<SourceMembers>,
    omitted_count: usize,
    intersection_mode: IntersectionMode,
    sort_by: IntersectionSort,
    mass_unit: Option<Unit>,
}

impl UpsetResult {
    #[expect(
        clippy::too_many_lines,
        reason = "constructs all exact count/mass fields and source-member relations in one pass"
    )]
    pub(crate) fn build(
        chart: &PlotDescription,
        owner: &ElementRef,
        membership: &SetMembership,
        evaluated: &EvaluatedSetMembership,
    ) -> Result<Self> {
        let originals = chart.primary_layer_data(&owner.declaration());
        let membership_value = originals
            .iter()
            .find(|value| value.info().role() == Some(DataRole::SetMembership));
        let weights_value = originals
            .iter()
            .find(|value| value.info().role() == Some(DataRole::Weights));

        let obs_sources: Vec<&crate::data::DataValue> = match (membership_value, weights_value) {
            (Some(m), Some(w)) => vec![m, w],
            (Some(m), None) => vec![m],
            _ => Vec::new(),
        };

        let set_keys = membership.set_keys().clone();
        let algebra = &evaluated.algebra;
        let m = evaluated.intersections.len();

        let intersection_keys: Arc<[Arc<[RawKey]>]> = evaluated
            .intersections
            .iter()
            .map(|item| Arc::clone(&item.keys))
            .collect::<Vec<_>>()
            .into();

        let displayed = BooleanValues::new(
            "displayed",
            evaluated.intersections.iter().map(|item| item.displayed),
        );

        let (
            intersection_counts,
            intersection_mass,
            set_counts,
            set_mass,
            population_count,
            population_mass,
            union_count,
            union_mass,
            outside_count,
            outside_mass,
        ) = if algebra.is_mass {
            let mut inter_vals = Vec::with_capacity(m);
            for item in &evaluated.intersections {
                let SetQuantity::Mass(v) = item.quantity else {
                    unreachable!("mass mode")
                };
                inter_vals.push(v);
            }
            let mut inter_mass = NumericValues::new("intersection_mass", inter_vals);
            if let Some(unit) = &algebra.mass_unit {
                inter_mass = inter_mass.unit(unit.clone())?;
            }
            let mut s_vals = Vec::with_capacity(algebra.set_count);
            for qty in &algebra.set_totals {
                let SetQuantity::Mass(v) = *qty else {
                    unreachable!("mass mode")
                };
                s_vals.push(v);
            }
            let mut s_mass = NumericValues::new("set_mass", s_vals);
            if let Some(unit) = &algebra.mass_unit {
                s_mass = s_mass.unit(unit.clone())?;
            }
            let pop = algebra.population.as_ref().map(|q| match *q {
                SetQuantity::Mass(v) => v,
                SetQuantity::Count(_) => unreachable!("mass mode"),
            });
            let union = match algebra.union {
                SetQuantity::Mass(v) => Some(v),
                SetQuantity::Count(_) => unreachable!("mass mode"),
            };
            let outside = algebra.outside.as_ref().map(|q| match *q {
                SetQuantity::Mass(v) => v,
                SetQuantity::Count(_) => unreachable!("mass mode"),
            });
            (
                None,
                Some(inter_mass),
                None,
                Some(s_mass),
                None,
                pop,
                None,
                union,
                None,
                outside,
            )
        } else {
            let mut inter_vals = Vec::with_capacity(m);
            for item in &evaluated.intersections {
                let SetQuantity::Count(c) = &item.quantity else {
                    unreachable!("count mode")
                };
                inter_vals.push(bigint_to_exact(c)?);
            }
            let inter_counts = IntegerValues::new("intersection_counts", inter_vals)?;
            let mut s_vals = Vec::with_capacity(algebra.set_count);
            for qty in &algebra.set_totals {
                let SetQuantity::Count(c) = qty else {
                    unreachable!("count mode")
                };
                s_vals.push(bigint_to_exact(c)?);
            }
            let s_counts = IntegerValues::new("set_counts", s_vals)?;
            let pop = algebra
                .population
                .as_ref()
                .map(|q| match q {
                    SetQuantity::Count(c) => bigint_to_exact(c),
                    SetQuantity::Mass(_) => unreachable!("count mode"),
                })
                .transpose()?;
            let union = match &algebra.union {
                SetQuantity::Count(c) => Some(bigint_to_exact(c)?),
                SetQuantity::Mass(_) => unreachable!("count mode"),
            };
            let outside = algebra
                .outside
                .as_ref()
                .map(|q| match q {
                    SetQuantity::Count(c) => bigint_to_exact(c),
                    SetQuantity::Mass(_) => unreachable!("count mode"),
                })
                .transpose()?;
            (
                Some(inter_counts),
                None,
                Some(s_counts),
                None,
                pop,
                None,
                union,
                None,
                outside,
                None,
            )
        };

        let member_counts = if algebra.has_individuals {
            let counts: Vec<ExactInteger> = evaluated
                .intersections
                .iter()
                .map(|item| ExactInteger::from(item.member_rows.as_ref().map_or(0usize, Vec::len)))
                .collect();
            Some(IntegerValues::new("member_counts", counts)?)
        } else {
            None
        };

        // Build exact SourceMembers per intersection and per set.
        let mut members_vec: Vec<Option<SourceMembers>> = Vec::with_capacity(m);
        for item in &evaluated.intersections {
            crate::operation::check()?;
            if let Some(rows) = &item.member_rows {
                if obs_sources.is_empty() {
                    members_vec.push(None);
                } else {
                    let sm = build_indicator_members(
                        membership,
                        &obs_sources,
                        chart.payload.source_rows.as_ref(),
                        rows,
                    )?;
                    members_vec.push(Some(sm));
                }
            } else if let Some(entry_idx) = item.supplied_entry {
                if let Some(mv) = membership_value {
                    let sm = build_supplied_entry_members(
                        mv,
                        chart.payload.source_rows.as_ref(),
                        entry_idx,
                    );
                    members_vec.push(sm);
                } else {
                    members_vec.push(None);
                }
            } else {
                members_vec.push(None);
            }
        }

        let mut set_members_vec: Vec<Option<SourceMembers>> = Vec::with_capacity(algebra.set_count);
        if let Some(rows_per_set) = &algebra.set_member_rows {
            for rows in rows_per_set {
                crate::operation::check()?;
                if obs_sources.is_empty() {
                    set_members_vec.push(None);
                } else {
                    let sm = build_indicator_members(
                        membership,
                        &obs_sources,
                        chart.payload.source_rows.as_ref(),
                        rows,
                    )?;
                    set_members_vec.push(Some(sm));
                }
            }
        } else {
            for _ in 0..algebra.set_count {
                set_members_vec.push(None);
            }
        }

        let omitted_count = algebra.omitted_rows.len();
        let omitted_members = if algebra.has_individuals && !algebra.omitted_rows.is_empty() {
            if obs_sources.is_empty() {
                None
            } else {
                Some(build_indicator_members(
                    membership,
                    &obs_sources,
                    chart.payload.source_rows.as_ref(),
                    &algebra.omitted_rows,
                )?)
            }
        } else {
            None
        };

        Ok(Self(Arc::new(UpsetResultInner {
            set_keys,
            intersection_keys,
            intersection_counts,
            intersection_mass,
            set_counts,
            set_mass,
            population_count,
            population_mass,
            union_count,
            union_mass,
            outside_count,
            outside_mass,
            member_counts,
            displayed,
            members: members_vec.into(),
            set_members: set_members_vec.into(),
            omitted_members,
            omitted_count,
            intersection_mode: evaluated.intersection_mode,
            sort_by: evaluated.sort_by,
            mass_unit: algebra.mass_unit.clone(),
        })))
    }

    /// Ordered original set keys (`[k]`).
    #[must_use]
    pub fn set_keys(&self) -> &RawKeyValues {
        &self.0.set_keys
    }

    /// Ordered canonical intersection key tuples (`[m]`).
    #[must_use]
    pub fn intersection_keys(&self) -> &[Arc<[RawKey]>] {
        &self.0.intersection_keys
    }

    /// Exact integer intersection counts (`[m]`) in count mode; `None` in mass/weighted mode.
    #[must_use]
    pub fn intersection_counts(&self) -> Option<&IntegerValues> {
        self.0.intersection_counts.as_ref()
    }

    /// Nonnegative intersection masses (`[m]`, preserving unit) in mass/weighted mode; `None` in count mode.
    #[must_use]
    pub fn intersection_mass(&self) -> Option<&NumericValues> {
        self.0.intersection_mass.as_ref()
    }

    /// Full marginal set counts (`[k]`, independent of display filtering) in count mode.
    #[must_use]
    pub fn set_counts(&self) -> Option<&IntegerValues> {
        self.0.set_counts.as_ref()
    }

    /// Full marginal set masses (`[k]`, independent of display filtering) in mass/weighted mode.
    #[must_use]
    pub fn set_mass(&self) -> Option<&NumericValues> {
        self.0.set_mass.as_ref()
    }

    /// Full population count when known (always known for indicators/exclusive; known for inclusive iff `()` was supplied).
    #[must_use]
    pub fn population_count(&self) -> Option<&ExactInteger> {
        self.0.population_count.as_ref()
    }

    /// Full population mass when known in mass/weighted mode.
    #[must_use]
    pub fn population_mass(&self) -> Option<f64> {
        self.0.population_mass
    }

    /// Exact union count (sum of all non-empty exclusive regions) in count mode.
    #[must_use]
    pub fn union_count(&self) -> Option<&ExactInteger> {
        self.0.union_count.as_ref()
    }

    /// Union mass (sum of all non-empty exclusive regions) in mass/weighted mode.
    #[must_use]
    pub fn union_mass(&self) -> Option<f64> {
        self.0.union_mass
    }

    /// Exact outside (`()`) count when known in count mode.
    #[must_use]
    pub fn outside_count(&self) -> Option<&ExactInteger> {
        self.0.outside_count.as_ref()
    }

    /// Outside (`()`) mass when known in mass/weighted mode.
    #[must_use]
    pub fn outside_mass(&self) -> Option<f64> {
        self.0.outside_mass
    }

    /// Exact number of original individual observations per intersection (`[m]`); `None` for supplied counts/mass.
    #[must_use]
    pub fn member_counts(&self) -> Option<&IntegerValues> {
        self.0.member_counts.as_ref()
    }

    /// Whether each intersection in `intersection_keys` passed the display filters (`[m]`).
    #[must_use]
    pub fn displayed(&self) -> &BooleanValues {
        &self.0.displayed
    }

    /// Per-intersection source-member relations (`[m]`), referencing original sources without duplicating columns.
    #[must_use]
    pub fn members(&self) -> &[Option<SourceMembers>] {
        &self.0.members
    }

    /// Look up the source-member relation for a canonical (or unordered) set-key combination.
    pub fn members_for(&self, keys: &[RawKey]) -> Result<Option<&SourceMembers>> {
        let mut index_by_key = HashMap::with_capacity(self.0.set_keys.len());
        for (i, k) in self.0.set_keys.iter().enumerate() {
            if let Some(k) = k {
                index_by_key.insert(k, i);
            }
        }
        let mut indices = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(&idx) = index_by_key.get(key) else {
                return Err(Error::Data(
                    format!(
                        "upset_result.members_for: unknown set key {}",
                        format_raw_key(key)
                    )
                    .into(),
                ));
            };
            indices.push(idx);
        }
        indices.sort_unstable();
        if indices.windows(2).any(|w| w[0] == w[1]) {
            return Err(Error::Data(
                format!(
                    "upset_result.members_for: duplicate set key in {}",
                    format_key_tuple(keys)
                )
                .into(),
            ));
        }
        let canonical: Vec<RawKey> = indices
            .iter()
            .map(|&idx| self.0.set_keys.get(idx).flatten().expect("set key").clone())
            .collect();
        let pos = self
            .0
            .intersection_keys
            .iter()
            .position(|entry| entry.as_ref() == canonical.as_slice())
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "upset_result.members_for: intersection {} is not present in this result",
                        format_key_tuple(&canonical)
                    )
                    .into(),
                )
            })?;
        Ok(self.0.members[pos].as_ref())
    }

    /// Per-set source-member relations (`[k]`, only present for indicator observations).
    #[must_use]
    pub fn set_members(&self) -> &[Option<SourceMembers>] {
        &self.0.set_members
    }

    /// Original source-member relations for rows omitted under `missing="omit_null"`.
    #[must_use]
    pub fn omitted_members(&self) -> Option<&SourceMembers> {
        self.0.omitted_members.as_ref()
    }

    /// Number of original observation rows omitted under `missing="omit_null"`.
    #[must_use]
    pub fn omitted_count(&self) -> usize {
        self.0.omitted_count
    }

    /// Active intersection aggregation mode (`Exclusive` or `Inclusive`).
    #[must_use]
    pub fn intersection_mode(&self) -> IntersectionMode {
        self.0.intersection_mode
    }

    /// Active intersection sort order.
    #[must_use]
    pub fn sort_by(&self) -> IntersectionSort {
        self.0.sort_by
    }

    /// Physical unit of mass values when present (from weighted indicators or unit-bearing mass).
    #[must_use]
    pub fn mass_unit(&self) -> Option<&Unit> {
        self.0.mass_unit.as_ref()
    }
}

fn build_indicator_members(
    membership: &SetMembership,
    obs_sources: &[&crate::data::DataValue],
    _source_rows: Option<&crate::data::SourceRows>,
    rows: &[usize],
) -> Result<SourceMembers> {
    if let Some(mval) = obs_sources.first() {
        let domains = mval.info().domains();
        if let Some(ind_domain) = domains.get(1) {
            if ind_domain.shape().len() == 1 {
                let mut domain_refs: Vec<&crate::data::DataDomainInfo> = vec![ind_domain];
                if let Some(wval) = obs_sources.get(1) {
                    if let Some(wdom) = wval.info().domains().first() {
                        domain_refs.push(wdom);
                    }
                }
                return SourceMembers::from_domains(&domain_refs, rows.iter().copied());
            }
            // Rectangular [n, k] indicator array: address row `r`, col 0 in the indicator domain.
            let mut result = SourceMembers::from_addresses(
                ind_domain,
                rows.iter()
                    .map(|&r| crate::data::MemberAddress::Index(vec![r, 0])),
            )?;
            if let Some(wval) = obs_sources.get(1) {
                if let Some(wdom) = wval.info().domains().first() {
                    let w_members = SourceMembers::from_domains(&[wdom], rows.iter().copied())?;
                    if let Some(merged) =
                        SourceMembers::concatenate(&[Some(result.clone()), Some(w_members)])?
                    {
                        result = merged;
                    }
                }
            }
            return Ok(result);
        }
    }
    if membership.kind() == SetMembershipKind::Indicators {
        return Ok(SourceMembers::empty());
    }
    Ok(SourceMembers::empty())
}

fn build_supplied_entry_members(
    membership_value: &crate::data::DataValue,
    _source_rows: Option<&crate::data::SourceRows>,
    entry_idx: usize,
) -> Option<SourceMembers> {
    let domains = membership_value.info().domains();
    if let Some(entries_domain) = domains.get(1) {
        if let Ok(found) = membership_value.members_in(
            entries_domain.reference(),
            crate::data::MemberAddress::Slot(entry_idx),
        ) {
            return found;
        }
    }
    None
}
