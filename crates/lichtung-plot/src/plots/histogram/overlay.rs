//! KDE overlay preparation, supplied polynomial integration and display scaling.

use super::{mass, measure, Bin, KdePoint};
use crate::{
    builder::PlotDescription,
    data::source::{collect_source, reserve_source},
    geometry::finite,
    numeric::binary::{signed_ratio, units, BinarySum},
    plots::distribution_units::Measure,
    spec::{HistogramKde, KdeOverlay},
    stats::{Cumulative, HistogramStat},
    Error, NumericValues, Result,
};
use num_bigint::{BigInt, BigUint};
use num_rational::BigRational;
use num_traits::{One, Zero};

#[derive(Debug)]
pub(super) struct PreparedKde {
    pub(super) density: Vec<KdePoint>,
    pub(super) cumulative: Option<Vec<BigRational>>,
    pub(super) bin_fractions: Option<Vec<BigRational>>,
    pub(super) bandwidth: Option<f64>,
    pub(super) share_factor: BigRational,
    pub(super) internal: bool,
}

pub(super) struct OverlayInput<'a> {
    pub(super) mode: KdeOverlay,
    pub(super) prepared: PreparedKde,
    pub(super) bins: &'a [Bin],
    pub(super) source_widths: Option<&'a [f64]>,
    pub(super) measure: Option<&'a Measure>,
    pub(super) per_decade: bool,
    pub(super) cumulative: Cumulative,
    pub(super) expected_source_values: Option<Vec<BigRational>>,
    pub(super) source_bounds: Option<Vec<(f64, f64)>>,
}

pub(super) struct OverlayOutput {
    pub(super) curve: Vec<KdePoint>,
    pub(super) raw_kde: Vec<KdePoint>,
    pub(super) scale: Option<f64>,
}

fn fraction_from_f64(value: f64) -> Result<BigRational> {
    if !value.is_finite() || value < 0. {
        return Err(Error::Data(
            "histogram: KDE fraction is not finite nonnegative".into(),
        ));
    }
    let magnitude = units(value)?.into_parts().1;
    Ok(BigRational::new(
        magnitude.into(),
        BigInt::from(1_u8) << 1074_usize,
    ))
}

fn fraction_to_f64(value: &BigRational) -> Result<f64> {
    signed_ratio(value.numer().clone(), value.denom().magnitude().clone())
}

fn fraction_product_to_f64(left: &BigRational, right: &BigRational) -> Result<f64> {
    let numerator =
        BigInt::from(left.numer().magnitude().clone() * right.numer().magnitude().clone());
    let denominator = left.denom().magnitude().clone() * right.denom().magnitude().clone();
    signed_ratio(numerator, denominator)
}

fn scaled_binary_ratio(value: f64, scale: &BigRational) -> Result<BigRational> {
    if !value.is_finite() || value < 0. {
        return Err(Error::Data(
            "histogram: KDE value is not finite nonnegative".into(),
        ));
    }
    let numerator = BigInt::from(units(value)?.into_parts().1) * scale.numer();
    let denominator = scale.denom().magnitude().clone() << 1074_usize;
    Ok(BigRational::new(numerator, denominator.into()))
}

fn numeric_error(error: Error, message: impl FnOnce() -> String) -> Error {
    match error {
        Error::Cancelled | Error::Operation(_) => error,
        _ => Error::Data(message().into()),
    }
}

fn conversion_error(error: Error, slot: usize, label: &str) -> Error {
    match error {
        Error::Cancelled | Error::Operation(_) => error,
        Error::Data(diagnostic) => {
            Error::Data(diagnostic).with_prefix(&format!("histogram {label} node {slot}"))
        }
        _ => {
            Error::Data(format!("histogram: {label} node {slot} is not finite nonnegative").into())
        }
    }
}

fn checked_point(x: f64, y: f64, slot: usize, label: &str) -> Result<KdePoint> {
    crate::operation::check()?;
    if x.is_finite() && y.is_finite() && y >= 0. {
        Ok(KdePoint { x, y })
    } else {
        Err(Error::Data(
            format!("histogram: {label} node {slot} is not finite nonnegative").into(),
        ))
    }
}

fn exact_share_factor(share: Option<(f64, f64)>) -> Result<BigRational> {
    Ok(match share {
        Some((group, pool)) if group.is_finite() && group > 0. && pool.is_finite() && pool > 0. => {
            BigRational::new(units(group)?, units(pool)?)
        }
        _ => BigRational::one(),
    })
}

pub(super) fn expected_source_heights(
    stat: HistogramStat,
    cumulative: Cumulative,
    fractions: &[BigRational],
    widths: &[f64],
    sample: Option<(&mass::Total, &mass::Total)>,
    supplied_heights: Option<&[f64]>,
) -> Result<Vec<BigRational>> {
    if fractions.len() != widths.len() || fractions.is_empty() {
        return Err(Error::Render(
            "histogram: expected bin mass fractions do not match bins".into(),
        ));
    }
    if let Some(heights) = supplied_heights {
        if heights.len() != fractions.len() {
            return Err(Error::Render(
                "histogram: supplied bin heights do not match expected bins".into(),
            ));
        }
    }
    if let Some((local, denominator)) = sample {
        let (base, percent) = mass::sample_expected_base(local, denominator, stat, cumulative)?;
        if cumulative != Cumulative::Off {
            return base.cumulative_ratios(fractions, cumulative, percent);
        }
        let widths =
            matches!(stat, HistogramStat::Frequency | HistogramStat::Density).then_some(widths);
        return base.expected_ratios(fractions, widths, percent);
    }
    let heights = supplied_heights.ok_or_else(|| {
        Error::Render("histogram expected bin masses have no source population".into())
    })?;
    let base = mass::supplied_expected_base(stat, heights, widths)?;
    if cumulative != Cumulative::Off {
        return base.cumulative_ratios(fractions, cumulative, false);
    }
    let widths =
        matches!(stat, HistogramStat::Frequency | HistogramStat::Density).then_some(widths);
    base.expected_ratios(fractions, widths, false)
}

fn convert_density_curve_display(
    points: &[KdePoint],
    measure: Option<&Measure>,
    per_decade: bool,
) -> Result<Vec<KdePoint>> {
    let mut output = Vec::new();
    reserve_source(&mut output, points.len())?;
    for (slot, point) in points.iter().enumerate() {
        crate::operation::check()?;
        let (x, y) = if let Some(units) = measure {
            let x = units
                .position
                .convert(point.x)
                .map_err(|error| error.with_prefix(&format!("histogram KDE node {slot}")))?;
            let y = units
                .convert_density_at(point.x, point.y, per_decade)
                .map_err(|error| error.with_prefix(&format!("histogram KDE node {slot}")))?;
            (x, y)
        } else {
            (point.x, point.y)
        };
        output.push(checked_point(x, y, slot, "KDE")?);
    }
    if measure.is_some_and(|units| units.position.is_decreasing()) {
        output.reverse();
    }
    if output.windows(2).any(|pair| pair[0].x >= pair[1].x) {
        return Err(Error::Data(
            "histogram KDE coordinates collapse in the target unit".into(),
        ));
    }
    Ok(output)
}

fn convert_x_values_display(
    xs: &[f64],
    values: &[BigRational],
    measure: Option<&Measure>,
) -> Result<Vec<(f64, BigRational)>> {
    if xs.len() != values.len() {
        return Err(Error::Render(
            "histogram cumulative KDE coordinates and values differ in length".into(),
        ));
    }
    let mut output = Vec::new();
    reserve_source(&mut output, xs.len())?;
    for (slot, (&x, value)) in xs.iter().zip(values).enumerate() {
        crate::operation::check()?;
        let x = if let Some(units) = measure {
            units
                .position
                .convert(x)
                .map_err(|error| error.with_prefix(&format!("histogram KDE node {slot}")))?
        } else {
            x
        };
        if !x.is_finite() || value.numer() < &BigInt::ZERO {
            return Err(Error::Data(
                format!("histogram: cumulative KDE node {slot} is not finite").into(),
            ));
        }
        output.push((x, value.clone()));
    }
    if measure.is_some_and(|units| units.position.is_decreasing()) {
        output.reverse();
    }
    if output.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
        return Err(Error::Data(
            "histogram KDE coordinates collapse in the target unit".into(),
        ));
    }
    Ok(output)
}

fn scaled_density_curve_display(
    points: &[KdePoint],
    scale: &BigRational,
    measure: Option<&Measure>,
    per_decade: bool,
) -> Result<Vec<KdePoint>> {
    let mut output = Vec::new();
    reserve_source(&mut output, points.len())?;
    for (slot, point) in points.iter().enumerate() {
        crate::operation::check()?;
        let scaled = scaled_binary_ratio(point.y, scale)?;
        let x = if let Some(units) = measure {
            units
                .position
                .convert(point.x)
                .map_err(|error| conversion_error(error, slot, "KDE"))?
        } else {
            point.x
        };
        let y = if let Some(units) = measure {
            if per_decade {
                fraction_to_f64(&scaled)
                    .map_err(|error| conversion_error(error, slot, "KDE overlay"))?
            } else {
                units
                    .position
                    .convert_density_ratio(point.x, &scaled)
                    .map_err(|error| conversion_error(error, slot, "KDE"))?
            }
        } else {
            fraction_to_f64(&scaled)
                .map_err(|error| conversion_error(error, slot, "KDE overlay"))?
        };
        output.push(checked_point(x, y, slot, "KDE overlay")?);
    }
    if measure.is_some_and(|units| units.position.is_decreasing()) {
        output.reverse();
    }
    if output.windows(2).any(|pair| pair[0].x >= pair[1].x) {
        return Err(Error::Data(
            "histogram KDE coordinates collapse in the target unit".into(),
        ));
    }
    Ok(output)
}

fn match_area_widths(input: &OverlayInput<'_>) -> Result<Vec<f64>> {
    if input.per_decade {
        let mut widths = input.source_widths.map(<[f64]>::to_vec).ok_or_else(|| {
            Error::Data("histogram: transformed rate measure requires bin widths".into())
        })?;
        if input
            .measure
            .is_some_and(|measure| measure.position.is_decreasing())
        {
            widths.reverse();
        }
        Ok(widths)
    } else {
        collect_source(input.bins.iter().map(|bin| {
            let width = bin.upper - bin.lower;
            if width.is_finite() && width > 0. {
                Ok(width)
            } else {
                Err(Error::Data(
                    "histogram: bin width is not finite positive".into(),
                ))
            }
        }))
    }
}

fn match_area_curve(input: &OverlayInput<'_>) -> Result<(Vec<KdePoint>, f64)> {
    let prepared = &input.prepared;
    let widths = match_area_widths(input)?;
    if widths.len() != input.bins.len() {
        return Err(Error::Render(
            "histogram: bin widths do not match displayed bins".into(),
        ));
    }
    let target = if input.cumulative == Cumulative::Off {
        let mut sum = BinarySum::new();
        for (slot, (bin, &width)) in input.bins.iter().zip(&widths).enumerate() {
            crate::operation::check()?;
            if !bin.height.is_finite() || bin.height < 0. || !width.is_finite() || width <= 0. {
                return Err(Error::Data(
                    format!("histogram: KDE match_area bin {slot} is not finite positive").into(),
                ));
            }
            sum.add_product(bin.height, width);
        }
        let numerator = sum.finish();
        if numerator < BigInt::ZERO {
            return Err(Error::Data(
                "histogram: KDE match_area scale is negative".into(),
            ));
        }
        BigRational::new(numerator, BigInt::from(1_u8) << 2148_usize)
    } else {
        let maximum = input
            .bins
            .iter()
            .map(|bin| bin.height)
            .fold(0.0_f64, f64::max);
        if !maximum.is_finite() || maximum < 0. {
            return Err(Error::Data(
                "histogram: KDE match_area scale is not finite".into(),
            ));
        }
        fraction_from_f64(maximum)?
    };
    if prepared.share_factor <= BigRational::zero() {
        return Err(Error::Render(
            "histogram: KDE overlay share factor must be positive".into(),
        ));
    }
    let applied_scale = &target / &prepared.share_factor;
    let scale = fraction_to_f64(&applied_scale).map_err(|error| {
        numeric_error(error, || {
            "histogram: KDE display scale is not finite".into()
        })
    })?;
    if !scale.is_finite() || scale < 0. {
        return Err(Error::Data(
            "histogram: KDE display scale is not finite".into(),
        ));
    }
    let curve = if input.cumulative == Cumulative::Off {
        scaled_density_curve_display(
            &prepared.density,
            &applied_scale,
            input.measure,
            input.per_decade,
        )?
    } else {
        let values = prepared.cumulative.as_ref().ok_or_else(|| {
            Error::Render("histogram cumulative KDE overlay missing its integral".into())
        })?;
        if values.len() != prepared.density.len() {
            return Err(Error::Render(
                "histogram cumulative KDE overlay length mismatch".into(),
            ));
        }
        let xs = collect_source(prepared.density.iter().map(|point| Ok(point.x)))?;
        let points = convert_x_values_display(&xs, values, input.measure)?;
        let mut curve = Vec::new();
        reserve_source(&mut curve, points.len())?;
        for (slot, (x, value)) in points.into_iter().enumerate() {
            let y = fraction_product_to_f64(&value, &applied_scale).map_err(|error| {
                numeric_error(error, || {
                    format!("histogram: KDE overlay node {slot} is not finite nonnegative")
                })
            })?;
            curve.push(checked_point(x, y, slot, "KDE overlay")?);
        }
        curve
    };
    Ok((curve, scale))
}

fn expected_bin_mass_curve(
    source: &PlotDescription,
    input: &OverlayInput<'_>,
) -> Result<Vec<KdePoint>> {
    let source_values = input
        .expected_source_values
        .as_ref()
        .ok_or_else(|| Error::Render("histogram expected bin masses missing values".into()))?;
    let source_bounds = input
        .source_bounds
        .as_ref()
        .ok_or_else(|| Error::Render("histogram expected bin masses missing bin bounds".into()))?;
    if source_values.len() != input.bins.len() || source_bounds.len() != input.bins.len() {
        return Err(Error::Render(
            "histogram expected bin masses do not match bins".into(),
        ));
    }
    let unmeasured = if input.measure.is_none() {
        measure::unmeasured_height_conversion(source)?
    } else {
        None
    };
    let mut display_values = Vec::new();
    reserve_source(&mut display_values, source_values.len())?;
    for (slot, (&bounds, ratio)) in source_bounds.iter().zip(source_values).enumerate() {
        crate::operation::check()?;
        let y = if let Some(units) = input.measure {
            let converted = if input.cumulative == Cumulative::Off {
                units.convert_bin_height_ratio(bounds, ratio)
            } else {
                units.convert_height_ratio(ratio)
            };
            converted
                .map_err(|error| error.with_prefix(&format!("histogram expected bin {slot}")))?
        } else if let Some((converter, _)) = &unmeasured {
            converter
                .convert_ratio(ratio)
                .map_err(|error| error.with_prefix(&format!("histogram expected bin {slot}")))?
        } else {
            fraction_to_f64(ratio).map_err(|error| {
                numeric_error(error, || {
                    format!("histogram: expected bin {slot} height is not finite")
                })
            })?
        };
        display_values.push(y);
    }
    if input
        .measure
        .is_some_and(|measure| measure.position.is_decreasing())
    {
        display_values.reverse();
    }
    let mut final_curve = Vec::new();
    reserve_source(&mut final_curve, input.bins.len())?;
    for (slot, (bin, y)) in input.bins.iter().zip(display_values).enumerate() {
        let x = bin.lower.midpoint(bin.upper);
        final_curve.push(checked_point(x, y, slot, "expected bin overlay")?);
    }
    if final_curve.windows(2).any(|pair| pair[0].x >= pair[1].x) {
        return Err(Error::Data(
            "histogram: expected bin overlay centers collapse in the target unit".into(),
        ));
    }
    Ok(final_curve)
}

pub(super) fn apply(source: &PlotDescription, input: &OverlayInput<'_>) -> Result<OverlayOutput> {
    let raw_kde =
        convert_density_curve_display(&input.prepared.density, input.measure, input.per_decade)?;
    let (curve, scale) = match input.mode {
        KdeOverlay::MatchArea => {
            let (curve, scale) = match_area_curve(input)?;
            (curve, Some(scale))
        }
        KdeOverlay::ExpectedBinMass => (expected_bin_mass_curve(source, input)?, None),
    };
    Ok(OverlayOutput {
        curve,
        raw_kde,
        scale,
    })
}

pub(super) fn prepare_supplied_kde(
    density: Vec<KdePoint>,
    edges: &[f64],
    per_decade: bool,
    overlay: Option<KdeOverlay>,
    cumulative: Cumulative,
) -> Result<PreparedKde> {
    let cumulative_values =
        if overlay == Some(KdeOverlay::MatchArea) && cumulative != Cumulative::Off {
            Some(supplied_curve_cumulative(
                &density,
                per_decade,
                cumulative == Cumulative::Reverse,
            )?)
        } else {
            None
        };
    let bin_fractions = if overlay == Some(KdeOverlay::ExpectedBinMass) {
        Some(supplied_curve_bin_fractions(&density, edges, per_decade)?)
    } else {
        None
    };
    Ok(PreparedKde {
        density,
        cumulative: cumulative_values,
        bin_fractions,
        bandwidth: None,
        share_factor: BigRational::one(),
        internal: false,
    })
}

#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "preserve the internal and supplied KDE preparation branches together"
)]
pub(super) fn prepare_density_curve(
    chart: &PlotDescription,
    slots: &[usize],
    values: &[f64],
    x_range: (f64, f64),
    measure: Option<&Measure>,
    share: Option<(f64, f64)>,
    kde: HistogramKde,
    overlay: Option<KdeOverlay>,
    cumulative: Cumulative,
    edges: &[f64],
) -> Result<PreparedKde> {
    let mut actual_bandwidth = None;
    let share_factor = exact_share_factor(share)?;
    let prepared = match kde {
        HistogramKde::Internal if share.is_some_and(|(mass, _)| mass == 0.) => {
            let grid =
                crate::stats::distribution::representable_grid(x_range, super::KDE_GRID_POINTS)?;
            let density = collect_source(grid.iter().map(|&x| Ok(KdePoint { x, y: 0. })))?;
            let cumulative_values = (overlay == Some(KdeOverlay::MatchArea)
                && cumulative != Cumulative::Off)
                .then(|| vec![BigRational::zero(); grid.len()]);
            let bin_fractions = (overlay == Some(KdeOverlay::ExpectedBinMass))
                .then(|| vec![BigRational::zero(); edges.len().saturating_sub(1)]);
            PreparedKde {
                density,
                cumulative: cumulative_values,
                bin_fractions,
                bandwidth: None,
                share_factor,
                internal: true,
            }
        }
        HistogramKde::Internal => {
            let fit = crate::plots::kde::WidthFit::axis(chart, 0);
            let mut positive;
            let (sample, weights, rows) = if fit.weighted() {
                positive = crate::plots::kde::DensitySample::new(values.len(), true)?;
                for (&x, &slot) in values.iter().zip(slots) {
                    crate::operation::check()?;
                    positive.include(x, slot, fit.weight(slot)?, fit.bandwidth.custom())?;
                }
                (
                    positive.values.as_slice(),
                    positive.weights.as_deref(),
                    positive.callback_slots.as_slice(),
                )
            } else {
                (values, None, slots)
            };
            let (_, bandwidth) = fit
                .estimate(sample, weights, rows.iter().copied())
                .map_err(|error| error.with_prefix("histogram KDE"))?;
            actual_bandwidth = Some(bandwidth);
            let grid = crate::plots::kde::grid::resolved_grid(
                std::iter::once((sample, bandwidth)),
                x_range.0,
                x_range.1,
                chart.density_kernel_spec(),
                super::KDE_GRID_POINTS,
            )
            .map_err(|error| error.with_prefix("histogram KDE"))?;
            let want_cumulative =
                overlay == Some(KdeOverlay::MatchArea) && cumulative != Cumulative::Off;
            let evaluation = crate::stats::distribution::probability::Distribution {
                weights,
                share,
                cumulative: want_cumulative,
                decreasing: cumulative == Cumulative::Reverse,
                ..Default::default()
            }
            .evaluate(sample, &grid, bandwidth, chart.density_kernel_spec())
            .map_err(|error| error.with_prefix("histogram KDE"))?;
            let mut density = Vec::new();
            reserve_source(&mut density, grid.len())?;
            density.extend(
                grid.into_iter()
                    .zip(evaluation.density)
                    .map(|(x, y)| KdePoint { x, y }),
            );
            let bin_fractions = if overlay == Some(KdeOverlay::ExpectedBinMass) {
                let masses = crate::stats::distribution::probability::Distribution {
                    weights,
                    share: None,
                    ..Default::default()
                }
                .interval_masses(sample, edges, bandwidth, chart.density_kernel_spec())
                .map_err(|error| error.with_prefix("histogram KDE"))?;
                Some(masses)
            } else {
                None
            };
            let cumulative = evaluation
                .cumulative
                .map(|values| collect_source(values.into_iter().map(fraction_from_f64)))
                .transpose()?;
            PreparedKde {
                density,
                cumulative,
                bin_fractions,
                bandwidth: Some(bandwidth),
                share_factor,
                internal: true,
            }
        }
        HistogramKde::Precomputed { x, y } => {
            let (x, y) = measure::author_curve(&x, &y, measure, false)?;
            crate::geometry::validate_kde(&x, &y, x_range)?;
            let mut density = supplied_curve(&x, &y)?;
            if chart.per_decade() {
                for point in &mut density {
                    crate::operation::check()?;
                    point.y = if point.y < 1. {
                        point.y * std::f64::consts::LN_10 * point.x
                    } else {
                        point.y * point.x * std::f64::consts::LN_10
                    };
                    if !point.y.is_finite() {
                        return Err(Error::Data(
                            "histogram: KDE per decade exceeds finite range".into(),
                        ));
                    }
                }
            }
            prepare_supplied_kde(density, edges, chart.per_decade(), overlay, cumulative)?
        }
    };
    Ok(PreparedKde {
        bandwidth: prepared.bandwidth.or(actual_bandwidth),
        ..prepared
    })
}

fn curve_coordinate(x: f64, per_decade: bool, context: &str) -> Result<f64> {
    if per_decade {
        if !x.is_finite() || x <= 0. {
            return Err(Error::Data(
                format!("histogram: {context} per-decade KDE requires positive finite coordinates")
                    .into(),
            ));
        }
        let value = x.log10();
        if !value.is_finite() {
            return Err(Error::Data(
                format!("histogram: {context} per-decade coordinate is not finite").into(),
            ));
        }
        Ok(value)
    } else if x.is_finite() {
        Ok(x)
    } else {
        Err(Error::Data(
            format!("histogram: {context} coordinate is not finite").into(),
        ))
    }
}

fn finish_bin_integral(
    full_numerator: BigUint,
    partials: &[(BigUint, BigUint)],
) -> Result<BigRational> {
    if full_numerator == BigUint::ZERO && partials.iter().all(|(n, _)| n == &BigUint::ZERO) {
        return Ok(BigRational::zero());
    }
    let common = BigInt::from(1_u8) << 2149_usize;
    match partials {
        [] => Ok(BigRational::new(full_numerator.into(), common)),
        [(numerator, denominator)] => {
            let span = denominator >> 2149_usize;
            let total = full_numerator * &span + numerator;
            Ok(BigRational::new(total.into(), denominator.clone().into()))
        }
        [(left_num, left_den), (right_num, right_den)] => {
            let left_span = left_den >> 2149_usize;
            let right_span = right_den >> 2149_usize;
            let total = full_numerator * &left_span * &right_span
                + left_num * &right_span
                + right_num * &left_span;
            let denominator = (&left_span * &right_span) << 2149_usize;
            Ok(BigRational::new(total.into(), denominator.into()))
        }
        _ => Err(Error::Render(
            "histogram: supplied KDE bin has too many partial node segments".into(),
        )),
    }
}

fn integrate_piecewise_linear(
    nodes: &[f64],
    values: &[f64],
    edges: &[f64],
) -> Result<Vec<BigRational>> {
    if nodes.len() < 2 || nodes.len() != values.len() || edges.len() < 2 {
        return Err(Error::Data(
            "histogram: supplied KDE integration requires ordered nodes and bins".into(),
        ));
    }
    let mut node_units = Vec::new();
    let mut value_units = Vec::new();
    reserve_source(&mut node_units, nodes.len())?;
    reserve_source(&mut value_units, values.len())?;
    for (index, (&node, &value)) in nodes.iter().zip(values).enumerate() {
        crate::operation::check()?;
        if !node.is_finite() || (index > 0 && node <= nodes[index - 1]) {
            return Err(Error::Data(
                "histogram: supplied KDE nodes are not strictly increasing".into(),
            ));
        }
        if !value.is_finite() || value < 0. {
            return Err(Error::Data(
                format!("histogram: supplied KDE node {index} is not finite nonnegative").into(),
            ));
        }
        node_units.push(units(node)?);
        value_units.push(units(value)?.into_parts().1);
    }
    let first = nodes[0];
    let last = nodes[nodes.len() - 1];
    let mut result = Vec::new();
    reserve_source(&mut result, edges.len() - 1)?;
    let mut cursor = 0_usize;
    for pair in edges.windows(2) {
        crate::operation::check()?;
        let (a, b) = (pair[0], pair[1]);
        if !a.is_finite() || !b.is_finite() || a >= b {
            return Err(Error::Data(
                "histogram: supplied KDE integration bins must be finite and increasing".into(),
            ));
        }
        if b <= first || a >= last {
            result.push(BigRational::zero());
            continue;
        }
        let low = a.max(first);
        let high = b.min(last);
        while cursor + 1 < nodes.len() && nodes[cursor + 1] <= low {
            cursor += 1;
        }
        let mut segment = cursor;
        let mut x = low;
        let mut full_numerator = BigUint::ZERO;
        let mut partials = Vec::new();
        while x < high && segment + 1 < nodes.len() {
            crate::operation::check()?;
            let q1 = nodes[segment + 1];
            let end = high.min(q1);
            if end > x {
                let node_lower = &node_units[segment];
                let node_upper = &node_units[segment + 1];
                let start_units = units(x)?;
                let end_units = units(end)?;
                let span = (node_upper - node_lower).into_parts().1;
                let width = (&end_units - &start_units).into_parts().1;
                let start_offset = (&start_units - node_lower).into_parts().1;
                let end_offset = (&end_units - node_lower).into_parts().1;
                if start_offset == BigUint::ZERO && end_offset == span {
                    full_numerator += (&value_units[segment] + &value_units[segment + 1]) * &width;
                } else {
                    let endpoint_weight = &start_offset + &end_offset;
                    let lower_weight = (&span << 1_usize) - &endpoint_weight;
                    let numerator = &width
                        * (&value_units[segment] * &lower_weight
                            + &value_units[segment + 1] * &endpoint_weight);
                    let denominator = &span << 2149_usize;
                    partials.push((numerator, denominator));
                }
                x = end;
            }
            if x >= q1 {
                segment += 1;
            } else {
                break;
            }
        }
        result.push(finish_bin_integral(full_numerator, &partials)?);
    }
    Ok(result)
}

fn supplied_curve_bin_fractions(
    curve: &[KdePoint],
    edges: &[f64],
    per_decade: bool,
) -> Result<Vec<BigRational>> {
    let nodes = collect_source(
        curve
            .iter()
            .enumerate()
            .map(|(i, p)| curve_coordinate(p.x, per_decade, &format!("supplied KDE node {i}"))),
    )?;
    let values = collect_source(curve.iter().map(|p| Ok(p.y)))?;
    let bins = collect_source(
        edges
            .iter()
            .enumerate()
            .map(|(i, &x)| curve_coordinate(x, per_decade, &format!("supplied KDE edge {i}"))),
    )?;
    if bins.windows(2).any(|p| p[0] >= p[1]) {
        return Err(Error::Data(
            "histogram: supplied KDE integration edges collapse after transformation".into(),
        ));
    }
    integrate_piecewise_linear(&nodes, &values, &bins)
}

fn supplied_curve_cumulative(
    curve: &[KdePoint],
    per_decade: bool,
    reverse: bool,
) -> Result<Vec<BigRational>> {
    let nodes = collect_source(
        curve
            .iter()
            .enumerate()
            .map(|(i, p)| curve_coordinate(p.x, per_decade, &format!("supplied KDE node {i}"))),
    )?;
    if nodes.len() < 2 || nodes.windows(2).any(|p| p[0] >= p[1]) {
        return Err(Error::Data(
            "histogram: supplied KDE nodes collapse after transformation".into(),
        ));
    }
    let values = collect_source(curve.iter().map(|p| Ok(p.y)))?;
    let mut node_units = Vec::new();
    let mut value_units = Vec::new();
    reserve_source(&mut node_units, nodes.len())?;
    reserve_source(&mut value_units, values.len())?;
    for (index, (&node, &value)) in nodes.iter().zip(&values).enumerate() {
        crate::operation::check()?;
        if !node.is_finite() || !value.is_finite() || value < 0. {
            return Err(Error::Data(
                format!("histogram: supplied KDE node {index} is not finite nonnegative").into(),
            ));
        }
        node_units.push(units(node)?);
        value_units.push(units(value)?.into_parts().1);
    }
    let mut cumulative = Vec::new();
    reserve_source(&mut cumulative, nodes.len())?;
    cumulative.resize(nodes.len(), BigRational::zero());
    let denominator = BigInt::from(1_u8) << 2149_usize;
    let mut running = BigUint::ZERO;
    if reverse {
        for i in (0..nodes.len() - 1).rev() {
            crate::operation::check()?;
            let width = (&node_units[i + 1] - &node_units[i]).into_parts().1;
            running += (&value_units[i] + &value_units[i + 1]) * width;
            cumulative[i] = BigRational::new(running.clone().into(), denominator.clone());
        }
    } else {
        for i in 0..nodes.len() - 1 {
            crate::operation::check()?;
            let width = (&node_units[i + 1] - &node_units[i]).into_parts().1;
            running += (&value_units[i] + &value_units[i + 1]) * width;
            cumulative[i + 1] = BigRational::new(running.clone().into(), denominator.clone());
        }
    }
    Ok(cumulative)
}

pub(super) fn supplied_curve(x: &NumericValues, y: &NumericValues) -> Result<Vec<KdePoint>> {
    collect_source((0..x.len()).map(|row| {
        Ok(KdePoint {
            x: finite(x, row, "histogram KDE finite x")?,
            y: finite(y, row, "histogram KDE density")?,
        })
    }))
}
