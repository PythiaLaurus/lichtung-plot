//! One label vector per original observation domain. Only the source
//! reference and display requests are portable; never the parsed display.
use toml_edit::{InlineTable, TableLike, Value};

use crate::{
    data::LabelValues,
    elements::{point_labels::BoundLabels, PointLabels},
    recipe::{
        capture::Capture,
        codec::{field, invalid, Codec},
        declaration::{BindingRequirement, BindingValueType, Group},
        resolve::{DataReference, Resolver},
        schema::{self as grammar, Schema},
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
    grammar::optional::<Color>("color"),
    grammar::custom(
        "alpha",
        false,
        |_| serde_json::json!({"type":"number","minimum":0,"maximum":1}),
    ),
];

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
    let mut options = PointLabels::default();
    if group.fields.contains_key("syntax") {
        options = options.syntax(field(group.fields, "syntax", None)?);
    }
    if group.fields.contains_key("layout") {
        options = options.layout(field(group.fields, "layout", None)?);
    }
    if group.fields.contains_key("color") {
        options = options.color(field(group.fields, "color", None)?);
    }
    if group.fields.contains_key("alpha") {
        options = options.alpha(field(group.fields, "alpha", None)?)?;
    }
    Ok(Some(Pending { values, options }))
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
    path: &str,
    role: &str,
) -> Result<Value> {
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
        fields.insert("layout", layout.encode());
    }
    if let Some(color) = options.get_color() {
        fields.insert("color", color.encode());
    }
    if let Some(alpha) = options.get_alpha() {
        fields.insert("alpha", alpha.encode());
    }
    Ok(fields.into())
}
