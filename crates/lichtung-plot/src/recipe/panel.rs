//! Explicit substitutions into a Full Plot's existing binding graph.
use std::{collections::BTreeSet, sync::Arc};

use crate::{
    data::{
        AxisValueType, DataRole, PanelColumn, PanelData, PanelDraw, PanelInputs, PanelRole, RawKey,
        VectorSource,
    },
    plots::PlotKind,
    Plot, Result,
};

use super::{
    bindings::Column, codec::invalid, figure::plot_kind, BindingField, BindingInput, BindingObject,
    BindingRequirement, BindingSelector, BindingSource, BindingValueType as Type, Bindings, Recipe,
};

#[derive(Clone)]
pub(crate) struct PanelRecipe<T = PanelColumn> {
    pub(crate) recipe: Arc<Recipe>,
    // Applied after binding, including on future memberships. The Full
    // declaration keeps its selectors, role substitutions and local defaults.
    pub(crate) appearance: Option<Arc<toml_edit::Item>>,
    pub(crate) bindings: Vec<(String, PanelRole)>,
    pub(crate) region_plots: Vec<(String, PanelDraw)>,
    pub(super) independent: Vec<(String, T)>,
}

// These groups have their own row axes even if their lengths happen to
// agree with the bins or summary. Match the direct Plot input only.
pub(super) fn component_domain(role: &str) -> Option<&str> {
    if role == "plot.input.samples.grid.points" {
        return Some("grid");
    }
    let (domain, _) = role.strip_prefix("plot.input.geometry.")?.split_once('.')?;
    matches!(domain, "kde" | "rug" | "density" | "points").then_some(domain)
}

pub(crate) enum Collection<'a> {
    Acquire,
    Projected {
        primary: bool,
        paired_x: bool,
        regions: [BTreeSet<&'a str>; 2],
    },
}

impl<'a> Collection<'a> {
    pub(crate) fn projected(columns: &'a crate::data::PanelCollections) -> Self {
        Self::Projected {
            primary: !columns.primary.columns.is_empty(),
            paired_x: !columns.paired_x.columns.is_empty(),
            regions: [false, true]
                .map(|x| columns.regional_axes(x).map(|(name, _)| name).collect()),
        }
    }

    fn supplies(&mut self, req: &BindingRequirement) -> bool {
        use BindingSelector::{Indices, Keys, NumericOnly, Slice, Whole};
        let region = req.collection_region();
        if region.is_none() && !req.is_cell_input() && req.role() != "plot.input.columns.variables"
        {
            return false;
        }
        match self {
            // Discovery runs against the outer logical table, never a panel.
            Self::Acquire if matches!(req.selector(), NumericOnly) => {
                req.is_direct() && req.role() != "plot.input.grid.fill"
            }
            Self::Acquire => {
                (req.is_cell_input() || region.is_some())
                    && matches!(req.selector(), Indices(_) | Keys(_) | Slice(_))
                    && req
                        .selectors()
                        .all(|s| matches!(s, Whole | Indices(_) | Keys(_) | Slice(_)))
            }
            Self::Projected {
                primary,
                paired_x,
                regions,
            } => {
                req.selectors().all(|s| matches!(s, Whole))
                    && match region {
                        Some(name) => regions[usize::from(req.paired_x())].remove(name),
                        None if req.paired_x() => std::mem::take(paired_x),
                        None => std::mem::take(primary),
                    }
            }
        }
    }
}

impl PanelRole {
    fn positional(self) -> Option<DataRole> {
        match self {
            Self::X => Some(DataRole::X),
            Self::Y => Some(DataRole::Y),
            Self::Value => Some(DataRole::Value),
            Self::Data => None,
        }
    }
}

pub(super) fn validate_child(plot: &toml_edit::Item) -> Result<PlotKind> {
    let kind = plot
        .get("kind")
        .and_then(toml_edit::Item::as_str)
        .ok_or_else(|| invalid("panel recipe requires a Plot kind"))?;
    if plot.get("facet").is_some() {
        return Err(invalid("panel recipe cannot nest a row-faceted plot"));
    }
    plot_kind(kind)
}

pub(super) fn uses_grid(recipe: &toml_edit::Item) -> bool {
    recipe
        .get("plot")
        .and_then(|plot| plot.get("input"))
        .is_some_and(|input| input.get("grid").is_some())
}

impl<T> PanelRecipe<T> {
    pub(crate) fn new(recipe: Recipe) -> Self {
        Self {
            recipe: Arc::new(recipe),
            appearance: None,
            bindings: Vec::new(),
            independent: Vec::new(),
            region_plots: Vec::new(),
        }
    }

    pub(crate) fn uses_grid(&self) -> bool {
        uses_grid(self.recipe.document.as_item())
    }

    pub(crate) fn check_region(&self, name: &str) -> Result<()> {
        let plot = self
            .recipe
            .document
            .get("plot")
            .ok_or_else(|| invalid("expected a Full Plot"))?;
        let kind = validate_child(plot)?;
        let group = match (kind, name) {
            (PlotKind::Matrix, "diagonal" | "off_diagonal" | "lower" | "upper") => "matrix",
            (PlotKind::Marginal, "joint" | "top" | "right") => "marginal",
            _ => return Err(invalid(format!("invalid projected region {name:?}"))),
        };
        if plot.get("drawing_editable").is_some() && !kind.admits_into_drawing(true) {
            return Err(invalid(format!(
                "plot.drawing_editable: unsupported for a mapped {group}"
            )));
        }
        if plot
            .get(group)
            .and_then(|fields| fields.get(name))
            .is_some()
            || self.region_plots.iter().any(|(key, _)| key == name)
        {
            return Err(invalid(format!(
                "duplicate regional drawing {group}.{name}"
            )));
        }
        Ok(())
    }

    pub(crate) fn bind(&mut self, name: String, role: PanelRole) -> Result<()> {
        if !self
            .recipe
            .bindings()
            .iter()
            .any(|info| info.name() == name)
        {
            return Err(invalid(format!("unknown panel recipe binding {name:?}")));
        }
        if self.role(&name).is_some() || self.has_component(&name) {
            return Err(invalid(format!("duplicate panel recipe binding {name:?}")));
        }
        self.bindings.push((name, role));
        Ok(())
    }

    fn role(&self, name: &str) -> Option<PanelRole> {
        self.bindings
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, role)| *role)
    }

    fn has_component(&self, name: &str) -> bool {
        self.independent.iter().any(|(key, _)| key == name)
    }

    pub(crate) fn requirements(
        &self,
        mut collection: Collection<'_>,
    ) -> Result<Vec<(PanelRole, &BindingRequirement)>> {
        let plot = self
            .recipe
            .document
            .get("plot")
            .filter(|item| !super::style::is_style(item))
            .ok_or_else(|| invalid("panel draw requires a Full Plot recipe"))?;
        let kind = validate_child(plot)?;
        let wide = plot
            .get("input")
            .and_then(|input| super::plot_input::collection_mode(input, kind))
            .is_some_and(|mode| mode != super::plot_input::CollectionMode::Grid);

        // Inventory already propagated each requirement up its reference chain.
        // Adopt only the nearest explicit replacement, never a file default.
        let mut result = Vec::new();
        for binding in self.recipe.bindings() {
            if self.has_component(binding.name()) {
                continue;
            }
            let role = self.role(binding.name());
            if role.is_none()
                && binding
                    .source()
                    .and_then(BindingSource::reference)
                    .is_some()
            {
                continue;
            }
            for requirement in binding.requirements() {
                crate::operation::check()?;
                if requirement
                    .binding_path()
                    .skip(1)
                    .any(|name| self.role(name).is_some() || self.has_component(name))
                {
                    continue;
                }
                let role = role.ok_or_else(|| {
                    requirement.context(invalid(format!(
                        "panel draw requires an explicit binding for {:?}",
                        binding.name()
                    )))
                })?;
                if role != PanelRole::Data || !collection.supplies(requirement) {
                    check_selection(kind, role, requirement, wide)
                        .map_err(|error| requirement.context(error))?;
                }
                result.push((role, requirement));
            }
        }
        for (name, _) in &self.bindings {
            if !result
                .iter()
                .any(|(_, r)| r.binding_path().next() == Some(name.as_str()))
            {
                return Err(invalid(format!("unused panel recipe binding {name:?}")));
            }
        }
        if let Collection::Projected {
            primary,
            paired_x,
            regions,
        } = collection
        {
            if primary || paired_x {
                return Err(invalid("unused panel collection"));
            }
            if let Some(name) = regions.iter().find_map(BTreeSet::first) {
                return Err(invalid(format!("unused regional collection {name:?}")));
            }
        }
        Ok(result)
    }
}

impl PanelRecipe {
    pub(crate) fn constructor(plot: &Plot, has_collection: bool) -> Result<Self> {
        let mut capture = super::capture::Capture::new();
        capture.constructor = Some(Vec::new());
        let input = plot.description().capture_recipe(&mut capture, "plot")?;
        let independent = capture.constructor.take().expect("constructor capture");
        let mut recipe = Recipe::from_capture("plot", input, capture)?;
        if has_collection {
            let roles: Vec<_> = recipe
                .bindings()
                .iter()
                .flat_map(super::BindingInfo::requirements)
                .filter(|r| r.is_cell_input() || r.role() == "plot.input.columns.variables")
                .map(|r| r.role().to_owned())
                .collect();
            if roles.is_empty() {
                return Err(invalid("missing primary panel collection"));
            }
            for role in roles {
                recipe.set_selector(&role, BindingSelector::Whole)?;
            }
        }
        let mut draw = Self::new(recipe);
        draw.independent = independent;
        draw.bindings = draw
            .recipe
            .bindings()
            .iter()
            .filter(|binding| !draw.has_component(binding.name()))
            .map(|binding| (binding.name().to_owned(), PanelRole::Data))
            .collect();
        Ok(draw)
    }

    pub(crate) fn validate_inputs(&self, base: &PanelInputs) -> Result<()> {
        let mut table = None;
        for (role, requirement) in self.requirements(Collection::projected(&base.collections))? {
            if requirement.value_type() == Type::NumericVariables
                && matches!(requirement.selector(), BindingSelector::Whole)
            {
                if requirement.role() == "plot.input.columns.variables"
                    && base.collections.primary.columns.len() < 2
                {
                    return Err(requirement
                        .context(invalid("Matrix requires at least two selected variables")));
                }
                continue;
            }
            let mut check = || {
                let mut object = if let Some(position) = role.positional() {
                    let (_, column) = base
                        .columns()
                        .find(|(key, _)| *key == Some(position))
                        .ok_or_else(|| invalid(format!("missing panel role {role:?}")))?;
                    BindingObject::panel_column(column)
                } else {
                    table
                        .get_or_insert_with(|| {
                            panel_table(base.len(), base.columns().map(|(_, c)| c))
                        })
                        .clone()
                };
                for selector in requirement.selectors() {
                    object = object.select(selector)?.value;
                }
                if requirement.value_type() == Type::NumericVariables {
                    let (_, fields) = object.table_fields()?;
                    let minimum = if requirement.role() == "plot.input.columns.variables" {
                        2
                    } else {
                        1
                    };
                    if fields.len() < minimum {
                        return Err(invalid(format!(
                            "Matrix requires at least {minimum} selected variables"
                        )));
                    }
                    for field in fields {
                        if !field.object().numeric_dtype()? {
                            return Err(invalid(format!(
                                "Matrix variable {:?} is not numeric",
                                field.name()
                            )));
                        }
                    }
                    return Ok(());
                }
                let column = object.column()?;
                if let Some(expected) = requirement.temporal_type() {
                    // Explicit Data selections can also supply exact raw
                    // keys, checked individually by the Plot's key decoder.
                    return match (column, expected, role) {
                        (Column::Date(_), AxisValueType::Date, _)
                        | (Column::Instant(_), AxisValueType::Instant, _)
                        | (Column::Duration(_), AxisValueType::Duration, _)
                        | (Column::Category(_), _, PanelRole::Data) => Ok(()),
                        _ => Err(invalid(format!(
                            "panel field {:?} cannot supply {expected:?}",
                            column.name()
                        ))),
                    };
                }
                match (column, requirement.value_type()) {
                    (Column::EstimateStatus(v), expected) if v.binding_type() == expected => Ok(()),
                    (Column::Numeric(_), Type::Numeric)
                    | (Column::Category(_), Type::Category | Type::EstimateStatus)
                    | (Column::Boolean(_), Type::Boolean)
                    | (Column::Integer(_), Type::RecordId | Type::Frequency)
                    | (Column::TextValues(_), Type::TextValues) => Ok(()),
                    (column, Type::Key)
                        if !matches!(column, Column::TextValues(_) | Column::EstimateStatus(_)) =>
                    {
                        Ok(())
                    }
                    (column, expected) => Err(invalid(format!(
                        "panel field {:?} cannot supply {expected:?}",
                        column.name()
                    ))),
                }
            };
            check().map_err(|error| requirement.context(error))?;
        }
        Ok(())
    }

    pub(crate) fn build(&self, panel: &PanelData) -> Result<Plot> {
        if self.uses_grid()
            && !matches!(
                panel.path().steps().last(),
                Some(crate::layout::PanelStep::Facet(_))
            )
        {
            return Err(invalid("grid projection requires a facet draw"));
        }
        let mut inputs = Bindings::new();
        for (name, column) in &self.independent {
            inputs = inputs.bind(name.as_str(), column)?;
        }
        inputs.panel = Some(self);
        inputs.panel_data = Some(panel);
        for (name, role) in &self.bindings {
            inputs = if let Some(position) = role.positional() {
                inputs.bind(name.as_str(), panel.column(position.into())?.0)?
            } else {
                inputs.bind(name.as_str(), PanelTable(panel))?
            };
        }
        let plot = self.recipe.build_inner(&inputs)?.into_panel_plot()?;
        let Some(style) = &self.appearance else {
            return Ok(plot);
        };
        let mut child = plot.into_description();
        crate::builder::recipe::style::PlotStyle::read(style, "draw.appearance", false)?
            .apply(&mut child)?;
        Ok(Plot::from_recipe_description(child))
    }
}

fn check_selection(
    kind: PlotKind,
    role: PanelRole,
    requirement: &BindingRequirement,
    wide: bool,
) -> Result<()> {
    if let Some(domain) = component_domain(requirement.role()) {
        return Err(invalid(format!(
            "{domain} requires an independent input, not panel role {role:?}"
        )));
    }
    let mut vector = role != PanelRole::Data;
    let variables = requirement.value_type() == Type::NumericVariables;
    match requirement.value_type() {
        Type::Numeric | Type::Key => {}
        Type::Category
        | Type::Boolean
        | Type::TextValues
        | Type::EstimateStatus
        | Type::RecordId
        | Type::Frequency
            if !vector => {}
        Type::NumericVariables
            if !vector
                && kind == PlotKind::Matrix
                && requirement.role().starts_with("plot.input.") => {}
        expected => {
            return Err(invalid(format!(
                "panel role {role:?} cannot supply {expected:?}"
            )))
        }
    }
    for selector in requirement.selectors() {
        if super::keys::selector_pending(selector) {
            return Err(invalid("original key is still required"));
        }
        match selector {
            BindingSelector::Whole => {}
            BindingSelector::Key(_) | BindingSelector::Index(_) if !vector => vector = true,
            BindingSelector::Keys(_) | BindingSelector::Indices(_) if !vector => {}
            _ => {
                return Err(invalid(format!(
                    "panel role {role:?} cannot supply {selector:?}"
                )))
            }
        }
    }
    if variables {
        if vector || matches!(requirement.selector(), BindingSelector::Whole) {
            return Err(invalid(
                "Matrix requires an explicit column collection on panel role Data",
            ));
        }
    } else if !vector
        || requirement
            .reference
            .scope
            .is_some_and(|scope| !wide || scope != super::resolve::ValueScope::Rows)
    {
        return Err(invalid(format!(
            "panel role {role:?} requires an explicit vector selection"
        )));
    }
    Ok(())
}

impl Bindings<'_> {
    pub(super) fn regional_columns(
        &self,
        req: &BindingRequirement,
    ) -> Option<&crate::data::PanelCollection> {
        self.panel_data?
            .region_collection(req.collection_region()?, req.paired_x())
    }

    pub(super) fn selected_panel_columns(
        &self,
        paired_x: bool,
    ) -> Option<(BindingObject<'_>, crate::data::DataSourceInfo)> {
        let panel = self.panel_data?;
        let columns = if paired_x {
            panel.paired_x()
        } else {
            panel.collection()
        };
        if let Some(first) = columns.first() {
            let fields = columns
                .iter()
                .map(|v| {
                    BindingField::new(
                        v.field_key().cloned(),
                        v.name().to_owned(),
                        true,
                        BindingObject::numeric(v.clone()),
                    )
                })
                .collect();
            return Some((
                BindingObject::table(first.len(), fields),
                first.get_source().clone(),
            ));
        }
        None
    }
}

impl BindingInput for &PanelColumn {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::panel_column(self))
    }
}

struct PanelTable<'a>(&'a PanelData);

impl BindingInput for PanelTable<'_> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(panel_table(self.0.len(), self.0.columns().iter()))
    }
}

fn panel_table<'a>(
    rows: usize,
    columns: impl Iterator<Item = &'a PanelColumn>,
) -> BindingObject<'a> {
    let fields = columns
        .map(|column| {
            let object = BindingObject::panel_column(column);
            let native = object.column().expect("native panel vector");
            BindingField::new(
                Some(column.key()),
                native.name().to_owned(),
                native.is_numeric(),
                object,
            )
        })
        .collect();
    BindingObject::table(rows, fields)
}

impl Column {
    pub(super) fn panel_source(&self) -> Result<(&VectorSource, RawKey)> {
        let (source, field) = match self {
            Self::Numeric(v) => (v.vector_source(), v.field_key()),
            Self::Date(v) => (v.vector_source(), v.field_key()),
            Self::Instant(v) => (v.vector_source(), v.field_key()),
            Self::Duration(v) => (v.vector_source(), v.field_key()),
            Self::Category(v) => (v.vector_source(), v.field_key()),
            Self::TextValues(v) => (&v.source, v.field_key()),
            Self::EstimateStatus(v) => (v.vector_source(), v.field().0),
            Self::Boolean(v) => (v.vector_source(), v.field_key()),
            Self::Integer(v) => (v.vector_source(), v.field_key()),
            _ => return Err(invalid("expected a projected panel column")),
        };
        Ok((source, source.panel_key(field, self.name())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::{DataSourceInfo, DataSourceRef, PanelDraw, SourceRows},
        layout::{FacetMargin, FacetSpec, PanelPath},
        orchestrator::registration::PreparedFamily,
        CategoryValues, NumericValues,
    };

    #[test]
    fn sample_recipe_retrains_from_projected_fields_and_actual_bootstrap_units() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("summary.toml");
        std::fs::write(
            &path,
            r#"
recipe_version="0.7.0"
[bindings.data]
path="absent.csv"
[bindings.measurement]
binding="data"
key="v"
[plot]
kind="bar"
binding="data"
[plot.input.samples]
category="t"
value={binding="measurement",value_name="reading"}
units="unit"
error_bar={kind="confidence_interval",algorithm="bootstrap",resamples=100}
"#,
        )?;
        let draw = PanelDraw::recipe(&Recipe::read(path)?).bind("data", PanelRole::Data)?;
        let requirements = draw.recipe_requirements()?;
        assert_eq!(requirements.len(), 3);
        let (_, value) = requirements
            .iter()
            .find(|(_, r)| r.role() == "plot.input.samples.value")
            .unwrap();
        assert_eq!(
            value.binding_path().collect::<Vec<_>>(),
            ["data", "measurement"]
        );
        assert_eq!(value.selector(), &BindingSelector::key("v"));
        let source = DataSourceInfo::selected(
            DataSourceRef::capture(),
            BindingSelector::index(3),
            Some(vec!["v".into()]),
            vec![3],
            vec![5, 4],
            vec![5],
        );
        let build = |reading| {
            let inputs = PanelInputs::new()
                .category("local", CategoryValues::new("t", ["a"; 5])?)?
                .numeric(
                    "observed",
                    NumericValues::new("signal", [0., 2., reading, 12., 18.])
                        .with_source_slots(source.clone(), vec![4, 3, 2, 1, 0])?,
                )?
                .category(
                    "v",
                    CategoryValues::new("unit", ["u1", "u1", "u2", "u3", "u4"])?,
                )?
                .source_rows(SourceRows::new([10, 11, 12, 13, 14])?)?;
            Plot::facet_map(
                FacetSpec::column(CategoryValues::new("site", ["N", "N", "S", "S", "S"])?),
                inputs,
                draw.clone(),
            )?
            .facet_margins(["site"])
        };
        let summary = |plot: &Plot| -> Result<_> {
            let (registry, _) = crate::plots::shared_x::prepare_plot(
                plot.description(),
                &crate::font::canonical::OperationContext::new(),
                &plot.description().resolve_theme()?,
            )?;
            let Some(PreparedFamily::Bars { marks, .. }) = &registry.panels[0].family else {
                panic!("prepared bar samples")
            };
            Ok((marks.bars[0].end, marks.bars[0].interval.is_some()))
        };
        let first = build(8.)?;
        let south = first.get_panel(&PanelPath::root().facet("S"))?;
        let samples = south.data(DataRole::Samples)?;
        let values = samples.numeric()?;
        assert_eq!(samples.info().source(), Some(source.reference()));
        assert_eq!(samples.info().selector(), Some(&BindingSelector::index(3)));
        assert_eq!(values.field_key(), Some(&RawKey::from("v")));
        assert_eq!(values.name(), "reading");
        assert_eq!(
            (values.row_slot(2), values.source_slot(2)),
            (Some(4), Some(0))
        );
        let units = south.data(DataRole::SamplingUnits)?;
        assert_eq!(
            units.category()?.iter().collect::<Vec<_>>(),
            [Some("u2"), Some("u3"), Some("u4")]
        );
        assert_eq!(units.source_rows().unwrap().as_slice(), [12, 13, 14]);
        assert_eq!(units.info().domain(), samples.info().domain());
        // Both northern observations belong to one unit: no estimable interval.
        let north = first.get_panel(&PanelPath::root().facet("N"))?;
        assert_eq!(summary(&north)?, (1., false));
        let total = PanelPath::root().facet(FacetMargin::total());
        assert_eq!(summary(&build(20.)?.get_panel(&total)?)?, (10.4, true));
        assert_eq!(summary(&first.get_panel(&total)?)?, (8., true));
        Ok(())
    }
}
