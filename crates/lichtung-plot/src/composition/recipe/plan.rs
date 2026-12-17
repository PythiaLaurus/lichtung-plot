//! Independent and mixed-document composition declarations.

use std::path::Path;

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    operation::{self, OperationOptions},
    recipe::{
        capture::Capture,
        codec::{array_items, field, invalid, table},
        declaration::Inputs,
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
        requirements: &mut Inputs,
    ) -> Result<Option<Self>> {
        let Some(item) = fields.get("base") else {
            return Ok(None);
        };
        let source = table(item, CONTENT_FIELDS)?;
        if let Some(native) = source.get("native").and_then(Item::as_bool) {
            if !native || source.len() != 1 || !native_root {
                return Err(invalid(
                    "base.native=true requires the actual declared native Plot, Canvas or Faceted root",
                ));
            }
            return Ok(Some(Self::NativeRoot));
        }
        read_content(source, "base", fallback, requirements, true)
            .map(Box::new)
            .map(Self::Content)
            .map(Some)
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
        requirements: &mut Inputs,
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
        requirements: &mut Inputs,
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
        self.items
            .into_iter()
            .map(|item| {
                operation::check()?;
                item.build(resolver)
            })
            .collect()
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

impl SourceNodeBlueprint {
    pub(crate) fn read(
        node_item: &Item,
        node_path: &str,
        fallback: Option<&str>,
        requirements: &mut Inputs,
    ) -> Result<Self> {
        let tbl = node_item
            .as_table_like()
            .ok_or_else(|| invalid(format!("{node_path}: source node must be a table")))?;
        Ok(if let Some(base_item) = tbl.get("base") {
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
            let content = read_content(tbl, node_path, fallback, requirements, true)?;
            SourceNodeBlueprint::Content(Box::new(content))
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<CompositionSource> {
        match self {
            Self::Content(content) => content.build(resolver),
            Self::Composite {
                base,
                placements,
                expand_canvas,
            } => {
                let base = base.build(resolver)?;
                let items = placements
                    .into_iter()
                    .map(|p| p.build(resolver))
                    .collect::<Result<Vec<_>>>()?;
                Ok(crate::composition::Composite::prepare(
                    base,
                    items,
                    ComposeOptions { expand_canvas },
                    None,
                )?
                .into())
            }
        }
    }
}

pub(crate) fn freeze_composition_source(source: CompositionSource) -> Result<crate::Output> {
    match source.prepare_base(
        &crate::decorations::legend::build::SharedLegendBuilds::default(),
        None,
    )? {
        super::FixedSource::Frozen { output, .. } => Ok(output),
        super::FixedSource::Image(_) => Err(invalid(
            "a scene source requires native or frozen output, not a flat image",
        )),
        super::FixedSource::Empty => Err(invalid(
            "cannot freeze a known-empty fragment as a scene source",
        )),
    }
}

pub(crate) fn build_plan(
    base: CompositionSource,
    steps: Vec<StepBlueprint>,
    resolver: &mut Resolver<'_>,
) -> Result<CompositionPlan> {
    let steps = steps
        .into_iter()
        .map(|step| {
            let options = step.options;
            Ok(PlanStep {
                items: step.placements(resolver)?,
                options,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(CompositionPlan::from_parts(base, steps))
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
        if let super::Source::Faceted(root) = &self.base.0 {
            // Keep the editable root and the plan on the same binding graph.
            fields.insert("faceted", root.capture_recipe(&mut context)?);
            base.insert("native", true.into());
        } else {
            context.owner("base", |context| {
                capture_content(&self.base, &mut base, context, "base")
            })?;
        }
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
