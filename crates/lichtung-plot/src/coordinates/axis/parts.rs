//! Visibility belongs to this independent presentation, never to a Plot edit.
use super::Axis;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independently selectable parts of one ruler"
)]
pub(crate) struct Parts {
    pub(crate) labels: bool,
    pub(crate) ticks: bool,
    pub(crate) spine: bool,
    pub(super) title: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            labels: true,
            ticks: true,
            spine: true,
            title: true,
        }
    }
}

impl Axis {
    /// Show or hide tick labels, including their explanations and context.
    /// Minor labels still require an enabled minor label policy.
    #[must_use]
    pub const fn show_labels(mut self, show: bool) -> Self {
        self.parts.labels = show;
        self
    }

    /// Whether tick labels are requested, before whole-axis visibility.
    pub const fn labels_visible(&self) -> bool {
        self.parts.labels
    }

    /// Show or hide tick strokes independently of their labels.
    #[must_use]
    pub const fn show_ticks(mut self, show: bool) -> Self {
        self.parts.ticks = show;
        self
    }

    /// Whether tick strokes are requested, before whole-axis visibility.
    pub const fn ticks_visible(&self) -> bool {
        self.parts.ticks
    }

    /// Show or hide the spine and its break marks.
    #[must_use]
    pub const fn show_spine(mut self, show: bool) -> Self {
        self.parts.spine = show;
        self
    }

    /// Whether the spine is requested, before whole-axis visibility.
    pub const fn spine_visible(&self) -> bool {
        self.parts.spine
    }

    /// Show or hide the title without replacing its authored text.
    #[must_use]
    pub const fn show_title(mut self, show: bool) -> Self {
        self.parts.title = show;
        self
    }

    /// Whether the title is requested, before whole-axis visibility.
    pub const fn title_visible(&self) -> bool {
        self.parts.title
    }
}
