//! Fit each actual group once. Pool grid coordinates and mass independently.

use super::{density_support, supplied_grid, DensityPolicy, DensitySample};
use crate::{
    builder::PlotDescription,
    data::{
        source::{collect_source, reserve_source},
        RawKey,
    },
    numeric::binary::{signed_ratio, BinarySum},
    stats::{DistributionNormalization, DistributionScope, PopulationKeys},
    Error, Result,
};
use num_bigint::BigUint;
use std::collections::HashMap;

#[derive(Debug)]
pub(crate) struct Plan {
    row_groups: Vec<usize>,
    groups: Vec<Option<Fit>>,
    grids: Vec<Vec<f64>>,
    denominators: Vec<Mass>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Mass {
    pub count: usize,
    pub weight: Option<f64>,
}

impl Mass {
    pub(super) fn value(self) -> f64 {
        self.weight.unwrap_or(self.count as f64)
    }
}

#[derive(Debug)]
struct Fit {
    grid: usize,
    denominator: usize,
    width: Option<f64>,
    support: Option<(f64, f64)>,
    mass: Mass,
}

struct Group {
    sample: DensitySample,
    requested: bool,
    first: usize,
    count: usize,
    grid: usize,
    denominator: usize,
}

impl Group {
    fn fit(&self, total: Mass, policy: DensityPolicy<'_>) -> Result<Fit> {
        if total.value() <= 0. {
            let slot = self.first;
            return Err(Error::Data(format!(
                "density: normalization requires positive total weight for the population at slot {slot}"
            ).into()));
        }
        let (support, width, weight) = if self.sample.values.is_empty() {
            (None, None, Some(0.))
        } else {
            let (lo, hi, width, weight) = density_support(
                &self.sample.values,
                self.sample.weights.as_deref(),
                || format!("group at slot {}", self.first),
                policy,
            )?;
            (Some((lo, hi)), Some(width), weight)
        };
        Ok(Fit {
            grid: self.grid,
            denominator: self.denominator,
            width,
            support,
            mass: Mass {
                count: self.count,
                weight,
            },
        })
    }
}

#[derive(Default)]
struct Pool {
    count: usize,
    weight: Option<Box<BinarySum>>,
    needs_extent: bool,
}

impl Pool {
    fn add(&mut self, weight: Option<f64>) {
        self.count += 1;
        if let Some(w) = weight {
            self.weight
                .get_or_insert_with(|| Box::new(BinarySum::new()))
                .add_value(w);
        }
    }
    fn finish(self) -> Result<Mass> {
        let weight = self
            .weight
            .map(|sum| {
                signed_ratio(sum.finish(), BigUint::from(1_u8) << 1074).map_err(|_| {
                    Error::Data("density: pooled weight sum exceeds finite binary64".into())
                })
            })
            .transpose()?;
        Ok(Mass {
            count: self.count,
            weight,
        })
    }
}

#[derive(Default)]
struct Partition {
    classes: HashMap<Vec<RawKey>, usize>,
    dimensions: Vec<usize>,
}

fn push<T>(values: &mut Vec<T>, value: T) -> Result<()> {
    if values.len() == values.capacity() {
        reserve_source(values, values.len().max(1))?;
    }
    values.push(value);
    Ok(())
}

fn reserve_key<V>(map: &mut HashMap<Vec<RawKey>, V>) -> Result<()> {
    map.try_reserve(1)
        .map_err(|err| Error::Render(format!("density group storage: {err}").into()))
}

impl Partition {
    fn index(&mut self, row: &[RawKey]) -> Result<usize> {
        reserve_key(&mut self.classes)?;
        let key = self.dimensions.iter().map(|&i| row[i].clone()).collect();
        let next = self.classes.len();
        Ok(*self.classes.entry(key).or_insert(next))
    }
}

#[derive(Default)]
struct Coverage {
    members: Vec<usize>,
    requested: bool,
    bounds: Option<(f64, f64)>,
}
impl Coverage {
    fn include(&mut self, low: f64, high: f64) {
        self.bounds = Some(
            self.bounds
                .map_or((low, high), |(a, b)| (low.min(a), high.max(b))),
        );
    }
    fn nodes(
        &self,
        extents: &[Coverage],
        groups: &[Group],
        fits: &[Option<Fit>],
        policy: DensityPolicy<'_>,
    ) -> Result<Vec<f64>> {
        if !self.requested {
            return Ok(Vec::new());
        }
        if let Some(points) = policy.grid {
            return collect_source(points.iter().copied().map(Ok));
        }
        let mut span = Coverage {
            bounds: self.bounds.or(policy.domain.support),
            ..Coverage::default()
        };
        if span.bounds.is_none() {
            for &i in &self.members {
                crate::operation::check()?;
                if let Some((lo, hi)) = extents[groups[i].denominator].bounds {
                    span.include(lo, hi);
                }
            }
        }
        let (lo, hi) = span.bounds.ok_or_else(|| {
            Error::Data("density: no positive population for automatic grid".into())
        })?;
        let groups = self.members.iter().filter_map(|&i| {
            fits[i]
                .as_ref()?
                .width
                .map(|width| (groups[i].sample.values.as_slice(), width))
        });
        super::grid::shared_grid(groups, lo, hi, policy.kernel)
    }
}

type Selection<'a, 'op> = (
    crate::data::PlotData<'a, 'op>,
    Option<&'a crate::data::GroupKey>,
);

/// A read of one group still needs its whole denominator, but fitting
/// neighbors is only necessary when they determine automatic coordinates.
fn select(
    query: Option<Selection<'_, '_>>,
    keys: &PopulationKeys<'_>,
    row_groups: &[usize],
    groups: &mut [Group],
    classes: &mut [Coverage],
    pools: &mut [Pool],
    policy: DensityPolicy<'_>,
) -> Result<()> {
    if let Some((data, key)) = query {
        for i in 0..data.height() {
            crate::operation::check()?;
            let slot = data.row_index(i);
            let group = &mut groups[row_groups[slot]];
            if !group.requested && key.is_none_or(|k| keys.matches(slot, k)) {
                group.requested = true;
            }
        }
    }
    for class in classes {
        crate::operation::check()?;
        class.requested = class.members.iter().any(|&i| groups[i].requested);
        if !class.requested || policy.grid.is_some() {
            continue;
        }
        if class
            .members
            .iter()
            .all(|&i| groups[i].sample.values.is_empty())
            && policy.domain.support.is_none()
        {
            for &i in &class.members {
                pools[groups[i].denominator].needs_extent = true;
            }
        } else {
            for &i in &class.members {
                let group = &mut groups[i];
                group.requested |= !group.sample.values.is_empty();
            }
        }
    }
    for group in groups {
        if pools[group.denominator].needs_extent && !group.sample.values.is_empty() {
            group.requested = true;
        }
    }
    Ok(())
}

impl Plan {
    pub(crate) fn train(
        chart: &PlotDescription,
        query: Option<Selection<'_, '_>>,
    ) -> Result<Option<Self>> {
        let payload = &chart.payload;
        if payload.density_grid_scope == DistributionScope::Group
            && payload.density_normalization == DistributionNormalization::WithinGroup
        {
            return Ok(None);
        }
        let crate::input::PlotInput::Density {
            values, weights, ..
        } = payload.input.as_ref()
        else {
            return Ok(None);
        };
        let grid = supplied_grid(chart)?;
        let policy = DensityPolicy::from_chart(chart, grid.as_deref());
        let keys = PopulationKeys::new(chart);
        let mut grid_partition = Partition {
            dimensions: keys.resolve(&payload.density_grid_scope)?,
            ..Partition::default()
        };
        let mut denominator_partition = Partition {
            dimensions: keys.resolve(&payload.density_normalization.scope())?,
            ..Partition::default()
        };
        let values = crate::data::strict_source_f64(values, chart.source_row_map(), "density")?;
        let mut row_groups = Vec::new();
        reserve_source(&mut row_groups, values.len())?;
        let mut groups = Vec::new();
        let mut positions = HashMap::new();
        let mut pools = Vec::new();
        let mut coverage = Vec::new();
        for (slot, x) in values.into_iter().enumerate() {
            crate::operation::check()?;
            let row = keys.row(slot)?;
            let index = if let Some(&existing) = positions.get(&row) {
                existing
            } else {
                let grid = if policy.grid.is_some() {
                    0
                } else {
                    grid_partition.index(&row)?
                };
                let denominator = denominator_partition.index(&row)?;
                if grid == coverage.len() {
                    push(&mut coverage, Coverage::default())?;
                }
                if denominator == pools.len() {
                    push(&mut pools, Pool::default())?;
                }
                let index = groups.len();
                push(&mut coverage[grid].members, index)?;
                push(
                    &mut groups,
                    Group {
                        sample: DensitySample::new(0, weights.is_some())?,
                        requested: query.is_none(),
                        first: slot,
                        count: 0,
                        grid,
                        denominator,
                    },
                )?;
                reserve_key(&mut positions)?;
                positions.insert(row, index);
                index
            };
            row_groups.push(index);
            let group = &mut groups[index];
            group.count += 1;
            let weight = weights
                .as_ref()
                .map(|w| {
                    w.get(slot).flatten().ok_or_else(|| {
                        Error::Data(format!("density: missing weight at slot {slot}").into())
                    })
                })
                .transpose()?;
            pools[group.denominator].add(weight);
            if weight.is_some_and(|w| w == 0.) {
                continue;
            }
            push(&mut group.sample.values, x)?;
            if let (Some(w), Some(dst)) = (weight, &mut group.sample.weights) {
                push(dst, w)?;
            }
        }
        select(
            query,
            &keys,
            &row_groups,
            &mut groups,
            &mut coverage,
            &mut pools,
            policy,
        )?;
        Self::fit(row_groups, &groups, coverage, pools, policy).map(Some)
    }

    fn fit(
        row_groups: Vec<usize>,
        groups: &[Group],
        mut coverage: Vec<Coverage>,
        pools: Vec<Pool>,
        policy: DensityPolicy<'_>,
    ) -> Result<Self> {
        let denominators = collect_source(pools.into_iter().map(Pool::finish))?;
        let mut extents = Vec::new();
        reserve_source(&mut extents, denominators.len())?;
        extents.resize_with(denominators.len(), Coverage::default);
        let fits = collect_source(groups.iter().map(|group| {
            if !group.requested {
                return Ok(None);
            }
            let fit = group.fit(denominators[group.denominator], policy)?;
            if let Some((lo, hi)) = fit.support {
                coverage[group.grid].include(lo, hi);
                extents[group.denominator].include(lo, hi);
            }
            Ok(Some(fit))
        }))?;
        let grids = collect_source(
            coverage
                .iter()
                .map(|class| class.nodes(&extents, groups, &fits, policy)),
        )?;
        Ok(Self {
            row_groups,
            groups: fits,
            grids,
            denominators,
        })
    }

    pub(super) fn resolve(&self, slot: usize) -> (&[f64], Option<f64>, Mass, Mass) {
        let group = self.groups[self.row_groups[slot]]
            .as_ref()
            .expect("selected density group");
        (
            &self.grids[group.grid],
            group.width,
            group.mass,
            self.denominators[group.denominator],
        )
    }
}
