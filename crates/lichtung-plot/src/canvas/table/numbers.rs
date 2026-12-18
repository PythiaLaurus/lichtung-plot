//! One original numeric column is one complete annotation set. Materialize
//! it before text discovery, never while trying candidate track widths.

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    builder::PlotDescription,
    font::canonical::OperationContext,
    numeric::{
        context::{ContextValue, Identity, NumericPurpose, NumericRole, OwnerInfo},
        operand::Operand,
        set::NumericPresentation,
        source::NumericBinding,
    },
    plots::{table::TableData, CellValue},
    Result,
};

pub(super) type Columns = BTreeMap<usize, Arc<NumericPresentation>>;

pub(super) fn prepare(
    plot: &PlotDescription,
    data: &TableData,
    operation: &OperationContext,
    mount: super::Mount<'_, '_>,
) -> Result<Columns> {
    let (owner, plot_id) = match mount {
        super::Mount::Root => (OwnerInfo::for_source(plot, None)?, None),
        super::Mount::Grid {
            placements,
            index,
            level,
            ..
        } => {
            let mut owner = OwnerInfo::for_source(plot, None)?;
            let origin = placements.owner_origin(index);
            owner.canvas = origin.grid_cell();
            owner.free_panel = origin.free_panel();
            owner.canvas_occurrence = Some(level);
            (owner, None)
        }
        super::Mount::Rail { host, index } => {
            let mut owner = host.scope.numeric_owner.try_copy()?;
            owner.kind = Some(plot.kind());
            owner.component_rail = Some(
                u32::try_from(index)
                    .map_err(|_| crate::Error::Render("table rail index overflowed".into()))?,
            );
            owner.plot_occurrence = Some(host.scope.id.slot);
            (owner, Some(&host.scope.id))
        }
    };
    let binding = NumericBinding {
        operation,
        owner: &owner,
        plot_id,
    };
    let ids = plot.configured_source_rows()?;
    let mut columns = BTreeMap::<usize, Vec<ContextValue>>::new();
    for ((row, column), cell) in data.body_cells() {
        crate::operation::check()?;
        let operand = match cell.value() {
            CellValue::Integer(value) => Operand::from(value.clone()),
            CellValue::Decimal { coefficient, scale } => Operand::Decimal {
                coefficient: coefficient.clone(),
                scale: *scale,
            },
            CellValue::Float(value) if value.is_finite() => Operand::number(*value, false),
            _ => continue,
        };
        let values = columns.entry(column).or_default();
        crate::layout::fit::reserve_growth(values, 1, "table numeric column")?;
        values.push(ContextValue {
            operand,
            identity: Identity::Table(
                row,
                ids.and_then(|rows| rows.get(row)),
                data.column_key(column),
            ),
        });
    }
    let mut prepared = Columns::new();
    for (column, values) in columns {
        let info = binding.context(
            NumericRole::TableValues,
            NumericPurpose::ActualSet,
            values,
            None,
        )?;
        let format = data.formats.get(&data.column_key(column));
        let presentation = NumericPresentation::annotations(format, binding, info)?;
        prepared.insert(column, presentation);
    }
    Ok(prepared)
}

/// Numeric occurrences are in original body row order, so a single
/// cursor per active column suffices even for sparse or mixed columns.
pub(super) struct Labels<'a> {
    column: &'a NumericPresentation,
    next: usize,
}

impl<'a> Labels<'a> {
    pub(super) fn new(column: &'a NumericPresentation) -> Self {
        Self { column, next: 0 }
    }

    pub(super) fn at(&mut self, row: usize) -> Option<&'a str> {
        let set = &self.column.set;
        let context = set
            .context
            .as_ref()
            .expect("table presentation retains its source");
        let value = context.values.get(self.next)?;
        if matches!(&value.identity, Identity::Table(slot, _, _) if *slot == row) {
            let label = &set.labels[self.next];
            self.next += 1;
            Some(label)
        } else {
            None
        }
    }
}
