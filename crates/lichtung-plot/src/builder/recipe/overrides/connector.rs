//! One declaration codec for layout owners and final dual-target placements.
//! Keep the two PlacePoints and sparse line directives, never the measured path.
use super::{
    decode_local_record, encode_local_record, field, grammar, insert_curve, invalid, ops, paths,
    read_curve, record_field_to_edit, Codec, Element, ElementEditField, InlineTable, Inputs, Item,
    LinePattern, Resolver, Result, Schema, Value,
};
use crate::{composition::Placement, layout::PlacePoint, recipe::codec::array_items};
use serde_json::json;

const CURVE: &[grammar::Field] = &[
    grammar::optional::<f64>("curvature"),
    grammar::custom(
        "angle",
        false,
        |_| json!({"type":"number","exclusiveMinimum":0,"exclusiveMaximum":180}),
    ),
    grammar::custom("control_points", false, |ctx| {
        grammar::with(ctx.reference::<usize>(), json!({"minimum":1}))
    }),
    grammar::optional::<bool>("square"),
    grammar::optional::<bool>("inflect"),
    grammar::custom("space", false, |_| grammar::literal("projected")),
];

fn stroke(ctx: &mut Schema) -> serde_json::Value {
    grammar::any_of([
        grammar::literal(false),
        grammar::object(
            [
                (
                    "paint",
                    grammar::any_of([
                        ctx.reference::<crate::Color>(),
                        json!({"type":"object","required":["kind"],"properties":{
                            "kind":grammar::choices(&["solid","linear","radial","hatch","tile"])
                        }}),
                    ]),
                ),
                ("width", json!({"type":"number","minimum":0})),
                ("pattern", ctx.reference::<LinePattern>()),
                ("cap", grammar::choices(&["butt", "round", "square"])),
                ("join", grammar::choices(&["miter", "round", "bevel"])),
                ("miter_limit", json!({"type":"number","minimum":1})),
                ("space", grammar::choices(&["screen", "local"])),
            ],
            &["paint", "width"],
        ),
    ])
}

fn arrow(_: &mut Schema) -> serde_json::Value {
    let size = json!({"type":"number","exclusiveMinimum":0});
    grammar::object(
        [
            ("ends", grammar::choices(&["start", "end", "both"])),
            ("head", grammar::choices(&["none", "open", "filled"])),
            ("length", size.clone()),
            ("width", size),
        ],
        &["ends", "head", "length", "width"],
    )
}

const FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<PlacePoint>("start"),
    grammar::mandatory::<PlacePoint>("end"),
    grammar::custom("name", false, |_| json!({"type":"string","minLength":1})),
    grammar::custom(
        "shrink_start_px",
        false,
        |_| json!({"type":"number","minimum":0}),
    ),
    grammar::custom(
        "shrink_end_px",
        false,
        |_| json!({"type":"number","minimum":0}),
    ),
    grammar::custom("curve", false, |ctx| grammar::record(ctx, CURVE)),
];

fn alpha(_: &mut Schema) -> serde_json::Value {
    json!({"type":"number","minimum":0,"maximum":1})
}

const PROPERTIES: &[grammar::Field] = &[
    grammar::custom("stroke", false, stroke),
    grammar::custom("arrow", false, arrow),
    grammar::optional::<crate::Color>("line_color"),
    grammar::custom(
        "line_width",
        false,
        |_| json!({"type":"number","exclusiveMinimum":0}),
    ),
    grammar::optional::<LinePattern>("line_pattern"),
    grammar::custom("line_alpha", false, alpha),
    grammar::optional::<String>("line_cap"),
    grammar::optional::<String>("line_join"),
    grammar::optional::<f64>("miter_limit"),
    grammar::optional::<bool>("visible"),
    grammar::custom("opacity", false, alpha),
    grammar::optional::<String>("blend"),
    grammar::optional::<String>("isolation"),
    grammar::custom("clip", false, super::clip_schema),
    grammar::custom("path_effects", false, |_| grammar::primitive("array")),
    grammar::custom("fill", false, |_| grammar::literal(false)),
    grammar::optional::<String>("fill_rule"),
];

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Connector", |ctx| {
        grammar::record(ctx, &[FIELDS, PROPERTIES].concat())
    })
}

pub(crate) const LIST: grammar::Field =
    grammar::custom("connectors", false, |ctx| grammar::array(schema(ctx)));

pub(crate) fn read_list(
    item: Option<&Item>,
    owner: &str,
    inputs: &mut Inputs,
) -> Result<Vec<Connector>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let path = format!("{owner}.connectors");
    array_items(item)
        .map_err(|e| e.with_prefix(&path))?
        .enumerate()
        .map(|(index, item)| {
            crate::operation::check()?;
            Connector::read(item, &format!("{path}[{index}]"), inputs)
        })
        .collect()
}

pub(crate) fn capture_list<'a>(
    fields: &mut InlineTable,
    owner: &str,
    placements: impl IntoIterator<Item = &'a Placement>,
) -> Result<()> {
    let mut links = toml_edit::Array::new();
    for (index, placement) in placements.into_iter().enumerate() {
        crate::operation::check()?;
        let link = placement
            .get_connector()
            .ok_or_else(|| invalid(format!("{owner}.connectors[{index}]: expected connector")))?;
        links.push(
            capture(link).map_err(|e| e.with_prefix(&format!("{owner}.connectors[{index}]")))?,
        );
    }
    if !links.is_empty() {
        fields.insert("connectors", links.into());
    }
    Ok(())
}

pub(crate) fn capture(link: &Element) -> Result<Value> {
    let spec = link.validate_connector()?;
    let record = ops::direct_record(link, link.local_record());
    let mut fields = encode_local_record(&record, false)?;
    for (key, _) in &fields {
        if !PROPERTIES.iter().any(|p| p.name == key) {
            return Err(invalid(format!("unsupported connector property {key}")));
        }
    }
    if let Some(name) = &link.name {
        fields.insert("name", name.encode());
    }
    fields.insert("start", spec.start.encode());
    fields.insert("end", spec.end.encode());
    fields.insert("shrink_start_px", spec.shrink_start_px.encode());
    fields.insert("shrink_end_px", spec.shrink_end_px.encode());
    if let Some(shape) = spec.curve {
        let mut curve = InlineTable::new();
        insert_curve(&mut curve, shape);
        fields.insert("curve", curve.into());
    }
    Ok(fields.into())
}

pub(crate) struct Connector {
    link: Element,
    pending: paths::Fields,
    path: String,
}

impl Connector {
    pub(crate) fn read(item: &Item, path: &str, inputs: &mut Inputs) -> Result<Self> {
        Self::decode(item, path, inputs).map_err(|e| e.with_prefix(path))
    }

    fn decode(item: &Item, path: &str, inputs: &mut Inputs) -> Result<Self> {
        let fields = crate::recipe::codec::table_checked(item, |name| {
            FIELDS
                .iter()
                .chain(PROPERTIES)
                .any(|field| field.name == name)
        })?;
        let mut link =
            Element::connector(field(fields, "start", None)?, field(fields, "end", None)?)?
                .shrink_px(
                    field(fields, "shrink_start_px", Some(0.))?,
                    field(fields, "shrink_end_px", Some(0.))?,
                )?;
        if let Some(name) = fields.get("name") {
            link = link.name(String::decode(name, None)?)?;
        }
        if let Some(item) = fields.get("curve") {
            let curve = read_curve(grammar::record_fields(item, CURVE)?)?;
            link = link.with_curve(curve)?;
        }
        // Decode the complete Stroke first. Applying it later would clear
        // the independently editable line subfields, depending on TOML order.
        let mut properties = toml_edit::Table::new();
        for field in PROPERTIES {
            if let Some(item) = fields.get(field.name) {
                properties.insert(field.name, item.clone());
            }
        }
        let mut pending = paths::Fields::default();
        if !properties.is_empty() {
            let (record, keys, _) =
                decode_local_record(&Item::Table(properties), false, path, inputs, &mut pending)?;
            let edits = keys
                .into_iter()
                .filter(|k| *k != ElementEditField::Clip || pending.clip.is_none())
                .map(|key| {
                    record_field_to_edit(&record, key)
                        .ok_or_else(|| invalid(format!("invalid connector property {key:?}")))
                })
                .collect::<Result<Vec<_>>>()?;
            link.apply_local(None, &edits)?;
        }
        link.validate_connector()?;
        Ok(Self {
            link,
            pending,
            path: path.to_owned(),
        })
    }

    pub(crate) fn install<T>(
        mut self,
        resolver: &mut Resolver<'_>,
        attach: impl FnOnce(Element) -> Result<T>,
    ) -> Result<T> {
        self.pending
            .apply(resolver, &mut self.link.point_shape, &mut self.link.clip)?;
        attach(self.link).map_err(|e| e.with_prefix(&self.path))
    }
}
