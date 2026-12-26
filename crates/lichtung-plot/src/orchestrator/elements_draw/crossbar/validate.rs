//! Row extraction and strict validation for `ElementKind::Crossbar`.

use super::super::{axis_coord, AuthoredLayer, FrameContext};
use crate::coordinates::Orientation;
use crate::data::source::reserve_source;
use crate::data::AxisValues;
use crate::elements::CrossbarSpec;
use crate::{Error, NumericValues, Result};

pub(super) struct CrossbarColumns<'a> {
    pub(super) x: &'a AxisValues,
    pub(super) lower: &'a NumericValues,
    pub(super) middle: &'a NumericValues,
    pub(super) upper: &'a NumericValues,
    pub(super) notch_lower: Option<&'a NumericValues>,
    pub(super) notch_upper: Option<&'a NumericValues>,
}

pub(super) struct CrossbarRow {
    pub(super) index: usize,
    pub(super) pos: f64,
    pub(super) lower: f64,
    pub(super) middle: f64,
    pub(super) upper: f64,
    pub(super) notch: Option<(f64, f64)>,
}

pub(super) fn entity_label(layer: Option<&AuthoredLayer>, row: usize) -> String {
    if let Some(id) = layer
        .and_then(|l| l.source_rows.as_ref())
        .and_then(|sr| sr.get(row))
    {
        format!("entity {id} (row {row})")
    } else {
        format!("row {row}")
    }
}

pub(super) fn resolve_columns<'a>(
    spec: &'a CrossbarSpec,
    layer: Option<&'a AuthoredLayer>,
) -> Result<CrossbarColumns<'a>> {
    if spec.has_inline_data() {
        spec.validate_inline_lengths()?;
        return Ok(CrossbarColumns {
            x: spec.x.as_ref().expect("inline x"),
            lower: spec.lower.as_ref().expect("inline lower"),
            middle: spec.middle.as_ref().expect("inline middle"),
            upper: spec.upper.as_ref().expect("inline upper"),
            notch_lower: spec.notch_lower.as_ref(),
            notch_upper: spec.notch_upper.as_ref(),
        });
    }
    let l = layer.ok_or_else(|| {
        Error::Data(
            "crossbar template requires an owning Layer with bound x, lower, middle, upper".into(),
        )
    })?;
    let x =
        l.x.as_ref()
            .ok_or_else(|| Error::Data("crossbar missing required role `x`".into()))?;
    let lower = l
        .lower
        .as_ref()
        .ok_or_else(|| Error::Data("crossbar missing required role `lower`".into()))?;
    let middle = l
        .middle
        .as_ref()
        .ok_or_else(|| Error::Data("crossbar missing required role `middle`".into()))?;
    let upper = l
        .upper
        .as_ref()
        .ok_or_else(|| Error::Data("crossbar missing required role `upper`".into()))?;
    if l.notch_lower.is_some() != l.notch_upper.is_some() {
        let missing = if l.notch_lower.is_none() {
            "notch_lower"
        } else {
            "notch_upper"
        };
        return Err(Error::Data(
            format!(
                "crossbar notches require both notch_lower and notch_upper (missing role `{missing}`)"
            )
            .into(),
        ));
    }
    Ok(CrossbarColumns {
        x,
        lower,
        middle,
        upper,
        notch_lower: l.notch_lower.as_ref(),
        notch_upper: l.notch_upper.as_ref(),
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive per-AxisValues variant extraction preserving non-finite diagnostics"
)]
fn resolve_x_at(
    x: &AxisValues,
    row: usize,
    frame: &FrameContext<'_>,
    is_vertical: bool,
    label: &str,
) -> Result<Option<f64>> {
    let side = usize::from(!is_vertical);
    match x {
        AxisValues::Numeric(nv) => match nv.get(row).flatten() {
            None => Ok(None),
            Some(v) if !v.is_finite() => Err(Error::Data(
                format!("crossbar {label}: non-finite value {v} for role `x`").into(),
            )),
            Some(v) => Ok(Some(v)),
        },
        AxisValues::Date(dv) => {
            let Some(d) = dv.get(row).flatten() else {
                return Ok(None);
            };
            let temp = frame.host_temporal[side].ok_or_else(|| {
                Error::Data(format!("crossbar {label}: date role `x` requires a date axis").into())
            })?;
            if temp.kind != crate::coordinates::time::TemporalKind::Date {
                return Err(Error::Data(
                    format!("crossbar {label}: date role `x` incompatible with axis kind").into(),
                ));
            }
            let v = temp
                .to_display(i128::from(d.days_since_epoch()))
                .map_err(|e| e.with_prefix(&format!("crossbar {label} role `x`")))?;
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("crossbar {label}: non-finite projected date for role `x`").into(),
                ));
            }
            Ok(Some(v))
        }
        AxisValues::Instant(tv) => {
            let Some(t) = tv.get(row).flatten() else {
                return Ok(None);
            };
            let temp = frame.host_temporal[side].ok_or_else(|| {
                Error::Data(
                    format!("crossbar {label}: instant role `x` requires an instant axis").into(),
                )
            })?;
            if temp.kind != crate::coordinates::time::TemporalKind::Instant {
                return Err(Error::Data(
                    format!("crossbar {label}: instant role `x` incompatible with axis kind")
                        .into(),
                ));
            }
            let v = temp
                .to_display(t.unix_ns())
                .map_err(|e| e.with_prefix(&format!("crossbar {label} role `x`")))?;
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("crossbar {label}: non-finite projected instant for role `x`").into(),
                ));
            }
            Ok(Some(v))
        }
        AxisValues::Duration(duv) => {
            let Some(d) = duv.get(row).flatten() else {
                return Ok(None);
            };
            let temp = frame.host_temporal[side].ok_or_else(|| {
                Error::Data(
                    format!("crossbar {label}: duration role `x` requires a duration axis").into(),
                )
            })?;
            if temp.kind != crate::coordinates::time::TemporalKind::Duration {
                return Err(Error::Data(
                    format!("crossbar {label}: duration role `x` incompatible with axis kind")
                        .into(),
                ));
            }
            let v = temp
                .to_display(d.nanoseconds())
                .map_err(|e| e.with_prefix(&format!("crossbar {label} role `x`")))?;
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("crossbar {label}: non-finite projected duration for role `x`").into(),
                ));
            }
            Ok(Some(v))
        }
        AxisValues::Category(cat) => {
            if cat.key_values().key_at(row).is_none() {
                return Ok(None);
            }
            let v = axis_coord(x, row, frame, is_vertical).ok_or_else(|| {
                Error::Data(
                    format!("crossbar {label}: category role `x` not mapped on axis").into(),
                )
            })?;
            Ok(Some(v))
        }
        AxisValues::Keys(keys) => {
            if keys.get(row).flatten().is_none() {
                return Ok(None);
            }
            let v = axis_coord(x, row, frame, is_vertical).ok_or_else(|| {
                Error::Data(format!("crossbar {label}: key role `x` not mapped on axis").into())
            })?;
            Ok(Some(v))
        }
    }
}

fn validate_notch_row(
    cols: &CrossbarColumns<'_>,
    row: usize,
    notches_enabled: bool,
    label: &str,
) -> Result<Option<(f64, f64)>> {
    if !notches_enabled {
        return Ok(None);
    }
    let (Some(nlo_col), Some(nhi_col)) = (cols.notch_lower, cols.notch_upper) else {
        return Ok(None);
    };
    match (nlo_col.get(row).flatten(), nhi_col.get(row).flatten()) {
        (None, None) => Ok(None),
        (Some(_), None) => Err(Error::Data(
            format!(
                "crossbar {label}: notch_lower supplied without notch_upper [role: notch_upper]"
            )
            .into(),
        )),
        (None, Some(_)) => Err(Error::Data(
            format!(
                "crossbar {label}: notch_upper supplied without notch_lower [role: notch_lower]"
            )
            .into(),
        )),
        (Some(a), Some(b)) => {
            if !a.is_finite() || !b.is_finite() {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: non-finite notch bounds [roles: notch_lower, notch_upper]"
                    )
                    .into(),
                ));
            }
            if a > b {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: notch_lower ({a}) exceeds notch_upper ({b}) [roles: notch_lower, notch_upper]"
                    )
                    .into(),
                ));
            }
            Ok(Some((a, b)))
        }
    }
}

pub(super) fn collect_rows(
    spec: &CrossbarSpec,
    cols: &CrossbarColumns<'_>,
    layer: Option<&AuthoredLayer>,
    row_mask: Option<&[bool]>,
    frame: &FrameContext<'_>,
) -> Result<Vec<CrossbarRow>> {
    let is_vertical = spec.orientation == Orientation::Vertical;
    let n = cols.x.len();
    let mut rows = Vec::new();
    reserve_source(&mut rows, n)?;
    for i in 0..n {
        crate::operation::check()?;
        if row_mask.is_some_and(|m| !m.get(i).copied().unwrap_or(false)) {
            continue;
        }
        let label = entity_label(layer, i);
        let pos = resolve_x_at(cols.x, i, frame, is_vertical, &label)?;
        let lo = cols.lower.get(i).flatten();
        let mid = cols.middle.get(i).flatten();
        let hi = cols.upper.get(i).flatten();
        if pos.is_none() && lo.is_none() && mid.is_none() && hi.is_none() {
            continue;
        }
        let Some(pos) = pos else {
            return Err(Error::Data(
                format!("crossbar {label}: missing value for role `x`").into(),
            ));
        };
        let lo = lo.ok_or_else(|| {
            Error::Data(format!("crossbar {label}: missing value for role `lower`").into())
        })?;
        let mid = mid.ok_or_else(|| {
            Error::Data(format!("crossbar {label}: missing value for role `middle`").into())
        })?;
        let hi = hi.ok_or_else(|| {
            Error::Data(format!("crossbar {label}: missing value for role `upper`").into())
        })?;
        for (role, v) in [("lower", lo), ("middle", mid), ("upper", hi)] {
            if !v.is_finite() {
                return Err(Error::Data(
                    format!("crossbar {label}: non-finite value {v} for role `{role}`").into(),
                ));
            }
        }
        if lo > hi {
            return Err(Error::Data(
                format!(
                    "crossbar {label}: lower ({lo}) exceeds upper ({hi}) [roles: lower, upper]"
                )
                .into(),
            ));
        }
        if mid < lo || mid > hi {
            return Err(Error::Data(
                format!(
                    "crossbar {label}: middle ({mid}) is outside [lower={lo}, upper={hi}] [roles: middle, lower, upper]"
                )
                .into(),
            ));
        }
        let notch = validate_notch_row(cols, i, spec.notches_enabled, &label)?;
        rows.push(CrossbarRow {
            index: i,
            pos,
            lower: lo,
            middle: mid,
            upper: hi,
            notch,
        });
    }
    Ok(rows)
}
