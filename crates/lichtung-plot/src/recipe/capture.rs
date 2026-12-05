//! Extract logical data requirements from actual immutable source captures.

use toml_edit::{InlineTable, Value};

use crate::{
    data::{BindingSelector, DataSourceInfo, SourceRows},
    BooleanValues, CategoryValues, NumericValues, Result,
};

use super::{
    codec::{invalid, Codec},
    keys::selector_pending,
    resolve::DataReference,
    RecipeWarning,
};

pub(crate) struct Capture {
    groups: Vec<Group>,
    names: Vec<String>,
    prefix: String,
    table_base: Option<String>,
    pub(crate) warnings: Vec<RecipeWarning>,
}

struct Group {
    name: String,
    sources: Vec<Captured>,
}

// Cloning these native values shares their immutable storage. This evidence
// is used only during extraction and is never included in the declaration.
struct Captured {
    source: DataSourceInfo,
    columns: Vec<Snapshot>,
}

#[derive(Clone)]
enum Snapshot {
    Numeric(NumericValues),
    Category(CategoryValues),
    Raw(crate::data::RawKeyValues),
    Boolean(BooleanValues),
    Rows(SourceRows),
    Status(crate::data::EstimateStatusBinding),
    Targets(std::sync::Arc<[crate::elements::SignificanceTarget]>),
    Marks(std::sync::Arc<[crate::elements::SignificanceMark]>),
    Facets(std::sync::Arc<[crate::layout::FacetCell]>),
}

impl Snapshot {
    fn agrees(&self, other: &Self) -> Result<Option<bool>> {
        macro_rules! compare {
            ($left:ident, $right:ident, $a:expr, $b:expr) => {{
                if $left.len() != $right.len() {
                    return Ok(Some(false));
                }
                for row in 0..$left.len() {
                    crate::operation::check()?;
                    if $a(row) != $b(row) {
                        return Ok(Some(false));
                    }
                }
                Ok(Some(true))
            }};
        }
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => {
                compare!(a, b, |row| a.get(row).flatten().map(f64::to_bits), |row| b
                    .get(row)
                    .flatten()
                    .map(f64::to_bits))
            }
            (Self::Category(a), Self::Category(b)) => {
                compare!(a, b, |row| a.key_at(row), |row| b.key_at(row))
            }
            (Self::Raw(a), Self::Raw(b)) => compare!(a, b, |row| a.get(row), |row| b.get(row)),
            (Self::Boolean(a), Self::Boolean(b)) => {
                compare!(a, b, |row| a.get(row), |row| b.get(row))
            }
            (Self::Rows(a), Self::Rows(b)) => compare!(a, b, |row| a.get(row), |row| b.get(row)),
            (Self::Status(a), Self::Status(b)) => {
                let (a, b) = (a.statuses(), b.statuses());
                compare!(a, b, |row| a.get(row), |row| b.get(row))
            }
            (Self::Targets(a), Self::Targets(b)) => {
                compare!(a, b, |row| a.get(row), |row| b.get(row))
            }
            (Self::Facets(a), Self::Facets(b)) => {
                compare!(a, b, |row| a.get(row), |row| b.get(row))
            }
            (Self::Marks(a), Self::Marks(b)) => {
                use crate::elements::SignificanceMark;
                if a.len() != b.len() {
                    return Ok(Some(false));
                }
                for (a, b) in a.iter().zip(b.iter()) {
                    crate::operation::check()?;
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
        }
        .encode()
    }

    pub(crate) fn new() -> Self {
        Self {
            groups: Vec::new(),
            names: Vec::new(),
            prefix: String::new(),
            table_base: None,
            warnings: Vec::new(),
        }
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
        while self.names.contains(&name) {
            name = format!("{base}_{ordinal}");
            ordinal += 1;
        }
        self.names.push(name.clone());
        name
    }

    fn group(&mut self, capture: Captured, role: &str) -> Result<String> {
        let source = &capture.source;
        if source.selector().is_some() || source.binding_name().is_some() {
            // A capture that needed its own group should keep its other
            // compatible fields there, before considering older snapshots.
            for same_batch in [true, false] {
                'groups: for group in self.groups.iter_mut().rev() {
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
            let base = source
                .binding_name()
                .or(self.table_base.as_deref())
                .unwrap_or("data")
                .to_owned();
            let name = self.name(&base);
            self.groups.push(Group {
                name: name.clone(),
                sources: vec![capture],
            });
            return Ok(name);
        }
        Ok(self.name(role))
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
        if selector_pending(&selector) {
            self.warnings.push(RecipeWarning::new(
                field,
                &binding,
                "original key cannot be serialized",
            ));
        }
        Ok(DataReference {
            binding,
            value_name: (selector == BindingSelector::Whole).then(|| name.to_owned()),
            selector,
            verbatim_label,
        }
        .encode())
    }

    pub(crate) fn variables(
        &mut self,
        source: &DataSourceInfo,
        values: &[crate::data::NamedNumericValues],
        field: &str,
    ) -> Result<Value> {
        self.reference(
            source,
            values
                .iter()
                .map(|value| Snapshot::Numeric(value.values.clone()))
                .collect(),
            "variables",
            "variables",
            field,
            values
                .iter()
                .any(|value| value.values.name() != value.values.raw_name()),
        )
    }

    pub(crate) fn numeric(
        &mut self,
        values: &NumericValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        if values.get_source().generation().is_some() || !values.vector_source().is_identity() {
            return Err(invalid(format!(
                "{field}: projected source requires its actual collection input declaration"
            )));
        }
        self.reference(
            values.get_source(),
            vec![Snapshot::Numeric(values.clone())],
            values.name(),
            role,
            field,
            values.raw_name() != values.name(),
        )
    }

    pub(crate) fn category(
        &mut self,
        values: &CategoryValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        if values.get_source().generation().is_some() || !values.vector_source().is_identity() {
            return Err(invalid(format!(
                "{field}: projected source requires its actual collection input declaration"
            )));
        }
        self.reference(
            values.get_source(),
            vec![Snapshot::Category(values.clone())],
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
                if values.get_source().generation().is_some()
                    || !values.vector_source().is_identity()
                {
                    return Err(invalid(format!(
                        "{field}: projected key source needs its collection declaration"
                    )));
                }
                self.reference(
                    values.get_source(),
                    vec![Snapshot::Raw(values.clone())],
                    values.name(),
                    role,
                    field,
                    false,
                )
            }
        }
    }

    pub(crate) fn boolean(
        &mut self,
        values: &BooleanValues,
        role: &str,
        field: &str,
    ) -> Result<Value> {
        if values.get_source().generation().is_some() || !values.vector_source().is_identity() {
            return Err(invalid(format!(
                "{field}: projected source requires its actual collection input declaration"
            )));
        }
        self.reference(
            values.get_source(),
            vec![Snapshot::Boolean(values.clone())],
            values.name(),
            role,
            field,
            false,
        )
    }

    pub(crate) fn rows(&mut self, values: &SourceRows, role: &str, field: &str) -> Result<Value> {
        self.reference(
            values.get_source(),
            vec![Snapshot::Rows(values.clone())],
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
            vec![Snapshot::Targets(values.clone())],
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
            vec![Snapshot::Marks(values.clone())],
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
            vec![Snapshot::Facets(values.clone())],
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
        self.reference(
            values.get_source(),
            vec![Snapshot::Status(values.clone())],
            "estimate_status",
            "estimate_status",
            field,
            false,
        )
    }

    pub(crate) fn bindings(&self) -> toml_edit::Table {
        let mut table = toml_edit::Table::new();
        for name in &self.names {
            table.insert(name, toml_edit::Item::Table(toml_edit::Table::new()));
        }
        table
    }
}

fn compatible(left: &Captured, right: &Captured) -> Result<bool> {
    let a = &left.source;
    let b = &right.source;
    if !a.reference().same_source(b.reference()) {
        return Ok(false);
    }
    let same_capture = a.reference() == b.reference();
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

pub(crate) fn portable_key(key: &crate::data::RawKey) -> Result<Value> {
    if selector_pending(&BindingSelector::Key(key.clone())) {
        return Err(invalid("original authored key has no portable declaration"));
    }
    Ok(key.encode())
}
