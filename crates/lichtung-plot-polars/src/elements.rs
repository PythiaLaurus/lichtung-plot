//! Native elements and local data-binding constructors.

pub use crate::layers::{BarPointLayerAdapter, LayerAdapter, PointLayerAdapter};
pub use crate::significance::{
    significance_attached, significance_attached_from_data, significance_attached_in_facet,
    significance_attached_in_facet_from_data, significance_attached_in_grid,
    significance_attached_in_grid_from_data, significance_pairwise,
    significance_pairwise_from_data, significance_pairwise_in_facet,
    significance_pairwise_in_facet_from_data, significance_pairwise_in_grid,
    significance_pairwise_in_grid_from_data,
};
pub use lichtung_plot::elements::*;

/// Construct a multi-component [`PixelData`] raster grid from ordered Polars grid selections (`22a`).
pub fn pixel_data_components<G: crate::binding::ColumnsInput>(
    source: &polars_core::prelude::DataFrame,
    grids: impl IntoIterator<Item = G>,
    scale: crate::scales::ComponentColorScale,
) -> std::result::Result<PixelData, crate::AdapterError> {
    let cap = crate::capture::Capture::new(Some(source));
    let mut converted = Vec::new();
    let mut sources = Vec::new();
    for grid in grids {
        let (columns, info, units) = cap.columns(grid)?;
        if units.iter().any(Option::is_some) {
            return Err(crate::error::binding(
                "pixel_data_components",
                "pixel components cannot retain physical units",
            ));
        }
        let rows = columns.first().map_or(0, polars_core::prelude::Column::len);
        let width = columns.len();
        let mut numeric = Vec::with_capacity(width);
        for column in &columns {
            crate::error::length(
                "pixel_data_components",
                column.name().as_str(),
                rows,
                column.len(),
            )?;
            numeric.push(crate::numeric::values(column)?);
        }
        let mut flat = Vec::with_capacity(rows.saturating_mul(width));
        for r in 0..rows {
            for col in &numeric {
                flat.push(col[r]);
            }
        }
        converted.push((rows, width, flat));
        sources.push(Some(info));
    }
    Ok(PixelData::components(converted, scale)?.with_component_sources(sources))
}
