//! Coordinate axes, positions, domains and tick policies.

pub(crate) mod scale;
pub(crate) mod time;

pub use crate::layout::panel::AxisTick;
pub use crate::spec::{
    CategoryLabelSelection, CategoryOrder, DataAreaCorner, TickContext, TickGeneration,
    TickPositions, TickRequirement, TickSingleton, TickSpace, ValueSort,
};
pub use crate::text::position::{DataCoordinate, DataPosition};
pub use scale::{Aspect, AxisInterval, AxisScale, MinorTicks, ScaleFunction};
pub use time::{
    AxisBound, AxisTickPolicy, AxisValue, AxisWindow, CalendarUnit, TimeFormat, TimeTickContext,
    TimeTickPositions, TimeTicks,
};

/// Reference to an actual scientific coordinate axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxisRef {
    /// Horizontal coordinate.
    X,
    /// Vertical coordinate.
    Y,
}
