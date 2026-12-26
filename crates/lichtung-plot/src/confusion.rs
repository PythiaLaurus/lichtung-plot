//! Class-by-class scientific reduction, independent of visual filtering.
use std::{collections::HashMap, sync::Arc};

use crate::numeric::binary::{signed_ratio, units, BinarySum};
use num_bigint::{BigInt, BigUint};
use num_traits::{Signed, ToPrimitive, Zero};

use crate::{
    data::{
        source::{collect_source, push_source, source_arc},
        ExactInteger, NdArray, RawKey, RawKeyValues,
    },
    units::Unit,
    CategoryValues, Error, NumericValues, Result,
};

/// Denominator for each displayed probability.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfusionNormalization {
    /// Keep the original quantity.
    #[default]
    None,
    /// Condition on the actual class (each row).
    True,
    /// Condition on the predicted class (each column).
    Pred,
    /// Divide by the total of the whole matrix.
    All,
}

/// The quantities to label in each visible, defined cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfusionAnnotation {
    /// Hide value labels.
    None,
    /// Exact unweighted or supplied count.
    Count,
    /// Actual weighted or supplied mass.
    Mass,
    /// Defined normalized fraction.
    Proportion,
    /// Original quantity and fraction on separate lines.
    Both,
}

/// Positive normalization denominator. An absent denominator is never inferred.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfusionDenominator {
    /// Exact population.
    Count(ExactInteger),
    /// Sum in the original mass unit.
    Mass(f64),
    /// A sum exceeding binary64 range, represented by two finite factors.
    ScaledMass {
        /// Largest mass in the group.
        scale: f64,
        /// Sum after dividing by the largest mass.
        multiple: f64,
    },
}

/// Immutable summary in `[actual, predicted]` order, before masking or display conversion.
#[derive(Clone, Debug)]
pub struct ConfusionResult {
    labels: Arc<Vec<RawKey>>,
    counts: Option<NdArray<ExactInteger, 2>>,
    mass: Option<NdArray<f64, 2>>,
    unit: Option<Unit>,
    proportions: Option<NdArray<f64, 2>>,
    normalized_by: ConfusionNormalization,
    denominators: Arc<Vec<Option<ConfusionDenominator>>>,
    members: Option<Arc<Vec<Vec<usize>>>>,
}

impl ConfusionResult {
    /// Complete original ordered class keys.
    pub fn labels(&self) -> &[RawKey] {
        &self.labels
    }
    /// Exact populations, only for count inputs.
    pub fn counts(&self) -> Option<&NdArray<ExactInteger, 2>> {
        self.counts.as_ref()
    }
    /// Original mass, only for mass inputs.
    pub fn mass(&self) -> Option<&NdArray<f64, 2>> {
        self.mass.as_ref()
    }
    /// Source mass unit, including when fractions are displayed.
    pub fn mass_unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }
    /// Fractions with nulls for undefined groups.
    pub fn proportions(&self) -> Option<&NdArray<f64, 2>> {
        self.proportions.as_ref()
    }
    /// Effective fraction definition.
    pub const fn normalized_by(&self) -> ConfusionNormalization {
        self.normalized_by
    }
    /// One denominator per true row, predicted column or entire table.
    /// Supplied fractions have no known denominators.
    pub fn denominators(&self) -> &[Option<ConfusionDenominator>] {
        &self.denominators
    }
    /// Whether the current quantity at a cell is defined. Out-of-range cells return `None`.
    pub fn is_valid(&self, index: [usize; 2]) -> Option<bool> {
        if let Some(p) = self.proportions() {
            p.is_valid(index)
        } else if let Some(m) = self.mass() {
            m.is_valid(index)
        } else {
            self.counts()?.is_valid(index)
        }
    }
    /// Original zero-based pair slots, including zero weights. Supplied tables have no members.
    pub fn members(&self, index: [usize; 2]) -> Option<&[usize]> {
        let k = self.labels.len();
        if index.iter().any(|&i| i >= k) {
            return None;
        }
        Some(&self.members.as_ref()?[index[0] * k + index[1]])
    }
    fn empty(labels: Vec<RawKey>) -> Result<Self> {
        Ok(Self {
            labels: source_arc(labels)?,
            counts: None,
            mass: None,
            unit: None,
            proportions: None,
            normalized_by: ConfusionNormalization::None,
            denominators: Arc::default(),
            members: None,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Pairs {
    pub(crate) actual: CategoryValues,
    pub(crate) predicted: CategoryValues,
    pub(crate) weights: Option<NumericValues>,
}

/// Validated prediction records or one supplied square matrix.
#[derive(Clone, Debug)]
pub struct ConfusionInput {
    pub(crate) pairs: Option<Arc<Pairs>>,
    pub(crate) domain: Option<CategoryValues>,
    pub(crate) result: ConfusionResult,
    pub(crate) annotation: Option<ConfusionAnnotation>,
    pub(crate) diagonal: bool,
    x: CategoryValues,
    y: CategoryValues,
    fill: NumericValues,
}

fn invalid(message: &str) -> Error {
    Error::Data(format!("confusion_matrix: {message}").into())
}

fn key(values: &CategoryValues, i: usize) -> Result<RawKey> {
    let key = values
        .key_at(i)
        .ok_or_else(|| invalid("missing class key"))?;
    key.validate_category()?;
    Ok(key)
}

fn domain_keys(domain: &CategoryValues) -> Result<Vec<RawKey>> {
    size(domain.len())?;
    let keys = collect_source((0..domain.len()).map(|i| key(domain, i)))?;
    if keys.iter().collect::<std::collections::HashSet<_>>().len() != keys.len() {
        return Err(invalid("labels must be distinct original keys"));
    }
    Ok(keys)
}

fn size(k: usize) -> Result<usize> {
    k.checked_mul(k)
        .filter(|&n| n > 0 && n <= crate::plots::heatmap::MAX_CELLS)
        .ok_or_else(|| invalid("empty or oversized class domain"))
}

fn mass_value(v: Option<f64>) -> Result<f64> {
    v.filter(|x| x.is_finite() && *x >= 0.)
        .ok_or_else(|| invalid("mass must be finite, present and nonnegative"))
}

// A cell can round to a different mass than the one contributing to its
// margin. Keep the original weights available for every normalization.
fn weight_units(weights: &NumericValues, members: &[usize]) -> Result<BigInt> {
    let value = |slot| mass_value(weights.get(slot).flatten());
    match members {
        [] => Ok(BigInt::ZERO),
        &[slot] => units(value(slot)?),
        many => {
            let mut sum = BinarySum::new();
            for &slot in many {
                crate::operation::check()?;
                sum.add_value(value(slot)?);
            }
            Ok(sum.finish())
        }
    }
}

fn rounded_mass(total: BigInt) -> Result<f64> {
    signed_ratio(total, BigUint::from(1u8) << 1074)
}

fn denominator(total: &BigInt, count: bool) -> Result<Option<ConfusionDenominator>> {
    if total.is_zero() {
        return Ok(None);
    }
    if count {
        return Ok(Some(ConfusionDenominator::Count(ExactInteger::from_parts(
            false,
            &total.to_bytes_be().1,
        )?)));
    }
    if let Ok(mass) = rounded_mass(total.clone()) {
        return Ok(Some(ConfusionDenominator::Mass(mass)));
    }
    // The total may overflow even though every cell can be represented.
    let scale = f64::MAX;
    let multiple = signed_ratio(total.clone(), units(scale)?.into_parts().1)?;
    Ok(Some(ConfusionDenominator::ScaledMass { scale, multiple }))
}

impl ConfusionNormalization {
    fn groups(self, k: usize) -> usize {
        match self {
            Self::None => 0,
            Self::True | Self::Pred => k,
            Self::All => 1,
        }
    }
    fn group(self, i: usize, k: usize) -> usize {
        match self {
            Self::True => i / k,
            Self::Pred => i % k,
            Self::All => 0,
            Self::None => unreachable!("no normalization"),
        }
    }
}

impl ConfusionInput {
    /// Unweighted records. First occurrences in the actual column precede new predicted keys.
    pub fn predictions(actual: CategoryValues, predicted: CategoryValues) -> Result<Self> {
        Self::records(actual, predicted, None, None)
    }

    /// Bind all original records and optional weights against one complete ordered domain.
    pub fn records(
        actual: CategoryValues,
        predicted: CategoryValues,
        weights: Option<NumericValues>,
        labels: Option<CategoryValues>,
    ) -> Result<Self> {
        let n = actual.len();
        if n != predicted.len() || weights.as_ref().is_some_and(|w| w.len() != n) {
            return Err(invalid(
                "true_labels, predicted_labels and weights must align",
            ));
        }
        let mut keys = labels
            .as_ref()
            .map(domain_keys)
            .transpose()?
            .unwrap_or_default();
        let mut lookup: HashMap<_, _> = keys
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect();
        let mut indices = |column: &CategoryValues| {
            collect_source((0..n).map(|i| {
                let k = key(column, i)?;
                if let Some(&slot) = lookup.get(&k) {
                    return Ok(slot);
                }
                if labels.is_some() {
                    return Err(invalid("labels must cover every observed key"));
                }
                let slot = keys.len();
                size(slot + 1)?;
                lookup.insert(k.clone(), slot);
                keys.push(k);
                Ok(slot)
            }))
        };
        let rows = indices(&actual)?;
        let columns = indices(&predicted)?;
        let k = keys.len();
        let mut members = collect_source((0..size(k)?).map(|_| Ok(Vec::new())))?;
        for (i, (row, col)) in rows.into_iter().zip(columns).enumerate() {
            crate::operation::check()?;
            let cell = &mut members[row * k + col];
            push_source(cell, i)?;
        }
        let mut result = ConfusionResult::empty(keys)?;
        if let Some(w) = &weights {
            let values = collect_source(members.iter().map(|cell| {
                if cell.is_empty() {
                    return Ok(0.);
                }
                rounded_mass(weight_units(w, cell)?)
                    .map_err(|_| invalid("cell mass exceeds the finite range"))
            }))?;
            result.mass = Some(NdArray::new([k, k], values)?);
            result.unit = w.get_unit().cloned();
        } else {
            result.counts = Some(NdArray::new(
                [k, k],
                collect_source(members.iter().map(|cell| Ok(cell.len().into())))?,
            )?);
        }
        result.members = Some(source_arc(members)?);
        Self::new(
            result,
            Some(source_arc(Pairs {
                actual,
                predicted,
                weights,
            })?),
            labels,
        )
    }

    /// Supply exact nonnegative counts in `[actual, predicted]` order.
    pub fn counts(labels: CategoryValues, counts: NdArray<ExactInteger, 2>) -> Result<Self> {
        let mut result = ConfusionResult::empty(domain_keys(&labels)?)?;
        if counts.shape() != [labels.len(); 2] {
            return Err(invalid(
                "counts must be a complete nonnegative square integer matrix matching labels",
            ));
        }
        for count in counts.iter() {
            crate::operation::check()?;
            if count.is_none_or(ExactInteger::is_negative) {
                return Err(invalid("counts must be present and nonnegative"));
            }
        }
        result.counts = Some(counts);
        Self::new(result, None, Some(labels))
    }

    /// Supply nonnegative mass in `[actual, predicted]` order.
    pub fn mass(labels: CategoryValues, mass: NdArray<f64, 2>) -> Result<Self> {
        let mut result = ConfusionResult::empty(domain_keys(&labels)?)?;
        if mass.shape() != [labels.len(); 2] {
            return Err(invalid("mass shape must match both label axes"));
        }
        for v in mass.iter() {
            crate::operation::check()?;
            mass_value(v.copied())?;
        }
        result.mass = Some(mass);
        Self::new(result, None, Some(labels))
    }

    /// Declare the source unit of a supplied additive mass matrix.
    pub fn mass_unit(mut self, unit: impl crate::units::IntoUnit) -> Result<Self> {
        if self.pairs.is_some() || self.result.mass.is_none() {
            return Err(invalid("mass_unit requires supplied mass"));
        }
        self.fill = self.fill.unit(unit)?;
        self.result.unit = self.fill.get_unit().cloned();
        self.check_unit()?;
        Ok(self)
    }

    /// Supply fractions. Each group must be entirely null or complete with sum one.
    pub fn proportions(
        labels: CategoryValues,
        values: NdArray<f64, 2>,
        by: ConfusionNormalization,
    ) -> Result<Self> {
        let mut result = ConfusionResult::empty(domain_keys(&labels)?)?;
        let k = labels.len();
        if values.shape() != [k; 2] || by == ConfusionNormalization::None {
            return Err(invalid(
                "proportions require a square matrix and normalized_by=true, pred or all",
            ));
        }
        let groups = by.groups(k);
        let mut sums = vec![BigInt::ZERO; groups];
        let mut present = vec![0usize; groups];
        for (i, v) in values.iter().enumerate() {
            crate::operation::check()?;
            if let Some(&v) = v {
                if !(0.0..=1.0).contains(&v) {
                    return Err(invalid("proportions must be finite fractions in [0,1]"));
                }
                let g = by.group(i, k);
                sums[g] += units(v)?;
                present[g] += 1;
            }
        }
        let one = units(1.)?;
        let tolerance = units(1e-12)?;
        for (sum, n) in sums.iter().zip(present) {
            if n != 0 && (n != values.len() / groups || (sum - &one).abs() > tolerance) {
                return Err(invalid(
                    "each normalized group must be entirely missing or complete and sum to one",
                ));
            }
        }
        result.proportions = Some(values);
        result.normalized_by = by;
        result.denominators = source_arc(vec![None; groups])?;
        Self::new(result, None, Some(labels))
    }

    fn new(
        result: ConfusionResult,
        pairs: Option<Arc<Pairs>>,
        domain: Option<CategoryValues>,
    ) -> Result<Self> {
        let k = result.labels.len();
        // Heatmap levels normalize whitespace. Assign unique tokens *after*
        // that normalization; the corresponding raw keys stay on both axes.
        let mut used = std::collections::HashSet::new();
        let tokens = collect_source(result.labels.iter().enumerate().map(|(slot, key)| {
            let base = crate::data::source::normalize_source_string(
                &crate::labels::format_raw_key_display(key),
            )?;
            if !base.is_empty() && used.insert(base.clone()) {
                return Ok(base);
            }
            // Keep generated identifiers private to the categorical grid.
            let mut suffix = slot;
            let mut token = format!("__lichtung_matrix_class_{suffix}");
            while !used.insert(token.clone()) {
                crate::operation::check()?;
                suffix += 1;
                token = format!("__lichtung_matrix_class_{suffix}");
            }
            Ok(token)
        }))?;
        let axis = |name: &str, horizontal: bool| {
            let indices = (0..k * k).map(|i| if horizontal { i % k } else { i / k });
            let projected = CategoryValues::new(name, indices.clone().map(|i| tokens[i].as_str()))?;
            projected.with_raw_key_values(RawKeyValues::new(
                name,
                indices.map(|i| result.labels[i].clone()),
            )?)
        };
        let x = axis("Predicted", true)?;
        let y = axis("True", false)?;
        let fill = Self::fill(&result)?;
        let input = Self {
            result,
            pairs,
            domain,
            x,
            y,
            fill,
            diagonal: false,
            annotation: None,
        };
        input.check_unit()?;
        Ok(input)
    }

    // Explicit orders use strings. If several class identities have the
    // same spelling, accept the disambiguated axis labels instead of tokens.
    pub(crate) fn order_labels(
        &self,
        labels: &crate::formatting::Labels,
    ) -> Result<Option<Vec<String>>> {
        let classes = self.result.labels();
        let tokens = self.x.levels();
        if !tokens
            .iter()
            .any(|token| crate::labels::Labels::is_internal_token(token))
        {
            return Ok(None);
        }
        let entries = collect_source(
            tokens
                .iter()
                .zip(classes)
                .map(|(name, key)| Ok((name.as_str(), key, None, true))),
        )?;
        let display = labels.resolve_key_domain("confusion matrix class order", &entries)?;
        collect_source(
            display
                .iter()
                .map(|label| crate::data::source::normalize_source_string(label)),
        )
        .map(Some)
    }

    fn check_unit(&self) -> Result<()> {
        if self.result.unit.as_ref().is_some_and(|u| !u.is_additive()) {
            return Err(invalid("mass requires an additive unit"));
        }
        Ok(())
    }

    fn fill(result: &ConfusionResult) -> Result<NumericValues> {
        if let Some(p) = &result.proportions {
            return Ok(NumericValues::nullable(
                "Proportion",
                p.iter().map(Option::<&f64>::copied),
            ));
        }
        if let Some(m) = &result.mass {
            let fill = NumericValues::nullable("Mass", m.iter().map(Option::<&f64>::copied));
            return match &result.unit {
                Some(u) => fill.unit(u.clone()),
                None => Ok(fill),
            };
        }
        // Only the color channel is projected. Exact annotation and normalization
        // read the integer array, even beyond the finite range of this scale.
        let counts = result.counts.as_ref().expect("count matrix");
        let projection = collect_source(
            counts
                .iter()
                .flatten()
                .map(|n| Ok(n.to_bigint().to_f64().unwrap_or(f64::INFINITY))),
        )?;
        if projection.iter().all(|v| v.is_finite()) {
            return Ok(NumericValues::new("Count", projection));
        }
        let max = counts
            .iter()
            .flatten()
            .max()
            .expect("nonempty counts")
            .to_bigint();
        let relative = collect_source(
            counts
                .iter()
                .flatten()
                .map(|n| signed_ratio(n.to_bigint(), max.magnitude().clone())),
        )?;
        Ok(NumericValues::new("Count / maximum count", relative))
    }

    pub(crate) fn normalized(mut self, by: ConfusionNormalization) -> Result<Self> {
        let result = &mut self.result;
        if result.mass.is_none() && result.counts.is_none() {
            return Err(invalid("supplied proportions cannot be normalized again"));
        }
        let k = result.labels.len();
        let n = by.groups(k);
        if n == 0 {
            result.denominators = Arc::default();
            result.proportions = None;
        } else {
            let weights = self.pairs.as_ref().and_then(|pairs| pairs.weights.as_ref());
            let cell = |i: usize| -> Result<BigInt> {
                let at = [i / k, i % k];
                if let Some(counts) = &result.counts {
                    return Ok(counts
                        .get(at)
                        .flatten()
                        .expect("validated count")
                        .to_bigint());
                }
                if let Some(w) = weights {
                    return weight_units(w, &result.members.as_ref().expect("prediction slots")[i]);
                }
                units(
                    *result
                        .mass
                        .as_ref()
                        .and_then(|m| m.get(at))
                        .flatten()
                        .expect("validated mass"),
                )
            };
            // Accumulate at most one exact total per class. Revisit original
            // cells for the quotient instead of storing a square of big integers.
            let mut totals = vec![BigInt::ZERO; n];
            for i in 0..k * k {
                crate::operation::check()?;
                totals[by.group(i, k)] += cell(i)?;
            }
            let denominators = collect_source(
                totals
                    .iter()
                    .map(|t| denominator(t, result.counts.is_some())),
            )?;
            let fractions = collect_source((0..k * k).map(|i| {
                let total = &totals[by.group(i, k)];
                if total.is_zero() {
                    return Ok(None);
                }
                let numerator = cell(i)?;
                if numerator.is_zero() {
                    return Ok(Some(0.));
                }
                signed_ratio(numerator, total.magnitude().clone()).map(Some)
            }))?;
            result.denominators = source_arc(denominators)?;
            result.proportions = Some(NdArray::nullable([k, k], fractions)?);
        }
        result.normalized_by = by;
        self.fill = Self::fill(result)?;
        self.check_annotation()?;
        Ok(self)
    }

    pub(crate) fn label(&self) -> ConfusionAnnotation {
        self.annotation.unwrap_or({
            if self.result.proportions.is_some() {
                ConfusionAnnotation::Proportion
            } else if self.result.mass.is_some() {
                ConfusionAnnotation::Mass
            } else {
                ConfusionAnnotation::Count
            }
        })
    }
    pub(crate) fn check_annotation(&self) -> Result<()> {
        use ConfusionAnnotation as A;
        let r = &self.result;
        if match self.label() {
            A::Count => r.counts.is_none(),
            A::Mass => r.mass.is_none(),
            A::Proportion => r.proportions.is_none(),
            A::Both => r.proportions.is_none() || (r.counts.is_none() && r.mass.is_none()),
            A::None => false,
        } {
            return Err(invalid("requested annotation quantity is unavailable"));
        }
        Ok(())
    }
    pub(crate) fn into_input(self) -> crate::input::PlotInput {
        crate::input::PlotInput::Heatmap {
            x: self.x.clone(),
            y: self.y.clone(),
            fill: self.fill.clone(),
            confusion: Some(Arc::new(self)),
        }
    }
}
impl crate::input::PlotInput {
    pub(crate) fn confusion(&self) -> Option<&ConfusionInput> {
        match self {
            Self::Heatmap { confusion, .. } => confusion.as_deref(),
            _ => None,
        }
    }
}
