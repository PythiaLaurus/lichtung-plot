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

pub(super) struct Position {
    column: BindingRequirement,
    kind: String,
    duration: DurationUnit,
}
impl Position {
    pub(super) fn read(group: &mut Group<'_, '_>, wide: bool) -> Result<Self> {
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

    pub(super) fn resolve(&self, resolver: &mut Resolver<'_>) -> Result<AxisValues> {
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
    let path = format!("{prefix}.category");
    match position.values() {
        AxisValues::Category(_) | AxisValues::Keys(_) => {
            fields.insert(
                "category",
                context.category(position.groups()?, "category", &path)?,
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
