//! One label vector per original observation domain. Only the source
//! reference and display requests are portable; never the parsed display.
use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    data::LabelValues,
    elements::{point_labels::BoundLabels, PointLabels},
    recipe::{
        capture::Capture,
        codec::{field, invalid, Encode, TryEncode, Writer},
        declaration::{BindingRequirement, BindingValueType, Group},
        resolve::{DataReference, Resolver},
        schema::{self as grammar, Schema},
        style::prose,
    },
    text::TextLayout,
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
];

const COLOR: grammar::Field = grammar::optional::<Color>("color");
const ALPHA: grammar::Field = grammar::custom(
    "alpha",
    false,
    |_| serde_json::json!({"type":"number","minimum":0,"maximum":1}),
);
const APPEARANCE: &[grammar::Field] = &[
    grammar::custom("layout", false, prose::layout_schema),
    COLOR,
    ALPHA,
];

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
    labels.options = style.repel(labels.options.get_repel().cloned());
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
    writer: Writer<'_>,
    path: &str,
    role: &str,
) -> Result<Value> {
    if labels.standalone {
        return Err(invalid(format!(
            "{path}.labels_at cannot encode a standalone label collection"
        )));
    }
    if labels.options.get_repel().is_some() {
        return Err(invalid(format!(
            "{path}.labels_at.repel cannot be saved in a recipe yet"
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
            layout.encode_field(writer, &format!("{path}.labels_at.layout"))?,
        );
    }
    write_paint(&mut fields, options);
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
