//! Scientific values of an evaluated density and its optional probability integral.

use crate::plots::distribution_units::measured;
use std::sync::Arc;

use crate::{
    data::{
        DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, DataRole, ExactInteger,
        GroupKey, MemberAddress, SourceMembers,
    },
    elements::ElementRef,
    stats::{results::numeric_column, DensityField, DistributionMass, Kernel, StatResult},
    Error, Result,
};

/// The actual evaluated density of one scientific group.
#[derive(Debug, Clone)]
pub struct DensityResult(Arc<DensityData>, Option<Kernel>);

#[derive(Debug)]
struct DensityData {
    fields: StatResult,
    bandwidth: Option<f64>,
    bandwidth_unit: Option<crate::units::Unit>,
    bandwidth_reference: Option<crate::units::Unit>,
    nonlinear: bool,
    denominator: Option<DistributionMass>,
    support: (f64, f64),
    display: Option<DensityDisplayData>,
}

#[derive(Debug)]
struct DensityDisplayData {
    values: crate::NumericValues,
    divisor: Option<f64>,
    weight: Option<f64>,
    common_count: Option<ExactInteger>,
    domain: DataDomainInfo,
}

pub(crate) enum DensityMembers<'a> {
    Group(&'a SourceMembers),
    Nodes(Vec<Option<SourceMembers>>),
}

pub(super) fn density_fields(
    owner: &ElementRef,
    keys: &crate::data::group_key::CollectiveKeys,
    members: &SourceMembers,
    x: crate::NumericValues,
    density: crate::NumericValues,
    cumulative: Option<crate::NumericValues>,
) -> Result<StatResult> {
    let relations =
        crate::data::source::collect_source((0..x.len()).map(|_| Ok(Some(members.clone()))))?;
    density_fields_with_members(owner, keys, relations, x, density, cumulative)
}

fn density_fields_with_members(
    owner: &ElementRef,
    keys: &crate::data::group_key::CollectiveKeys,
    relations: Vec<Option<SourceMembers>>,
    x: crate::NumericValues,
    density: crate::NumericValues,
    cumulative: Option<crate::NumericValues>,
) -> Result<StatResult> {
    let len = x.len();
    let mut columns = vec![
        (DensityField::X.into(), DataPayload::Numeric(x)),
        (DensityField::Density.into(), DataPayload::Numeric(density)),
    ];
    if let Some(column) = cumulative {
        columns.push((
            DensityField::Cumulative.into(),
            DataPayload::Numeric(column),
        ));
    }
    for (field, key) in [
        (DensityField::Group, keys.group.as_ref()),
        (DensityField::Hue, keys.hue.as_ref()),
    ] {
        if let Some(key) = key {
            crate::data::source::reserve_source(&mut columns, 1)?;
            columns.push((field.into(), key.column(len)?));
        }
    }
    StatResult::single_domain(owner, keys.key().as_ref(), columns, relations)
        .map(StatResult::with_density_nodes)
}

impl DensityResult {
    /// The same actual evaluation fields consumed by scientific readback.
    pub fn fields(&self) -> &StatResult {
        &self.0.fields
    }
    /// Bandwidth used for a fit, absent for supplied curves and zero-mass contributions.
    pub fn bandwidth(&self) -> Option<f64> {
        self.0.bandwidth
    }
    /// Physical difference unit of the bandwidth used by the estimator.
    /// Nonlinear display conversions retain the original kernel unit.
    pub fn bandwidth_unit(&self) -> Option<&crate::units::Unit> {
        self.0.bandwidth_unit.as_ref()
    }
    /// Coordinate reference for the kernel width. For a nonlinear projection
    /// this is the original source, including any logarithmic reference.
    pub fn bandwidth_reference(&self) -> Option<&crate::units::Unit> {
        self.0.bandwidth_reference.as_ref()
    }
    /// Common kernel width in displayed coordinates, if one exists.
    pub fn display_bandwidth(&self) -> Option<f64> {
        self.bandwidth().filter(|_| !self.0.nonlinear)
    }
    /// Actual normalizing count or sum of probability weights, when known.
    pub fn denominator(&self) -> Option<&DistributionMass> {
        self.0.denominator.as_ref()
    }
    /// The kernel used to evaluate the curve, absent for supplied curves.
    pub const fn kernel(&self) -> Option<&Kernel> {
        self.1.as_ref()
    }
    /// The first and last evaluated coordinates, independent of clipping.
    pub fn support(&self) -> (f64, f64) {
        self.0.support
    }
    /// Actual display density operands before projection or theme sizing.
    /// Closure at zero and common-normalization weighting leave the raw density unchanged.
    pub fn get_display_density(&self) -> Option<&crate::NumericValues> {
        self.0.display.as_ref().map(|display| &display.values)
    }
    /// Actual shared maximum used as the marginal strip divisor, if applicable.
    pub fn display_divisor(&self) -> Option<f64> {
        self.0.display.as_ref().and_then(|display| display.divisor)
    }
    /// Actual group fraction used by Matrix common normalization, if applicable.
    pub fn group_weight(&self) -> Option<f64> {
        self.0.display.as_ref().and_then(|display| display.weight)
    }
    /// Exact total observation count used by common normalization, if applicable.
    pub fn common_norm_count(&self) -> Option<&ExactInteger> {
        self.0
            .display
            .as_ref()
            .and_then(|display| display.common_count.as_ref())
    }
    /// Actual independent scientific result domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.display.as_ref().map_or_else(
            || self.0.fields.domains(),
            |display| std::slice::from_ref(&display.domain),
        )
    }
    /// Original members of an evaluation node.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.fields.result_domains().members(&address.into())
    }
    /// Original members in the actual result domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.fields.members_in(domain, address)
    }

    pub(crate) fn from_curve(
        values: DensityValues<'_>,
        chart: &crate::builder::PlotDescription,
        owner: &ElementRef,
        identity: &crate::data::CollectivePair,
        members: DensityMembers<'_>,
    ) -> Result<Self> {
        let keys = crate::data::group_key::CollectiveKeys::new(chart, identity)?;
        let x = measured(
            numeric_column(values.name, values.grid.iter().copied())?,
            values.measure.map(|m| m.position.target()),
        )?;
        let density = measured(
            numeric_column(values.density_name, values.densities.iter().copied())?,
            values.measure.map(|m| m.height.target()),
        )?;
        let cumulative = values
            .cumulative
            .map(|(cdf, unit)| numeric_column("cumulative", cdf.iter().copied())?.unit(unit))
            .transpose()?;
        let fields = match members {
            DensityMembers::Group(group) => {
                density_fields(owner, &keys, group, x, density, cumulative)?
            }
            DensityMembers::Nodes(nodes) => {
                density_fields_with_members(owner, &keys, nodes, x, density, cumulative)?
            }
        };
        let values_measure = values.measure;
        let display = values
            .display
            .map(|display| {
                let mut values = numeric_column("display_density", display.values.iter().copied())?;
                if let Some(unit) = values_measure.map(|m| m.height.target()) {
                    values = values.unit(unit)?;
                }
                let domain = fields
                    .field_domain(&DensityField::X.into())?
                    .clone()
                    .with_component(DataComponentInfo::scientific(
                        "get_display_density",
                        &DataPayload::Numeric(values.clone()),
                    )?)?;
                Ok::<_, Error>(DensityDisplayData {
                    values,
                    divisor: display.divisor,
                    weight: display.weight,
                    common_count: display.common_count.map(ExactInteger::from),
                    domain,
                })
            })
            .transpose()?;
        Ok(Self(
            crate::data::source::source_arc(DensityData {
                fields,
                display,
                bandwidth: values.bandwidth,
                bandwidth_unit: values
                    .bandwidth
                    .and(values.measure)
                    .map(|m| m.bandwidth.target().clone()),
                bandwidth_reference: values.bandwidth.and(values.measure).map(|m| {
                    if m.position.is_affine() {
                        m.position.target()
                    } else {
                        m.position.source()
                    }
                    .clone()
                }),
                nonlinear: values.measure.is_some_and(|m| !m.position.is_affine()),
                denominator: values.denominator.map(|count| {
                    values.weight_sum.map_or_else(
                        || DistributionMass::Count(count.into()),
                        DistributionMass::Weight,
                    )
                }),
                support: (
                    *values.grid.first().expect("actual evaluated nodes"),
                    *values.grid.last().expect("actual evaluated nodes"),
                ),
            })?,
            values.kernel,
        ))
    }

    pub(crate) fn only(results: Vec<Self>) -> Result<Self> {
        let [result] = results.try_into().map_err(|v: Vec<Self>| {
            Error::Render(
                format!(
                    "density selection produced {} results instead of one",
                    v.len()
                )
                .into(),
            )
        })?;
        Ok(result)
    }
}

pub(crate) struct DensityValues<'a> {
    pub(crate) measure: Option<&'a crate::plots::distribution_units::Measure>,
    pub(crate) name: &'a str,
    pub(crate) density_name: &'a str,
    pub(crate) grid: &'a [f64],
    pub(crate) densities: &'a [f64],
    pub(crate) cumulative: Option<(&'a [f64], &'a crate::units::Unit)>,
    pub(crate) bandwidth: Option<f64>,
    pub(crate) kernel: Option<Kernel>,
    pub(crate) denominator: Option<usize>,
    pub(crate) weight_sum: Option<f64>,
    pub(crate) display: Option<DensityDisplay<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) struct DensityDisplay<'a> {
    pub(crate) values: &'a [f64],
    pub(crate) divisor: Option<f64>,
    pub(crate) weight: Option<f64>,
    pub(crate) common_count: Option<usize>,
}

impl super::PreparedDensity {
    pub(crate) fn scientific_results(
        &self,
        chart: &crate::builder::PlotDescription,
        owner: &ElementRef,
    ) -> Result<Vec<DensityResult>> {
        let originals = chart.primary_layer_data(&owner.declaration());
        if chart.is_supplied_density() {
            let x_source = crate::data::select_value(&originals, DataRole::X.into())?;
            let density_source = crate::data::select_value(&originals, DataRole::Density.into())?;
            let name = x_source.info().name().unwrap_or("x");
            let density_name = density_source.info().name().unwrap_or("density");
            let inputs = [&x_source, &density_source];
            return crate::data::source::collect_source(self.curves.iter().map(|curve| {
                let capture = curve.capture.as_ref().expect("actual result capture");
                let nodes = crate::data::source::collect_source(
                    capture
                        .slots
                        .iter()
                        .map(|&slot| Ok(Some(SourceMembers::from_slots(&inputs, [slot])?))),
                )?;
                DensityResult::from_curve(
                    DensityValues {
                        measure: self.measure.as_deref(),
                        name,
                        density_name,
                        grid: &curve.grid,
                        densities: &curve.densities,
                        cumulative: None,
                        bandwidth: None,
                        kernel: None,
                        denominator: None,
                        weight_sum: None,
                        display: None,
                    },
                    chart,
                    owner,
                    &curve.identity,
                    DensityMembers::Nodes(nodes),
                )
            }));
        }
        let samples = crate::data::select_value(&originals, DataRole::Value.into())?;
        let name = samples.info().name().unwrap_or("value");
        let weights = if matches!(
            chart.payload.input.as_ref(),
            crate::input::PlotInput::Density {
                weights: Some(_),
                ..
            }
        ) {
            Some(crate::data::select_value(
                &originals,
                DataRole::Weights.into(),
            )?)
        } else {
            None
        };
        let mut inputs = vec![&samples];
        inputs.extend(weights.as_ref());
        crate::data::source::collect_source(self.curves.iter().map(|curve| {
            let capture = curve.capture.as_ref().expect("actual result capture");
            let members = SourceMembers::from_slots(&inputs, capture.slots.iter().copied())?;
            DensityResult::from_curve(
                DensityValues {
                    measure: self.measure.as_deref(),
                    name,
                    density_name: "density",
                    grid: &curve.grid,
                    densities: &curve.densities,
                    cumulative: curve
                        .cumulative
                        .as_deref()
                        .zip(self.probability_unit.as_ref()),
                    bandwidth: capture.bandwidth,
                    kernel: capture.kernel.clone(),
                    denominator: capture.denominator.map(|d| d.count),
                    weight_sum: capture.denominator.and_then(|d| d.weight),
                    display: None,
                },
                chart,
                owner,
                &curve.identity,
                DensityMembers::Group(&members),
            )
        }))
    }
}

impl crate::Plot<crate::kind::Density> {
    /// Prepare the unique density group without fonts or layout.
    pub fn stat_result(&self) -> Result<DensityResult> {
        self.stat_result_with_operation(&crate::operation::OperationOptions::default())
    }
    /// Prepare with explicit per-call resource options.
    pub fn stat_result_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<DensityResult> {
        self.stat_result_in_with_operation(&crate::layout::PanelPath::root(), options)
    }
    /// Prepare the unique group of an actual selected panel.
    pub fn stat_result_in(&self, panel: &crate::layout::PanelPath) -> Result<DensityResult> {
        self.stat_result_in_with_operation(panel, &crate::operation::OperationOptions::default())
    }
    /// Prepare the selected panel with operation options.
    pub fn stat_result_in_with_operation(
        &self,
        panel: &crate::layout::PanelPath,
        options: &crate::operation::OperationOptions,
    ) -> Result<DensityResult> {
        self.stat_result_selected(panel, None, options)
    }
    /// Prepare an explicit original group of the selected panel.
    pub fn stat_result_group(
        &self,
        panel: &crate::layout::PanelPath,
        group: &GroupKey,
    ) -> Result<DensityResult> {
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
    ) -> Result<DensityResult> {
        self.stat_result_selected(panel, Some(group), options)
    }

    fn stat_result_selected(
        &self,
        panel: &crate::layout::PanelPath,
        group: Option<&GroupKey>,
        options: &crate::operation::OperationOptions,
    ) -> Result<DensityResult> {
        crate::orchestrator::science::with_scope(
            self.description(),
            panel,
            options,
            |chart, data, layer| {
                if !data.is_full_plot() {
                    // Other panels may contribute to the grid or denominator.
                    crate::data::observed_source_collectives(chart, "density facet channels")?;
                }
                let prepared = super::PreparedDensity::new_selected(
                    chart,
                    data,
                    super::Curves::One(layer, group),
                    None,
                )?;
                DensityResult::only(prepared.scientific_results(chart, layer)?)
            },
        )
    }
}
