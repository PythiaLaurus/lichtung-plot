//! Resolve the display domain of a standalone ruler while retaining its raw
//! vector and physical configuration for inspection and recipe capture.
use super::{Axis, AxisOptions, AxisOrigin, Observed, NAME};
use crate::{
    units::{Unit, UnitTargetDomain},
    Error, Result,
};
use std::sync::Arc;

impl Axis {
    pub(super) fn column_unit(&self) -> Option<&Unit> {
        self.get_values()?.get_numeric()?.get_unit()
    }

    pub(super) fn capture_options(&self, options: &mut AxisOptions) {
        if let Some(reference) = options.reference().or_else(|| self.column_unit()).cloned() {
            options.capture_positions(&reference);
        }
    }

    pub(super) fn measured_axis(&self) -> Result<Option<Self>> {
        let options = self.get_options();
        if options.get_result_unit().is_some() || options.patch.result_unit_clear {
            return Err(Error::Data(
                format!("{NAME}: result_unit requires a manual transform").into(),
            ));
        }
        let column = self.column_unit();
        if let (Some(declared), Some(actual)) = (options.get_unit(), column) {
            if !declared.same_representation(actual) {
                return Err(Error::Data(
                    format!("{NAME}: source unit conflicts with column unit").into(),
                ));
            }
        }
        let source = options.get_unit().or(column).or_else(|| {
            if self.data().is_some() {
                return None;
            }
            options
                .units
                .as_ref()?
                .window
                .iter()
                .flatten()
                .next()
                .or_else(|| options.fixed_target())
        });
        let Some(source) = source else {
            if options.get_target_unit().is_some() || options.has_physical_window() {
                return Err(Error::Data(
                    format!("{NAME}: missing measurement unit").into(),
                ));
            }
            return Ok(None);
        };
        let observed = match self.data().map(|d| &d.observed) {
            Some(Observed::Numeric(bounds)) => Some(*bounds),
            None if !options.has_temporal_fields() => None,
            _ => {
                return Err(Error::Data(
                    format!("{NAME}: units require numeric data").into(),
                ))
            }
        };
        let mut measured = self.clone();
        let prepared = Arc::make_mut(&mut measured.options);
        prepared.capture_positions(options.reference().unwrap_or(source));
        let target = if let Some(policy) = options.get_target_unit() {
            let mut domain = observed.unwrap_or_default();
            if policy.target_domain().is_some()
                && (observed.is_none() || policy.target_domain() == Some(UnitTargetDomain::Visible))
            {
                if let Some([(a, Some(lo)), (b, Some(hi))]) = prepared.get_physical_limits() {
                    domain = (
                        lo.converter_to(source)?.convert(a)?,
                        hi.converter_to(source)?.convert(b)?,
                    );
                }
            }
            if let (Some(target), Some(relation)) = (policy.fixed_unit(), options.get_equivalency())
            {
                source.converter_to_with(target, relation)?;
                target.clone()
            } else {
                policy.resolve(source, domain)?
            }
        } else {
            source.clone()
        };
        prepared.convert_positions(&target)?;
        if let (Some((a, b)), AxisOrigin::Data(data)) = (observed, &mut measured.origin) {
            let converter = source.converter_in(&target, options.get_equivalency())?;
            Arc::make_mut(data).observed = Observed::Numeric(converter.convert_interval((a, b))?);
        }
        Ok(Some(measured))
    }
}
