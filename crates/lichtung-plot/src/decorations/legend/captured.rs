//! Detached final legend descriptors retained by frozen native outputs.

use std::collections::HashMap;
use std::sync::Arc;

use super::discrete::PreparedGuide;
use super::GuidePlacement;
use crate::layout::PanelPath;
use crate::{Error, Result};

/// One final effective legend copied without formatter or build callbacks.
#[derive(Clone)]
pub(crate) struct FrozenLegend {
    pub(crate) descriptor: Arc<PreparedGuide>,
    pub(crate) placement: GuidePlacement,
}

impl FrozenLegend {
    /// Copy one live accepted descriptor into a callback-free frozen legend.
    pub(crate) fn from_live(
        descriptor: &Arc<PreparedGuide>,
        placement: GuidePlacement,
    ) -> Result<Self> {
        let placement = match placement {
            GuidePlacement::Outside { horizontal } => GuidePlacement::Outside { horizontal },
            GuidePlacement::Inside => GuidePlacement::Outside { horizontal: false },
        };
        Ok(Self {
            descriptor: descriptor.detached()?,
            placement,
        })
    }
}

/// Callback-free final legends indexed by chain-head native Output identity.
pub(crate) struct CapturedLegends {
    shared: Option<FrozenLegend>,
    panels: HashMap<PanelPath, FrozenLegend>,
}

// Captured legends are immutable and retain no callable user state.
impl std::panic::UnwindSafe for CapturedLegends {}
impl std::panic::RefUnwindSafe for CapturedLegends {}

impl CapturedLegends {
    pub(crate) fn new(
        shared: Option<FrozenLegend>,
        panels: Vec<(PanelPath, FrozenLegend)>,
    ) -> Result<Self> {
        let mut map = HashMap::new();
        map.try_reserve(panels.len()).map_err(|error| {
            Error::Render(format!("captured legend reservation: {error}").into())
        })?;
        for (path, legend) in panels {
            crate::operation::checkpoint()?;
            if map.insert(path.clone(), legend).is_some() {
                return Err(Error::Render(
                    format!("duplicate captured PerPlot legend at {path:?}").into(),
                ));
            }
        }
        Ok(Self {
            shared,
            panels: map,
        })
    }

    pub(crate) fn shared(&self) -> Option<&FrozenLegend> {
        self.shared.as_ref()
    }

    /// Resolve an actual canonical PerPlot owner or retained Marginal subregion.
    pub(crate) fn panel(&self, canonical: &PanelPath) -> Result<Option<&FrozenLegend>> {
        crate::operation::check()?;
        Ok(self.panels.get(canonical))
    }
}
