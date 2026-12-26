//! The native marker capabilities also govern hand-authored recipes.

use super::{field, matrix_numbers, AxisOrder, Codec};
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

const INCOMPATIBLE_AXES: &[&str] = &[
    "facet",
    "secondary_axes",
    "floating_axes",
    "coordinate_grids",
];

pub(super) fn read_row_slots(
    fields: &dyn TableLike,
    kind: PlotKind,
    path: &str,
) -> Result<Option<std::sync::Arc<crate::data::PanelRows>>> {
    let Some(item) = fields.get("row_slots") else {
        return Ok(None);
    };
    let input = fields.get("input").and_then(Item::as_table_like);
    if !AxisOrder::supports_transposition(kind)
        || fields.contains_key("facet")
        || !input.is_some_and(|i| i.contains_key("xy") || i.contains_key("samples"))
    {
        return Err(invalid(format!(
            "{path}.row_slots: expected a single scientific vector input"
        )));
    }
    let slots = Vec::<usize>::decode(item, None)
        .and_then(crate::data::PanelRows::from_slots)
        .map_err(|e| e.with_prefix(&format!("{path}.row_slots")))?;
    Ok(Some(slots))
}

pub(super) fn projection_schema() -> serde_json::Value {
    let kinds = crate::recipe::figure::FAMILIES
        .iter()
        .filter_map(|(kind, name)| AxisOrder::supports_transposition(*kind).then_some(*name))
        .collect::<Vec<_>>();
    let numeric = serde_json::json!({"properties":{
        "x_type":{"const":"numeric"}, "y_type":{"const":"numeric"}
    }});
    serde_json::json!({"allOf":[
        {
            "if":{"required":["row_slots"]},
            "then":{
                "not":{"required":["facet"]},
                "properties":{
                    "kind":{"enum":kinds},
                    "input":{"anyOf":[{"required":["samples"]},{"required":["xy"]}]}
                }
            }
        },
        {
            "if":{"required":["axis_order"],"properties":{"axis_order":{"const":"transposed"}}},
            "then":{
                "allOf":[crate::recipe::schema::forbidden(INCOMPATIBLE_AXES)],
                "properties":{
                    "kind":{"enum":kinds},
                    "input":{"properties":{"xy":numeric,"wide":numeric}},
                    "coordinates":{
                        "properties":{"kind":{"const":"cartesian"},"frame":{"const":"panel"}},
                        "not":{"required":["projected_window"]}
                    }
                }
            }
        }
    ]})
}

// TOML reaches the native description without going through generic marker
// bounds. Admit the same owner-level fields before resolving any data.
pub(super) fn validate_family(fields: &dyn TableLike, kind: PlotKind, path: &str) -> Result<()> {
    if kind == PlotKind::Table {
        for (name, _) in fields.iter() {
            if !permits(kind, name) {
                return Err(invalid(format!("{path}.{name}: unsupported for table")));
            }
        }
        return Ok(());
    }
    require_fields(fields, kind, path, false, crate::recipe::table::FIELDS)?;
    for (admitted, names) in permissions(kind) {
        require_fields(fields, kind, path, admitted, names)?;
    }
    validate_axis_and_text_owners(fields, kind, path)
}

const REGIONAL_RULES: &[&str] = &["matrix", "marginal"];

pub(super) fn read_drawing(
    fields: &dyn TableLike,
    kind: PlotKind,
    path: &str,
) -> Result<(bool, bool)> {
    if kind == PlotKind::Table {
        return Ok((false, false));
    }
    let mapped = REGIONAL_RULES.iter().any(|name| fields.contains_key(name));
    require_fields(
        fields,
        kind,
        path,
        kind.admits_into_drawing(mapped),
        &["drawing_editable"],
    )?;
    let blank = kind == PlotKind::Drawing;
    let editable = field::<bool>(fields, "drawing_editable", Some(blank))?;
    let primary = field::<bool>(fields, "primary_present", Some(!blank))?;
    if blank && !editable {
        return Err(invalid(format!(
            "{path}.drawing_editable: a blank Drawing is editable"
        )));
    }
    if (blank && primary) || (!editable && !primary) {
        return Err(invalid(format!(
            "{path}.primary_present: incompatible with the drawing declaration"
        )));
    }
    Ok((editable, primary))
}

pub(super) fn drawing_schema() -> serde_json::Value {
    serde_json::json!({
        "dependentSchemas":{"drawing_editable":super::grammar::forbidden(REGIONAL_RULES)},
        "if":{"properties":{"kind":{"const":PlotKind::Drawing.name()}}},
        "then":{"properties":{"drawing_editable":{"const":true},"primary_present":{"const":false}}},
        "else":{
            "if":{"required":["primary_present"],"properties":{"primary_present":{"const":false}}},
            "then":{"required":["drawing_editable"],"properties":{"drawing_editable":{"const":true}}}
        }
    })
}

pub(super) fn read_axis_order(
    fields: &dyn TableLike,
    kind: PlotKind,
    path: &str,
    coordinates: &crate::coordinates::Coordinates,
) -> Result<AxisOrder> {
    let Some(item) = fields.get("axis_order") else {
        return Ok(AxisOrder::Direct);
    };
    let order =
        AxisOrder::decode(item, None).map_err(|e| e.with_prefix(&format!("{path}.axis_order")))?;
    if order == AxisOrder::Transposed
        && (!AxisOrder::supports_transposition(kind)
            || !coordinates.is_cartesian()
            || fields
                .get("input")
                .and_then(Item::as_table_like)
                .and_then(|f| f.get("xy").or_else(|| f.get("wide")))
                .and_then(Item::as_table_like)
                .is_some_and(|xy| {
                    ["x_type", "y_type"]
                        .iter()
                        .any(|k| xy.get(k).is_some_and(|v| v.as_str() != Some("numeric")))
                })
            || INCOMPATIBLE_AXES.iter().any(|key| fields.contains_key(key)))
    {
        return Err(invalid(format!(
            "{path}.axis_order: transposition requires one Cartesian pair of numeric primary axes"
        )));
    }
    Ok(order)
}

fn capability_permissions(kind: PlotKind) -> Vec<(bool, &'static [&'static str])> {
    use Capability as Cap;
    let mut permissions: Vec<(bool, &'static [&'static str])> = [
        (Cap::SourceRows, &["source_rows"][..]),
        (Cap::Hue, &["hue"]),
        (Cap::Group, &["group"]),
        (Cap::SeriesKey, &["series_key"]),
        (Cap::Gaps, &["gaps"]),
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
                "keyed_annotation_values",
                "annotation_values",
                "annotation_kind",
                "heatmap_layout",
                "heatmap_annotations",
            ],
        ),
        (
            Cap::CellOptions,
            &[
                "highlight_cells",
                "keyed_display_mask",
                "display_mask",
                "cell_value_format",
                "x_order",
                "y_order",
            ],
        ),
        (
            Cap::CoefficientOptions,
            &[
                "estimate_labels",
                "estimate_label_format",
                "coefficient_reference_line",
            ],
        ),
        (
            Cap::SignificanceStyle,
            &["significance_mark_style", "significance"],
        ),
        (Cap::Guides, &["guides"]),
        (Cap::NativeScale, &["native_scale"]),
        (Cap::CategoryOrder, &["category_order"]),
        (Cap::SignedBars, &["color_by_sign"]),
        (Cap::ZeroLine, &["zero_line"]),
        (Cap::IntervalArms, &["interval_selection"]),
        (Cap::EstimateStatus, &["estimate_status"]),
        (
            Cap::Markers,
            &["markers_visible", "markers_at", "marker_distance"],
        ),
        (Cap::PathStroke, &["line_color"]),
        (Cap::CategoricalScale, &["categorical_color_scale"]),
        (
            Cap::TextAnnotation,
            &["panel_text_annotations", "panel_tags"],
        ),
        (Cap::PointOutline, &["point_outline_visible"]),
        (
            Cap::Legend,
            &["legend", "legend_composition", "legend_content"],
        ),
        (
            Cap::PointAlpha,
            &["point_alpha", "point_alpha_label_format"],
        ),
        (Cap::LineAlpha, &["line_alpha", "line_alpha_label_format"]),
        (Cap::FillAlpha, &["fill_alpha", "fill_alpha_label_format"]),
        (
            Cap::KernelDensity,
            &["density_kernel", "density_bandwidth", "density_adjust"],
        ),
        (Cap::RawOverlay, &["raw_overlay"]),
        (Cap::Positioned, &["position"]),
        (Cap::Facet, &["facet", "panel_themes"]),
    ]
    .into_iter()
    .map(|(capability, names)| (capability.admits(kind), names))
    .collect();
    permissions.push((
        Cap::Series.admits(kind) && kind != PlotKind::StageFunnel,
        &["series"],
    ));
    permissions
}

const STAGE_FUNNEL_FIELDS: &[&str] = &[
    "encoding",
    "stage_funnel_connectors",
    "stage_funnel_show_values",
    "stage_funnel_percent_labels",
    "stage_value_format",
    "stage_percent_format",
];

const WATERFALL_FIELDS: &[&str] = &[
    "waterfall_labels",
    "waterfall_connectors",
    "waterfall_terminal_total",
    "waterfall_direction_cues",
    "total_format",
];

const INDICATOR_FIELDS: &[&str] = &[
    "unit",
    "reference_unit",
    "target_unit",
    "number_format",
    "delta_format",
];

const RIDGELINE_FIELDS: &[&str] = &[
    "ridgeline_overlap",
    "ridgeline_normalization",
    "ridgeline_profile_scope",
    "ridgeline_grid_scope",
    "ridgeline_series_order",
];

const VIOLIN_FIELDS: &[&str] = &[
    "violin_side",
    "violin_inner",
    "violin_normalization",
    "violin_profile_scope",
    "violin_grid_scope",
    "violin_gap",
    "violin_orientation",
    "violin_series_order",
    "violin_show_means",
    "violin_show_extrema",
    "violin_show_medians",
    "violin_quantiles",
];

const DENSITY_FIELDS: &[&str] = &[
    "density_support",
    "density_boundary",
    "density_support_norm",
    "density_cumulative",
    "density_grid_scope",
    "density_normalization",
];

const ECDF_FIELDS: &[&str] = &[
    "ecdf_complementary",
    "ecdf_tail",
    "ecdf_stat",
    "ecdf_normalization",
];

const HISTOGRAM_FIELDS: &[&str] = &[
    "histogram_bins",
    "histogram_bin_scope",
    "histogram_normalization",
    "histogram_stat",
    "histogram_cumulative",
    "histogram_bin_closure",
    "histogram_bin_space",
    "histogram_bin_measure",
    "histogram_composite",
    "histogram_kde_overlay",
    "histogram_element",
];

const DOTPLOT_FIELDS: &[&str] = &[
    "binning",
    "bin_scope",
    "quantiles",
    "layout",
    "stack_direction",
    "dot_size",
    "stack_ratio",
];

const SUMMARY_LINE_FIELDS: &[&str] = &[
    "summary_statistic",
    "summary_interval",
    "summary_omit_null",
    "summary_output_unit",
];

const ERRORBAR_FIELDS: &[&str] = &[
    "errorbar_center",
    "errorbar_caps",
    "errorbar_arm_order",
    "errorbar_arm_color",
    "errorbar_arm_width",
    "errorbar_arm_pattern",
    "errorbar_cap_width",
    "x_interval_selection",
    "y_interval_selection",
];

fn bar_and_distribution_fields(kind: PlotKind) -> [(bool, &'static [&'static str]); 10] {
    let bars = matches!(
        kind,
        PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar
    );
    [
        (kind != PlotKind::Horizon, &["group"][..]),
        (
            bars,
            &[
                "bar_spacing",
                "bar_align",
                "bar_labels",
                "bar_label_format",
                "bar_point_layers",
            ][..],
        ),
        (
            kind == PlotKind::ConfusionMatrix,
            &["proportion_format"][..],
        ),
        (bars || kind == PlotKind::Ohlc, &["bar_width"]),
        (
            bars || matches!(
                kind,
                PlotKind::Stairs | PlotKind::Stem | PlotKind::Horizon | PlotKind::Area
            ),
            &["baseline"],
        ),
        (kind == PlotKind::Histogram, HISTOGRAM_FIELDS),
        (kind == PlotKind::Ecdf, ECDF_FIELDS),
        (kind == PlotKind::Density, DENSITY_FIELDS),
        (
            kind == PlotKind::Stackplot,
            &["alignment", "stack_baseline"],
        ),
        (
            matches!(
                kind,
                PlotKind::Stackplot | PlotKind::StackedBar | PlotKind::StackedHorizontalBar
            ),
            &["normalization"],
        ),
    ]
}

fn specialized_fields(kind: PlotKind) -> [(bool, &'static [&'static str]); 18] {
    [
        (
            kind == PlotKind::Euler,
            &[
                "mode",
                "shape",
                "seed",
                "max_iterations",
                "area_tolerance",
                "allow_approximate",
                "region_labels",
                "boundaries",
            ],
        ),
        (
            matches!(kind, PlotKind::Upset | PlotKind::Euler),
            &["missing"],
        ),
        (kind == PlotKind::Timeline, &["overlap"]),
        (kind == PlotKind::Ohlc, &["style"]),
        (
            kind == PlotKind::Upset,
            &[
                "intersection_mode",
                "sort_by",
                "min_intersection",
                "max_intersections",
                "include_outside",
                "include_empty_subsets",
                "attribute_panels",
            ],
        ),
        (
            kind == PlotKind::CalendarHeatmap,
            &[
                "week_start",
                "month_borders",
                "aggregate",
                "timezone",
                "locale",
                "show_values",
            ],
        ),
        (
            matches!(kind, PlotKind::Line | PlotKind::LinePath),
            &["connection"],
        ),
        (kind == PlotKind::Step, &["step_where"]),
        (
            kind == PlotKind::Stairs,
            &["stairs_orientation", "stairs_fill", "stairs_close_chord"],
        ),
        (
            !matches!(kind, PlotKind::Matrix | PlotKind::Marginal),
            &["connectors"],
        ),
        (kind == PlotKind::Marginal, &["marginal"]),
        (
            kind == PlotKind::Matrix,
            &[matrix_numbers::FIELD, super::matrix_units::FIELD, "matrix"],
        ),
        (kind == PlotKind::Drawing, &["drawing_axes"]),
        (
            kind == PlotKind::Interaction,
            &["interaction_connectors", "interaction_styles"],
        ),
        (
            kind == PlotKind::Waffle,
            &[
                "rows",
                "columns",
                "order",
                "start",
                "gap",
                "unit_value",
                "unit_value_unit",
                "rounding",
            ],
        ),
        (kind == PlotKind::Waterfall, WATERFALL_FIELDS),
        (kind == PlotKind::StageFunnel, STAGE_FUNNEL_FIELDS),
        (kind == PlotKind::Indicator, INDICATOR_FIELDS),
    ]
}

fn permissions(kind: PlotKind) -> Vec<(bool, &'static [&'static str])> {
    let mut permissions = capability_permissions(kind);
    let filled_region = matches!(
        kind,
        PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween
    );
    permissions.extend(bar_and_distribution_fields(kind));
    permissions.extend([
        (kind == PlotKind::Qq, &["qq_line"][..]),
        (
            kind.admits_pairwise_significance(),
            &["significance_layout"],
        ),
        (kind == PlotKind::Raincloud, &["raincloud_hue_label"]),
        (kind == PlotKind::Violin, VIOLIN_FIELDS),
        (kind == PlotKind::Ridgeline, RIDGELINE_FIELDS),
        (
            kind == PlotKind::Line,
            &["band", "point_layers", "line_width_label"],
        ),
        (kind == PlotKind::SummaryLine, SUMMARY_LINE_FIELDS),
        (
            crate::kind::Capability::ObservationPoints.admits(kind),
            &["labels_at", "point_size_label"],
        ),
        (kind == PlotKind::Regression, &["regression_band"]),
        (kind == PlotKind::LinePath, &["line_path_style"]),
        (kind == PlotKind::Stem, &["stem_head"]),
        (kind == PlotKind::Errorbar, ERRORBAR_FIELDS),
        (
            filled_region
                || matches!(
                    kind,
                    PlotKind::Stem | PlotKind::Strip | PlotKind::Eventplot | PlotKind::Dotplot
                ),
            &["orientation"],
        ),
        (filled_region || kind == PlotKind::Horizon, &["interpolate"]),
        (
            kind == PlotKind::Horizon,
            &[
                "bands",
                "band_width",
                "band_width_unit",
                "negative",
                "saturate",
            ],
        ),
        (kind == PlotKind::FillBetween, &["condition"]),
        (
            kind == PlotKind::Rugplot,
            &["rug_side", "rug_length", "rug_baseline"],
        ),
        (kind == PlotKind::Eventplot, &["event_length"]),
        (kind == PlotKind::Dotplot, DOTPLOT_FIELDS),
    ]);
    permissions.extend(specialized_fields(kind));
    permissions
}
pub(super) fn permits(kind: PlotKind, name: &str) -> bool {
    if crate::recipe::table::FIELDS.contains(&name) {
        return kind == PlotKind::Table;
    }
    if kind == PlotKind::Table {
        return matches!(
            name,
            "kind"
                | "scope"
                | "binding"
                | "input"
                | "theme"
                | "default_theme"
                | "alt_text"
                | "title"
                | "subtitle"
                | "caption"
                | "text_layouts"
                | "size"
                | "source_rows"
        );
    }
    permissions(kind)
        .into_iter()
        .all(|(allowed, fields)| allowed || !fields.contains(&name))
}

fn axis_permissions(kind: PlotKind, index: usize) -> [(bool, &'static [&'static str]); 2] {
    use Capability as Cap;
    let numeric = [Cap::NumericX, Cap::NumericY][index].admits(kind);
    let categorical = [Cap::CategoricalX, Cap::CategoricalY][index].admits(kind);
    [
        (
            numeric,
            &[
                "source_unit",
                "target_unit",
                "equivalency",
                "references",
                "window",
                "ticks",
                "generation",
                "time_generation",
                "format",
                "scale",
                "reversed",
                "breaks",
                "minor_ticks",
                "minor_format",
            ],
        ),
        (categorical, &["category_labels"]),
    ]
}

pub(super) fn axis_permits(kind: PlotKind, index: usize, name: &str) -> bool {
    axis_permissions(kind, index)
        .iter()
        .all(|(allowed, fields)| *allowed || !fields.contains(&name))
}

fn text_permissions(kind: PlotKind) -> Vec<(bool, &'static [&'static str])> {
    use Capability as Cap;
    let mut permissions = [
        (Cap::XAxisText, &["x_tick"][..]),
        (Cap::YAxisText, &["y_tick"]),
        (Cap::Facet, &["facet_row", "facet_column"]),
        (Cap::Legend, &["guide_title", "guide_entry", "guide_number"]),
        (Cap::HeatmapOptions, &["null_row"]),
        (Cap::CellOptions, &["value"]),
        (Cap::EstimateDetailText, &["estimate"]),
        (Cap::SignificanceStyle, &["significance"]),
    ]
    .into_iter()
    .map(|(cap, fields)| (cap.admits(kind), fields))
    .collect::<Vec<_>>();
    permissions.extend([
        (
            kind == PlotKind::Matrix,
            &["matrix_row", "matrix_column"][..],
        ),
        (kind == PlotKind::Waterfall, &["total"]),
    ]);
    permissions
}

pub(super) fn forbidden_text_fields(kind: PlotKind) -> Vec<&'static str> {
    text_permissions(kind)
        .into_iter()
        .filter(|(allowed, _)| !*allowed)
        .flat_map(|(_, fields)| fields.iter().copied())
        .collect()
}

fn validate_axis_and_text_owners(fields: &dyn TableLike, kind: PlotKind, path: &str) -> Result<()> {
    if let Some(axes) = fields.get("axes").and_then(Item::as_table_like) {
        for (index, name) in ["x", "y"].into_iter().enumerate() {
            if let Some(axis) = axes.get(name).and_then(Item::as_table_like) {
                let path = format!("{path}.axes.{name}");
                for (allowed, fields) in axis_permissions(kind, index) {
                    require_fields(axis, kind, &path, allowed, fields)?;
                }
            }
        }
    }
    if let Some(roles) = fields.get("text_layouts").and_then(Item::as_table_like) {
        let path = format!("{path}.text_layouts");
        for (allowed, fields) in text_permissions(kind) {
            require_fields(roles, kind, &path, allowed, fields)?;
        }
    }
    Ok(())
}
