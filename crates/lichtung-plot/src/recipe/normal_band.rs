//! Portable recipe declarations for [`crate::kind::LinePath`] normal-direction error bands.

use toml_edit::{InlineTable, Item, Value};

use super::{
    capture::Capture,
    codec::{field, invalid},
    declaration::{BindingRequirement, BindingValueType, Group},
    resolve::Resolver,
    schema::Schema,
};
use crate::{input::NormalBandInput, plots::NormalMetric, Result};

const NORMAL_BAND_FIELDS: &[&str] = &["error", "metric", "normals"];
const SCALED_METRIC_FIELDS: &[&str] = &["kind", "x", "y"];

pub(crate) struct NormalBandRequest {
    pub(crate) error: BindingRequirement,
    pub(crate) metric: NormalMetric,
    pub(crate) normals: Option<BindingRequirement>,
}

impl NormalBandRequest {
    pub(crate) fn resolve(self, resolver: &mut Resolver<'_>) -> Result<NormalBandInput> {
        let error = self.error.numeric(resolver)?;
        let normals = self
            .normals
            .map(|req| {
                let (arr, _) = resolver
                    .numeric_matrix_2d(&req.reference)
                    .map_err(|e| req.context(e))?;
                let [rows, cols] = arr.shape();
                if cols != 2 {
                    return Err(crate::Error::Data(
                        format!(
                            "line path normal_band: normals must have shape [n, 2], got [{rows}, {cols}]"
                        )
                        .into(),
                    ));
                }
                Ok(arr)
            })
            .transpose()?;
        Ok(NormalBandInput {
            error,
            metric: self.metric,
            normals,
        })
    }
}

fn parse_metric(item: &Item, path: &str) -> Result<NormalMetric> {
    if let Some(name) = item.as_str() {
        return match name {
            "isotropic" => Ok(NormalMetric::isotropic()),
            _ => Err(invalid(format!(
                "{path}: unknown normal metric {name:?}; expected \"isotropic\" or {{ kind = \"scaled\", x = ..., y = ... }}"
            ))),
        };
    }
    let table = item.as_table_like().ok_or_else(|| {
        invalid(format!(
            "{path}: expected \"isotropic\" or a scaled metric table {{ kind = \"scaled\", x = ..., y = ... }}"
        ))
    })?;
    for (key, _) in table.iter() {
        if !SCALED_METRIC_FIELDS.contains(&key) {
            return Err(invalid(format!(
                "{path}: unknown metric field {key:?}; expected kind, x, y"
            )));
        }
    }
    let kind: String = field(table, "kind", None)?;
    if kind != "scaled" {
        return Err(invalid(format!(
            "{path}.kind: unknown metric kind {kind:?}; expected \"scaled\""
        )));
    }
    let x: f64 = field(table, "x", None)?;
    let y: f64 = field(table, "y", None)?;
    NormalMetric::scaled(x, y)
}

pub(crate) fn parse(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    rectangular: bool,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<NormalBandRequest> {
    let table = item
        .as_table_like()
        .ok_or_else(|| invalid(format!("{path}: expected a normal_band table")))?;
    let metric = if let Some(metric_item) = table.get("metric") {
        parse_metric(metric_item, &format!("{path}.metric"))?
    } else {
        NormalMetric::isotropic()
    };
    let group = Group::new(
        item,
        NORMAL_BAND_FIELDS,
        path,
        domain,
        fallback,
        requirements,
    )?;
    let mut group = if rectangular {
        group.rectangular(path)
    } else {
        group
    };
    let error = group.required("error", BindingValueType::Numeric)?;
    let normals = group.optional("normals", BindingValueType::NumericVariables)?;
    Ok(NormalBandRequest {
        error,
        metric,
        normals,
    })
}

pub(crate) fn capture(band: &NormalBandInput, path: &str, context: &mut Capture) -> Result<Value> {
    let mut table = InlineTable::new();
    table.insert(
        "error",
        context.numeric(&band.error, "normal_error", &format!("{path}.error"))?,
    );
    if let Some((x, y)) = band.metric.scales() {
        let mut metric = InlineTable::new();
        metric.insert("kind", Value::from("scaled"));
        metric.insert("x", Value::from(x));
        metric.insert("y", Value::from(y));
        table.insert("metric", metric.into());
    }
    if let Some(normals) = &band.normals {
        table.insert(
            "normals",
            context.numeric_matrix_2d(normals, "normals", &format!("{path}.normals"))?,
        );
    }
    Ok(table.into())
}

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let data_ref = super::resolve::DataReference::schema(ctx);
    let metric = serde_json::json!({
        "oneOf": [
            { "const": "isotropic" },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "x", "y"],
                "properties": {
                    "kind": { "const": "scaled" },
                    "x": { "type": "number", "exclusiveMinimum": 0 },
                    "y": { "type": "number", "exclusiveMinimum": 0 }
                }
            }
        ]
    });
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["error"],
        "properties": {
            "binding": { "type": "string" },
            "error": data_ref,
            "metric": metric,
            "normals": data_ref
        }
    })
}
