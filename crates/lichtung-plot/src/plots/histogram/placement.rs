//! Position only finished statistics. The original bin domains, values and
//! observation lists remain available to results, alpha mappings and picks.
use super::{groups::Sample, Bin, HistogramSemantics, Plan};
use crate::{
    builder::PlotDescription,
    coordinates::AxisScale,
    data::{
        group_key::CollectiveKeys,
        source::{collect_source, push_source},
        CollectivePair, PlotData,
    },
    numeric::binary::lerp,
    plots::{position::stack::Column, Position, PositionKind, PositionOffset},
    stats::{Partition, PopulationKeys},
    units::{Converter, Unit},
    Error, Result,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct Body {
    pub x: (f64, f64),
    pub y: (f64, f64),
}

impl From<&Bin> for Body {
    fn from(bin: &Bin) -> Self {
        Self {
            x: (bin.lower, bin.upper),
            y: (0., bin.height),
        }
    }
}

#[derive(Default)]
pub(super) struct Placement<'a> {
    stack: Option<PositionKind>,
    dodge: Option<&'a Position>,
}

impl PlotDescription {
    pub(super) fn bin_placement(&self) -> Result<Placement<'_>> {
        let mut layout = Placement::default();
        for step in self.payload.position.steps() {
            step.validate()?;
            match step.kind() {
                PositionKind::Identity => {}
                PositionKind::Stack | PositionKind::Fill if layout.stack.is_none() && layout.dodge.is_none() => {
                    layout.stack = Some(step.kind());
                }
                PositionKind::Dodge if layout.dodge.is_none() => {
                    if !matches!(step.offsets(), [None, None]) &&
                        !matches!(step.offsets(), [Some(PositionOffset::Slot(width)), None] if width > 0. && width <= 1.) {
                        return Err(Error::Data("histogram dodge: width must be a fraction of the bin in (0, 1]".into()));
                    }
                    layout.dodge = Some(step);
                }
                _ => return Err(Error::Data("histogram position accepts identity, one stack or fill, then an optional dodge".into())),
            }
        }
        Ok(layout)
    }

    pub(crate) fn validate_bin_placement(&self) -> Result<()> {
        let layout = self.bin_placement()?;
        if layout.stack == Some(PositionKind::Fill)
            && (self.histogram_kde_overlay_spec().is_some()
                || self.histogram_composite_spec().is_enabled()
                || self
                    .histogram_geometry_input()
                    .is_some_and(|g| g.get_kde().is_some() || g.get_rug().is_some()))
        {
            return Err(Error::Data("histogram fill: a curve or rug with statistical heights cannot share a group-share axis".into()));
        }
        Ok(())
    }
}

impl Placement<'_> {
    pub(super) fn check_edges(
        &self,
        samples: &[Sample],
        plan: Option<&Plan>,
        collapsed: bool,
    ) -> Result<()> {
        if self.stack.is_none() && self.dodge.is_none() {
            return Ok(());
        }
        let Some(plan) = plan else { return Ok(()) };
        let mut grids = samples.iter().filter_map(|sample| {
            sample
                .slots
                .first()
                .map(|&slot| (&sample.identity, &plan.resolve(slot).edges.original))
        });
        let Some((reference, first)) = grids.next() else {
            return Ok(());
        };
        for (identity, edges) in grids {
            if std::ptr::eq(edges, first) {
                continue;
            }
            for i in 0..first.len().max(edges.len()) {
                crate::operation::check()?;
                if first.get(i) != edges.get(i) {
                    let edge = |bounds: &[f64]| {
                        bounds
                            .get(i)
                            .map_or_else(|| "absent".into(), f64::to_string)
                    };
                    return Err(Error::Data(format!(
                        "histogram position requires matching original bin edges in the panel: edge {i} is {} for {} and {} for {}; use panel bin_scope or explicit common edges",
                        edge(first), reference.description(collapsed), edge(edges), identity.description(collapsed)
                    ).into()));
                }
            }
        }
        Ok(())
    }

    pub(super) fn apply(
        &self,
        marks: &mut HistogramSemantics,
        source: &PlotDescription,
        data: PlotData<'_, '_>,
        parent: Option<&[CollectivePair]>,
    ) -> Result<()> {
        if self.stack.is_none() && self.dodge.is_none() {
            return Ok(());
        }
        let order = marks.group_order(parent)?;
        let lanes = self.lanes(marks, source, parent, &order)?;
        let [x, y] = source.payload.axis_order.pair([0, 1]);
        let scale = &data.primary_input(x).spec.scale;
        let fill = self.stack == Some(PositionKind::Fill);
        let target = if fill {
            share_target(source.payload.axes[y].effective_unit())?
        } else {
            None
        };
        for series in &mut marks.series {
            series.bodies = Some(collect_source(
                series.bins.iter().map(|bin| Ok(Body::from(bin))),
            )?);
        }
        let mut peak = 0_f64;
        let count = lanes.len();
        for (lane, members) in lanes.iter().enumerate() {
            if members.is_empty() {
                continue;
            }
            for bin in 0..marks.series[members[0]].bins.len() {
                crate::operation::check()?;
                let sample = &marks.series[members[0]].bins[bin];
                let x_bounds = match self.dodge {
                    Some(step) => subslot(sample, scale, step, lane, count)?,
                    None => (sample.lower, sample.upper),
                };
                let mut column = self
                    .stack
                    .map(|_| {
                        Column::new(
                            fill,
                            target.as_ref(),
                            members.iter().map(|&i| marks.series[i].bins[bin].height),
                        )
                    })
                    .transpose()?;
                for &index in members {
                    let series = &mut marks.series[index];
                    let body = &mut series.bodies.as_mut().expect("positioned series")[bin];
                    body.x = x_bounds;
                    if let Some(column) = &mut column {
                        body.y = column.push(series.bins[bin].height).map_err(|e| {
                            e.with_prefix(&format!(
                                "histogram position at bin {bin}, {}",
                                series.identity.description(source.same_group_hue_field())
                            ))
                        })?;
                    }
                    peak = peak.max(body.y.1);
                }
            }
        }
        if self.stack.is_some() {
            marks.source_ranges[y].1 = if fill {
                peak
            } else {
                marks.source_ranges[y].1.max(peak)
            };
        }
        Ok(())
    }

    // A stack followed by dodge stacks only the contributions in each
    // selected slot. Missing groups may reserve space, never synthetic data.
    fn lanes(
        &self,
        marks: &HistogramSemantics,
        source: &PlotDescription,
        parent: Option<&[CollectivePair]>,
        order: &[(usize, usize)],
    ) -> Result<Vec<Vec<usize>>> {
        let Some(step) = self.dodge else {
            return Ok(vec![collect_source(order.iter().map(|&(_, i)| Ok(i)))?]);
        };
        let keys = PopulationKeys::from_columns(
            None,
            None,
            source.legend_group_values(),
            source.legend_hue_values(),
        );
        let mut groups = Partition::new(&keys, &step.dodge_scope())
            .map_err(|e| e.with_prefix("histogram dodge by"))?;
        let mut lanes = Vec::new();
        let mut insert = |identity: &CollectivePair, index: Option<usize>| -> Result<()> {
            crate::operation::check()?;
            let key = CollectiveKeys::new(source, identity)?
                .key()
                .ok_or_else(|| {
                    Error::Data("histogram dodge requires a bound group or hue".into())
                })?;
            let lane = groups.index(key.keys())?;
            if lane == lanes.len() {
                push_source(&mut lanes, Vec::new())?;
            }
            if let Some(index) = index {
                push_source(&mut lanes[lane], index)?;
            }
            Ok(())
        };
        if let Some(all) = parent {
            for identity in all {
                insert(identity, None)?;
            }
        }
        for &(_, index) in order {
            insert(&marks.series[index].identity, Some(index))?;
        }
        if step.get_compact() {
            lanes.retain(|lane| !lane.is_empty());
        }
        Ok(lanes)
    }
}

fn share_target(target: Option<&Unit>) -> Result<Option<Converter>> {
    let unit = Unit::parse("1")?;
    target
        .filter(|u| !u.same_representation(&unit))
        .map(|u| {
            let converter = unit.converter_to(u)?;
            if !converter.is_affine()
                || converter.convert(0.)? != 0.
                || converter.convert(1.)? <= 0.
            {
                return Err(Error::Data(
                    "histogram fill requires a positive ratio unit".into(),
                ));
            }
            Ok(converter)
        })
        .transpose()
}

fn subslot(
    bin: &Bin,
    scale: &AxisScale,
    step: &Position,
    lane: usize,
    count: usize,
) -> Result<(f64, f64)> {
    let width = match step.offsets()[0] {
        Some(PositionOffset::Slot(w)) => w,
        _ => 1.,
    };
    let (a, b) = (scale.forward(bin.lower)?, scale.forward(bin.upper)?);
    let edge = |i: usize| {
        if width.to_bits() == 1_f64.to_bits() && i == 0 {
            return Ok(bin.lower);
        }
        if width.to_bits() == 1_f64.to_bits() && i == count {
            return Ok(bin.upper);
        }
        let t = width.mul_add(i as f64 / count as f64 - 0.5, 0.5);
        scale.inverse(lerp(a, b, t))
    };
    let bounds = (edge(lane)?, edge(lane + 1)?);
    if bounds.0 >= bounds.1 {
        return Err(Error::Data(
            "histogram dodge: subslot edges collapse on the position scale".into(),
        ));
    }
    Ok(bounds)
}
