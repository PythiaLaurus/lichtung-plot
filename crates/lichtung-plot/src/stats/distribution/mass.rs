//! Scale and effective sample size for non-integer probability masses.

use crate::numeric::binary::{signed_ratio, units, BinarySum};
use crate::stats::WidthRule;
use crate::{Error, Result};
use num_bigint::BigUint;

/// Calculate total mass and the chosen automatic bandwidth without squaring
/// binary64 coordinates or subtracting nearly equal normalized weights.
pub(crate) fn mass_bandwidth(
    samples: &[f64],
    weights: &[f64],
    rule: WidthRule,
) -> Result<(f64, f64)> {
    if weights.len() != samples.len() {
        return Err(Error::Data(
            "density mass and sample lengths must agree".into(),
        ));
    }
    let mut total = BinarySum::new();
    let mut mass_squares = BinarySum::new();
    let mut sum = BinarySum::new();
    let mut squares = BigUint::ZERO;
    for (&x, &weight) in samples.iter().zip(weights) {
        crate::operation::check()?;
        total.add_value(weight);
        if !matches!(rule, WidthRule::Absolute(_)) {
            let v = units(x)?;
            mass_squares.add_product(weight, weight);
            squares += v.magnitude() * v.magnitude() * units(weight)?.magnitude();
            sum.add_product(x, weight);
        }
    }
    let total = total.finish().into_parts().1;
    if total == BigUint::ZERO {
        return Err(Error::Data("density requires positive total weight".into()));
    }
    let mass = signed_ratio(total.clone().into(), BigUint::from(1_u8) << 1074)
        .map_err(|_| Error::Data("density weight sum exceeds finite binary64".into()))?;
    if let WidthRule::Absolute(h) = rule {
        return Ok((mass, h));
    }
    let mass_squares = mass_squares.finish().into_parts().1;
    let sum = sum.finish();
    let total_squared = &total * &total;
    if total_squared == mass_squares {
        return Err(Error::Data(
            "automatic bandwidth requires at least two positive weights".into(),
        ));
    }
    let effective = signed_ratio(total_squared.clone().into(), mass_squares.clone())?;
    let factor = match rule {
        WidthRule::Scott => effective.powf(-0.2),
        WidthRule::Factor(k) => k,
        WidthRule::Silverman => (0.75 * effective).powf(-0.2),
        WidthRule::Absolute(_) => unreachable!(),
    };
    // Unbiased weighted covariance: (W Σwx² - (Σwx)²)/(W² - Σw²).
    // Keep the factor in the exact numerator until after the square root.
    let numerator = total * squares - sum.magnitude() * sum.magnitude();
    let denominator = total_squared - mass_squares;
    let scale = units(factor)?.into_parts().1;
    let width = ((numerator * &scale * scale) / denominator).sqrt();
    let width = signed_ratio(width.into(), BigUint::from(1_u8) << 2148)
        .map_err(|_| Error::Data("weighted density bandwidth exceeds finite binary64".into()))?;
    if width <= 0. {
        return Err(Error::Data(
            "automatic bandwidth needs nonzero weighted scale".into(),
        ));
    }
    Ok((mass, width))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probability_weights_control_covariance_and_effective_count() -> Result<()> {
        let x = [2., 6.];
        let (mass, h) = mass_bandwidth(&x, &[1., 3.], WidthRule::Scott)?;
        assert_eq!(mass.to_bits(), 4_f64.to_bits());
        assert!((h - 8_f64.sqrt() * 1.6_f64.powf(-0.2)).abs() < 1e-14);
        // A rounded 1 - sum(p²) would vanish for these weights.
        let (_, h) = mass_bandwidth(&x, &[1e200, 1.], WidthRule::Silverman)?;
        assert!((h - 8_f64.sqrt() * 0.75_f64.powf(-0.2)).abs() < 1e-14);
        let (_, h) = mass_bandwidth(&[1e200, 2e200], &[1., 1.], WidthRule::Scott)?;
        assert!((h / 1e200 - 2_f64.powf(-0.7)).abs() < 1e-14);
        assert!(mass_bandwidth(&x, &[0., 0.], WidthRule::Absolute(1.)).is_err());
        Ok(())
    }
}
