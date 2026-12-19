//! The distinct dependency closures of an independent composition and a placement list.

use crate::{
    composition::{CompositionPlan, CompositionSource, Placement},
    operation::{self, OperationOptions},
    Result,
};

use super::{codec::invalid, graph::Request, BindingArguments, Bindings, Recipe};

/// A rebuilt document that owns more than the ordinary single native figure.
#[derive(Clone)]
#[non_exhaustive]
pub enum RecipeDocument {
    /// An independent, repeatable composition declaration.
    Composition(CompositionPlan),
    /// An ordered collection of independent publication occurrences.
    Pages(crate::output::Pages),
}

impl Recipe {
    pub(super) fn layout_source(&self, bindings: &Bindings<'_>) -> Result<CompositionSource> {
        let built = self.evaluate(bindings, Request::Layout)?;
        if let Some(base) = built.base {
            return Ok(base);
        }
        CompositionSource::try_from(&built.figure.expect("selected native root"))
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
        operation::run(options, || {
            bindings.with_bindings(|bindings| {
                if self.is_pages_document() {
                    self.pages_inner(bindings).map(RecipeDocument::Pages)
                } else {
                    self.composition_inner(bindings)
                        .map(RecipeDocument::Composition)
                }
            })
        })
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
        Ok(self
            .evaluate(bindings, Request::Composition)?
            .plan
            .expect("selected composition"))
    }

    /// Restore a single ordered placement list, adopting the base only if referenced.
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
                if self.document.get("placements").is_none()
                    && self
                        .document
                        .get("composition")
                        .is_none_or(|item| item.get("steps").is_none())
                {
                    return Err(invalid("recipe has no ordered placement list"));
                }
                Ok(self.evaluate(bindings, Request::Placements)?.placements)
            })
        })
    }

    /// Identify a standalone composition for a dynamic-language binding.
    #[doc(hidden)]
    pub fn is_composition_document(&self) -> bool {
        self.document.get("base").is_some()
            && self.document.get("plot").is_none()
            && self.document.get("canvas").is_none()
            && self.document.get("faceted").is_none()
    }
}

pub(super) fn check_document(recipe: &Recipe, bindings: &Bindings<'_>) -> Result<()> {
    let built = recipe.evaluate(bindings, Request::Check)?;
    if let Some(pages) = built.pages {
        for (i, page) in pages.pages.iter().enumerate() {
            operation::check()?;
            page.source
                .check_recipe_science(None)
                .map_err(|e| e.with_prefix(&format!("pages.items[{i}]")))?;
        }
    }
    if let Some(figure) = built.figure {
        figure.check_science()?;
    }
    if let Some(plan) = built.plan {
        return plan.check_recipe_science();
    }
    for item in built.placements {
        item.check_recipe_science(None)?;
    }
    Ok(())
}
