//! Process-local histogram bin width and edge selectors.
use std::sync::Arc;

use super::summary::{call, SampleFn};
use super::SampleView;
use crate::{Error, Result};

/// A process-local selector of a positive bin width for a scope's observations.
#[derive(Clone)]
pub struct HistogramWidthFunction(Arc<SampleFn<f64>>);

impl std::fmt::Debug for HistogramWidthFunction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HistogramWidthFunction")
            .finish_non_exhaustive()
    }
}

impl PartialEq for HistogramWidthFunction {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for HistogramWidthFunction {}
impl std::hash::Hash for HistogramWidthFunction {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0), state);
    }
}

impl HistogramWidthFunction {
    pub(crate) fn new<F>(function: F) -> Self
    where
        F: Fn(&SampleView<'_>) -> Result<f64> + Send + Sync + std::panic::RefUnwindSafe + 'static,
    {
        Self(Arc::new(function))
    }

    pub(crate) fn apply(&self, view: &SampleView<'_>) -> Result<f64> {
        let width = call(self.0.as_ref(), view)?;
        if width.is_finite() && width > 0. {
            Ok(width)
        } else {
            Err(Error::Data(
                format!(
                    "histogram bin width function must return a positive and finite width; got {width}"
                )
                .into(),
            ))
        }
    }
}

/// A process-local selector of original-unit bin edges for a scope's observations.
#[derive(Clone)]
pub struct HistogramEdgesFunction(Arc<SampleFn<Vec<f64>>>);

impl std::fmt::Debug for HistogramEdgesFunction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HistogramEdgesFunction")
            .finish_non_exhaustive()
    }
}

impl PartialEq for HistogramEdgesFunction {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for HistogramEdgesFunction {}
impl std::hash::Hash for HistogramEdgesFunction {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0), state);
    }
}

impl HistogramEdgesFunction {
    pub(crate) fn new<F>(function: F) -> Self
    where
        F: Fn(&SampleView<'_>) -> Result<Vec<f64>>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    {
        Self(Arc::new(function))
    }

    pub(crate) fn apply(&self, view: &SampleView<'_>) -> Result<Vec<f64>> {
        let edges = call(self.0.as_ref(), view)?;
        crate::spec::validate_histogram_edges(&edges)?;
        Ok(edges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::{SampleRows, SampleView};

    fn empty_view(rows: &SampleRows) -> SampleView<'_> {
        SampleView {
            values: &[],
            rows,
            estimate: None,
            category: None,
            position: None,
            dimensions: &[],
            series: None,
            unit: None,
        }
    }

    #[test]
    fn width_function_requires_positive_finite_values() -> Result<()> {
        let rows = SampleRows {
            weights: None,
            slots: Vec::new(),
            ids: None,
            units: None,
        };
        let view = empty_view(&rows);
        assert_eq!(
            HistogramWidthFunction::new(|_| Ok(2.5))
                .apply(&view)?
                .to_bits(),
            2.5_f64.to_bits()
        );
        for invalid in [0., -1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let function = HistogramWidthFunction::new(move |_| Ok(invalid));
            let Err(Error::Data(message)) = function.apply(&view) else {
                panic!("invalid width {invalid} was accepted");
            };
            assert!(message.to_string().contains("positive and finite width"));
        }
        Ok(())
    }

    #[test]
    fn edge_function_requires_finite_strictly_increasing_edges() -> Result<()> {
        let rows = SampleRows {
            weights: None,
            slots: Vec::new(),
            ids: None,
            units: None,
        };
        let view = empty_view(&rows);
        let valid = HistogramEdgesFunction::new(|_| Ok(vec![-1., 0., 2.]));
        assert_eq!(valid.apply(&view)?, vec![-1., 0., 2.]);
        let invalid_cases: [Vec<f64>; 6] = [
            vec![],
            vec![0.],
            vec![0., 0.],
            vec![0., 2., 1.],
            vec![0., f64::NAN],
            vec![f64::INFINITY, 1.],
        ];
        for invalid in invalid_cases {
            let function = HistogramEdgesFunction::new(move |_| Ok(invalid.clone()));
            assert!(matches!(function.apply(&view), Err(Error::Data(_))));
        }
        Ok(())
    }
}
