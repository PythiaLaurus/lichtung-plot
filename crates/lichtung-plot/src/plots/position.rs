//! Ordered adjustments of prepared mark anchors. Scientific inputs and
//! member selection remain in the original coordinate domain.

mod prepare;
pub(crate) use prepare::{Anchor, Moves};

use crate::{data::Duration, Error, Result};

/// Displacement in one logical direction, or a jitter half-amplitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PositionOffset {
    /// A multiple of the smallest positive spacing on the axis scale.
    Slot(f64),
    /// A difference in the original numeric unit.
    Data(f64),
    /// An elapsed difference on a date, instant or duration axis.
    Duration(Duration),
    /// A screen distance in CSS pixels (right and down are positive).
    Px(f64),
}

impl From<f64> for PositionOffset {
    fn from(value: f64) -> Self {
        Self::Data(value)
    }
}

impl From<Duration> for PositionOffset {
    fn from(value: Duration) -> Self {
        Self::Duration(value)
    }
}

/// How one step changes the displayed anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionKind {
    /// Keep the current anchor.
    Identity,
    /// Displace each observation by its stable source identity.
    Jitter,
    /// Add a fixed signed offset.
    Nudge,
}

/// One reusable position adjustment, applied after statistical computation.
///
/// Use [`Position::then`] to compose steps. A numeric `x` or `y` argument
/// is measured in the corresponding data unit. Specify [`PositionOffset`]
/// for other spaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub(crate) kind: PositionKind,
    pub(crate) offsets: [Option<PositionOffset>; 2],
    pub(crate) seed: u64,
}

impl Position {
    /// Override a family's automatic placement and keep the current anchor.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            kind: PositionKind::Identity,
            offsets: [None; 2],
            seed: 0,
        }
    }

    /// Jitter with seed zero. Without explicit axes the x half-amplitude
    /// is one fifth of a slot. An explicit axis leaves the other unchanged.
    #[must_use]
    pub const fn jitter() -> Self {
        Self {
            kind: PositionKind::Jitter,
            ..Self::identity()
        }
    }

    /// Apply a signed translation in one or both directions.
    #[must_use]
    pub const fn nudge() -> Self {
        Self {
            kind: PositionKind::Nudge,
            ..Self::identity()
        }
    }

    /// Set the x displacement or jitter half-amplitude.
    #[must_use]
    pub fn x(mut self, value: impl Into<PositionOffset>) -> Self {
        self.offsets[0] = Some(value.into());
        self
    }

    /// Set the y displacement or jitter half-amplitude.
    #[must_use]
    pub fn y(mut self, value: impl Into<PositionOffset>) -> Self {
        self.offsets[1] = Some(value.into());
        self
    }

    /// Set the x offset as a fraction of the local slot.
    #[must_use]
    pub fn width(self, fraction: f64) -> Self {
        self.x(PositionOffset::Slot(fraction))
    }

    /// Select a reproducible jitter stream. Both axes use independent streams.
    #[must_use]
    pub const fn seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Append a step without changing this declaration.
    #[must_use]
    pub fn then(self, next: Self) -> Positions {
        Positions(vec![self, next])
    }

    /// The declared strategy.
    #[must_use]
    pub const fn kind(&self) -> PositionKind {
        self.kind
    }

    /// The declared x and y operands, before any defaults are applied.
    #[must_use]
    pub const fn offsets(&self) -> [Option<PositionOffset>; 2] {
        self.offsets
    }

    /// The jitter stream identifier, if applicable.
    #[must_use]
    pub fn get_seed(&self) -> Option<u64> {
        (self.kind == PositionKind::Jitter).then_some(self.seed)
    }

    /// Validate the declaration independently of the receiving axes.
    pub fn validate(&self) -> Result<()> {
        if self.kind == PositionKind::Identity && self.offsets != [None; 2] {
            return Err(Error::Data(
                "identity position does not accept offsets".into(),
            ));
        }
        if self.kind != PositionKind::Jitter && self.seed != 0 {
            return Err(Error::Data("only jitter accepts a position seed".into()));
        }
        if self.kind == PositionKind::Nudge && self.offsets == [None; 2] {
            return Err(Error::Data("nudge needs an x or y offset".into()));
        }
        for (axis, offset) in ["x", "y"].into_iter().zip(self.offsets) {
            let negative = match offset {
                None => continue,
                Some(PositionOffset::Duration(d)) => d.nanoseconds() < 0,
                Some(PositionOffset::Slot(v) | PositionOffset::Data(v) | PositionOffset::Px(v)) => {
                    if !v.is_finite() {
                        return Err(Error::Data(
                            format!("position {axis} needs a finite offset; got {v}").into(),
                        ));
                    }
                    v < 0.
                }
            };
            if negative && self.kind == PositionKind::Jitter {
                return Err(Error::Data(
                    format!("jitter {axis} half-amplitude must be nonnegative").into(),
                ));
            }
        }
        Ok(())
    }

    fn effective_offsets(&self) -> [Option<PositionOffset>; 2] {
        if self.offsets == [None; 2] && self.kind == PositionKind::Jitter {
            [Some(PositionOffset::Slot(0.2)), None]
        } else {
            self.offsets
        }
    }
}

/// Flat, ordered position declarations. The empty sequence restores the
/// receiving family's default placement.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Positions(pub(crate) Vec<Position>);

impl Positions {
    pub(crate) fn uses_slots(&self) -> bool {
        self.steps().iter().any(|step| {
            step.effective_offsets()
                .iter()
                .any(|offset| matches!(offset, Some(PositionOffset::Slot(v)) if *v != 0.))
        })
    }

    /// Append one more adjustment.
    #[must_use]
    pub fn then(mut self, next: Position) -> Self {
        self.0.push(next);
        self
    }

    /// Inspect the ordered declarations.
    #[must_use]
    pub fn steps(&self) -> &[Position] {
        &self.0
    }
}

impl From<Position> for Positions {
    fn from(step: Position) -> Self {
        Self(vec![step])
    }
}

impl From<Option<Position>> for Positions {
    fn from(step: Option<Position>) -> Self {
        step.map_or_else(Self::default, Self::from)
    }
}

impl FromIterator<Position> for Positions {
    fn from_iter<T: IntoIterator<Item = Position>>(steps: T) -> Self {
        Self(steps.into_iter().collect())
    }
}

// Preserve the published jitter sequence for seed zero on the first axis.
#[expect(
    clippy::cast_precision_loss,
    reason = "the upper 53 bits are exactly representable as f64"
)]
pub(crate) fn unit(id: usize, seed: u64, axis: usize) -> f64 {
    let stream = if axis == 0 { 0 } else { 0xd1b5_4a32_d192_ed03 };
    let key = (id as u64) ^ seed.rotate_left(32) ^ stream;
    let mut v = key.wrapping_add(0x9e37_79b9_7f4a_7c15);
    v = (v ^ (v >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    v = (v ^ (v >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((v ^ (v >> 31)) >> 11) as f64 * (1. / ((1_u64 << 53) as f64))
}
