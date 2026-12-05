//! Immutable fixed-source content and its physical placement.

mod asset;
mod fixed;

pub(crate) use asset::{png_samples, raster_svg, read_data_uri, PngSamples};
pub use asset::{ImageAsset, ImageFontSubstitution};
pub(crate) use fixed::{FixedPanel, PlacedContent};
pub use fixed::{ImageRendering, ObjectFit, ObjectPosition, PanelImage};
