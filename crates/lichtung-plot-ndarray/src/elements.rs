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

/// Construct a multi-component [`PixelData`] raster grid directly from ordered ndarray 2D numeric grids (`22a`).
pub fn pixel_data_components<G: crate::binding::ColumnsInput>(
    grids: impl IntoIterator<Item = G>,
    scale: crate::scales::ComponentColorScale,
) -> std::result::Result<PixelData, crate::AdapterError> {
    let mut converted = Vec::new();
    let mut sources = Vec::new();
    for grid in grids {
        let cap = crate::capture::Capture::new(None);
        let ((rows, cols), info, units) = cap.columns(grid)?;
        if units.iter().any(Option::is_some) {
            return Err(crate::error::binding(
                "pixel_data_components",
                "pixel components cannot retain physical units",
            ));
        }
        let width = cols.len();
        let mut flat = Vec::with_capacity(rows.saturating_mul(width));
        for r in 0..rows {
            for (_, col_vals) in &cols {
                flat.push(col_vals[r]);
            }
        }
        converted.push((rows, width, flat));
        sources.push(Some(info));
    }
    Ok(PixelData::components(converted, scale)?.with_component_sources(sources))
}
