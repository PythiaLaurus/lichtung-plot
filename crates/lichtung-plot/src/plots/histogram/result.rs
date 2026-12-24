//! Scientific readback of the actual prepared bins and auxiliary domains.

use std::sync::Arc;

use super::{
    groups::{self, Selection},
    HistogramSemantics, Plan, Series,
};
use crate::data::{group_key::CollectiveKeys, GroupKey};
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
        BinField, Cumulative, DistributionMass, HistogramStat, StatResult,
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
    cumulative: Cumulative,
    closure: Option<crate::stats::BinClosure>,
    space: crate::stats::BinSpace,
    measure: crate::stats::BinMeasure,
    bins: StatResult,
    denominator: Option<DistributionMass>,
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
    /// Scientific coordinate of the bin table, before display conversion.
    pub fn bin_space(&self) -> crate::stats::BinSpace {
        self.0.space
    }

    /// Width measure of density and frequency.
    pub fn bin_measure(&self) -> crate::stats::BinMeasure {
        self.0.measure
    }

    /// Interior tie rule in the original sample coordinate.
    /// Supplied bin heights have no sample assignment rule.
    pub fn bin_closure(&self) -> Option<crate::stats::BinClosure> {
        self.0.closure
    }

    /// Inclusive scan direction in the original position coordinate.
    pub fn cumulative(&self) -> Cumulative {
        self.0.cumulative
    }

    /// Meaning of the actual bin heights.
    pub fn bin_stat(&self) -> HistogramStat {
        self.0.geometry.get_bins().bin_stat()
    }
    /// Admitted count or sum of weights in the normalization population, if known.
    pub fn denominator(&self) -> Option<&DistributionMass> {
        self.0.denominator.as_ref()
    }
    /// Fitted bandwidth of the internally computed KDE, if any.
    pub fn kde_bandwidth(&self) -> Option<f64> {
        self.0.kde_bandwidth
    }
    /// Physical difference unit of the internally computed KDE bandwidth.
    /// Nonlinear display conversions retain the original kernel unit.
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

fn sample_inputs(originals: &[DataValue]) -> Vec<&DataValue> {
    originals
        .iter()
        .filter(|v| {
            matches!(
                v.info().role(),
                Some(DataRole::Samples | DataRole::X | DataRole::Weights)
            )
        })
        .collect()
}

fn supplied_members(domain: &DataDomainInfo, reverse: bool) -> Result<Vec<Option<SourceMembers>>> {
    crate::data::source::collect_source((0..domain.shape()[0]).map(|slot| {
        let source = if reverse {
            domain.shape()[0] - 1 - slot
        } else {
            slot
        };
        Ok(Some(SourceMembers::from_domains(&[domain], [source])?))
    }))
}

fn stat_field(stat: HistogramStat) -> BinField {
    match stat {
        HistogramStat::Count => BinField::Mass,
        HistogramStat::Frequency => BinField::Frequency,
        HistogramStat::Percent => BinField::Percent,
        HistogramStat::Probability => BinField::Probability,
        HistogramStat::Density => BinField::Density,
    }
}

fn push_numeric_domain(
    domains: &mut ResultDomains,
    owner: &ElementRef,
    group: Option<&GroupKey>,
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
    domains.push(owner, group, components, members)?;
    Ok(())
}

impl Series {
    fn decreasing(&self) -> bool {
        self.measure
            .as_ref()
            .is_some_and(|m| m.position.is_decreasing())
    }

    fn geometry_without_position(&self, input: &HistogramGeometry) -> Result<HistogramGeometry> {
        let mut geometry = input.clone();
        if let Some(unit) = &self.height_unit {
            let bins = input.get_bins();
            geometry.replace_bins(
                bins.bin_lower().clone(),
                bins.bin_upper().clone(),
                bins.bin_height()
                    .measured_result(self.bins.iter().map(|b| b.height), unit)?,
            );
            if let (Some((x, y)), Some(curve)) = (
                input
                    .get_kde()
                    .and_then(crate::plots::HistogramKde::get_precomputed),
                &self.curve,
            ) {
                geometry.set_kde(
                    x.clone(),
                    y.measured_result(curve.iter().map(|p| p.y), unit)?,
                );
            }
            if let Some(rug) = input.get_rug() {
                geometry.set_rug(
                    rug.rug_x().clone(),
                    rug.rug_baseline()
                        .measured_result(self.rugs.iter().map(|r| r.baseline), unit)?,
                    rug.rug_top()
                        .measured_result(self.rugs.iter().map(|r| r.top), unit)?,
                );
            }
        } else if self.cumulative != Cumulative::Off {
            let bins = input.get_bins();
            geometry.replace_bins(
                bins.bin_lower().clone(),
                bins.bin_upper().clone(),
                numeric("cumulative", self.bins.iter().map(|b| b.height))?,
            );
        }
        Ok(geometry)
    }

    fn sampled_geometry(&self, source: &PlotDescription, name: &str) -> Result<HistogramGeometry> {
        let position = self.measure.as_ref().map(|m| m.position.target());
        let height = self.height_unit.as_ref();
        let stat = self.cumulative.height(source.histogram_stat_spec());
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
        Ok(
            if self.bin_measure == crate::stats::BinMeasure::Transformed
                && matches!(stat, HistogramStat::Frequency | HistogramStat::Density)
            {
                geometry.decade_widths(
                    numeric("decade_widths", self.bin_table().widths())?
                        .unit(&crate::units::Unit::parse("decade")?.difference()?)?,
                )
            } else {
                geometry
            },
        )
    }

    fn result_geometry(
        &self,
        source: &PlotDescription,
        data: crate::data::PlotData<'_, '_>,
    ) -> Result<HistogramGeometry> {
        let supplied = source.histogram_geometry_input();
        let units = self.measure.as_deref();
        let position = units.map(|m| m.position.target());
        let height = self.height_unit.as_ref();
        let (mut geometry, name, kde) = if let Some(input) = supplied {
            let Some(m) = units else {
                return self.geometry_without_position(input);
            };
            let geometry = m.bin_geometry(input, &self.bins)?;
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
            let geometry = self.sampled_geometry(source, name)?;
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
                        m.ordered_column(x, curve.iter().map(|p| p.x), m.position.target())?,
                        m.ordered_column(y, curve.iter().map(|p| p.y), m.height.target())?,
                    )
                } else if self.bin_measure == crate::stats::BinMeasure::Transformed {
                    (
                        x.clone(),
                        y.measured_result(
                            curve.iter().map(|p| p.y),
                            height.expect("per decade rate"),
                        )?,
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

    fn bin_table(&self) -> BinTable<'_> {
        BinTable {
            bins: Intervals::Drawn(&self.bins),
            contributions: self.contributions.as_ref(),
            cumulative: self.cumulative,
            supplied_original: self.supplied_original.as_ref(),
            decreasing: self.decreasing(),
            measured_widths: self.measured_widths.as_deref(),
            statistical_edges: self.statistical_edges.as_deref(),
            units: super::BinUnits {
                position: self.measure.as_ref().map(|m| m.position.target()),
                mass: self.mass_unit.as_ref(),
                measure: self.bin_measure,
                log: self.statistical_edges.is_some(),
            },
        }
    }
}

/// Estimated layer bins share endpoints. Display bins may have independent
/// edges after unit conversion or when supplied by a caller.
#[derive(Clone, Copy)]
pub(super) enum Intervals<'a> {
    Drawn(&'a [super::Bin]),
    Edges(&'a [f64]),
}

impl Intervals<'_> {
    fn len(self) -> usize {
        match self {
            Self::Drawn(bins) => bins.len(),
            Self::Edges(edges) => edges.len() - 1,
        }
    }

    fn bounds(self, i: usize) -> (f64, f64) {
        match self {
            Self::Drawn(bins) => (bins[i].lower, bins[i].upper),
            Self::Edges(edges) => (edges[i], edges[i + 1]),
        }
    }

    fn iter(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        (0..self.len()).map(move |i| self.bounds(i))
    }
}

/// The scientific inputs common to estimated and supplied bin tables.
/// Geometry can preserve already-converted displayed heights; a statistical
/// layer has no displayed height and computes every field from the masses.
pub(super) struct BinTable<'a> {
    pub(super) bins: Intervals<'a>,
    pub(super) contributions: Option<&'a super::HistogramContributions>,
    pub(super) cumulative: Cumulative,
    pub(super) supplied_original: Option<&'a (HistogramStat, NumericValues)>,
    pub(super) decreasing: bool,
    pub(super) measured_widths: Option<&'a [f64]>,
    pub(super) statistical_edges: Option<&'a super::space::LogGrid>,
    pub(super) units: super::BinUnits<'a>,
}

impl BinTable<'_> {
    fn measure_bin_fields(
        &self,
        columns: &mut [(crate::stats::StatField, DataPayload)],
    ) -> Result<()> {
        for (field, payload) in columns {
            let (crate::stats::StatField::Bin(field), DataPayload::Numeric(value)) =
                (field, payload)
            else {
                continue;
            };
            // An undeclared numeric weight has no inferred count unit.
            if matches!(field, BinField::Mass | BinField::CumulativeMass)
                && self.contributions.is_some()
            {
                continue;
            }
            if value.get_unit().is_none() {
                if let Some(unit) = self.units.field(*field)? {
                    *value = value.with_default_unit(&unit);
                }
            }
        }
        Ok(())
    }

    fn widths(&self) -> impl Iterator<Item = f64> + '_ {
        self.bins.iter().enumerate().map(|(slot, bin)| {
            if self.units.measure == crate::stats::BinMeasure::Transformed {
                if let Some(edges) = &self.statistical_edges {
                    let k = if self.decreasing {
                        self.bins.len() - 1 - slot
                    } else {
                        slot
                    };
                    return edges.widths[k];
                }
            }
            self.measured_widths
                .map_or_else(|| bin.1 - bin.0, |widths| widths[slot])
        })
    }

    fn running_fields(
        &self,
        mass: &super::mass::Masses,
        columns: &mut Vec<(crate::stats::StatField, DataPayload)>,
    ) -> Result<()> {
        if self.cumulative == Cumulative::Off {
            return Ok(());
        }
        // The per-bin masses are now in ascending display order. Recover
        // the authored direction when the physical equivalency decreases.
        let direction = match (self.cumulative, self.decreasing) {
            (Cumulative::Forward, true) => Cumulative::Reverse,
            (Cumulative::Reverse, true) => Cumulative::Forward,
            (d, _) => d,
        };
        let column = |field: BinField, stat| -> Result<NumericValues> {
            Ok(NumericValues::nullable(
                field.name(),
                mass.accumulated(direction, stat)?,
            ))
        };
        let amount = if mass.weighted() {
            DataPayload::Numeric(measured(
                column(BinField::CumulativeMass, HistogramStat::Count)?,
                self.units.mass,
            )?)
        } else {
            let counts = mass.scan(direction, |n, _| Ok(ExactInteger::from(n)))?;
            DataPayload::Integer(IntegerValues::new("cumulative_mass", counts)?)
        };
        columns.push((BinField::CumulativeMass.into(), amount));
        for (field, stat) in [
            (BinField::CumulativeProbability, HistogramStat::Probability),
            (BinField::CumulativePercent, HistogramStat::Percent),
        ] {
            columns.push((field.into(), DataPayload::Numeric(column(field, stat)?)));
        }
        Ok(())
    }

    fn grouping_fields(
        &self,
        keys: &CollectiveKeys,
        columns: &mut Vec<(crate::stats::StatField, DataPayload)>,
    ) -> Result<()> {
        for (field, key) in [
            (BinField::Group, keys.group.as_ref()),
            (BinField::Hue, keys.hue.as_ref()),
        ] {
            if let Some(key) = key {
                crate::data::source::reserve_source(columns, 1)?;
                columns.push((field.into(), key.column(self.bins.len())?));
            }
        }
        Ok(())
    }

    fn coordinate_fields(
        &self,
        geometry: Option<&HistogramGeometry>,
        columns: &mut Vec<(crate::stats::StatField, DataPayload)>,
    ) -> Result<()> {
        let mut push_numeric = |field: BinField, values: NumericValues| {
            columns.push((field.into(), DataPayload::Numeric(values)));
        };
        if let Some(edges) = self.statistical_edges {
            let position = crate::units::Unit::parse("decade")?;
            let width = position.difference()?;
            let intervals = || {
                self.bins.iter().enumerate().map(|(i, _)| {
                    let k = if self.decreasing {
                        self.bins.len() - 1 - i
                    } else {
                        i
                    };
                    (edges.nodes[k], edges.nodes[k + 1], edges.widths[k])
                })
            };
            for (name, field) in [
                ("lower", BinField::Lower),
                ("upper", BinField::Upper),
                ("center", BinField::Center),
                ("width", BinField::Width),
            ] {
                let unit = if field == BinField::Width {
                    &width
                } else {
                    &position
                };
                let values = numeric(
                    name,
                    intervals().map(|(lo, hi, span)| match field {
                        BinField::Lower => lo,
                        BinField::Upper => hi,
                        BinField::Center => lo.midpoint(hi),
                        BinField::Width => span,
                        _ => unreachable!("coordinate field"),
                    }),
                )?;
                push_numeric(field, values.unit(unit)?);
            }
        } else {
            if let Some(geometry) = geometry {
                let bins = geometry.get_bins();
                push_numeric(BinField::Lower, bins.bin_lower().clone());
                push_numeric(BinField::Upper, bins.bin_upper().clone());
            } else {
                push_numeric(
                    BinField::Lower,
                    numeric("bin_lower", self.bins.iter().map(|b| b.0))?,
                );
                push_numeric(
                    BinField::Upper,
                    numeric("bin_upper", self.bins.iter().map(|b| b.1))?,
                );
            }
            push_numeric(
                BinField::Center,
                numeric("center", self.bins.iter().map(|bin| bin.0.midpoint(bin.1)))?,
            );
            push_numeric(
                BinField::Width,
                nullable_column("width", self.widths().map(finite))?,
            );
        }
        Ok(())
    }

    pub(super) fn result_bins(
        &self,
        geometry: Option<&HistogramGeometry>,
        originals: &[DataValue],
        keys: &CollectiveKeys,
        owner: &ElementRef,
    ) -> Result<(StatResult, Option<DistributionMass>)> {
        let display = geometry.map(HistogramGeometry::get_bins);
        let mut columns = Vec::new();
        crate::data::source::reserve_source(&mut columns, 15)?;
        self.coordinate_fields(geometry, &mut columns)?;
        let mut push_numeric = |field: BinField, values: NumericValues| {
            columns.push((field.into(), DataPayload::Numeric(values)));
        };
        let (members, denominator) = if let Some(contributions) = self.contributions {
            let inputs = sample_inputs(originals);
            let members =
                crate::data::source::collect_source(contributions.members.iter().map(|slots| {
                    Ok(Some(SourceMembers::from_slots(
                        &inputs,
                        slots.iter().copied(),
                    )?))
                }))?;
            let mass = &contributions.mass;
            let counts =
                IntegerValues::new("count", mass.counts.iter().copied().map(ExactInteger::from))?;
            for field in [
                HistogramStat::Probability,
                HistogramStat::Percent,
                HistogramStat::Frequency,
                HistogramStat::Density,
            ] {
                let column = if let Some(bins) =
                    display.filter(|b| b.bin_stat() == field && self.cumulative == Cumulative::Off)
                {
                    bins.bin_height().clone()
                } else {
                    nullable_column(
                        field.name(),
                        self.widths()
                            .enumerate()
                            .map(|(i, width)| mass.bin_value(i, field, width, self.bins.bounds(i))),
                    )?
                };
                push_numeric(stat_field(field), column);
            }
            columns.push((BinField::Count.into(), DataPayload::Integer(counts.clone())));
            let mass_field = if mass.weighted() {
                let values = nullable_column(
                    "mass",
                    (0..self.bins.len()).map(|i| mass.value(i, HistogramStat::Count, 1.)),
                )?;
                DataPayload::Numeric(measured(values, self.units.mass)?)
            } else {
                DataPayload::Integer(counts)
            };
            columns.push((BinField::Mass.into(), mass_field));
            self.running_fields(mass, &mut columns)?;
            (members, Some(mass.denominator()?))
        } else {
            let bins = display.expect("supplied bins require geometry");
            let stat = bins.bin_stat();
            let supplied = crate::data::select_value(originals, DataRole::Geometry.into())?;
            let domain = &supplied.info().domains()[0];
            let members = supplied_members(domain, self.decreasing)?;
            if let Some((raw, heights)) = self.supplied_original {
                push_numeric(stat_field(*raw), heights.clone());
                let field = match stat {
                    HistogramStat::Count => BinField::CumulativeMass,
                    HistogramStat::Percent => BinField::CumulativePercent,
                    HistogramStat::Probability => BinField::CumulativeProbability,
                    _ => unreachable!("rates are integrated before readback"),
                };
                push_numeric(field, bins.bin_height().clone());
            } else {
                push_numeric(stat_field(stat), bins.bin_height().clone());
            }
            (members, None)
        };
        self.grouping_fields(keys, &mut columns)?;
        self.measure_bin_fields(&mut columns)?;
        Ok((
            StatResult::single_domain(owner, keys.key().as_ref(), columns, members)?,
            denominator,
        ))
    }
}
impl Series {
    fn scientific_result(
        &self,
        source: &PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        owner: &ElementRef,
    ) -> Result<HistogramResult> {
        let mut geometry = self.result_geometry(source, data)?;
        if self.cumulative != Cumulative::Off {
            geometry.accumulated(
                self.cumulative.height(source.histogram_stat_spec()),
                source.cumulative_label(),
            );
        }
        let originals = source.primary_layer_data(&owner.declaration());
        let keys = CollectiveKeys::new(source, &self.identity)?;
        let (bins, denominator) =
            self.bin_table()
                .result_bins(Some(&geometry), &originals, &keys, owner)?;
        let group = keys.key();
        let group = group.as_ref();
        let mut domains = bins.result_domains().clone();
        let supplied = originals
            .iter()
            .find(|value| value.info().role() == Some(DataRole::Geometry));
        let inputs = sample_inputs(&originals);

        if let Some((x, y)) = geometry
            .get_kde()
            .and_then(crate::plots::HistogramKde::get_precomputed)
        {
            let members = if let Some(supplied) = supplied {
                // Actual geometry declaration order: bins, optional KDE, optional rug.
                supplied_members(&supplied.info().domains()[1], self.decreasing())?
            } else if matches!(
                source.histogram_composite_spec(),
                crate::plots::HistogramComposite::KdeAndRug(crate::plots::HistogramKde::Internal)
            ) {
                let whole =
                    SourceMembers::from_slots(&inputs, self.composite_slots.iter().copied())?;
                crate::data::source::collect_source((0..x.len()).map(|_| Ok(Some(whole.clone()))))?
            } else {
                let kde = crate::data::select_value(&originals, DataRole::Kde.into())?;
                supplied_members(&kde.info().domains()[0], self.decreasing())?
            };
            push_numeric_domain(
                &mut domains,
                owner,
                group,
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
                    false,
                )?
            } else {
                crate::data::source::collect_source(
                    self.composite_slots
                        .iter()
                        .map(|&slot| Ok(Some(SourceMembers::from_slots(&inputs, [slot])?))),
                )?
            };
            push_numeric_domain(
                &mut domains,
                owner,
                group,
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
                cumulative: self.cumulative,
                space: source.payload.histogram_space,
                measure: self.bin_measure,
                closure: supplied
                    .is_none()
                    .then_some(source.payload.histogram_bin_closure),
                bins,
                denominator,
                kde_bandwidth: self.kde_bandwidth,
                kde_bandwidth_unit: self
                    .kde_bandwidth
                    .and_then(|_| self.measure.as_ref().map(|m| m.bandwidth.target().clone())),
                domains,
            },
        )?))
    }
}

impl HistogramSemantics {
    pub(crate) fn scientific_results(
        &self,
        source: &PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        layer: &ElementRef,
    ) -> Result<Vec<HistogramResult>> {
        crate::data::source::collect_source(
            self.series
                .iter()
                .map(|s| s.scientific_result(source, data, layer)),
        )
    }

    fn selected_result(
        source: &PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        layer: &ElementRef,
        selection: Selection<'_>,
    ) -> Result<HistogramResult> {
        let [sample] = groups::partition(source, data, selection)?
            .try_into()
            .map_err(|samples: Vec<groups::Sample>| {
                if samples.is_empty() {
                    groups::selection_missing(selection)
                } else {
                    Error::Render("histogram selection produced multiple samples".into())
                }
            })?;
        let plan = Plan::train_selected(source, &sample.slots)?;
        let theme = source.resolve_theme()?;
        Series::new(source, data, &theme, plan.as_ref(), sample)?
            .scientific_result(source, data, layer)
    }
}

crate::orchestrator::science::stat_result_api!(
    Histogram,
    HistogramResult,
    |source, data, layer| HistogramSemantics::selected_result(
        source,
        data,
        layer,
        Selection::Unique(layer)
    )
);

impl crate::Plot<crate::kind::Histogram> {
    /// Compute one observed group, using the declared populations for edges and mass.
    pub fn stat_result_group(
        &self,
        panel: &crate::layout::PanelPath,
        group: &GroupKey,
    ) -> Result<HistogramResult> {
        self.stat_result_group_with_operation(
            panel,
            group,
            &crate::operation::OperationOptions::default(),
        )
    }
    /// Compute one group with explicit per-call resource and cancellation options.
    pub fn stat_result_group_with_operation(
        &self,
        panel: &crate::layout::PanelPath,
        group: &GroupKey,
        options: &crate::operation::OperationOptions,
    ) -> Result<HistogramResult> {
        crate::orchestrator::science::with_scope(
            self.description(),
            panel,
            options,
            |source, data, layer| {
                HistogramSemantics::selected_result(source, data, layer, Selection::Group(group))
            },
        )
    }
}
