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
