//! Partition each panel once, preserving declaration slots. Only selected
//! groups run a KDE; edge and denominator populations come from the full plan.
use super::{HistogramSemantics, Plan, Series};
use crate::{
    builder::PlotDescription,
    data::{
        group_key::CollectiveKeys,
        source::{collect_source, push_source, reserve_source},
        CollectivePair, GroupKey, PlotData,
    },
    errors::{Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext, OperationPhase},
    theme::Theme,
    Error, Result,
};

pub(super) struct Sample {
    pub identity: CollectivePair,
    pub values: Vec<f64>,
    pub slots: Vec<usize>,
}

fn sample(identity: CollectivePair) -> Sample {
    Sample {
        identity,
        values: Vec::new(),
        slots: Vec::new(),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Selection<'a> {
    All,
    Unique(&'a crate::elements::ElementRef),
    Group(&'a GroupKey),
}

impl HistogramSemantics {
    pub(crate) fn new(
        source: &PlotDescription,
        data: PlotData<'_, '_>,
        owner: &Theme,
    ) -> Result<(Self, [(f64, f64); 2])> {
        let plan = Plan::train(source)?;
        Self::with_plan(source, data, owner, plan.as_ref(), None)
    }

    pub(crate) fn with_plan(
        source: &PlotDescription,
        data: PlotData<'_, '_>,
        owner: &Theme,
        plan: Option<&Plan>,
        parent: Option<&[CollectivePair]>,
    ) -> Result<(Self, [(f64, f64); 2])> {
        let placement = source.bin_placement()?;
        let mut marks = Self::prepare(source, data, owner, plan, &placement)?;
        placement.apply(&mut marks, source, data, parent)?;
        source.validate_categorical_colors(marks.hue_levels())?;
        let order = source.payload.axis_order;
        let windows = order.pair([0, 1].map(|side| {
            data.primary_input(side)
                .window
                .map(crate::layout::RawWindow::pair)
        }));
        let [domain, heights] = order.pair(marks.source_ranges);
        let ranges = order.pair([
            windows[0].unwrap_or(domain),
            crate::layout::anchored_auto_range(heights, windows[1], 0.)?,
        ]);
        Ok((marks, ranges))
    }

    fn prepare(
        source: &PlotDescription,
        data: PlotData<'_, '_>,
        owner: &Theme,
        plan: Option<&Plan>,
        placement: &super::placement::Placement<'_>,
    ) -> Result<Self> {
        let samples = partition(source, data, Selection::All)?;
        placement.check_edges(&samples, plan, source.same_group_hue_field())?;
        let mut series = Vec::new();
        reserve_source(&mut series, samples.len())?;
        for group in samples {
            let item = Series::new(source, data, owner, plan, group)?;
            series.push(item);
        }
        let mut source_ranges = series
            .first()
            .ok_or_else(|| selection_missing(Selection::All))?
            .source_ranges;
        for item in &series[1..] {
            for (range, (lo, hi)) in source_ranges.iter_mut().zip(item.source_ranges) {
                range.0 = range.0.min(lo);
                range.1 = range.1.max(hi);
            }
        }
        Ok(Self {
            source_ranges,
            series,
        })
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.series.iter().map(|s| s.bins.len() as u128).sum()
    }
}

pub(super) fn selection_missing(selection: Selection<'_>) -> Error {
    let key = match selection {
        Selection::Group(group) => Some(crate::data::RawKey::Tuple(group.keys().to_vec())),
        Selection::All | Selection::Unique(_) => None,
    };
    Error::Data(
        Diagnostic::new(
            DiagnosticKind::UnknownKey { key },
            "histogram has no result for the selected group",
        )
        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
    )
}

pub(super) fn partition(
    source: &PlotDescription,
    data: PlotData<'_, '_>,
    selection: Selection<'_>,
) -> Result<Vec<Sample>> {
    data.validate_row_source()?;
    let ungrouped = || {
        sample(CollectivePair {
            group: None,
            hue: None,
        })
    };
    let selected = match selection {
        Selection::Group(key) => Some(key),
        _ => None,
    };
    if source.histogram_geometry_input().is_some() {
        return Ok(if selected.is_some() {
            Vec::new()
        } else {
            vec![ungrouped()]
        });
    }
    let column = source
        .x_col()
        .ok_or_else(|| Error::Data("histogram: value column not set".into()))?;
    let values = crate::data::strict_finite_f64(data, column, "histogram")?;
    let (group, hue) = (source.group_col(), source.hue_col());
    if group.is_none() && hue.is_none() {
        if selected.is_some() {
            return Ok(Vec::new());
        }
        let slots = collect_source((0..values.len()).map(|i| Ok(data.row_index(i))))?;
        return Ok(vec![Sample {
            values,
            slots,
            ..ungrouped()
        }]);
    }
    let channels = crate::data::observed_collectives(data, group, hue, None, "histogram")?;
    if let Selection::Unique(layer) = selection {
        if channels.identities.len() > 1 {
            let candidates = collect_source(channels.identities.iter().map(|identity| {
                let key = CollectiveKeys::new(source, identity)?
                    .key()
                    .expect("observed group");
                Ok(DiagnosticReference::Element(layer.group(key)))
            }))?;
            return Err(Error::Data(
                Diagnostic::new(
                    DiagnosticKind::Ambiguous { candidates },
                    "histogram has several scientific groups; select an actual group",
                )
                .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare)),
            ));
        }
    }
    gather(source, data, values, channels, selected)
}

fn gather(
    source: &PlotDescription,
    data: PlotData<'_, '_>,
    values: Vec<f64>,
    channels: crate::data::ObservedCollectives,
    selected: Option<&GroupKey>,
) -> Result<Vec<Sample>> {
    use std::collections::{hash_map::Entry, HashMap};
    let mut positions = HashMap::new();
    positions
        .try_reserve(channels.identities.len())
        .map_err(|e| Error::Render(format!("histogram group storage: {e}").into()))?;
    let mut samples = Vec::new();
    // The legend can order series across panels. Scientific tables follow
    // the first actual observation of each pair in this panel.
    for (i, (x, identity)) in values.into_iter().zip(channels.rows).enumerate() {
        crate::operation::check()?;
        let index = match positions.entry(identity) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => {
                let wanted = if let Some(key) = selected {
                    CollectiveKeys::new(source, entry.key())?.key().as_ref() == Some(key)
                } else {
                    true
                };
                let index = if wanted {
                    let i = samples.len();
                    push_source(
                        &mut samples,
                        sample(crate::data::source::copy_source_pair(entry.key())?),
                    )?;
                    Some(i)
                } else {
                    None
                };
                *entry.insert(index)
            }
        };
        if let Some(index) = index {
            push_source(&mut samples[index].values, x)?;
            push_source(&mut samples[index].slots, data.row_index(i))?;
        }
    }
    Ok(samples)
}
