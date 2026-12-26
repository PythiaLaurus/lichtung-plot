//! Bind each class column as discrete keys and keep exact matrices off the numeric path.
use super::PlotAdapter;
use crate::{
    binding::{BooleanInput, ColumnsInput, DiscreteKeyInput, NumericInput},
    capture::Capture,
    data::{ExactInteger, NdArray},
    error::{binding, BindingResult},
    kind, ConfusionAnnotation, ConfusionInput, ConfusionNormalization, ConfusionResult, Plot,
};
use polars_core::prelude::DataFrame;
type Context<'a> = Option<&'a DataFrame>;
impl<'source> PlotAdapter<'source, kind::ConfusionMatrix> {
    /// Bind direct pairs.
    pub fn new(
        actual: impl DiscreteKeyInput,
        predicted: impl DiscreteKeyInput,
    ) -> BindingResult<Self> {
        Self::pairs(None, actual, predicted)
    }
    /// Bind actual and predicted class columns against the same source.
    pub fn from_data(
        source: &'source DataFrame,
        actual: impl DiscreteKeyInput,
        predicted: impl DiscreteKeyInput,
    ) -> BindingResult<Self> {
        Self::pairs(Some(source), actual, predicted)
    }
    fn pairs(
        source: Context<'source>,
        actual: impl DiscreteKeyInput,
        predicted: impl DiscreteKeyInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source);
        let a = capture.bind(actual, 1, |v, s| v.bind_discrete_key(s, "true_labels"))?;
        let b = capture.bind(predicted, 1, |v, s| {
            v.bind_discrete_key(s, "predicted_labels")
        })?;
        let records = a.len();
        let input = ConfusionInput::predictions(a, b)?;
        let mut adapter = Self::from_confusion(input, capture.reference(), source);
        adapter.bindings.len = Some(records);
        Ok(adapter)
    }
    fn from_confusion(
        input: ConfusionInput,
        reference: Option<crate::data::DataSourceRef>,
        source: Context<'source>,
    ) -> Self {
        let plot = Plot::confusion_matrix(input);
        let k = plot.confusion_result().labels().len();
        // Source rows identify predictions, while opacity is defined on the class grid.
        let mut adapter = Self::bound(plot, source, Some(0), reference);
        adapter.bindings.alpha_slots = Some(k * k);
        adapter
    }
    /// Bind actual mass per prediction, preserving its measurement unit.
    pub fn weights(mut self, weights: impl NumericInput) -> BindingResult<Self> {
        let values = self
            .capture()
            .bind(weights, 1, |v, s| v.bind_numeric(s, "weights"))?;
        self.plot = self.plot.weights(values)?;
        Ok(self)
    }
    /// Select a complete ordered prediction domain, including unused classes.
    pub fn class_labels(mut self, labels: impl DiscreteKeyInput) -> BindingResult<Self> {
        let values = self
            .capture()
            .bind(labels, 1, |v, s| v.bind_discrete_key(s, "labels"))?;
        self.plot = self.plot.class_labels(values)?;
        let k = self.plot.confusion_result().labels().len();
        self.bindings.alpha_slots = Some(k * k);
        Ok(self)
    }
    /// Normalize from the retained original counts or mass.
    pub fn normalize(mut self, by: ConfusionNormalization) -> BindingResult<Self> {
        self.plot = self.plot.normalize(by)?;
        Ok(self)
    }
    /// Choose original quantity, fraction or both.
    pub fn annotation(
        mut self,
        mode: impl Into<Option<ConfusionAnnotation>>,
    ) -> BindingResult<Self> {
        self.plot = self.plot.annotation(mode)?;
        Ok(self)
    }
    /// Hide true slots in logical row-major cell order.
    pub fn display_mask(mut self, mask: impl BooleanInput) -> BindingResult<Self> {
        let values = self
            .capture()
            .bind(mask, 1, |v, s| v.bind_boolean(s, "display_mask"))?;
        self.plot = self.plot.display_mask(values)?;
        Ok(self)
    }
    /// Bind an independent mask by original row and column key.
    pub fn keyed_display_mask(mut self, mask: crate::CellValues) -> BindingResult<Self> {
        self.plot = self.plot.display_mask(mask)?;
        Ok(self)
    }
    /// Read the full summary before visual filtering.
    pub fn confusion_result(&self) -> &ConfusionResult {
        self.plot.confusion_result()
    }
    /// Bind a direct mass rectangle.
    pub fn mass(labels: impl DiscreteKeyInput, values: impl ColumnsInput) -> BindingResult<Self> {
        Self::confusion_table(None, labels, values, None)
    }
    /// Select a square mass rectangle.
    pub fn mass_from_data(
        source: &'source DataFrame,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
    ) -> BindingResult<Self> {
        Self::confusion_table(Some(source), labels, values, None)
    }
    /// Bind a direct normalized table.
    pub fn proportions(
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
        by: ConfusionNormalization,
    ) -> BindingResult<Self> {
        Self::confusion_table(None, labels, values, Some(by))
    }
    /// Select a normalized table.
    pub fn proportions_from_data(
        source: &'source DataFrame,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
        by: ConfusionNormalization,
    ) -> BindingResult<Self> {
        Self::confusion_table(Some(source), labels, values, Some(by))
    }
    fn confusion_table(
        source: Context<'source>,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
        by: Option<ConfusionNormalization>,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source);
        let labels = capture.bind(labels, 1, |v, s| v.bind_discrete_key(s, "labels"))?;
        let (columns, origin, units) = capture.columns(values)?;
        let columns = columns
            .iter()
            .map(crate::numeric::values)
            .collect::<BindingResult<Vec<_>>>()?;
        let values = rectangle(&columns)?.with_array_source(origin)?;
        let unit = units.first().cloned().flatten();
        if units
            .iter()
            .any(|u| !crate::unit_input::same_unit(u.as_ref(), unit.as_ref()))
        {
            return Err(binding("mass", "inconsistent column units"));
        }
        let input = if let Some(by) = by {
            if unit.is_some() {
                return Err(binding("proportions", "expected plain fractions"));
            }
            ConfusionInput::proportions(labels, values, by)?
        } else {
            let input = ConfusionInput::mass(labels, values)?;
            if let Some(u) = unit {
                input.mass_unit(u)?
            } else {
                input
            }
        };
        Ok(Self::from_confusion(input, capture.reference(), source))
    }
    /// Bind exact integer count columns from a direct rectangle.
    pub fn counts(labels: impl DiscreteKeyInput, values: impl ColumnsInput) -> BindingResult<Self> {
        Self::count_columns(None, labels, values)
    }
    /// Select exact count columns from the source table.
    pub fn counts_from_data(
        source: &'source DataFrame,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
    ) -> BindingResult<Self> {
        Self::count_columns(Some(source), labels, values)
    }
    fn count_columns(
        source: Context<'source>,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source);
        let labels = capture.bind(labels, 1, |v, s| v.bind_discrete_key(s, "labels"))?;
        let (columns, origin, units) = capture.columns(values)?;
        if units.iter().any(Option::is_some) {
            return Err(binding("counts", "expected unitless integers"));
        }
        let columns = columns
            .iter()
            .map(crate::provenance::integers)
            .collect::<BindingResult<Vec<_>>>()?;
        let matrix: NdArray<ExactInteger, 2> = rectangle(&columns)?.with_array_source(origin)?;
        Ok(Self::from_confusion(
            ConfusionInput::counts(labels, matrix)?,
            capture.reference(),
            source,
        ))
    }
}
fn rectangle<T: Clone>(columns: &[Vec<Option<T>>]) -> BindingResult<NdArray<T, 2>> {
    let n = columns.len();
    if n == 0 || columns.iter().any(|v| v.len() != n) {
        return Err(binding("confusion_matrix", "expected a square matrix"));
    }
    let cells = (0..n)
        .flat_map(|i| columns.iter().map(move |column| column[i].clone()))
        .collect();
    Ok(NdArray::nullable([n, n], cells)?)
}
