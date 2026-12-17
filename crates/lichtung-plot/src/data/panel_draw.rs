//! Drawing declarations for projected observations.

use std::sync::Arc;

use super::{PanelData, PanelInputs};
use crate::{layout::FacetPlotSource, NumericValues, Plot, Result};

/// An explicit input set or numeric columns addressed by their native names.
pub trait IntoPanelInputs {
    /// Resolve all aliases and lengths before the first draw.
    fn into_panel_inputs(self) -> Result<PanelInputs>;
}

impl IntoPanelInputs for PanelInputs {
    fn into_panel_inputs(self) -> Result<PanelInputs> {
        Ok(self)
    }
}

impl<I: IntoIterator<Item = NumericValues>> IntoPanelInputs for I {
    fn into_panel_inputs(self) -> Result<PanelInputs> {
        self.into_iter()
            .try_fold(PanelInputs::new(), |inputs, column| {
                crate::operation::check()?;
                inputs.numeric(column.name().to_owned(), column)
            })
    }
}

type Factory = dyn Fn(&PanelData) -> Result<Plot> + Send + Sync;

/// A reusable scientific drawing declaration for an immutable panel projection.
#[derive(Clone)]
pub struct PanelDraw {
    factory: Arc<Factory>,
}

impl PanelDraw {
    /// Capture a function without invoking it. A function is process-local:
    /// an exported file cannot reconstruct it from one of its outputs.
    pub fn function<S: FacetPlotSource>(
        f: impl Fn(&PanelData) -> Result<S> + Send + Sync + 'static,
    ) -> Self {
        Self {
            factory: Arc::new(move |panel| f(panel)?.into_facet_plot()),
        }
    }

    pub(crate) fn generate(&self, panel: &PanelData) -> Result<Plot> {
        crate::operation::checkpoint()?;
        let result = crate::operation::external(|| (self.factory)(panel)).map_err(|error| {
            let path = panel.path();
            let mut error = error.with_prefix(&format!("draw at {path:?}"));
            if let crate::Error::Data(d) | crate::Error::Render(d) = &mut error {
                if d.context().panel().is_none() {
                    *d = d
                        .clone()
                        .with_context(d.context().clone().with_panel(path.clone()));
                }
            }
            error
        })?;
        crate::operation::check()?;
        Ok(result)
    }
}

/// A reusable draw or a direct function constructing an exact plot family.
pub trait IntoPanelDraw {
    /// Capture the declaration for future member changes.
    fn into_panel_draw(self) -> PanelDraw;
}

impl IntoPanelDraw for PanelDraw {
    fn into_panel_draw(self) -> PanelDraw {
        self
    }
}

impl<F, S> IntoPanelDraw for F
where
    F: Fn(&PanelData) -> Result<S> + Send + Sync + 'static,
    S: FacetPlotSource,
{
    fn into_panel_draw(self) -> PanelDraw {
        PanelDraw::function(self)
    }
}
