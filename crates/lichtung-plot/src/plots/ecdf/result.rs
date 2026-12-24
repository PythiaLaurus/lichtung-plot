//! Scientific fields and owning values of a one-dimensional empirical CDF.

use std::sync::Arc;

use crate::{
    data::{
        DataDomainInfo, DataDomainRef, DataPayload, DataRole, ExactInteger, GroupKey,
        IntegerValues, MemberAddress, SourceMembers,
    },
    elements::ElementRef,
    stats::{results::numeric_column, DistributionMass, EcdfField, EcdfStat, EcdfTail, StatResult},
    NumericValues, Result,
};

/// The actual empirical jumps of one scientific group.
#[derive(Debug, Clone)]
pub struct EcdfResult(Arc<EcdfData>);

#[derive(Debug)]
struct EcdfData {
    fields: StatResult,
    x: NumericValues,
    mass: DataPayload,
    values: DataPayload,
    tail: EcdfTail,
    stat: EcdfStat,
    denominator: Option<DistributionMass>,
}

impl EcdfResult {
    /// The same actual jump fields consumed by scientific readback.
    pub fn fields(&self) -> &StatResult {
        &self.0.fields
    }
    /// Actual jump coordinates in displaying order and the selected display target unit.
    pub fn x(&self) -> &NumericValues {
        &self.0.x
    }
    /// Original mass at each jump: exact integers or weighted numeric mass.
    pub fn mass(&self) -> &DataPayload {
        &self.0.mass
    }
    /// Cumulative selected tail values at each jump.
    pub fn values(&self) -> &DataPayload {
        &self.0.values
    }
    /// Tail direction and endpoint inclusion.
    pub fn tail(&self) -> EcdfTail {
        self.0.tail
    }
    /// Vertical statistic used for the values.
    pub fn stat(&self) -> EcdfStat {
        self.0.stat
    }
    /// Normalizing count or weight sum of the selected population.
    pub fn denominator(&self) -> Option<&DistributionMass> {
        self.0.denominator.as_ref()
    }
    /// Actual independent result domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.fields.domains()
    }
    /// Original members of one jump.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.fields.result_domains().members(&address.into())
    }
    /// Original members of one jump in the actual result domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.fields.members_in(domain, address)
    }

    fn from_curve(
        curve: &super::EcdfCurve,
        name: &str,
        chart: &crate::builder::PlotDescription,
        owner: &ElementRef,
        inputs: &[&crate::data::DataValue],
    ) -> Result<Self> {
        let keys = crate::data::group_key::CollectiveKeys::new(chart, &curve.identity)?;
        let mut x = numeric_column(name, curve.x.iter().copied())?;
        if let Some(unit) = &curve.x_unit {
            x = x.unit(unit)?;
        }
        let values = if let Some(exact) = &curve.integer_values {
            DataPayload::Integer(IntegerValues::new("values", exact.clone())?)
        } else {
            let mut column = numeric_column("values", curve.values.iter().copied())?;
            if let Some(unit) = &curve.value_unit {
                column = column.unit(unit)?;
            }
            DataPayload::Numeric(column)
        };
        let mass = if let Some(weighted) = &curve.mass_values {
            let mut column = numeric_column("mass", weighted.iter().copied())?;
            if let Some(unit) = &curve.mass_unit {
                column = column.unit(unit)?;
            }
            DataPayload::Numeric(column)
        } else {
            DataPayload::Integer(IntegerValues::new(
                "mass",
                curve.mass_counts.iter().copied().map(ExactInteger::from),
            )?)
        };
        let members = crate::data::source::collect_source(curve.members.iter().map(|slots| {
            Ok(Some(SourceMembers::from_slots(
                inputs,
                slots.iter().copied(),
            )?))
        }))?;
        let mut columns = vec![
            (EcdfField::X.into(), DataPayload::Numeric(x.clone())),
            (EcdfField::Mass.into(), mass.clone()),
            (EcdfField::Values.into(), values.clone()),
        ];
        for (field, key) in [
            (EcdfField::Group, keys.group.as_ref()),
            (EcdfField::Hue, keys.hue.as_ref()),
        ] {
            if let Some(key) = key {
                crate::data::source::reserve_source(&mut columns, 1)?;
                columns.push((field.into(), key.column(curve.x.len())?));
            }
        }
        let fields = StatResult::single_domain(owner, keys.key().as_ref(), columns, members)?
            .with_ecdf_jumps();
        Ok(Self(crate::data::source::source_arc(EcdfData {
            fields,
            x,
            mass,
            values,
            tail: curve.tail,
            stat: curve.stat,
            denominator: curve.denominator.clone(),
        })?))
    }
}

impl super::PreparedEcdf {
    pub(crate) fn scientific_results(
        &self,
        chart: &crate::builder::PlotDescription,
        owner: &ElementRef,
    ) -> Result<Vec<EcdfResult>> {
        let originals = chart.primary_layer_data(&owner.declaration());
        let samples = crate::data::select_value(&originals, DataRole::Samples.into())?;
        let name = samples.info().name().unwrap_or("value");
        let inputs: Vec<&crate::data::DataValue> = originals
            .iter()
            .filter(|value| {
                matches!(
                    value.info().role(),
                    Some(DataRole::Samples | DataRole::Weights)
                )
            })
            .collect();
        crate::data::source::collect_source(
            self.curves
                .iter()
                .map(|curve| EcdfResult::from_curve(curve, name, chart, owner, &inputs)),
        )
    }
}

impl crate::Plot<crate::kind::Ecdf> {
    /// Prepare the unique empirical CDF group without fonts or layout.
    pub fn stat_result(&self) -> Result<EcdfResult> {
        self.stat_result_with_operation(&crate::operation::OperationOptions::default())
    }
    /// Prepare with explicit per-call resource options.
    pub fn stat_result_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<EcdfResult> {
        self.stat_result_in_with_operation(&crate::layout::PanelPath::root(), options)
    }
    /// Prepare the unique group of an actual selected panel.
    pub fn stat_result_in(&self, panel: &crate::layout::PanelPath) -> Result<EcdfResult> {
        self.stat_result_in_with_operation(panel, &crate::operation::OperationOptions::default())
    }
    /// Prepare the selected panel with operation options.
    pub fn stat_result_in_with_operation(
        &self,
        panel: &crate::layout::PanelPath,
        options: &crate::operation::OperationOptions,
    ) -> Result<EcdfResult> {
        self.stat_result_selected(panel, None, options)
    }
    /// Prepare an explicit original group of the selected panel.
    pub fn stat_result_group(
        &self,
        panel: &crate::layout::PanelPath,
        group: &GroupKey,
    ) -> Result<EcdfResult> {
        self.stat_result_group_with_operation(
            panel,
            group,
            &crate::operation::OperationOptions::default(),
        )
    }
    /// Prepare an explicit original group with per-call options.
    pub fn stat_result_group_with_operation(
        &self,
        panel: &crate::layout::PanelPath,
        group: &GroupKey,
        options: &crate::operation::OperationOptions,
    ) -> Result<EcdfResult> {
        self.stat_result_selected(panel, Some(group), options)
    }

    fn stat_result_selected(
        &self,
        panel: &crate::layout::PanelPath,
        group: Option<&GroupKey>,
        options: &crate::operation::OperationOptions,
    ) -> Result<EcdfResult> {
        crate::orchestrator::science::with_scope(
            self.description(),
            panel,
            options,
            |chart, data, layer| {
                if !data.is_full_plot() {
                    crate::data::observed_source_collectives(chart, "ecdf facet channels")?;
                }
                let prepared = super::PreparedEcdf::new_selected(chart, data, layer, group)?;
                let mut results = prepared.scientific_results(chart, layer)?;
                if results.len() != 1 {
                    return Err(crate::Error::Render(
                        format!(
                            "ecdf selection produced {} results instead of one",
                            results.len()
                        )
                        .into(),
                    ));
                }
                Ok(results.remove(0))
            },
        )
    }
}
