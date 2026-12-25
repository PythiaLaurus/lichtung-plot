//! Prepare scientific displacements once per occurrence. CSS displacements
//! stay separate until the final projection.
use super::{
    dodge::Dodge, Observations, Position, PositionKind, PositionOffset, PositionSpace, Positions,
};
use crate::data::source::push_source;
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

pub(super) fn source_columns(chart: &PlotDescription) -> Result<[DataColumn<'_>; 2]> {
    // Slots belong to the declaration. Keep the other facets even when
    // this panel's working columns were restricted for a unit conversion.
    let original = match chart.payload.position_input.as_deref() {
        Some(crate::input::PlotInput::Scatter { x, y, .. }) => Some([
            PlotDescription::axis_column(x),
            PlotDescription::axis_column(y),
        ]),
        Some(crate::input::PlotInput::Strip {
            category,
            value,
            orientation,
        }) => {
            let cat = if chart.payload.native_scale {
                PlotDescription::axis_column(category.values())
            } else {
                category.groups(false).ok().map(DataColumn::Category)
            };
            let val = Some(DataColumn::Numeric(value));
            Some(match orientation {
                crate::coordinates::Orientation::Vertical => [cat, val],
                crate::coordinates::Orientation::Horizontal => [val, cat],
            })
        }
        _ => None,
    };
    let column = |axis: usize| -> Result<DataColumn<'_>> {
        if let Some(values) = original {
            values[axis].ok_or_else(|| Error::Data("expected a positioned coordinate".into()))
        } else {
            chart
                .data_column([crate::data::X, crate::data::Y][axis])
                .ok_or_else(|| Error::Data("expected a positioned coordinate".into()))
        }
    };
    Ok([column(0)?, column(1)?])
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

    fn current(
        &self,
        original: &crate::coordinates::AxisValue,
        first: f64,
        value: f64,
    ) -> Result<f64> {
        if let crate::coordinates::AxisValue::Numeric(raw) = original {
            if first.to_bits() == value.to_bits() {
                return Ok(*raw);
            }
            return self
                .chart
                .estimate_converter(self.logical)?
                .map_or(Ok(value), |map| map.inverse()?.convert(value));
        }
        let unit = if matches!(self.column, DataColumn::Date(_)) {
            86_400_000_000_000.0
        } else {
            1.
        };
        let divisor = signed_ratio(self.divisor()?.into(), 1_u32.into())?;
        let elapsed = (value - first) * divisor * unit;
        if !elapsed.is_finite() {
            return Err(Error::Data("position elapsed time is not finite".into()));
        }
        Ok(elapsed)
    }

    fn to_display(&self, value: f64) -> Result<f64> {
        if !value.is_finite() {
            return Err(Error::Data("position produces a non-finite anchor".into()));
        }
        self.chart
            .estimate_converter(self.logical)?
            .map_or(Ok(value), |map| map.convert(value))
    }

    fn spacing(&mut self, scale: &AxisScale) -> Result<f64> {
        if let Some(step) = self.pitch {
            return Ok(step);
        }
        let columns = source_columns(self.chart)?;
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
                DataColumn::Category(c) => c.key_at(row).is_some(),
                _ => other.exact_temporal_at(row).flatten().is_some(),
            }
        };
        let step = match columns[self.logical] {
            DataColumn::Category(_) => 1.0,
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
                if matches!(self.column, DataColumn::Category(_)) {
                    return Err(Error::Data(
                        "categorical positions require a slot or CSS px offset".into(),
                    ));
                }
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

enum Movement {
    Shift {
        logical: usize,
        physical: usize,
        seed: Option<u64>,
        shift: Shift,
        dodge: Option<Dodge>,
    },
    // Capture the state before a screen operation, including any earlier
    // screen offsets. A later data adjustment must not move this snapshot.
    Project,
}

#[derive(Debug)]
pub(crate) struct Placed {
    pub(crate) anchor: Anchor,
    pub(crate) stops: Vec<Anchor>,
}

impl Placed {
    fn new(x: f64, y: f64) -> Self {
        Self {
            anchor: Anchor::new(x, y),
            stops: Vec::new(),
        }
    }
}

pub(crate) struct Moves {
    steps: Vec<Movement>,
    // Only a panel-wide data function needs a buffer between steps.
    prepared: Option<Vec<Placed>>,
    domains: [Option<(usize, AxisScale)>; 2],
}

type Row = (usize, f64, f64);

impl Moves {
    pub(crate) fn new(
        positions: &Positions,
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        rows: &[Row],
    ) -> Result<Self> {
        let order = chart.payload.axis_order.pair([0, 1]);
        let mut moves = Self {
            steps: Vec::new(),
            prepared: None,
            domains: [None, None],
        };
        let direction = |logical| -> Result<_> {
            Ok(Direction {
                chart,
                data,
                logical,
                physical: order[logical],
                column: data.column([crate::data::X, crate::data::Y][logical])?,
                pitch: None,
            })
        };
        let mut directions = [None, None];
        let default_slot_axis = match chart.input_ref() {
            crate::input::PlotInput::Strip {
                orientation: crate::coordinates::Orientation::Horizontal,
                ..
            } => 1,
            _ => 0,
        };
        for step in positions.steps() {
            crate::operation::check()?;
            step.validate()?;
            if matches!(step.kind, PositionKind::Stack | PositionKind::Fill) {
                return Err(Error::Data(
                    format!(
                        "{}: stack and fill require a defined contribution and baseline",
                        chart.kind().name()
                    )
                    .into(),
                ));
            }
            if step.kind == PositionKind::Identity {
                continue;
            }
            if step.projected() {
                push_source(&mut moves.steps, Movement::Project)?;
                continue;
            }
            if step.get_space() == Some(PositionSpace::Data) {
                let mut axes = [direction(0)?, direction(1)?];
                for dir in &axes {
                    moves.validate_axis(dir);
                }
                moves.apply_function(step, &mut axes, rows)?;
                continue;
            }
            for (logical, offset) in step
                .effective_offsets_for(default_slot_axis)
                .into_iter()
                .enumerate()
            {
                let Some(offset) = offset else { continue };
                let axis = ["x", "y"][logical];
                let dir = match &mut directions[logical] {
                    Some(dir) => dir,
                    slot @ None => slot.insert(direction(logical)?),
                };
                let shift = dir
                    .resolve(offset)
                    .map_err(|e| e.with_prefix(&format!("position {axis}")))?;
                if !matches!(shift, Shift::Screen(_)) {
                    moves.validate_axis(dir);
                }
                let dodge = if step.dodges() {
                    Some(Dodge::new(
                        step,
                        chart,
                        data,
                        source_columns(chart)?,
                        logical,
                        rows,
                    )?)
                } else {
                    None
                };
                push_source(
                    &mut moves.steps,
                    Movement::Shift {
                        logical,
                        physical: dir.physical,
                        seed: step.get_seed(),
                        dodge,
                        shift,
                    },
                )?;
            }
        }
        Ok(moves)
    }

    fn validate_axis(&mut self, dir: &Direction<'_, '_, '_>) {
        let scale = &dir.data.primary_input(dir.physical).spec.scale;
        if !scale.is_linear() {
            self.domains[dir.logical] = Some((dir.physical, scale.clone()));
        }
    }

    fn apply_function(
        &mut self,
        step: &Position,
        axes: &mut [Direction<'_, '_, '_>; 2],
        rows: &[Row],
    ) -> Result<()> {
        let data = axes[0].data;
        let source = Observations::new(axes[0].chart)?;
        let placed = match &mut self.prepared {
            Some(p) => p,
            slot @ None => slot.insert(collect_source(
                rows.iter().map(|&(_, x, y)| Ok(Placed::new(x, y))),
            )?),
        };
        let panel = data.source_facet_path().unwrap_or_default();
        let items = collect_source(placed.iter_mut().zip(rows).map(|(point, &(row, x, y))| {
            Self::advance(&self.steps, point, data, row)?;
            let mut item = source.item(data.row_index(row), (x, y), None)?;
            let mut anchor = [0.; 2];
            for dir in axes.iter() {
                anchor[dir.logical] = dir.current(
                    &item.original()[dir.logical],
                    [x, y][dir.physical],
                    point.anchor.data[dir.physical],
                )?;
            }
            item.anchor = (anchor[0], anchor[1]);
            Ok(item)
        }))?;
        self.steps.clear();
        let offsets = source.run(step, &items, &panel, None)?;
        for ((point, item), pair) in placed.iter_mut().zip(&items).zip(offsets) {
            crate::operation::check()?;
            for (dir, offset) in axes.iter_mut().zip(pair) {
                if matches!(offset, PositionOffset::Data(0.)) {
                    continue;
                }
                let index = dir.logical;
                let result = match offset {
                    PositionOffset::Data(delta) => {
                        let next = [item.anchor.0, item.anchor.1][index] + delta;
                        dir.to_display(next)
                            .map(|value| point.anchor.data[dir.physical] = value)
                    }
                    _ => dir
                        .resolve(offset)
                        .and_then(|shift| shift.apply(&mut point.anchor, dir.physical, 1.)),
                };
                result.map_err(|e| {
                    e.with_prefix(&format!(
                        "scatter position {} at slot {}",
                        ["x", "y"][index],
                        item.slot()
                    ))
                })?;
            }
        }
        Ok(())
    }

    fn advance(
        steps: &[Movement],
        point: &mut Placed,
        data: PlotData<'_, '_>,
        row: usize,
    ) -> Result<()> {
        for step in steps {
            let Movement::Shift {
                logical,
                physical,
                seed,
                shift,
                dodge,
            } = step
            else {
                push_source(&mut point.stops, point.anchor)?;
                continue;
            };
            let id = data.source_row(row);
            let factor = seed.map_or(1., |seed| super::unit(id, seed, *logical) * 2. - 1.);
            let factor = dodge
                .as_ref()
                .map_or(factor, |dodge| dodge.fraction(row, factor));
            shift
                .apply(&mut point.anchor, *physical, factor)
                .map_err(|e| contextualize(data, row, *logical, e))?;
        }
        Ok(())
    }

    pub(crate) fn place(
        &mut self,
        index: usize,
        input: Row,
        data: PlotData<'_, '_>,
    ) -> Result<Placed> {
        let (row, x, y) = input;
        let mut point = match &mut self.prepared {
            None => Placed::new(x, y),
            Some(points) => std::mem::replace(&mut points[index], Placed::new(x, y)),
        };
        Self::advance(&self.steps, &mut point, data, row)?;
        for (logical, domain) in self.domains.iter().enumerate() {
            if let Some((physical, scale)) = domain {
                scale
                    .forward(point.anchor.data[*physical])
                    .map_err(|e| contextualize(data, row, logical, e))?;
            }
        }
        Ok(point)
    }
}

fn contextualize(data: PlotData<'_, '_>, row: usize, logical: usize, e: Error) -> Error {
    let name = ["x", "y"][logical];
    let id = data.source_row(row);
    data.coordinate_error(row, [crate::data::X, crate::data::Y][logical], e)
        .with_prefix(&format!("position {name} at source row {id}"))
}
