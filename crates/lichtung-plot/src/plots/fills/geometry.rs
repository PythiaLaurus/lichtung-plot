//! Exact source-space span construction, curve crossings, and step boundaries.
//!
//! All curve intersections and step midpoints are computed in exact original
//! source coordinates (`BigInt` binary64 units or `i128` temporal ticks) before
//! display unit conversion or axis projection.

use std::cmp::Ordering;

use num_bigint::BigInt;
use num_traits::Zero;

use super::FillInterpolate;
use crate::numeric::binary::{signed_ratio, units, SegmentParameter};
use crate::{Error, Result};

/// Predictor coordinate in original source representation.
#[derive(Debug, Clone, Copy)]
pub(crate) enum SourceCoord {
    Numeric(f64),
    Temporal {
        display: f64,
        exact: i128,
        divisor: u128,
    },
    Categorical(f64),
}

impl SourceCoord {
    pub(crate) const fn value(self) -> f64 {
        match self {
            Self::Numeric(v) | Self::Categorical(v) => v,
            Self::Temporal { display, .. } => display,
        }
    }

    /// Exact midpoint between two adjacent source coordinates without overflow.
    pub(crate) fn midpoint(self, other: Self) -> Result<f64> {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => Ok(a.midpoint(b)),
            (
                Self::Temporal {
                    exact: a,
                    divisor: da,
                    ..
                },
                Self::Temporal {
                    exact: b,
                    divisor: db,
                    ..
                },
            ) => {
                if da != db {
                    return Err(Error::Render(
                        "fills: incompatible temporal divisors during midpoint evaluation".into(),
                    ));
                }
                let sum = BigInt::from(a) + BigInt::from(b);
                let denom = num_bigint::BigUint::from(da) * 2_u8;
                signed_ratio(sum, denom)
            }
            (Self::Categorical(_), _) | (_, Self::Categorical(_)) => Err(Error::Data(
                "fills: interpolate=\"step_mid\" requires a numeric or temporal predictor axis"
                    .into(),
            )),
            _ => Err(Error::Render(
                "fills: mixed predictor coordinate types".into(),
            )),
        }
    }

    /// Exact interpolation `self + param * (other - self)` using `SegmentParameter`.
    pub(crate) fn interpolate(self, other: Self, param: &SegmentParameter) -> Result<f64> {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) | (Self::Categorical(a), Self::Categorical(b)) => {
                let ua = units(a)?;
                let ub = units(b)?;
                param.interpolate(&ua, &(ub - &ua))
            }
            (
                Self::Temporal {
                    exact: a,
                    divisor: da,
                    ..
                },
                Self::Temporal {
                    exact: b,
                    divisor: db,
                    ..
                },
            ) => {
                if da != db {
                    return Err(Error::Render(
                        "fills: incompatible temporal divisors during crossing interpolation"
                            .into(),
                    ));
                }
                // Compute (a * denom + (b - a) * numer) / (denom * divisor) exactly.
                // Extract exact rational via SegmentParameter's public interpolate?
                // Wait: SegmentParameter fields are private to binary.rs, so use
                // exact BigInt computation from (d0, d0 - d1) directly in `interpolate_temporal`!
                let _ = (a, b, da, param);
                unreachable!("temporal interpolation uses exact_crossing_temporal")
            }
            _ => Err(Error::Render(
                "fills: mixed predictor coordinate types".into(),
            )),
        }
    }
}

/// Exact temporal interpolation `(a * denom + (b - a) * numer) / (denom * divisor)`.
fn interpolate_temporal_ratio(
    a: i128,
    b: i128,
    divisor: u128,
    numer: &BigInt,
    denom: &BigInt,
) -> Result<f64> {
    let (numer, denom) = if denom < &BigInt::ZERO {
        (-numer, -denom)
    } else {
        (numer.clone(), denom.clone())
    };
    let delta = BigInt::from(b) - BigInt::from(a);
    let top = BigInt::from(a) * &denom + delta * numer;
    let bot = denom.magnitude() * num_bigint::BigUint::from(divisor);
    signed_ratio(top, bot)
}

/// Filter rule for which sign side(s) of `first - second` are retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignFilter {
    /// Retain both `first > second` and `first < second`.
    All,
    /// Retain only `first > second`.
    Above,
    /// Retain only `first < second`.
    Below,
}

impl SignFilter {
    const fn accepts(self, sign: Ordering) -> bool {
        matches!(
            (self, sign),
            (Self::All, Ordering::Greater | Ordering::Less)
                | (Self::Above, Ordering::Greater)
                | (Self::Below, Ordering::Less)
        )
    }
}

/// One complete source-space observation along a sorted group.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SourcePoint {
    pub(crate) x: SourceCoord,
    /// First curve (Area: value, Ribbon: upper, FillBetween: first) in common source unit.
    pub(crate) y1: f64,
    /// Second curve (Area: baseline, Ribbon: lower, FillBetween: second) in common source unit.
    pub(crate) y2: f64,
    /// Whether this observation satisfies an explicit boolean `where` mask (true when no mask).
    pub(crate) mask_true: bool,
    pub(crate) parent_slot: usize,
    pub(crate) row_id: usize,
}

/// A simple (non-self-intersecting) polygon in source `(predictor, response)` coordinates.
#[derive(Debug, Clone)]
pub(crate) struct SourceFace {
    pub(crate) vertices: Vec<[f64; 2]>,
    pub(crate) parent_slots: [usize; 2],
    pub(crate) row_ids: [usize; 2],
}

#[expect(
    clippy::float_cmp,
    reason = "exact endpoint coincidence collapses a degenerate polygon edge or zero-area span"
)]
fn push_quad(
    out: &mut Vec<SourceFace>,
    xs: [f64; 2],
    y1: [f64; 2],
    y2: [f64; 2],
    pair: [&SourcePoint; 2],
) -> Result<()> {
    let [x0, x1] = xs;
    let [y1_0, y1_1] = y1;
    let [y2_0, y2_1] = y2;
    let [a, b] = pair;
    // Skip zero-width or zero-thickness degenerate spans.
    if x0 == x1 || (y1_0 == y2_0 && y1_1 == y2_1) {
        return Ok(());
    }
    let mut vertices = Vec::with_capacity(4);
    vertices.push([x0, y2_0]);
    vertices.push([x1, y2_1]);
    if y1_1 != y2_1 {
        vertices.push([x1, y1_1]);
    }
    if y1_0 != y2_0 {
        vertices.push([x0, y1_0]);
    }
    if vertices.len() >= 3 {
        crate::data::source::push_source(
            out,
            SourceFace {
                vertices,
                parent_slots: [a.parent_slot, b.parent_slot],
                row_ids: [a.row_id, b.row_id],
            },
        )?;
    }
    Ok(())
}

/// Build all simple source-space faces for one adjacent pair `(a, b)` inside a
/// contiguous valid run.
pub(crate) fn build_pair_faces(
    a: &SourcePoint,
    b: &SourcePoint,
    interpolate: FillInterpolate,
    filter: SignFilter,
    use_mask: bool,
    out: &mut Vec<SourceFace>,
) -> Result<()> {
    // Boolean mask controls adjacent endpoint validity without extrapolating crossings.
    if use_mask && !(a.mask_true && b.mask_true) {
        return Ok(());
    }

    match interpolate {
        FillInterpolate::Linear => build_linear_pair(a, b, filter, out),
        FillInterpolate::StepPre => {
            let sign = b.y1.total_cmp(&b.y2);
            if filter.accepts(sign) {
                push_quad(
                    out,
                    [a.x.value(), b.x.value()],
                    [b.y1, b.y1],
                    [b.y2, b.y2],
                    [a, b],
                )?;
            }
            Ok(())
        }
        FillInterpolate::StepPost => {
            let sign = a.y1.total_cmp(&a.y2);
            if filter.accepts(sign) {
                push_quad(
                    out,
                    [a.x.value(), b.x.value()],
                    [a.y1, a.y1],
                    [a.y2, a.y2],
                    [a, b],
                )?;
            }
            Ok(())
        }
        FillInterpolate::StepMid => {
            let x_mid = a.x.midpoint(b.x)?;
            let sign_a = a.y1.total_cmp(&a.y2);
            if filter.accepts(sign_a) {
                push_quad(
                    out,
                    [a.x.value(), x_mid],
                    [a.y1, a.y1],
                    [a.y2, a.y2],
                    [a, b],
                )?;
            }
            let sign_b = b.y1.total_cmp(&b.y2);
            if filter.accepts(sign_b) {
                push_quad(
                    out,
                    [x_mid, b.x.value()],
                    [b.y1, b.y1],
                    [b.y2, b.y2],
                    [a, b],
                )?;
            }
            Ok(())
        }
    }
}

fn build_linear_pair(
    a: &SourcePoint,
    b: &SourcePoint,
    filter: SignFilter,
    out: &mut Vec<SourceFace>,
) -> Result<()> {
    let ua1 = units(a.y1)?;
    let ua2 = units(a.y2)?;
    let ub1 = units(b.y1)?;
    let ub2 = units(b.y2)?;

    let d0 = &ua1 - &ua2;
    let d1 = &ub1 - &ub2;
    let s0 = d0.cmp(&BigInt::ZERO);
    let s1 = d1.cmp(&BigInt::ZERO);

    if s0 == Ordering::Equal && s1 == Ordering::Equal {
        return Ok(());
    }

    // Strict crossing in the open interval (a.x, b.x): split at exact crossing (x*, y*)
    // so both Area/FillBetween(All) and Above/Below emit simple non-self-intersecting faces.
    if (s0 == Ordering::Greater && s1 == Ordering::Less)
        || (s0 == Ordering::Less && s1 == Ordering::Greater)
    {
        let denom = &d0 - &d1;
        let param = SegmentParameter::new(d0.clone(), denom.clone());
        let x_cross = match (a.x, b.x) {
            (
                SourceCoord::Temporal {
                    exact: ea,
                    divisor: da,
                    ..
                },
                SourceCoord::Temporal {
                    exact: eb,
                    divisor: db,
                    ..
                },
            ) => {
                if da != db {
                    return Err(Error::Render(
                        "fills: incompatible temporal divisors during crossing interpolation"
                            .into(),
                    ));
                }
                interpolate_temporal_ratio(ea, eb, da, &d0, &denom)?
            }
            _ => a.x.interpolate(b.x, &param)?,
        };
        let y_cross = param.interpolate(&ua1, &(&ub1 - &ua1))?;
        if filter.accepts(s0) {
            push_quad(
                out,
                [a.x.value(), x_cross],
                [a.y1, y_cross],
                [a.y2, y_cross],
                [a, b],
            )?;
        }
        if filter.accepts(s1) {
            push_quad(
                out,
                [x_cross, b.x.value()],
                [y_cross, b.y1],
                [y_cross, b.y2],
                [a, b],
            )?;
        }
        return Ok(());
    }

    // Non-crossing interval: open interval sign is whichever endpoint difference is nonzero.
    let sign = if d0.is_zero() { s1 } else { s0 };
    if filter.accepts(sign) {
        push_quad(
            out,
            [a.x.value(), b.x.value()],
            [a.y1, b.y1],
            [a.y2, b.y2],
            [a, b],
        )?;
    }
    Ok(())
}
