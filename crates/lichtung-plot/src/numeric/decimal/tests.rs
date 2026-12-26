use super::*;

#[test]
fn exact_multiplier_composes_before_rounding_without_binary64_product_loss() {
    // 0.1 is just above one tenth; multiplying in binary64 would give exactly 1.
    let format = crate::NumericFormat::new(
        NumericNotation::Scientific,
        crate::formatting::NumericPrecision::Significant(21),
    )
    .unwrap()
    .multiplier(10.0)
    .unwrap();
    assert_eq!(
        format.format_singleton(0.1, false).unwrap(),
        "1.00000000000000005551e0"
    );
}

#[test]
fn ties_follow_coefficient_parity_and_directed_rounding_precedes_zero_normalization() {
    let mut format = ResolvedFormat {
        precision: ResolvedPrecision::Fractional(0),
        ..ResolvedFormat::default()
    };
    assert_eq!(format_finite(1.5, &format).unwrap(), "2");
    assert_eq!(format_finite(2.5, &format).unwrap(), "2");

    let tiny = -f64::from_bits(1);
    format.rounding = NumericRounding::Ceiling;
    assert_eq!(format_finite(tiny, &format).unwrap(), "-0");
    format.negative_zero = NegativeZero::Normalize;
    assert_eq!(format_finite(tiny, &format).unwrap(), "0");
    format.rounding = NumericRounding::Floor;
    assert_eq!(format_finite(tiny, &format).unwrap(), "-1");
}

#[test]
fn engineering_carry_keeps_significance_and_trimming_spares_integral_and_literal_zeros() {
    let mut format = ResolvedFormat {
        notation: NumericNotation::Engineering,
        precision: ResolvedPrecision::Significant(3),
        ..ResolvedFormat::default()
    };
    assert_eq!(format_finite(999.5, &format).unwrap(), "1.00e3");
    assert_eq!(format_finite(0.125, &format).unwrap(), "125e-3");

    format.notation = NumericNotation::Decimal;
    format.precision = ResolvedPrecision::Fractional(2);
    format.trailing_zeros = TrailingZeros::Trim;
    format.suffix = Some(" units00");
    assert_eq!(format_finite(1000.0, &format).unwrap(), "1000 units00");
}

#[test]
fn decimal_shifts_preserve_finite_values_beyond_binary64_range() {
    let mut format = ResolvedFormat {
        notation: NumericNotation::Scientific,
        precision: ResolvedPrecision::Significant(17),
        decimal_scale: 324,
        ..ResolvedFormat::default()
    };
    assert_eq!(
        format_finite(f64::MAX, &format).unwrap(),
        "1.7976931348623157e632"
    );
    format.decimal_scale = -324;
    assert_eq!(
        format_finite(f64::from_bits(1), &format).unwrap(),
        "4.9406564584124654e-648"
    );
}
