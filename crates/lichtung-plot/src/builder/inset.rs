//! Native inset attachment options.

use crate::coordinates::AxisWindow2D;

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
}

impl InsetOptions {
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
