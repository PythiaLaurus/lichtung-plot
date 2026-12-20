//! Portable path labels. The owning element retains Text and its frame;
//! only the source geometry and travel instructions belong to the guide.
use serde_json::json;
use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    builder::PlotDescription,
    data::{InstanceId, RawKey},
    elements::{
        ops::path_text as native,
        overlay::{validate_filtered_route, ViewTarget},
        Element, ElementKind, ElementRole, GuideRangeEffect, LayerSlot, PathTextCarrier,
        PathTextGuide,
    },
    recipe::{
        codec::{choice, field, invalid, table, Codec, Encode},
        declaration::Inputs,
        schema::{self as grammar, Schema},
    },
    text::{PathAlign, PathStation, TextLayout},
    Result, Text,
};

use super::{
    overrides::{encode_path2d, PortableSelector},
    paths,
};

pub(super) const KIND: &str = ElementRole::PathText.as_str();
pub(super) const FRAME_FIELDS: &[&str] = &["transform", "offset", "viewport"];

pub(super) fn admits(key: &str) -> bool {
    matches!(
        key,
        "kind"
            | "coordinate_units"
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

impl Encode for PathStation {
    fn encode(&self) -> Value {
        let mut at = InlineTable::new();
        let (unit, value) = match self {
            Self::Px(v) => ("px", v),
            Self::Fraction(v) => ("fraction", v),
        };
        at.insert(unit, value.encode());
        at.into()
    }
}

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

fn carrier_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PathTextElement", |ctx| {
        let selector = grammar::object(
            [
                ("layer", ctx.reference::<LayerSlot>()),
                ("role", grammar::choices(&["line", "segment", "path"])),
                (
                    "element_path",
                    grammar::with(
                        grammar::array(ctx.reference::<usize>()),
                        json!({"minItems":1}),
                    ),
                ),
                (
                    "group",
                    grammar::with(
                        grammar::array(ctx.reference::<RawKey>()),
                        json!({"minItems":1}),
                    ),
                ),
                ("row_id", ctx.reference::<usize>()),
                ("row_slot", ctx.reference::<usize>()),
            ],
            &["layer", "role"],
        );
        grammar::with(
            selector,
            json!({"allOf":[
                grammar::at_most_one(&["row_id","row_slot","group"]),
                {"if":{"required":["element_path"]},
                 "then":{"properties":{"layer":{"type":"integer"}}},
                 "else":{"properties":{"role":{"const":"line"}}}},
                {"if":{"properties":{"role":{"const":"line"}}},
                 "then":grammar::forbidden(&["row_id","row_slot"]),
                 "else":grammar::forbidden(&["group"])}
            ]}),
        )
    })
}

const GUIDE: &[grammar::Field] = &[
    grammar::custom("path", false, paths::schema),
    grammar::custom("layer_xy", false, |_| grammar::literal(true)),
    grammar::custom("element", false, carrier_schema),
    grammar::custom("gap", false, |_| json!({"type":"number","minimum":0})),
    grammar::optional::<bool>("repeat_groups"),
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
    grammar::optional::<bool>("bend"),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PathTextGuide", |ctx| {
        let guide = grammar::with(
            grammar::record(ctx, GUIDE),
            grammar::exclusive(&["path", "layer_xy", "element"]),
        );
        grammar::with(
            guide,
            json!({
                "dependentRequired":{"gap":["element"],"repeat_groups":["element"]},
                "allOf":[{"if":{"required":["repeat_groups"],"properties":{"repeat_groups":{"const":true}}},
                         "then":{"properties":{"element":{"properties":{"role":{"const":"line"},"group":false}}}}}],
                "if": {"required":["line_parts"]},
                "then": {"properties":{"part":{"const":0},"continue_parts":{"const":false}}}
            }),
        )
    })
}

pub(super) fn encode(guide: &PathTextGuide, plot: Option<&PlotDescription>) -> Result<Value> {
    let mut fields = InlineTable::new();
    match &guide.carrier {
        PathTextCarrier::Path(path) => fields.insert("path", encode_path2d(path)),
        PathTextCarrier::LayerXY => fields.insert("layer_xy", true.into()),
        PathTextCarrier::Element(reference) => {
            let plot =
                plot.ok_or_else(|| invalid("a pathtext reference requires its owning plot"))?;
            let selector = PortableSelector::carrier(plot, reference)?;
            fields.insert("element", selector.encode()?.into())
        }
    };
    if let Some(gap) = guide.gap {
        fields.insert("gap", gap.encode());
    }
    if guide.repeat_groups {
        fields.insert("repeat_groups", true.into());
    }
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
        ("bend", guide.bend),
    ] {
        if enabled {
            fields.insert(name, true.into());
        }
    }
    Ok(fields.into())
}

pub(super) fn check_layout(layout: Option<&TextLayout>) -> Result<()> {
    if layout.is_some_and(crate::elements::path_text::conflicting_layout) {
        return Err(invalid("pathtext requires path-owned layout"));
    }
    Ok(())
}

pub(super) fn style_layout(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PathTextStyleLayout", |ctx| {
        grammar::with(
            ctx.reference::<TextLayout>(),
            json!({
                "properties": {
                    "anchor":false, "offset":false, "orientation":false, "rotation_mode":false,
                    "frame":false, "wrapping":false, "overlap":false, "alignment":false,
                    "bounds":{"properties":{"max_width":{"const":false},"max_height":{"const":false}}},
                    "overflow":{"properties":{"failure":{"not":{"const":"visible"}}}}
                }
            }),
        )
    })
}

fn guide_fields<'a>(element: &'a dyn TableLike, text: &Text) -> Result<&'a dyn TableLike> {
    check_layout(text.get_layout())?;
    if element
        .get("range_effect")
        .is_some_and(|v| v.as_str() != Some("exclude"))
    {
        return Err(invalid(
            "pathtext requires path-owned layout and excludes axis training",
        ));
    }
    grammar::record_fields(
        element
            .get("guide")
            .ok_or_else(|| invalid("pathtext requires guide"))?,
        GUIDE,
    )
}

pub(super) fn read(
    element: &dyn TableLike,
    text: Text,
    path: &str,
    links: Option<&mut Links>,
    requirements: &mut Inputs,
) -> Result<paths::Input<Element>> {
    let guide = guide_fields(element, &text)?;
    let repeat = field(guide, "repeat_groups", Some(false))?;
    let gap = guide
        .get("gap")
        .map(|v| f64::decode(v, None))
        .transpose()
        .map_err(|e| e.with_prefix("gap"))?;
    if gap.is_some_and(|padding| padding < 0.) {
        return Err(invalid("gap requires nonnegative padding in CSS px"));
    }
    if !guide.contains_key("element") && (guide.contains_key("repeat_groups") || gap.is_some()) {
        return Err(invalid(
            "gap and repeat_groups require a referenced carrier",
        ));
    }
    let align = field(guide, "align", Some(PathAlign::Start))?;
    let part = field(guide, "part", Some(0))?;
    let continuation = field(guide, "continue_parts", Some(false))?;
    let visible = field(guide, "visible_only", Some(false))?;
    let reverse = field(guide, "reverse", Some(false))?;
    let offset = field(guide, "normal_offset", Some(0.))?;
    let upright = field(guide, "upright", Some(false))?;
    let bend = field(guide, "bend", Some(false))?;
    let at = guide
        .get("at")
        .map(|v| PathStation::decode(v, None))
        .transpose()?;
    let parts = guide
        .get("line_parts")
        .map(|v| Vec::<usize>::decode(v, None))
        .transpose()?;
    // Travel constraints are structural, even when the carrier is unresolved.
    PathTextGuide::validate_line_parts(part, continuation, parts.as_deref())?;
    if let Some(station) = at {
        PathTextGuide::validate_station(station)?;
    }
    let build = move |carrier: PathTextCarrier, text: Text| -> Result<Element> {
        let mut label = Element::pathtext(carrier, text)
            .align(align)
            .part(part)
            .continue_parts(continuation)
            .visible_only(visible)
            .reverse(reverse)
            .normal_offset(offset)?
            .upright(upright)
            .bend(bend)
            .repeat_groups(repeat);
        if let Some(at) = at {
            label = label.at(at)?;
        }
        if let Some(parts) = parts {
            label = label.line_parts(parts)?;
        }
        if let Some(gap) = gap {
            label = label.gap(gap)?;
        }
        Ok(label.into())
    };
    match (
        guide.get("path"),
        guide.get("layer_xy"),
        guide.get("element"),
    ) {
        (Some(input), None, None) => paths::Input::read(
            input,
            format!("{path}.guide.path"),
            requirements,
            move |p| build(PathTextCarrier::Path(p), text),
        ),
        (None, Some(v), None) if v.as_bool() == Some(true) => {
            build(PathTextCarrier::LayerXY, text).map(paths::Input::Fixed)
        }
        (None, None, Some(item)) => {
            if let Some(key) = FRAME_FIELDS.iter().find(|key| element.contains_key(key)) {
                return Err(invalid(format!(
                    "a referenced carrier owns the frame; remove {key}"
                )));
            }
            let links = links
                .ok_or_else(|| invalid("a marker prototype cannot reference a pathtext carrier"))?;
            let selector = PortableSelector::read_carrier(item, repeat)
                .map_err(|e| e.with_prefix("element"))?;
            let leaf = Element::text(text).range_effect(GuideRangeEffect::Exclude);
            links.insert(
                leaf.id.clone(),
                Link {
                    path: format!("{path}.guide.element"),
                    selector,
                    build: Box::new(build),
                },
            );
            Ok(paths::Input::Fixed(leaf))
        }
        _ => Err(invalid(
            "pathtext guide requires exactly one of path, layer_xy=true or element",
        )),
    }
}

// The text and visual attributes are read once. Delay attaching its guide
// until every binding and declaration in this Plot has a real owner.
pub(super) type Links = std::collections::HashMap<InstanceId, Link>;
pub(super) struct Link {
    path: String,
    selector: PortableSelector,
    build: Box<dyn FnOnce(PathTextCarrier, Text) -> Result<Element>>,
}

pub(super) fn install(plot: &mut PlotDescription, mut links: Links) -> Result<()> {
    if links.is_empty() {
        return Ok(());
    }
    // Resolve against the same declaration tree regardless of draw order.
    // Only terminal paths and lines qualify, so no edge can target a label.
    let declarations = plot.clone();
    for entry in plot.added_layers_mut() {
        let slot = LayerSlot::Added(entry.slot);
        let Some(layer) = entry.as_authored_mut() else {
            continue;
        };
        let Some(path) = crate::elements::ops::authored_declarations(&layer.elements)
            .find_map(|e| links.get(&e.id).map(|link| link.path.clone()))
        else {
            continue;
        };
        if declarations
            .layer_draw_order_spec()
            .iter()
            .filter(|s| **s == slot)
            .count()
            != 1
        {
            return Err(invalid(format!(
                "{path}: missing or ambiguous label layer {slot:?} in layer_draw_order"
            )));
        }
        attach(
            &declarations,
            &mut layer.elements,
            layer.facet_target.as_ref(),
            &mut links,
        )?;
        native::validate_placement(&declarations, layer).map_err(|e| e.with_prefix(&path))?;
    }
    if let Some(link) = links.into_values().next() {
        return Err(invalid(format!("{}: missing path label", link.path)));
    }
    Ok(())
}

fn attach(
    plot: &PlotDescription,
    elements: &mut [Element],
    target: Option<&ViewTarget>,
    links: &mut Links,
) -> Result<()> {
    for el in elements {
        if let ElementKind::Group { children } = &mut el.kind {
            attach(plot, children, target, links)?;
        } else if let Some(link) = links.remove(&el.id) {
            let ElementKind::Text { text, .. } = &el.kind else {
                unreachable!("decoded label text")
            };
            let result = (|| {
                let carrier = link.selector.resolve_carrier(plot)?;
                let mut label = (link.build)(carrier.into(), text.clone())?;
                let ElementKind::PathText { guide, text } = &mut label.kind else {
                    unreachable!("pathtext builder")
                };
                native::bind_plot_guide(plot, guide, text)?;
                if let Some((slot, source)) = native::installed(plot, &label) {
                    validate_filtered_route(plot, slot, source, &label, target)?;
                }
                Ok::<_, crate::Error>(label.kind)
            })();
            el.kind = result.map_err(|e| e.with_prefix(&link.path))?;
        }
    }
    Ok(())
}
