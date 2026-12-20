//! Scientific readback of the actual prepared bins and auxiliary domains.

use std::sync::Arc;

use super::HistogramSemantics;
use crate::plots::distribution_units::measured;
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
    kde_bandwidth_unit: Option<crate::units::Unit>,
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
    /// Physical difference unit of the internally computed KDE bandwidth.
    pub fn kde_bandwidth_unit(&self) -> Option<&crate::units::Unit> {
        self.0.kde_bandwidth_unit.as_ref()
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
        DataComponentInfo::scientific_with_members(
            name,
            &DataPayload::Numeric((*value).clone()),
            &members,
        )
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
        let supplied = source.histogram_geometry_input();
        let units = self.measure.as_deref();
        let position = units.map(|m| m.position.target());
        let height = units.map(|m| m.height.target());
        let (mut geometry, name, kde) = if let Some(input) = supplied {
            let Some(m) = units else {
                return Ok(input.clone());
            };
            let mut geometry = input.clone();
            let bins = input.get_bins();
            geometry.replace_bins(
                bins.bin_lower()
                    .measured_result(self.bins.iter().map(|b| b.lower), m.position.target())?,
                bins.bin_upper()
                    .measured_result(self.bins.iter().map(|b| b.upper), m.position.target())?,
                bins.bin_height()
                    .measured_result(self.bins.iter().map(|b| b.height), m.height.target())?,
            );
            (geometry, input.get_value_dimension(), input.get_kde())
        } else {
            let name = source
                .x_col()
                .ok_or_else(|| Error::Render("histogram has no sample field".into()))?;
            let name = data.column(name)?.name();
            let name = if name.trim().is_empty() {
                "value"
            } else {
                name
            };
            let stat = source.histogram_stat_spec();
            let geometry = HistogramGeometry::bins(
                measured(
                    numeric("bin_lower", self.bins.iter().map(|bin| bin.lower))?,
                    position,
                )?,
                measured(
                    numeric("bin_upper", self.bins.iter().map(|bin| bin.upper))?,
                    position,
                )?,
                measured(
                    numeric(stat.name(), self.bins.iter().map(|bin| bin.height))?,
                    height,
                )?,
                stat,
            )
            .value_dimension(name)
            .height_dimension(stat.name());
            let kde = match source.histogram_composite_spec() {
                crate::plots::HistogramComposite::KdeAndRug(kde) => Some(kde),
                crate::plots::HistogramComposite::HistogramOnly => None,
            };
            (geometry, name, kde)
        };
        if let (Some(curve), Some(kde)) = (&self.curve, kde) {
            let (x, y) = if let Some((x, y)) = kde.get_precomputed() {
                if let Some(m) = units {
                    (
                        x.measured_result(curve.iter().map(|p| p.x), m.position.target())?,
                        y.measured_result(curve.iter().map(|p| p.y), m.height.target())?,
                    )
                } else {
                    (x.clone(), y.clone())
                }
            } else {
                (
                    measured(numeric(name, curve.iter().map(|p| p.x))?, position)?,
                    measured(numeric("density", curve.iter().map(|p| p.y))?, height)?,
                )
            };
            geometry.set_kde(x, y);
        }
        if let Some(rug) = supplied.and_then(HistogramGeometry::get_rug) {
            let m = units.expect("converted geometry");
            geometry.set_rug(
                rug.rug_x()
                    .measured_result(self.rugs.iter().map(|r| r.x), m.position.target())?,
                rug.rug_baseline()
                    .measured_result(self.rugs.iter().map(|r| r.baseline), m.height.target())?,
                rug.rug_top()
                    .measured_result(self.rugs.iter().map(|r| r.top), m.height.target())?,
            );
        } else if !self.rugs.is_empty() {
            geometry.set_rug(
                measured(numeric(name, self.rugs.iter().map(|r| r.x))?, position)?,
                measured(
                    numeric("baseline", self.rugs.iter().map(|r| r.baseline))?,
                    height,
                )?,
                measured(numeric("top", self.rugs.iter().map(|r| r.top))?, height)?,
            );
        }
        Ok(geometry)
    }

    fn measure_bin_fields(
        &self,
        columns: &mut [(crate::stats::StatField, DataPayload)],
    ) -> Result<()> {
        if let Some(units) = self.measure.as_deref() {
            for (field, payload) in columns {
                let (crate::stats::StatField::Bin(field), DataPayload::Numeric(value)) =
                    (field, payload)
                else {
                    continue;
                };
                if value.get_unit().is_some() {
                    continue;
                }
                let unit = match field {
                    BinField::Center | BinField::Lower | BinField::Upper => {
                        units.position.target().clone()
                    }
                    BinField::Width => units.width.target().clone(),
                    BinField::Count | BinField::Mass => crate::units::Unit::parse("count")?,
                    BinField::Probability => crate::units::Unit::parse("1")?,
                    BinField::Percent => crate::units::Unit::parse("%")?,
                    BinField::Frequency => {
                        crate::units::Unit::parse("count")?.div(units.width.target())?
                    }
                    BinField::Density => units.width.target().pow(-1)?,
                };
                *value = value.with_default_unit(&unit);
            }
        }
        Ok(())
    }

    fn widths(&self) -> impl Iterator<Item = f64> + '_ {
        self.bins.iter().enumerate().map(|(slot, bin)| {
            self.measured_widths
                .as_ref()
                .map_or_else(|| bin.upper - bin.lower, |widths| widths[slot])
        })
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
            nullable_column("width", self.widths().map(finite))?,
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
                        .zip(self.widths())
                        .map(|(&count, width)| finite(count as f64 / width)),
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
                            .zip(self.widths())
                            .map(|(&count, width)| finite(fraction(count) / width)),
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
        self.measure_bin_fields(&mut columns)?;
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
                kde_bandwidth_unit: self
                    .kde_bandwidth
                    .and_then(|_| self.measure.as_ref().map(|m| m.width.target().clone())),
                domains,
            },
        )?))
    }
}

crate::orchestrator::science::stat_result_api!(
    Histogram,
    HistogramResult,
    |source, data, layer| {
        let theme = source.resolve_theme()?;
        let (marks, _) = HistogramSemantics::new(source, data, &theme)?;
        marks.scientific_result(source, data, layer)
    }
);
