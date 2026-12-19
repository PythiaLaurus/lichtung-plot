//! Publication occurrences and their independent dependency closures.
use std::{collections::HashSet, path::Path};

use serde_json::json;
use toml_edit::{Array, InlineTable, Item, Value};

use super::{
    boxes::{self, Formulas, ReadScope},
    capture::Capture,
    codec::{array_items, at_owner, field, invalid, table, Encode, TryEncode},
    declaration::Inputs,
    graph::Request,
    resolve::Resolver,
    schema::{self as grammar, Schema},
    Bindings, Recipe,
};
use crate::{
    composition::{
        recipe::{capture_content, content_properties, read_content, SupplyContent},
        CompositionSource,
    },
    operation::{self, OperationOptions},
    output::{ItemSelector, PageSnapshot, Pages},
    Result, Text,
};

pub(super) const OTHER_ROOTS: &[&str] = &[
    "plot",
    "canvas",
    "faceted",
    "theme",
    "base",
    "composition",
    "placements",
];
const PAGE_FIELDS: &[&str] = &["plot", "canvas", "faceted", "native", "frozen"];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let mut properties = content_properties(ctx);
    properties
        .retain(|(key, _)| PAGE_FIELDS.contains(key) || matches!(*key, "use" | "binding_map"));
    properties.push(("name", json!({"type":"string","minLength":1})));
    let mut choices = PAGE_FIELDS.to_vec();
    choices.push("use");
    let item = grammar::with(
        grammar::with(
            grammar::object(properties, &[]),
            grammar::exclusive(&choices),
        ),
        json!({"dependentRequired":{"binding_map":["use"]}}),
    );
    let bookmark = grammar::object(
        [
            ("page", ctx.reference::<usize>()),
            ("title", Text::recipe_content_schema(ctx)),
        ],
        &["page", "title"],
    );
    grammar::object(
        [
            ("items", json!({"type":"array","minItems":1,"items":item})),
            ("bookmarks", grammar::array(bookmark)),
        ],
        &["items"],
    )
}

struct Page {
    path: String,
    name: Option<String>,
    source: SupplyContent,
    inputs: Inputs,
}

impl Page {
    fn build(self, resolver: &mut Resolver<'_>) -> Result<PageSnapshot> {
        operation::check()?;
        resolver
            .with_nested_layer(|r| self.source.build(r))
            .and_then(|source| PageSnapshot::new(self.name, source))
            .map_err(|e| at_owner(e, &self.path))
    }
}

struct Bookmark {
    page: usize,
    title: Text,
    formulas: Formulas,
}

pub(super) struct Blueprint {
    items: Vec<Page>,
    bookmarks: Vec<Bookmark>,
    bookmark_inputs: Inputs,
}

impl Blueprint {
    pub(super) fn read(item: &Item, fallback: Option<&str>) -> Result<Self> {
        let fields = table(item, &["items", "bookmarks"])?;
        let list = fields
            .get("items")
            .ok_or_else(|| invalid("pages.items is required"))?;
        let mut items = Vec::new();
        let mut names = HashSet::new();
        for (index, item) in array_items(list)?.enumerate() {
            operation::check()?;
            let path = format!("pages.items[{index}]");
            let fields =
                super::codec::table_checked(item, |s| s == "name" || PAGE_FIELDS.contains(&s))
                    .map_err(|e| at_owner(e, &path))?;
            let name = super::codec::optional_at::<String>(fields, &path, "name")?;
            if let Some(name) = &name {
                if name.is_empty() || !names.insert(name.clone()) {
                    return Err(invalid(format!(
                        "{path}.name: empty or duplicate page name {name:?}"
                    )));
                }
            }
            let mut inputs = Inputs::default();
            let source = read_content(fields, &path, fallback, &mut inputs)
                .map_err(|e| at_owner(e, &path))?;
            items.push(Page {
                path,
                name,
                source,
                inputs,
            });
        }
        if items.is_empty() {
            return Err(invalid("pages.items requires at least one page"));
        }
        let mut bookmarks = Vec::new();
        let mut bookmark_inputs = Inputs::default();
        if let Some(list) = fields.get("bookmarks") {
            for (index, item) in array_items(list)?.enumerate() {
                operation::check()?;
                let path = format!("pages.bookmarks[{index}]");
                let fields = table(item, &["page", "title"]).map_err(|e| at_owner(e, &path))?;
                let page = field::<usize>(fields, "page", None).map_err(|e| at_owner(e, &path))?;
                if page >= items.len() {
                    return Err(invalid(format!(
                        "{path}.page: index {page} outside 0..{}",
                        items.len()
                    )));
                }
                let scope = ReadScope::begin();
                let title = field::<Text>(fields, "title", None)
                    .map_err(|e| at_owner(e, &path))?
                    .require_recipe_content(&format!("{path}.title"))?;
                let formulas = scope.finish(item, &path, &mut bookmark_inputs.bindings)?;
                bookmarks.push(Bookmark {
                    page,
                    title,
                    formulas,
                });
            }
        }
        Ok(Self {
            items,
            bookmarks,
            bookmark_inputs,
        })
    }

    pub(super) fn inputs(&self) -> impl Iterator<Item = &Inputs> {
        self.items
            .iter()
            .map(|item| &item.inputs)
            .chain([&self.bookmark_inputs])
    }

    pub(super) fn take_bindings(&mut self, bindings: &mut Vec<super::BindingRequirement>) {
        for page in &mut self.items {
            bindings.append(&mut page.inputs.bindings);
        }
        bindings.append(&mut self.bookmark_inputs.bindings);
    }

    // Only narrow the graph after validating every declaration and edge.
    pub(super) fn select_layout(&mut self, selector: &ItemSelector) -> Result<()> {
        let index = selector.page_index(self.items.iter().map(|p| p.name.as_deref()))?;
        let page = self.items.swap_remove(index);
        if !page.source.permits_native_layout() {
            return Err(invalid(format!(
                "{}: a frozen page has no editable layout",
                page.path
            )));
        }
        self.items = vec![page];
        self.bookmarks.clear();
        self.bookmark_inputs = Inputs::default();
        Ok(())
    }

    pub(super) fn build_layout(mut self, resolver: &mut Resolver<'_>) -> Result<CompositionSource> {
        let page = self.items.pop().expect("selected one native page");
        Ok(std::sync::Arc::unwrap_or_clone(
            page.build(resolver)?.source,
        ))
    }

    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<Pages> {
        let snapshots = self
            .items
            .into_iter()
            .map(|page| page.build(resolver))
            .collect::<Result<Vec<_>>>()?;
        let mut pages = Pages::from_snapshots(snapshots)?;
        for (index, mark) in self.bookmarks.into_iter().enumerate() {
            operation::check()?;
            mark.formulas.resolve(resolver)?;
            pages = pages
                .bookmark(mark.page, mark.title)
                .map_err(|e| e.with_prefix(&format!("pages.bookmarks[{index}].title")))?;
        }
        Ok(pages)
    }
}

impl Recipe {
    /// Whether this document declares one ordered page collection.
    pub fn is_pages_document(&self) -> bool {
        self.document.contains_key("pages")
    }

    pub(super) fn pages_inner(&self, bindings: &Bindings<'_>) -> Result<Pages> {
        self.evaluate(bindings, Request::Pages)?
            .pages
            .ok_or_else(|| invalid("expected a pages document"))
    }

    pub(crate) fn page_layout_source(
        &self,
        bindings: &Bindings<'_>,
        selector: &ItemSelector,
    ) -> Result<CompositionSource> {
        self.evaluate(bindings, Request::PageLayout(selector))?
            .base
            .ok_or_else(|| invalid("expected a pages document"))
    }
}

impl Pages {
    /// Capture all page declarations and bookmark titles without rendering.
    pub fn get_recipe(&self) -> Result<Recipe> {
        self.get_recipe_with_operation(&OperationOptions::default())
    }

    /// Capture the page collection under one cancellation scope.
    pub fn get_recipe_with_operation(&self, options: &OperationOptions) -> Result<Recipe> {
        operation::run(options, || self.capture_declaration())
    }

    /// Atomically write the captured declaration and return that same recipe.
    pub fn recipe(&self, path: impl AsRef<Path>) -> Result<Recipe> {
        self.recipe_with_operation(path, &OperationOptions::default())
    }

    /// Capture and write the collection under one cancellation scope.
    pub fn recipe_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        operation::run(options, || {
            let recipe = self.capture_declaration()?;
            recipe.write_document(path.as_ref())?;
            Ok(recipe)
        })
    }

    fn capture_declaration(&self) -> Result<Recipe> {
        let mut context = Capture::new();
        let mut fields = InlineTable::new();
        let mut items = Array::new();
        for (index, page) in self.pages.iter().enumerate() {
            operation::check()?;
            let mut item = InlineTable::new();
            if let Some(name) = &page.name {
                item.insert("name", name.encode());
            }
            let path = format!("pages.items[{index}]");
            let prefix = page.name.clone().unwrap_or_else(|| format!("page_{index}"));
            context
                .owner(&prefix, |ctx| {
                    ctx.with_nested_plot(|ctx| capture_content(&page.source, &mut item, ctx, &path))
                })
                .map_err(|e| at_owner(e, &path))?;
            items.push(item);
        }
        fields.insert("items", items.into());
        if !self.bookmarks().is_empty() {
            let mut bookmarks = Array::new();
            for (index, mark) in self.bookmarks().iter().enumerate() {
                operation::check()?;
                let path = format!("pages.bookmarks[{index}].title");
                mark.title().validate_recipe_text(&path)?;
                let title = context
                    .owner(&format!("bookmark_{index}"), |ctx| {
                        boxes::capture(ctx, |_, writer| mark.title().try_encode(writer))
                    })
                    .map_err(|e| at_owner(e, &path))?;
                let mut item = InlineTable::new();
                item.insert("page", mark.page().encode());
                item.insert("title", title);
                bookmarks.push(item);
            }
            fields.insert("bookmarks", bookmarks.into());
        }
        Recipe::from_capture("pages", Value::from(fields), context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scene::SCENE_CONSTRUCTION_CALLS, Plot};

    #[test]
    fn page_layout_resolves_only_the_selected_native_dependency_closure() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("pages.toml");
        let declaration = r#"
recipe_version="0.6.0"
[bindings]
absent={path="${UNDEFINED_LICHTUNG_PAGE_DIR}/data.csv"}
fixed={}
formula={}
model={}
[sources.caption]
native={binding="model"}
[definitions.sheet.plot]
kind="drawing"
input.blank={}
primary_present=false
size={width=480,height=320}
[pages]
items=[
  {name="1",use="sheet"},
  {name="missing",plot={kind="line",input={xy={binding="absent",x="day",y={key={}}}}}},
  {name="sealed",frozen={binding="fixed"}},
  {name="graph",plot={kind="drawing",input={blank={}},primary_present=false,added_layers=[{slot=0,elements=[{kind="path",transform="figure_px",path={text_outline={source="caption",target="title",space="local"}}}]}]}},
]
[[pages.bookmarks]]
page=1
title={runs=[{formula={binding="formula"},alt="asset"}]}
"#;
        std::fs::write(&file, declaration)?;
        let recipe = Recipe::read(&file)?;
        assert_eq!(recipe.warnings().len(), 1);
        assert!(recipe.check().is_err());
        assert!(recipe.build_document().is_err());
        let empty = Bindings::new();
        SCENE_CONSTRUCTION_CALLS.set(0);
        let layout = |selector: ItemSelector| {
            operation::run(&OperationOptions::default(), || {
                recipe
                    .page_layout_source(&empty, &selector)?
                    .recipe_layout_report()
            })
        };
        assert_eq!(
            layout("1".into())?.viewport().width().to_bits(),
            480f64.to_bits()
        );
        assert_eq!(layout("1".into())?, layout(0usize.into())?);
        assert!(layout(1usize.into())
            .unwrap_err()
            .to_string()
            .contains("original key"));
        assert!(layout("sealed".into())
            .unwrap_err()
            .to_string()
            .contains("frozen"));
        assert!(layout(4usize.into()).is_err());
        assert!(layout("unknown".into()).is_err());
        assert_eq!(SCENE_CONSTRUCTION_CALLS.get(), 0);
        let model = Plot::drawing().title("A");
        let inputs = Bindings::new().bind("model", &model)?;
        operation::run(&OperationOptions::default(), || {
            recipe
                .page_layout_source(&inputs, &"graph".into())?
                .recipe_layout_report()
        })?;
        assert_eq!(SCENE_CONSTRUCTION_CALLS.get(), 1);
        std::fs::write(
            &file,
            declaration.replace("source=\"caption\"", "source=\"undeclared\""),
        )?;
        let error = Recipe::read(file).unwrap_err().to_string();
        assert!(
            error.contains("pages.items[3]") && error.contains("undeclared"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn capture_and_build_do_not_prepare_pages_or_invent_frozen_inputs() -> Result<()> {
        let a = Plot::drawing().size(128, 96);
        let out = a.render()?;
        let before = SCENE_CONSTRUCTION_CALLS.get();
        let pages = Pages::new(&[&a, &out, &a])?.bookmark(1, "fixed")?;
        let recipe = pages.get_recipe()?;
        let name = recipe.bindings()[0].name();
        assert!(recipe.build_document_with([(name, &a)]).is_err());
        let super::super::RecipeDocument::Pages(copy) =
            recipe.build_document_with([(name, &out)])?
        else {
            panic!()
        };
        assert_eq!(SCENE_CONSTRUCTION_CALLS.get(), before);
        let outputs = copy.render()?;
        assert!(std::ptr::eq(out.scene(), outputs[1].scene()));
        assert_eq!(SCENE_CONSTRUCTION_CALLS.get(), before + 2);
        Ok(())
    }
}
