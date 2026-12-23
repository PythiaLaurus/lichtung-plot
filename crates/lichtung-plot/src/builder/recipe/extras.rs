//! Additional authored native plot policies and independent input domains.

use std::sync::Arc;

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    data::{EstimateStatus, EstimateStatusBinding},
    elements::{
        BarPointLayer, GuideGeometry, GuideSpec, PointLayer, SignificanceMarkStyle, ViewTarget,
    },
    layers::PointRoute,
    layout::{FacetBinding, FacetCell, FacetKey},
    plots::{HistogramComposite, HistogramKde, InteractionStyle},
    recipe::{
        capture::Capture,
        codec::{
            array_items, choice, default_field, encode_field, field, invalid, record, retained,
            table, Codec, Encode, TryEncode, Writer,
        },
        collection::CategoryRequest,
        declaration::{BindingRequirement, BindingValueType, Group, Inputs},
        plot_input::CollectionMode,
        resolve::Resolver,
    },
    scales::{
        CategoricalColorMap, CategoricalColorScale, ColorDomain, ContinuousColorScale,
        ContinuousScaleKind,
    },
    spec::{FacetAxes, FacetEmpty, FacetScales, FacetSpace, FacetSpec},
    Result, Text,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{paths, ConfigurePlot, PlotDescription};

use BindingValueType::{Category, Numeric};

// All visual requests retain their original optional overrides.
record!(SignificanceMarkStyle {font_size=>get_font_size[copy],weight=>get_weight[copy],gap=>get_gap[copy]});
choice!(FacetEmpty {Drop=>"drop",Keep=>"keep"});
choice!(FacetAxes {All=>"all",OuterLabels=>"outer_labels",Outer=>"outer"});
choice!(FacetSpace {Equal=>"equal",ByXSpan=>"by_x_span",ByYSpan=>"by_y_span",ByBoth=>"by_both"});
choice!(FacetScales {Fixed=>"fixed",FreeX=>"free_x",FreeY=>"free_y",Free=>"free"});

impl Encode for CategoricalColorMap {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        for (key, color) in self.entries() {
            fields.insert(key, color.encode());
        }
        fields.into()
    }
}

impl Codec for CategoricalColorMap {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::dictionary(ctx.reference::<crate::style::OpaqueColor>())
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("categorical color map must be a table"))?;
        Self::new(
            fields
                .iter()
                .map(|(key, value)| Ok((key.to_owned(), Codec::decode(value, None)?)))
                .collect::<Result<Vec<_>>>()?,
        )
    }
}
const CAT_SCALE_FIELDS: &[grammar::Field] = &[
    grammar::optional::<crate::scales::QualitativePalette>("palette"),
    grammar::optional::<CategoricalColorMap>("map"),
];

impl Encode for CategoricalColorScale {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        if let Some(palette) = self.palette() {
            fields.insert("palette", palette.encode());
        } else if let Some(map) = self.map() {
            fields.insert("map", map.encode());
        }
        fields.into()
    }
}

impl Codec for CategoricalColorScale {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, CAT_SCALE_FIELDS),
            grammar::exclusive(&["palette", "map"]),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, CAT_SCALE_FIELDS)?;
        if fields.len() != 1 {
            return Err(invalid("categorical scale requires a palette or a map"));
        }
        if fields.contains_key("palette") {
            field(fields, "palette", None).map(Self::from_palette)
        } else {
            field(fields, "map", None).map(Self::from_map)
        }
    }
}
impl Encode for ColorDomain {
    fn encode(&self) -> Value {
        vec![self.minimum(), self.maximum()].encode()
    }
}

impl Codec for ColorDomain {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::pair(ctx.reference::<f64>())
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let pair = Vec::<f64>::decode(item, None)?;
        let [minimum, maximum] = pair.as_slice() else {
            return Err(invalid("color domain requires two endpoints"));
        };
        Self::exact(*minimum, *maximum)
    }
}
const COLOR_EXTREMES_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Option<crate::Color>>("under"),
    grammar::optional::<Option<crate::Color>>("over"),
    grammar::optional::<Option<crate::Color>>("missing"),
];

impl Encode for crate::scales::ColorExtremes {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        if let Some(u) = self.under {
            t.insert("under", u.encode());
        }
        if let Some(o) = self.over {
            t.insert("over", o.encode());
        }
        if let Some(m) = self.missing {
            t.insert("missing", m.encode());
        }
        t.into()
    }
}

impl Codec for crate::scales::ColorExtremes {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, COLOR_EXTREMES_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, COLOR_EXTREMES_FIELDS)?;
        Ok(Self {
            under: field(fields, "under", Some(None))?,
            over: field(fields, "over", Some(None))?,
            missing: field(fields, "missing", Some(None))?,
        })
    }
}

const SIMPLE_RANGE: &[grammar::Field] = &[
    grammar::custom("rule", true, |_| grammar::choices(&["auto", "robust"])),
    grammar::optional::<f64>("fixed_lower"),
    grammar::optional::<f64>("fixed_upper"),
];
const QUANTILE_RANGE: &[grammar::Field] = &[
    grammar::custom("rule", true, |_| grammar::literal("quantiles")),
    grammar::mandatory::<f64>("lower"),
    grammar::mandatory::<f64>("upper"),
    grammar::optional::<f64>("fixed_lower"),
    grammar::optional::<f64>("fixed_upper"),
];

impl Encode for crate::scales::ColorRange {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        let rule = match self.rule() {
            crate::scales::ColorRangeRule::Auto => "auto",
            crate::scales::ColorRangeRule::Robust => "robust",
            crate::scales::ColorRangeRule::Quantiles { lower, upper } => {
                t.insert("lower", lower.encode());
                t.insert("upper", upper.encode());
                "quantiles"
            }
        };
        t.insert("rule", Value::from(rule));
        if let Some(lower) = self.get_lower() {
            t.insert("fixed_lower", lower.encode());
        }
        if let Some(upper) = self.get_upper() {
            t.insert("fixed_upper", upper.encode());
        }
        t.into()
    }
}

impl Codec for crate::scales::ColorRange {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::record(ctx, SIMPLE_RANGE),
            grammar::record(ctx, QUANTILE_RANGE),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, QUANTILE_RANGE)?;
        let rule = field::<String>(fields, "rule", None)?;
        if rule != "quantiles" {
            grammar::record_fields(item, SIMPLE_RANGE)?;
        }
        let mut range = match rule.as_str() {
            "auto" => Self::auto(),
            "robust" => Self::robust(),
            "quantiles" => {
                Self::quantiles(field(fields, "lower", None)?, field(fields, "upper", None)?)?
            }
            other => return Err(invalid(format!("unknown color_range rule {other:?}"))),
        };
        if let Some(lower) = field::<Option<f64>>(fields, "fixed_lower", Some(None))? {
            range = range.lower(lower)?;
        }
        if let Some(upper) = field::<Option<f64>>(fields, "fixed_upper", Some(None))? {
            range = range.upper(upper)?;
        }
        Ok(range)
    }
}

fn norm_schema(_ctx: &mut Schema) -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "required": ["kind"],
        "additionalProperties": false,
        "properties": {
            "kind": { "type": "string", "enum": ["linear", "log", "symlog", "asinh", "power", "two_slope", "control_points", "cyclic", "binned"] },
            "base": { "type": "number", "exclusiveMinimum": 0.0, "not": { "const": 1.0 } },
            "linthresh": { "type": "number", "exclusiveMinimum": 0.0 },
            "linscale": { "type": "number", "exclusiveMinimum": 0.0 },
            "linear_width": { "type": "number" },
            "gamma": { "type": "number" },
            "vcenter": { "type": "number" },
            "values": { "type": "array", "items": { "type": "number" } },
            "positions": { "type": "array", "items": { "type": "number" } },
            "start": { "type": "number" },
            "period": { "type": "number" },
            "boundaries": { "type": "array", "items": { "type": "number" } },
            "right_closed": { "type": "boolean" }
        },
        "if": { "properties": { "kind": { "const": "symlog" } } },
        "then": {
            "required": ["linthresh"],
            "properties": { "base": { "exclusiveMinimum": 1.0 } }
        }
    })
}

impl Encode for crate::scales::Normalization {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        t.insert("kind", Value::from(self.kind_name()));
        match self {
            Self::Linear | Self::Function(_) => {}
            Self::Log { base } => {
                t.insert("base", base.encode());
            }
            Self::SymLog {
                linthresh,
                linscale,
                base,
            } => {
                t.insert("linthresh", linthresh.encode());
                t.insert("linscale", linscale.encode());
                t.insert("base", base.encode());
            }
            Self::Asinh { linear_width } => {
                t.insert("linear_width", linear_width.encode());
            }
            Self::Power { gamma } => {
                t.insert("gamma", gamma.encode());
            }
            Self::TwoSlope { vcenter } => {
                t.insert("vcenter", vcenter.encode());
            }
            Self::ControlPoints { values, positions } => {
                t.insert("values", values.to_vec().encode());
                t.insert("positions", positions.to_vec().encode());
            }
            Self::Cyclic { start, period } => {
                t.insert("start", start.encode());
                t.insert("period", period.encode());
            }
            Self::Binned {
                boundaries,
                right_closed,
            } => {
                t.insert("boundaries", boundaries.to_vec().encode());
                t.insert("right_closed", Value::from(*right_closed));
            }
        }
        t.into()
    }
}

impl Codec for crate::scales::Normalization {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        norm_schema(ctx)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(
            item,
            &[
                "kind",
                "base",
                "linthresh",
                "linscale",
                "linear_width",
                "gamma",
                "vcenter",
                "values",
                "positions",
                "start",
                "period",
                "boundaries",
                "right_closed",
            ],
        )?;
        let kind: String = field(fields, "kind", None)?;
        let allowed: &[&str] = match kind.as_str() {
            "linear" => &["kind"],
            "log" => &["kind", "base"],
            "symlog" => &["kind", "linthresh", "linscale", "base"],
            "asinh" => &["kind", "linear_width"],
            "power" => &["kind", "gamma"],
            "two_slope" => &["kind", "vcenter"],
            "control_points" => &["kind", "values", "positions"],
            "cyclic" => &["kind", "start", "period"],
            "binned" => &["kind", "boundaries", "right_closed"],
            other => return Err(invalid(format!("unknown normalization kind {other:?}"))),
        };
        for (k, _) in fields.iter() {
            if !allowed.contains(&k) {
                return Err(invalid(format!(
                    "unexpected field {k:?} for normalization kind {kind:?}"
                )));
            }
        }
        match kind.as_str() {
            "linear" => Ok(Self::Linear),
            "log" => Self::log(field(fields, "base", Some(10.0))?),
            "symlog" => Self::symlog(
                field(fields, "linthresh", None)?,
                field(fields, "linscale", Some(1.0))?,
                field(fields, "base", Some(10.0))?,
            ),
            "asinh" => Self::asinh(field(fields, "linear_width", Some(1.0))?),
            "power" => Self::power(field(fields, "gamma", None)?),
            "two_slope" => Self::two_slope(field(fields, "vcenter", None)?),
            "control_points" => {
                let vals: Vec<f64> = field(fields, "values", None)?;
                let pos: Vec<f64> = field(fields, "positions", None)?;
                if vals.len() != pos.len() {
                    return Err(invalid(
                        "control_points values and positions must have equal length",
                    ));
                }
                Self::control_points(vals.into_iter().zip(pos))
            }
            "cyclic" => Self::cyclic(
                field(fields, "start", None)?,
                field(fields, "period", None)?,
            ),
            "binned" => Self::binned(
                field::<Vec<f64>>(fields, "boundaries", None)?,
                field(fields, "right_closed", Some(false))?,
            ),
            _ => unreachable!("checked above"),
        }
    }
}

const CONTINUOUS_SEQUENTIAL: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("sequential")),
    grammar::optional::<Option<crate::scales::SequentialGradient>>("gradient"),
    grammar::optional::<Option<ColorDomain>>("domain"),
    grammar::optional::<crate::scales::ColorRange>("color_range"),
    grammar::optional::<crate::scales::Normalization>("normalization"),
    grammar::optional::<crate::scales::ColorExtremes>("extremes"),
    grammar::optional::<Vec<f64>>("alpha_range"),
    grammar::optional::<Vec<f64>>("tick_positions"),
    grammar::optional::<usize>("tick_count"),
    grammar::custom("reference_unit", false, crate::recipe::units::unit_schema),
    grammar::optional::<crate::units::Equivalency>("reference_equivalency"),
];

const CONTINUOUS_DIVERGING: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("diverging")),
    grammar::mandatory::<f64>("center"),
    grammar::optional::<Option<crate::scales::DivergingGradient>>("gradient"),
    grammar::optional::<Option<ColorDomain>>("domain"),
    grammar::optional::<crate::scales::ColorRange>("color_range"),
    grammar::optional::<crate::scales::Normalization>("normalization"),
    grammar::optional::<crate::scales::ColorExtremes>("extremes"),
    grammar::optional::<Vec<f64>>("alpha_range"),
    grammar::optional::<Vec<f64>>("tick_positions"),
    grammar::optional::<usize>("tick_count"),
    grammar::custom("reference_unit", false, crate::recipe::units::unit_schema),
    grammar::optional::<crate::units::Equivalency>("reference_equivalency"),
];

const CONTINUOUS_CYCLIC: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("cyclic")),
    grammar::mandatory::<f64>("start"),
    grammar::mandatory::<f64>("period"),
    grammar::optional::<Option<crate::scales::SequentialGradient>>("gradient"),
    grammar::optional::<crate::scales::ColorExtremes>("extremes"),
    grammar::optional::<Vec<f64>>("alpha_range"),
    grammar::optional::<Vec<f64>>("tick_positions"),
    grammar::optional::<usize>("tick_count"),
    grammar::custom("reference_unit", false, crate::recipe::units::unit_schema),
    grammar::optional::<crate::units::Equivalency>("reference_equivalency"),
];

const CONTINUOUS_BINNED: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("binned")),
    grammar::mandatory::<Vec<f64>>("boundaries"),
    grammar::optional::<bool>("right_closed"),
    grammar::optional::<Option<crate::scales::SequentialGradient>>("gradient"),
    grammar::optional::<crate::scales::ColorExtremes>("extremes"),
    grammar::optional::<Vec<f64>>("alpha_range"),
    grammar::optional::<Vec<f64>>("tick_positions"),
    grammar::custom("reference_unit", false, crate::recipe::units::unit_schema),
    grammar::optional::<crate::units::Equivalency>("reference_equivalency"),
];

impl TryEncode for ContinuousColorScale {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        if let Some(positions) = self.get_tick_positions() {
            fields.insert("tick_positions", positions.to_vec().encode());
        }
        if let Some(count) = self.get_tick_count() {
            fields.insert("tick_count", count.encode());
        }
        if self.get_domain().is_none() && !self.get_color_range().is_auto() {
            fields.insert("color_range", self.get_color_range().encode());
        }
        if let Some(unit) = self.get_reference_unit() {
            fields.insert("reference_unit", crate::recipe::units::encode_unit(unit)?);
            if let Some(eq) = self.reference_relation {
                fields.insert("reference_equivalency", eq.encode());
            }
        }
        match self.kind() {
            ContinuousScaleKind::Sequential => {
                fields.insert("kind", Value::from("sequential"));
                if let Some(gradient) = self.get_sequential_gradient() {
                    fields.insert("gradient", gradient.encode());
                }
                if let Some(domain) = self.get_domain() {
                    fields.insert("domain", domain.encode());
                }
                if !self.get_normalization().is_linear() {
                    fields.insert("normalization", self.get_normalization().encode());
                }
            }
            ContinuousScaleKind::Diverging => {
                fields.insert("kind", Value::from("diverging"));
                fields.insert(
                    "center",
                    self.get_center().expect("diverging center").encode(),
                );
                if let Some(gradient) = self.get_diverging_gradient() {
                    fields.insert("gradient", gradient.encode());
                }
                if let Some(domain) = self.get_domain() {
                    fields.insert("domain", domain.encode());
                }
                if !self.get_normalization().is_linear() {
                    fields.insert("normalization", self.get_normalization().encode());
                }
            }
            ContinuousScaleKind::Cyclic => {
                fields.insert("kind", Value::from("cyclic"));
                if let crate::scales::Normalization::Cyclic { start, period } =
                    self.get_normalization()
                {
                    fields.insert("start", start.encode());
                    fields.insert("period", period.encode());
                }
                if let Some(gradient) = self.get_sequential_gradient() {
                    fields.insert("gradient", gradient.encode());
                }
            }
            ContinuousScaleKind::Binned => {
                fields.insert("kind", Value::from("binned"));
                if let crate::scales::Normalization::Binned {
                    boundaries,
                    right_closed,
                } = self.get_normalization()
                {
                    fields.insert("boundaries", boundaries.to_vec().encode());
                    if *right_closed {
                        fields.insert("right_closed", Value::from(true));
                    }
                }
                if let Some(gradient) = self.get_sequential_gradient() {
                    fields.insert("gradient", gradient.encode());
                }
            }
        }
        if !self.get_extremes().is_empty() {
            fields.insert("extremes", self.get_extremes().encode());
        }
        if let Some((a0, a1)) = self.get_alpha_range() {
            fields.insert("alpha_range", vec![a0, a1].encode());
        }
        Ok(fields.into())
    }
}

fn decode_colorbar_options(
    fields: &dyn toml_edit::TableLike,
    mut scale: ContinuousColorScale,
) -> Result<ContinuousColorScale> {
    if let Some(item) = fields.get("color_range") {
        if fields.contains_key("domain") {
            return Err(invalid("choose either domain or color_range"));
        }
        scale = scale.color_range(crate::scales::ColorRange::decode(item, None)?)?;
    }
    match (fields.get("tick_positions"), fields.get("tick_count")) {
        (Some(_), Some(_)) => Err(invalid("choose either tick_positions or tick_count")),
        (Some(values), None) => scale.tick_positions(Vec::<f64>::decode(values, None)?),
        (None, Some(count)) => scale.tick_count(usize::decode(count, None)?),
        (None, None) => Ok(scale),
    }
}

impl Codec for ContinuousColorScale {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        fn with_range(ctx: &mut Schema, fields: &[grammar::Field]) -> serde_json::Value {
            let mut schema = grammar::record(ctx, fields);
            schema["not"] = serde_json::json!({"required":["domain","color_range"]});
            schema
        }
        grammar::one_of([
            with_range(ctx, CONTINUOUS_SEQUENTIAL),
            with_range(ctx, CONTINUOUS_DIVERGING),
            grammar::record(ctx, CONTINUOUS_CYCLIC),
            grammar::record(ctx, CONTINUOUS_BINNED),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(
            item,
            &[
                "kind",
                "center",
                "gradient",
                "domain",
                "color_range",
                "normalization",
                "extremes",
                "alpha_range",
                "tick_positions",
                "tick_count",
                "start",
                "period",
                "boundaries",
                "right_closed",
                "reference_unit",
                "reference_equivalency",
            ],
        )?;
        let extremes: crate::scales::ColorExtremes = field(
            fields,
            "extremes",
            Some(crate::scales::ColorExtremes::new()),
        )?;
        let alpha_pair = match field::<Option<Vec<f64>>>(fields, "alpha_range", Some(None))? {
            Some(v) if v.len() == 2 => Some((v[0], v[1])),
            Some(_) => {
                return Err(invalid(
                    "alpha_range must contain exactly 2 numbers [a0, a1]",
                ))
            }
            None => None,
        };
        let mut scale = match field::<String>(fields, "kind", None)?.as_str() {
            "sequential" => {
                grammar::record_fields(item, CONTINUOUS_SEQUENTIAL)?;
                let norm = field(
                    fields,
                    "normalization",
                    Some(crate::scales::Normalization::Linear),
                )?;
                Self::sequential(
                    field(fields, "gradient", Some(None))?,
                    field(fields, "domain", Some(None))?,
                )?
                .normalization(norm)?
            }
            "diverging" => {
                grammar::record_fields(item, CONTINUOUS_DIVERGING)?;
                let norm = field(
                    fields,
                    "normalization",
                    Some(crate::scales::Normalization::Linear),
                )?;
                Self::diverging(
                    field(fields, "center", None)?,
                    field(fields, "gradient", Some(None))?,
                    field(fields, "domain", Some(None))?,
                )?
                .normalization(norm)?
            }
            "cyclic" => {
                grammar::record_fields(item, CONTINUOUS_CYCLIC)?;
                Self::cyclic(
                    field(fields, "start", None)?,
                    field(fields, "period", None)?,
                    field(fields, "gradient", Some(None))?,
                )?
            }
            "binned" => {
                grammar::record_fields(item, CONTINUOUS_BINNED)?;
                Self::binned(
                    field::<Vec<f64>>(fields, "boundaries", None)?,
                    field(fields, "right_closed", Some(false))?,
                    field(fields, "gradient", Some(None))?,
                )?
            }
            _ => return Err(invalid("unknown continuous color scale")),
        };
        scale = scale.extremes(extremes).alpha_range(alpha_pair)?;
        scale = decode_colorbar_options(fields, scale)?;
        if let Some(item) = fields.get("reference_unit") {
            scale = scale.reference_unit(crate::recipe::units::decode_unit(item)?)?;
        }
        if let Some(item) = fields.get("reference_equivalency") {
            if scale.get_reference_unit().is_none() {
                return Err(invalid(
                    "reference_equivalency requires a physical color reference",
                ));
            }
            scale.reference_relation = Some(crate::units::Equivalency::decode(item, None)?);
        }
        Ok(scale)
    }
}
const INTERACTION_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<String>("group"),
    grammar::optional::<crate::style::PointShape>("point_shape"),
    grammar::optional::<crate::style::LinePattern>("line_pattern"),
];

impl TryEncode for InteractionStyle {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("group", Value::from(self.group()));
        fields.insert("point_shape", self.get_point_shape().encode());
        fields.insert(
            "line_pattern",
            self.get_line_pattern()
                .encode_field(writer, "line_pattern")?,
        );
        Ok(fields.into())
    }
}

impl Codec for InteractionStyle {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, INTERACTION_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let (style, fields) = interaction_base(item)?;
        style.point_shape(field(
            fields,
            "point_shape",
            Some(crate::style::PointShape::default()),
        )?)
    }
}

fn interaction_base(item: &Item) -> Result<(InteractionStyle, &dyn TableLike)> {
    let fields = grammar::record_fields(item, INTERACTION_FIELDS)?;
    let style =
        InteractionStyle::new(field::<String>(fields, "group", None)?)?.line_pattern(field(
            fields,
            "line_pattern",
            Some(crate::style::LinePattern::default()),
        )?)?;
    Ok((style, fields))
}

pub(super) fn interaction_schema(ctx: &mut Schema) -> serde_json::Value {
    let mut style = grammar::record(ctx, INTERACTION_FIELDS);
    grammar::declare_property(&mut style, "point_shape", paths::shape_schema(ctx));
    grammar::any_of([grammar::literal(false), grammar::array(style)])
}

struct Interaction {
    style: InteractionStyle,
    shape: Option<paths::Input<crate::style::PointShape>>,
}

impl Interaction {
    fn build(self, resolver: &mut Resolver<'_>) -> Result<InteractionStyle> {
        match self.shape {
            Some(shape) => self.style.point_shape(shape.build(resolver)?),
            None => Ok(self.style),
        }
    }
}

fn interactions(
    fields: &dyn TableLike,
    path: &str,
    requirements: &mut Inputs,
) -> Result<Option<Vec<Interaction>>> {
    let Some(items) = fields
        .get("interaction_styles")
        .filter(|v| v.as_bool() != Some(false))
    else {
        return Ok(None);
    };
    array_items(items)?
        .enumerate()
        .map(|(i, item)| {
            let owner = format!("{path}.interaction_styles[{i}]");
            let (style, fields) = interaction_base(item).map_err(|e| e.with_prefix(&owner))?;
            let shape = fields
                .get("point_shape")
                .map(|v| paths::shape(v, &format!("{owner}.point_shape"), requirements))
                .transpose()?;
            Ok(Interaction { style, shape })
        })
        .collect::<Result<Vec<_>>>()
        .map(Some)
}

fn point_pair(item: &Item) -> Result<(f64, f64)> {
    let values = Vec::<f64>::decode(item, None)?;
    let [x, y] = values.as_slice() else {
        return Err(invalid("point requires two coordinates"));
    };
    Ok((*x, *y))
}
const GUIDE_SEGMENT: &[grammar::Field] = &[
    grammar::custom("start", true, |ctx| grammar::pair(ctx.reference::<f64>())),
    grammar::custom("end", true, |ctx| grammar::pair(ctx.reference::<f64>())),
];

const GUIDE_LINE: &[grammar::Field] = &[
    grammar::custom("anchor", true, |ctx| grammar::pair(ctx.reference::<f64>())),
    grammar::custom("through", false, |ctx| {
        grammar::pair(ctx.reference::<f64>())
    }),
    grammar::optional::<f64>("slope"),
    grammar::custom("direction", false, |ctx| {
        grammar::pair(ctx.reference::<f64>())
    }),
    grammar::custom(
        "space",
        false,
        |_| serde_json::json!({ "type": "string", "enum": ["data", "projected"] }),
    ),
];

const SCALE_BAR: &[grammar::Field] = &[
    grammar::mandatory::<f64>("length"),
    grammar::optional::<crate::coordinates::DataAreaCorner>("anchor"),
    grammar::custom("unit", false, crate::recipe::units::unit_schema),
];

const GUIDE_FIELDS: &[grammar::Field] = &[
    grammar::custom("scale_bar", false, |ctx| grammar::record(ctx, SCALE_BAR)),
    grammar::custom("coordinate_units", false, super::anchor_units::schema),
    grammar::optional::<f64>("horizontal"),
    grammar::optional::<f64>("vertical"),
    grammar::custom("segment", false, |ctx| grammar::record(ctx, GUIDE_SEGMENT)),
    grammar::custom("line", false, |ctx| {
        grammar::with(
            grammar::record(ctx, GUIDE_LINE),
            grammar::exclusive(&["through", "slope", "direction"]),
        )
    }),
    grammar::custom("x_band", false, |ctx| grammar::pair(ctx.reference::<f64>())),
    grammar::custom("y_band", false, |ctx| grammar::pair(ctx.reference::<f64>())),
    grammar::optional::<crate::Color>("color"),
    grammar::optional::<crate::Color>("fill"),
    grammar::optional::<f64>("alpha"),
    grammar::optional::<f64>("width"),
    grammar::optional::<crate::style::LinePattern>("pattern"),
    grammar::custom(
        "range_effect",
        false,
        |_| serde_json::json!({ "type": "string", "enum": ["exclude", "include"] }),
    ),
    grammar::optional::<FacetCell>("facet"),
    grammar::custom("target", false, ViewTarget::annotation_schema),
];

impl TryEncode for GuideSpec {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        super::anchor_units::write(
            &mut fields,
            &self.references,
            (&[None, None], [None; 2]),
            (&[None, None], [None; 2]),
        )?;
        match *self.geometry() {
            GuideGeometry::ScaleBar { length, anchor } => {
                let mut bar = InlineTable::new();
                bar.insert("length", length.encode());
                bar.insert("anchor", anchor.encode());
                if let Some(unit) = self.get_scale_bar_unit() {
                    bar.insert("unit", crate::recipe::units::encode_unit(unit)?);
                }
                fields.insert("scale_bar", bar.into())
            }
            GuideGeometry::Horizontal { y } => fields.insert("horizontal", y.encode()),
            GuideGeometry::Vertical { x } => fields.insert("vertical", x.encode()),
            GuideGeometry::Segment { start, end } => {
                let mut segment = InlineTable::new();
                segment.insert("start", vec![start.0, start.1].encode());
                segment.insert("end", vec![end.0, end.1].encode());
                fields.insert("segment", segment.into())
            }
            GuideGeometry::Infinite {
                anchor,
                definition,
                space,
            } => {
                let mut line = InlineTable::new();
                line.insert("anchor", vec![anchor.0, anchor.1].encode());
                match definition {
                    crate::elements::InfiniteLineSpec::Through(other) => {
                        line.insert("through", vec![other.0, other.1].encode());
                    }
                    crate::elements::InfiniteLineSpec::Slope(slope) => {
                        line.insert("slope", slope.encode());
                    }
                    crate::elements::InfiniteLineSpec::Direction((dx, dy)) => {
                        line.insert("direction", vec![dx, dy].encode());
                    }
                }
                if let Some(space) = space {
                    line.insert(
                        "space",
                        match space {
                            crate::elements::LineSpace::Data => "data",
                            crate::elements::LineSpace::Projected => "projected",
                        }
                        .into(),
                    );
                }
                fields.insert("line", line.into())
            }
            GuideGeometry::XBand { lower, upper } => {
                fields.insert("x_band", vec![lower, upper].encode())
            }
            GuideGeometry::YBand { lower, upper } => {
                fields.insert("y_band", vec![lower, upper].encode())
            }
        };
        if let Some(color) = self.get_color() {
            fields.insert("color", color.encode());
        }
        if let Some(fill) = self.get_fill() {
            fields.insert("fill", fill.encode());
        }
        if let Some(alpha) = self.get_alpha() {
            fields.insert("alpha", alpha.encode());
        }
        if let Some(width) = self.get_width() {
            fields.insert("width", width.encode());
        }
        if let Some(pattern) = self.get_pattern() {
            fields.insert("pattern", pattern.encode_field(writer, "pattern")?);
        }
        if self.get_range_effect() == crate::elements::GuideRangeEffect::Include {
            fields.insert("range_effect", "include".into());
        }
        if let Some(target) = self.get_target() {
            target.encode_annotation(&mut fields);
        }
        Ok(fields.into())
    }
}

impl Codec for GuideSpec {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::with(
                grammar::record(ctx, GUIDE_FIELDS),
                grammar::at_most_one(&["facet", "target"]),
            ),
            grammar::exclusive(&[
                "scale_bar",
                "horizontal",
                "vertical",
                "segment",
                "line",
                "x_band",
                "y_band",
            ]),
        )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "decodes the closed guide geometry variants and optional modifiers"
    )]
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, GUIDE_FIELDS)?;
        let units = super::anchor_units::guide(fields.get("coordinate_units"))?;
        let geometry = [
            "scale_bar",
            "horizontal",
            "vertical",
            "segment",
            "line",
            "x_band",
            "y_band",
        ]
        .into_iter()
        .filter(|name| fields.contains_key(name))
        .collect::<Vec<_>>();
        let [geometry] = geometry.as_slice() else {
            return Err(invalid("guide requires exactly one geometry"));
        };
        let mut value = match *geometry {
            "scale_bar" => {
                let bar = grammar::record_fields(
                    fields.get("scale_bar").expect("validated geometry"),
                    SCALE_BAR,
                )?;
                let mut options = crate::elements::ScaleBarOptions::default().anchor(field(
                    bar,
                    "anchor",
                    Some(crate::coordinates::DataAreaCorner::BottomLeft),
                )?);
                if let Some(unit) = bar.get("unit") {
                    options = options.unit(crate::recipe::units::decode_unit(unit)?)?;
                }
                Self::scale_bar(field::<f64>(bar, "length", None)?, options)?
            }
            "horizontal" => Self::horizontal(field::<f64>(fields, "horizontal", None)?),
            "vertical" => Self::vertical(field::<f64>(fields, "vertical", None)?),
            "segment" => {
                let segment = grammar::record_fields(
                    fields.get("segment").expect("validated geometry"),
                    GUIDE_SEGMENT,
                )?;
                let (x, y) = point_pair(
                    segment
                        .get("start")
                        .ok_or_else(|| invalid("missing segment start"))?,
                )?;
                let (u, v) = point_pair(
                    segment
                        .get("end")
                        .ok_or_else(|| invalid("missing segment end"))?,
                )?;
                Self::segment(x, y, u, v)
            }
            "line" => {
                let line = grammar::record_fields(
                    fields.get("line").expect("validated geometry"),
                    GUIDE_LINE,
                )?;
                let anchor = point_pair(
                    line.get("anchor")
                        .ok_or_else(|| invalid("missing line anchor"))?,
                )?;
                let anchor = (
                    crate::coordinates::NumericCoordinate(anchor.0, units.start[0].clone()),
                    crate::coordinates::NumericCoordinate(anchor.1, units.start[1].clone()),
                );
                let defs = ["through", "slope", "direction"]
                    .into_iter()
                    .filter(|name| line.contains_key(name))
                    .collect::<Vec<_>>();
                let [def_name] = defs.as_slice() else {
                    return Err(invalid(
                        "guide line requires exactly one of through, slope, or direction",
                    ));
                };
                let mut spec = match *def_name {
                    "through" => {
                        let (x, y) = point_pair(line.get("through").expect("present"))?;
                        Self::line_through(
                            anchor,
                            (
                                crate::coordinates::NumericCoordinate(x, units.end[0].clone()),
                                crate::coordinates::NumericCoordinate(y, units.end[1].clone()),
                            ),
                        )?
                    }
                    "slope" => Self::line(anchor, field::<f64>(line, "slope", None)?)?,
                    "direction" => Self::line_direction(
                        anchor,
                        point_pair(line.get("direction").expect("present"))?,
                    )?,
                    _ => unreachable!("validated line definition"),
                };
                if let Some(space_item) = line.get("space") {
                    let space = match space_item.as_str() {
                        Some("data") => crate::elements::LineSpace::Data,
                        Some("projected") => crate::elements::LineSpace::Projected,
                        _ => return Err(invalid("guide line space must be 'data' or 'projected'")),
                    };
                    spec = spec.space(space);
                }
                spec
            }
            "x_band" => {
                let (lo, hi) = point_pair(fields.get("x_band").expect("validated geometry"))?;
                Self::x_band(
                    crate::coordinates::NumericCoordinate(lo, units.start[0].clone()),
                    crate::coordinates::NumericCoordinate(hi, units.end[0].clone()),
                )?
            }
            "y_band" => {
                let (lo, hi) = point_pair(fields.get("y_band").expect("validated geometry"))?;
                Self::y_band(
                    crate::coordinates::NumericCoordinate(lo, units.start[1].clone()),
                    crate::coordinates::NumericCoordinate(hi, units.end[1].clone()),
                )?
            }
            _ => unreachable!("guide geometry"),
        };
        super::anchor_units::restore(&mut value, units)?;
        if let Some(color) = fields.get("color") {
            value = value.color(Codec::decode(color, None)?);
        }
        if let Some(fill) = fields.get("fill") {
            value = value.fill(Codec::decode(fill, None)?);
        }
        if let Some(alpha) = fields.get("alpha") {
            value = value.alpha(Codec::decode(alpha, None)?)?;
        }
        if let Some(width) = fields.get("width") {
            value = value.width(Codec::decode(width, None)?)?;
        }
        if let Some(pattern) = fields.get("pattern") {
            value = value.pattern(Codec::decode(pattern, None)?);
        }
        if let Some(effect) = fields.get("range_effect") {
            value = match effect.as_str() {
                Some("exclude") => value.range_effect(crate::elements::GuideRangeEffect::Exclude),
                Some("include") => value.range_effect(crate::elements::GuideRangeEffect::Include),
                _ => return Err(invalid("guide range_effect must be 'exclude' or 'include'")),
            };
        }
        if let Some(target) = ViewTarget::decode_annotation(fields, "guide")? {
            value = value.target(target);
        }
        Ok(value)
    }
}

const FACET_FIELDS: &[grammar::Field] = &[
    grammar::custom("row", false, CategoryRequest::schema),
    grammar::custom("column", false, CategoryRequest::schema),
    grammar::custom("wrap", false, CategoryRequest::schema),
    grammar::optional::<Option<usize>>("columns"),
    grammar::optional::<FacetScales>("scales"),
    grammar::optional::<FacetSpace>("space"),
    grammar::optional::<FacetAxes>("axes"),
    grammar::optional::<FacetEmpty>("empty"),
    grammar::custom(
        "row_order",
        false,
        crate::layout::recipe::raw_facet_order_schema,
    ),
    grammar::custom(
        "column_order",
        false,
        crate::layout::recipe::raw_facet_order_schema,
    ),
];

const HIST_COMPOSITE_FIELDS: &[grammar::Field] =
    &[grammar::role("x", true), grammar::role("y", true)];

const POINT_LAYER_FIELDS: &[grammar::Field] = &[
    grammar::custom("target", false, super::overrides::view_target_schema),
    grammar::role("split", false),
    grammar::role("split_row", false),
    grammar::role("split_column", false),
    grammar::role("x", true),
    grammar::role("y", true),
    grammar::role("labels", false),
    grammar::custom("labels_at", false, super::point_labels::schema),
    grammar::optional::<Option<crate::Color>>("color"),
    grammar::optional::<Option<u32>>("radius"),
    grammar::optional::<Option<f64>>("alpha"),
    grammar::optional::<Option<Text>>("legend_label"),
    grammar::optional::<Option<crate::text::TextLayout>>("label_text_layout"),
];

const BAR_POINT_FIELDS: &[grammar::Field] = &[
    grammar::custom("target", false, super::overrides::view_target_schema),
    grammar::role("split", false),
    grammar::role("split_row", false),
    grammar::role("split_column", false),
    grammar::role("category", true),
    grammar::role("value", true),
    grammar::role("series", false),
    grammar::optional::<Option<crate::Color>>("color"),
    grammar::optional::<Option<u32>>("radius"),
];

const STATUS_MAP: &[grammar::Field] = &[
    grammar::mandatory::<String>("key"),
    grammar::mandatory::<EstimateStatus>("status"),
];

const STATUS_FIELDS: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| {
        grammar::choices(&["direct", "boolean", "category"])
    }),
    grammar::role("values", true),
    grammar::custom("mapping", false, |ctx| {
        grammar::array(grammar::record(ctx, STATUS_MAP))
    }),
];

pub(super) fn facet_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("FacetDeclaration", |ctx| {
        let shape = grammar::with(
            grammar::group(ctx, FACET_FIELDS),
            serde_json::json!({
              "dependentRequired":{"row_order":["row"]},
              "if":{"required":["column_order"]},
              "then":{"anyOf":[{"required":["column"]},{"required":["wrap"]}]}
            }),
        );
        let names = ["row", "column", "wrap", "columns"];
        grammar::with(
            shape,
            grammar::one_of(
                [
                    &["row"][..],
                    &["column"],
                    &["row", "column"],
                    &["wrap", "columns"],
                ]
                .into_iter()
                .map(|mode| grammar::exact_values(&names, mode)),
            ),
        )
    })
}
pub(super) fn histogram_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("HistogramComposite", |ctx| {
        grammar::any_of([
            grammar::choices(&["histogram_only", "internal"]),
            grammar::group(ctx, HIST_COMPOSITE_FIELDS),
        ])
    })
}
pub(super) fn point_layers_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PointLayerDeclarations", |ctx| {
        grammar::array(grammar::with(
            point_route_schema(grammar::group(ctx, POINT_LAYER_FIELDS)),
            grammar::at_most_one(&["labels", "labels_at"]),
        ))
    })
}
pub(super) fn bar_points_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("BarPointLayerDeclarations", |ctx| {
        grammar::array(point_route_schema(grammar::group(ctx, BAR_POINT_FIELDS)))
    })
}
pub(crate) fn status_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("EstimateStatusDeclaration", |ctx| {
        grammar::with(
            grammar::group(ctx, STATUS_FIELDS),
            serde_json::json!({
                "if":{"properties":{"kind":{"const":"category"}}},
                "then":{"required":["mapping"]},
                "else":{"not":{"required":["mapping"]}}
            }),
        )
    })
}

pub(super) type Supply<T> = Box<dyn FnOnce(&mut Resolver<'_>) -> Result<T>>;

fn read_facet(
    item: &Item,
    path: &str,
    mode: Option<CollectionMode>,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<FacetSpec>> {
    let group = Group::new(
        item,
        &grammar::names(FACET_FIELDS),
        format!("{path}.facet"),
        format!("{path}.{}", if mode.is_some() { "cells" } else { "rows" }),
        fallback,
        requirements,
    )?;
    let mut group = if mode.is_some() {
        group
            .rectangular(path)
            .with_generated_columns(mode != Some(CollectionMode::Grid))
    } else {
        group
    };
    let row = CategoryRequest::optional(&mut group, "row")?;
    let column = CategoryRequest::optional(&mut group, "column")?;
    let wrap = CategoryRequest::optional(&mut group, "wrap")?;
    let scales = field(group.fields, "scales", Some(FacetScales::Fixed))?;
    let space = field(group.fields, "space", Some(FacetSpace::Equal))?;
    let axes = field(group.fields, "axes", Some(FacetAxes::All))?;
    let empty = field(group.fields, "empty", Some(FacetEmpty::Drop))?;
    let columns: Option<usize> = field(group.fields, "columns", Some(None))?;
    let context = format!("{path}.facet");
    let order = |name: &str, present: bool| -> Result<Option<Vec<FacetKey>>> {
        let Some(item) = group.fields.get(name) else {
            return Ok(None);
        };
        if !present {
            return Err(invalid(format!(
                "{context}.{name} requires the corresponding facet dimension"
            )));
        }
        let keys = Vec::<FacetKey>::decode(item, None)
            .map_err(|e| e.with_prefix(&format!("{context}.{name}")))?;
        if keys.is_empty() || keys.iter().any(|key| key.get_raw().is_none()) {
            return Err(invalid(format!(
                "{context}.{name} requires a nonempty list of raw facet keys"
            )));
        }
        Ok(Some(keys))
    };
    let rows = order("row_order", row.is_some())?;
    let cols = order("column_order", column.is_some() || wrap.is_some())?;
    let build: Supply<FacetSpec> = match (row, column, wrap, columns) {
        (Some(row), None, None, None) => Box::new(move |r| Ok(FacetSpec::row(row.category(r)?))),
        (None, Some(column), None, None) => {
            Box::new(move |r| Ok(FacetSpec::column(column.category(r)?)))
        }
        (Some(row), Some(column), None, None) => {
            Box::new(move |r| FacetSpec::grid(row.category(r)?, column.category(r)?))
        }
        (None, None, Some(wrap), Some(columns)) if columns > 0 => {
            Box::new(move |r| FacetSpec::wrap(wrap.category(r)?, columns))
        }
        _ => {
            return Err(invalid(
                "facet requires row, column, both, or wrap with positive columns",
            ))
        }
    };
    Ok(Box::new(move |r| {
        let mut spec = build(r)?
            .scales(scales)
            .space(space)
            .axes(axes)
            .empty(empty);
        if let Some(keys) = rows {
            spec = spec.row_order(keys).map_err(|e| e.with_prefix(&context))?;
        }
        if let Some(keys) = cols {
            spec = spec
                .column_order(keys)
                .map_err(|e| e.with_prefix(&context))?;
        }
        Ok(spec)
    }))
}

fn capture_facet(facet: &FacetSpec, capture: &mut Capture, path: &str) -> Result<Value> {
    let mut fields = InlineTable::new();
    for (name, values) in [
        ("row", facet.row_values()),
        ("column", facet.column_values()),
        ("wrap", facet.wrap_values()),
    ] {
        if let Some(values) = values {
            fields.insert(
                name,
                capture.category(values, &format!("facet_{name}"), &format!("{path}.{name}"))?,
            );
        }
    }
    if let Some(columns) = facet.wrap_columns() {
        fields.insert("columns", columns.encode());
    }
    for (name, keys) in [
        ("row_order", facet.get_row_order()),
        ("column_order", facet.get_column_order()),
    ] {
        if let Some(keys) = keys {
            for key in keys {
                crate::recipe::capture::check_portable_key(
                    key.get_raw().expect("validated raw order"),
                )
                .map_err(|e| e.with_prefix(&format!("{path}.{name}")))?;
            }
            fields.insert(name, crate::recipe::codec::array(keys));
        }
    }
    fields.insert("scales", facet.scale_policy().encode());
    if facet.get_empty() != FacetEmpty::Drop {
        fields.insert("empty", facet.get_empty().encode());
    }
    if facet.get_axes() != FacetAxes::All {
        fields.insert("axes", facet.get_axes().encode());
    }
    if facet.get_space() != FacetSpace::Equal {
        fields.insert("space", facet.get_space().encode());
    }
    Ok(fields.into())
}

fn read_histogram_composite(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<HistogramComposite>> {
    if let Some(mode) = item.as_str() {
        let value = match mode {
            "histogram_only" => HistogramComposite::HistogramOnly,
            "internal" => HistogramComposite::KdeAndRug(HistogramKde::Internal),
            _ => return Err(invalid("unknown histogram composite")),
        };
        return Ok(Box::new(move |_| Ok(value)));
    }
    let mut group = Group::new(
        item,
        &grammar::names(HIST_COMPOSITE_FIELDS),
        path,
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let x = group.required("x", Numeric)?;
    let y = group.required("y", Numeric)?;
    Ok(Box::new(move |r| {
        Ok(HistogramComposite::KdeAndRug(HistogramKde::Precomputed {
            x: x.numeric(r)?,
            y: y.numeric(r)?,
        }))
    }))
}

fn capture_histogram_composite(
    value: &HistogramComposite,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    match value {
        HistogramComposite::HistogramOnly => Ok("histogram_only".into()),
        HistogramComposite::KdeAndRug(HistogramKde::Internal) => Ok("internal".into()),
        HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y }) => {
            capture.table_group("kde", |capture| {
                let mut fields = InlineTable::new();
                fields.insert("x", capture.numeric(x, "kde_x", &format!("{path}.x"))?);
                fields.insert("y", capture.numeric(y, "kde_y", &format!("{path}.y"))?);
                Ok(fields.into())
            })
        }
    }
}

fn point_route_schema(shape: serde_json::Value) -> serde_json::Value {
    let fields = ["target", "split", "split_row", "split_column"];
    grammar::with(
        shape,
        grammar::one_of(
            [
                &[][..],
                &["target"],
                &["split"],
                &["split_row", "split_column"],
            ]
            .into_iter()
            .map(|mode| grammar::exact_values(&fields, mode)),
        ),
    )
}

fn read_point_route(group: &mut Group<'_, '_>, path: &str) -> Result<Supply<PointRoute>> {
    let target = group.fields.get("target");
    let split = group.optional("split", BindingValueType::Key)?;
    let row = group.optional("split_row", BindingValueType::Key)?;
    let column = group.optional("split_column", BindingValueType::Key)?;
    match (target, split, row, column) {
        (None, None, None, None) => Ok(Box::new(|_| Ok(PointRoute::Local))),
        (Some(item), None, None, None) => {
            let target = super::overrides::decode_view_target(item)?;
            Ok(Box::new(move |_| Ok(PointRoute::Target(target))))
        }
        (None, Some(keys), None, None) => Ok(Box::new(move |r| {
            Ok(PointRoute::split(FacetBinding::Wrap(
                keys.key_category(r)?.key_values(),
            )))
        })),
        (None, None, Some(row), Some(column)) => Ok(Box::new(move |r| {
            Ok(PointRoute::split(FacetBinding::Grid {
                row: row.key_category(r)?.key_values(),
                column: column.key_category(r)?.key_values(),
            }))
        })),
        _ => Err(invalid(format!(
            "{path}: choose one of target, split, or paired split_row and split_column"
        ))),
    }
}

fn capture_point_route(
    fields: &mut InlineTable,
    target: Option<&crate::elements::ViewTarget>,
    split: Option<&FacetBinding>,
    capture: &mut Capture,
    path: &str,
) -> Result<()> {
    if let Some(target) = target {
        fields.insert("target", super::overrides::encode_view_target(target)?);
    }
    match split {
        None => {}
        Some(FacetBinding::Wrap(values)) => {
            fields.insert(
                "split",
                capture.keys(values, "points_split", &format!("{path}.split"))?,
            );
        }
        Some(FacetBinding::Grid { row, column }) => {
            fields.insert(
                "split_row",
                capture.keys(row, "points_split_row", &format!("{path}.split_row"))?,
            );
            fields.insert(
                "split_column",
                capture.keys(
                    column,
                    "points_split_column",
                    &format!("{path}.split_column"),
                )?,
            );
        }
    }
    Ok(())
}

pub(super) fn read_point_layer(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<PointLayer>> {
    let mut group = Group::new(
        item,
        &grammar::names(POINT_LAYER_FIELDS),
        path,
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let x = group.required("x", Numeric)?;
    let y = group.required("y", Numeric)?;
    let route = read_point_route(&mut group, path)?;
    if group.fields.contains_key("labels") && group.fields.contains_key("labels_at") {
        return Err(invalid(format!(
            "{path}: labels and labels_at are mutually exclusive"
        )));
    }
    let labels = group.optional("labels", Category)?;
    let color = field(group.fields, "color", Some(None))?;
    let radius = field(group.fields, "radius", Some(None))?;
    let alpha = field(group.fields, "alpha", Some(None))?;
    let legend: Option<Text> = field(group.fields, "legend_label", Some(None))?;
    let layout = field(group.fields, "label_text_layout", Some(None))?;
    let binding = group.binding().map(str::to_owned);
    let labels_at = super::point_labels::read(
        group.fields,
        path,
        &format!("{path}.rows"),
        binding.as_deref(),
        requirements,
    )?;
    Ok(Box::new(move |r| {
        let mut layer = PointLayer::new(x.numeric(r)?, y.numeric(r)?);
        layer.route = route(r)?;
        if let Some(labels) = labels {
            layer = layer.labels(labels.category(r)?);
        } else if let Some(labels) = labels_at {
            layer = labels.apply(r, |values, options| layer.labels_at(values, options))?;
        }
        if let Some(color) = color {
            layer = layer.color(color);
        }
        if let Some(radius) = radius {
            layer = layer.radius(radius)?;
        }
        if let Some(alpha) = alpha {
            layer = layer.alpha(alpha)?;
        }
        if let Some(legend) = legend {
            // Restore the slot itself: appearance can precede its content.
            layer.legend_label = legend;
        }
        if let Some(layout) = layout {
            layer = layer.label_text_layout(layout);
        }
        Ok(layer)
    }))
}

pub(super) fn capture_point_layer(
    layer: &PointLayer,
    capture: &mut Capture,
    mut writer: Writer<'_>,
    path: &str,
) -> Result<Value> {
    capture.table_group("points", |capture| {
        let mut fields = InlineTable::new();
        capture_point_route(
            &mut fields,
            layer.get_target(),
            layer.get_split(),
            capture,
            path,
        )?;
        fields.insert(
            "x",
            capture.numeric(layer.x_values(), "points_x", &format!("{path}.x"))?,
        );
        fields.insert(
            "y",
            capture.numeric(layer.y_values(), "points_y", &format!("{path}.y"))?,
        );
        if let Some(labels) = layer.bound_labels() {
            fields.insert(
                "labels_at",
                super::point_labels::capture(
                    labels,
                    capture,
                    writer.as_deref_mut(),
                    path,
                    "points_labels_at",
                )?,
            );
        } else if let Some(labels) = layer.literal_labels() {
            fields.insert(
                "labels",
                capture.category(labels, "point_labels", &format!("{path}.labels"))?,
            );
        }
        if let Some(color) = layer.get_color() {
            fields.insert("color", color.encode());
        }
        if let Some(radius) = layer.get_radius() {
            fields.insert("radius", radius.encode());
        }
        if let Some(alpha) = layer.get_alpha() {
            fields.insert("alpha", alpha.encode());
        }
        if layer.legend_label != Text::UNSET {
            fields.insert(
                "legend_label",
                layer
                    .legend_label
                    .encode_field(writer.as_deref_mut(), "point layer legend_label")?,
            );
        }
        if let Some(layout) = &layer.label_layout {
            fields.insert(
                "label_text_layout",
                layout.encode_field(writer, "point layer label_text_layout")?,
            );
        }
        Ok(fields.into())
    })
}

pub(super) fn read_bar_point_layer(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<BarPointLayer>> {
    let mut group = Group::new(
        item,
        &grammar::names(BAR_POINT_FIELDS),
        path,
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let category = group.required("category", Category)?;
    let value = group.required("value", Numeric)?;
    let route = read_point_route(&mut group, path)?;
    let series = group.optional("series", Category)?;
    let color = field(group.fields, "color", Some(None))?;
    let radius = field(group.fields, "radius", Some(None))?;
    Ok(Box::new(move |r| {
        let mut layer = BarPointLayer::new(category.category(r)?, value.numeric(r)?);
        layer.route = route(r)?;
        if let Some(series) = series {
            layer = layer.series(series.category(r)?);
        }
        if let Some(color) = color {
            layer = layer.color(color);
        }
        if let Some(radius) = radius {
            layer = layer.radius(radius)?;
        }
        Ok(layer)
    }))
}

pub(super) fn capture_bar_point_layer(
    layer: &BarPointLayer,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    capture.table_group("points", |capture| {
        let mut fields = InlineTable::new();
        capture_point_route(
            &mut fields,
            layer.get_target(),
            layer.get_split(),
            capture,
            path,
        )?;
        fields.insert(
            "category",
            capture.category(
                layer.category_values(),
                "points_category",
                &format!("{path}.category"),
            )?,
        );
        fields.insert(
            "value",
            capture.numeric(layer.values(), "points_value", &format!("{path}.value"))?,
        );
        if let Some(series) = layer.series_values() {
            fields.insert(
                "series",
                capture.category(series, "points_series", &format!("{path}.series"))?,
            );
        }
        if let Some(color) = layer.get_color() {
            fields.insert("color", color.encode());
        }
        if let Some(radius) = layer.get_radius() {
            fields.insert("radius", radius.encode());
        }
        Ok(fields.into())
    })
}

choice!(EstimateStatus {Estimated=>"estimated",NotEstimable=>"not_estimable"});

pub(crate) type StatusSupply = Box<dyn Fn(&mut Resolver<'_>) -> Result<EstimateStatusBinding>>;

pub(crate) fn read_panel_status(parent: &mut Group<'_, '_>) -> Result<StatusSupply> {
    read_status(parent.nested("values", &grammar::names(STATUS_FIELDS))?)
}

fn read_status(mut group: Group<'_, '_>) -> Result<StatusSupply> {
    let kind = field::<String>(group.fields, "kind", None)?;
    if kind != "category" && group.fields.contains_key("mapping") {
        return Err(invalid("only categorical statuses accept a mapping"));
    }
    match kind.as_str() {
        "direct" => {
            let values = group.panel_field("values", BindingValueType::EstimateStatus)?;
            Ok(Box::new(move |r| {
                r.direct_status(&values.reference)
                    .map_err(|e| values.context(e))
            }))
        }
        "boolean" => {
            let values = group.panel_field("values", BindingValueType::Boolean)?;
            Ok(Box::new(move |r| {
                EstimateStatusBinding::boolean(values.boolean(r)?)
            }))
        }
        "category" => {
            let values = group.required("values", Category)?;
            let mapping = group
                .fields
                .get("mapping")
                .ok_or_else(|| invalid("status category mapping is required"))?;
            let mapping = array_items(mapping)?
                .map(|item| {
                    let fields = grammar::record_fields(item, STATUS_MAP)?;
                    Ok((
                        field::<String>(fields, "key", None)?,
                        field::<EstimateStatus>(fields, "status", None)?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Box::new(move |r| {
                EstimateStatusBinding::categorical(
                    values.category(r)?,
                    mapping.iter().map(|(key, status)| (key, *status)),
                )
            }))
        }
        _ => Err(invalid("unknown estimate status source")),
    }
}

pub(crate) fn capture_status(
    value: &EstimateStatusBinding,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    let mut fields = InlineTable::new();
    let field = format!("{path}.values");
    if let Some(values) = value.get_boolean() {
        fields.insert("kind", "boolean".into());
        fields.insert(
            "values",
            capture.boolean(values, "estimate_status", &field)?,
        );
    } else if let Some((values, mapping)) = value.get_categorical() {
        fields.insert("kind", "category".into());
        fields.insert(
            "values",
            capture.category(values, "estimate_status", &field)?,
        );
        let mapping: toml_edit::Array = mapping
            .iter()
            .map(|(key, status)| {
                let mut fields = InlineTable::new();
                fields.insert("key", key.encode());
                fields.insert("status", status.encode());
                Value::from(fields)
            })
            .collect();
        fields.insert("mapping", mapping.into());
    } else {
        fields.insert("kind", "direct".into());
        fields.insert("values", capture.statuses(value, &field)?);
    }
    Ok(fields.into())
}

fn read_alpha(
    fields: &dyn TableLike,
    path: &str,
    mode: Option<CollectionMode>,
    main_binding: Option<&str>,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<
    Vec<(
        crate::alpha::AlphaTarget,
        Supply<crate::scales::AlphaEncoding>,
    )>,
> {
    let observation_domain = if fields.get("kind").and_then(Item::as_str) == Some("raincloud")
        && fields
            .get("input")
            .and_then(|input| input.get("geometry"))
            .is_some()
    {
        format!("{path}.input.geometry.points.rows")
    } else {
        format!("{path}.{}", if mode.is_some() { "cells" } else { "rows" })
    };
    let mut alpha = Vec::new();
    for (name, target) in super::opacity::TARGETS {
        if let Some(item) = fields.get(name) {
            alpha.push((
                target,
                super::opacity::read(
                    item,
                    &format!("{path}.{name}"),
                    &observation_domain,
                    mode.map(|mode| (path, mode)),
                    main_binding,
                    fallback,
                    requirements,
                )?,
            ));
        }
    }
    Ok(alpha)
}

pub(super) fn read(
    kind: crate::spec::PlotKind,
    mode: Option<CollectionMode>,
    fields: &dyn TableLike,
    path: &str,
    main_binding: Option<&str>,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<ConfigurePlot> {
    let requirements = &mut inputs.bindings;
    let alpha = read_alpha(fields, path, mode, main_binding, fallback, requirements)?;
    let significance = fields
        .get("significance")
        .map(|item| {
            super::significance::read(
                kind,
                item,
                &format!("{path}.significance"),
                fallback,
                requirements,
            )
        })
        .transpose()?;
    let categorical = field(fields, "categorical_color_scale", Some(None))?;
    let continuous = field(fields, "continuous_color_scale", Some(None))?;
    let significance_layout = super::significance::read_layout(fields)?;
    let significance_style = field(fields, "significance_mark_style", Some(None))?;
    let interaction = interactions(fields, path, inputs)?;
    let requirements = &mut inputs.bindings;
    let facet = fields
        .get("facet")
        .map(|item| read_facet(item, path, mode, main_binding, requirements))
        .transpose()?;
    let histogram = fields
        .get("histogram_composite")
        .map(|item| {
            read_histogram_composite(
                item,
                &format!("{path}.histogram_composite"),
                fallback,
                requirements,
            )
        })
        .transpose()?;
    let status = fields
        .get("estimate_status")
        .map(|item| {
            read_status(Group::new(
                item,
                &grammar::names(STATUS_FIELDS),
                format!("{path}.estimate_status"),
                format!("{path}.rows"),
                main_binding,
                requirements,
            )?)
        })
        .transpose()?;
    let mut points = Vec::new();
    if let Some(items) = fields.get("point_layers") {
        for (index, item) in array_items(items)?.enumerate() {
            let path = format!("{path}.point_layers[{index}]");
            points.push(read_point_layer(item, &path, fallback, requirements)?);
        }
    }
    let mut bar_points = Vec::new();
    if let Some(items) = fields.get("bar_point_layers") {
        for (index, item) in array_items(items)?.enumerate() {
            let path = format!("{path}.bar_point_layers[{index}]");
            bar_points.push(read_bar_point_layer(item, &path, fallback, requirements)?);
        }
    }
    Ok(Box::new(move |description, resolver| {
        description.significance_mark_style = significance_style;
        let payload = description.payload_mut();
        payload.significance_layout = significance_layout;
        payload.categorical_color_scale = categorical;
        payload.continuous_color_scale = continuous;
        payload.interaction_styles = interaction
            .map(|styles| {
                styles
                    .into_iter()
                    .map(|style| style.build(resolver))
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?;
        if let Some(significance) = significance {
            payload.significance = significance(resolver)?;
        }
        for (target, build) in alpha {
            payload.alpha.set(target, build(resolver)?);
        }
        payload.facet = facet.map(|build| build(resolver)).transpose()?;
        payload.estimate_status = status.map(|build| build(resolver)).transpose()?;
        if let Some(histogram) = histogram {
            payload.histogram_composite = Arc::new(histogram(resolver)?);
        }
        // Restore slots together with the other added layers and their paint order.
        payload.point_layers = points
            .into_iter()
            .map(|build| build(resolver))
            .collect::<Result<_>>()?;
        payload.bar_point_layers = bar_points
            .into_iter()
            .map(|build| build(resolver))
            .collect::<Result<_>>()?;
        Ok(())
    }))
}

pub(super) fn capture(
    description: &PlotDescription,
    mut writer: Writer<'_>,
    capture: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let payload = &description.payload;
    if !payload.significance.is_empty() {
        fields.insert(
            "significance",
            super::significance::capture(
                &payload.significance,
                capture,
                &format!("{path}.significance"),
            )?,
        );
    }
    for (name, target) in super::opacity::TARGETS {
        let encoding = payload.alpha.get(target);
        if !encoding.is_theme() {
            fields.insert(
                name,
                super::opacity::capture(encoding, capture, name, &format!("{path}.{name}"))
                    .map_err(|error| error.with_prefix(name))?,
            );
        }
    }
    if let Some(value) = payload.significance_layout {
        fields.insert("significance_layout", value.encode());
    }
    if let Some(value) = &description.significance_mark_style {
        fields.insert("significance_mark_style", value.encode());
    }
    if let Some(value) = &payload.categorical_color_scale {
        fields.insert("categorical_color_scale", value.encode());
    }
    if let Some(value) = &payload.continuous_color_scale {
        if !value.is_portable() {
            return Err(crate::Error::Data(
                "continuous_color_scale.normalization uses a non-portable callback function and cannot be exported to a recipe".into(),
            ));
        }
        fields.insert("continuous_color_scale", value.try_encode(None)?);
    }
    if let Some(value) = &payload.interaction_styles {
        fields.insert(
            "interaction_styles",
            crate::recipe::codec::try_array(value, writer.as_deref_mut())?,
        );
    }
    if let Some(facet) = &payload.facet {
        fields.insert(
            "facet",
            capture_facet(facet, capture, &format!("{path}.facet"))?,
        );
    }
    if payload.histogram_composite.is_enabled() {
        fields.insert(
            "histogram_composite",
            capture_histogram_composite(
                &payload.histogram_composite,
                capture,
                &format!("{path}.histogram_composite"),
            )?,
        );
    }
    if let Some(value) = &payload.estimate_status {
        fields.insert(
            "estimate_status",
            capture_status(value, capture, &format!("{path}.estimate_status"))?,
        );
    }
    if !payload.point_layers.is_empty() {
        let values = payload
            .point_layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                capture_point_layer(
                    layer,
                    capture,
                    writer.as_deref_mut(),
                    &format!("{path}.point_layers[{index}]"),
                )
            })
            .collect::<Result<toml_edit::Array>>()?;
        fields.insert("point_layers", values.into());
    }
    if !payload.bar_point_layers.is_empty() {
        let values = payload
            .bar_point_layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                capture_bar_point_layer(
                    layer,
                    capture,
                    &format!("{path}.bar_point_layers[{index}]"),
                )
            })
            .collect::<Result<toml_edit::Array>>()?;
        fields.insert("bar_point_layers", values.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_range_codec_roundtrips_rules_and_pinned_endpoints() {
        for range in [
            crate::scales::ColorRange::robust(),
            crate::scales::ColorRange::quantiles(0.05, 0.95).unwrap(),
            crate::scales::ColorRange::robust().lower(-1.0).unwrap(),
            crate::scales::ColorRange::auto().upper(2.0).unwrap(),
        ] {
            let encoded = range.encode();
            let item = Item::Value(encoded);
            let decoded = crate::scales::ColorRange::decode(&item, None).unwrap();
            assert_eq!(decoded, range);
        }
    }
}
