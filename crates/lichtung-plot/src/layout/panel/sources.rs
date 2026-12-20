//! Ordered, bounded numeric sources, with geometric eligibility for default ticks.

use super::{projection::AxisMapping, AxisSide, DisplayTick, Projection};
use crate::layout::PhysicalTextAlignment;
use crate::numeric::operand::Operand;
use crate::theme::FrameTheme;
use crate::{coordinates::TickGeneration, Error};

// Only the automatic candidate program is bounded by this private seed grammar.
pub(super) const MAX_TICKS: usize = 10_000;
mod corners;
pub(crate) mod count;
mod function;
mod geometric;
pub(super) mod interval;
const MAX_INDEX: f64 = 9_007_199_254_740_992.0;
const FACTORS: [f64; 4] = [1.0, 2.0, 3.0, 5.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SourceKind {
    Supplied,
    Temporal { automatic: bool },
    Exact,
    Adaptive(usize),
    Additive(f64),
    LogIntegral,
    LogSubset(usize),
    LogInterval(u64),
    Midpoint,
    ExactCount,
    Multiplicative,
    Function,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TickSource {
    pub(crate) kind: SourceKind,
    pub(crate) ordinal: usize,
    pub(crate) cap: usize,
    pub(crate) precision: Option<u8>,
}

impl TickSource {
    /// Prepared category slots only. Generated scientific values stay continuous.
    pub(crate) const SUPPLIED: Self = Self {
        kind: SourceKind::Supplied,
        ordinal: 0,
        cap: 1,
        precision: None,
    };
    /// Generated temporal ticks always carry continuous, origin-relative positions.
    pub(crate) const fn temporal(automatic: bool) -> Self {
        Self {
            kind: SourceKind::Temporal { automatic },
            ..Self::EXACT
        }
    }

    pub(super) fn is_temporal(self) -> bool {
        matches!(self.kind, SourceKind::Temporal { .. })
    }

    pub(crate) const EXACT: Self = Self {
        kind: SourceKind::Exact,
        ordinal: 0,
        cap: 1,
        precision: None,
    };
}

/// Exact operands and optional declared source slots retained for unlabelled
/// pickable ticks without running a numeric formatter.
#[derive(Debug, Clone)]
pub(crate) struct UnlabelledOperands {
    pub(crate) operands: Vec<Operand>,
    pub(crate) source_indices: Option<Vec<usize>>,
}

impl UnlabelledOperands {
    pub(crate) fn try_copy(&self) -> crate::Result<Self> {
        Ok(UnlabelledOperands {
            operands: crate::data::source::collect_source(self.operands.iter().cloned().map(Ok))?,
            source_indices: self
                .source_indices
                .as_deref()
                .map(|indices| crate::data::source::collect_source(indices.iter().copied().map(Ok)))
                .transpose()?,
        })
    }

    pub(crate) fn from_set(set: &crate::numeric::set::FormattedSet) -> crate::Result<Self> {
        let operands = crate::data::source::collect_source(set.members.iter().cloned().map(Ok))?;
        let source_indices = Self::nontrivial_slots(set)?;
        Ok(Self {
            operands,
            source_indices,
        })
    }

    pub(crate) fn nontrivial_slots(
        set: &crate::numeric::set::FormattedSet,
    ) -> crate::Result<Option<Vec<usize>>> {
        if set.context.is_none() || (0..set.members.len()).all(|i| set.tick_source_index(i, i) == i)
        {
            return Ok(None);
        }
        crate::data::source::collect_source(
            (0..set.members.len()).map(|i| Ok(set.tick_source_index(i, i))),
        )
        .map(Some)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NumericTickPlan {
    pub(crate) ticks: Vec<DisplayTick>,
    pub(crate) source: TickSource,
    pub(crate) numeric: Option<std::sync::Arc<crate::numeric::set::FormattedSet>>,
    pub(crate) unlabelled: Option<UnlabelledOperands>,
    pub(crate) temporal_context: Option<crate::Text>,
}

impl NumericTickPlan {
    pub(crate) fn try_copy(&self) -> Result<Self, Error> {
        let ticks =
            crate::data::source::collect_source(self.ticks.iter().map(DisplayTick::try_copy))?;
        let unlabelled = self
            .unlabelled
            .as_ref()
            .map(UnlabelledOperands::try_copy)
            .transpose()?;
        let temporal_context = self
            .temporal_context
            .as_ref()
            .map(crate::Text::try_copy)
            .transpose()?;
        Ok(Self {
            ticks,
            source: self.source,
            numeric: self.numeric.clone(),
            unlabelled,
            temporal_context,
        })
    }
}

/// Decimal literals are parsed by Rust's correctly rounded decimal conversion,
/// rather than libm pow/log at a decimal boundary.
pub(super) fn decimal_power(exponent: i32) -> f64 {
    // A bounded stack formatter avoids allocating a source string.
    let mut bytes = [0_u8; 16];
    let mut cursor = std::io::Cursor::new(bytes.as_mut_slice());
    std::io::Write::write_fmt(&mut cursor, format_args!("1e{exponent}")).expect("bounded exponent");
    let length = cursor.position() as usize;
    std::str::from_utf8(&bytes[..length])
        .expect("ASCII decimal")
        .parse()
        .expect("decimal power")
}

fn indices(range: (f64, f64), step: f64) -> Option<(i64, usize)> {
    if !step.is_finite() || step <= 0.0 {
        return None;
    }
    let first = (range.0 / step).ceil();
    let last = (range.1 / step).floor();
    if !first.is_finite()
        || !last.is_finite()
        || first.abs() > MAX_INDEX
        || last.abs() > MAX_INDEX
        || last < first
    {
        return None;
    }
    let first = first as i64;
    let count = usize::try_from(
        i128::from(last as i64)
            .checked_sub(i128::from(first))?
            .checked_add(1)?,
    )
    .ok()?;
    (count > 0).then_some((first, count))
}

fn reserve<T>(values: &mut Vec<T>, count: usize) -> Result<(), Error> {
    crate::render::backend::reserve_text_records(values, count)
}

fn linear_positions(
    range: (f64, f64),
    step: f64,
    maximum: usize,
) -> Result<Option<Vec<f64>>, Error> {
    Ok(interval::positions(
        range,
        None,
        false,
        (
            step,
            0.0,
            crate::coordinates::TickSpace::Data,
            crate::coordinates::TickRequirement::Preferred,
        ),
        maximum,
    )?
    .and_then(|positions| (!positions.coordinates.is_empty()).then_some(positions.coordinates)))
}

fn endpoints(range: (f64, f64), maximum: usize) -> Result<Option<Vec<f64>>, Error> {
    if maximum < 2 {
        return Ok(None);
    }
    let mut positions = Vec::new();
    reserve(&mut positions, 2)?;
    positions.extend([range.0, range.1]);
    Ok(Some(positions))
}

pub(super) fn adaptive_positions(
    range: (f64, f64),
    seed: usize,
    maximum: usize,
    endpoint_fallback: bool,
) -> Result<Option<Vec<f64>>, Error> {
    if range.0.next_up() >= range.1 {
        return endpoints(range, maximum);
    }
    let direct = range.1 - range.0;
    let raw = if direct.is_finite() {
        direct / seed as f64
    } else {
        let scale = range.0.abs().max(range.1.abs());
        ((range.1 / scale) - (range.0 / scale)) * (scale / seed as f64)
    };
    if !raw.is_finite() || raw <= 0.0 {
        return Ok(None);
    }
    let mut magnitude = None;
    for exponent in (-323..=308).rev() {
        let power = decimal_power(exponent);
        if power <= raw {
            magnitude = Some(power);
            break;
        }
    }
    let mut best = None;
    for factor in [10.0, 5.0, 2.5, 2.0, 1.0] {
        let step = magnitude.map_or(raw, |magnitude| factor * magnitude);
        if let Some((_, count)) = indices(range, step) {
            let distance = count.abs_diff(seed);
            if best.is_none_or(|(_, previous)| distance < previous) {
                best = Some((step, distance));
            }
        }
        if magnitude.is_none() {
            break;
        }
    }
    let Some((step, _)) = best else {
        return Ok(None);
    };
    let Some(positions) = linear_positions(range, step, maximum)? else {
        return Ok(None);
    };
    if positions.len() < 2 && endpoint_fallback {
        endpoints(range, maximum)
    } else {
        Ok(Some(positions))
    }
}

fn upper_seed_count(span: f64, ch_quanta: i64) -> Result<usize, Error> {
    let span = span_quanta(span)?;
    let pitch = ch_quanta
        .checked_mul(6)
        .ok_or_else(|| Error::Render("6ch pitch overflow".into()))?
        .max(1);
    Ok(1 + usize::try_from((span / pitch).clamp(1, 9_999))
        .map_err(|error| Error::Render(error.to_string().into()))?)
}

fn locator_seed(
    positions_only: bool,
    projection: &Projection,
    side: AxisSide,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<usize, Error> {
    // With no label face, use the same half-em estimate as a deferred
    // independent ruler. A hidden label must never open a font for its zero.
    let ch = if positions_only {
        crate::layout::kernel::nearest_spatial_quanta(
            theme.typography.axes.tick_label.get_font_size() / 2.,
        )?
    } else {
        let probe = theme.measure_text(
            "0",
            &theme.typography.axes.tick_label,
            PhysicalTextAlignment::Center,
            "numeric tick pitch",
            false,
        )?;
        probe.lines[0].logical_advance_quanta
    };
    let (x0, x1, y0, y1) = projection.pixel_box();
    let (_, span) = match side {
        AxisSide::Bottom => super::projection::axis_quanta(x0, x1)?,
        AxisSide::Left => super::projection::axis_quanta(y0, y1)?,
    };
    upper_seed_count(span as f64 / 1024.0, ch)
}

pub(super) fn span_quanta(span: f64) -> Result<i64, Error> {
    if !span.is_finite() || span < 0.0 {
        return Err(Error::Render(
            "numeric axis span must be finite and nonnegative".into(),
        ));
    }
    if span < 1.0 / 1024.0 {
        return Ok(0);
    }
    crate::layout::maximum_width_quanta(span).map_err(Error::from)
}

/// Coordinate representation consumed by Projection, independent of the locator.
#[derive(Clone, Copy)]
pub(crate) enum TickCoordinates {
    Data,
    Exponents { raw: Option<(f64, f64)> },
}

// The locator works in the scientific scale window for configured Log10
// sources. Forest already supplies exponents to a linear projection, whereas
// ordinary plots and rulers still need physical values for e.g. minor ticks.
#[derive(Clone, Copy)]
struct LocatorView<'a> {
    positions_only: bool,
    capture_unlabelled: bool,
    mapping: AxisMapping<'a>,
    range: (f64, f64),
    raw: Option<(f64, f64)>,
    log: bool,
}

impl<'a> LocatorView<'a> {
    fn new(
        mapping: AxisMapping<'a>,
        range: (f64, f64),
        coordinates: TickCoordinates,
        automatic: bool,
        positions_only: bool,
        capture_unlabelled: bool,
    ) -> Self {
        match coordinates {
            TickCoordinates::Exponents { raw } => Self {
                mapping,
                positions_only,
                capture_unlabelled,
                range,
                raw,
                log: true,
            },
            TickCoordinates::Data if mapping.scale.is_log10() && !automatic => Self {
                mapping,
                positions_only,
                capture_unlabelled,
                range: mapping.scaled_range,
                raw: Some(range),
                log: true,
            },
            TickCoordinates::Data => Self {
                mapping,
                positions_only,
                capture_unlabelled,
                range,
                raw: None,
                log: false,
            },
        }
    }

    fn unlabelled(
        self,
        positions: &[f64],
        operands: Vec<Operand>,
        source_indices: Option<Vec<usize>>,
        source: TickSource,
    ) -> crate::Result<NumericTickPlan> {
        let mut ticks = crate::data::source::collect_source(
            positions
                .iter()
                .map(|&position| Ok(DisplayTick::new(position, ""))),
        )?;
        self.physical_ticks(&mut ticks, &operands)?;
        let unlabelled =
            (self.capture_unlabelled && !operands.is_empty()).then_some(UnlabelledOperands {
                operands,
                source_indices,
            });
        Ok(NumericTickPlan {
            ticks,
            source,
            numeric: None,
            unlabelled,
            temporal_context: None,
        })
    }

    fn projected_log(self) -> bool {
        self.log && self.mapping.scale.is_log10()
    }

    fn visible(self, coordinate: f64, data: Option<f64>) -> crate::Result<bool> {
        if self.mapping.breaks.is_empty() {
            return Ok(true);
        }
        if !self.projected_log() {
            return Ok(!self.mapping.in_break(coordinate));
        }
        if let Some(value) = data {
            return Ok(!self.mapping.in_break(value));
        }
        // Compare in the source space: inverting a rounded exponent can move
        // an open break endpoint a few ulps into the gap.
        for gap in self.mapping.breaks {
            if gap.upper() > 0.
                && (gap.lower() <= 0. || coordinate > crate::numeric::log10(gap.lower())?)
                && coordinate < crate::numeric::log10(gap.upper())?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn retain_visible(
        &self,
        coordinates: &mut Vec<f64>,
        mut paired: Option<&mut Vec<Operand>>,
    ) -> crate::Result<()> {
        if self.mapping.breaks.is_empty() {
            return Ok(());
        }
        let mut retained = 0;
        for i in 0..coordinates.len() {
            let data = match paired.as_ref().map(|v| &v[i]) {
                Some(Operand::Binary64(bits)) => Some(f64::from_bits(*bits)),
                _ => None,
            };
            if self.visible(coordinates[i], data)? {
                coordinates.swap(retained, i);
                if let Some(values) = &mut paired {
                    values.swap(retained, i);
                }
                retained += 1;
            }
        }
        coordinates.truncate(retained);
        if let Some(values) = paired {
            values.truncate(retained);
        }
        Ok(())
    }

    fn physical_ticks(self, ticks: &mut [DisplayTick], operands: &[Operand]) -> crate::Result<()> {
        if !self.projected_log() {
            return Ok(());
        }
        let raw = self.raw.expect("projected Log10 has physical limits");
        let mut formatter = crate::numeric::power::certified::PowerFormatter::default();
        for (tick, operand) in ticks.iter_mut().zip(operands) {
            let exponent = tick.position;
            tick.scaled = Some(exponent);
            tick.position = match operand {
                Operand::Binary64(bits) => f64::from_bits(*bits),
                Operand::Integer(_) | Operand::Decimal { .. } => {
                    return Err(Error::Render(
                        "Log10 tick projection does not support exact integer or decimal operands"
                            .into(),
                    ));
                }
                _ if exponent.to_bits() == self.range.0.to_bits() => raw.0,
                _ if exponent.to_bits() == self.range.1.to_bits() => raw.1,
                Operand::Multiplicative(value) => formatter.lattice_binary(value)?,
                Operand::PowerOfTen(_) => formatter.affine_binary64((exponent, exponent), 0, 1)?,
            };
        }
        Ok(())
    }
}
struct Sources<'a> {
    view: LocatorView<'a>,
    generation: TickGeneration,
    upper: usize,
    ordinal: usize,
    cap: usize,
    base: f64,
    log_base: u64,
    factor: usize,
    previous_step: Option<f64>,
    intervals_done: bool,
    terminal_emitted: bool,
    operands: Option<Vec<crate::numeric::operand::Operand>>,
    corners: Option<corners::CornerSpan<'a>>,
}

impl<'a> Sources<'a> {
    fn new(
        projection: &'a Projection,
        side: AxisSide,
        view: LocatorView<'a>,
        generation: TickGeneration,
        theme: &crate::text::TextRequestContext<'_, '_>,
        corner_frame: Option<&FrameTheme>,
    ) -> Result<Self, Error> {
        let LocatorView {
            range,
            log,
            mapping,
            ..
        } = view;
        // Validate semantic inputs before asking for the metric probe or environment.
        if !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
            return Err(Error::Data(
                "numeric tick domain must be finite and strictly ascending".into(),
            ));
        }
        generation.validate_scale(log)?;
        let upper = if generation.is_automatic() && mapping.scale.is_nonlinear() {
            let span = match side {
                AxisSide::Bottom => projection.panel_box().width(),
                AxisSide::Left => projection.panel_box().height(),
            };
            ((span / 80.).floor() as usize).clamp(2, 8)
        } else if generation.is_interval() || generation.target_count().is_some() {
            1
        } else {
            locator_seed(view.positions_only, projection, side, theme)?
        };

        let corners = if generation.is_automatic() {
            corners::CornerSpan::new(projection, side, corner_frame, theme.axes.get_ticks())?
        } else {
            None
        };
        if !(1..=MAX_TICKS).contains(&upper) {
            return Err(Error::Render(
                "numeric axis seed cap must be in 1..=10000".into(),
            ));
        }
        // Binary64's full decimal span has at most 633 decade bases. Integer
        // intervals have at most 20. Include the one terminal midpoint source.
        let integral_count =
            (range.1.min(308.0).floor() - range.0.max(-323.0).ceil() + 1.0).max(0.0) as usize;
        let target = generation.target_count();
        let upper = target.unwrap_or(upper);
        let singleton = target == Some(1)
            || (!generation.is_interval() && generation.get_maximum_count() == Some(1));
        let cap = match &generation {
            value
                if value.interval_parameters().is_some_and(|parameters| {
                    parameters.3 == crate::coordinates::TickRequirement::Fixed
                }) =>
            {
                1
            }
            _ if singleton => 1,
            value if value.decade_step().is_some() => 4 * 20 + 1,
            value if value.is_interval() => 4 * 633 + 1,
            _ if log && integral_count >= 2 => {
                upper.min(integral_count) + usize::from(target.is_none())
            }
            _ => upper
                .checked_add(1)
                .ok_or_else(|| Error::Render("tick source program length overflow".into()))?,
        };
        let base = generation
            .interval_parameters()
            .map_or(0.0, |parameters| parameters.0);
        let log_base = generation.decade_step().map_or(0, u64::from);
        Ok(Self {
            view,
            generation,
            upper,
            ordinal: 0,
            cap,
            base,
            log_base,
            factor: 0,
            previous_step: None,
            intervals_done: false,
            terminal_emitted: false,
            operands: None,
            corners,
        })
    }

    fn uses_scale_locator(&self) -> bool {
        self.generation.is_automatic() && self.view.mapping.scale.is_nonlinear()
    }

    fn next_kind(&mut self) -> SourceKind {
        let interval = self.generation.is_interval();
        let target = self.generation.target_count();
        if self.fixed() {
            return SourceKind::Additive(self.base);
        }
        if target == Some(1) || (!interval && self.generation.get_maximum_count() == Some(1)) {
            return SourceKind::Midpoint;
        }
        if interval && !self.intervals_done {
            loop {
                let decades = self.generation.decade_step().is_some();
                let maximum = if decades {
                    let (lo, hi) = self.view.range;
                    lo.max(-323.0).abs().max(hi.min(308.0).abs())
                } else {
                    let view = if self.view.log
                        && self
                            .generation
                            .interval_parameters()
                            .is_some_and(|parameters| {
                                parameters.2 == crate::coordinates::TickSpace::Data
                            }) {
                        self.view.raw.unwrap_or(self.view.range)
                    } else {
                        self.view.range
                    };
                    let origin = self
                        .generation
                        .interval_parameters()
                        .map_or(0.0, |parameters| parameters.1);
                    (view.0 - origin).abs().max((view.1 - origin).abs())
                };
                let factor = self.factor;
                self.factor += 1;
                let kind = if decades {
                    self.log_base
                        .checked_mul([1, 2, 3, 5][factor])
                        .map(SourceKind::LogInterval)
                } else {
                    let step = self.base * FACTORS[factor];
                    let kind = (step.is_finite() && self.previous_step != Some(step))
                        .then_some(SourceKind::Additive(step));
                    if kind.is_some() {
                        self.previous_step = Some(step);
                    }
                    kind
                };
                if self.factor == 4 {
                    self.factor = 0;
                    if decades {
                        let next = self.log_base.checked_mul(10);
                        self.intervals_done = self.log_base as f64 > maximum || next.is_none();
                        if let Some(next) = next {
                            self.log_base = next;
                        }
                    } else {
                        let next = self.base * 10.0;
                        self.intervals_done = self.base > maximum || !next.is_finite();
                        self.base = next;
                    }
                }
                if let Some(kind) = kind {
                    return kind;
                }
                if self.intervals_done {
                    break;
                }
            }
        }
        if !interval {
            let minimum_seed = if self.uses_scale_locator() { 2 } else { 1 };
            let count =
                (self.view.range.1.min(308.0).floor() - self.view.range.0.max(-323.0).ceil() + 1.0)
                    .max(0.0) as usize;
            if self.view.log && count >= 2 {
                if target.is_some() {
                    let desired = self.upper.min(count).saturating_sub(self.ordinal);
                    return if desired < 2 {
                        SourceKind::Midpoint
                    } else if desired == count {
                        SourceKind::LogIntegral
                    } else {
                        SourceKind::LogSubset(desired)
                    };
                }
                if self.ordinal == 0 {
                    return SourceKind::LogIntegral;
                }
                let desired = self.upper.min(count).saturating_sub(self.ordinal - 1);
                if desired >= 2 {
                    return SourceKind::LogSubset(desired);
                }
            } else if self.upper.saturating_sub(self.ordinal) >= minimum_seed {
                return SourceKind::Adaptive(self.upper - self.ordinal);
            }
        }
        SourceKind::Midpoint
    }

    fn next(&mut self) -> Result<(TickSource, Option<Vec<f64>>), Error> {
        if self.ordinal >= self.cap {
            return Err(Error::Render("numeric axis source cap exhausted".into()));
        }
        if self.terminal_emitted {
            return Err(Error::Render(
                "numeric axis source order exhausted after midpoint".into(),
            ));
        }

        if self.view.log
            && self
                .generation
                .interval_parameters()
                .is_some_and(|parameters| parameters.2 == crate::coordinates::TickSpace::Data)
        {
            self.view.raw = Some(interval::data_range(self.view.range, self.view.raw)?);
        }
        self.operands = None;
        let kind = self.next_kind();
        self.terminal_emitted = kind == SourceKind::Midpoint || self.fixed();
        let source = TickSource {
            kind,
            ordinal: self.ordinal,
            cap: self.cap,
            precision: None,
        };
        self.ordinal += 1;
        let positions = if let Some(mut positions) = self.positions(kind)? {
            if let Some(corners) = self.corners {
                corners.select(positions)?
            } else {
                self.view
                    .retain_visible(&mut positions, self.operands.as_mut())?;
                (!positions.is_empty() || self.fixed()).then_some(positions)
            }
        } else {
            None
        };
        Ok((source, positions))
    }

    fn positions(&mut self, kind: SourceKind) -> Result<Option<Vec<f64>>, Error> {
        let mut maximum = self.generation.get_maximum_count().unwrap_or(
            if self.generation.target_count().is_some() || self.generation.is_interval() {
                usize::MAX
            } else {
                MAX_TICKS
            },
        );
        if !self.generation.is_interval() && self.generation.target_count().is_none() {
            maximum = maximum.min(MAX_TICKS);
        }
        Ok(match kind {
            SourceKind::Adaptive(seed) if self.uses_scale_locator() => Some(
                self.view
                    .mapping
                    .scale
                    .automatic_ticks(self.view.range, seed)?,
            ),
            SourceKind::Adaptive(seed) => {
                adaptive_positions(self.view.range, seed, maximum, self.corners.is_none())?
            }
            SourceKind::Additive(step) => {
                self.interval_positions(self.view.range, step, maximum)?
            }
            SourceKind::LogInterval(step) => {
                let clamped = (self.view.range.0.max(-323.0), self.view.range.1.min(308.0));
                if clamped.0 > clamped.1 {
                    self.intervals_done = true;
                    None
                } else {
                    self.interval_positions(clamped, step as f64, maximum)?
                }
            }
            SourceKind::LogIntegral | SourceKind::LogSubset(_) => {
                let first = self.view.range.0.max(-323.0).ceil() as i32;
                let count = (self.view.range.1.min(308.0).floor() as i32 - first + 1) as usize;
                let desired = if let SourceKind::LogSubset(desired) = kind {
                    desired
                } else {
                    count
                };
                if desired > maximum {
                    return Ok(None);
                }
                let mut positions = Vec::new();
                reserve(&mut positions, desired)?;
                for index in 0..desired {
                    positions.push(
                        f64::from(first)
                            + ((index * (count - 1) + (desired - 1) / 2) / (desired - 1)) as f64,
                    );
                }
                Some(positions)
            }
            SourceKind::Midpoint => {
                let position = if let Some(corners) = self.corners {
                    corners.midpoint()?
                } else {
                    Some(f64::midpoint(self.view.range.0, self.view.range.1))
                };
                if let Some(position) = position {
                    let mut positions = Vec::new();
                    reserve(&mut positions, 1)?;
                    positions.push(position);
                    Some(positions)
                } else {
                    None
                }
            }
            SourceKind::Supplied
            | SourceKind::Temporal { .. }
            | SourceKind::Exact
            | SourceKind::ExactCount
            | SourceKind::Multiplicative
            | SourceKind::Function => {
                unreachable!("not adaptive sources")
            }
        })
    }

    fn fixed(&self) -> bool {
        self.generation
            .interval_parameters()
            .is_some_and(|parameters| parameters.3 == crate::coordinates::TickRequirement::Fixed)
    }

    fn interval_positions(
        &mut self,
        range: (f64, f64),
        step: f64,
        maximum: usize,
    ) -> Result<Option<Vec<f64>>, Error> {
        let (_, origin, space, requirement) = self
            .generation
            .interval_parameters()
            .ok_or_else(|| Error::Render("interval source lacks its normalized policy".into()))?;
        let positions = interval::positions(
            range,
            self.view.raw,
            self.view.log,
            (step, origin, space, requirement),
            maximum,
        )?;
        let Some(positions) = positions else {
            return if self.fixed() {
                Err(Error::Render(
                    "fixed interval count exceeds its configured maximum or storage representation"
                        .into(),
                ))
            } else {
                Ok(None)
            };
        };
        if positions.coordinates.is_empty() && !self.fixed() {
            return Ok(None);
        }
        self.operands = positions
            .data
            .map(|data| {
                crate::data::source::collect_source(
                    data.into_iter()
                        .map(|value| Ok(crate::numeric::operand::Operand::number(value, false))),
                )
            })
            .transpose()?;
        Ok(Some(positions.coordinates))
    }
}

impl NumericTickPlan {
    fn generated_ticks(positions: &[f64], labels: &[String]) -> Result<Vec<DisplayTick>, Error> {
        crate::data::source::collect_source(positions.iter().copied().zip(labels).map(
            |(position, label)| {
                Ok(DisplayTick::new(
                    position,
                    crate::data::source::copy_source_string(label)?,
                ))
            },
        ))
    }

    fn omitted(
        positions: &[f64],
        operands: &[crate::numeric::operand::Operand],
        integral: bool,
        mut source: TickSource,
    ) -> Result<Option<Self>, Error> {
        if let Some((labels, precision)) =
            crate::numeric::profiles::format_automatic_operands(operands)?
        {
            let mut order = crate::data::source::collect_source((0..labels.len()).map(Ok))?;
            if crate::numeric::set::labels_distinguish(operands, &labels, &mut order)? {
                source.precision = Some(precision);
                let ticks = Self::generated_ticks(positions, &labels)?;
                let set = crate::numeric::set::FormattedSet {
                    members: crate::data::source::collect_source(operands.iter().cloned().map(Ok))?,
                    labels,
                    precision,
                    ..crate::numeric::set::FormattedSet::default()
                };
                return Ok(Some(Self {
                    ticks,
                    source,
                    numeric: Some(crate::data::source::source_arc(set)?),
                    unlabelled: None,
                    temporal_context: None,
                }));
            }
        }
        let mut formatter = crate::numeric::power::certified::PowerFormatter::default();
        for precision in std::iter::once(0).chain(2..=17) {
            let labels = crate::data::source::collect_source(operands.iter().map(|value| {
                crate::numeric::profiles::format_operand(value, integral, precision, &mut formatter)
            }))?;
            let mut order = crate::data::source::collect_source((0..labels.len()).map(Ok))?;
            if crate::numeric::set::labels_distinguish(operands, &labels, &mut order)? {
                source.precision = Some(u8::try_from(precision).expect("bounded precision"));
                let ticks = Self::generated_ticks(positions, &labels)?;
                let set = crate::numeric::set::FormattedSet {
                    members: crate::data::source::collect_source(operands.iter().cloned().map(Ok))?,
                    labels,
                    precision: source.precision.expect("selected precision"),
                    ..crate::numeric::set::FormattedSet::default()
                };
                return Ok(Some(Self {
                    ticks,
                    source,
                    numeric: Some(crate::data::source::source_arc(set)?),
                    unlabelled: None,
                    temporal_context: None,
                }));
            }
        }
        Ok(None)
    }
    fn formatted(
        positions: &[f64],
        operands: &[crate::numeric::operand::Operand],
        format: &crate::numeric::source::AxisRequest<'_>,
        theme: &crate::text::TextRequestContext<'_, '_>,
        mut source: TickSource,
        source_indices: Option<&[usize]>,
    ) -> Result<Option<Self>, Error> {
        let Some(policy) = format.format else {
            return Ok(None);
        };
        let Some(set) = policy.materialize(
            format.binding.operation,
            format.actual_context(operands, source_indices)?,
            true,
        )?
        else {
            return Ok(None);
        };
        source.precision = Some(set.precision);
        let ticks = Self::generated_ticks(positions, &set.labels)?;
        set.admit_explanation(
            theme,
            format
                .explanation_role
                .unwrap_or(&theme.typography.axes.tick_label),
        )?;
        Ok(Some(Self {
            ticks,
            source,
            numeric: Some(crate::data::source::source_arc(set)?),
            unlabelled: None,
            temporal_context: None,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn measure_selected_source(
        range: (f64, f64),
        generation: TickGeneration,
        coordinates: TickCoordinates,
        projection: &Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        format: Option<&crate::numeric::source::AxisRequest<'_>>,
        scope: &crate::layout::fit::FitScope,
        corner_frame: Option<&FrameTheme>,
    ) -> Result<Self, crate::layout::fit::PlanError> {
        let (positions_only, capture_unlabelled) = match format.map(|request| request.phase) {
            Some(crate::numeric::source::AxisNumericPhase::Positions {
                capture_operands, ..
            }) => (true, capture_operands),
            _ => (false, false),
        };
        let view = LocatorView::new(
            projection.axis_mapping(side),
            range,
            coordinates,
            generation.is_automatic(),
            positions_only,
            capture_unlabelled,
        );
        if generation.position_function().is_some() {
            return function::plan(view, projection, side, theme, format, scope);
        }
        let format = format.filter(|request| !view.positions_only && request.format.is_some());
        if let Some(parameters) = generation.exact_parameters() {
            return count::plan(view, parameters, projection, side, theme, format, scope);
        }
        if let Some(parameters) = generation.multiplicative_parameters() {
            return geometric::plan(
                view,
                parameters,
                generation.get_maximum_count(),
                projection,
                side,
                theme,
                format,
                scope,
            );
        }
        let mut sources = Sources::new(projection, side, view, generation, theme, corner_frame)?;
        loop {
            let (source, positions) = sources.next()?;
            let corner_miss = source.kind == SourceKind::Midpoint && positions.is_none();
            if let Some(positions) = positions {
                if positions.is_empty() {
                    return Ok(Self {
                        ticks: Vec::new(),
                        source,
                        numeric: None,
                        unlabelled: None,
                        temporal_context: None,
                    });
                }
                let operands = if let Some(operands) = sources.operands.take() {
                    operands
                } else if !view.log && format.is_some() && view.mapping.scale.is_nonlinear() {
                    crate::numeric::source::operands_for_axis_scale(view.mapping.scale, &positions)?
                } else {
                    crate::data::source::collect_source(positions.iter().map(|value| {
                        Ok(crate::numeric::operand::Operand::number(*value, view.log))
                    }))?
                };
                if view.positions_only {
                    return Ok(view.unlabelled(&positions, operands, None, source)?);
                }
                let plan = if let Some(format) = format {
                    Self::formatted(&positions, &operands, format, theme, source, None)?
                } else {
                    let integral = view.log
                        && matches!(
                            source.kind,
                            SourceKind::LogIntegral
                                | SourceKind::LogSubset(_)
                                | SourceKind::LogInterval(_)
                        );
                    Self::omitted(&positions, &operands, integral, source)?
                };
                if let Some(mut plan) = plan {
                    view.physical_ticks(&mut plan.ticks, &operands)?;
                    if labels_fit(&plan, projection, side, theme)? {
                        return Ok(plan);
                    }
                }
            }
            if source.kind == SourceKind::Midpoint || sources.fixed() {
                return Err(scope
                    .child(
                        match side {
                            AxisSide::Bottom => crate::layout::AddressRole::AxisBottom,
                            AxisSide::Left => crate::layout::AddressRole::AxisLeft,
                        },
                        0,
                    )?
                    .failure(
                        crate::layout::fit::FitKind::Tick,
                        if sources.fixed() {
                            "complete fixed interval source does not fit assigned span"
                        } else if corner_miss {
                            "automatic tick has no representable position with the required frame corner clearance"
                        } else {
                            "numeric axis terminal midpoint label does not fit assigned span"
                        },
                    )
                    .into());
            }
        }
    }
}

pub(crate) fn format_label(
    value: f64,
    log: bool,
    integral: bool,
    precision: usize,
) -> Result<String, Error> {
    use crate::numeric::profiles::BuiltinProfile;
    let precision = if precision == 0 {
        None
    } else {
        Some(
            u8::try_from(precision)
                .map_err(|_| Error::Data("numeric source precision is not representable".into()))?,
        )
    };
    let profile = if integral {
        BuiltinProfile::ForestIntegral
    } else if log {
        BuiltinProfile::ForestExpression(precision)
    } else {
        BuiltinProfile::Automatic(precision)
    };
    profile.format(value)
}

/// Prepare a guide source before fonts through the common automatic profile.
pub(crate) fn format_guide_label(value: f64, precision: usize) -> Result<String, Error> {
    format_label(value, false, false, precision)
}

pub(super) fn labels_fit(
    plan: &NumericTickPlan,
    projection: &Projection,
    side: AxisSide,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<bool, Error> {
    labels_fit_for_source(&plan.ticks, projection, side, theme, plan.source)
}

#[expect(
    clippy::too_many_lines,
    reason = "candidate sources use the same original-index eligibility, measured cell placement and protected group reduction as final axes"
)]
pub(crate) fn labels_fit_for_source(
    ticks: &[DisplayTick],
    projection: &Projection,
    side: AxisSide,
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: TickSource,
) -> Result<bool, Error> {
    if let Some(crate::text::orientation::Orientation::Automatic(angles)) = theme
        .tick_text_appearance(side)
        .layout
        .and_then(|request| request.instructions().orientation.as_ref())
        .map(|orientation| &orientation.0)
    {
        if ticks.iter().all(DisplayTick::suppressed) || theme.tick_text_appearance(side).hidden() {
            return Ok(true);
        }
        for angle in angles {
            let mut selected_appearance = theme.theme.clone();
            selected_appearance.text_layouts.ticks[usize::from(side == AxisSide::Left)] = theme
                .tick_text_appearance(side)
                .layout
                .map(|request| request.clone().rotation(*angle));
            let selected = crate::text::TextRequestContext {
                theme: &selected_appearance,
                ..*theme
            };
            if labels_fit_for_source(ticks, projection, side, &selected, source)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let appearance = theme.tick_text_appearance(side);
    if appearance.hidden() {
        return Ok(true);
    }
    let eligible = crate::data::source::collect_source(
        ticks
            .iter()
            .enumerate()
            .filter(|(_, tick)| !tick.suppressed())
            .map(|(index, _)| Ok(index)),
    )?;
    let visibility = appearance
        .layout
        .and_then(|request| request.instructions().visibility.as_ref());
    let environment = theme.text.prepared_font_environment()?;
    for &index in &eligible {
        if appearance.includes(index, &eligible) {
            environment
                .admit_text(
                    appearance.theme.get_stack(),
                    appearance.theme.get_weight().into(),
                    ticks[index].label.required_source("generated tick label")?,
                    None,
                )
                .map_err(|error| {
                    Error::from(error).with_prefix(match (source.kind, side) {
                        (SourceKind::Temporal { .. }, AxisSide::Bottom) => "x-axis",
                        (SourceKind::Temporal { .. }, AxisSide::Left) => "y-axis",
                        _ => "numeric axis candidate text admission",
                    })
                })?;
        }
    }
    let allow = super::cells::allows_overlap(appearance);
    let cells = match super::cells::assign(
        ticks,
        source,
        !allow,
        None,
        None,
        &crate::coordinates::CategoryLabelSelection::all(),
        projection,
        side,
        &crate::layout::fit::FitScope::root(),
        false,
        None,
    ) {
        Ok(cells) => cells,
        Err(crate::layout::fit::PlanError::Fit(_)) => return Ok(false),
        Err(crate::layout::fit::PlanError::Fatal(error)) => return Err(error),
    };
    let mut candidates = Vec::new();
    crate::data::source::reserve_source(&mut candidates, eligible.len())?;
    let mut selected_plans = Vec::new();
    crate::data::source::reserve_source(&mut selected_plans, eligible.len())?;
    for (index, (tick, cell)) in ticks.iter().zip(&cells).enumerate() {
        if tick.suppressed() {
            continue;
        }
        if visibility.is_some_and(|policy| !policy.includes(index, &eligible)) {
            continue;
        }
        let plan = match tick.measure_label(
            index,
            *cell,
            side,
            projection.panel_box(),
            f64::from(u32::MAX),
            theme,
            &crate::layout::fit::ROOT_SCOPE,
        ) {
            Ok(plan) => plan,
            Err(crate::layout::fit::PlanError::Fit(_)) => return Ok(false),
            Err(crate::layout::fit::PlanError::Fatal(error)) => return Err(error),
        };
        selected_plans.push(plan);
    }
    match crate::layout::text::font_fit::uniform(
        theme,
        &mut selected_plans,
        &crate::layout::fit::ROOT_SCOPE,
    ) {
        Ok(()) => {}
        Err(crate::layout::fit::PlanError::Fit(_)) => return Ok(false),
        Err(crate::layout::fit::PlanError::Fatal(error)) => return Err(error),
    }
    let mut selected_plans = selected_plans.into_iter();
    for (index, (tick, cell)) in ticks.iter().zip(cells).enumerate() {
        if tick.suppressed() || visibility.is_some_and(|policy| !policy.includes(index, &eligible))
        {
            continue;
        }
        let plan = selected_plans.next().expect("selected tick metric");
        let Some(placement) = cell.placement(&plan, side, 0.0)? else {
            return Ok(false);
        };
        candidates.push(crate::layout::text::visibility::Candidate {
            index,
            position: cell.center,
            bounds: crate::layout::text::placement::footprint(placement, &plan)?,
        });
    }
    if let Some(policy) = visibility {
        let panel = projection.panel_box();
        let region = match side {
            AxisSide::Bottom => {
                crate::layout::PixelRect::new(panel.x0, panel.x1, -f64::MAX, f64::MAX)
            }
            AxisSide::Left => {
                crate::layout::PixelRect::new(-f64::MAX, f64::MAX, panel.y0, panel.y1)
            }
        };
        let failure = appearance
            .layout
            .and_then(|request| request.instructions().overflow.as_ref())
            .map_or(crate::text::TextFailure::Error, |overflow| overflow.failure);
        return match crate::layout::text::visibility::reduce(
            policy,
            &eligible,
            &candidates,
            region,
            failure,
            &crate::layout::fit::ROOT_SCOPE,
        ) {
            Ok(_) => Ok(true),
            Err(crate::layout::fit::PlanError::Fit(_)) => Ok(false),
            Err(crate::layout::fit::PlanError::Fatal(error)) => Err(error),
        };
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
