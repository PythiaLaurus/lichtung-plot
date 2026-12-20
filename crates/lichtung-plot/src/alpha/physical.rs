//! Convert the explanatory operands of an already materialized mapping.
//! Selection, coefficients, callback evaluation and membership remain fixed.
use super::{AlphaMapping, AlphaMembers, AlphaValues};
use crate::{numeric::set::guide_presentation, units::Unit, Error, Result};
use std::sync::Arc;

impl AlphaMapping {
    fn convert_coordinates(
        &mut self,
        from: &Unit,
        target: &Unit,
        relation: Option<crate::units::Equivalency>,
    ) -> Result<()> {
        if from.same_representation(target) {
            return Ok(());
        }
        let converter = from.converter_in(target, relation)?;
        let convert = |value: &mut f64| -> Result<()> {
            *value = converter.convert(*value)?;
            Ok(())
        };
        match self {
            Self::Linear { domain, range } | Self::Log10 { domain, range } => {
                domain.iter_mut().try_for_each(convert)?;
                if converter.is_decreasing() {
                    domain.reverse();
                    range.reverse();
                }
                if domain[0] >= domain[1] {
                    return Err(Error::Data(
                        "alpha domain collapsed during conversion".into(),
                    ));
                }
                // This is a prepared guide. A logarithmic input mapping can
                // legitimately have zero or negative labels in dBm.
                return Ok(());
            }
            Self::Continuous { domain, evaluated } => {
                domain.iter_mut().try_for_each(convert)?;
                for (value, _) in evaluated.iter_mut() {
                    crate::operation::check()?;
                    convert(value)?;
                }
                if converter.is_decreasing() {
                    domain.reverse();
                    evaluated.reverse();
                }
                // Preserve the actual sampled coordinates, including cases where
                // re-generating representatives in the target would round differently.
                if domain[0] >= domain[1] || evaluated.windows(2).any(|pair| pair[0].0 >= pair[1].0)
                {
                    return Err(Error::Data(
                        "alpha coordinates collapsed during conversion".into(),
                    ));
                }
                return Ok(());
            }
            Self::Threshold { boundaries, .. } => {
                if converter.is_decreasing() {
                    return Err(Error::Data("a decreasing relation reverses threshold equality; declare alpha thresholds in the target unit".into()));
                }
                boundaries.iter_mut().try_for_each(convert)?;
            }
            Self::Undeclared | Self::Categorical(_) => {
                return Err(Error::Data("alpha requires a numeric mapping".into()));
            }
        }
        self.validate_declaration()
    }
}

impl AlphaValues {
    /// Reference of the authored domain, thresholds and sampled coordinates.
    /// A style can have a different reference from the receiving observations.
    pub fn get_reference_unit(&self) -> Option<&Unit> {
        if !self.has_numeric_guide() {
            return None;
        }
        self.declaration.reference.as_ref().or_else(|| {
            self.get_numeric_source()
                .and_then(crate::NumericValues::get_unit)
        })
    }

    /// Materialization ran in the mapping's own reference. Keep the receiving
    /// column verbatim; a later conversion starts with these original samples.
    pub(crate) fn retain_measurements(&mut self, original: crate::NumericValues) {
        let (AlphaMembers::Numeric(values) | AlphaMembers::Threshold(values, _)) =
            &mut Arc::make_mut(&mut self.data).members
        else {
            unreachable!("materialized numeric mapping");
        };
        Arc::make_mut(&mut self.declaration).reference = values.get_unit().cloned();
        *values = original;
    }

    pub(super) fn convert_measurement(
        &mut self,
        target: &Unit,
        relation: Option<crate::units::Equivalency>,
    ) -> Result<()> {
        let data = Arc::make_mut(&mut self.data);
        let (AlphaMembers::Numeric(values) | AlphaMembers::Threshold(values, _)) =
            &mut data.members
        else {
            return Err(Error::Data("alpha requires a numeric mapping".into()));
        };
        let source = values
            .get_unit()
            .ok_or_else(|| Error::Data("alpha source unit is missing".into()))?;
        let decl = Arc::make_mut(&mut self.declaration);
        let reference = decl.reference.take();
        let source = reference.as_ref().unwrap_or(source);
        decl.mapping.convert_coordinates(source, target, relation)?;
        decl.labels = if let AlphaMapping::Threshold { boundaries, .. } = &decl.mapping {
            super::threshold_labels(&guide_presentation(boundaries, None)?.labels)?
        } else {
            let converter = source.converter_in(target, relation)?;
            if converter.is_decreasing() {
                decl.examples.reverse();
            }
            let mut samples = Vec::new();
            for (value, _) in &mut decl.examples {
                *value = converter.convert(*value)?;
                samples.push(*value);
            }
            guide_presentation(&samples, None)?.labels
        };
        *values =
            values.convert_in(values.get_unit().expect("measured alpha"), target, relation)?;
        Ok(())
    }
}
