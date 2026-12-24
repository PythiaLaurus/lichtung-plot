//! Coordinate axes, positions, domains and tick policies.

mod axis;
pub(crate) use axis::recipe as axis_recipe;
pub use axis::{Axis, AxisInput, GridLines, MajorTicks, Ticks};
pub(crate) use axis::{AxisSource, GridInput};
pub(crate) mod scale;
pub(crate) mod secondary;
pub(crate) mod space;
pub(crate) mod time;
pub(crate) mod transform;
mod window;

pub use crate::layout::panel::AxisTick;
pub use crate::spec::{
    CategoryLabelSelection, CategoryOrder, DataAreaCorner, TickContext, TickGeneration,
    TickPositions, TickRequirement, TickSingleton, TickSpace, ValueSort,
};
pub use crate::text::position::{
    DataCoordinate, DataPosition, IntoDataCoordinate, IntoDataPosition, NumericCoordinate,
};
pub use scale::{Aspect, AxisInterval, AxisScale, MinorTicks, ScaleFunction};
pub use secondary::{
    AxisOptions, AxisSide, SecondaryAxis, SecondaryAxisKind, TransformFunction, UnitTransform,
};
pub use space::{Affine2D, CoordSpace, DataClip, Transform2D};
pub use time::{
    AxisBound, AxisTickPolicy, AxisValue, AxisWindow, CalendarAmbiguous, CalendarNonexistent,
    CalendarUnit, TimeFormat, TimeGranularity, TimeTickContext, TimeTickPositions, TimeTicks,
};
pub use transform::{
    CoordinateFrame, CoordinateGrid, Coordinates, CustomProjection, Domain2D, FloatingAxis,
    Inverse2D, TriangulatedMesh,
};
pub use window::AxisWindow2D;

/// Opaque identity of one custom projection transform (scale pair or custom coordinates).
///
/// Created only by custom transform constructors and inherited across clones; it exposes no
/// pointer address and cannot be constructed by callers.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProjectionTransformId(crate::data::InstanceId);

impl ProjectionTransformId {
    pub(crate) fn new() -> Self {
        Self(crate::data::InstanceId::new())
    }
}

impl std::fmt::Debug for ProjectionTransformId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ProjectionTransformId(..)")
    }
}

/// Direction of a component's increasing coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// From left to right.
    Horizontal,
    /// From bottom to top.
    Vertical,
}

impl Orientation {
    /// Canonical lowercase serialized spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }

    /// Parse canonical lowercase spelling (`"horizontal"` or `"vertical"`).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "horizontal" => Some(Self::Horizontal),
            "vertical" => Some(Self::Vertical),
            _ => None,
        }
    }
}

/// Reference to an actual scientific coordinate axis (primary, secondary, or named floating).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxisRef {
    /// Primary horizontal coordinate.
    X,
    /// Primary vertical coordinate.
    Y,
    /// Secondary axis on `side` at zero-based declaration `index` for that side.
    Secondary {
        /// Physical edge hosting the secondary axis.
        side: AxisSide,
        /// Zero-based index among secondary axes declared on `side`.
        index: usize,
    },
    /// Named floating axis attached to host coordinates or an overlaid coordinate grid.
    Floating(String),
}

impl AxisRef {
    /// Address the `index`-th secondary axis on `side`.
    #[must_use]
    pub const fn secondary(side: AxisSide, index: usize) -> Self {
        Self::Secondary { side, index }
    }

    /// Address a named floating axis.
    #[must_use]
    pub fn floating(name: impl Into<String>) -> Self {
        Self::Floating(name.into())
    }
}
