//! Capture weight columns using the declared scientific interpretation.
use super::PlotAdapter;
use crate::{
    binding::NumericInput,
    data::IntegerValues,
    error::{binding, BindingResult},
    kind,
    stats::{FitWeights, WeightKind},
    NumericValues, PanelIdInput,
};
type Source<'a> = Option<&'a dyn crate::binding::ArraySource>;

/// A weight selector, direct vector, or native numeric or exact integer column.
pub trait WeightInput: crate::input::sealed::Sealed + Sized {
    #[doc(hidden)]
    fn case(self, source: Source<'_>) -> BindingResult<NumericValues>;
    #[doc(hidden)]
    fn frequency(self, source: Source<'_>) -> BindingResult<IntegerValues> {
        self.bind_integer(source, "weights")
    }
    #[doc(hidden)]
    fn bind_integer(self, source: Source<'_>, role: &'static str) -> BindingResult<IntegerValues>;
}

impl<T: NumericInput + PanelIdInput> WeightInput for T {
    fn case(self, source: Source<'_>) -> BindingResult<NumericValues> {
        self.bind_numeric(source, "weights")
    }
    fn bind_integer(self, source: Source<'_>, role: &'static str) -> BindingResult<IntegerValues> {
        if let Some(i) = self.source_index() {
            let source = crate::source::lookup(source, i, role)?;
            let name = crate::source::identity(Some(source), i, role)?;
            return Ok(IntegerValues::nullable(
                name,
                source.integer_column(i, role)?,
            )?);
        }
        self.direct_id(role)
    }
}

impl crate::input::sealed::Sealed for IntegerValues {
    fn native_slots(&self) -> bool {
        true
    }
}
impl WeightInput for IntegerValues {
    fn case(self, _: Source<'_>) -> BindingResult<NumericValues> {
        Err(binding("weights", "case weights require NumericValues"))
    }
    fn bind_integer(self, _: Source<'_>, _: &'static str) -> BindingResult<IntegerValues> {
        Ok(self)
    }
}
impl WeightInput for NumericValues {
    fn case(self, _: Source<'_>) -> BindingResult<NumericValues> {
        Ok(self)
    }
    fn bind_integer(self, _: Source<'_>, role: &'static str) -> BindingResult<IntegerValues> {
        let message = if role == "weights" {
            "frequency weights require IntegerValues"
        } else {
            "exact integer input requires IntegerValues"
        };
        Err(binding(role, message))
    }
}

macro_rules! forward {
    ($kind:ident) => {
        impl PlotAdapter<'_, kind::$kind> {
            /// Bind relative mass or exact integer repetition counts.
            pub fn weights(
                mut self,
                values: impl WeightInput,
                kind: WeightKind,
            ) -> BindingResult<Self> {
                let weights = match kind {
                    WeightKind::Frequency => FitWeights::Frequency(self.capture().bind(
                        values,
                        1,
                        WeightInput::frequency,
                    )?),
                    WeightKind::Case => {
                        FitWeights::Numeric(self.capture().bind(values, 1, WeightInput::case)?)
                    }
                    _ => return Err(binding("weights", "bar weights must be case or frequency")),
                };
                self.plot = self.plot.weights(weights, kind)?;
                Ok(self)
            }
            /// Remove weights, restoring ordinary sample reduction.
            pub fn clear_weights(mut self) -> BindingResult<Self> {
                self.plot = self.plot.clear_weights()?;
                Ok(self)
            }
            /// Borrow the original bound weight column.
            pub fn get_weights(&self) -> Option<&FitWeights> {
                self.plot.get_weights()
            }
            /// Interpretation of the original weights, if supplied.
            pub fn get_weight_kind(&self) -> Option<WeightKind> {
                self.plot.get_weight_kind()
            }
        }
    };
}
forward!(Bar);
forward!(HorizontalBar);
forward!(SummaryLine);
forward!(Dotplot);

macro_rules! distribution {
    ($kind:ident) => {
        impl PlotAdapter<'_, kind::$kind> {
            /// Capture row-aligned nonnegative mass weights.
            pub fn weights(mut self, values: impl NumericInput) -> BindingResult<Self> {
                let weights = self
                    .capture()
                    .bind(values, 1, |v, s| v.bind_numeric(s, "weights"))?;
                self.plot = self.plot.weights(weights)?;
                Ok(self)
            }
            /// Restore equal mass for all observations.
            #[must_use]
            pub fn clear_weights(mut self) -> Self {
                self.plot = self.plot.clear_weights();
                self
            }
            /// Borrow the actual bound mass column.
            #[must_use]
            pub fn get_weights(&self) -> Option<&NumericValues> {
                self.plot.get_weights()
            }
        }
    };
}
distribution!(Density);
distribution!(Histogram);
distribution!(Ecdf);
