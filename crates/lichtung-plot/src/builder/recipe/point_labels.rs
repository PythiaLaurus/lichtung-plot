//! One label vector per original observation domain. Only the source
//! reference and display requests are portable; never the parsed display.
use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    data::{ExactInteger, LabelValues},
    elements::{point_labels::BoundLabels, PointLabels},
    recipe::{
        capture::Capture,
        codec::{choice, field, invalid, Codec, Encode, TryEncode, Writer},
        declaration::{BindingRequirement, BindingValueType, Group},
        resolve::{DataReference, Resolver},
        schema::{self as grammar, Schema},
        style::prose,
    },
    style::{ArrowStyle, Stroke, StyleOverride},
    text::{LabelRepel, RepelDirection, RepelFailure, TextLayout},
    Color, Result, TextSyntax,
};

const FIELDS: &[grammar::Field] = &[
    grammar::custom("values", true, DataReference::vector_schema),
    grammar::custom("value_type", false, |_| {
        grammar::choices(&["category", "text_values"])
    }),
    grammar::optional::<TextSyntax>("syntax"),
    grammar::optional::<TextLayout>("layout"),
    COLOR,
    ALPHA,
    REPEL,
];

const COLOR: grammar::Field = grammar::optional::<Color>("color");
const ALPHA: grammar::Field = grammar::custom(
    "alpha",
    false,
    |_| serde_json::json!({"type":"number","minimum":0,"maximum":1}),
);
const REPEL: grammar::Field = grammar::optional::<LabelRepel>("repel");
const APPEARANCE: &[grammar::Field] = &[
    grammar::custom("layout", false, prose::layout_schema),
    COLOR,
    ALPHA,
    REPEL,
];

choice!(RepelDirection { Both=>"both", X=>"x", Y=>"y" });
choice!(RepelFailure { Error=>"error", Hide=>"hide" });

fn exact_integer_schema(ctx: &mut Schema, minimum: u64) -> serde_json::Value {
    let pattern = if minimum > 0 {
        "^\\+?[1-9][0-9_]*$"
    } else {
        "^\\+?[0-9][0-9_]*$"
    };
    grammar::with(
        ctx.reference::<ExactInteger>(),
        serde_json::json!({
            "if": { "type": "integer" },
            "then": { "minimum": minimum, "maximum": u64::MAX },
            "else": {
                "properties": {
                    "integer": { "pattern": pattern }
                }
            }
        }),
    )
}

fn positive_iterations_schema(ctx: &mut Schema) -> serde_json::Value {
    exact_integer_schema(ctx, 1)
}

const REPEL_FIELDS: &[grammar::Field] = &[
    grammar::optional::<RepelDirection>("direction"),
    grammar::custom(
        "box_padding_px",
        false,
        |_| serde_json::json!({"type":"number","minimum":0}),
    ),
    grammar::custom(
        "point_padding_px",
        false,
        |_| serde_json::json!({"type":"number","minimum":0}),
    ),
    grammar::custom(
        "min_leader_px",
        false,
        |_| serde_json::json!({"type":"number","minimum":0}),
    ),
    grammar::custom("max_iterations", false, positive_iterations_schema),
    grammar::custom("seed", false, |ctx| exact_integer_schema(ctx, 0)),
    grammar::custom("max_overlaps", false, |ctx| exact_integer_schema(ctx, 0)),
    grammar::optional::<RepelFailure>("failure"),
    grammar::custom("leader", false, |ctx| {
        grammar::any_of([grammar::literal(false), ctx.reference::<Stroke>()])
    }),
    grammar::optional::<ArrowStyle>("leader_arrow"),
];

impl TryEncode for LabelRepel {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        self.validate()?;
        let mut fields = InlineTable::new();
        fields.insert("direction", self.get_direction().encode());
        fields.insert("box_padding_px", self.get_box_padding_px().encode());
        fields.insert("point_padding_px", self.get_point_padding_px().encode());
        fields.insert("min_leader_px", self.get_min_leader_px().encode());
        fields.insert("max_iterations", self.get_max_iterations().encode());
        fields.insert("seed", ExactInteger::from(self.get_seed()).encode());
        if let Some(overlaps) = self.get_max_overlaps() {
            fields.insert("max_overlaps", overlaps.encode());
        }
        fields.insert("failure", self.get_failure().encode());
        match self.get_leader() {
            StyleOverride::Inherited => {}
            StyleOverride::Disabled => {
                fields.insert("leader", Value::from(false));
            }
            StyleOverride::Set(stroke) => {
                fields.insert(
                    "leader",
                    stroke.encode_field(writer.as_deref_mut(), "leader")?,
                );
            }
        }
        if let Some(arrow) = self.get_leader_arrow() {
            fields.insert("leader_arrow", arrow.encode_field(writer, "leader_arrow")?);
        }
        Ok(fields.into())
    }
}

impl Codec for LabelRepel {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, REPEL_FIELDS),
            serde_json::json!({
                "if": {
                    "properties": { "leader": { "const": false } },
                    "required": ["leader"]
                },
                "then": {
                    "properties": { "leader_arrow": false }
                }
            }),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, REPEL_FIELDS)?;
        let mut policy = LabelRepel::default();
        if fields.contains_key("direction") {
            policy = policy.direction(field(fields, "direction", None)?);
        }
        if fields.contains_key("box_padding_px") {
            policy = policy.box_padding_px(field(fields, "box_padding_px", None)?)?;
        }
        if fields.contains_key("point_padding_px") {
            policy = policy.point_padding_px(field(fields, "point_padding_px", None)?)?;
        }
        if fields.contains_key("min_leader_px") {
            policy = policy.min_leader_px(field(fields, "min_leader_px", None)?)?;
        }
        if fields.contains_key("max_iterations") {
            let iterations: usize = field(fields, "max_iterations", None)?;
            policy = policy
                .max_iterations(iterations)
                .map_err(|error| error.with_prefix("max_iterations"))?;
        }
        if fields.contains_key("seed") {
            let seed: ExactInteger = field(fields, "seed", None)?;
            let seed = seed
                .to_u128()
                .and_then(|value| u64::try_from(value).ok())
                .ok_or_else(|| invalid("seed must be an unsigned 64-bit integer"))
                .map_err(|error| error.with_prefix("seed"))?;
            policy = policy.seed(seed);
        }
        if fields.contains_key("max_overlaps") {
            let overlaps: usize = field(fields, "max_overlaps", None)?;
            policy = policy.max_overlaps(Some(overlaps));
        }
        if fields.contains_key("failure") {
            policy = policy.failure(field(fields, "failure", None)?);
        }
        if let Some(value) = fields.get("leader") {
            policy = match value.as_bool() {
                Some(false) => policy.leader(StyleOverride::Disabled),
                Some(true) => return Err(invalid("leader must be false or a stroke table")),
                None => policy.leader(StyleOverride::Set(
                    Stroke::decode(value, None).map_err(|error| error.with_prefix("leader"))?,
                )),
            };
        }
        if fields.contains_key("leader_arrow") {
            let arrow: ArrowStyle = field(fields, "leader_arrow", None)?;
            policy = policy.leader_arrow(Some(arrow));
        }
        policy.validate()?;
        Ok(policy)
    }
}

pub(super) fn style_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PointLabelStyle", |ctx| grammar::record(ctx, APPEARANCE))
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PointLabels", |ctx| grammar::group(ctx, FIELDS))
}

pub(super) struct Pending {
    values: BindingRequirement,
    options: PointLabels,
}

pub(super) fn read(
    fields: &dyn TableLike,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Option<Pending>> {
    let Some(item) = fields.get("labels_at") else {
        return Ok(None);
    };
    let path = format!("{path}.labels_at");
    let mut group = Group::new(
        item,
        &grammar::names(FIELDS),
        &path,
        domain,
        fallback,
        requirements,
    )?;
    let kind = match field(group.fields, "value_type", Some(String::from("category")))?.as_str() {
        "category" => BindingValueType::Category,
        "text_values" => BindingValueType::TextValues,
        other => {
            return Err(invalid(format!(
                "{path}: unknown label value_type {other:?}"
            )))
        }
    };
    let values = group.required("values", kind)?;
    let mut options = appearance(group.fields).map_err(|e| e.with_prefix(&path))?;
    if group.fields.contains_key("syntax") {
        options = options.syntax(field(group.fields, "syntax", None)?);
    }
    Ok(Some(Pending { values, options }))
}

fn appearance(fields: &dyn TableLike) -> Result<PointLabels> {
    let mut options = PointLabels::default();
    if fields.contains_key("layout") {
        options = options.layout(field(fields, "layout", None)?);
    }
    if fields.contains_key("color") {
        options = options.color(field(fields, "color", None)?);
    }
    if fields.contains_key("alpha") {
        options = options
            .alpha(field(fields, "alpha", None)?)
            .map_err(|e| e.with_prefix("alpha"))?;
    }
    if fields.contains_key("repel") {
        let policy: LabelRepel = field(fields, "repel", None)?;
        options = options.repel(policy);
    }
    Ok(options)
}

pub(super) fn read_style(fields: &dyn TableLike) -> Result<Option<PointLabels>> {
    fields
        .get("labels_at")
        .map(|item| -> Result<_> {
            let options = appearance(grammar::record_fields(item, APPEARANCE)?)?;
            prose::check_layout(options.get_layout(), "layout")?;
            Ok(options)
        })
        .transpose()
        .map_err(|e| e.with_prefix("labels_at"))
}

pub(super) fn capture_style(fields: &mut InlineTable, options: &PointLabels) -> Result<()> {
    let mut style = InlineTable::new();
    if let Some(layout) = options.get_layout() {
        style.insert(
            "layout",
            prose::visual_layout(layout).encode_field(None, "labels_at.layout")?,
        );
    }
    write_paint(&mut style, options);
    if let Some(policy) = options.get_repel() {
        style.insert("repel", policy.encode_field(None, "labels_at.repel")?);
    }
    if !style.is_empty() {
        fields.insert("labels_at", style.into());
    }
    Ok(())
}

pub(super) fn project_style(item: &Item, target: &mut InlineTable) -> Result<()> {
    if let Some(labels) = item.get("labels_at") {
        let fields = labels
            .as_table_like()
            .ok_or_else(|| invalid("expected labels_at table"))?;
        capture_style(
            target,
            &appearance(fields).map_err(|e| e.with_prefix("labels_at"))?,
        )?;
    }
    Ok(())
}

pub(super) fn apply_style(
    mut style: PointLabels,
    labels: Option<&mut BoundLabels>,
    fallback: Option<&TextLayout>,
) -> Result<()> {
    let labels = labels.ok_or_else(|| invalid("labels_at: missing bound observation labels"))?;
    let mut layout = style.get_layout().cloned();
    prose::preserve_direction(&mut layout, labels.options.get_layout(), fallback);
    if let Some(layout) = layout {
        style = style.layout(layout);
    }
    if let Some(syntax) = labels.options.get_syntax() {
        style = style.syntax(syntax);
    }
    labels.options = style;
    Ok(())
}

impl Pending {
    pub(super) fn apply<T>(
        self,
        resolver: &mut Resolver<'_>,
        bind: impl FnOnce(LabelValues, PointLabels) -> Result<T>,
    ) -> Result<T> {
        let values = match self.values.value_type() {
            BindingValueType::TextValues => resolver
                .text_values(&self.values.reference)
                .map(LabelValues::Text),
            _ => resolver
                .category(&self.values.reference)
                .map(LabelValues::Strings),
        };
        values
            .and_then(|values| bind(values, self.options))
            .map_err(|error| self.values.context(error))
    }
}

pub(super) fn capture(
    labels: &BoundLabels,
    context: &mut Capture,
    mut writer: Writer<'_>,
    path: &str,
    role: &str,
) -> Result<Value> {
    if labels.standalone {
        return Err(invalid(format!(
            "{path}.labels_at cannot encode a standalone label collection"
        )));
    }
    let field = format!("{path}.labels_at.values");
    let mut fields = InlineTable::new();
    let values = match &labels.original {
        LabelValues::Strings(values) => context.category(values, role, &field)?,
        LabelValues::Text(values) => {
            fields.insert("value_type", "text_values".into());
            context.text_values(values, role, &field)?
        }
    };
    fields.insert("values", values);
    let options = &labels.options;
    if let Some(syntax) = options.get_syntax() {
        fields.insert("syntax", syntax.encode());
    }
    if let Some(layout) = options.get_layout() {
        fields.insert(
            "layout",
            layout.encode_field(writer.as_deref_mut(), &format!("{path}.labels_at.layout"))?,
        );
    }
    write_paint(&mut fields, options);
    if let Some(policy) = options.get_repel() {
        fields.insert(
            "repel",
            policy.encode_field(writer, &format!("{path}.labels_at.repel"))?,
        );
    }
    Ok(fields.into())
}

fn write_paint(fields: &mut InlineTable, options: &PointLabels) {
    if let Some(color) = options.get_color() {
        fields.insert("color", color.encode());
    }
    if let Some(alpha) = options.get_alpha() {
        fields.insert("alpha", alpha.encode());
    }
}
