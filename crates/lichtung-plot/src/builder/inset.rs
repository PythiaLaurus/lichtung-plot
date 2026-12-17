//! Native inset attachment options.

use crate::{coordinates::AxisWindow2D, elements::ViewTarget, layout::FacetCell};

/// Options for attaching one native inset child with [`Plot::inset_with`](crate::Plot::inset_with).
///
/// The default value leaves ordinary insets unchanged: no parent source frame
/// and no connectors are painted. An explicit source window marks that region
/// of the parent plot in parent data coordinates; connectors independently
/// join the frame corners to the inset frame. When connectors are enabled
/// without an explicit window, the parent frame is inferred from the child's
/// same-operation actual window only when both axes clearly correspond.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InsetOptions {
    pub(crate) source_window: Option<AxisWindow2D>,
    pub(crate) connectors: bool,
    pub(crate) target: Option<ViewTarget>,
}

impl InsetOptions {
    /// Attach this inset to one actual facet by its original key.
    #[must_use]
    pub fn facet(self, cell: impl Into<FacetCell>) -> Self {
        self.target(ViewTarget::facet(cell))
    }

    /// Select occupied parent areas. A broadcast keeps one declaration slot.
    #[must_use]
    pub fn target(mut self, target: ViewTarget) -> Self {
        self.target = Some(target);
        self
    }

    /// The explicit parent selection, if supplied.
    #[must_use]
    pub const fn get_target(&self) -> Option<&ViewTarget> {
        self.target.as_ref()
    }

    /// Mark this explicit parent-data region and associate it with the inset.
    ///
    /// This only controls the parent-side frame and optional connectors. It
    /// never replaces the child's own axes or windows and never expands the
    /// parent's domain.
    #[must_use]
    pub fn source_window(mut self, window: AxisWindow2D) -> Self {
        self.source_window = Some(window);
        self
    }

    /// Draw the corner connectors between the source frame and the inset.
    #[must_use]
    pub const fn connectors(mut self, visible: bool) -> Self {
        self.connectors = visible;
        self
    }

    /// Borrow the explicit parent-data source window, if declared.
    #[must_use]
    pub const fn get_source_window(&self) -> Option<&AxisWindow2D> {
        self.source_window.as_ref()
    }

    /// Whether source-frame corner connectors are requested.
    #[must_use]
    pub const fn get_connectors(&self) -> bool {
        self.connectors
    }
}

impl super::PlotDescription {
    pub(crate) fn has_scientific_children(&self) -> bool {
        !self.insets_spec().is_empty()
            || self.payload.matrix_regions.is_some()
            || self.payload.has_mounted_strips()
    }

    /// Push child occurrences in reverse display/declaration order for stack
    /// traversals that run before the scientific registry is available.
    pub(crate) fn visit_insets_rev<'a>(
        &'a self,
        mut visit: impl FnMut(
            Option<&FacetCell>,
            usize,
            &'a crate::data::InstanceId,
            &'a Self,
        ) -> crate::Result<()>,
    ) -> crate::Result<()> {
        if self.insets_spec().is_empty() {
            return Ok(());
        }
        let mut children = |cell: Option<&FacetCell>| {
            for (slot, inset) in self.insets_spec().iter().enumerate().rev() {
                crate::operation::check()?;
                if let Some(child) = inset.child_at(cell) {
                    visit(cell, slot, &inset.identity, child)?;
                }
            }
            Ok(())
        };
        if self.has_facets() {
            for path in self
                .select_panels(&crate::layout::PanelSelection::new())?
                .iter()
                .rev()
            {
                let [crate::layout::PanelStep::Facet(cell)] = path.steps() else {
                    unreachable!("local facet path")
                };
                children(Some(cell))?;
            }
            Ok(())
        } else {
            children(None)
        }
    }
}
