//! Learn edges and normalization from separate partitions of the source.
//! This stage never evaluates a kernel or selects a bandwidth.
use super::{mass::Total, space::Edges};
use crate::{
    builder::PlotDescription,
    data::{
        source::{collect_source, push_source, reserve_source},
        GroupDimension, RawKey,
    },
    input::PlotInput,
    stats::{
        DistributionNormalization, DistributionScope, HistogramBins, Partition, PopulationKeys,
        SampleRows, SampleView,
    },
    units::Unit,
    Error, Result,
};

pub(crate) struct Plan {
    rows: Vec<(usize, usize)>,
    edges: Vec<Option<Edges>>,
    per_transformed: bool,
    pools: Vec<Total>,
}

#[derive(Clone, Copy)]
pub(super) struct Population<'a> {
    pub edges: &'a Edges,
    pub per_transformed: bool,
    pub denominator: &'a Total,
}

struct Partitioned {
    rows: Vec<(usize, usize)>,
    members: Vec<Vec<usize>>,
    class_dimensions: Vec<Vec<(GroupDimension, RawKey)>>,
    pools: Vec<Total>,
}

struct Demand {
    edges: Vec<bool>,
    pools: Vec<bool>,
}

struct EdgeTrainer<'a> {
    source: &'a PlotDescription,
    values: &'a [f64],
    rule: &'a HistogramBins,
    space: crate::stats::BinSpace,
    unit: Option<&'a Unit>,
}

impl Plan {
    pub(crate) fn train(source: &PlotDescription) -> Result<Option<Self>> {
        Self::train_with(source, None)
    }

    pub(crate) fn train_selected(
        source: &PlotDescription,
        required_slots: &[usize],
    ) -> Result<Option<Self>> {
        Self::train_with(source, Some(required_slots))
    }

    fn train_with(
        source: &PlotDescription,
        required_slots: Option<&[usize]>,
    ) -> Result<Option<Self>> {
        let PlotInput::Histogram { input } = source.payload.input.as_ref() else {
            return Ok(None);
        };
        let Some(values) = input.samples_input() else {
            return Ok(None);
        };
        let space = source.payload.histogram_space;
        let scope = &source.payload.histogram_bin_scope;
        let norm = &source.payload.distribution_normalization;
        let rule = source.histogram_bins_spec();
        let callback_rule = rule.function_rule();
        if !callback_rule
            && *scope == DistributionScope::Panel
            && *norm == DistributionNormalization::WithinGroup
            && space == crate::stats::BinSpace::Data
            && source.hue_col().is_none()
            && source.group_col().is_none()
        {
            return Ok(None);
        }
        let values = crate::data::strict_source_f64(values, source.source_row_map(), "histogram")?;
        let fit = super::super::kde::WidthFit::axis(source, 0);
        Self::validate_samples(source, &values, &fit, rule, space)?;
        let fixed_edges = match rule {
            HistogramBins::Edges(edges) => Some(edges.as_slice()),
            _ => None,
        };
        let partitioned = Self::partition_samples(
            source,
            &values,
            scope,
            norm,
            fixed_edges,
            callback_rule,
            input.weights().is_some(),
        )?;
        let edge_count = if fixed_edges.is_some() {
            1
        } else {
            partitioned.members.len()
        };
        let demand = Self::demanded_scopes(
            rule,
            edge_count,
            &partitioned.rows,
            partitioned.pools.len(),
            required_slots,
        )?;
        let trainer = EdgeTrainer {
            source,
            values: &values,
            rule,
            space,
            unit: fit.unit,
        };
        let edges = trainer.train_edges(&partitioned, &demand, fixed_edges)?;
        let Partitioned {
            rows, mut pools, ..
        } = partitioned;
        Self::accumulate_denominators(&values, &fit, rule, &edges, &demand, &rows, &mut pools)?;
        Ok(Some(Self {
            rows,
            edges,
            per_transformed: source.payload.histogram_measure
                == crate::stats::BinMeasure::Transformed,
            pools,
        }))
    }

    fn validate_samples(
        source: &PlotDescription,
        values: &[f64],
        fit: &super::super::kde::WidthFit<'_>,
        rule: &HistogramBins,
        space: crate::stats::BinSpace,
    ) -> Result<()> {
        // Validate the complete sample and any weights before grouping or
        // invoking a width/edge function. Zero-weight rows train edges too.
        for (slot, &x) in values.iter().enumerate() {
            crate::operation::check()?;
            let location = || crate::data::ObservationLocation::from_source(source, slot);
            if matches!(space, crate::stats::BinSpace::Log10 { .. }) && x <= 0. {
                return Err(Error::Data(
                    format!(
                        "histogram: log10 requires positive samples; got {x} at {}",
                        location()
                    )
                    .into(),
                ));
            }
            if matches!(rule, HistogramBins::Integers) {
                super::spacing::check_integer(x, location())?;
            }
            let _ = fit.weight(slot)?;
        }
        Ok(())
    }

    fn partition_samples(
        source: &PlotDescription,
        values: &[f64],
        scope: &DistributionScope,
        norm: &DistributionNormalization,
        fixed_edges: Option<&[f64]>,
        callback_rule: bool,
        weighted: bool,
    ) -> Result<Partitioned> {
        let keys = PopulationKeys::new(source);
        let mut bins = Partition::new(&keys, scope)?;
        let mut denominators = Partition::new(&keys, &norm.scope())?;
        let mut members = Vec::new();
        let mut class_dimensions = Vec::new();
        let mut rows = Vec::new();
        let mut pools = Vec::new();
        reserve_source(&mut rows, values.len())?;
        for slot in 0..values.len() {
            crate::operation::check()?;
            let key = keys.row(slot)?;
            let edge = if fixed_edges.is_some() {
                0
            } else {
                bins.index(&key)?
            };
            let pool = denominators.index(&key)?;
            rows.push((edge, pool));
            if pool == pools.len() {
                push_source(&mut pools, Total::new(weighted))?;
            }
            if fixed_edges.is_none() {
                if edge == members.len() {
                    push_source(&mut members, Vec::new())?;
                    if callback_rule {
                        push_source(
                            &mut class_dimensions,
                            keys.partition_roles(bins.dimensions().iter().copied(), &key),
                        )?;
                    }
                }
                push_source(&mut members[edge], slot)?;
            }
        }
        Ok(Partitioned {
            rows,
            members,
            class_dimensions,
            pools,
        })
    }

    fn demanded_scopes(
        rule: &HistogramBins,
        edge_count: usize,
        rows: &[(usize, usize)],
        pool_count: usize,
        required_slots: Option<&[usize]>,
    ) -> Result<Demand> {
        let mut edges = Vec::new();
        reserve_source(&mut edges, edge_count)?;
        edges.resize(edge_count, false);
        let mut pools = Vec::new();
        reserve_source(&mut pools, pool_count)?;
        pools.resize(pool_count, false);
        if let Some(slots) = required_slots {
            for &slot in slots {
                crate::operation::check()?;
                let &(edge, pool) = rows.get(slot).ok_or_else(|| {
                    Error::Render("selected histogram slot is outside the source rows".into())
                })?;
                edges[edge] = true;
                pools[pool] = true;
            }
        } else {
            edges.fill(true);
            pools.fill(true);
        }
        if matches!(rule, HistogramBins::EdgesFunction(_)) {
            for &(edge, pool) in rows {
                crate::operation::check()?;
                if pools[pool] {
                    edges[edge] = true;
                }
            }
        }
        Ok(Demand { edges, pools })
    }

    fn accumulate_denominators(
        values: &[f64],
        fit: &super::super::kde::WidthFit<'_>,
        rule: &HistogramBins,
        edges: &[Option<Edges>],
        demand: &Demand,
        rows: &[(usize, usize)],
        pools: &mut [Total],
    ) -> Result<()> {
        let excludes_outside = matches!(
            rule,
            HistogramBins::Edges(_) | HistogramBins::EdgesFunction(_)
        );
        for (slot, &(edge, pool)) in rows.iter().enumerate() {
            crate::operation::check()?;
            if !demand.pools[pool] {
                continue;
            }
            let x = values[slot];
            if excludes_outside {
                let original = &edges[edge]
                    .as_ref()
                    .expect("demanded histogram denominator has trained edges")
                    .original;
                if x < original[0] || x > original[original.len() - 1] {
                    continue;
                }
            }
            let weight = fit.weight(slot)?;
            let _ = pools[pool].add(weight)?;
        }
        Ok(())
    }

    pub(super) fn resolve(&self, slot: usize) -> Population<'_> {
        let (edge, pool) = self.rows[slot];
        Population {
            edges: self.edges[edge]
                .as_ref()
                .expect("resolved histogram bin scope was trained"),
            per_transformed: self.per_transformed,
            denominator: &self.pools[pool],
        }
    }
}

impl EdgeTrainer<'_> {
    fn train_edges(
        &self,
        partitioned: &Partitioned,
        demand: &Demand,
        fixed_edges: Option<&[f64]>,
    ) -> Result<Vec<Option<Edges>>> {
        if let Some(edges) = fixed_edges {
            return Ok(vec![Some(Edges::explicit(edges, self.space)?)]);
        }
        let mut trained = Vec::new();
        reserve_source(&mut trained, partitioned.members.len())?;
        for (index, member_slots) in partitioned.members.iter().enumerate() {
            crate::operation::check()?;
            let edge = if self.rule.function_rule() && !demand.edges[index] {
                None
            } else {
                let dimensions = if self.rule.function_rule() {
                    partitioned.class_dimensions[index].as_slice()
                } else {
                    &[]
                };
                Some(self.train_edge(member_slots, dimensions)?)
            };
            trained.push(edge);
        }
        Ok(trained)
    }

    fn train_edge(
        &self,
        member_slots: &[usize],
        class_dimensions: &[(GroupDimension, RawKey)],
    ) -> Result<Edges> {
        let class_values = collect_source(member_slots.iter().map(|&slot| Ok(self.values[slot])))?;
        if !self.rule.function_rule() {
            return Edges::train(&class_values, self.rule, self.space);
        }
        let rows = SampleRows::distribution(self.source, member_slots)?;
        let view = SampleView {
            values: &class_values,
            rows: &rows,
            category: None,
            position: None,
            series: None,
            estimate: None,
            dimensions: class_dimensions,
            unit: self.unit,
        };
        match self.rule {
            HistogramBins::WidthFunction(width) => Edges::train(
                &class_values,
                &HistogramBins::Width(width.apply(&view)?),
                self.space,
            ),
            HistogramBins::EdgesFunction(edges) => {
                Edges::explicit(&edges.apply(&view)?, self.space)
            }
            _ => unreachable!("only a function rule takes a sample view"),
        }
    }
}
