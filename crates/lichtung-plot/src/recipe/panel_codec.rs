//! Projected recipes use a private namespace. Existing plots participate
//! directly in the enclosing input graph, with their own observation domains.
use std::collections::HashSet;

use serde_json::json;
use toml_edit::{Array, DocumentMut, InlineTable, Item, TableLike, Value};

use crate::{
    builder::recipe::{
        capture_status, read_panel_status, status_schema, Blueprint as PlotBlueprint, StatusSupply,
    },
    data::{
        original_role_accepts, AxisValues, DataRole, DataSelector, DurationUnit, GeneratedColumns,
        IntoPanelDraw, PanelColumn, PanelColumnKind as Kind, PanelDraw, PanelInputs, PanelRole,
        RawKey, ORIGINAL_PANEL_ROLES,
    },
    NumericValues, Result,
};

use super::{
    capture::{portable_key, with_value_name, Capture},
    codec::{array_items, choice, field, invalid, table, Codec, Encode},
    collection::CategoryRequest,
    declaration::{Group, Inputs},
    keys::{selector_shape, SELECTOR_FIELDS},
    panel::{component_domain, PanelRecipe},
    plot_input::{read_duration_unit, resolve_axis, DURATION_UNITS},
    resolve::{DataReference, Resolver},
    schema::{self as grammar, Schema},
    source::{item_value, BINDING_REFERENCE_FIELDS},
    BindingRequirement, BindingSelector, BindingValueType, Recipe, RECIPE_VERSION,
};

choice!(PanelRole {X=>"x", Y=>"y", Value=>"value", Data=>"data"});

/// Scope all external projections of a mapped root to the same input domain.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelDomain<'a> {
    Rows(&'a str),
    Wide(&'a str),
    Grid(&'a str),
}

impl<'a> PanelDomain<'a> {
    pub(crate) fn read(item: &Item, owner: &'a str, rows: &'a str) -> Result<Self> {
        let mut domain = if item.get("grid").is_some() {
            Self::Grid(owner)
        } else {
            Self::Rows(rows)
        };
        let Some(fields) = item.get("fields") else {
            return Ok(domain);
        };
        for field in array_items(fields)? {
            crate::operation::check()?;
            if field.get("column_identity").is_some() {
                if !matches!(domain, Self::Rows(_)) {
                    return Err(invalid(format!(
                        "{owner}.map.inputs: multiple primary collections"
                    )));
                }
                domain = Self::Wide(owner);
            }
        }
        Ok(domain)
    }

    pub(crate) fn observations(self) -> String {
        match self {
            Self::Rows(domain) => domain.to_owned(),
            Self::Grid(owner) | Self::Wide(owner) => format!("{owner}.cells"),
        }
    }

    fn collection_rows(self) -> String {
        match self {
            Self::Rows(domain) => domain.to_owned(),
            Self::Grid(owner) | Self::Wide(owner) => format!("{owner}.rows"),
        }
    }

    pub(crate) fn scope<'g, 'r>(self, group: Group<'g, 'r>) -> Group<'g, 'r> {
        match self {
            Self::Rows(_) => group,
            Self::Wide(owner) | Self::Grid(owner) => group
                .rectangular(owner)
                .with_generated_columns(matches!(self, Self::Wide(_))),
        }
    }
}

const INPUTS: &[grammar::Field] = &[
    grammar::custom("grid", false, |ctx| {
        grammar::with(
            grammar::group(ctx, super::plot_input::modes::GRID),
            json!({"properties":{"fill":grammar::forbidden(&["numeric_only"])}}),
        )
    }),
    grammar::custom("fields", false, |ctx| fields_schema(ctx, false)),
    grammar::role("source_rows", false),
];
const DRAW: &[grammar::Field] = &[
    grammar::custom("appearance", false, |ctx| {
        crate::builder::recipe::style::schema(ctx, false)
    }),
    grammar::custom("recipe", true, |ctx| grammar::record(ctx, INNER)),
    grammar::custom("bind", true, |ctx| {
        grammar::dictionary(grammar::one_of([
            ctx.reference::<PanelRole>(),
            grammar::group(ctx, COMPONENT),
        ]))
    }),
    grammar::custom("fields", false, |ctx| fields_schema(ctx, true)),
    grammar::custom("region_plots", false, |ctx| {
        let regions = [
            "diagonal",
            "off_diagonal",
            "lower",
            "upper",
            "joint",
            "top",
            "right",
        ];
        let independent = ctx.named("IndependentRegionPlot", |ctx| {
            grammar::with(
                grammar::record(ctx, INDEPENDENT),
                json!({"properties":{"plot":single_area()}}),
            )
        });
        grammar::with(
            grammar::object(regions.map(|name| (name, independent.clone())), &[]),
            json!({"minProperties":1}),
        )
    }),
    grammar::custom("collection", false, DataReference::collection_schema),
    grammar::custom("x_collection", false, DataReference::collection_schema),
    grammar::custom("region_collections", false, regional_schema),
    grammar::custom("region_x_collections", false, regional_schema),
];
fn regional_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::dictionary(DataReference::collection_schema(ctx)),
        json!({
            "minProperties":1,
            "propertyNames":{"pattern":r"^(joint|top|right|diagonal|off_diagonal|lower|upper|pairs\[[0-9]+\])$"}
        }),
    )
}
const COMPONENT: &[grammar::Field] = &[grammar::custom(
    "values",
    true,
    DataReference::vector_schema,
)];
const INDEPENDENT: &[grammar::Field] = &[grammar::custom(
    "plot",
    true,
    crate::builder::recipe::schema,
)];
const INNER: &[grammar::Field] = &[
    grammar::custom("recipe_version", true, |_| grammar::literal(RECIPE_VERSION)),
    grammar::custom("bindings", false, |ctx| {
        grammar::dictionary(grammar::one_of([
            grammar::object([], &[]),
            selector_shape(ctx, BINDING_REFERENCE_FIELDS, SELECTOR_FIELDS),
        ]))
    }),
    grammar::custom("plot", true, crate::builder::recipe::schema),
];

pub(crate) struct InputsBlueprint {
    grid: Option<BindingRequirement>,
    fields: Vec<Scalar>,
    rows: Option<BindingRequirement>,
}

impl InputsBlueprint {
    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("PanelInputs", |ctx| {
            grammar::with(
                grammar::group(ctx, INPUTS),
                json!({"dependentSchemas":{"grid":{"properties":{"fields":{"items":{
                    "properties":{"role":{"not":{"enum":GRID_ROLES.map(DataRole::as_str)}}},
                    "not":{"required":["column_identity"]}
                }}}}}}),
            )
        })
    }

    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
        domain: PanelDomain<'_>,
    ) -> Result<Self> {
        let group = Group::new(
            item,
            &grammar::names(INPUTS),
            path,
            domain.observations(),
            fallback,
            &mut inputs.bindings,
        )?;
        let mut group = domain.scope(group);
        let grid = if matches!(domain, PanelDomain::Grid(_)) {
            let fill = group
                .nested("grid", &["fill"])?
                .required("fill", BindingValueType::NumericVariables)?;
            if matches!(fill.selector(), BindingSelector::NumericOnly) {
                return Err(invalid("grid requires an explicit collection or rectangle"));
            }
            Some(fill)
        } else {
            None
        };
        let rows = group.optional("source_rows", BindingValueType::RecordId)?;
        let fallback = group.binding().map(str::to_owned);
        let fields = read_fields(
            group.fields,
            path,
            fallback.as_deref(),
            inputs,
            domain,
            false,
        )?;
        Ok(Self { grid, fields, rows })
    }

    // Establish the rectangle before resolving either side of the split.
    pub(crate) fn primary(&self, resolver: &mut Resolver<'_>) -> Result<Option<NumericValues>> {
        if let Some(binding) = &self.grid {
            return binding.primary_rectangle(resolver, "Value", None).map(Some);
        }
        for field in &self.fields {
            if let Supply::Wide(binding, identity) = &field.values {
                return binding
                    .primary_rectangle(resolver, "Value", Some(identity.clone()))
                    .map(Some);
            }
        }
        Ok(None)
    }

    pub(crate) fn build(
        self,
        resolver: &mut Resolver<'_>,
        len: usize,
        mut primary: Option<NumericValues>,
    ) -> Result<PanelInputs> {
        let mut inputs = PanelInputs::observations(len);
        if self.grid.is_some() {
            let fill = primary.take().expect("resolved grid");
            let (x, y) = resolver.grid_axes(&fill)?;
            inputs = inputs
                .category(DataRole::X, x)?
                .category(DataRole::Y, y)?
                .numeric(DataRole::Fill, fill)?;
            inputs.primary_role = Some(DataRole::Fill);
        }
        if let Some(rows) = self.rows {
            inputs = inputs
                .source_rows(rows.source_rows(resolver)?)
                .map_err(|e| rows.context(e))?;
        }
        for field in self.fields {
            let column = if let Supply::Wide(..) = field.values {
                let DataSelector::Role(role) = field.selector else {
                    unreachable!("checked primary role")
                };
                inputs.primary_role = Some(role);
                let values = primary.take().expect("resolved primary collection");
                let name = values.name().to_owned();
                PanelColumn::Numeric(values.with_field_key(field.key, name))
            } else {
                field.build(resolver)?
            };
            inputs = inputs
                .bind(field.selector, column)
                .map_err(|e| e.with_prefix(&field.path))?;
        }
        Ok(inputs)
    }

    pub(crate) fn capture(inputs: &PanelInputs, path: &str, ctx: &mut Capture) -> Result<Value> {
        let mut table = InlineTable::new();
        if let Some(rows) = inputs.get_source_rows() {
            table.insert(
                "source_rows",
                ctx.rows(rows, "source_rows", &format!("{path}.source_rows"))?,
            );
        }
        let grid = inputs.primary_role == Some(DataRole::Fill);
        if grid {
            // One declaration supplies the rectangle and both positional
            // axes. Only additional fields need their own binding.
            let fill = inputs
                .primary_values()
                .ok_or_else(|| invalid("missing grid fill"))?;
            let mut fields = InlineTable::new();
            fields.insert(
                "fill",
                ctx.primary_rectangle(fill, "fill", &format!("{path}.grid.fill"))?,
            );
            table.insert("grid", fields.into());
        }
        let columns = inputs.fields().filter(|(selector, _)| {
            !grid || !matches!(selector, DataSelector::Role(role) if GRID_ROLES.contains(role))
        });
        capture_fields(&mut table, columns, path, ctx, inputs.primary_role)?;
        Ok(table.into())
    }
}

pub(crate) struct DrawBlueprint(DrawSource);

enum DrawSource {
    Resolved(PanelDraw),
    Plot(Box<PlotBlueprint>),
    Projected {
        draw: PanelRecipe<BindingRequirement>,
        fields: Vec<Scalar>,
        region_plots: Vec<(String, DrawBlueprint)>,
        collection: Option<Box<BindingRequirement>>,
        x_collection: Option<Box<BindingRequirement>>,
        region_collections: Vec<(String, bool, BindingRequirement)>,
    },
}

/// Regional drawings always consume rows, not a flattened wide collection.
#[derive(Clone, Copy)]
pub(crate) enum Projection {
    Value,
    Pair,
    Either,
}

fn single_area() -> serde_json::Value {
    json!({"properties":{"kind":{"not":{"enum":["matrix","marginal","upset"]}}}})
}

impl Projection {
    pub(crate) fn read(
        self,
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
        domain: &str,
    ) -> Result<DrawBlueprint> {
        let (owner, suffix) = item
            .get("recipe")
            .map_or((item, "plot"), |inner| (inner, "recipe.plot"));
        if matches!(
            owner
                .get("plot")
                .and_then(|p| p.get("kind"))
                .and_then(Item::as_str),
            Some("matrix" | "marginal")
        ) {
            return Err(invalid(format!(
                "{path}.{suffix}: regional draw requires a single scientific area"
            )));
        }
        let draw = DrawBlueprint::read(item, path, fallback, inputs, PanelDomain::Rows(domain))?;
        draw.require_projection(self, path)?;
        Ok(draw)
    }

    pub(crate) fn schema(self, ctx: &mut Schema) -> serde_json::Value {
        let roles: &[&str] = match self {
            Self::Value => &["value", "data"],
            Self::Pair => &["x", "y", "data"],
            Self::Either => &["value", "x", "y", "data"],
        };
        let area = single_area();
        grammar::with(
            DrawBlueprint::schema(ctx),
            json!({"properties":{
                "plot":area,
                "recipe":{"properties":{"plot":area}},
                "fields":{"items":{
                    "if":{"properties":{"kind":{"const":"estimate_status"}}},
                    "else":{"properties":{"values":DataReference::vector_schema(ctx)}}
                }},
                "bind":grammar::dictionary(json!({
                    "if":{"type":"string"}, "then":grammar::choices(roles)
                }))
            }}),
        )
    }
}

impl DrawBlueprint {
    pub(crate) fn resolved(draw: PanelDraw) -> Self {
        Self(DrawSource::Resolved(draw))
    }

    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("PanelDraw", |ctx| {
            let projected = grammar::with(
                grammar::group(ctx, DRAW),
                json!({"dependentSchemas":{"region_plots":{"properties":{
                    "recipe":{"properties":{"plot":grammar::forbidden(&["drawing_editable"])}}
                }}}}),
            );
            grammar::one_of([projected, grammar::record(ctx, INDEPENDENT)])
        })
    }

    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
        domain: PanelDomain<'_>,
    ) -> Result<Self> {
        if let Some(plot) = item.get("plot") {
            grammar::record_fields(item, INDEPENDENT).map_err(|e| e.with_prefix(path))?;
            let path = format!("{path}.plot");
            super::panel::validate_child(plot).map_err(|e| e.with_prefix(&path))?;
            let blueprint = PlotBlueprint::read(plot, &path, fallback, inputs)
                .map_err(|e| super::codec::at_owner(e, &path))?;
            return Ok(Self(DrawSource::Plot(Box::new(blueprint))));
        }
        let grid = item.get("recipe").is_some_and(super::panel::uses_grid);
        let mut group = Group::new(
            item,
            &grammar::names(DRAW),
            path,
            domain.collection_rows(),
            fallback,
            &mut inputs.bindings,
        )
        .map_err(|e| e.with_prefix(path))?;
        if grid
            && item.get("collection").is_some_and(|item| {
                ["keys", "indices", "slice"]
                    .iter()
                    .all(|key| item.get(key).is_none())
            })
        {
            group = group.rectangular(&format!("{path}.collection"));
        }
        let x_collection = group
            .optional("x_collection", BindingValueType::NumericVariables)?
            .map(Box::new);
        let collection = group
            .optional("collection", BindingValueType::NumericVariables)?
            .map(Box::new);
        if grid
            && collection.as_ref().is_some_and(|r| {
                !matches!(
                    r.selector(),
                    BindingSelector::Whole
                        | BindingSelector::Keys(_)
                        | BindingSelector::Indices(_)
                        | BindingSelector::Slice(_)
                )
            })
        {
            return Err(invalid(format!(
                "{path}.collection: expected an explicit grid selection or rectangle"
            )));
        }
        let fallback = group.binding().map(str::to_owned);
        let fields = group.fields;
        let region_collections =
            read_region_collections(fields, path, fallback.as_deref(), inputs, domain)?;
        let draw = read_draw(fields, path, inputs).map_err(|e| super::codec::at_owner(e, path))?;
        draw.requirements(super::panel::Collection::Projected {
            primary: collection.is_some(),
            paired_x: x_collection.is_some(),
            regions: [false, true].map(|axis| {
                region_collections
                    .iter()
                    .filter(|(_, x, _)| *x == axis)
                    .map(|(name, _, _)| name.as_str())
                    .collect()
            }),
        })
        .map_err(|e| e.with_prefix(path))?;
        let regions = fields.get("region_plots");
        let fields = read_fields(fields, path, fallback.as_deref(), inputs, domain, true)?;
        // A projected recipe's namespace admits only panel roles. Independent
        // regional plots instead belong to the enclosing binding graph.
        let mut region_plots = Vec::new();
        if let Some(regions) = regions {
            let entries = regions
                .as_table_like()
                .filter(|t| !t.is_empty())
                .ok_or_else(|| invalid(format!("{path}.region_plots requires a nonempty table")))?;
            for (name, item) in entries.iter() {
                let scope = format!("{path}.region_plots.{name}");
                draw.check_region(name).map_err(|e| e.with_prefix(&scope))?;
                if item.get("plot").is_none() {
                    return Err(invalid(format!("{scope}.plot is required")));
                }
                let plot = Projection::Either.read(
                    item,
                    &scope,
                    fallback.as_deref(),
                    inputs,
                    &domain.observations(),
                )?;
                region_plots.push((name.to_owned(), plot));
            }
        }
        Ok(Self(DrawSource::Projected {
            draw,
            fields,
            collection,
            x_collection,
            region_plots,
            region_collections,
        }))
    }

    fn require_projection(&self, projection: Projection, path: &str) -> Result<()> {
        if let DrawSource::Projected { draw, .. } = &self.0 {
            if draw.uses_grid() {
                return Err(invalid(format!(
                    "{path}: grid projection requires a facet draw"
                )));
            }
            for (name, role) in &draw.bindings {
                if matches!(
                    (projection, role),
                    (Projection::Value, PanelRole::X | PanelRole::Y)
                        | (Projection::Pair, PanelRole::Value)
                ) {
                    return Err(invalid(format!(
                        "{path}.bind: {name:?} cannot use {role:?} on this projection"
                    )));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<PanelDraw> {
        match self.0 {
            DrawSource::Resolved(draw) => Ok(draw),
            DrawSource::Plot(plot) => {
                let child = resolver.with_nested_plot(|r| plot.build_description(r))?;
                Ok(
                    crate::Plot::<crate::kind::Any>::from_recipe_description(child)
                        .into_panel_draw(),
                )
            }
            DrawSource::Projected {
                draw,
                fields,
                collection,
                x_collection,
                region_plots,
                region_collections,
            } => {
                let mut independent = Vec::new();
                for (name, req) in draw.independent {
                    let column = match req.value_type() {
                        BindingValueType::Numeric => PanelColumn::Numeric(req.numeric(resolver)?),
                        BindingValueType::Category => {
                            PanelColumn::Category(req.category(resolver)?)
                        }
                        _ => unreachable!("geometry vector"),
                    };
                    independent.push((name, column));
                }
                let mut draw = PanelDraw::from_recipe(PanelRecipe {
                    recipe: draw.recipe,
                    appearance: draw.appearance,
                    bindings: draw.bindings,
                    independent,
                    region_plots: Vec::new(),
                });
                if let Some(binding) = x_collection {
                    draw.collections.paired_x = resolver.draw_collection(*binding)?;
                }
                if let Some(binding) = collection {
                    draw.collections.primary = resolver.draw_collection(*binding)?;
                }
                for (name, x, binding) in region_collections {
                    draw.collections.regions.entry(name).or_default()[usize::from(x)] =
                        resolver.draw_collection(binding)?;
                }
                for (name, plot) in region_plots {
                    draw = draw.region_plot(&name, plot.build(resolver)?)?;
                }
                for field in fields {
                    let column = field.build(resolver)?;
                    draw.attach(field.selector, column);
                }
                Ok(draw)
            }
        }
    }

    pub(crate) fn capture(
        draw: &PanelDraw,
        path: &str,
        owner: &str,
        ctx: &mut Capture,
    ) -> Result<Value> {
        let mut table = InlineTable::new();
        if let Some(plot) = draw.get_plot() {
            let path = format!("{path}.plot");
            let child = plot.description();
            let value = ctx
                .owner(owner, |ctx| {
                    ctx.with_nested_plot(|ctx| child.capture_recipe(ctx, &path))
                })
                .map_err(|e| e.with_prefix(&path))?;
            table.insert("plot", value);
            return Ok(table.into());
        }
        draw.reject_function(path)?;
        let recipe = draw.panel_recipe().expect("projected draw");
        if let Some(style) = &recipe.appearance {
            check_assets(style).map_err(|e| e.with_prefix(&format!("{path}.appearance")))?;
            table.insert("appearance", item_value(style)?);
        }
        draw.recipe_requirements()
            .map_err(|e| e.with_prefix(path))?;
        let mut bind = InlineTable::new();
        for (name, role) in &recipe.bindings {
            bind.insert(name, role.encode());
        }
        for (name, column) in &recipe.independent {
            let field = format!("{path}.bind.{}.values", toml_edit::Key::new(name));
            let values = match column {
                PanelColumn::Numeric(v) => ctx.numeric(v, name, &field)?,
                PanelColumn::Category(v) => ctx.category(v, name, &field)?,
                _ => unreachable!("geometry vector"),
            };
            let mut component = InlineTable::new();
            component.insert("values", values);
            bind.insert(name, component.into());
        }
        table.insert(
            "recipe",
            capture_inner(&recipe.recipe, &bind).map_err(|e| e.with_prefix(path))?,
        );
        table.insert("bind", bind.into());
        if !draw.collections.paired_x.columns.is_empty() {
            table.insert(
                "x_collection",
                ctx.panel_collection(&draw.collections.paired_x, &format!("{path}.x_collection"))?,
            );
        }
        if !draw.collections.primary.columns.is_empty() {
            table.insert(
                "collection",
                ctx.panel_collection(&draw.collections.primary, &format!("{path}.collection"))?,
            );
        }
        for (key, x) in [
            ("region_collections", false),
            ("region_x_collections", true),
        ] {
            let mut collections = InlineTable::new();
            for (name, columns) in draw.collections.regional_axes(x) {
                let field = format!("{path}.{key}.{}", toml_edit::Key::new(name));
                collections.insert(name, ctx.panel_collection(columns, &field)?);
            }
            if !collections.is_empty() {
                table.insert(key, collections.into());
            }
        }
        capture_fields(&mut table, draw.fields(), path, ctx, None)?;
        let mut regions = InlineTable::new();
        for (name, child) in &recipe.region_plots {
            let path = format!("{path}.region_plots.{name}");
            regions.insert(
                name,
                Self::capture(child, &path, &format!("{owner}_{name}"), ctx)?,
            );
        }
        if !regions.is_empty() {
            table.insert("region_plots", regions.into());
        }
        Ok(table.into())
    }
}

fn capture_inner(recipe: &Recipe, bind: &InlineTable) -> Result<Value> {
    // Materialize shorthand group defaults before stripping the reader.
    // References above a substituted binding are not adopted dependencies.
    let document = recipe.explicit_document()?;
    // Only the inner Plot crosses into the private namespace. Detach uses
    // from their library before it is left behind.
    let registry = super::resolve::Registry::read(document.get("bindings"))?;
    let expanded = super::definitions::expand(&document, &registry)?;
    let plot = &expanded.document["plot"];
    check_assets(plot)?;
    let mut bindings = InlineTable::new();
    for info in recipe.bindings() {
        let reference = info
            .source()
            .filter(|source| source.reference().is_some() && !bind.contains_key(info.name()));
        bindings.insert(
            info.name(),
            reference.map_or_else(|| InlineTable::new().into(), Encode::encode),
        );
    }
    let mut inner = InlineTable::new();
    inner.insert("recipe_version", RECIPE_VERSION.into());
    inner.insert("bindings", bindings.into());
    inner.insert("plot", item_value(plot)?);
    Ok(inner.into())
}

fn read_region_collections(
    fields: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    domain: PanelDomain<'_>,
) -> Result<Vec<(String, bool, BindingRequirement)>> {
    let mut axes = Vec::new();
    for (key, x) in [
        ("region_collections", false),
        ("region_x_collections", true),
    ] {
        let Some(item) = fields.get(key) else {
            continue;
        };
        let scope = format!("{path}.{key}");
        let entries = item
            .as_table_like()
            .filter(|t| !t.is_empty())
            .ok_or_else(|| invalid(format!("{scope} requires a nonempty table")))?;
        let names: Vec<_> = entries.iter().map(|(name, _)| name).collect();
        let mut group = Group::new(
            item,
            &names,
            scope,
            domain.collection_rows(),
            fallback,
            &mut inputs.bindings,
        )?;
        for name in names {
            axes.push((
                name.to_owned(),
                x,
                group.required(name, BindingValueType::NumericVariables)?,
            ));
        }
    }
    Ok(axes)
}

fn read_draw(
    fields: &dyn TableLike,
    path: &str,
    inputs: &mut Inputs,
) -> Result<PanelRecipe<BindingRequirement>> {
    let inner = grammar::record_fields(
        fields
            .get("recipe")
            .ok_or_else(|| invalid("missing panel recipe"))?,
        INNER,
    )?;
    let plot = inner
        .get("plot")
        .ok_or_else(|| invalid("panel recipe requires a Full Plot"))?;
    super::panel::validate_child(plot)?;
    check_assets(plot)?;
    let mut document = DocumentMut::new();
    for (name, item) in inner.iter() {
        document[name] = item.clone();
    }
    let (bindings, warnings) = Recipe::inventory(&document)?;
    if bindings
        .iter()
        .any(|info| info.source().is_some_and(|s| s.path().is_some()))
    {
        return Err(invalid("panel recipe bindings cannot contain file sources"));
    }
    let recipe = Recipe {
        document,
        base: std::path::PathBuf::new(),
        bindings,
        warnings,
    };
    let mut draw = PanelRecipe::new(recipe);
    if let Some(style) = fields.get("appearance") {
        check_assets(style).map_err(|e| e.with_prefix(&format!("{path}.appearance")))?;
        crate::builder::recipe::style::PlotStyle::read(
            style,
            &format!("{path}.appearance"),
            false,
        )?;
        if style.get("kind").and_then(Item::as_str) != plot.get("kind").and_then(Item::as_str) {
            return Err(invalid(
                "appearance requires the declared projected plot kind",
            ));
        }
        draw.appearance = Some(std::sync::Arc::new(style.clone()));
    }
    let bind = fields
        .get("bind")
        .and_then(Item::as_table_like)
        .ok_or_else(|| invalid("panel draw requires a bind table"))?;
    for (name, role) in bind.iter() {
        if role.is_str() {
            draw.bind(name.to_owned(), PanelRole::decode(role, None)?)?;
            continue;
        }
        // The inner declaration determines both the type and the row
        // relation. An outer vector cannot replace an arbitrary panel role.
        let invalid_component = || {
            invalid(format!(
                "bind {name:?} requires a single independent geometry vector"
            ))
        };
        let [req] = draw
            .recipe
            .bindings()
            .iter()
            .find(|b| b.name() == name)
            .ok_or_else(invalid_component)?
            .requirements()
        else {
            return Err(invalid_component());
        };
        let domain = component_domain(req.role()).ok_or_else(invalid_component)?;
        if !req.is_direct() || req.selector() != &BindingSelector::Whole {
            return Err(invalid_component());
        }
        let mut group = Group::new(
            role,
            &grammar::names(COMPONENT),
            format!("{path}.bind.{}", toml_edit::Key::new(name)),
            format!("{path}.{domain}.rows"),
            None,
            &mut inputs.bindings,
        )?;
        draw.independent
            .push((name.to_owned(), group.required("values", req.value_type())?));
    }
    Ok(draw)
}

// Assets embedded in Plot configuration bypass the binding registry.
pub(crate) fn check_assets(plot: &Item) -> Result<()> {
    super::sites::plot_sites(plot, "plot", &mut |path, content| {
        if content.get("asset").is_some_and(Item::is_str) {
            return Err(invalid(format!(
                "{path}.asset: panel recipe cannot depend on a local asset file"
            )));
        }
        Ok(())
    })?;
    let mut pending = vec![plot];
    while let Some(item) = pending.pop() {
        crate::operation::check()?;
        if let Some(table) = item.as_table_like() {
            if (matches!(
                table.get("kind").and_then(Item::as_str),
                Some("image_asset" | "tile" | "image")
            ) && table.get("asset").is_some_and(Item::is_str))
                || table
                    .get("formula")
                    .and_then(|f| f.get("asset"))
                    .is_some_and(Item::is_str)
            {
                return Err(invalid("panel recipe cannot depend on a local asset file"));
            }
            pending.extend(table.iter().map(|(_, item)| item));
        } else if item.is_array() || item.is_array_of_tables() {
            pending.extend(array_items(item)?);
        }
    }
    Ok(())
}

choice!(Kind {
    Numeric=>"numeric", Category=>"category", Boolean=>"boolean", Id=>"id",
    Date=>"date", Instant=>"instant", Duration=>"duration", TextValues=>"text_values",
    EstimateStatus=>"estimate_status", Measures=>"measures"
});

const GRID_ROLES: [DataRole; 3] = [DataRole::X, DataRole::Y, DataRole::Fill];
const WIDE_ROLES: [DataRole; 2] = [DataRole::Y, DataRole::Value];

const FIELD: &[grammar::Field] = &[
    grammar::mandatory::<Kind>("kind"),
    grammar::optional::<crate::data::CfTimeReference>("cf_time"),
    grammar::custom("duration_unit", false, |_| grammar::choices(DURATION_UNITS)),
    grammar::custom("alias", false, |_| json!({"type":"string","pattern":r"\S"})),
    grammar::optional::<String>("role"),
    grammar::mandatory::<RawKey>("key"),
    grammar::optional::<GeneratedColumns>("column_identity"),
    grammar::custom("values", true, |_| json!(true)),
];

impl Kind {
    fn roles(self) -> Vec<DataRole> {
        ORIGINAL_PANEL_ROLES
            .iter()
            .filter_map(|(role, kinds)| kinds.contains(&self).then_some(*role))
            .collect()
    }

    fn role_schema(self) -> serde_json::Value {
        let names: Vec<_> = self.roles().iter().map(|r| r.as_str()).collect();
        json!({
            "required":["role"], "not":{"required":["alias"]},
            "properties":{"kind":{"const":super::codec::json_value(self.encode())},"role":{"enum":names}}
        })
    }
}

fn fields_schema(ctx: &mut Schema, attached: bool) -> serde_json::Value {
    let named = json!({"required":["alias"],"not":{"required":["role"]}});
    let target = if attached {
        named
    } else {
        let mut alternatives = vec![named];
        for kind in [
            Kind::Numeric,
            Kind::Category,
            Kind::Boolean,
            Kind::Id,
            Kind::Date,
            Kind::Instant,
            Kind::Duration,
            Kind::TextValues,
            Kind::EstimateStatus,
        ] {
            if !kind.roles().is_empty() {
                alternatives.push(kind.role_schema());
            }
        }
        grammar::one_of(alternatives)
    };
    let mut record = grammar::with(grammar::group(ctx, FIELD), target);
    record = grammar::with(
        record,
        json!({
            "if":{"required":["duration_unit"]},
            "then":{"properties":{"kind":{"const":"duration"}}}
        }),
    );
    record = grammar::with(
        record,
        json!({
            "if":{"required":["cf_time"]},
            "then":{"properties":{"kind":{"const":"instant"}}}
        }),
    );
    if attached {
        record = grammar::with(record, grammar::forbidden(&["column_identity"]));
    } else {
        record = grammar::with(
            record,
            json!({
                "if":{"required":["column_identity"]},
                "then":{
                    "required":["role"],
                    "properties":{
                        "role":{"enum":WIDE_ROLES.map(DataRole::as_str)},
                        "kind":{"const":"numeric"},
                        "values":DataReference::collection_schema(ctx)
                    }
                }
            }),
        );
    }
    let scalar = ctx.named("PanelFieldSupply", |ctx| {
        let generated = |kind, source| {
            let values = grammar::object([("generated", grammar::literal(source))], &["generated"]);
            json!({"properties":{"kind":{"const":kind},"values":values}})
        };
        let vector = grammar::any_of([
            grammar::required(&["column_identity"]),
            json!({"properties":{"values":DataReference::vector_schema(ctx)}}),
            json!({"properties":{"values":{
                "type":"object","required":["scope"],"allOf":[DataReference::schema(ctx)]
            }}}),
            generated("category", "columns"),
            generated("numeric", "rows"),
        ]);
        json!({
            "if":{"properties":{"kind":{"const":"estimate_status"}}},
            "then":{"properties":{"values":status_schema(ctx)}},
            "else":vector
        })
    });
    let fields = grammar::array(grammar::with(record, scalar));
    if attached {
        fields
    } else {
        grammar::with(
            fields,
            json!({
                "contains":{"required":["column_identity"]},"minContains":0,"maxContains":1
            }),
        )
    }
}

struct Scalar {
    selector: DataSelector,
    key: RawKey,
    path: String,
    values: Supply,
}

enum Supply {
    Wide(Box<BindingRequirement>, GeneratedColumns),
    Positions,
    Numeric(Box<BindingRequirement>),
    Temporal(Box<BindingRequirement>, String, DurationUnit),
    Category(CategoryRequest),
    TextValues(Box<BindingRequirement>),
    EstimateStatus(StatusSupply),
    Measures(CategoryRequest),
    Boolean(Box<BindingRequirement>),
    Id(Box<BindingRequirement>),
}

fn read_fields(
    owner: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    domain: PanelDomain<'_>,
    attached: bool,
) -> Result<Vec<Scalar>> {
    let Some(fields) = owner.get("fields") else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for (index, item) in array_items(fields)
        .map_err(|e| e.with_prefix(&format!("{path}.fields")))?
        .enumerate()
    {
        crate::operation::check()?;
        let path = format!("{path}.fields[{index}]");
        let group = Group::new(
            item,
            &grammar::names(FIELD),
            &path,
            domain.observations(),
            fallback,
            &mut inputs.bindings,
        )
        .map_err(|e| e.with_prefix(&path))?;
        let mut group = domain.scope(group);
        let kind: Kind = field(group.fields, "kind", None).map_err(|e| e.with_prefix(&path))?;
        let key = field(group.fields, "key", None).map_err(|e| e.with_prefix(&path))?;
        super::capture::check_portable_key(&key).map_err(|e| e.with_prefix(&path))?;
        let (is_role, target) = match (group.fields.get("role"), group.fields.get("alias")) {
            (None, Some(alias)) => (false, alias),
            (Some(role), None) if !attached => (true, role),
            _ => {
                return Err(invalid(format!(
                    "{path}: expected a distinct role or named alias"
                )))
            }
        };
        let name = target
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| invalid(format!("{path}: expected a nonempty field name")))?;
        if !seen.insert((is_role, name)) {
            return Err(invalid(format!("{path}: duplicate panel field {name:?}")));
        }
        let selector = if is_role {
            let role = DataRole::from_name(name)
                .filter(|role| original_role_accepts(*role, kind))
                .ok_or_else(|| invalid(format!("{path}: invalid role {name:?} for field type")))?;
            if matches!(domain, PanelDomain::Grid(_)) && GRID_ROLES.contains(&role) {
                return Err(invalid(format!("{path}: grid already supplies {name}")));
            }
            DataSelector::Role(role)
        } else {
            DataSelector::Named(name.to_owned())
        };
        let values = Supply::read(&mut group, kind, &selector).map_err(|e| e.with_prefix(&path))?;
        result.push(Scalar {
            selector,
            key,
            path,
            values,
        });
    }
    Ok(result)
}

impl Supply {
    fn read(group: &mut Group<'_, '_>, kind: Kind, selector: &DataSelector) -> Result<Self> {
        let name = group
            .fields
            .get("kind")
            .and_then(Item::as_str)
            .expect("validated scalar kind");
        let unit = read_duration_unit(group.fields, "duration_unit", name)?;
        if group.fields.get("cf_time").is_some() && kind != Kind::Instant {
            return Err(invalid("cf_time requires an instant field"));
        }
        if let Some(identity) = group.fields.get("column_identity") {
            if kind != Kind::Numeric
                || !matches!(selector, DataSelector::Role(role) if WIDE_ROLES.contains(role))
            {
                return Err(invalid(
                    "column_identity requires a primary numeric y or value role",
                ));
            }
            return Ok(Self::Wide(
                Box::new(group.required("values", BindingValueType::NumericVariables)?),
                GeneratedColumns::decode(identity, None)?,
            ));
        }
        if let Some(item) = group
            .fields
            .get("values")
            .filter(|item| kind == Kind::Numeric && item.get("generated").is_some())
        {
            if !group.has_generated_columns()
                || field::<String>(table(item, &["generated"])?, "generated", None)? != "rows"
            {
                return Err(invalid("generated row positions require a wide collection"));
            }
            return Ok(Self::Positions);
        }
        Ok(match kind {
            Kind::EstimateStatus => Self::EstimateStatus(read_panel_status(group)?),
            Kind::Measures => Self::Measures(CategoryRequest::panel(group, "values")?),
            Kind::Numeric => Self::Numeric(Box::new(
                group.required("values", BindingValueType::Numeric)?,
            )),
            Kind::Date | Kind::Instant | Kind::Duration => Self::Temporal(
                Box::new(group.panel_field("values", BindingValueType::Key)?),
                name.to_owned(),
                unit,
            ),
            Kind::Boolean => Self::Boolean(Box::new(
                group.panel_field("values", BindingValueType::Boolean)?,
            )),
            Kind::Category => Self::Category(CategoryRequest::panel(group, "values")?),
            Kind::TextValues => Self::TextValues(Box::new(
                group.panel_field("values", BindingValueType::TextValues)?,
            )),
            Kind::Id => Self::Id(Box::new(
                group.panel_field("values", BindingValueType::Key)?,
            )),
        })
    }
}

impl Scalar {
    fn build(&self, resolver: &mut Resolver<'_>) -> Result<PanelColumn> {
        // The projection's key is stable across outer selector edits. The
        // vector source still identifies the actual newly selected field.
        let key = self.key.clone();
        Ok(match &self.values {
            Supply::Wide(..) => unreachable!("primary is resolved before the split"),
            Supply::Numeric(_) | Supply::Positions => {
                let v = if let Supply::Numeric(binding) = &self.values {
                    binding.numeric(resolver)?
                } else {
                    resolver.row_positions()?
                };
                let name = v.name().to_owned();
                PanelColumn::Numeric(v.with_field_key(key, name))
            }
            Supply::Category(request) => {
                let v = request.panel_values(resolver)?;
                let name = v.original_name().to_owned();
                PanelColumn::Category(v.with_field_key(key, name))
            }
            Supply::Temporal(binding, kind, unit) => {
                match resolve_axis(binding, kind, *unit, resolver)? {
                    AxisValues::Date(v) => PanelColumn::Date(v.with_field_key(key)),
                    AxisValues::Instant(v) => PanelColumn::Instant(v.with_field_key(key)),
                    AxisValues::Duration(v) => PanelColumn::Duration(v.with_field_key(key)),
                    _ => unreachable!("temporal declaration"),
                }
            }
            Supply::TextValues(binding) => {
                let v = resolver
                    .text_values(&binding.reference)
                    .map_err(|e| binding.context(e))?;
                let name = v.name().to_owned();
                PanelColumn::TextValues(v.with_field_key(key, name))
            }
            Supply::EstimateStatus(build) => PanelColumn::EstimateStatus(
                crate::data::source::source_arc(build(resolver)?.with_field_key(key))?,
            ),
            Supply::Measures(request) => {
                let cats = request.panel_values(resolver)?;
                let mut parsed = Vec::with_capacity(cats.len());
                for i in 0..cats.len() {
                    let raw = cats.get(i).flatten().ok_or_else(|| {
                        crate::Error::Data(
                            format!("waterfall_stages: missing measure at panel row {i}").into(),
                        )
                    })?;
                    let m = crate::spec::WaterfallMeasure::parse(raw).ok_or_else(|| {
                        crate::Error::Data(
                            format!(
                                "waterfall_stages: unknown measure {raw:?} at panel row {i}; expected 'relative', 'absolute', or 'total'"
                            )
                            .into(),
                        )
                    })?;
                    parsed.push(m);
                }
                let len = parsed.len();
                PanelColumn::Measures(
                    std::sync::Arc::from(parsed),
                    crate::data::VectorSource::direct(len),
                )
            }
            Supply::Boolean(binding) => {
                let v = binding.boolean(resolver)?;
                let name = v.name().to_owned();
                PanelColumn::Boolean(v.with_field_key(key, name))
            }
            Supply::Id(binding) => PanelColumn::Id(
                resolver
                    .integer(&binding.reference)
                    .map_err(|e| binding.context(e))?
                    .with_field_key(key),
            ),
        })
    }
}

fn capture_fields<'a>(
    table: &mut InlineTable,
    columns: impl Iterator<Item = (DataSelector, &'a PanelColumn)>,
    path: &str,
    ctx: &mut Capture,
    primary: Option<DataRole>,
) -> Result<()> {
    let mut fields = Array::new();
    for (index, (selector, column)) in columns.enumerate() {
        crate::operation::check()?;
        let path = format!("{path}.fields[{index}].values");
        let mut field = InlineTable::new();
        let role = match &selector {
            DataSelector::Named(alias) => {
                field.insert("alias", alias.as_str().into());
                alias.as_str()
            }
            DataSelector::Role(role) => {
                field.insert("role", role.as_str().into());
                role.as_str()
            }
            DataSelector::Reference(_) => {
                return Err(invalid(format!("{path}: invalid panel field reference")))
            }
        };
        let (kind, name, values) = match column {
            PanelColumn::Numeric(v) => {
                let values = if matches!(selector, DataSelector::Role(key) if Some(key) == primary)
                {
                    let identity = v.get_source().column_generation().ok_or_else(|| {
                        invalid(format!("{path}: missing generated-column policy"))
                    })?;
                    field.insert("column_identity", identity.encode());
                    ctx.primary_rectangle(v, role, &path)?
                } else {
                    ctx.numeric_or_positions(v, role, &path)?
                };
                (Kind::Numeric, v.name(), values)
            }
            PanelColumn::Category(v) => (
                Kind::Category,
                v.original_name(),
                ctx.category(v, role, &path)?,
            ),
            PanelColumn::Boolean(v) => (Kind::Boolean, v.name(), ctx.boolean(v, role, &path)?),
            PanelColumn::TextValues(v) => {
                (Kind::TextValues, v.name(), ctx.text_values(v, role, &path)?)
            }
            PanelColumn::EstimateStatus(v) => (
                Kind::EstimateStatus,
                v.field().1,
                capture_status(v, ctx, &path)?,
            ),
            PanelColumn::Measures(v, _) => {
                let cats = crate::CategoryValues::new("measure", v.iter().map(|m| m.as_str()))?;
                (Kind::Measures, "measure", ctx.category(&cats, role, &path)?)
            }
            PanelColumn::Date(v) => (Kind::Date, v.name(), ctx.temporal_dates(v, role, &path)?),
            PanelColumn::Instant(v) => {
                if let Some(reference) = v.cf_reference() {
                    field.insert("cf_time", Encode::encode(reference));
                }
                (
                    Kind::Instant,
                    v.name(),
                    ctx.temporal_instants(v, role, &path)?,
                )
            }
            PanelColumn::Duration(v) => {
                if v.unit() != DurationUnit::Nanosecond {
                    field.insert("duration_unit", v.unit().as_str().into());
                }
                (
                    Kind::Duration,
                    v.name(),
                    ctx.temporal_durations(v, role, &path)?,
                )
            }
            PanelColumn::Id(v) => (Kind::Id, v.name(), ctx.integer(v, role, &path)?),
        };
        field.insert("kind", kind.encode());
        field.insert(
            "key",
            portable_key(&column.key()).map_err(|e| e.with_prefix(&path))?,
        );
        field.insert(
            "values",
            if kind == Kind::EstimateStatus {
                values
            } else {
                with_value_name(values, name)
            },
        );
        fields.push(field);
    }
    if !fields.is_empty() {
        table.insert("fields", fields.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::{IntegerValues, SourceRows},
        layout::PanelPath,
        recipe::{resolve::Registry, Bindings},
        BooleanValues, NumericValues, Plot,
    };

    fn assert_private_assets_rejected(captured: &Item) {
        let reject = |key: &str, value: &str| {
            let mut private = captured.clone();
            private["recipe"]["plot"][key] = toml_edit::value(value.parse::<Value>().unwrap());
            DrawBlueprint::read(
                &private,
                "root.draw",
                None,
                &mut Inputs::default(),
                PanelDomain::Rows("root.rows"),
            )
            .err()
            .expect("reject file assets before reading Plot configuration")
            .to_string()
        };
        let tile = reject("fill", r#"{kind="tile",asset="local.png"}"#);
        assert!(tile.contains("local asset file"));
        let floating = reject("components", r#"[{placement={at=[0,0],asset="icon.svg"}}]"#);
        assert!(floating.contains("components[0].placement.asset"));
    }

    #[test]
    fn draw_fields_rebind_nullable_scalars_on_an_empty_parent_projection() -> Result<()> {
        let recipe = Plot::scatter(NumericValues::new("x", [0.]), NumericValues::new("y", [1.]))
            .get_recipe()?;
        let draw = PanelDraw::recipe(&recipe)
            .bind("x", PanelRole::X)?
            .bind("y", PanelRole::Y)?
            .boolean("x", BooleanValues::new("flag", [true]))
            .id("unit", IntegerValues::new("participant", [0.into()])?);
        let mut ctx = Capture::new();
        let empty =
            InputsBlueprint::capture(&PanelInputs::observations(1), "root.inputs", &mut ctx)?;
        let captured = Item::Value(DrawBlueprint::capture(
            &draw,
            "root.draw",
            "draw",
            &mut ctx,
        )?);
        assert_private_assets_rejected(&captured);
        let mut inputs = Inputs::default();
        let parent = InputsBlueprint::read(
            &Item::Value(empty),
            "root.inputs",
            None,
            &mut inputs,
            PanelDomain::Rows("root.rows"),
        )?;
        let draw = DrawBlueprint::read(
            &captured,
            "root.draw",
            None,
            &mut inputs,
            PanelDomain::Rows("root.rows"),
        )?;
        assert_eq!(inputs.bindings[1].role(), "root.draw.fields[1].values");
        let registry = Registry::read(Some(&Item::Table(ctx.bindings())))?;
        let ids = IntegerValues::nullable(
            "other",
            [
                Some(u128::MAX.into()),
                None,
                Some((-7).into()),
                Some((-7).into()),
            ],
        )?;
        let bindings = Bindings::new().bind("unit", &ids)?.bind(
            "x",
            BooleanValues::nullable("other", [None, Some(true), Some(false), None]),
        )?;
        let mut resolver = Resolver::new(&registry, &bindings, std::path::Path::new(""))?;
        let parent = parent.build(&mut resolver, 4, None)?;
        assert_eq!(parent.len(), 4);
        let base = parent
            .numeric(DataRole::X, NumericValues::new("a", [0.; 4]))?
            .numeric(DataRole::Y, NumericValues::new("b", [1.; 4]))?
            .source_rows(SourceRows::new([10, 11, 12, 13])?)?;
        let draw = draw.build(&mut resolver)?;
        let panel = draw
            .bind_inputs(&base)?
            .project_on(&base, PanelPath::root(), &[2, 0, 1, 3])?;
        assert_eq!(
            panel.boolean("x")?.iter().collect::<Vec<_>>(),
            [Some(false), None, Some(true), None]
        );
        assert_eq!(panel.key("x")?, "flag".into());
        let rebound = panel.id("unit")?;
        assert_eq!(rebound.name(), "participant");
        assert_eq!(rebound.get(1).flatten().unwrap().to_u128(), Some(u128::MAX));
        assert_eq!(rebound.get(0), rebound.get(3));
        assert_eq!(rebound.get(2), Some(None));
        assert_eq!(
            draw.generate(|| Ok(panel))?
                .data(DataRole::X)?
                .source_rows()
                .unwrap()
                .as_slice(),
            [12, 10, 11, 13]
        );
        Ok(())
    }
}
