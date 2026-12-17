//! Drawing declarations for projected observations.

use std::sync::Arc;

use super::{panel::PanelField, DataSelector, IntegerValues, PanelData, PanelInputs};
use crate::{
    layout::FacetPlotSource,
    recipe::{panel::PanelRecipe, BindingRequirement, Recipe},
    BooleanValues, CategoryValues, Error, NumericValues, Plot, Result,
};

/// An explicit input set or numeric columns addressed by their native names.
pub trait IntoPanelInputs {
    /// Resolve all aliases and lengths before the first draw.
    fn into_panel_inputs(self) -> Result<PanelInputs>;
}

impl IntoPanelInputs for PanelInputs {
    fn into_panel_inputs(self) -> Result<PanelInputs> {
        Ok(self)
    }
}

impl<I: IntoIterator<Item = NumericValues>> IntoPanelInputs for I {
    fn into_panel_inputs(self) -> Result<PanelInputs> {
        self.into_iter()
            .try_fold(PanelInputs::new(), |inputs, column| {
                crate::operation::check()?;
                inputs.numeric(column.name().to_owned(), column)
            })
    }
}

/// Explicit source for one named binding of a panel recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelRole {
    /// The panel's numeric horizontal variable.
    X,
    /// The panel's numeric vertical variable.
    Y,
    /// The panel's numeric univariate variable.
    Value,
    /// Declared columns, selected by their original field keys.
    Data,
}

type Function = dyn Fn(&PanelData) -> Result<Plot> + Send + Sync;

#[derive(Clone)]
enum Factory {
    Function(Arc<Function>),
    Recipe(Arc<PanelRecipe>),
}

/// A reusable scientific drawing declaration for an immutable panel projection.
#[derive(Clone)]
pub struct PanelDraw {
    factory: Factory,
    fields: Vec<PanelField>,
    declaration: super::InstanceId,
}

impl PanelDraw {
    /// Capture a function without invoking it. A function is process-local:
    /// an exported file cannot reconstruct it from one of its outputs.
    pub fn function<S: FacetPlotSource>(
        f: impl Fn(&PanelData) -> Result<S> + Send + Sync + 'static,
    ) -> Self {
        Self {
            fields: Vec::new(),
            declaration: super::InstanceId::new(),
            factory: Factory::Function(Arc::new(move |panel| f(panel)?.into_facet_plot())),
        }
    }

    /// Snapshot a Full Plot recipe. Explicitly bind every required source
    /// before mounting; panel draws never fall back to file data.
    #[must_use]
    pub fn recipe(recipe: &Recipe) -> Self {
        Self {
            fields: Vec::new(),
            declaration: super::InstanceId::new(),
            factory: Factory::Recipe(Arc::new(PanelRecipe::new(recipe))),
        }
    }

    /// Connect a declared recipe binding to one panel role.
    pub fn bind(mut self, name: impl Into<String>, role: PanelRole) -> Result<Self> {
        let Factory::Recipe(recipe) = &mut self.factory else {
            return Err(Error::Data("bind requires a recipe panel draw".into()));
        };
        Arc::make_mut(recipe).bind(name.into(), role)?;
        self.declaration = super::InstanceId::new();
        Ok(self)
    }

    /// Original inner declaration, absent for process-local functions.
    pub fn get_recipe(&self) -> Option<&Recipe> {
        match &self.factory {
            Factory::Function(_) => None,
            Factory::Recipe(recipe) => Some(&recipe.recipe),
        }
    }

    /// Explicit mappings in declaration order, empty for a function.
    pub fn recipe_bindings(&self) -> &[(String, PanelRole)] {
        match &self.factory {
            Factory::Function(_) => &[],
            Factory::Recipe(recipe) => &recipe.bindings,
        }
    }

    /// Required panel sources and their actual recipe selection chains.
    /// Does not read any observations. A function has no recipe requirements.
    pub fn recipe_requirements(&self) -> Result<Vec<(PanelRole, &BindingRequirement)>> {
        match &self.factory {
            Factory::Function(_) => Ok(Vec::new()),
            Factory::Recipe(recipe) => recipe.requirements(),
        }
    }

    /// Attach an independent named numeric field, read as `s.numeric(alias)?`.
    #[must_use]
    pub fn numeric(mut self, alias: impl Into<DataSelector>, values: NumericValues) -> Self {
        self.push_field(PanelField::numeric(alias, values));
        self
    }

    /// Attach an independent named categorical field, retaining its raw keys.
    #[must_use]
    pub fn category(mut self, alias: impl Into<DataSelector>, values: CategoryValues) -> Self {
        self.push_field(PanelField::category(alias, values));
        self
    }

    /// Attach an independent nullable Boolean field.
    #[must_use]
    pub fn boolean(mut self, alias: impl Into<DataSelector>, values: BooleanValues) -> Self {
        self.push_field(PanelField::boolean(alias, values));
        self
    }

    /// Attach an independent exact integer field without passing through `f64`.
    #[must_use]
    pub fn id(mut self, alias: impl Into<DataSelector>, values: IntegerValues) -> Self {
        self.push_field(PanelField::id(alias, values));
        self
    }

    /// Clones retain a draw until an attachment or recipe binding changes.
    /// Equal-valued columns or two independently captured functions are not
    /// proof of the same declaration.
    pub(crate) fn same_declaration(&self, other: &Self) -> bool {
        self.declaration == other.declaration
    }

    fn push_field(&mut self, field: PanelField) {
        self.fields.push(field);
        self.declaration = super::InstanceId::new();
    }

    pub(crate) fn fields(&self) -> impl Iterator<Item = (DataSelector, &super::PanelColumn)> {
        self.fields
            .iter()
            .map(|field| (field.key.clone(), &field.column))
    }

    pub(crate) fn attach(&mut self, key: DataSelector, column: super::PanelColumn) {
        self.push_field(PanelField { key, column });
    }

    /// Bind all attached fields on the base input before projection. Validation
    /// is uniform and deferred until this batch boundary; the base alignment and
    /// observation IDs remain authoritative.
    pub(crate) fn bind_inputs(&self, base: &PanelInputs) -> Result<PanelInputs> {
        let inputs = base.bind_fields(&self.fields)?;
        if let Factory::Recipe(recipe) = &self.factory {
            recipe.validate_inputs(&inputs)?;
        }
        Ok(inputs)
    }

    pub(crate) fn generate(&self, panel: &PanelData) -> Result<Plot> {
        crate::operation::checkpoint()?;
        let result = match &self.factory {
            Factory::Function(f) => crate::operation::external(|| f(panel)),
            Factory::Recipe(recipe) => recipe.build(panel),
        }
        .map_err(|error| {
            let path = panel.path();
            let mut error = error.with_prefix(&format!("draw at {path:?}"));
            if let crate::Error::Data(d) | crate::Error::Render(d) = &mut error {
                if d.context().panel().is_none() {
                    *d = d
                        .clone()
                        .with_context(d.context().clone().with_panel(path.clone()));
                }
            }
            error
        })?;
        crate::operation::check()?;
        Ok(result)
    }
}

/// A reusable draw or a direct function constructing an exact plot family.
pub trait IntoPanelDraw {
    /// Capture the declaration for future member changes.
    fn into_panel_draw(self) -> PanelDraw;
}

impl IntoPanelDraw for PanelDraw {
    fn into_panel_draw(self) -> PanelDraw {
        self
    }
}

impl<F, S> IntoPanelDraw for F
where
    F: Fn(&PanelData) -> Result<S> + Send + Sync + 'static,
    S: FacetPlotSource,
{
    fn into_panel_draw(self) -> PanelDraw {
        PanelDraw::function(self)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use super::{PanelData, PanelDraw, PanelInputs};
    use crate::{
        data::{DataRole, DataSourceInfo, SourceRows},
        kind::Scatter,
        layout::{FacetSpec, PanelPath},
        BooleanValues, CategoryValues, NumericValues, Plot, Result,
    };

    #[test]
    fn attached_projection_keeps_base_ids_sources_and_alias_role_separation() -> Result<()> {
        let base = PanelInputs::new()
            .numeric(DataRole::X, NumericValues::new("day", [1., 2., 3.]))?
            .source_rows(SourceRows::new([10, 11, 12])?)?;
        let foreign = PanelInputs::new()
            .numeric(
                "mass",
                NumericValues::new("mass", [4., 5., 6.])
                    .with_source_slots(DataSourceInfo::direct(vec![3]), vec![2, 0, 1])?,
            )?
            .source_rows(SourceRows::new([90, 91, 92])?)?;
        let attached = foreign
            .project(PanelPath::root(), &[0, 1, 2])?
            .numeric("mass")?;
        let draw = PanelDraw::function(|s: &PanelData| -> Result<Plot<Scatter>> {
            Ok(Plot::scatter(s.x()?, s.numeric("x")?))
        })
        .numeric("x", attached);
        let panel = draw
            .bind_inputs(&base)?
            .project(PanelPath::root(), &[2, 0])?;
        assert_eq!(panel.source_rows().unwrap().as_slice(), &[12, 10]);
        assert_eq!(panel.x()?.iter().collect::<Vec<_>>(), [Some(3.), Some(1.)]);
        let alias = panel.numeric("x")?;
        assert_eq!(alias.iter().collect::<Vec<_>>(), [Some(6.), Some(4.)]);
        assert_eq!(
            (alias.source_slot(0), alias.source_slot(1)),
            (Some(1), Some(2))
        );
        Ok(())
    }

    #[test]
    fn invalid_attached_alias_conflict_stops_facet_map_before_factory() -> Result<()> {
        let inputs = PanelInputs::new()
            .numeric(DataRole::X, NumericValues::new("x", [1., 2., 3.]))?
            .numeric(DataRole::Y, NumericValues::new("y", [4., 5., 6.]))?
            .source_rows(SourceRows::new([10, 11, 12])?)?;
        let spec = FacetSpec::column(CategoryValues::new("arm", ["a", "a", "a"])?);
        let calls = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&calls);
        let draw = PanelDraw::function(move |s: &PanelData| -> Result<Plot<Scatter>> {
            count.fetch_add(1, Ordering::Relaxed);
            Ok(Plot::scatter(s.x()?, s.y()?))
        })
        .numeric("w", NumericValues::new("mass", [1., 2., 3.]))
        .boolean("w", BooleanValues::new("flag", [true; 3]));
        assert!(Plot::facet_map(spec, inputs, draw).is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        Ok(())
    }
}
