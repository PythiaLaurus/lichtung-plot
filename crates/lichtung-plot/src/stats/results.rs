//! Owning scientific fields and same-operation result records.

use std::sync::Arc;

use crate::{
    data::{
        DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, DataRole, DataValueType,
        GroupKey, MemberAddress, SourceMembers,
    },
    elements::{ElementRef, MemberKey},
    errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase},
    layout::PanelPath,
    Error, Output, Result,
};

macro_rules! fields {
    ($name:ident { $($variant:ident => $field:literal),+ $(,)? }) => {
        #[doc = concat!("Fields produced by ", stringify!($name), "'s scientific family.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum $name {
            $(#[doc = concat!("Actual ", $field, " field.")] $variant,)+
        }

        impl $name {
            /// Stable field spelling within this scientific family.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $field,)+ }
            }
            /// Resolve a canonical field spelling for a typed language binding.
            #[doc(hidden)]
            pub fn from_name(name: &str) -> Option<Self> {
                match name { $($field => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

fields!(BinField {
    Lower => "lower", Upper => "upper", Center => "center", Width => "width",
    Count => "count", Mass => "mass", Probability => "probability",
    Frequency => "frequency", Percent => "percent", Density => "density",
    CumulativeMass => "cumulative_mass", CumulativeProbability => "cumulative_probability",
    CumulativePercent => "cumulative_percent", Group=>"group", Hue=>"hue",
});

fields!(CountPointsField {
    X=>"x",Y=>"y",Hue=>"hue",Group=>"group",Count=>"count",WeightSum=>"weight_sum",Prop=>"prop",
});

fields!(DensityField {
    X => "x", Density => "density", Cumulative => "cumulative", Group => "group", Hue => "hue",
});

fields!(EcdfField {
    X => "x", Mass => "mass", Values => "values", Group => "group", Hue => "hue",
});

fields!(RankField { X=>"x", Group=>"group", Score=>"score", Rank=>"rank" });

fields!(FitField {
    X => "x", Fitted => "fitted", Lower => "lower", Upper => "upper",
});

fields!(IntervalField {
    X=>"x", Group=>"group", Hue=>"hue", Level=>"level", Lower=>"lower", Upper=>"upper",
});

fields!(PercentileField {
    Percentile=>"percentile", Y=>"y", Group=>"group", Hue=>"hue",
});

fields!(SummaryField {
    X => "x", Group => "group", Hue => "hue", Estimate => "estimate", Lower => "lower", Upper => "upper", N => "n", WeightSum => "weight_sum",
});

fields!(WaterfallField {
    Category => "category",
    Series => "series",
    Measure => "measure",
    Value => "value",
    Delta => "delta",
    Baseline => "baseline",
    Start => "start",
    End => "end",
    Balance => "balance",
});

/// A reference to a scientific output field, separate from original input roles.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StatField {
    /// An actual histogram/bin field.
    Bin(BinField),
    /// Output of a coincident-point count.
    CountPoints(CountPointsField),
    /// Actual one-dimensional density field.
    Density(DensityField),
    /// Actual empirical cumulative distribution field.
    Ecdf(EcdfField),
    /// One panel-wide ranking record at its original position.
    Rank(RankField),
    /// Actual prediction field from one fitted model.
    Fit(FitField),
    /// A level-specific field from a summary interval table.
    Interval(IntervalField),
    /// Actual requested-percentile output field.
    Percentile(PercentileField),
    /// A field from a summary table.
    Summary(SummaryField),
    /// Actual ordered cumulative contribution field.
    Waterfall(WaterfallField),
    /// An explicitly retained original field of this actual preparation.
    Original(DataRole),
    /// An output selected by its declaration identity.
    Custom(super::CustomField),
}

impl From<DataRole> for StatField {
    fn from(value: DataRole) -> Self {
        Self::Original(value)
    }
}

impl From<BinField> for StatField {
    fn from(value: BinField) -> Self {
        Self::Bin(value)
    }
}

impl From<CountPointsField> for StatField {
    fn from(value: CountPointsField) -> Self {
        Self::CountPoints(value)
    }
}

impl From<DensityField> for StatField {
    fn from(value: DensityField) -> Self {
        Self::Density(value)
    }
}

impl From<EcdfField> for StatField {
    fn from(value: EcdfField) -> Self {
        Self::Ecdf(value)
    }
}

impl From<RankField> for StatField {
    fn from(value: RankField) -> Self {
        Self::Rank(value)
    }
}

impl From<FitField> for StatField {
    fn from(value: FitField) -> Self {
        Self::Fit(value)
    }
}

impl From<IntervalField> for StatField {
    fn from(value: IntervalField) -> Self {
        Self::Interval(value)
    }
}

impl From<PercentileField> for StatField {
    fn from(value: PercentileField) -> Self {
        Self::Percentile(value)
    }
}

impl From<SummaryField> for StatField {
    fn from(value: SummaryField) -> Self {
        Self::Summary(value)
    }
}

impl From<WaterfallField> for StatField {
    fn from(value: WaterfallField) -> Self {
        Self::Waterfall(value)
    }
}

impl StatField {
    pub(crate) fn is_hue(&self) -> bool {
        matches!(
            self,
            Self::Summary(SummaryField::Hue)
                | Self::Interval(IntervalField::Hue)
                | Self::CountPoints(CountPointsField::Hue)
                | Self::Percentile(PercentileField::Hue)
                | Self::Density(DensityField::Hue)
                | Self::Bin(BinField::Hue)
                | Self::Original(DataRole::Hue)
        )
    }

    /// Field spelling within its own scientific family.
    pub fn name(&self) -> &str {
        match self {
            Self::Bin(field) => field.name(),
            Self::CountPoints(field) => field.name(),
            Self::Density(field) => field.name(),
            Self::Ecdf(field) => field.name(),
            Self::Rank(field) => field.name(),
            Self::Fit(field) => field.name(),
            Self::Summary(field) => field.name(),
            Self::Interval(field) => field.name(),
            Self::Percentile(field) => field.name(),
            Self::Waterfall(field) => field.name(),
            Self::Original(role) => role.as_str(),
            Self::Custom(field) => field.name(),
        }
    }
}

/// An actual field in an owning scientific result.
#[derive(Debug, Clone)]
pub struct StatFieldInfo<D = DataDomainRef> {
    field: StatField,
    domain: D,
    key_fields: &'static [StatField],
    nullable: Option<bool>,
    value_type: DataValueType,
    unit: Option<crate::units::Unit>,
}

impl StatFieldInfo {
    /// Actual output domain containing this field.
    pub const fn domain(&self) -> &DataDomainRef {
        &self.domain
    }
}

impl StatFieldInfo<()> {
    pub(super) fn builtin(
        field: StatField,
        value_type: DataValueType,
        unit: Option<&crate::units::Unit>,
    ) -> Self {
        Self {
            field,
            value_type,
            unit: unit.cloned(),
            domain: (),
            key_fields: &[],
            nullable: None,
        }
    }

    pub(super) fn declared(field: StatField) -> Result<Self> {
        let declaration = field.custom()?;
        Ok(Self {
            value_type: declaration.kind(),
            unit: declaration.unit().cloned(),
            field,
            domain: (),
            key_fields: &[],
            nullable: None,
        })
    }
}

impl<D> StatFieldInfo<D> {
    // Other producers (including supplied estimates) can use the same
    // field family with different keys. Only the producer declares a row key.
    pub(super) fn bin_cell(&mut self) {
        self.key_fields = &[
            StatField::Bin(BinField::Lower),
            StatField::Bin(BinField::Upper),
        ];
        self.nullable = Some(matches!(
            self.field,
            StatField::Bin(
                BinField::Width
                    | BinField::Density
                    | BinField::Frequency
                    | BinField::Probability
                    | BinField::Percent
                    | BinField::CumulativeProbability
                    | BinField::CumulativePercent
            )
        ));
    }
    pub(super) fn rank_row(&mut self, omit_null: bool) {
        self.key_fields = &[
            StatField::Rank(RankField::X),
            StatField::Rank(RankField::Group),
        ];
        self.nullable = Some(
            omit_null
                && matches!(
                    self.field,
                    StatField::Rank(RankField::Score | RankField::Rank)
                ),
        );
    }

    pub(super) fn density_node(&mut self) {
        self.key_fields = &[StatField::Density(DensityField::X)];
        self.nullable = Some(false);
    }

    pub(super) fn ecdf_jump(&mut self) {
        self.key_fields = &[StatField::Ecdf(EcdfField::X)];
        self.nullable = Some(false);
    }

    pub(super) fn summary_cell(&mut self) {
        self.key_fields = match self.field {
            StatField::Summary(_) => &[StatField::Summary(SummaryField::X)],
            StatField::Interval(_) => &[
                StatField::Interval(IntervalField::X),
                StatField::Interval(IntervalField::Level),
            ],
            _ => unreachable!("grouped summary field"),
        };
        self.nullable = Some(matches!(
            self.field,
            StatField::Summary(SummaryField::Lower | SummaryField::Upper)
        ));
    }

    pub(super) fn percentile_cell(&mut self) {
        self.key_fields = match self.field {
            StatField::Percentile(_) => &[StatField::Percentile(PercentileField::Percentile)],
            _ => unreachable!("percentile field"),
        };
        self.nullable = Some(false);
    }

    /// Fields identifying one row within the producer's group. Empty when no
    /// key is declared. This does not identify a particular invocation.
    pub const fn key_fields(&self) -> &[StatField] {
        self.key_fields
    }

    /// Whether the producer permits a missing value, if declared.
    pub const fn nullable(&self) -> Option<bool> {
        self.nullable
    }

    /// Typed producer field.
    pub fn field(&self) -> StatField {
        self.field.clone()
    }
    /// Canonical field spelling.
    pub fn name(&self) -> &str {
        self.field.name()
    }
    /// Physical representation of the actual result field, when measured.
    pub fn get_unit(&self) -> Option<&crate::units::Unit> {
        self.unit.as_ref()
    }
    /// Actual native values held by the field.
    pub const fn value_type(&self) -> DataValueType {
        self.value_type
    }
}

/// Storage shared by statistical fields and family-specific owning results.
#[derive(Debug, Clone, Default)]
pub(crate) struct ResultDomains {
    infos: Vec<DataDomainInfo>,
    relations: Vec<Arc<[Option<SourceMembers>]>>,
}

/// A scientific layer invocation can produce several independent tables.
/// Every table must belong to this occurrence and the same actual group.
pub(crate) fn layer_group(
    owner: &ElementRef,
    domains: &[DataDomainInfo],
) -> Result<Option<GroupKey>> {
    let mut domains = domains.iter().map(DataDomainInfo::reference);
    let domain = domains
        .next()
        .ok_or_else(|| Error::Render("statistical result has no output domains".into()))?;
    let group = domain.group_key();
    if domain.owner() != Some(owner)
        || domains.any(|d| d.owner() != Some(owner) || d.group_key() != group)
    {
        return Err(Error::Render(
            "statistical domains disagree on the producing layer or group".into(),
        ));
    }
    Ok(group.cloned())
}

impl ResultDomains {
    pub(crate) fn push(
        &mut self,
        owner: &ElementRef,
        group: Option<&GroupKey>,
        components: Vec<DataComponentInfo>,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<DataDomainRef> {
        let reference = DataDomainRef::scientific(owner, group);
        let info = DataDomainInfo::bound(reference, members.len(), None, components);
        self.push_info(info, members)
    }

    pub(crate) fn push_info(
        &mut self,
        info: DataDomainInfo,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<DataDomainRef> {
        if info.shape() != [members.len()]
            || info
                .components()
                .iter()
                .any(|component| component.shape() != Some(&[members.len()]))
        {
            return Err(Error::Render(
                "scientific result components do not align with their domain".into(),
            ));
        }
        let reference = info.reference().clone();
        crate::data::source::reserve_source(&mut self.infos, 1)?;
        crate::data::source::reserve_source(&mut self.relations, 1)?;
        self.infos.push(info);
        self.relations.push(members.into());
        Ok(reference)
    }

    pub(crate) fn infos(&self) -> &[DataDomainInfo] {
        &self.infos
    }

    fn index(&self, domain: &DataDomainRef) -> Result<usize> {
        self.infos
            .iter()
            .position(|info| info.reference() == domain)
            .ok_or_else(|| {
                use crate::errors::DiagnosticReference;
                Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::StaleReference {
                            reference: Box::new(DiagnosticReference::Domain(domain.clone())),
                            current: None,
                        },
                        "scientific result domain is foreign to this owning result",
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Check)),
                )
            })
    }

    pub(crate) fn relation(&self, domain: &DataDomainRef) -> Result<&[Option<SourceMembers>]> {
        Ok(&self.relations[self.index(domain)?])
    }

    /// Preserve the identities and member relations of unchanged result
    /// tables when one auxiliary table is replaced.
    pub(crate) fn excluding(&self, removed: &[DataDomainInfo]) -> Result<Self> {
        let mut retained = Self::default();
        crate::data::source::reserve_source(&mut retained.infos, self.infos.len())?;
        crate::data::source::reserve_source(&mut retained.relations, self.relations.len())?;
        for (domain, relation) in self.infos.iter().zip(&self.relations) {
            if !removed
                .iter()
                .any(|other| other.reference() == domain.reference())
            {
                retained.infos.push(domain.clone());
                retained.relations.push(Arc::clone(relation));
            }
        }
        Ok(retained)
    }

    pub(crate) fn extend(&mut self, other: &Self) -> Result<()> {
        crate::data::source::reserve_source(&mut self.infos, other.infos.len())?;
        crate::data::source::reserve_source(&mut self.relations, other.relations.len())?;
        self.infos.extend_from_slice(&other.infos);
        self.relations.extend_from_slice(&other.relations);
        Ok(())
    }

    pub(crate) fn members_in(
        &self,
        domain: &DataDomainRef,
        address: &MemberAddress,
    ) -> Result<Option<SourceMembers>> {
        let index = self.index(domain)?;
        let slot = self.infos[index].resolve(address)?;
        Ok(self.relations[index][slot].clone())
    }

    pub(crate) fn members(&self, address: &MemberAddress) -> Result<Option<SourceMembers>> {
        use crate::errors::DiagnosticReference;
        let [domain] = self.infos.as_slice() else {
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::Ambiguous {
                        candidates: self
                            .infos
                            .iter()
                            .map(|info| DiagnosticReference::Domain(info.reference().clone()))
                            .collect(),
                    },
                    "scientific result has no unique domain; select an actual domain",
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Check)),
            ));
        };
        self.members_in(domain.reference(), address)
    }
}

/// Capture a finite scientific numeric column using fallible source collection.
pub(crate) fn numeric_column(
    name: &str,
    values: impl Iterator<Item = f64>,
) -> Result<crate::NumericValues> {
    let values = crate::data::source::collect_source(values.map(Ok))?;
    crate::operation::check()?;
    Ok(crate::NumericValues::new(name, values))
}

/// Capture a real nullable scientific field, preserving missingness.
pub(crate) fn nullable_column(
    name: &str,
    values: impl Iterator<Item = Option<f64>>,
) -> Result<crate::NumericValues> {
    let values = crate::data::source::collect_source(values.map(Ok))?;
    crate::operation::check()?;
    Ok(crate::NumericValues::nullable(name, values))
}

#[derive(Debug)]
struct RecordProjection {
    first_slots: Vec<usize>,
    retains_rows: bool,
}

#[derive(Debug)]
struct IntervalReport {
    method: super::IntervalMethod,
    nested: bool,
}

#[derive(Debug)]
struct StatData {
    intervals: Option<IntervalReport>,
    record_projection: Option<RecordProjection>,
    fields: Vec<StatFieldInfo>,
    values: Vec<DataPayload>,
    domains: ResultDomains,
}

/// An immutable result of one scientific preparation, with real field domains.
#[derive(Debug, Clone)]
pub struct StatResult(Arc<StatData>);

/// One actual row domain selected by the fields of a single mark.
/// Keep the owning result alive across axis training and picking.
#[derive(Clone, Debug)]
pub(crate) struct MappedDomain {
    result: StatResult,
    index: usize,
    bin_bounds: Option<[usize; 2]>,
}

impl MappedDomain {
    pub(crate) fn info(&self) -> &DataDomainInfo {
        &self.result.domains()[self.index]
    }

    pub(crate) fn members(&self, row: usize) -> Result<Option<SourceMembers>> {
        self.result.members_in(self.info().reference(), row)
    }

    fn qualified_key(&self, key: MemberKey) -> MemberKey {
        match self.info().reference().group_key() {
            Some(group) => key.group(group.clone()),
            None => key,
        }
    }

    pub(crate) fn index_key(&self, row: usize) -> Result<MemberKey> {
        Ok(self.qualified_key(MemberKey::index([row])?))
    }

    /// Original statistical edges identify the cell even if the point maps
    /// different fields or its screen coordinates use another unit.
    pub(crate) fn bin_key(&self, row: usize) -> Result<Option<MemberKey>> {
        let Some(bounds) = self.bin_bounds else {
            return Ok(None);
        };
        let [lower, upper] = bounds.map(|index| {
            let DataPayload::Numeric(values) = &self.result.0.values[index] else {
                unreachable!("bin bounds are numeric")
            };
            values.get(row).flatten().expect("non-null bin bound")
        });
        Ok(Some(self.qualified_key(MemberKey::bin(lower, upper)?)))
    }

    pub(crate) fn interval_levels(&self) -> Option<&crate::NumericValues> {
        let level = StatField::Interval(IntervalField::Level);
        let index = self
            .result
            .0
            .fields
            .iter()
            .position(|info| info.field == level && info.domain() == self.info().reference())?;
        let DataPayload::Numeric(levels) = &self.result.0.values[index] else {
            unreachable!("level is numeric")
        };
        Some(levels)
    }

    // Each level covers the same observed positions. Concatenate the disjoint
    // cells once in position order, never the repeated rows from every level.
    pub(crate) fn band_members(&self) -> Result<Option<SourceMembers>> {
        if self.interval_levels().is_none() {
            return Ok(None);
        }
        SourceMembers::concatenate(self.result.get_members(SummaryField::Estimate)?)
    }

    pub(crate) fn representative(&self, row: usize) -> Option<usize> {
        self.result.representative_slots()?.get(row).copied()
    }
}

pub(crate) struct StatDomainInput {
    pub(crate) columns: Vec<(StatField, DataPayload)>,
    pub(crate) members: Vec<Option<SourceMembers>>,
    pub(crate) group: Option<GroupKey>,
    pub(crate) keys: Option<crate::data::RawKeyValues>,
    pub(crate) rows: Option<crate::data::SourceRows>,
}

/// Actual complete position or category address of a result row, with a single tuple key
/// kept distinct from a combination of two or more grouping columns.
pub(crate) fn result_keys(
    columns: &[(StatField, DataPayload)],
    fields: &[StatField],
) -> Result<crate::data::RawKeyValues> {
    use crate::data::{RawKey, RawKeyValues};
    let keys = crate::data::source::collect_source(fields.iter().map(|field| {
        columns
            .iter()
            .find(|(candidate, _)| candidate == field)
            .and_then(|(_, value)| value.as_axis())
            .ok_or_else(|| {
                Error::Render("result member key field is not an actual axis column".into())
            })
    }))?;
    let length = keys
        .first()
        .ok_or_else(|| Error::Render("result member keys require an actual dimension".into()))?
        .len();
    if keys.iter().any(|column| column.len() != length) {
        return Err(Error::Render(
            "result member key columns do not align".into(),
        ));
    }
    let values = crate::data::source::collect_source((0..length).map(|slot| {
        let parts = crate::data::source::collect_source(keys.iter().map(|column| {
            column
                .position_key(slot)
                .ok_or_else(|| Error::Render("result member key is missing".into()))
        }))?;
        Ok(match parts.as_slice() {
            [key] => key.clone(),
            _ => RawKey::Tuple(parts),
        })
    }))?;
    RawKeyValues::new("group", values)
}

impl StatResult {
    pub(crate) fn single_domain(
        owner: &ElementRef,
        group: Option<&GroupKey>,
        columns: Vec<(StatField, DataPayload)>,
        members: Vec<Option<SourceMembers>>,
    ) -> Result<Self> {
        Self::from_domains(
            owner,
            [StatDomainInput {
                columns,
                members,
                group: group.cloned(),
                keys: None,
                rows: None,
            }],
        )
    }

    pub(crate) fn from_domains(
        owner: &ElementRef,
        inputs: impl IntoIterator<Item = StatDomainInput>,
    ) -> Result<Self> {
        Self::from_assigned(inputs.into_iter().map(|input| {
            let reference = DataDomainRef::scientific(owner, input.group.as_ref());
            (reference, input)
        }))
    }

    pub(super) fn from_assigned(
        inputs: impl IntoIterator<Item = (DataDomainRef, StatDomainInput)>,
    ) -> Result<Self> {
        let mut fields: Vec<StatFieldInfo> = Vec::new();
        let mut values = Vec::new();
        let mut domains = ResultDomains::default();
        for (reference, input) in inputs {
            let mut components = Vec::new();
            crate::data::source::reserve_source(&mut components, input.columns.len())?;
            crate::data::source::reserve_source(&mut fields, input.columns.len())?;
            crate::data::source::reserve_source(&mut values, input.columns.len())?;
            for (field, value) in &input.columns {
                if fields.iter().any(|candidate| candidate.field == *field)
                    || input
                        .columns
                        .iter()
                        .filter(|(candidate, _)| candidate == field)
                        .count()
                        != 1
                {
                    return Err(Error::Render("duplicate field in scientific result".into()));
                }
                components.push(DataComponentInfo::scientific_with_members(
                    field.name(),
                    value,
                    &input.members,
                )?);
            }
            let mut info = DataDomainInfo::bound(
                reference,
                input.members.len(),
                input.rows.as_ref(),
                components,
            );
            if let Some(keys) = &input.keys {
                if keys.len() != input.members.len() {
                    return Err(Error::Render(
                        "scientific member keys do not align with the result".into(),
                    ));
                }
                info = info.with_keys(keys);
            }
            let reference = domains.push_info(info, input.members)?;
            let measured_bins = input.columns.iter().any(|(field, value)| {
                matches!((field, value), (StatField::Bin(BinField::Lower), DataPayload::Numeric(position)) if position.get_unit().is_some())
            });
            let measured_ecdf = input.columns.iter().any(|(field, value)| {
                matches!((field, value), (StatField::Ecdf(EcdfField::X), DataPayload::Numeric(position)) if position.get_unit().is_some())
            });
            for (field, value) in input.columns {
                fields.push(StatFieldInfo {
                    domain: reference.clone(),
                    key_fields: &[],
                    nullable: None,
                    value_type: value.value_type(),
                    unit: match &value {
                        DataPayload::Numeric(column) => column.get_unit().cloned(),
                        DataPayload::Integer(_) if field == StatField::Rank(RankField::Rank) => {
                            Some(crate::units::Unit::parse("1")?)
                        }
                        DataPayload::Integer(_)
                            if measured_bins
                                && matches!(
                                    field,
                                    StatField::Bin(
                                        BinField::Count | BinField::Mass | BinField::CumulativeMass
                                    )
                                ) =>
                        {
                            Some(crate::units::Unit::parse("count")?)
                        }
                        DataPayload::Integer(_)
                            if measured_ecdf
                                && matches!(
                                    field,
                                    StatField::Ecdf(EcdfField::Mass | EcdfField::Values)
                                ) =>
                        {
                            Some(crate::units::Unit::parse("count")?)
                        }
                        DataPayload::Axis(axis) => axis
                            .as_numeric()
                            .and_then(crate::NumericValues::get_unit)
                            .cloned(),
                        _ => None,
                    },
                    field,
                });
                values.push(value);
            }
        }
        Ok(Self(crate::data::source::source_arc(StatData {
            intervals: None,
            record_projection: None,
            fields,
            values,
            domains,
        })?))
    }

    pub(crate) fn result_domains(&self) -> &ResultDomains {
        &self.0.domains
    }

    pub(crate) fn with_bin_cells(mut self) -> Self {
        for field in &mut Arc::get_mut(&mut self.0).expect("new bin table").fields {
            field.bin_cell();
        }
        self
    }

    pub(crate) fn with_density_nodes(mut self) -> Self {
        for field in &mut Arc::get_mut(&mut self.0).expect("new result").fields {
            field.density_node();
        }
        self
    }

    pub(crate) fn with_ecdf_jumps(mut self) -> Self {
        for field in &mut Arc::get_mut(&mut self.0).expect("new result").fields {
            field.ecdf_jump();
        }
        self
    }

    pub(super) fn with_summary_cells(
        mut self,
        intervals: Option<(super::IntervalMethod, bool)>,
    ) -> Self {
        let data = Arc::get_mut(&mut self.0).expect("new result");
        for field in &mut data.fields {
            field.summary_cell();
        }
        data.intervals = intervals.map(|(method, nested)| IntervalReport { method, nested });
        self
    }

    pub(super) fn with_percentile_cells(mut self) -> Self {
        let data = Arc::get_mut(&mut self.0).expect("new result");
        for field in &mut data.fields {
            field.percentile_cell();
        }
        self
    }

    /// Estimation method used for a separate table of probability intervals.
    pub fn interval_method(&self) -> Option<super::IntervalMethod> {
        self.0.intervals.as_ref().map(|r| r.method)
    }

    /// Whether every wider probability interval contains all smaller levels at each position.
    /// Absent for results without a separate interval table.
    pub fn intervals_nested(&self) -> Option<bool> {
        self.0.intervals.as_ref().map(|r| r.nested)
    }

    pub(super) fn with_rank_rows(mut self, slots: Vec<usize>, omit_null: bool) -> Self {
        let data = Arc::get_mut(&mut self.0).expect("new rank table");
        for field in &mut data.fields {
            field.rank_row(omit_null);
        }
        self.with_record_projection(slots, true)
    }

    pub(super) fn with_record_projection(
        mut self,
        first_slots: Vec<usize>,
        retains_rows: bool,
    ) -> Self {
        let data = Arc::get_mut(&mut self.0).expect("new result");
        data.record_projection = Some(RecordProjection {
            first_slots,
            retains_rows,
        });
        self
    }

    // All members agree on the original visual keys. Aggregates can
    // project those keys without granting edit rights to the first row.
    pub(crate) fn record_slots(&self) -> Option<&[usize]> {
        Some(&self.0.record_projection.as_ref()?.first_slots)
    }

    /// Logical input slots of the retained records, in result order.
    /// Aggregates and generated values have no representative observation.
    pub fn representative_slots(&self) -> Option<&[usize]> {
        self.0
            .record_projection
            .as_ref()
            .filter(|cells| cells.retains_rows)
            .map(|cells| cells.first_slots.as_slice())
    }

    /// Actual output field descriptions, in producer order.
    pub fn fields(&self) -> &[StatFieldInfo] {
        &self.0.fields
    }

    /// Actual scientific domains; no domain is inferred from equal lengths.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }

    fn field_index(&self, field: &StatField) -> Result<usize> {
        self.0
            .fields
            .iter()
            .position(|info| &info.field == field)
            .ok_or_else(|| {
                Error::Data(
                    Diagnostic::new(
                        DiagnosticKind::UnknownKey {
                            key: Some(crate::data::RawKey::from(field.name())),
                        },
                        format!("scientific result has no {field:?} field"),
                    )
                    .with_context(ErrorContext::new().with_operation(OperationPhase::Check)),
                )
            })
    }

    pub(crate) fn column(&self, field: &StatField) -> Result<(&StatFieldInfo, &DataPayload)> {
        let index = self.field_index(field)?;
        Ok((&self.0.fields[index], &self.0.values[index]))
    }

    pub(crate) fn field_domain(&self, field: &StatField) -> Result<&DataDomainInfo> {
        let reference = self.0.fields[self.field_index(field)?].domain();
        Ok(&self.domains()[self.0.domains.index(reference)?])
    }

    /// An element consumes one row domain, even when the producer publishes
    /// multiple tables of the same length. The first coordinate selects the
    /// domain; all other mapped columns must belong to that same instance.
    pub(crate) fn mapped_domain(
        &self,
        anchor: &StatField,
        fields: impl Iterator<Item = StatField>,
    ) -> Result<MappedDomain> {
        let reference = self.0.fields[self.field_index(anchor)?].domain();
        for field in fields {
            let other = &self.0.fields[self.field_index(&field)?];
            if other.domain() != reference {
                return Err(Error::Data(format!(
                    "after_stat: {anchor:?} and {field:?} belong to different result domains; map them on separate elements"
                ).into()));
            }
        }
        Ok(MappedDomain {
            result: self.clone(),
            index: self.0.domains.index(reference)?,
            bin_bounds: if matches!(anchor, StatField::Bin(_)) {
                Some([
                    self.field_index(&BinField::Lower.into())?,
                    self.field_index(&BinField::Upper.into())?,
                ])
            } else {
                None
            },
        })
    }

    /// Read the actual owning native field, without a scientific calculation.
    pub fn values(&self, field: impl Into<StatField>) -> Result<&DataPayload> {
        Ok(self.column(&field.into())?.1)
    }

    /// Per-member source relations of this field's actual output domain.
    pub fn get_members(&self, field: impl Into<StatField>) -> Result<&[Option<SourceMembers>]> {
        let field = &self.0.fields[self.field_index(&field.into())?];
        let index = self.0.domains.index(field.domain())?;
        Ok(&self.0.domains.relations[index])
    }

    /// Read a member's source relation within its actual scientific domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }
}

/// The actual scientific value produced by a supported family.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ScientificResult {
    /// Supplied values and integer grid allocation.
    Waffle(crate::plots::WaffleResult),
    /// Original and displayed response paths and actual reductions.
    PartialDependence(crate::plots::DependenceResult),
    /// Actual prepared histogram bins and optional auxiliary geometry.
    Histogram(crate::plots::HistogramResult),
    /// Actual evaluated one-dimensional density.
    Density(crate::plots::DensityResult),
    /// Actual empirical cumulative distribution.
    Ecdf(crate::plots::EcdfResult),
    /// Signed folded contributions in source units.
    Horizon(crate::plots::HorizonResult),
    /// Aligned stack contributions and boundaries.
    Stackplot(crate::plots::StackplotResult),
    /// Actual prepared stage funnel quantities, per-series ratios, and solved geometry.
    StageFunnel(crate::plots::StageFunnelResult),
    /// Actual probability-plot quantile pairs.
    ProbabilityPlot(crate::plots::ProbabilityPlotResult),
    /// Actual fitted model parameters, predictions and observation diagnostics.
    Fit(crate::stats::FitResult),
    /// Fitted data ellipse or specified data radius.
    DataEllipse(Arc<crate::stats::DataEllipseResult>),
    /// Paired scatter, or supplied covariance.
    CovarianceEllipse(Arc<crate::stats::CovarianceEllipseResult>),
    /// Actual owning statistical fields.
    Stat(StatResult),
    /// Actual box summaries and outlier relations.
    Box(crate::plots::BoxSummary),
    /// Actual deep-quantile letter values (centers, nested layers, and outliers).
    LetterValues(crate::plots::LetterValues),
    /// Actual categorical density profiles and auxiliary domains.
    Profiles(crate::plots::DensityProfiles),
    /// Actual raincloud geometry and independent original domains.
    Raincloud(crate::plots::RaincloudGeometry),
    /// Actual sampled univariate function line or 2D parametric curve (`§19`).
    Sample(crate::stats::SampleResult),
    /// Actual binned dotplot bins and member relations.
    Dotplot(crate::plots::DotplotResult),
    /// Actual equal-probability quantile dots and member relations.
    QuantileDots(crate::plots::QuantileDotResult),
    /// Exclusive region measurements and actual diagram boundaries.
    Euler(crate::plots::EulerResult),
    /// Actual UpSet set-intersection counts or masses, totals, and member relations.
    Upset(crate::plots::UpsetResult),
    /// Actual Gregorian calendar heatmap cells, members, year bounds, and month borders.
    Calendar(crate::plots::CalendarResult),
    /// Actual single-metric indicator value, delta, units, and source members.
    Indicator(crate::plots::IndicatorResult),
}

/// A scientific value associated with its actual panel and consuming layers.
#[derive(Debug, Clone)]
pub struct ScientificResultEntry {
    panel: PanelPath,
    layers: Arc<[ElementRef]>,
    group: Option<GroupKey>,
    value: ScientificResult,
}

impl ScientificResultEntry {
    pub(crate) fn new(layer: ElementRef, group: Option<GroupKey>, value: ScientificResult) -> Self {
        Self {
            panel: layer.panel().clone(),
            layers: Arc::from([layer]),
            group,
            value,
        }
    }

    /// Actual panel of this producer.
    pub const fn panel(&self) -> &PanelPath {
        &self.panel
    }
    /// Actual consuming declarations.
    pub fn layers(&self) -> &[ElementRef] {
        &self.layers
    }
    /// Actual group key, if a single group is represented.
    pub const fn group(&self) -> Option<&GroupKey> {
        self.group.as_ref()
    }
    /// The prepared scientific value.
    pub const fn value(&self) -> &ScientificResult {
        &self.value
    }
}

/// One successful frozen figure and the scientific values from that preparation.
#[derive(Clone)]
pub struct RenderWithResults {
    output: Output,
    results: Arc<[ScientificResultEntry]>,
}

impl RenderWithResults {
    pub(crate) fn new(output: Output, results: Arc<[ScientificResultEntry]>) -> Self {
        Self { output, results }
    }
    /// The ordinary independently reusable frozen output.
    pub const fn output(&self) -> &Output {
        &self.output
    }
    /// Actual scientific results in occurrence order.
    pub fn results(&self) -> &[ScientificResultEntry] {
        &self.results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_length_columns_keep_their_distinct_result_domains() -> Result<()> {
        let layer = crate::Layer::new([]);
        let input = |field: WaterfallField| StatDomainInput {
            columns: vec![(
                field.into(),
                DataPayload::Numeric(crate::NumericValues::new(field.name(), [1., 2.])),
            )],
            members: vec![None; 2],
            group: None,
            keys: None,
            rows: None,
        };
        let result = StatResult::from_domains(
            layer.reference(),
            [input(WaterfallField::Start), input(WaterfallField::End)],
        )?;
        let start = StatField::from(WaterfallField::Start);
        let end = StatField::from(WaterfallField::End);
        let selected = result.mapped_domain(&end, std::iter::empty())?;
        assert_eq!(selected.info().reference(), result.fields()[1].domain());
        assert!(result.mapped_domain(&end, std::iter::once(start)).is_err());
        Ok(())
    }
}
