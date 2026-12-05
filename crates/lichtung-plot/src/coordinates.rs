//! Coordinate axes, positions, domains and tick policies.

pub use crate::layout::panel::AxisTick;
pub use crate::spec::{
    AxisScale, CategoryLabelSelection, CategoryOrder, DataAreaCorner, TickContext, TickGeneration,
    TickPositions, TickRequirement, TickSingleton, TickSpace, ValueSort,
};
pub use crate::text::position::{DataCoordinate, DataPosition};

/// Reference to an actual scientific coordinate axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxisRef {
    /// Horizontal coordinate.
    X,
    /// Vertical coordinate.
    Y,
}
