//! One integer feasibility problem over two interval covers. Only columns
//! supplying aspect rows can couple the covers. Keep ordinary grid allocation
//! (including its soft preferences and weighted surplus) as the first choice.

use super::{
    base_track_specs, check_cancellation, checked, fit, grid_hard_minima, Error, FitKind,
    FitOutcome, FitScope, GridRequirement, ResolvedAspects, TrackSizeKind, TrackSizing, TrackSpec,
};
use crate::canvas::TrackDeclarations;
use crate::layout::kernel::allocate_grid_axis;

// No track in any renderable root can exceed its public u32 extent. One more
// quantum is the overflow sentinel when evaluating a *trial* upper endpoint.
const LIMIT: i64 = u32::MAX as i64 * 1024;

fn buffer<T>(count: usize) -> Result<Vec<T>, Error> {
    let mut values = Vec::new();
    fit::reserve(&mut values, count, "Canvas joint track allocation")?;
    Ok(values)
}

fn copy<T: Copy>(values: &[T]) -> Result<Vec<T>, Error> {
    let mut result = buffer(values.len())?;
    result.extend_from_slice(values);
    Ok(result)
}

fn sum(sizes: &[i64]) -> i128 {
    sizes.iter().map(|&v| i128::from(v)).sum()
}

#[derive(Clone, Copy)]
struct Band {
    lo: i64,
    hi: i64,
}

impl Band {
    fn fixed(value: i64) -> Self {
        Self {
            lo: value,
            hi: value,
        }
    }

    fn restrict(self, track: &mut TrackSpec) {
        track.min = self.lo;
        track.preferred = track.preferred.clamp(self.lo, self.hi);
        track.max = Some(self.hi);
    }
}

struct Span {
    start: usize,
    end: usize,
    need: i64,
}

#[derive(Clone, Copy)]
pub(super) struct Axis<'a> {
    pub(super) requests: &'a [GridRequirement<'a>],
    pub(super) gap: i64,
    pub(super) total: Option<i64>,
}

struct Cover {
    bounds: Vec<Band>,
    spans: Vec<Span>,
    capacity: i64,
}

impl Cover {
    fn new(
        axis: &Axis<'_>,
        base: &[TrackSpec],
        declared: bool,
        scope: &FitScope,
    ) -> Result<FitOutcome<Self>, Error> {
        let gaps = i128::from(axis.gap) * (base.len() - 1) as i128;
        let available = i128::from(axis.total.unwrap_or(LIMIT)) - gaps;
        if available < 0 {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                "Canvas track gaps exceed available space",
            )));
        }
        let capacity = checked(available)?;
        let mut bounds = buffer(base.len())?;
        for (i, spec) in base.iter().enumerate() {
            check_cancellation(i)?;
            bounds.push(Band {
                lo: spec
                    .min
                    .max(i64::from(declared && spec.sizing == TrackSizing::Legacy)),
                hi: spec.max.unwrap_or(capacity).min(capacity),
            });
        }
        let mut spans = buffer(axis.requests.len())?;
        for (i, req) in axis.requests.iter().enumerate() {
            check_cancellation(i)?;
            let need = checked(
                (i128::from(req.hard) - i128::from(axis.gap) * (req.span - 1) as i128).max(0),
            )?;
            if need > capacity
                || i128::from(need)
                    > bounds[req.start..req.start + req.span]
                        .iter()
                        .map(|b| i128::from(b.hi))
                        .sum::<i128>()
            {
                return Ok(FitOutcome::Miss(
                    FitScope::new(req.address, scope.ordinal).failure(
                        FitKind::TrackOrResidual,
                        "Grid child hard minimum exceeds available track capacity",
                    ),
                ));
            }
            if req.span == 1 {
                let band = &mut bounds[req.start];
                band.lo = band.lo.max(need);
            } else if need > 0 {
                spans.push(Span {
                    start: req.start,
                    end: req.start + req.span,
                    need,
                });
            }
        }
        spans.sort_unstable_by_key(|s| (s.end, s.start));
        Ok(FitOutcome::Measured(Self {
            bounds,
            spans,
            capacity,
        }))
    }

    // Forward lower bounds from the other tracks' maxima; backward caps
    // from the other tracks' floors. One pass suffices for soundness: search
    // never assumes these necessary bounds are sufficient.
    fn narrow(&self, bands: &mut [Band], total: Band) -> Result<bool, Error> {
        for (i, span) in self.spans.iter().enumerate() {
            check_cancellation(i)?;
            if !raise(&mut bands[span.start..span.end], span.need)? {
                return Ok(false);
            }
        }
        if !raise(bands, total.lo)? {
            return Ok(false);
        }
        let floor: i128 = bands.iter().map(|b| i128::from(b.lo)).sum();
        if floor > i128::from(total.hi) {
            return Ok(false);
        }
        let room = total.hi - checked(floor)?;
        for band in bands {
            band.hi = band.hi.min(band.lo + room);
            if band.hi < band.lo {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // Minimum interval cover with box bounds: in increasing end order fill
    // the rightmost available capacity. Moving an earlier grant right within
    // this interval cannot hurt any later interval that used that grant.
    fn minimum(&self, bands: &[Band], cap: i64) -> Result<Option<Vec<i64>>, Error> {
        let mut sizes = buffer(bands.len())?;
        sizes.extend(bands.iter().map(|b| b.lo));
        let mut total = sum(&sizes);
        if total > i128::from(cap) {
            return Ok(None);
        }
        for (i, span) in self.spans.iter().enumerate() {
            check_cancellation(i)?;
            let mut deficit = i128::from(span.need) - sum(&sizes[span.start..span.end]);
            if deficit <= 0 {
                continue;
            }
            total += deficit;
            if total > i128::from(cap) {
                return Ok(None);
            }
            for j in (span.start..span.end).rev() {
                check_cancellation(j)?;
                let grant = (bands[j].hi - sizes[j]).min(checked(deficit)?);
                sizes[j] += grant;
                deficit -= i128::from(grant);
                if deficit == 0 {
                    break;
                }
            }
            if deficit > 0 {
                return Ok(None);
            }
        }
        Ok(Some(sizes))
    }
}

fn raise(bands: &mut [Band], need: i64) -> Result<bool, Error> {
    let allowed_loss = bands.iter().map(|b| i128::from(b.hi)).sum::<i128>() - i128::from(need);
    if allowed_loss < 0 {
        return Ok(false);
    }
    for (i, band) in bands.iter_mut().enumerate() {
        check_cancellation(i)?;
        band.lo = band
            .lo
            .max(checked((i128::from(band.hi) - allowed_loss).max(0))?);
    }
    Ok(true)
}

#[derive(Clone, Copy)]
struct Link {
    col: usize,
    row: usize,
    ratio: f64,
}

impl Link {
    // Same forward operation as aspect_quanta. Scaling to CSS pixels and
    // back by a power of two is exact for every nonzero rounded result.
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "width < 2^42; rounded nonnegative height saturated at the first impossible quantum"
    )]
    fn height(self, width: i64) -> i64 {
        ((width as f64 / self.ratio).round_ties_even() as i64).min(LIMIT + 1)
    }
}

// First width in the box satisfying a monotone predicate. The caller checks
// the end points; no approximate inverse or tie correction is needed.
fn first(mut band: Band, predicate: impl Fn(i64) -> bool) -> i64 {
    while band.lo < band.hi {
        let mid = band.lo + (band.hi - band.lo) / 2;
        if predicate(mid) {
            band.hi = mid;
        } else {
            band.lo = mid + 1;
        }
    }
    band.lo
}

fn project(links: &[Link], x: &mut [Band], y: &mut [Band]) -> Result<bool, Error> {
    for (i, &link) in links.iter().enumerate() {
        check_cancellation(i)?;
        let width = &mut x[link.col];
        let height = &mut y[link.row];
        let low = link.height(width.lo);
        let high = link.height(width.hi);
        if low > height.hi || high < height.lo {
            return Ok(false);
        }
        if low < height.lo {
            width.lo = first(*width, |w| link.height(w) >= height.lo);
        }
        if high > height.hi {
            width.hi = first(*width, |w| link.height(w) > height.hi) - 1;
        }
        if width.lo > width.hi {
            return Ok(false);
        }
        height.lo = link.height(width.lo);
        height.hi = link.height(width.hi);
    }
    Ok(true)
}
// Bound both totals together even when many providers can trade width.
// For each provider sandwich the sum of its rows between affine functions
// in fixed point. Spend free width on the steepest upper lines to bound the
// minimum width; spend height on the shallowest lower lines for the converse.
// This relaxation can only discard boxes, never produce an assignment.
const SCALE: i128 = 1 << 42;

fn rate_overflow() -> Error {
    Error::Render("Canvas joint aspect rate overflowed".into())
}

#[derive(Default)]
struct Rate {
    column: usize,
    low: i128,
    high: i128,
    room: i64,
}

// With r=p/q in lowest terms the unrounded height lies on a 1/p
// lattice. Below 2^42 a binary64 division errs by less than 2^-10,
// so if p < 2^9 it cannot turn a non-tie into a half-integer tie.
const DIVISION_ERROR: i128 = SCALE >> 10;

#[expect(
    clippy::cast_possible_truncation,
    reason = "only integral binary64 values below 2^9 are converted"
)]
fn lattice(ratio: f64) -> Option<i128> {
    let bits = ratio.to_bits();
    let significand = (bits & ((1 << 52) - 1)) | (1 << 52);
    let numerator = if ratio.fract() == 0.0 {
        if ratio >= 512.0 {
            return None;
        }
        ratio as i128
    } else {
        i128::from(significand >> significand.trailing_zeros())
    };
    (numerator * DIVISION_ERROR < SCALE / 2).then_some(numerator)
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "binary scaling is exact; rounding outward encloses the true reciprocal"
)]
fn rates(ratio: f64) -> (i128, i128, i128) {
    let scaled = SCALE as f64 / ratio;
    let error = lattice(ratio).map_or(SCALE / 2 + DIVISION_ERROR, |p| {
        (SCALE * (p / 2) + p - 1) / p
    });
    if ratio.to_bits().trailing_zeros() >= 52 && scaled >= 1.0 {
        return (scaled as i128, scaled as i128, error);
    }
    (
        scaled.next_down().floor() as i128,
        scaled.next_up().ceil() as i128,
        error,
    )
}

// At an odd total, one row is odd: it cannot attain the half-quantum
// allowance of an even lattice. Exceeding the total by one also pays
// this charge. Fixed rows have already paid their exact cost.
struct Parity {
    odd: bool,
    charge: i128,
}

impl Parity {
    fn new(total: i128) -> Self {
        Self {
            odd: total & 1 != 0,
            charge: SCALE / 2,
        }
    }

    fn variable(&mut self, ratio: f64) {
        self.charge = self.charge.min(match lattice(ratio) {
            Some(p) if p % 2 == 0 => SCALE / p,
            _ => 0,
        });
    }

    fn bound(&self) -> i128 {
        if self.odd {
            self.charge
        } else {
            0
        }
    }
}

// At a required total, price every extra quantum at the marginal rate
// of the cheapest fill. Any grant to a more expensive provider, or any
// unspent cheaper capacity, must fit the remaining height above that fill.
fn price_floor(
    rates: &[Rate],
    x: &mut [Band],
    mut required: i64,
    mut room: i128,
) -> Result<bool, Error> {
    let mut price = 0;
    for rate in rates {
        if required == 0 {
            break;
        }
        let grant = required.min(rate.room);
        price = rate.low;
        if grant != 0 && price > room / i128::from(grant) {
            return Ok(false);
        }
        room -= price * i128::from(grant);
        required -= grant;
    }
    if required != 0 {
        return Ok(false);
    }
    for (i, rate) in rates.iter().enumerate() {
        check_cancellation(i)?;
        let difference = (rate.low - price).abs();
        if difference > 0 {
            let bound = checked((room / difference).min(i128::from(rate.room)))?;
            let band = &mut x[rate.column];
            if rate.low > price {
                band.hi = band.lo + bound;
            } else {
                band.lo = band.hi - bound;
            }
        }
    }
    Ok(true)
}

fn couple_totals(
    links: &[Link],
    x: &mut [Band],
    y: &[Band],
    width: &mut Band,
    height: Band,
) -> Result<bool, Error> {
    let mut slopes: Vec<Rate> = buffer(x.len())?;
    slopes.resize_with(x.len(), Rate::default);
    let mut base = 0;
    for (i, (band, rate)) in x.iter().zip(&mut slopes).enumerate() {
        rate.column = i;
        base += band.lo;
        rate.room = band.hi - band.lo;
    }
    let mut parity = Parity::new(i128::from(height.hi));
    let mut lower = 0;
    let mut upper = 0_i128;
    let mut links = links.iter().peekable();
    for (i, row) in y.iter().enumerate() {
        check_cancellation(i)?;
        if let Some(link) = links.next_if(|link| link.row == i) {
            let rate = &mut slopes[link.col];
            if rate.room > 0 {
                parity.variable(link.ratio);
                let (low, high, error) = rates(link.ratio);
                let floor = i128::from(x[link.col].lo);
                lower += low * floor - error;
                upper = (upper + high * floor + error).min(i128::from(LIMIT) * SCALE);
                rate.low = rate.low.checked_add(low).ok_or_else(rate_overflow)?;
                rate.high = rate.high.checked_add(high).ok_or_else(rate_overflow)?;
                continue;
            }
        }
        parity.odd ^= row.lo & 1 != 0;
        lower += i128::from(row.lo) * SCALE;
        upper = (upper + i128::from(row.hi) * SCALE).min(i128::from(LIMIT) * SCALE);
    }

    let mut missing = i128::from(height.lo) * SCALE - upper;
    if missing > 0 {
        slopes.sort_unstable_by_key(|rate| std::cmp::Reverse(rate.high));
        let mut used = base;
        for rate in &slopes {
            if rate.high == 0 {
                return Ok(false);
            }
            let grant = i128::from(rate.room).min(1 + (missing - 1) / rate.high);
            used += checked(grant)?;
            if used > width.hi {
                return Ok(false);
            }
            if grant == 1 + (missing - 1) / rate.high {
                missing = 0;
                break;
            }
            missing -= grant * rate.high;
        }
        if missing > 0 {
            return Ok(false);
        }
        width.lo = width.lo.max(used);
    }
    let mut room = i128::from(height.hi) * SCALE - lower - parity.bound();
    if room < 0 {
        return Ok(false);
    }
    slopes.sort_unstable_by_key(|rate| rate.low);
    if !price_floor(&slopes, x, width.lo - base, room)? {
        return Ok(false);
    }
    let mut used = base;
    for rate in slopes {
        let grant = if rate.low == 0 {
            i128::from(rate.room)
        } else {
            i128::from(rate.room).min(room / rate.low)
        };
        used += checked(grant)?;
        if used >= width.hi {
            return Ok(true);
        }
        if grant < i128::from(rate.room) {
            break;
        }
        room -= grant * rate.low;
    }
    width.hi = used;
    Ok(width.lo <= width.hi)
}

// Project each vertical demand separately too. A cheap provider outside the
// span cannot pay its deficit. The smallest column interval containing the
// providers must cover this cost, even for permutations or holes. This keeps
// disjoint spans additive in the ordinary interval cover.
fn project_spans(columns: &mut Cover, rows: &Cover, links: &[Link]) -> Result<bool, Error> {
    if rows.spans.is_empty() {
        return Ok(true);
    }
    let mut heights = copy(&rows.bounds)?;
    if !project(links, &mut columns.bounds, &mut heights)? {
        return Ok(false);
    }
    let mut rates_by_column: Vec<i128> = buffer(columns.bounds.len())?;
    rates_by_column.resize(columns.bounds.len(), 0);
    fit::reserve(
        &mut columns.spans,
        rows.spans.len(),
        "Canvas aspect span projections",
    )?;
    for (index, span) in rows.spans.iter().enumerate() {
        check_cancellation(index)?;
        let begin = links.partition_point(|l| l.row < span.start);
        let end = links.partition_point(|l| l.row < span.end);
        let active = &links[begin..end];
        if active.is_empty() {
            continue;
        }
        let mut remaining = i128::from(span.need)
            - heights[span.start..span.end]
                .iter()
                .map(|b| i128::from(b.hi))
                .sum::<i128>();
        let mut first_col = usize::MAX;
        let mut last_col = 0;
        for (position, link) in active.iter().enumerate() {
            check_cancellation(position)?;
            remaining += i128::from(heights[link.row].hi);
            first_col = first_col.min(link.col);
            last_col = last_col.max(link.col);
        }
        if remaining <= 0 {
            continue;
        }
        if first_col == last_col {
            let band = &mut columns.bounds[first_col];
            let fits = |width| {
                active
                    .iter()
                    .map(|&l| i128::from(l.height(width)))
                    .sum::<i128>()
                    >= remaining
            };
            if !fits(band.hi) {
                return Ok(false);
            }
            band.lo = first(*band, fits);
            continue;
        }
        let mut parity = Parity::new(remaining);
        let mut deficit = remaining * SCALE;
        let mut steepest = 0;
        for (position, &link) in active.iter().enumerate() {
            check_cancellation(position)?;
            if deficit <= -SCALE {
                break;
            }
            let band = columns.bounds[link.col];
            if band.lo == band.hi {
                parity.odd ^= link.height(band.lo) & 1 != 0;
                deficit -= i128::from(link.height(band.lo)) * SCALE;
                continue;
            }
            parity.variable(link.ratio);
            let (_, high, error) = rates(link.ratio);
            deficit -= high * i128::from(band.lo) + error;
            let rate = &mut rates_by_column[link.col];
            *rate = rate.checked_add(high).ok_or_else(rate_overflow)?;
            steepest = steepest.max(*rate);
        }
        for link in active {
            rates_by_column[link.col] = 0;
        }
        deficit += parity.bound();
        if deficit > 0 {
            if steepest == 0 {
                return Ok(false);
            }
            let floor = columns.bounds[first_col..=last_col]
                .iter()
                .map(|b| i128::from(b.lo))
                .sum::<i128>();
            let need = floor + 1 + (deficit - 1) / steepest;
            if need > i128::from(columns.capacity) {
                return Ok(false);
            }
            columns.spans.push(Span {
                start: first_col,
                end: last_col + 1,
                need: checked(need)?,
            });
        }
    }
    columns.spans.sort_unstable_by_key(|s| (s.end, s.start));
    Ok(true)
}

struct Model<'a> {
    columns: Cover,
    rows: Cover,
    links: Vec<Link>,
    base: &'a [TrackSpec],
    input: Axis<'a>,
    em: Option<i64>,
    local: &'a [(usize, usize)],
    scope: &'a FitScope,
}

struct Domain {
    x: Vec<Band>,
    y: Vec<Band>,
    width: Band,
    minimum: Vec<i64>,
}

pub(super) struct Solution {
    pub(super) columns: Vec<i64>,
    pub(super) rows: Vec<i64>,
}

impl Model<'_> {
    fn domain(&self, mut x: Vec<Band>, mut width: Band) -> Result<Option<Domain>, Error> {
        let mut y = copy(&self.rows.bounds)?;
        let mut height = Band {
            lo: 0,
            hi: self.rows.capacity,
        };
        if !self.columns.narrow(&mut x, width)?
            || !project(&self.links, &mut x, &mut y)?
            || !self.rows.narrow(&mut y, height)?
            || !project(&self.links, &mut x, &mut y)?
            || !self.columns.narrow(&mut x, width)?
        {
            return Ok(None);
        }
        let Some(heights) = self.rows.minimum(&y, height.hi)? else {
            return Ok(None);
        };
        height.lo = checked(sum(&heights))?;
        let Some(minimum) = self.columns.minimum(&x, width.hi)? else {
            return Ok(None);
        };
        width.lo = width.lo.max(checked(sum(&minimum))?);
        if !couple_totals(&self.links, &mut x, &y, &mut width, height)?
            || !self.columns.narrow(&mut x, width)?
            || !project(&self.links, &mut x, &mut y)?
        {
            return Ok(None);
        }
        Ok(Some(Domain {
            x,
            y,
            width,
            minimum: heights,
        }))
    }

    fn verify(&self, domain: &Domain, columns: Vec<i64>) -> Result<Option<Solution>, Error> {
        let w = sum(&columns);
        if w < i128::from(domain.width.lo) || w > i128::from(domain.width.hi) {
            return Ok(None);
        }
        let mut y = copy(&domain.y)?;
        for (i, &link) in self.links.iter().enumerate() {
            check_cancellation(i)?;
            let value = link.height(columns[link.col]);
            let band = &mut y[link.row];
            if value < band.lo || value > band.hi {
                return Ok(None);
            }
            *band = Band::fixed(value);
        }
        Ok(self
            .rows
            .minimum(&y, self.rows.capacity)?
            .map(|rows| Solution { columns, rows }))
    }
}
// The interval relaxation may give each aspect row an independent size.
// Try to realize that cover, then split only where a provider can change
// a row. Once no such link remains the two greedy covers are exact.
#[derive(Clone, Copy)]
enum Goal {
    Hard,
    Surplus,
}

struct Decision {
    column: usize,
    old: Band,
    other: Option<Band>,
}

impl Model<'_> {
    fn proposal(&self, domain: &Domain, goal: Goal, lift: bool) -> Result<Option<Vec<i64>>, Error> {
        let mut x = copy(&domain.x)?;
        if lift {
            let mut y = copy(&domain.y)?;
            for &link in &self.links {
                y[link.row].lo = domain.minimum[link.row];
            }
            if !project(&self.links, &mut x, &mut y)? {
                return Ok(None);
            }
        }
        let Some(mut minimum) = self.columns.minimum(&x, domain.width.hi)? else {
            return Ok(None);
        };
        let total = match goal {
            Goal::Hard => domain.width.lo.max(checked(sum(&minimum))?),
            Goal::Surplus => domain.width.hi,
        };
        let mut base = copy(self.base)?;
        for (track, &band) in base.iter_mut().zip(&x) {
            if matches!(goal, Goal::Hard) && track.sizing == TrackSizing::Weight {
                track.weight = 1.0;
            }
            band.restrict(track);
        }
        let gaps = checked(i128::from(self.input.gap) * (x.len() - 1) as i128)?;
        let total_with_gaps = total + gaps;
        if let FitOutcome::Measured(result) = allocate_grid_axis(
            &base,
            self.input.requests,
            total_with_gaps,
            [0, 0],
            self.input.gap,
            self.em,
            self.local,
            false,
            self.scope,
        )? {
            if result.trailing_slack == 0 {
                return Ok(Some(result.sizes));
            }
        }
        // Equal span raising can overspend on overlapping spans. Seed the
        // ordinary allocator with the exact interval cover in that case.
        for (track, &lo) in base.iter_mut().zip(&minimum) {
            track.min = lo;
            track.preferred = track.preferred.max(lo);
        }
        if let FitOutcome::Measured(result) = allocate_grid_axis(
            &base,
            self.input.requests,
            total_with_gaps,
            [0, 0],
            self.input.gap,
            self.em,
            self.local,
            false,
            self.scope,
        )? {
            minimum = result.sizes;
        }
        // A coupled *hard* lower bound can require growing non-stretching
        // providers. This is not a surplus grant.
        let mut remaining = total - checked(sum(&minimum))?;
        for (size, band) in minimum.iter_mut().zip(&x).rev() {
            let extra = remaining.min(band.hi - *size);
            *size += extra;
            remaining -= extra;
        }
        Ok((remaining == 0).then_some(minimum))
    }

    fn search(
        &self,
        mut bands: Vec<Band>,
        mut desired: Band,
        goal: Goal,
    ) -> Result<Option<Solution>, Error> {
        let mut stack: Vec<Decision> = Vec::new();
        let mut best = None;
        loop {
            crate::operation::checkpoint()?;
            if let Some(domain) = self.domain(copy(&bands)?, desired)? {
                let bound = match goal {
                    Goal::Hard => domain.width.lo,
                    Goal::Surplus => domain.width.hi,
                };
                for lift in [false, true] {
                    let Some(columns) = self.proposal(&domain, goal, lift)? else {
                        continue;
                    };
                    if let Some(solution) = self.verify(&domain, columns)? {
                        let cost = checked(sum(&solution.columns))?;
                        best = Some(solution);
                        match goal {
                            Goal::Hard => desired.hi = cost - 1,
                            Goal::Surplus => desired.lo = cost + 1,
                        }
                        break;
                    }
                }
                if desired.lo > desired.hi {
                    break;
                }
                if (desired.lo..=desired.hi).contains(&bound) {
                    let mut choice = None;
                    for (i, &link) in self.links.iter().enumerate() {
                        check_cancellation(i)?;
                        let band = domain.x[link.col];
                        let variation = link.height(band.hi) - link.height(band.lo);
                        if variation > 0 && choice.is_none_or(|(max, _)| variation > max) {
                            choice = Some((variation, link));
                        }
                    }
                    if let Some((_, link)) = choice {
                        let column = link.col;
                        let band = domain.x[column];
                        let mid = band.lo + (band.hi - band.lo) / 2;
                        let mut left = Band {
                            lo: band.lo,
                            hi: mid,
                        };
                        let mut right = Band {
                            lo: mid + 1,
                            hi: band.hi,
                        };
                        if link.height(mid) < domain.minimum[link.row] {
                            std::mem::swap(&mut left, &mut right);
                        }
                        fit::reserve_growth(&mut stack, 1, "Canvas aspect decisions")?;
                        stack.push(Decision {
                            column,
                            old: bands[column],
                            other: Some(right),
                        });
                        bands[column] = left;
                        continue;
                    }
                }
            }
            loop {
                let Some(top) = stack.last_mut() else {
                    return Ok(best);
                };
                if let Some(other) = top.other.take() {
                    bands[top.column] = other;
                    break;
                }
                bands[top.column] = top.old;
                stack.pop();
            }
        }
        Ok(best)
    }
}
impl Model<'_> {
    // When a shared height cap clips several grants, preserve the largest
    // common fraction of the ordinary rounded grants at the best occupancy.
    // These componentwise floors are nested (unlike Hamilton shares recomputed
    // for smaller totals). Only the feasible set is searched, never roots.
    fn rebalance(
        &self,
        bands: &[Band],
        desired: Band,
        hard: &[i64],
        target: &[i64],
    ) -> Result<Option<Solution>, Error> {
        let mut best = if let Some(full) =
            self.search(copy(bands)?, Band::fixed(desired.hi), Goal::Surplus)?
        {
            full
        } else if desired.lo < desired.hi {
            let Some(partial) = self.search(
                copy(bands)?,
                Band {
                    hi: desired.hi - 1,
                    ..desired
                },
                Goal::Surplus,
            )?
            else {
                return Ok(None);
            };
            partial
        } else {
            return Ok(None);
        };
        let total = Band::fixed(checked(sum(&best.columns))?);
        let scale = target
            .iter()
            .zip(hard)
            .map(|(t, h)| t - h)
            .max()
            .unwrap_or(0);
        // The best occupancy can require moving even a hard grant.
        let mut lo = if best.columns.iter().zip(hard).all(|(b, h)| b >= h) {
            0
        } else {
            -1
        };
        let mut hi = scale;
        while lo < hi {
            let mid = lo + (hi - lo + 1) / 2;
            let mut trial = copy(bands)?;
            for ((band, &floor), &grant) in trial.iter_mut().zip(hard).zip(target) {
                band.lo = floor
                    + checked(
                        i128::from(grant - floor) * i128::from(mid) / i128::from(scale.max(1)),
                    )?;
            }
            if let Some(solution) = self.search(trial, total, Goal::Surplus)? {
                best = solution;
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        Ok(Some(best))
    }

    fn settle(&self, full: bool) -> Result<Option<Solution>, Error> {
        let bounds = Band {
            lo: 0,
            hi: self.columns.capacity,
        };
        let Some(domain) = self.domain(copy(&self.columns.bounds)?, bounds)? else {
            return Ok(None);
        };
        // Start with ordinary equal capped span raising on top of all
        // necessary per-track bounds. Keep this hard vector whenever it fits.
        let mut base = copy(self.base)?;
        for (track, &band) in base.iter_mut().zip(&domain.x) {
            band.restrict(track);
        }
        let mut hard = None;
        if let FitOutcome::Measured(tracks) = grid_hard_minima(
            &base,
            self.input.requests,
            self.input.gap,
            self.em,
            self.local,
            self.scope,
        )? {
            let mut sizes = buffer(tracks.len())?;
            sizes.extend(tracks.iter().map(|t| t.min));
            hard = self.verify(&domain, sizes)?;
        }
        let hard = if let Some(solution) = hard {
            solution
        } else if let Some(solution) = self.search(copy(&domain.x)?, domain.width, Goal::Hard)? {
            solution
        } else {
            return Ok(None);
        };

        // Soft demand and weights act only on the residual, never on the
        // hard cover. A constrained height may clip individual shares or
        // the total. Try ordinary rounded shares before moving any provider.
        for (track, &size) in base.iter_mut().zip(&hard.columns) {
            track.min = size;
            track.preferred = track.preferred.max(size);
        }
        let mut bands = copy(&domain.x)?;
        let total = self
            .input
            .total
            .map(|total| total - (self.columns.capacity - domain.width.hi));
        let mut desired = domain.width;
        if full {
            desired.lo = bounds.hi;
            if desired.lo > desired.hi {
                return Ok(None);
            }
        }
        let allocate = |tracks: &[TrackSpec]| {
            allocate_grid_axis(
                tracks,
                self.input.requests,
                total,
                [0, 0],
                self.input.gap,
                self.em,
                self.local,
                false,
                self.scope,
            )
        };
        if let FitOutcome::Measured(result) = allocate(&base)? {
            for ((band, track), &size) in bands.iter_mut().zip(&base).zip(&result.sizes) {
                if total.is_none()
                    || !matches!(track.sizing, TrackSizing::Legacy | TrackSizing::Weight)
                {
                    band.hi = band.hi.min(size);
                }
            }
            if total.is_none() {
                desired.hi = desired.hi.min(checked(sum(&result.sizes))?);
            }
            if let Some(solution) = self.verify(&domain, copy(&result.sizes)?)? {
                if !full || sum(&solution.columns) == i128::from(bounds.hi) {
                    return Ok(Some(solution));
                }
            }
            // A shared height cap already clipped the individual upper
            // bounds. Reference the original grants so it does not skew
            // the weights a second time when the providers compete.
            for (track, original) in base.iter_mut().zip(self.base) {
                track.max = original.max;
            }
            if let FitOutcome::Measured(ordinary) = allocate(&base)? {
                return self.rebalance(&bands, desired, &hard.columns, &ordinary.sizes);
            }
            return self.rebalance(&bands, desired, &hard.columns, &result.sizes);
        }
        self.search(bands, desired, Goal::Surplus)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the two grid axes share the column allocator and the unresolved row declarations"
)]
pub(super) fn settle(
    base: &[TrackSpec],
    columns: Axis<'_>,
    rows: Axis<'_>,
    row_count: usize,
    declarations: &TrackDeclarations,
    em: Option<i64>,
    local: &[(usize, usize)],
    require_full: bool,
    scope: &FitScope,
) -> Result<FitOutcome<Option<Solution>>, Error> {
    if !super::has_aspect_declaration(declarations)? {
        return Ok(FitOutcome::Measured(None));
    }
    let mut links = Vec::new();
    for (index, &(row, size)) in declarations.entries().iter().enumerate() {
        check_cancellation(index)?;
        if let TrackSizeKind::Aspect {
            opposite_index,
            width_per_height,
        } = size.kind()
        {
            fit::reserve_growth(&mut links, 1, "Canvas aspect links")?;
            links.push(Link {
                col: opposite_index,
                row,
                ratio: width_per_height,
            });
        }
    }
    let mut row_base = base_track_specs(
        declarations,
        row_count,
        "Canvas row tracks",
        ResolvedAspects::PendingRows,
    )?;
    let mut x = match Cover::new(&columns, base, em.is_some(), scope)? {
        FitOutcome::Measured(value) => value,
        FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
    };
    for &link in &links {
        row_base[link.row].max = Some(link.height(x.bounds[link.col].hi));
    }
    let y = match Cover::new(&rows, &row_base, em.is_some(), scope)? {
        FitOutcome::Measured(value) => value,
        FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
    };
    if !project_spans(&mut x, &y, &links)? {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "Canvas aspect span exceeds available tracks",
        )));
    }
    let full = require_full && columns.total.is_some();
    let model = Model {
        columns: x,
        rows: y,
        links,
        base,
        input: columns,
        em,
        local,
        scope,
    };
    let Some(solution) = model.settle(full)? else {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "Canvas aspect tracks cannot preserve both axes' hard requirements",
        )));
    };
    Ok(FitOutcome::Measured(Some(solution)))
}

pub(super) fn apply_floors(base: &mut [TrackSpec], sizes: &[i64]) {
    for (track, &size) in base.iter_mut().zip(sizes) {
        track.min = size;
        track.preferred = track.preferred.max(size);
    }
}
