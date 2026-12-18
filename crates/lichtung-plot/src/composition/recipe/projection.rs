//! A placement's content may borrow the base projection or a separate
//! frozen supplier. Its target always resolves against the original base.

use super::{
    field, grammar, invalid, BindingRequirement, BindingValueType, Capture, Codec, Encode,
    FixedSource, InlineTable, Inputs, Item, Placement, ProjectionFrom, Resolver, Result, Schema,
    Source, TableLike, Value,
};
use crate::{composition::placement::ContentAxes, coordinates::AxisRef, layout::PanelPath};

const FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<PanelPath>("panel"),
    grammar::custom(
        "frozen",
        false,
        crate::recipe::resolve::DataReference::content_schema,
    ),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::record(ctx, FIELDS)
}

pub(super) fn axis_schema(ctx: &mut Schema, horizontal: bool) -> serde_json::Value {
    let (primary, sides) = if horizontal {
        ("x", ["bottom", "top"])
    } else {
        ("y", ["left", "right"])
    };
    grammar::with(
        ctx.reference::<AxisRef>(),
        grammar::any_of([
            grammar::literal(primary),
            serde_json::json!({"type":"object","required":["side"],"properties":{"side":grammar::choices(&sides)}}),
        ]),
    )
}

pub(super) fn read_axes(fields: &dyn TableLike) -> Result<ContentAxes> {
    let axis = |name, horizontal| -> Result<Option<AxisRef>> {
        fields
            .get(name)
            .map(|item| {
                let axis = AxisRef::decode(item, None)?;
                Placement::validate_axis_direction(&axis, horizontal)?;
                Ok(axis)
            })
            .transpose()
    };
    Ok(ContentAxes {
        x: axis("x_axis", true)?,
        y: axis("y_axis", false)?,
    })
}

pub(super) struct Projection {
    panel: PanelPath,
    pub(super) frozen: Option<BindingRequirement>,
}

impl Projection {
    pub(super) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let role = format!("{path}.projection_from");
        let fields =
            grammar::record_fields(item, FIELDS).map_err(|error| error.with_prefix(&role))?;
        let panel = field(fields, "panel", None).map_err(|error| error.with_prefix(&role))?;
        let frozen = fields
            .get("frozen")
            .map(|item| {
                BindingRequirement::content_role(
                    item,
                    format!("{role}.frozen"),
                    BindingValueType::Frozen,
                    fallback,
                )
            })
            .transpose()?;
        if let Some(binding) = &frozen {
            inputs.bindings.push(binding.clone());
        }
        Ok(Self { panel, frozen })
    }

    pub(super) fn build(&self, resolver: &mut Resolver<'_>) -> Result<ProjectionFrom> {
        let Some(binding) = &self.frozen else {
            return Ok(self.panel.clone().into());
        };
        let source = binding.content(resolver)?;
        let Source::Fixed(FixedSource::Frozen { output, .. }) = source.0 else {
            return Err(binding.context(invalid(
                "projection_from requires a native Output with panel projections",
            )));
        };
        let mut projection = ProjectionFrom::from((output, &self.panel));
        projection.origin = source.1.map(std::sync::Arc::new);
        Ok(projection)
    }
}

impl ProjectionFrom {
    pub(super) fn capture(&self, context: &mut Capture, path: &str) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("panel", self.panel().encode());
        if self.is_external() {
            let frozen = if let Some(origin) = &self.origin {
                context.content_reference(
                    origin,
                    "projection",
                    &format!("{path}.projection_from.frozen"),
                )?
            } else {
                context.independent("projection")
            };
            fields.insert("frozen", frozen);
        }
        Ok(fields.into())
    }
}
