use lichtung_plot::{
    elements::{Significance, SignificanceMark, SignificanceTarget},
    formatting::Labels,
    guides::LegendPolicy,
    layout::{FacetCell, FacetSpec},
    plots::BarInput,
    scales::{CategoricalColorMap, CategoricalColorScale},
    style::OpaqueColor,
    Canvas, CategoryValues, NumericValues, Plot, Theme,
};

#[path = "../support/composition.rs"]
mod support;

use support::{assert_unique_svg_ids, attribute, render_canvas, render_svg};

mod assets;
mod axes;
mod canvases;
mod composites;
mod facets;
mod foundations;
