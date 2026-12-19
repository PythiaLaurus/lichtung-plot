//! Index all declarations within an authored layer, not just its text leaves.
//! A marker's prototype is one declaration, never one target per observation.

use std::collections::HashSet;

use serde_json::json;
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::{
    elements::{
        AuthoredLayer, BracketShape, BracketSide, BracketSpec, Element, ElementEdit, ElementKind,
        ElementRole,
    },
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode, TryEncode},
        schema::{self as grammar, Schema},
    },
    style::{PathEffect, Stroke, StyleOverride},
    Result, Text,
};

use super::{
    super::{
        overrides::{self, Compositing},
        path_text,
    },
    layers::ordered,
    ProseStyle,
};

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Step {
    Index(usize),
    Symbol,
}

impl Encode for Step {
    fn encode(&self) -> Value {
        match self {
            Self::Index(index) => index.encode(),
            Self::Symbol => "symbol".into(),
        }
    }
}

impl Codec for Step {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([ctx.reference::<usize>(), grammar::literal("symbol")])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("symbol") {
            Ok(Self::Symbol)
        } else {
            usize::decode(item, None).map(Self::Index)
        }
    }
}

const LEAF: &[grammar::Field] = &[
    grammar::custom("element_path", true, |ctx| {
        let mut path = grammar::array(Step::schema(ctx));
        path["minItems"] = 1.into();
        path["prefixItems"] = serde_json::json!([ctx.reference::<usize>()]);
        path
    }),
    grammar::custom("role", false, |_| {
        grammar::choices(&["text", "panel_tag", path_text::KIND, "bracket"])
    }),
    grammar::optional::<ProseStyle>("text"),
    grammar::optional::<bool>("visible"),
    grammar::custom(
        "opacity",
        false,
        |_| json!({"type":"number","minimum":0,"maximum":1}),
    ),
    grammar::optional::<String>("blend"),
    grammar::custom("isolation", false, |_| {
        grammar::choices(&["auto", "isolate"])
    }),
    grammar::optional::<BracketShape>("shape"),
    grammar::optional::<BracketSide>("side"),
    grammar::custom(
        "bracket_depth_px",
        false,
        |_| json!({"type":"number","exclusiveMinimum":0}),
    ),
    grammar::optional::<f64>("bracket_offset_px"),
    grammar::custom("stroke", false, |ctx| {
        grammar::any_of([grammar::literal(false), ctx.reference::<Stroke>()])
    }),
    grammar::custom("path_effects", false, |_| json!({"type":"array"})),
];

const BRACKET_FIELDS: &[&str] = &[
    "shape",
    "side",
    "bracket_depth_px",
    "bracket_offset_px",
    "stroke",
    "path_effects",
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let leaves = grammar::with(
        grammar::record(ctx, LEAF),
        json!({
            "anyOf":LEAF[2..].iter().map(|f| grammar::required(&[f.name])).collect::<Vec<_>>(),
            "if":{"required":["role"],"properties":{"role":{"const":path_text::KIND}}},
            "then":{"properties":{"text":{"properties":{"layout":path_text::style_layout(ctx)}}}}
        }),
    );
    grammar::array(grammar::with(
        leaves,
        json!({
            "if":{"properties":{"role":{"not":{"const":"bracket"}}}},
            "then":grammar::forbidden(BRACKET_FIELDS)
        }),
    ))
}

pub(in crate::builder::recipe) struct BracketStyle {
    shape: Option<BracketShape>,
    side: Option<BracketSide>,
    depth_px: Option<f64>,
    offset_px: Option<f64>,
    stroke: Option<StyleOverride<Stroke>>,
    path_effects: Option<Vec<PathEffect>>,
}

impl BracketStyle {
    pub(in crate::builder::recipe) fn capture(element: &Element, spec: &BracketSpec) -> Self {
        Self {
            shape: Some(spec.shape),
            side: Some(spec.side),
            depth_px: spec.bracket_depth_px,
            offset_px: spec.bracket_offset_px,
            stroke: match &element.stroke {
                StyleOverride::Inherited => None,
                StyleOverride::Disabled => Some(StyleOverride::Disabled),
                StyleOverride::Set(stroke) => Some(StyleOverride::Set(stroke.clone())),
            },
            path_effects: (!element.path_effects.is_empty()).then(|| element.path_effects.clone()),
        }
    }

    pub(in crate::builder::recipe) fn projected(
        fields: &dyn TableLike,
        owner: &str,
    ) -> Result<Self> {
        let mut bracket = Self::read(fields, owner)?;
        bracket.shape = Some(bracket.shape.unwrap_or_default());
        bracket.side = Some(bracket.side.unwrap_or_default());
        Ok(bracket)
    }
    fn is_empty(&self) -> bool {
        self.shape.is_none()
            && self.side.is_none()
            && self.depth_px.is_none()
            && self.offset_px.is_none()
            && self.stroke.is_none()
            && self.path_effects.is_none()
    }

    pub(in crate::builder::recipe) fn insert(
        &self,
        row: &mut InlineTable,
        owner: &str,
    ) -> Result<()> {
        if let Some(shape) = self.shape {
            row.insert("shape", shape.encode());
        }
        if let Some(side) = self.side {
            row.insert("side", side.encode());
        }
        if let Some(depth) = self.depth_px {
            ElementEdit::bracket_depth_px(depth)
                .map_err(|e| e.with_prefix(&format!("{owner}.bracket_depth_px")))?;
            row.insert("bracket_depth_px", depth.encode());
        }
        if let Some(offset) = self.offset_px {
            ElementEdit::bracket_offset_px(offset)
                .map_err(|e| e.with_prefix(&format!("{owner}.bracket_offset_px")))?;
            row.insert("bracket_offset_px", offset.encode());
        }
        if let Some(stroke) = &self.stroke {
            match stroke {
                StyleOverride::Inherited => {}
                StyleOverride::Disabled => {
                    row.insert("stroke", Value::from(false));
                }
                StyleOverride::Set(stroke) => {
                    row.insert(
                        "stroke",
                        stroke
                            .try_encode(None)
                            .map_err(|e| e.with_prefix(&format!("{owner}.stroke")))?,
                    );
                }
            }
        }
        if let Some(effects) = &self.path_effects {
            row.insert(
                "path_effects",
                overrides::encode_path_effects(effects, None)
                    .map_err(|e| e.with_prefix(&format!("{owner}.path_effects")))?,
            );
        }
        Ok(())
    }

    pub(in crate::builder::recipe) fn read(fields: &dyn TableLike, owner: &str) -> Result<Self> {
        let shape = fields
            .get("shape")
            .map(|item| BracketShape::decode(item, None))
            .transpose()
            .map_err(|e| e.with_prefix(&format!("{owner}.shape")))?;
        let side = fields
            .get("side")
            .map(|item| BracketSide::decode(item, None))
            .transpose()
            .map_err(|e| e.with_prefix(&format!("{owner}.side")))?;
        let depth_px: Option<f64> = fields
            .get("bracket_depth_px")
            .map(|item| {
                let value = f64::decode(item, None)?;
                ElementEdit::bracket_depth_px(value)?;
                Ok(value)
            })
            .transpose()
            .map_err(|e: crate::Error| e.with_prefix(&format!("{owner}.bracket_depth_px")))?;
        let offset_px: Option<f64> = fields
            .get("bracket_offset_px")
            .map(|item| {
                let value = f64::decode(item, None)?;
                ElementEdit::bracket_offset_px(value)?;
                Ok(value)
            })
            .transpose()
            .map_err(|e: crate::Error| e.with_prefix(&format!("{owner}.bracket_offset_px")))?;
        let stroke = match fields.get("stroke") {
            None => None,
            Some(value) if value.as_bool() == Some(false) => Some(StyleOverride::Disabled),
            Some(value) => Some(StyleOverride::Set(
                overrides::decode_stroke(value)
                    .map_err(|e| e.with_prefix(&format!("{owner}.stroke")))?,
            )),
        };
        let path_effects = fields
            .get("path_effects")
            .map(|value| {
                overrides::decode_path_effects(value)
                    .map_err(|e| e.with_prefix(&format!("{owner}.path_effects")))
            })
            .transpose()?
            .filter(|effects| !effects.is_empty());
        Ok(Self {
            shape,
            side,
            depth_px,
            offset_px,
            stroke,
            path_effects,
        })
    }

    pub(in crate::builder::recipe) fn apply(self, element: &mut Element) -> Result<()> {
        {
            let ElementKind::Bracket { spec } = &mut element.kind else {
                return Err(invalid("expected a bracket element"));
            };
            if let Some(shape) = self.shape {
                spec.shape = shape;
            }
            if let Some(side) = self.side {
                spec.side = side;
            }
            if let Some(depth) = self.depth_px {
                spec.bracket_depth_px = Some(depth);
            }
            if let Some(offset) = self.offset_px {
                spec.bracket_offset_px = Some(offset);
            }
        }
        if let Some(stroke) = self.stroke {
            element.stroke = stroke;
        }
        if let Some(path_effects) = self.path_effects {
            element.path_effects = path_effects;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Leaves {
    path: Vec<Step>,
    rows: Array,
}

impl Leaves {
    fn leaf(
        &mut self,
        role: ElementRole,
        text: Option<&Text>,
        compositing: Compositing,
        bracket: Option<&BracketStyle>,
    ) -> Result<()> {
        let mut row = InlineTable::new();
        let owner = format!("elements element_path {}", self.path.encode());
        // Panel-note prose has its own ordered Style slots. The layer still
        // owns compositing and explicit element edits.
        if let Some(text) = text {
            if role == ElementRole::PathText {
                path_text::check_layout(text.get_layout()).map_err(|e| e.with_prefix(&owner))?;
            }
            ProseStyle::insert(&mut row, "text", text).map_err(|e| e.with_prefix(&owner))?;
        }
        if let Some(bracket) = bracket {
            bracket.insert(&mut row, &owner)?;
        }
        compositing.insert(&mut row);
        if !row.is_empty() {
            if role != ElementRole::Text {
                row.insert("role", role.as_str().into());
            }
            row.insert("element_path", self.path.encode());
            self.rows.push(Value::from(row));
        }
        Ok(())
    }

    fn text(
        &mut self,
        role: ElementRole,
        text: Option<&Text>,
        compositing: Compositing,
    ) -> Result<()> {
        self.leaf(role, text, compositing, None)
    }

    fn capture(&mut self, step: Step, element: &Element) -> Result<()> {
        self.path.push(step);
        match &element.kind {
            ElementKind::Bracket { spec } => {
                let bracket = BracketStyle::capture(element, spec);
                self.leaf(
                    ElementRole::Bracket,
                    Some(&spec.text),
                    Compositing::from(element),
                    Some(&bracket),
                )?;
            }
            ElementKind::Text { text, .. } | ElementKind::PathText { text, .. } => {
                self.text(
                    element.role(),
                    element.get_at().is_none().then_some(text),
                    Compositing::from(element),
                )?;
            }
            ElementKind::Group { children } => {
                for (i, child) in children.iter().enumerate() {
                    self.capture(Step::Index(i), child)?;
                }
            }
            ElementKind::Markers { symbol, .. } => self.capture(Step::Symbol, symbol)?,
            _ => {}
        }
        self.path.pop();
        Ok(())
    }

    fn project_bracket(&mut self, element: &Item) -> Result<()> {
        let fields = element
            .as_table_like()
            .ok_or_else(|| invalid("bracket element must be a table"))?;
        let owner = format!("element_path {}", self.path.encode());
        let text = fields
            .get("text")
            .map(|item| Text::decode(item, None))
            .transpose()
            .map_err(|e: crate::Error| e.with_prefix(&format!("{owner}.text")))?;
        let compositing = Compositing::read(fields)?;
        let bracket = BracketStyle::projected(fields, &owner)?;
        self.leaf(
            ElementRole::Bracket,
            text.as_ref(),
            compositing,
            Some(&bracket),
        )
    }

    fn project(&mut self, step: Step, element: &Item) -> Result<()> {
        self.path.push(step);
        super::super::paths::check_marker(element.get("point_shape"), "point_shape")?;
        if self.path.contains(&Step::Symbol) {
            super::super::paths::check_marker(Some(element), "symbol")?;
        }
        let required = |key: &str| {
            element
                .get(key)
                .ok_or_else(|| invalid(format!("missing element {key}")))
        };
        match element.get("kind").and_then(Item::as_str) {
            Some(kind @ ("text" | "panel_tag" | path_text::KIND)) => {
                self.text(
                    ElementRole::from_name(kind).expect("native text role"),
                    element
                        .get("text_position")
                        .is_none()
                        .then(|| Text::decode(required("text")?, None))
                        .transpose()?
                        .as_ref(),
                    Compositing::read(element.as_table_like().expect("element declaration"))?,
                )?;
            }
            Some("bracket") => self.project_bracket(element)?,
            Some("group") => {
                for (i, child) in array_items(required("children")?)?.enumerate() {
                    self.project(Step::Index(i), child)?;
                }
            }
            Some("markers") => self.project(Step::Symbol, required("symbol")?)?,
            _ => {}
        }
        self.path.pop();
        Ok(())
    }

    fn insert(self, fields: &mut InlineTable) {
        if !self.rows.is_empty() {
            fields.insert("elements", self.rows.into());
        }
    }
}

pub(super) fn capture(layer: &AuthoredLayer, fields: &mut InlineTable) -> Result<()> {
    let mut leaves = Leaves::default();
    for (i, element) in layer.elements.iter().enumerate() {
        leaves.capture(Step::Index(i), element)?;
    }
    leaves.insert(fields);
    Ok(())
}

pub(super) fn project(layer: &Item, fields: &mut InlineTable) -> Result<()> {
    if let Some(elements) = layer.get("elements") {
        let mut leaves = Leaves::default();
        for (i, element) in array_items(elements)?.enumerate() {
            leaves.project(Step::Index(i), element)?;
        }
        leaves.insert(fields);
    }
    Ok(())
}

fn target<'a>(layer: &'a mut AuthoredLayer, path: &[Step]) -> Option<&'a mut Element> {
    let [Step::Index(first), rest @ ..] = path else {
        return None;
    };
    let mut element = layer.elements.get_mut(*first)?;
    for step in rest {
        element = match (step, &mut element.kind) {
            (Step::Index(i), ElementKind::Group { children }) => children.get_mut(*i)?,
            (Step::Symbol, ElementKind::Markers { symbol, .. }) => symbol,
            _ => return None,
        };
    }
    Some(element)
}

struct Leaf {
    path: Vec<Step>,
    role: ElementRole,
    text: Option<ProseStyle>,
    compositing: Compositing,
    bracket: Option<BracketStyle>,
}

pub(super) struct Elements(Vec<Leaf>);

impl Elements {
    pub(super) fn read(fields: &dyn TableLike) -> Result<Self> {
        let mut seen = HashSet::new();
        ordered(fields, "elements", |item| {
            let fields = grammar::record_fields(item, LEAF)?;
            let path = field::<Vec<Step>>(fields, "element_path", None)?;
            if !matches!(path.first(), Some(Step::Index(_))) || !seen.insert(path.clone()) {
                return Err(invalid(format!(
                    "invalid or duplicate element_path {}",
                    path.encode()
                )));
            }
            let role = match fields.get("role").map(Item::as_str) {
                None | Some(Some("text")) => ElementRole::Text,
                Some(Some(path_text::KIND)) => ElementRole::PathText,
                Some(Some("panel_tag")) => ElementRole::PanelTag,
                Some(Some("bracket")) => ElementRole::Bracket,
                _ => {
                    return Err(invalid(
                        "expected role text, panel_tag, path_text or bracket",
                    ))
                }
            };
            let owner = format!("element_path {}", path.encode());
            let bracket = if role == ElementRole::Bracket {
                Some(BracketStyle::read(fields, &owner)?)
            } else {
                if let Some(field) = BRACKET_FIELDS
                    .iter()
                    .find(|field| fields.contains_key(field))
                {
                    return Err(invalid(format!(
                        "elements {owner}: {field} requires role bracket"
                    )));
                }
                None
            };
            let compositing = Compositing::read(fields)?;
            // A pure compositing edit must not reset the receiver's typography.
            let text = fields
                .contains_key("text")
                .then(|| field::<ProseStyle>(fields, "text", None))
                .transpose()?;
            if text.is_none()
                && compositing == Compositing::default()
                && bracket.as_ref().is_none_or(BracketStyle::is_empty)
            {
                return Err(invalid("expected text appearance or a local visual edit"));
            }
            if role == ElementRole::PathText {
                path_text::check_layout(text.as_ref().and_then(ProseStyle::layout))
                    .map_err(|e| e.with_prefix("text.layout"))?;
            }
            Ok(Leaf {
                path,
                role,
                text,
                compositing,
                bracket,
            })
        })
        .map(Self)
    }

    pub(super) fn apply(self, layer: &mut AuthoredLayer) -> Result<()> {
        for (i, leaf) in self.0.into_iter().enumerate() {
            let owner = format!("elements[{i}] element_path {}", leaf.path.encode());
            let element = target(layer, &leaf.path)
                .ok_or_else(|| invalid(format!("{owner}: missing target element")))?;
            if element.role() != leaf.role {
                return Err(invalid(format!(
                    "{owner}: expected {}, found {}",
                    leaf.role.as_str(),
                    element.role().as_str()
                )));
            }
            if let Some(bracket) = leaf.bracket {
                bracket.apply(element).map_err(|e| e.with_prefix(&owner))?;
            }
            let text = element
                .kind
                .declared_text_mut()
                .ok_or_else(|| invalid(format!("{owner}: expected an existing text element")))?;
            if let Some(style) = leaf.text {
                style.apply(text, &format!("{owner}.text"))?;
            }
            if leaf.role == ElementRole::PathText {
                path_text::check_layout(text.get_layout()).map_err(|e| e.with_prefix(&owner))?;
            }
            leaf.compositing.apply(element);
        }
        Ok(())
    }
}
