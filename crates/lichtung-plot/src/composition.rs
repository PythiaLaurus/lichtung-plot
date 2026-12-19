//! Immutable fixed-source content and its physical placement.

mod asset;
mod composite;
mod fixed;
mod formula;
mod guide;
pub use formula::FormulaBox;
pub(crate) use formula::{FormulaSizing, PreparedImage};
pub(crate) use guide::{GuideRole, LiveGuide, Source as GuideSource};
mod ink;
mod placement;
mod plan;
pub(crate) mod recipe;
pub(crate) mod release;
pub(crate) mod standalone;
pub(crate) mod style;
mod text;
pub use composite::{compose, ComposeOptions, Composite};
pub(crate) use composite::{FrozenBase, FrozenComposition, FrozenPlacement};
pub(crate) use placement::{
    project_placement_point, ClippedView, NativeTarget, NativeViewport, PlotFloatingOccurrence,
};
pub use placement::{CompositionSource, Placement, ProjectionFrom};
pub use plan::CompositionPlan;

pub(crate) use asset::{
    bitmap_paint, decode_raster_rgba8, png_alpha_ink, png_samples, raster_svg, read_data_uri,
    AssetOwner, AssetView, PngSamples,
};
pub use asset::{ImageAsset, ImageFontSubstitution};
pub(crate) use fixed::{
    fitted_object_size, FixedPanel, FixedSource, PlacedContent, PlotFixedSource,
};
pub use fixed::{ImageRendering, ObjectFit, ObjectPosition, PanelImage};
pub(crate) use placement::ContentAxes;
pub(crate) use placement::Source as DeclaredContent;
