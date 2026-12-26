//! Supplied partial dependence and individual conditional expectation paths.
use crate::data::{
    source::collect_source, AxisValues, IntegerValues, NdArray, RawKey, RawKeyValues,
};
use crate::stats::{FitWeights, OrderedSample, Summary, WeightKind};
use crate::units::Unit;
use crate::{Error, NumericValues, Result};
use std::sync::Arc;

fn invalid(message: impl std::fmt::Display) -> Error {
    Error::Data(format!("partial_dependence: {message}").into())
}

/// Response paths to display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependenceDisplay {
    /// Only individual paths.
    Individual,
    /// Only the population response.
    Average,
    /// Both sets of paths.
    Both,
}

/// A rectangular numeric response with independent exact row and column axes.
/// Each original column retains its field key, source, unit and validity.
#[derive(Debug, Clone)]
pub struct LabeledMatrix {
    rows: AxisValues,
    columns: AxisValues,
    values: Arc<[NumericValues]>,
    pub(crate) keys: RawKeyValues,
}
impl LabeledMatrix {
    /// Original row identities.
    pub fn row_ids(&self) -> &AxisValues {
        &self.rows
    }
    /// Original grid coordinates.
    pub fn column_ids(&self) -> &AxisValues {
        &self.columns
    }
    /// Numeric columns in grid order.
    pub fn columns(&self) -> &[NumericValues] {
        &self.values
    }
    /// Original logical extents.
    pub fn shape(&self) -> [usize; 2] {
        [self.rows.len(), self.columns.len()]
    }
    /// Row-major values, preserving nulls.
    pub fn values(&self) -> Result<NdArray<f64, 2>> {
        let [n, k] = self.shape();
        NdArray::nullable(
            [n, k],
            collect_source(
                (0..n).flat_map(|i| self.values.iter().map(move |v| Ok(v.get(i).flatten()))),
            )?,
        )
    }
    pub(crate) fn key(&self, row: usize) -> RawKey {
        self.rows
            .position_key(row)
            .expect("validated individual identity")
    }
}

/// Original input and explicit choices for a partial dependence plot.
#[derive(Debug, Clone)]
pub struct DependenceInput {
    pub(crate) grid: AxisValues,
    pub(crate) ice: Option<LabeledMatrix>,
    pub(crate) mean: Option<NumericValues>,
    pub(crate) weights: Option<NumericValues>,
    pub(crate) rug: Option<AxisValues>,
    pub(crate) probabilities: Option<Vec<f64>>,
    pub(crate) mode: Option<DependenceDisplay>,
    pub(crate) compute: Option<bool>,
    pub(crate) omit: bool,
    pub(crate) centered: bool,
    pub(crate) reference: Option<usize>,
    pub(crate) difference: Option<Unit>,
    pub(crate) individual_name: String,
    pub(crate) average_name: String,
}

fn validate_positions(values: &AxisValues, ordered: bool) -> Result<()> {
    let field = if ordered { "grid" } else { "rug_values" };
    if values.is_empty() {
        return Err(invalid(format!("{field} cannot be empty")));
    }
    if values.get_category().is_some() || values.get_keys().is_some() {
        return Err(invalid(format!(
            "{field} must contain quantitative coordinates"
        )));
    }
    let mut previous = None;
    for slot in 0..values.len() {
        crate::operation::check()?;
        let key = values
            .position_key(slot)
            .ok_or_else(|| invalid(format!("{field}[{slot}] is missing")))?;
        let greater = match (&key, previous.as_ref()) {
            (RawKey::Float(x), _) if !x.is_finite() => false,
            (RawKey::Float(x), Some(RawKey::Float(y))) => x > y,
            (RawKey::Date(x), Some(RawKey::Date(y))) => x.days_since_epoch() > y.days_since_epoch(),
            (RawKey::Instant(x), Some(RawKey::Instant(y))) => x.unix_ns() > y.unix_ns(),
            (RawKey::Duration(x), Some(RawKey::Duration(y))) => x.nanoseconds() > y.nanoseconds(),
            (
                RawKey::Float(_) | RawKey::Date(_) | RawKey::Instant(_) | RawKey::Duration(_),
                None,
            ) => true,
            _ => false,
        };
        if !greater {
            return Err(invalid(format!("{field}[{slot}] requires finite quantitative coordinates and a strictly increasing grid")));
        }
        if ordered {
            previous = Some(key);
        }
    }
    Ok(())
}

impl DependenceInput {
    fn new(grid: AxisValues) -> Result<Self> {
        validate_positions(&grid, true)?;
        Ok(Self {
            grid,
            ice: None,
            mean: None,
            weights: None,
            rug: None,
            probabilities: None,
            mode: None,
            compute: None,
            omit: false,
            centered: false,
            reference: None,
            difference: None,
            individual_name: "Individual".into(),
            average_name: "Average".into(),
        })
    }
    /// Supply ICE with logical shape `[individual, grid]`.
    pub fn individual(
        grid: impl Into<AxisValues>,
        ice: NdArray<f64, 2>,
        ids: impl Into<AxisValues>,
    ) -> Result<Self> {
        let grid = grid.into();
        let ids = ids.into();
        let [n, k] = ice.shape();
        if [n, k] != [ids.len(), grid.len()] {
            return Err(invalid("individual shape must be [individual_ids, grid]"));
        }
        let columns = collect_source((0..k).map(|j| {
            let values = collect_source((0..n).map(|i| Ok(ice.get([i, j]).flatten().copied())))?;
            NumericValues::nullable(format!("ice_{j}"), values).with_source_slots(
                ice.get_source().clone(),
                collect_source((0..n).map(|i| Ok(i * k + j)))?,
            )
        }))?;
        drop(ice);
        Self::individual_columns(grid, columns, ids)
    }
    /// Supply original ICE columns in the same order as the grid.
    pub fn individual_columns(
        grid: impl Into<AxisValues>,
        columns: Vec<NumericValues>,
        ids: impl Into<AxisValues>,
    ) -> Result<Self> {
        let mut input = Self::new(grid.into())?;
        let rows = ids.into();
        if rows.is_empty()
            || columns.len() != input.grid.len()
            || columns.iter().any(|v| v.len() != rows.len())
        {
            return Err(invalid("individual shape must be [individual_ids, grid]"));
        }
        let mut seen = std::collections::HashSet::new();
        let keys = RawKeyValues::new(
            rows.name(),
            collect_source((0..rows.len()).map(|i| {
                let key = rows
                    .position_key(i)
                    .ok_or_else(|| invalid(format!("missing individual_ids[{i}]")))?;
                key.validate_category()?;
                if !seen.insert(key.clone()) {
                    return Err(invalid(format!("duplicate individual_ids[{i}]")));
                }
                Ok(key)
            }))?,
        )?;
        input.ice = Some(LabeledMatrix {
            rows,
            columns: input.grid.clone(),
            values: columns.into(),
            keys,
        });
        Ok(input)
    }
    /// Supply a population response without any individual records.
    pub fn average(grid: impl Into<AxisValues>, pdp: NumericValues) -> Result<Self> {
        let mut input = Self::new(grid.into())?;
        input.set_average(pdp)?;
        Ok(input)
    }
    pub(crate) fn set_average(&mut self, pdp: NumericValues) -> Result<()> {
        if pdp.len() != self.grid.len() || self.compute == Some(true) || self.weights.is_some() {
            return Err(invalid("average must align with grid and excludes weights and average_from_individual=true"));
        }
        self.mean = Some(pdp);
        Ok(())
    }
    pub(crate) fn set_probabilities(&mut self, values: Vec<f64>) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        if values.is_empty()
            || values
                .iter()
                .any(|&p| !(p > 0. && p < 1. && seen.insert(p.to_bits())))
        {
            return Err(invalid(
                "rug_quantiles requires unique probabilities in (0,1)",
            ));
        }
        self.probabilities = Some(values);
        Ok(())
    }
    fn original(&self, unit: Option<&Unit>, feature: Option<&Unit>) -> Result<Self> {
        let mut original = self.clone();
        if let Some(feature) = feature {
            for axis in std::iter::once(&mut original.grid).chain(&mut original.rug) {
                if let AxisValues::Numeric(v) = axis {
                    *v = v.with_default_unit(feature);
                }
            }
            if let Some(ice) = &mut original.ice {
                ice.columns = original.grid.clone();
            }
        }
        if let (Some(unit), Some(ice)) = (unit, original.ice.as_mut()) {
            if ice
                .columns()
                .iter()
                .any(|v| v.get_unit().is_none() || v.unspecified_temperature())
            {
                ice.values =
                    collect_source(ice.columns().iter().map(|v| Ok(v.with_default_unit(unit))))?
                        .into();
            }
        }
        Ok(original)
    }

    pub(crate) fn display(&self) -> DependenceDisplay {
        self.mode.unwrap_or_else(|| {
            if self.ice.is_none() {
                DependenceDisplay::Average
            } else if self.mean.is_none() && self.compute == Some(false) {
                DependenceDisplay::Individual
            } else {
                DependenceDisplay::Both
            }
        })
    }
    pub(crate) fn response(&self) -> &NumericValues {
        self.ice.as_ref().map_or_else(
            || self.mean.as_ref().expect("supplied average"),
            |m| &m.values[0],
        )
    }
    pub(crate) fn validate(&self) -> Result<bool> {
        let compute = self.mean.is_none() && self.display() != DependenceDisplay::Individual;
        if self.ice.is_none() && self.display() != DependenceDisplay::Average {
            return Err(invalid("display_mode requests absent individual data"));
        }
        if self.compute.is_some_and(|choice| choice != compute)
            || (!compute && self.weights.is_some())
        {
            return Err(invalid(
                "average_from_individual, supplied average, weights and display_mode disagree",
            ));
        }
        if self
            .reference
            .is_some_and(|i| !self.centered || i >= self.grid.len())
        {
            return Err(invalid("reference must index the grid with centered=true"));
        }
        if let Some(w) = &self.weights {
            if w.len() != self.ice.as_ref().expect("computed").rows.len() {
                return Err(invalid("weights must align with individual_ids"));
            }
            if w.get_unit()
                .is_some_and(|unit| unit.is_log_position() || unit.may_be_temperature_point())
            {
                return Err(invalid("weights must have additive units"));
            }
            check_values(w, self.omit)?;
            if w.iter().flatten().any(|x| x < 0.) {
                return Err(invalid("weights must be nonnegative"));
            }
        }
        if let Some(rug) = &self.rug {
            validate_positions(rug, false)?;
            if rug.temporal_kind() != self.grid.temporal_kind() {
                return Err(invalid("rug_values must use the grid coordinate domain"));
            }
        }
        if self.probabilities.is_some()
            && self
                .rug
                .as_ref()
                .and_then(AxisValues::get_numeric)
                .is_none()
        {
            return Err(invalid(
                "rug_quantiles requires independent numeric rug_values",
            ));
        }
        for column in self
            .ice
            .iter()
            .flat_map(LabeledMatrix::columns)
            .chain(&self.mean)
        {
            check_values(column, self.omit)?;
        }
        Ok(compute)
    }
}

fn check_values(v: &NumericValues, omit: bool) -> Result<()> {
    for (i, value) in v.iter().enumerate() {
        crate::operation::check()?;
        if !value.map_or(omit, f64::is_finite) {
            return Err(invalid(format!("missing or nonfinite {}[{i}]", v.name())));
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct Reduction {
    counts: IntegerValues,
    sums: NumericValues,
    members: Vec<Vec<usize>>,
}

fn reduce(
    input: &DependenceInput,
    ice: &LabeledMatrix,
    unit: Option<&Unit>,
) -> Result<(NumericValues, Reduction)> {
    let mut members = Vec::new();
    let mut sums = Vec::new();
    let mut means = Vec::new();
    let width = ice.columns().len();
    crate::data::source::reserve_source(&mut members, width)?;
    crate::data::source::reserve_source(&mut sums, width)?;
    crate::data::source::reserve_source(&mut means, width)?;
    for column in ice.columns() {
        crate::operation::check()?;
        let slots = collect_source(column.iter().enumerate().filter_map(|(i, v)| {
            (v.is_some()
                && input
                    .weights
                    .as_ref()
                    .is_none_or(|w| w.get(i).flatten().is_some()))
            .then_some(Ok(i))
        }))?;
        let values = collect_source(
            slots
                .iter()
                .map(|&i| Ok(column.get(i).flatten().expect("valid response"))),
        )?;
        let weights = FitWeights::Numeric(if let Some(w) = &input.weights {
            w.select(&slots)?
        } else {
            NumericValues::new("mass", std::iter::repeat_n(1., slots.len()))
        });
        weights.validate_rows(WeightKind::Case, slots.len(), None)?;
        let sum = weights.numeric_sum()?;
        means.push(if sum == 0. {
            None
        } else {
            Some(weights.center(&values, &Summary::Mean)?)
        });
        members.push(slots);
        sums.push(sum);
    }
    let counts = IntegerValues::new("counts", members.iter().map(|v| v.len().into()))?;
    let mean = measured(NumericValues::nullable("average", means), unit)?;
    let sums = measured(
        NumericValues::new("weight_sums", sums),
        input.weights.as_ref().and_then(NumericValues::get_unit),
    )?;
    Ok((
        mean,
        Reduction {
            counts,
            sums,
            members,
        },
    ))
}

fn validate_auxiliary(unit: Option<&Unit>, reference: Option<&Unit>, role: &str) -> Result<()> {
    if let Some(unit) = unit {
        let reference =
            reference.ok_or_else(|| invalid(format!("{role} requires a measured primary axis")))?;
        unit.converter_to(reference)?;
    }
    Ok(())
}

fn measured(v: NumericValues, unit: Option<&Unit>) -> Result<NumericValues> {
    if let Some(unit) = unit {
        v.unit(unit.clone())
    } else {
        Ok(v)
    }
}

fn display_column(
    v: &NumericValues,
    reference: Option<&NumericValues>,
    unit: Option<&Unit>,
    target: Option<&Unit>,
    source: &crate::builder::PlotDescription,
    ice: Option<&LabeledMatrix>,
) -> Result<NumericValues> {
    let mut result = if let Some(base) = reference {
        let values = collect_source(v.iter().enumerate().map(|(i, x)| {
            let row = if ice.is_some() { i } else { 0 };
            let anchor = base.get(row).flatten().ok_or_else(|| {
                invalid(format!(
                    "missing reference for {}",
                    ice.map_or_else(
                        || "average".to_owned(),
                        |m| format!("individual {:?}", m.key(i))
                    )
                ))
            })?;
            Ok(x.map(|x| x - anchor))
        }))?;
        measured(
            NumericValues::nullable(v.name(), values),
            unit.map(Unit::difference).transpose()?.as_ref(),
        )?
    } else if let Some(u) = unit {
        v.with_default_unit(u)
    } else {
        v.clone()
    };
    check_values(&result, true)?;
    if let Some(to) = target {
        let from = result
            .get_unit()
            .ok_or_else(|| invalid("display target requires a response unit"))?;
        if !from.same_representation(to) {
            let converter = from.converter_in(to, source.axis_equivalency(1))?;
            let values = collect_source(
                result
                    .iter()
                    .map(|x| x.map(|x| converter.convert(x)).transpose()),
            )?;
            result = measured(NumericValues::nullable(v.name(), values), Some(to))?;
        }
    }
    Ok(result)
}

/// Owning scientific results from the same pass as the displayed paths.
#[derive(Debug, Clone)]
pub struct DependenceResult(Arc<Results>);

#[derive(Debug)]
struct Results {
    input: DependenceInput,
    average: Option<NumericValues>,
    individual: Option<LabeledMatrix>,
    displayed: Option<NumericValues>,
    reduction: Option<Reduction>,
    positions: Option<AxisValues>,
}
impl DependenceResult {
    pub(crate) fn estimated_rug(&self) -> bool {
        self.0.input.probabilities.is_some()
    }
    /// Unchanged feature grid.
    pub fn grid(&self) -> &AxisValues {
        &self.0.input.grid
    }
    /// Unchanged ICE, including hidden rows.
    pub fn individual(&self) -> Option<&LabeledMatrix> {
        self.0.input.ice.as_ref()
    }
    /// Supplied or computed population curve before centering.
    pub fn average(&self) -> Option<&NumericValues> {
        self.0.average.as_ref()
    }
    /// Individual responses in display units.
    pub fn display_individual(&self) -> Option<&LabeledMatrix> {
        self.0.individual.as_ref()
    }
    /// Population response in display units.
    pub fn display_average(&self) -> Option<&NumericValues> {
        self.0.displayed.as_ref()
    }
    /// Complete records at each grid point, including zero weights.
    pub fn counts(&self) -> Option<&IntegerValues> {
        self.0.reduction.as_ref().map(|r| &r.counts)
    }
    /// Unnormalized mass per grid point.
    pub fn weight_sums(&self) -> Option<&NumericValues> {
        self.0.reduction.as_ref().map(|r| &r.sums)
    }
    /// Original individual row slots contributing to each column.
    pub fn members(&self) -> Option<&[Vec<usize>]> {
        self.0.reduction.as_ref().map(|r| r.members.as_slice())
    }
    /// Whether this call reduced the ICE matrix.
    pub fn average_from_individual(&self) -> bool {
        self.0.reduction.is_some()
    }
    /// Independent original sample.
    pub fn rug_values(&self) -> Option<&AxisValues> {
        self.0.input.rug.as_ref()
    }
    /// Observed or quantile tick positions in the feature sample's units.
    pub fn rug_positions(&self) -> Option<&AxisValues> {
        self.0.positions.as_ref()
    }

    pub(crate) fn display_extent(&self) -> (f64, f64) {
        self.display_individual()
            .into_iter()
            .flat_map(LabeledMatrix::columns)
            .chain(self.display_average())
            .flat_map(NumericValues::iter)
            .flatten()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    }
    pub(crate) fn prepare(source: &crate::builder::PlotDescription) -> Result<Self> {
        let crate::input::PlotInput::PartialDependence(input) = source.input_ref() else {
            unreachable!()
        };
        let compute = input.validate()?;
        let unit = source.input_unit(1);
        validate_auxiliary(
            input
                .mean
                .as_ref()
                .and_then(|mean| mean.declared_source(unit)),
            unit,
            "average",
        )?;
        let rug_unit = input
            .rug
            .as_ref()
            .and_then(AxisValues::get_numeric)
            .and_then(|rug| rug.declared_source(source.input_unit(0)));
        validate_auxiliary(rug_unit, source.input_unit(0), "rug_values")?;
        let target = source.payload.axes[1]
            .effective_unit()
            .or_else(|| source.source_unit(1));
        for v in input.ice.iter().flat_map(LabeledMatrix::columns) {
            if v.get_unit()
                .zip(unit)
                .is_some_and(|(u, b)| !u.accepts_declaration(b))
                || v.get_unit().is_some() && unit.is_none()
            {
                return Err(invalid("ICE columns must share a response unit"));
            }
        }
        let (average, reduction) = if compute {
            let (a, r) = reduce(input, input.ice.as_ref().expect("validated ICE"), unit)?;
            (Some(a), Some(r))
        } else {
            (input.mean.clone(), None)
        };
        let index = input.centered.then_some(input.reference.unwrap_or(0));
        let original = input.original(unit, source.input_unit(0))?;
        let individual = original
            .ice
            .as_ref()
            .filter(|_| input.display() != DependenceDisplay::Average)
            .map(|m| {
                let base = index.map(|i| &m.columns()[i]);
                let values = collect_source(
                    m.columns()
                        .iter()
                        .map(|c| display_column(c, base, unit, target, source, Some(m))),
                )?;
                Ok::<_, Error>(LabeledMatrix {
                    values: values.into(),
                    ..m.clone()
                })
            })
            .transpose()?;
        let displayed = average
            .as_ref()
            .filter(|_| input.display() != DependenceDisplay::Individual)
            .map(|a| {
                let base = index.map(|i| a.select(&[i])).transpose()?;
                display_column(
                    a,
                    base.as_ref(),
                    a.declared_source(unit),
                    target,
                    source,
                    None,
                )
            })
            .transpose()?;
        let positions = if let Some(ps) = &input.probabilities {
            let v = original
                .rug
                .as_ref()
                .and_then(AxisValues::get_numeric)
                .expect("validated rug");
            let sample = OrderedSample::new(&collect_source(v.iter().flatten().map(Ok))?, None)?;
            let ticks = collect_source(ps.iter().map(|&p| sample.quantile(p)))?;
            Some(AxisValues::Numeric(measured(
                NumericValues::new(v.name(), ticks),
                v.get_unit(),
            )?))
        } else {
            original.rug.clone()
        };
        let average = average.map(|a| match unit {
            Some(u) => a.with_default_unit(u),
            None => a,
        });
        Ok(Self(crate::data::source::source_arc(Results {
            input: original,
            average,
            individual,
            displayed,
            reduction,
            positions,
        })?))
    }
}

crate::orchestrator::science::stat_result_api!(
    PartialDependence,
    DependenceResult,
    |source, _data, _layer| DependenceResult::prepare(source)
);
