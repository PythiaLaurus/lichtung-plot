//! A scene edge is declared by its actual consumer. Validate all edges before
//! opening inputs, then adopt just the closure requested by this operation.
use std::collections::HashMap;

use toml_edit::TableLike;

use crate::{
    composition::{
        recipe::{
            build_plan, freeze_composition_source, BaseBlueprint, SourceNodeBlueprint,
            StepBlueprint,
        },
        CompositionPlan, CompositionSource, Placement,
    },
    operation,
    output::ItemSelector,
    Result,
};

use super::{
    codec::invalid,
    declaration::{Inputs, SourceLink},
    document::FigureBlueprint,
    occurrences::Blueprint as CollectionBlueprint,
    resolve::{Registry, Resolver},
    BindingRequirement, Bindings, Recipe, RecipeDocument, RecipeFigure,
};

enum Producer {
    Root(Box<FigureBlueprint>),
    Source(SourceNodeBlueprint),
}

struct Node {
    name: String,
    producer: Producer,
    inputs: Inputs,
}

#[derive(Default)]
pub(super) struct SourceGraphBlueprint {
    nodes: Vec<Node>,
    names: HashMap<String, usize>,
    root: Option<usize>,
    base: Option<usize>,
    steps: Vec<StepBlueprint>,
    step_inputs: Inputs,
    collection: Option<CollectionBlueprint>,
    order: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Request<'a> {
    Collection,
    ItemLayout(&'a ItemSelector),
    Native,
    Layout,
    Composition,
    Placements,
    Check,
}

#[derive(Default)]
pub(super) struct Built {
    pub(super) collection: Option<RecipeDocument>,
    pub(super) selected_report: Option<crate::layout::LayoutReport>,
    pub(super) figure: Option<RecipeFigure>,
    pub(super) base: Option<CompositionSource>,
    pub(super) plan: Option<CompositionPlan>,
    pub(super) placements: Vec<Placement>,
}

impl Recipe {
    pub(super) fn evaluate(&self, bindings: &Bindings<'_>, request: Request<'_>) -> Result<Built> {
        let registry = Registry::read(self.document.get("bindings"))?;
        let document = self.expanded_document(&registry)?;
        let graph = SourceGraphBlueprint::read(document.as_table(), registry.default.as_deref())?;
        let mut resolver = Resolver::new(&registry, bindings, &self.base)?;
        graph.evaluate(request, &mut resolver)
    }
}

impl SourceGraphBlueprint {
    pub(super) fn read(fields: &dyn TableLike, fallback: Option<&str>) -> Result<Self> {
        let mut graph = Self::default();
        let mut inputs = Inputs::default();
        if let Some(root) = FigureBlueprint::read(fields, fallback, &mut inputs)? {
            graph.root = Some(graph.nodes.len());
            graph.nodes.push(Node {
                name: String::new(),
                producer: Producer::Root(Box::new(root)),
                inputs,
            });
        }
        if let Some(item) = fields.get("sources") {
            let sources = item.as_table_like().ok_or_else(|| {
                invalid("sources must be a table mapping source names to declarations")
            })?;
            for (name, item) in sources.iter() {
                operation::check()?;
                if name.is_empty() {
                    return Err(invalid("sources keys must be nonempty"));
                }
                if name == "base" {
                    return Err(invalid(
                        "sources key \"base\" is reserved for the composition base",
                    ));
                }
                let path = format!("sources.{}", toml_edit::Key::new(name));
                let mut inputs = Inputs::default();
                let source = SourceNodeBlueprint::read(item, &path, fallback, &mut inputs)?;
                graph.names.insert(name.to_owned(), graph.nodes.len());
                graph.nodes.push(Node {
                    name: name.to_owned(),
                    producer: Producer::Source(source),
                    inputs,
                });
            }
        }
        let mut inputs = Inputs::default();
        if let Some(base) =
            BaseBlueprint::read(fields, graph.root.is_some(), fallback, &mut inputs)?
        {
            // native=true is an alias, not a second build of the same figure.
            let index = match base {
                BaseBlueprint::NativeRoot => {
                    let index = graph.root.expect("validated native base");
                    graph.nodes[index].name = "base".into();
                    index
                }
                BaseBlueprint::Content(source) => {
                    let index = graph.nodes.len();
                    graph.nodes.push(Node {
                        name: "base".into(),
                        producer: Producer::Source(SourceNodeBlueprint::Content(source)),
                        inputs,
                    });
                    index
                }
            };
            graph.names.insert("base".into(), index);
            graph.base = Some(index);
        }
        graph.steps = StepBlueprint::read(fields, fallback, &mut graph.step_inputs)?;
        for key in ["pages", "frames"] {
            if let Some(items) = fields.get(key) {
                graph.collection = Some(
                    CollectionBlueprint::read(key, items, fallback)
                        .map_err(|e| super::codec::at_owner(e, key))?,
                );
            }
        }
        graph.order = graph.validate()?;
        Ok(graph)
    }

    pub(super) fn requirements(self) -> Vec<BindingRequirement> {
        let mut bindings = self
            .nodes
            .into_iter()
            .flat_map(|node| node.inputs.bindings)
            .chain(self.step_inputs.bindings)
            .collect();
        if let Some(mut collection) = self.collection {
            collection.take_bindings(&mut bindings);
        }
        bindings
    }

    fn target(&self, link: &SourceLink) -> Result<usize> {
        let index = self
            .names
            .get(&link.name)
            .copied()
            .ok_or_else(|| link.missing())?;
        // A referenced predecessor is frozen and replaces the plan's base.
        // That would lose the editable Faceted declaration and its keyed picks.
        if matches!(&self.nodes[index].producer, Producer::Root(root)
            if matches!(root.as_ref(), FigureBlueprint::Faceted(_)))
        {
            return Err(link.context(invalid(
                "a Faceted base cannot supply a frozen recipe scene",
            )));
        }
        if let Producer::Source(SourceNodeBlueprint::Content(content)) = &self.nodes[index].producer
        {
            if content.is_flat_asset() {
                return Err(link.context(invalid("a flat image cannot supply a frozen scene")));
            }
        }
        Ok(index)
    }

    // Keep the actual incoming field at each hop, including hops through
    // composite placements and Canvas panels. Depth is document-controlled.
    fn validate(&self) -> Result<Vec<usize>> {
        let mut order = Vec::new();
        let mut complete = vec![false; self.nodes.len()];
        let mut active = vec![None; self.nodes.len()];
        for start in 0..self.nodes.len() {
            if complete[start] {
                continue;
            }
            let mut stack = vec![(start, 0)];
            active[start] = Some(0);
            while let Some(&(index, next)) = stack.last() {
                operation::check()?;
                let Some(link) = self.nodes[index].inputs.sources.get(next) else {
                    stack.pop();
                    active[index] = None;
                    complete[index] = true;
                    order.push(index);
                    continue;
                };
                let target = self.target(link)?;
                stack.last_mut().expect("active node").1 += 1;
                if let Some(first) = active[target] {
                    let mut cycle = Vec::new();
                    let mut sites = Vec::new();
                    for &(i, edge) in &stack[first..] {
                        let node = &self.nodes[i];
                        cycle.push(node.name.as_str());
                        sites.push(node.inputs.sources[edge - 1].role.as_str());
                    }
                    cycle.push(link.name.as_str());
                    return Err(invalid(format!(
                        "source dependency cycle detected: {} ({})",
                        cycle.join(" -> "),
                        sites.join(" -> ")
                    )));
                }
                if !complete[target] {
                    active[target] = Some(stack.len());
                    stack.push((target, 0));
                }
            }
        }
        for inputs in self
            .collection
            .iter()
            .flat_map(CollectionBlueprint::inputs)
            .chain([&self.step_inputs])
        {
            for link in &inputs.sources {
                self.target(link)?;
            }
        }
        Ok(order)
    }

    fn selection(&self, request: Request<'_>) -> Result<Vec<bool>> {
        let mut selected = vec![false; self.nodes.len()];
        let start = match request {
            Request::Collection | Request::ItemLayout(_) => None,
            Request::Native => self.root,
            Request::Layout => {
                let index = self
                    .base
                    .or(self.root)
                    .ok_or_else(|| invalid("layout action requires an editable native base"))?;
                if let Producer::Source(SourceNodeBlueprint::Content(source)) =
                    &self.nodes[index].producer
                {
                    if !source.permits_native_layout() {
                        return Err(invalid("layout action requires an editable native base"));
                    }
                }
                Some(index)
            }
            Request::Composition => Some(
                self.base
                    .ok_or_else(|| invalid("recipe has no declared composition base"))?,
            ),
            Request::Placements => {
                if self.steps.len() != 1 {
                    return Err(invalid(
                        "a chained composition has separate placement steps; use composition()",
                    ));
                }
                None
            }
            Request::Check => {
                if let Some(base) = self.base {
                    selected[base] = true;
                }
                self.root
            }
        };
        if let Some(i) = start {
            selected[i] = true;
        }
        Ok(selected)
    }

    fn evaluate(mut self, request: Request<'_>, resolver: &mut Resolver<'_>) -> Result<Built> {
        let steps = matches!(
            request,
            Request::Composition | Request::Placements | Request::Check
        );
        let mut selected = self.selection(request)?;
        let mut collection = self.collection.take();
        if let (Some(collection), Request::ItemLayout(selector)) = (&mut collection, request) {
            collection.select_layout(selector)?;
        }
        // A selected base need only be frozen when a consumer reads its scene.
        let mut consumers = vec![None; self.nodes.len()];
        for inputs in collection
            .iter()
            .flat_map(CollectionBlueprint::inputs)
            .chain(steps.then_some(&self.step_inputs))
        {
            for link in &inputs.sources {
                let i = self.target(link)?;
                selected[i] = true;
                consumers[i] = Some(link.clone());
            }
        }
        for &i in self.order.iter().rev() {
            if selected[i] {
                for link in &self.nodes[i].inputs.sources {
                    let j = self.target(link)?;
                    selected[j] = true;
                    consumers[j] = Some(link.clone());
                }
            }
        }
        let mut bindings = Vec::new();
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if selected[i] {
                bindings.append(&mut node.inputs.bindings);
            }
        }
        if steps {
            bindings.append(&mut self.step_inputs.bindings);
        }
        if let Some(collection) = &mut collection {
            collection.take_bindings(&mut bindings);
        }
        resolver.reserve_tokens(&bindings)?;

        let mut built = Built::default();
        let mut nodes: Vec<_> = self.nodes.into_iter().map(Some).collect();
        for i in self.order {
            if !selected[i] {
                continue;
            }
            operation::check()?;
            let node = nodes[i].take().expect("one build per node");
            let context = |error: crate::Error| match &consumers[i] {
                Some(link) => link.context(error),
                None if node.name.is_empty() => error,
                None => error.with_prefix(&node.name),
            };
            let source = match node.producer {
                Producer::Root(figure) => {
                    let figure = figure.build(resolver).map_err(context)?;
                    if Some(i) != self.base || request == Request::Native {
                        built.figure = Some(figure);
                        continue;
                    }
                    CompositionSource::try_from(&figure)?
                }
                Producer::Source(source) => source.build(resolver).map_err(context)?,
            };
            if consumers[i].is_some() {
                let output = freeze_composition_source(source).map_err(context)?;
                if Some(i) == self.base {
                    built.base = Some(output.clone().into());
                }
                resolver.freeze(node.name, output);
            } else {
                built.base = Some(source);
            }
        }
        if let Some(collection) = collection {
            if matches!(request, Request::ItemLayout(_)) {
                built.selected_report = Some(collection.build_layout(resolver)?);
            } else {
                built.collection = Some(collection.build(resolver)?);
            }
        }
        if steps {
            if let Some(base) = built.base.take().filter(|_| request != Request::Placements) {
                built.plan = Some(build_plan(base, self.steps, resolver)?);
            } else {
                for step in self.steps {
                    built.placements.extend(step.placements(resolver)?);
                }
            }
        }
        Ok(built)
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn text_outlines_and_drawn_share_the_current_native_output() -> crate::Result<()> {
        use crate::{
            coordinates::DataClip,
            elements::ElementQuery,
            recipe::{Recipe, RecipeDocument, RecipeFigure},
            scene::SCENE_CONSTRUCTION_CALLS,
            text::OutlineSpace,
            NumericValues, Plot, Text, TextTarget,
        };
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("outline.toml");
        std::fs::write(
            &file,
            r#"recipe_version="0.6.0"
[bindings.model]
[sources.formula]
native={binding="model"}
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
name="ink"
elements=[{kind="path",transform="figure_px",path={text_outline={source="formula",target="title",space="local"}},clip={kind="path",path={text_outline={source="formula",target="caption"}}}}]
[base]
native=true
[[composition.steps]]
placements=[{drawn={source="formula",selector={slot="primary",role="point"}},at=[0,0]}]
[[composition.steps]]
[[composition.steps.placements]]
at=[20,20]
[composition.steps.placements.plot]
kind="drawing"
input.blank={}
primary_present=false
[[composition.steps.placements.plot.added_layers]]
slot=0
elements=[{kind="path",transform="figure_px",path={text_outline={source="formula",target="title"}}}]
"#,
        )?;
        SCENE_CONSTRUCTION_CALLS.set(0);
        let mut recipe = Recipe::read(&file)?;
        recipe.rename_binding("model", "formula")?;
        recipe.write(&file)?;
        let recipe = Recipe::read(&file)?;
        assert_eq!(recipe.bindings().len(), 1);
        assert_eq!(recipe.bindings()[0].requirements().len(), 1);
        assert_eq!(SCENE_CONSTRUCTION_CALLS.get(), 0);
        let source = Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [3., 4.]),
        )
        .title(Text::math("a"))
        .caption("O");
        let page = source.render()?;
        let inputs = [("formula", &source)];
        SCENE_CONSTRUCTION_CALLS.set(0);
        recipe.check_with(inputs)?;
        assert_eq!(SCENE_CONSTRUCTION_CALLS.replace(0), 1);
        let RecipeDocument::Composition(plan) = recipe.build_document_with(inputs)? else {
            panic!("expected composition")
        };
        assert_eq!(SCENE_CONSTRUCTION_CALLS.get(), 1);
        plan.compose()?;

        let RecipeFigure::Drawing(first) = recipe.build_with(inputs)? else {
            panic!()
        };
        let changed = source.title(Text::math(r"\frac{a}{b}"));
        let RecipeFigure::Drawing(second) = recipe.build_with([("formula", &changed)])? else {
            panic!()
        };
        let fixed = first.get_recipe()?;
        assert!(fixed.bindings().is_empty());
        let RecipeFigure::Drawing(restored) = fixed.build()? else {
            panic!()
        };
        let next = changed.render()?;
        let title = |output: &crate::Output| {
            output.text_outline_with(TextTarget::title(), OutlineSpace::Local)
        };
        assert_ne!(title(&page)?, title(&next)?);
        for (drawing, output) in [(first, &page), (restored, &page), (second, &next)] {
            let leaf = drawing.element_ref(ElementQuery::children(&drawing.element_ref("ink")?))?;
            let snapshot = drawing.read_element(&leaf)?;
            let element = snapshot.get_element().unwrap();
            assert_eq!(element.get_path(), Some(&title(output)?));
            assert_eq!(
                element.get_clip(),
                Some(&DataClip::path(
                    output.text_outline(TextTarget::caption())?
                )?)
            );
        }
        Ok(())
    }
}
