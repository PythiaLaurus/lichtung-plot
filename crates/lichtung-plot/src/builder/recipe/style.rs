//! The visual part of an actual Plot owner. Applying it never rebuilds input.

use crate::recipe::guide::ContentStyle;
use std::sync::Arc;

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    alpha::{AlphaInputs, AlphaTarget},
    input::PlotInput,
    kind::{Capability, Marker},
    plots::ConnectionTemplate,
    recipe::{
        codec::{field, invalid, table, Codec, Encode, TryEncode},
        figure::plot_kind,
        style::{is_style, style_theme, ProseStyle},
        Recipe,
    },
    spec::{
        BarSpacing, HistogramElement, LegendComposition, LegendPolicy, LinePathStyle, PlotKind,
        RawOverlay, StepWhere,
    },
    text::roles::TextRoles,
    NumericFormat, Result, Theme,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    authored, components,
    opacity::{AlphaStyle, TARGETS},
    PlotDescription,
};

mod axis_text;
mod guide_text;
mod layers;
pub(crate) use layers::{GuideAppearance, STYLE_GUIDE};
mod native;
pub(super) use native::BracketStyle;
mod null_rows;
mod numbers;
pub(crate) mod time;

pub(super) type StyleEdit = Box<dyn FnOnce(&mut PlotDescription) -> Result<()>>;

const FIELDS: &[&str] = &[
    "scope",
    "kind",
    "components",
    "cells",
    "table",
    "theme",
    "panel_themes",
    "insets",
    "inset_edits",
    "title",
    "subtitle",
    "caption",
    "x_label",
    "y_label",
    "color_label",
    "raincloud_hue_label",
    "point_size_label",
    "line_width_label",
    "series_key",
    "labels_at",
    "added_layers",
    "raw_overlay",
    "line_path_style",
    "connection",
    "step_where",
    "stairs_orientation",
    "stairs_fill",
    "stairs_close_chord",
    "interpolate",
    "rug_side",
    "rug_length",
    "rug_baseline",
    "event_length",
    "stack_direction",
    "dot_size",
    "stack_ratio",
    "layout",
    "overlap",
    "style",
    "interaction_connectors",
    "order",
    "start",
    "gap",
    "waterfall_connectors",
    "waterfall_terminal_total",
    "waterfall_direction_cues",
    "encoding",
    "stage_funnel_connectors",
    "stage_funnel_show_values",
    "stage_funnel_percent_labels",
    "stage_value_format",
    "stage_percent_format",
    "legend",
    "legend_content",
    "legend_composition",
    "bar_spacing",
    "histogram_element",
    "bar_width",
    "bar_align",
    "bar_labels",
    "point_outline_visible",
    "markers_visible",
    "markers_at",
    "marker_distance",
    "color_by_sign",
    "zero_line",
    "text_layouts",
    "axes",
    "local_axis_overrides",
    axis_text::FIELD,
    "color_label_format",
    "estimate_labels",
    "estimate_label_format",
    "bar_label_format",
    "total_format",
    "number_format",
    "delta_format",
    "heatmap_annotations",
    "cell_value_format",
    "proportion_format",
    "point_alpha_label_format",
    "line_alpha_label_format",
    "fill_alpha_label_format",
    super::matrix_numbers::FIELD,
    "categorical_color_scale",
    "continuous_color_scale",
    "significance_mark_style",
    "significance_layout",
    "interaction_styles",
    "guides",
    "point_layers",
    "bar_point_layers",
    "panel_text_annotations",
    "panel_tags",
    null_rows::FIELD,
    "waterfall_labels",
    "point_alpha",
    "line_alpha",
    "fill_alpha",
    "endpoints",
    "fixed_color",
    "primary_visible",
    "point_color",
    "point_size",
    "line_color",
    "line_width",
    "point_shape_override",
    "point_outline_stroke",
    "primary_path_effects",
    "element_overrides",
];

pub(crate) struct PlotStyle {
    kind: PlotKind,
    theme: Option<Arc<Theme>>,
    panel_themes: super::panel_themes::Entries,
    insets: StyleEdit,
    basic: StyleEdit,
    components: StyleEdit,
    numbers: StyleEdit,
    layers: StyleEdit,
    alpha: Vec<(AlphaTarget, AlphaStyle)>,
    overrides: Vec<super::overrides::PortableOverrideEntry>,
}

fn capture_prose(description: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let payload = &description.payload;
    for (key, text) in [
        ("title", &description.title),
        ("subtitle", &description.subtitle),
        ("caption", &payload.caption),
        ("x_label", &payload.x_label),
        ("y_label", &payload.y_label),
    ] {
        ProseStyle::insert(fields, key, text)?;
    }
    Ok(())
}

fn capture_paths(description: &PlotDescription, fields: &mut InlineTable) {
    let payload = &description.payload;
    authored(
        fields,
        "line_path_style",
        &description.line_path_style,
        &LinePathStyle::default(),
    );
    if let Some(connection) = &description.line_connection {
        fields.insert("connection", connection.encode());
    }
    authored(
        fields,
        "step_where",
        &description.step_where,
        &StepWhere::default(),
    );
    authored(
        fields,
        "stairs_orientation",
        &payload.stairs_orientation,
        &crate::coordinates::Orientation::Vertical,
    );
    authored(fields, "stairs_fill", &payload.stairs_fill, &false);
    authored(
        fields,
        "stairs_close_chord",
        &payload.stairs_close_chord,
        &false,
    );
    if matches!(
        description.kind(),
        PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween
    ) {
        authored(
            fields,
            "interpolate",
            &payload.fill_interpolate,
            &crate::plots::FillInterpolate::default(),
        );
        authored(
            fields,
            "orientation",
            &payload.fill_orientation,
            &crate::coordinates::Orientation::Vertical,
        );
    }
    if description.kind() == PlotKind::Rugplot {
        authored(
            fields,
            "rug_side",
            &description.rug_side_spec(),
            &crate::coordinates::AxisSide::Bottom,
        );
        if let Some(length) = &payload.rug_length {
            fields.insert("rug_length", length.encode());
        }
        authored(
            fields,
            "rug_baseline",
            &payload.rug_baseline,
            &crate::plots::RugBaseline::default(),
        );
    }
    if description.kind() == PlotKind::Eventplot {
        authored(
            fields,
            "orientation",
            &description.event_orientation_spec(),
            &crate::coordinates::Orientation::Horizontal,
        );
        if let Some(length) = &payload.event_length {
            fields.insert("event_length", length.encode());
        }
    }
    capture_dotplot(description, fields);
    if description.kind() == PlotKind::Timeline {
        authored(
            fields,
            "overlap",
            &description.timeline_overlap_spec(),
            &crate::plots::TimelineOverlap::default(),
        );
    }
    if description.kind() == PlotKind::Ohlc {
        authored(
            fields,
            "style",
            &description.ohlc_style_spec(),
            &crate::plots::OhlcStyle::default(),
        );
    }
}

fn read_paths(fields: &dyn TableLike) -> Result<StyleEdit> {
    let line_path_style = field(fields, "line_path_style", Some(LinePathStyle::default()))?;
    let connection: Option<ConnectionTemplate> = field(fields, "connection", Some(None))?;
    let step_where = field(fields, "step_where", Some(StepWhere::default()))?;
    let stairs_orientation = field(
        fields,
        "stairs_orientation",
        Some(crate::coordinates::Orientation::Vertical),
    )?;
    let stairs_fill = field(fields, "stairs_fill", Some(false))?;
    let stairs_close_chord = field(fields, "stairs_close_chord", Some(false))?;
    let fill_interpolate = field(
        fields,
        "interpolate",
        Some(crate::plots::FillInterpolate::default()),
    )?;
    let rug_side = field(
        fields,
        "rug_side",
        Some(crate::coordinates::AxisSide::Bottom),
    )?;
    let rug_length: Option<crate::theme::RelativeSpacing> =
        field(fields, "rug_length", Some(None))?;
    let rug_baseline = field(
        fields,
        "rug_baseline",
        Some(crate::plots::RugBaseline::default()),
    )?;
    let event_orientation: Option<crate::coordinates::Orientation> =
        field(fields, "orientation", Some(None))?;
    let event_length: Option<crate::theme::RelativeSpacing> =
        field(fields, "event_length", Some(None))?;
    let dots = read_dotplot(fields, event_orientation)?;
    let timeline_overlap: Option<crate::plots::TimelineOverlap> =
        field(fields, "overlap", Some(None))?;
    let ohlc_style: Option<crate::plots::OhlcStyle> = field(fields, "style", Some(None))?;
    Ok(Box::new(move |description| {
        description.line_path_style = line_path_style;
        description.line_connection = connection.map(Box::new);
        description.step_where = step_where;
        let kind = description.kind();
        let payload = description.payload_mut();
        payload.stairs_orientation = stairs_orientation;
        payload.stairs_fill = stairs_fill;
        payload.stairs_close_chord = stairs_close_chord;
        if matches!(
            kind,
            PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween
        ) {
            payload.fill_interpolate = fill_interpolate;
            if let Some(orient) = event_orientation {
                payload.fill_orientation = orient;
            }
        }
        if let PlotInput::Rugplot { side, .. } = Arc::make_mut(&mut payload.input) {
            crate::plots::rugplot::validate_rug_length(rug_length.as_ref())?;
            rug_baseline.validate()?;
            *side = rug_side;
            payload.rug_length = rug_length;
            payload.rug_baseline = rug_baseline;
        }
        if let PlotInput::Eventplot { orientation, .. } = Arc::make_mut(&mut payload.input) {
            crate::plots::eventplot::validate_event_length(event_length.as_ref())?;
            if let Some(orient) = event_orientation {
                *orientation = orient;
            }
            payload.event_length = event_length;
        }
        if let PlotInput::Timeline {
            start,
            lanes,
            lane_extent,
            overlap,
            ..
        } = Arc::make_mut(&mut payload.input)
        {
            if let Some(next_overlap) = timeline_overlap {
                crate::input::timeline::validate_lane_placement(
                    start.len(),
                    lanes.as_ref(),
                    lane_extent.as_ref(),
                    next_overlap,
                )?;
                *overlap = next_overlap;
            }
        }
        if let PlotInput::Ohlc { style, .. } = Arc::make_mut(&mut payload.input) {
            if let Some(next_style) = ohlc_style {
                *style = next_style;
            }
        }
        dots(description)
    }))
}

fn capture_dotplot(description: &PlotDescription, fields: &mut InlineTable) {
    if description.kind() == PlotKind::Dotplot {
        let dp = &description.payload.dotplot;
        authored(
            fields,
            "orientation",
            &dp.orientation,
            &crate::coordinates::Orientation::Horizontal,
        );
        authored(
            fields,
            "stack_direction",
            &dp.stack_direction,
            &crate::plots::StackDirection::Up,
        );
        if dp.explicit_layout || dp.layout != crate::plots::QuantileDotLayout::Stack {
            fields.insert("layout", dp.layout.encode());
        }
        if dp.dot_size.to_bits() != 1.0_f64.to_bits() {
            fields.insert("dot_size", dp.dot_size.encode());
        }
        if dp.stack_ratio.to_bits() != 1.0_f64.to_bits() {
            fields.insert("stack_ratio", dp.stack_ratio.encode());
        }
    }
}

fn read_dotplot(
    fields: &dyn TableLike,
    orientation: Option<crate::coordinates::Orientation>,
) -> Result<StyleEdit> {
    let dotplot_stack_direction: Option<crate::plots::StackDirection> =
        field(fields, "stack_direction", Some(None))?;
    let dotplot_layout: Option<crate::plots::QuantileDotLayout> =
        field(fields, "layout", Some(None))?;
    let dotplot_size: Option<f64> = field(fields, "dot_size", Some(None))?;
    let dotplot_stack_ratio: Option<f64> = field(fields, "stack_ratio", Some(None))?;
    Ok(Box::new(move |description| {
        let payload = description.payload_mut();
        if let PlotInput::Dotplot(input) = payload.input.as_ref() {
            if let Some(orient) = orientation {
                payload.dotplot.orientation = orient;
            }
            if let Some(dir) = dotplot_stack_direction {
                payload.dotplot.stack_direction = dir;
            }
            if let Some(lay) = dotplot_layout {
                payload.dotplot.layout = lay;
                payload.dotplot.explicit_layout = true;
            }
            if let Some(size) = dotplot_size {
                crate::input::dotplot::validate_positive_finite(size, "dotplot dot_size")?;
                payload.dotplot.dot_size = size;
            }
            if let Some(ratio) = dotplot_stack_ratio {
                crate::input::dotplot::validate_positive_finite(ratio, "dotplot stack_ratio")?;
                payload.dotplot.stack_ratio = ratio;
            }
            payload
                .dotplot
                .validate(input, payload.source_rows.as_ref())?;
        }
        Ok(())
    }))
}

fn capture_basic(description: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let payload = &description.payload;
    payload.legend_content.capture_content_style(fields)?;
    authored(
        fields,
        "raw_overlay",
        &description.raw_overlay,
        &RawOverlay::default(),
    );
    capture_paths(description, fields);
    if let Some(value) = description.interaction_connectors {
        fields.insert("interaction_connectors", value.encode());
    }
    if description.kind() == PlotKind::Waffle {
        payload.waffle.capture_layout(fields);
    }
    payload.waterfall_display.capture(fields);
    payload.stage_funnel_display.capture(fields);
    authored(
        fields,
        "legend_composition",
        &description.legend_composition,
        &LegendComposition::default(),
    );
    authored(
        fields,
        "legend",
        &payload.legend_policy,
        &LegendPolicy::Automatic,
    );
    crate::recipe::bar_controls::capture_style(description, fields)?;
    authored(
        fields,
        "histogram_element",
        &payload.histogram_element,
        &HistogramElement::default(),
    );
    authored(
        fields,
        "point_outline_visible",
        &payload.point_outline_visible,
        &true,
    );
    authored(
        fields,
        "markers_visible",
        &payload.markers_visible,
        &description.kind.markers_visible_by_default(),
    );
    if !matches!(&payload.markers_at,Some(crate::elements::MarkerSelection::Slots(s)) if matches!(s.get_rule(),crate::elements::IntervalRule::Mask(_)))
    {
        super::intervals::capture_markers(
            payload.markers_at.as_ref(),
            fields,
            &mut super::Capture::new(),
            "style",
        )?;
    }
    authored(fields, "color_by_sign", &payload.color_by_sign, &false);
    authored(fields, "zero_line", &payload.zero_line, &false);
    if let Some(value) = &payload.categorical_color_scale {
        fields.insert("categorical_color_scale", value.encode());
    }
    if let Some(value) = &payload.continuous_color_scale {
        if !value.is_portable() {
            return Err(crate::Error::Data(
                "continuous_color_scale.normalization uses a non-portable callback function and cannot be exported to a style recipe".into(),
            ));
        }
        fields.insert("continuous_color_scale", value.try_encode(None)?);
    }
    if let Some(value) = payload.significance_layout {
        fields.insert("significance_layout", value.encode());
    }
    if let Some(value) = &description.significance_mark_style {
        fields.insert("significance_mark_style", value.encode());
    }
    if let Some(value) = &payload.interaction_styles {
        fields.insert(
            "interaction_styles",
            crate::recipe::codec::try_array(value, None)?,
        );
    }
    if let PlotInput::Dumbbell { endpoints, .. } = payload.input.as_ref() {
        let mut appearance = InlineTable::new();
        appearance.insert("left_color", endpoints.left_color().encode());
        appearance.insert("right_color", endpoints.right_color().encode());
        fields.insert("endpoints", appearance.into());
    }
    if let Some(color) = description.beeswarm_fixed_color() {
        fields.insert("fixed_color", color.encode());
    }
    capture_v04_style(description, fields)
}

fn capture_v04_style(description: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    if let Some(input) = description.payload.path_color.as_ref().filter(|p| {
        matches!(
            p.channel(),
            crate::scales::ColorChannel::Literal(_) | crate::scales::ColorChannel::Fixed(_)
        )
    }) {
        super::overrides::capture_path_color(input, &mut super::Capture::new(), "style", fields)?;
    }

    let payload = &description.payload;
    if let Some(vis) = payload.primary_visible {
        fields.insert("primary_visible", Value::from(vis));
    }
    if matches!(description.kind(), PlotKind::Scatter | PlotKind::Strip) {
        if let Some(crate::scales::ColorChannel::Fixed(c)) = &payload.point_color {
            let mut pc = InlineTable::new();
            pc.insert("kind", Value::from("fixed"));
            pc.insert("color", c.encode());
            fields.insert("point_color", Value::from(pc));
        }
        if let Some(r) = description.point_size_fixed_spec() {
            let mut ps = InlineTable::new();
            ps.insert("fixed", r.encode());
            fields.insert("point_size", Value::from(ps));
        } else if let Some((_, scale)) = description.point_size_spec() {
            let mut ps = InlineTable::new();
            ps.insert("scale", super::overrides::encode_size_scale(scale)?);
            fields.insert("point_size", Value::from(ps));
        }
    }
    if description.kind() == PlotKind::Line {
        if let Some(w) = description.line_width_fixed_spec() {
            let mut lw = InlineTable::new();
            lw.insert("fixed", w.encode());
            fields.insert("line_width", Value::from(lw));
        } else if let Some((_, scale)) = description.line_width_spec() {
            let mut lw = InlineTable::new();
            lw.insert("scale", super::overrides::encode_width_scale(scale)?);
            fields.insert("line_width", Value::from(lw));
        }
    }
    if let Some(sh) = &payload.point_shape_override {
        fields.insert("point_shape_override", sh.encode());
    }
    match &payload.point_outline_stroke {
        crate::style::StyleOverride::Inherited => {}
        crate::style::StyleOverride::Disabled => {
            fields.insert("point_outline_stroke", Value::from(false));
        }
        crate::style::StyleOverride::Set(s) => {
            fields.insert("point_outline_stroke", s.try_encode(None)?);
        }
    }
    if !payload.primary_path_effects.is_empty() {
        fields.insert(
            "primary_path_effects",
            super::overrides::encode_path_effects(&payload.primary_path_effects, None)?,
        );
    }
    Ok(())
}

fn alpha_capability(target: AlphaTarget) -> Capability {
    match target {
        AlphaTarget::Point => Capability::PointAlpha,
        AlphaTarget::Line => Capability::LineAlpha,
        AlphaTarget::Fill => Capability::FillAlpha,
    }
}

fn capture_alpha(kind: PlotKind, alpha: &AlphaInputs, fields: &mut InlineTable) -> Result<()> {
    for (name, target) in TARGETS {
        if alpha_capability(target).admits(kind) && !alpha.get(target).is_theme() {
            fields.insert(name, AlphaStyle::capture(alpha.get(target))?);
        }
    }
    Ok(())
}

fn read_prose(fields: &dyn TableLike) -> Result<StyleEdit> {
    let title = ProseStyle::read(fields, "title")?;
    let subtitle = ProseStyle::read(fields, "subtitle")?;
    let caption = ProseStyle::read(fields, "caption")?;
    let x_label = ProseStyle::read(fields, "x_label")?;
    let y_label = ProseStyle::read(fields, "y_label")?;
    let guides = guide_text::read(fields)?;
    Ok(Box::new(move |description| {
        guides(description)?;
        title.apply(&mut description.title, "title")?;
        subtitle.apply(&mut description.subtitle, "subtitle")?;
        let payload = description.payload_mut();
        caption.apply(&mut payload.caption, "caption")?;
        x_label.apply(&mut payload.x_label, "x_label")?;
        y_label.apply(&mut payload.y_label, "y_label")?;
        Ok(())
    }))
}

const ENDPOINT_STYLE_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<crate::Color>("left_color"),
    grammar::mandatory::<crate::Color>("right_color"),
];

fn input_paint(fields: &dyn TableLike, kind: PlotKind) -> Result<StyleEdit> {
    let endpoints = fields
        .get("endpoints")
        .map(|item| {
            let fields = grammar::record_fields(item, ENDPOINT_STYLE_FIELDS)?;
            Ok::<_, crate::Error>((
                field::<crate::Color>(fields, "left_color", None)?,
                field::<crate::Color>(fields, "right_color", None)?,
            ))
        })
        .transpose()?;
    let color = field::<Option<crate::Color>>(fields, "fixed_color", Some(None))?;
    if endpoints.is_some() && kind != PlotKind::Dumbbell {
        return Err(invalid("endpoint paint requires Dumbbell content"));
    }
    if fields.contains_key("fixed_color") && kind != PlotKind::Beeswarm {
        return Err(invalid("fixed color style requires Beeswarm content"));
    }
    Ok(Box::new(move |description| {
        if let Some((left, right)) = endpoints {
            let PlotInput::Dumbbell { endpoints, .. } =
                Arc::make_mut(&mut description.payload_mut().input)
            else {
                unreachable!("validated endpoint owner")
            };
            *endpoints = crate::plots::DumbbellEndpoints::new(
                endpoints.left_label(),
                left,
                endpoints.right_label(),
                right,
            )?;
        }
        if kind == PlotKind::Beeswarm {
            let PlotInput::Beeswarm { color: target, .. } =
                Arc::make_mut(&mut description.payload_mut().input)
            else {
                unreachable!("validated beeswarm owner")
            };
            if matches!(target, Some(crate::scales::ColorSource::Numeric(_))) {
                if color.is_some() {
                    return Err(invalid(
                        "fixed color style would replace a numeric color domain",
                    ));
                }
            } else {
                *target = color.map(crate::scales::ColorSource::Fixed);
            }
        }
        Ok(())
    }))
}

enum ScalarStyle<T> {
    Fixed(f64),
    Mapped(T),
}

fn decode_scalar<T>(
    decode: fn(&Item) -> Result<T>,
    fields: &dyn TableLike,
    name: &str,
    required_kind: PlotKind,
    kind: PlotKind,
) -> Result<Option<ScalarStyle<T>>> {
    fields
        .get(name)
        .map(|it| {
            if kind != required_kind {
                return Err(invalid(format!(
                    "{name} style requires {} content",
                    required_kind.name()
                )));
            }
            if it.get("scale").is_some() {
                let fields = table(it, &["scale"])?;
                return decode(fields.get("scale").expect("scale field")).map(ScalarStyle::Mapped);
            }
            let t = table(it, &["fixed"])?;
            let v: f64 = field(t, "fixed", None)?;
            if !v.is_finite() || v < 0.0 {
                return Err(invalid(format!(
                    "{name}.fixed must be finite and non-negative"
                )));
            }
            Ok(ScalarStyle::Fixed(v))
        })
        .transpose()
}

fn validate_scalar_units(
    unit: Option<&crate::units::Unit>,
    values: &crate::NumericValues,
    relation: Option<crate::units::Equivalency>,
) -> Result<()> {
    match (unit, values.get_unit()) {
        (Some(from), Some(to)) => {
            from.converter_in(to, relation)?;
        }
        (None, None) => {}
        _ => {
            return Err(invalid(
                "explicit scale domain and target require compatible measurement units",
            ))
        }
    }
    Ok(())
}

fn apply_v04_channels(
    description: &mut PlotDescription,
    kind: PlotKind,
    point_color: Option<crate::Color>,
    point_size: Option<ScalarStyle<crate::scales::SizeScale>>,
    line_width: Option<ScalarStyle<crate::scales::WidthScale>>,
) -> Result<()> {
    use crate::builder::description::{LineWidthDeclaration, PointSizeDeclaration};
    if matches!(kind, PlotKind::Scatter | PlotKind::Strip) {
        let target_color_mapped = description
            .payload
            .point_color
            .as_ref()
            .is_some_and(|ch| !matches!(ch, crate::scales::ColorChannel::Fixed(_)));
        if target_color_mapped {
            if point_color.is_some() {
                return Err(invalid(
                    "fixed point_color style would replace a mapped point_color domain",
                ));
            }
        } else {
            description.set_point_color(point_color.map(crate::scales::ColorChannel::Fixed));
        }
        match (point_size, description.point_size_spec()) {
            (Some(ScalarStyle::Mapped(scale)), Some((values, _))) => {
                if scale.get_domain().is_some() {
                    validate_scalar_units(
                        scale.get_domain_unit(),
                        values,
                        description.scale_relation(&crate::scales::ScaleChannel::PointSize.into()),
                    )?;
                }
                description.payload_mut().point_size =
                    Some(PointSizeDeclaration::Mapped(values.clone(), scale));
            }
            (Some(ScalarStyle::Fixed(value)), None) => {
                description.set_point_size(Some(PointSizeDeclaration::Fixed(value)));
            }
            (None, None) => description.set_point_size(None),
            (None, Some(_)) => {}
            _ => {
                return Err(invalid(
                    "point_size style requires a matching fixed or mapped domain",
                ))
            }
        }
    }
    if kind == PlotKind::Line {
        match (line_width, description.line_width_spec()) {
            (Some(ScalarStyle::Mapped(scale)), Some((values, _))) => {
                if scale.get_domain().is_some() {
                    validate_scalar_units(
                        scale.get_domain_unit(),
                        values,
                        description.scale_relation(&crate::scales::ScaleChannel::LineWidth.into()),
                    )?;
                }
                description.payload_mut().line_width =
                    Some(LineWidthDeclaration::Mapped(values.clone(), scale));
            }
            (Some(ScalarStyle::Fixed(value)), None) => {
                description.set_line_width(Some(LineWidthDeclaration::Fixed(value)));
            }
            (None, None) => description.set_line_width(None),
            (None, Some(_)) => {}
            _ => {
                return Err(invalid(
                    "line_width style requires a matching fixed or mapped domain",
                ))
            }
        }
    }
    Ok(())
}

fn read_v04_style(fields: &dyn TableLike, kind: PlotKind, outline: bool) -> Result<StyleEdit> {
    let primary_visible: Option<bool> = fields
        .get("primary_visible")
        .map(|it| bool::decode(it, None))
        .transpose()?;
    let path_color = fields
        .get("line_color")
        .map(super::overrides::read_path_style)
        .transpose()?;
    let point_color: Option<crate::Color> = fields
        .get("point_color")
        .map(|it| {
            if !matches!(kind, PlotKind::Scatter | PlotKind::Strip) {
                return Err(invalid(
                    "point_color style requires Scatter or Strip content",
                ));
            }
            let t = table(it, &["kind", "color"])?;
            let k: String = field(t, "kind", None)?;
            if k != "fixed" {
                return Err(invalid(
                    "style recipe point_color only supports fixed colors (kind = \"fixed\")",
                ));
            }
            field::<crate::Color>(t, "color", None)
        })
        .transpose()?;
    let point_size = decode_scalar(
        super::overrides::decode_size_scale,
        fields,
        "point_size",
        if kind == PlotKind::Strip {
            PlotKind::Strip
        } else {
            PlotKind::Scatter
        },
        kind,
    )?;
    let line_width = decode_scalar(
        super::overrides::decode_width_scale,
        fields,
        "line_width",
        PlotKind::Line,
        kind,
    )?;
    let point_shape_override = fields
        .get("point_shape_override")
        .map(|it| crate::style::PointShape::decode(it, None))
        .transpose()?;
    let explicit_outline_stroke = fields
        .get("point_outline_stroke")
        .map(|v| {
            if v.as_bool() == Some(false) {
                Ok::<_, crate::Error>(crate::style::StyleOverride::Disabled)
            } else {
                Ok(crate::style::StyleOverride::Set(
                    super::overrides::decode_stroke(v)?,
                ))
            }
        })
        .transpose()?;
    if !outline
        && matches!(
            explicit_outline_stroke,
            Some(crate::style::StyleOverride::Set(_))
        )
    {
        return Err(invalid(
            "conflicting point_outline_visible = false and explicit point_outline_stroke",
        ));
    }
    let resolved_outline_stroke = match explicit_outline_stroke {
        Some(st) => st,
        None if !outline => crate::style::StyleOverride::Disabled,
        None => crate::style::StyleOverride::Inherited,
    };
    let primary_path_effects = fields
        .get("primary_path_effects")
        .map(super::overrides::decode_path_effects)
        .transpose()?
        .unwrap_or_default();
    Ok(Box::new(move |description| {
        apply_v04_channels(description, kind, point_color, point_size, line_width)?;
        if path_color.is_some()
            || description.payload.path_color.as_ref().is_some_and(|p| {
                matches!(
                    p.channel(),
                    crate::scales::ColorChannel::Literal(_) | crate::scales::ColorChannel::Fixed(_)
                )
            })
        {
            description.payload_mut().path_color = path_color;
            description.renew_role(crate::data::DataRole::LineColor);
        }

        description.set_primary_visible(primary_visible);
        description.set_primary_point_shape(point_shape_override);
        description.set_primary_point_outline(resolved_outline_stroke);
        description.set_primary_path_effects(primary_path_effects);
        Ok(())
    }))
}

fn check_color_reference(
    description: &PlotDescription,
    continuous: Option<&crate::scales::ContinuousColorScale>,
    color_unit: Option<&str>,
) -> Result<()> {
    if let Some(scale) = continuous
        .filter(|scale: &&crate::scales::ContinuousColorScale| scale.has_physical_parameters())
    {
        let source = description
            .scalar_color()
            .and_then(crate::NumericValues::get_unit);
        match (scale.get_reference_unit(), source) {
            (Some(from), Some(to)) => {
                from.converter_in(
                    to,
                    description.scale_relation(&description.primary_color_channel().into()),
                )
                .map_err(|e| e.with_prefix("continuous_color_scale"))?;
            }
            (None, None) => {
                let target_unit = description
                    .color_label_format_spec()
                    .and_then(|format| format.unit_reference());
                if color_unit != target_unit {
                    return Err(invalid(
                        "explicit color scale has an incompatible literal unit reference",
                    ));
                }
            }
            _ => {
                return Err(invalid(
                    "explicit color scale and target require compatible measurement units",
                ))
            }
        }
    }
    Ok(())
}

fn read_bar_style(fields: &dyn TableLike) -> Result<StyleEdit> {
    let bar_width = fields
        .get("bar_width")
        .map(crate::recipe::bar_controls::decode_static_width)
        .transpose()?;
    let bar_align = fields
        .get("bar_align")
        .map(crate::recipe::bar_controls::decode_static_align)
        .transpose()?
        .unwrap_or_default();
    let bar_labels = fields
        .get("bar_labels")
        .map(crate::recipe::bar_labels::decode_static)
        .transpose()?;
    Ok(Box::new(move |description| {
        let payload = description.payload_mut();
        payload.bar_width = bar_width;
        payload.bar_align = bar_align;
        if let Some(labels) = bar_labels {
            payload.bar_labels = Some(labels);
        }
        Ok(())
    }))
}

fn read_basic(fields: &dyn TableLike, kind: PlotKind) -> Result<StyleEdit> {
    let prose = read_prose(fields)?;
    let input = input_paint(fields, kind)?;
    let table = (kind == PlotKind::Table)
        .then(|| crate::recipe::table::read_style(fields))
        .transpose()?;
    let raw_overlay = field(fields, "raw_overlay", Some(RawOverlay::default()))?;
    let paths = read_paths(fields)?;
    let interaction_connectors = fields
        .get("interaction_connectors")
        .map(|item| bool::decode(item, None))
        .transpose()?;
    let waffle = crate::input::waffle::WaffleSpec::read(fields)?;
    let waterfall_display = crate::spec::WaterfallDisplayOptions::read(fields)?;
    let stage_funnel_display = super::StageFunnelDisplayPatch::read(fields)?;
    let legend_composition = field(
        fields,
        "legend_composition",
        Some(LegendComposition::default()),
    )?;
    let content = ContentStyle::read(fields)?;
    let legend = field(fields, "legend", Some(LegendPolicy::Automatic))?;
    let bar_spacing = field(fields, "bar_spacing", Some(BarSpacing::default()))?;
    let histogram_element = field(
        fields,
        "histogram_element",
        Some(HistogramElement::default()),
    )?;
    let apply_bar_style = read_bar_style(fields)?;
    let outline = field(fields, "point_outline_visible", Some(true))?;
    let markers_at = super::intervals::marker_style(fields)?;
    let markers = field(
        fields,
        "markers_visible",
        Some(kind.markers_visible_by_default()),
    )?;
    let color_by_sign = field(fields, "color_by_sign", Some(false))?;
    let zero_line = field(fields, "zero_line", Some(false))?;
    let layouts = field(fields, "text_layouts", Some(TextRoles::default()))?;
    layouts
        .check_visual()
        .map_err(|e| e.with_prefix("text_layouts"))?;
    let categorical = field(fields, "categorical_color_scale", Some(None))?;
    let continuous = field(fields, "continuous_color_scale", Some(None))?;
    let significance_layout = super::significance::read_layout(fields)?;
    let significance = field(fields, "significance_mark_style", Some(None))?;
    let interaction = field(fields, "interaction_styles", Some(None))?;
    let v04_style = read_v04_style(fields, kind, outline)?;

    // Compare the actual reference of a fixed visual scale before replacing
    // any formatting policy. Literal unit text never supplies a conversion.
    let color_unit = fields
        .get("color_label_format")
        .map(NumericFormat::from_style_value)
        .transpose()?
        .and_then(|style| style.format.unit_reference().map(str::to_owned));
    Ok(Box::new(move |description| {
        check_color_reference(description, continuous.as_ref(), color_unit.as_deref())?;
        prose(description)?;
        input(description)?;
        if let Some(table) = table {
            table.install(description, None)?;
        }
        v04_style(description)?;
        description.raw_overlay = raw_overlay;
        paths(description)?;
        description.interaction_connectors = interaction_connectors;
        description.legend_composition = legend_composition;
        description.significance_mark_style = significance;
        let payload = description.payload_mut();
        payload.waffle.order = waffle.order;
        payload.waffle.start = waffle.start;
        payload.waffle.gap = waffle.gap;
        waterfall_display.apply(&mut payload.waterfall_display);
        stage_funnel_display.apply(&mut payload.stage_funnel_display);
        payload.legend_policy = legend;
        if let Some(style) = content {
            style.apply(&mut payload.legend_content)?;
        }
        payload.bar_spacing = bar_spacing;
        payload.histogram_element = histogram_element;
        payload.markers_visible = markers;
        if markers_at.is_some()
            || !matches!(&payload.markers_at,Some(crate::elements::MarkerSelection::Slots(s)) if matches!(s.get_rule(),crate::elements::IntervalRule::Mask(_)))
        {
            payload.markers_at = markers_at;
        }
        payload.color_by_sign = color_by_sign;
        payload.zero_line = zero_line;
        layouts.apply_visual(&mut payload.text_layouts);
        payload.significance_layout = significance_layout;
        payload.categorical_color_scale = categorical;
        payload.continuous_color_scale = continuous;
        payload.interaction_styles = interaction;
        apply_bar_style(description)?;
        description.capture_size_reference();
        description.capture_width_reference();
        description.capture_color_reference();
        Ok(())
    }))
}

fn scalar_schema(ctx: &mut Schema, field: &str) -> serde_json::Value {
    let scale = if field == "point_size" {
        super::overrides::size_scale_schema(ctx)
    } else {
        super::overrides::width_scale_schema(ctx)
    };
    grammar::one_of([
        grammar::object([("fixed", grammar::primitive("number"))], &["fixed"]),
        grammar::object([("scale", scale)], &["scale"]),
    ])
}

pub(crate) fn schema(ctx: &mut Schema, root: bool) -> serde_json::Value {
    let owner = if root {
        "PlotStyleRoot"
    } else {
        "PlotStyleChild"
    };
    ctx.named(owner, |ctx| {
        let native = super::native_properties(ctx);
        let properties = FIELDS
            .iter()
            .map(|&field| {
                let shape = match field {
                    "scope" => grammar::literal("style"),
                    "legend_content" => ctx.reference::<ContentStyle>(),
                    "components" => components::schema(ctx, true),
                    "insets" => super::insets::style_schema(ctx),
                    "inset_edits" => super::insets::style_edits_schema(ctx),
                    "cells"=>crate::recipe::table::style_cells_schema(ctx),
                    "table"=>crate::recipe::table::table_schema(ctx,true),
                    "point_shape_override" => ctx.reference::<crate::style::PointShape>(),
                    "interaction_styles" => ctx.reference::<Option<Vec<crate::plots::InteractionStyle>>>(),
                    "title"
                    | "subtitle"
                    | "caption"
                    | "x_label"
                    | "y_label"
                    | "color_label"
                    | "raincloud_hue_label"
                    | "point_size_label"
                    | "line_width_label"
                    | "series_key" => ctx.reference::<ProseStyle>(),
                    "labels_at" => super::point_labels::style_schema(ctx),
                    "bar_labels" => crate::recipe::bar_labels::style_schema(ctx),
                    "added_layers" => guide_text::schema(ctx),
                    "color_label_format"
                    | "estimate_label_format"
                    | "bar_label_format"
                    | "cell_value_format" | "proportion_format"
                    | "point_alpha_label_format"
                    | "line_alpha_label_format"
                    | "fill_alpha_label_format"
                    | "total_format"
                    | "stage_value_format"
                    | "stage_percent_format" | "number_format" | "delta_format" => NumericFormat::style_schema(ctx),
                    super::matrix_numbers::FIELD => super::matrix_numbers::style_schema(ctx),
                    "point_alpha" | "line_alpha" | "fill_alpha" => {
                        super::opacity::style_schema(ctx)
                    }
                    "endpoints" => grammar::record(ctx, ENDPOINT_STYLE_FIELDS),
                    "fixed_color" => ctx.reference::<Option<crate::Color>>(),
                    "point_color" => grammar::object(
                        vec![
                            ("kind", grammar::literal("fixed")),
                            ("color", ctx.reference::<crate::Color>()),
                        ],
                        &["kind", "color"],
                    ),
                    "point_size" | "line_width" => scalar_schema(ctx, field),
                    "element_overrides" => super::overrides::element_overrides_schema(ctx, true),
                    "axes" => grammar::primitive("object"),
                    "text_layouts" => TextRoles::visual_schema(ctx),
                    "local_axis_overrides" => time::local_schema(ctx),
                    axis_text::FIELD => axis_text::schema(ctx),
                    field => layers::schema(ctx, field)
                        .unwrap_or_else(|| native["properties"][field].clone()),
                };
                assert!(!shape.is_null(), "missing style schema field {field}");
                (field, shape)
            })
            .collect::<Vec<_>>();
        let required = if root {
            &["scope", "kind", "theme"][..]
        } else {
            &["scope", "kind"]
        };
        let base = grammar::object(properties, required);
        let families =
            grammar::one_of(crate::recipe::figure::FAMILIES.iter().map(|(kind, name)| {
                let forbidden = FIELDS
                    .iter()
                    .copied()
                    .filter(|field| {
                        !super::admission::permits(*kind, field)
                            || (*field == "endpoints" && *kind != PlotKind::Dumbbell)
                            || (*field == "fixed_color" && *kind != PlotKind::Beeswarm)
                            || ((*field == "point_color" || *field == "point_size")
                                && !matches!(*kind, PlotKind::Scatter | PlotKind::Strip))
                            || (*field == "line_width" && *kind != PlotKind::Line)
                    })
                    .collect::<Vec<_>>();
                grammar::with(
                    serde_json::json!({"properties":{
                        "kind":grammar::literal(*name),
                        "axes":numbers::schema(ctx,*kind),
                        "text_layouts":super::text_layouts_schema(*kind,TextRoles::visual_schema(ctx)),
                    }}),
                    grammar::forbidden(&forbidden),
                )
            }));
        grammar::with(base, families)
    })
}

impl PlotStyle {
    pub(crate) fn read(item: &Item, path: &str, root: bool) -> Result<Self> {
        let fields = table(item, FIELDS)?;
        if !is_style(item) {
            return Err(invalid(format!("{path}: expected style scope")));
        }
        let kind = plot_kind(&field::<String>(fields, "kind", None)?)?;
        super::admission::validate_family(fields, kind, path)?;
        let theme = style_theme(fields, path, root)?;
        let basic = read_basic(fields, kind).map_err(|e| e.with_prefix(path))?;
        let numbers = numbers::read(fields, kind)?;
        let layers = layers::read(fields)?;
        let mut alpha = Vec::new();
        for (name, target) in TARGETS {
            if alpha_capability(target).admits(kind) {
                alpha.push((
                    target,
                    AlphaStyle::read(fields.get(name)).map_err(|error| error.with_prefix(name))?,
                ));
            }
        }
        let overrides = fields
            .get("element_overrides")
            .map(|it| super::overrides::decode_element_overrides(it, true))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            kind,
            theme,
            panel_themes: super::panel_themes::read(fields, path)?,
            insets: super::insets::read_style(fields, path)?,
            basic,
            components: components::read_style(fields.get("components"), path)?,
            numbers,
            layers,
            alpha,
            overrides,
        })
    }

    pub(crate) fn apply(self, description: &mut PlotDescription) -> Result<()> {
        self.apply_mounted(description, None)
    }

    pub(crate) fn apply_mounted(
        self,
        description: &mut PlotDescription,
        cell: Option<&crate::layout::FacetCell>,
    ) -> Result<()> {
        if self.kind != description.kind() {
            return Err(invalid(format!(
                "style for {} requires a compatible {} owner, got {}",
                self.kind.name(),
                self.kind.name(),
                description.kind().name()
            )));
        }
        description.payload_mut().panel_themes =
            crate::builder::panel_themes::PanelThemes::restore(description, self.panel_themes)
                .map_err(|e| e.with_prefix("panel_themes"))?;
        description.payload_mut().theme = self.theme;
        (self.basic)(description)?;
        (self.numbers)(description)?;
        (self.layers)(description)?;
        (self.components)(description)?;
        for (target, style) in self.alpha {
            let previous = description.payload.alpha.get(target);
            let next = style.apply(previous)?;
            if next != *previous {
                description.replace_alpha(target, next);
            }
        }
        super::overrides::apply_element_overrides(description, self.overrides)?;
        (self.insets)(description)?;
        description.validate_mounted_configuration(description.kind(), cell)
    }
}

impl PlotDescription {
    pub(crate) fn capture_style(&self, root: bool) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("scope", "style".into());
        fields.insert("kind", self.kind().name().into());
        let fallback = Theme::publication();
        let theme = if root {
            Some(
                self.payload
                    .theme
                    .as_deref()
                    .or(self.payload.default_theme.as_deref())
                    .unwrap_or(&fallback),
            )
        } else {
            self.payload.theme.as_deref()
        };
        if let Some(theme) = theme {
            fields.insert("theme", theme.encode_field(None, "plot style theme")?);
        }
        super::panel_themes::capture(&mut fields, &self.payload.panel_themes, None)?;
        capture_prose(self, &mut fields)?;
        self.payload.text_layouts.capture_visual(&mut fields)?;
        if let PlotInput::Table(data) = self.input_ref() {
            crate::recipe::table::capture(
                data,
                self.configured_source_rows()?,
                None,
                "plot",
                &mut fields,
            )?;
            return Ok(fields.into());
        }
        components::capture(self, &mut fields, "plot", None)?;
        super::insets::capture(self, &mut fields, None, "plot")?;
        capture_basic(self, &mut fields)?;
        numbers::capture(self, &mut fields)?;
        guide_text::capture(self, &mut fields)?;
        layers::capture(self, &mut fields)?;
        capture_alpha(self.kind(), &self.payload.alpha, &mut fields)?;
        if let Some(ov) = super::overrides::capture_element_overrides(self, None, true)? {
            fields.insert("element_overrides", ov);
        }
        Ok(fields.into())
    }
}

pub(crate) fn apply_plot_recipe<K: Marker>(
    target: &mut crate::Plot<K>,
    recipe: &Recipe,
) -> Result<()> {
    let style = recipe.read_style("plot", PlotStyle::read)?;
    let mut candidate = target.description.clone();
    style.apply(&mut candidate)?;
    crate::recipe::figure::check_plot(&candidate)?;
    target.description = candidate;
    Ok(())
}

fn project_channels(source: &dyn TableLike, kind: PlotKind, style: &mut InlineTable) -> Result<()> {
    use crate::recipe::style::copy_fields;
    if let Some(channel) = source.get("line_color").and_then(Item::as_table_like) {
        if matches!(
            channel
                .get("vertices")
                .or_else(|| channel.get("segments"))
                .and_then(Item::as_table_like)
                .and_then(|t| t.get("kind"))
                .and_then(Item::as_str),
            Some("fixed" | "literal")
        ) {
            copy_fields(source, style, &["line_color"])?;
        }
    }
    if matches!(kind, PlotKind::Scatter | PlotKind::Strip) {
        if let Some(pc) = source.get("point_color") {
            if pc
                .as_table_like()
                .and_then(|t| t.get("kind"))
                .and_then(Item::as_str)
                == Some("fixed")
            {
                copy_fields(source, style, &["point_color"])?;
            }
        }
    }
    let name = match kind {
        PlotKind::Scatter | PlotKind::Strip => "point_size",
        PlotKind::Line => "line_width",
        _ => return Ok(()),
    };
    if let Some(channel) = source.get(name).and_then(Item::as_table_like) {
        let mut visual = InlineTable::new();
        copy_fields(channel, &mut visual, &["fixed", "scale"])?;
        if !visual.is_empty() {
            style.insert(name, visual.into());
        }
    }
    Ok(())
}

/// Project only the actual visual declarations; no bound observations are required.
#[expect(
    clippy::too_many_lines,
    reason = "style projection copies the actual visual field subset and validates static bar controls"
)]
pub(crate) fn project(item: &Item, parent: Option<&Theme>, root: bool) -> Result<Value> {
    use crate::recipe::style::{
        copy_fields, effective_theme, project_existing_style, project_text,
    };
    if is_style(item) {
        return Ok(project_existing_style(item, parent, root)?.into());
    }
    let source = item
        .as_table_like()
        .ok_or_else(|| invalid("expected a Plot declaration"))?;
    super::paths::check_plot_markers(item)?;
    let kind = plot_kind(&field::<String>(source, "kind", None)?)?;
    let mut style = InlineTable::new();
    style.insert("scope", "style".into());
    style.insert("kind", kind.name().into());
    if root {
        style.insert(
            "theme",
            effective_theme(source, parent)?.encode_field(None, "plot theme")?,
        );
    } else {
        copy_fields(source, &mut style, &["theme"])?;
    }
    project_text(
        source,
        &mut style,
        &["title", "subtitle", "caption", "x_label", "y_label"],
    )?;
    copy_fields(
        source,
        &mut style,
        &[
            "panel_themes",
            "raw_overlay",
            "line_path_style",
            "connection",
            "step_where",
            "stairs_orientation",
            "stairs_fill",
            "stairs_close_chord",
            "interpolate",
            "rug_side",
            "rug_length",
            "rug_baseline",
            "event_length",
            "stack_direction",
            "dot_size",
            "stack_ratio",
            "layout",
            "interaction_connectors",
            "order",
            "start",
            "gap",
            "waterfall_connectors",
            "waterfall_terminal_total",
            "waterfall_direction_cues",
            "legend",
            "legend_composition",
            "histogram_element",
            "bar_align",
            "point_outline_visible",
            "markers_visible",
            "color_by_sign",
            "zero_line",
        ],
    )?;
    if !source
        .get("markers_at")
        .and_then(Item::as_table_like)
        .is_some_and(|t| t.contains_key("mask"))
    {
        copy_fields(source, &mut style, &["markers_at", "marker_distance"])?;
    }
    if let Some(item) = source.get("bar_spacing") {
        if crate::recipe::bar_controls::decode_static_spacing(item).is_ok() {
            if let Some(value) = item.as_value().cloned() {
                style.insert("bar_spacing", value);
            }
        }
    }
    if let Some(item) = source.get("bar_width") {
        if crate::recipe::bar_controls::decode_static_width(item).is_ok() {
            if let Some(value) = item.as_value().cloned() {
                style.insert("bar_width", value);
            }
        }
    }
    if let Some(item) = source.get("bar_labels") {
        if crate::recipe::bar_labels::decode_static(item).is_ok() {
            if let Some(value) = item.as_value().cloned() {
                style.insert("bar_labels", value);
            }
        }
    }
    if let Some(item) = source.get("text_layouts") {
        TextRoles::decode(item, None)?.capture_visual(&mut style)?;
    }
    copy_fields(
        source,
        &mut style,
        &[
            "categorical_color_scale",
            "continuous_color_scale",
            "significance_mark_style",
            "significance_layout",
            "interaction_styles",
            "primary_visible",
            "point_shape_override",
            "point_outline_stroke",
            "primary_path_effects",
        ],
    )?;
    if kind == PlotKind::Table {
        crate::recipe::table::project(source, &mut style)?;
        return Ok(style.into());
    }
    ContentStyle::project(source, &mut style)?;
    components::project(source, &mut style)?;
    super::insets::project(source, &mut style)?;
    project_channels(source, kind, &mut style)?;
    if let Some(input) = source.get("input") {
        if let Some(endpoints) = input.get("endpoints").and_then(Item::as_table_like) {
            let mut paint = InlineTable::new();
            copy_fields(endpoints, &mut paint, &["left_color", "right_color"])?;
            style.insert("endpoints", paint.into());
        }
        if kind == PlotKind::Beeswarm {
            if let Some(samples) = input.get("samples").and_then(Item::as_table_like) {
                copy_fields(samples, &mut style, &["fixed_color"])?;
            }
        }
    }
    numbers::project(source, kind, &mut style)?;
    guide_text::project(item, &mut style)?;
    layers::project(source, &mut style)?;
    for (name, _) in TARGETS {
        if let Some(item) = source.get(name) {
            style.insert(name, super::opacity::project_style(item)?);
        }
    }
    if let Some(projected) = super::overrides::project_style_overrides_from_source(source)? {
        style.insert("element_overrides", projected);
    }
    Ok(style.into())
}
