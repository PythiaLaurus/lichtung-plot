//! Publication occurrences and their independent dependency closures.
use std::{collections::HashSet, path::Path, time::Duration};

use serde_json::json;
use toml_edit::{Array, InlineTable, Item, Value};

use super::{
    boxes::{self, Formulas, ReadScope},
    capture::Capture,
    codec::{array_items, at_owner, choice, field, invalid, table, Codec, Encode, TryEncode},
    declaration::Inputs,
    graph::Request,
    resolve::Resolver,
    schema::{self as grammar, Schema},
    Bindings, Recipe, RecipeDocument,
};
use crate::{
    animation::{FrameDomains, FrameItem, FrameLayout, Frames, Transition},
    composition::recipe::{capture_content, content_properties, read_content, SupplyContent},
    operation::{self, OperationOptions},
    output::{ItemSelector, PageSnapshot, PageSource, Pages},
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
const SOURCE_FIELDS: &[&str] = &["plot", "canvas", "faceted", "native", "frozen"];

fn items_schema(ctx: &mut Schema, timed: bool) -> serde_json::Value {
    let mut properties = content_properties(ctx);
    properties
        .retain(|(key, _)| SOURCE_FIELDS.contains(key) || matches!(*key, "use" | "binding_map"));
    properties.push(("name", json!({"type":"string","minLength":1})));
    if timed {
        properties.push(("duration", ctx.reference::<Duration>()));
    }
    let mut choices = SOURCE_FIELDS.to_vec();
    choices.push("use");
    let item = grammar::with(
        grammar::with(
            grammar::object(properties, if timed { &["duration"] } else { &[] }),
            grammar::exclusive(&choices),
        ),
        json!({"dependentRequired":{"binding_map":["use"]}}),
    );
    json!({"type":"array","minItems":1,"items":item})
}

pub(super) fn frames_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::object(
        [
            ("items", items_schema(ctx, true)),
            ("domains", ctx.reference::<FrameDomains>()),
            ("layout", ctx.reference::<FrameLayout>()),
            (
                "transition",
                grammar::one_of([
                    grammar::literal("cut"),
                    grammar::object(
                        [(
                            "linear",
                            json!({"type":"integer","minimum":1,"maximum":u16::MAX}),
                        )],
                        &["linear"],
                    ),
                ]),
            ),
        ],
        &["items"],
    )
}

pub(super) fn pages_schema(ctx: &mut Schema) -> serde_json::Value {
    let bookmark = grammar::object(
        [
            ("page", ctx.reference::<usize>()),
            ("title", Text::recipe_content_schema(ctx)),
        ],
        &["page", "title"],
    );
    grammar::object(
        [
            ("items", items_schema(ctx, false)),
            ("bookmarks", grammar::array(bookmark)),
        ],
        &["items"],
    )
}

struct Occurrence {
    path: String,
    name: Option<String>,
    source: SupplyContent,
    inputs: Inputs,
}

impl Occurrence {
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

choice!(FrameDomains {Shared=>"shared",PerFrame=>"per_frame"});
choice!(FrameLayout {Fixed=>"fixed",PerFrame=>"per_frame"});

struct Timing {
    selected: Option<usize>,
    durations: Vec<Duration>,
    domains: FrameDomains,
    layout: FrameLayout,
    transition: Transition,
}

pub(super) struct Blueprint {
    timing: Option<Timing>,
    items: Vec<Occurrence>,
    bookmarks: Vec<Bookmark>,
    bookmark_inputs: Inputs,
}

fn read_transition(item: Option<&Item>) -> Result<Transition> {
    let transition = match item {
        None => Transition::Cut,
        Some(v) if v.as_str() == Some("cut") => Transition::Cut,
        Some(v) => Transition::Linear {
            steps: u16::try_from(field::<u32>(table(v, &["linear"])?, "linear", None)?)
                .map_err(|_| invalid("frames.transition.linear exceeds 65535 steps"))?,
        },
    };
    transition.parts()?;
    Ok(transition)
}

impl Blueprint {
    pub(super) fn read(root: &str, item: &Item, fallback: Option<&str>) -> Result<Self> {
        let timed = root == "frames";
        let fields = table(
            item,
            if timed {
                &["items", "domains", "layout", "transition"]
            } else {
                &["items", "bookmarks"]
            },
        )?;
        let mut timing = if timed {
            let transition = read_transition(fields.get("transition"))?;
            Some(Timing {
                transition,
                selected: None,
                durations: Vec::new(),
                domains: field(fields, "domains", Some(FrameDomains::default()))?,
                layout: field(fields, "layout", Some(FrameLayout::default()))?,
            })
        } else {
            None
        };
        let list = fields
            .get("items")
            .ok_or_else(|| invalid(format!("{root}.items is required")))?;
        let mut items = Vec::new();
        let mut names = HashSet::new();
        for (index, item) in array_items(list)?.enumerate() {
            operation::check()?;
            let path = format!("{root}.items[{index}]");
            let fields = super::codec::table_checked(item, |s| {
                s == "name" || (timed && s == "duration") || SOURCE_FIELDS.contains(&s)
            })
            .map_err(|e| at_owner(e, &path))?;
            if let Some(timing) = &mut timing {
                timing.durations.push(
                    field::<Duration>(fields, "duration", None).map_err(|e| at_owner(e, &path))?,
                );
            }
            let name = super::codec::optional_at::<String>(fields, &path, "name")?;
            if let Some(name) = &name {
                if name.is_empty()
                    || (timed && name.trim().is_empty())
                    || !names.insert(name.clone())
                {
                    return Err(invalid(format!(
                        "{path}.name: empty or duplicate occurrence name {name:?}"
                    )));
                }
            }
            let mut inputs = Inputs::default();
            let source = read_content(fields, &path, fallback, &mut inputs)
                .map_err(|e| at_owner(e, &path))?;
            items.push(Occurrence {
                path,
                name,
                source,
                inputs,
            });
        }
        if items.is_empty() {
            return Err(invalid(format!(
                "{root}.items requires at least one occurrence"
            )));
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
            timing,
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
        let index = selector.item_index(
            self.items.iter().map(|p| p.name.as_deref()),
            if self.timing.is_some() {
                "frame"
            } else {
                "page"
            },
        )?;
        let page = &self.items[index];
        if !page.source.permits_native_layout() {
            return Err(invalid(format!(
                "{}: a frozen occurrence has no editable layout",
                page.path
            )));
        }
        self.bookmarks.clear();
        self.bookmark_inputs = Inputs::default();
        if let Some(timing) = &mut self.timing {
            if timing.domains == FrameDomains::Shared
                || timing.layout == FrameLayout::Fixed
                || timing.transition != Transition::Cut
            {
                if self.items.iter().any(|f| !f.source.permits_native_layout()) {
                    return Err(invalid(
                        "mixed configured and frozen frames require per-frame domains and layout",
                    ));
                }
                timing.selected = Some(index);
                return Ok(());
            }
        }
        self.timing = None;
        let page = self.items.swap_remove(index);
        self.items = vec![page];
        Ok(())
    }
    pub(super) fn build_layout(
        mut self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::layout::LayoutReport> {
        if let Some(index) = self.timing.as_ref().and_then(|t| t.selected) {
            let RecipeDocument::Frames(frames) = self.build(resolver)? else {
                unreachable!("timed occurrence")
            };
            let stride = frames.get_transition().parts()? as usize;
            let rendered = frames.freeze()?;
            return rendered[index * stride].output().layout_report().cloned();
        }
        self.items
            .pop()
            .expect("selected one native occurrence")
            .build(resolver)?
            .source
            .recipe_layout_report()
    }
    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<RecipeDocument> {
        let snapshots = self
            .items
            .into_iter()
            .map(|page| page.build(resolver))
            .collect::<Result<Vec<_>>>()?;
        if let Some(timing) = self.timing {
            let mut frames = Frames::new()
                .domains(timing.domains)
                .layout(timing.layout)
                .transition(timing.transition);
            for (snapshot, duration) in snapshots.into_iter().zip(timing.durations) {
                let item = FrameItem::from_figure(&snapshot, duration)?;
                frames.append(snapshot.name, item)?;
            }
            return Ok(RecipeDocument::Frames(frames));
        }
        let mut pages = Pages::from_snapshots(snapshots)?;
        for (index, mark) in self.bookmarks.into_iter().enumerate() {
            operation::check()?;
            mark.formulas.resolve(resolver)?;
            pages = pages
                .bookmark(mark.page, mark.title)
                .map_err(|e| e.with_prefix(&format!("pages.bookmarks[{index}].title")))?;
        }
        Ok(RecipeDocument::Pages(pages))
    }
}

impl Recipe {
    /// Whether this document declares one ordered page collection.
    pub fn is_pages_document(&self) -> bool {
        self.document.contains_key("pages")
    }

    /// Whether this recipe declares a finite frame sequence.
    pub fn is_frames_document(&self) -> bool {
        self.document.contains_key("frames")
    }

    pub(super) fn collection_inner(&self, bindings: &Bindings<'_>) -> Result<RecipeDocument> {
        self.evaluate(bindings, Request::Collection)?
            .collection
            .ok_or_else(|| invalid("expected an ordered collection"))
    }

    pub(super) fn pages_inner(&self, bindings: &Bindings<'_>) -> Result<Pages> {
        match self.collection_inner(bindings)? {
            RecipeDocument::Pages(pages) => Ok(pages),
            _ => Err(invalid("expected a pages document")),
        }
    }

    pub(super) fn frames_inner(&self, bindings: &Bindings<'_>) -> Result<Frames> {
        match self.collection_inner(bindings)? {
            RecipeDocument::Frames(frames) => Ok(frames),
            _ => Err(invalid("expected a frames document")),
        }
    }

    pub(crate) fn item_layout_report(
        &self,
        bindings: &Bindings<'_>,
        selector: &ItemSelector,
    ) -> Result<crate::layout::LayoutReport> {
        self.evaluate(bindings, Request::ItemLayout(selector))?
            .selected_report
            .ok_or_else(|| invalid("expected a collection document"))
    }
}

impl RecipeDocument {
    pub(super) fn check_occurrences(&self) -> Result<()> {
        let check = |key: &str, i: usize, item: &PageSnapshot| {
            operation::check()?;
            item.source
                .check_recipe_science(None)
                .map_err(|e| e.with_prefix(&format!("{key}.items[{i}]")))
        };
        match self {
            Self::Pages(pages) => pages
                .snapshots()
                .iter()
                .enumerate()
                .try_for_each(|(i, p)| check("pages", i, p)),
            Self::Frames(frames) => {
                frames.check_transition()?;
                frames
                    .items
                    .iter()
                    .enumerate()
                    .try_for_each(|(i, f)| check("frames", i, &f.item.snapshot_page()?))
            }
            Self::Composition(_) => {
                unreachable!("a collection blueprint produces only pages or frames")
            }
        }
    }
}

macro_rules! capture_collection {
    ($ty:ty) => {
        impl $ty {
            /// Capture all occurrences and their settings without rendering.
            pub fn get_recipe(&self) -> Result<Recipe> {
                self.get_recipe_with_operation(&OperationOptions::default())
            }

            /// Capture the collection under one cancellation scope.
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
        }
    };
}
capture_collection!(Pages);
capture_collection!(Frames);

impl Pages {
    fn capture_declaration(&self) -> Result<Recipe> {
        let mut context = Capture::new();
        let mut fields = InlineTable::new();
        let mut items = Array::new();
        for (index, page) in self.pages.iter().enumerate() {
            items.push(capture_item(
                &mut context,
                "pages",
                "page",
                index,
                page,
                None,
            )?);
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

impl PageSource for FrameItem {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        match self {
            Self::Configured(frame) => frame.snapshot_page(),
            Self::Output(frame) => frame.output().snapshot_page(),
        }
    }
}

fn capture_item(
    context: &mut Capture,
    root: &str,
    prefix: &str,
    index: usize,
    page: &PageSnapshot,
    duration: Option<Duration>,
) -> Result<InlineTable> {
    operation::check()?;
    let mut item = InlineTable::new();
    if let Some(name) = &page.name {
        item.insert("name", name.encode());
    }
    if let Some(duration) = duration {
        item.insert("duration", duration.encode());
    }
    let path = format!("{root}.items[{index}]");
    let prefix = page
        .name
        .clone()
        .unwrap_or_else(|| format!("{prefix}_{index}"));
    context
        .owner(&prefix, |ctx| {
            ctx.with_nested_plot(|ctx| capture_content(&page.source, &mut item, ctx, &path))
        })
        .map_err(|e| at_owner(e, &path))?;
    Ok(item)
}

impl Frames {
    fn capture_declaration(&self) -> Result<Recipe> {
        let mut context = Capture::new();
        let mut fields = InlineTable::new();
        fields.insert("domains", self.domains.encode());
        fields.insert("layout", self.layout.encode());
        self.transition.parts()?;
        let transition = match self.transition {
            Transition::Cut => "cut".into(),
            Transition::Linear { steps } => {
                let mut value = InlineTable::new();
                value.insert("linear", u32::from(steps).encode());
                value.into()
            }
        };
        fields.insert("transition", transition);
        let mut items = Array::new();
        for (index, entry) in self.items.iter().enumerate() {
            let mut page = entry.item.snapshot_page()?;
            page.name.clone_from(&entry.name);
            items.push(capture_item(
                &mut context,
                "frames",
                "frame",
                index,
                &page,
                Some(entry.item.duration()),
            )?);
        }
        fields.insert("items", items.into());
        Recipe::from_capture("frames", Value::from(fields), context)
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
recipe_version="0.7.0"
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
                recipe.item_layout_report(&empty, &selector)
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
            recipe.item_layout_report(&inputs, &"graph".into())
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
