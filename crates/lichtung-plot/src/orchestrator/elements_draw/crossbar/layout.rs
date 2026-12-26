//! Slot spacing, dodge placement, and `MarkWidth` resolution for `ElementKind::Crossbar`.

use super::super::{AuthoredLayer, FrameContext, Transform2D};
use super::validate::{entity_label, CrossbarRow};
use crate::coordinates::{AxisScale, Orientation};
use crate::data::source::{collect_source, reserve_source, sort_source_by};
use crate::data::{AxisValues, QuantityValues};
use crate::layout::panel::AxisSide;
use crate::plots::{MarkWidth, Position, PositionKind, PositionOffset, Positions, WidthUnit};
use crate::stats::{Partition, PopulationKeys};
use crate::{Error, NumericValues, Result};

const DEFAULT_SLOT_FRACTION: f64 = 0.8;

#[derive(Clone, Copy)]
pub(super) enum RowPlacement {
    /// Center coordinate and subslot width in data units along the position axis.
    Data {
        center: f64,
        subslot: f64,
        dodged: bool,
    },
    /// Original data center plus screen-space CSS shift and subslot width in CSS px.
    Px {
        center: f64,
        shift_px: f64,
        subslot_px: f64,
        dodged: bool,
    },
}

#[derive(Clone, Copy)]
pub(super) enum WidthSpec {
    Data(f64),
    Px(f64),
}

fn is_categorical_axis(x: &AxisValues) -> bool {
    matches!(x, AxisValues::Category(_) | AxisValues::Keys(_))
}

fn is_temporal_axis(x: &AxisValues) -> bool {
    matches!(
        x,
        AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_)
    )
}

/// Convert an exact nanosecond duration into the temporal axis's display coordinate unit.
pub(super) fn duration_to_display(
    ns: i128,
    x: &AxisValues,
    frame: &FrameContext<'_>,
    is_vertical: bool,
    label: &str,
    role: &str,
) -> Result<f64> {
    if !is_temporal_axis(x) {
        return Err(Error::Data(
            format!("crossbar {label}: duration {role} requires a temporal position axis [role: {role}]")
                .into(),
        ));
    }
    if ns <= 0 {
        return Err(Error::Data(
            format!("crossbar {label}: duration {role} must be positive [role: {role}]").into(),
        ));
    }
    let side = usize::from(!is_vertical);
    let temp = frame.host_temporal[side].ok_or_else(|| {
        Error::Data(
            format!(
                "crossbar {label}: temporal axis metadata unavailable for {role} [role: {role}]"
            )
            .into(),
        )
    })?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "temporal display span scales finite nanoseconds by exact divisor"
    )]
    let value = match temp.kind {
        crate::coordinates::time::TemporalKind::Date => {
            (ns as f64 / 86_400_000_000_000.0) / (temp.divisor as f64)
        }
        crate::coordinates::time::TemporalKind::Instant
        | crate::coordinates::time::TemporalKind::Duration => (ns as f64) / (temp.divisor as f64),
    };
    if !value.is_finite() || value <= 0.0 {
        return Err(Error::Data(
            format!("crossbar {label}: non-finite temporal {role} [role: {role}]").into(),
        ));
    }
    Ok(value)
}

/// Exact minimum positive spacing among distinct values (never merges distinct values).
fn exact_min_positive_spacing(mut values: Vec<f64>) -> Result<Option<f64>> {
    sort_source_by(&mut values, f64::total_cmp)?;
    values.dedup();
    let mut min_diff = f64::INFINITY;
    for pair in values.windows(2) {
        crate::operation::check()?;
        let d = pair[1] - pair[0];
        if d > 0.0 && d < min_diff {
            min_diff = d;
        }
    }
    Ok(min_diff.is_finite().then_some(min_diff))
}

fn compute_base_slot_data(x: &AxisValues, rows: &[CrossbarRow]) -> Result<f64> {
    if is_categorical_axis(x) {
        return Ok(1.0);
    }
    let positions = collect_source(rows.iter().map(|r| Ok(r.pos)))?;
    Ok(exact_min_positive_spacing(positions)?.unwrap_or(1.0))
}

fn compute_base_slot_px(
    rows: &[CrossbarRow],
    eff_tf: &Transform2D,
    frame: &FrameContext<'_>,
    is_vertical: bool,
) -> Result<f64> {
    let mut coords = Vec::new();
    reserve_source(&mut coords, rows.len())?;
    let primary = super::native_projection(eff_tf, frame).map(|p| {
        if is_vertical {
            (p, AxisSide::Bottom, p.x_breaks())
        } else {
            (p, AxisSide::Left, p.y_breaks())
        }
    });
    for r in rows {
        crate::operation::check()?;
        if let Some((proj, axis, gaps)) = primary {
            if !gaps.iter().any(|gap| gap.contains_open(r.pos)) {
                coords.push(proj.try_project_axis(axis, r.pos)?);
            }
            continue;
        }
        let pt = if is_vertical {
            eff_tf.resolve_css((r.pos, r.middle), frame)
        } else {
            eff_tf.resolve_css((r.middle, r.pos), frame)
        };
        if let Some((px, py)) = pt {
            let c = if is_vertical { px } else { py };
            if c.is_finite() {
                coords.push(c);
            }
        }
    }
    let fallback = if is_vertical {
        frame.panel_width * 0.25
    } else {
        frame.panel_height * 0.25
    }
    .max(1.0);
    Ok(exact_min_positive_spacing(coords)?.unwrap_or(fallback))
}

enum DodgeSpan {
    Slot(f64),
    Data(f64),
    Px(f64),
}

fn validate_dodge_step<'a>(
    position: Option<&'a Positions>,
    orientation: Orientation,
    x: &AxisValues,
    frame: &FrameContext<'_>,
) -> Result<Option<(&'a Position, DodgeSpan)>> {
    let Some(pos) = position else {
        return Ok(None);
    };
    let is_vertical = orientation == Orientation::Vertical;
    let pos_side = usize::from(!is_vertical);
    let val_side = 1 - pos_side;
    let mut found: Option<&Position> = None;
    for step in pos.steps() {
        crate::operation::check()?;
        step.validate()?;
        match step.kind() {
            PositionKind::Identity => {}
            PositionKind::Dodge => {
                if found.is_some() {
                    return Err(Error::Data(
                        "crossbar accepts at most one dodge position step".into(),
                    ));
                }
                found = Some(step);
            }
            other => {
                return Err(Error::Data(
                    format!("crossbar does not support {other:?} position adjustment").into(),
                ));
            }
        }
    }
    let Some(step) = found else {
        return Ok(None);
    };
    let offsets = step.offsets();
    if offsets[val_side].is_some() {
        let axis_name = if val_side == 0 { "x" } else { "y" };
        return Err(Error::Data(
            format!(
                "crossbar dodge offset on the {axis_name} axis is incompatible with {} orientation",
                orientation.name()
            )
            .into(),
        ));
    }
    let span = match offsets[pos_side] {
        None => DodgeSpan::Slot(DEFAULT_SLOT_FRACTION),
        Some(PositionOffset::Slot(v)) => {
            if !v.is_finite() || v <= 0.0 {
                return Err(Error::Data(
                    format!("crossbar dodge slot width must be positive and finite; got {v}")
                        .into(),
                ));
            }
            DodgeSpan::Slot(v)
        }
        Some(PositionOffset::Data(v)) => {
            if !matches!(x, AxisValues::Numeric(_)) {
                return Err(Error::Data(
                    "crossbar dodge data width requires a numeric position axis".into(),
                ));
            }
            if !v.is_finite() || v <= 0.0 {
                return Err(Error::Data(
                    format!("crossbar dodge data width must be positive and finite; got {v}")
                        .into(),
                ));
            }
            DodgeSpan::Data(v)
        }
        Some(PositionOffset::Duration(d)) => DodgeSpan::Data(duration_to_display(
            d.nanoseconds(),
            x,
            frame,
            is_vertical,
            "position",
            "dodge_width",
        )?),
        Some(PositionOffset::Px(v)) => {
            if !v.is_finite() || v <= 0.0 {
                return Err(Error::Data(
                    format!("crossbar dodge px width must be positive and finite; got {v}").into(),
                ));
            }
            DodgeSpan::Px(v)
        }
    };
    Ok(Some((step, span)))
}

fn assign_dodge_slots(
    step: &Position,
    rows: &[CrossbarRow],
    layer: Option<&AuthoredLayer>,
) -> Result<Vec<(usize, usize)>> {
    let keys = PopulationKeys::from_columns(
        None,
        None,
        layer.and_then(|l| l.group.as_ref()),
        layer.and_then(|l| l.hue.as_ref()),
    );
    let scope = step.dodge_scope();
    let mut partition =
        Partition::new(&keys, &scope).map_err(|e| e.with_prefix("crossbar dodge by"))?;
    if partition.dimensions().is_empty() {
        return Err(Error::Data(
            "crossbar dodge requires a bound group or hue matching its `by` scope".into(),
        ));
    }
    let mut row_groups = Vec::new();
    reserve_source(&mut row_groups, rows.len())?;
    let mut max_group = 0usize;
    for r in rows {
        crate::operation::check()?;
        let idx = partition.index(&keys.row(r.index)?).map_err(|e| {
            e.with_prefix(&format!("crossbar {} dodge", entity_label(layer, r.index)))
        })?;
        max_group = max_group.max(idx + 1);
        row_groups.push(idx);
    }
    let total_groups = max_group.max(1);
    if !step.is_compact() {
        return collect_source(row_groups.into_iter().map(|g| Ok((g, total_groups))));
    }
    let mut observed: Vec<(u64, usize, usize)> = Vec::new();
    reserve_source(&mut observed, rows.len())?;
    for (ri, r) in rows.iter().enumerate() {
        crate::operation::check()?;
        let bits = if r.pos == 0.0 { 0.0_f64 } else { r.pos }.to_bits();
        observed.push((bits, row_groups[ri], ri));
    }
    sort_source_by(&mut observed, Ord::cmp)?;
    let mut slots = collect_source((0..rows.len()).map(|_| Ok((0usize, 1usize))))?;
    for band in observed.chunk_by(|a, b| a.0 == b.0) {
        let count = band.chunk_by(|a, b| a.1 == b.1).count();
        for (g_idx, grp) in band.chunk_by(|a, b| a.1 == b.1).enumerate() {
            for &(_, _, ri) in grp {
                crate::operation::check()?;
                slots[ri] = (g_idx, count);
            }
        }
    }
    Ok(slots)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "dodge group counts are bounded by row count"
)]
pub(super) fn compute_placements(
    rows: &[CrossbarRow],
    x: &AxisValues,
    orientation: Orientation,
    position: Option<&Positions>,
    layer: Option<&AuthoredLayer>,
    eff_tf: &Transform2D,
    frame: &FrameContext<'_>,
) -> Result<Vec<RowPlacement>> {
    let is_vertical = orientation == Orientation::Vertical;
    // An orthogonal break may hide the middle line. It cannot remove the
    // entity's position from the spacing domain of other boxes.
    let nonlinear = super::native_projection(eff_tf, frame).map_or_else(
        || eff_tf.is_nonlinear_in(frame),
        |p| {
            !matches!(
                if is_vertical {
                    p.x_scale()
                } else {
                    p.y_scale()
                },
                AxisScale::Linear
            )
        },
    );
    let dodge = validate_dodge_step(position, orientation, x, frame)?;
    let Some((step, span)) = dodge else {
        return if nonlinear && !is_categorical_axis(x) {
            let base_px = compute_base_slot_px(rows, eff_tf, frame, is_vertical)?;
            collect_source(rows.iter().map(|r| {
                Ok(RowPlacement::Px {
                    center: r.pos,
                    shift_px: 0.0,
                    subslot_px: base_px,
                    dodged: false,
                })
            }))
        } else {
            let base_data = compute_base_slot_data(x, rows)?;
            collect_source(rows.iter().map(|r| {
                Ok(RowPlacement::Data {
                    center: r.pos,
                    subslot: base_data,
                    dodged: false,
                })
            }))
        };
    };
    let slots = assign_dodge_slots(step, rows, layer)?;
    match span {
        DodgeSpan::Px(span_px) => collect_source(rows.iter().zip(slots).map(|(r, (g, c))| {
            let subslot_px = span_px / (c as f64);
            let shift_px = ((g as f64) - 0.5 * ((c - 1) as f64)) * subslot_px;
            Ok(RowPlacement::Px {
                center: r.pos,
                shift_px,
                subslot_px,
                dodged: true,
            })
        })),
        DodgeSpan::Slot(frac) if nonlinear && !is_categorical_axis(x) => {
            let base_px = compute_base_slot_px(rows, eff_tf, frame, is_vertical)?;
            let span_px = frac * base_px;
            collect_source(rows.iter().zip(slots).map(|(r, (g, c))| {
                let subslot_px = span_px / (c as f64);
                let shift_px = ((g as f64) - 0.5 * ((c - 1) as f64)) * subslot_px;
                Ok(RowPlacement::Px {
                    center: r.pos,
                    shift_px,
                    subslot_px,
                    dodged: true,
                })
            }))
        }
        DodgeSpan::Slot(frac) => {
            let base_data = compute_base_slot_data(x, rows)?;
            let span_data = frac * base_data;
            collect_source(rows.iter().zip(slots).map(|(r, (g, c))| {
                let subslot = span_data / (c as f64);
                let offset = ((g as f64) - 0.5 * ((c - 1) as f64)) * subslot;
                Ok(RowPlacement::Data {
                    center: r.pos + offset,
                    subslot,
                    dodged: true,
                })
            }))
        }
        DodgeSpan::Data(span_data) => collect_source(rows.iter().zip(slots).map(|(r, (g, c))| {
            let subslot = span_data / (c as f64);
            let offset = ((g as f64) - 0.5 * ((c - 1) as f64)) * subslot;
            Ok(RowPlacement::Data {
                center: r.pos + offset,
                subslot,
                dodged: true,
            })
        })),
    }
}

fn raw_width_at(
    mw: &MarkWidth,
    row: usize,
    label: &str,
) -> Result<(f64, Option<i128>, Option<crate::units::Unit>)> {
    let unit = mw.get_unit();
    match mw.get_value() {
        QuantityValues::Scalar(v) => match (unit, v) {
            (WidthUnit::Duration, crate::coordinates::AxisValue::Duration(d)) => {
                Ok((0.0, Some(d.nanoseconds()), None))
            }
            (_, crate::coordinates::AxisValue::Numeric(n)) => {
                if !n.is_finite() || *n <= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: body_width must be positive and finite [role: body_width]"
                        )
                        .into(),
                    ));
                }
                Ok((*n, None, None))
            }
            _ => Err(Error::Data(
                format!(
                    "crossbar {label}: incompatible scalar value for {} body_width [role: body_width]",
                    unit.name()
                )
                .into(),
            )),
        },
        QuantityValues::Vector(vec) => match (unit, vec) {
            (WidthUnit::Duration, AxisValues::Duration(dv)) => {
                let d = dv.get(row).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("crossbar {label}: missing duration body_width [role: body_width]")
                            .into(),
                    )
                })?;
                Ok((0.0, Some(d.nanoseconds()), None))
            }
            (_, AxisValues::Numeric(nv)) => {
                let n = nv.get(row).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("crossbar {label}: missing body_width [role: body_width]").into(),
                    )
                })?;
                if !n.is_finite() || n <= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: body_width must be positive and finite [role: body_width]"
                        )
                        .into(),
                    ));
                }
                Ok((n, None, nv.get_unit().cloned()))
            }
            _ => Err(Error::Data(
                format!(
                    "crossbar {label}: incompatible vector type for {} body_width [role: body_width]",
                    unit.name()
                )
                .into(),
            )),
        },
        _ => Err(Error::Data(
            format!("crossbar {label}: unsupported body_width value shape [role: body_width]")
                .into(),
        )),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "row width resolution handles slot, data, duration, and px units with dodge capacity checks"
)]
pub(super) fn resolve_row_width(
    mw: Option<&MarkWidth>,
    x: &AxisValues,
    row: usize,
    placement: RowPlacement,
    frame: &FrameContext<'_>,
    is_vertical: bool,
    label: &str,
) -> Result<WidthSpec> {
    let Some(mw) = mw else {
        return Ok(match placement {
            RowPlacement::Data { subslot, .. } => WidthSpec::Data(DEFAULT_SLOT_FRACTION * subslot),
            RowPlacement::Px { subslot_px, .. } => {
                WidthSpec::Px(DEFAULT_SLOT_FRACTION * subslot_px)
            }
        });
    };
    let (val, dur_ns, val_unit) = raw_width_at(mw, row, label)?;
    let dodged = match placement {
        RowPlacement::Data { dodged, .. } | RowPlacement::Px { dodged, .. } => dodged,
    };
    match mw.get_unit() {
        WidthUnit::Slot => {
            if dodged && val > 1.0 + 1e-9 {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: slot body_width {val} exceeds dodged slot capacity 1.0 [role: body_width]"
                    )
                    .into(),
                ));
            }
            Ok(match placement {
                RowPlacement::Data { subslot, .. } => WidthSpec::Data(val * subslot),
                RowPlacement::Px { subslot_px, .. } => WidthSpec::Px(val * subslot_px),
            })
        }
        WidthUnit::Data => {
            if !matches!(x, AxisValues::Numeric(_)) {
                return Err(Error::Data(
                    format!(
                        "crossbar {label}: data body_width requires a numeric position axis [role: body_width]"
                    )
                    .into(),
                ));
            }
            let w = if let (Some(from), Some(to)) = (
                val_unit.as_ref().or_else(|| mw.get_physical_unit()),
                x.as_numeric().and_then(NumericValues::get_unit),
            ) {
                let from_d = from.difference().map_err(|e| {
                    e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                })?;
                let to_d = to.difference().map_err(|e| {
                    e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                })?;
                from_d
                    .converter_in(&to_d, None)
                    .map_err(|e| {
                        e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                    })?
                    .convert(val)
                    .map_err(|e| {
                        e.with_prefix(&format!("crossbar {label} body_width [role: body_width]"))
                    })?
            } else {
                val
            };
            if let RowPlacement::Data {
                subslot,
                dodged: true,
                ..
            } = placement
            {
                if w > subslot + 1e-9 * subslot.abs() {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: data body_width {w} exceeds dodged slot width {subslot} [role: body_width]"
                        )
                        .into(),
                    ));
                }
            }
            Ok(WidthSpec::Data(w))
        }
        WidthUnit::Duration => {
            let ns = dur_ns.ok_or_else(|| {
                Error::Data(
                    format!("crossbar {label}: duration body_width requires a duration value [role: body_width]")
                        .into(),
                )
            })?;
            let w = duration_to_display(ns, x, frame, is_vertical, label, "body_width")?;
            if let RowPlacement::Data {
                subslot,
                dodged: true,
                ..
            } = placement
            {
                if w > subslot + 1e-9 * subslot.abs() {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: duration body_width exceeds dodged slot width [role: body_width]"
                        )
                        .into(),
                    ));
                }
            }
            Ok(WidthSpec::Data(w))
        }
        WidthUnit::Px => {
            if let RowPlacement::Px {
                subslot_px,
                dodged: true,
                ..
            } = placement
            {
                if val > subslot_px + 0.5 {
                    return Err(Error::Data(
                        format!(
                            "crossbar {label}: px body_width {val} exceeds dodged slot pixel width {subslot_px:.2} [role: body_width]"
                        )
                        .into(),
                    ));
                }
            }
            Ok(WidthSpec::Px(val))
        }
    }
}
