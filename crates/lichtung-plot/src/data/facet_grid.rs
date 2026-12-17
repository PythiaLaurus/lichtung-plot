//! Adapter extension point for mapped facet grids.

use crate::Faceted;

/// Adapter-defined source and draw binding for [`Faceted::map_grid`].
///
/// The core never names adapter sources, selectors or panel declarations.
/// Each adapter implements this trait on its own draw declaration and binds
/// the selected fields before invoking the core mapped-facet contract.
#[doc(hidden)]
pub trait FacetGridDraw<S, R, C> {
    /// Adapter binding error.
    type Error;

    /// Bind the selected source columns and draw a mapped grid.
    #[doc(hidden)]
    fn map_grid(self, source: S, row: R, column: C) -> std::result::Result<Faceted, Self::Error>;
}

impl Faceted {
    /// Draw a grid from adapter-specific source columns and a reusable draw
    /// declaration. The adapter owns source/selector binding and returns its
    /// own error type; all structural binding errors precede the first draw.
    pub fn map_grid<S, R, C, D: FacetGridDraw<S, R, C>>(
        source: S,
        row: R,
        column: C,
        draw: D,
    ) -> std::result::Result<Self, D::Error> {
        draw.map_grid(source, row, column)
    }
}
