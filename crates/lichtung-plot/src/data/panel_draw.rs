//! Drawing declarations for projected observations.

use std::sync::Arc;

use super::{
    panel::PanelField, DataSelector, IntegerValues, PanelCollections, PanelData, PanelInputs,
};
use crate::{
    layout::FacetPlotSource,
    recipe::{
        boxes::StyleTemplate,
        panel::{Collection, PanelRecipe},
        BindingRequirement, Recipe,
    },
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
    /// The panel's numeric or temporal horizontal variable.
    X,
    /// The panel's numeric or temporal vertical variable.
    Y,
    /// The panel's numeric univariate variable.
    Value,
    /// Declared columns, selected by their original field keys.
    Data,
}

type Function = dyn Fn(&PanelData) -> Result<Plot> + Send + Sync;

/// What a panel declaration needs in order to supply a scientific child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelDrawKind {
    /// An independent snapshot, with its own bindings and observation IDs.
    Plot,
    /// A portable recipe bound to the current projection.
    Recipe,
    /// A process-local function of the current projection.
    Function,
}

// A Plot may itself own regional draws. Check Send + Sync at capture,
// rather than expanding the entire recursive ownership graph in consumers.
trait IndependentPlot: Send + Sync {
    fn snapshot(&self) -> &Plot;
    fn release(self: Arc<Self>, pending: &mut Vec<crate::composition::release::Pending>);
}

impl IndependentPlot for Plot {
    fn snapshot(&self) -> &Plot {
        self
    }

    fn release(self: Arc<Self>, pending: &mut Vec<crate::composition::release::Pending>) {
        if let Some(plot) = Arc::into_inner(self) {
            pending.push(crate::composition::release::Pending::Plot(
                plot.into_description().into_payload(),
            ));
        }
    }
}

#[derive(Clone)]
enum Factory {
    Plot(Arc<dyn IndependentPlot>),
    Function(Arc<Function>, Option<&'static str>),
    Recipe(Arc<PanelRecipe>),
}

/// A reusable scientific drawing declaration for an immutable panel projection.
#[derive(Clone)]
pub struct PanelDraw {
    factory: Factory,
    fields: Vec<PanelField>,
    pub(crate) collections: PanelCollections,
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
            collections: PanelCollections::default(),
            declaration: super::InstanceId::new(),
            factory: Factory::Function(Arc::new(move |panel| f(panel)?.into_facet_plot()), None),
        }
    }

    /// Identify the opaque rule when a composite constructor is bridged as
    /// one function. The rule may have no mounted occurrence at all.
    #[doc(hidden)]
    pub fn with_function_region(mut self, name: &str) -> Result<Self> {
        let Factory::Function(_, region) = &mut self.factory else {
            return Err(Error::Data("expected a function panel draw".into()));
        };
        *region = Some(match name {
            "diagonal" => "matrix.diagonal.draw",
            "off_diagonal" => "matrix.off_diagonal.draw",
            "lower" => "matrix.lower.draw",
            "upper" => "matrix.upper.draw",
            "joint" => "marginal.joint.draw",
            "top" => "marginal.top.draw",
            "right" => "marginal.right.draw",
            _ => return Err(Error::Data("unknown composite drawing region".into())),
        });
        Ok(self)
    }

    pub(crate) fn reject_function(&self, path: &str) -> Result<()> {
        if let Factory::Function(_, region) = &self.factory {
            let path = region.map_or_else(|| path.to_owned(), |region| format!("{path}.{region}"));
            return Err(Error::Data(
                format!("{path}: a function cannot be captured as a portable panel recipe").into(),
            ));
        }
        Ok(())
    }

    /// Snapshot a Full Plot recipe. Explicitly bind every required source
    /// before mounting; panel draws never fall back to file data.
    #[must_use]
    pub fn recipe(recipe: &Recipe) -> Self {
        Self::from_recipe(PanelRecipe::new(recipe.clone()))
    }

    /// Capture a native constructor applied to `PanelInputs::constructor_data`.
    #[doc(hidden)]
    pub fn constructor(plot: &Plot, inputs: &PanelInputs) -> Result<Self> {
        crate::operation::run(&crate::operation::OperationOptions::default(), || {
            PanelRecipe::constructor(
                plot,
                !inputs.collections.primary.columns.is_empty()
                    || !inputs.collections.paired_x.columns.is_empty(),
            )
            .map(Self::from_recipe)
        })
    }

    pub(crate) fn from_recipe(recipe: PanelRecipe) -> Self {
        Self {
            fields: Vec::new(),
            collections: PanelCollections::default(),
            declaration: super::InstanceId::new(),
            factory: Factory::Recipe(Arc::new(recipe)),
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

    /// Supply an independently bound regional Plot on a projected host.
    /// Its observation domain is never part of the panel projection.
    #[doc(hidden)]
    pub fn region_plot(mut self, name: &str, draw: PanelDraw) -> Result<Self> {
        let Factory::Recipe(recipe) = &mut self.factory else {
            return Err(Error::Data(
                "regional plots require a projected recipe".into(),
            ));
        };
        recipe.check_region(name)?;
        if !draw
            .get_plot()
            .is_some_and(|p| p.description().is_single_scientific_area())
            || !draw.fields.is_empty()
        {
            return Err(Error::Data(
                format!("{name} requires an independent plot with one scientific area").into(),
            ));
        }
        Arc::make_mut(recipe)
            .region_plots
            .push((name.to_owned(), draw));
        self.declaration = super::InstanceId::new();
        Ok(self)
    }

    /// Distinguish an existing plot from either kind of projected draw.
    pub fn kind(&self) -> PanelDrawKind {
        match self.factory {
            Factory::Plot(_) => PanelDrawKind::Plot,
            Factory::Recipe(_) => PanelDrawKind::Recipe,
            Factory::Function(..) => PanelDrawKind::Function,
        }
    }

    /// Style the declaration itself, leaving role and field bindings intact.
    pub(crate) fn style_template(
        &mut self,
        appearance: &StyleTemplate,
        regions: &[(String, StyleTemplate)],
        path: &str,
    ) -> Result<()> {
        self.reject_function(path)?;
        match &mut self.factory {
            Factory::Plot(plot) => {
                let mut child = plot.snapshot().description().clone();
                appearance.plot(path)?.apply(&mut child)?;
                *plot = Arc::new(Plot::<crate::kind::Any>::from_recipe_description(child));
            }
            Factory::Recipe(rule) => {
                if rule.recipe.style_kind()?
                    != appearance
                        .item()
                        .get("kind")
                        .and_then(toml_edit::Item::as_str)
                        .unwrap_or_default()
                {
                    return Err(Error::Data(
                        format!("{path}: incompatible projected Plot kind").into(),
                    ));
                }
                let rule = Arc::make_mut(rule);
                if rule.region_plots.len() != regions.len() {
                    return Err(Error::Data(
                        format!("{path}.region_plots: incompatible region roles").into(),
                    ));
                }
                for (name, draw) in &mut rule.region_plots {
                    let scope = format!("{path}.region_plots.{name}");
                    let (_, style) = regions.iter().find(|(n, _)| n == name).ok_or_else(|| {
                        Error::Data(format!("{scope}: missing region role").into())
                    })?;
                    draw.style_template(style, &[], &scope)?;
                }
                rule.appearance = Some(appearance.item().clone());
            }
            Factory::Function(..) => unreachable!("checked function"),
        }
        self.declaration = super::InstanceId::new();
        Ok(())
    }

    /// Original independent snapshot, before any mount-local edits.
    pub fn get_plot(&self) -> Option<&Plot> {
        match &self.factory {
            Factory::Plot(plot) => Some(plot.snapshot()),
            _ => None,
        }
    }

    pub(crate) fn take_recursive_contents(
        self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        match self.factory {
            Factory::Plot(plot) => plot.release(pending),
            Factory::Recipe(recipe) => {
                if let Some(recipe) = Arc::into_inner(recipe) {
                    for (_, region) in recipe.region_plots {
                        // region_plot accepts only independent, single-area plots.
                        if let Factory::Plot(plot) = region.factory {
                            plot.release(pending);
                        }
                    }
                }
            }
            Factory::Function(..) => {}
        }
    }

    /// Original projected recipe, absent for functions and independent plots.
    pub fn get_recipe(&self) -> Option<&Recipe> {
        self.panel_recipe().map(|recipe| recipe.recipe.as_ref())
    }

    pub(crate) fn panel_recipe(&self) -> Option<&PanelRecipe> {
        match &self.factory {
            Factory::Recipe(recipe) => Some(recipe),
            _ => None,
        }
    }

    /// Explicit mappings in declaration order, empty without a projected recipe.
    pub fn recipe_bindings(&self) -> &[(String, PanelRole)] {
        match &self.factory {
            Factory::Recipe(recipe) => &recipe.bindings,
            _ => &[],
        }
    }

    /// Required panel sources and their actual recipe selection chains.
    /// Does not read any observations. A function has no recipe requirements.
    pub fn recipe_requirements(&self) -> Result<Vec<(PanelRole, &BindingRequirement)>> {
        match &self.factory {
            Factory::Recipe(recipe) => {
                recipe.requirements(Collection::projected(&self.collections))
            }
            _ => Ok(Vec::new()),
        }
    }

    /// Inventory the external selections before an adapter binds them.
    #[doc(hidden)]
    pub fn acquisition_requirements(&self) -> Result<Vec<(PanelRole, &BindingRequirement)>> {
        // A composite constructor can pass a fully projected regional
        // declaration through the same adapter as a newly supplied recipe.
        if !self.collections.is_empty() {
            return Ok(Vec::new());
        }
        match &self.factory {
            Factory::Recipe(recipe) => recipe.requirements(Collection::Acquire),
            _ => Ok(Vec::new()),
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

    /// Opaque declaration key for bindings that own a factory outside Rust.
    #[doc(hidden)]
    pub fn declaration_id(&self) -> &super::InstanceId {
        &self.declaration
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
        let mut inputs = base.bind_fields(&self.fields)?;
        if !self.collections.is_empty() {
            inputs.collections.clone_from(&self.collections);
            let grid = self.panel_recipe().is_some_and(PanelRecipe::uses_grid);
            let copies = base.rectangle_source().map_or(1, |s| s.selected_shape()[1]);
            let primary = &mut inputs.collections.primary.columns;
            inputs.collection_copies = if grid {
                match primary.first().and_then(|v| v.get_source().selector()) {
                    None | Some(super::BindingSelector::Whole) => None,
                    Some(
                        super::BindingSelector::Keys(_)
                        | super::BindingSelector::Indices(_)
                        | super::BindingSelector::Slice(_),
                    ) => Some(copies),
                    _ => {
                        return Err(Error::Data(
                            "grid requires an explicit collection or rectangle".into(),
                        ))
                    }
                }
            } else {
                Some(copies)
            };
            if let Some(copies) = inputs.collection_copies {
                for axis in [&self.collections.primary, &self.collections.paired_x]
                    .into_iter()
                    .chain(self.collections.regions.values().flatten())
                {
                    if let Some(first) = axis
                        .columns
                        .first()
                        .filter(|v| v.len().checked_mul(copies) != Some(base.len()))
                    {
                        return Err(Error::Data(
                            format!(
                                "panel collection has {} rows, expected {}",
                                first.len(),
                                base.len()
                            )
                            .into(),
                        ));
                    }
                }
            }
            if grid
                && inputs.collection_copies == Some(1)
                && primary.len() == 1
                && primary[0].get_source().selected_keys().is_some()
            {
                // Only a single named, unrepeated source field is a distinct
                // row gather. Never infer that from one panel's subset.
                let first = &primary[0];
                let source = first.get_source().clone().grid_rows(first.len(), true);
                *primary = [first.clone().with_source(source)?].into();
            }
        }
        if let Factory::Recipe(recipe) = &self.factory {
            recipe.validate_inputs(&inputs)?;
        }
        Ok(inputs)
    }

    pub(crate) fn generate(&self, project: impl FnOnce() -> Result<PanelData>) -> Result<Plot> {
        crate::operation::checkpoint()?;
        if let Factory::Plot(plot) = &self.factory {
            if !self.fields.is_empty() {
                return Err(Error::Data(
                    "an independent plot draw cannot consume panel fields".into(),
                ));
            }
            return Ok(plot.snapshot().clone());
        }
        let panel = project()?;
        let result = match &self.factory {
            Factory::Function(f, _) => crate::operation::external(|| f(&panel)),
            Factory::Recipe(recipe) => recipe.build(&panel),
            Factory::Plot(_) => unreachable!("independent plot needs no projection"),
        }
        .map_err(|error| error.at_panel("draw", panel.path()))?;
        crate::operation::check()?;
        Ok(result)
    }
}

/// An existing plot (by value or reference), reusable draw, or panel function.
pub trait IntoPanelDraw {
    /// Capture the declaration for future member changes.
    fn into_panel_draw(self) -> PanelDraw;
}

impl IntoPanelDraw for PanelDraw {
    fn into_panel_draw(self) -> PanelDraw {
        self
    }
}

impl<K: crate::kind::Marker> IntoPanelDraw for Plot<K> {
    fn into_panel_draw(self) -> PanelDraw {
        PanelDraw {
            factory: Factory::Plot(Arc::new(K::into_erased(self))),
            fields: Vec::new(),
            collections: PanelCollections::default(),
            declaration: super::InstanceId::new(),
        }
    }
}

impl<K: crate::kind::Marker> IntoPanelDraw for &Plot<K> {
    fn into_panel_draw(self) -> PanelDraw {
        self.clone().into_panel_draw()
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
