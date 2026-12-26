//! Exact overflow-safe width and area geometry solvers for `StageFunnel`.

use num_bigint::{BigInt, BigUint};
use num_traits::Zero;

use crate::numeric::binary::signed_ratio;
use crate::spec::StageFunnelEncoding;
use crate::{Error, Result};

/// Normalized top width of the frustum envelope in `StageFunnelEncoding::Area`.
pub(crate) const AREA_TOP_WIDTH: f64 = 1.0;
/// Normalized bottom width of the frustum envelope in `StageFunnelEncoding::Area`.
pub(crate) const AREA_BOTTOM_WIDTH: f64 = 1.0 / 3.0;

/// Exact nonnegative ratio `numer / denom` rounded once to nearest binary64.
pub(crate) fn exact_ratio(numer: &BigUint, denom: &BigUint) -> Result<f64> {
    if denom.is_zero() {
        return Err(Error::Data(
            "stage_funnel: ratio denominator must be positive".into(),
        ));
    }
    if numer.is_zero() {
        return Ok(0.0);
    }
    signed_ratio(BigInt::from(numer.clone()), denom.clone()).map_err(|_| {
        Error::Data("stage_funnel: normalized ratio exceeds finite binary64 range".into())
    })
}

/// Solved normalized geometry of one stage band (aggregated across its series).
#[derive(Debug, Clone, Copy)]
pub(crate) struct StageGeometry {
    /// Normalized width along the top edge of this stage in `[0, 1]`.
    pub(crate) top_width: f64,
    /// Normalized width along the bottom edge of this stage in `[0, 1]`.
    pub(crate) bottom_width: f64,
    /// Normalized vertical height fraction of this stage in `[0, 1]`.
    pub(crate) height: f64,
    /// Exact fraction of total funnel area belonging to this stage in `[0, 1]`.
    pub(crate) area_share: f64,
}

/// Solved normalized polygon geometry for one `(stage, series)` record.
///
/// Horizontal coordinates live in `[-0.5, 0.5]`, centered at `0.0`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RecordGeometry {
    pub(crate) top_left: f64,
    pub(crate) top_right: f64,
    pub(crate) bottom_left: f64,
    pub(crate) bottom_right: f64,
    pub(crate) top_width: f64,
    pub(crate) bottom_width: f64,
    pub(crate) height: f64,
    pub(crate) area_share: f64,
}

/// Solve normalized stage and per-record polygon geometry using exact `BigUint` magnitudes.
///
/// `records` must already be ordered in canonical `(stage_index, series_index)` order.
/// Both `Width` and `Area` modes normalize by exact `BigUint` maxima/totals before any
/// floating-point root or coordinate arithmetic, preventing overflow/underflow for extreme values.
pub(crate) fn solve_geometry(
    encoding: StageFunnelEncoding,
    stage_count: usize,
    stage_totals: &[BigUint],
    record_stage_indices: &[usize],
    record_magnitudes: &[BigUint],
) -> Result<(Vec<StageGeometry>, Vec<RecordGeometry>)> {
    if stage_count == 0 || stage_totals.len() != stage_count {
        return Err(Error::Data(
            "stage_funnel: cannot solve geometry for empty stages".into(),
        ));
    }
    let mut grand_total = BigUint::zero();
    let mut max_stage = BigUint::zero();
    for total in stage_totals {
        crate::operation::check()?;
        grand_total += total;
        if *total > max_stage {
            max_stage = total.clone();
        }
    }

    let mut stages = Vec::new();
    crate::data::source::reserve_source(&mut stages, stage_count)?;
    match encoding {
        StageFunnelEncoding::Width => {
            #[expect(
                clippy::cast_precision_loss,
                reason = "stage count is an admitted row count within f64 exact range"
            )]
            let uniform_height = 1.0 / (stage_count as f64);
            for total in stage_totals {
                crate::operation::check()?;
                let width = if max_stage.is_zero() {
                    0.0
                } else {
                    exact_ratio(total, &max_stage)?
                };
                let area_share = if grand_total.is_zero() {
                    0.0
                } else {
                    exact_ratio(total, &grand_total)?
                };
                stages.push(StageGeometry {
                    top_width: width,
                    bottom_width: width,
                    height: uniform_height,
                    area_share,
                });
            }
        }
        StageFunnelEncoding::Area => {
            if grand_total.is_zero() {
                for _ in 0..stage_count {
                    stages.push(StageGeometry {
                        top_width: 0.0,
                        bottom_width: 0.0,
                        height: 0.0,
                        area_share: 0.0,
                    });
                }
            } else {
                // Exact frustum cumulative-area partition:
                //   w(P) = sqrt((1 - P) * W_top^2 + P * W_bot^2)
                //   h_i  = p_i * (W_top + W_bot) / (w_i + w_{i+1})
                // Exact trapezoid area:
                //   0.5 * (w_i + w_{i+1}) * h_i = p_i * 0.5 * (W_top + W_bot)
                // which is strictly proportional to p_i for every stage, including
                // zero stages (h_i == 0, area == 0) and arbitrary rebounds.
                let mut boundary_widths = Vec::new();
                crate::data::source::reserve_source(&mut boundary_widths, stage_count + 1)?;
                boundary_widths.push(AREA_TOP_WIDTH);
                let mut prefix = BigUint::zero();
                let top_sq = AREA_TOP_WIDTH * AREA_TOP_WIDTH;
                let bot_sq = AREA_BOTTOM_WIDTH * AREA_BOTTOM_WIDTH;
                for (index, total) in stage_totals.iter().enumerate() {
                    crate::operation::check()?;
                    prefix += total;
                    let width = if index + 1 == stage_count {
                        AREA_BOTTOM_WIDTH
                    } else {
                        let p = exact_ratio(&prefix, &grand_total)?.clamp(0.0, 1.0);
                        let rem = 1.0 - p;
                        (rem * top_sq + p * bot_sq).max(0.0).sqrt()
                    };
                    boundary_widths.push(width);
                }
                let width_sum = AREA_TOP_WIDTH + AREA_BOTTOM_WIDTH;
                for (index, total) in stage_totals.iter().enumerate() {
                    crate::operation::check()?;
                    let p = exact_ratio(total, &grand_total)?;
                    let w_top = boundary_widths[index];
                    let w_bot = boundary_widths[index + 1];
                    let h = if p == 0.0 {
                        0.0
                    } else {
                        (p * width_sum) / (w_top + w_bot)
                    };
                    stages.push(StageGeometry {
                        top_width: w_top,
                        bottom_width: w_bot,
                        height: h,
                        area_share: p,
                    });
                }
            }
        }
    }

    let mut stage_prefixes = vec![BigUint::zero(); stage_count];
    let mut records = Vec::new();
    crate::data::source::reserve_source(&mut records, record_stage_indices.len())?;

    let two_max = &max_stage << 1_usize;
    for (&stage_index, mag) in record_stage_indices.iter().zip(record_magnitudes) {
        crate::operation::check()?;
        let stage_total = &stage_totals[stage_index];
        let stage_geom = stages[stage_index];
        let before = stage_prefixes[stage_index].clone();
        let after = &before + mag;
        stage_prefixes[stage_index] = after.clone();

        let area_share = if grand_total.is_zero() {
            0.0
        } else {
            exact_ratio(mag, &grand_total)?
        };

        let (top_left, top_right, bottom_left, bottom_right) = if stage_total.is_zero() {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            match encoding {
                StageFunnelEncoding::Width => {
                    // Single-rounding exact horizontal edges centered at 0:
                    //   x = (2 * prefix - T_i) / (2 * max_stage)
                    let num_left =
                        BigInt::from(&before << 1_usize) - BigInt::from(stage_total.clone());
                    let num_right =
                        BigInt::from(&after << 1_usize) - BigInt::from(stage_total.clone());
                    let x_left = signed_ratio(num_left, two_max.clone()).map_err(|_| {
                        Error::Data("stage_funnel: horizontal edge exceeds finite binary64".into())
                    })?;
                    let x_right = signed_ratio(num_right, two_max.clone()).map_err(|_| {
                        Error::Data("stage_funnel: horizontal edge exceeds finite binary64".into())
                    })?;
                    (x_left, x_right, x_left, x_right)
                }
                StageFunnelEncoding::Area => {
                    let f0 = exact_ratio(&before, stage_total)?;
                    let f1 = exact_ratio(&after, stage_total)?;
                    let tl = (f0 - 0.5) * stage_geom.top_width;
                    let tr = (f1 - 0.5) * stage_geom.top_width;
                    let bl = (f0 - 0.5) * stage_geom.bottom_width;
                    let br = (f1 - 0.5) * stage_geom.bottom_width;
                    (tl, tr, bl, br)
                }
            }
        };

        records.push(RecordGeometry {
            top_left,
            top_right,
            bottom_left,
            bottom_right,
            top_width: (top_right - top_left).max(0.0),
            bottom_width: (bottom_right - bottom_left).max(0.0),
            height: stage_geom.height,
            area_share,
        });
    }

    Ok((stages, records))
}
