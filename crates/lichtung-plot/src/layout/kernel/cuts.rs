//! Quantized axis cuts and closed-form linear constraint solving for `Canvas::split`.

use std::cmp::Ordering;

use num_bigint::BigInt;

use crate::layout::fit::{FitFailure, FitOutcome, FitScope};
use crate::layout::kernel::{FitKind, LocalTrackCursor};
use crate::layout::layout_rect::LayoutRectKind;
use crate::layout::{ComponentAddress, LayoutRect, PositionComponent};
use crate::Error;

const ORIGIN_PARITY_X: u8 = 1;
const ORIGIN_PARITY_Y: u8 = 2;

/// Local origin-parity sensitivity observed while quantizing one Canvas layout.
#[derive(Clone, Copy, Default)]
pub(crate) struct OriginParity {
    mask: u8,
}

impl OriginParity {
    pub(crate) const fn mask(self) -> u8 {
        self.mask
    }

    fn mark(&mut self, axis: CutAxisKind) {
        self.mask |= match axis {
            CutAxisKind::Columns => ORIGIN_PARITY_X,
            CutAxisKind::Rows => ORIGIN_PARITY_Y,
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CutAxisKind {
    Columns,
    Rows,
}

impl CutAxisKind {
    const fn cuts_name(self) -> &'static str {
        match self {
            Self::Columns => "x_cuts",
            Self::Rows => "y_cuts",
        }
    }

    const fn track_name(self) -> &'static str {
        match self {
            Self::Columns => "column",
            Self::Rows => "row",
        }
    }

    const fn dimension_name(self) -> &'static str {
        match self {
            Self::Columns => "width",
            Self::Rows => "height",
        }
    }
}

/// One child's raw (pre-interior-inset) requirement on a cut Grid axis.
pub(crate) struct CutRequirement<'a> {
    pub start: usize,
    pub span: usize,
    pub hard: i64,
    pub preferred: i64,
    pub kind: FitKind,
    pub address: &'a ComponentAddress,
}

#[derive(Debug)]
pub(crate) struct CutAxisAllocation {
    /// Total content span `S_q` of the cut axis in layout quanta.
    pub total: i64,
    /// Per-track outer boundaries `(start, end)` relative to the axis origin, in quanta.
    pub tracks: Vec<(i64, i64)>,
    /// Per-track inner body sizes (`end - start - lead - trail`), in quanta.
    pub inner_sizes: Vec<i64>,
    /// True when natural sizing was capped by an upper linear bound (`a < 0`).
    pub upper_clamped: bool,
    /// Maximum feasible content span in quanta when a negative-slope bound exists.
    pub upper_bound: Option<i64>,
}

fn admitted<T>(count: usize) -> Result<Vec<T>, Error> {
    let mut values = Vec::new();
    crate::operation::check()?;
    values
        .try_reserve_exact(count)
        .map_err(|_| Error::Render("cut track allocation failed".into()))?;
    Ok(values)
}

fn checked_i64(value: i128) -> Result<i64, Error> {
    i64::try_from(value)
        .map_err(|_| Error::Render("cut track length overflowed layout quanta".into()))
}

/// Exact signed rational `num / den` with `den > 0`.
#[derive(Clone, Debug)]
struct Rational {
    num: BigInt,
    den: BigInt,
}

impl Rational {
    fn from_i128(value: i128) -> Self {
        Self {
            num: BigInt::from(value),
            den: BigInt::from(1),
        }
    }

    fn zero() -> Self {
        Self::from_i128(0)
    }

    fn one() -> Self {
        Self::from_i128(1)
    }

    /// Decode a finite IEEE 754 binary64 exactly, multiplying by `2^extra_shift`
    /// (`extra_shift = 0` for dimensionless fractions/px, `10` for CSS-pixel quanta).
    fn from_f64_shifted(value: f64, extra_shift: i32) -> Result<Self, Error> {
        let bits = value.to_bits();
        let exponent_bits = ((bits >> 52) & 0x7ff) as u16;
        if exponent_bits == 0x7ff {
            return Err(Error::Render("cut position input must be finite".into()));
        }
        let fraction = bits & 0x000f_ffff_ffff_ffff;
        if exponent_bits == 0 && fraction == 0 {
            return Ok(Self::zero());
        }
        let negative = bits >> 63 != 0;
        let mut sig = if exponent_bits == 0 {
            fraction
        } else {
            (1_u64 << 52) | fraction
        };
        let tz = sig.trailing_zeros();
        sig >>= tz;
        let base_shift = if exponent_bits == 0 {
            -1074
        } else {
            i32::from(exponent_bits) - 1075
        };
        let shift = base_shift + tz.cast_signed() + extra_shift;
        let mut num = BigInt::from(sig);
        if negative {
            num = -num;
        }
        if shift >= 0 {
            Ok(Self {
                num: num << shift.unsigned_abs(),
                den: BigInt::from(1),
            })
        } else {
            Ok(Self {
                num,
                den: BigInt::from(1_u8) << shift.unsigned_abs(),
            })
        }
    }

    fn is_zero(&self) -> bool {
        self.num == BigInt::ZERO
    }

    fn is_positive(&self) -> bool {
        self.num > BigInt::ZERO
    }

    fn is_negative(&self) -> bool {
        self.num < BigInt::ZERO
    }

    fn add(&self, other: &Self) -> Self {
        if self.den == other.den {
            Self {
                num: &self.num + &other.num,
                den: self.den.clone(),
            }
        } else {
            Self {
                num: &self.num * &other.den + &other.num * &self.den,
                den: &self.den * &other.den,
            }
        }
    }

    fn sub(&self, other: &Self) -> Self {
        if self.den == other.den {
            Self {
                num: &self.num - &other.num,
                den: self.den.clone(),
            }
        } else {
            Self {
                num: &self.num * &other.den - &other.num * &self.den,
                den: &self.den * &other.den,
            }
        }
    }

    fn mul_i128(&self, factor: i128) -> Self {
        Self {
            num: &self.num * BigInt::from(factor),
            den: self.den.clone(),
        }
    }

    fn div(&self, other: &Self) -> Result<Self, Error> {
        if other.is_zero() {
            return Err(Error::Render("cut rational division by zero".into()));
        }
        let mut num = &self.num * &other.den;
        let mut den = &self.den * &other.num;
        if den < BigInt::ZERO {
            num = -num;
            den = -den;
        }
        Ok(Self { num, den })
    }

    fn floor_bigint(&self) -> BigInt {
        let q = &self.num / &self.den;
        let r = &self.num % &self.den;
        if r < BigInt::ZERO {
            q - 1_u8
        } else {
            q
        }
    }

    fn ceil_bigint(&self) -> BigInt {
        let q = &self.num / &self.den;
        let r = &self.num % &self.den;
        if r > BigInt::ZERO {
            q + 1_u8
        } else {
            q
        }
    }

    fn floor_i64(&self) -> Result<i64, Error> {
        i64::try_from(&self.floor_bigint())
            .map_err(|_| Error::Render("cut linear bound overflowed layout quanta".into()))
    }

    fn ceil_i64(&self) -> Result<i64, Error> {
        i64::try_from(&self.ceil_bigint())
            .map_err(|_| Error::Render("cut linear bound overflowed layout quanta".into()))
    }

    fn round_nearest_even_parts(&self) -> Result<(i64, bool), Error> {
        let q = &self.num / &self.den;
        let r = &self.num % &self.den;
        let twice_r = r.magnitude() << 1_u8;
        let d_mag = self.den.magnitude();
        let order = twice_r.cmp(d_mag);
        let half = order == Ordering::Equal;
        let away = match order {
            Ordering::Less => false,
            Ordering::Greater => true,
            Ordering::Equal => q.magnitude().bit(0),
        };
        let rounded = if away {
            if self.num > BigInt::ZERO {
                q + 1_u8
            } else {
                q - 1_u8
            }
        } else {
            q
        };
        let value = i64::try_from(&rounded)
            .map_err(|_| Error::Render("cut position overflowed layout quanta".into()))?;
        Ok((value, half))
    }

    fn round_origin_i64(&self, axis: CutAxisKind, parity: &mut OriginParity) -> Result<i64, Error> {
        let (value, half) = self.round_nearest_even_parts()?;
        if half {
            parity.mark(axis);
        }
        Ok(value)
    }
}

impl PartialEq for Rational {
    fn eq(&self, other: &Self) -> bool {
        (&self.num * &other.den) == (&other.num * &self.den)
    }
}

impl Eq for Rational {}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.num * &other.den).cmp(&(&other.num * &self.den))
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct DecodedCut {
    fraction: Rational,
    offset_q: Rational,
}

impl DecodedCut {
    fn decode(cut: PositionComponent) -> Result<Self, Error> {
        let (fraction, offset) = cut.components();
        Ok(Self {
            fraction: Rational::from_f64_shifted(fraction, 0)?,
            offset_q: Rational::from_f64_shifted(offset, 10)?,
        })
    }

    fn quantize(
        &self,
        axis: CutAxisKind,
        origin_q: i64,
        span_q: i64,
        parity: &mut OriginParity,
    ) -> Result<i64, Error> {
        Rational::from_i128(i128::from(origin_q))
            .add(&self.fraction.mul_i128(i128::from(span_q)))
            .add(&self.offset_q)
            .round_origin_i64(axis, parity)
    }
}

fn describe_bound_source(axis_name: &str, source: (usize, Option<usize>)) -> String {
    match source {
        (i, None) => format!("{axis_name}[{i}]"),
        (i, Some(j)) => format!("{axis_name}[{i}] and {axis_name}[{j}]"),
    }
}

fn validate_open_interval(axis_name: &str, decoded: &[(Rational, Rational)]) -> Result<(), Error> {
    // Check whether an open positive content span S > 0 satisfies 0 < c_0 < ... < c_{k-1} < S.
    let mut lower: Option<(Rational, (usize, Option<usize>))> = None;
    let mut upper: Option<(Rational, (usize, Option<usize>))> = None;
    let mut apply_strict_positive =
        |rate: Rational, constant: Rational, tag: (usize, Option<usize>)| -> Result<(), Error> {
            // Require rate * S + constant > 0  <=>  rate * S > -constant.
            if rate.is_positive() {
                let bound = Rational::zero().sub(&constant).div(&rate)?;
                if bound.is_positive() && lower.as_ref().is_none_or(|(current, _)| bound > *current)
                {
                    lower = Some((bound, tag));
                }
            } else if rate.is_negative() {
                let bound = Rational::zero().sub(&constant).div(&rate)?;
                if upper.as_ref().is_none_or(|(current, _)| bound < *current) {
                    upper = Some((bound, tag));
                }
            }
            Ok(())
        };
    apply_strict_positive(decoded[0].0.clone(), decoded[0].1.clone(), (0, None))?;
    for index in 1..decoded.len() {
        crate::operation::check()?;
        let df = decoded[index].0.sub(&decoded[index - 1].0);
        let do_ = decoded[index].1.sub(&decoded[index - 1].1);
        apply_strict_positive(df, do_, (index - 1, Some(index)))?;
    }
    let last = decoded.len() - 1;
    apply_strict_positive(
        Rational::one().sub(&decoded[last].0),
        Rational::zero().sub(&decoded[last].1),
        (last, None),
    )?;
    if let Some((hi, hi_tag)) = &upper {
        if !hi.is_positive() {
            return Err(Error::Data(
                format!(
                    "Canvas::split {} cannot fit inside a positive content span",
                    describe_bound_source(axis_name, *hi_tag)
                )
                .into(),
            ));
        }
        if let Some((lo, lo_tag)) = &lower {
            if lo >= hi {
                return Err(Error::Data(
                    format!(
                        "Canvas::split {} conflict with {} for every content span",
                        describe_bound_source(axis_name, *lo_tag),
                        describe_bound_source(axis_name, *hi_tag),
                    )
                    .into(),
                ));
            }
        }
    }
    Ok(())
}

/// Validate declared cuts on one axis at `Canvas::split` construction.
///
/// Preserves declaration order and rejects cuts that are out of bounds,
/// coincident, inverted, or jointly infeasible for every positive span.
pub(crate) fn validate_cuts(axis_name: &str, cuts: &[PositionComponent]) -> Result<(), Error> {
    if cuts.is_empty() {
        return Ok(());
    }
    let mut decoded = admitted(cuts.len())?;
    for (index, &cut) in cuts.iter().enumerate() {
        crate::operation::check()?;
        let (f, o) = cut.components();
        let fraction = Rational::from_f64_shifted(f, 0).map_err(|_| {
            Error::Data(format!("Canvas::split {axis_name}[{index}] must be finite").into())
        })?;
        let offset = Rational::from_f64_shifted(o, 0).map_err(|_| {
            Error::Data(format!("Canvas::split {axis_name}[{index}] must be finite").into())
        })?;
        if !fraction.is_positive() && !offset.is_positive() {
            return Err(Error::Data(
                format!(
                    "Canvas::split {axis_name}[{index}] lies at or before the parent content start"
                )
                .into(),
            ));
        }
        let one_minus_f = Rational::one().sub(&fraction);
        if !one_minus_f.is_positive() && !offset.is_negative() {
            return Err(Error::Data(
                format!(
                    "Canvas::split {axis_name}[{index}] lies at or beyond the parent content end"
                )
                .into(),
            ));
        }
        decoded.push((fraction, offset));
    }
    for index in 1..decoded.len() {
        crate::operation::check()?;
        let df = decoded[index].0.sub(&decoded[index - 1].0);
        let do_ = decoded[index].1.sub(&decoded[index - 1].1);
        if df.is_zero() && do_.is_zero() {
            return Err(Error::Data(
                format!(
                    "Canvas::split {axis_name}[{}] and {axis_name}[{index}] are coincident",
                    index - 1
                )
                .into(),
            ));
        }
        if !df.is_positive() && !do_.is_positive() {
            return Err(Error::Data(
                format!(
                    "Canvas::split {axis_name}[{}] and {axis_name}[{index}] are inverted",
                    index - 1
                )
                .into(),
            ));
        }
    }
    validate_open_interval(axis_name, &decoded)
}

/// Whether growing the cut axis span strictly increases the span covering `start..start+span`.
pub(crate) fn cut_span_positive_slope(
    cuts: &[PositionComponent],
    start: usize,
    span: usize,
) -> bool {
    if cuts.is_empty() {
        return true;
    }
    let end = start + span - 1;
    let Ok(f_start) = (if start == 0 {
        Ok(Rational::zero())
    } else {
        Rational::from_f64_shifted(cuts[start - 1].get_fraction(), 0)
    }) else {
        return false;
    };
    let Ok(f_end) = (if end == cuts.len() {
        Ok(Rational::one())
    } else {
        Rational::from_f64_shifted(cuts[end].get_fraction(), 0)
    }) else {
        return false;
    };
    f_end > f_start
}

struct AxisConstraint<'a> {
    start: usize,
    end: usize,
    hard_total: i128,
    pref_total: i128,
    kind: FitKind,
    address: &'a ComponentAddress,
    slope: Rational,
    constant: Rational,
    is_track: bool,
}

struct BoundOwner<'a> {
    kind: FitKind,
    address: &'a ComponentAddress,
    start: usize,
    end: usize,
}

fn quantize_ordered_cuts(
    axis: CutAxisKind,
    decoded: &[DecodedCut],
    origin_q: i64,
    span_q: i64,
    scope: &FitScope,
    parity: &mut OriginParity,
) -> Result<FitOutcome<Vec<i128>>, Error> {
    let cuts_name = axis.cuts_name();
    let mut rel_cuts = admitted(decoded.len())?;
    for (index, cut) in decoded.iter().enumerate() {
        crate::operation::check()?;
        let abs_q = cut.quantize(axis, origin_q, span_q, parity)?;
        let rel_q = i128::from(abs_q) - i128::from(origin_q);
        if rel_q <= 0 || rel_q >= i128::from(span_q) {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                format!("Canvas {cuts_name}[{index}] lies outside the parent content span"),
            )));
        }
        rel_cuts.push(rel_q);
    }
    for index in 1..rel_cuts.len() {
        crate::operation::check()?;
        match rel_cuts[index].cmp(&rel_cuts[index - 1]) {
            Ordering::Equal => {
                return Ok(FitOutcome::Miss(scope.failure(
                    FitKind::TrackOrResidual,
                    format!(
                        "Canvas {cuts_name}[{}] and {cuts_name}[{index}] coincide",
                        index - 1
                    ),
                )));
            }
            Ordering::Less => {
                return Ok(FitOutcome::Miss(scope.failure(
                    FitKind::TrackOrResidual,
                    format!(
                        "Canvas {cuts_name}[{}] and {cuts_name}[{index}] are inverted",
                        index - 1
                    ),
                )));
            }
            Ordering::Greater => {}
        }
    }
    Ok(FitOutcome::Measured(rel_cuts))
}

#[expect(
    clippy::too_many_arguments,
    reason = "evaluation consumes exact axis identity, decoded cuts, origin, span, gap, gutters, and ordered requirements"
)]
fn evaluate_at_span(
    axis: CutAxisKind,
    decoded: &[DecodedCut],
    origin_q: i64,
    span_q: i64,
    gap_q: i64,
    insets: &[[i64; 2]],
    children: &[CutRequirement<'_>],
    order: &[usize],
    scope: &FitScope,
    upper_clamped: bool,
    parity: &mut OriginParity,
) -> Result<FitOutcome<CutAxisAllocation>, Error> {
    if span_q <= 0 {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            format!("Canvas {} have no positive content span", axis.cuts_name()),
        )));
    }
    let rel_cuts = match quantize_ordered_cuts(axis, decoded, origin_q, span_q, scope, parity)? {
        FitOutcome::Measured(cuts) => cuts,
        FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
    };
    let cuts_name = axis.cuts_name();
    let track_name = axis.track_name();
    let half_before = gap_q / 2;
    let half_after = gap_q - half_before;
    let track_count = decoded.len() + 1;
    let mut tracks = admitted(track_count)?;
    let mut inner_sizes = admitted(track_count)?;
    for track in 0..track_count {
        crate::operation::check()?;
        let start = if track == 0 {
            0_i128
        } else {
            rel_cuts[track - 1] + i128::from(half_after)
        };
        let end = if track == decoded.len() {
            i128::from(span_q)
        } else {
            rel_cuts[track] - i128::from(half_before)
        };
        let span = end - start;
        if span <= 0 {
            let reason = if track == 0 {
                format!("Canvas {cuts_name}[0] leaves no space for {track_name} 0 after half-gap")
            } else if track == decoded.len() {
                format!(
                    "Canvas {cuts_name}[{}] leaves no space for {track_name} {track} after half-gap",
                    track - 1
                )
            } else {
                format!(
                    "Canvas {cuts_name}[{}] and {cuts_name}[{track}] leave no space for {track_name} {track} after gap",
                    track - 1
                )
            };
            return Ok(FitOutcome::Miss(
                scope.failure(FitKind::TrackOrResidual, reason),
            ));
        }
        let inner = span - i128::from(insets[track][0]) - i128::from(insets[track][1]);
        if inner < 1 {
            return Ok(FitOutcome::Miss(scope.failure(
                FitKind::TrackOrResidual,
                format!(
                    "Canvas {track_name} {track} has insufficient cut span for its measured gutters"
                ),
            )));
        }
        tracks.push((checked_i64(start)?, checked_i64(end)?));
        inner_sizes.push(checked_i64(inner)?);
    }
    let mut least_miss = None;
    for &index in order {
        crate::operation::check()?;
        let child = &children[index];
        let end = child.start + child.span - 1;
        let outer_span = i128::from(tracks[end].1) - i128::from(tracks[child.start].0);
        let allocated =
            outer_span - i128::from(insets[child.start][0]) - i128::from(insets[end][1]);
        if allocated < i128::from(child.hard) {
            let failure = FitScope::new(child.address, scope.ordinal).failure(
                child.kind,
                format!(
                    "Canvas {track_name} {}..{} cannot satisfy its hard requirement",
                    child.start,
                    child.start + child.span
                ),
            );
            FitFailure::retain_least(&mut least_miss, failure);
        }
    }
    if let Some(failure) = least_miss {
        return Ok(FitOutcome::Miss(failure));
    }
    Ok(FitOutcome::Measured(CutAxisAllocation {
        total: span_q,
        tracks,
        inner_sizes,
        upper_clamped,
        upper_bound: None,
    }))
}

fn satisfies_positive_preferences(
    alloc: &CutAxisAllocation,
    constraints: &[AxisConstraint<'_>],
) -> Result<bool, Error> {
    for c in constraints {
        crate::operation::check()?;
        if c.slope.is_positive() {
            let span = i128::from(alloc.tracks[c.end].1) - i128::from(alloc.tracks[c.start].0);
            if span < c.pref_total {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Allocate one Grid axis partitioned by explicit cuts.
///
/// When `total` is `Some(span)`, quantizes every cut with `origin_q` and checks
/// bounds, declaration order, gaps, gutters, and all hard requirements without
/// resizing. When `total` is `None`, solves the closed-form linear bounds on the
/// content span and rechecks all quantized hard constraints with `origin_q`.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "validating cuts, solving exact linear bounds, and verifying quantized hard constraints share one axis model"
)]
pub(crate) fn allocate_cut_axis(
    axis: CutAxisKind,
    cuts: &[PositionComponent],
    origin_q: i64,
    total: Option<i64>,
    gap_q: i64,
    insets: &[[i64; 2]],
    children: &[CutRequirement<'_>],
    declared_em: Option<i64>,
    local_tracks: &[(usize, usize)],
    scope: &FitScope,
    parity: &mut OriginParity,
) -> Result<FitOutcome<CutAxisAllocation>, Error> {
    let track_count = cuts
        .len()
        .checked_add(1)
        .ok_or_else(|| Error::Render("Canvas cut track count overflowed".into()))?;
    if cuts.is_empty()
        || insets.len() != track_count
        || gap_q < 0
        || declared_em.is_some_and(|em| em < 0)
    {
        return Err(Error::Render(
            "Canvas cut axis has invalid topology or spacing".into(),
        ));
    }
    for edges in insets {
        crate::operation::check()?;
        if edges[0] < 0 || edges[1] < 0 {
            return Err(Error::Render(
                "Canvas cut axis has invalid topology or spacing".into(),
            ));
        }
    }
    let mut order = admitted(children.len())?;
    for (index, child) in children.iter().enumerate() {
        crate::operation::check()?;
        if child.span == 0
            || child
                .start
                .checked_add(child.span)
                .is_none_or(|end| end > track_count)
            || child.hard < 0
            || child.preferred < child.hard
        {
            return Err(Error::Render(
                "Canvas cut child has invalid span or requirement".into(),
            ));
        }
        order.push(index);
    }
    order.sort_unstable_by(|&left, &right| children[left].address.cmp(children[right].address));
    for pair in order.windows(2) {
        crate::operation::check()?;
        if children[pair[0]].address == children[pair[1]].address {
            return Err(Error::Render(
                "Canvas cut child address is duplicated".into(),
            ));
        }
    }
    order.sort_unstable_by(|&left, &right| {
        children[left]
            .span
            .cmp(&children[right].span)
            .then_with(|| children[left].address.cmp(children[right].address))
    });

    let mut decoded = admitted(cuts.len())?;
    for &cut in cuts {
        crate::operation::check()?;
        decoded.push(DecodedCut::decode(cut)?);
    }

    if let Some(span_q) = total {
        return evaluate_at_span(
            axis, &decoded, origin_q, span_q, gap_q, insets, children, &order, scope, false, parity,
        );
    }

    let half_before = gap_q / 2;
    let half_after = gap_q - half_before;
    let last_track = decoded.len();
    let linear_span = |start: usize, end: usize| -> (Rational, Rational) {
        let (f_start, o_start) = if start == 0 {
            (Rational::zero(), Rational::zero())
        } else {
            (
                decoded[start - 1].fraction.clone(),
                decoded[start - 1]
                    .offset_q
                    .add(&Rational::from_i128(i128::from(half_after))),
            )
        };
        let (f_end, o_end) = if end == last_track {
            (Rational::one(), Rational::zero())
        } else {
            (
                decoded[end].fraction.clone(),
                decoded[end]
                    .offset_q
                    .sub(&Rational::from_i128(i128::from(half_before))),
            )
        };
        (f_end.sub(&f_start), o_end.sub(&o_start))
    };

    let constraint_count = track_count
        .checked_add(children.len())
        .ok_or_else(|| Error::Render("Canvas cut constraint count overflowed".into()))?;
    let mut constraints = admitted(constraint_count)?;
    let track_pref = i128::from(declared_em.unwrap_or(1).max(1));
    let local_active = !local_tracks.is_empty();
    let mut local = LocalTrackCursor::new(local_tracks);
    for (track, edges) in insets.iter().enumerate() {
        crate::operation::check()?;
        let inset_sum = i128::from(edges[0]) + i128::from(edges[1]);
        let (rate, constant) = linear_span(track, track);
        let pref = if local_active && local.contains(track) {
            1
        } else {
            track_pref
        };
        constraints.push(AxisConstraint {
            start: track,
            end: track,
            hard_total: 1 + inset_sum,
            pref_total: pref + inset_sum,
            kind: FitKind::TrackOrResidual,
            address: &scope.address,
            slope: rate,
            constant,
            is_track: true,
        });
    }
    for &index in &order {
        crate::operation::check()?;
        let child = &children[index];
        let end = child.start + child.span - 1;
        let inset_sum = i128::from(insets[child.start][0]) + i128::from(insets[end][1]);
        let (rate, constant) = linear_span(child.start, end);
        constraints.push(AxisConstraint {
            start: child.start,
            end,
            hard_total: i128::from(child.hard) + inset_sum,
            pref_total: i128::from(child.preferred) + inset_sum,
            kind: child.kind,
            address: child.address,
            slope: rate,
            constant,
            is_track: false,
        });
    }

    let track_name = axis.track_name();
    let mut h_lo = Rational::one();
    let mut h_lo_owner: Option<BoundOwner<'_>> = None;
    let mut h_hi: Option<(Rational, BoundOwner<'_>)> = None;
    let mut fixed_miss = None;

    for c in &constraints {
        crate::operation::check()?;
        let rhs = Rational::from_i128(c.hard_total).sub(&c.constant);
        if c.slope.is_zero() {
            let infeasible = if c.start == 0 && c.end < last_track {
                let end_q = decoded[c.end].quantize(axis, origin_q, 0, parity)?;
                let span = i128::from(end_q) - i128::from(origin_q) - i128::from(half_before);
                span < c.hard_total
            } else if c.start > 0
                && c.end < last_track
                && decoded[c.start - 1].fraction.is_zero()
                && decoded[c.end].fraction.is_zero()
            {
                let start_q = decoded[c.start - 1].quantize(axis, origin_q, 0, parity)?;
                let end_q = decoded[c.end].quantize(axis, origin_q, 0, parity)?;
                let span = i128::from(end_q) - i128::from(start_q) - i128::from(gap_q);
                span < c.hard_total
            } else {
                // Constant span between equal non-zero fractions: rounded difference can
                // exceed exact constant by at most 1 quantum.
                c.constant.add(&Rational::one()) < Rational::from_i128(c.hard_total)
            };
            if infeasible {
                let message = if c.is_track {
                    format!(
                        "Canvas fixed {track_name} {} cannot fit its gap and gutters",
                        c.start
                    )
                } else {
                    format!(
                        "Canvas fixed {track_name} {}..{} cannot satisfy its hard requirement",
                        c.start,
                        c.end + 1
                    )
                };
                FitFailure::retain_least(
                    &mut fixed_miss,
                    FitScope::new(c.address, scope.ordinal).failure(c.kind, message),
                );
            }
        } else if c.slope.is_positive() {
            let bound = rhs.div(&c.slope)?;
            if bound > h_lo {
                h_lo = bound;
                h_lo_owner = Some(BoundOwner {
                    kind: c.kind,
                    address: c.address,
                    start: c.start,
                    end: c.end,
                });
            }
        } else {
            let bound = rhs.div(&c.slope)?;
            if h_hi.as_ref().is_none_or(|(current, _)| bound < *current) {
                h_hi = Some((
                    bound,
                    BoundOwner {
                        kind: c.kind,
                        address: c.address,
                        start: c.start,
                        end: c.end,
                    },
                ));
            }
        }
    }
    if let Some(failure) = fixed_miss {
        return Ok(FitOutcome::Miss(failure));
    }
    if let Some((hi, hi_owner)) = &h_hi {
        if h_lo > *hi {
            let mut least = FitScope::new(hi_owner.address, scope.ordinal).failure(
                hi_owner.kind,
                format!(
                    "Canvas {track_name} {}..{} hard upper bound conflicts with other {track_name} requirements",
                    hi_owner.start,
                    hi_owner.end + 1
                ),
            );
            if let Some(lo_owner) = h_lo_owner {
                let candidate = FitScope::new(lo_owner.address, scope.ordinal).failure(
                    lo_owner.kind,
                    format!(
                        "Canvas {track_name} {}..{} hard lower bound conflicts with {track_name} {}..{} upper bound",
                        lo_owner.start,
                        lo_owner.end + 1,
                        hi_owner.start,
                        hi_owner.end + 1
                    ),
                );
                let mut pair = Some(least);
                FitFailure::retain_least(&mut pair, candidate);
                least = pair.expect("nonempty conflict");
            }
            return Ok(FitOutcome::Miss(least));
        }
    }

    let mut p_lo = h_lo;
    for c in &constraints {
        crate::operation::check()?;
        if c.slope.is_positive() {
            let rhs = Rational::from_i128(c.pref_total).sub(&c.constant);
            let bound = rhs.div(&c.slope)?;
            if bound > p_lo {
                p_lo = bound;
            }
        }
    }

    let (s_exact, upper_clamped) = match &h_hi {
        Some((hi, _)) if p_lo > *hi => (hi.clone(), true),
        _ => (p_lo, false),
    };
    let s_floor = s_exact.floor_i64()?;
    let s_ceil = s_exact.ceil_i64()?;
    // Keep inactive huge upper bounds exact; only an upper bound within representable
    // root dimensions can constrain integer CSS-pixel root rounding.
    let max_root_span = i64::from(u32::MAX) * 1024;
    let raw_upper = h_hi
        .as_ref()
        .and_then(|(hi, _)| i64::try_from(&hi.floor_bigint()).ok())
        .filter(|&limit| limit <= max_root_span);
    let mut floor_feasible = None;

    if s_floor < s_ceil && s_floor >= 1 {
        if let FitOutcome::Measured(mut alloc) = evaluate_at_span(
            axis,
            &decoded,
            origin_q,
            s_floor,
            gap_q,
            insets,
            children,
            &order,
            scope,
            upper_clamped,
            parity,
        )? {
            alloc.upper_bound = raw_upper;
            if upper_clamped || satisfies_positive_preferences(&alloc, &constraints)? {
                return Ok(FitOutcome::Measured(alloc));
            }
            floor_feasible = Some(alloc);
        }
    }

    match evaluate_at_span(
        axis,
        &decoded,
        origin_q,
        s_ceil,
        gap_q,
        insets,
        children,
        &order,
        scope,
        upper_clamped,
        parity,
    )? {
        FitOutcome::Measured(mut alloc) => {
            alloc.upper_bound = raw_upper;
            Ok(FitOutcome::Measured(alloc))
        }
        FitOutcome::Miss(reason) => {
            if let Some(mut alloc) = floor_feasible {
                alloc.upper_clamped = true;
                alloc.upper_bound = Some(alloc.total);
                return Ok(FitOutcome::Measured(alloc));
            }
            // An exact integer solution can lose 1 quantum on a simultaneous
            // half-quantum tie at both cut endpoints; stepping by one quantum
            // makes every strict linear inequality hold after rounding.
            let adjacent = if !upper_clamped {
                s_ceil.checked_add(1)
            } else if s_floor == s_ceil && s_floor > 1 {
                Some(s_floor - 1)
            } else {
                None
            };
            if let Some(candidate) = adjacent {
                if let FitOutcome::Measured(mut alloc) = evaluate_at_span(
                    axis,
                    &decoded,
                    origin_q,
                    candidate,
                    gap_q,
                    insets,
                    children,
                    &order,
                    scope,
                    upper_clamped,
                    parity,
                )? {
                    alloc.upper_bound = if upper_clamped {
                        Some(alloc.total)
                    } else {
                        raw_upper
                    };
                    return Ok(FitOutcome::Measured(alloc));
                }
            }
            Ok(FitOutcome::Miss(reason))
        }
    }
}

/// One free panel's requirement on one parent content axis.
pub(crate) struct FreeAxisRequirement<'a> {
    pub rect: LayoutRect,
    pub hard: i64,
    pub preferred: i64,
    pub kind: FitKind,
    pub address: &'a ComponentAddress,
    pub label: &'a str,
}

#[derive(Debug)]
pub(crate) struct FreeAxisAllocation {
    /// Total parent content span `S_q` in layout quanta.
    pub total: i64,
    /// Per-panel `(rel_start, rel_end)` relative to `origin_q`, in input order.
    pub intervals: Vec<(i64, i64)>,
    /// True when natural sizing was clamped by an external upper bound.
    pub upper_clamped: bool,
}

enum DecodedFreeAxis {
    Fraction {
        start_f: Rational,
        end_f: Rational,
        slope: Rational,
    },
    Pixels {
        start_q: Rational,
        end_q: Rational,
    },
}

impl DecodedFreeAxis {
    fn decode(rect: LayoutRect, axis: CutAxisKind) -> Result<Self, Error> {
        let (pos, ext) = match axis {
            CutAxisKind::Columns => (rect.left(), rect.width()),
            CutAxisKind::Rows => (rect.top(), rect.height()),
        };
        match rect.kind() {
            LayoutRectKind::Fraction => {
                let start_f = Rational::from_f64_shifted(pos, 0)?;
                let sum = start_f.add(&Rational::from_f64_shifted(ext, 0)?);
                let end_f = if sum > Rational::one() {
                    Rational::one()
                } else {
                    sum
                };
                let slope = end_f.sub(&start_f);
                if !slope.is_positive() {
                    return Err(Error::Render(
                        "LayoutRect::fraction must have positive axis slope".into(),
                    ));
                }
                Ok(Self::Fraction {
                    start_f,
                    end_f,
                    slope,
                })
            }
            LayoutRectKind::Pixels => {
                let start_q = Rational::from_f64_shifted(pos, 10)?;
                let end_q = start_q.add(&Rational::from_f64_shifted(ext, 10)?);
                Ok(Self::Pixels { start_q, end_q })
            }
        }
    }

    fn quantize(
        &self,
        axis: CutAxisKind,
        origin_q: i64,
        span_q: i64,
        parity: &mut OriginParity,
    ) -> Result<(i128, i128), Error> {
        let origin = Rational::from_i128(i128::from(origin_q));
        let (start, end) = match self {
            Self::Fraction { start_f, end_f, .. } => (
                origin.add(&start_f.mul_i128(i128::from(span_q))),
                origin.add(&end_f.mul_i128(i128::from(span_q))),
            ),
            Self::Pixels { start_q, end_q } => (origin.add(start_q), origin.add(end_q)),
        };
        let abs_start = start.round_origin_i64(axis, parity)?;
        let abs_end = end.round_origin_i64(axis, parity)?;
        Ok((
            i128::from(abs_start) - i128::from(origin_q),
            i128::from(abs_end) - i128::from(origin_q),
        ))
    }
}

pub(crate) fn free_axis_span(
    rect: LayoutRect,
    axis: CutAxisKind,
    origin_q: i64,
    span_q: i64,
    parity: &mut OriginParity,
) -> Result<i64, Error> {
    let decoded = DecodedFreeAxis::decode(rect, axis)?;
    let (start, end) = decoded.quantize(axis, origin_q, span_q, parity)?;
    i64::try_from(end - start)
        .map_err(|_| Error::Render("Canvas free panel allocated span overflowed".into()))
}

#[expect(
    clippy::too_many_arguments,
    reason = "verifying quantized free-panel edges consumes axis identity, decoded rects, origin, span, and canonical order"
)]
fn evaluate_free_at_span(
    axis: CutAxisKind,
    decoded: &[DecodedFreeAxis],
    origin_q: i64,
    span_q: i64,
    children: &[FreeAxisRequirement<'_>],
    order: &[usize],
    scope: &FitScope,
    upper_clamped: bool,
    parity: &mut OriginParity,
) -> Result<FitOutcome<FreeAxisAllocation>, Error> {
    let dim = axis.dimension_name();
    if span_q <= 0 {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            format!("Canvas free panels have no positive parent content {dim}"),
        )));
    }
    let mut intervals = admitted(children.len())?;
    intervals.resize(children.len(), (0_i64, 0_i64));
    let mut least_miss = None;
    for &index in order {
        crate::operation::check()?;
        let child = &children[index];
        let (rel_start, rel_end) = decoded[index].quantize(axis, origin_q, span_q, parity)?;
        let owner_scope = FitScope::new(child.address, scope.ordinal);
        if rel_start < 0 || rel_end > i128::from(span_q) {
            FitFailure::retain_least(
                &mut least_miss,
                owner_scope.failure(
                    FitKind::TrackOrResidual,
                    format!(
                        "Canvas {} {dim} lies outside the parent content span",
                        child.label
                    ),
                ),
            );
            continue;
        }
        let allocated = rel_end - rel_start;
        if allocated <= 0 {
            FitFailure::retain_least(
                &mut least_miss,
                owner_scope.failure(
                    FitKind::TrackOrResidual,
                    format!(
                        "Canvas {} {dim} collapses to zero after quantization",
                        child.label
                    ),
                ),
            );
            continue;
        }
        if allocated < i128::from(child.hard.max(1)) {
            FitFailure::retain_least(
                &mut least_miss,
                owner_scope.failure(
                    child.kind,
                    format!(
                        "Canvas {} {dim} cannot satisfy its hard requirement",
                        child.label
                    ),
                ),
            );
            continue;
        }
        intervals[index] = (checked_i64(rel_start)?, checked_i64(rel_end)?);
    }
    if let Some(failure) = least_miss {
        return Ok(FitOutcome::Miss(failure));
    }
    Ok(FitOutcome::Measured(FreeAxisAllocation {
        total: span_q,
        intervals,
        upper_clamped,
    }))
}

fn free_satisfies_preferences(
    alloc: &FreeAxisAllocation,
    decoded: &[DecodedFreeAxis],
    children: &[FreeAxisRequirement<'_>],
) -> Result<bool, Error> {
    for (index, item) in decoded.iter().enumerate() {
        crate::operation::check()?;
        if matches!(item, DecodedFreeAxis::Fraction { .. }) {
            let (start, end) = alloc.intervals[index];
            let span = i128::from(end) - i128::from(start);
            if span < i128::from(children[index].preferred.max(children[index].hard).max(1)) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Allocate free-panel intervals along one parent content axis.
///
/// When `total` is `Some(span_q)`, quantizes both edges of every free panel
/// against `(origin_q, span_q)` and rechecks containment, positive size, and
/// hard requirements without resizing. When `total` is `None`, solves exact
/// closed-form linear bounds (incorporating optional `floor_q` and `upper_q`
/// from sibling grid/cut tracks) and verifies all quantized hard constraints
/// at `origin_q` without root-width search.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "free-panel edge decoding, closed-form linear solving, and origin-quantized verification share one axis model"
)]
pub(crate) fn allocate_free_axis(
    axis: CutAxisKind,
    origin_q: i64,
    total: Option<i64>,
    floor_q: Option<i64>,
    upper_q: Option<i64>,
    children: &[FreeAxisRequirement<'_>],
    scope: &FitScope,
    parity: &mut OriginParity,
) -> Result<FitOutcome<FreeAxisAllocation>, Error> {
    if children.is_empty() {
        let span = total.unwrap_or_else(|| floor_q.unwrap_or(1).max(1));
        return Ok(FitOutcome::Measured(FreeAxisAllocation {
            total: span,
            intervals: Vec::new(),
            upper_clamped: false,
        }));
    }
    let mut order = admitted(children.len())?;
    for (index, child) in children.iter().enumerate() {
        crate::operation::check()?;
        if child.hard < 0 || child.preferred < child.hard {
            return Err(Error::Render(
                "Canvas free panel has invalid requirement bounds".into(),
            ));
        }
        order.push(index);
    }
    order.sort_unstable_by(|&left, &right| children[left].address.cmp(children[right].address));
    for pair in order.windows(2) {
        crate::operation::check()?;
        if children[pair[0]].address == children[pair[1]].address {
            return Err(Error::Render(
                "Canvas free panel address is duplicated".into(),
            ));
        }
    }
    let mut decoded = admitted(children.len())?;
    for child in children {
        crate::operation::check()?;
        decoded.push(DecodedFreeAxis::decode(child.rect, axis)?);
    }
    if let Some(span_q) = total {
        return evaluate_free_at_span(
            axis, &decoded, origin_q, span_q, children, &order, scope, false, parity,
        );
    }

    let dim = axis.dimension_name();
    let min_span = i128::from(floor_q.unwrap_or(1).max(1));
    let mut h_lo = Rational::from_i128(min_span);
    let mut h_lo_owner: Option<(FitKind, &ComponentAddress, &str)> = None;
    let mut fixed_miss = None;

    for &index in &order {
        crate::operation::check()?;
        let child = &children[index];
        let hard = i128::from(child.hard.max(1));
        let owner_scope = FitScope::new(child.address, scope.ordinal);
        match &decoded[index] {
            DecodedFreeAxis::Pixels { .. } => {
                let (rel_start, rel_end) = decoded[index].quantize(axis, origin_q, 0, parity)?;
                if rel_start < 0 {
                    FitFailure::retain_least(
                        &mut fixed_miss,
                        owner_scope.failure(
                            FitKind::TrackOrResidual,
                            format!(
                                "Canvas free panel {} fixed pixel {dim} lies before parent content start",
                                child.label
                            ),
                        ),
                    );
                } else if rel_end <= rel_start {
                    FitFailure::retain_least(
                        &mut fixed_miss,
                        owner_scope.failure(
                            FitKind::TrackOrResidual,
                            format!(
                                "Canvas {} fixed pixel {dim} collapses to zero after quantization",
                                child.label
                            ),
                        ),
                    );
                } else if rel_end - rel_start < hard {
                    FitFailure::retain_least(
                        &mut fixed_miss,
                        owner_scope.failure(
                            child.kind,
                            format!(
                                "Canvas {} fixed pixel {dim} cannot satisfy its hard requirement",
                                child.label
                            ),
                        ),
                    );
                } else {
                    let bound = Rational::from_i128(rel_end);
                    if bound > h_lo {
                        h_lo = bound;
                        h_lo_owner = Some((child.kind, child.address, child.label));
                    }
                }
            }
            DecodedFreeAxis::Fraction { slope, .. } => {
                let bound = Rational::from_i128(hard).div(slope)?;
                if bound > h_lo {
                    h_lo = bound;
                    h_lo_owner = Some((child.kind, child.address, child.label));
                }
            }
        }
    }
    if let Some(failure) = fixed_miss {
        return Ok(FitOutcome::Miss(failure));
    }
    if let Some(upper) = upper_q {
        let upper_r = Rational::from_i128(i128::from(upper));
        if h_lo > upper_r {
            let failure = if let Some((kind, address, label)) = h_lo_owner {
                FitScope::new(address, scope.ordinal).failure(
                    kind,
                    format!("Canvas {label} {dim} conflicts with parent {dim} upper bound"),
                )
            } else {
                scope.failure(
                    FitKind::TrackOrResidual,
                    format!("Canvas free panels conflict with parent {dim} upper bound"),
                )
            };
            return Ok(FitOutcome::Miss(failure));
        }
    }

    let mut p_lo = h_lo;
    for &index in &order {
        crate::operation::check()?;
        if let DecodedFreeAxis::Fraction { slope, .. } = &decoded[index] {
            let pref = i128::from(children[index].preferred.max(children[index].hard).max(1));
            let bound = Rational::from_i128(pref).div(slope)?;
            if bound > p_lo {
                p_lo = bound;
            }
        }
    }

    let (s_exact, upper_clamped) = match upper_q {
        Some(limit) if p_lo > Rational::from_i128(i128::from(limit)) => {
            (Rational::from_i128(i128::from(limit)), true)
        }
        _ => (p_lo, false),
    };
    let floor_i64 = checked_i64(min_span)?;
    let s_floor = s_exact.floor_i64()?.max(floor_i64);
    let s_ceil = s_exact.ceil_i64()?.max(floor_i64);
    let mut floor_feasible = None;

    if s_floor < s_ceil {
        if let FitOutcome::Measured(alloc) = evaluate_free_at_span(
            axis,
            &decoded,
            origin_q,
            s_floor,
            children,
            &order,
            scope,
            upper_clamped,
            parity,
        )? {
            if upper_clamped || free_satisfies_preferences(&alloc, &decoded, children)? {
                return Ok(FitOutcome::Measured(alloc));
            }
            floor_feasible = Some(alloc);
        }
    }

    match evaluate_free_at_span(
        axis,
        &decoded,
        origin_q,
        s_ceil,
        children,
        &order,
        scope,
        upper_clamped,
        parity,
    )? {
        FitOutcome::Measured(alloc) => Ok(FitOutcome::Measured(alloc)),
        FitOutcome::Miss(reason) => {
            if let Some(mut alloc) = floor_feasible {
                alloc.upper_clamped = true;
                return Ok(FitOutcome::Measured(alloc));
            }
            let adjacent = if !upper_clamped {
                s_ceil
                    .checked_add(1)
                    .filter(|&candidate| upper_q.is_none_or(|limit| candidate <= limit))
            } else if s_floor == s_ceil && s_floor > floor_i64 {
                Some(s_floor - 1)
            } else {
                None
            };
            if let Some(candidate) = adjacent {
                if let FitOutcome::Measured(alloc) = evaluate_free_at_span(
                    axis,
                    &decoded,
                    origin_q,
                    candidate,
                    children,
                    &order,
                    scope,
                    upper_clamped,
                    parity,
                )? {
                    return Ok(FitOutcome::Measured(alloc));
                }
            }
            Ok(FitOutcome::Miss(reason))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::AddressRole;

    #[test]
    fn double_half_tie_steps_one_quantum_to_satisfy_hard_span() {
        let a1 = ComponentAddress::root()
            .child(AddressRole::CanvasGrid, 0)
            .unwrap()
            .child(AddressRole::CanvasCell, 1)
            .unwrap();
        // At origin 0 and S = 6, cuts [0.25, 0.75] land on 1.5 and 4.5, rounding to even
        // (2 and 4) for inner span 2 < hard 3; stepping to S = 7 gives 5 - 2 = 3.
        let mut parity = OriginParity::default();
        let FitOutcome::Measured(alloc) = allocate_cut_axis(
            CutAxisKind::Columns,
            &[
                PositionComponent::fraction(0.25).unwrap(),
                PositionComponent::fraction(0.75).unwrap(),
            ],
            0,
            None,
            0,
            &[[0, 0]; 3],
            &[CutRequirement {
                start: 1,
                span: 1,
                hard: 3,
                preferred: 3,
                kind: FitKind::TrackOrResidual,
                address: &a1,
            }],
            Some(1),
            &[],
            &FitScope::root(),
            &mut parity,
        )
        .unwrap() else {
            panic!("double half-tie must step by one quantum");
        };
        assert_eq!(alloc.total, 7);
        assert_eq!(alloc.inner_sizes[1], 3);
    }

    #[test]
    fn free_axis_exact_fraction_edge_lands_flush() {
        let addr = ComponentAddress::root()
            .child(AddressRole::CanvasFreePanel, 0)
            .unwrap();
        let mut parity = OriginParity::default();
        let FitOutcome::Measured(flush) = allocate_free_axis(
            CutAxisKind::Columns,
            16 * 1024,
            Some(500 * 1024),
            None,
            None,
            &[FreeAxisRequirement {
                rect: LayoutRect::fraction(0.2, 0.0, 0.8, 1.0).unwrap(),
                hard: 100 * 1024,
                preferred: 100 * 1024,
                kind: FitKind::TrackOrResidual,
                address: &addr,
                label: "#0",
            }],
            &FitScope::root(),
            &mut parity,
        )
        .unwrap() else {
            panic!("0.2 + 0.8 must fit flush inside parent content span");
        };
        assert_eq!(flush.intervals[0], (100 * 1024, 500 * 1024));
    }

    #[test]
    fn free_axis_pixel_box_rejects_hard_overflow_even_under_natural_sizing() {
        let addr = ComponentAddress::root()
            .child(AddressRole::CanvasFreePanel, 0)
            .unwrap();
        let mut parity = OriginParity::default();
        let outcome = allocate_free_axis(
            CutAxisKind::Columns,
            0,
            None,
            None,
            None,
            &[FreeAxisRequirement {
                rect: LayoutRect::pixels(10.0, 0.0, 80.0, 100.0).unwrap(),
                hard: 90 * 1024,
                preferred: 90 * 1024,
                kind: FitKind::TrackOrResidual,
                address: &addr,
                label: "\"fixed\"",
            }],
            &FitScope::root(),
            &mut parity,
        )
        .unwrap();
        let FitOutcome::Miss(miss) = outcome else {
            panic!("fixed 80px box must fail hard 90px requirement");
        };
        assert_eq!(miss.reason.address, addr);
        assert!(miss.message.contains("\"fixed\""));
    }
}
