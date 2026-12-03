use lichtung_plot::{data::Bounds, plots::CoefficientInput, CategoryValues, NumericValues, Plot};

#[path = "../support/composition.rs"]
mod support;

use support::render_svg;

mod estimate_status;
mod point_interval;
