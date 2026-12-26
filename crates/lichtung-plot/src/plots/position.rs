//! Ordered adjustments of prepared mark anchors. Scientific inputs and
//! member selection remain in the original coordinate domain.

mod dodge;
mod function;
pub(crate) use function::Observations;
pub use function::{
    PositionContext, PositionDeltas, PositionItem, PositionPlacement, PositionProjection,
    PositionSpace,
};
mod prepare;
pub(crate) use prepare::{Anchor, Moves};

use crate::{
    data::{Duration, GroupDimensionRef},
    stats::DistributionDimensions,
    Error, Result,
};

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
    /// Split the span at each anchor into slots for graphical groups.
    Dodge,
    /// Dodge first, then jitter within each group's slot.
    JitterDodge,
    /// Accumulate compatible statistical values from their shared baseline.
    Stack,
    /// Divide each stacked contribution by the total at its own anchor.
    Fill,
    /// Avoid collisions between the panel's projected glyphs along one axis.
    Swarm,
    /// A caller-supplied displacement for each prepared item.
    Function,
}

/// Logical primary axis moved by a swarm placement step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionAxis {
    /// Displace along logical x while retaining the y measurement.
    X,
    /// Displace along logical y while retaining the x measurement.
    Y,
}

impl PositionAxis {
    /// Zero-based logical axis index.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
        }
    }

    /// Canonical lowercase axis spelling used by recipes and bindings.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
        }
    }
}

/// One reusable position adjustment, applied after statistical computation.
///
/// Use [`Position::then`] to compose steps. A numeric `x` or `y` argument
/// is measured in the corresponding data unit. Specify [`PositionOffset`]
/// for other spaces.
#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    pub(crate) kind: PositionKind,
    pub(crate) offsets: [Option<PositionOffset>; 2],
    pub(crate) seed: u64,
    by: Option<DistributionDimensions>,
    compact: bool,
    jitter_fraction: Option<f64>,
    axis: Option<PositionAxis>,
    function: Option<function::Function>,
}

impl Position {
    /// Override a family's automatic placement and keep the current anchor.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            kind: PositionKind::Identity,
            offsets: [None; 2],
            seed: 0,
            by: None,
            compact: false,
            jitter_fraction: None,
            axis: None,
            function: None,
        }
    }

    /// Stack the values computed for each group in series order.
    #[must_use]
    pub fn stack() -> Self {
        Self {
            kind: PositionKind::Stack,
            ..Self::identity()
        }
    }

    /// Stack shares of the computed values. Empty bins stay empty.
    #[must_use]
    pub fn fill() -> Self {
        Self {
            kind: PositionKind::Fill,
            ..Self::identity()
        }
    }

    /// Jitter with seed zero. Without explicit axes the x half-amplitude
    /// is one fifth of a slot. An explicit axis leaves the other unchanged.
    #[must_use]
    pub fn jitter() -> Self {
        Self {
            kind: PositionKind::Jitter,
            ..Self::identity()
        }
    }

    /// Apply a signed translation in one or both directions.
    #[must_use]
    pub fn nudge() -> Self {
        Self {
            kind: PositionKind::Nudge,
            ..Self::identity()
        }
    }

    /// Subdivide 0.8 of an x slot among the observed group and hue keys.
    /// Use `x` or `y` to specify the full span on one axis.
    #[must_use]
    pub fn dodge() -> Self {
        Self {
            kind: PositionKind::Dodge,
            ..Self::identity()
        }
    }

    /// Dodge and then jitter by up to one fifth of the resulting subslot.
    #[must_use]
    pub fn jitter_dodge() -> Self {
        Self {
            kind: PositionKind::JitterDodge,
            jitter_fraction: Some(0.2),
            ..Self::identity()
        }
    }

    /// Avoid collisions between the panel's projected glyphs. The default
    /// displaces along logical x while preserving the y measurement.
    #[must_use]
    pub fn swarm() -> Self {
        Self {
            kind: PositionKind::Swarm,
            axis: Some(PositionAxis::X),
            ..Self::identity()
        }
    }

    /// Choose the logical axis displaced by [`Self::swarm`].
    #[must_use]
    pub fn axis(mut self, axis: PositionAxis) -> Self {
        self.axis = Some(axis);
        self
    }

    /// Logical axis selected for a swarm step, or `None` for other steps.
    #[must_use]
    pub const fn get_axis(&self) -> Option<PositionAxis> {
        self.axis
    }

    /// Select the bound grouping roles or variable names that own slots.
    pub fn by(
        mut self,
        dimensions: impl IntoIterator<Item = impl Into<GroupDimensionRef>>,
    ) -> Result<Self> {
        self.by = Some(DistributionDimensions::new(dimensions)?);
        Ok(self)
    }

    /// Drop empty slots locally at each original anchor in the panel.
    #[must_use]
    pub const fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Jitter half-amplitude in subslots, between zero and one half.
    #[must_use]
    pub const fn jitter_fraction(mut self, fraction: f64) -> Self {
        self.jitter_fraction = Some(fraction);
        self
    }

    /// Selected dimensions, or `None` for all available grouping roles.
    #[must_use]
    pub fn get_by(&self) -> Option<&[GroupDimensionRef]> {
        self.by.as_ref().map(DistributionDimensions::dimensions)
    }

    /// Whether absent groups release their slots at each anchor.
    #[must_use]
    pub const fn get_compact(&self) -> bool {
        self.compact
    }

    /// Effective jitter half-amplitude for `jitter_dodge`.
    #[must_use]
    pub fn get_jitter_fraction(&self) -> Option<f64> {
        self.jitter_fraction
    }

    pub(crate) fn dodge_scope(&self) -> crate::stats::DistributionScope {
        use crate::stats::DistributionScope;
        self.by
            .clone()
            .map_or(DistributionScope::Group, DistributionScope::By)
    }

    fn dodges(&self) -> bool {
        matches!(self.kind, PositionKind::Dodge | PositionKind::JitterDodge)
    }

    /// Set the x displacement, jitter half-amplitude or full dodge span.
    #[must_use]
    pub fn x(mut self, value: impl Into<PositionOffset>) -> Self {
        self.offsets[0] = Some(value.into());
        self
    }

    /// Set the y displacement, jitter half-amplitude or full dodge span.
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

    /// Whether dodge slots pack only groups present at each anchor.
    #[must_use]
    pub(crate) const fn is_compact(&self) -> bool {
        self.compact
    }

    /// The declared x and y operands, before any defaults are applied.
    #[must_use]
    pub const fn offsets(&self) -> [Option<PositionOffset>; 2] {
        self.offsets
    }

    /// The jitter stream identifier, if applicable.
    #[must_use]
    pub fn get_seed(&self) -> Option<u64> {
        matches!(self.kind, PositionKind::Jitter | PositionKind::JitterDodge).then_some(self.seed)
    }

    /// Validate the declaration independently of the receiving axes.
    pub fn validate(&self) -> Result<()> {
        if self.kind == PositionKind::Function && self.offsets != [None; 2] {
            return Err(Error::Data(
                "a position function supplies its own offsets".into(),
            ));
        }
        if self.kind == PositionKind::Swarm {
            if self.offsets != [None; 2]
                || self.seed != 0
                || self.by.is_some()
                || self.compact
                || self.jitter_fraction.is_some()
                || self.axis.is_none()
            {
                return Err(Error::Data("swarm position only accepts an axis".into()));
            }
            return Ok(());
        }
        if self.axis.is_some() {
            return Err(Error::Data("axis requires a swarm position".into()));
        }
        if matches!(
            self.kind,
            PositionKind::Identity | PositionKind::Stack | PositionKind::Fill
        ) && self.offsets != [None; 2]
        {
            return Err(Error::Data(
                "identity, stack and fill positions do not accept offsets".into(),
            ));
        }
        if self.get_seed().is_none() && self.seed != 0 {
            return Err(Error::Data(
                "only jitter and jitter_dodge accept a position seed".into(),
            ));
        }
        if !self.dodges() && (self.by.is_some() || self.compact) {
            return Err(Error::Data(
                "by and compact require a dodged position".into(),
            ));
        }
        if self.dodges() && self.offsets.iter().all(Option::is_some) {
            return Err(Error::Data("dodge requires a span on only one axis".into()));
        }
        if self
            .jitter_fraction
            .is_some_and(|v| self.kind != PositionKind::JitterDodge || !(0.0..=0.5).contains(&v))
        {
            return Err(Error::Data(
                "jitter_fraction requires jitter_dodge and a value in [0, 0.5]".into(),
            ));
        }
        if self.kind == PositionKind::Nudge && self.offsets == [None; 2] {
            return Err(Error::Data("nudge needs an x or y offset".into()));
        }
        for (axis, offset) in ["x", "y"].into_iter().zip(self.offsets) {
            let (negative, zero) = match offset {
                None => continue,
                Some(PositionOffset::Duration(d)) => (d.nanoseconds() < 0, d.nanoseconds() == 0),
                Some(PositionOffset::Slot(v) | PositionOffset::Data(v) | PositionOffset::Px(v)) => {
                    if !v.is_finite() {
                        return Err(Error::Data(
                            format!("position {axis} needs a finite offset; got {v}").into(),
                        ));
                    }
                    (v < 0., v == 0.)
                }
            };
            if self.dodges() && (negative || zero) {
                return Err(Error::Data(
                    format!("dodge {axis} requires a positive full span").into(),
                ));
            }
            if negative && self.kind == PositionKind::Jitter {
                return Err(Error::Data(
                    format!("jitter {axis} half-amplitude must be nonnegative").into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn projected(&self) -> bool {
        self.kind == PositionKind::Swarm || self.get_space() == Some(PositionSpace::CssPx)
    }

    fn effective_offsets(&self) -> [Option<PositionOffset>; 2] {
        self.effective_offsets_for(0)
    }

    pub(super) fn effective_offsets_for(&self, default_axis: usize) -> [Option<PositionOffset>; 2] {
        if self.offsets == [None; 2] && self.kind == PositionKind::Jitter {
            let mut out = [None; 2];
            out[default_axis] = Some(PositionOffset::Slot(0.2));
            out
        } else if self.offsets == [None; 2] && self.dodges() {
            let mut out = [None; 2];
            out[default_axis] = Some(PositionOffset::Slot(0.8));
            out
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
    pub(crate) fn fills(&self) -> bool {
        self.0.iter().any(|s| s.kind == PositionKind::Fill)
    }

    pub(crate) fn needs_original_coordinates(&self) -> bool {
        self.steps().iter().any(|step| {
            step.function.is_some()
                || step.dodges()
                || step
                    .effective_offsets()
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
