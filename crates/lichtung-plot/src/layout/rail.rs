//! Parent-owned track allocation for Plot-attached local Element rails.

use crate::canvas::element_panel::{PlotRailSet, PreparedPlotRail};
use crate::coordinates::AxisSide;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{AddressRole, ComponentAddress, FitKind};
use crate::layout::PixelRect;
use crate::text::TextRequestContext;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RailEnvelope {
    pub(crate) left_right_hard_w: f64,
    pub(crate) left_right_pref_w: f64,
    pub(crate) top_bottom_hard_h: f64,
    pub(crate) top_bottom_pref_h: f64,
    pub(crate) left_right_hard_h: f64,
    pub(crate) left_right_pref_h: f64,
    pub(crate) top_bottom_hard_w: f64,
    pub(crate) top_bottom_pref_w: f64,
}

impl RailEnvelope {
    pub(crate) fn hard(&self, body: (f64, f64)) -> (f64, f64) {
        (
            self.left_right_hard_w + body.0.max(self.top_bottom_hard_w),
            self.top_bottom_hard_h + body.1.max(self.left_right_hard_h),
        )
    }

    pub(crate) fn preferred(&self, body: (f64, f64)) -> (f64, f64) {
        (
            self.left_right_pref_w + body.0.max(self.top_bottom_pref_w),
            self.top_bottom_pref_h + body.1.max(self.left_right_pref_h),
        )
    }
}

fn requirement(rail: &PreparedPlotRail) -> ((f64, f64), (f64, f64)) {
    rail.intrinsic
        .hard_and_preferred()
        .unwrap_or(((0.0, 0.0), (0.0, 0.0)))
}

pub(crate) fn envelope(set: Option<&PlotRailSet>) -> RailEnvelope {
    let mut out = RailEnvelope::default();
    let Some(set) = set else { return out };
    for rail in &set.rails {
        let (hard, mut pref) = requirement(rail);
        pref.0 = pref.0.max(hard.0);
        pref.1 = pref.1.max(hard.1);
        if rail.side.is_horizontal() {
            out.top_bottom_hard_h += hard.1 + rail.gap;
            out.top_bottom_pref_h += pref.1 + rail.gap;
            out.top_bottom_hard_w = out.top_bottom_hard_w.max(hard.0);
            out.top_bottom_pref_w = out.top_bottom_pref_w.max(pref.0);
        } else {
            out.left_right_hard_w += hard.0 + rail.gap;
            out.left_right_pref_w += pref.0 + rail.gap;
            out.left_right_hard_h = out.left_right_hard_h.max(hard.1);
            out.left_right_pref_h = out.left_right_pref_h.max(pref.1);
        }
    }
    out
}

pub(crate) fn envelope_for_width(
    set: Option<&PlotRailSet>,
    total_width: f64,
    minimum_content_width: f64,
    request: &TextRequestContext<'_, '_>,
    plot_address: &ComponentAddress,
) -> Result<FitOutcome<(RailEnvelope, f64)>> {
    let Some(set) = set else {
        return Ok(FitOutcome::Measured((RailEnvelope::default(), total_width)));
    };
    let horizontal = match fit_horizontal(Some(set), total_width, minimum_content_width)? {
        FitOutcome::Measured(fit) => fit,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };
    let content_width = (total_width - horizontal.total).max(0.0);
    let mut lr_pos = 0usize;
    let mut out = RailEnvelope::default();
    for (index, rail) in set.rails.iter().enumerate() {
        let (hard, mut pref) = requirement(rail);
        pref.0 = pref.0.max(hard.0);
        pref.1 = pref.1.max(hard.1);
        let width = if rail.side.is_horizontal() {
            content_width
        } else {
            let width = horizontal.widths.get(lr_pos).copied().unwrap_or(pref.0);
            lr_pos += 1;
            width
        };
        if rail.intrinsic.width_dependent() {
            let address = rail_address(plot_address, index)?;
            let scope = FitScope::new(&address, 0);
            let measured = match rail.intrinsic.natural_height(width, &scope, request)? {
                FitOutcome::Measured(height) => height,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            pref.1 = measured.max(hard.1);
        }
        if rail.side.is_horizontal() {
            out.top_bottom_hard_h += hard.1 + rail.gap;
            out.top_bottom_pref_h += pref.1 + rail.gap;
            out.top_bottom_hard_w = out.top_bottom_hard_w.max(hard.0);
            out.top_bottom_pref_w = out.top_bottom_pref_w.max(pref.0);
        } else {
            out.left_right_hard_w += hard.0 + rail.gap;
            out.left_right_pref_w += pref.0 + rail.gap;
            out.left_right_hard_h = out.left_right_hard_h.max(hard.1);
            out.left_right_pref_h = out.left_right_pref_h.max(pref.1);
        }
    }
    Ok(FitOutcome::Measured((out, content_width)))
}

pub(crate) fn envelope_at_width(
    set: Option<&PlotRailSet>,
    content_width: f64,
    request: &TextRequestContext<'_, '_>,
    plot_address: &ComponentAddress,
) -> Result<FitOutcome<RailEnvelope>> {
    let Some(set) = set else {
        return Ok(FitOutcome::Measured(RailEnvelope::default()));
    };
    let mut out = RailEnvelope::default();
    for (index, rail) in set.rails.iter().enumerate() {
        let (hard, mut pref) = requirement(rail);
        pref.0 = pref.0.max(hard.0);
        pref.1 = pref.1.max(hard.1);
        if rail.intrinsic.width_dependent() {
            let width = if rail.side.is_horizontal() {
                content_width
            } else {
                pref.0
            };
            let address = rail_address(plot_address, index)?;
            let scope = FitScope::new(&address, 0);
            let measured = match rail.intrinsic.natural_height(width, &scope, request)? {
                FitOutcome::Measured(height) => height,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            pref.1 = measured.max(hard.1);
        }
        if rail.side.is_horizontal() {
            out.top_bottom_hard_h += hard.1 + rail.gap;
            out.top_bottom_pref_h += pref.1 + rail.gap;
            out.top_bottom_hard_w = out.top_bottom_hard_w.max(hard.0);
            out.top_bottom_pref_w = out.top_bottom_pref_w.max(pref.0);
        } else {
            out.left_right_hard_w += hard.0 + rail.gap;
            out.left_right_pref_w += pref.0 + rail.gap;
            out.left_right_hard_h = out.left_right_hard_h.max(hard.1);
            out.left_right_pref_h = out.left_right_pref_h.max(pref.1);
        }
    }
    Ok(FitOutcome::Measured(out))
}

#[derive(Clone, Copy)]
pub(crate) struct RailTrack {
    pub(crate) index: usize,
    pub(crate) side: AxisSide,
    pub(crate) gap: f64,
    pub(crate) track: PixelRect,
}

pub(crate) struct RailSplit {
    pub(crate) content: PixelRect,
    pub(crate) tracks: Vec<RailTrack>,
}

fn rail_address(plot: &ComponentAddress, index: usize) -> Result<ComponentAddress> {
    plot.child(
        AddressRole::ComponentRail,
        u32::try_from(index)
            .map_err(|_| Error::Render("component rail address overflowed".into()))?,
    )
}

fn shrink(hard: &[f64], desired: &[f64], capacity: f64) -> Vec<f64> {
    let hard_sum: f64 = hard.iter().sum();
    let desired_sum: f64 = desired.iter().sum();
    if capacity >= desired_sum {
        return desired.to_vec();
    }
    let capacity = capacity.max(0.0);
    if capacity < hard_sum {
        if hard_sum <= 0.0 || capacity <= 0.0 {
            return vec![0.0; hard.len()];
        }
        return hard
            .iter()
            .map(|&value| capacity * value / hard_sum)
            .collect();
    }
    let mut out = hard.to_vec();
    let remaining = capacity - hard_sum;
    let flex: Vec<f64> = desired
        .iter()
        .zip(hard)
        .map(|(d, h)| (d - h).max(0.0))
        .collect();
    let flex_sum: f64 = flex.iter().sum();
    if remaining <= 0.0 || flex_sum <= 0.0 {
        return out;
    }
    for ((value, &flex), &high) in out.iter_mut().zip(&flex).zip(desired) {
        *value = (*value + remaining * flex / flex_sum).min(high);
    }
    out
}

pub(crate) struct HorizontalRailFit {
    pub(crate) total: f64,
    pub(crate) widths: Vec<f64>,
}

pub(crate) fn fit_horizontal(
    set: Option<&PlotRailSet>,
    available_width: f64,
    minimum_content: f64,
) -> Result<FitOutcome<HorizontalRailFit>> {
    let Some(set) = set else {
        return Ok(FitOutcome::Measured(HorizontalRailFit {
            total: 0.0,
            widths: Vec::new(),
        }));
    };
    let mut indices = Vec::new();
    fit::reserve(
        &mut indices,
        set.rails.len(),
        "Plot rail horizontal indices",
    )?;
    for (index, rail) in set.rails.iter().enumerate() {
        if !rail.side.is_horizontal() {
            indices.push(index);
        }
    }
    let hard = crate::data::source::collect_source(
        indices
            .iter()
            .map(|&index| Ok(requirement(&set.rails[index]).0 .0)),
    )?;
    let preferred = crate::data::source::collect_source(indices.iter().map(|&index| {
        let (hard, pref) = requirement(&set.rails[index]);
        Ok(pref.0.max(hard.0))
    }))?;
    let gaps: f64 = indices.iter().map(|&index| set.rails[index].gap).sum();
    let pref_sum: f64 = preferred.iter().sum();
    let capacity = available_width - minimum_content - gaps;
    let widths = shrink(&hard, &preferred, capacity.min(pref_sum));
    let total: f64 = widths.iter().sum::<f64>() + gaps;
    Ok(FitOutcome::Measured(HorizontalRailFit { total, widths }))
}

#[expect(
    clippy::too_many_lines,
    reason = "one deterministic parent allocation resolves four side tracks, responsive rail heights, gaps and declaration order"
)]
pub(crate) fn allocate_tracks(
    outer: PixelRect,
    rails: &PlotRailSet,
    minimum_content: (f64, f64),
    request: &TextRequestContext<'_, '_>,
    plot_address: &ComponentAddress,
) -> Result<FitOutcome<RailSplit>> {
    let mut lr_indices = Vec::new();
    let mut tb_indices = Vec::new();
    fit::reserve(
        &mut lr_indices,
        rails.rails.len(),
        "Plot rail left/right indices",
    )?;
    fit::reserve(
        &mut tb_indices,
        rails.rails.len(),
        "Plot rail top/bottom indices",
    )?;
    for (index, rail) in rails.rails.iter().enumerate() {
        if rail.side.is_horizontal() {
            tb_indices.push(index);
        } else {
            lr_indices.push(index);
        }
    }
    let lr_hard = crate::data::source::collect_source(
        lr_indices
            .iter()
            .map(|&index| Ok(requirement(&rails.rails[index]).0 .0)),
    )?;
    let lr_pref = crate::data::source::collect_source(lr_indices.iter().map(|&index| {
        let (hard, pref) = requirement(&rails.rails[index]);
        Ok(pref.0.max(hard.0))
    }))?;
    let lr_gaps: f64 = lr_indices.iter().map(|&index| rails.rails[index].gap).sum();
    let lr_pref_sum: f64 = lr_pref.iter().sum();
    let available_lr = outer.width() - minimum_content.0 - lr_gaps;
    let widths = shrink(&lr_hard, &lr_pref, available_lr.max(0.0).min(lr_pref_sum));
    let lr_allocated_w: f64 = widths.iter().sum();
    let available_content_width = outer.width() - lr_allocated_w - lr_gaps;
    if available_content_width <= 0.0 {
        let address = rail_address(plot_address, lr_indices.first().copied().unwrap_or(0))?;
        return Ok(FitOutcome::Miss(FitScope::new(&address, 0).failure(
            FitKind::TrackOrResidual,
            "Plot component rails leave no plot content width",
        )));
    }

    let mut tb_hard = Vec::new();
    let mut tb_desired = Vec::new();
    fit::reserve(
        &mut tb_hard,
        tb_indices.len(),
        "Plot rail top/bottom hard heights",
    )?;
    fit::reserve(
        &mut tb_desired,
        tb_indices.len(),
        "Plot rail top/bottom preferred heights",
    )?;
    for &index in &tb_indices {
        let rail = &rails.rails[index];
        let (hard, pref) = requirement(rail);
        let hard_h = hard.1;
        let desired_h = if rail.intrinsic.width_dependent() {
            let address = rail_address(plot_address, index)?;
            let scope = FitScope::new(&address, 0);
            let measured =
                match rail
                    .intrinsic
                    .natural_height(available_content_width, &scope, request)?
                {
                    FitOutcome::Measured(height) => height,
                    FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                };
            measured.max(hard_h)
        } else {
            pref.1.max(hard_h)
        };
        tb_hard.push(hard_h);
        tb_desired.push(desired_h);
    }
    let tb_gaps: f64 = tb_indices.iter().map(|&index| rails.rails[index].gap).sum();
    let tb_desired_sum: f64 = tb_desired.iter().sum();
    let available_tb = outer.height() - minimum_content.1 - tb_gaps;
    let heights = shrink(
        &tb_hard,
        &tb_desired,
        available_tb.max(0.0).min(tb_desired_sum),
    );

    let mut left_total = 0.0;
    let mut right_total = 0.0;
    for (pos, &index) in lr_indices.iter().enumerate() {
        let total = widths[pos] + rails.rails[index].gap;
        match rails.rails[index].side {
            AxisSide::Left => left_total += total,
            AxisSide::Right => right_total += total,
            _ => unreachable!(),
        }
    }
    let mut bottom_total = 0.0;
    let mut top_total = 0.0;
    for (pos, &index) in tb_indices.iter().enumerate() {
        let total = heights[pos] + rails.rails[index].gap;
        match rails.rails[index].side {
            AxisSide::Bottom => bottom_total += total,
            AxisSide::Top => top_total += total,
            _ => unreachable!(),
        }
    }
    let content = PixelRect::new(
        outer.x0 + left_total,
        outer.x1 - right_total,
        outer.y0 + bottom_total,
        outer.y1 - top_total,
    );
    if content.width() <= 0.0 || content.height() <= 0.0 {
        let address = rail_address(plot_address, 0)?;
        return Ok(FitOutcome::Miss(FitScope::new(&address, 0).failure(
            FitKind::TrackOrResidual,
            "Plot component rails leave no positive content cell",
        )));
    }

    let mut tracks = Vec::new();
    fit::reserve(&mut tracks, rails.rails.len(), "Plot rail tracks")?;
    tracks.resize_with(rails.rails.len(), || RailTrack {
        index: 0,
        side: AxisSide::Right,
        gap: 0.0,
        track: PixelRect::new(0.0, 0.0, 0.0, 0.0),
    });
    let mut left_cursor = content.x0;
    let mut right_cursor = content.x1;
    let mut bottom_cursor = content.y0;
    let mut top_cursor = content.y1;
    let mut lr_pos = 0usize;
    let mut tb_pos = 0usize;
    for (index, rail) in rails.rails.iter().enumerate() {
        let track = match rail.side {
            AxisSide::Left => {
                let w = widths[lr_pos];
                lr_pos += 1;
                left_cursor -= rail.gap;
                let x1 = left_cursor;
                let x0 = x1 - w;
                left_cursor = x0;
                PixelRect::new(x0, x1, content.y0, content.y1)
            }
            AxisSide::Right => {
                let w = widths[lr_pos];
                lr_pos += 1;
                right_cursor += rail.gap;
                let x0 = right_cursor;
                let x1 = x0 + w;
                right_cursor = x1;
                PixelRect::new(x0, x1, content.y0, content.y1)
            }
            AxisSide::Bottom => {
                let h = heights[tb_pos];
                tb_pos += 1;
                bottom_cursor -= rail.gap;
                let y1 = bottom_cursor;
                let y0 = y1 - h;
                bottom_cursor = y0;
                PixelRect::new(content.x0, content.x1, y0, y1)
            }
            AxisSide::Top => {
                let h = heights[tb_pos];
                tb_pos += 1;
                top_cursor += rail.gap;
                let y0 = top_cursor;
                let y1 = y0 + h;
                top_cursor = y1;
                PixelRect::new(content.x0, content.x1, y0, y1)
            }
        };
        tracks[index] = RailTrack {
            index,
            side: rail.side,
            gap: rail.gap,
            track,
        };
    }
    Ok(FitOutcome::Measured(RailSplit { content, tracks }))
}
