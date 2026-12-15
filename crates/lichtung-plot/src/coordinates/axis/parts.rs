//! Visibility belongs to this independent presentation, never to a Plot edit.
use super::{Axis, AxisSource, Error, Result, NAME};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independently selectable parts of one ruler"
)]
pub(crate) struct Parts {
    pub(crate) labels: bool,
    pub(crate) ticks: bool,
    pub(crate) spine: bool,
    pub(crate) title: bool,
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

/// A standalone Canvas band for one level of a captured independent axis.
/// The source's overall visibility applies. The band has its own label switch
/// and never includes the axis title or spine.
#[derive(Debug, Clone, PartialEq)]
pub struct Ticks {
    axis: Axis,
    minor: bool,
    labels: bool,
}

impl Ticks {
    /// Major marks with their labels by default.
    #[must_use]
    pub fn major(axis: &Axis) -> Self {
        Self {
            axis: axis.clone(),
            minor: false,
            labels: true,
        }
    }

    /// Minor marks only by default. Placement requires a numeric axis with
    /// configured [crate::coordinates::MinorTicks].
    #[must_use]
    pub fn minor(axis: &Axis) -> Self {
        Self {
            axis: axis.clone(),
            minor: true,
            labels: false,
        }
    }

    /// Enable or disable this band's labels and their associated explanation.
    #[must_use]
    pub const fn show_labels(mut self, show: bool) -> Self {
        self.labels = show;
        self
    }

    /// The original declaration, before applying this band's visibility.
    pub const fn get_axis(&self) -> &Axis {
        &self.axis
    }

    /// Whether this band selects minor rather than major ticks.
    pub const fn is_minor(&self) -> bool {
        self.minor
    }

    /// Whether this band requests labels.
    pub const fn labels_visible(&self) -> bool {
        self.labels
    }

    pub(crate) fn admit(mut self) -> Result<AxisSource> {
        self.axis.parts = Parts {
            labels: self.labels,
            ticks: true,
            spine: false,
            title: false,
        };
        let mut source = self.axis.admit()?;
        match &mut source.kind {
            super::AxisSourceKind::Borrowed { major_only, .. } => {
                if self.minor {
                    source.minor_only = true;
                } else {
                    *major_only = true;
                }
            }
            super::AxisSourceKind::Standalone(standalone) => {
                let is_categorical = standalone
                    .data
                    .as_deref()
                    .is_some_and(|data| matches!(data.observed, super::Observed::Categories(_)));
                if self.minor {
                    if standalone.temporal.is_some()
                        || is_categorical
                        || !standalone.spec.minor_ticks.is_enabled()
                    {
                        return Err(Error::Data(
                            format!(
                                "{NAME}: Ticks::minor requires enabled minor ticks on a numeric axis"
                            )
                            .into(),
                        ));
                    }
                    source.minor_only = true;
                    standalone.spec.minor_ticks.show_labels = self.labels;
                } else {
                    standalone.spec.minor_ticks = crate::coordinates::MinorTicks::none();
                }
            }
        }
        Ok(source)
    }
}

/// Gridlines derived from one captured independent or panel-borrowed [`Axis`].
///
/// Attached to a Cartesian [`crate::Plot`] via [`crate::Plot::component`],
/// gridlines draw inside the target data area above the panel background and
/// below data marks using the target's `AxisTheme.grid` stroke, without
/// consuming an outside axis slot or invoking tick formatters.
#[derive(Debug, Clone, PartialEq)]
pub struct GridLines {
    axis: Axis,
    minor: bool,
}

impl GridLines {
    /// Major gridlines from `axis`. Replaces default major gridlines in the
    /// matching direction without affecting the perpendicular axis.
    #[must_use]
    pub fn major(axis: &Axis) -> Self {
        Self {
            axis: axis.clone(),
            minor: false,
        }
    }

    /// Minor gridlines from `axis`. Requires a continuous numeric axis with
    /// enabled [`crate::coordinates::MinorTicks`].
    #[must_use]
    pub fn minor(axis: &Axis) -> Self {
        Self {
            axis: axis.clone(),
            minor: true,
        }
    }

    /// Borrow the original captured [`Axis`] declaration.
    #[must_use]
    pub const fn get_axis(&self) -> &Axis {
        &self.axis
    }

    /// Whether this component selects minor rather than major gridlines.
    #[must_use]
    pub const fn is_minor(&self) -> bool {
        self.minor
    }

    pub(crate) fn admit(mut self) -> Result<AxisSource> {
        self.axis.parts = Parts {
            labels: false,
            ticks: false,
            spine: false,
            title: false,
        };
        let mut source = self.axis.admit()?;
        match &mut source.kind {
            super::AxisSourceKind::Borrowed { major_only, .. } => {
                if self.minor {
                    source.minor_only = true;
                } else {
                    *major_only = true;
                }
            }
            super::AxisSourceKind::Standalone(standalone) => {
                if standalone.temporal.is_some() {
                    return Err(Error::Data(
                        "GridLines: temporal axes are not yet supported".into(),
                    ));
                }
                let is_categorical = standalone
                    .data
                    .as_deref()
                    .is_some_and(|data| matches!(data.observed, super::Observed::Categories(_)));
                if is_categorical {
                    return Err(Error::Data(
                        "GridLines: categorical axes are not yet supported".into(),
                    ));
                }
                if self.minor {
                    if !standalone.spec.minor_ticks.is_enabled() {
                        return Err(Error::Data(
                            "GridLines::minor requires enabled minor ticks on a numeric axis"
                                .into(),
                        ));
                    }
                    source.minor_only = true;
                    standalone.spec.minor_ticks.show_labels = false;
                } else {
                    standalone.spec.minor_ticks = crate::coordinates::MinorTicks::none();
                }
            }
        }
        Ok(source)
    }
}
