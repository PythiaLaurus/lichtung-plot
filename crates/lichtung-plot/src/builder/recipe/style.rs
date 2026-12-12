//! The visual part of an actual Plot owner. Applying it never rebuilds input.

use std::sync::Arc;

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    alpha::{AlphaInputs, AlphaTarget},
    input::PlotInput,
    kind::{Capability, Marker},
    recipe::{
        codec::{array_items, field, invalid, table, Codec},
        figure::plot_kind,
        style::{is_style, style_theme, ProseStyle},
        Recipe,
    },
    spec::{BarSpacing, LegendComposition, LegendPolicy, LinePathStyle, PlotKind, RawOverlay},
    NumericFormat, Result, Theme,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    authored,
    opacity::{AlphaStyle, TARGETS},
    PlotDescription,
};

mod axis_text;
mod layers;
mod numbers;
mod time;

pub(super) type StyleEdit = Box<dyn FnOnce(&mut PlotDescription) -> Result<()>>;

const FIELDS: &[&str] = &[
    "scope",
    "kind",
    "theme",
    "title",
    "subtitle",
    "caption",
    "x_label",
    "y_label",
    "color_label",
    "raincloud_hue_label",
    "raw_overlay",
    "line_path_style",
    "interaction_connectors",
    "legend",
    "legend_composition",
    "bar_spacing",
    "point_outline_visible",
    "markers_visible",
    "color_by_sign",
    "zero_line",
    "text_layouts",
    "axes",
    "local_axis_overrides",
    axis_text::FIELD,
    "color_label_format",
    "estimate_labels",
    "estimate_label_format",
    "total_format",
    "heatmap_annotations",
    "cell_value_format",
    "point_alpha_label_format",
    "line_alpha_label_format",
    "fill_alpha_label_format",
    super::matrix_numbers::FIELD,
    "categorical_color_scale",
    "continuous_color_scale",
    "significance_mark_style",
    "interaction_styles",
    "guides",
    "point_layers",
    "bar_point_layers",
    "panel_text_annotations",
    "heatmap_null_row_annotations",
    "waterfall_labels",
    "point_alpha",
    "line_alpha",
    "fill_alpha",
    "endpoints",
    "fixed_color",
    "primary_visible",
    "point_color",
    "point_size",
    "line_width",
    "point_shape_override",
    "point_outline_stroke",
    "primary_path_effects",
    "element_overrides",
];

pub(crate) struct PlotStyle {
    kind: PlotKind,
    theme: Option<Arc<Theme>>,
    basic: StyleEdit,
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
        ("color_label", &payload.color_label),
        ("raincloud_hue_label", &payload.raincloud_hue_label),
    ] {
        ProseStyle::insert(fields, key, text)?;
    }
    Ok(())
}

fn capture_basic(description: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let payload = &description.payload;
    authored(
        fields,
        "raw_overlay",
        &description.raw_overlay,
        &RawOverlay::default(),
    );
    authored(
        fields,
        "line_path_style",
        &description.line_path_style,
        &LinePathStyle::default(),
    );
    if let Some(value) = description.interaction_connectors {
        fields.insert("interaction_connectors", value.encode());
    }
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
    authored(
        fields,
        "bar_spacing",
        &payload.bar_spacing,
        &BarSpacing::default(),
    );
    authored(
        fields,
        "point_outline_visible",
        &payload.point_outline_visible,
        &true,
    );
    authored(fields, "markers_visible", &payload.markers_visible, &true);
    authored(fields, "color_by_sign", &payload.color_by_sign, &false);
    authored(fields, "zero_line", &payload.zero_line, &false);
    authored(
        fields,
        "text_layouts",
        &payload.text_layouts,
        &crate::text::roles::TextRoles::default(),
    );
    if let Some(value) = &payload.categorical_color_scale {
        fields.insert("categorical_color_scale", value.encode());
    }
    if let Some(value) = &payload.continuous_color_scale {
        if !value.is_portable() {
            return Err(crate::Error::Data(
                "continuous_color_scale.normalization uses a non-portable callback function and cannot be exported to a style recipe".into(),
            ));
        }
        fields.insert("continuous_color_scale", value.encode());
    }
    if let Some(value) = &description.significance_mark_style {
        fields.insert("significance_mark_style", value.encode());
    }
    if let Some(value) = &payload.interaction_styles {
        fields.insert("interaction_styles", value.encode());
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
    let payload = &description.payload;
    if let Some(vis) = payload.primary_visible {
        fields.insert("primary_visible", Value::from(vis));
    }
    if description.kind() == PlotKind::Scatter {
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
        }
    }
    if description.kind() == PlotKind::Line {
        if let Some(w) = description.line_width_fixed_spec() {
            let mut lw = InlineTable::new();
            lw.insert("fixed", w.encode());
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
            fields.insert("point_outline_stroke", super::overrides::encode_stroke(s)?);
        }
    }
    if !payload.primary_path_effects.is_empty() {
        fields.insert(
            "primary_path_effects",
            super::overrides::encode_path_effects(&payload.primary_path_effects)?,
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
    let color_label = ProseStyle::read(fields, "color_label")?;
    let raincloud_hue_label = ProseStyle::read(fields, "raincloud_hue_label")?;
    Ok(Box::new(move |description| {
        if !color_label.is_empty()
            && description.color_col().is_none()
            && description.point_color_spec().is_none()
        {
            return Err(invalid(
                "color label style requires an actual color channel role",
            ));
        }
        title.apply(&mut description.title, "title")?;
        subtitle.apply(&mut description.subtitle, "subtitle")?;
        let payload = description.payload_mut();
        caption.apply(&mut payload.caption, "caption")?;
        x_label.apply(&mut payload.x_label, "x_label")?;
        y_label.apply(&mut payload.y_label, "y_label")?;
        color_label.apply(&mut payload.color_label, "color_label")?;
        raincloud_hue_label.apply(&mut payload.raincloud_hue_label, "raincloud_hue_label")?;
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

fn decode_fixed_scalar(
    fields: &dyn TableLike,
    name: &str,
    required_kind: PlotKind,
    kind: PlotKind,
) -> Result<Option<f64>> {
    fields
        .get(name)
        .map(|it| {
            if kind != required_kind {
                return Err(invalid(format!(
                    "{name} style requires {} content",
                    required_kind.name()
                )));
            }
            let t = table(it, &["fixed"])?;
            let v: f64 = field(t, "fixed", None)?;
            if !v.is_finite() || v < 0.0 {
                return Err(invalid(format!(
                    "{name}.fixed must be finite and non-negative"
                )));
            }
            Ok(v)
        })
        .transpose()
}

fn apply_v04_channels(
    description: &mut PlotDescription,
    kind: PlotKind,
    point_color: Option<crate::Color>,
    point_size: Option<f64>,
    line_width: Option<f64>,
) -> Result<()> {
    if kind == PlotKind::Scatter {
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
        let target_size_mapped = description
            .payload
            .point_size
            .as_ref()
            .is_some_and(|d| d.mapped().is_some());
        if target_size_mapped {
            if point_size.is_some() {
                return Err(invalid(
                    "fixed point_size style would replace a mapped point_size domain",
                ));
            }
        } else {
            description.set_point_size(
                point_size.map(crate::builder::description::PointSizeDeclaration::Fixed),
            );
        }
    }
    if kind == PlotKind::Line {
        let target_lw_mapped = description
            .payload
            .line_width
            .as_ref()
            .is_some_and(|d| d.mapped().is_some());
        if target_lw_mapped {
            if line_width.is_some() {
                return Err(invalid(
                    "fixed line_width style would replace a mapped line_width domain",
                ));
            }
        } else {
            description.set_line_width(
                line_width.map(crate::builder::description::LineWidthDeclaration::Fixed),
            );
        }
    }
    Ok(())
}

fn read_v04_style(fields: &dyn TableLike, kind: PlotKind, outline: bool) -> Result<StyleEdit> {
    let primary_visible: Option<bool> = fields
        .get("primary_visible")
        .map(|it| bool::decode(it, None))
        .transpose()?;
    let point_color: Option<crate::Color> = fields
        .get("point_color")
        .map(|it| {
            if kind != PlotKind::Scatter {
                return Err(invalid("point_color style requires Scatter content"));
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
    let point_size = decode_fixed_scalar(fields, "point_size", PlotKind::Scatter, kind)?;
    let line_width = decode_fixed_scalar(fields, "line_width", PlotKind::Line, kind)?;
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
        description.set_primary_visible(primary_visible);
        description.set_primary_point_shape(point_shape_override);
        description.set_primary_point_outline(resolved_outline_stroke);
        description.set_primary_path_effects(primary_path_effects);
        Ok(())
    }))
}

fn read_basic(fields: &dyn TableLike, kind: PlotKind) -> Result<StyleEdit> {
    let prose = read_prose(fields)?;
    let input = input_paint(fields, kind)?;
    let raw_overlay = field(fields, "raw_overlay", Some(RawOverlay::default()))?;
    let line_path_style = field(fields, "line_path_style", Some(LinePathStyle::default()))?;
    let interaction_connectors = fields
        .get("interaction_connectors")
        .map(|item| bool::decode(item, None))
        .transpose()?;
    let legend_composition = field(
        fields,
        "legend_composition",
        Some(LegendComposition::default()),
    )?;
    let legend = field(fields, "legend", Some(LegendPolicy::Automatic))?;
    let bar_spacing = field(fields, "bar_spacing", Some(BarSpacing::default()))?;
    let outline = field(fields, "point_outline_visible", Some(true))?;
    let markers = field(fields, "markers_visible", Some(true))?;
    let color_by_sign = field(fields, "color_by_sign", Some(false))?;
    let zero_line = field(fields, "zero_line", Some(false))?;
    let layouts = field(
        fields,
        "text_layouts",
        Some(crate::text::roles::TextRoles::default()),
    )?;
    let categorical = field(fields, "categorical_color_scale", Some(None))?;
    let continuous = field(fields, "continuous_color_scale", Some(None))?;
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
        if continuous
            .as_ref()
            .is_some_and(|scale: &crate::scales::ContinuousColorScale| {
                scale.get_domain().is_some() || scale.get_center().is_some()
            })
        {
            let target_unit = description
                .color_label_format_spec()
                .and_then(|format| format.unit_reference());
            if color_unit.as_deref() != target_unit {
                return Err(invalid(
                    "explicit color scale has an incompatible literal unit reference",
                ));
            }
        }
        prose(description)?;
        input(description)?;
        v04_style(description)?;
        description.raw_overlay = raw_overlay;
        description.line_path_style = line_path_style;
        description.interaction_connectors = interaction_connectors;
        description.legend_composition = legend_composition;
        description.significance_mark_style = significance;
        let payload = description.payload_mut();
        payload.legend_policy = legend;
        payload.bar_spacing = bar_spacing;
        payload.markers_visible = markers;
        payload.color_by_sign = color_by_sign;
        payload.zero_line = zero_line;
        payload.text_layouts = layouts;
        payload.categorical_color_scale = categorical;
        payload.continuous_color_scale = continuous;
        payload.interaction_styles = interaction;
        Ok(())
    }))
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
                    "title"
                    | "subtitle"
                    | "caption"
                    | "x_label"
                    | "y_label"
                    | "color_label"
                    | "raincloud_hue_label" => ctx.reference::<ProseStyle>(),
                    "color_label_format"
                    | "estimate_label_format"
                    | "cell_value_format"
                    | "point_alpha_label_format"
                    | "line_alpha_label_format"
                    | "fill_alpha_label_format"
                    | "total_format" => NumericFormat::style_schema(ctx),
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
                    "point_size" | "line_width" => {
                        grammar::object(vec![("fixed", grammar::primitive("number"))], &["fixed"])
                    }
                    "element_overrides" => super::overrides::element_overrides_schema(ctx, true),
                    "axes" => grammar::primitive("object"),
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
                                && *kind != PlotKind::Scatter)
                            || (*field == "line_width" && *kind != PlotKind::Line)
                    })
                    .collect::<Vec<_>>();
                grammar::with(
                    serde_json::json!({"properties":{
                        "kind":grammar::literal(*name),
                        "axes":numbers::schema(ctx,*kind),
                        "text_layouts":super::text_layouts_schema(ctx,*kind),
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
        let theme = style_theme(fields, root)?;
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
            basic,
            numbers,
            layers,
            alpha,
            overrides,
        })
    }

    pub(crate) fn apply(self, description: &mut PlotDescription) -> Result<()> {
        if self.kind != description.kind() {
            return Err(invalid(format!(
                "style for {} requires a compatible {} owner, got {}",
                self.kind.name(),
                self.kind.name(),
                description.kind().name()
            )));
        }
        description.payload_mut().theme = self.theme;
        (self.basic)(description)?;
        (self.numbers)(description)?;
        (self.layers)(description)?;
        for (target, style) in self.alpha {
            let previous = description.payload.alpha.get(target);
            let next = style.apply(previous)?;
            if next != *previous {
                description.replace_alpha(target, next);
            }
        }
        super::overrides::apply_element_overrides(description, self.overrides)?;
        description.validate_configuration(description.kind())
    }
}

impl PlotDescription {
    pub(crate) fn capture_style(&self, root: bool) -> Result<Value> {
        if self.payload.series_key != crate::elements::LayerKey::Auto
            || self.added_layers_spec().iter().any(|layer| {
                layer.as_scientific().is_some_and(|s| {
                    !s.key_from_overlay
                        && s.source.payload.series_key != crate::elements::LayerKey::Auto
                })
            })
        {
            return Err(invalid(
                "series_key cannot be represented in a style recipe",
            ));
        }
        if self.has_bound_labels()
            || self.added_layers_spec().iter().any(|layer| {
                layer
                    .as_scientific()
                    .is_some_and(|s| s.source.has_bound_labels())
            })
        {
            return Err(invalid("labels_at cannot be represented in a style recipe"));
        }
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
            fields.insert("theme", theme.encode());
        }
        capture_prose(self, &mut fields)?;
        capture_basic(self, &mut fields)?;
        numbers::capture(self, &mut fields)?;
        layers::capture(self, &mut fields);
        capture_alpha(self.kind(), &self.payload.alpha, &mut fields)?;
        if let Some(ov) = super::overrides::capture_element_overrides(self, true)? {
            fields.insert("element_overrides", ov);
        }
        Ok(fields.into())
    }
}

pub(crate) fn apply_plot_recipe<K: Marker>(
    target: &mut crate::Plot<K>,
    recipe: &Recipe,
) -> Result<()> {
    let style = PlotStyle::read(recipe.style_root("plot")?, "plot", true)?;
    let mut candidate = target.description.clone();
    style.apply(&mut candidate)?;
    crate::recipe::figure::check_plot(&candidate)?;
    target.description = candidate;
    Ok(())
}

fn project_fixed_channels(
    source: &dyn TableLike,
    kind: PlotKind,
    style: &mut InlineTable,
) -> Result<()> {
    use crate::recipe::style::copy_fields;
    if kind == PlotKind::Scatter {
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
        if let Some(ps) = source.get("point_size") {
            if ps.as_table_like().is_some_and(|t| t.contains_key("fixed")) {
                copy_fields(source, style, &["point_size"])?;
            }
        }
    }
    if kind == PlotKind::Line {
        if let Some(lw) = source.get("line_width") {
            if lw.as_table_like().is_some_and(|t| t.contains_key("fixed")) {
                copy_fields(source, style, &["line_width"])?;
            }
        }
    }
    Ok(())
}

// Full-to-Style projection runs on declarations, before their bindings exist.
// A supplied attachment key replaces the source's native request, even for Auto.
fn check_style_sources(plot: &Item, key_from_overlay: bool) -> Result<()> {
    if !key_from_overlay
        && plot
            .get("series_key")
            .is_some_and(|key| key.get("kind").and_then(Item::as_str) != Some("auto"))
    {
        return Err(invalid(
            "series_key cannot be represented in a style recipe",
        ));
    }
    if plot.get("labels_at").is_some()
        || plot
            .get("point_layers")
            .map(array_items)
            .transpose()?
            .is_some_and(|mut layers| layers.any(|layer| layer.get("labels_at").is_some()))
    {
        return Err(invalid("labels_at cannot be represented in a style recipe"));
    }
    if let Some(layers) = plot.get("added_layers") {
        for layer in array_items(layers)? {
            if let Some(source) = layer.get("plot") {
                check_style_sources(source, layer.get("layer_key").is_some())?;
            }
        }
    }
    Ok(())
}

/// Project only the actual visual declarations; no bound observations are required.
pub(crate) fn project(item: &Item, parent: Option<&Theme>, root: bool) -> Result<Value> {
    use crate::recipe::style::{
        copy_fields, effective_theme, project_existing_style, project_text,
    };
    if is_style(item) {
        return Ok(project_existing_style(item, parent, root)?.into());
    }
    check_style_sources(item, false)?;
    let source = item
        .as_table_like()
        .ok_or_else(|| invalid("expected a Plot declaration"))?;
    let kind = plot_kind(&field::<String>(source, "kind", None)?)?;
    let mut style = InlineTable::new();
    style.insert("scope", "style".into());
    style.insert("kind", kind.name().into());
    if root {
        style.insert("theme", effective_theme(source, parent)?.encode());
    } else {
        copy_fields(source, &mut style, &["theme"])?;
    }
    project_text(
        source,
        &mut style,
        &[
            "title",
            "subtitle",
            "caption",
            "x_label",
            "y_label",
            "color_label",
            "raincloud_hue_label",
        ],
    )?;
    copy_fields(
        source,
        &mut style,
        &[
            "raw_overlay",
            "line_path_style",
            "interaction_connectors",
            "legend",
            "legend_composition",
            "bar_spacing",
            "point_outline_visible",
            "markers_visible",
            "color_by_sign",
            "zero_line",
            "text_layouts",
            "categorical_color_scale",
            "continuous_color_scale",
            "significance_mark_style",
            "interaction_styles",
            "primary_visible",
            "point_shape_override",
            "point_outline_stroke",
            "primary_path_effects",
        ],
    )?;
    project_fixed_channels(source, kind, &mut style)?;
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
