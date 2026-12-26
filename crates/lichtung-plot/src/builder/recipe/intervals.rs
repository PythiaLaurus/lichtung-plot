//! An arm mask is a row binding. Other selectors describe slots, keys or coordinates.
use super::{
    array, field, grammar, invalid, BindingRequirement, BindingValueType, Capture, Encode, Group,
    InlineTable, Resolver, Result, Schema, Value,
};
use crate::{
    data::{GroupKey, RawKey},
    elements::{IntervalDomain, IntervalRule, IntervalSelection},
};
use serde_json::json;

const RULES: &[&str] = &[
    "every",
    "slice",
    "indices",
    "source_rows",
    "cells",
    "center",
    "intersects",
    "mask",
];
const FIELDS: &[grammar::Field] = &[
    grammar::custom("every", false, |ctx| {
        grammar::with(ctx.reference::<usize>(), json!({"minimum":1}))
    }),
    grammar::optional::<usize>("start"),
    grammar::custom("slice", false, |ctx| {
        let slot = ctx.reference::<usize>();
        json!({"type":"array","minItems":3,"maxItems":3,"prefixItems":[slot,slot,grammar::with(slot.clone(),json!({"minimum":1}))]})
    }),
    grammar::optional::<Vec<usize>>("indices"),
    grammar::optional::<Vec<usize>>("source_rows"),
    grammar::optional::<Vec<Vec<RawKey>>>("cells"),
    grammar::custom("reference_unit", false, crate::recipe::units::unit_schema),
    grammar::custom("center", false, range),
    grammar::custom("intersects", false, range),
    grammar::role("mask", false),
    grammar::custom("by", false, |_| grammar::literal("series")),
    grammar::custom("domain", false, |_| grammar::choices(&["full", "drawn"])),
];

fn range(ctx: &mut Schema) -> serde_json::Value {
    json!({"type":"array", "items":ctx.reference::<f64>(), "minItems":2, "maxItems":2})
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::group(ctx, FIELDS),
        json!({
            "allOf":[grammar::exclusive(RULES)],
            "dependentRequired":{"start":["every"],"binding":["mask"]},
            "dependentSchemas":{"by":grammar::exclusive(&["every","slice","indices"]),
                "reference_unit":grammar::exclusive(&["center","intersects"])}
        }),
    )
}

pub(super) fn marker_schema(ctx: &mut Schema) -> serde_json::Value {
    let mut value = schema(ctx);
    if let Some(props) = value["properties"].as_object_mut() {
        for name in ["cells", "center", "intersects", "reference_unit", "domain"] {
            props.remove(name);
        }
    }
    value
}
pub(super) fn capture_markers(
    selection: Option<&crate::elements::MarkerSelection>,
    fields: &mut InlineTable,
    context: &mut Capture,
    path: &str,
) -> Result<()> {
    use crate::elements::MarkerSelection;
    match selection {
        Some(MarkerSelection::Slots(s)) => {
            fields.insert(
                "markers_at",
                capture_field(s, context, path, "markers_at", None)?,
            );
        }
        Some(MarkerSelection::Distance(px)) => {
            fields.insert("marker_distance", px.encode());
        }
        None => {}
    }
    Ok(())
}

pub(super) fn marker_style(
    fields: &dyn toml_edit::TableLike,
) -> Result<Option<crate::elements::MarkerSelection>> {
    if let Some(item) = fields.get("markers_at") {
        if fields.contains_key("marker_distance") {
            return Err(invalid("markers_at and marker_distance are exclusive"));
        }
        let mut t = InlineTable::new();
        t.insert(
            "markers_at",
            item.clone()
                .into_value()
                .map_err(|_| invalid("expected marker rule"))?,
        );
        let item = toml_edit::Item::Value(t.into());
        let mut reqs = Vec::new();
        let mut group = Group::new(&item, &["markers_at"], "style", "style", None, &mut reqs)?;
        let Some(Request::Rule(rule)) = Request::read_field(&mut group, "markers_at")? else {
            return Err(invalid("style cannot bind a new marker mask"));
        };
        return Ok(Some(rule.into()));
    }
    Ok(field::<Option<f64>>(fields, "marker_distance", Some(None))?
        .map(crate::elements::MarkerSelection::Distance))
}
pub(super) enum Request {
    Rule(IntervalSelection),
    Mask(Box<BindingRequirement>, IntervalDomain),
}

impl Request {
    pub(super) fn read(parent: &mut Group<'_, '_>) -> Result<Option<Self>> {
        Self::read_field(parent, "interval_selection")
    }

    pub(super) fn read_field(parent: &mut Group<'_, '_>, field_name: &str) -> Result<Option<Self>> {
        if !parent.fields.contains_key(field_name) {
            return Ok(None);
        }
        let mut group = parent.nested(field_name, &grammar::names(FIELDS))?;
        let fields = group.fields;
        let mut rules = RULES.iter().copied().filter(|k| fields.contains_key(k));
        let (Some(name), None) = (rules.next(), rules.next()) else {
            return Err(invalid(
                "interval_selection requires exactly one selection rule",
            ));
        };
        if fields.contains_key("start") && name != "every"
            || fields.contains_key("binding") && name != "mask"
        {
            return Err(invalid(
                "interval_selection: start requires every and binding requires mask",
            ));
        }
        if fields.contains_key("reference_unit") && !matches!(name, "center" | "intersects") {
            return Err(invalid(
                "interval_selection reference_unit requires center or intersects",
            ));
        }
        let domain = match field::<String>(fields, "domain", Some("full".into()))?.as_str() {
            "full" => IntervalDomain::Full,
            "drawn" => IntervalDomain::Drawn,
            _ => return Err(invalid("interval_selection domain must be full or drawn")),
        };
        if name == "mask" {
            if fields.contains_key("by") {
                return Err(invalid("interval_selection: by is not valid for a mask"));
            }
            let mask = group.required("mask", BindingValueType::Boolean)?;
            return Ok(Some(Self::Mask(Box::new(mask), domain)));
        }
        let mut selection = match name {
            "every" => IntervalSelection::every(field(fields, name, None)?)?.start(field(
                fields,
                "start",
                Some(0),
            )?),
            "slice" => {
                let [first, end, stride]: [usize; 3] = field::<Vec<usize>>(fields, name, None)?
                    .try_into()
                    .map_err(|_| {
                        invalid("interval_selection slice requires start, stop and step")
                    })?;
                IntervalSelection::slice(first, end, stride)?
            }
            "indices" => IntervalSelection::indices(field::<Vec<usize>>(fields, name, None)?),
            "source_rows" => {
                IntervalSelection::source_rows(field::<Vec<usize>>(fields, name, None)?)
            }
            "cells" => IntervalSelection::cells(
                field::<Vec<Vec<RawKey>>>(fields, name, None)?
                    .into_iter()
                    .map(GroupKey::tuple),
            ),
            "center" | "intersects" => {
                let [lo, hi]: [f64; 2] = field::<Vec<f64>>(fields, name, None)?
                    .try_into()
                    .map_err(|_| invalid("interval_selection needs two coordinates"))?;
                if name == "center" {
                    IntervalSelection::center(lo, hi)?
                } else {
                    IntervalSelection::intersects(lo, hi)?
                }
            }
            _ => unreachable!("closed interval rules"),
        };
        if fields.contains_key("by") {
            if field::<String>(fields, "by", None)? != "series" {
                return Err(invalid("interval_selection by must be series"));
            }
            selection = selection.by_series()?;
        }
        if let Some(unit) = fields.get("reference_unit") {
            selection.bind_range(Some(&crate::recipe::units::decode_unit(unit)?));
        }
        Ok(Some(Self::Rule(selection.domain(domain))))
    }

    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<IntervalSelection> {
        match self {
            Self::Rule(selection) => Ok(selection),
            Self::Mask(mask, domain) => {
                Ok(IntervalSelection::mask(mask.boolean(resolver)?).domain(domain))
            }
        }
    }
}

pub(super) fn capture(
    selection: &IntervalSelection,
    context: &mut Capture,
    path: &str,
    source_unit: Option<&crate::units::Unit>,
) -> Result<Value> {
    capture_field(selection, context, path, "interval_selection", source_unit)
}

pub(super) fn capture_field(
    selection: &IntervalSelection,
    context: &mut Capture,
    path: &str,
    field_name: &str,
    source_unit: Option<&crate::units::Unit>,
) -> Result<Value> {
    let mut fields = InlineTable::new();
    let (key, value) = match selection.get_rule() {
        IntervalRule::Stride {
            start,
            stop: Some(end),
            step,
        } => ("slice", array(&[*start, *end, step.get()])),
        IntervalRule::Stride {
            start,
            stop: None,
            step,
        } => {
            if *start != 0 {
                fields.insert("start", start.encode());
            }
            ("every", step.get().encode())
        }
        IntervalRule::Indices(slots) => ("indices", array(slots)),
        IntervalRule::SourceRows(ids) => ("source_rows", array(ids)),
        IntervalRule::Cells(keys) => (
            "cells",
            keys.iter()
                .map(|key| array(key.keys()))
                .collect::<toml_edit::Array>()
                .into(),
        ),
        IntervalRule::Mask(mask) => (
            "mask",
            context.boolean(
                mask,
                if field_name == "markers_at" {
                    "marker_mask"
                } else {
                    "interval_mask"
                },
                &format!("{path}.{field_name}.mask"),
            )?,
        ),
        IntervalRule::Center(lo, hi) => ("center", array(&[*lo, *hi])),
        IntervalRule::Intersects(lo, hi) => ("intersects", array(&[*lo, *hi])),
    };
    fields.insert(key, value);
    if matches!(key, "center" | "intersects") {
        if let Some(unit) = selection.get_reference_unit().or(source_unit) {
            fields.insert("reference_unit", crate::recipe::units::encode_unit(unit)?);
        }
    }
    if selection.get_by_series() {
        fields.insert("by", "series".into());
    }
    if selection.get_domain() == IntervalDomain::Drawn {
        fields.insert("domain", "drawn".into());
    }
    Ok(fields.into())
}
