//! The native marker capabilities also govern hand-authored recipes.

use crate::kind::Capability;
use crate::{recipe::codec::invalid, spec::PlotKind, Result};
use toml_edit::Item;
use toml_edit::TableLike;

fn require_fields(
    fields: &dyn TableLike,
    kind: PlotKind,
    path: &str,
    admitted: bool,
    names: &[&str],
) -> Result<()> {
    if !admitted {
        if let Some(name) = names.iter().find(|name| fields.contains_key(name)) {
            return Err(invalid(format!(
                "{path}.{name}: unsupported for {}",
                kind.name()
            )));
        }
    }
    Ok(())
}

// TOML reaches the native description without going through generic marker
// bounds. Admit the same owner-level fields before resolving any data.
pub(super) fn validate_family(fields: &dyn TableLike, kind: PlotKind, path: &str) -> Result<()> {
    use Capability as Cap;
    for (capability, names) in [
        (Cap::SourceRows, &["source_rows"][..]),
        (Cap::Hue, &["hue"]),
        (Cap::Group, &["group"]),
        (Cap::Series, &["series"]),
        (
            Cap::ContinuousColor,
            &[
                "color_label",
                "color_label_format",
                "continuous_color_scale",
            ],
        ),
        (
            Cap::HeatmapOptions,
            &[
                "heatmap_null_row_annotations",
                "highlight_cells",
                "heatmap_layout",
                "heatmap_annotations",
                "x_order",
                "y_order",
            ],
        ),
        (
            Cap::CoefficientOptions,
            &["estimate_labels", "coefficient_reference_line"],
        ),
        (
            Cap::SignificanceStyle,
            &["significance_mark_style", "significance"],
        ),
        (Cap::Guides, &["guides"]),
        (Cap::CategoryOrder, &["category_order"]),
        (Cap::SignedBars, &["color_by_sign"]),
        (Cap::ZeroLine, &["zero_line"]),
        (Cap::EstimateStatus, &["estimate_status"]),
        (Cap::Markers, &["markers_visible"]),
        (Cap::CategoricalScale, &["categorical_color_scale"]),
        (Cap::TextAnnotation, &["panel_text_annotations"]),
        (Cap::PointOutline, &["point_outline_visible"]),
        (Cap::Legend, &["legend", "legend_composition"]),
        (Cap::PointAlpha, &["point_alpha"]),
        (Cap::LineAlpha, &["line_alpha"]),
        (Cap::FillAlpha, &["fill_alpha"]),
        (Cap::RawOverlay, &["raw_overlay"]),
        (Cap::Facet, &["facet"]),
    ] {
        require_fields(fields, kind, path, capability.admits(kind), names)?;
    }
    for (admitted, names) in [
        (
            matches!(kind, PlotKind::Bar | PlotKind::HorizontalBar),
            &["bar_spacing", "bar_point_layers"][..],
        ),
        (kind == PlotKind::Forest, &["axis_scale"]),
        (
            kind == PlotKind::Histogram,
            &["histogram_bins", "histogram_stat", "histogram_composite"],
        ),
        (kind == PlotKind::Qq, &["qq_line"]),
        (kind == PlotKind::Raincloud, &["raincloud_hue_label"]),
        (kind == PlotKind::Line, &["band", "point_layers"]),
        (kind == PlotKind::Regression, &["regression_band"]),
        (kind == PlotKind::LinePath, &["line_path_style"]),
        (
            kind == PlotKind::Interaction,
            &["interaction_connectors", "interaction_styles"],
        ),
        (
            kind == PlotKind::Waterfall,
            &["waterfall_labels", "total_format"],
        ),
    ] {
        require_fields(fields, kind, path, admitted, names)?;
    }
    validate_axis_and_text_owners(fields, kind, path)
}

fn validate_axis_and_text_owners(fields: &dyn TableLike, kind: PlotKind, path: &str) -> Result<()> {
    use Capability as Cap;
    if let Some(axes) = fields.get("axes").and_then(Item::as_table_like) {
        for (name, numeric, categorical) in [
            ("x", Cap::NumericX, Cap::CategoricalX),
            ("y", Cap::NumericY, Cap::CategoricalY),
        ] {
            if let Some(axis) = axes.get(name).and_then(Item::as_table_like) {
                let path = format!("{path}.axes.{name}");
                require_fields(
                    axis,
                    kind,
                    &path,
                    numeric.admits(kind),
                    &["window", "ticks", "generation", "format"],
                )?;
                require_fields(
                    axis,
                    kind,
                    &path,
                    categorical.admits(kind),
                    &["category_labels"],
                )?;
            }
        }
    }
    if let Some(roles) = fields.get("text_layouts").and_then(Item::as_table_like) {
        let path = format!("{path}.text_layouts");
        for (cap, names) in [
            (Cap::XAxisText, &["x_tick"][..]),
            (Cap::YAxisText, &["y_tick"]),
            (Cap::Facet, &["facet_row", "facet_column"]),
            (Cap::Legend, &["guide_title", "guide_entry", "guide_number"]),
            (Cap::HeatmapOptions, &["value", "null_row"]),
            (Cap::EstimateDetailText, &["estimate"]),
            (Cap::SignificanceStyle, &["significance"]),
        ] {
            require_fields(roles, kind, &path, cap.admits(kind), names)?;
        }
        require_fields(
            roles,
            kind,
            &path,
            kind == PlotKind::Matrix,
            &["matrix_row", "matrix_column"],
        )?;
        require_fields(roles, kind, &path, kind == PlotKind::Waterfall, &["total"])?;
    }
    Ok(())
}
