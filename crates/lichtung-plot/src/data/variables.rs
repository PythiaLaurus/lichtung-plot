//! Original ordered matrix variables.

use std::sync::Arc;

use super::{DataSourceInfo, RawKey};
use crate::{
    errors::{Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext, OperationPhase},
    Error, NumericValues, Result,
};

/// One actual variable and its original scientific identity.
#[derive(Debug, Clone)]
pub struct NamedNumericValues {
    /// Complete original variable key.
    pub key: RawKey,
    /// Original numeric column.
    pub values: NumericValues,
}

impl NamedNumericValues {
    /// Unit of this original variable, independent of the other columns.
    #[must_use]
    pub fn get_unit(&self) -> Option<&crate::units::Unit> {
        self.values.get_unit()
    }
}

/// One immutable directory. X is the leading slice, Y references the same
/// slots (possibly reordered) and appends only previously unseen variables.
#[derive(Clone, Debug)]
struct Catalog {
    variables: Vec<NamedNumericValues>,
    x_len: usize,
    y: Vec<usize>,
    row_for: Vec<Option<usize>>,
    pairs: bool,
    // The same column may be selected by different rules on each axis.
    // Deduplicating its values must not discard either selection.
    pair_sources: Option<[DataSourceInfo; 2]>,
    indices: std::collections::HashMap<RawKey, usize>,
    issue: Option<String>,
}

/// Ordered Matrix declarations and their position-based corner selection.
#[derive(Debug, Clone)]
pub struct VariableValues {
    catalog: Arc<Catalog>,
    corner: bool,
}

fn named(values: NumericValues) -> NamedNumericValues {
    let key = values
        .field_key()
        .cloned()
        .unwrap_or_else(|| RawKey::from(values.name()));
    NamedNumericValues { key, values }
}

// NumericValues equality preserves validity and exact f64 bits, but deliberately
// ignores provenance. Equal observations from independent captures are not a join.
fn same_binding(a: &NumericValues, b: &NumericValues) -> bool {
    let panels = [a.vector_source().panel(), b.vector_source().panel()];
    a.get_source() == b.get_source()
        && (panels.iter().all(Option::is_none)
            || super::PanelRows::common(panels.into_iter()).is_some())
        && a == b
        && (0..a.len()).all(|i| a.source_slot(i) == b.source_slot(i))
}

impl VariableValues {
    pub(crate) fn with_source_units<'a>(
        &'a self,
        source: impl Fn(&'a NamedNumericValues) -> Option<&'a crate::units::Unit>,
    ) -> Self {
        let mut original = self.clone();
        for (i, variable) in self.variables().iter().enumerate() {
            if variable.get_unit().is_none() || variable.values.unspecified_temperature() {
                if let Some(unit) = source(variable) {
                    Arc::make_mut(&mut original.catalog).variables[i].values =
                        variable.values.with_default_unit(unit);
                }
            }
        }
        original
    }

    pub(crate) fn from_columns(values: Vec<NumericValues>) -> Self {
        Self::new(values, None, None)
    }

    pub(crate) fn new(
        xs: Vec<NumericValues>,
        ys: Option<Vec<NumericValues>>,
        pair_sources: Option<[DataSourceInfo; 2]>,
    ) -> Self {
        let mut variables: Vec<_> = xs.into_iter().map(named).collect();
        let x_len = variables.len();
        let pairs = ys.is_some();
        let mut indices = std::collections::HashMap::new();
        let mut issue = None;
        for (i, variable) in variables.iter().enumerate() {
            if indices.insert(variable.key.clone(), i).is_some() {
                issue.get_or_insert_with(|| format!("duplicate variable name {:?}", variable.key));
            }
        }
        let y: Vec<_> = if let Some(ys) = ys {
            ys.into_iter()
                .map(named)
                .map(|v| {
                    if let Some(&i) = indices.get(&v.key) {
                        if !same_binding(&variables[i].values, &v.values) {
                            issue.get_or_insert_with(|| {
                                format!("conflicting source or values for variable {:?}", v.key)
                            });
                        }
                        i
                    } else {
                        let i = variables.len();
                        indices.insert(v.key.clone(), i);
                        variables.push(v);
                        i
                    }
                })
                .collect()
        } else {
            (0..x_len).collect()
        };
        let mut row_for = vec![None; variables.len()];
        for (row, &i) in y.iter().enumerate() {
            if row_for[i].replace(row).is_some() {
                issue.get_or_insert_with(|| format!("duplicate y variable {:?}", variables[i].key));
            }
        }
        Self {
            catalog: Arc::new(Catalog {
                variables,
                x_len,
                y,
                row_for,
                pairs,
                pair_sources,
                indices,
                issue,
            }),
            corner: false,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if !self.catalog.pairs && self.len() < 2 {
            return Err(Error::Data(
                "matrix: at least two ordered variables are required".into(),
            ));
        }
        if self.catalog.x_len == 0 || self.catalog.y.is_empty() {
            return Err(Error::Data(
                "matrix: x and y variable lists must both be nonempty".into(),
            ));
        }
        if let Some(issue) = &self.catalog.issue {
            return Err(Error::Data(format!("matrix: {issue}").into()));
        }
        Ok(())
    }

    /// Declared X variables in column order, including positions removed by corner.
    pub fn x_variables(&self) -> &[NamedNumericValues] {
        &self.variables()[..self.catalog.x_len]
    }

    /// Declared Y variables in row order.
    pub fn y_variables(&self) -> impl ExactSizeIterator<Item = &NamedNumericValues> {
        self.rows().iter().map(|&i| &self.variables()[i])
    }

    /// Whether positions above the layout diagonal are removed.
    pub fn is_corner(&self) -> bool {
        self.corner
    }

    pub(crate) fn set_corner(&mut self, corner: bool) {
        self.corner = corner;
    }

    pub(crate) fn is_pairs(&self) -> bool {
        self.catalog.pairs
    }

    pub(crate) fn pair_sources(&self) -> Option<&[DataSourceInfo; 2]> {
        self.catalog.pair_sources.as_ref()
    }

    pub(crate) fn rows(&self) -> &[usize] {
        &self.catalog.y
    }

    // Occupied cells form a prefix in each row. Never allocate the cross product.
    pub(crate) fn row_width(&self, row: usize) -> usize {
        if self.corner {
            self.catalog.x_len.min(row + 1)
        } else {
            self.catalog.x_len
        }
    }

    /// Number of occupied cells before this position, excluding the masked corner.
    pub(crate) fn cell_ordinal(&self, row: usize, column: usize) -> Result<usize> {
        let width = self.catalog.x_len;
        let ramp = if self.corner { row.min(width) } else { 0 };
        let index = (row - ramp) as u128 * width as u128
            + ramp as u128 * (ramp as u128 + 1) / 2
            + column as u128;
        usize::try_from(index).map_err(|_| Error::Render("Matrix cell index overflow".into()))
    }

    pub(crate) fn width(&self) -> usize {
        self.rows()
            .len()
            .checked_sub(1)
            .map_or(0, |row| self.row_width(row))
    }

    pub(crate) fn directions(&self, index: usize) -> [bool; 2] {
        [index < self.width(), self.catalog.row_for[index].is_some()]
    }

    pub(crate) fn row_position(&self, index: usize) -> Option<usize> {
        self.catalog.row_for[index]
    }

    pub(crate) fn diagonal(&self, index: usize) -> bool {
        self.row_position(index)
            .is_some_and(|row| index < self.row_width(row))
    }

    pub(crate) fn has_points(&self) -> bool {
        self.width() > 1 || self.rows().len() > 1 || self.rows().first().is_some_and(|&i| i != 0)
    }

    pub(crate) fn has_density(&self) -> bool {
        self.rows().iter().any(|&i| self.diagonal(i))
    }

    /// Resolve only occupied pairs, returning catalog slots rather than display positions.
    pub(crate) fn cell(&self, x: &RawKey, y: &RawKey) -> Result<(usize, usize)> {
        self.validate()?;
        let missing = |key: &RawKey| {
            Error::Data(Diagnostic::new(
                DiagnosticKind::UnknownKey {
                    key: Some(key.clone()),
                },
                format!("no actual Matrix panel at ({x:?}, {y:?})"),
            ))
        };
        let &b = self.catalog.indices.get(y).ok_or_else(|| missing(y))?;
        let row = self.row_position(b).ok_or_else(|| missing(y))?;
        let &a = self
            .catalog
            .indices
            .get(x)
            .filter(|&&i| i < self.row_width(row))
            .ok_or_else(|| missing(x))?;
        Ok((a, b))
    }

    /// Unique variables in first-declaration order (X, then additional Y).
    pub fn variables(&self) -> &[NamedNumericValues] {
        &self.catalog.variables
    }

    /// Read a variable by original key, rejecting duplicate declarations.
    pub fn get(&self, key: &RawKey) -> Result<&NumericValues> {
        if self.catalog.issue.is_none() {
            if let Some(&slot) = self.catalog.indices.get(key) {
                return Ok(&self.variables()[slot].values);
            }
        }
        let matches: Vec<_> = self
            .variables()
            .iter()
            .enumerate()
            .filter(|(_, variable)| &variable.key == key)
            .collect();
        let context = ErrorContext::new()
            .with_operation(OperationPhase::Check)
            .with_binding(key.clone());
        match matches.as_slice() {
            [] => Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::UnknownKey {
                        key: Some(key.clone()),
                    },
                    format!("no matrix variable {key:?}"),
                )
                .with_context(context),
            )),
            [(_, value)] => Ok(&value.values),
            _ => Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::Ambiguous {
                        candidates: matches
                            .into_iter()
                            .map(|(slot, _)| DiagnosticReference::Member {
                                domain: None,
                                address: super::MemberAddress::Slot(slot),
                            })
                            .collect(),
                    },
                    format!("ambiguous matrix variable {key:?}"),
                )
                .with_context(context),
            )),
        }
    }

    /// Read a variable by its actual declaration position.
    pub fn get_at(&self, index: usize) -> Option<&NamedNumericValues> {
        self.variables().get(index)
    }

    /// Number of variables, independent of observation count.
    pub fn len(&self) -> usize {
        self.variables().len()
    }

    /// Whether the declared variable collection is empty.
    pub fn is_empty(&self) -> bool {
        self.variables().is_empty()
    }

    pub(crate) fn columns(&self) -> impl ExactSizeIterator<Item = &NumericValues> {
        self.variables().iter().map(|variable| &variable.values)
    }
}
