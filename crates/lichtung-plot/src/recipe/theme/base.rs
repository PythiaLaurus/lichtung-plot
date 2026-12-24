//! A component normally starts at its enclosing theme's slot. A transplant
//! can instead start from another preset or role. Reading sizes are absolute:
//! resizing *after* moving a line can give its width a different role.

use super::{grammar, invalid, table, Codec, Encode, InlineTable, Item, Result, Schema, Value};
use crate::theme::{
    mark::{Role, RoleValue},
    origin::{Preset, Source},
    ReadingContext,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Base {
    preset: Option<Preset>,
    role: Option<Role>,
    reading: Option<ReadingContext>,
    size_role: Option<Role>,
}

pub(super) trait Component: RoleValue + Clone {
    const SIZED: bool = false;
    const PEN: bool = false;
    const SEPARATE_SIZE: bool = false;

    fn resize_from(&mut self, _: &Self) -> Result<()> {
        Err(invalid("this component cannot take a separate size role"))
    }

    fn inherited_size(&self) -> Option<Source> {
        None
    }
}

impl Base {
    fn source(&mut self, source: Source) {
        match source {
            Source::Preset(preset, role) => {
                self.preset = Some(preset);
                self.role = Some(role);
            }
            Source::Reading(preset, reading, role) => {
                self.preset = Some(preset);
                self.reading = Some(reading);
                self.size_role = Some(role);
            }
            Source::Pen(reading) => self.reading = Some(reading),
        }
    }

    pub(super) fn relative<T: Component>(
        value: &T,
        inherited: Option<&T>,
        fields: &[(Option<Source>, Option<Source>)],
    ) -> Option<Self> {
        // Nested dimensions can select a reading context. Their preset and
        // role are compared by the child codec, never promoted to this level.
        let context = |source| match source {
            Source::Reading(_, context, _) | Source::Pen(context) => Some(context),
            Source::Preset(..) => None,
        };
        let size = value.inherited_size();
        let reading = size.and_then(context);
        if fields
            .iter()
            .all(|(source, parent)| source.is_none() || source == parent)
            && (size.is_none()
                || reading
                    == inherited
                        .and_then(Component::inherited_size)
                        .and_then(context))
        {
            return None;
        }
        let mut result = Self {
            reading,
            ..Self::default()
        };
        for &(source, _) in fields {
            if let Some(source) = source {
                result.source(source);
            }
        }
        Some(result)
    }

    /// An omitted base keeps the parent; a preset selects a complete outline.
    /// A reading alone replaces the parent with just a pen width.
    pub(super) fn outline_schema(shape: serde_json::Value, payload: &[&str]) -> serde_json::Value {
        grammar::with(
            shape,
            grammar::any_of([
                serde_json::json!({"properties": {"base": grammar::required(&["preset"])}}),
                grammar::required(payload),
            ]),
        )
    }

    pub(super) fn schema<T: Component>(ctx: &mut Schema) -> serde_json::Value {
        let roles =
            || grammar::choices(&T::ROLES.iter().map(|(_, name)| *name).collect::<Vec<_>>());
        let mut fields = vec![("preset", ctx.reference::<Preset>())];
        if T::ROLES.len() > 1 {
            fields.push(("role", roles()));
        }
        if T::SIZED {
            fields.push(("reading", ctx.reference::<ReadingContext>()));
            if T::SEPARATE_SIZE {
                fields.push(("size_role", roles()));
            }
        }
        let mut required = Vec::new();
        if !T::PEN {
            required.push("preset");
        }
        if T::ROLES.len() > 1 && !T::PEN {
            required.push("role");
        }
        let mut schema = grammar::object(fields, &required);
        if T::PEN {
            schema = grammar::with(
                schema,
                grammar::any_of([
                    grammar::required(&["preset"]),
                    grammar::required(&["reading"]),
                ]),
            );
        }
        if T::PEN && T::ROLES.len() > 1 {
            schema = grammar::with(
                schema,
                serde_json::json!({
                    "dependentRequired":{"preset":["role"],"role":["preset"]}
                }),
            );
        }
        if T::SEPARATE_SIZE {
            schema = grammar::with(
                schema,
                serde_json::json!({
                    "dependentRequired":{"size_role":["reading","preset"]}
                }),
            );
        }
        schema
    }

    pub(super) fn encode<T: Component>(self) -> Value {
        let mut result = InlineTable::new();
        if let Some(preset) = self.preset {
            result.insert("preset", preset.encode());
        }
        if T::ROLES.len() > 1 {
            let name = |role| {
                T::ROLES
                    .iter()
                    .find(|(id, _)| *id == role)
                    .expect("typed component role")
                    .1
            };
            if let Some(role) = self.role.or(self.size_role) {
                result.insert("role", name(role).into());
                if let Some(other) = self.size_role.filter(|other| *other != role) {
                    result.insert("size_role", name(other).into());
                }
            }
        }
        if let Some(reading) = self.reading {
            result.insert("reading", reading.encode());
        }
        result.into()
    }

    pub(super) fn decode<T: Component>(item: &Item) -> Result<Self> {
        let fields = table(item, &["preset", "role", "reading", "size_role"])?;
        let preset = fields
            .get("preset")
            .map(|item| Preset::decode(item, None))
            .transpose()?;
        let reading = fields
            .get("reading")
            .map(|item| ReadingContext::decode(item, None))
            .transpose()?;
        if (preset.is_none() && (!T::PEN || reading.is_none())) || (reading.is_some() && !T::SIZED)
        {
            return Err(invalid(
                "invalid preset or reading context for component base",
            ));
        }
        let role = |key| -> Result<Option<Role>> {
            fields
                .get(key)
                .map(|v| {
                    T::ROLES
                        .iter()
                        .find(|(_, name)| T::ROLES.len() > 1 && v.as_str() == Some(*name))
                        .map(|(role, _)| *role)
                        .ok_or_else(|| invalid(format!("invalid component {key}")))
                })
                .transpose()
        };
        let role_name = role("role")?;
        let size_role = role("size_role")?;
        if size_role.is_some() && (reading.is_none() || preset.is_none() || !T::SEPARATE_SIZE) {
            return Err(invalid(
                "size_role requires a preset and reading context for a sized role",
            ));
        }
        let role = if T::PEN && preset.is_none() {
            if role_name.is_some() {
                return Err(invalid("outline role requires a preset"));
            }
            None
        } else if T::ROLES.len() == 1 {
            Some(T::ROLES[0].0)
        } else {
            Some(role_name.ok_or_else(|| invalid("component base requires a role"))?)
        };
        Ok(Self {
            preset,
            role,
            reading,
            size_role,
        })
    }

    pub(super) fn select<T: Component>(self) -> Result<Option<T>> {
        let Some(role) = self.role.or(self.size_role) else {
            return Ok(None);
        };
        let mut theme = self
            .preset
            .ok_or_else(|| invalid("missing component preset"))?
            .theme();
        if let Some(reading) = self.reading {
            theme = theme.for_reading(reading)?;
        }
        let select = |role| {
            T::select(&theme, role)
                .ok_or_else(|| invalid("preset lacks the requested component role"))
        };
        let mut value = select(role)?.clone();
        if let Some(other) = self.size_role.filter(|other| *other != role) {
            value.resize_from(select(other)?)?;
        }
        Ok(Some(value))
    }

    pub(super) fn pen(self) -> Option<(f32, Source)> {
        self.reading
            .map(|reading| (reading.sizes().pen, Source::Pen(reading)))
    }
}
