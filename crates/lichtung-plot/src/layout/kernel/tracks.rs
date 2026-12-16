//! Quantized track allocation for active sequence and later Grid owners.

use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::kernel::FitKind;
use crate::layout::ComponentAddress;
use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrackSizing {
    Legacy,
    Natural,
    Fixed,
    MinMax,
    Weight,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TrackSpec {
    pub min: i64,
    pub preferred: i64,
    pub max: Option<i64>,
    pub flexible: bool,
    pub sizing: TrackSizing,
    pub weight: f64,
}

impl TrackSpec {
    fn is_legacy(self) -> bool {
        self.sizing == TrackSizing::Legacy
    }

    fn shrinkable(self) -> bool {
        match self.sizing {
            TrackSizing::Legacy => self.flexible,
            TrackSizing::Natural | TrackSizing::MinMax => true,
            TrackSizing::Fixed | TrackSizing::Weight => false,
        }
    }

    fn raises_span(self, hard: bool) -> bool {
        match self.sizing {
            TrackSizing::Legacy => self.flexible,
            TrackSizing::Natural | TrackSizing::MinMax => true,
            TrackSizing::Weight => hard,
            TrackSizing::Fixed => false,
        }
    }

    fn growth_weight(self) -> f64 {
        if self.sizing == TrackSizing::Weight {
            self.weight
        } else {
            1.0
        }
    }

    fn surplus_weight(self) -> Option<f64> {
        match self.sizing {
            TrackSizing::Legacy if self.flexible => Some(1.0),
            TrackSizing::Weight => Some(self.weight),
            _ => None,
        }
    }

    fn raises_preferred(self) -> bool {
        self.sizing != TrackSizing::Weight
    }
}

#[derive(Debug)]
pub(crate) struct TrackAllocation {
    pub sizes: Vec<i64>,
    pub trailing_slack: i64,
}

/// One child's requirement on a Grid axis. The caller provides the canonical
/// component address, independent of sparse coordinate insertion order.
pub(crate) struct GridRequirement<'a> {
    pub start: usize,
    pub span: usize,
    pub hard: i64,
    pub preferred: i64,
    pub fill: bool,
    pub address: &'a ComponentAddress,
}

struct TrackShare {
    index: usize,
    cap: i64,
    weight: f64,
}

fn admitted<T>(count: usize) -> Result<Vec<T>, Error> {
    let mut values = Vec::new();
    crate::operation::check()?;
    values
        .try_reserve_exact(count)
        .map_err(|_| Error::Render("track allocation failed".into()))?;
    Ok(values)
}

fn checked(value: i128) -> Result<i64, Error> {
    i64::try_from(value).map_err(|_| Error::Render("track length overflowed layout quanta".into()))
}

fn check_cancellation(index: usize) -> Result<(), Error> {
    if index.is_multiple_of(256) {
        crate::operation::check()?;
    }
    Ok(())
}

/// Distribute integer quanta among capped shares proportional to finite positive
/// weights, in O(n log n), with deterministic largest-remainder rounding.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::too_many_lines,
    reason = "layout quanta are bounded by root dimensions and weights are normalized before proportional shares"
)]
fn distribute_quanta(total: i64, shares: &[TrackShare]) -> Result<(Vec<i64>, i64), Error> {
    if total < 0 {
        return Err(Error::Render(
            "track distribution requires nonnegative quanta".into(),
        ));
    }
    let count = shares.len();
    let mut grants = admitted(count)?;
    grants.resize(count, 0_i64);
    if count == 0 || total == 0 {
        return Ok((grants, total));
    }
    let mut max_weight = 0.0_f64;
    for (index, share) in shares.iter().enumerate() {
        check_cancellation(index)?;
        if share.cap < 0 {
            return Err(Error::Render(
                "track share headroom must be nonnegative".into(),
            ));
        }
        if !share.weight.is_finite() || share.weight <= 0.0 {
            return Err(Error::Render(
                "Grid track weight must be finite and positive".into(),
            ));
        }
        max_weight = max_weight.max(share.weight);
    }
    let mut weights = admitted(count)?;
    for (index, share) in shares.iter().enumerate() {
        check_cancellation(index)?;
        let normalized = share.weight / max_weight;
        if !normalized.is_finite() {
            return Err(Error::Render(
                "Grid track weight ratio overflowed layout arithmetic".into(),
            ));
        }
        weights.push(if normalized == 0.0 {
            f64::MIN_POSITIVE
        } else {
            normalized
        });
    }
    let mut order = admitted(count)?;
    order.extend(0..count);
    order.sort_unstable_by(|&left, &right| {
        let left_ratio = shares[left].cap as f64 / weights[left];
        let right_ratio = shares[right].cap as f64 / weights[right];
        left_ratio
            .total_cmp(&right_ratio)
            .then_with(|| shares[left].index.cmp(&shares[right].index))
    });
    let suffix_len = count
        .checked_add(1)
        .ok_or_else(|| Error::Render("track share count overflowed".into()))?;
    let mut suffix = admitted(suffix_len)?;
    suffix.resize(suffix_len, 0.0_f64);
    let mut sum = 0.0_f64;
    for position in (0..count).rev() {
        check_cancellation(position)?;
        sum += weights[order[position]];
        if !sum.is_finite() {
            return Err(Error::Render(
                "Grid track weight sum overflowed layout arithmetic".into(),
            ));
        }
        suffix[position] = sum;
    }
    let mut remaining = i128::from(total);
    let mut next = 0usize;
    while next < count {
        check_cancellation(next)?;
        if remaining <= 0 {
            break;
        }
        let share_index = order[next];
        let share = &shares[share_index];
        let share_weight = weights[share_index];
        let suffix_weight = suffix[next];
        let capped = (share.cap as f64) * suffix_weight < share_weight * (remaining as f64);
        if !capped {
            break;
        }
        grants[share_index] = share.cap;
        remaining -= i128::from(share.cap);
        next += 1;
    }
    let remaining = checked(remaining)?;
    if next == count {
        return Ok((grants, remaining));
    }
    if remaining == 0 {
        return Ok((grants, 0));
    }
    let active_weight = suffix[next];
    if !(active_weight.is_finite() && active_weight > 0.0) {
        return Err(Error::Render(
            "Grid track active weight sum is invalid".into(),
        ));
    }
    let active_count = count - next;
    let mut remainders = admitted(active_count)?;
    let mut floor_sum = 0_i128;
    for (position, &share_index) in order.iter().enumerate().skip(next) {
        check_cancellation(position)?;
        let share = &shares[share_index];
        let exact = (remaining as f64) * (weights[share_index] / active_weight);
        if !exact.is_finite() {
            return Err(Error::Render(
                "Grid track weighted share overflowed layout arithmetic".into(),
            ));
        }
        let raw_floor = exact.floor();
        let floor = i64::try_from(raw_floor as i128)
            .map_err(|_| Error::Render("Grid track share overflowed".into()))?
            .clamp(0, share.cap);
        let fraction = if floor < share.cap {
            (exact - raw_floor).clamp(0.0, 1.0)
        } else {
            0.0
        };
        grants[share_index] = floor;
        floor_sum += i128::from(floor);
        remainders.push((fraction, share.index, share_index));
    }
    let leftover = i128::from(remaining) - floor_sum;
    if leftover < 0
        || leftover
            > i128::try_from(active_count)
                .map_err(|_| Error::Render("Grid track active share count overflowed".into()))?
    {
        return Err(Error::Render(
            "weighted track rounding overflowed allocation".into(),
        ));
    }
    let mut leftover = i64::try_from(leftover)
        .map_err(|_| Error::Render("Grid track rounding overflowed".into()))?;
    remainders.sort_unstable_by(|left, right| {
        right
            .0
            .total_cmp(&left.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    if leftover > 0 {
        for &(_, _, share_index) in &remainders {
            if leftover == 0 {
                break;
            }
            if grants[share_index] < shares[share_index].cap {
                grants[share_index] = checked(i128::from(grants[share_index]) + 1)?;
                leftover -= 1;
            }
        }
    }
    if leftover != 0 {
        return Err(Error::Render(
            "weighted track rounding left undistributed quanta".into(),
        ));
    }
    Ok((grants, 0))
}

/// Allocate once in canonical order. Excess after all maxima is visible parent
/// slack, while unsatisfied hard requirements are typed fit misses.
#[expect(
    clippy::too_many_lines,
    reason = "one proportional shrink and one capped surplus distribution share checked track arithmetic"
)]
pub(crate) fn allocate_tracks(
    specs: &[TrackSpec],
    total: i64,
    insets: [i64; 2],
    gap: i64,
    require_full: bool,
    scope: &FitScope,
) -> Result<FitOutcome<TrackAllocation>, Error> {
    if total < 0 || gap < 0 || insets.into_iter().any(|inset| inset < 0) {
        return Err(Error::Render(
            "track constraints must be nonnegative".into(),
        ));
    }
    let count = specs.len();
    let mut sizes = admitted(count)?;
    let mut shrinkable = admitted(count)?;
    let mut inflexible_total = 0_i128;
    let mut flexible_min = 0_i128;
    let mut flexible_preferred = 0_i128;
    for (index, spec) in specs.iter().enumerate() {
        check_cancellation(index)?;
        if spec.min < 0 || spec.preferred < spec.min || spec.max.is_some_and(|max| max < spec.min) {
            return Err(Error::Render(
                "inconsistent track minimum, preference, or maximum".into(),
            ));
        }
        if spec.sizing == TrackSizing::Weight && (!spec.weight.is_finite() || spec.weight <= 0.0) {
            return Err(Error::Render(
                "Grid track weight must be finite and positive".into(),
            ));
        }
        let preferred = spec
            .max
            .map_or(spec.preferred, |max| spec.preferred.min(max));
        sizes.push(preferred);
        if spec.shrinkable() {
            shrinkable.push(index);
            flexible_min += i128::from(spec.min);
            flexible_preferred += i128::from(preferred);
        } else {
            inflexible_total += i128::from(preferred);
        }
    }
    let gaps = i128::try_from(count.saturating_sub(1))
        .map_err(|_| Error::Render("track gap count overflowed".into()))?
        .checked_mul(i128::from(gap))
        .ok_or_else(|| Error::Render("track gaps overflowed".into()))?;
    let remainder =
        i128::from(total) - i128::from(insets[0]) - i128::from(insets[1]) - gaps - inflexible_total;
    if remainder < 0 || remainder < flexible_min {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "assigned tracks cannot preserve their hard requirements",
        )));
    }
    let available = checked(remainder)?;
    if remainder < flexible_preferred {
        let deficit = checked(flexible_preferred - remainder)?;
        let capacity = checked(flexible_preferred - flexible_min)?;
        if capacity <= 0 {
            return Err(Error::Render(
                "proportional track shrink has no feasible capacity".into(),
            ));
        }
        let mut remainders = admitted(shrinkable.len())?;
        let mut spent = 0_i64;
        for &index in &shrinkable {
            check_cancellation(index)?;
            let cap = sizes[index] - specs[index].min;
            let numerator = u128::try_from(deficit)
                .map_err(|_| Error::Render("proportional shrink overflowed".into()))?
                .checked_mul(
                    u128::try_from(cap)
                        .map_err(|_| Error::Render("proportional shrink overflowed".into()))?,
                )
                .ok_or_else(|| Error::Render("proportional shrink overflowed".into()))?;
            let denominator = u128::try_from(capacity)
                .map_err(|_| Error::Render("proportional shrink overflowed".into()))?;
            let whole = i64::try_from(numerator / denominator)
                .map_err(|_| Error::Render("proportional shrink overflowed".into()))?;
            sizes[index] -= whole;
            spent = spent
                .checked_add(whole)
                .ok_or_else(|| Error::Render("proportional shrink overflowed".into()))?;
            remainders.push((numerator % denominator, index));
        }
        remainders.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut leftover = deficit - spent;
        for &(_, index) in &remainders {
            if leftover == 0 {
                break;
            }
            if sizes[index] > specs[index].min {
                sizes[index] -= 1;
                leftover -= 1;
            }
        }
        if leftover != 0 {
            return Err(Error::Render(
                "proportional shrink left undistributed quanta".into(),
            ));
        }
    } else {
        let mut surplus = checked(remainder - flexible_preferred)?;
        let mut shares = admitted(count)?;
        for (index, spec) in specs.iter().enumerate() {
            check_cancellation(index)?;
            if let Some(weight) = spec.surplus_weight() {
                let cap = spec
                    .max
                    .map_or(i64::MAX.checked_sub(sizes[index]), |max| {
                        Some(max - sizes[index])
                    })
                    .ok_or_else(|| Error::Render("track surplus headroom overflowed".into()))?;
                shares.push(TrackShare { index, cap, weight });
            }
        }
        let weighted = shares.iter().any(|share| !specs[share.index].is_legacy());
        if surplus > 0 && !shares.is_empty() && weighted {
            let (grants, leftover) = distribute_quanta(surplus, &shares)?;
            for (share, grant) in shares.iter().zip(grants) {
                sizes[share.index] = checked(i128::from(sizes[share.index]) + i128::from(grant))?;
            }
            surplus = leftover;
        } else if surplus > 0 && !shares.is_empty() {
            let mut active = admitted(shares.len())?;
            active.extend(shares.iter().map(|share| share.index));
            while surplus > 0 && !active.is_empty() {
                let count = i64::try_from(active.len())
                    .map_err(|_| Error::Render("track count overflowed".into()))?;
                let quotient = surplus / count;
                let remainder = surplus % count;
                let mut spent = 0_i64;
                for (order, &index) in active.iter().enumerate() {
                    check_cancellation(order)?;
                    let order = i64::try_from(order)
                        .map_err(|_| Error::Render("track index overflowed".into()))?;
                    let grant = quotient + i64::from(order < remainder);
                    let headroom = specs[index]
                        .max
                        .map_or(i64::MAX - sizes[index], |max| max - sizes[index]);
                    let grant = grant.min(headroom);
                    sizes[index] = sizes[index]
                        .checked_add(grant)
                        .ok_or_else(|| Error::Render("track surplus overflowed".into()))?;
                    spent = spent
                        .checked_add(grant)
                        .ok_or_else(|| Error::Render("track surplus overflowed".into()))?;
                }
                surplus -= spent;
                active.retain(|&index| specs[index].max.is_none_or(|max| sizes[index] < max));
            }
        }
        if require_full && surplus > 0 {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                "assigned flexible tracks reached their maxima before filling the frame",
            )));
        }
        return Ok(FitOutcome::Measured(TrackAllocation {
            sizes,
            trailing_slack: surplus,
        }));
    }
    let mut trailing = i128::from(available);
    for (index, size) in sizes.iter().enumerate() {
        if specs[index].shrinkable() {
            trailing -= i128::from(*size);
        }
    }
    Ok(FitOutcome::Measured(TrackAllocation {
        sizes,
        trailing_slack: checked(trailing)?,
    }))
}

/// Raise only tracks covered by one span that accept that requirement. Return
/// false when the span has no remaining headroom.
fn raise_span(
    tracks: &mut [TrackSpec],
    start: usize,
    span: usize,
    target: i64,
    gap: i64,
    hard: bool,
) -> Result<bool, Error> {
    let gap_count = span
        .checked_sub(1)
        .ok_or_else(|| Error::Render("Grid span overflowed".into()))?;
    let mut current = i128::from(gap)
        * i128::try_from(gap_count).map_err(|_| Error::Render("Grid span overflowed".into()))?;
    for (offset, track) in tracks[start..start + span].iter().enumerate() {
        check_cancellation(offset)?;
        current += i128::from(if hard { track.min } else { track.preferred });
    }
    let mut deficit = i128::from(target) - current;
    if deficit <= 0 {
        return Ok(true);
    }
    let mut shares = admitted(span)?;
    for (offset, track) in tracks[start..start + span].iter().enumerate() {
        if !track.raises_span(hard) {
            continue;
        }
        let size = if hard { track.min } else { track.preferred };
        let cap = track
            .max
            .map_or(i64::MAX.checked_sub(size), |max| {
                Some(max.saturating_sub(size))
            })
            .ok_or_else(|| Error::Render("Grid span headroom overflowed".into()))?;
        shares.push(TrackShare {
            index: start + offset,
            cap,
            weight: track.growth_weight(),
        });
    }
    if shares.is_empty() {
        return Ok(false);
    }
    let legacy_only = shares.iter().all(|share| tracks[share.index].is_legacy());
    if legacy_only {
        let mut active = admitted(shares.len())?;
        active.extend(shares.iter().map(|share| share.index));
        while deficit > 0 && !active.is_empty() {
            let count = i128::try_from(active.len())
                .map_err(|_| Error::Render("Grid span count overflowed".into()))?;
            let quotient = deficit / count;
            let remainder = deficit % count;
            let mut spent = 0_i128;
            for (order, &index) in active.iter().enumerate() {
                check_cancellation(order)?;
                let proposal = quotient
                    + i128::from(
                        i128::try_from(order)
                            .map_err(|_| Error::Render("Grid span index overflowed".into()))?
                            < remainder,
                    );
                let track = &mut tracks[index];
                let size = if hard {
                    &mut track.min
                } else {
                    &mut track.preferred
                };
                let headroom = i128::from(track.max.unwrap_or(i64::MAX) - *size);
                let grant = proposal.min(headroom);
                *size = checked(i128::from(*size) + grant)?;
                spent += grant;
            }
            deficit -= spent;
            active.retain(|&index| {
                let track = &tracks[index];
                let size = if hard { track.min } else { track.preferred };
                track.max.is_none_or(|max| size < max)
            });
        }
        return Ok(deficit == 0);
    }
    let deficit_q =
        i64::try_from(deficit).map_err(|_| Error::Render("Grid span growth overflowed".into()))?;
    let (grants, leftover) = distribute_quanta(deficit_q, &shares)?;
    for (share, grant) in shares.iter().zip(grants) {
        let track = &mut tracks[share.index];
        let field = if hard {
            &mut track.min
        } else {
            &mut track.preferred
        };
        *field = checked(i128::from(*field) + i128::from(grant))?;
    }
    Ok(leftover == 0)
}
pub(crate) fn normalize_local_tracks(ranges: &mut Vec<(usize, usize)>) -> Result<(), Error> {
    if ranges.is_empty() {
        return Ok(());
    }
    if ranges.len() > 1 {
        ranges.sort_unstable();
    }
    let mut write = 0usize;
    for read in 0..ranges.len() {
        if read.is_multiple_of(256) {
            crate::operation::check()?;
        }
        let (start, end) = ranges[read];
        if start >= end {
            continue;
        }
        if write > 0 && start <= ranges[write - 1].1 {
            ranges[write - 1].1 = ranges[write - 1].1.max(end);
        } else {
            ranges[write] = (start, end);
            write += 1;
        }
    }
    ranges.truncate(write);
    Ok(())
}

/// Sequential membership consumer for normalized local track ranges.
pub(crate) struct LocalTrackCursor<'a> {
    ranges: &'a [(usize, usize)],
    next: usize,
}

impl<'a> LocalTrackCursor<'a> {
    pub(crate) fn new(ranges: &'a [(usize, usize)]) -> Self {
        Self { ranges, next: 0 }
    }

    pub(crate) fn contains(&mut self, track: usize) -> bool {
        while self.next < self.ranges.len() && self.ranges[self.next].1 <= track {
            self.next += 1;
        }
        self.next < self.ranges.len() && self.ranges[self.next].0 <= track
    }
}

/// One Grid dimension. Call columns before rows after measuring the children at
/// their assigned column widths. Span order is length, then canonical address.
/// `local_tracks` lists half-open track ranges occupied by standalone local
/// elements; only those tracks omit the declared em preference floor.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "canonical topology admission, hard/preferred spans, allocation, and hard recheck form one Grid axis"
)]
pub(crate) fn allocate_grid_axis(
    base: &[TrackSpec],
    children: &[GridRequirement<'_>],
    total: impl Into<Option<i64>>,
    insets: [i64; 2],
    gap: i64,
    declared_em: Option<i64>,
    local_tracks: &[(usize, usize)],
    require_full: bool,

    scope: &FitScope,
) -> Result<FitOutcome<TrackAllocation>, Error> {
    if base.is_empty() || gap < 0 || declared_em.is_some_and(|em| em < 0) {
        return Err(Error::Render(
            "Grid axis has invalid topology or spacing".into(),
        ));
    }
    for track in base {
        if track.min < 0
            || track.preferred < track.min
            || track.max.is_some_and(|max| max < track.min)
            || (track.sizing == TrackSizing::Weight
                && (!track.weight.is_finite() || track.weight <= 0.0))
        {
            return Err(Error::Render(
                "Grid track declaration is inconsistent".into(),
            ));
        }
    }
    let mut order = admitted(children.len())?;
    for (index, child) in children.iter().enumerate() {
        if child.span == 0
            || child
                .start
                .checked_add(child.span)
                .is_none_or(|end| end > base.len())
            || child.hard < 0
            || child.preferred < child.hard
        {
            return Err(Error::Render(
                "Grid child has invalid span or requirement".into(),
            ));
        }
        order.push(index);
    }

    order.sort_unstable_by(|&left, &right| children[left].address.cmp(children[right].address));
    if order
        .windows(2)
        .any(|pair| children[pair[0]].address == children[pair[1]].address)
    {
        return Err(Error::Render("Grid child address is duplicated".into()));
    }
    order.sort_unstable_by(|&left, &right| {
        children[left]
            .span
            .cmp(&children[right].span)
            .then_with(|| children[left].address.cmp(children[right].address))
    });
    let mut tracks = admitted(base.len())?;
    tracks.extend_from_slice(base);
    if let Some(em) = declared_em {
        let mut local = LocalTrackCursor::new(local_tracks);
        for (index, track) in tracks.iter_mut().enumerate() {
            let floor = if local.contains(index) { 1 } else { em };
            if track.is_legacy() {
                track.min = track.min.max(1);
                track.preferred = track.preferred.max(track.min).max(floor);
                track.flexible = true;
            }
        }
    }
    for child in children {
        if child.fill {
            for track in &mut tracks[child.start..child.start + child.span] {
                if track.is_legacy() {
                    track.flexible = true;
                }
            }
        }
    }
    for &index in &order {
        let child = &children[index];
        if child.span == 1 {
            let track = &mut tracks[child.start];
            if track.max.is_some_and(|max| child.hard > max) {
                return Ok(FitOutcome::Miss(FitScope::new(child.address, 0).failure(
                    FitKind::TrackOrResidual,
                    "Grid child hard minimum exceeds its track maximum",
                )));
            }
            track.min = track.min.max(child.hard);
        } else if !raise_span(&mut tracks, child.start, child.span, child.hard, gap, true)? {
            return Ok(FitOutcome::Miss(FitScope::new(child.address, 0).failure(
                FitKind::TrackOrResidual,
                "Grid span has no flexible hard headroom",
            )));
        }
    }
    for (track, original) in tracks.iter_mut().zip(base) {
        if track.max.is_some_and(|max| track.min > max) {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                "Grid topology exceeds an explicit track maximum",
            )));
        }
        track.preferred = track.min.max(track.preferred).max(original.preferred);
        if let Some(max) = track.max {
            track.preferred = track.preferred.min(max);
        }
    }
    for &index in &order {
        let child = &children[index];
        if child.span == 1 {
            let track = &mut tracks[child.start];
            if track.raises_preferred() {
                track.preferred = track.preferred.max(child.preferred).max(track.min);
                if let Some(max) = track.max {
                    track.preferred = track.preferred.min(max);
                }
            }
        } else {
            // Preferences cap at maxima; infeasible soft surplus is not a hard miss.
            let _ = raise_span(
                &mut tracks,
                child.start,
                child.span,
                child.preferred,
                gap,
                false,
            )?;
        }
    }
    for track in &mut tracks {
        if track.sizing == TrackSizing::Natural {
            track.max = Some(
                track
                    .max
                    .map_or(track.preferred, |max| max.min(track.preferred)),
            );
        }
    }
    let total = match total.into() {
        Some(total) => total,
        None => checked(
            tracks
                .iter()
                .map(|track| i128::from(track.preferred))
                .sum::<i128>()
                + i128::from(insets[0])
                + i128::from(insets[1])
                + i128::from(gap)
                    * i128::try_from(tracks.len().saturating_sub(1))
                        .map_err(|_| Error::Render("natural Grid gap count overflowed".into()))?,
        )?,
    };
    let result = allocate_tracks(&tracks, total, insets, gap, require_full, scope)?;
    if let FitOutcome::Measured(allocation) = &result {
        for &index in &order {
            let child = &children[index];
            let width = i128::from(gap)
                * i128::try_from(child.span - 1)
                    .map_err(|_| Error::Render("Grid span overflowed".into()))?
                + allocation.sizes[child.start..child.start + child.span]
                    .iter()
                    .map(|&size| i128::from(size))
                    .sum::<i128>();
            if width < i128::from(child.hard) {
                return Ok(FitOutcome::Miss(FitScope::new(child.address, 0).failure(
                    FitKind::TrackOrResidual,
                    "assigned Grid tracks violate a spanning hard requirement",
                )));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::AddressRole;

    fn grid(
        address: &ComponentAddress,
        start: usize,
        span: usize,
        hard: i64,
        preferred: i64,
    ) -> GridRequirement<'_> {
        GridRequirement {
            start,
            span,
            hard,
            preferred,
            fill: false,
            address,
        }
    }

    #[test]
    fn declared_sparse_tracks_remain_noncollapsing_while_empty_slots_stay_zero() {
        let FitOutcome::Measured(declared) = allocate_grid_axis(
            &[TrackSpec {
                min: 0,
                preferred: 0,
                max: None,
                flexible: false,
                sizing: crate::layout::kernel::TrackSizing::Legacy,
                weight: 0.0,
            }; 3],
            &[],
            12,
            [0, 0],
            0,
            Some(4),
            &[],
            true,
            &FitScope::root(),
        )
        .unwrap() else {
            panic!("declared trailing tracks fill");
        };
        assert_eq!(declared.sizes, [4, 4, 4]);
        let empty = ComponentAddress::root()
            .child(AddressRole::CanvasCell, 0)
            .unwrap();
        let FitOutcome::Measured(unoccupied) = allocate_grid_axis(
            &[TrackSpec {
                min: 0,
                preferred: 0,
                max: None,
                flexible: false,
                sizing: crate::layout::kernel::TrackSizing::Legacy,
                weight: 0.0,
            }; 2],
            &[grid(&empty, 0, 1, 0, 0)],
            5,
            [0, 0],
            0,
            None,
            &[],
            false,
            &FitScope::root(),
        )
        .unwrap() else {
            panic!("empty slots do not allocate content");
        };
        assert_eq!(unoccupied.sizes, [0, 0]);
        assert_eq!(unoccupied.trailing_slack, 5);

        let filled = ComponentAddress::root()
            .child(AddressRole::CanvasCell, 2)
            .unwrap();
        let FitOutcome::Measured(sparse) = allocate_grid_axis(
            &[TrackSpec {
                min: 0,
                preferred: 0,
                max: None,
                flexible: false,
                sizing: crate::layout::kernel::TrackSizing::Legacy,
                weight: 0.0,
            }; 4],
            &[grid(&filled, 2, 1, 7, 7)],
            10,
            [0, 0],
            0,
            Some(4),
            &[],
            true,
            &FitScope::root(),
        )
        .unwrap() else {
            panic!("sparse index two retains its seven-quanta minimum");
        };
        assert_eq!(sparse.sizes, [1, 1, 7, 1]);
    }
}
