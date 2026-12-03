//! Scientific readback of the actual prepared bins and auxiliary domains.

use std::sync::Arc;

use super::HistogramSemantics;
use crate::{
    builder::PlotDescription,
    data::{
        DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, DataRole, DataValue,
        ExactInteger, IntegerValues, MemberAddress, SourceMembers,
    },
    elements::ElementRef,
    plots::HistogramGeometry,
    stats::{
        results::{nullable_column, numeric_column as numeric, ResultDomains},
        BinField, HistogramStat, StatResult,
    },
    Error, NumericValues, Result,
};

/// The scientific values of one histogram occurrence.
///
/// The geometry can be supplied directly to another histogram. A supplied
/// geometry has no implicit sample count or inferred observation membership.
#[derive(Debug, Clone)]
pub struct HistogramResult(Arc<HistogramData>);

#[derive(Debug)]
struct HistogramData {
    geometry: HistogramGeometry,
    bins: StatResult,
    denominator: Option<ExactInteger>,
    kde_bandwidth: Option<f64>,
    domains: ResultDomains,
}

impl HistogramResult {
    /// Actual bin geometry and optional independent KDE and rug.
    pub fn geometry(&self) -> &HistogramGeometry {
        &self.0.geometry
    }
    /// Actual statistical fields of the bin domain.
    pub fn bins(&self) -> &StatResult {
        &self.0.bins
    }
    /// Meaning of the actual bin heights.
    pub fn bin_stat(&self) -> HistogramStat {
        self.0.geometry.get_bins().bin_stat()
    }
    /// Number of observations used by the generated histogram, if known.
    pub fn denominator(&self) -> Option<&ExactInteger> {
        self.0.denominator.as_ref()
    }
    /// Actual Scott bandwidth of the internally computed KDE, if any.
    pub fn kde_bandwidth(&self) -> Option<f64> {
        self.0.kde_bandwidth
    }
    /// Actual independent result domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }
    /// Read the original contribution relation when the result has a unique domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }

    /// Read the original scientific contribution relation in the given domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }
}

fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

fn supplied_members(domain: &DataDomainInfo) -> Result<Vec<Option<SourceMembers>>> {
    crate::data::source::collect_source(
        (0..domain.shape()[0])
            .map(|slot| Ok(Some(SourceMembers::from_domains(&[domain], [slot])?))),
    )
}

fn stat_field(stat: HistogramStat) -> BinField {
    match stat {
        HistogramStat::Count => BinField::Mass,
        HistogramStat::Probability => BinField::Probability,
        HistogramStat::Density => BinField::Density,
    }
}

fn push_numeric_domain(
    domains: &mut ResultDomains,
    owner: &ElementRef,
    columns: &[(&str, &NumericValues)],
    members: Vec<Option<SourceMembers>>,
) -> Result<()> {
    let components = crate::data::source::collect_source(columns.iter().map(|(name, value)| {
        DataComponentInfo::scientific(name, &DataPayload::Numeric((*value).clone()))
    }))?;
    domains.push(owner, None, components, members)?;
    Ok(())
}

impl HistogramSemantics {
    fn result_geometry(
        &self,
        source: &PlotDescription,
        data: crate::data::PlotData<'_, '_>,
    ) -> Result<HistogramGeometry> {
        if let Some(supplied) = source.histogram_geometry_input() {
            return Ok(supplied.clone());
        }
        let name = source
            .x_col()
            .ok_or_else(|| Error::Render("histogram has no sample field".into()))?;
        let name = data.column(name)?.name();
        let name = if name.is_empty() { "value" } else { name };
        let stat = source.histogram_stat_spec();
        let mut geometry = HistogramGeometry::bins(
            numeric("bin_lower", self.bins.iter().map(|bin| bin.lower))?,
            numeric("bin_upper", self.bins.iter().map(|bin| bin.upper))?,
            numeric(stat.name(), self.bins.iter().map(|bin| bin.height))?,
            stat,
        )
        .value_dimension(name)
        .height_dimension(stat.name());
        if let Some(curve) = &self.curve {
            if let crate::plots::HistogramComposite::KdeAndRug(kde) =
                source.histogram_composite_spec()
            {
                let (x, y) = if let Some((x, y)) = kde.get_precomputed() {
                    (x.clone(), y.clone())
                } else {
                    (
                        numeric(name, curve.iter().map(|p| p.x))?,
                        numeric("density", curve.iter().map(|p| p.y))?,
                    )
                };
                geometry = geometry.kde(x, y);
            }
        }
        if !self.rugs.is_empty() {
            geometry = geometry.rug(
                numeric(name, self.rugs.iter().map(|r| r.x))?,
                numeric("baseline", self.rugs.iter().map(|r| r.baseline))?,
                numeric("top", self.rugs.iter().map(|r| r.top))?,
            );
        }
        Ok(geometry)
    }

    fn result_bins(
        &self,
        geometry: &HistogramGeometry,
        originals: &[DataValue],
        data: crate::data::PlotData<'_, '_>,
        owner: &ElementRef,
    ) -> Result<(StatResult, Option<ExactInteger>)> {
        let bins = geometry.get_bins();
        let stat = bins.bin_stat();
        let mut columns = Vec::new();
        crate::data::source::reserve_source(&mut columns, 10)?;
        let mut push_numeric = |field: BinField, values: NumericValues| {
            columns.push((field.into(), DataPayload::Numeric(values)));
        };
        push_numeric(BinField::Lower, bins.bin_lower().clone());
        push_numeric(BinField::Upper, bins.bin_upper().clone());
        push_numeric(
            BinField::Center,
            numeric(
                "center",
                self.bins.iter().map(|bin| bin.lower.midpoint(bin.upper)),
            )?,
        );
        push_numeric(
            BinField::Width,
            nullable_column(
                "width",
                self.bins.iter().map(|bin| finite(bin.upper - bin.lower)),
            )?,
        );

        let (members, denominator) = if let Some(contributions) = &self.contributions {
            let samples = crate::data::select_value(originals, DataRole::Samples.into())?;
            let members =
                crate::data::source::collect_source(contributions.members.iter().map(|slots| {
                    Ok(Some(SourceMembers::from_slots(
                        &[&samples],
                        slots.iter().map(|&row| data.row_index(row)),
                    )?))
                }))?;
            let n = contributions.total;
            let counts = IntegerValues::new(
                "count",
                contributions.counts.iter().copied().map(ExactInteger::from),
            )?;
            let fraction = |count: usize| count as f64 / n as f64;
            push_numeric(
                BinField::Probability,
                if stat == HistogramStat::Probability {
                    bins.bin_height().clone()
                } else {
                    numeric(
                        "probability",
                        contributions.counts.iter().map(|&count| fraction(count)),
                    )?
                },
            );
            push_numeric(
                BinField::Percent,
                numeric(
                    "percent",
                    contributions
                        .counts
                        .iter()
                        .map(|&count| 100.0 * fraction(count)),
                )?,
            );
            push_numeric(
                BinField::Frequency,
                nullable_column(
                    "frequency",
                    contributions
                        .counts
                        .iter()
                        .zip(&self.bins)
                        .map(|(&count, bin)| finite(count as f64 / (bin.upper - bin.lower))),
                )?,
            );
            push_numeric(
                BinField::Density,
                if stat == HistogramStat::Density {
                    bins.bin_height().clone()
                } else {
                    nullable_column(
                        "density",
                        contributions
                            .counts
                            .iter()
                            .zip(&self.bins)
                            .map(|(&count, bin)| finite(fraction(count) / (bin.upper - bin.lower))),
                    )?
                },
            );
            columns.push((BinField::Count.into(), DataPayload::Integer(counts.clone())));
            columns.push((BinField::Mass.into(), DataPayload::Integer(counts)));
            (members, Some(ExactInteger::from(n)))
        } else {
            let supplied = crate::data::select_value(originals, DataRole::Geometry.into())?;
            let domain = &supplied.info().domains()[0];
            let members = supplied_members(domain)?;
            push_numeric(stat_field(stat), bins.bin_height().clone());
            (members, None)
        };
        Ok((
            StatResult::single_domain(owner, None, columns, members)?,
            denominator,
        ))
    }

    pub(crate) fn scientific_result(
        &self,
        source: &PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        owner: &ElementRef,
    ) -> Result<HistogramResult> {
        let geometry = self.result_geometry(source, data)?;
        let originals = source.primary_layer_data(&owner.declaration());
        let (bins, denominator) = self.result_bins(&geometry, &originals, data, owner)?;
        let mut domains = bins.result_domains().clone();
        let supplied = originals
            .iter()
            .find(|value| value.info().role() == Some(DataRole::Geometry));
        let samples = originals
            .iter()
            .find(|value| value.info().role() == Some(DataRole::Samples));

        if let Some((x, y)) = geometry
            .get_kde()
            .and_then(crate::plots::HistogramKde::get_precomputed)
        {
            let members = if let Some(supplied) = supplied {
                // Actual geometry declaration order: bins, optional KDE, optional rug.
                supplied_members(&supplied.info().domains()[1])?
            } else if self.kde_bandwidth.is_some() {
                let whole = SourceMembers::from_slots(
                    &[samples.expect("actual internal KDE sample role")],
                    (0..data.height()).map(|row| data.row_index(row)),
                )?;
                crate::data::source::collect_source((0..x.len()).map(|_| Ok(Some(whole.clone()))))?
            } else {
                let kde = crate::data::select_value(&originals, DataRole::Kde.into())?;
                supplied_members(&kde.info().domains()[0])?
            };
            push_numeric_domain(
                &mut domains,
                owner,
                &[("kde_x", x), ("kde_density", y)],
                members,
            )?;
        }
        if let Some(rug) = geometry.get_rug() {
            let members = if let Some(supplied) = supplied {
                supplied_members(
                    supplied
                        .info()
                        .domains()
                        .last()
                        .expect("actual supplied rug domain"),
                )?
            } else {
                let samples = samples.expect("actual generated rug sample role");
                crate::data::source::collect_source((0..rug.rug_x().len()).map(|row| {
                    Ok(Some(SourceMembers::from_slots(
                        &[samples],
                        [data.row_index(row)],
                    )?))
                }))?
            };
            push_numeric_domain(
                &mut domains,
                owner,
                &[
                    ("rug_x", rug.rug_x()),
                    ("rug_baseline", rug.rug_baseline()),
                    ("rug_top", rug.rug_top()),
                ],
                members,
            )?;
        }
        Ok(HistogramResult(crate::data::source::source_arc(
            HistogramData {
                geometry,
                bins,
                denominator,
                kde_bandwidth: self.kde_bandwidth,
                domains,
            },
        )?))
    }
}

impl crate::Plot<crate::kind::Histogram> {
    /// Prepare scientific histogram bins without a figure, font or file.
    pub fn stat_result(&self) -> Result<HistogramResult> {
        self.stat_result_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Prepare the root scientific histogram with the supplied operation options.
    pub fn stat_result_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<HistogramResult> {
        self.stat_result_in_with_operation(&crate::layout::PanelPath::root(), options)
    }

    /// Prepare the histogram in an explicitly selected actual facet panel.
    pub fn stat_result_in(&self, panel: &crate::layout::PanelPath) -> Result<HistogramResult> {
        self.stat_result_in_with_operation(panel, &crate::operation::OperationOptions::default())
    }

    /// Prepare one actual panel's scientific result with per-call resource options.
    pub fn stat_result_in_with_operation(
        &self,
        panel: &crate::layout::PanelPath,
        options: &crate::operation::OperationOptions,
    ) -> Result<HistogramResult> {
        let source = self.description();
        crate::orchestrator::science::with_scope(source, panel, options, |data, layer| {
            let theme = source.resolve_theme()?;
            let (marks, _) = HistogramSemantics::new(source, data, &theme)?;
            marks.scientific_result(source, data, layer)
        })
    }
}
