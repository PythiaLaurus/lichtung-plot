//! Portable rigid labels. The owning element retains Text and its frame;
//! only the source geometry and travel instructions belong to the guide.
use serde_json::json;
use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    elements::{Element, ElementRole, PathTextCarrier, PathTextGuide},
    recipe::{
        codec::{choice, field, invalid, table, Codec},
        schema::{self as grammar, Schema},
        BindingRequirement,
    },
    text::{PathAlign, PathStation},
    Result, Text,
};

use super::{overrides::encode_path2d, paths};

pub(super) const KIND: &str = ElementRole::PathText.as_str();

pub(super) fn admits(key: &str) -> bool {
    matches!(
        key,
        "kind"
            | "text"
            | "guide"
            | "name"
            | "visible"
            | "fill"
            | "stroke"
            | "fill_rule"
            | "point_shape"
            | "point_radius"
            | "point_outline"
            | "arrow"
            | "opacity"
            | "blend"
            | "isolation"
            | "transform"
            | "clip"
            | "offset"
            | "viewport"
            | "range_effect"
    )
}

choice!(PathAlign { Start => "start", Center => "center", End => "end" });

impl Codec for PathStation {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::object([("px", json!({"type":"number","minimum":0}))], &["px"]),
            grammar::object(
                [("fraction", json!({"type":"number","minimum":0,"maximum":1}))],
                &["fraction"],
            ),
        ])
    }

    fn encode(&self) -> Value {
        let mut at = InlineTable::new();
        let (unit, value) = match self {
            Self::Px(v) => ("px", v),
            Self::Fraction(v) => ("fraction", v),
        };
        at.insert(unit, value.encode());
        at.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let at = table(item, &["px", "fraction"])?;
        match (at.get("px"), at.get("fraction")) {
            (Some(value), None) => f64::decode(value, None).map(Self::Px),
            (None, Some(value)) => f64::decode(value, None).map(Self::Fraction),
            _ => Err(invalid(
                "pathtext at requires exactly one of px or fraction",
            )),
        }
    }
}

const GUIDE: &[grammar::Field] = &[
    grammar::custom("path", false, paths::schema),
    grammar::custom("layer_xy", false, |_| grammar::literal(true)),
    grammar::optional::<PathAlign>("align"),
    grammar::optional::<PathStation>("at"),
    grammar::optional::<usize>("part"),
    grammar::optional::<bool>("continue_parts"),
    grammar::custom("line_parts", false, |ctx| {
        grammar::with(
            grammar::array(ctx.reference::<usize>()),
            json!({"minItems":1}),
        )
    }),
    grammar::optional::<bool>("visible_only"),
    grammar::optional::<bool>("reverse"),
    grammar::optional::<f64>("normal_offset"),
    grammar::optional::<bool>("upright"),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PathTextGuide", |ctx| {
        let guide = grammar::with(
            grammar::record(ctx, GUIDE),
            grammar::exclusive(&["path", "layer_xy"]),
        );
        grammar::with(
            guide,
            json!({
                "if": {"required":["line_parts"]},
                "then": {"properties":{"part":{"const":0},"continue_parts":{"const":false}}}
            }),
        )
    })
}

pub(super) fn encode(guide: &PathTextGuide) -> Result<Value> {
    let mut fields = InlineTable::new();
    match &guide.carrier {
        PathTextCarrier::Path(path) => fields.insert("path", encode_path2d(path)),
        PathTextCarrier::LayerXY => fields.insert("layer_xy", true.into()),
        PathTextCarrier::Element(_) => {
            return Err(invalid(
                "pathtext ElementRef carriers are not supported in recipes",
            ));
        }
    };
    if guide.align != PathAlign::Start {
        fields.insert("align", guide.align.encode());
    }
    if let Some(at) = guide.at {
        fields.insert("at", at.encode());
    }
    if guide.part != 0 {
        fields.insert("part", guide.part.encode());
    }
    if let Some(parts) = &guide.line_parts {
        fields.insert("line_parts", parts.encode());
    }
    if guide.normal_offset.to_bits() != 0 {
        fields.insert("normal_offset", guide.normal_offset.encode());
    }
    for (name, enabled) in [
        ("continue_parts", guide.continue_parts),
        ("visible_only", guide.visible_only),
        ("reverse", guide.reverse),
        ("upright", guide.upright),
    ] {
        if enabled {
            fields.insert(name, true.into());
        }
    }
    Ok(fields.into())
}

pub(super) fn read(
    element: &dyn TableLike,
    text: Text,
    owner: &str,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<paths::Input<Element>> {
    if text
        .get_layout()
        .is_some_and(crate::elements::path_text::conflicting_layout)
        || element
            .get("range_effect")
            .is_some_and(|v| v.as_str() != Some("exclude"))
    {
        return Err(invalid(
            "pathtext requires path-owned layout and excludes axis training",
        ));
    }
    let guide = grammar::record_fields(
        element
            .get("guide")
            .ok_or_else(|| invalid("pathtext requires guide"))?,
        GUIDE,
    )?;
    let align = field(guide, "align", Some(PathAlign::Start))?;
    let part = field(guide, "part", Some(0))?;
    let continuation = field(guide, "continue_parts", Some(false))?;
    let visible = field(guide, "visible_only", Some(false))?;
    let reverse = field(guide, "reverse", Some(false))?;
    let offset = field(guide, "normal_offset", Some(0.))?;
    let upright = field(guide, "upright", Some(false))?;
    let at = guide
        .get("at")
        .map(|v| PathStation::decode(v, None))
        .transpose()?;
    let lines = guide
        .get("line_parts")
        .map(|v| Vec::<usize>::decode(v, None))
        .transpose()?;
    // Travel constraints are structural, even when the carrier is unresolved.
    PathTextGuide::validate_line_parts(part, continuation, lines.as_deref())?;
    if let Some(station) = at {
        PathTextGuide::validate_station(station)?;
    }
    let make = move |carrier: PathTextCarrier| -> Result<Element> {
        let mut label = Element::pathtext(carrier, text)
            .align(align)
            .part(part)
            .continue_parts(continuation)
            .visible_only(visible)
            .reverse(reverse)
            .normal_offset(offset)?
            .upright(upright);
        if let Some(station) = at {
            label = label.at(station)?;
        }
        if let Some(parts) = lines {
            label = label.line_parts(parts)?;
        }
        Ok(label.into())
    };
    match (guide.get("path"), guide.get("layer_xy")) {
        (Some(path), None) => paths::Input::read(
            path,
            format!("{owner}.guide.path"),
            requirements,
            move |p| make(PathTextCarrier::Path(p)),
        ),
        (None, Some(value)) if value.as_bool() == Some(true) => {
            make(PathTextCarrier::LayerXY).map(paths::Input::Fixed)
        }
        _ => Err(invalid(
            "pathtext guide requires exactly one of path or layer_xy=true",
        )),
    }
}
