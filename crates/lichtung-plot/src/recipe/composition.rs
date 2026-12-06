//! The distinct dependency closures of an independent composition and a placement list.

use crate::{
    composition::{
        recipe::{
            build_plan_from_frozen, build_plan_with_sources, BaseBlueprint, SourceGraphBlueprint,
            StepBlueprint,
        },
        CompositionPlan, CompositionSource, Placement,
    },
    operation::{self, OperationOptions},
    Result,
};

use super::{
    codec::invalid,
    declaration::BindingRequirement,
    document::{native_root, FigureBlueprint},
    resolve::{Registry, Resolver},
    BindingArguments, Bindings, Recipe,
};

/// A rebuilt document that owns more than the ordinary single native figure.
#[derive(Clone)]
#[non_exhaustive]
pub enum RecipeDocument {
    /// An independent, repeatable composition declaration.
    Composition(CompositionPlan),
}

impl Recipe {
    pub(super) fn layout_source(&self, bindings: &Bindings<'_>) -> Result<CompositionSource> {
        let registry = Registry::read(self.document.get("bindings"))?;
        let document = self.expanded_document(&registry)?;
        let fields = document.as_table();
        let mut requirements = Vec::new();
        let base = BaseBlueprint::read(
            fields,
            native_root(fields),
            registry.default.as_deref(),
            &mut requirements,
        )?;
        if let Some(BaseBlueprint::Content(source)) = base {
            if !source.permits_native_layout() {
                return Err(invalid("layout action requires an editable native base"));
            }
            let mut resolver = Resolver::new(&registry, bindings, &self.base)?;
            resolver.reserve_tokens(&requirements)?;
            return source.build(&mut resolver);
        }
        let figure = FigureBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?
            .ok_or_else(|| invalid("layout action requires an editable native base"))?;
        let mut resolver = Resolver::new(&registry, bindings, &self.base)?;
        resolver.reserve_tokens(&requirements)?;
        CompositionSource::try_from(&figure.build(&mut resolver)?)
    }

    /// Restore the independent document using its declared default sources.
    pub fn build_document(&self) -> Result<RecipeDocument> {
        self.build_document_with(&Bindings::new())
    }

    /// Restore an independent document, including a mixed document's
    /// explicitly selected composition base and placement steps.
    pub fn build_document_with<M>(
        &self,
        bindings: impl BindingArguments<M>,
    ) -> Result<RecipeDocument> {
        self.build_document_with_operation(bindings, &OperationOptions::default())
    }

    /// Restore the independent document under one cancellable operation.
    pub fn build_document_with_operation<M>(
        &self,
        bindings: impl BindingArguments<M>,
        options: &OperationOptions,
    ) -> Result<RecipeDocument> {
        self.composition_with_operation(bindings, options)
            .map(RecipeDocument::Composition)
    }

    /// Restore the composition declaration using its default sources.
    pub fn composition(&self) -> Result<CompositionPlan> {
        self.composition_with(&Bindings::new())
    }

    /// Restore the actual base and ordered placements with explicit inputs.
    pub fn composition_with<M>(
        &self,
        bindings: impl BindingArguments<M>,
    ) -> Result<CompositionPlan> {
        self.composition_with_operation(bindings, &OperationOptions::default())
    }

    /// Restore the composition's own dependency closure under one operation.
    pub fn composition_with_operation<M>(
        &self,
        bindings: impl BindingArguments<M>,
        options: &OperationOptions,
    ) -> Result<CompositionPlan> {
        operation::run(options, || {
            bindings.with_bindings(|bindings| self.composition_inner(bindings))
        })
    }

    pub(crate) fn composition_inner(&self, bindings: &Bindings<'_>) -> Result<CompositionPlan> {
        let registry = Registry::read(self.document.get("bindings"))?;
        let document = self.expanded_document(&registry)?;
        let fields = document.as_table();
        registry.validate_in_memory(bindings)?;
        let mut requirements = Vec::new();
        let base = BaseBlueprint::read(
            fields,
            native_root(fields),
            registry.default.as_deref(),
            &mut requirements,
        )?
        .ok_or_else(|| invalid("recipe has no declared composition base"))?;
        let sources =
            SourceGraphBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?;
        let steps = StepBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?;
        let mut ext: Vec<String> = steps
            .iter()
            .flat_map(StepBlueprint::drawn_dependencies)
            .map(str::to_owned)
            .collect();
        let base_drawn_dep = base.drawn_dependency().map(str::to_owned);
        if let Some(ref dep) = base_drawn_dep {
            if dep == "base" {
                return Err(invalid(
                    "drawn source dependency cycle detected: base -> base",
                ));
            }
            if sources.depends_on_base() {
                return Err(invalid(format!(
                    "drawn source dependency cycle detected: base -> {dep} -> ... -> base"
                )));
            }
            ext.push(dep.clone());
        }
        let ext_refs: Vec<&str> = ext.iter().map(String::as_str).collect();
        let _ = sources.validate_acyclic(&ext_refs)?;
        let root = if matches!(base, BaseBlueprint::NativeRoot) {
            FigureBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?
        } else {
            None
        };
        let mut resolver = Resolver::new(&registry, bindings, &self.base)?;
        resolver.reserve_tokens(&requirements)?;
        let root = root
            .map(|root| root.build(&mut resolver))
            .transpose()?
            .as_ref()
            .map(CompositionSource::try_from)
            .transpose()?;
        if base_drawn_dep.is_some() {
            let src_refs: Vec<&str> = ext_refs.iter().copied().filter(|&d| d != "base").collect();
            let frozen = sources.evaluate(None, &src_refs, &mut resolver)?;
            let base = base.build_with_drawn(root, &mut resolver, &frozen)?;
            return build_plan_from_frozen(base, steps, frozen, &mut resolver);
        }
        let base = base.build(root, &mut resolver)?;
        build_plan_with_sources(base, steps, sources, &mut resolver)
    }

    /// Restore a single ordered placement list without adopting any base input.
    pub fn placements(&self) -> Result<Vec<Placement>> {
        self.placements_with(&Bindings::new())
    }

    /// Restore a placement list with explicit input replacements.
    pub fn placements_with<M>(&self, bindings: impl BindingArguments<M>) -> Result<Vec<Placement>> {
        self.placements_with_operation(bindings, &OperationOptions::default())
    }

    /// Restore only the placement list's dependencies under one operation.
    pub fn placements_with_operation<M>(
        &self,
        bindings: impl BindingArguments<M>,
        options: &OperationOptions,
    ) -> Result<Vec<Placement>> {
        operation::run(options, || {
            bindings.with_bindings(|bindings| {
                let registry = Registry::read(self.document.get("bindings"))?;
                let document = self.expanded_document(&registry)?;
                let fields = document.as_table();
                if !fields.contains_key("placements")
                    && fields
                        .get("composition")
                        .is_none_or(|item| item.get("steps").is_none())
                {
                    return Err(invalid("recipe has no ordered placement list"));
                }
                registry.validate_in_memory(bindings)?;
                let mut requirements = Vec::new();
                let sources = SourceGraphBlueprint::read(
                    fields,
                    registry.default.as_deref(),
                    &mut requirements,
                )?;
                let mut steps =
                    StepBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?;
                if steps.len() != 1 {
                    return Err(invalid(
                        "a chained composition has separate placement steps; use composition()",
                    ));
                }
                let ext: Vec<String> = steps[0].drawn_dependencies().map(str::to_owned).collect();
                let ext_refs: Vec<&str> = ext.iter().map(String::as_str).collect();
                let _ = sources.validate_acyclic(&ext_refs)?;
                let mut resolver = Resolver::new(&registry, bindings, &self.base)?;
                resolver.reserve_tokens(&requirements)?;
                if !sources.is_empty() || !ext_refs.is_empty() {
                    let frozen = sources.evaluate(None, &ext_refs, &mut resolver)?;
                    steps
                        .remove(0)
                        .placements_with_drawn(&mut resolver, &frozen)
                } else {
                    steps.remove(0).placements(&mut resolver)
                }
            })
        })
    }

    /// Identify a standalone composition for a dynamic-language binding.
    #[doc(hidden)]
    pub fn is_composition_document(&self) -> bool {
        self.document.get("base").is_some()
            && self.document.get("plot").is_none()
            && self.document.get("canvas").is_none()
    }
}

pub(super) fn check_document(recipe: &Recipe, bindings: &Bindings<'_>) -> Result<()> {
    let registry = Registry::read(recipe.document.get("bindings"))?;
    let document = recipe.expanded_document(&registry)?;
    let fields = document.as_table();
    registry.validate_in_memory(bindings)?;
    let mut requirements = Vec::<BindingRequirement>::new();
    let figure = FigureBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?;
    let base = BaseBlueprint::read(
        fields,
        native_root(fields),
        registry.default.as_deref(),
        &mut requirements,
    )?;
    let sources =
        SourceGraphBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?;
    let steps = StepBlueprint::read(fields, registry.default.as_deref(), &mut requirements)?;
    let mut ext: Vec<String> = steps
        .iter()
        .flat_map(StepBlueprint::drawn_dependencies)
        .map(str::to_owned)
        .collect();
    let base_drawn_dep = base
        .as_ref()
        .and_then(BaseBlueprint::drawn_dependency)
        .map(str::to_owned);
    if let Some(ref dep) = base_drawn_dep {
        if dep == "base" {
            return Err(invalid(
                "drawn source dependency cycle detected: base -> base",
            ));
        }
        if sources.depends_on_base() {
            return Err(invalid(format!(
                "drawn source dependency cycle detected: base -> {dep} -> ... -> base"
            )));
        }
        ext.push(dep.clone());
    }
    let ext_refs: Vec<&str> = ext.iter().map(String::as_str).collect();
    let _ = sources.validate_acyclic(&ext_refs)?;
    let mut resolver = Resolver::new(&registry, bindings, &recipe.base)?;
    resolver.reserve_tokens(&requirements)?;
    let figure = figure
        .map(|figure| figure.build(&mut resolver))
        .transpose()?;
    if matches!(base, Some(BaseBlueprint::NativeRoot)) {
        let root = figure
            .as_ref()
            .map(CompositionSource::try_from)
            .transpose()?;
        let base = base
            .expect("selected native root")
            .build(root, &mut resolver)?;
        return build_plan_with_sources(base, steps, sources, &mut resolver)?
            .check_recipe_science();
    }
    if let Some(figure) = &figure {
        figure.check_science()?;
    }
    if let Some(base) = base {
        if base_drawn_dep.is_some() {
            let src_refs: Vec<&str> = ext_refs.iter().copied().filter(|&d| d != "base").collect();
            let frozen = sources.evaluate(None, &src_refs, &mut resolver)?;
            let base = base.build_with_drawn(None, &mut resolver, &frozen)?;
            build_plan_from_frozen(base, steps, frozen, &mut resolver)?.check_recipe_science()
        } else {
            let base = base.build(None, &mut resolver)?;
            build_plan_with_sources(base, steps, sources, &mut resolver)?.check_recipe_science()
        }
    } else if !sources.is_empty() || !ext_refs.is_empty() {
        let frozen = sources.evaluate(None, &ext_refs, &mut resolver)?;
        for step in steps {
            for item in step.placements_with_drawn(&mut resolver, &frozen)? {
                item.check_recipe_science(None)?;
            }
        }
        Ok(())
    } else {
        for step in steps {
            step.check(&mut resolver)?;
        }
        Ok(())
    }
}
