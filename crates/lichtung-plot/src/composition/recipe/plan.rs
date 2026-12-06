//! Independent and mixed-document composition declarations.

use std::path::Path;

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    operation::{self, OperationOptions},
    recipe::{
        capture::Capture,
        codec::{array_items, field, invalid, table},
        declaration::BindingRequirement,
        resolve::Resolver,
        Recipe,
    },
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    capture_content, read_content, read_placement, SupplyContent, SupplyPlacement, CONTENT_FIELDS,
};
use crate::composition::{
    plan::PlanStep, ComposeOptions, CompositionPlan, CompositionSource, Placement,
};

pub(crate) enum BaseBlueprint {
    NativeRoot,
    Content(Box<SupplyContent>),
}

impl BaseBlueprint {
    pub(crate) fn read(
        fields: &dyn TableLike,
        native_root: bool,
        fallback: Option<&str>,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Option<Self>> {
        let Some(item) = fields.get("base") else {
            return Ok(None);
        };
        let source = table(item, CONTENT_FIELDS)?;
        if let Some(native) = source.get("native").and_then(Item::as_bool) {
            if !native || source.len() != 1 || !native_root {
                return Err(invalid(
                    "base.native=true requires the actual declared native Plot or Canvas root",
                ));
            }
            return Ok(Some(Self::NativeRoot));
        }
        read_content(source, "base", fallback, requirements, true)
            .map(Box::new)
            .map(Self::Content)
            .map(Some)
    }

    pub(crate) fn drawn_dependency(&self) -> Option<&str> {
        match self {
            Self::NativeRoot => None,
            Self::Content(source) => source.drawn_dependency(),
        }
    }

    pub(crate) fn build(
        self,
        root: Option<CompositionSource>,
        resolver: &mut Resolver<'_>,
    ) -> Result<CompositionSource> {
        match self {
            Self::NativeRoot => {
                root.ok_or_else(|| invalid("composition requires its declared native root"))
            }
            Self::Content(source) => source.build(resolver),
        }
    }

    pub(crate) fn build_with_drawn(
        self,
        root: Option<CompositionSource>,
        resolver: &mut Resolver<'_>,
        frozen: &std::collections::HashMap<String, crate::Output>,
    ) -> Result<CompositionSource> {
        match self {
            Self::NativeRoot => {
                root.ok_or_else(|| invalid("composition requires its declared native root"))
            }
            Self::Content(source) => source.build_with_drawn(resolver, frozen),
        }
    }
}

const STEP_FIELDS: &[grammar::Field] = &[
    grammar::optional::<bool>("expand_canvas"),
    grammar::custom("placements", true, |ctx| {
        grammar::array(super::placement_schema(ctx))
    }),
];
const COMPOSITION_FIELDS: &[grammar::Field] = &[
    grammar::optional::<bool>("expand_canvas"),
    grammar::custom(
        "steps",
        false,
        |ctx| serde_json::json!({"type":"array","minItems":1,"items":grammar::record(ctx,STEP_FIELDS)}),
    ),
];

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::record(ctx, COMPOSITION_FIELDS),
        grammar::at_most_one(&["expand_canvas", "steps"]),
    )
}

pub(crate) struct StepBlueprint {
    items: Vec<SupplyPlacement>,
    options: ComposeOptions,
}

impl StepBlueprint {
    fn read_items(
        item: Option<&Item>,
        path: &str,
        fallback: Option<&str>,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Vec<SupplyPlacement>> {
        item.map_or_else(
            || Ok(Vec::new()),
            |item| {
                array_items(item)?
                    .enumerate()
                    .map(|(index, item)| {
                        operation::check()?;
                        read_placement(item, &format!("{path}[{index}]"), fallback, requirements)
                    })
                    .collect()
            },
        )
    }

    pub(crate) fn read(
        fields: &dyn TableLike,
        fallback: Option<&str>,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Vec<Self>> {
        let configuration = fields
            .get("composition")
            .map(|item| grammar::record_fields(item, COMPOSITION_FIELDS))
            .transpose()?;
        let placements = fields.get("placements");
        let step_list = configuration.and_then(|fields| fields.get("steps"));
        if let Some(list) = step_list {
            if placements.is_some()
                || configuration.is_some_and(|fields| fields.contains_key("expand_canvas"))
            {
                return Err(invalid(
                    "composition.steps is mutually exclusive with a single placement step",
                ));
            }
            if !fields.contains_key("base") {
                return Err(invalid(
                    "chained composition requires an actual base declaration",
                ));
            }
            let steps = array_items(list)?
                .enumerate()
                .map(|(index, item)| {
                    let fields = grammar::record_fields(item, STEP_FIELDS)?;
                    let items = fields.get("placements").ok_or_else(|| {
                        invalid("composition step requires an ordered placement list")
                    })?;
                    Ok(Self {
                        items: Self::read_items(
                            Some(items),
                            &format!("composition.steps[{index}].placements"),
                            fallback,
                            requirements,
                        )?,
                        options: ComposeOptions {
                            expand_canvas: field(fields, "expand_canvas", Some(false))?,
                        },
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            if steps.is_empty() {
                return Err(invalid("composition requires at least one step"));
            }
            Ok(steps)
        } else if placements.is_some() || fields.contains_key("base") || configuration.is_some() {
            if configuration.is_some() && !fields.contains_key("base") {
                return Err(invalid(
                    "composition options require an actual base declaration",
                ));
            }
            Ok(vec![Self {
                items: Self::read_items(placements, "placements", fallback, requirements)?,
                options: ComposeOptions {
                    expand_canvas: configuration.map_or(Ok(false), |fields| {
                        field(fields, "expand_canvas", Some(false))
                    })?,
                },
            }])
        } else {
            Ok(Vec::new())
        }
    }

    pub(crate) fn placements(self, resolver: &mut Resolver<'_>) -> Result<Vec<Placement>> {
        self.placements_with_drawn(resolver, &std::collections::HashMap::new())
    }

    pub(crate) fn placements_with_drawn(
        self,
        resolver: &mut Resolver<'_>,
        frozen_sources: &std::collections::HashMap<String, crate::Output>,
    ) -> Result<Vec<Placement>> {
        self.items
            .into_iter()
            .map(|item| {
                operation::check()?;
                item.build_with_drawn(resolver, frozen_sources)
            })
            .collect()
    }

    pub(crate) fn drawn_dependencies(&self) -> impl Iterator<Item = &str> {
        self.items
            .iter()
            .filter_map(SupplyPlacement::drawn_dependency)
    }

    pub(crate) fn check(self, resolver: &mut Resolver<'_>) -> Result<()> {
        for item in self.placements(resolver)? {
            item.check_recipe_science(None)?;
        }
        Ok(())
    }
}

/// One named node under top-level `[sources.<id>]` in a `36a` DAG recipe.
pub(crate) enum SourceNodeBlueprint {
    Content(Box<SupplyContent>),
    Composite {
        base: Box<SupplyContent>,
        placements: Vec<SupplyPlacement>,
        expand_canvas: bool,
    },
}

/// Directed acyclic graph of named source scenes for `36a` `drawn = { source, selector }` steps.
#[derive(Default)]
pub(crate) struct SourceGraphBlueprint {
    nodes: Vec<(String, SourceNodeBlueprint)>,
}

impl SourceGraphBlueprint {
    pub(crate) fn read(
        fields: &dyn TableLike,
        fallback: Option<&str>,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Self> {
        let Some(item) = fields.get("sources") else {
            return Ok(Self::default());
        };
        let map = item.as_table_like().ok_or_else(|| {
            invalid("sources must be a table mapping source names to declarations")
        })?;
        let mut nodes = Vec::new();
        for (name, node_item) in map.iter() {
            if name.is_empty() {
                return Err(invalid("sources keys must be nonempty"));
            }
            if name == "base" {
                return Err(invalid(
                    "sources key \"base\" is reserved for the composition base",
                ));
            }
            let node_path = if name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                format!("sources.{name}")
            } else {
                format!("sources.{name:?}")
            };
            let tbl = node_item
                .as_table_like()
                .ok_or_else(|| invalid(format!("{node_path}: source node must be a table")))?;
            let node = if let Some(base_item) = tbl.get("base") {
                let _ = table(node_item, &["base", "placements", "expand_canvas"])?;
                let base_tbl = table(base_item, CONTENT_FIELDS)?;
                let base = read_content(
                    base_tbl,
                    &format!("{node_path}.base"),
                    fallback,
                    requirements,
                    true,
                )?;
                let placements = StepBlueprint::read_items(
                    tbl.get("placements"),
                    &format!("{node_path}.placements"),
                    fallback,
                    requirements,
                )?;
                let expand_canvas = field(tbl, "expand_canvas", Some(false))?;
                SourceNodeBlueprint::Composite {
                    base: Box::new(base),
                    placements,
                    expand_canvas,
                }
            } else {
                let _ = table(node_item, CONTENT_FIELDS)?;
                let content = read_content(tbl, &node_path, fallback, requirements, true)?;
                SourceNodeBlueprint::Content(Box::new(content))
            };
            nodes.push((name.to_owned(), node));
        }
        let graph = Self { nodes };
        graph.validate_acyclic(&[])?;
        Ok(graph)
    }

    fn deps_of(node: &SourceNodeBlueprint) -> Vec<&str> {
        match node {
            SourceNodeBlueprint::Content(c) => c.drawn_dependency().into_iter().collect(),
            SourceNodeBlueprint::Composite {
                base, placements, ..
            } => base
                .drawn_dependency()
                .into_iter()
                .chain(
                    placements
                        .iter()
                        .filter_map(SupplyPlacement::drawn_dependency),
                )
                .collect(),
        }
    }

    /// Verify every dependency resolves to a declared source (or `"base"` if present)
    /// and that the source graph is strictly acyclic (returning topological order).
    pub(crate) fn validate_acyclic(&self, external_deps: &[&str]) -> Result<Vec<usize>> {
        use std::collections::HashMap;
        fn dfs<'a>(
            u: usize,
            nodes: &'a [(String, SourceNodeBlueprint)],
            index: &HashMap<&'a str, usize>,
            state: &mut [u8],
            stack: &mut Vec<&'a str>,
            order: &mut Vec<usize>,
        ) -> Result<()> {
            state[u] = 1;
            let uname = nodes[u].0.as_str();
            stack.push(uname);
            for dep in SourceGraphBlueprint::deps_of(&nodes[u].1) {
                if dep == "base" {
                    continue;
                }
                let Some(&v) = index.get(dep) else {
                    return Err(invalid(format!(
                        "sources.{uname}: drawn references undeclared source {dep:?}"
                    )));
                };
                if state[v] == 1 {
                    let pos = stack.iter().position(|&s| s == dep).unwrap_or(0);
                    let mut cycle: Vec<&str> = stack[pos..].to_vec();
                    cycle.push(dep);
                    return Err(invalid(format!(
                        "drawn source dependency cycle detected: {}",
                        cycle.join(" -> ")
                    )));
                }
                if state[v] == 0 {
                    dfs(v, nodes, index, state, stack, order)?;
                }
            }
            let _ = stack.pop();
            state[u] = 2;
            order.push(u);
            Ok(())
        }
        let index: HashMap<&str, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (name.as_str(), i))
            .collect();
        for &dep in external_deps {
            if dep != "base" && !index.contains_key(dep) {
                return Err(invalid(format!(
                    "drawn placement references undeclared source {dep:?}"
                )));
            }
        }
        let mut state = vec![0_u8; self.nodes.len()];
        let mut stack: Vec<&str> = Vec::new();
        let mut order: Vec<usize> = Vec::with_capacity(self.nodes.len());

        for i in 0..self.nodes.len() {
            if state[i] == 0 {
                dfs(i, &self.nodes, &index, &mut state, &mut stack, &mut order)?;
            }
        }
        Ok(order)
    }

    pub(crate) fn depends_on_base(&self) -> bool {
        self.nodes
            .iter()
            .any(|(_, n)| Self::deps_of(n).contains(&"base"))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Evaluate all nodes in topological order, freezing each source once into an [`crate::Output`].
    pub(crate) fn evaluate(
        self,
        base_source: Option<&CompositionSource>,
        external_deps: &[&str],
        resolver: &mut Resolver<'_>,
    ) -> Result<std::collections::HashMap<String, crate::Output>> {
        let order = self.validate_acyclic(external_deps)?;
        let mut frozen: std::collections::HashMap<String, crate::Output> =
            std::collections::HashMap::new();
        let needs_base = external_deps.contains(&"base")
            || self
                .nodes
                .iter()
                .any(|(_, n)| Self::deps_of(n).contains(&"base"));
        if needs_base {
            let base = base_source.ok_or_else(|| {
                invalid("drawn source \"base\" requires a declared composition base")
            })?;
            frozen.insert("base".to_owned(), freeze_composition_source(base.clone())?);
        }
        let mut slots: Vec<Option<(String, SourceNodeBlueprint)>> =
            self.nodes.into_iter().map(Some).collect();
        for idx in order {
            let (name, node) = slots[idx].take().expect("topological source once");
            let out = match node {
                SourceNodeBlueprint::Content(c) => {
                    let src = c.build_with_drawn(resolver, &frozen)?;
                    freeze_composition_source(src)?
                }
                SourceNodeBlueprint::Composite {
                    base,
                    placements,
                    expand_canvas,
                } => {
                    let base_src = base.build_with_drawn(resolver, &frozen)?;
                    let built: Vec<Placement> = placements
                        .into_iter()
                        .map(|p| p.build_with_drawn(resolver, &frozen))
                        .collect::<Result<_>>()?;
                    crate::composition::Composite::with_options(
                        base_src,
                        built,
                        ComposeOptions { expand_canvas },
                    )?
                    .output()
                    .clone()
                }
            };
            frozen.insert(name, out);
        }
        Ok(frozen)
    }
}

fn freeze_composition_source(source: CompositionSource) -> Result<crate::Output> {
    match source.prepare(None, None, None, None)? {
        super::FixedSource::Frozen(out) => Ok(out),
        super::FixedSource::Image(_) => Err(invalid(
            "drawn selector requires a native Plot, Canvas, or frozen Output source, not a flat image",
        )),
        super::FixedSource::Empty => Err(invalid(
            "drawn selector cannot extract from a known-empty fragment",
        )),
    }
}

pub(crate) fn build_plan_from_frozen(
    base: CompositionSource,
    steps: Vec<StepBlueprint>,
    mut frozen: std::collections::HashMap<String, crate::Output>,
    resolver: &mut Resolver<'_>,
) -> Result<CompositionPlan> {
    let steps_need_base = steps
        .iter()
        .any(|step| step.drawn_dependencies().any(|d| d == "base"));
    if steps_need_base && !frozen.contains_key("base") {
        frozen.insert("base".to_owned(), freeze_composition_source(base.clone())?);
    }
    let effective_base = frozen
        .get("base")
        .cloned()
        .map_or(base, CompositionSource::from);
    let steps = steps
        .into_iter()
        .map(|step| {
            let options = step.options;
            Ok(PlanStep {
                items: step.placements_with_drawn(resolver, &frozen)?,
                options,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(CompositionPlan::from_parts(effective_base, steps))
}

pub(crate) fn build_plan_with_sources(
    base: CompositionSource,
    steps: Vec<StepBlueprint>,
    sources: SourceGraphBlueprint,
    resolver: &mut Resolver<'_>,
) -> Result<CompositionPlan> {
    let ext: Vec<String> = steps
        .iter()
        .flat_map(StepBlueprint::drawn_dependencies)
        .map(str::to_owned)
        .collect();
    let ext_refs: Vec<&str> = ext.iter().map(String::as_str).collect();
    let frozen = if !sources.is_empty() || !ext_refs.is_empty() {
        sources.evaluate(Some(&base), &ext_refs, resolver)?
    } else {
        std::collections::HashMap::new()
    };
    build_plan_from_frozen(base, steps, frozen, resolver)
}

fn capture_placements(
    items: &[Placement],
    context: &mut Capture,
    path: &str,
    prefix: &str,
) -> Result<Value> {
    let values = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            operation::check()?;
            context.owner(&format!("{prefix}placement_{index}"), |context| {
                item.capture_recipe(context, &format!("{path}[{index}]"))
            })
        })
        .collect::<Result<toml_edit::Array>>()?;
    Ok(values.into())
}

impl CompositionPlan {
    pub(in crate::composition) fn capture_declaration(&self) -> Result<Recipe> {
        let mut context = Capture::new();
        let mut fields = InlineTable::new();
        let mut base = InlineTable::new();
        context.owner("base", |context| {
            capture_content(&self.base, &mut base, context, "base")
        })?;
        fields.insert("base", base.into());
        if let [step] = self.steps.as_slice() {
            fields.insert(
                "placements",
                capture_placements(&step.items, &mut context, "placements", "")?,
            );
            if step.options.expand_canvas {
                let mut composition = InlineTable::new();
                composition.insert("expand_canvas", true.into());
                fields.insert("composition", composition.into());
            }
        } else {
            let steps = self
                .steps
                .iter()
                .enumerate()
                .map(|(index, step)| {
                    let mut declared = InlineTable::new();
                    declared.insert("expand_canvas", step.options.expand_canvas.into());
                    declared.insert(
                        "placements",
                        capture_placements(
                            &step.items,
                            &mut context,
                            &format!("composition.steps[{index}].placements"),
                            &format!("step_{index}_"),
                        )?,
                    );
                    Ok(Value::from(declared))
                })
                .collect::<Result<toml_edit::Array>>()?;
            let mut composition = InlineTable::new();
            composition.insert("steps", steps.into());
            fields.insert("composition", composition.into());
        }
        Recipe::from_capture_fields(fields, context)
    }
}

impl Placement {
    /// Capture this actual content and placement without preparing a base.
    pub fn get_recipe(&self) -> Result<Recipe> {
        self.get_recipe_with_operation(&OperationOptions::default())
    }

    /// Capture this placement under one cancellable declaration operation.
    pub fn get_recipe_with_operation(&self, options: &OperationOptions) -> Result<Recipe> {
        operation::run(options, || self.capture_declaration())
    }

    /// Write this placement and return that same independent Recipe.
    pub fn recipe(&self, path: impl AsRef<Path>) -> Result<Recipe> {
        self.recipe_with_operation(path, &OperationOptions::default())
    }

    /// Capture and atomically write the placement under one operation.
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
        fields.insert(
            "placements",
            capture_placements(std::slice::from_ref(self), &mut context, "placements", "")?,
        );
        Recipe::from_capture_fields(fields, context)
    }
}
