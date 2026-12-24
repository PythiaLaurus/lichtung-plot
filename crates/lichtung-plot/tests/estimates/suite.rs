use lichtung_plot::{data::Bounds, CategoryValues, NumericValues, Plot};

#[path = "../support/composition.rs"]
mod support;

use support::render_svg;

mod bar_range;
mod estimate_status;
mod measurements;
mod point_interval;
