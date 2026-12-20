//! Prescribed omitted-policy grammars of the one decimal engine. The legacy
//! compact magnitude profile retains its historical rounded binary64 division;
//! the automatic grid profile uses exact decimal_scale compaction.

use super::decimal::{
    format_finite, NegativeZero, NumericNotation, ResolvedFormat, ResolvedPrecision, TrailingZeros,
    MAX_FRACTIONAL_DIGITS,
};
use crate::{data::ExactInteger, Error, Result};

const MAX_GRID_COEFFICIENT: f64 = 1.0e12;
const GRID_TOLERANCE_FRACTION: f64 = 1.0e-5;

/// Format a complete automatic axis source from one common step-aligned grid
/// profile, or the legacy per-value omitted retry for symbolic sources and
/// positions that cannot share a clean decimal grid.
pub(crate) fn format_automatic_operands(
    operands: &[super::operand::Operand],
    integral: bool,
) -> Result<Option<(Vec<String>, u8)>> {
    let mut values = Vec::new();
    crate::data::source::reserve_source(&mut values, operands.len())?;
    for operand in operands {
        if let super::operand::Operand::Binary64(bits) = operand {
            values.push(f64::from_bits(*bits));
        } else {
            let mut formatter = super::power::certified::PowerFormatter::default();
            for precision in std::iter::once(0).chain(2..=17) {
                let labels = crate::data::source::collect_source(
                    operands
                        .iter()
                        .map(|value| format_operand(value, integral, precision, &mut formatter)),
                )?;
                let mut order = crate::data::source::collect_source((0..labels.len()).map(Ok))?;
                if super::set::labels_distinguish(operands, &labels, &mut order)? {
                    return Ok(Some((
                        labels,
                        u8::try_from(precision).expect("bounded precision"),
                    )));
                }
            }
            return Ok(None);
        }
    }
    automatic_binary64(&values)
}

/// Format a complete automatic axis value slice with the step-aligned grid
/// profile, falling back to the historical magnitude profile when no common
/// decimal grid applies.
pub(crate) fn format_automatic_values(values: &[f64]) -> Result<Vec<String>> {
    if let Some((labels, _)) = automatic_binary64(values)? {
        return Ok(labels);
    }
    let mut labels = Vec::new();
    crate::data::source::reserve_source(&mut labels, values.len())?;
    for &value in values {
        labels.push(BuiltinProfile::Automatic(None).format(value)?);
    }
    Ok(labels)
}

pub(crate) fn format_operand(
    value: &super::operand::Operand,
    integral: bool,
    precision: usize,
    formatter: &mut super::power::certified::PowerFormatter,
) -> Result<String> {
    let digits =
        (precision != 0).then(|| u8::try_from(precision).expect("bounded source precision"));
    match value {
        super::operand::Operand::Binary64(bits) => {
            BuiltinProfile::Automatic(digits).format(f64::from_bits(*bits))
        }
        super::operand::Operand::Decimal { coefficient, scale } => {
            Ok(decimal_text(coefficient, *scale))
        }
        super::operand::Operand::Integer(_) => value.format(
            &ResolvedFormat {
                precision: ResolvedPrecision::Fractional(0),
                ..ResolvedFormat::default()
            },
            formatter,
        ),
        super::operand::Operand::PowerOfTen(bits) => if integral {
            BuiltinProfile::ForestIntegral
        } else {
            BuiltinProfile::ForestExpression(digits)
        }
        .format(f64::from_bits(*bits)),
        super::operand::Operand::Multiplicative(_) => value.format(
            &ResolvedFormat {
                notation: NumericNotation::General,
                precision: ResolvedPrecision::Significant(digits.map_or(3, |digits| digits + 1)),
                trailing_zeros: TrailingZeros::Trim,
                negative_zero: NegativeZero::Normalize,
                ..ResolvedFormat::default()
            },
            formatter,
        ),
    }
}

pub(crate) fn decimal_text(coefficient: &ExactInteger, scale: i32) -> String {
    let mut digits = coefficient.to_bigint().to_string();
    if scale == 0 {
        return digits;
    }
    let sign = usize::from(coefficient.is_negative());
    let precision = digits.len() - sign;
    // Use the conventional decimal adjusted-exponent rule. A large scale
    // must never require a string of zeros proportional to the exponent.
    let exponent = i128::try_from(precision).expect("decimal digit count") - 1 - i128::from(scale);
    if scale < 0 || exponent < -6 {
        if precision > 1 {
            digits.insert(sign + 1, '.');
        }
        return format!("{digits}E{exponent:+}");
    }
    let places = usize::try_from(scale).expect("positive decimal scale");
    if places < precision {
        digits.insert(digits.len() - places, '.');
    } else {
        digits.insert_str(sign, &format!("0.{}", "0".repeat(places - precision)));
    }
    digits
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuiltinProfile {
    Automatic(Option<u8>),
    ForestExpression(Option<u8>),
    ForestIntegral,
    WaterfallTotal,
}

impl BuiltinProfile {
    pub(crate) fn format(self, value: f64) -> Result<String> {
        match self {
            Self::Automatic(precision) => automatic(value, precision, None),
            Self::ForestExpression(precision) => automatic(value, precision, Some("10^")),
            Self::WaterfallTotal => format_finite(
                value,
                &ResolvedFormat {
                    precision: ResolvedPrecision::Fractional(3),
                    ..ResolvedFormat::default()
                },
            ),
            Self::ForestIntegral => {
                let value = if value == 0.0 { 0.0 } else { value };
                for (exponent, literal) in [
                    (-2, "0.01"),
                    (-1, "0.1"),
                    (0, "1"),
                    (1, "10"),
                    (2, "100"),
                    (3, "1000"),
                    (4, "10k"),
                    (5, "100k"),
                    (6, "1M"),
                    (7, "10M"),
                    (8, "100M"),
                    (9, "1000M"),
                    (10, "10000M"),
                    (11, "100000M"),
                ] {
                    if value.to_bits() == f64::from(exponent).to_bits() {
                        return crate::data::source::copy_source_string(literal);
                    }
                }
                format_finite(
                    value,
                    &ResolvedFormat {
                        precision: ResolvedPrecision::Fractional(0),
                        prefix: Some("1.00e"),
                        negative_zero: NegativeZero::Normalize,
                        ..ResolvedFormat::default()
                    },
                )
            }
        }
    }
}

fn automatic(value: f64, scientific: Option<u8>, prefix: Option<&str>) -> Result<String> {
    let mut format = ResolvedFormat {
        prefix,
        negative_zero: NegativeZero::Normalize,
        ..ResolvedFormat::default()
    };
    let absolute = value.abs();
    let operand = if let Some(precision) = scientific {
        format.notation = NumericNotation::Scientific;
        format.precision = ResolvedPrecision::Fractional(precision);
        value
    } else if absolute >= 1e12 || (absolute > 0.0 && absolute < 0.01) {
        format.notation = NumericNotation::Scientific;
        value
    } else {
        format.trailing_zeros = TrailingZeros::Trim;
        if absolute >= 1_000_000.0 {
            format.precision = ResolvedPrecision::Fractional(1);
            format.suffix = Some("M");
            value / 1_000_000.0
        } else if absolute >= 10_000.0 {
            format.precision = ResolvedPrecision::Fractional(1);
            format.suffix = Some("k");
            value / 1000.0
        } else if absolute >= 100.0 {
            format.precision = ResolvedPrecision::Fractional(0);
            format.trailing_zeros = TrailingZeros::Keep;
            value
        } else if absolute >= 1.0 {
            format.precision = ResolvedPrecision::Fractional(1);
            value
        } else {
            value
        }
    };
    format_finite(operand, &format)
}

fn automatic_grid(values: &[f64]) -> Result<Option<(Vec<String>, u8)>> {
    for &value in values {
        if !value.is_finite() {
            return Err(Error::Data(
                "numeric presentation operand must be finite".into(),
            ));
        }
    }
    if values.is_empty() {
        return Ok(Some((Vec::new(), 0)));
    }
    let mut sorted = crate::data::source::collect_source(values.iter().map(|&value| Ok(value)))?;
    crate::data::source::sort_source_by(&mut sorted, f64::total_cmp)?;
    sorted.dedup_by(|a, b| {
        a.to_bits() == b.to_bits() || (a.abs().to_bits() == 0 && b.abs().to_bits() == 0)
    });
    if sorted.len() < 2 {
        return Ok(None);
    }
    let mut step = f64::INFINITY;
    for pair in sorted.windows(2) {
        let difference = pair[1] - pair[0];
        if difference.is_finite() && difference > 0.0 && difference < step {
            step = difference;
        }
    }
    if !step.is_finite() || step <= 0.0 {
        return Ok(None);
    }
    let max_abs = sorted
        .iter()
        .map(|value| value.abs())
        .fold(0.0_f64, f64::max);
    let Some(exponent) = grid_exponent(values, step, max_abs) else {
        return Ok(None);
    };
    let (notation, decimal_scale, suffix, required) = if !(0.01..1e12).contains(&max_abs) {
        let Some(max_decade) = floor_log10(max_abs) else {
            return Ok(None);
        };
        (
            NumericNotation::Scientific,
            0,
            None,
            (i64::from(max_decade) - i64::from(exponent)).max(2),
        )
    } else if max_abs >= 1_000_000.0 {
        (
            NumericNotation::Decimal,
            -6,
            Some("M"),
            (6_i64 - i64::from(exponent)).max(0),
        )
    } else if max_abs >= 10_000.0 {
        (
            NumericNotation::Decimal,
            -3,
            Some("k"),
            (3_i64 - i64::from(exponent)).max(0),
        )
    } else {
        (
            NumericNotation::Decimal,
            0,
            None,
            (-i64::from(exponent)).max(0),
        )
    };
    let Some(digits) = fractional_digits(required) else {
        return Ok(None);
    };
    let format = ResolvedFormat {
        notation,
        precision: ResolvedPrecision::Fractional(digits),
        decimal_scale,
        suffix,
        trailing_zeros: if notation == NumericNotation::Scientific {
            TrailingZeros::Keep
        } else {
            TrailingZeros::Trim
        },
        negative_zero: NegativeZero::Normalize,
        ..ResolvedFormat::default()
    };
    let mut labels = Vec::new();
    crate::data::source::reserve_source(&mut labels, values.len())?;
    for &value in values {
        if value == 0.0 {
            labels.push(crate::data::source::copy_source_string("0")?);
            continue;
        }
        labels.push(format_finite(value, &format)?);
    }
    Ok(Some((labels, digits)))
}

fn automatic_binary64(values: &[f64]) -> Result<Option<(Vec<String>, u8)>> {
    if let Some(result) = automatic_grid(values)? {
        return Ok(Some(result));
    }
    let operands = crate::data::source::collect_source(
        values
            .iter()
            .map(|&value| Ok(super::operand::Operand::number(value, false))),
    )?;
    for precision in std::iter::once(0).chain(2..=17) {
        let digits = (precision != 0).then(|| u8::try_from(precision).expect("bounded precision"));
        let labels = crate::data::source::collect_source(
            values
                .iter()
                .map(|&value| BuiltinProfile::Automatic(digits).format(value)),
        )?;
        let mut order = crate::data::source::collect_source((0..labels.len()).map(Ok))?;
        if super::set::labels_distinguish(&operands, &labels, &mut order)? {
            return Ok(Some((
                labels,
                u8::try_from(precision).expect("bounded precision"),
            )));
        }
    }
    Ok(None)
}

fn fractional_digits(digits: i64) -> Option<u8> {
    u8::try_from(digits)
        .ok()
        .filter(|digits| *digits <= MAX_FRACTIONAL_DIGITS)
}

fn grid_exponent(values: &[f64], step: f64, max_abs: f64) -> Option<i32> {
    let floor = floor_log10(step)?;
    let start = if decimal_power(floor).is_some_and(|power| power >= step) {
        floor
    } else {
        floor.checked_add(1)?
    };
    for offset in 0..=i32::from(MAX_FRACTIONAL_DIGITS) {
        let exponent = start.checked_sub(offset)?;
        if exponent < -323 {
            break;
        }
        let Some(quantum) = decimal_power(exponent) else {
            continue;
        };
        let limit = quantum * GRID_TOLERANCE_FRACTION;
        let step_tolerance = (64.0 * f64::EPSILON * max_abs.max(step)).min(limit);
        let coefficient = step / quantum;
        let nearest = coefficient.round();
        if !nearest.is_finite() || !(1.0..=MAX_GRID_COEFFICIENT).contains(&nearest) {
            continue;
        }
        let residual = (step - nearest * quantum).abs();
        if !residual.is_finite() || residual > step_tolerance {
            continue;
        }
        let aligned = values
            .iter()
            .filter(|value| value.abs().to_bits() != 0)
            .all(|&value| {
                let nearest = (value / quantum).round();
                if !nearest.is_finite() || nearest == 0.0 {
                    return false;
                }
                let restored = nearest * quantum;
                let tolerance = (64.0 * f64::EPSILON * value.abs()).min(limit);
                restored.is_finite() && (value - restored).abs() <= tolerance
            });
        if aligned {
            return Some(exponent);
        }
    }
    None
}

fn decimal_power(exponent: i32) -> Option<f64> {
    let power = 10.0_f64.powi(exponent);
    (power.is_finite() && power > 0.0).then_some(power)
}

fn floor_log10(value: f64) -> Option<i32> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "finite binary64 decimal exponent fits i32"
    )]
    let mut exponent = value.log10().floor() as i32;
    while decimal_power(exponent).is_some_and(|power| power > value) {
        exponent -= 1;
    }
    while decimal_power(exponent + 1).is_some_and(|power| power <= value) {
        exponent += 1;
    }
    Some(exponent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_axis_grid_uses_group_step_without_binary_tails() {
        let check = |values: &[f64], expected: &[&str]| {
            let labels = format_automatic_values(values).unwrap();
            assert_eq!(labels, expected, "{values:?}");
            let operands = values
                .iter()
                .map(|&value| super::super::operand::Operand::number(value, false))
                .collect::<Vec<_>>();
            if let Some((operand_labels, precision)) =
                format_automatic_operands(&operands, false).unwrap()
            {
                assert_eq!(operand_labels, labels);
                assert!(precision <= MAX_FRACTIONAL_DIGITS);
            }
        };
        check(
            &[1., 1.25, 1.5, 1.75, 2.],
            &["1", "1.25", "1.5", "1.75", "2"],
        );
        check(&[0.75, 1., 1.25], &["0.75", "1", "1.25"]);
        check(
            &[-1.75, -1.5, -1.25, -1., -0.75],
            &["-1.75", "-1.5", "-1.25", "-1", "-0.75"],
        );
        check(&[1000., 1000.25, 1000.5], &["1000", "1000.25", "1000.5"]);
        check(&[32., 32.45, 32.9], &["32", "32.45", "32.9"]);
        check(
            &[12_000., 12_250., 12_500., 12_750., 13_000.],
            &["12k", "12.25k", "12.5k", "12.75k", "13k"],
        );
        check(
            &[0., 250_000., 500_000., 750_000., 1_000_000.],
            &["0", "0.25M", "0.5M", "0.75M", "1M"],
        );
        check(&[900_000., 1_000_000.], &["0.9M", "1M"]);
        check(
            &[1e12, 1.25e12, 1.5e12, 1.75e12, 2e12],
            &["1.00e12", "1.25e12", "1.50e12", "1.75e12", "2.00e12"],
        );
        check(
            &[0.001, 0.00125, 0.0015, 0.00175, 0.002],
            &["1.00e-3", "1.25e-3", "1.50e-3", "1.75e-3", "2.00e-3"],
        );
        check(
            &[0., 0.1, 0.2, 0.300_000_000_000_000_04, 0.4, 0.5],
            &["0", "0.1", "0.2", "0.3", "0.4", "0.5"],
        );
        check(&[0., 1. / 3., 2. / 3., 1.], &["0", "0.33", "0.67", "1"]);
        check(
            &[1e-12, 1., 2., 1e6],
            &["0.000000000000000001M", "0.000001M", "0.000002M", "1M"],
        );
        check(&[1e-14, 1., 2.], &["1.00e-14", "1", "2"]);
        check(
            &[1_000_000., 1_000_000. + 1e-10, 1_000_000. + 2e-10],
            &[
                "1.0000000000000000e6",
                "1.0000000000000001e6",
                "1.0000000000000002e6",
            ],
        );
        check(
            &[1_000_000., 1_000_000.25, 1_000_000.5],
            &["1M", "1.00000025M", "1.0000005M"],
        );
    }
}
