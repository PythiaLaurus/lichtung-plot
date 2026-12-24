//! Prepare scientific displacements once per occurrence. CSS displacements
//! stay separate until the final projection.
use super::{dodge::Dodge, PositionKind, PositionOffset, Positions};
use crate::{
    builder::PlotDescription,
    coordinates::AxisScale,
    data::{source::collect_source, DataColumn, PlotData},
    numeric::binary::signed_ratio,
    units::Converter,
    Error, Result,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Anchor {
    pub(crate) data: [f64; 2],
    pub(crate) screen: [f64; 2],
}

impl Anchor {
    pub(crate) const fn new(x: f64, y: f64) -> Self {
        Self {
            data: [x, y],
            screen: [0.; 2],
        }
    }
}

enum Shift {
    Data(f64),
    Converted {
        amount: f64,
        forward: Converter,
        inverse: Converter,
    },
    Scaled {
        amount: f64,
        scale: AxisScale,
    },
    Screen(f64),
}

impl Shift {
    fn apply(&self, anchor: &mut Anchor, side: usize, factor: f64) -> Result<()> {
        let value = anchor.data[side];
        match self {
            Self::Screen(d) => anchor.screen[side] = factor.mul_add(*d, anchor.screen[side]),
            Self::Data(d) => anchor.data[side] = factor.mul_add(*d, value),
            Self::Converted {
                amount,
                forward,
                inverse,
            } => {
                let source = inverse.convert(value)?;
                anchor.data[side] = forward.convert(factor.mul_add(*amount, source))?;
            }
            Self::Scaled { amount, scale } => {
                let transformed = scale.forward(value)?;
                anchor.data[side] = scale.inverse(factor.mul_add(*amount, transformed))?;
            }
        }
        if !anchor.data[side].is_finite() || !anchor.screen[side].is_finite() {
            return Err(Error::Data("position produces a non-finite anchor".into()));
        }
        Ok(())
    }
}

struct Direction<'a, 'src, 'op> {
    chart: &'a PlotDescription,
    data: PlotData<'src, 'op>,
    logical: usize,
    physical: usize,
    column: DataColumn<'src>,
    pitch: Option<f64>,
}

impl Direction<'_, '_, '_> {
    fn divisor(&self) -> Result<u128> {
        if let Some(axis) = self.data.temporal_axis(self.logical) {
            return Ok(axis.divisor);
        }
        self.chart
            .prepared_temporal_axis(self.logical)?
            .map(|a| a.divisor)
            .ok_or_else(|| Error::Data("position needs a temporal axis".into()))
    }

    fn source_columns(&self) -> Result<[DataColumn<'_>; 2]> {
        // Slots belong to the declaration. Keep the other facets even when
        // this panel's working columns were restricted for a unit conversion.
        let original = match self.chart.payload.position_input.as_deref() {
            Some(crate::input::PlotInput::Scatter { x, y }) => Some([x, y]),
            _ => None,
        };
        let column = |axis: usize| -> Result<DataColumn<'_>> {
            if let Some(values) = original {
                PlotDescription::axis_column(values[axis])
                    .ok_or_else(|| Error::Data("expected a scatter coordinate".into()))
            } else {
                self.data.column([crate::data::X, crate::data::Y][axis])
            }
        };
        Ok([column(0)?, column(1)?])
    }

    fn spacing(&mut self, scale: &AxisScale) -> Result<f64> {
        if let Some(step) = self.pitch {
            return Ok(step);
        }
        let columns = self.source_columns()?;
        let other = columns[1 - self.logical];
        let retained = |row: usize| {
            if self
                .chart
                .payload
                .overlay_row_mask
                .as_ref()
                .is_some_and(|mask| mask.get(row) != Some(&true))
            {
                return false;
            }
            match other {
                DataColumn::Numeric(v) => v.get(row).flatten().is_some_and(f64::is_finite),
                _ => other.exact_temporal_at(row).flatten().is_some(),
            }
        };
        let step = match columns[self.logical] {
            DataColumn::Numeric(values) => {
                let converter = self.chart.estimate_converter(self.logical)?;
                let mut anchors = Vec::new();
                for (row, raw) in values.iter().enumerate() {
                    crate::operation::check()?;
                    let Some(value) = raw.filter(|v| v.is_finite() && retained(row)) else {
                        continue;
                    };
                    let coordinate = if let Some(map) = &converter {
                        map.convert(value)?
                    } else {
                        value
                    };
                    crate::data::source::push_source(&mut anchors, scale.forward(coordinate)?)?;
                }
                crate::data::source::sort_source_by(&mut anchors, f64::total_cmp)?;
                anchors.dedup_by(|a, b| a.to_bits() == b.to_bits() || (*a == 0. && *b == 0.));
                crate::plots::shared_x::positions::sorted_step(&anchors)?
            }
            col if col.is_temporal() => {
                let mut ticks = collect_source(
                    (0..col.len())
                        .filter(|i| retained(*i))
                        .filter_map(|i| col.exact_temporal_at(i).flatten().map(Ok)),
                )?;
                let fallback = match col {
                    DataColumn::Date(_) => 1,
                    DataColumn::Duration(v) => v.unit().nanoseconds().unsigned_abs(),
                    _ => 86_400_000_000_000,
                };
                crate::plots::shared_x::positions::elapsed_step(
                    &mut ticks,
                    fallback,
                    self.divisor()?,
                )?
            }
            _ => {
                return Err(Error::Data(
                    "position requires an ordered coordinate".into(),
                ))
            }
        };
        self.pitch = Some(step);
        Ok(step)
    }

    fn resolve(&mut self, offset: PositionOffset) -> Result<Shift> {
        match offset {
            PositionOffset::Px(d) => Ok(Shift::Screen(d)),
            PositionOffset::Data(d) => {
                if self.column.is_temporal() {
                    return Err(Error::Data(
                        "time positions require a duration, slot or CSS px offset".into(),
                    ));
                }
                if d == 0. {
                    return Ok(Shift::Data(0.));
                }
                match self.chart.estimate_converter(self.logical)? {
                    None => Ok(Shift::Data(d)),
                    Some(map) if map.is_affine() => Ok(Shift::Data(map.signed_difference(d)?)),
                    Some(map) => Ok(Shift::Converted {
                        amount: d,
                        inverse: map.inverse()?,
                        forward: map,
                    }),
                }
            }
            PositionOffset::Duration(d) => {
                if !self.column.is_temporal() {
                    return Err(Error::Data(
                        "duration offset requires a time position".into(),
                    ));
                }
                let unit = if matches!(self.column, DataColumn::Date(_)) {
                    86_400_000_000_000_u64
                } else {
                    1
                };
                let divisor = num_bigint::BigUint::from(self.divisor()?) * unit;
                Ok(Shift::Data(signed_ratio(d.nanoseconds().into(), divisor)?))
            }
            PositionOffset::Slot(d) => {
                if d == 0. {
                    return Ok(Shift::Data(0.));
                }
                let scale = self.data.primary_input(self.physical).spec.scale.clone();
                let amount = self.spacing(&scale)? * d;
                if scale.is_linear() {
                    Ok(Shift::Data(amount))
                } else {
                    Ok(Shift::Scaled { amount, scale })
                }
            }
        }
    }
}

struct Movement {
    logical: usize,
    physical: usize,
    seed: Option<u64>,
    shift: Shift,
    dodge: Option<Dodge>,
}

pub(crate) struct Moves {
    steps: Vec<Movement>,
    // Validate only the final scientific positions: an intermediate offset
    // can be outside the projection domain and still end in a valid place.
    domains: [Option<(usize, AxisScale)>; 2],
}

impl Moves {
    pub(crate) fn new(
        positions: &Positions,
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        rows: &[(usize, f64, f64)],
    ) -> Result<Self> {
        let order = chart.payload.axis_order.pair([0, 1]);
        let mut moves = Vec::new();
        let mut domains = [None, None];
        let mut directions = [None, None];
        for step in positions.steps() {
            crate::operation::check()?;
            step.validate()?;
            if matches!(step.kind, PositionKind::Stack | PositionKind::Fill) {
                return Err(Error::Data(
                    "scatter: stack and fill require a defined contribution and baseline".into(),
                ));
            }
            if step.kind == PositionKind::Identity {
                continue;
            }
            for (logical, offset) in step.effective_offsets().into_iter().enumerate() {
                let Some(offset) = offset else { continue };
                let physical = order[logical];
                let axis = ["x", "y"][logical];
                let direction = match &mut directions[logical] {
                    Some(direction) => direction,
                    slot @ None => slot.insert(Direction {
                        chart,
                        data,
                        logical,
                        physical,
                        column: data.column([crate::data::X, crate::data::Y][logical])?,
                        pitch: None,
                    }),
                };
                let shift = direction
                    .resolve(offset)
                    .map_err(|e| e.with_prefix(&format!("position {axis}")))?;
                if !matches!(shift, Shift::Screen(_)) {
                    let scale = &data.primary_input(physical).spec.scale;
                    if !scale.is_linear() {
                        domains[logical] = Some((physical, scale.clone()));
                    }
                }
                crate::data::source::push_source(
                    &mut moves,
                    Movement {
                        logical,
                        physical,
                        seed: step.get_seed(),
                        dodge: if step.dodges() {
                            Some(Dodge::new(
                                step,
                                chart,
                                data,
                                direction.source_columns()?,
                                logical,
                                rows,
                            )?)
                        } else {
                            None
                        },
                        shift,
                    },
                )?;
            }
        }
        Ok(Self {
            steps: moves,
            domains,
        })
    }

    pub(crate) fn place(
        &self,
        mut anchor: Anchor,
        data: PlotData<'_, '_>,
        row: usize,
    ) -> Result<Anchor> {
        if self.steps.is_empty() {
            return Ok(anchor);
        }
        let id = data.source_row(row);
        let contextualize = |logical: usize, e: Error| {
            let name = ["x", "y"][logical];
            data.coordinate_error(row, [crate::data::X, crate::data::Y][logical], e)
                .with_prefix(&format!("position {name} at source row {id}"))
        };
        for step in &self.steps {
            let factor = step
                .seed
                .map_or(1., |seed| super::unit(id, seed, step.logical) * 2. - 1.);
            let factor = step
                .dodge
                .as_ref()
                .map_or(factor, |dodge| dodge.fraction(row, factor));
            step.shift
                .apply(&mut anchor, step.physical, factor)
                .map_err(|e| contextualize(step.logical, e))?;
        }
        for (logical, domain) in self.domains.iter().enumerate() {
            if let Some((physical, scale)) = domain {
                scale
                    .forward(anchor.data[*physical])
                    .map_err(|e| contextualize(logical, e))?;
            }
        }
        Ok(anchor)
    }
}
