//! Ridgeline plot overlap, normalization, and scope declarations.

use crate::spec::ViolinNormalization;
use crate::stats::DistributionScope;
use crate::{Error, Result};

/// Default vertical overlap fraction between adjacent ridgeline baselines.
pub(crate) const DEFAULT_RIDGELINE_OVERLAP: f64 = 0.5;

/// Validate that a ridgeline overlap fraction is finite and in `[0, 1)`.
pub(crate) fn validate_overlap(overlap: f64) -> Result<f64> {
    if !overlap.is_finite() || !(0.0..1.0).contains(&overlap) {
        return Err(Error::Data(
            format!("ridgeline overlap must be finite and in [0, 1), got {overlap}").into(),
        ));
    }
    Ok(overlap)
}

/// Complete ridgeline-specific configuration stored on `PlotDescriptionPayload`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RidgelineSpec {
    pub(crate) overlap: f64,
    pub(crate) normalization: ViolinNormalization,
    pub(crate) profile_scope: DistributionScope,
    pub(crate) grid_scope: Option<DistributionScope>,
    pub(crate) series_order: Option<Vec<String>>,
}

impl RidgelineSpec {
    pub(crate) fn effective_grid_scope(&self) -> &DistributionScope {
        self.grid_scope
            .as_ref()
            .unwrap_or(&DistributionScope::Panel)
    }

    /// Single-slot peak height in category-baseline units, preserving
    /// `baseline_spacing / peak_height == 1 - overlap`.
    #[must_use]
    pub(crate) fn peak_height(&self) -> f64 {
        1.0 / (1.0 - self.overlap)
    }
}

impl Default for RidgelineSpec {
    fn default() -> Self {
        Self {
            overlap: DEFAULT_RIDGELINE_OVERLAP,
            normalization: ViolinNormalization::Area,
            profile_scope: DistributionScope::Panel,
            grid_scope: None,
            series_order: None,
        }
    }
}
