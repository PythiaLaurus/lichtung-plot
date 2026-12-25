//! Shared portable recipe declarations for supplied multi-level [`IntervalBands`].
//!
//! Preserves original matrix (`[k]` levels + `[k, n]` lower/upper matrices),
//! explicit wide per-level column selections, and keyed long-form tables across
//! both `Line` (`band_levels`) and `PointInterval` (`input.interval_levels`).

use toml_edit::{Array, InlineTable, Item, Value};

use super::{
    capture::Capture,
    codec::{array_items, field, invalid},
    declaration::{BindingRequirement, BindingValueType, Group},
    plot_input::{
        axis_binding_type, capture_axis_at, read_duration_unit, resolve_axis, DURATION_UNITS,
    },
    resolve::Resolver,
    schema::Schema,
};
use crate::{
    data::{interval_bands::IntervalBandsProvenance, AxisValues, DurationUnit, IntervalBands},
    Result,
};

const MATRIX_FIELDS: &[&str] = &["kind", "unit", "levels", "lower", "upper", "source"];
const WIDE_FIELDS: &[&str] = &["kind", "unit", "levels", "lower", "upper", "source"];
const LONG_FIELDS: &[&str] = &["kind", "unit", "keys", "level", "lower", "upper", "source"];
const LONG_KEY_FIELDS: &[&str] = &[
    "role",
    "value",
    "value_type",
    "value_cf_time",
    "value_duration_unit",
    "source",
];

pub(crate) enum IntervalBandsRequest {
    Matrix {
        levels: BindingRequirement,
        lower: BindingRequirement,
        upper: BindingRequirement,
        unit: Option<String>,
    },
    Wide {
        levels: BindingRequirement,
        lowers: Vec<BindingRequirement>,
        uppers: Vec<BindingRequirement>,
        unit: Option<String>,
    },
    Long {
        keys: Vec<(String, BindingRequirement, String, DurationUnit)>,
        level: BindingRequirement,
        lower: BindingRequirement,
        upper: BindingRequirement,
        unit: Option<String>,
    },
}

impl IntervalBandsRequest {
    pub(crate) fn resolve(
        self,
        resolver: &mut Resolver<'_>,
        center_keys: &[(&str, AxisValues)],
    ) -> Result<IntervalBands> {
        let (mut bands, unit) = match self {
            Self::Matrix {
                levels,
                lower,
                upper,
                unit,
            } => {
                let levels = levels.numeric(resolver)?;
                let lower = resolver.numeric_matrix_2d(&lower.reference)?;
                let upper = resolver.numeric_matrix_2d(&upper.reference)?;
                (IntervalBands::new(levels, lower, upper)?, unit)
            }
            Self::Wide {
                levels,
                lowers,
                uppers,
                unit,
            } => {
                let levels = levels.numeric(resolver)?;
                let mut lo_cols = Vec::with_capacity(lowers.len());
                for req in lowers {
                    lo_cols.push(req.numeric(resolver)?);
                }
                let mut hi_cols = Vec::with_capacity(uppers.len());
                for req in uppers {
                    hi_cols.push(req.numeric(resolver)?);
                }
                (
                    IntervalBands::from_level_columns(levels, &lo_cols, &hi_cols)?,
                    unit,
                )
            }
            Self::Long {
                keys,
                level,
                lower,
                upper,
                unit,
            } => {
                let mut matched_centers = Vec::with_capacity(keys.len());
                let mut key_cols = Vec::with_capacity(keys.len());
                for (role, req, value_type, duration) in keys {
                    let center = center_keys
                        .iter()
                        .find(|(name, _)| *name == role)
                        .map(|(_, ax)| ax.clone())
                        .ok_or_else(|| {
                            invalid(format!(
                                "interval_bands long join key role {role:?} is not bound on the primary plot"
                            ))
                        })?;
                    matched_centers.push(center);
                    key_cols.push(resolve_axis(&req, &value_type, duration, resolver)?);
                }
                let level_col = level.numeric(resolver)?;
                let lower_col = lower.numeric(resolver)?;
                let upper_col = upper.numeric(resolver)?;
                (
                    IntervalBands::join_long_table(
                        &matched_centers,
                        key_cols,
                        level_col,
                        lower_col,
                        upper_col,
                    )?,
                    unit,
                )
            }
        };
        if let Some(expr) = unit {
            let parsed = crate::units::IntoUnit::into_unit(expr.as_str())?;
            if let Some(existing) = bands.get_unit() {
                if !existing.same_representation(&parsed) {
                    return Err(invalid(format!(
                        "interval_bands: declared unit {:?} conflicts with bound source unit {:?}",
                        parsed.expression(),
                        existing.expression()
                    )));
                }
            } else {
                bands = bands.unit(parsed)?;
            }
        }
        Ok(bands)
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "parses matrix, wide, and keyed long IntervalBands recipe forms in one dispatch"
)]
pub(crate) fn parse(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<IntervalBandsRequest> {
    let table = item
        .as_table_like()
        .ok_or_else(|| invalid(format!("{path}: expected an interval_bands table")))?;
    let kind: String = field(table, "kind", None)?;
    let unit: Option<String> = field(table, "unit", Some(None))?;
    match kind.as_str() {
        "matrix" => {
            let levels_domain = format!("{path}.levels");
            let mut lv_group = Group::new(
                item,
                MATRIX_FIELDS,
                path,
                &levels_domain,
                fallback,
                requirements,
            )?;
            let levels = lv_group.required("levels", BindingValueType::Numeric)?;
            let cells_domain = format!("{path}.cells");
            let mut mat_group = Group::new(
                item,
                MATRIX_FIELDS,
                path,
                &cells_domain,
                fallback,
                requirements,
            )?;
            let lower = mat_group.required("lower", BindingValueType::NumericVariables)?;
            let upper = mat_group.required("upper", BindingValueType::NumericVariables)?;
            Ok(IntervalBandsRequest::Matrix {
                levels,
                lower,
                upper,
                unit,
            })
        }
        "wide" => {
            for (k, _) in table.iter() {
                if !WIDE_FIELDS.contains(&k) {
                    return Err(invalid(format!("{path}: unknown field {k:?}")));
                }
            }
            let levels_domain = format!("{path}.levels");
            let mut lv_group = Group::new(
                item,
                WIDE_FIELDS,
                path,
                &levels_domain,
                fallback,
                requirements,
            )?;
            let local_fallback = lv_group.binding().map(str::to_owned);
            let col_fallback = local_fallback.as_deref().or(fallback);
            let levels = lv_group.required("levels", BindingValueType::Numeric)?;
            let lower_item = table
                .get("lower")
                .ok_or_else(|| invalid(format!("{path}.lower: required array")))?;
            let upper_item = table
                .get("upper")
                .ok_or_else(|| invalid(format!("{path}.upper: required array")))?;
            let mut lowers = Vec::new();
            for (i, entry) in array_items(lower_item)?.enumerate() {
                lowers.push(BindingRequirement::read_item(
                    entry,
                    format!("{path}.lower[{i}]"),
                    domain,
                    col_fallback,
                    BindingValueType::Numeric,
                    requirements,
                )?);
            }
            let mut uppers = Vec::new();
            for (i, entry) in array_items(upper_item)?.enumerate() {
                uppers.push(BindingRequirement::read_item(
                    entry,
                    format!("{path}.upper[{i}]"),
                    domain,
                    col_fallback,
                    BindingValueType::Numeric,
                    requirements,
                )?);
            }
            if lowers.is_empty() || lowers.len() != uppers.len() {
                return Err(invalid(format!(
                    "{path}: wide lower ({}) and upper ({}) arrays must have equal non-zero lengths",
                    lowers.len(),
                    uppers.len()
                )));
            }
            Ok(IntervalBandsRequest::Wide {
                levels,
                lowers,
                uppers,
                unit,
            })
        }
        "long" => {
            let long_domain = format!("{path}.records");
            let mut group = Group::new(
                item,
                LONG_FIELDS,
                path,
                &long_domain,
                fallback,
                requirements,
            )?;
            let local_fallback = group.binding().map(str::to_owned);
            let col_fallback = local_fallback.as_deref().or(fallback);
            let level = group.required("level", BindingValueType::Numeric)?;
            let lower = group.required("lower", BindingValueType::Numeric)?;
            let upper = group.required("upper", BindingValueType::Numeric)?;
            let keys_item = table
                .get("keys")
                .ok_or_else(|| invalid(format!("{path}.keys: required array")))?;
            let mut keys = Vec::new();
            for (i, entry) in array_items(keys_item)?.enumerate() {
                let kp = format!("{path}.keys[{i}]");
                let mut key_group = Group::new(
                    entry,
                    LONG_KEY_FIELDS,
                    &kp,
                    &long_domain,
                    col_fallback,
                    requirements,
                )?;
                let role: String = field(key_group.fields, "role", None)?;
                let value_type: String =
                    field(key_group.fields, "value_type", Some("numeric".to_owned()))?;
                let duration =
                    read_duration_unit(key_group.fields, "value_duration_unit", &value_type)?;
                let req = key_group.required("value", axis_binding_type(&value_type, true)?)?;
                keys.push((role, req, value_type, duration));
            }
            if keys.is_empty() {
                return Err(invalid(format!(
                    "{path}.keys: must contain at least one join key column"
                )));
            }
            Ok(IntervalBandsRequest::Long {
                keys,
                level,
                lower,
                upper,
                unit,
            })
        }
        other => Err(invalid(format!(
            "{path}.kind: expected \"matrix\", \"wide\", or \"long\", got {other:?}"
        ))),
    }
}

pub(crate) fn capture(
    bands: &IntervalBands,
    center_roles: &[&str],
    path: &str,
    context: &mut Capture,
) -> Result<Value> {
    let mut table = InlineTable::new();
    if let Some(unit) = bands.get_unit() {
        table.insert("unit", unit.expression().into());
    }
    match bands.provenance() {
        IntervalBandsProvenance::Matrix => {
            table.insert("kind", "matrix".into());
            table.insert(
                "levels",
                context.numeric(bands.levels(), "levels", &format!("{path}.levels"))?,
            );
            table.insert(
                "lower",
                context.numeric_matrix_2d(bands.lower(), "lower", &format!("{path}.lower"))?,
            );
            table.insert(
                "upper",
                context.numeric_matrix_2d(bands.upper(), "upper", &format!("{path}.upper"))?,
            );
        }
        IntervalBandsProvenance::Wide(_) => {
            table.insert("kind", "wide".into());
            table.insert(
                "levels",
                context.numeric(bands.levels(), "levels", &format!("{path}.levels"))?,
            );
            let cols = bands
                .wide_numeric_columns()?
                .ok_or_else(|| invalid(format!("{path}: missing wide interval columns")))?;
            let mut lowers = Array::new();
            let mut uppers = Array::new();
            for (i, (lo, hi)) in cols.iter().enumerate() {
                lowers.push(context.numeric(lo, "lower", &format!("{path}.lower[{i}]"))?);
                uppers.push(context.numeric(hi, "upper", &format!("{path}.upper[{i}]"))?);
            }
            table.insert("lower", lowers.into());
            table.insert("upper", uppers.into());
        }
        IntervalBandsProvenance::Long(long) => {
            if long.key_columns.len() != center_roles.len() {
                return Err(invalid(format!(
                    "{path}: long-table key column count {} does not match center key roles {}",
                    long.key_columns.len(),
                    center_roles.len()
                )));
            }
            table.insert("kind", "long".into());
            let mut keys = Array::new();
            for (i, (role, kc)) in center_roles.iter().zip(&long.key_columns).enumerate() {
                let mut entry = InlineTable::new();
                entry.insert("role", (*role).into());
                capture_axis_at(
                    kc,
                    "value",
                    "value_type",
                    &format!("{path}.keys[{i}].value"),
                    &mut entry,
                    context,
                )?;
                keys.push(entry);
            }
            table.insert("keys", keys.into());
            table.insert(
                "level",
                context.numeric(&long.level_column, "level", &format!("{path}.level"))?,
            );
            table.insert(
                "lower",
                context.numeric(&long.lower_column, "lower", &format!("{path}.lower"))?,
            );
            table.insert(
                "upper",
                context.numeric(&long.upper_column, "upper", &format!("{path}.upper"))?,
            );
        }
    }
    Ok(table.into())
}

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let data_ref = super::resolve::DataReference::schema(ctx);
    let matrix = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kind", "levels", "lower", "upper"],
        "properties": {
            "kind": { "const": "matrix" },
            "source": { "type": "string" },
            "unit": { "type": "string" },
            "levels": data_ref,
            "lower": data_ref,
            "upper": data_ref
        }
    });
    let wide = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kind", "levels", "lower", "upper"],
        "properties": {
            "kind": { "const": "wide" },
            "source": { "type": "string" },
            "unit": { "type": "string" },
            "levels": data_ref,
            "lower": { "type": "array", "minItems": 1, "items": data_ref },
            "upper": { "type": "array", "minItems": 1, "items": data_ref }
        }
    });
    let long_key = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["role", "value"],
        "properties": {
            "role": { "type": "string" },
            "source": { "type": "string" },
            "value": data_ref,
            "value_type": { "enum": ["numeric", "category", "date", "instant", "duration"] },
            "value_cf_time": { "type": "object" },
            "value_duration_unit": { "enum": DURATION_UNITS }
        }
    });
    let long = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kind", "keys", "level", "lower", "upper"],
        "properties": {
            "kind": { "const": "long" },
            "source": { "type": "string" },
            "unit": { "type": "string" },
            "keys": { "type": "array", "minItems": 1, "items": long_key },
            "level": data_ref,
            "lower": data_ref,
            "upper": data_ref
        }
    });
    serde_json::json!({ "oneOf": [matrix, wide, long] })
}
