//! Extract logical data requirements from actual immutable source captures.

use std::{cell::RefCell, rc::Rc};
use toml_edit::{InlineTable, Value};

mod matrix;

use crate::{
    data::{BindingGeneration, BindingSelector, DataSourceInfo, SourceRows, VectorSource},
    BooleanValues, CategoryValues, NumericValues, Result,
};

use super::{
    codec::{invalid, Encode},
    declaration::RowSelection,
    keys::selector_pending,
    resolve::{DataReference, ValueScope},
    RecipeWarning,
};

#[derive(Default)]
struct Namespace {
    groups: Vec<Group>,
    names: Vec<String>,
    explicit_names: Vec<(String, String)>,
    references: std::collections::HashMap<String, (String, BindingSelector)>,
}

pub(crate) struct Capture {
    namespace: Rc<RefCell<Namespace>>,
    prefix: String,
    table_base: Option<String>,
    collection: Option<DataSourceInfo>,
    pub(super) constructor: Option<Vec<(String, crate::data::PanelColumn)>>,
    gather: Option<RowSelection>,
    result_columns: bool,
    zoom_scope: Option<crate::data::InstanceId>,
    pub(crate) warnings: Vec<RecipeWarning>,
}

struct Group {
    direct: bool,
    zoom_scope: Option<crate::data::InstanceId>,
    name: String,
    owner: String,
    sources: Vec<Captured>,
}

// Cloning these native values shares their immutable storage. This evidence
// is used only during extraction and is never included in the declaration.
struct Captured {
    source: DataSourceInfo,
    columns: Vec<Snapshot>,
}

#[derive(Clone)]
enum SnapshotValues {
    Numeric(NumericValues),
    Category(CategoryValues),
    TextValues(crate::data::TextValues),
    Raw(crate::data::RawKeyValues),
    Boolean(BooleanValues),
    Integer(crate::data::IntegerValues),
    Rows(SourceRows),
    Table(std::sync::Arc<Vec<crate::plots::Cell>>),
    Status(crate::data::EstimateStatusBinding),
    Targets(std::sync::Arc<[crate::elements::SignificanceTarget]>),
    Marks(std::sync::Arc<[crate::elements::SignificanceMark]>),
    Facets(std::sync::Arc<[crate::layout::FacetCell]>),
}

#[derive(Clone)]
struct Snapshot {
    values: SnapshotValues,
    start: usize,
    stride: usize,
    len: usize,
}

impl Snapshot {
    fn whole(values: SnapshotValues) -> Self {
        let len = match &values {
            SnapshotValues::Numeric(values) => values.len(),
            SnapshotValues::Category(values) => values.len(),
            SnapshotValues::TextValues(values) => values.len(),
            SnapshotValues::Raw(values) => values.len(),
            SnapshotValues::Boolean(values) => values.len(),
            SnapshotValues::Integer(values) => values.len(),
            SnapshotValues::Rows(values) => values.len(),
            SnapshotValues::Table(values) => values.len(),
            SnapshotValues::Status(values) => values.statuses().len(),
            SnapshotValues::Targets(values) => values.len(),
            SnapshotValues::Marks(values) => values.len(),
            SnapshotValues::Facets(values) => values.len(),
        };
        Self {
            values,
            start: 0,
            stride: 1,
            len,
        }
    }

    fn strided(&self, start: usize, stride: usize, len: usize) -> Self {
        Self {
            values: self.values.clone(),
            start,
            stride,
            len,
        }
    }

    // Observation slots need not be the column source slots (e.g. repeated
    // rows, a Matrix variable, or a second gather over an unrelated column).
    fn gathered_source(
        &self,
        projection: &VectorSource,
        selection: &mut RowSelection,
        field: &str,
    ) -> Result<DataSourceInfo> {
        let source = projection.info();
        let ([len] | [len, _]) = source.selected_shape() else {
            return Err(invalid(format!(
                "{field}: row_slots requires a vector source"
            )));
        };
        selection
            .check_column(*len)
            .map_err(|e| e.with_prefix(field))?;
        let slots = &selection.rows.slots;
        let mismatch = || {
            invalid(format!(
                "{field}: source projection does not match plot row_slots"
            ))
        };
        if source.generation().is_some() || self.len != slots.len() {
            return Err(mismatch());
        }
        match (source.selected_shape(), &self.values) {
            ([_], _)
                if projection.has_distinct_rows()
                    && slots
                        .iter()
                        .enumerate()
                        .all(|(i, &slot)| projection.slot(i) == slot) =>
            {
                Ok(source.clone())
            }
            ([_, _], SnapshotValues::Numeric(values)) => {
                matrix::detached_column(values, slots).ok_or_else(mismatch)
            }
            _ => Err(mismatch()),
        }
    }

    fn column_unit(values: &NumericValues, start: usize) -> Option<&crate::units::Unit> {
        values
            .variable_units()
            .and_then(|vars| vars.columns().nth(start))
            .unwrap_or(values)
            .get_unit()
    }

    fn category_agrees_with(
        cat: &CategoryValues,
        cat_snap: &Self,
        other_val: &SnapshotValues,
        other_snap: &Self,
    ) -> Result<Option<bool>> {
        match other_val {
            SnapshotValues::Numeric(num) => {
                Self::category_agrees_numeric(cat, cat_snap, num, other_snap)
            }
            SnapshotValues::TextValues(_) => Ok(Some(false)),
            SnapshotValues::Category(_)
            | SnapshotValues::Boolean(_)
            | SnapshotValues::Integer(_)
            | SnapshotValues::Rows(_)
            | SnapshotValues::Raw(_) => {
                for row in 0..cat_snap.len {
                    crate::operation::check()?;
                    let c = cat.key_at(cat_snap.start + row * cat_snap.stride);
                    let idx = other_snap.start + row * other_snap.stride;
                    let o = match other_val {
                        SnapshotValues::Category(v) => v.key_at(idx),
                        SnapshotValues::Boolean(v) => {
                            v.get(idx).flatten().map(crate::data::RawKey::Boolean)
                        }
                        SnapshotValues::Integer(v) => v
                            .get(idx)
                            .flatten()
                            .cloned()
                            .map(crate::data::RawKey::Integer),
                        SnapshotValues::Rows(v) => {
                            v.get(idx).map(|id| crate::data::RawKey::Integer(id.into()))
                        }
                        SnapshotValues::Raw(v) => v.get(idx).flatten().cloned(),
                        _ => unreachable!(),
                    };
                    if c != o {
                        return Ok(Some(false));
                    }
                }
                Ok(Some(true))
            }
            _ => Ok(None),
        }
    }

    fn category_agrees_numeric(
        cat: &CategoryValues,
        cat_snap: &Self,
        num: &NumericValues,
        num_snap: &Self,
    ) -> Result<Option<bool>> {
        if Self::column_unit(num, num_snap.start).is_some() {
            return Ok(Some(false));
        }
        let crate::data::KeyValues::Raw(_) = cat.key_values() else {
            return Ok(None);
        };
        for row in 0..cat_snap.len {
            crate::operation::check()?;
            let c = cat.key_at(cat_snap.start + row * cat_snap.stride);
            let n = num.get(num_snap.start + row * num_snap.stride).flatten();
            let same = match (c, n) {
                (None, None) => true,
                (Some(crate::data::RawKey::Float(k)), Some(f)) => k.to_bits() == f.to_bits(),
                (Some(crate::data::RawKey::Integer(k)), Some(f)) => {
                    crate::numeric::binary::signed_ratio(k.to_bigint(), 1_u8.into())
                        .ok()
                        .is_some_and(|v| v.to_bits() == f.to_bits())
                }
                _ => false,
            };
            if !same {
                return Ok(Some(false));
            }
        }
        Ok(Some(true))
    }

    fn agrees(&self, other: &Self) -> Result<Option<bool>> {
        if self.len != other.len {
            return Ok(Some(false));
        }
        macro_rules! compare {
            ($a:expr, $b:expr) => {{
                for row in 0..self.len {
                    crate::operation::check()?;
                    if $a(self.start + row * self.stride) != $b(other.start + row * other.stride) {
                        return Ok(Some(false));
                    }
                }
                Ok(Some(true))
            }};
        }
        match (&self.values, &other.values) {
            (SnapshotValues::Numeric(a), SnapshotValues::Numeric(b)) => {
                if Self::column_unit(a, self.start) != Self::column_unit(b, other.start) {
                    return Ok(Some(false));
                }
                compare!(|row| a.get(row).flatten().map(f64::to_bits), |row| b
                    .get(row)
                    .flatten()
                    .map(f64::to_bits))
            }
            (SnapshotValues::Category(cat), other_val) => {
                Self::category_agrees_with(cat, self, other_val, other)
            }
            (other_val, SnapshotValues::Category(cat)) => {
                Self::category_agrees_with(cat, other, other_val, self)
            }
            (SnapshotValues::TextValues(a), SnapshotValues::TextValues(b)) => {
                compare!(|row| a.get(row), |row| b.get(row))
            }
            // A native tree column cannot also supply a scalar interpretation.
            (SnapshotValues::TextValues(_), _) | (_, SnapshotValues::TextValues(_)) => {
                Ok(Some(false))
            }
            (SnapshotValues::Raw(a), SnapshotValues::Raw(b)) => {
                compare!(|row| a.get(row), |row| b.get(row))
            }
            (SnapshotValues::Integer(a), SnapshotValues::Integer(b)) => {
                compare!(|row| a.get(row), |row| b.get(row))
            }
            (SnapshotValues::Boolean(a), SnapshotValues::Boolean(b)) => {
                compare!(|row| a.get(row), |row| b.get(row))
            }
            (SnapshotValues::Rows(_), SnapshotValues::Table(_)) => other.agrees(self),
            (SnapshotValues::Table(cells), SnapshotValues::Rows(ids)) => {
                for row in 0..self.len {
                    crate::operation::check()?;
                    let cell = &cells[self.start + row * self.stride];
                    // A replacement belongs to its own binding. Its value
                    // provides no evidence about the original ID column.
                    if cell
                        .edit()
                        .is_some_and(crate::plots::CellEdit::replaces_value)
                    {
                        return Ok(None);
                    }
                    let crate::plots::CellValue::Integer(value) = cell.value() else {
                        return Ok(Some(false));
                    };
                    if value.to_usize() != ids.get(other.start + row * other.stride) {
                        return Ok(Some(false));
                    }
                }
                Ok(Some(true))
            }
            (SnapshotValues::Rows(a), SnapshotValues::Rows(b)) => {
                compare!(|row| a.get(row), |row| b.get(row))
            }
            (SnapshotValues::Status(a), SnapshotValues::Status(b)) => {
                let (a, b) = (a.statuses(), b.statuses());
                compare!(|row| a.get(row), |row| b.get(row))
            }
            (SnapshotValues::Targets(a), SnapshotValues::Targets(b)) => {
                compare!(|row| a.get(row), |row| b.get(row))
            }
            (SnapshotValues::Facets(a), SnapshotValues::Facets(b)) => {
                compare!(|row| a.get(row), |row| b.get(row))
            }
            (SnapshotValues::Marks(a), SnapshotValues::Marks(b)) => {
                use crate::elements::SignificanceMark;
                for row in 0..self.len {
                    crate::operation::check()?;
                    let a = &a[self.start + row * self.stride];
                    let b = &b[other.start + row * other.stride];
                    let same = match (a, b) {
                        (SignificanceMark::PValue(a), SignificanceMark::PValue(b)) => {
                            a.to_bits() == b.to_bits()
                        }
                        _ => a == b,
                    };
                    if !same {
                        return Ok(Some(false));
                    }
                }
                Ok(Some(true))
            }

            _ => Ok(None),
        }
    }
}

impl Capture {
    pub(crate) fn independent(&mut self, role: &str) -> Value {
        DataReference {
            binding: self.name(role),
            selector: BindingSelector::Whole,
            value_name: None,
            verbatim_label: false,
            scope: None,
            measurements: None,
        }
        .fields()
        .into()
    }

    pub(crate) fn new() -> Self {
        Self {
            namespace: Rc::default(),
            prefix: String::new(),
            table_base: None,
            collection: None,
            constructor: None,
            gather: None,
            result_columns: false,
            zoom_scope: None,
            warnings: Vec::new(),
        }
    }

    pub(super) fn text_owner(&self) -> Self {
        Self {
            namespace: self.namespace.clone(),
            prefix: self.prefix.clone(),
            table_base: None,
            collection: None,
            constructor: None,
            gather: None,
            result_columns: false,
            zoom_scope: None,
            warnings: Vec::new(),
        }
    }

    pub(crate) fn zoom_owner<T>(
        &mut self,
        group: Option<crate::data::InstanceId>,
        call: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let previous = std::mem::replace(&mut self.zoom_scope, group);
        let result = call(self);
        self.zoom_scope = previous;
        result
    }

    pub(crate) fn owner<T>(
        &mut self,
        owner: &str,
        call: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let prefix = format!("{}{owner}_", self.prefix);
        let previous = std::mem::replace(&mut self.prefix, prefix);
        let result = call(self);
        self.prefix = previous;
        result
    }

    pub(crate) fn table_group<T>(
        &mut self,
        base: &str,
        call: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let previous = self.table_base.replace(base.to_owned());
        let result = call(self);
        self.table_base = previous;
        result
    }

    fn name(&mut self, base: &str) -> String {
        let base = format!("{}{base}", self.prefix);
        let mut name = base.clone();
        let mut ordinal = 2;
        let mut namespace = self.namespace.borrow_mut();
        while namespace.names.contains(&name) {
            name = format!("{base}_{ordinal}");
            ordinal += 1;
        }
        namespace.names.push(name.clone());
        name
    }

    fn group(&mut self, capture: Captured, role: &str) -> Result<String> {
        let source = &capture.source;
        let direct = source.selector().is_none() && source.binding_name().is_none();
        if !direct || self.zoom_scope.is_some() {
            // A capture that needed its own group should keep its other
            // compatible fields there, before considering older snapshots.
            for same_batch in [true, false] {
                'groups: for group in self.namespace.borrow_mut().groups.iter_mut().rev() {
                    if group.direct != direct {
                        continue;
                    }
                    let linked = self.zoom_scope.is_some() && self.zoom_scope == group.zoom_scope;
                    if direct && !linked {
                        continue;
                    }
                    let cross_owner = linked
                        || source.binding_name().is_some_and(|name| {
                            group.sources.iter().any(|previous| {
                                previous.source.binding_name() == Some(name)
                                    && source.reference().same_source(previous.source.reference())
                            })
                        });
                    if group.owner != self.prefix && !cross_owner {
                        continue;
                    }
                    if group
                        .sources
                        .iter()
                        .any(|previous| previous.source.reference() == source.reference())
                        != same_batch
                    {
                        continue;
                    }
                    for previous in &group.sources {
                        if !compatible(previous, &capture)? {
                            continue 'groups;
                        }
                    }
                    let name = group.name.clone();
                    group.sources.push(capture);
                    return Ok(name);
                }
            }
            let base = if direct {
                role.to_owned()
            } else {
                source
                    .binding_name()
                    .or(self.table_base.as_deref())
                    .unwrap_or("data")
                    .to_owned()
            };
            let name = self.name(&base);
            if let Some(explicit) = source.binding_name() {
                self.namespace
                    .borrow_mut()
                    .explicit_names
                    .push((name.clone(), explicit.to_owned()));
            }
            self.namespace.borrow_mut().groups.push(Group {
                direct,
                zoom_scope: self.zoom_scope.clone(),
                name: name.clone(),
                owner: self.prefix.clone(),
                sources: vec![capture],
            });
            return Ok(name);
        }
        Ok(self.name(role))
    }

    pub(crate) fn content_reference(
        &mut self,
        source: &DataSourceInfo,
        role: &str,
        path: &str,
    ) -> Result<Value> {
        self.content_columns(source, Vec::new(), role, path)
    }

    pub(crate) fn table_reference(
        &mut self,
        source: &DataSourceInfo,
        data: &crate::plots::table::TableData,
        path: &str,
    ) -> Result<Value> {
        let columns = crate::data::source::collect_source((0..data.shape.1).map(|slot| {
            let cells = data
                .column_cells(slot)
                .ok_or_else(|| invalid("missing table column"))?;
            Ok(Snapshot::whole(SnapshotValues::Table(cells.clone())))
        }))?;
        self.content_columns(source, columns, "data", path)
    }

    fn content_columns(
        &mut self,
        source: &DataSourceInfo,
        columns: Vec<Snapshot>,
        role: &str,
        path: &str,
    ) -> Result<Value> {
        let binding = self.group(
            Captured {
                source: source.clone(),
                columns,
            },
            role,
        )?;
        let selector = source.selector().cloned().unwrap_or(BindingSelector::Whole);
        Ok(self.selected_reference(binding, selector, None, path, false))
    }

    fn reference(
        &mut self,
        source: &DataSourceInfo,
        columns: Vec<Snapshot>,
        name: &str,
        role: &str,
        field: &str,
        verbatim_label: bool,
    ) -> Result<Value> {
        let binding = self.group(
            Captured {
                source: source.clone(),
                columns,
            },
            role,
        )?;
        let selector = source.selector().cloned().unwrap_or(BindingSelector::Whole);
        let value_name = (selector == BindingSelector::Whole).then(|| name.to_owned());
        Ok(self.selected_reference(binding, selector, value_name, field, verbatim_label))
    }

    fn selected_reference(
        &mut self,
        binding: String,
        selector: BindingSelector,
        value_name: Option<String>,
        field: &str,
        verbatim_label: bool,
    ) -> Value {
        if selector_pending(&selector) {
            self.warnings.push(RecipeWarning::new(
                field,
                &binding,
                "original key cannot be serialized",
            ));
        }
        DataReference {
            binding,
            value_name,
            selector,
            verbatim_label,
            scope: None,
            measurements: None,
        }
        .fields()
        .into()
    }

    /// A frozen result has its own row domains. A key projected from a sample
    /// may occur once per density node, so the original sample column cannot
    /// serve as a binding for those nodes. Authored selectors remain intact.
    pub(super) fn with_result_columns<T>(
        &mut self,
        frozen: bool,
        capture: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let previous = std::mem::replace(&mut self.result_columns, frozen);
        let result = capture(self);
        self.result_columns = previous;
        result
    }

    pub(crate) fn finish_gather(&mut self) {
        self.gather = None;
    }

    pub(crate) fn begin_plot(&mut self, rows: Option<&std::sync::Arc<crate::data::PanelRows>>) {
        self.gather = rows.cloned().map(RowSelection::new);
        self.collection = None;
    }

    /// Register a mapped primary before its dimensions and earlier ordered
    /// fields. The primary itself is captured once at its ordinary role path.
    pub(crate) fn begin_panel(&mut self, inputs: &crate::data::PanelInputs) {
        self.collection = inputs.rectangle_source().cloned();
    }

    /// Execute `f` for a nested plot (e.g. an attached scientific overlay layer) without
    /// clobbering the enclosing plot's active table/collection binding context.
    pub(crate) fn with_nested_plot<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let saved_rows = self.gather.take();
        let saved = self.collection.take();
        let out = f(self);
        self.collection = saved;
        self.gather = saved_rows;
        out
    }

    pub(crate) fn primary_rectangle(
        &mut self,
        values: &NumericValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let source = values.get_source();
        let columns = rectangle_snapshots(
            source,
            &Snapshot::whole(SnapshotValues::Numeric(values.clone())),
        )?;
        if !values.vector_source().is_identity() {
            return Err(invalid(format!(
                "{field}: primary rectangle is not a complete row-major capture"
            )));
        }
        self.collection = Some(source.clone());
        // The actual flattened semantic value name is independent of its field keys.
        let value = self.reference(source, columns, values.name(), role, field, false)?;
        observed_values(with_value_name(value, values.name()), values)
    }

    pub(crate) fn pixel_rectangle(
        &mut self,
        width: usize,
        height: usize,
        values: &[Option<f64>],
        source: Option<&DataSourceInfo>,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let Some(source) = source else {
            return Ok(self.independent(role));
        };
        if source.selected_shape() != [height, width] {
            return Ok(self.independent(role));
        }
        let numeric = NumericValues::nullable(role, values.iter().copied());
        let columns =
            rectangle_snapshots(source, &Snapshot::whole(SnapshotValues::Numeric(numeric)))?;
        let mut value = self.reference(source, columns, role, role, field, false)?;
        if let Some(table) = value.as_inline_table_mut() {
            table.remove("value_name");
        }
        Ok(value)
    }

    fn projected(
        &mut self,
        projection: &VectorSource,
        snapshot: Snapshot,
        name: &str,
        role: &str,
        field: &str,
        verbatim_label: bool,
    ) -> Result<Value> {
        // The selector belongs to the enclosing map. The private Plot
        // recipe receives the already selected, unprojected vector.
        if self.constructor.is_some() && super::panel::component_domain(field).is_some() {
            use crate::data::PanelColumn;
            let column = match snapshot.values {
                SnapshotValues::Numeric(v) => PanelColumn::Numeric(v),
                SnapshotValues::Category(v) => PanelColumn::Category(v),
                _ => return Err(invalid(format!("{field}: expected a geometry vector"))),
            };
            let binding = self.name(role);
            self.constructor
                .as_mut()
                .expect("constructor capture")
                .push((binding.clone(), column));
            return Ok(self.selected_reference(
                binding,
                BindingSelector::Whole,
                None,
                field,
                verbatim_label,
            ));
        }
        if self.result_columns && !projection.is_identity() {
            return self.reference(
                &DataSourceInfo::direct(vec![snapshot.len]),
                vec![snapshot],
                name,
                role,
                field,
                verbatim_label,
            );
        }
        if let Some(selection) = &mut self.gather {
            let source = snapshot.gathered_source(projection, selection, field)?;
            return self.reference(&source, vec![snapshot], name, role, field, verbatim_label);
        }
        let source = projection.info();
        let (columns, scope) = if let Some(copies) = projection.row_repetition() {
            let [rows] = source.member_shape() else {
                return Err(invalid(format!(
                    "{field}: repeated rows require a one-dimensional original source"
                )));
            };
            let Some(rectangle) = &self.collection else {
                return Err(invalid(format!(
                    "{field}: row scope requires the actual collection"
                )));
            };
            if rectangle.selected_shape() != [*rows, copies] {
                return Err(invalid(format!(
                    "{field}: row projection does not match the collection"
                )));
            }
            (
                vec![snapshot.strided(0, copies, *rows)],
                Some(ValueScope::Rows),
            )
        } else if projection.is_identity() && source.selected_shape().len() == 2 {
            let Some(rectangle) = &self.collection else {
                return Err(invalid(format!(
                    "{field}: cell rectangle requires the actual collection"
                )));
            };
            if source.selected_shape() != rectangle.selected_shape() {
                return Err(invalid(format!(
                    "{field}: cell rectangle does not match the primary input"
                )));
            }
            (
                rectangle_snapshots(source, &snapshot)?,
                Some(
                    if source.generation() == Some(BindingGeneration::WideExpansion) {
                        ValueScope::Wide
                    } else {
                        ValueScope::Cells
                    },
                ),
            )
        } else if projection.is_identity() && source.generation().is_none() {
            (vec![snapshot], None)
        } else {
            return Err(invalid(format!(
                "{field}: source projection requires its actual collection declaration"
            )));
        };
        let value = self.reference(source, columns, name, role, field, verbatim_label)?;
        let value = if matches!(scope, Some(ValueScope::Cells | ValueScope::Wide)) {
            with_value_name(value, name)
        } else {
            value
        };
        Ok(with_scope(value, scope))
    }

    pub(crate) fn numeric(
        &mut self,
        values: &NumericValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let value = self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Numeric(values.clone())),
            values.name(),
            role,
            field,
            values.raw_name() != values.name(),
        )?;
        observed_values(value, values)
    }

    pub(crate) fn integer_matrix_2d(
        &mut self,
        array: &crate::data::NdArray<crate::data::ExactInteger, 2>,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let columns = crate::data::source::collect_source(
            super::bindings::integer_matrix_columns(array)?
                .into_iter()
                .map(|column| Ok(Snapshot::whole(SnapshotValues::Integer(column)))),
        )?;
        self.reference(array.get_source(), columns, role, role, field, false)
    }

    /// Capture an independent two-dimensional `[rows, cols]` numeric matrix
    /// (such as [`crate::data::IntervalBands`] lower/upper endpoint matrices)
    /// under its actual 2D source without flattening into synthetic columns.
    pub(crate) fn numeric_matrix_2d(
        &mut self,
        array: &crate::data::NdArray<f64, 2>,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let columns = crate::data::source::collect_source(
            super::bindings::matrix_columns(array)?
                .into_iter()
                .map(|column| Ok(Snapshot::whole(SnapshotValues::Numeric(column)))),
        )?;
        self.reference(array.get_source(), columns, role, role, field, false)
    }

    fn generated_category(
        &self,
        projection: &VectorSource,
        len: usize,
        field: &str,
    ) -> Result<Option<Value>> {
        let source = projection.info();
        if source.generation() == Some(BindingGeneration::ColumnNames) {
            let collection = self.collection.as_ref().ok_or_else(|| {
                invalid(format!(
                    "{field}: generated column identity requires its actual primary collection"
                ))
            })?;
            if source.reference() != collection.reference()
                || source.selector() != collection.selector()
                || source.selected_shape() != collection.selected_shape()
            {
                return Err(invalid(format!(
                    "{field}: generated column identity belongs to another collection"
                )));
            }
            let [rows, columns] = collection.selected_shape() else {
                return Err(invalid(
                    "generated column identity requires an actual rectangle",
                ));
            };
            if projection.column_cycle() != Some(*columns)
                || rows.checked_mul(*columns) != Some(len)
            {
                return Err(invalid(format!(
                    "{field}: selected column identities are not a complete generated projection"
                )));
            }
            let policy = source
                .column_generation()
                .ok_or_else(|| invalid("missing original generated-column identity policy"))?;
            if collection.column_generation() != Some(policy) {
                return Err(invalid(
                    "generated column identity differs from its actual collection policy",
                ));
            }
            let mut fields = InlineTable::new();
            fields.insert("generated", "columns".into());
            return Ok(Some(fields.into()));
        }
        Ok(None)
    }

    pub(crate) fn numeric_or_positions(
        &mut self,
        values: &NumericValues,
        name: &str,
        path: &str,
    ) -> Result<Value> {
        if values.get_source().generation() == Some(BindingGeneration::RowPosition) {
            let source = values.get_source();
            let collection = self.collection.as_ref().ok_or_else(|| {
                invalid("generated row positions require the actual primary collection")
            })?;
            if source.reference() != collection.reference()
                || source.selector() != collection.selector()
                || source.selected_shape() != collection.selected_shape()
            {
                return Err(invalid("row positions belong to another collection"));
            }
            let [rows, columns] = collection.selected_shape() else {
                return Err(invalid("row positions require an actual rectangle"));
            };
            let projection = values.vector_source();
            if rows.checked_mul(*columns) != Some(values.len())
                || !(projection.row_repetition() == Some(*columns)
                    || (*columns == 1 && projection.is_identity()))
            {
                return Err(invalid(
                    "row positions are not a complete generated projection",
                ));
            }
            let mut fields = InlineTable::new();
            fields.insert("generated", "rows".into());
            return Ok(fields.into());
        }
        self.numeric(values, name, path)
    }

    pub(crate) fn text_values(
        &mut self,
        values: &crate::data::TextValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        self.projected(
            &values.source,
            Snapshot::whole(SnapshotValues::TextValues(values.clone())),
            values.name(),
            role,
            field,
            false,
        )
    }

    pub(crate) fn category(
        &mut self,
        values: &CategoryValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        if let Some(generated) =
            self.generated_category(values.vector_source(), values.len(), field)?
        {
            return Ok(generated);
        }
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Category(values.clone())),
            values.original_name(),
            role,
            field,
            values.name() != values.original_name(),
        )
    }

    pub(crate) fn keys(
        &mut self,
        values: &crate::data::KeyValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        match values {
            crate::data::KeyValues::Strings(values) => self.category(values, role, field),
            crate::data::KeyValues::Raw(values) => {
                if let Some(generated) =
                    self.generated_category(values.vector_source(), values.len(), field)?
                {
                    return Ok(generated);
                }
                self.projected(
                    values.vector_source(),
                    Snapshot::whole(SnapshotValues::Raw(values.clone())),
                    values.name(),
                    role,
                    field,
                    false,
                )
            }
        }
    }

    pub(crate) fn integer(
        &mut self,
        values: &crate::data::IntegerValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Integer(values.clone())),
            values.name(),
            role,
            field,
            false,
        )
    }

    pub(crate) fn boolean(
        &mut self,
        values: &BooleanValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Boolean(values.clone())),
            values.name(),
            role,
            field,
            false,
        )
    }

    pub(crate) fn temporal_dates(
        &mut self,
        values: &crate::data::DateValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let raw = crate::data::RawKeyValues::nullable(
            values.name(),
            values
                .iter()
                .map(|value| value.map(crate::data::RawKey::Date)),
        )?;
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Raw(raw)),
            values.name(),
            role,
            field,
            false,
        )
    }

    pub(crate) fn temporal_instants(
        &mut self,
        values: &crate::data::TimeValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let raw = crate::data::RawKeyValues::nullable(
            values.name(),
            values
                .iter()
                .map(|value| value.cloned().map(crate::data::RawKey::Instant)),
        )?;
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Raw(raw)),
            values.name(),
            role,
            field,
            false,
        )
    }

    pub(crate) fn temporal_durations(
        &mut self,
        values: &crate::data::DurationValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        let raw = crate::data::RawKeyValues::nullable(
            values.name(),
            values
                .iter()
                .map(|value| value.map(crate::data::RawKey::Duration)),
        )?;
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Raw(raw)),
            values.name(),
            role,
            field,
            false,
        )
    }

    pub(crate) fn rows(&mut self, values: &SourceRows, role: &str, field: &str) -> Result<Value> {
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Rows(values.clone())),
            "row_id",
            role,
            field,
            false,
        )
    }

    pub(crate) fn significance_targets(
        &mut self,
        source: &DataSourceInfo,
        values: &std::sync::Arc<[crate::elements::SignificanceTarget]>,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        self.reference(
            source,
            vec![Snapshot::whole(SnapshotValues::Targets(values.clone()))],
            role,
            role,
            field,
            false,
        )
    }

    pub(crate) fn significance_marks(
        &mut self,
        source: &DataSourceInfo,
        values: &std::sync::Arc<[crate::elements::SignificanceMark]>,
        field: &str,
    ) -> Result<Value> {
        self.reference(
            source,
            vec![Snapshot::whole(SnapshotValues::Marks(values.clone()))],
            "marks",
            "marks",
            field,
            false,
        )
    }

    pub(crate) fn facet_cells(
        &mut self,
        source: &DataSourceInfo,
        values: &std::sync::Arc<[crate::layout::FacetCell]>,
        field: &str,
    ) -> Result<Value> {
        self.reference(
            source,
            vec![Snapshot::whole(SnapshotValues::Facets(values.clone()))],
            "result_facets",
            "result_facets",
            field,
            false,
        )
    }

    pub(crate) fn statuses(
        &mut self,
        values: &crate::data::EstimateStatusBinding,
        field: &str,
    ) -> Result<Value> {
        self.projected(
            values.vector_source(),
            Snapshot::whole(SnapshotValues::Status(values.clone())),
            "estimate_status",
            "estimate_status",
            field,
            false,
        )
    }

    pub(crate) fn final_names(&self) -> Vec<(String, String)> {
        use std::collections::{HashMap, HashSet};
        let namespace = self.namespace.borrow();
        let mut counts = HashMap::new();
        for (_, name) in &namespace.explicit_names {
            *counts.entry(name.as_str()).or_insert(0_usize) += 1;
        }
        let preferred: HashMap<_, _> = namespace
            .explicit_names
            .iter()
            .filter(|(_, name)| counts[name.as_str()] == 1)
            .map(|(provisional, name)| (provisional.as_str(), name.as_str()))
            .collect();
        let mut used: HashSet<String> = preferred.values().map(|name| (*name).to_owned()).collect();
        namespace
            .names
            .iter()
            .map(|current| {
                let assigned = if let Some(name) = preferred.get(current.as_str()) {
                    (*name).to_owned()
                } else {
                    let mut candidate = current.clone();
                    let mut ordinal = 2;
                    while !used.insert(candidate.clone()) {
                        candidate = format!("{current}_{ordinal}");
                        ordinal += 1;
                    }
                    candidate
                };
                (current.clone(), assigned)
            })
            .collect()
    }

    pub(crate) fn bindings(&self) -> toml_edit::Table {
        self.binding_table(str::to_owned)
    }

    pub(super) fn binding_table(&self, rename: impl Fn(&str) -> String) -> toml_edit::Table {
        let namespace = self.namespace.borrow();
        let entries = namespace
            .names
            .iter()
            .map(|name| {
                let source = namespace.references.get(name).map(|(parent, selector)| {
                    super::BindingSource::binding(rename(parent)).selector(selector.clone())
                });
                (rename(name), source)
            })
            .collect();
        super::resolve::Registry {
            entries,
            default: None,
        }
        .encode()
    }
}

fn rectangle_snapshots(source: &DataSourceInfo, snapshot: &Snapshot) -> Result<Vec<Snapshot>> {
    let [rows, columns] = source.selected_shape() else {
        return Err(invalid("expected actual rectangular source"));
    };
    if rows.checked_mul(*columns) != Some(snapshot.len) || *columns == 0 {
        return Err(invalid("rectangle shape does not match captured members"));
    }
    crate::data::source::collect_source(
        (0..*columns).map(|column| Ok(snapshot.strided(column, *columns, *rows))),
    )
}

pub(crate) fn with_value_name(mut value: Value, name: &str) -> Value {
    let fields = value.as_inline_table_mut().expect("data reference");
    if !fields.contains_key("generated") {
        fields.insert("value_name", name.into());
    }
    value
}

pub(crate) fn with_scope(mut value: Value, scope: Option<ValueScope>) -> Value {
    if let Some(scope) = scope {
        value
            .as_inline_table_mut()
            .expect("data reference")
            .insert("scope", scope.encode());
    }
    value
}

fn compatible(left: &Captured, right: &Captured) -> Result<bool> {
    let a = &left.source;
    let b = &right.source;
    if !a.reference().same_source(b.reference()) {
        return Ok(false);
    }
    let same_capture = a.reference() == b.reference();
    if left.columns.is_empty() || right.columns.is_empty() {
        return Ok(same_capture
            && (a.selector() != b.selector()
                || (left.columns.is_empty() && right.columns.is_empty())));
    }
    let (Some(a_indices), Some(b_indices)) = (a.selected_indices(), b.selected_indices()) else {
        if !same_capture {
            return Ok(false);
        }
        // A structured object can contain members with independent shapes.
        // A repeated selection of the same member still needs consistent data.
        return if a.selector() == b.selector() {
            matching_column(left, right, 0, 0, same_capture)
        } else {
            Ok(true)
        };
    };
    if a.source_shape() != b.source_shape() {
        return Ok(false);
    }
    for (i, a_index) in a_indices.iter().enumerate() {
        for (j, b_index) in b_indices.iter().enumerate() {
            crate::operation::check()?;
            let a_key = a.selected_keys().and_then(|keys| keys.get(i));
            let b_key = b.selected_keys().and_then(|keys| keys.get(j));
            if a_index == b_index {
                if a_key != b_key || !matching_column(left, right, i, j, same_capture)? {
                    return Ok(false);
                }
            } else if a_key.is_some() && a_key == b_key {
                // Conflicting actual column positions of the same original
                // key cannot describe one shared logical rectangle.
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn matching_column(
    left: &Captured,
    right: &Captured,
    i: usize,
    j: usize,
    same_capture: bool,
) -> Result<bool> {
    if let (Some(a), Some(b)) = (left.columns.get(i), right.columns.get(j)) {
        if let Some(agrees) = a.agrees(b)? {
            return Ok(agrees);
        }
    }
    // Different logical role interpretations (e.g. a text token as category
    // and number) can share a known capture but do not prove a later one.
    Ok(same_capture)
}

pub(crate) fn group_record(mode: &str, fields: InlineTable) -> Value {
    let mut input = InlineTable::new();
    input.insert(mode, fields.into());
    input.into()
}

pub(crate) fn check_portable_key(key: &crate::data::RawKey) -> Result<()> {
    if super::keys::unresolved(key) {
        return Err(invalid("original authored key has no portable declaration"));
    }
    Ok(())
}

pub(crate) fn portable_key(key: &crate::data::RawKey) -> Result<Value> {
    check_portable_key(key)?;
    Ok(key.encode())
}

fn observed_values(mut reference: Value, values: &NumericValues) -> Result<Value> {
    if let Some(columns) = values.variable_units() {
        return observed_columns(reference, Some(values.get_source()), columns.columns());
    }
    if let Some(unit) = values.get_unit() {
        reference
            .as_inline_table_mut()
            .expect("numeric reference")
            .insert("observed_unit", super::units::encode_unit(unit)?);
    }
    Ok(reference)
}

fn observed_columns<'a>(
    mut reference: Value,
    source: Option<&DataSourceInfo>,
    columns: impl Iterator<Item = &'a NumericValues>,
) -> Result<Value> {
    let mut observations = toml_edit::Array::new();
    for (i, column) in columns.enumerate() {
        let Some(unit) = column.get_unit() else {
            continue;
        };
        // A positional selection still addresses the same slots after a
        // header change. Discovery, in contrast, follows named fields.
        let selector = if let Some(key) = source
            .filter(|s| {
                !matches!(
                    s.selector(),
                    Some(BindingSelector::Indices(_) | BindingSelector::Slice(_))
                )
            })
            .and_then(DataSourceInfo::selected_keys)
            .and_then(|keys| keys.get(i))
        {
            BindingSelector::Key(key.clone())
        } else if let Some(index) = source
            .and_then(DataSourceInfo::selected_indices)
            .and_then(|indices| indices.get(i))
        {
            BindingSelector::Index(
                isize::try_from(*index)
                    .map_err(|_| invalid("column position exceeds signed index range"))?,
            )
        } else {
            BindingSelector::Key(
                column
                    .field_key()
                    .cloned()
                    .unwrap_or_else(|| column.name().into()),
            )
        };
        observations.push(
            super::columns::ColumnOption::Unit.record(&selector, super::units::encode_unit(unit)?),
        );
    }
    if !observations.is_empty() {
        reference
            .as_inline_table_mut()
            .expect("collection reference")
            .insert("observed_column_units", observations.into());
    }
    Ok(reference)
}
