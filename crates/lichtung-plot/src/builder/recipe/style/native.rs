//! Index all declarations within an authored layer, not just its text leaves.
//! A marker's prototype is one declaration, never one target per observation.

use std::collections::HashSet;

use serde_json::json;
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::{
    elements::{AuthoredLayer, Element, ElementKind, ElementRole},
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode},
        schema::{self as grammar, Schema},
    },
    Result, Text,
};

use super::{
    super::{overrides::Compositing, path_text},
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
        grammar::choices(&["text", "panel_tag", path_text::KIND])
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
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::with(
        grammar::record(ctx, LEAF),
        json!({
            "anyOf":LEAF[2..].iter().map(|f| grammar::required(&[f.name])).collect::<Vec<_>>(),
            "if":{"required":["role"],"properties":{"role":{"const":path_text::KIND}}},
            "then":{"properties":{"text":{"properties":{"layout":path_text::style_layout(ctx)}}}}
        }),
    ))
}

#[derive(Default)]
struct Leaves {
    path: Vec<Step>,
    rows: Array,
}

impl Leaves {
    fn text(
        &mut self,
        role: ElementRole,
        text: Option<&Text>,
        compositing: Compositing,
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

    fn capture(&mut self, step: Step, element: &Element) -> Result<()> {
        self.path.push(step);
        match &element.kind {
            ElementKind::Bracket { .. } => {
                return Err(invalid(format!(
                    "element_path {}: native bracket style unavailable",
                    self.path.encode()
                )))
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
                _ => return Err(invalid("expected role text, panel_tag or path_text")),
            };
            let compositing = Compositing::read(fields)?;
            // A pure compositing edit must not reset the receiver's typography.
            let text = fields
                .contains_key("text")
                .then(|| field::<ProseStyle>(fields, "text", None))
                .transpose()?;
            if text.is_none() && compositing == Compositing::default() {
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
