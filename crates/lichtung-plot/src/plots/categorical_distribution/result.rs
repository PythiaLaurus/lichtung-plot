//! Actual groups, summaries and observations shared by categorical distributions.

use std::sync::Arc;

use crate::plots::distribution_sample::{DistributionObservation, DistributionSample};
use crate::{
    builder::PlotDescription,
    data::{
        AxisValues, Bounds, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload,
        DataRole, GroupDimension, GroupDimensionRef, GroupKeys, GroupedObservations, MemberAddress,
        RawKey, SourceMembers, SourceRows,
    },
    elements::ElementRef,
    stats::results::ResultDomains,
    NumericValues, Result,
};

pub(crate) fn keys_for_slots(chart: &PlotDescription, slots: &[usize]) -> Result<GroupKeys> {
    let is_x = !(chart.kind() == crate::plots::PlotKind::Ridgeline
        || (chart.kind() == crate::plots::PlotKind::Violin
            && chart.violin_orientation() == crate::coordinates::Orientation::Horizontal));
    let category = chart
        .automatic_axis_category_values(chart.kind(), is_x)
        .expect("actual distribution category");
    let dimension = category
        .field_key()
        .cloned()
        .unwrap_or_else(|| RawKey::from(category.original_name()));
    let mut dimensions = vec![GroupDimensionRef::Named(dimension)];
    let (position, _) = chart.input_ref().positions().expect("sampled distribution");
    let mut columns = vec![position.values().select_positions(slots)?];
    if let Some(series) = chart.legend_group_values() {
        dimensions.push(GroupDimension::Series.into());
        columns.push(AxisValues::Category(series.select(slots)?));
    }
    if let Some(facet) = chart.facet_spec() {
        for (dimension, field) in [
            (
                GroupDimensionRef::Role(GroupDimension::FacetRow),
                facet.row_values(),
            ),
            (
                GroupDimensionRef::Role(GroupDimension::FacetColumn),
                facet.column_values(),
            ),
        ] {
            if let Some(field) = field {
                dimensions.push(dimension);
                columns.push(AxisValues::Category(field.select(slots)?));
            }
        }
        if let Some(field) = facet.wrap_values() {
            dimensions.push(GroupDimension::FacetColumn.into());
            columns.push(AxisValues::Category(field.select(slots)?));
        }
    }
    GroupKeys::new(dimensions, columns)
}

pub(crate) struct SampleValues {
    pub(crate) values: NumericValues,
    sources: crate::input::samples::SampleSources,
}

pub(crate) fn sample_value(chart: &PlotDescription, owner: &ElementRef) -> Result<SampleValues> {
    let inputs = chart.primary_layer_data(&owner.declaration());
    let values = match chart.input_ref() {
        crate::input::PlotInput::Boxplot {
            value,
            sets: Some(_),
            ..
        }
        | crate::input::PlotInput::Violin {
            value,
            sets: Some(_),
            ..
        } => value.clone(),
        _ => crate::data::select_value(&inputs, DataRole::Value.into())?
            .numeric()?
            .clone(),
    };
    Ok(SampleValues {
        values,
        sources: crate::input::samples::SampleSources::new(&inputs, &[DataRole::Value])?,
    })
}

pub(crate) fn group_slots(sample: &DistributionSample) -> Result<Vec<usize>> {
    crate::data::source::collect_source(sample.groups.iter().map(|group| {
        Ok(group
            .observations
            .first()
            .expect("actual observation group")
            .alpha
            .slot)
    }))
}

pub(crate) fn group_members(
    sample: &DistributionSample,
    values: &SampleValues,
) -> Result<Vec<Option<SourceMembers>>> {
    crate::data::source::collect_source(sample.groups.iter().map(|group| {
        Ok(Some(
            values.sources.members(
                group
                    .observations
                    .iter()
                    .map(|observation| observation.alpha.slot),
            )?,
        ))
    }))
}

pub(crate) fn observations<'a>(
    chart: &PlotDescription,
    owner: &ElementRef,
    input: &SampleValues,
    unit: Option<&crate::units::Unit>,
    observations: impl Iterator<Item = &'a DistributionObservation>,
) -> Result<GroupedObservations> {
    let observations = crate::data::source::collect_source(observations.map(Ok))?;
    let slots = crate::data::source::collect_source(
        observations
            .iter()
            .map(|observation| Ok(observation.alpha.slot)),
    )?;
    let groups = keys_for_slots(chart, &slots)?;
    let mut values = input.values.select(&slots)?;
    if let Some(unit) = unit {
        values = values.measured_result(
            observations.iter().map(|observation| observation.value),
            unit,
        )?;
    }
    let members = crate::data::source::collect_source(
        slots
            .iter()
            .map(|&slot| Ok(Some(input.sources.members([slot])?))),
    )?;
    let source_rows = chart
        .source_row_map()
        .map(|rows| {
            SourceRows::new(
                slots
                    .iter()
                    .map(|&slot| rows.get(slot).expect("actual observation ID")),
            )
        })
        .transpose()?;
    GroupedObservations::from_result(owner, groups, values, source_rows, members)
}

/// Actual box summaries, in their original group identities.
#[derive(Debug, Clone)]
pub struct BoxSummary(Arc<BoxData>);

#[derive(Debug)]
struct BoxData {
    groups: GroupKeys,
    q1: NumericValues,
    median: NumericValues,
    q3: NumericValues,
    low: NumericValues,
    high: NumericValues,
    means: Option<NumericValues>,
    notches: Option<Bounds>,
    fences: Option<Bounds>,
    outliers: Option<GroupedObservations>,
    far_outliers: Option<GroupedObservations>,
    domains: ResultDomains,
}

pub(crate) struct BoxColumns {
    pub(crate) q1: NumericValues,
    pub(crate) median: NumericValues,
    pub(crate) q3: NumericValues,
    pub(crate) low: NumericValues,
    pub(crate) high: NumericValues,
    pub(crate) means: Option<NumericValues>,
    pub(crate) notches: Option<Bounds>,
    pub(crate) fences: Option<Bounds>,
}

impl BoxColumns {
    pub(crate) fn measured(mut self, unit: Option<&crate::units::Unit>) -> crate::Result<Self> {
        if let Some(unit) = unit {
            self.q1 = self.q1.unit(unit)?;
            self.median = self.median.unit(unit)?;
            self.q3 = self.q3.unit(unit)?;
            self.low = self.low.unit(unit)?;
            self.high = self.high.unit(unit)?;
            if let Some(means) = self.means {
                self.means = Some(means.unit(unit)?);
            }
            if let Some(notches) = self.notches {
                self.notches = Some(Bounds::new(
                    notches.lower.unit(unit)?,
                    notches.upper.unit(unit)?,
                ));
            }
            if let Some(fences) = self.fences {
                self.fences = Some(Bounds::new(
                    fences.lower.unit(unit)?,
                    fences.upper.unit(unit)?,
                ));
            }
        }
        Ok(self)
    }
}

fn affine_unit_converter(
    base: Option<&crate::units::Unit>,
    col: &NumericValues,
) -> Result<Option<crate::units::Converter>> {
    if let (Some(base), Some(u)) = (base, col.get_unit()) {
        if !u.same_representation(base) {
            return u.converter_to(base).map(Some);
        }
    }
    Ok(None)
}

fn convert_opt(conv: Option<&crate::units::Converter>, value: f64) -> Result<f64> {
    match conv {
        Some(c) => c.convert(value),
        None => Ok(value),
    }
}

/// Validate that auxiliary observation group dimensions match the summary group dimensions.
///
/// Dimension 0 (primary category/position) allows distinct column names (e.g., `"arm"` vs
/// `"category"` across adapters), while non-position roles and every extra dimension `1..`
/// must match the exact [`GroupDimensionRef`] role/identity so `Series` and `FacetColumn`
/// can never be silently confused.
pub(crate) fn check_compatible_group_dimensions(
    summary_dims: &[GroupDimensionRef],
    aux_dims: &[GroupDimensionRef],
    context: &str,
) -> Result<()> {
    if summary_dims.len() != aux_dims.len() {
        return Err(crate::Error::Data(
            format!(
                "{context}: group dimension count ({}) differs from summary ({})",
                aux_dims.len(),
                summary_dims.len()
            )
            .into(),
        ));
    }
    if let (Some(s0), Some(a0)) = (summary_dims.first(), aux_dims.first()) {
        let both_named = matches!(
            (s0, a0),
            (GroupDimensionRef::Named(_), GroupDimensionRef::Named(_))
        );
        if !both_named && s0 != a0 {
            return Err(crate::Error::Data(
                format!(
                    "{context}: primary dimension {a0:?} does not match summary dimension {s0:?}"
                )
                .into(),
            ));
        }
    }
    for (idx, (sd, ad)) in summary_dims.iter().zip(aux_dims.iter()).enumerate().skip(1) {
        if sd != ad {
            return Err(crate::Error::Data(
                format!(
                    "{context}: dimension {idx} ({ad:?}) does not match summary dimension {sd:?}"
                )
                .into(),
            ));
        }
    }
    Ok(())
}

impl BoxSummary {
    fn common_unit(&self) -> Option<&crate::units::Unit> {
        [
            &self.0.q1,
            &self.0.median,
            &self.0.q3,
            &self.0.low,
            &self.0.high,
        ]
        .into_iter()
        .find_map(NumericValues::get_unit)
    }

    /// Construct caller-supplied box summaries keyed by one category/position column.
    pub fn new(
        category: impl Into<AxisValues>,
        q1: NumericValues,
        median: NumericValues,
        q3: NumericValues,
        low: NumericValues,
        high: NumericValues,
    ) -> Result<Self> {
        let category = category.into();
        let dim = GroupDimensionRef::Named(RawKey::from(category.name()));
        let groups = GroupKeys::new(vec![dim], vec![category])?;
        Self::from_groups(groups, q1, median, q3, low, high)
    }

    /// Construct caller-supplied box summaries keyed by arbitrary group dimensions.
    pub fn from_groups(
        groups: GroupKeys,
        q1: NumericValues,
        median: NumericValues,
        q3: NumericValues,
        low: NumericValues,
        high: NumericValues,
    ) -> Result<Self> {
        let n = groups.len();
        if n == 0 {
            return Err(crate::Error::Data(
                "box summary requires at least one group".into(),
            ));
        }
        for (name, col) in [
            ("q1", &q1),
            ("median", &median),
            ("q3", &q3),
            ("low", &low),
            ("high", &high),
        ] {
            if col.len() != n {
                return Err(crate::Error::Data(
                    format!(
                        "box summary: {name} length ({}) differs from groups length ({n})",
                        col.len()
                    )
                    .into(),
                ));
            }
        }
        let base_unit = [&q1, &median, &q3, &low, &high]
            .into_iter()
            .find_map(NumericValues::get_unit);
        let q1_conv = affine_unit_converter(base_unit, &q1)?;
        let med_conv = affine_unit_converter(base_unit, &median)?;
        let q3_conv = affine_unit_converter(base_unit, &q3)?;
        let lo_conv = affine_unit_converter(base_unit, &low)?;
        let hi_conv = affine_unit_converter(base_unit, &high)?;

        let mut seen = std::collections::HashSet::with_capacity(n);
        for row in 0..n {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            if !seen.insert(groups.keys()[row].clone()) {
                return Err(crate::Error::Data(
                    format!("box summary: duplicate group key at row {row}").into(),
                ));
            }
            let read = |col: &NumericValues,
                        conv: Option<&crate::units::Converter>,
                        name: &str|
             -> Result<f64> {
                match col.get(row).flatten() {
                    Some(v) if v.is_finite() => convert_opt(conv, v),
                    Some(v) => Err(crate::Error::Data(
                        format!("box summary: non-finite {name} value {v} at row {row}").into(),
                    )),
                    None => Err(crate::Error::Data(
                        format!("box summary: missing {name} value at row {row}").into(),
                    )),
                }
            };
            let lo = read(&low, lo_conv.as_ref(), "low")?;
            let q1v = read(&q1, q1_conv.as_ref(), "q1")?;
            let med = read(&median, med_conv.as_ref(), "median")?;
            let q3v = read(&q3, q3_conv.as_ref(), "q3")?;
            let hi = read(&high, hi_conv.as_ref(), "high")?;
            if !(lo <= q1v && q1v <= med && med <= q3v && q3v <= hi) {
                return Err(crate::Error::Data(
                    format!(
                        "box summary: row {row} must satisfy low <= q1 <= median <= q3 <= high \
                         in common units (got {lo}, {q1v}, {med}, {q3v}, {hi})"
                    )
                    .into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups,
            q1,
            median,
            q3,
            low,
            high,
            means: None,
            notches: None,
            fences: None,
            outliers: None,
            far_outliers: None,
            domains: ResultDomains::default(),
        })?))
    }

    /// Attach or replace group means aligned to this summary's group domain.
    pub fn means(&self, means: NumericValues) -> Result<Self> {
        let n = self.0.groups.len();
        if means.len() != n {
            return Err(crate::Error::Data(
                format!(
                    "box summary means: length ({}) differs from summary groups ({n})",
                    means.len()
                )
                .into(),
            ));
        }
        let _ = affine_unit_converter(self.common_unit(), &means)?;
        for row in 0..n {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let v = means.get(row).flatten().ok_or_else(|| {
                crate::Error::Data(format!("box summary means: missing value at row {row}").into())
            })?;
            if !v.is_finite() {
                return Err(crate::Error::Data(
                    format!("box summary means: non-finite value {v} at row {row}").into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups: self.0.groups.clone(),
            q1: self.0.q1.clone(),
            median: self.0.median.clone(),
            q3: self.0.q3.clone(),
            low: self.0.low.clone(),
            high: self.0.high.clone(),
            means: Some(means),
            notches: self.0.notches.clone(),
            fences: self.0.fences.clone(),
            outliers: self.0.outliers.clone(),
            far_outliers: self.0.far_outliers.clone(),
            domains: ResultDomains::default(),
        })?))
    }

    /// Attach or replace median notch bounds aligned to this summary's group domain.
    ///
    /// Supplied notch bounds may extend beyond `[q1, q3]` and are never clamped to quartiles.
    pub fn notches(&self, lower: NumericValues, upper: NumericValues) -> Result<Self> {
        let n = self.0.groups.len();
        if lower.len() != n || upper.len() != n {
            return Err(crate::Error::Data(
                format!(
                    "box summary notches: length ({}, {}) differs from summary groups ({n})",
                    lower.len(),
                    upper.len()
                )
                .into(),
            ));
        }
        let base = self
            .common_unit()
            .or_else(|| lower.get_unit())
            .or_else(|| upper.get_unit());
        let lo_conv = affine_unit_converter(base, &lower)?;
        let hi_conv = affine_unit_converter(base, &upper)?;
        for row in 0..n {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let lo_raw = lower.get(row).flatten().ok_or_else(|| {
                crate::Error::Data(
                    format!("box summary notches: missing lower at row {row}").into(),
                )
            })?;
            let hi_raw = upper.get(row).flatten().ok_or_else(|| {
                crate::Error::Data(
                    format!("box summary notches: missing upper at row {row}").into(),
                )
            })?;
            if !lo_raw.is_finite() || !hi_raw.is_finite() {
                return Err(crate::Error::Data(
                    format!(
                        "box summary notches: non-finite bounds ({lo_raw}, {hi_raw}) at row {row}"
                    )
                    .into(),
                ));
            }
            let lo = convert_opt(lo_conv.as_ref(), lo_raw)?;
            let hi = convert_opt(hi_conv.as_ref(), hi_raw)?;
            if lo > hi {
                return Err(crate::Error::Data(
                    format!(
                        "box summary notches: invalid bounds ({lo}, {hi}) in common units at row {row}"
                    )
                    .into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups: self.0.groups.clone(),
            q1: self.0.q1.clone(),
            median: self.0.median.clone(),
            q3: self.0.q3.clone(),
            low: self.0.low.clone(),
            high: self.0.high.clone(),
            means: self.0.means.clone(),
            notches: Some(Bounds::new(lower, upper)),
            fences: self.0.fences.clone(),
            outliers: self.0.outliers.clone(),
            far_outliers: self.0.far_outliers.clone(),
            domains: ResultDomains::default(),
        })?))
    }

    /// Attach or replace theoretical fences aligned to this summary's group domain.
    pub fn fences(&self, lower: NumericValues, upper: NumericValues) -> Result<Self> {
        let n = self.0.groups.len();
        if lower.len() != n || upper.len() != n {
            return Err(crate::Error::Data(
                format!(
                    "box summary fences: length ({}, {}) differs from summary groups ({n})",
                    lower.len(),
                    upper.len()
                )
                .into(),
            ));
        }
        let base = self
            .common_unit()
            .or_else(|| lower.get_unit())
            .or_else(|| upper.get_unit());
        let lo_conv = affine_unit_converter(base, &lower)?;
        let hi_conv = affine_unit_converter(base, &upper)?;
        for row in 0..n {
            if row % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            let lo_raw = lower.get(row).flatten().ok_or_else(|| {
                crate::Error::Data(format!("box summary fences: missing lower at row {row}").into())
            })?;
            let hi_raw = upper.get(row).flatten().ok_or_else(|| {
                crate::Error::Data(format!("box summary fences: missing upper at row {row}").into())
            })?;
            if !lo_raw.is_finite() || !hi_raw.is_finite() {
                return Err(crate::Error::Data(
                    format!(
                        "box summary fences: non-finite bounds ({lo_raw}, {hi_raw}) at row {row}"
                    )
                    .into(),
                ));
            }
            let lo = convert_opt(lo_conv.as_ref(), lo_raw)?;
            let hi = convert_opt(hi_conv.as_ref(), hi_raw)?;
            if lo > hi {
                return Err(crate::Error::Data(
                    format!(
                        "box summary fences: invalid bounds ({lo}, {hi}) in common units at row {row}"
                    )
                    .into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups: self.0.groups.clone(),
            q1: self.0.q1.clone(),
            median: self.0.median.clone(),
            q3: self.0.q3.clone(),
            low: self.0.low.clone(),
            high: self.0.high.clone(),
            means: self.0.means.clone(),
            notches: self.0.notches.clone(),
            fences: Some(Bounds::new(lower, upper)),
            outliers: self.0.outliers.clone(),
            far_outliers: self.0.far_outliers.clone(),
            domains: ResultDomains::default(),
        })?))
    }

    /// Attach or replace independent outlier observations.
    pub fn outliers(&self, keys: GroupKeys, values: NumericValues) -> Result<Self> {
        self.outliers_with_source_rows(keys, values, None)
    }

    /// Attach or replace independent outlier observations with optional source row IDs.
    pub fn outliers_with_source_rows(
        &self,
        keys: GroupKeys,
        values: NumericValues,
        source_rows: Option<SourceRows>,
    ) -> Result<Self> {
        check_compatible_group_dimensions(
            self.0.groups.dimensions(),
            keys.dimensions(),
            "box summary outliers",
        )?;
        let _ = affine_unit_converter(self.common_unit(), &values)?;
        let obs = GroupedObservations::new(keys, values, source_rows)?;
        let known: std::collections::HashSet<&crate::data::GroupKey> =
            self.0.groups.keys().iter().collect();
        for (idx, key) in obs.groups().keys().iter().enumerate() {
            if idx % 1024 == 0 {
                crate::operation::checkpoint()?;
            }
            if !known.contains(key) {
                return Err(crate::Error::Data(
                    format!(
                        "box summary outliers: outlier at row {idx} references unknown summary group"
                    )
                    .into(),
                ));
            }
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups: self.0.groups.clone(),
            q1: self.0.q1.clone(),
            median: self.0.median.clone(),
            q3: self.0.q3.clone(),
            low: self.0.low.clone(),
            high: self.0.high.clone(),
            means: self.0.means.clone(),
            notches: self.0.notches.clone(),
            fences: self.0.fences.clone(),
            outliers: Some(obs),
            far_outliers: None,
            domains: ResultDomains::default(),
        })?))
    }

    /// Actual ordered scientific groups.
    pub fn groups(&self) -> &GroupKeys {
        &self.0.groups
    }
    /// Actual category position column of the summary group domain.
    pub fn category(&self) -> &AxisValues {
        &self.0.groups.columns()[0]
    }
    /// Actual lower quartiles.
    pub fn q1(&self) -> &NumericValues {
        &self.0.q1
    }
    /// Actual medians.
    pub fn median(&self) -> &NumericValues {
        &self.0.median
    }
    /// Actual upper quartiles.
    pub fn q3(&self) -> &NumericValues {
        &self.0.q3
    }
    /// Actual low whisker endpoints.
    pub fn low(&self) -> &NumericValues {
        &self.0.low
    }
    /// Actual high whisker endpoints.
    pub fn high(&self) -> &NumericValues {
        &self.0.high
    }
    /// Actual group means, when computed from samples or supplied by the caller.
    pub fn get_means(&self) -> Option<&NumericValues> {
        self.0.means.as_ref()
    }
    /// Actual median notch bounds, when computed or supplied by the caller.
    pub fn get_notches(&self) -> Option<&Bounds> {
        self.0.notches.as_ref()
    }
    /// Actual theoretical fences, when the producer computed them or the caller supplied them.
    pub fn get_fences(&self) -> Option<&Bounds> {
        self.0.fences.as_ref()
    }
    /// Actual identified outlier observations, including a known empty set.
    pub fn get_outliers(&self) -> Option<&GroupedObservations> {
        self.0.outliers.as_ref()
    }
    /// Actual far outlier observations reaching `Q1 - 3*IQR` or `Q3 + 3*IQR`, when classified.
    pub fn get_far_outliers(&self) -> Option<&GroupedObservations> {
        self.0.far_outliers.as_ref()
    }
    /// Actual summary and optional observation domains.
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
    pub(crate) fn result_domains(&self) -> &ResultDomains {
        &self.0.domains
    }

    pub(crate) fn from_result(
        owner: &ElementRef,
        groups: GroupKeys,
        fields: BoxColumns,
        members: Vec<Option<SourceMembers>>,
        outliers: Option<GroupedObservations>,
        far_outliers: Option<GroupedObservations>,
    ) -> Result<Self> {
        let mut components = groups.components()?;
        for (name, values) in [
            ("q1", &fields.q1),
            ("median", &fields.median),
            ("q3", &fields.q3),
            ("low", &fields.low),
            ("high", &fields.high),
        ] {
            crate::data::source::reserve_source(&mut components, 1)?;
            components.push(DataComponentInfo::scientific(
                name,
                &DataPayload::Numeric(values.clone()),
            )?);
        }
        if let Some(means) = &fields.means {
            crate::data::source::reserve_source(&mut components, 1)?;
            components.push(DataComponentInfo::scientific(
                "get_means",
                &DataPayload::Numeric(means.clone()),
            )?);
        }
        if let Some(notches) = &fields.notches {
            crate::data::source::reserve_source(&mut components, 2)?;
            components.push(DataComponentInfo::scientific_at(
                vec!["get_notches".into(), "lower".into()],
                &DataPayload::Numeric(notches.lower().clone()),
            )?);
            components.push(DataComponentInfo::scientific_at(
                vec!["get_notches".into(), "upper".into()],
                &DataPayload::Numeric(notches.upper().clone()),
            )?);
        }
        if let Some(fences) = &fields.fences {
            crate::data::source::reserve_source(&mut components, 2)?;
            components.push(DataComponentInfo::scientific_at(
                vec!["get_fences".into(), "lower".into()],
                &DataPayload::Numeric(fences.lower().clone()),
            )?);
            components.push(DataComponentInfo::scientific_at(
                vec!["get_fences".into(), "upper".into()],
                &DataPayload::Numeric(fences.upper().clone()),
            )?);
        }
        let mut domains = ResultDomains::default();
        let info = DataDomainInfo::bound(
            DataDomainRef::scientific(owner, None),
            groups.len(),
            None,
            components,
        )
        .with_keys(&groups.member_keys()?);
        domains.push_info(info, members)?;
        if let Some(outliers) = &outliers {
            domains.extend(outliers.result_domains())?;
        }
        Ok(Self(crate::data::source::source_arc(BoxData {
            groups,
            q1: fields.q1,
            median: fields.median,
            q3: fields.q3,
            low: fields.low,
            high: fields.high,
            means: fields.means,
            notches: fields.notches,
            fences: fields.fences,
            outliers,
            far_outliers,
            domains,
        })?))
    }
}

/// Supplied box summaries and letter-value centers must agree with the
/// authored facets before a panel selects rows from their original domain.
pub(crate) fn validate_summary_facets(
    chart: &PlotDescription,
    groups: &GroupKeys,
    family: &str,
) -> Result<()> {
    let facets = chart.facet_spec();
    for (role, field) in [
        (
            GroupDimension::FacetRow,
            facets.and_then(|f| f.row_values()),
        ),
        (
            GroupDimension::FacetColumn,
            facets.and_then(|f| f.column_values().or_else(|| f.wrap_values())),
        ),
    ] {
        let Some(index) = groups
            .dimensions()
            .iter()
            .position(|dim| *dim == GroupDimensionRef::Role(role))
        else {
            continue;
        };
        let column = &groups.columns()[index];
        if let Some(field) = field {
            if field.len() != groups.len() {
                return Err(crate::Error::Data(format!("{family} summary: plot {role:?} length ({}) differs from summary rows ({})", field.len(), groups.len()).into()));
            }
            for row in 0..groups.len() {
                crate::operation::check()?;
                if column.position_key(row) != field.key_at(row) {
                    return Err(crate::Error::Data(format!("{family} summary: {role:?} key mismatch at row {row} between summary and plot facet").into()));
                }
            }
        } else {
            let first = column.position_key(0);
            for row in 1..groups.len() {
                crate::operation::check()?;
                if column.position_key(row) != first {
                    return Err(crate::Error::Data(format!("{family} summary: carries multiple {role:?} levels without a matching plot facet").into()));
                }
            }
        }
    }
    Ok(())
}
