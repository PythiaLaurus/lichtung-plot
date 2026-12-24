//! Sweep all real events in increasing x. End and start events are applied
//! together, so two layers can never refer to different sides of a jump.
use super::{
    PreparedStack, StackAlignment, StackBaseline, StackNode, StackObservation, StackOptions,
    StackSpan, StackplotResult,
};
use crate::{
    builder::PlotDescription,
    data::{
        category::CategoryKey,
        source::{collect_source, push_source},
        AxisValues, PlotData, RawKey,
    },
    plots::{
        stack::{prefixes, rounded, Prefix},
        StackNorm,
    },
    Error, Result,
};
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};
use std::collections::{BTreeMap, BTreeSet};

struct Sample {
    segment: Option<usize>,
    x: Q,
    value: Option<Q>,
    index: usize,
}

#[derive(Default)]
struct Event<'a> {
    entering: Vec<(usize, [&'a Sample; 2])>,
    leaving: Vec<usize>,
}

struct Contribution {
    key: usize,
    members: [usize; 2],
    value: Q,
    fraction: Q,
    negative: bool,
    crossing: bool,
}

impl Contribution {
    fn at(key: usize, [a, b]: [&Sample; 2], x: &Q, other: &Q) -> Self {
        let (start, end) = (a.value.as_ref().unwrap(), b.value.as_ref().unwrap());
        let fraction = (x - &a.x) / (&b.x - &a.x);
        let value = start + (end - start) * &fraction;
        let negative = if value.is_zero() {
            if other > x {
                end.is_negative()
            } else {
                start.is_negative()
            }
        } else {
            value.is_negative()
        };
        Self {
            crossing: value.is_zero() && !start.is_zero() && !end.is_zero(),
            key,
            members: [a.index, b.index],
            value,
            fraction,
            negative,
        }
    }
    fn node(
        &self,
        x: f64,
        prefix: &Prefix,
        base: &Q,
        display: Option<&crate::units::Converter>,
        norm: StackNorm,
    ) -> Result<StackNode> {
        // Keep the exact quotient until the display scaling is complete.
        let height = |q: &Q| match display {
            Some(map) => map.combine(Q::zero(), q.clone(), false),
            None => rounded(q),
        };
        let observation = if self.fraction.is_zero() {
            Some(self.members[0])
        } else if self.fraction.is_integer() {
            Some(self.members[1])
        } else {
            None
        };
        let thickness = height(&prefix.thickness)?;
        Ok(StackNode {
            x,
            value: if norm == StackNorm::None {
                thickness
            } else {
                rounded(&self.value)?
            },
            thickness,
            start: height(&(&prefix.start + base))?,
            end: height(&(&prefix.end + base))?,
            baseline: height(base)?,
            fraction: rounded(&self.fraction)?,
            observation,
            crossing: self.crossing,
        })
    }
}

#[derive(Default)]
struct Stream {
    center: Q,
    previous: BTreeMap<usize, Q>,
}
impl Stream {
    fn bottom(&mut self, mode: StackBaseline, values: &[Contribution], stack: &[Prefix]) -> Q {
        if mode == StackBaseline::Zero {
            return Q::zero();
        }
        let total = &stack.last().expect("active column").end;
        let two = Q::from_integer(2.into());
        match mode {
            StackBaseline::Zero => unreachable!(),
            StackBaseline::Sym => -total / two,
            StackBaseline::Wiggle => {
                let sum: Q = stack.iter().map(|p| &p.start + &p.end).sum();
                -sum / Q::from_integer((2 * stack.len()).into())
            }
            StackBaseline::WeightedWiggle => {
                if self.previous.is_empty() {
                    self.center = Q::zero();
                } else if !total.is_zero() {
                    // w - 1/2 = (T - start - end) / (2T).
                    let delta: Q = values
                        .iter()
                        .zip(stack)
                        .map(|(v, p)| {
                            let prev = self.previous.get(&v.key).cloned().unwrap_or_default();
                            (total - &p.start - &p.end) * (&p.thickness - prev)
                        })
                        .sum();
                    self.center += delta / (total * &two);
                }
                self.previous = values
                    .iter()
                    .zip(stack)
                    .map(|(v, p)| (v.key, p.thickness.clone()))
                    .collect();
                &self.center - total / two
            }
        }
    }

    fn column(
        &mut self,
        options: StackOptions,
        x: &Q,
        values: &[Contribution],
        display: Option<&crate::units::Converter>,
    ) -> Result<Vec<StackNode>> {
        let x = rounded(x)?;
        let stack = prefixes(
            values.iter().map(|v| (&v.value, v.negative)),
            options.normalization,
        )
        .map_err(|e| e.with_prefix(&format!("stackplot x={x}")))?;
        let base = self.bottom(options.baseline, values, &stack);
        collect_source(
            values
                .iter()
                .zip(stack)
                .map(|(v, p)| v.node(x, &p, &base, display, options.normalization)),
        )
    }
}

fn events(groups: &[Vec<Sample>], mode: StackAlignment) -> Result<BTreeMap<Q, Event<'_>>> {
    let raw: BTreeSet<_> = groups.iter().flatten().map(|s| &s.x).collect();
    let mut events = BTreeMap::<Q, Event<'_>>::new();
    if mode == StackAlignment::UnionSupport {
        // Even an isolated record can be a knot in another layer's support.
        for x in &raw {
            events.entry((*x).clone()).or_default();
        }
    }
    for (key, series) in groups.iter().enumerate() {
        for pair in series.windows(2) {
            crate::operation::check()?;
            let (a, b) = (&pair[0], &pair[1]);
            if a.segment != b.segment {
                continue;
            }
            if a.x == b.x {
                if mode != StackAlignment::UnionSupport {
                    return Err(Error::Data(format!("stackplot repeated x={} at records {} and {}; select union_support for jumps",rounded(&a.x)?,a.index,b.index).into()));
                }
                continue;
            }
            let (Some(u), Some(v)) = (&a.value, &b.value) else {
                continue;
            };
            if mode == StackAlignment::Exact
                && raw
                    .range::<Q, _>((
                        std::ops::Bound::Excluded(&a.x),
                        std::ops::Bound::Excluded(&b.x),
                    ))
                    .next()
                    .is_some()
            {
                continue;
            }
            events
                .entry(a.x.clone())
                .or_default()
                .entering
                .push((key, [a, b]));
            events.entry(b.x.clone()).or_default().leaving.push(key);
            if u.is_positive() && v.is_negative() || u.is_negative() && v.is_positive() {
                let zero = &a.x + (&b.x - &a.x) * u / (u - v);
                events.entry(zero).or_default();
            }
        }
    }
    Ok(events)
}

fn sweep(
    groups: &[Vec<Sample>],
    options: StackOptions,
    obs: &[StackObservation],
    display: Option<&crate::units::Converter>,
) -> Result<Vec<StackSpan>> {
    let mut spans = Vec::new();
    let mut active = BTreeMap::new();
    let mut stream = Stream::default();
    let mut events = events(groups, options.alignment)?.into_iter().peekable();
    while let Some((x, event)) = events.next() {
        crate::operation::checkpoint()?;
        let Some((right, _)) = events.peek() else {
            break;
        };
        for key in event.leaving {
            active.remove(&key);
        }
        for (key, pair) in event.entering {
            if active.insert(key, pair).is_some() {
                return Err(Error::Data(
                    format!(
                        "stackplot series {:?}: overlapping groups at x={}",
                        obs[pair[0].index].series,
                        rounded(&x)?
                    )
                    .into(),
                ));
            }
        }
        if active.is_empty()
            || options.alignment == StackAlignment::Interpolate && active.len() != groups.len()
        {
            stream = Stream::default();
            continue;
        }
        let side = |at: &Q, other: &Q| {
            collect_source(
                active
                    .iter()
                    .map(|(&key, &pair)| Ok(Contribution::at(key, pair, at, other))),
            )
        };
        let left = side(&x, right)?;
        let l = stream.column(options, &x, &left, display)?;
        let r = stream.column(options, right, &side(right, &x)?, display)?;
        for ((v, left), right) in left.into_iter().zip(l).zip(r) {
            let a = &obs[v.members[0]];
            push_source(
                &mut spans,
                StackSpan {
                    series: a.series.clone(),
                    members: v.members,
                    left,
                    right,
                },
            )?;
        }
    }
    Ok(spans)
}

fn temporal_key(x: &AxisValues, i: usize) -> Option<RawKey> {
    match x {
        AxisValues::Date(v) => v.get(i)?.map(RawKey::Date),
        AxisValues::Instant(v) => v.get(i)?.cloned().map(RawKey::Instant),
        AxisValues::Duration(v) => v.get(i)?.map(RawKey::Duration),
        _ => None,
    }
}

// Stack the original quantities even when an affine rescaling of the
// observations would change the rounded interpolation fractions.
fn height_mapping(
    chart: &PlotDescription,
    obs: &mut [StackObservation],
) -> Result<Option<crate::units::Converter>> {
    let side = chart.payload.axis_order.pair([0, 1])[1];
    let Some(target) = chart.payload.axes[side].effective_unit() else {
        return Ok(None);
    };
    let relation = chart.axis_equivalency(side);
    let map = if chart.stack.normalization == StackNorm::None {
        let source = chart
            .source_unit(side)
            .ok_or_else(|| Error::Data("stackplot requires a thickness unit".into()))?;
        super::input::require_additive(target)?;
        let map = source.converter_in(target, relation)?;
        if !map.is_affine() || map.convert(0.)? != 0. {
            return Err(Error::Data(
                "stackplot: thickness requires a zero-preserving linear conversion".into(),
            ));
        }
        for row in obs {
            row.value = row.value.map(|value| map.convert(value)).transpose()?;
        }
        map
    } else {
        crate::plots::stack::share_converter(target, relation)?
    };
    Ok((!map.source().same_representation(map.target())).then_some(map))
}

// Map finished nodes without reordering the one-sided limits, observation
// identities or stream state. The rendering pass traces nonlinear edges in x.
fn map_x(
    chart: &PlotDescription,
    obs: &mut [StackObservation],
    spans: &mut [StackSpan],
    range: &mut (f64, f64),
) -> Result<Option<super::StackCurve>> {
    let side = chart.payload.axis_order.pair([0, 1])[0];
    let (Some(source), Some(target)) = (
        chart.source_unit(side),
        chart.payload.axes[side].effective_unit(),
    ) else {
        return Ok(None);
    };
    let map = source.converter_in(target, chart.axis_equivalency(side))?;
    let curve = if map.is_affine() {
        None
    } else {
        Some(super::StackCurve {
            inverse: map.inverse()?,
            map: map.clone(),
            intervals: collect_source(spans.iter().map(|s| Ok([s.left.x, s.right.x])))?,
        })
    };
    for row in obs {
        row.x = map.convert(row.x)?;
    }
    for span in spans {
        let (lo, hi) = map.convert_interval((span.left.x, span.right.x))?;
        (span.left.x, span.right.x) = if map.is_decreasing() {
            (hi, lo)
        } else {
            (lo, hi)
        };
    }
    *range = map.convert_interval(*range)?;
    Ok(curve)
}

impl PreparedStack {
    #[expect(
        clippy::too_many_lines,
        reason = "one pass validates source slots and builds ordered support per panel"
    )]
    pub(crate) fn new(chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<Self> {
        data.validate_row_source()?;
        let crate::input::PlotInput::Stackplot(input) = chart.input_ref() else {
            unreachable!()
        };
        let side = chart.payload.axis_order.pair([0, 1])[1];
        input.validate_addends(chart.input_unit(side))?;
        let options = chart.stack;
        let x = crate::data::strict_finite_f64(data, chart.x_col().expect("stack x"), "stackplot")?;
        let exact = chart.data_column(chart.x_col().unwrap()).unwrap();
        let owned = if exact.is_temporal() && data.temporal_axis(0).is_none() {
            chart.prepared_temporal_axis(0)?
        } else {
            None
        };
        let temporal = data.temporal_axis(0).or(owned.as_ref());
        let mut groups: Vec<Vec<Sample>> = (0..input.series.levels().len())
            .map(|_| Vec::new())
            .collect();
        let mut obs = Vec::new();
        let mut order = Vec::new();
        let mut ranges = [(f64::INFINITY, f64::NEG_INFINITY), (0., 0.)];
        for (index, x) in x.into_iter().enumerate() {
            let i = data.row_index(index);
            let key = input.series.key_at(i).ok_or_else(|| {
                Error::Data(
                    format!("stackplot null series at row {}", data.source_row(index)).into(),
                )
            })?;
            let g = input.series.level_index(i).unwrap();
            let value = input
                .value
                .get(i)
                .ok_or_else(|| Error::Data("stackplot missing value slot".into()))?;
            if let Some(v) = value {
                if !v.is_finite()
                    || v < 0.
                        && (options.baseline != StackBaseline::Zero
                            || options.normalization == StackNorm::Total)
                {
                    return Err(Error::Data(format!(
                        "stackplot series {key:?}, x={x}, row {}: invalid contribution {v} for {:?} / {:?}; \
                         signed thickness requires zero baseline and none or sign normalization",
                        data.source_row(index), options.baseline, options.normalization
                    ).into()));
                }
            }
            let coordinate = if let Some(axis) = temporal {
                Q::new(
                    num_bigint::BigInt::from(exact.exact_temporal_at(i).flatten().unwrap())
                        - axis.origin,
                    axis.divisor.into(),
                )
            } else {
                Q::from_float(x).unwrap()
            };
            let group = chart.payload.group.as_ref();
            let segment = group
                .map(|groups| {
                    groups.level_index(i).ok_or_else(|| {
                        Error::Data(
                            format!("stackplot null group at row {}", data.source_row(index))
                                .into(),
                        )
                    })
                })
                .transpose()?;
            if groups[g].is_empty() {
                push_source(&mut order, g)?;
            }
            let (slot, id) = input.observation_identity(chart, g, i);
            push_source(
                &mut groups[g],
                Sample {
                    segment,
                    x: coordinate,
                    value: value.and_then(Q::from_float),
                    index,
                },
            )?;
            push_source(
                &mut obs,
                StackObservation {
                    series: key,
                    group: group.and_then(|groups| groups.key_at(i)),
                    x,
                    temporal: temporal_key(&input.x, i),
                    value,
                    slot,
                    id,
                },
            )?;
            ranges[0].0 = ranges[0].0.min(x);
            ranges[0].1 = ranges[0].1.max(x);
        }
        // Long tables use panel-local first occurrence. Independent inputs
        // and matrices retain declaration order, even under panel selection.
        if !matches!(input.origin, super::Origin::Long) {
            order.sort_unstable();
        }
        let mut levels = Vec::new();
        let mut ordered = Vec::new();
        for g in order {
            let mut rows = std::mem::take(&mut groups[g]);
            let token = &input.series.levels()[g];
            levels.push(CategoryKey::from_raw(
                input.series.raw_field(),
                input.series.raw_category(token)?,
            ));
            crate::data::source::sort_source_by(&mut rows, |a, b| {
                a.segment
                    .cmp(&b.segment)
                    .then_with(|| a.x.cmp(&b.x))
                    .then(a.index.cmp(&b.index))
            })?;
            push_source(&mut ordered, rows)?;
        }
        let display = height_mapping(chart, &mut obs)?;
        let mut spans = sweep(&ordered, options, &obs, display.as_ref())?;
        let curve = map_x(chart, &mut obs, &mut spans, &mut ranges[0])?;
        for n in spans.iter().flat_map(|s| [&s.left, &s.right]) {
            ranges[1].0 = ranges[1].0.min(n.start).min(n.end);
            ranges[1].1 = ranges[1].1.max(n.start).max(n.end);
        }
        let mut ranges = chart.payload.axis_order.pair(ranges);
        ranges[0] = data.primary_input(0).physical_range(ranges[0], "x-axis")?;
        ranges[1] = data.primary_input(1).physical_range(ranges[1], "y-axis")?;
        Ok(Self {
            result: StackplotResult {
                slots: (0..obs.len()).map(|i| data.row_index(i)).collect(),
                domains: crate::stats::results::ResultDomains::default(),
                observations: obs.into(),
                spans: spans.into(),
            },
            levels,
            curve,
            ranges,
        })
    }
}
