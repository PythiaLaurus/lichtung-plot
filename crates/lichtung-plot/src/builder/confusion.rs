//! Configuration never edits the original records or discards masked classes.
use super::Plot;
use crate::{
    kind, ConfusionAnnotation, ConfusionInput, ConfusionNormalization, ConfusionResult,
    NumericFormat, Result,
};
use std::sync::Arc;

impl Plot<kind::ConfusionMatrix> {
    fn confusion_input(&self) -> &ConfusionInput {
        self.description
            .input_ref()
            .confusion()
            .expect("confusion input")
    }
    fn update(mut self, input: ConfusionInput) -> Self {
        self.description.payload_mut().input = Arc::new(input.into_input());
        self
    }
    fn rebind(
        mut self,
        labels: Option<crate::CategoryValues>,
        weights: Option<crate::NumericValues>,
    ) -> Result<Self> {
        let input = self.confusion_input();
        let pairs = input.pairs.as_ref().ok_or_else(|| {
            crate::Error::Data("class labels and weights require prediction records".into())
        })?;
        let mut next = ConfusionInput::records(
            pairs.actual.clone(),
            pairs.predicted.clone(),
            weights.or_else(|| pairs.weights.clone()),
            labels.or_else(|| input.domain.clone()),
        )?;
        if input.result.labels() != next.result.labels()
            && (self.get_display_mask().is_some()
                || self.get_fill_alpha().get_observations().is_some()
                || self.description.payload.highlight_cells.is_some())
        {
            return Err(crate::Error::Data(
                "set the class domain before binding cell decoration".into(),
            ));
        }
        if input.result.normalized_by() != ConfusionNormalization::None {
            next = next.normalized(input.result.normalized_by())?;
        }
        next.annotation = input.annotation;
        next.diagonal = input.diagonal;
        next.check_annotation()?;
        if input.result.labels() != next.result.labels() {
            self.description
                .renew_domain(crate::data::DomainSlot::Observations);
            self.description
                .renew_domain(crate::data::DomainSlot::Cells(
                    crate::data::DataRole::Labels,
                ));
        }
        self.description.renew_role(crate::data::DataRole::Weights);
        self.description.renew_role(crate::data::DataRole::Labels);
        Ok(self.update(next))
    }
    /// Recompute prediction cells using each record's nonnegative mass.
    pub fn weights(self, weights: crate::NumericValues) -> Result<Self> {
        self.rebind(None, Some(weights))
    }
    /// Set the full ordered class domain for prediction records.
    pub fn class_labels(self, labels: crate::CategoryValues) -> Result<Self> {
        self.rebind(Some(labels), None)
    }
    /// Normalize the original quantities; reject a second normalization of supplied fractions.
    pub fn normalize(self, by: ConfusionNormalization) -> Result<Self> {
        let input = self.confusion_input().clone().normalized(by)?;
        Ok(self.update(input))
    }
    /// Choose the cell text independently of the color quantity. `None` restores the default.
    pub fn annotation(self, annotation: impl Into<Option<ConfusionAnnotation>>) -> Result<Self> {
        let mut input = self.confusion_input().clone();
        input.annotation = annotation.into();
        input.check_annotation()?;
        Ok(self.update(input))
    }
    /// Outline cells where the original class keys agree.
    #[must_use]
    pub fn highlight_diagonal(self, enabled: bool) -> Self {
        let mut input = self.confusion_input().clone();
        input.diagonal = enabled;
        self.update(input)
    }
    /// Format the fraction separately from the original count or mass.
    #[must_use]
    pub fn proportion_format(mut self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.description.payload_mut().proportion_format = format.into().map(Arc::new);
        self
    }
    /// Read original scientific quantities, validity and record membership.
    pub fn confusion_result(&self) -> &ConfusionResult {
        &self.confusion_input().result
    }
}
