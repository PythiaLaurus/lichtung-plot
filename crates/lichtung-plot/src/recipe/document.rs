use std::path::Path;

use toml_edit::{DocumentMut, InlineTable, Item, TableLike, Value};

use crate::{
    operation::{self, OperationOptions},
    Result, Theme,
};

use super::{
    capture::Capture,
    codec::{invalid, table, Codec},
    keys,
    resolve::{Registry, Resolver},
    section, source, BindingArguments, BindingInfo, BindingSource, BindingSourceInput, Bindings,
    PlotRecipeScope, Recipe, RecipeFigure, RecipeWarning, RECIPE_VERSION,
};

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
        let fields = self.document.as_table();
        let registry = Registry::read(fields.get("bindings"))?;
        registry.validate_in_memory(bindings)?;
        let mut requirements = Vec::new();
        if let Some(figure) =
            FigureBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?
        {
            let mut resolver = Resolver::new(&registry, bindings, &self.base)?;
            resolver.reserve_tokens(&requirements)?;
            return figure.build(&mut resolver);
        }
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

    /// Validate actual adopted inputs and font-independent scientific preparation.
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
                    set_reference(&mut document, &requirement.role, reference.encode())?;
                }
            }
        }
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
        set_reference(&mut document, role, reference.encode())?;
        self.install(document)
    }

    fn explicit_document(&self) -> Result<DocumentMut> {
        let mut document = self.document.clone();
        for binding in &self.bindings {
            for requirement in &binding.requirements {
                if !requirement.is_direct() {
                    continue;
                }
                set_reference(
                    &mut document,
                    &requirement.role,
                    requirement.reference.encode(),
                )?;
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

    fn install(&mut self, document: DocumentMut) -> Result<()> {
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
        let fields = table(
            root,
            &[
                "recipe_version",
                "theme",
                "plot",
                "canvas",
                "bindings",
                "base",
                "placements",
                "composition",
            ],
        )?;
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
        if fields.contains_key("plot") && fields.contains_key("canvas") {
            return Err(invalid(
                "recipe cannot contain both a Plot and a Canvas root",
            ));
        }
        let registry = Registry::read(fields.get("bindings"))?;
        let requirements = figure_requirements(fields, &registry)?;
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
            for name in group_bindings(document, &requirement.role)? {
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
                        set_reference(&mut document, &requirement.role, reference.encode())?;
                    }
                }
            }
            let mut fields = toml_edit::Table::new();
            for (_, name) in &names {
                fields.insert(name, Item::Table(toml_edit::Table::new()));
            }
            document["bindings"] = Item::Table(fields);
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

pub(super) fn native_root(fields: &dyn TableLike) -> bool {
    ["plot", "canvas"]
        .iter()
        .filter_map(|name| fields.get(name))
        .any(|item| !super::style::is_style(item))
}

pub(super) enum FigureBlueprint {
    Plot(crate::builder::recipe::Blueprint),
    Canvas(Box<crate::canvas::recipe::Blueprint>),
}
impl FigureBlueprint {
    pub(super) fn read(
        fields: &dyn TableLike,
        fallback: Option<&str>,
        requirements: &mut Vec<super::BindingRequirement>,
    ) -> Result<Option<Self>> {
        if let Some(plot) = fields
            .get("plot")
            .filter(|item| !super::style::is_style(item))
        {
            return crate::builder::recipe::Blueprint::read(plot, "plot", fallback, requirements)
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
        Ok(None)
    }
    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<RecipeFigure> {
        match self {
            Self::Plot(plot) => plot.build(resolver),
            Self::Canvas(canvas) => canvas.build(resolver).map(RecipeFigure::Canvas),
        }
    }
}

fn figure_requirements(
    fields: &dyn TableLike,
    registry: &Registry,
) -> Result<Vec<super::declaration::BindingRequirement>> {
    use crate::composition::recipe::{BaseBlueprint, StepBlueprint};
    let mut requirements = Vec::new();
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
    let fallback = registry.default.as_deref();
    FigureBlueprint::read(fields, fallback, &mut requirements)?;
    let base = BaseBlueprint::read(fields, native_root(fields), fallback, &mut requirements)?;
    let steps = StepBlueprint::read(fields, fallback, &mut requirements)?;
    if base.is_none()
        && steps.is_empty()
        && !["plot", "canvas", "theme"]
            .iter()
            .any(|name| fields.contains_key(name))
    {
        return Err(invalid(
            "recipe requires a native figure, independent theme, composition or placement list",
        ));
    }
    Ok(requirements)
}

fn array_count(item: &Item) -> Result<usize> {
    item.as_array()
        .map(toml_edit::Array::len)
        .or_else(|| item.as_array_of_tables().map(toml_edit::ArrayOfTables::len))
        .ok_or_else(|| invalid("expected an ordered declaration list"))
}

fn rebase_content_assets(item: &mut Item, base: &Path) -> Result<()> {
    let fields = item
        .as_table_like_mut()
        .ok_or_else(|| invalid("expected a content declaration"))?;
    if let Some(asset) = fields.get_mut("asset") {
        if let Some(path) = asset.as_str() {
            let path = super::source::rebase(Path::new(path), base);
            *asset = toml_edit::value(
                path.to_str()
                    .ok_or_else(|| invalid("asset path requires Unicode"))?,
            );
        }
    }
    if let Some(canvas) = fields.get_mut("canvas") {
        rebase_canvas_assets(canvas, base)?;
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

fn rebase_canvas_assets(item: &mut Item, base: &Path) -> Result<()> {
    if let Some(panels) = item
        .as_table_like_mut()
        .and_then(|fields| fields.get_mut("panels"))
    {
        rebase_placement_assets(panels, base)?;
    }
    Ok(())
}

fn rebase_document_assets(document: &mut DocumentMut, base: &Path) -> Result<()> {
    if let Some(canvas) = document.get_mut("canvas") {
        rebase_canvas_assets(canvas, base)?;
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

enum RolePart<'a> {
    Field(&'a str),
    Index(usize),
}

// Role paths are emitted by the same declaration groups that consume them.
// Array indices address actual declarations, not source rows or panel cells.
fn role_parts(role: &str) -> Result<Vec<RolePart<'_>>> {
    let mut parts = Vec::new();
    for part in role.split('.') {
        let mut fields = part.split('[');
        let name = fields
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| invalid("empty role field"))?;
        parts.push(RolePart::Field(name));
        for index in fields {
            let index = index
                .strip_suffix(']')
                .and_then(|index| index.parse::<usize>().ok())
                .ok_or_else(|| invalid(format!("invalid role address {role:?}")))?;
            parts.push(RolePart::Index(index));
        }
    }
    Ok(parts)
}

fn group_bindings<'a>(document: &'a DocumentMut, role: &str) -> Result<Vec<&'a str>> {
    let mut names = Vec::new();
    let mut item = document.as_item();
    let mut parts = role_parts(role)?.into_iter().peekable();
    while let Some(part) = parts.next() {
        let next = match part {
            RolePart::Field(name) => {
                let fields = item
                    .as_table_like()
                    .ok_or_else(|| invalid(format!("invalid role path {role:?}")))?;
                if let Some(name) = fields.get("binding").and_then(Item::as_str) {
                    names.push(name);
                }
                if parts.peek().is_none() {
                    break;
                }
                fields.get(name)
            }
            RolePart::Index(index) => item.get(index),
        };
        item = next.ok_or_else(|| invalid(format!("invalid role path {role:?}")))?;
    }
    Ok(names)
}

fn set_reference(document: &mut DocumentMut, role: &str, value: Value) -> Result<()> {
    let mut item = document.as_item_mut();
    let mut parts = role_parts(role)?.into_iter().peekable();
    while let Some(part) = parts.next() {
        let next = match part {
            RolePart::Field(name) => {
                let fields = item
                    .as_table_like_mut()
                    .ok_or_else(|| invalid(format!("invalid role path {role:?}")))?;
                fields.remove("binding");
                if parts.peek().is_none() {
                    fields.insert(name, Item::Value(value));
                    return Ok(());
                }
                fields.get_mut(name)
            }
            RolePart::Index(index) => item.get_mut(index),
        };
        item = next.ok_or_else(|| invalid(format!("invalid role path {role:?}")))?;
    }
    Err(invalid("role path does not select a data field"))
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
