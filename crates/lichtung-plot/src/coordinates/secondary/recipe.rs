//! Secondary declarations use the same portable options as `axis_in`.
//! Only authored units and transforms cross the recipe boundary.
use super::{AxisSide, SecondaryAxis, SecondaryAxisKind, UnitTransform};
use crate::{
    builder::recipe::overrides,
    recipe::{
        codec::{field, invalid, Codec, Writer},
        schema::{self as grammar, Schema},
        units::{decode_unit, encode_unit, unit_schema},
    },
    Result,
};
use serde_json::json;
use toml_edit::{InlineTable, Item, Value};

impl SecondaryAxis {
    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        let mut independent = overrides::axis_options_portable_schema(ctx);
        let fields = independent["properties"].as_object_mut().expect("options");
        fields.remove("result_unit");
        fields.insert("unit".into(), unit_schema(ctx));
        fields.insert(
            "target_unit".into(),
            crate::recipe::units::target_schema(ctx),
        );
        let sides = grammar::choices(&["bottom", "left", "top", "right"]);
        let independent = grammar::object(
            [
                ("side", sides.clone()),
                ("kind", json!({"const":"independent"})),
                ("independent", independent),
            ],
            &["side", "kind", "independent"],
        );
        let mut converted = overrides::axis_options_portable_schema(ctx);
        let fields = converted["properties"].as_object_mut().expect("options");
        for key in ["window", "breaks", "target_unit"] {
            fields.remove(key);
        }
        fields.insert("side".into(), sides);
        fields.insert("kind".into(), json!({"const":"converted"}));
        fields.insert("transform".into(), UnitTransform::schema(ctx));
        for key in ["unit", "input_unit", "result_unit"] {
            fields.insert(key.into(), unit_schema(ctx));
        }
        converted["required"] = json!(["side", "kind"]);
        converted["oneOf"] = json!([
            {"allOf":[grammar::required(&["unit"]),
                grammar::forbidden(&["transform", "result_unit", "input_unit"])]},
            {"allOf":[grammar::required(&["transform"]),
                grammar::forbidden(&["unit", "references", "equivalency"])]}
        ]);
        grammar::one_of([converted, independent])
    }

    pub(crate) fn recipe_value(&self, writer: Writer<'_>) -> Result<Value> {
        self.validate()?;
        self.options.require_recipe_ticks()?;
        let mut encoded = overrides::encode_axis_options_portable(self.get_options(), writer)?;
        let out = encoded.as_inline_table_mut().expect("axis options table");
        // An installed declaration is complete; resets only have meaning in a patch.
        for key in ["unit", "target_unit", "result_unit"] {
            if out.get(key).and_then(Value::as_bool) == Some(false) {
                out.remove(key);
            }
        }
        if !self.is_converted() {
            let mut declaration = InlineTable::new();
            declaration.insert("side", self.side.as_str().into());
            declaration.insert("kind", "independent".into());
            declaration.insert("independent", encoded);
            return Ok(declaration.into());
        }
        out.insert("side", self.side.as_str().into());
        match &self.kind {
            SecondaryAxisKind::Converted(transform) => {
                out.insert("kind", "converted".into());
                out.insert("transform", transform.recipe_value()?);
                if let Some(input) = &self.input_unit {
                    out.insert("input_unit", encode_unit(input)?);
                }
            }
            SecondaryAxisKind::ConvertedUnit(target) => {
                out.insert("kind", "converted".into());
                out.insert("unit", encode_unit(target)?);
            }
            SecondaryAxisKind::Independent => unreachable!("independent options encoded above"),
        }
        Ok(encoded)
    }

    pub(crate) fn from_recipe_item(item: &Item) -> Result<Self> {
        let mut options = item.clone();
        let fields = options
            .as_table_like_mut()
            .ok_or_else(|| invalid("secondary axis requires a table"))?;
        let side = AxisSide::parse(&field::<String>(fields, "side", None)?)?;
        let kind = field::<String>(fields, "kind", None)?;
        fields.remove("side");
        fields.remove("kind");
        let transform = fields.remove("transform");
        let input = fields.remove("input_unit");
        let mut axis = match (kind.as_str(), transform) {
            ("converted", Some(transform)) => {
                if fields.contains_key("unit") || fields.contains_key("references") {
                    return Err(invalid(
                        "manual secondary transform cannot specify unit or physical references",
                    ));
                }
                let mut axis = Self::converted(side, UnitTransform::from_recipe_item(&transform)?)?;
                axis.input_unit = input.as_ref().map(decode_unit).transpose()?;
                axis
            }
            ("converted", None) if input.is_none() => {
                let unit = fields.remove("unit").ok_or_else(|| {
                    invalid("converted secondary axis requires unit or transform")
                })?;
                let unit = decode_unit(&unit)?;
                if let Some(item) = fields.remove("equivalency") {
                    Self::converted_unit_with(
                        side,
                        unit,
                        crate::units::Equivalency::decode(&item, None)?,
                    )?
                } else {
                    Self::converted_unit(side, unit)?
                }
            }
            ("independent", None) if input.is_none() => {
                let inner = fields.remove("independent").ok_or_else(|| {
                    invalid("independent secondary axis requires independent options")
                })?;
                if !fields.is_empty() {
                    return Err(invalid(
                        "independent axis options must be inside independent",
                    ));
                }
                options = inner;
                Self::independent(side)
            }
            _ => return Err(invalid("invalid secondary kind, transform or input_unit")),
        };
        let fields = options
            .as_table_like()
            .ok_or_else(|| invalid("secondary options require a table"))?;
        if axis.is_converted()
            && ["target_unit", "window", "breaks"]
                .iter()
                .any(|k| fields.contains_key(k))
        {
            return Err(invalid(
                "converted secondary axis cannot declare a separate target, window or breaks",
            ));
        }
        for key in ["unit", "target_unit", "result_unit"] {
            if fields.get(key).and_then(Item::as_bool).is_some() {
                return Err(invalid(format!("secondary declaration cannot reset {key}")));
            }
        }
        axis = axis.options(overrides::decode_axis_options_portable(&options)?)?;
        axis.capture_reference(None)?;
        Ok(axis)
    }
}
