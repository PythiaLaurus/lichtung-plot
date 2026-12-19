//! Predicates consumed when an overlay leaves its original faceted host.
//! The mask is only an index for the current input. The columns belong to
//! this layer, not to the host whose facet supplied the selected key.
use super::{split_mask_for_cols, CategoryValues, Error, FacetCell, Result};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct SourceFilter {
    pub(crate) cell: FacetCell,
    pub(crate) split: CategoryValues,
    pub(crate) split_col: Option<CategoryValues>,
}

#[derive(Clone, Debug)]
pub(crate) struct RetainedRows {
    filters: Arc<[SourceFilter]>,
    mask: Arc<[bool]>,
}

impl RetainedRows {
    pub(crate) fn filters(&self) -> &[SourceFilter] {
        &self.filters
    }

    pub(crate) fn build(filters: Vec<SourceFilter>, rows: Option<usize>) -> Result<Option<Self>> {
        let mut mask: Option<Vec<bool>> = None;
        for filter in &filters {
            crate::operation::check()?;
            let n = filter.split.len();
            if rows.is_some_and(|len| len != n)
                || filter.split_col.as_ref().is_some_and(|c| c.len() != n)
                || mask.as_ref().is_some_and(|m| m.len() != n)
            {
                return Err(Error::Data(
                    "source_filters: split columns must match the original observation domain"
                        .into(),
                ));
            }
            let selected =
                split_mask_for_cols(Some(&filter.split), filter.split_col.as_ref(), &filter.cell)
                    .ok_or_else(|| {
                    Error::Data(
                        "source_filters: split dimensions do not match the original facet key"
                            .into(),
                    )
                })?;
            if let Some(previous) = &mut mask {
                for (keep, current) in previous.iter_mut().zip(selected) {
                    *keep &= current;
                }
            } else {
                mask = Some(selected);
            }
        }
        Ok(mask.map(|mask| Self {
            filters: filters.into(),
            mask: mask.into(),
        }))
    }

    // A detached identity mark has no Plot facet of its own. Close it
    // over the producer's original facet columns before losing that owner.
    pub(crate) fn with_facet(
        previous: Option<&Self>,
        spec: &crate::spec::FacetSpec,
        cell: &FacetCell,
    ) -> Result<Option<Self>> {
        super::validate_facet_cell_exists(spec, cell, "source_view")?;
        let (split, column) = match spec.row_values() {
            Some(row) => (row, spec.column_values()),
            None => (
                spec.column_values()
                    .or_else(|| spec.wrap_values())
                    .expect("one facet dimension"),
                None,
            ),
        };
        Self::append(previous, cell, split.clone(), column.cloned())
    }

    pub(crate) fn append(
        previous: Option<&Self>,
        cell: &FacetCell,
        split: CategoryValues,
        split_col: Option<CategoryValues>,
    ) -> Result<Option<Self>> {
        let mut filters = previous
            .map(|rows| rows.filters.to_vec())
            .unwrap_or_default();
        filters.push(SourceFilter {
            cell: cell.clone(),
            split,
            split_col,
        });
        Self::build(filters, None)
    }
}

impl std::ops::Deref for RetainedRows {
    type Target = [bool];
    fn deref(&self) -> &Self::Target {
        &self.mask
    }
}
