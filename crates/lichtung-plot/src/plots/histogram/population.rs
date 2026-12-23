//! Learn edges and normalization from separate partitions of the source.
//! This stage never evaluates a kernel or selects a bandwidth.
use super::{mass::Total, prepare_edges};
use crate::{
    builder::PlotDescription,
    data::source::{collect_source, push_source, reserve_source},
    input::PlotInput,
    stats::{
        DistributionNormalization, DistributionScope, HistogramBins, Partition, PopulationKeys,
    },
    Result,
};

pub(crate) struct Plan {
    rows: Vec<(usize, usize)>,
    edges: Vec<Vec<f64>>,
    pools: Vec<Total>,
}

#[derive(Clone, Copy)]
pub(super) struct Population<'a> {
    pub edges: &'a [f64],
    pub denominator: &'a Total,
}

impl Plan {
    pub(crate) fn train(source: &PlotDescription) -> Result<Option<Self>> {
        let PlotInput::Histogram { input } = source.payload.input.as_ref() else {
            return Ok(None);
        };
        let Some(values) = input.samples_input() else {
            return Ok(None);
        };
        let scope = &source.payload.histogram_bin_scope;
        let norm = &source.payload.distribution_normalization;
        if *scope == DistributionScope::Panel
            && *norm == DistributionNormalization::WithinGroup
            && source.hue_col().is_none()
            && source.group_col().is_none()
        {
            return Ok(None);
        }
        let keys = PopulationKeys::new(source);
        let mut bins = Partition::new(&keys, scope)?;
        let mut denominators = Partition::new(&keys, &norm.scope())?;
        let rule = source.histogram_bins_spec();
        let fixed = if let HistogramBins::Edges(edges) = rule {
            Some(edges.as_slice())
        } else {
            None
        };
        let mut members = Vec::new();
        let mut rows = Vec::new();
        let mut pools = Vec::new();
        reserve_source(&mut rows, values.len())?;
        let values = crate::data::strict_source_f64(values, source.source_row_map(), "histogram")?;
        let fit = super::super::kde::WidthFit::axis(source, 0);
        for (slot, x) in values.into_iter().enumerate() {
            crate::operation::check()?;
            let key = keys.row(slot)?;
            let edge = if fixed.is_some() {
                0
            } else {
                bins.index(&key)?
            };
            let pool = denominators.index(&key)?;
            rows.push((edge, pool));
            if pool == pools.len() {
                push_source(&mut pools, Total::new(input.weights().is_some()))?;
            }
            if edge == members.len() {
                push_source(&mut members, Vec::new())?;
            }
            let weight = fit.weight(slot)?;
            if let Some(edges) = fixed {
                // Explicit edges are shared even if their support admits no
                // rows in a particular panel.
                if x < edges[0] || x > edges[edges.len() - 1] {
                    continue;
                }
            } else {
                push_source(&mut members[edge], x)?;
            }
            let _ = pools[pool].add(weight)?;
        }
        let edges = if let Some(edges) = fixed {
            vec![collect_source(edges.iter().copied().map(Ok))?]
        } else {
            collect_source(members.into_iter().map(|v| prepare_edges(&v, rule)))?
        };
        Ok(Some(Self { rows, edges, pools }))
    }

    pub(super) fn resolve(&self, slot: usize) -> Population<'_> {
        let (edge, pool) = self.rows[slot];
        Population {
            edges: &self.edges[edge],
            denominator: &self.pools[pool],
        }
    }
}
