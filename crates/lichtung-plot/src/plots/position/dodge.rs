//! Resolve the grouping order once across a declaration. Compact placements
//! restrict that order to the keys actually present at each panel anchor.
use super::Position;
use crate::{
    builder::PlotDescription,
    data::{
        source::{collect_source, reserve_source, sort_source_by},
        DataColumn, PlotData,
    },
    stats::{Partition, PopulationKeys},
    Error, Result,
};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum AnchorKey {
    Tick(i128),
    Category(String),
}

// Equality only: preserve the source tick, category key, or the finite source
// float's bits. A change of units, reprojection or earlier jitter must not split a slot.
fn anchor_key(column: DataColumn<'_>, slot: usize) -> Option<AnchorKey> {
    match column {
        DataColumn::Numeric(values) => {
            let value = values.get(slot).flatten().filter(|v| v.is_finite())?;
            Some(AnchorKey::Tick(if value == 0. {
                0
            } else {
                i128::from(value.to_bits())
            }))
        }
        DataColumn::Category(values) => values
            .get(slot)
            .flatten()
            .map(|label| AnchorKey::Category(label.to_owned())),
        other => other.exact_temporal_at(slot).flatten().map(AnchorKey::Tick),
    }
}

#[derive(Clone, Copy, Default)]
struct Slot {
    index: usize,
    count: usize,
}

pub(super) struct Dodge {
    slots: Vec<Slot>,
    jitter: f64,
}

impl Dodge {
    pub(super) fn new(
        step: &Position,
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        columns: [DataColumn<'_>; 2],
        logical: usize,
        rows: &[(usize, f64, f64)],
    ) -> Result<Self> {
        let keys = PopulationKeys::from_columns(
            None,
            None,
            chart.legend_group_values(),
            chart.legend_hue_values(),
        );
        let scope = step.dodge_scope();
        let mut groups = Partition::new(&keys, &scope).map_err(|e| e.with_prefix("dodge by"))?;
        if groups.dimensions().is_empty() {
            return Err(Error::Data(
                format!(
                    "{} dodge requires a bound group or hue",
                    chart.kind().name()
                )
                .into(),
            ));
        }
        let mut count = 0;
        let levels = collect_source((0..columns[logical].len()).map(|slot| {
            if chart
                .payload
                .overlay_row_mask
                .as_ref()
                .is_some_and(|mask| mask.get(slot) != Some(&true))
                || columns.iter().any(|c| anchor_key(*c, slot).is_none())
            {
                return Ok(None);
            }
            let index = groups.index(&keys.row(slot)?)?;
            count = count.max(index + 1);
            Ok(Some(index))
        }))?;
        let mut slots = collect_source((0..data.height()).map(|_| Ok(Slot::default())))?;
        let mut observed = Vec::new();
        if step.compact {
            reserve_source(&mut observed, rows.len())?;
        }
        for &(row, _, _) in rows {
            crate::operation::check()?;
            let slot = data.row_index(row);
            let index = levels.get(slot).copied().flatten().ok_or_else(|| {
                Error::Data(
                    format!(
                        "dodge: no grouping key for original row {}",
                        data.source_row(row)
                    )
                    .into(),
                )
            })?;
            slots[row] = Slot { index, count };
            if step.compact {
                let anchor = anchor_key(columns[logical], slot).expect("retained pair");
                observed.push((anchor, index, row));
            }
        }
        if step.compact {
            sort_source_by(&mut observed, Ord::cmp)?;
            for band in observed.chunk_by(|a, b| a.0 == b.0) {
                let groups = || band.chunk_by(|a, b| a.1 == b.1);
                let count = groups().count();
                for (index, group) in groups().enumerate() {
                    for &(_, _, row) in group {
                        crate::operation::check()?;
                        slots[row] = Slot { index, count };
                    }
                }
            }
        }
        Ok(Self {
            slots,
            jitter: step.get_jitter_fraction().unwrap_or(0.),
        })
    }

    /// Fraction of the full span, centred at zero. Every observation in
    /// the same group shares a centre even when its random draw differs.
    #[expect(
        clippy::cast_precision_loss,
        reason = "indices address actual observed series in memory"
    )]
    pub(super) fn fraction(&self, row: usize, draw: f64) -> f64 {
        let Slot { index, count } = self.slots[row];
        let count = count as f64;
        ((index as f64 + 0.5) - 0.5 * count + self.jitter * draw) / count
    }
}
