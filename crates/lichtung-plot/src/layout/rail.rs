//! Parent-owned track allocation for Plot component rails.

use crate::canvas::plot_rail::PlotRailSet;
use crate::coordinates::AxisSide;
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{
    AddressRole, ComponentAddress, FeedbackRound, FitKind, LayoutScalar, SpatialRounding,
};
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

#[derive(Clone, Copy)]
struct RailReq {
    hard_w: i64,
    hard_h: i64,
    pref_w: i64,
    pref_h: i64,
    gap: i64,
}

#[expect(
    clippy::cast_precision_loss,
    reason = "rail lengths are checked i64 layout quanta converted back to bounded CSS pixels"
)]
fn css(quanta: i64) -> f64 {
    quanta as f64 / 1024.0
}

fn checked_add(a: i64, b: i64, label: &str) -> Result<i64> {
    i64::try_from(i128::from(a) + i128::from(b))
        .map_err(|_| Error::Render(format!("component rail {label} overflowed").into()))
}

fn checked_sub(a: i64, b: i64, label: &str) -> Result<i64> {
    i64::try_from(i128::from(a) - i128::from(b))
        .map_err(|_| Error::Render(format!("component rail {label} overflowed").into()))
}

fn required_quanta(value: f64, label: &str) -> Result<i64> {
    if !value.is_finite() || value < 0.0 {
        return Err(Error::Render(
            format!("component rail {label} must be finite and nonnegative").into(),
        ));
    }
    let quanta = LayoutScalar::from_css_pixels(value, SpatialRounding::Ceil)?.quanta();
    if quanta < 0 {
        return Err(Error::Render(
            format!("component rail {label} must be nonnegative").into(),
        ));
    }
    Ok(quanta)
}

fn nearest_quanta(value: f64, label: &str) -> Result<i64> {
    if !value.is_finite() || value < 0.0 {
        return Err(Error::Render(
            format!("component rail {label} must be finite and nonnegative").into(),
        ));
    }
    let quanta = LayoutScalar::from_css_pixels(value, SpatialRounding::NearestEven)?.quanta();
    if quanta < 0 {
        return Err(Error::Render(
            format!("component rail {label} must be nonnegative").into(),
        ));
    }
    Ok(quanta)
}

fn coordinate_quanta(value: f64, label: &str) -> Result<i64> {
    if !value.is_finite() {
        return Err(Error::Render(
            format!("component rail {label} must be finite").into(),
        ));
    }
    Ok(LayoutScalar::from_css_pixels(value, SpatialRounding::NearestEven)?.quanta())
}

fn rail_address(plot: &ComponentAddress, index: usize) -> Result<ComponentAddress> {
    plot.child(
        AddressRole::ComponentRail,
        u32::try_from(index)
            .map_err(|_| Error::Render("component rail address overflowed".into()))?,
    )
}

fn metrics(set: &PlotRailSet, round: Option<&FeedbackRound>) -> Result<Vec<RailReq>> {
    let mut out = Vec::new();
    fit::reserve(&mut out, set.rails.len(), "Plot rail requirements")?;
    for rail in &set.rails {
        crate::operation::check()?;
        let ((hard_w, hard_h), (pref_w, pref_h)) = rail
            .intrinsic
            .hard_and_preferred(round)
            .unwrap_or(((0.0, 0.0), (0.0, 0.0)));
        let hard_w = required_quanta(hard_w, "hard width")?;
        let hard_h = required_quanta(hard_h, "hard height")?;
        let pref_w = nearest_quanta(pref_w, "preferred width")?.max(hard_w);
        let pref_h = nearest_quanta(pref_h, "preferred height")?.max(hard_h);
        let gap = nearest_quanta(rail.gap, "gap")?;
        out.push(RailReq {
            hard_w,
            hard_h,
            pref_w,
            pref_h,
            gap,
        });
    }
    Ok(out)
}

#[derive(Clone, Copy, Default)]
struct EnvelopeQuanta {
    left_right_hard_w: i64,
    left_right_pref_w: i64,
    top_bottom_hard_h: i64,
    top_bottom_pref_h: i64,
    left_right_hard_h: i64,
    left_right_pref_h: i64,
    top_bottom_hard_w: i64,
    top_bottom_pref_w: i64,
}

impl EnvelopeQuanta {
    fn into_envelope(self) -> RailEnvelope {
        RailEnvelope {
            left_right_hard_w: css(self.left_right_hard_w),
            left_right_pref_w: css(self.left_right_pref_w),
            top_bottom_hard_h: css(self.top_bottom_hard_h),
            top_bottom_pref_h: css(self.top_bottom_pref_h),
            left_right_hard_h: css(self.left_right_hard_h),
            left_right_pref_h: css(self.left_right_pref_h),
            top_bottom_hard_w: css(self.top_bottom_hard_w),
            top_bottom_pref_w: css(self.top_bottom_pref_w),
        }
    }
}

struct MeasureContext<'a, 'b, 'c> {
    request: &'a TextRequestContext<'b, 'c>,
    plot_address: &'a ComponentAddress,
    content_width: i64,
    lr_widths: Option<&'a [i64]>,
}

fn build_envelope(
    set: &PlotRailSet,
    requirements: &[RailReq],
    measure: Option<&MeasureContext<'_, '_, '_>>,
) -> Result<FitOutcome<RailEnvelope>> {
    let mut out = EnvelopeQuanta::default();
    for (index, rail) in set.rails.iter().enumerate() {
        crate::operation::check()?;
        let req = requirements[index];
        let mut pref_h = req.pref_h;
        if rail.intrinsic.width_dependent() {
            if let Some(measure) = &measure {
                let width = if rail.side.is_horizontal() {
                    measure.content_width
                } else {
                    measure
                        .lr_widths
                        .and_then(|widths| widths.get(index).copied())
                        .unwrap_or(req.pref_w)
                };
                let address = rail_address(measure.plot_address, rail.index)?;
                let scope = FitScope::new(&address, 0);
                let measured =
                    match rail
                        .intrinsic
                        .natural_height(css(width), &scope, measure.request)?
                    {
                        FitOutcome::Measured(height) => height,
                        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                    };
                pref_h = required_quanta(measured, "measured height")?.max(req.hard_h);
            }
        }
        if rail.side.is_horizontal() {
            out.top_bottom_hard_h = checked_add(
                out.top_bottom_hard_h,
                checked_add(req.hard_h, req.gap, "hard height sum")?,
                "hard height sum",
            )?;
            out.top_bottom_pref_h = checked_add(
                out.top_bottom_pref_h,
                checked_add(pref_h, req.gap, "preferred height sum")?,
                "preferred height sum",
            )?;
            out.top_bottom_hard_w = out.top_bottom_hard_w.max(req.hard_w);
            out.top_bottom_pref_w = out.top_bottom_pref_w.max(req.pref_w);
        } else {
            out.left_right_hard_w = checked_add(
                out.left_right_hard_w,
                checked_add(req.hard_w, req.gap, "hard width sum")?,
                "hard width sum",
            )?;
            out.left_right_pref_w = checked_add(
                out.left_right_pref_w,
                checked_add(req.pref_w, req.gap, "preferred width sum")?,
                "preferred width sum",
            )?;
            out.left_right_hard_h = out.left_right_hard_h.max(req.hard_h);
            out.left_right_pref_h = out.left_right_pref_h.max(pref_h);
        }
    }
    Ok(FitOutcome::Measured(out.into_envelope()))
}

pub(crate) fn envelope(set: Option<&PlotRailSet>) -> Result<RailEnvelope> {
    let Some(set) = set else {
        return Ok(RailEnvelope::default());
    };
    let requirements = metrics(set, None)?;
    match build_envelope(set, &requirements, None)? {
        FitOutcome::Measured(envelope) => Ok(envelope),
        FitOutcome::Miss(failure) => Err(failure.into_error()),
    }
}

pub(crate) fn envelope_at_width(
    set: Option<&PlotRailSet>,
    content_width: f64,
    request: &TextRequestContext<'_, '_>,
    plot_address: &ComponentAddress,
    round: &FeedbackRound,
) -> Result<FitOutcome<RailEnvelope>> {
    let Some(set) = set else {
        return Ok(FitOutcome::Measured(RailEnvelope::default()));
    };
    let requirements = metrics(set, Some(round))?;
    let content_width = nearest_quanta(content_width, "content width")?;
    build_envelope(
        set,
        &requirements,
        Some(&MeasureContext {
            request,
            plot_address,
            content_width,
            lr_widths: None,
        }),
    )
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RailTrack {
    pub(crate) index: usize,
    pub(crate) side: AxisSide,
    pub(crate) gap: f64,
    pub(crate) track: PixelRect,
}

impl RailTrack {
    pub(crate) fn at_content_height_change(self, delta: f64) -> PixelRect {
        let mut track = self.track;
        match self.side {
            AxisSide::Top => {
                track.y0 += delta;
                track.y1 += delta;
            }
            AxisSide::Left | AxisSide::Right => track.y1 += delta,
            AxisSide::Bottom => {}
        }
        track
    }
}

#[derive(Debug)]
pub(crate) struct RailSplit {
    pub(crate) content: PixelRect,
    pub(crate) tracks: Vec<RailTrack>,
}

#[derive(Debug)]
pub(crate) struct PlotRailLayout {
    pub(crate) minimum: (f64, f64),
    pub(crate) split: Option<RailSplit>,
}

#[derive(Debug, Clone)]
pub(crate) enum CachedPlotRailLayout {
    Measured(std::sync::Arc<PlotRailLayout>),
    Miss(crate::layout::fit::FitFailure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlotRailLayoutKey {
    round: usize,
    outer: [u64; 4],
    ranges: Option<[(u64, u64); 2]>,
    gutters: [u64; 4],
}

impl PlotRailLayoutKey {
    pub(crate) fn new(
        round: usize,
        outer: PixelRect,
        ranges: Option<[(f64, f64); 2]>,
        gutters: [f64; 4],
    ) -> Self {
        Self {
            round,
            outer: [
                outer.x0.to_bits(),
                outer.x1.to_bits(),
                outer.y0.to_bits(),
                outer.y1.to_bits(),
            ],
            ranges: ranges
                .map(|ranges| ranges.map(|(lower, upper)| (lower.to_bits(), upper.to_bits()))),
            gutters: gutters.map(f64::to_bits),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct PlotRailLayoutCache {
    entries: std::sync::Mutex<Vec<(PlotRailLayoutKey, std::sync::Arc<CachedPlotRailLayout>)>>,
}

impl PlotRailLayoutCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn resolve(
        &self,
        key: PlotRailLayoutKey,
        build: impl FnOnce() -> std::result::Result<CachedPlotRailLayout, Error>,
    ) -> std::result::Result<std::sync::Arc<CachedPlotRailLayout>, Error> {
        crate::operation::check()?;
        {
            let entries = self.entries.lock().map_err(|_| {
                Error::Render("Plot rail layout cache synchronization failed".into())
            })?;
            if let Some((_, cached)) = entries.iter().find(|(cached, _)| *cached == key) {
                return Ok(std::sync::Arc::clone(cached));
            }
        }
        let outcome = build()?;
        crate::operation::check()?;
        let stored = crate::data::source::source_arc(outcome)?;
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| Error::Render("Plot rail layout cache synchronization failed".into()))?;
        if let Some((_, cached)) = entries.iter().find(|(cached, _)| *cached == key) {
            return Ok(std::sync::Arc::clone(cached));
        }
        entries.retain(|(cached, _)| cached.round == key.round);
        entries.try_reserve(1).map_err(|error| {
            Error::Render(format!("Plot rail layout cache reservation failed: {error}").into())
        })?;
        entries.push((key, std::sync::Arc::clone(&stored)));
        Ok(stored)
    }
}

fn zero_quanta(len: usize, label: &str) -> Result<Vec<i64>> {
    let mut out = Vec::new();
    fit::reserve(&mut out, len, label)?;
    for _ in 0..len {
        crate::operation::check()?;
        out.push(0);
    }
    Ok(out)
}

fn shrink(
    mut hard: Vec<i64>,
    desired: Vec<i64>,
    capacity: i128,
    indices: &[usize],
    set: &PlotRailSet,
    plot_address: &ComponentAddress,
    label: &str,
) -> Result<FitOutcome<Vec<i64>>> {
    let hard_sum: i128 = hard.iter().map(|&value| i128::from(value)).sum();
    let desired_sum: i128 = desired.iter().map(|&value| i128::from(value)).sum();
    if capacity >= desired_sum {
        return Ok(FitOutcome::Measured(desired));
    }
    if capacity < hard_sum {
        let mut remaining = capacity;
        let mut fail = 0usize;
        for (position, &value) in hard.iter().enumerate() {
            crate::operation::check()?;
            if remaining < i128::from(value) {
                fail = position;
                break;
            }
            remaining -= i128::from(value);
        }
        let index = indices.get(fail).map_or(0, |&slot| set.rails[slot].index);
        let address = rail_address(plot_address, index)?;
        let available = capacity.max(0);
        return Ok(FitOutcome::Miss(FitScope::new(&address, 0).failure(
            FitKind::Constraint,
            format!(
                "Plot component rail {index} requires at least {} px {label}, but only {} px are available",
                css(i64::try_from(hard_sum).unwrap_or(i64::MAX)),
                css(i64::try_from(available).unwrap_or(i64::MAX)),
            ),
        )));
    }
    let remaining = capacity - hard_sum;
    let mut flex = Vec::new();
    fit::reserve(&mut flex, desired.len(), "component rail shrink flex")?;
    for (&high, &low) in desired.iter().zip(&hard) {
        crate::operation::check()?;
        flex.push((high - low).max(0));
    }
    let flex_sum: i128 = flex.iter().map(|&value| i128::from(value)).sum();
    if remaining <= 0 || flex_sum <= 0 {
        return Ok(FitOutcome::Measured(hard));
    }
    let remaining = u128::try_from(remaining)
        .map_err(|_| Error::Render("component rail shrink capacity overflowed".into()))?;
    let flex_sum = u128::try_from(flex_sum)
        .map_err(|_| Error::Render("component rail shrink capacity overflowed".into()))?;
    let mut remainders = Vec::new();
    fit::reserve(
        &mut remainders,
        flex.len(),
        "component rail shrink remainders",
    )?;
    let mut used = 0_u128;
    for (position, &flexible) in flex.iter().enumerate() {
        crate::operation::check()?;
        let flexible = u128::try_from(flexible)
            .map_err(|_| Error::Render("component rail shrink width overflowed".into()))?;
        let product = remaining
            .checked_mul(flexible)
            .ok_or_else(|| Error::Render("component rail shrink product overflowed".into()))?;
        let floor = product / flex_sum;
        let remainder = product % flex_sum;
        let delta = i64::try_from(floor)
            .map_err(|_| Error::Render("component rail shrink width overflowed".into()))?;
        let low = hard[position];
        let value = low
            .checked_add(delta)
            .ok_or_else(|| Error::Render("component rail shrink width overflowed".into()))?;
        hard[position] = value;
        remainders.push((remainder, position));
        used = used
            .checked_add(floor)
            .ok_or_else(|| Error::Render("component rail shrink total overflowed".into()))?;
    }
    let mut leftover = remaining
        .checked_sub(used)
        .ok_or_else(|| Error::Render("component rail shrink remainder overflowed".into()))?;
    remainders
        .sort_unstable_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (_, position) in remainders {
        if leftover == 0 {
            break;
        }
        crate::operation::check()?;
        if hard[position] < desired[position] {
            hard[position] = hard[position]
                .checked_add(1)
                .ok_or_else(|| Error::Render("component rail shrink width overflowed".into()))?;
            leftover -= 1;
        }
    }
    Ok(FitOutcome::Measured(hard))
}
struct HorizontalAllocation {
    content_width: i64,
    widths: Vec<i64>,
}

fn allocate_horizontal(
    set: &PlotRailSet,
    requirements: &[RailReq],
    total_width: i64,
    minimum_content_width: i64,
    plot_address: &ComponentAddress,
) -> Result<FitOutcome<HorizontalAllocation>> {
    let mut indices = Vec::new();
    fit::reserve(
        &mut indices,
        set.rails.len(),
        "Plot rail horizontal indices",
    )?;
    let mut top_bottom_hard_w = 0_i64;
    for (index, rail) in set.rails.iter().enumerate() {
        crate::operation::check()?;
        if rail.side.is_horizontal() {
            top_bottom_hard_w = top_bottom_hard_w.max(requirements[index].hard_w);
        } else {
            indices.push(index);
        }
    }
    let effective_minimum = minimum_content_width.max(top_bottom_hard_w);
    let mut hard = Vec::new();
    let mut visible_gaps = 0_i64;
    fit::reserve(&mut hard, indices.len(), "Plot rail hard widths")?;
    let mut preferred = Vec::new();
    fit::reserve(&mut preferred, indices.len(), "Plot rail preferred widths")?;
    for &index in &indices {
        crate::operation::check()?;
        let req = requirements[index];
        hard.push(req.hard_w);
        preferred.push(req.pref_w);
        visible_gaps = checked_add(visible_gaps, req.gap, "horizontal gap sum")?;
    }
    let capacity =
        i128::from(total_width) - i128::from(effective_minimum) - i128::from(visible_gaps);
    let widths = match shrink(
        hard,
        preferred,
        capacity,
        &indices,
        set,
        plot_address,
        "wide",
    )? {
        FitOutcome::Measured(widths) => widths,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };
    let mut allocated = 0_i64;
    for &width in &widths {
        allocated = checked_add(allocated, width, "horizontal rail width sum")?;
    }
    let allocated = checked_add(allocated, visible_gaps, "horizontal rail allocation")?;
    let content_width = checked_sub(total_width, allocated, "content width")?;
    if content_width <= 0 {
        let index = indices.first().copied().unwrap_or(0);
        let address = rail_address(plot_address, index)?;
        return Ok(FitOutcome::Miss(FitScope::new(&address, 0).failure(
            FitKind::TrackOrResidual,
            "Plot component rails leave no plot content width",
        )));
    }
    let mut widths_by_rail = zero_quanta(set.rails.len(), "Plot rail width table")?;
    for (&index, &width) in indices.iter().zip(&widths) {
        crate::operation::check()?;
        widths_by_rail[index] = width;
    }
    Ok(FitOutcome::Measured(HorizontalAllocation {
        content_width,
        widths: widths_by_rail,
    }))
}

pub(crate) fn envelope_for_width(
    set: Option<&PlotRailSet>,
    total_width: f64,
    minimum_content_width: f64,
    request: &TextRequestContext<'_, '_>,
    plot_address: &ComponentAddress,
    round: &FeedbackRound,
) -> Result<FitOutcome<(RailEnvelope, f64)>> {
    // An empty registration has no tracks. Let the content owner report
    // a real body constraint instead of attributing it to a nonexistent rail.
    let Some(set) = set.filter(|set| !set.rails.is_empty()) else {
        if !total_width.is_finite() || total_width < 0.0 {
            return Err(Error::Render("plot content width must be finite".into()));
        }
        return Ok(FitOutcome::Measured((RailEnvelope::default(), total_width)));
    };
    let requirements = metrics(set, Some(round))?;
    let total_width = nearest_quanta(total_width, "plot cell width")?;
    let minimum = required_quanta(minimum_content_width, "minimum content width")?;
    let horizontal =
        match allocate_horizontal(set, &requirements, total_width, minimum, plot_address)? {
            FitOutcome::Measured(horizontal) => horizontal,
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        };
    let envelope = match build_envelope(
        set,
        &requirements,
        Some(&MeasureContext {
            request,
            plot_address,
            content_width: horizontal.content_width,
            lr_widths: Some(&horizontal.widths),
        }),
    )? {
        FitOutcome::Measured(envelope) => envelope,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };
    Ok(FitOutcome::Measured((
        envelope,
        css(horizontal.content_width),
    )))
}

#[expect(
    clippy::too_many_lines,
    reason = "one quantized parent allocation resolves four side tracks, responsive rail heights, gaps and declaration order"
)]
pub(crate) fn allocate_tracks(
    outer: PixelRect,
    rails: &PlotRailSet,
    minimum_content: (f64, f64),
    request: &TextRequestContext<'_, '_>,
    plot_address: &ComponentAddress,
    round: &FeedbackRound,
) -> Result<FitOutcome<RailSplit>> {
    let requirements = metrics(rails, Some(round))?;
    let outer_left = coordinate_quanta(outer.x0, "outer x0")?;
    let outer_right = coordinate_quanta(outer.x1, "outer x1")?;
    let outer_bottom = coordinate_quanta(outer.y0, "outer y0")?;
    let outer_top = coordinate_quanta(outer.y1, "outer y1")?;
    let total_width = checked_sub(outer_right, outer_left, "outer width")?;
    let total_height = checked_sub(outer_top, outer_bottom, "outer height")?;
    if total_width <= 0 || total_height <= 0 {
        let address = rail_address(plot_address, 0)?;
        return Ok(FitOutcome::Miss(FitScope::new(&address, 0).failure(
            FitKind::TrackOrResidual,
            "Plot component rails require a positive parent cell",
        )));
    }
    let minimum_width = required_quanta(minimum_content.0, "minimum content width")?;
    let minimum_height = required_quanta(minimum_content.1, "minimum content height")?;
    let horizontal = match allocate_horizontal(
        rails,
        &requirements,
        total_width,
        minimum_width,
        plot_address,
    )? {
        FitOutcome::Measured(horizontal) => horizontal,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };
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
    let mut max_lr_hard_h = 0_i64;
    for (index, rail) in rails.rails.iter().enumerate() {
        crate::operation::check()?;
        if rail.side.is_horizontal() {
            tb_indices.push(index);
        } else {
            lr_indices.push(index);
            max_lr_hard_h = max_lr_hard_h.max(requirements[index].hard_h);
        }
    }
    let effective_min_height = minimum_height.max(max_lr_hard_h);
    let mut hard_heights = Vec::new();
    let mut desired_heights = Vec::new();
    let mut visible_gaps = 0_i64;
    fit::reserve(
        &mut hard_heights,
        tb_indices.len(),
        "Plot rail hard heights",
    )?;
    fit::reserve(
        &mut desired_heights,
        tb_indices.len(),
        "Plot rail preferred heights",
    )?;
    for &index in &tb_indices {
        crate::operation::check()?;
        let rail = &rails.rails[index];
        let req = requirements[index];
        let desired = if rail.intrinsic.width_dependent() {
            let address = rail_address(plot_address, rail.index)?;
            let scope = FitScope::new(&address, 0);
            let measured = match rail.intrinsic.natural_height(
                css(horizontal.content_width),
                &scope,
                request,
            )? {
                FitOutcome::Measured(height) => height,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            required_quanta(measured, "measured height")?.max(req.hard_h)
        } else {
            req.pref_h
        };
        hard_heights.push(req.hard_h);
        desired_heights.push(desired);
        visible_gaps = checked_add(visible_gaps, req.gap, "vertical gap sum")?;
    }
    let vertical_capacity =
        i128::from(total_height) - i128::from(effective_min_height) - i128::from(visible_gaps);
    let heights = match shrink(
        hard_heights,
        desired_heights,
        vertical_capacity,
        &tb_indices,
        rails,
        plot_address,
        "tall",
    )? {
        FitOutcome::Measured(heights) => heights,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };
    let mut heights_by_rail = zero_quanta(rails.rails.len(), "Plot rail height table")?;
    for (&index, &height) in tb_indices.iter().zip(&heights) {
        crate::operation::check()?;
        heights_by_rail[index] = height;
    }
    let mut left_total = 0_i64;
    let mut right_total = 0_i64;
    let mut bottom_total = 0_i64;
    let mut top_total = 0_i64;
    for (index, rail) in rails.rails.iter().enumerate() {
        crate::operation::check()?;
        let req = requirements[index];
        match rail.side {
            AxisSide::Left => {
                left_total = checked_add(
                    left_total,
                    checked_add(horizontal.widths[index], req.gap, "left rail total")?,
                    "left rail total",
                )?;
            }
            AxisSide::Right => {
                right_total = checked_add(
                    right_total,
                    checked_add(horizontal.widths[index], req.gap, "right rail total")?,
                    "right rail total",
                )?;
            }
            AxisSide::Bottom => {
                bottom_total = checked_add(
                    bottom_total,
                    checked_add(heights_by_rail[index], req.gap, "bottom rail total")?,
                    "bottom rail total",
                )?;
            }
            AxisSide::Top => {
                top_total = checked_add(
                    top_total,
                    checked_add(heights_by_rail[index], req.gap, "top rail total")?,
                    "top rail total",
                )?;
            }
        }
    }
    let content_left = checked_add(outer_left, left_total, "content x")?;
    let content_right = checked_sub(outer_right, right_total, "content x")?;
    let content_bottom = checked_add(outer_bottom, bottom_total, "content y")?;
    let content_top = checked_sub(outer_top, top_total, "content y")?;
    if content_right <= content_left || content_top <= content_bottom {
        let address = rail_address(plot_address, 0)?;
        return Ok(FitOutcome::Miss(FitScope::new(&address, 0).failure(
            FitKind::TrackOrResidual,
            "Plot component rails leave no positive content cell",
        )));
    }
    let mut tracks = Vec::new();
    fit::reserve(&mut tracks, rails.rails.len(), "Plot rail tracks")?;
    let mut left_cursor = content_left;
    let mut right_cursor = content_right;
    let mut bottom_cursor = content_bottom;
    let mut top_cursor = content_top;
    for (index, rail) in rails.rails.iter().enumerate() {
        crate::operation::check()?;
        let req = requirements[index];
        let (x0, x1, y0, y1) = match rail.side {
            AxisSide::Left => {
                let x1 = checked_sub(left_cursor, req.gap, "left rail edge")?;
                let x0 = checked_sub(x1, horizontal.widths[index], "left rail edge")?;
                left_cursor = x0;
                (x0, x1, content_bottom, content_top)
            }
            AxisSide::Right => {
                let x0 = checked_add(right_cursor, req.gap, "right rail edge")?;
                let x1 = checked_add(x0, horizontal.widths[index], "right rail edge")?;
                right_cursor = x1;
                (x0, x1, content_bottom, content_top)
            }
            AxisSide::Bottom => {
                let y1 = checked_sub(bottom_cursor, req.gap, "bottom rail edge")?;
                let y0 = checked_sub(y1, heights_by_rail[index], "bottom rail edge")?;
                bottom_cursor = y0;
                (content_left, content_right, y0, y1)
            }
            AxisSide::Top => {
                let y0 = checked_add(top_cursor, req.gap, "top rail edge")?;
                let y1 = checked_add(y0, heights_by_rail[index], "top rail edge")?;
                top_cursor = y1;
                (content_left, content_right, y0, y1)
            }
        };
        if x0 > x1 || y0 > y1 {
            return Err(Error::Render("component rail track reversed".into()));
        }
        tracks.push(RailTrack {
            index,
            side: rail.side,
            gap: css(req.gap),
            track: PixelRect::new(css(x0), css(x1), css(y0), css(y1)),
        });
    }
    Ok(FitOutcome::Measured(RailSplit {
        content: PixelRect::new(
            css(content_left),
            css(content_right),
            css(content_bottom),
            css(content_top),
        ),
        tracks,
    }))
}
