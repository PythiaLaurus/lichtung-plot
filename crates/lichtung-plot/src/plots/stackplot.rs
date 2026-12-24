//! Stacked areas share one support sweep across results, drawing and picking.
mod draw;
mod input;
mod prepare;
use super::stack::share_unit;
use crate::data::RawKey;
pub(crate) use draw::{measure_marks, StackPayload};
pub(crate) use input::{Origin, StackInput};
use std::sync::Arc;

/// Which open intervals contribute to a stack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StackAlignment {
    /// Use adjacent sampled columns; do not impute missing cells.
    #[default]
    Exact,
    /// Interpolate only where every series has continuous support.
    Interpolate,
    /// Use all active series with separate left and right limits.
    UnionSupport,
}

/// Placement of the common bottom of an area stack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StackBaseline {
    /// Accumulate positive and negative values separately from zero.
    #[default]
    Zero,
    /// Center the total thickness on zero.
    Sym,
    /// Minimize unweighted variation of layer centers.
    Wiggle,
    /// Integrate thickness-weighted changes of layer centers.
    WeightedWiggle,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StackOptions {
    pub(crate) alignment: StackAlignment,
    pub(crate) normalization: super::StackNorm,
    pub(crate) baseline: StackBaseline,
}

/// One original observation, including isolated and intermediate jump records.
#[derive(Clone, Debug)]
pub struct StackObservation {
    /// Original series key.
    pub series: RawKey,
    /// Optional continuity group within the series.
    pub group: Option<RawKey>,
    /// Coordinate in the local axis system.
    pub x: f64,
    /// Exact date, elapsed time or instant when applicable.
    pub temporal: Option<RawKey>,
    /// Original thickness; nulls break support.
    pub value: Option<f64>,
    /// Original slot within the table or independent series.
    pub slot: usize,
    /// Explicit identity, when supplied.
    pub id: Option<usize>,
}

/// One one-sided value on the actual aligned support.
#[derive(Clone, Debug)]
pub struct StackNode {
    /// Coordinate in the local axis system, before axis projection.
    pub x: f64,
    /// Contribution before normalization.
    pub value: f64,
    /// Signed thickness after normalization.
    pub thickness: f64,
    /// Shared baseline at this limit.
    pub baseline: f64,
    /// Start of this layer on its own side of the stack.
    pub start: f64,
    /// End of this layer.
    pub end: f64,
    /// Interpolation coefficient along the span's source pair.
    pub fraction: f64,
    /// Original observation index, absent at derived nodes.
    pub observation: Option<usize>,
    /// Strictly internal zero crossing of this layer.
    pub crossing: bool,
}

/// One open interval of a supported layer; neither closure adds observations.
#[derive(Clone, Debug)]
pub struct StackSpan {
    /// Original series key.
    pub series: RawKey,
    /// Indices in `StackplotResult::observations` of the source endpoints.
    pub members: [usize; 2],
    /// Right limit at the lower source x. A decreasing display map reverses the displayed coordinates.
    pub left: StackNode,
    /// Left limit at the upper source x.
    pub right: StackNode,
}

/// Owning data from the same alignment and stacking pass as the rendered marks.
#[derive(Clone, Debug)]
pub struct StackplotResult {
    observations: Arc<[StackObservation]>,
    domains: crate::stats::results::ResultDomains,
    slots: Arc<[usize]>,
    spans: Arc<[StackSpan]>,
}
impl StackplotResult {
    /// All original observations in source order.
    pub fn observations(&self) -> &[StackObservation] {
        &self.observations
    }
    /// Aligned intervals in increasing source x, then series order.
    pub fn spans(&self) -> &[StackSpan] {
        &self.spans
    }
}

#[derive(Debug)]
pub(crate) struct PreparedStack {
    pub(crate) result: StackplotResult,
    // Only a nonlinear unit map needs the source bounds for tracing faces.
    curve: Option<StackCurve>,
    pub(crate) ranges: [(f64, f64); 2],
    pub(crate) levels: Vec<crate::data::category::CategoryKey>,
}

#[derive(Debug)]
struct StackCurve {
    map: crate::units::Converter,
    inverse: crate::units::Converter,
    intervals: Vec<[f64; 2]>,
}

crate::orchestrator::science::stat_result_api!(
    Stackplot,
    StackplotResult,
    |source, data, layer| { PreparedStack::new(source, data)?.result.bind(source, layer) }
);

impl StackplotResult {
    pub(crate) fn bind(
        &self,
        source: &crate::builder::PlotDescription,
        owner: &crate::elements::ElementRef,
    ) -> crate::Result<Self> {
        use crate::data::{source::collect_source, DataComponentInfo, DataPayload};
        let relations = self.relations(source, owner)?;
        let members = collect_source(self.spans().iter().map(|s| relations.members(s).map(Some)))?;
        let mut out = self.clone();
        let [x, y] = source.payload.axis_order.pair([0, 1]);
        let mut components = Vec::new();
        for left in [true, false] {
            for name in [
                "x",
                "value",
                "thickness",
                "baseline",
                "start",
                "end",
                "fraction",
            ] {
                let column = crate::NumericValues::new(
                    name,
                    self.spans().iter().map(|span| {
                        let n = if left { &span.left } else { &span.right };
                        match name {
                            "x" => n.x,
                            "value" => n.value,
                            "thickness" => n.thickness,
                            "baseline" => n.baseline,
                            "start" => n.start,
                            "end" => n.end,
                            _ => n.fraction,
                        }
                    }),
                );
                let unit = match name {
                    "fraction" => None,
                    "x" => source.payload.axes[x]
                        .effective_unit()
                        .or_else(|| source.source_unit(x)),
                    "value" if source.stack.normalization != super::StackNorm::None => {
                        source.input_unit(y)
                    }
                    _ if source.stack.normalization == super::StackNorm::None => {
                        source.payload.axes[y]
                            .effective_unit()
                            .or_else(|| source.input_unit(y))
                    }
                    _ => source.payload.axes[y]
                        .effective_unit()
                        .filter(|u| !u.same_representation(share_unit())),
                };
                let column = match unit {
                    Some(unit) => column.unit(unit.clone())?,
                    None => column,
                };
                components.push(DataComponentInfo::scientific_with_members(
                    &format!("{}_{name}", if left { "left" } else { "right" }),
                    &DataPayload::Numeric(column),
                    &members,
                )?);
            }
        }
        out.domains.push(owner, None, components, members)?;
        Ok(out)
    }
    /// Aligned interval domain for this actual panel and layer.
    pub fn domains(&self) -> &[crate::data::DataDomainInfo] {
        self.domains.infos()
    }
    /// Source relations of the two endpoints of an aligned span.
    pub fn members(
        &self,
        address: impl Into<crate::data::MemberAddress>,
    ) -> crate::Result<Option<crate::data::SourceMembers>> {
        self.domains.members(&address.into())
    }
    /// Source relations in an explicitly selected domain.
    pub fn members_in(
        &self,
        domain: &crate::data::DataDomainRef,
        address: impl Into<crate::data::MemberAddress>,
    ) -> crate::Result<Option<crate::data::SourceMembers>> {
        self.domains.members_in(domain, &address.into())
    }
}

pub(crate) struct Relations<'a> {
    x: crate::data::DataValue,
    v: crate::data::DataValue,
    result: &'a StackplotResult,
    input: &'a StackInput,
    independent: Vec<[crate::data::DataDomainInfo; 2]>,
}

impl StackplotResult {
    pub(crate) fn relations<'a>(
        &'a self,
        source: &'a crate::builder::PlotDescription,
        owner: &crate::elements::ElementRef,
    ) -> crate::Result<Relations<'a>> {
        let originals = source.primary_layer_data(&owner.declaration());
        let crate::input::PlotInput::Stackplot(input) = source.input_ref() else {
            unreachable!()
        };
        let x = crate::data::select_value(&originals, crate::data::DataRole::X.into())?;
        let v = crate::data::select_value(&originals, crate::data::DataRole::Value.into())?;
        let mut independent = Vec::new();
        if let Origin::Series(parts) = &input.origin {
            for (g, (_, _, values)) in parts.iter().enumerate() {
                let offset = input.offsets[g];
                let selected = source
                    .source_row_map()
                    .map(|rows| rows.select(&(offset..offset + values.len()).collect::<Vec<_>>()))
                    .transpose()?;
                let ids = selected
                    .as_ref()
                    .or_else(|| values.vector_source().panel()?.ids.as_ref());
                independent.push(
                    [&x, &v].map(|role| role.info().domains()[g].clone().with_source_rows(ids)),
                );
            }
        }
        Ok(Relations {
            x,
            v,
            independent,
            result: self,
            input,
        })
    }
}
impl Relations<'_> {
    pub(crate) fn members(&self, span: &StackSpan) -> crate::Result<crate::data::SourceMembers> {
        use crate::data::{MemberAddress, SourceMembers};
        let slots = span.members.map(|i| self.result.slots[i]);

        match &self.input.origin {
            Origin::Long => SourceMembers::from_slots(&[&self.x, &self.v], slots),
            Origin::Series(_) => {
                let g = self
                    .input
                    .series
                    .level_index(slots[0])
                    .expect("actual series");
                SourceMembers::from_domains(
                    &self.independent[g].each_ref(),
                    slots.map(|slot| slot - self.input.offsets[g]),
                )
            }
            Origin::Matrix(x, ..) => {
                let mut cells = Vec::new();
                for i in slots {
                    cells.push(self.x.members(i % x.len())?);
                    cells.push(
                        self.v
                            .members(MemberAddress::Index(vec![i / x.len(), i % x.len()]))?,
                    );
                }
                SourceMembers::concatenate(&cells)?
                    .ok_or_else(|| crate::Error::Render("missing stack matrix member".into()))
            }
        }
    }
}
