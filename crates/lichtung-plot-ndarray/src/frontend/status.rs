use super::PlotAdapter;
use crate::error::binding;
use crate::{
    binding::{BooleanInput, CategoryInput},
    data::EstimateStatus,
    kind, AdapterError,
};

impl<K: kind::EstimateStatus> PlotAdapter<'_, K> {
    /// Explicitly map Boolean true/false to Estimated/NotEstimable; null is an error.
    pub fn estimate_status_boolean(
        mut self,
        input: impl BooleanInput,
    ) -> std::result::Result<Self, AdapterError> {
        if input.cell_shape().is_some() || input.selected_columns().is_some() {
            return Err(binding(
                "estimate status",
                "expected one Boolean variable, not a cell grid",
            ));
        }
        let capture = self.capture();
        let values = capture.bind(input, 1, |input, source| {
            input.bind_boolean(source, "estimate status")
        })?;
        self.aligned("estimate status", values.name(), values.len())?;
        self.plot = self.plot.estimate_status_boolean(values)?;
        Ok(self)
    }
    /// Map exact raw categorical statuses, rejecting missing/unmapped observations.
    pub fn estimate_status_categorical<I, S>(
        mut self,
        input: impl CategoryInput,
        mapping: I,
    ) -> std::result::Result<Self, AdapterError>
    where
        I: IntoIterator<Item = (S, EstimateStatus)>,
        S: AsRef<str>,
    {
        let capture = self.capture();
        let values = capture.bind(input, 1, |input, source| {
            input.bind_category(source, "estimate status")
        })?;
        self.aligned("estimate status", values.name(), values.len())?;
        self.plot = self.plot.estimate_status_categorical(values, mapping)?;
        Ok(self)
    }
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    /// Read the native estimate availability declaration, without looking up the source again.
    pub fn get_estimate_status(&self) -> Option<&crate::data::EstimateStatusBinding> {
        self.plot.get_estimate_status()
    }
}

impl<K: kind::IntervalArms> PlotAdapter<'_, K> {
    /// Choose discrete interval strokes without filtering estimates.
    #[must_use]
    pub fn interval_selection(
        mut self,
        selection: impl Into<crate::elements::IntervalSelection>,
    ) -> Self {
        self.plot = self.plot.interval_selection(selection);
        self
    }

    /// Choose records by an aligned Boolean selector or direct vector.
    pub fn interval_selection_mask(
        mut self,
        input: impl BooleanInput,
    ) -> std::result::Result<Self, AdapterError> {
        if input.cell_shape().is_some() || input.selected_columns().is_some() {
            return Err(binding(
                "interval_selection mask",
                "expected one Boolean variable, not a cell grid",
            ));
        }
        let capture = self.capture();
        let values = capture.bind(input, 1, |input, source| {
            input.bind_boolean(source, "interval_selection mask")
        })?;
        self.aligned("interval_selection mask", values.name(), values.len())?;
        self.plot = self.plot.interval_selection_mask(values)?;
        Ok(self)
    }

    /// Restore all intervals.
    #[must_use]
    pub fn clear_interval_selection(mut self) -> Self {
        self.plot = self.plot.clear_interval_selection();
        self
    }

    /// The original rule and bound mask, if supplied.
    pub fn get_interval_selection(&self) -> Option<&crate::elements::IntervalSelection> {
        self.plot.get_interval_selection()
    }
}

impl PlotAdapter<'_, kind::Errorbar> {
    /// Choose discrete error arms independently on one coordinate axis (`AxisRef::X` or `AxisRef::Y`).
    pub fn interval_selection_on(
        mut self,
        axis: crate::coordinates::AxisRef,
        selection: impl Into<crate::elements::IntervalSelection>,
    ) -> std::result::Result<Self, AdapterError> {
        self.plot = self.plot.interval_selection_on(axis, selection)?;
        Ok(self)
    }

    /// Choose records on one coordinate axis by an aligned Boolean selector or direct vector.
    pub fn interval_selection_mask_on(
        mut self,
        axis: crate::coordinates::AxisRef,
        input: impl BooleanInput,
    ) -> std::result::Result<Self, AdapterError> {
        if input.cell_shape().is_some() || input.selected_columns().is_some() {
            return Err(binding(
                "interval_selection mask",
                "expected one Boolean variable, not a cell grid",
            ));
        }
        let capture = self.capture();
        let values = capture.bind(input, 1, |input, source| {
            input.bind_boolean(source, "interval_selection mask")
        })?;
        self.aligned("interval_selection mask", values.name(), values.len())?;
        self.plot = self.plot.interval_selection_mask_on(axis, values)?;
        Ok(self)
    }

    /// Clear any per-axis interval selection on `axis`.
    pub fn clear_interval_selection_on(
        mut self,
        axis: crate::coordinates::AxisRef,
    ) -> std::result::Result<Self, AdapterError> {
        self.plot = self.plot.clear_interval_selection_on(axis)?;
        Ok(self)
    }

    /// Read the per-axis interval selection override for `axis`, if set.
    pub fn get_interval_selection_on(
        &self,
        axis: crate::coordinates::AxisRef,
    ) -> lichtung_plot::Result<Option<&crate::elements::IntervalSelection>> {
        self.plot.get_interval_selection_on(axis)
    }
}
