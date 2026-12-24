//! Integer centers and anchored width rules use one lattice for the full
//! population. Rounding after translation can otherwise lose the chosen
//! phase when the anchor is very far from the observations.
use crate::{
    data::{
        source::{push_source, reserve_source},
        ObservationLocation,
    },
    numeric::binary::{signed_ratio, units},
    stats::{HistogramAnchor, HistogramBins},
    Error, Result,
};
use num_bigint::{BigInt, BigUint, Sign};

/// Check the original measurement while its row address is still known.
/// Both half-edges must be representable, including at the precision limit.
pub(super) fn check_integer(value: f64, location: ObservationLocation) -> Result<()> {
    if value.fract() != 0. {
        return Err(Error::Data(
            format!("histogram: integer bins require whole values, got {value} at {location}")
                .into(),
        ));
    }
    let lower = value - 0.5;
    let upper = value + 0.5;
    if (value - lower).to_bits() != 0.5_f64.to_bits()
        || (upper - value).to_bits() != 0.5_f64.to_bits()
    {
        return Err(Error::Data(format!(
            "histogram: integer bin half-edges are not representable for observation {value} at {location}"
        ).into()));
    }
    Ok(())
}

pub(super) fn integers(min: f64, max: f64) -> Result<Vec<f64>> {
    let lo = min - 0.5;
    let n = max - min + 1.;
    if n > HistogramBins::MAX_BINS as f64 {
        return Err(too_many());
    }
    let mut edges = Vec::new();
    reserve_source(&mut edges, n as usize + 1)?;
    for i in 0..=n as usize {
        crate::operation::check()?;
        edges.push(lo + i as f64);
    }
    Ok(edges)
}

fn too_many() -> Error {
    Error::Data(
        format!(
            "histogram: requested spacing requires more than {} bins",
            HistogramBins::MAX_BINS
        )
        .into(),
    )
}

pub(super) fn anchored(
    min: f64,
    max: f64,
    width: f64,
    anchor: HistogramAnchor,
) -> Result<Vec<f64>> {
    if !width.is_finite() || width <= 0. || !anchor.value().is_finite() {
        return Err(Error::Data(
            "histogram: anchored bins require a positive finite width and finite anchor".into(),
        ));
    }
    // Half the smallest positive binary64 unit represents even the midpoint
    // of an odd number of subnormal units exactly.
    let half = units(width)?;
    let step = &half << 1_usize;
    let origin = (units(anchor.value())? << 1_usize)
        - match anchor {
            HistogramAnchor::Center(_) => half,
            HistogramAnchor::Boundary(_) => BigInt::ZERO,
        };
    let low = units(min)? << 1_usize;
    let mut rem = (&low - origin) % &step;
    if rem.sign() == Sign::Minus {
        rem += &step;
    }
    let mut edge = low - rem;
    let denom = BigUint::from(1_u8) << 1075_usize;
    let round = |v: BigInt| {
        signed_ratio(v, denom.clone())
            .map_err(|_| Error::Data("histogram: anchored edge exceeds finite coordinates".into()))
    };
    let mut first = round(edge.clone())?;
    if first < min && round(&edge + &step)?.to_bits() == min.to_bits() {
        edge += &step;
        first = min;
    }
    if (units(max)? << 1_usize) - &edge > &step * (HistogramBins::MAX_BINS + 1) {
        return Err(too_many());
    }
    let mut edges = Vec::new();
    push_source(&mut edges, first)?;
    loop {
        crate::operation::check()?;
        if edges.len() > HistogramBins::MAX_BINS {
            return Err(too_many());
        }
        edge += &step;
        let upper = round(edge.clone())?;
        if upper <= edges[edges.len() - 1] {
            return Err(Error::Data(
                "histogram: anchored bin boundaries are indistinguishable; use a larger width"
                    .into(),
            ));
        }
        push_source(&mut edges, upper)?;
        if upper >= max {
            return Ok(edges);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_errors_locate_the_original_observation() {
        let row = ObservationLocation::new(3, Some(770));
        let fractional = check_integer(3.5, row).unwrap_err().to_string();
        assert!(fractional.contains("3.5"));
        assert!(fractional.contains("original slot 3"));
        assert!(fractional.contains("row ID 770"));

        let limit = 1_f64 / f64::EPSILON;
        let no_id = ObservationLocation::new(4, None);
        for value in [limit, -limit] {
            check_integer(value - value.signum(), no_id).unwrap();
            let message = check_integer(value, no_id).unwrap_err().to_string();
            assert!(message.contains(&value.to_string()));
            assert!(message.contains("original slot 4"));
            assert!(!message.contains("row ID"));
        }
    }

    #[test]
    fn distant_anchor_preserves_the_original_bin_phase() -> Result<()> {
        // 2^100 is 1 modulo 3, even though subtracting a small observation
        // from that large a number rounds back to the anchor.
        let edges = anchored(-4., 4., 3., HistogramAnchor::Boundary(2_f64.powi(100)))?;
        assert_eq!(edges, vec![-5., -2., 1., 4.]);
        Ok(())
    }
}
