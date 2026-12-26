//! Typed role requirements and prepared declaration constructors.

use toml_edit::{Item, TableLike};

use crate::{
    data::{AxisValueType, BindingSelector},
    Result,
};

use super::{
    codec::{invalid, table},
    resolve::{DataReference, Resolver, ValueScope},
};

/// A detached observation domain gathers the same original slots from every
/// aligned vector. Its original length is a binding constraint, not recipe data.
pub(super) struct RowSelection {
    pub(super) rows: std::sync::Arc<crate::data::PanelRows>,
    original_len: Option<usize>,
}

impl RowSelection {
    pub(super) fn new(rows: std::sync::Arc<crate::data::PanelRows>) -> Self {
        Self {
            rows,
            original_len: None,
        }
    }

    pub(super) fn check_column(&mut self, len: usize) -> Result<()> {
        if let Some(previous) = self.original_len {
            if previous != len {
                return Err(invalid("row_slots requires equally sized original columns"));
            }
        } else {
            if let Some(slot) = self.rows.slots.iter().find(|&&slot| slot >= len) {
                return Err(invalid(format!(
                    "row_slots: observation slot {slot} is outside {len} rows"
                )));
            }
            self.original_len = Some(len);
        }
        Ok(())
    }
}

/// Dependencies of a single declaration owner. Scene links select a frozen
/// source, never a data binding or an observation axis.
#[derive(Default)]
pub(crate) struct Inputs {
    pub(crate) bindings: Vec<BindingRequirement>,
    pub(crate) sources: Vec<SourceLink>,
}

#[derive(Clone, Debug)]
pub(crate) struct SourceLink {
    pub(crate) name: String,
    pub(crate) role: String,
}

impl SourceLink {
    pub(crate) fn context(&self, error: crate::Error) -> crate::Error {
        error.with_prefix(&format!("{} (source {:?})", self.role, self.name))
    }

    pub(crate) fn missing(&self) -> crate::Error {
        invalid(format!("{}: undeclared source {:?}", self.role, self.name))
    }
}

impl Inputs {
    pub(crate) fn source(&mut self, fields: &dyn TableLike, owner: &str) -> Result<SourceLink> {
        let role = format!("{owner}.source");
        let name = fields
            .get("source")
            .and_then(Item::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid(format!("{role}: requires a nonempty source name")))?;
        let link = SourceLink {
            name: name.to_owned(),
            role,
        };
        self.sources.push(link.clone());
        Ok(link)
    }
}

/// The logical value type required by an authored role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingValueType {
    /// A dense rectangular body, addressed by row and column position.
    TableRows,
    /// An ordered selection of original, possibly heterogeneous table fields.
    TableColumns,
    /// An independent column of lossless table scalars.
    TableColumn,
    /// One independent scientific table value, including a real null.
    CellValue,
    /// Scientific numeric values.
    Numeric,
    /// Exact categorical values.
    Category,
    /// Nullable native Text declarations, supplied without string conversion.
    TextValues,
    /// Exact original keys of an explicitly keyed relation.
    Key,
    /// Exact integer positions addressing a generated column dimension.
    ColumnIndex,
    /// Boolean values.
    Boolean,
    /// Exact repetition counts, with no floating-point conversion.
    Frequency,
    /// Exact nonnegative record identities.
    RecordId,
    /// Explicit estimate availability values.
    EstimateStatus,
    /// Actual explicitly supplied significance targets.
    SignificanceTargets,
    /// Actual explicitly supplied significance marks.
    SignificanceMarks,
    /// Actual explicitly supplied facet addresses.
    FacetCells,
    /// An ordered collection of numeric variables.
    NumericVariables,
    /// Direct row-major straight-alpha `RGBA8` pixel bytes (`[height, width, 4]`).
    Rgba8,
    /// A sealed image asset.
    Asset,
    /// A sealed inline graphic with independent pen metrics.
    FormulaBox,
    /// Complete native raincloud geometry, including any scientific domains.
    RaincloudGeometry,
    /// A complete fixed native vector path, independent of its source.
    Path2D,
    /// An existing frozen native output.
    Frozen,
    /// An editable native content snapshot.
    Native,
}

/// A real role and the relationship its shape bears to other input roles.
#[derive(Debug, Clone)]
pub struct BindingRequirement {
    pub(crate) role: String,
    pub(crate) reference: DataReference,
    pub(crate) value_type: BindingValueType,
    temporal_type: Option<AxisValueType>,
    cf_reference: Option<crate::data::CfTimeReference>,
    pub(crate) shape: Vec<String>,
    pub(super) upstream: Vec<(String, BindingSelector)>,
}

impl BindingRequirement {
    /// Actual declaration path. It can be passed to Recipe selector editing.
    pub fn role(&self) -> &str {
        &self.role
    }
    /// True for a primary collection that expands rows into cells.
    #[doc(hidden)]
    pub fn is_cell_input(&self) -> bool {
        self.value_type == BindingValueType::NumericVariables
            && matches!(
                self.role(),
                "plot.input.grid.fill"
                    | "plot.input.columns.x"
                    | "plot.input.columns.y"
                    | "plot.input.cells.x"
                    | "plot.input.cells.y"
                    | "plot.input.wide.y"
                    | "plot.input.indexed.y"
                    | "plot.input.wide.value"
                    | "plot.input.columns.value"
                    | "plot.input.wide.values"
                    | "plot.input.columns.values"
            )
    }

    pub(crate) fn paired_x(&self) -> bool {
        self.value_type == BindingValueType::NumericVariables
            && (matches!(self.role(), "plot.input.columns.x" | "plot.input.cells.x")
                || self.role().ends_with(".draw.x_collection"))
    }

    /// Relative regional rule consuming a projected numeric collection.
    #[doc(hidden)]
    pub fn collection_region(&self) -> Option<&str> {
        if self.value_type != BindingValueType::NumericVariables {
            return None;
        }
        let path = self
            .role()
            .strip_suffix(".draw.collection")
            .or_else(|| self.role().strip_suffix(".draw.x_collection"))?;
        if let Some(name) = path.strip_prefix("plot.marginal.") {
            return matches!(name, "joint" | "top" | "right").then_some(name);
        }
        let name = path.strip_prefix("plot.matrix.")?;
        (matches!(name, "diagonal" | "lower" | "upper" | "off_diagonal")
            || name
                .strip_prefix("pairs[")
                .and_then(|i| i.strip_suffix(']'))
                .is_some_and(|i| i.parse::<usize>().is_ok()))
        .then_some(name)
    }

    /// The exact original selection rule.
    pub fn selector(&self) -> &BindingSelector {
        self.selectors()
            .find(|selector| **selector != BindingSelector::Whole)
            .unwrap_or(&self.reference.selector)
    }
    /// The default dependency path, ending at the role's directly named binding.
    pub fn binding_path(&self) -> impl Iterator<Item = &str> {
        self.upstream
            .iter()
            .map(|(name, _)| name.as_str())
            .chain(std::iter::once(self.reference.binding.as_str()))
    }
    /// The ordered selection operations on that path, including whole-object selections.
    pub fn selectors(&self) -> impl Iterator<Item = &BindingSelector> {
        self.upstream
            .iter()
            .map(|(_, selector)| selector)
            .chain(std::iter::once(&self.reference.selector))
    }
    pub(super) fn is_direct(&self) -> bool {
        self.upstream.is_empty()
    }
    /// The native logical value type required by this role.
    pub const fn value_type(&self) -> BindingValueType {
        self.value_type
    }
    /// The declared temporal interpretation of a key vector, including
    /// when the panel has no present observations to inspect.
    pub const fn temporal_type(&self) -> Option<AxisValueType> {
        self.temporal_type
    }
    /// Observed CF reference. Rebinding requires decoded CF instants
    /// and retains the newly supplied field's actual reference.
    pub fn cf_reference(&self) -> Option<&crate::data::CfTimeReference> {
        self.cf_reference.as_ref()
    }
    /// Named, shared dimensions, without old observation counts.
    pub fn shape(&self) -> &[String] {
        &self.shape
    }

    pub(super) fn table_role(
        item: &Item,
        role: String,
        value_type: BindingValueType,
        fallback: Option<&str>,
        path: &str,
    ) -> Result<Self> {
        let reference = DataReference::read(item, fallback).map_err(|e| e.with_prefix(&role))?;
        if reference.scope.is_some()
            || reference.value_name.is_some()
            || reference.verbatim_label
            || reference.measurements.is_some()
        {
            return Err(invalid(format!(
                "{role}: table bindings do not use vector names or scopes"
            )));
        }
        let rows = format!("{path}.rows");
        let shape = match value_type {
            BindingValueType::TableColumns | BindingValueType::TableRows => {
                vec![rows, format!("{path}.columns")]
            }
            BindingValueType::TableColumn => vec![rows],
            BindingValueType::CellValue => Vec::new(),
            _ => unreachable!("table role"),
        };
        if shape.len() < 2
            && !matches!(
                reference.selector,
                BindingSelector::Whole | BindingSelector::Key(_) | BindingSelector::Index(_)
            )
        {
            return Err(invalid(format!("{role}: expected a single field")));
        }
        Ok(Self {
            role,
            reference,
            value_type,
            temporal_type: None,
            cf_reference: None,
            shape,
            upstream: Vec::new(),
        })
    }

    pub(crate) fn content_role(
        item: &Item,
        role: String,
        value_type: BindingValueType,
        fallback: Option<&str>,
    ) -> Result<Self> {
        let reference =
            DataReference::read(item, fallback).map_err(|error| error.with_prefix(&role))?;
        if reference.scope.is_some()
            || reference.verbatim_label
            || reference.value_name.is_some()
            || reference.measurements.is_some()
        {
            return Err(invalid(
                "content bindings do not have vector names or scopes",
            ));
        }
        if !matches!(
            reference.selector,
            BindingSelector::Whole | BindingSelector::Key(_) | BindingSelector::Index(_)
        ) {
            return Err(invalid(
                "content bindings must select one complete content object",
            ));
        }
        Ok(Self {
            role,
            reference,
            value_type,
            temporal_type: None,
            cf_reference: None,
            shape: Vec::new(),
            upstream: Vec::new(),
        })
    }

    pub(crate) fn rgba8_role(
        item: &Item,
        role: String,
        owner: &str,
        fallback: Option<&str>,
    ) -> Result<Self> {
        let reference =
            DataReference::read(item, fallback).map_err(|error| error.with_prefix(&role))?;
        if reference.scope.is_some()
            || reference.verbatim_label
            || reference.value_name.is_some()
            || reference.measurements.is_some()
        {
            return Err(invalid(
                "rgba8 pixel bindings do not have vector names or scopes",
            ));
        }
        if !matches!(
            reference.selector,
            BindingSelector::Whole | BindingSelector::Key(_) | BindingSelector::Index(_)
        ) {
            return Err(invalid(
                "rgba8 pixel bindings must select one complete pixel array",
            ));
        }
        Ok(Self {
            role,
            reference,
            value_type: BindingValueType::Rgba8,
            temporal_type: None,
            cf_reference: None,
            shape: vec![
                format!("{owner}.rows"),
                format!("{owner}.columns"),
                "4".to_owned(),
            ],
            upstream: Vec::new(),
        })
    }

    pub(crate) fn content(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::composition::CompositionSource> {
        resolver
            .content(&self.reference, self.value_type)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn read_item(
        item: &Item,
        role: String,
        domain: &str,
        fallback: Option<&str>,
        value_type: BindingValueType,
        requirements: &mut Vec<Self>,
    ) -> Result<Self> {
        let reference =
            DataReference::read(item, fallback).map_err(|error| error.with_prefix(&role))?;
        let requirement = Self {
            role,
            reference,
            value_type,
            temporal_type: None,
            cf_reference: None,
            shape: vec![domain.to_owned()],
            upstream: Vec::new(),
        };
        requirements.push(requirement.clone());
        Ok(requirement)
    }

    pub(crate) fn numeric(&self, resolver: &mut Resolver<'_>) -> Result<crate::NumericValues> {
        resolver
            .numeric(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn category(&self, resolver: &mut Resolver<'_>) -> Result<crate::CategoryValues> {
        resolver
            .category(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn discrete_keys(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::CategoryValues> {
        resolver
            .discrete_keys(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn key_category(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::CategoryValues> {
        resolver
            .key_category(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn significance_targets(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<(
        std::sync::Arc<[crate::elements::SignificanceTarget]>,
        crate::data::DataSourceInfo,
    )> {
        resolver
            .significance_targets(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn significance_marks(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<(
        std::sync::Arc<[crate::elements::SignificanceMark]>,
        crate::data::DataSourceInfo,
    )> {
        resolver
            .significance_marks(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn facet_cells(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<(
        std::sync::Arc<[crate::layout::FacetCell]>,
        crate::data::DataSourceInfo,
    )> {
        resolver
            .facet_cells(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn boolean(&self, resolver: &mut Resolver<'_>) -> Result<crate::BooleanValues> {
        resolver
            .boolean(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn source_rows(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::data::SourceRows> {
        resolver
            .source_rows(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn primary_rectangle(
        &self,
        resolver: &mut Resolver<'_>,
        name: &str,
        generated: Option<crate::data::GeneratedColumns>,
    ) -> Result<crate::NumericValues> {
        resolver
            .primary_rectangle(&self.reference, name, generated, self.paired_x())
            .map_err(|error| self.context(error))
    }

    pub(crate) fn context(&self, error: crate::Error) -> crate::Error {
        error.with_prefix(&format!(
            "{} (binding {:?}, selector {:?})",
            self.role,
            self.reference.binding,
            self.selector()
        ))
    }
}

pub(crate) struct Group<'a, 'r> {
    pub(crate) fields: &'a dyn TableLike,
    binding: Option<String>,
    path: String,
    domain: String,
    requirements: &'r mut Vec<BindingRequirement>,
    rectangle: Option<String>,
    generated_columns: bool,
    axes: Option<(
        crate::spec::PlotKind,
        [&'a crate::layout::AuthoredAxisSpec; 2],
    )>,
}

impl<'a, 'r> Group<'a, 'r> {
    pub(crate) fn new(
        item: &'a Item,
        allowed: &[&str],
        path: impl Into<String>,
        domain: impl Into<String>,
        fallback: Option<&str>,
        requirements: &'r mut Vec<BindingRequirement>,
    ) -> Result<Self> {
        let mut keys = allowed.to_vec();
        keys.push("binding");
        let fields = table(item, &keys)?;
        let binding = if let Some(binding) = fields.get("binding") {
            Some(
                binding
                    .as_str()
                    .ok_or_else(|| invalid("binding name must be a string"))?
                    .to_owned(),
            )
        } else {
            fallback.map(str::to_owned)
        };
        Ok(Self {
            fields,
            binding,
            path: path.into(),
            domain: domain.into(),
            requirements,
            rectangle: None,
            generated_columns: false,
            axes: None,
        })
    }

    pub(super) fn input_axes(
        mut self,
        kind: crate::spec::PlotKind,
        axes: [&'a crate::layout::AuthoredAxisSpec; 2],
    ) -> Self {
        self.axes = Some((kind, axes));
        self
    }

    pub(crate) fn rectangular(mut self, owner: &str) -> Self {
        self.rectangle = Some(owner.to_owned());
        self
    }

    pub(crate) fn with_generated_columns(mut self, enabled: bool) -> Self {
        self.generated_columns = enabled;
        self
    }
    pub(crate) fn has_generated_columns(&self) -> bool {
        self.generated_columns
    }

    pub(crate) fn required_rows(
        &mut self,
        key: &str,
        value_type: BindingValueType,
    ) -> Result<BindingRequirement> {
        self.optional_scoped(key, value_type, Some(ValueScope::Rows), false)?
            .ok_or_else(|| invalid(format!("{}.{} is required", self.path, key)))
    }

    pub(crate) fn binding(&self) -> Option<&str> {
        self.binding.as_deref()
    }

    /// Nested fields share the parent's binding fallback and row or cell domain.
    pub(crate) fn nested(&mut self, key: &str, allowed: &[&str]) -> Result<Group<'_, '_>> {
        let path = format!("{}.{key}", self.path);
        let item = self
            .fields
            .get(key)
            .ok_or_else(|| invalid(format!("{path} is required")))?;
        self.nested_item(key, item, allowed)
    }

    pub(super) fn nested_item<'b>(
        &'b mut self,
        key: &str,
        item: &'b Item,
        allowed: &[&str],
    ) -> Result<Group<'b, 'b>> {
        let mut group = Group::new(
            item,
            allowed,
            format!("{}.{key}", self.path),
            &self.domain,
            self.binding.as_deref(),
            self.requirements,
        )?;
        group.rectangle.clone_from(&self.rectangle);
        Ok(group)
    }

    /// A role declaration supplies a unit for bare replacements. Observations
    /// alone require compatible metadata on every replacement.
    pub(crate) fn scale_input(
        &mut self,
        key: &str,
        unit: Option<&crate::units::Unit>,
    ) -> Result<BindingRequirement> {
        let mut req = self.required(key, BindingValueType::Numeric)?;
        if let Some(unit) = unit {
            req.declare_scale_unit(unit).map_err(|e| req.context(e))?;
            self.requirements
                .last_mut()
                .expect("registered scale role")
                .clone_from(&req);
        }
        Ok(req)
    }

    pub(crate) fn required(
        &mut self,
        key: &str,
        value_type: BindingValueType,
    ) -> Result<BindingRequirement> {
        self.optional(key, value_type)?
            .ok_or_else(|| invalid(format!("{}.{} is required", self.path, key)))
    }

    pub(crate) fn optional(
        &mut self,
        key: &str,
        value_type: BindingValueType,
    ) -> Result<Option<BindingRequirement>> {
        self.optional_scoped(key, value_type, None, false)
    }

    pub(crate) fn required_list(
        &mut self,
        key: &str,
        value_type: BindingValueType,
    ) -> Result<Vec<BindingRequirement>> {
        let item = self
            .fields
            .get(key)
            .ok_or_else(|| invalid(format!("{}.{} is required", self.path, key)))?;
        let items = super::codec::array_items(item)?;
        if items.len() == 0 {
            return Err(invalid(format!(
                "{}.{} requires at least one entry",
                self.path, key
            )));
        }
        items
            .enumerate()
            .map(|(index, entry)| {
                crate::operation::check()?;
                let role = format!("{}.{key}[{index}]", self.path);
                self.read_requirement(key, role, entry, value_type, None, false)
            })
            .collect()
    }

    /// A projected panel scalar retains its typed row or cell relation.
    pub(crate) fn panel_field(
        &mut self,
        key: &str,
        value_type: BindingValueType,
    ) -> Result<BindingRequirement> {
        self.optional_scoped(key, value_type, None, true)?
            .ok_or_else(|| invalid(format!("{}.{} is required", self.path, key)))
    }

    // Key bindings also serve IDs, splits and selectors. Only the explicit
    // axis declaration or panel field kind supplies a temporal interpretation.
    fn temporal_type(
        &self,
        key: &str,
        value_type: BindingValueType,
        panel: bool,
    ) -> Option<AxisValueType> {
        if value_type != BindingValueType::Key {
            return None;
        }
        let kind = if panel {
            self.fields.get("kind")
        } else {
            self.fields.get(&format!("{key}_type"))
        };
        match kind?.as_str()? {
            "date" => Some(AxisValueType::Date),
            "instant" => Some(AxisValueType::Instant),
            "duration" => Some(AxisValueType::Duration),
            _ => None,
        }
    }

    fn cf_reference(
        &self,
        key: &str,
        panel: bool,
        temporal_type: Option<AxisValueType>,
    ) -> Result<Option<crate::data::CfTimeReference>> {
        let field = match (panel, key) {
            (true, "values") => "cf_time",
            (false, "values") => "values_cf_time",
            (false, "value") => "value_cf_time",
            (false, "category") => "category_cf_time",
            (false, "grid") => "grid_cf_time",
            (false, "individual_ids") => "individual_ids_cf_time",
            (false, "rug_values") => "rug_values_cf_time",
            (false, "x") => "x_cf_time",
            (false, "y") => "y_cf_time",
            (false, "height") => "height_cf_time",
            (false, "time") => "time_cf_time",
            (false, "line_offsets") => "line_offsets_cf_time",
            (false, "lane_lower") => "lane_lower_cf_time",
            (false, "start") => "start_cf_time",
            (false, "end") => "end_cf_time",
            (false, "series_keys") => "series_keys_cf_time",
            (false, "x0") => "x0_cf_time",
            (false, "y0") => "y0_cf_time",
            (false, "x1") => "x1_cf_time",
            (false, "y1") => "y1_cf_time",
            _ => return Ok(None),
        };
        let reference = super::codec::optional_at(self.fields, &self.path, field)?;
        if reference.is_some() && temporal_type != Some(AxisValueType::Instant) {
            return Err(invalid(format!(
                "{}.{field}: CF time requires an instant axis",
                self.path
            )));
        }
        Ok(reference)
    }

    fn binding_shape(
        &self,
        key: &str,
        value_type: BindingValueType,
        scope: Option<ValueScope>,
    ) -> Vec<String> {
        if self.axes.is_some_and(|(kind, _)| {
            matches!(
                kind,
                crate::spec::PlotKind::Bar | crate::spec::PlotKind::HorizontalBar
            )
        }) && self.fields.contains_key("series_keys")
        {
            let categories = format!("{}.categories", self.path);
            let series = format!("{}.series", self.path);
            return match key {
                "category" => vec![categories],
                "series_keys" => vec![series],
                _ => vec![categories, series],
            };
        }
        if let Some(owner) = &self.rectangle {
            match scope {
                Some(ValueScope::Rows) => vec![format!("{owner}.rows")],
                Some(ValueScope::Cells | ValueScope::Wide) => {
                    vec![format!("{owner}.rows"), format!("{owner}.columns")]
                }
                _ if value_type == BindingValueType::NumericVariables => {
                    vec![format!("{owner}.rows"), format!("{owner}.columns")]
                }
                _ => vec![self.domain.clone()],
            }
        } else if value_type == BindingValueType::NumericVariables {
            vec![self.domain.clone(), format!("{}.{key}", self.domain)]
        } else {
            vec![self.domain.clone()]
        }
    }

    fn broadcasts_rows(value_type: BindingValueType, panel: bool) -> bool {
        matches!(
            value_type,
            BindingValueType::Numeric | BindingValueType::Category | BindingValueType::Key
        ) || (panel
            && matches!(
                value_type,
                BindingValueType::Boolean
                    | BindingValueType::TextValues
                    | BindingValueType::EstimateStatus
            ))
    }

    fn optional_scoped(
        &mut self,
        key: &str,
        value_type: BindingValueType,
        default: Option<ValueScope>,
        panel: bool,
    ) -> Result<Option<BindingRequirement>> {
        let Some(item) = self.fields.get(key) else {
            return Ok(None);
        };
        let role = format!("{}.{}", self.path, toml_edit::Key::new(key));
        self.read_requirement(key, role, item, value_type, default, panel)
            .map(Some)
    }

    fn read_requirement(
        &mut self,
        key: &str,
        role: String,
        item: &Item,
        value_type: BindingValueType,
        default: Option<ValueScope>,
        panel: bool,
    ) -> Result<BindingRequirement> {
        let mut reference = DataReference::read(item, self.binding.as_deref())
            .map_err(|error| error.with_prefix(&role))?;
        reference.scope = reference.scope.or(default);
        if reference.scope.is_some() && self.rectangle.is_none() {
            return Err(invalid(format!(
                "{role}: row/cell scope requires an actual rectangular input"
            )));
        }
        if matches!(reference.scope, Some(ValueScope::Rows))
            && !Self::broadcasts_rows(value_type, panel)
        {
            return Err(invalid(format!(
                "{role}: this value role does not broadcast source rows"
            )));
        }
        if value_type == BindingValueType::EstimateStatus
            && reference.scope == Some(ValueScope::Cells)
        {
            return Err(invalid(format!("{role}: direct statuses require a vector")));
        }
        if !panel
            && reference.scope == Some(ValueScope::Cells)
            && value_type == BindingValueType::Key
        {
            return Err(invalid(format!(
                "{role}: typed key roles do not flatten two-dimensional cell rectangles"
            )));
        }
        if reference.scope == Some(ValueScope::Wide) && value_type != BindingValueType::Numeric {
            return Err(invalid(format!(
                "{role}: wide expansion requires numeric variables"
            )));
        }
        if value_type == BindingValueType::NumericVariables && reference.scope.is_some() {
            return Err(invalid(format!(
                "{role}: a primary collection does not have an additional projection scope"
            )));
        }
        let collection = matches!(
            reference.selector,
            BindingSelector::Keys(_)
                | BindingSelector::Indices(_)
                | BindingSelector::Slice(_)
                | BindingSelector::All
                | BindingSelector::NumericOnly
        );
        if collection
            && value_type != BindingValueType::NumericVariables
            && !matches!(reference.scope, Some(ValueScope::Cells | ValueScope::Wide))
        {
            return Err(invalid(format!(
                "{role}: a vector cannot use a column collection selector"
            )));
        }
        let shape = if self
            .axes
            .is_some_and(|(kind, _)| kind == crate::spec::PlotKind::ConfusionMatrix)
        {
            let class = format!("{}.classes", self.path);
            match key {
                "labels" => vec![class],
                "counts" | "mass" | "proportions" => vec![class.clone(), class],
                _ => vec![format!("{}.pairs", self.path)],
            }
        } else {
            self.binding_shape(key, value_type, reference.scope)
        };
        let temporal_type = self.temporal_type(key, value_type, panel);
        let cf_reference = self.cf_reference(key, panel, temporal_type)?;
        let mut requirement = BindingRequirement {
            role,
            reference,
            value_type,
            temporal_type,
            cf_reference,
            shape,
            upstream: Vec::new(),
        };
        let kind = self.axes.map(|(kind, _)| kind);
        let axis = self.axes.and_then(|(kind, axes)| {
            super::measurements::input_axis(kind, key).map(|side| axes[side])
        });
        requirement
            .set_measurement_axis(kind, axis, key)
            .map_err(|e| requirement.context(e))?;
        self.requirements.push(requirement.clone());
        Ok(requirement)
    }
}
