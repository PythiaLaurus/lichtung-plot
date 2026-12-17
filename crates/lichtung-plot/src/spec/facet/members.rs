//! Projection membership by occupied original combinations. Neither the
//! physical grid nor the order of the previous panel outputs is a data source.

use super::{variables, FacetDimension, FacetSpec};
use crate::{
    data::{source::collect_source, RawKey},
    layout::{fit::reserve_growth, FacetCell, FacetLayout},
    CategoryValues, Error, Result,
};

/// Which fields are pooled when taking a facet subtotal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FacetMarginMode {
    /// Pool the named field and every inner field on the same axis.
    #[default]
    Nested,
    /// Pool the named field alone, retaining other original levels.
    Independent,
}

pub(crate) struct Dimensions {
    fields: Vec<CategoryValues>,
    split: usize,
    pub(crate) layout: FacetLayout,
}

pub(crate) struct Members {
    pub(crate) cell: FacetCell,
    pub(crate) slots: Vec<usize>,
}

impl Dimensions {
    pub(crate) fn bind<R: FacetDimension, C: FacetDimension>(
        spec: &FacetSpec<R, C>,
    ) -> Result<Self> {
        let rows = spec.row_values().map_or(&[][..], FacetDimension::fields);
        let columns = spec
            .column_values()
            .or_else(|| spec.wrap_values())
            .map_or(&[][..], FacetDimension::fields);
        let layout = if let Some(n) = spec.wrap_columns() {
            FacetLayout::wrap(n)?
        } else if rows.is_empty() {
            FacetLayout::column()
        } else if columns.is_empty() {
            FacetLayout::row()
        } else {
            FacetLayout::grid()
        };
        Self::from_fields(layout, rows, columns)
    }

    pub(crate) fn from_fields(
        layout: FacetLayout,
        rows: &[CategoryValues],
        columns: &[CategoryValues],
    ) -> Result<Self> {
        let expected = match layout {
            FacetLayout::Row => (true, false),
            FacetLayout::Column | FacetLayout::Wrap(_) => (false, true),
            FacetLayout::Grid => (true, true),
        };
        if (!rows.is_empty(), !columns.is_empty()) != expected {
            return Err(Error::Data(
                format!("facet dimensions do not match {layout:?}").into(),
            ));
        }
        let fields = collect_source(rows.iter().chain(columns).cloned().map(Ok))?;
        variables::validate(&fields)?;
        if fields[0].is_empty() {
            return Err(Error::Data(
                "data facets require at least one observation".into(),
            ));
        }
        Ok(Self {
            fields,
            split: rows.len(),
            layout,
        })
    }

    pub(crate) fn fields(&self) -> (&[CategoryValues], &[CategoryValues]) {
        self.fields.split_at(self.split)
    }

    pub(crate) fn len(&self) -> usize {
        self.fields[0].len()
    }

    fn cell(&self, slot: usize, folded: &[bool]) -> Result<FacetCell> {
        use variables::side_key;
        if self.layout == FacetLayout::Grid {
            let (rows, cols) = self.fields.split_at(self.split);
            let (r, c) = folded.split_at(self.split);
            Ok(FacetCell::grid(
                side_key(rows, r, slot)?,
                side_key(cols, c, slot)?,
            ))
        } else {
            Ok(FacetCell::single(side_key(&self.fields, folded, slot)?))
        }
    }

    fn append(&self, folded: &[bool], out: &mut Vec<Members>) -> Result<()> {
        let offset = out.len();
        variables::visit_groups(&self.fields, folded, |slot, group, first| {
            if first {
                reserve_growth(out, 1, "facet membership")?;
                out.push(Members {
                    cell: self.cell(slot, folded)?,
                    slots: Vec::new(),
                });
            }
            let slots = &mut out[offset + group].slots;
            reserve_growth(slots, 1, "facet slots")?;
            slots.push(slot);
            Ok(())
        })
    }

    pub(crate) fn ordinary(&self) -> Result<Vec<Members>> {
        let mut out = Vec::new();
        let keep = collect_source(self.fields.iter().map(|_| Ok(false)))?;
        self.append(&keep, &mut out)?;
        Ok(out)
    }

    /// Produce only requested additional panels. Every fold mask is unique
    /// and consumes original slots in their source order once.
    pub(crate) fn margins(
        &self,
        over: impl IntoIterator<Item = impl Into<RawKey>>,
        mode: FacetMarginMode,
    ) -> Result<(Vec<RawKey>, Vec<Members>)> {
        let mut index = std::collections::HashMap::new();
        index
            .try_reserve(self.fields.len())
            .map_err(|e| Error::Data(format!("facet dimensions: {e}").into()))?;
        for (i, field) in self.fields.iter().enumerate() {
            crate::operation::check()?;
            index.insert(field.original_field(), i);
        }
        let mut selected = collect_source(self.fields.iter().map(|_| Ok(false)))?;
        for key in over {
            crate::operation::check()?;
            let key = key.into();
            let position = index.get(&key).ok_or_else(|| {
                Error::Data(
                    format!(
                        "facet_margins: unknown field {key:?}; available fields: {:?}",
                        self.fields
                            .iter()
                            .map(CategoryValues::original_field)
                            .collect::<Vec<_>>()
                    )
                    .into(),
                )
            })?;
            selected[*position] = true;
        }
        let dimensions = collect_source(
            selected
                .iter()
                .enumerate()
                .filter_map(|(i, &yes)| yes.then_some(Ok(i))),
        )?;
        if dimensions.is_empty() {
            return Err(Error::Data(
                "facet_margins requires at least one facet field".into(),
            ));
        }
        let mut out = Vec::new();
        let mut folded = collect_source(self.fields.iter().map(|_| Ok(false)))?;
        match mode {
            FacetMarginMode::Nested => {
                // Nested choices on one axis are suffixes: combining two
                // suffixes yields the outermost. Only cross the two axes.
                let cut = dimensions.partition_point(|&i| i < self.split);
                let (rows, columns) = dimensions.split_at(cut);
                for r in std::iter::once(self.split).chain(rows.iter().rev().copied()) {
                    for c in std::iter::once(folded.len()).chain(columns.iter().rev().copied()) {
                        if r != self.split || c != folded.len() {
                            folded.fill(false);
                            folded[r..self.split].fill(true);
                            folded[c..].fill(true);
                            self.append(&folded, &mut out)?;
                        }
                    }
                }
            }
            FacetMarginMode::Independent => {
                // At least one Members record per nonempty subset. Check
                // representability of the real result, not an arbitrary cap.
                let overflow = || Error::Data("independent facet subtotal storage overflow".into());
                let count = 1usize
                    .checked_shl(u32::try_from(dimensions.len()).map_err(|_| overflow())?)
                    .ok_or_else(overflow)?;
                std::alloc::Layout::array::<Members>(count - 1).map_err(|_| overflow())?;
                for mask in 1..count {
                    for (bit, &i) in dimensions.iter().enumerate() {
                        folded[i] = mask & (1usize << bit) != 0;
                    }
                    self.append(&folded, &mut out)?;
                }
            }
        }
        let over = collect_source(
            dimensions
                .iter()
                .map(|&i| Ok(self.fields[i].original_field())),
        )?;
        Ok((over, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{FacetKey, FacetMargin, FacetVars};

    #[test]
    fn subtotal_slots_are_from_the_original_rows_not_previous_cells() -> Result<()> {
        let rows = FacetVars::nested([
            CategoryValues::new("region", ["N", "N", "N", "S", "S"])?,
            CategoryValues::new("site", ["A", "A", "B", "A", "B"])?,
        ])?;
        let cols = FacetVars::nested([
            CategoryValues::new("season", ["dry", "dry", "dry", "wet", "dry"])?,
            CategoryValues::new("shift", ["am", "am", "pm", "am", "am"])?,
        ])?;
        let spec = FacetSpec::grid(rows, cols)?;
        let dims = Dimensions::bind(&spec)?;
        let total = FacetMargin::total;
        let all = FacetKey::nested([total(), total()])?;
        let (_, nested) = dims.margins(
            ["site", "region", "shift", "season"],
            FacetMarginMode::Nested,
        )?;
        let slots = |groups: &[Members], cell: FacetCell| {
            let mut found = groups.iter().filter(|group| group.cell == cell);
            let slots = found.next().unwrap().slots.clone();
            assert!(found.next().is_none());
            slots
        };
        let n = FacetKey::nested(["N".into(), total()])?;
        let dry = FacetKey::nested(["dry".into(), total()])?;
        assert_eq!(slots(&nested, FacetCell::grid(n, dry)), [0, 1, 2]);
        assert_eq!(
            slots(&nested, FacetCell::grid(all.clone(), all.clone())),
            [0, 1, 2, 3, 4]
        );
        let (_, independent) =
            dims.margins(["region", "season", "shift"], FacetMarginMode::Independent)?;
        let a = FacetKey::nested([total(), "A".into()])?;
        assert_eq!(
            slots(&independent, FacetCell::grid(a, all.clone())),
            [0, 1, 3]
        );
        assert!(!independent
            .iter()
            .any(|g| g.cell == FacetCell::grid(all.clone(), all.clone())));
        Ok(())
    }
}
