//! Build scientific tables from one reduction per observed position.
use super::{
    sample::{Cell, Estimate},
    Group, SummarySpec,
};
use crate::{
    data::{
        source::{collect_source, reserve_source},
        AxisValues, DataPayload, IntegerValues, RawKey, RawKeyValues,
    },
    stats::{
        results::{nullable_column, numeric_column, StatDomainInput},
        DisplayInterval, DistributionMass, FitWeights, IntervalField as I, StatField, StatResult,
        SummaryField as S,
    },
    units::Unit,
    Error, Result,
};

type Columns = Vec<(StatField, DataPayload)>;

fn measured(values: crate::NumericValues, unit: Option<&Unit>) -> Result<DataPayload> {
    Ok(DataPayload::Numeric(if let Some(unit) = unit {
        values.unit(unit)?
    } else {
        values
    }))
}

impl Group<'_> {
    fn positions(
        &self,
        x: &AxisValues,
        slots: &[usize],
        fields: [StatField; 3],
    ) -> Result<Columns> {
        let [x_field, g, h] = fields;
        let mut columns = vec![(x_field, crate::stats::axis::select(x, slots)?)];
        for (key, field) in [(self.input.group, g), (self.input.hue, h)] {
            if let Some(key) = key {
                columns.push((
                    field,
                    crate::stats::axis::select(&AxisValues::Category(key.clone()), slots)?,
                ));
            }
        }
        Ok(columns)
    }

    pub(super) fn result(
        &self,
        spec: &SummarySpec,
        x: &AxisValues,
        cells: &[Cell],
        estimates: &[Estimate],
        unit: Option<&Unit>,
    ) -> Result<StatResult> {
        let positions = collect_source(cells.iter().map(|cell| Ok(cell.slots[0])))?;
        let mut columns =
            self.positions(x, &positions, [S::X.into(), S::Group.into(), S::Hue.into()])?;
        columns.push((
            S::Estimate.into(),
            measured(
                numeric_column("estimate", estimates.iter().map(|v| v.center))?,
                unit,
            )?,
        ));
        if spec.single_interval() {
            for (field, upper) in [(S::Lower, false), (S::Upper, true)] {
                columns.push((
                    field.into(),
                    measured(
                        nullable_column(
                            field.name(),
                            estimates
                                .iter()
                                .map(|v| v.bounds.map(|(lo, hi)| if upper { hi } else { lo })),
                        )?,
                        unit,
                    )?,
                ));
            }
        }
        columns.push((
            S::N.into(),
            DataPayload::Integer(IntegerValues::new(
                "n",
                estimates.iter().map(|v| v.n.into()),
            )?),
        ));
        if let Some(weights) = self.input.weights {
            let sums = match weights {
                FitWeights::Numeric(_) => DataPayload::Numeric(numeric_column(
                    "weight_sum",
                    estimates.iter().map(|e| match e.weight {
                        Some(DistributionMass::Weight(w)) => w,
                        _ => unreachable!("numeric weight"),
                    }),
                )?),
                FitWeights::Frequency(_) => DataPayload::Integer(IntegerValues::new(
                    "weight_sum",
                    estimates.iter().map(|e| match &e.weight {
                        Some(DistributionMass::Count(n)) => n.clone(),
                        _ => unreachable!("frequency weight"),
                    }),
                )?),
            };
            columns.push((S::WeightSum.into(), sums));
        }
        let center = StatDomainInput {
            columns,
            members: collect_source(estimates.iter().map(|v| Ok(Some(v.members.clone()))))?,
            keys: Some(RawKeyValues::new(
                "x",
                cells.iter().map(|c| c.position.clone()),
            )?),
            group: self.key.cloned(),
            rows: None,
        };
        let DisplayInterval::Levels(levels) = &spec.interval else {
            return Ok(StatResult::from_domains(self.owner, [center])?.with_summary_cells(None));
        };
        let intervals = self.interval_domain(levels.levels(), x, cells, estimates, unit)?;
        let nested = nested(levels.levels(), estimates)?;
        Ok(StatResult::from_domains(self.owner, [center, intervals])?
            .with_summary_cells(Some((levels.method(), nested))))
    }

    fn interval_domain(
        &self,
        levels: &[f64],
        x: &AxisValues,
        cells: &[Cell],
        estimates: &[Estimate],
        unit: Option<&Unit>,
    ) -> Result<StatDomainInput> {
        let len = levels
            .len()
            .checked_mul(cells.len())
            .ok_or_else(|| Error::Data("too many summary intervals".into()))?;
        let mut slots = Vec::new();
        reserve_source(&mut slots, len)?;
        for _ in levels {
            crate::operation::check()?;
            slots.extend(cells.iter().map(|cell| cell.slots[0]));
        }
        let mut columns =
            self.positions(x, &slots, [I::X.into(), I::Group.into(), I::Hue.into()])?;
        let rows = || {
            levels.iter().enumerate().flat_map(|(i, &level)| {
                estimates
                    .iter()
                    .enumerate()
                    .map(move |(j, v)| (level, j, v.intervals[i]))
            })
        };
        columns.push((
            I::Level.into(),
            DataPayload::Numeric(numeric_column("level", rows().map(|(level, _, _)| level))?),
        ));
        columns.push((
            I::Lower.into(),
            measured(
                numeric_column("lower", rows().map(|(_, _, (lo, _))| lo))?,
                unit,
            )?,
        ));
        columns.push((
            I::Upper.into(),
            measured(
                numeric_column("upper", rows().map(|(_, _, (_, hi))| hi))?,
                unit,
            )?,
        ));
        Ok(StatDomainInput {
            columns,
            group: self.key.cloned(),
            rows: None,
            keys: Some(RawKeyValues::new(
                "x,level",
                rows().map(|(p, i, _)| {
                    RawKey::Tuple(vec![cells[i].position.clone(), RawKey::Float(p)])
                }),
            )?),
            members: collect_source(
                rows().map(|(_, i, _)| Ok(Some(estimates[i].members.clone()))),
            )?,
        })
    }
}

fn nested(levels: &[f64], estimates: &[Estimate]) -> Result<bool> {
    let mut order = collect_source((0..levels.len()).map(Ok))?;
    crate::data::source::sort_source_by(&mut order, |&a, &b| levels[a].total_cmp(&levels[b]))?;
    for estimate in estimates {
        for pair in order.windows(2) {
            crate::operation::check()?;
            let (lo, hi) = estimate.intervals[pair[0]];
            let (outer_lo, outer_hi) = estimate.intervals[pair[1]];
            if outer_lo > lo || outer_hi < hi {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
