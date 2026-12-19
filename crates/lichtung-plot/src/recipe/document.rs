use std::path::Path;

use toml_edit::{DocumentMut, InlineTable, Item, TableLike, Value};

use crate::{
    operation::{self, OperationOptions},
    Result, Theme,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    address::Address,
    capture::Capture,
    codec::{invalid, Codec},
    definitions, keys,
    resolve::{Registry, Resolver},
    section, source, BindingArguments, BindingInfo, BindingSource, BindingSourceInput, Bindings,
    PlotRecipeScope, Recipe, RecipeFigure, RecipeWarning, RECIPE_VERSION,
};

const ROOT_FIELDS: &[grammar::Field] = &[
    grammar::custom("recipe_version", true, |_| grammar::literal(RECIPE_VERSION)),
    grammar::optional::<Theme>("theme"),
    grammar::custom("plot", false, |ctx| {
        grammar::one_of([
            crate::builder::recipe::schema(ctx),
            crate::builder::recipe::style::schema(ctx, true),
        ])
    }),
    grammar::custom("canvas", false, |ctx| {
        grammar::one_of([
            crate::canvas::recipe::schema(ctx),
            crate::canvas::style::schema(ctx, true),
        ])
    }),
    grammar::custom("faceted", false, |ctx| {
        grammar::one_of([
            crate::canvas::faceted::recipe::schema(ctx),
            crate::canvas::faceted::style::schema(ctx, true),
        ])
    }),
    grammar::custom("bindings", false, binding_schema),
    grammar::custom(
        "definitions",
        false,
        |ctx| serde_json::json!({"type":"object","propertyNames":{"minLength":1},"additionalProperties":crate::composition::recipe::definition_schema(ctx)}),
    ),
    grammar::custom(
        "sources",
        false,
        |ctx| serde_json::json!({"type":"object","propertyNames":{"minLength":1},"additionalProperties":crate::composition::recipe::source_node_schema(ctx)}),
    ),
    grammar::custom("base", false, crate::composition::recipe::base_schema),
    grammar::custom("placements", false, |ctx| {
        grammar::array(crate::composition::recipe::placement_schema(ctx))
    }),
    grammar::custom(
        "composition",
        false,
        crate::composition::recipe::plan_schema,
    ),
    grammar::custom("output", false, super::run::schema),
];

fn binding_schema(ctx: &mut Schema) -> serde_json::Value {
    let named = grammar::one_of([grammar::object([], &[]), ctx.reference::<BindingSource>()]);
    grammar::one_of([
        source::file_source_schema(ctx),
        serde_json::json!({"type":"object","propertyNames":{"minLength":1},"additionalProperties":named}),
    ])
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let root = grammar::record(ctx, ROOT_FIELDS);
    grammar::with(
        root,
        serde_json::json!({
            "allOf":[
                {"oneOf":[
                    {"required":["plot"]},
                    {"required":["canvas"]},
                    {"required":["faceted"]},
                    {"allOf":[
                        {"not":{"anyOf":[{"required":["plot"]},{"required":["canvas"]},{"required":["faceted"]}]}},
                        {"anyOf":[{"required":["theme"]},{"required":["base"]},{"required":["placements"]}]}
                    ]}
                ]},
                {"dependentRequired":{"composition":["base"]}},
                {"if":{"required":["composition"],"properties":{"composition":{"required":["steps"]}}},"then":{"not":{"required":["placements"]}}},
                {"if":{"required":["base"],"properties":{"base":{"required":["native"],"properties":{"native":{"const":true}}}}},
                 "then":{"anyOf":[
                    {"required":["faceted"],"properties":{"faceted":{"properties":{"scope":{"not":{"const":"style"}}}}}},
                    {"required":["plot"],"properties":{"plot":{"properties":{"scope":{"not":{"const":"style"}}}}}},
                    {"required":["canvas"],"properties":{"canvas":{"properties":{"scope":{"not":{"const":"style"}}}}}}
                 ]}}
            ]
        }),
    )
}

impl Recipe {
    /// Ordered logical sources and their actual input requirements.
    pub fn bindings(&self) -> &[BindingInfo] {
        &self.bindings
    }

    /// Current unresolved original selections without reading any data.
    pub fn warnings(&self) -> &[RecipeWarning] {
        &self.warnings
    }

    /// Restore the native figure from the declared default sources.
    pub fn build(&self) -> Result<RecipeFigure> {
        self.build_with(&Bindings::new())
    }

    /// Restore from homogeneous inputs or a heterogeneous registry.
    pub fn build_with<M>(&self, bindings: impl BindingArguments<M>) -> Result<RecipeFigure> {
        self.build_with_operation(bindings, &OperationOptions::default())
    }

    /// Restore from the chosen inputs under a cancellable operation.
    pub fn build_with_operation<M>(
        &self,
        bindings: impl BindingArguments<M>,
        options: &OperationOptions,
    ) -> Result<RecipeFigure> {
        operation::run(options, || {
            bindings.with_bindings(|bindings| self.build_inner(bindings))
        })
    }

    pub(crate) fn build_inner(&self, bindings: &Bindings<'_>) -> Result<RecipeFigure> {
        if self.has_style_root() {
            return Err(invalid(
                "a style recipe must be applied to an existing figure",
            ));
        }
        if let Some(figure) = self
            .evaluate(bindings, super::graph::Request::Native)?
            .figure
        {
            return Ok(figure);
        }
        let fields = self.document.as_table();
        if self.is_composition_document() {
            return Err(invalid(
                "an independent composition requires build_document()",
            ));
        }
        if fields.get("theme").is_none() && fields.contains_key("placements") {
            return Err(invalid("a placement-only recipe requires placements()"));
        }
        self.theme().map(Box::new).map(RecipeFigure::Theme)
    }

    /// Check the declaration and its actual required input values.
    pub fn check(&self) -> Result<()> {
        self.check_with(&Bindings::new())
    }

    /// Check using explicit in-memory replacements.
    pub fn check_with<M>(&self, bindings: impl BindingArguments<M>) -> Result<()> {
        self.check_with_operation(bindings, &OperationOptions::default())
    }

    /// Validate adopted inputs and scientific preparation, freezing any scenes
    /// required by drawn selectors and text outlines.
    pub fn check_with_operation<M>(
        &self,
        bindings: impl BindingArguments<M>,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || {
            self.check_warnings()?;
            bindings.with_bindings(|bindings| super::composition::check_document(self, bindings))
        })
    }

    pub(crate) fn check_warnings(&self) -> Result<()> {
        if let Some(warning) = self.warnings.first() {
            return Err(invalid(format!(
                "{} (binding {:?}): {}",
                warning.field, warning.binding, warning.reason
            )));
        }
        Ok(())
    }

    /// Declare an independent logical binding with an optional default.
    pub fn add_binding(&mut self, name: &str, source: impl BindingSourceInput) -> Result<()> {
        self.edit_source(name, source.into_source(), true)
    }

    /// Replace the entire default without reading it.
    pub fn set_binding_source(
        &mut self,
        name: &str,
        source: impl BindingSourceInput,
    ) -> Result<()> {
        self.edit_source(name, source.into_source(), false)
    }

    fn edit_source(
        &mut self,
        name: &str,
        mut source: Option<BindingSource>,
        add: bool,
    ) -> Result<()> {
        if let Some(source) = &mut source {
            source.validate()?;
            source.rebase(&std::env::current_dir()?);
        }
        let mut registry = Registry::read(self.document.get("bindings"))?;
        if let Some((_, current)) = registry.entries.iter_mut().find(|(key, _)| key == name) {
            if add {
                return Err(invalid(format!("binding {name:?} already exists")));
            }
            *current = source;
        } else if add {
            registry.entries.push((name.to_owned(), source));
        } else {
            return Err(invalid(format!("undeclared binding {name:?}")));
        }
        let mut document = self.explicit_document()?;
        document["bindings"] = Item::Table(registry.encode());
        self.install(document)
    }

    /// Change one binding name and all of its actual references.
    pub fn rename_binding(&mut self, old: &str, new: &str) -> Result<()> {
        let mut registry = Registry::read(self.document.get("bindings"))?;
        registry.get(old)?;
        if old == new {
            return Ok(());
        }
        if new.is_empty() || registry.entries.iter().any(|(key, _)| key == new) {
            return Err(invalid("invalid or occupied new binding name"));
        }
        let mut document = self.explicit_document()?;
        for (name, source) in &mut registry.entries {
            if name == old {
                new.clone_into(name);
            }
            if let Some(BindingSource {
                source: source::Source::Reference { name, .. },
                ..
            }) = source
            {
                if name == old {
                    new.clone_into(name);
                }
            }
        }
        for binding in &self.bindings {
            for requirement in &binding.requirements {
                if requirement.is_direct() && requirement.reference.binding == old {
                    let mut reference = requirement.reference.clone();
                    new.clone_into(&mut reference.binding);
                    let address = Address::parse(&requirement.role)?;
                    if address.enclosing_use(self.document.as_item())?.is_none() {
                        address.set_reference(document.as_item_mut(), reference.encode())?;
                    }
                }
            }
        }
        definitions::rename_mappings(&mut document, old, new)?;
        document["bindings"] = Item::Table(registry.encode());
        self.install(document)
    }

    /// Replace one role's selection, keeping its source and other settings.
    pub fn set_selector(
        &mut self,
        role: &str,
        selector: impl Into<crate::data::BindingSelector>,
    ) -> Result<()> {
        let requirement = self
            .bindings
            .iter()
            .flat_map(|binding| &binding.requirements)
            .find(|requirement| requirement.is_direct() && requirement.role == role)
            .ok_or_else(|| invalid(format!("unknown data role {role:?}")))?;
        let mut reference = requirement.reference.clone();
        reference.selector = selector.into();
        let mut document = self.explicit_document()?;
        let address = Address::parse(role)?;
        if let Some(owner) = address.enclosing_use(self.document.as_item())? {
            let registry = Registry::read(self.document.get("bindings"))?;
            let expanded = self.expanded_document(&registry)?;
            let detached = owner.item(expanded.as_item())?.clone();
            *owner.item_mut(document.as_item_mut())? = detached;
        }
        address.set_reference(document.as_item_mut(), reference.encode())?;
        self.install(document)
    }

    pub(super) fn explicit_document(&self) -> Result<DocumentMut> {
        let mut document = self.document.clone();
        for binding in &self.bindings {
            for requirement in &binding.requirements {
                if !requirement.is_direct() {
                    continue;
                }
                let address = Address::parse(&requirement.role)?;
                if address.enclosing_use(self.document.as_item())?.is_none() {
                    address
                        .set_reference(document.as_item_mut(), requirement.reference.encode())?;
                }
            }
        }
        let registry = Registry::read(document.get("bindings"))?;
        if document.get("bindings").is_some() {
            document["bindings"] = Item::Table(registry.encode());
        }
        Ok(document)
    }

    pub(super) fn document_for_path(&self, path: &Path) -> Result<DocumentMut> {
        let mut document = self.document.clone();
        let destination = std::path::absolute(path)?;
        let new_base = destination
            .parent()
            .ok_or_else(|| invalid("recipe path has no directory"))?;
        if new_base != self.base {
            if let Some(bindings) = document.get("bindings") {
                let mut registry = Registry::read(Some(bindings))?;
                for (_, source) in &mut registry.entries {
                    if let Some(source) = source {
                        source.rebase(&self.base);
                    }
                }
                document = self.explicit_document()?;
                document["bindings"] = Item::Table(registry.encode());
            }
            rebase_document_assets(&mut document, &self.base)?;
        }
        Ok(document)
    }

    pub(super) fn install(&mut self, document: DocumentMut) -> Result<()> {
        let (bindings, warnings) = Self::inventory(&document)?;
        self.document = document;
        self.bindings = bindings;
        self.warnings = warnings;
        Ok(())
    }

    pub(super) fn inventory(
        document: &DocumentMut,
    ) -> Result<(Vec<BindingInfo>, Vec<RecipeWarning>)> {
        let root = document.as_item();
        let fields = grammar::record_fields(root, ROOT_FIELDS)?;
        let version = fields
            .get("recipe_version")
            .and_then(Item::as_str)
            .ok_or_else(|| invalid("missing recipe_version"))?;
        if version != RECIPE_VERSION {
            return Err(invalid(format!(
                "recipe_version must be {RECIPE_VERSION:?}, got {version:?}"
            )));
        }
        if let Some(theme) = fields.get("theme") {
            Theme::decode(theme, None).map_err(|error| error.with_prefix("theme"))?;
        }
        if fields.contains_key("faceted")
            && (fields.contains_key("plot") || fields.contains_key("canvas"))
        {
            return Err(invalid(
                "a Faceted root cannot be combined with a Plot or Canvas root",
            ));
        }
        if fields.contains_key("plot") && fields.contains_key("canvas") {
            return Err(invalid(
                "recipe cannot contain both a Plot and a Canvas root",
            ));
        }
        super::run::validate_output(fields.get("output"))?;
        let registry = Registry::read(fields.get("bindings"))?;
        let expanded = definitions::expand(document, &registry)?;
        let mut requirements = expanded.requirements;
        requirements.extend(figure_requirements(
            expanded.document.as_table(),
            &registry,
        )?);
        let document = expanded.document.as_ref();
        let mut bindings: Vec<_> = registry
            .entries
            .into_iter()
            .map(|(name, source)| BindingInfo {
                name,
                source,
                requirements: Vec::new(),
            })
            .collect();
        let mut warnings = Vec::new();
        for binding in &bindings {
            if let Some(source) = &binding.source {
                if source
                    .reference()
                    .is_some_and(|(_, selector)| keys::selector_pending(selector))
                {
                    warnings.push(RecipeWarning::new(
                        &format!("bindings.{}", binding.name()),
                        binding.name(),
                        "original key is still required",
                    ));
                }
            }
        }
        for requirement in requirements {
            for name in Address::parse(&requirement.role)?.group_bindings(document.as_item())? {
                if !bindings.iter().any(|binding| binding.name == name) {
                    return Err(invalid(format!(
                        "{}: undeclared binding {name:?}",
                        requirement.role
                    )));
                }
            }
            let binding = bindings
                .iter_mut()
                .find(|binding| binding.name == requirement.reference.binding)
                .ok_or_else(|| {
                    invalid(format!(
                        "{}: undeclared binding {:?}",
                        requirement.role, requirement.reference.binding
                    ))
                })?;
            if keys::selector_pending(&requirement.reference.selector) {
                warnings.push(RecipeWarning::new(
                    &requirement.role,
                    &binding.name,
                    "original key is still required",
                ));
            }
            binding.requirements.push(requirement);
        }
        add_indirect_requirements(&mut bindings)?;
        Ok((bindings, warnings))
    }

    pub(crate) fn from_plot(
        description: &crate::builder::PlotDescription,
        scope: PlotRecipeScope,
    ) -> Result<Self> {
        let mut context = Capture::new();
        let plot = match scope {
            PlotRecipeScope::Full => description.capture_recipe(&mut context, "plot")?,
            PlotRecipeScope::Style => description.capture_style(true)?,
        };
        Self::from_capture("plot", plot, context)
    }

    pub(crate) fn from_capture(root: &str, value: Value, context: Capture) -> Result<Self> {
        let mut fields = InlineTable::new();
        fields.insert(root, value);
        Self::from_capture_fields(fields, context)
    }

    pub(crate) fn from_capture_fields(fields: InlineTable, mut context: Capture) -> Result<Self> {
        let mut document = DocumentMut::new();
        document["recipe_version"] = toml_edit::value(RECIPE_VERSION);
        let declarations = context.bindings();
        if !declarations.is_empty() {
            document["bindings"] = Item::Table(declarations);
        }
        for (name, value) in fields {
            let item = match value {
                Value::InlineTable(value) => Item::Table(section(value)),
                value => Item::Value(value),
            };
            document[&name] = item;
        }
        // Only after sectioning do we know which owners remain inline.
        super::check_inline_depth(document.as_item(), 0)?;
        let (bindings, _) = Self::inventory(&document)?;
        let names = context.final_names();
        if names.iter().any(|(old, new)| old != new) {
            let lookup: std::collections::HashMap<_, _> = names
                .iter()
                .map(|(old, new)| (old.as_str(), new.as_str()))
                .collect();
            for binding in &bindings {
                let name = lookup[binding.name()];
                for requirement in binding
                    .requirements
                    .iter()
                    .filter(|requirement| requirement.is_direct())
                {
                    if name != binding.name() {
                        let mut reference = requirement.reference.clone();
                        name.clone_into(&mut reference.binding);
                        Address::parse(&requirement.role)?
                            .set_reference(document.as_item_mut(), reference.encode())?;
                    }
                }
            }
            document["bindings"] =
                Item::Table(context.binding_table(|name| lookup[name].to_owned()));
            for warning in &mut context.warnings {
                warning.binding = lookup[warning.binding.as_str()].to_owned();
            }
        }
        let (bindings, _) = Self::inventory(&document)?;
        Ok(Self {
            document,
            base: std::env::current_dir()?,
            bindings,
            warnings: context.warnings,
        })
    }
}

pub(super) enum FigureBlueprint {
    Plot(Box<crate::builder::recipe::Blueprint>),
    Canvas(Box<crate::canvas::recipe::Blueprint>),
    Faceted(Box<crate::canvas::faceted::recipe::Blueprint>),
}
impl FigureBlueprint {
    pub(super) fn read(
        fields: &dyn TableLike,
        fallback: Option<&str>,
        requirements: &mut super::declaration::Inputs,
    ) -> Result<Option<Self>> {
        if let Some(plot) = fields
            .get("plot")
            .filter(|item| !super::style::is_style(item))
        {
            return crate::builder::recipe::Blueprint::read(plot, "plot", fallback, requirements)
                .map(Box::new)
                .map(Self::Plot)
                .map(Some);
        }
        if let Some(canvas) = fields
            .get("canvas")
            .filter(|item| !super::style::is_style(item))
        {
            return crate::canvas::recipe::Blueprint::read(
                canvas,
                "canvas",
                fallback,
                requirements,
            )
            .map(Box::new)
            .map(Self::Canvas)
            .map(Some);
        }
        if let Some(item) = fields
            .get("faceted")
            .filter(|item| !super::style::is_style(item))
        {
            return crate::canvas::faceted::recipe::Blueprint::read(
                item,
                "faceted",
                fallback,
                requirements,
            )
            .map(Box::new)
            .map(Self::Faceted)
            .map(Some);
        }
        Ok(None)
    }
    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<RecipeFigure> {
        match self {
            Self::Plot(plot) => plot.build(resolver),
            Self::Canvas(canvas) => canvas.build(resolver).map(RecipeFigure::Canvas),
            Self::Faceted(root) => root.build(resolver).map(RecipeFigure::Faceted),
        }
    }
}

fn figure_requirements(
    fields: &dyn TableLike,
    registry: &Registry,
) -> Result<Vec<super::declaration::BindingRequirement>> {
    if let Some(plot) = fields
        .get("plot")
        .filter(|item| super::style::is_style(item))
    {
        crate::builder::recipe::style::PlotStyle::read(plot, "plot", true)?;
    }
    if let Some(canvas) = fields
        .get("canvas")
        .filter(|item| super::style::is_style(item))
    {
        crate::canvas::style::CanvasStyle::read(canvas, "canvas", true)?;
    }
    if let Some(item) = fields
        .get("faceted")
        .filter(|item| super::style::is_style(item))
    {
        crate::canvas::faceted::style::FacetedStyle::read(item, "faceted", true)?;
    }
    let graph = super::graph::SourceGraphBlueprint::read(fields, registry.default.as_deref())?;
    if !fields.contains_key("base")
        && !fields.contains_key("placements")
        && !["plot", "canvas", "faceted", "theme"]
            .iter()
            .any(|name| fields.contains_key(name))
    {
        return Err(invalid(
            "recipe requires a native figure, independent theme, composition or placement list",
        ));
    }
    Ok(graph.requirements())
}

fn array_count(item: &Item) -> Result<usize> {
    item.as_array()
        .map(toml_edit::Array::len)
        .or_else(|| item.as_array_of_tables().map(toml_edit::ArrayOfTables::len))
        .ok_or_else(|| invalid("expected an ordered declaration list"))
}

fn rebase_asset_string(asset: &mut Item, base: &Path) -> Result<()> {
    if let Some(path) = asset.as_str() {
        let path = super::source::rebase(Path::new(path), base);
        *asset = toml_edit::value(
            path.to_str()
                .ok_or_else(|| invalid("asset path requires Unicode"))?,
        );
    }
    Ok(())
}

fn rebase_paint_assets(item: &mut Item, base: &Path) -> Result<()> {
    let Some(fields) = item.as_table_like_mut() else {
        return Ok(());
    };
    if fields.get("kind").and_then(Item::as_str) == Some("tile_image") {
        if let Some(asset) = fields.get_mut("asset") {
            rebase_asset_string(asset, base)?;
        }
    }
    if let Some(el) = fields.get_mut("element") {
        rebase_element_assets(el, base)?;
    }
    if let Some(paint) = fields.get_mut("paint") {
        rebase_paint_assets(paint, base)?;
    }
    Ok(())
}

fn rebase_element_assets(item: &mut Item, base: &Path) -> Result<()> {
    let Some(fields) = item.as_table_like_mut() else {
        return Ok(());
    };
    if let Some(layer) = fields.get_mut("layer") {
        rebase_layer_assets(layer, base)?;
    }
    if fields.get("kind").and_then(Item::as_str) == Some("image_asset") {
        if let Some(asset) = fields.get_mut("asset") {
            rebase_asset_string(asset, base)?;
        }
    }
    for paint_key in ["fill", "stroke", "point_outline"] {
        if let Some(paint) = fields.get_mut(paint_key) {
            rebase_paint_assets(paint, base)?;
        }
    }
    if let Some(symbol) = fields.get_mut("symbol") {
        rebase_element_assets(symbol, base)?;
    }
    if let Some(children) = fields.get_mut("children") {
        if let Ok(len) = array_count(children) {
            for index in 0..len {
                if let Some(child) = children.get_mut(index) {
                    rebase_element_assets(child, base)?;
                }
            }
        }
    }
    Ok(())
}

fn rebase_plot_assets(item: &mut Item, base: &Path) -> Result<()> {
    let Some(fields) = item.as_table_like_mut() else {
        return Ok(());
    };
    if let Some(items) = fields.get_mut("components") {
        for i in 0..array_count(items)? {
            crate::operation::check()?;
            let rail = &mut items[i];
            if let Some(placement) = rail
                .as_table_like_mut()
                .and_then(|r| r.get_mut("placement"))
            {
                rebase_content_assets(placement, base)?;
            } else {
                rebase_content_assets(rail, base)?;
            }
        }
    }
    if let Some(insets) = fields.get_mut("insets") {
        rebase_placement_assets(insets, base)?;
    }
    if let Some(layers) = fields.get_mut("added_layers") {
        if let Ok(len) = array_count(layers) {
            for index in 0..len {
                rebase_layer_assets(&mut layers[index], base)?;
            }
        }
    }
    Ok(())
}

fn rebase_layer_assets(item: &mut Item, base: &Path) -> Result<()> {
    let Some(layer) = item.as_table_like_mut() else {
        return Ok(());
    };
    if let Some(elements) = layer.get_mut("elements") {
        for index in 0..array_count(elements)? {
            crate::operation::check()?;
            rebase_element_assets(&mut elements[index], base)?;
        }
    }
    if let Some(sub_plot) = layer.get_mut("plot") {
        rebase_plot_assets(sub_plot, base)?;
    }
    Ok(())
}

fn rebase_content_assets(item: &mut Item, base: &Path) -> Result<()> {
    let fields = item
        .as_table_like_mut()
        .ok_or_else(|| invalid("expected a content declaration"))?;
    if let Some(asset) = fields.get_mut("asset") {
        rebase_asset_string(asset, base)?;
    }
    if let Some(element) = fields.get_mut("element") {
        rebase_element_assets(element, base)?;
    }
    if let Some(layer) = fields.get_mut("layer") {
        rebase_layer_assets(layer, base)?;
    }
    if let Some(plot) = fields.get_mut("plot") {
        rebase_plot_assets(plot, base)?;
    }
    for name in ["canvas", "faceted"] {
        if let Some(owner) = fields.get_mut(name) {
            rebase_panel_assets(owner, base)?;
        }
    }
    Ok(())
}

fn rebase_placement_assets(items: &mut Item, base: &Path) -> Result<()> {
    for index in 0..array_count(items)? {
        let item = items
            .get_mut(index)
            .ok_or_else(|| invalid("invalid ordered content declaration"))?;
        rebase_content_assets(item, base)?;
    }
    Ok(())
}

fn rebase_panel_assets(item: &mut Item, base: &Path) -> Result<()> {
    if let Some(panels) = item
        .as_table_like_mut()
        .and_then(|fields| fields.get_mut("panels"))
    {
        rebase_placement_assets(panels, base)?;
    }
    Ok(())
}

// Visit inline graphics in the validated declarations, including unused
// definitions. Legend symbols occur in both standalone guides and nested
// content edits. Only a symbol part of kind "image" owns an asset path.
fn rebase_graphic_assets(item: &mut Item, base: &Path, in_runs: bool) -> Result<()> {
    crate::operation::check()?;
    if let Some(fields) = item.as_table_like_mut() {
        if in_runs {
            if let Some(asset) = fields
                .get_mut("formula")
                .and_then(Item::as_table_like_mut)
                .and_then(|f| f.get_mut("asset"))
            {
                rebase_asset_string(asset, base)?;
                return Ok(());
            }
        }
        for (key, child) in fields.iter_mut() {
            let list = child.is_array() || child.is_array_of_tables();
            if key.get() == "symbol" && list {
                for index in 0..array_count(child)? {
                    crate::operation::check()?;
                    let part = &mut child[index];
                    if part.get("kind").and_then(Item::as_str) == Some("image") {
                        if let Some(asset) = part.get_mut("asset") {
                            rebase_asset_string(asset, base)?;
                        }
                    }
                }
                continue;
            }
            let runs = in_runs || (key.get() == "runs" && list);
            rebase_graphic_assets(child, base, runs)?;
        }
    } else if item.is_array() || item.is_array_of_tables() {
        for index in 0..array_count(item)? {
            rebase_graphic_assets(&mut item[index], base, in_runs)?;
        }
    }
    Ok(())
}

fn rebase_document_assets(document: &mut DocumentMut, base: &Path) -> Result<()> {
    rebase_graphic_assets(document.as_item_mut(), base, false)?;
    if let Some(output) = document.get_mut("output") {
        super::run::rebase_output(output, base)?;
    }
    if let Some(plot) = document.get_mut("plot") {
        rebase_plot_assets(plot, base)?;
    }
    if let Some(library) = document
        .get_mut("definitions")
        .and_then(Item::as_table_like_mut)
    {
        for (_, definition) in library.iter_mut() {
            rebase_content_assets(definition, base)?;
        }
    }
    if let Some(sources) = document
        .get_mut("sources")
        .and_then(Item::as_table_like_mut)
    {
        for (_, node) in sources.iter_mut() {
            if let Some(source) = node.as_table_like_mut().and_then(|n| n.get_mut("base")) {
                rebase_content_assets(source, base)?;
                if let Some(placements) = node
                    .as_table_like_mut()
                    .and_then(|n| n.get_mut("placements"))
                {
                    rebase_placement_assets(placements, base)?;
                }
            } else {
                rebase_content_assets(node, base)?;
            }
        }
    }
    for name in ["canvas", "faceted"] {
        if let Some(root) = document.get_mut(name) {
            rebase_panel_assets(root, base)?;
        }
    }
    if let Some(source) = document.get_mut("base") {
        rebase_content_assets(source, base)?;
    }
    if let Some(placements) = document.get_mut("placements") {
        rebase_placement_assets(placements, base)?;
    }
    if let Some(steps) = document
        .get_mut("composition")
        .and_then(Item::as_table_like_mut)
        .and_then(|fields| fields.get_mut("steps"))
    {
        for index in 0..array_count(steps)? {
            let step = steps
                .get_mut(index)
                .and_then(Item::as_table_like_mut)
                .ok_or_else(|| invalid("invalid composition step"))?;
            if let Some(placements) = step.get_mut("placements") {
                rebase_placement_assets(placements, base)?;
            }
        }
    }
    Ok(())
}

fn add_indirect_requirements(bindings: &mut [BindingInfo]) -> Result<()> {
    let direct = bindings
        .iter()
        .flat_map(|binding| &binding.requirements)
        .cloned()
        .collect::<Vec<_>>();
    for mut requirement in direct {
        let mut name = requirement.reference.binding.clone();
        loop {
            crate::operation::check()?;
            let Some((parent, selector)) = bindings
                .iter()
                .find(|binding| binding.name == name)
                .and_then(|binding| binding.source.as_ref())
                .and_then(BindingSource::reference)
                .map(|(name, selector)| (name.to_owned(), selector.clone()))
            else {
                break;
            };
            requirement.upstream.insert(0, (parent.clone(), selector));
            bindings
                .iter_mut()
                .find(|binding| binding.name == parent)
                .expect("validated default reference")
                .requirements
                .push(requirement.clone());
            name = parent;
        }
    }
    Ok(())
}

impl<K: crate::kind::Marker> crate::Plot<K> {
    /// Extract the native declaration and original binding requirements.
    pub fn get_recipe(&self) -> Result<Recipe> {
        self.get_recipe_with_operation(&OperationOptions::default())
    }

    /// Extract the declaration under one cancellable operation.
    pub fn get_recipe_with_operation(&self, options: &OperationOptions) -> Result<Recipe> {
        self.get_recipe_with_scope_and_operation(PlotRecipeScope::Full, options)
    }

    /// Capture the requested full or visual declaration.
    pub fn get_recipe_with_scope(&self, scope: PlotRecipeScope) -> Result<Recipe> {
        self.get_recipe_with_scope_and_operation(scope, &OperationOptions::default())
    }

    /// Capture a selected declaration under one cancellable operation.
    pub fn get_recipe_with_scope_and_operation(
        &self,
        scope: PlotRecipeScope,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        operation::run(options, || Recipe::from_plot(self.description(), scope))
    }

    /// Write the declaration and return that same independent Recipe.
    pub fn recipe(&self, path: impl AsRef<Path>) -> Result<Recipe> {
        self.recipe_with_operation(path, &OperationOptions::default())
    }

    /// Extract and write the declaration under one operation.
    pub fn recipe_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        self.recipe_with_scope_and_operation(path, PlotRecipeScope::Full, options)
    }

    /// Write the chosen declaration and return that same independent Recipe.
    pub fn recipe_with_scope(
        &self,
        path: impl AsRef<Path>,
        scope: PlotRecipeScope,
    ) -> Result<Recipe> {
        self.recipe_with_scope_and_operation(path, scope, &OperationOptions::default())
    }

    /// Extract and atomically write a selected declaration under one operation.
    pub fn recipe_with_scope_and_operation(
        &self,
        path: impl AsRef<Path>,
        scope: PlotRecipeScope,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        operation::run(options, || {
            let recipe = Recipe::from_plot(self.description(), scope)?;
            recipe.write_document(path.as_ref())?;
            Ok(recipe)
        })
    }
}
