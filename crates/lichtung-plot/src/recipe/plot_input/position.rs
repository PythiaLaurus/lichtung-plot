//! Category roles keep the declared axis representation in the file.
//! An omitted type continues to mean an ordinary category.
use super::{
    axis_binding_type, capture_axis_at, field, read_duration_unit, resolve_axis,
    BindingRequirement, Capture, Group, InlineTable, Resolver, Result,
};
use crate::{
    data::{AxisValues, DurationUnit},
    input::Positions,
};

pub(crate) fn schema(mut shape: serde_json::Value) -> serde_json::Value {
    for (name, kind) in [
        ("category_cf_time", "instant"),
        ("category_duration_unit", "duration"),
    ] {
        shape = crate::recipe::schema::with(
            shape,
            serde_json::json!({
                "if":{"required":[name]},
                "then":{"required":["category_type"],"properties":{"category_type":{"const":kind}}}
            }),
        );
    }
    shape
}

pub(super) fn kind(values: &AxisValues) -> &'static str {
    match values {
        AxisValues::Category(_) | AxisValues::Keys(_) => "category",
        AxisValues::Numeric(_) => "numeric",
        AxisValues::Date(_) => "date",
        AxisValues::Instant(_) => "instant",
        AxisValues::Duration(_) => "duration",
    }
}

pub(crate) struct Position {
    column: BindingRequirement,
    kind: String,
    duration: DurationUnit,
}
impl Position {
    pub(super) fn categorical(column: BindingRequirement) -> Self {
        Self {
            column,
            kind: "category".to_owned(),
            duration: DurationUnit::Nanosecond,
        }
    }
    pub(crate) fn read(group: &mut Group<'_, '_>, wide: bool) -> Result<Self> {
        let kind = field(group.fields, "category_type", Some("category".to_owned()))?;
        let duration = read_duration_unit(group.fields, "category_duration_unit", &kind)?;
        let ty = axis_binding_type(&kind, true)?;
        let column = if wide {
            group.required_rows("category", ty)?
        } else {
            group.required("category", ty)?
        };
        Ok(Self {
            column,
            kind,
            duration,
        })
    }

    pub(crate) fn resolve(&self, resolver: &mut Resolver<'_>) -> Result<AxisValues> {
        resolve_axis(&self.column, &self.kind, self.duration, resolver)
    }

    pub(super) fn bind(&self, resolver: &mut Resolver<'_>) -> Result<Positions> {
        self.resolve(resolver).map(Positions::new)
    }
}

pub(super) fn capture(
    position: &Positions,
    prefix: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    capture_as(position, prefix, "category", fields, context)
}

pub(crate) fn capture_as(
    position: &Positions,
    prefix: &str,
    name: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    let path = format!("{prefix}.category");
    match position.values() {
        AxisValues::Category(_) | AxisValues::Keys(_) => {
            fields.insert(
                "category",
                context.category(position.groups(false)?, name, &path)?,
            );
        }
        values => {
            capture_axis_at(values, "category", "category_type", &path, fields, context)?;
            if matches!(values, AxisValues::Numeric(_)) {
                fields.insert("category_type", "numeric".into());
            }
        }
    }
    Ok(())
}
