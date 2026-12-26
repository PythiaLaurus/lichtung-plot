//! Bind each class column as discrete keys and keep exact matrices off the numeric path.
use super::PlotAdapter;
use super::{context, Context};
use crate::{
    binding::{BooleanInput, ColumnsInput, DiscreteKeyInput, NumericInput},
    capture::Capture,
    data::{ExactInteger, NdArray},
    error::{binding, BindingResult},
    kind, ConfusionAnnotation, ConfusionInput, ConfusionNormalization, ConfusionResult, Plot,
};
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
        source: impl crate::binding::ArraySource + 'source,
        actual: impl DiscreteKeyInput,
        predicted: impl DiscreteKeyInput,
    ) -> BindingResult<Self> {
        Self::pairs(context(source)?, actual, predicted)
    }
    fn pairs(
        source: Context<'source>,
        actual: impl DiscreteKeyInput,
        predicted: impl DiscreteKeyInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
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
        source: impl crate::binding::ArraySource + 'source,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
    ) -> BindingResult<Self> {
        Self::confusion_table(context(source)?, labels, values, None)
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
        source: impl crate::binding::ArraySource + 'source,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
        by: ConfusionNormalization,
    ) -> BindingResult<Self> {
        Self::confusion_table(context(source)?, labels, values, Some(by))
    }
    fn confusion_table(
        source: Context<'source>,
        labels: impl DiscreteKeyInput,
        values: impl ColumnsInput,
        by: Option<ConfusionNormalization>,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let labels = capture.bind(labels, 1, |v, s| v.bind_discrete_key(s, "labels"))?;
        let ((_, columns), origin, units) = capture.columns(values)?;
        let columns = columns.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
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
    /// Capture arbitrary exact integer counts in logical row order.
    pub fn counts<T: Clone + Into<ExactInteger>>(
        labels: impl DiscreteKeyInput,
        values: ndarray::ArrayView2<'_, T>,
    ) -> BindingResult<Self> {
        let labels = labels.bind_discrete_key(None, "labels")?;
        let (rows, cols) = values.dim();
        let matrix = NdArray::new(
            [rows, cols],
            values.iter().cloned().map(Into::into).collect(),
        )?;
        Ok(Self::from_confusion(
            ConfusionInput::counts(labels, matrix)?,
            None,
            None,
        ))
    }
    /// Select exact count columns without converting them to binary64.
    pub fn counts_from_data(
        source: impl crate::binding::ArraySource + 'source,
        labels: impl DiscreteKeyInput,
        indices: &[usize],
    ) -> BindingResult<Self> {
        let source = context(source)?;
        let capture = Capture::new(source.as_deref());
        let labels = capture.bind(labels, 1, |v, s| v.bind_discrete_key(s, "labels"))?;
        let columns = indices
            .iter()
            .map(|&i| {
                let table = crate::source::lookup(source.as_deref(), i, "counts")?;
                if table.unit_map().is_some_and(|map| map.contains_key(&i)) {
                    return Err(binding("counts", "expected unitless integers"));
                }
                table.integer_column(i, "counts")
            })
            .collect::<BindingResult<Vec<_>>>()?;
        let selector = crate::data::BindingSelector::Indices(
            indices
                .iter()
                .map(|&i| {
                    isize::try_from(i).map_err(|_| binding("counts", "column index overflow"))
                })
                .collect::<BindingResult<_>>()?,
        );
        let origin = capture.table_origin(selector, indices.to_vec())?;
        let matrix = rectangle(&columns)?.with_array_source(origin)?;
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
