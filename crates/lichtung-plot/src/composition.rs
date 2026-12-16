//! Immutable fixed-source content and its physical placement.

mod asset;
mod composite;
mod fixed;
mod formula;
mod guide;
pub use formula::FormulaBox;
pub(crate) use formula::{FormulaSizing, PreparedImage};
mod ink;
mod placement;
mod plan;
pub(crate) mod recipe;
pub(crate) mod release;
pub(crate) mod standalone;
pub(crate) mod style;
mod text;
pub(crate) use composite::{
    append_slot_placements, FrozenBase, FrozenComposition, FrozenPlacement,
};
pub use composite::{compose, ComposeOptions, Composite};
pub(crate) use placement::{prepare_plot_floating_placements, PlotFloatingOccurrence};
pub use placement::{CompositionSource, Placement, ProjectionFrom};
pub use plan::CompositionPlan;

pub(crate) use asset::{
    decode_raster_rgba8, png_alpha_ink, png_samples, raster_svg, read_data_uri, PngSamples,
};
pub use asset::{ImageAsset, ImageFontSubstitution};
pub(crate) use fixed::{fitted_object_size, FixedPanel, FixedSource, PlacedContent};
pub use fixed::{ImageRendering, ObjectFit, ObjectPosition, PanelImage};
pub(crate) use placement::ContentAxes;
pub(crate) use placement::Source as DeclaredContent;
