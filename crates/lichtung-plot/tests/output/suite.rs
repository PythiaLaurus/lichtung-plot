use lichtung_plot::{
    output::{PngCompression, PngOptions, PngSizing},
    NumericValues, Plot,
};

#[path = "../support/visual.rs"]
mod support;

use support::{fixture_values, tempdir};

mod accessibility;
mod cvd;
mod destinations;
mod devices;
mod multiformat;
mod operation;
mod paths;
mod pdf;
mod postscript;
mod regions;
mod text_outline;
