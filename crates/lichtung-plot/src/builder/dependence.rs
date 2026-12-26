//! Declaration edits retain independent domains.
use super::{Plot, PlotDescription};
use crate::{
    data::{AxisValues, DataRole},
    input::PlotInput,
    kind::PartialDependence,
    plots::{DependenceDisplay, DependenceInput},
    Error, NumericValues, Result,
};
use std::sync::Arc;

impl PlotDescription {
    pub(crate) fn refresh_dependence_unit(&mut self) -> Result<()> {
        if matches!(self.input_ref(),PlotInput::PartialDependence(i) if i.centered) {
            let delta = self
                .input_unit(1)
                .map(crate::units::Unit::difference)
                .transpose()?;
            if let PlotInput::PartialDependence(input) =
                Arc::make_mut(&mut self.payload_mut().input)
            {
                input.difference = delta;
            }
        }
        Ok(())
    }
}

impl Plot<PartialDependence> {
    fn input_mut(&mut self) -> &mut DependenceInput {
        let PlotInput::PartialDependence(input) =
            Arc::make_mut(&mut self.description.payload_mut().input)
        else {
            unreachable!()
        };
        input
    }
    fn dependence(&self) -> &DependenceInput {
        let PlotInput::PartialDependence(input) = self.description.input_ref() else {
            unreachable!()
        };
        input
    }
    /// Supply an independent population curve on the declared grid.
    pub fn average(mut self, values: NumericValues) -> Result<Self> {
        self.input_mut().set_average(values)?;
        self.description
            .renew_domain(crate::data::DomainSlot::DependenceAverage);
        self.description.renew_role(DataRole::Mean);
        Ok(self)
    }
    /// Set case masses for reductions over individual rows.
    pub fn weights(mut self, values: NumericValues) -> Result<Self> {
        let input = self.input_mut();
        if input.mean.is_some()
            || input.compute == Some(false)
            || input
                .ice
                .as_ref()
                .is_none_or(|m| m.shape()[0] != values.len())
        {
            return Err(Error::Data(
                "weights require an ICE reduction and one mass per individual".into(),
            ));
        }
        input.weights = Some(values);
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }
    /// Independent observed feature values.
    #[must_use]
    pub fn rug_values(mut self, values: impl Into<AxisValues>) -> Self {
        self.input_mut().rug = Some(values.into());
        self.description
            .renew_domain(crate::data::DomainSlot::DependenceRug);
        self.description.renew_role(DataRole::RugValues);
        self
    }
    /// Compute unweighted feature quantiles in the specified probability order.
    pub fn rug_quantiles(mut self, values: impl IntoIterator<Item = f64>) -> Result<Self> {
        self.input_mut()
            .set_probabilities(values.into_iter().collect())?;
        Ok(self)
    }
    /// Choose which paths to draw.
    #[must_use]
    pub fn display_mode(mut self, mode: DependenceDisplay) -> Self {
        self.input_mut().mode = Some(mode);
        self
    }
    /// Explicitly select or prohibit reduction.
    pub fn average_from_individual(mut self, compute: bool) -> Result<Self> {
        if compute && self.dependence().mean.is_some() {
            return Err(Error::Data(
                "average_from_individual excludes supplied average".into(),
            ));
        }
        self.input_mut().compute = Some(compute);
        Ok(self)
    }
    /// Omit null responses or null weights separately at each grid coordinate.
    #[must_use]
    pub fn omit_null(mut self, omit: bool) -> Self {
        self.input_mut().omit = omit;
        self
    }
    /// Display differences from each path's own reference response.
    pub fn centered(mut self, centered: bool) -> Result<Self> {
        self.input_mut().centered = centered;
        self.description.refresh_dependence_unit()?;
        self.description.validate_measurement_declaration(1)?;
        Ok(self)
    }
    /// Select a zero-based position on the original grid.
    pub fn reference(mut self, index: usize) -> Result<Self> {
        if index >= self.dependence().grid.len() {
            return Err(Error::Data("reference outside the original grid".into()));
        }
        self.input_mut().reference = Some(index);
        Ok(self)
    }
    /// Set the individual paths' shared legend label.
    #[must_use]
    pub fn individual_name(mut self, name: impl Into<String>) -> Self {
        self.input_mut().individual_name = name.into();
        self
    }
    /// Set the average legend label.
    #[must_use]
    pub fn average_name(mut self, name: impl Into<String>) -> Self {
        self.input_mut().average_name = name.into();
        self
    }
    /// Effective path selection.
    pub fn get_display_mode(&self) -> DependenceDisplay {
        self.dependence().display()
    }
    /// Explicit averaging choice.
    pub fn get_average_from_individual(&self) -> Option<bool> {
        self.dependence().compute
    }
    /// Reference index, if explicit.
    pub fn get_reference(&self) -> Option<usize> {
        self.dependence().reference
    }
    /// Whether paths are centered.
    pub fn get_centered(&self) -> bool {
        self.dependence().centered
    }
    /// Whether nulls are omitted.
    pub fn get_omit_null(&self) -> bool {
        self.dependence().omit
    }
    /// Authored case masses.
    pub fn get_weights(&self) -> Option<&NumericValues> {
        self.dependence().weights.as_ref()
    }
    /// Optional rug probability selection.
    pub fn get_rug_quantiles(&self) -> Option<&[f64]> {
        self.dependence().probabilities.as_deref()
    }
    /// Individual legend label.
    pub fn get_individual_name(&self) -> &str {
        &self.dependence().individual_name
    }
    /// Population legend label.
    pub fn get_average_name(&self) -> &str {
        &self.dependence().average_name
    }
}
