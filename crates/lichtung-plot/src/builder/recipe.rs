//! Portable configuration for the actual native plot declaration owner.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    alpha::AlphaTarget,
    layout::{AuthoredAxisSpec, RawWindow, RootRequest, RootSize, SizeUnit},
    recipe::{
        capture::Capture,
        codec::{choice, field, invalid, table, Codec},
        declaration::{BindingRequirement, BindingValueType, Group},
        figure::plot_kind,
        plot_input::{self, BuildInput},
        resolve::Resolver,
        RecipeFigure,
    },
    spec::{
        AxisScale, BarSpacing, CategoryOrder, HeatmapAnnotations, HeatmapLayout, HistogramBins,
        HistogramComposite, HistogramStat, LegendComposition, LegendPolicy, LegendPosition,
        LinePathStyle, PlotKind, QqLine, RawOverlay, RegressionBand, ValueSort,
    },
    Result, Text, Theme,
};

use super::{Plot, PlotDescription};

choice!(AxisScale {Linear=>"linear",Log10=>"log10"});
choice!(BarSpacing {Comfort=>"comfort",Compact=>"compact"});
choice!(RegressionBand {PointwiseMean95=>"pointwise_mean95",Hidden=>"hidden"});
choice!(QqLine {Quartiles=>"quartiles",Identity=>"identity",Hidden=>"hidden"});
choice!(LinePathStyle {Neutral=>"neutral",Hue=>"hue"});
choice!(RawOverlay {Hidden=>"hidden",Points=>"points",Jittered=>"jittered"});
choice!(LegendComposition {Combined=>"combined",Separate=>"separate"});
choice!(ValueSort {Ascending=>"ascending",Descending=>"descending"});
choice!(SizeUnit {Inch=>"in",Centimeter=>"cm",Millimeter=>"mm",Point=>"pt"});
choice!(LegendPosition {
    Auto=>"auto",InsideTopLeft=>"inside_top_left",InsideTop=>"inside_top",InsideTopRight=>"inside_top_right",
    InsideRightTop=>"inside_right_top",InsideRight=>"inside_right",InsideRightBottom=>"inside_right_bottom",
    InsideBottomLeft=>"inside_bottom_left",InsideBottom=>"inside_bottom",InsideBottomRight=>"inside_bottom_right",
    InsideLeftTop=>"inside_left_top",InsideLeft=>"inside_left",InsideLeftBottom=>"inside_left_bottom",
    OutsideRightTop=>"outside_right_top",OutsideRight=>"outside_right",OutsideRightBottom=>"outside_right_bottom",
    OutsideTopLeft=>"outside_top_left",OutsideTop=>"outside_top",OutsideTopRight=>"outside_top_right",
    OutsideBottomLeft=>"outside_bottom_left",OutsideBottom=>"outside_bottom",OutsideBottomRight=>"outside_bottom_right",
    OutsideLeftTop=>"outside_left_top",OutsideLeft=>"outside_left",OutsideLeftBottom=>"outside_left_bottom"
});

impl Codec for LegendPolicy {
    fn encode(&self) -> Value {
        match self {
            Self::Automatic => Value::from("automatic"),
            Self::Hidden => Value::from("hidden"),
            Self::Visible(position) => position.encode(),
        }
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("automatic") => Ok(Self::Automatic),
            Some("hidden") => Ok(Self::Hidden),
            _ => LegendPosition::decode(item, None).map(Self::Visible),
        }
    }
}

impl Codec for CategoryOrder {
    fn encode(&self) -> Value {
        match self {
            Self::Observed => Value::from("observed"),
            Self::Explicit(values) => values.encode(),
            Self::Value(sort) => sort.encode(),
        }
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("observed") {
            Ok(Self::Observed)
        } else if item.is_array() {
            Vec::<String>::decode(item, None).map(Self::Explicit)
        } else {
            ValueSort::decode(item, None).map(Self::Value)
        }
    }
}

impl Codec for HistogramBins {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match self {
            Self::Auto => return Value::from("auto"),
            Self::Count(value) => {
                fields.insert("count", crate::data::ExactInteger::from(*value).encode())
            }
            Self::Width(value) => fields.insert("width", value.encode()),
        };
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("auto") {
            return Ok(Self::Auto);
        }
        let fields = table(item, &["count", "width"])?;
        if fields.len() != 1 {
            return Err(invalid("bins require one count or width"));
        }
        if let Some(count) = fields.get("count") {
            Ok(Self::Count(
                crate::data::ExactInteger::decode(count, None)?
                    .to_usize()
                    .ok_or_else(|| invalid("invalid bin count"))?,
            ))
        } else {
            field(fields, "width", None).map(Self::Width)
        }
    }
}

impl Codec for HeatmapLayout {
    fn encode(&self) -> Value {
        let (kind, diagonal) = match *self {
            Self::Cartesian => return Value::from("cartesian"),
            Self::LowerTriangle { diagonal } => ("lower_triangle", diagonal),
            Self::UpperTriangle { diagonal } => ("upper_triangle", diagonal),
        };
        let mut fields = InlineTable::new();
        fields.insert("kind", Value::from(kind));
        fields.insert("diagonal", diagonal.encode());
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("cartesian") {
            return Ok(Self::Cartesian);
        }
        let fields = table(item, &["kind", "diagonal"])?;
        let diagonal = field(fields, "diagonal", Some(true))?;
        match field::<String>(fields, "kind", None)?.as_str() {
            "lower_triangle" => Ok(Self::LowerTriangle { diagonal }),
            "upper_triangle" => Ok(Self::UpperTriangle { diagonal }),
            _ => Err(invalid("unknown heatmap layout")),
        }
    }
}

impl Codec for RootRequest {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match *self {
            Self::Natural => return Value::from("natural"),
            Self::ExactWidth(width) => {
                fields.insert("width", f64::from_bits(width).encode());
            }
            Self::MaxWidth(width) => {
                fields.insert("max_width", width.encode());
            }
            Self::ExactHeight(height) => {
                fields.insert("height", f64::from_bits(height).encode());
            }
            Self::ExactSize(size) => {
                if let Some(physical) = size.physical_size() {
                    fields.insert("width", physical.width().encode());
                    fields.insert("height", physical.height().encode());
                    fields.insert("unit", physical.unit().encode());
                } else {
                    let (width, height) = size.dimensions().unwrap_or((0.0, 0.0));
                    fields.insert("width", width.encode());
                    fields.insert("height", height.encode());
                }
            }
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("natural") {
            return Ok(Self::Natural);
        }
        let fields = table(item, &["width", "height", "max_width", "unit"])?;
        let width: Option<f64> = field(fields, "width", Some(None))?;
        let height: Option<f64> = field(fields, "height", Some(None))?;
        let maximum: Option<u32> = field(fields, "max_width", Some(None))?;
        let unit: Option<SizeUnit> = field(fields, "unit", Some(None))?;
        let valid = |value: f64| value > 0.0 && value <= f64::from(u32::MAX);
        if width.is_some_and(|value| !valid(value))
            || height.is_some_and(|value| !valid(value))
            || maximum == Some(0)
        {
            return Err(invalid(
                "root dimensions must be positive and representable",
            ));
        }
        match (width, height, maximum, unit) {
            (Some(width), Some(height), None, Some(unit)) => {
                RootSize::with_unit(width, height, unit).map(Self::ExactSize)
            }
            (Some(width), Some(height), None, None) => Ok(Self::size(width, height)),
            (Some(width), None, None, None) => Ok(Self::width(width)),
            (None, Some(height), None, None) => Ok(Self::height(height)),
            (None, None, Some(width), None) => Ok(Self::MaxWidth(width)),
            _ => Err(invalid("incompatible root size fields")),
        }
    }
}

fn encode_text(text: &Text) -> Result<Value> {
    if text.get_layout().is_some() {
        return Err(invalid(
            "text layout declaration is not yet covered by this codec",
        ));
    }
    if let Some(style) = text.get_style() {
        let mut value = InlineTable::new();
        value.insert("source", Value::from(text.as_str()));
        value.insert("style", style.encode());
        Ok(value.into())
    } else {
        Ok(Value::from(text.as_str()))
    }
}

fn decode_text(item: &Item) -> Result<Text> {
    if let Some(source) = item.as_str() {
        return Ok(Text::new(source));
    }
    let fields = table(item, &["source", "style"])?;
    let mut value = Text::new(field::<String>(fields, "source", None)?);
    if let Some(style) = fields.get("style") {
        value = value.style(crate::theme::TextTheme::decode(style, None)?);
    }
    Ok(value)
}

fn authored<T: Codec + PartialEq>(fields: &mut InlineTable, name: &str, value: &T, default: &T) {
    if value != default {
        fields.insert(name, value.encode());
    }
}

const CONFIG_FIELDS: &[&str] = &[
    "kind",
    "input",
    "binding",
    "theme",
    "default_theme",
    "size",
    "title",
    "subtitle",
    "caption",
    "x_label",
    "y_label",
    "color_label",
    "raincloud_hue_label",
    "source_rows",
    "hue",
    "series",
    "group",
    "highlight_cells",
    "bar_spacing",
    "histogram_bins",
    "histogram_stat",
    "qq_line",
    "raw_overlay",
    "regression_band",
    "line_path_style",
    "interaction_connectors",
    "point_outline_visible",
    "legend",
    "legend_composition",
    "heatmap_layout",
    "category_order",
    "x_order",
    "y_order",
    "color_by_sign",
    "zero_line",
    "markers_visible",
    "coefficient_reference_line",
    "axis_scale",
    "labels",
    "band",
    "axes",
];

type ConfigurePlot = Box<dyn FnOnce(&mut PlotDescription, &mut Resolver<'_>) -> Result<()>>;

pub(crate) struct Blueprint {
    kind: PlotKind,
    input: BuildInput,
    configure: ConfigurePlot,
}

impl Blueprint {
    #[expect(
        clippy::too_many_lines,
        reason = "validate the complete authored plot field set before installing it"
    )]
    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Self> {
        let group = Group::new(
            item,
            CONFIG_FIELDS,
            path,
            format!("{path}.rows"),
            fallback,
            requirements,
        )?;
        let fields = group.fields;
        let binding = group.binding().map(str::to_owned);
        let kind = plot_kind(&field::<String>(fields, "kind", None)?)?;
        let root = fields
            .get("input")
            .ok_or_else(|| invalid("plot.input is required"))?;
        let input = plot_input::read(root, kind, path, binding.as_deref(), requirements)?;
        let mut group = Group::new(
            item,
            CONFIG_FIELDS,
            path,
            format!("{path}.rows"),
            fallback,
            requirements,
        )?;
        let rows = group.optional("source_rows", BindingValueType::RecordId)?;
        let hue = group.optional("hue", BindingValueType::Category)?;
        let series = group.optional("series", BindingValueType::Category)?;
        let groups = group.optional("group", BindingValueType::Category)?;
        let highlight = group.optional("highlight_cells", BindingValueType::Boolean)?;
        let mut prose = Vec::new();
        for name in [
            "title",
            "subtitle",
            "caption",
            "x_label",
            "y_label",
            "color_label",
            "raincloud_hue_label",
        ] {
            prose.push(
                fields
                    .get(name)
                    .map(decode_text)
                    .transpose()?
                    .unwrap_or(Text::UNSET),
            );
        }
        let [title, subtitle, caption, x_label, y_label, color_label, raincloud_hue_label]: [Text;
            7] = prose.try_into().expect("seven text roles");
        let theme = fields
            .get("theme")
            .map(|item| Theme::decode(item, None))
            .transpose()?
            .map(std::sync::Arc::new);
        let default_theme = fields
            .get("default_theme")
            .map(|item| Theme::decode(item, None))
            .transpose()?
            .map(std::sync::Arc::new);
        let root_size = field(fields, "size", Some(RootRequest::Natural))?;
        let raw_overlay = field(fields, "raw_overlay", Some(RawOverlay::default()))?;
        let regression_band = field(fields, "regression_band", Some(RegressionBand::default()))?;
        let line_path_style = field(fields, "line_path_style", Some(LinePathStyle::default()))?;
        let interaction_connectors = fields
            .get("interaction_connectors")
            .map(|value| bool::decode(value, None))
            .transpose()?;
        let legend_composition = field(
            fields,
            "legend_composition",
            Some(LegendComposition::default()),
        )?;
        let bar_spacing = field(fields, "bar_spacing", Some(BarSpacing::default()))?;
        let histogram_bins = field(fields, "histogram_bins", Some(HistogramBins::default()))?;
        let histogram_stat = field(fields, "histogram_stat", Some(None::<HistogramStat>))?;
        let qq_line = field(fields, "qq_line", Some(QqLine::default()))?;
        let point_outline_visible = field(fields, "point_outline_visible", Some(true))?;
        let legend_policy = field(fields, "legend", Some(LegendPolicy::Automatic))?;
        let heatmap_layout = field(fields, "heatmap_layout", Some(HeatmapLayout::default()))?;
        let category_order = field(fields, "category_order", Some(CategoryOrder::default()))?;
        let x_order = field(fields, "x_order", Some(CategoryOrder::default()))?;
        let y_order = field(fields, "y_order", Some(CategoryOrder::default()))?;
        let color_by_sign = field(fields, "color_by_sign", Some(false))?;
        let zero_line = field(fields, "zero_line", Some(false))?;
        let markers_visible = field(fields, "markers_visible", Some(true))?;
        let coefficient_reference_line = field(fields, "coefficient_reference_line", Some(None))?;
        let axis_scale = field(fields, "axis_scale", Some(AxisScale::Linear))?;
        let labels = fields
            .get("labels")
            .map(read_labels)
            .transpose()?
            .unwrap_or_default();
        let axes = fields
            .get("axes")
            .map(read_axes)
            .transpose()?
            .unwrap_or_default();
        let band = if let Some(band) = fields.get("band") {
            let mut group = Group::new(
                band,
                &["lower", "upper"],
                format!("{path}.band"),
                format!("{path}.rows"),
                fallback,
                requirements,
            )?;
            Some((
                group.required("lower", BindingValueType::Numeric)?,
                group.required("upper", BindingValueType::Numeric)?,
            ))
        } else {
            None
        };
        let configure = Box::new(
            move |description: &mut PlotDescription, resolver: &mut Resolver<'_>| {
                description.title = title;
                description.subtitle = subtitle;
                description.root_size = root_size;
                description.raw_overlay = raw_overlay;
                description.regression_band = regression_band;
                description.line_path_style = line_path_style;
                description.interaction_connectors = interaction_connectors;
                description.legend_composition = legend_composition;
                let payload = description.payload_mut();
                payload.caption = caption;
                payload.x_label = x_label;
                payload.y_label = y_label;
                payload.color_label = color_label;
                payload.raincloud_hue_label = raincloud_hue_label;
                payload.theme = theme;
                payload.default_theme = default_theme;
                payload.source_rows = rows.map(|value| value.source_rows(resolver)).transpose()?;
                payload.hue = hue.map(|value| value.category(resolver)).transpose()?;
                payload.series = series.map(|value| value.category(resolver)).transpose()?;
                payload.group = groups.map(|value| value.category(resolver)).transpose()?;
                payload.highlight_cells =
                    highlight.map(|value| value.boolean(resolver)).transpose()?;
                payload.bar_spacing = bar_spacing;
                payload.histogram_bins = histogram_bins;
                payload.histogram_stat = histogram_stat;
                payload.qq_line = qq_line;
                payload.point_outline_visible = point_outline_visible;
                payload.legend_policy = legend_policy;
                payload.heatmap_layout = heatmap_layout;
                payload.category_orders = super::CategoryOrders {
                    primary: category_order,
                    x: x_order,
                    y: y_order,
                };
                payload.color_by_sign = color_by_sign;
                payload.zero_line = zero_line;
                payload.markers_visible = markers_visible;
                payload.coefficient_reference_line = coefficient_reference_line;
                payload.axis_scale = axis_scale;
                payload.labels = labels;
                payload.axes = axes;
                payload.line_band = band
                    .map(|(lower, upper)| {
                        Ok::<_, crate::Error>(crate::spec::Bounds::new(
                            lower.numeric(resolver)?,
                            upper.numeric(resolver)?,
                        ))
                    })
                    .transpose()?;
                Ok(())
            },
        );
        Ok(Self {
            kind,
            input,
            configure,
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<RecipeFigure> {
        let mut description = PlotDescription::new((self.input)(resolver)?, self.kind);
        (self.configure)(&mut description, resolver)?;
        let payload = description.payload_mut();
        payload.labels = std::mem::take(&mut payload.labels)
            .with_captured_aliases_from(&resolver.take_captured_labels());
        description.validate_configuration(self.kind)?;
        Ok(RecipeFigure::from_description(description))
    }
}

fn read_labels(item: &Item) -> Result<crate::formatting::Labels> {
    let fields = table(item, &["mode", "aliases"])?;
    let mode: String = field(fields, "mode", Some("humanized".to_owned()))?;
    let mut labels = match mode.as_str() {
        "raw" => crate::formatting::Labels::raw(),
        "humanized" => crate::formatting::Labels::humanized(),
        _ => return Err(invalid("unknown label mode")),
    };
    if let Some(aliases) = fields.get("aliases") {
        let aliases = aliases
            .as_table_like()
            .ok_or_else(|| invalid("label aliases must be a table"))?;
        for (key, value) in aliases.iter() {
            labels = labels.alias(key, String::decode(value, None)?);
        }
    }
    Ok(labels)
}

fn encode_labels(labels: &crate::formatting::Labels) -> Value {
    let mut fields = InlineTable::new();
    fields.insert(
        "mode",
        Value::from(if labels.is_humanized() {
            "humanized"
        } else {
            "raw"
        }),
    );
    if let Some(values) = labels.authored_aliases() {
        let mut aliases = InlineTable::new();
        for (key, value) in values {
            aliases.insert(key, Value::from(value));
        }
        fields.insert("aliases", aliases.into());
    }
    fields.into()
}

fn read_axes(item: &Item) -> Result<[AuthoredAxisSpec; 2]> {
    let fields = table(item, &["x", "y"])?;
    let mut axes = [AuthoredAxisSpec::default(), AuthoredAxisSpec::default()];
    for (axis, key) in axes.iter_mut().zip(["x", "y"]) {
        let Some(item) = fields.get(key) else {
            continue;
        };
        let fields = table(item, &["window", "ticks"])?;
        if let Some(window) = fields.get("window") {
            let values = Vec::<f64>::decode(window, None)?;
            let [lower, upper] = values.as_slice() else {
                return Err(invalid("axis window requires two endpoints"));
            };
            axis.window = Some(RawWindow::from_pair((*lower, *upper)));
        }
        if let Some(ticks) = fields.get("ticks") {
            let ticks = ticks
                .as_array()
                .ok_or_else(|| invalid("exact ticks must be an array"))?;
            let mut values = Vec::new();
            for tick in ticks {
                let item = Item::Value(tick.clone());
                let fields = table(&item, &["position", "label"])?;
                values.push(crate::coordinates::AxisTick::new(
                    field(fields, "position", None)?,
                    field::<String>(fields, "label", None)?,
                ));
            }
            axis.exact_ticks = Some(values);
        }
        axis.validate(key)?;
    }
    Ok(axes)
}

fn encode_axes(axes: &[AuthoredAxisSpec; 2]) -> Result<Value> {
    let mut fields = InlineTable::new();
    for (axis, key) in axes.iter().zip(["x", "y"]) {
        if !axis.generation.is_automatic()
            || axis.format.is_some()
            || !axis.category_labels.is_all()
        {
            return Err(invalid(format!(
                "{key}_axis: authored generation/format/selection requires its declaration codec"
            )));
        }
        let mut value = InlineTable::new();
        if let Some(window) = axis.window {
            value.insert("window", vec![window.lower, window.upper].encode());
        }
        if let Some(ticks) = &axis.exact_ticks {
            let values: toml_edit::Array = ticks
                .iter()
                .map(|tick| {
                    let mut fields = InlineTable::new();
                    fields.insert("position", tick.position.encode());
                    fields.insert("label", tick.label.encode());
                    Value::from(fields)
                })
                .collect();
            value.insert("ticks", Value::from(values));
        }
        if !value.is_empty() {
            fields.insert(key, value.into());
        }
    }
    Ok(fields.into())
}

impl PlotDescription {
    #[expect(
        clippy::too_many_lines,
        reason = "explicit portable fields of one native plot owner"
    )]
    pub(crate) fn capture_recipe(&self, context: &mut Capture, path: &str) -> Result<Value> {
        self.check_recipe_configuration()?;
        let payload = &self.payload;
        let mut fields = InlineTable::new();
        fields.insert("kind", Value::from(self.kind.name()));
        fields.insert("input", plot_input::capture(&payload.input, context, path)?);
        authored(&mut fields, "size", &self.root_size, &RootRequest::Natural);
        for (name, text) in [
            ("title", &self.title),
            ("subtitle", &self.subtitle),
            ("caption", &payload.caption),
            ("x_label", &payload.x_label),
            ("y_label", &payload.y_label),
            ("color_label", &payload.color_label),
            ("raincloud_hue_label", &payload.raincloud_hue_label),
        ] {
            if text.is_provided() {
                fields.insert(
                    name,
                    encode_text(text).map_err(|error| error.with_prefix(name))?,
                );
            }
        }
        if let Some(theme) = &payload.theme {
            fields.insert("theme", theme.encode());
        }
        if let Some(theme) = &payload.default_theme {
            fields.insert("default_theme", theme.encode());
        }
        if let Some(rows) = &payload.source_rows {
            fields.insert(
                "source_rows",
                context.rows(rows, "source_rows", &format!("{path}.source_rows"))?,
            );
        }
        for (role, value) in [
            ("hue", &payload.hue),
            ("series", &payload.series),
            ("group", &payload.group),
        ] {
            if let Some(value) = value {
                fields.insert(
                    role,
                    context.category(value, role, &format!("{path}.{role}"))?,
                );
            }
        }
        if let Some(value) = &payload.highlight_cells {
            fields.insert(
                "highlight_cells",
                context.boolean(value, "highlight_cells", &format!("{path}.highlight_cells"))?,
            );
        }
        if let Some(bounds) = &payload.line_band {
            let mut band = InlineTable::new();
            band.insert(
                "lower",
                context.numeric(bounds.lower(), "lower", &format!("{path}.band.lower"))?,
            );
            band.insert(
                "upper",
                context.numeric(bounds.upper(), "upper", &format!("{path}.band.upper"))?,
            );
            fields.insert("band", band.into());
        }
        authored(
            &mut fields,
            "raw_overlay",
            &self.raw_overlay,
            &RawOverlay::default(),
        );
        authored(
            &mut fields,
            "regression_band",
            &self.regression_band,
            &RegressionBand::default(),
        );
        authored(
            &mut fields,
            "line_path_style",
            &self.line_path_style,
            &LinePathStyle::default(),
        );
        authored(
            &mut fields,
            "legend_composition",
            &self.legend_composition,
            &LegendComposition::default(),
        );
        if let Some(value) = self.interaction_connectors {
            fields.insert("interaction_connectors", value.encode());
        }
        authored(
            &mut fields,
            "bar_spacing",
            &payload.bar_spacing,
            &BarSpacing::default(),
        );
        authored(
            &mut fields,
            "histogram_bins",
            &payload.histogram_bins,
            &HistogramBins::default(),
        );
        if let Some(value) = payload.histogram_stat {
            fields.insert("histogram_stat", value.encode());
        }
        authored(&mut fields, "qq_line", &payload.qq_line, &QqLine::default());
        authored(
            &mut fields,
            "point_outline_visible",
            &payload.point_outline_visible,
            &true,
        );
        authored(
            &mut fields,
            "legend",
            &payload.legend_policy,
            &LegendPolicy::Automatic,
        );
        authored(
            &mut fields,
            "heatmap_layout",
            &payload.heatmap_layout,
            &HeatmapLayout::default(),
        );
        authored(
            &mut fields,
            "category_order",
            &payload.category_orders.primary,
            &CategoryOrder::default(),
        );
        authored(
            &mut fields,
            "x_order",
            &payload.category_orders.x,
            &CategoryOrder::default(),
        );
        authored(
            &mut fields,
            "y_order",
            &payload.category_orders.y,
            &CategoryOrder::default(),
        );
        authored(&mut fields, "color_by_sign", &payload.color_by_sign, &false);
        authored(&mut fields, "zero_line", &payload.zero_line, &false);
        authored(
            &mut fields,
            "markers_visible",
            &payload.markers_visible,
            &true,
        );
        if let Some(value) = payload.coefficient_reference_line {
            fields.insert("coefficient_reference_line", value.encode());
        }
        authored(
            &mut fields,
            "axis_scale",
            &payload.axis_scale,
            &AxisScale::Linear,
        );
        if payload.labels != crate::formatting::Labels::default() {
            fields.insert("labels", encode_labels(&payload.labels));
        }
        let axes = encode_axes(&payload.axes)?;
        if axes
            .as_inline_table()
            .is_some_and(|fields| !fields.is_empty())
        {
            fields.insert("axes", axes);
        }
        Ok(fields.into())
    }

    fn check_recipe_configuration(&self) -> Result<()> {
        let payload = &self.payload;
        for (name, present) in [
            (
                "significance_mark_style",
                self.significance_mark_style.is_some(),
            ),
            (
                "alpha",
                [AlphaTarget::Point, AlphaTarget::Line, AlphaTarget::Fill]
                    .iter()
                    .any(|target| !payload.alpha.get(*target).is_theme()),
            ),
            (
                "text_layouts",
                *payload.text_layouts != crate::text::roles::RoleInstructions::default(),
            ),
            ("significance", !payload.significance.is_empty()),
            (
                "histogram_composite",
                *payload.histogram_composite != HistogramComposite::default(),
            ),
            ("color_label_format", payload.color_label_format.is_some()),
            (
                "continuous_color_scale",
                payload.continuous_color_scale.is_some(),
            ),
            (
                "heatmap_annotations",
                payload.heatmap_annotations != HeatmapAnnotations::default(),
            ),
            (
                "heatmap_null_row_annotations",
                !payload.heatmap_null_row_annotations.is_empty(),
            ),
            ("estimate_labels", payload.estimate_labels.is_some()),
            ("estimate_status", payload.estimate_status.is_some()),
            ("facet", payload.facet.is_some()),
            ("interaction_styles", payload.interaction_styles.is_some()),
            (
                "categorical_color_scale",
                payload.categorical_color_scale.is_some(),
            ),
            ("waterfall_labels", payload.waterfall_labels.is_some()),
            ("total_format", payload.total_format.is_some()),
            ("guides", !payload.guides.is_empty()),
            ("point_layers", !payload.point_layers.is_empty()),
            ("bar_point_layers", !payload.bar_point_layers.is_empty()),
            (
                "panel_text_annotations",
                !payload.panel_text_annotations.is_empty(),
            ),
        ] {
            if present {
                return Err(invalid(format!(
                    "plot.{name}: authored declaration requires its configuration codec"
                )));
            }
        }
        Ok(())
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    pub(crate) fn from_recipe_description(description: PlotDescription) -> Self {
        Self {
            description,
            marker: std::marker::PhantomData,
        }
    }
}
