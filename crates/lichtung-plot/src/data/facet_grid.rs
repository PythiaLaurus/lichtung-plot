//! Adapter extension point for mapped facet grids.

use crate::{layout::FacetSpec, Faceted, Plot, Result};

/// A prepared source for bindings that need to resolve a declaration
/// against existing roles before constructing the first panel.
#[doc(hidden)]
pub struct FacetProjection {
    pub(crate) spec: FacetSpec,
    pub(crate) inputs: super::PanelInputs,
    pub(crate) shrink: Option<bool>,
}

impl FacetProjection {
    /// Read the captured observations without consulting the source again.
    pub fn inputs(&self) -> &super::PanelInputs {
        &self.inputs
    }

    /// Mount the resolved draw on this same observation snapshot.
    pub fn draw(self, draw: impl super::IntoPanelDraw) -> Result<Faceted> {
        let mapped = Plot::facet_map(self.spec, self.inputs, draw)?;
        match self.shrink {
            Some(value) => mapped.facet_shrink(value),
            None => Ok(mapped),
        }
    }
}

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
