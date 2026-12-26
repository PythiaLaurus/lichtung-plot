//! Semantic total-eligibility sets, resolved before fonts. Feedback
//! selects an already prepared result or recorded precision refusal.

use super::PreparedWaterfall;
use crate::layout::AddressRole;
use crate::numeric::set::{FormattedSet, NumericPresentation};
use crate::orchestrator::registration::DisplayExtent;
use crate::{Error, Result};

/// A shelf, facet or viewport can omit any number of earlier labels.
/// Preserve the endpoint and the original series independently of placement.
#[derive(Clone, Debug)]
pub(super) enum Target {
    Base,
    Terminal,
    Series {
        ordinal: usize,
        key: crate::data::GroupKey,
    },
}

impl Target {
    pub(super) fn slot(&self) -> usize {
        usize::from(!matches!(self, Self::Base))
    }

    pub(super) fn group(&self) -> Option<crate::data::GroupKey> {
        match self {
            Self::Series { key, .. } => Some(key.clone()),
            Self::Base | Self::Terminal => None,
        }
    }

    pub(super) fn scope(
        &self,
        parent: &crate::layout::fit::FitScope,
    ) -> Result<crate::layout::fit::FitScope> {
        match self {
            Self::Base => parent.child(AddressRole::WaterfallBaseLabel, 0),
            Self::Terminal => parent.child(AddressRole::WaterfallTerminalLabel, 1),
            Self::Series { ordinal, .. } => {
                parent.child(AddressRole::WaterfallTerminalLabel, *ordinal)
            }
        }
    }
}

#[derive(Debug)]
pub(super) struct Candidate {
    pub(super) value: f64,
    pub(super) name: crate::Text,
    pub(super) target: Target,
    pub(super) prefix: Option<String>,
}

impl Candidate {
    pub(super) fn endpoints(base: f64, end: f64, names: [crate::Text; 2]) -> Vec<Self> {
        let [first, last] = names;
        vec![
            Self {
                value: base,
                name: first,
                target: Target::Base,
                prefix: None,
            },
            Self {
                value: end,
                name: last,
                target: Target::Terminal,
                prefix: None,
            },
        ]
    }
}

#[derive(Debug)]
pub(super) struct Label {
    pub(super) value: f64,
    pub(super) text: Option<crate::Text>,
    pub(super) target: Target,
}

#[derive(Debug)]
pub(super) struct PreparedTotals {
    pub(super) totals: Vec<Label>,
    pub(super) numeric: Option<std::sync::Arc<NumericPresentation>>,
}

#[derive(Debug)]
pub(super) enum TotalVariant {
    Ready(PreparedTotals),
    Collision,
}

/// Only the numeric transform and excluded intervals affect total formatting
/// before layout. Resolve panel-local edits while the source facet is available.
#[derive(Debug)]
pub(super) struct TotalAxis {
    scale: crate::coordinates::AxisScale,
    gaps: Vec<crate::coordinates::AxisInterval>,
}

impl TotalAxis {
    pub(super) fn resolve(
        chart: &crate::builder::PlotDescription,
        data: crate::data::PlotData<'_, '_>,
    ) -> Result<Self> {
        let axis = data.primary_input(0);
        if !axis.grouped && !chart.local_axis_overrides_spec().is_empty() {
            let path = data.source_facet_path().unwrap_or_default();
            let (spec, ..) = chart.effective_primary_axis_spec(
                0,
                data.numeric_binding()?.owner.original_facet.as_ref(),
                &path,
            );
            return Ok(Self {
                scale: spec.scale,
                gaps: spec.breaks,
            });
        }
        Ok(Self {
            scale: axis.spec.scale.clone(),
            gaps: crate::data::source::collect_source(axis.spec.breaks.iter().copied().map(Ok))?,
        })
    }
}

impl PreparedWaterfall {
    pub(crate) fn total_explanation(
        &self,
        projection: &crate::layout::Projection,
    ) -> Result<Option<&crate::Text>> {
        Ok(self
            .selected_totals(projection)?
            .numeric
            .as_ref()
            .and_then(|numeric| numeric.set.explanation.as_ref()))
    }

    pub(crate) fn total_explanations(&self) -> impl Iterator<Item = &crate::Text> {
        self.total_variants
            .iter()
            .filter_map(|(_, variant)| match variant {
                TotalVariant::Ready(prepared) => prepared
                    .numeric
                    .as_ref()
                    .and_then(|numeric| numeric.set.explanation.as_ref()),
                TotalVariant::Collision => None,
            })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "one preparation pass consumes its short-lived numeric, axis and format inputs"
    )]
    pub(crate) fn prepare_totals(
        &mut self,
        input: super::WaterfallTotalsPrepare<'_>,
        can_expand: bool,
    ) -> Result<()> {
        if self.total_candidates.is_empty() {
            if self.total_variants.is_empty() {
                self.total_variants.push((
                    Vec::new(),
                    TotalVariant::Ready(PreparedTotals {
                        totals: Vec::new(),
                        numeric: None,
                    }),
                ));
            }
            return Ok(());
        }
        let axes = input.axes;
        let x = axes[0].extent()?.pair();
        let y = axes[1].extent()?.pair();
        let gaps = &self.total_axis.gaps;
        let window = crate::layout::Projection::new(x, y, (0., 1., 0., 1.));
        let initial = self.eligibility(&window, gaps)?;
        let row_position = self.source_y()?;
        let reachable =
            crate::data::source::collect_source(self.total_candidates.iter().map(|item| {
                Ok(row_position >= y.0
                    && row_position <= y.1
                    && !gaps.iter().any(|gap| gap.contains_open(item.value)))
            }))?;
        let count = self.total_candidates.len();
        if count <= 4 {
            let limit = 1_usize << count;
            for bits in 0..limit {
                let mask: Vec<bool> = (0..count).map(|i| (bits & (1 << i)) != 0).collect();
                let is_superset = mask.iter().zip(&initial).all(|(&m, &init)| !init || m);
                if mask
                    .iter()
                    .zip(&reachable)
                    .any(|(&selected, &allowed)| selected && !allowed)
                    || mask != initial && !(can_expand && is_superset)
                {
                    continue;
                }
                if !self.total_variants.iter().any(|(key, _)| key == &mask) {
                    let variant = self.prepare_variant(&mask, &input)?;
                    self.total_variants.push((mask, variant));
                }
            }
        } else {
            let mut masks = vec![initial.clone()];
            if can_expand && reachable != initial {
                masks.push(reachable);
            }
            for mask in masks {
                if !self.total_variants.iter().any(|(key, _)| key == &mask) {
                    let variant = self.prepare_variant(&mask, &input)?;
                    self.total_variants.push((mask, variant));
                }
            }
        }
        self.variant(&initial)?;
        Ok(())
    }

    fn source_y(&self) -> Result<f64> {
        Ok(f64::from(u32::try_from(self.stage_count).map_err(
            |_| Error::Render("Waterfall category count exceeds spatial range".into()),
        )?))
    }

    fn eligibility(
        &self,
        window: &crate::layout::Projection,
        gaps: &[crate::coordinates::AxisInterval],
    ) -> Result<Vec<bool>> {
        if self.total_candidates.is_empty() {
            return Ok(Vec::new());
        }
        let row_position = self.source_y()?;
        crate::data::source::collect_source(self.total_candidates.iter().map(|item| {
            Ok(window.contains_data(item.value, row_position)
                && !gaps.iter().any(|gap| gap.contains_open(item.value)))
        }))
    }

    pub(super) fn selected_totals(
        &self,
        projection: &crate::layout::Projection,
    ) -> Result<&PreparedTotals> {
        self.variant(&self.eligibility(projection, projection.x_breaks())?)
    }

    fn variant(&self, mask: &[bool]) -> Result<&PreparedTotals> {
        let found = self
            .total_variants
            .iter()
            .find(|(key, _)| key == mask)
            .map(|(_, variant)| variant);
        match found {
            Some(TotalVariant::Ready(prepared)) => Ok(prepared),
            Some(TotalVariant::Collision) => Err(Error::Data(
                "Waterfall total labels are not unique at configured precision".into(),
            )),
            None => Err(Error::Render(
                "Waterfall total eligibility was not prepared before fonts".into(),
            )),
        }
    }

    fn prepare_variant(
        &self,
        mask: &[bool],
        input: &super::WaterfallTotalsPrepare<'_>,
    ) -> Result<TotalVariant> {
        let axes = input.axes;
        let eligible = self
            .total_candidates
            .iter()
            .zip(mask)
            .filter_map(|(item, &present)| present.then_some(item));
        let count = mask.iter().filter(|&&present| present).count();
        let set =
            if let Some(format) = input.format {
                let values = crate::numeric::source::collect_values(
                    count,
                    eligible.map(|item| {
                        Ok(crate::numeric::context::ContextValue {
                            operand: crate::numeric::operand::Operand::number(item.value, false),
                            identity: match item.target {
                                Target::Base => crate::numeric::context::Identity::Base,
                                Target::Terminal | Target::Series { .. } => {
                                    crate::numeric::context::Identity::Terminal
                                }
                            },
                        })
                    }),
                )?;
                let range = axes[0].extent()?.pair();
                let domain = crate::numeric::context::DomainInfo::axis(
                    range,
                    self.total_axis.scale.clone(),
                    axes[0].provenance(),
                    Some(range),
                );
                let mut info = input.numeric.context(
                    crate::formatting::NumericRole::WaterfallTotals,
                    crate::formatting::NumericPurpose::ActualSet,
                    values,
                    Some(domain),
                )?;
                let [x, y] = axes.map(|axis| axis.extent().map(DisplayExtent::pair));
                info.window = Some([x?, y?].map(|(a, b)| (a.to_bits(), b.to_bits())));
                let Some(set) = format.materialize(input.numeric.operation, info, false)? else {
                    return Ok(TotalVariant::Collision);
                };
                set
            } else {
                FormattedSet {
                    members: crate::data::source::collect_source(eligible.clone().map(|item| {
                        Ok(crate::numeric::operand::Operand::number(item.value, false))
                    }))?,
                    labels: crate::data::source::collect_source(eligible.map(|item| {
                        crate::numeric::profiles::BuiltinProfile::WaterfallTotal.format(item.value)
                    }))?,
                    precision: 3,
                    ..FormattedSet::default()
                }
            };
        let mut labels = set.labels.iter();
        let mut totals = Vec::new();
        crate::data::source::reserve_source(&mut totals, self.total_candidates.len())?;
        for (item, &present) in self.total_candidates.iter().zip(mask) {
            crate::operation::check()?;
            let text = if present {
                let number = labels
                    .next()
                    .ok_or_else(|| Error::Render("Waterfall numeric occurrence missing".into()))?;
                let mut suffix = String::new();
                let length = number.len().checked_add(1).ok_or_else(|| {
                    Error::Render("Waterfall total source length overflow".into())
                })?;
                crate::data::source::reserve_source_string(&mut suffix, length)?;
                suffix.push(' ');
                suffix.push_str(number);
                Some(
                    item.name
                        .try_with_literals(item.prefix.as_deref(), suffix)?,
                )
            } else {
                None
            };
            totals.push(Label {
                value: item.value,
                text,
                target: item.target.clone(),
            });
        }
        Ok(TotalVariant::Ready(PreparedTotals {
            totals,
            numeric: Some(crate::data::source::source_arc(NumericPresentation {
                format: input.format.cloned(),
                set,
            })?),
        }))
    }

    /// Every actual successful source reachable under admitted window feedback.
    pub(crate) fn total_font_sources<'a>(
        &'a self,
        layout: Option<&'a crate::text::TextLayout>,
    ) -> impl Iterator<Item = &'a crate::Text> {
        self.total_variants
            .iter()
            .filter_map(|(_, variant)| match variant {
                TotalVariant::Ready(prepared) => Some(prepared),
                TotalVariant::Collision => None,
            })
            .flat_map(move |prepared| {
                let eligible: Vec<usize> = prepared
                    .totals
                    .iter()
                    .enumerate()
                    .filter_map(|(index, item)| item.text.as_ref().map(|_| index))
                    .collect();
                prepared
                    .totals
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, item)| {
                        let text = item.text.as_ref()?;
                        let request = text.get_layout().or(layout);
                        request
                            .and_then(|request| request.instructions().visibility.as_ref())
                            .is_none_or(|policy| policy.includes(index, &eligible))
                            .then_some(text)
                    })
            })
    }
}
