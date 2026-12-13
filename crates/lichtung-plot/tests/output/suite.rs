use lichtung_plot::{
    output::{PngCompression, PngOptions, PngSizing},
    NumericValues, Plot,
};

#[path = "../support/visual.rs"]
mod support;

use support::{fixture_values, png_dimensions, png_phys, tempdir, unique_dir};

mod destinations;
mod multiformat;
mod operation;
mod paths;
mod png;
mod regions;
mod text_outline;
