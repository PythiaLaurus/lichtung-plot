//! Index all declarations within an authored layer, not just its text leaves.
//! A marker's prototype is one declaration, never one target per observation.

use std::collections::HashSet;

use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::{
    elements::{AuthoredLayer, Element, ElementKind},
    recipe::{
        codec::{array_items, field, invalid, Codec},
        schema::{self as grammar, Schema},
    },
    Result, Text,
};

use super::{layers::ordered, ProseStyle};

const UNSUPPORTED_PATH_TEXT: &str = "pathtext is not supported in style recipes";

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Step {
    Index(usize),
    Symbol,
}

impl Codec for Step {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([ctx.reference::<usize>(), grammar::literal("symbol")])
    }

    fn encode(&self) -> Value {
        match self {
            Self::Index(index) => index.encode(),
            Self::Symbol => "symbol".into(),
        }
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
    grammar::mandatory::<ProseStyle>("text"),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::record(ctx, LEAF))
}

#[derive(Default)]
struct Leaves {
    path: Vec<Step>,
    rows: Array,
}

impl Leaves {
    fn text(&mut self, text: &Text) -> Result<()> {
        let mut row = InlineTable::new();
        ProseStyle::insert(&mut row, "text", text)
            .map_err(|e| e.with_prefix(&format!("elements element_path {}", self.path.encode())))?;
        if !row.is_empty() {
            row.insert("element_path", self.path.encode());
            self.rows.push(Value::from(row));
        }
        Ok(())
    }

    fn capture(&mut self, step: Step, element: &Element) -> Result<()> {
        self.path.push(step);
        match &element.kind {
            ElementKind::PathText { .. } => return Err(invalid(UNSUPPORTED_PATH_TEXT)),
            ElementKind::Text { text } => self.text(text)?,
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
            Some(super::super::path_text::KIND) => return Err(invalid(UNSUPPORTED_PATH_TEXT)),
            Some("text") => self.text(&Text::decode(required("text")?, None)?)?,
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

fn target<'a>(layer: &'a mut AuthoredLayer, path: &[Step]) -> Option<&'a mut Text> {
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
    match &mut element.kind {
        ElementKind::Text { text } => Some(text),
        _ => None,
    }
}

pub(super) struct Elements(Vec<(Vec<Step>, ProseStyle)>);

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
            Ok((path, field(fields, "text", None)?))
        })
        .map(Self)
    }

    pub(super) fn apply(self, layer: &mut AuthoredLayer) -> Result<()> {
        for (i, (path, style)) in self.0.into_iter().enumerate() {
            let owner = format!("elements[{i}] element_path {}", path.encode());
            let text = target(layer, &path)
                .ok_or_else(|| invalid(format!("{owner}: expected an existing text element")))?;
            style.apply(text, &format!("{owner}.text"))?;
        }
        Ok(())
    }
}
