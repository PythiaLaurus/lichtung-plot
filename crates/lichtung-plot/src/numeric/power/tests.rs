use super::*;

mod oracle;

#[test]
fn fractional_powers_certify_literal_cells_carries_refinement_and_cache_independence() {
    use NumericNotation::{Decimal, Engineering, Scientific};
    use ResolvedPrecision::{Fractional, Significant};

    let mut formatter = certified::PowerFormatter::default();
    let large = "3162277660168379331998893544432718533720";
    for (exponent, scale, notation, precision, coefficient, quantum, expected) in [
        // A one-pass 128-bit enclosure cannot decide the last digit of 10^39.5.
        (39.5_f64, 0, Decimal, Fractional(0), large, 0_i64, large),
        // A negative subnormal has floor -1 and all 1074 fractional bits set.
        (
            -f64::from_bits(1),
            0,
            Scientific,
            Significant(17),
            "100000000000000000",
            -17,
            "1.0000000000000000e0",
        ),
        // The exponent carries only after the engineering mantissa rounds.
        (
            3.0_f64.next_down(),
            0,
            Engineering,
            Fractional(2),
            "100000",
            -2,
            "1.00e3",
        ),
        // The physical value is outside binary64, but the label is finite.
        (0.5, 324, Scientific, Fractional(2), "316", 322, "3.16e324"),
        (
            -4_503_599_627_370_495.5,
            0,
            Scientific,
            Fractional(2),
            "316",
            -4_503_599_627_370_498,
            "3.16e-4503599627370496",
        ),
        // A negative decade can put the entire magnitude in the zero cell.
        (-0.5, 0, Decimal, Fractional(0), "0", 0, "0"),
    ] {
        let coefficient = BigUint::parse_bytes(coefficient.as_bytes(), 10).unwrap();
        let bits = exponent.to_bits();
        oracle::certify_cell(bits, scale, quantum, &coefficient);
        oracle::certify_algebraic_cell(bits, scale, quantum, &coefficient);
        let format = ResolvedFormat {
            notation,
            precision,
            decimal_scale: scale,
            ..ResolvedFormat::default()
        };
        let operand = Log10Operand::new(exponent, scale).unwrap();
        let certified = formatter.format(&operand, &format).unwrap();
        assert_eq!(certified.text, expected);
        assert_eq!(certified.rounded.coefficient, coefficient);
        assert_eq!(certified.rounded.exponent, BigInt::from(quantum));
        if expected == large {
            assert_eq!(formatter.attempts, [128, 256]);
        }
    }

    // The constants are warm now. Both cached precisions must give the same integer.
    let format = ResolvedFormat {
        precision: Fractional(0),
        ..ResolvedFormat::default()
    };
    let operand = Log10Operand::new(39.5, 0).unwrap();
    assert_eq!(formatter.format(&operand, &format).unwrap().text, large);

    let huge = Log10Operand::new(f64::MAX, 0).unwrap();
    assert!(matches!(
        formatter.format(&huge, &format),
        Err(Error::Render(_))
    ));
    assert!(formatter.attempts.is_empty());
}
