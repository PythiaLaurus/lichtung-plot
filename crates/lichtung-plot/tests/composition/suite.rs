use lichtung_plot::{style::OpaqueColor, Canvas, CategoryValues, NumericValues, Plot, Theme};

#[path = "../support/composition.rs"]
mod support;

use support::{assert_unique_svg_ids, render_canvas};

mod alignments;
mod assets;
mod axes;
mod canvases;
mod composites;
mod connectors;
mod facet_map;
mod facet_series;
mod facet_zoom;
mod foundations;
mod free_panels;
mod guides;
mod matrix_regions;
mod row_facets;
mod scientific_components;
mod tables;
mod text;
