//! Observed summary cells, preserving original coordinates and input order.
use super::{Group, SummarySpec};
use crate::{
    data::{
        source::{collect_source, push_source, sort_source_by, ObservationLocation},
        AxisValues, GroupDimension, RawKey, SourceMembers,
    },
    operation,
    stats::{
        cell::{self, CellKey, FacetIdentity, Observations},
        ordered::OrderedSample,
        DisplayInterval, ErrorBar, FitWeights, IntervalMethod, SampleRows, SampleView,
    },
    Error, NumericValues, Result,
};

pub(super) struct Cell {
    pub(super) position: RawKey,
    pub(super) slots: Vec<usize>,
    values: Vec<f64>,
}

pub(super) struct Estimate {
    pub(super) center: f64,
    pub(super) bounds: Option<(f64, f64)>,
    pub(super) intervals: Vec<(f64, f64)>,
    pub(super) members: SourceMembers,
    pub(super) n: usize,
    pub(super) weight: Option<crate::stats::DistributionMass>,
}

fn position_key(x: &AxisValues, slot: usize) -> Option<RawKey> {
    match x {
        AxisValues::Numeric(v) => v.get(slot).flatten().map(RawKey::Float),
        AxisValues::Date(v) => v.get(slot).flatten().map(RawKey::Date),
        AxisValues::Instant(v) => v.get(slot).flatten().cloned().map(RawKey::Instant),
        AxisValues::Duration(v) => v.get(slot).flatten().map(RawKey::Duration),
        AxisValues::Category(v) => v.key_at(slot),
        AxisValues::Keys(v) => v.get(slot).flatten().cloned(),
    }
}

impl Group<'_> {
    fn retain(
        &self,
        spec: &SummarySpec,
        x: &AxisValues,
        y: &NumericValues,
        slot: usize,
    ) -> Result<Option<(RawKey, f64)>> {
        let location = ObservationLocation::new(
            y.row_slot(slot).unwrap_or(slot),
            self.layer
                .source_rows
                .as_ref()
                .and_then(|ids| ids.get(slot)),
        );
        let position = position_key(x, slot);
        let value = y.get(slot).flatten();
        if matches!((x,&position),(AxisValues::Numeric(_),Some(RawKey::Float(v))) if !v.is_finite())
        {
            return Err(Error::Data(
                format!("summary: non-finite x at {location}").into(),
            ));
        }
        if value.is_some_and(|v| !v.is_finite()) {
            return Err(Error::Data(
                format!("summary: non-finite y at {location}").into(),
            ));
        }
        let valid_weight = match self.weights {
            None => Some(true),
            Some(FitWeights::Numeric(v)) => v.get(slot).flatten().map(|w| w.is_finite() && w >= 0.),
            Some(FitWeights::Frequency(v)) => v.get(slot).flatten().map(|w| !w.is_negative()),
        };
        if valid_weight == Some(false) {
            return Err(Error::Data(
                format!("summary: expected a finite nonnegative weight at {location}").into(),
            ));
        }
        if let Some(units) = self.sampling_units {
            match units.key_at(slot) {
                None => {
                    return Err(Error::Data(
                        format!("summary: missing sampling unit at {location}").into(),
                    ))
                }
                Some(RawKey::Unavailable(reason)) => {
                    return Err(Error::Data(
                        format!(
                            "summary: unknown sampling unit at {location}: {}",
                            reason.reason()
                        )
                        .into(),
                    ))
                }
                Some(_) => {}
            }
        }
        let Some(position) = position else {
            if spec.omit_null && !matches!(x, AxisValues::Category(_) | AxisValues::Keys(_)) {
                return Ok(None);
            }
            return Err(Error::Data(
                format!("summary: missing x at {location}").into(),
            ));
        };
        if let (Some(y), Some(_)) = (value, valid_weight) {
            return Ok(Some((position, y)));
        }
        if spec.omit_null {
            return Ok(None);
        }
        let role = if value.is_none() { "y" } else { "weight" };
        Err(Error::Data(
            format!("summary: missing {role} at {location}").into(),
        ))
    }

    // Position equality follows the physical coordinate, while the original
    // representative (signed zero and zone included) remains visible to users.
    fn identity(&self, position: &RawKey) -> Result<RawKey> {
        Ok(match (&self.layer.x, position) {
            (Some(AxisValues::Numeric(_)), RawKey::Float(v)) if *v == 0. => RawKey::Float(0.),
            (Some(AxisValues::Instant(_)), RawKey::Instant(t)) => {
                RawKey::Instant(crate::data::Timestamp::from_unix_ns(t.unix_ns())?)
            }
            _ => position.clone(),
        })
    }

    pub(super) fn partition(
        &self,
        spec: &SummarySpec,
        x: &AxisValues,
        y: &NumericValues,
    ) -> Result<Vec<Cell>> {
        let mut index = std::collections::HashMap::new();
        let mut cells: Vec<Cell> = Vec::new();
        for &slot in self.slots {
            operation::check()?;
            let Some((position, value)) = self.retain(spec, x, y, slot)? else {
                continue;
            };
            let key = self.identity(&position)?;
            let i = if let Some(&i) = index.get(&key) {
                i
            } else {
                index
                    .try_reserve(1)
                    .map_err(|e| Error::Render(format!("summary positions: {e}").into()))?;
                let i = cells.len();
                index.insert(key, i);
                push_source(
                    &mut cells,
                    Cell {
                        position,
                        slots: Vec::new(),
                        values: Vec::new(),
                    },
                )?;
                i
            };
            push_source(&mut cells[i].slots, slot)?;
            push_source(&mut cells[i].values, value)?;
        }
        // Use exact time ticks, never floating-point display positions. Category
        // order follows the observed cells; no unobserved combinations are made.
        if !matches!(x, AxisValues::Category(_) | AxisValues::Keys(_)) {
            sort_source_by(&mut cells, |a, b| match (&a.position, &b.position) {
                (RawKey::Float(a), RawKey::Float(b)) => a.total_cmp(b),
                (RawKey::Instant(a), RawKey::Instant(b)) => a.unix_ns().cmp(&b.unix_ns()),
                (RawKey::Duration(a), RawKey::Duration(b)) => a.nanoseconds().cmp(&b.nanoseconds()),
                (RawKey::Date(a), RawKey::Date(b)) => {
                    a.days_since_epoch().cmp(&b.days_since_epoch())
                }
                _ => unreachable!("one axis type"),
            })?;
        }
        Ok(cells)
    }

    fn rows(&self, cell: &Cell, y: &NumericValues) -> Result<SampleRows> {
        let selected = |slot: usize| y.row_slot(slot).unwrap_or(slot);
        let rows = self.layer.source_rows.as_ref();
        let units = self
            .sampling_units
            .map(|keys| {
                collect_source(cell.slots.iter().map(|&slot| {
                    keys.key_at(slot).ok_or_else(|| {
                        let location = ObservationLocation::new(
                            selected(slot),
                            rows.and_then(|r| r.get(slot)),
                        );
                        Error::Data(format!("summary: missing sampling unit at {location}").into())
                    })
                }))
            })
            .transpose()?;
        let weights = self.weights.map(|w| w.select(&cell.slots)).transpose()?;
        Ok(SampleRows {
            weights,
            units,
            slots: collect_source(cell.slots.iter().map(|&slot| Ok(selected(slot))))?,
            ids: rows
                .map(|r| {
                    collect_source(cell.slots.iter().map(|&slot| {
                        r.get(slot)
                            .ok_or_else(|| Error::Data("summary: misaligned source IDs".into()))
                    }))
                })
                .transpose()?,
        })
    }

    fn summarize(
        &self,
        context: &Reduction<'_>,
        view: SampleView<'_>,
    ) -> Result<(f64, Option<(f64, f64)>)> {
        let sampling = matches!(context.spec.interval, DisplayInterval::Bootstrap { .. });
        let bytes = view
            .sampling_units()
            .filter(|_| sampling)
            .map(|units| collect_source(units.iter().map(crate::data::key_bytes)))
            .transpose()?;
        let units = bytes
            .as_ref()
            .map(|v| collect_source(v.iter().map(|u| Ok(u.as_slice()))))
            .transpose()?;
        let position = view.position().expect("observed position");
        let normalized;
        let position = if sampling {
            normalized = self.identity(position)?;
            &normalized
        } else {
            position
        };
        let keys = CellKey {
            facets: context.facets,
            position,
            series: context.key,
        };
        cell::summarize(
            Observations::Aligned(view),
            units.as_deref(),
            keys,
            &context.spec.statistic,
            context.policy.kind(),
        )
    }

    pub(super) fn estimate(&self, context: &Reduction<'_>, cell: &Cell) -> Result<Estimate> {
        operation::checkpoint()?;
        let rows = self.rows(cell, context.y)?;
        let view = SampleView {
            values: &cell.values,
            rows: &rows,
            estimate: None,
            position: Some(&cell.position),
            category: None,
            dimensions: context.dimensions,
            series: None,
            unit: context.y.get_unit(),
        };
        let spec = context.spec;
        let ordered = matches!(
            spec.interval,
            DisplayInterval::Percentile(..) | DisplayInterval::Levels(_)
        )
        .then(|| OrderedSample::new(view.values(), view.weights()))
        .transpose()?;
        let (center, mut bounds) = if let Some(sample) = &ordered {
            // The center and all endpoints can share the same sort. A
            // callback still receives its original, unsorted observations.
            let center = match &spec.statistic {
                crate::stats::Summary::Median => sample.quantile(0.5)?,
                crate::stats::Summary::Quantile(p) => sample.quantile(*p)?,
                other => other.apply(&view)?,
            };
            (center, None)
        } else {
            self.summarize(context, view)?
        };
        let mut intervals = Vec::new();
        match (&spec.interval, ordered) {
            (DisplayInterval::Percentile(lo, hi), Some(sample)) => {
                if multiple_observations(view)? {
                    bounds = Some((sample.quantile(*lo / 100.)?, sample.quantile(*hi / 100.)?));
                }
            }
            (DisplayInterval::Levels(levels), Some(sample)) => {
                intervals = collect_source(levels.levels().iter().map(|&level| {
                    operation::check()?;
                    match levels.method() {
                        IntervalMethod::Quantile => Ok((
                            sample.quantile((1. - level) / 2.)?,
                            sample.quantile(f64::midpoint(1., level))?,
                        )),
                        IntervalMethod::Hdi => sample.shortest(level),
                    }
                }))?;
            }
            _ => {}
        }
        let weight = match rows.weights.as_ref() {
            Some(w @ FitWeights::Numeric(_)) => {
                Some(crate::stats::DistributionMass::Weight(w.numeric_sum()?))
            }
            Some(w @ FitWeights::Frequency(_)) => {
                Some(crate::stats::DistributionMass::Count(w.frequency_sum()?))
            }
            None => None,
        };
        Ok(Estimate {
            center,
            bounds,
            intervals,
            members: SourceMembers::from_slots(context.sources, cell.slots.iter().copied())?,
            n: cell.slots.len(),
            weight,
        })
    }
}

pub(super) struct Reduction<'a> {
    pub(super) spec: &'a SummarySpec,
    pub(super) policy: &'a ErrorBar,
    pub(super) y: &'a NumericValues,
    pub(super) dimensions: &'a [(GroupDimension, RawKey)],
    pub(super) facets: &'a FacetIdentity,
    pub(super) key: Option<&'a RawKey>,
    pub(super) sources: &'a [&'a crate::data::DataValue],
}

fn multiple_observations(view: SampleView<'_>) -> Result<bool> {
    match view.weights() {
        None => Ok(view.values().len() > 1),
        Some(w @ FitWeights::Frequency(_)) => Ok(w.total()? > num_bigint::BigUint::from(1_u8)),
        Some(FitWeights::Numeric(v)) => {
            Ok(v.iter().flatten().filter(|&w| w > 0.).take(2).count() > 1)
        }
    }
}
