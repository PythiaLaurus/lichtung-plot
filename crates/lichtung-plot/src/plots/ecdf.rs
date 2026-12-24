//! Standalone one-dimensional empirical cumulative distribution plots.

#![allow(
    clippy::float_cmp,
    reason = "validated finite jumps compare exactly for ties, zero-height steps and aligned display segments"
)]

use crate::alpha::{marks::line_style, AlphaTarget, AlphaUnitKind, ResolvedAlpha};
use crate::data::source::{push_source, reserve_source, sort_source_by};
use crate::data::{CollectivePair, PlotData, SourceMembers};
use crate::decorations::legend::source::{GuideSourceKey, LineRole};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::render::backend::{with_clip, Backend, LineStyle, Point2D};
use crate::spec::{EcdfStat, EcdfTail, PlotMeasureContext};
use crate::stats::{DistributionMass, DistributionSource};
use crate::theme::{AccentColors, CategoryColors};
use crate::{Error, NumericValues};
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) mod population;
pub(crate) mod result;
pub(crate) use population::Plan;

#[derive(Debug)]
pub(crate) struct EcdfCurve {
    identity: CollectivePair,
    x: Vec<f64>,
    values: Vec<f64>,
    integer_values: Option<Vec<crate::data::ExactInteger>>,
    mass_counts: Vec<usize>,
    mass_values: Option<Vec<f64>>,
    mass_unit: Option<crate::units::Unit>,
    value_unit: Option<crate::units::Unit>,
    x_unit: Option<crate::units::Unit>,
    denominator: Option<DistributionMass>,
    members: Vec<Vec<usize>>,
    tail: EcdfTail,
    stat: EcdfStat,
    pre_in_display: bool,
    start_baseline: f64,
    end_baseline: f64,
    line_alpha: Option<ResolvedAlpha>,
}

#[derive(Clone, Copy)]
enum Curves<'a> {
    All(Option<&'a [CollectivePair]>),
    One(
        &'a crate::elements::ElementRef,
        Option<&'a crate::data::GroupKey>,
    ),
}

#[derive(Debug)]
pub(crate) struct PreparedEcdf {
    order: crate::builder::AxisOrder,
    x_range: (f64, f64),
    maximum: f64,
    curves: Vec<EcdfCurve>,
}

fn ecdf_hist_stat(stat: EcdfStat) -> crate::spec::HistogramStat {
    match stat {
        EcdfStat::Proportion => crate::spec::HistogramStat::Probability,
        EcdfStat::Count => crate::spec::HistogramStat::Count,
        EcdfStat::Percent => crate::spec::HistogramStat::Percent,
    }
}

fn normalization_name(policy: &crate::stats::DistributionNormalization) -> &'static str {
    use crate::stats::DistributionNormalization::{By, Pooled, WithinGroup, WithinPanel};
    match policy {
        WithinGroup => "within_group",
        WithinPanel => "within_panel",
        Pooled => "pooled",
        By(_) => "by",
    }
}

fn group_label(
    chart: &crate::builder::PlotDescription,
    identity: &CollectivePair,
) -> Result<String, Error> {
    let key = crate::data::group_key::CollectiveKeys::new(chart, identity)?.key();
    Ok(match key {
        Some(key) => format!("{key:?}"),
        None => identity.description(false),
    })
}

fn positive_denominator(
    chart: &crate::builder::PlotDescription,
    pool: &super::histogram::mass::Total,
    label: &str,
    stat: EcdfStat,
    tail: EcdfTail,
) -> Result<(), Error> {
    if stat == EcdfStat::Count || pool.is_positive() {
        return Ok(());
    }
    Err(Error::Data(
        format!(
            "ecdf: normalization {} requires positive total mass for group {label} (stat={}, tail={})",
            normalization_name(&chart.payload.distribution_normalization),
            stat.name(),
            tail.name(),
        )
        .into(),
    ))
}

fn natural_unit(
    chart: &crate::builder::PlotDescription,
) -> Result<Option<crate::units::Unit>, Error> {
    let x_side = chart.payload.axis_order.pair([0, 1])[0];
    chart.distribution_height_unit(chart.source_unit(x_side))
}

#[derive(Clone)]
struct ValueUnits {
    converter: Option<crate::units::Converter>,
    unit: Option<crate::units::Unit>,
}

fn value_units(chart: &crate::builder::PlotDescription) -> Result<ValueUnits, Error> {
    let y_side = chart.payload.axis_order.pair([0, 1])[1];
    let natural = natural_unit(chart)?;
    if let Some(declared) = chart.source_unit(y_side) {
        match &natural {
            Some(unit) if declared.same_representation(unit) => {}
            _ => {
                return Err(Error::Data(
                    format!(
                        "ecdf: computed statistic unit cannot be declared as {}; use y_target_unit to change it",
                        declared.expression()
                    )
                    .into(),
                ));
            }
        }
    }
    let target = chart.payload.axes[y_side]
        .effective_unit()
        .cloned()
        .or_else(|| natural.clone());
    let (converter, unit) = match (&natural, target) {
        (Some(unit), Some(target)) if !unit.same_representation(&target) => {
            let converter = unit.converter_in(&target, chart.axis_equivalency(y_side))?;
            (Some(converter), Some(target))
        }
        (Some(_unit), Some(target)) => (None, Some(target)),
        (Some(unit), None) => (None, Some(unit.clone())),
        (None, Some(target)) => {
            return Err(Error::Data(
                format!(
                    "ecdf: statistic has no source unit to convert to {}; declare the sample unit first",
                    target.expression()
                )
                .into(),
            ));
        }
        (None, None) => (None, None),
    };
    Ok(ValueUnits { converter, unit })
}

#[derive(Debug, Clone, Copy)]
struct EcdfObservation {
    slot: usize,
    order: usize,
    x: f64,
    weight: Option<f64>,
}

#[derive(Debug)]
struct ObservationBuckets {
    observations: Vec<EcdfObservation>,
    members: Vec<Vec<usize>>,
    index: HashMap<CollectivePair, usize>,
}

impl ObservationBuckets {
    fn new(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        channels: &crate::data::ObservedCollectives,
        values: &[f64],
    ) -> Result<Self, Error> {
        let mut index = HashMap::new();
        index
            .try_reserve(channels.identities.len())
            .map_err(|error| Error::Render(format!("ecdf identity index: {error}").into()))?;
        for (bucket, identity) in channels.identities.iter().enumerate() {
            index.insert(identity.clone(), bucket);
        }
        let mut observations = Vec::new();
        reserve_source(&mut observations, values.len())?;
        let mut members = Vec::new();
        reserve_source(&mut members, channels.identities.len())?;
        members.resize_with(channels.identities.len(), Vec::new);
        for (order, (pair, &x)) in channels.rows.iter().zip(values).enumerate() {
            crate::operation::check()?;
            let slot = data.row_index(order);
            let bucket = *index
                .get(pair)
                .ok_or_else(|| Error::Render("ecdf observation identity was not indexed".into()))?;
            observations.push(EcdfObservation {
                slot,
                order,
                x,
                weight: chart.weight(slot)?,
            });
            push_source(&mut members[bucket], observations.len() - 1)?;
        }
        Ok(Self {
            observations,
            members,
            index,
        })
    }
}

#[derive(Clone, Copy)]
struct PrepareSpec<'a> {
    chart: &'a crate::builder::PlotDescription,
    position: Option<&'a crate::units::Converter>,
    units: &'a ValueUnits,
    stat: EcdfStat,
    tail: EcdfTail,
    weighted: bool,
}

struct JumpColumns {
    xs: Vec<f64>,
    members: Vec<Vec<usize>>,
    mass: super::histogram::mass::Masses,
}

struct CurveValues {
    values: Vec<f64>,
    integer_values: Option<Vec<crate::data::ExactInteger>>,
    mass_counts: Vec<usize>,
    mass_values: Option<Vec<f64>>,
    total: f64,
    denominator: DistributionMass,
}

fn population_weight_error(label: &str) -> Error {
    Error::Data(
        format!("ecdf: selected population weight sum exceeds finite binary64 for group {label}")
            .into(),
    )
}

fn build_jumps(
    observations: &[EcdfObservation],
    rows: &[usize],
    weighted: bool,
) -> Result<JumpColumns, Error> {
    use crate::plots::histogram::mass::Masses;
    let mut jump_count = 0_usize;
    let mut previous = None;
    for &row in rows {
        crate::operation::check()?;
        let x = observations[row].x;
        if previous != Some(x) {
            jump_count += 1;
            previous = Some(x);
        }
    }
    let mut xs = Vec::new();
    reserve_source(&mut xs, jump_count)?;
    let mut members = Vec::new();
    reserve_source(&mut members, jump_count)?;
    let mut mass = Masses::new(jump_count, weighted)?;
    let mut jump = 0_usize;
    let mut previous = None;
    for &row in rows {
        crate::operation::check()?;
        let observation = &observations[row];
        if previous != Some(observation.x) {
            if previous.is_some() {
                jump += 1;
            }
            xs.push(observation.x);
            members.push(Vec::new());
            previous = Some(observation.x);
        }
        let slots = members.get_mut(jump).expect("actual ecdf jump");
        push_source(slots, observation.slot)?;
        mass.add(jump, observation.weight)?;
    }
    Ok(JumpColumns { xs, members, mass })
}

fn curve_mass_values(
    mass: &super::histogram::mass::Masses,
    jump_count: usize,
    label: &str,
) -> Result<Vec<f64>, Error> {
    let mut values = Vec::new();
    reserve_source(&mut values, jump_count)?;
    for i in 0..jump_count {
        crate::operation::check()?;
        let value = mass
            .value(i, crate::spec::HistogramStat::Count, 1.)
            .ok_or_else(|| {
                Error::Data(
                    format!("ecdf: jump mass is not representable for group {label}").into(),
                )
            })?;
        if !value.is_finite() || value < 0.0 {
            return Err(Error::Data(
                format!("ecdf: invalid jump mass for group {label}").into(),
            ));
        }
        values.push(value);
    }
    Ok(values)
}

fn compute_curve_values(
    spec: &PrepareSpec<'_>,
    mut mass: super::histogram::mass::Masses,
    first_slot: usize,
    plan: &Plan,
    label: &str,
) -> Result<CurveValues, Error> {
    use crate::data::ExactInteger;
    use crate::stats::Cumulative;
    let pool = plan.pool(first_slot)?;
    positive_denominator(spec.chart, pool, label, spec.stat, spec.tail)?;
    let denominator = pool
        .denominator()
        .map_err(|_| population_weight_error(label))?;
    mass.normalize(Some(pool))
        .map_err(|_| population_weight_error(label))?;
    if spec.units.converter.is_some() && !spec.weighted && spec.stat == EcdfStat::Count {
        return Err(Error::Data(
            format!(
                "ecdf: exact integer count for group {label} cannot be converted to a different unit"
            )
            .into(),
        ));
    }
    let direction = if spec.tail == EcdfTail::AtOrBelow {
        Cumulative::Forward
    } else {
        Cumulative::Reverse
    };
    // Convert while scanning. Only the active prefix is held at full
    // precision; an ordinate is rounded once in its final representation.
    let stat = ecdf_hist_stat(spec.stat);
    let mut rows = mass.scan(direction, |count, weight| {
        crate::operation::check()?;
        let invalid = || {
            Error::Data(
                format!(
                    "ecdf: {} is not representable for group {label} at cumulative count {count}",
                    spec.stat.name()
                )
                .into(),
            )
        };
        let value = if let Some(converter) = &spec.units.converter {
            let ratio = mass
                .exact_ratio(count, weight, stat, 1.)
                .ok_or_else(invalid)?;
            converter.convert_ratio(&ratio).map_err(|error| {
                error.with_prefix(&format!(
                    "ecdf: group {label} statistic at cumulative count {count}"
                ))
            })?
        } else {
            mass.amount(count, weight, stat, 1.).ok_or_else(invalid)?
        };
        if !value.is_finite() || value < 0. {
            return Err(invalid());
        }
        Ok((count, value))
    })?;
    // The scan includes the current jump. Its complete endpoint is the
    // local mass over the selected denominator, including for shared pools.
    let total = if direction == Cumulative::Forward {
        rows.last()
    } else {
        rows.first()
    }
    .ok_or_else(|| Error::Render("ecdf group has no jumps".into()))?
    .1;
    if spec.tail == EcdfTail::Above {
        rows.rotate_left(1);
        *rows.last_mut().expect("nonempty jumps") = (0, 0.);
    }
    let jump_count = rows.len();
    let mut values = Vec::new();
    reserve_source(&mut values, jump_count)?;
    let mut integer_values = if !spec.weighted && spec.stat == EcdfStat::Count {
        let mut values = Vec::new();
        reserve_source(&mut values, jump_count)?;
        Some(values)
    } else {
        None
    };
    for (numerator_count, value) in rows {
        crate::operation::check()?;
        values.push(value);
        if let Some(exact) = &mut integer_values {
            exact.push(ExactInteger::from(numerator_count));
        }
    }
    let mass_values = if spec.weighted {
        Some(curve_mass_values(&mass, jump_count, label)?)
    } else {
        None
    };
    Ok(CurveValues {
        values,
        integer_values,
        mass_counts: mass.into_counts(),
        mass_values,
        total,
        denominator,
    })
}

fn prepare_curve(
    observations: &[EcdfObservation],
    rows: &[usize],
    identity: &CollectivePair,
    label: &str,
    plan: &Plan,
    spec: &PrepareSpec<'_>,
) -> Result<EcdfCurve, Error> {
    let JumpColumns { xs, members, mass } = build_jumps(observations, rows, spec.weighted)?;
    let first_slot = rows
        .first()
        .map(|&row| observations[row].slot)
        .ok_or_else(|| Error::Render("ecdf group has no observations".into()))?;
    let values = compute_curve_values(spec, mass, first_slot, plan, label)?;
    convert_curve(spec, identity, label, xs, values, members)
}

fn convert_x_coordinates(
    xs: Vec<f64>,
    position: Option<&crate::units::Converter>,
    label: &str,
) -> Result<(Vec<f64>, bool, Option<crate::units::Unit>), Error> {
    let decreasing = position.is_some_and(crate::units::Converter::is_decreasing);
    let mut x_display = xs;
    if let Some(converter) = position {
        for x in &mut x_display {
            crate::operation::check()?;
            *x = converter.convert(*x).map_err(|error| {
                error.with_prefix(&format!("ecdf: group {label} jump coordinate"))
            })?;
        }
        for pair in x_display.windows(2) {
            let ordering = pair[0].partial_cmp(&pair[1]);
            let valid = if decreasing {
                ordering == Some(std::cmp::Ordering::Greater)
            } else {
                ordering == Some(std::cmp::Ordering::Less)
            };
            if !valid {
                return Err(Error::Data(
                    format!(
                        "ecdf: coordinates collapse or reverse in the target unit for group {label}"
                    )
                    .into(),
                ));
            }
        }
    }
    let unit = position.map(|converter| converter.target().clone());
    Ok((x_display, decreasing, unit))
}

fn convert_curve(
    spec: &PrepareSpec<'_>,
    identity: &CollectivePair,
    label: &str,
    xs: Vec<f64>,
    values: CurveValues,
    mut members: Vec<Vec<usize>>,
) -> Result<EcdfCurve, Error> {
    let CurveValues {
        values: mut converted_values,
        integer_values: mut exact_out,
        mass_counts: mut counts,
        mass_values: mut weighted_masses,
        total,
        denominator,
    } = values;
    let (mut x_display, decreasing, x_unit) = convert_x_coordinates(xs, spec.position, label)?;
    if decreasing {
        x_display.reverse();
        converted_values.reverse();
        members.reverse();
        if let Some(exact) = &mut exact_out {
            exact.reverse();
        }
        if let Some(masses) = &mut weighted_masses {
            masses.reverse();
        }
        counts.reverse();
    }
    let pre_in_display = match spec.tail {
        EcdfTail::AtOrAbove => !decreasing,
        EcdfTail::AtOrBelow | EcdfTail::Above => decreasing,
    };
    let start_baseline = if spec.tail == EcdfTail::Above {
        total
    } else {
        0.0
    };
    let end_baseline = if decreasing && spec.tail == EcdfTail::Above {
        total
    } else {
        0.0
    };
    let mass_unit = spec.weighted.then(|| {
        spec.chart
            .payload
            .input
            .distribution_weights()
            .and_then(NumericValues::get_unit)
            .cloned()
            .unwrap_or_else(|| crate::units::Unit::parse("1").expect("dimensionless unit"))
    });
    Ok(EcdfCurve {
        identity: crate::data::source::copy_source_pair(identity)?,
        x: x_display,
        values: converted_values,
        integer_values: exact_out,
        mass_counts: counts,
        mass_values: weighted_masses,
        mass_unit,
        value_unit: spec.units.unit.clone(),
        x_unit,
        denominator: Some(denominator),
        members,
        tail: spec.tail,
        stat: spec.stat,
        pre_in_display,
        start_baseline,
        end_baseline,
        line_alpha: None,
    })
}

fn prepare_group_curves(
    chart: &crate::builder::PlotDescription,
    buckets: ObservationBuckets,
    ordered: &[CollectivePair],
    plan: &Plan,
    spec: &PrepareSpec<'_>,
) -> Result<Vec<EcdfCurve>, Error> {
    let ObservationBuckets {
        observations,
        mut members,
        index,
    } = buckets;
    let mut built = Vec::new();
    reserve_source(&mut built, ordered.len().min(members.len()))?;
    for identity in ordered {
        crate::operation::check()?;
        let Some(&bucket) = index.get(identity) else {
            continue;
        };
        let rows = &mut members[bucket];
        if rows.is_empty() {
            continue;
        }
        sort_source_by(rows, |a, b| {
            let left = &observations[*a];
            let right = &observations[*b];
            left.x
                .partial_cmp(&right.x)
                .expect("validated finite ecdf observations")
                .then_with(|| left.order.cmp(&right.order))
        })?;
        let label = group_label(chart, identity)?;
        built.push(prepare_curve(
            &observations,
            rows,
            identity,
            &label,
            plan,
            spec,
        )?);
    }
    Ok(built)
}

impl PreparedEcdf {
    pub(crate) fn new(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        parent: &crate::orchestrator::registration::ParentOrders,
        shared: Option<&Plan>,
    ) -> Result<Self, Error> {
        let trained = if shared.is_none() {
            Plan::train(chart)?
        } else {
            None
        };
        let plan = shared
            .or(trained.as_ref())
            .ok_or_else(|| Error::Render("ecdf requires an empirical distribution input".into()))?;
        Self::prepare(
            chart,
            data,
            Curves::All(parent.collectives.as_deref().map(Vec::as_slice)),
            plan,
        )
    }

    pub(crate) fn new_selected(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        owner: &crate::elements::ElementRef,
        group: Option<&crate::data::GroupKey>,
    ) -> Result<Self, Error> {
        let plan = Plan::train(chart)?
            .ok_or_else(|| Error::Render("ecdf requires an empirical distribution input".into()))?;
        Self::prepare(chart, data, Curves::One(owner, group), &plan)
    }

    fn prepare(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        curves: Curves<'_>,
        plan: &Plan,
    ) -> Result<Self, Error> {
        data.validate_row_source()?;
        let column = chart
            .x_col()
            .ok_or_else(|| Error::Data("ecdf: value column not set".into()))?;
        let values = crate::data::strict_finite_f64(data, column, "ecdf")?;
        let channels = crate::data::observed_collectives(
            data,
            chart.group_col(),
            chart.hue_col(),
            None,
            "ecdf",
        )?;
        if channels.rows.len() != values.len() {
            return Err(Error::Data(
                "ecdf: value, graphical group, and hue columns must have equal lengths".into(),
            ));
        }
        let ordered = match curves {
            Curves::All(parent) => parent.unwrap_or(&channels.identities),
            Curves::One(owner, group) => {
                let index = crate::data::group_key::resolve_group(
                    chart,
                    owner,
                    &channels.identities,
                    group,
                )?;
                std::slice::from_ref(&channels.identities[index])
            }
        };
        let stat = chart.ecdf_stat_spec();
        let tail = chart.ecdf_tail_spec()?;
        let position = chart.distribution_position(0)?;
        let units = value_units(chart)?;
        let weighted = chart.payload.input.distribution_weights().is_some();
        let spec = PrepareSpec {
            chart,
            position: position.as_ref(),
            units: &units,
            stat,
            tail,
            weighted,
        };
        let buckets = ObservationBuckets::new(chart, data, &channels, &values)?;
        let mut built = prepare_group_curves(chart, buckets, ordered, plan, &spec)?;
        if built.is_empty() {
            return Err(Error::Data(
                "ecdf: value column contains no observations".into(),
            ));
        }
        let mut x_range = (f64::INFINITY, f64::NEG_INFINITY);
        let mut maximum = 0.0_f64;
        for curve in &built {
            x_range.0 = x_range.0.min(curve.x[0]);
            x_range.1 = x_range.1.max(*curve.x.last().expect("actual ecdf jump"));
            for value in &curve.values {
                maximum = maximum.max(*value);
            }
            maximum = maximum.max(curve.start_baseline).max(curve.end_baseline);
        }
        let alpha = chart.prepare_collective_alpha(
            AlphaTarget::Line,
            AlphaUnitKind::Series,
            true,
            data.facet_selector()?,
        )?;
        for curve in &mut built {
            curve.line_alpha = alpha.collective(chart, &curve.identity)?;
        }
        chart.validate_categorical_colors(
            built
                .iter()
                .flat_map(|curve| curve.identity.hue.iter().map(String::as_str)),
        )?;
        Ok(Self {
            order: chart.payload.axis_order,
            x_range,
            maximum,
            curves: built,
        })
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        for curve in &self.curves {
            let unit = AlphaUnit::series(chart, Some(&curve.identity))?;
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Series,
                unit,
                curve.line_alpha,
                theme
                    .marks
                    .get_data_lines()
                    .get_density_line()
                    .backend_style((0, 0, 0)),
                false,
            )?;
        }
        Ok(())
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<(Arc<CategoryColors>, AccentColors), Error> {
        let map = binding.resolve(self.hue_levels(), theme, resources)?;
        let accent = AccentColors::resolve(
            theme.marks.get_accents(),
            usize::from(self.curves.iter().any(|curve| curve.identity.hue.is_none())),
        )?;
        Ok((map, accent))
    }

    fn curve_color(
        curve: &EcdfCurve,
        colors: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<(u8, u8, u8), Error> {
        if let Some(hue) = &curve.identity.hue {
            colors.color(hue)
        } else {
            accent.color(0)
        }
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.curves.len() as u128
    }

    pub(crate) fn hue_levels(&self) -> impl Iterator<Item = &str> + Clone {
        CollectivePair::hue_levels(self.curves.iter().map(|curve| &curve.identity))
    }

    pub(crate) fn group_order(
        &self,
        collectives: Option<&[CollectivePair]>,
    ) -> Result<Vec<(usize, usize)>, Error> {
        crate::data::CollectivePair::order(self.curves.iter().map(|s| &s.identity), collectives)
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[(usize, usize)],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let (colors, accent) = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        reserve_source(&mut entries, order.len())?;
        for &(_, index) in order {
            let curve = &self.curves[index];
            if curve.identity.hue.is_none() {
                continue;
            }
            let color = Self::curve_color(curve, &colors, &accent)?;
            entries.push(
                GuideSourceKey::collective(
                    chart.collective_legend_identity(&curve.identity)?,
                    chart,
                    false,
                )?
                .with_line(
                    theme
                        .marks
                        .get_data_lines()
                        .get_density_line()
                        .backend_style(color),
                    LineRole::DensityLine,
                ),
            );
        }
        Ok(entries)
    }

    pub(crate) fn mark_ranges(&self) -> [(f64, f64); 2] {
        self.order.pair([self.x_range, (0.0, self.maximum)])
    }

    pub(crate) fn ranges(
        &self,
        windows: [Option<(f64, f64)>; 2],
    ) -> Result<[(f64, f64); 2], Error> {
        let windows = self.order.pair(windows);
        Ok(self.order.pair([
            windows[0].unwrap_or(crate::layout::continuous_auto_range(self.x_range, None)?),
            crate::layout::anchored_auto_range((0.0, self.maximum), windows[1], 0.0)?,
        ]))
    }

    fn pick_members(
        &self,
        context: &PlotMeasureContext<'_, '_>,
    ) -> Result<Vec<EcdfMembers>, Error> {
        let registered = context.registered;
        let chart = registered.source;
        if context.operation.pick_collector.is_none() || !chart.primary_present_spec() {
            return Ok(Vec::new());
        }
        let owner =
            crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
        let originals = chart.primary_layer_data(&owner.declaration());
        let roles: Vec<&crate::data::DataValue> = originals
            .iter()
            .filter(|value| {
                matches!(
                    value.info().role(),
                    Some(crate::data::DataRole::Samples | crate::data::DataRole::Weights)
                )
            })
            .collect();
        crate::data::source::collect_source(self.curves.iter().map(|curve| {
            let slots = crate::data::source::collect_source(
                curve.members.iter().flatten().copied().map(Ok),
            )?;
            let rows = chart
                .source_row_map()
                .map(|ids| crate::data::source::source_arc(ids.select(&slots)?))
                .transpose()?;
            let members = crate::data::source::source_arc(SourceMembers::from_slots(
                &roles,
                slots.iter().copied(),
            )?)?;
            Ok(EcdfMembers { rows, members })
        }))
    }
}

fn project_points(
    points: &[(f64, f64)],
    layout: &Layout,
    order: crate::builder::AxisOrder,
    context_error: &str,
) -> Result<Vec<Point2D>, Error> {
    crate::data::source::collect_source(points.iter().map(|&(a, b)| {
        let [source_x, source_y] = order.pair([a, b]);
        let (x, y) = layout.projection.project(source_x, source_y);
        if x.is_finite() && y.is_finite() {
            Ok(Point2D::new(x, y))
        } else {
            Err(Error::Data(context_error.to_owned().into()))
        }
    }))
}

// Emit only the two axis-aligned pieces adjacent to the current jump.
// Clipping consumes them immediately, without retaining a second curve.
fn step_segments(curve: &EcdfCurve) -> impl Iterator<Item = [(f64, f64); 2]> + '_ {
    curve.x.iter().copied().enumerate().flat_map(|(i, x)| {
        let y = curve.values[i];
        let (before, after) = if curve.pre_in_display {
            (
                y,
                curve
                    .values
                    .get(i + 1)
                    .copied()
                    .unwrap_or(curve.end_baseline),
            )
        } else {
            (
                if i == 0 {
                    curve.start_baseline
                } else {
                    curve.values[i - 1]
                },
                y,
            )
        };
        let jump = (before != after).then_some([(x, before), (x, after)]);
        let plateau = curve.x.get(i + 1).map(|&next| [(x, after), (next, after)]);
        jump.into_iter().chain(plateau)
    })
}

fn clip_segment(
    segment: [(f64, f64); 2],
    x_range: (f64, f64),
    y_range: (f64, f64),
) -> Option<[(f64, f64); 2]> {
    let [(x0, y0), (x1, y1)] = segment;
    if x0 == x1 {
        if x0 < x_range.0 || x0 > x_range.1 {
            return None;
        }
        let (a, b) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        let lo = a.max(y_range.0);
        let hi = b.min(y_range.1);
        if lo > hi {
            return None;
        }
        if y0 <= y1 {
            Some([(x0, lo), (x0, hi)])
        } else {
            Some([(x0, hi), (x0, lo)])
        }
    } else if y0 == y1 {
        if y0 < y_range.0 || y0 > y_range.1 {
            return None;
        }
        let (a, b) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        let lo = a.max(x_range.0);
        let hi = b.min(x_range.1);
        if lo > hi {
            return None;
        }
        if x0 <= x1 {
            Some([(lo, y0), (hi, y0)])
        } else {
            Some([(hi, y0), (lo, y0)])
        }
    } else {
        Some(segment)
    }
}

fn visible_polylines(
    curve: &EcdfCurve,
    x_range: (f64, f64),
    y_range: (f64, f64),
) -> crate::Result<Vec<Vec<(f64, f64)>>> {
    let mut lines: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut continuous = false;
    for segment in step_segments(curve) {
        crate::operation::check()?;
        let Some([start, end]) = clip_segment(segment, x_range, y_range) else {
            continuous = false;
            continue;
        };
        if start == end {
            continue;
        }
        if !continuous || lines.last().and_then(|line| line.last()) != Some(&start) {
            push_source(&mut lines, vec![start])?;
        }
        push_source(lines.last_mut().expect("visible step starts a path"), end)?;
        continuous = true;
    }
    Ok(lines)
}

#[derive(Debug)]
struct EcdfMembers {
    rows: Option<Arc<crate::data::SourceRows>>,
    members: Arc<SourceMembers>,
}

#[derive(Debug)]
pub(crate) struct EcdfCurvePayload {
    lines: Vec<Vec<Point2D>>,
    style: LineStyle,
    group_key: Option<crate::data::GroupKey>,
    rows: Option<Arc<crate::data::SourceRows>>,
    members: Option<Arc<SourceMembers>>,
}

#[derive(Debug)]
pub(crate) struct EcdfPayload {
    clip: crate::layout::PixelRect,
    curves: Vec<EcdfCurvePayload>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl EcdfPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::ElementRole;
        with_clip(backend, self.clip, |backend| {
            for curve in &self.curves {
                let mut tag =
                    PrimaryMarkTag::role(ElementRole::Line).with_group(curve.group_key.clone());
                tag.member_rows.clone_from(&curve.rows);
                tag.source_members.clone_from(&curve.members);
                with_mark_tag(backend, &tag, |backend| {
                    for line in &curve.lines {
                        backend.draw_line(line, &curve.style)?;
                    }
                    Ok(())
                })?;
            }
            Ok(())
        })
    }
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Ecdf(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Ecdf intrinsic requires root-prepared curves".into()))?;
    if prepared.curves.is_empty() {
        return Err(Error::Render("Ecdf has no retained group curves".into()));
    }
    let line = theme
        .marks
        .get_data_lines()
        .get_density_line()
        .backend_style((0, 0, 0));
    let mut ink = 0.0_f64;
    for curve in &prepared.curves {
        ink = ink.max(crate::render::geometry::line_ink_width(&line_style(
            curve.line_alpha,
            line.clone(),
        ))?);
    }
    let raw_windows = registered.expect("prepared occurrence").raw_windows();
    Ok((
        if raw_windows[0].is_none() { ink } else { 0.0 },
        if raw_windows[1].is_none() { ink } else { 0.0 },
    ))
}

pub(crate) fn measure_marks(
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let prepared = match context.family()? {
        crate::orchestrator::registration::FamilyRef::Ecdf(marks) => Some(marks),
        _ => None,
    }
    .ok_or_else(|| Error::Render("Ecdf measurement requires root-prepared semantics".into()))?;
    let theme = request;
    theme.text.prepared_font_environment()?;
    let mut result = project(prepared, layout, context, request)?;
    let raw_windows = context.registered.raw_windows();
    let automatic = [raw_windows[0].is_none(), raw_windows[1].is_none()];
    let mut requests = [None; 2];
    let crate::layout::interior::MarkPayload::Ecdf(payload) = &result.marks.payload else {
        unreachable!("Ecdf selected its own mark payload")
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    for curve in &payload.curves {
        for line in &curve.lines {
            geometry.line(line, &curve.style, None)?;
        }
    }
    if let Some(bounds) = geometry
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let additional = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.mark_ranges(),
            &layout.projection,
            bounds,
            automatic,
            context.fit_scope(),
        )?;
        requests = crate::layout::interior::merge_mark_domain_expansions(requests, additional);
    }
    let marks = Arc::get_mut(&mut result.marks).expect("newly selected Ecdf marks have one owner");
    let crate::layout::interior::MarkPayload::Ecdf(payload) = &mut marks.payload else {
        unreachable!("Ecdf selected its own mark payload")
    };
    payload.domain_expansions = requests;
    Ok(result)
}

pub(crate) fn project(
    prepared: &PreparedEcdf,
    layout: &Layout,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, Error> {
    let theme = request;
    let mut payload = EcdfPayload {
        clip: layout.projection.panel_box(),
        curves: Vec::new(),
        domain_expansions: [None; 2],
    };
    let order = prepared.group_order(crate::orchestrator::registration::collective_pairs(Some(
        context.registered,
    )))?;
    let (colors, accent) = prepared.resolved_colors(
        context
            .registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        theme,
        context.data()?.source_resources(),
    )?;
    let member_info = prepared.pick_members(context)?;
    let [x_range, y_range] = prepared
        .order
        .pair([layout.projection.x_range(), layout.projection.y_range()]);
    for &(_, curve_index) in &order {
        let curve = &prepared.curves[curve_index];
        let color = PreparedEcdf::curve_color(curve, &colors, &accent)?;
        let data_lines = visible_polylines(curve, x_range, y_range)?;
        if data_lines.is_empty() {
            continue;
        }
        let lines = crate::data::source::collect_source(data_lines.iter().map(|line| {
            project_points(
                line,
                layout,
                prepared.order,
                "ecdf: visible step cannot be projected at this numeric scale",
            )
        }))?;
        let group_key = crate::data::group_key::CollectiveKeys::new(
            context.registered.source,
            &curve.identity,
        )?
        .key();
        let pick = member_info.get(curve_index);
        payload.curves.push(EcdfCurvePayload {
            lines,
            style: line_style(
                curve.line_alpha,
                theme
                    .marks
                    .get_data_lines()
                    .get_density_line()
                    .backend_style(color),
            ),
            group_key,
            rows: pick.and_then(|member| member.rows.clone()),
            members: pick.map(|member| member.members.clone()),
        });
    }
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = Some(crate::render::backend::validate_clip_region(payload.clip)?.panel());
    for curve in &payload.curves {
        for line in &curve.lines {
            geometry.line(line, &curve.style, clip)?;
        }
    }
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Ecdf(payload),
            geometry,
        })?,
    ))
}
