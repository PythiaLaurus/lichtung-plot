//! A single ruler has its own domain and no observation source.
use super::time::{PreparedTemporalAxis, TemporalExactTick};
use super::{AxisOptions, AxisSide, AxisValue, AxisWindow};
use crate::layout::{AuthoredAxisSpec, DisplayTick};
use crate::{Error, Result, Text};

/// Explicit major positions in increasing data order, with verbatim labels.
#[derive(Debug, Clone, PartialEq)]
pub struct MajorTicks(ExactTicks);

#[derive(Debug, Clone, PartialEq)]
enum ExactTicks {
    Numeric(Vec<DisplayTick>),
    Temporal(Vec<TemporalExactTick>),
}

impl MajorTicks {
    /// Accept [`super::AxisTick`] or `(position, Text)` with numeric or temporal positions.
    pub fn exact<P: Into<AxisValue>>(
        ticks: impl IntoIterator<Item = impl Into<(P, Text)>>,
    ) -> Self {
        let ticks: Vec<_> = ticks
            .into_iter()
            .map(Into::into)
            .map(|(position, label)| DisplayTick::new(position.into(), label))
            .collect();
        // Keep mixed kinds intact for indexed validation at admission.
        if ticks.iter().all(|t| t.position.as_numeric().is_some()) {
            Self(ExactTicks::Numeric(
                ticks
                    .into_iter()
                    .map(|t| DisplayTick::new(t.position.as_numeric().expect("numeric"), t.label))
                    .collect(),
            ))
        } else {
            Self(ExactTicks::Temporal(ticks))
        }
    }

    pub(crate) fn apply_to(self, spec: &mut AuthoredAxisSpec) {
        (spec.exact_ticks, spec.temporal_exact_ticks) = match self.0 {
            ExactTicks::Numeric(ticks) => (Some(ticks), None),
            ExactTicks::Temporal(ticks) => (None, Some(ticks)),
        };
    }
}

/// A numeric or temporal axis for an independent Canvas slot.
/// Supply a validated [`AxisWindow`] or a pair of endpoints of the same type.
///
/// ```
/// use lichtung_plot::{Canvas, coordinates::{Axis, AxisOptions, AxisTick, MajorTicks}};
/// let ruler = Axis::bottom((0., 10.))?
///     .major(MajorTicks::exact([AxisTick::new(0., "zero"), AxisTick::new(2., "two"),
///                               AxisTick::new(10., "ten")]))
///     .options(AxisOptions::new().label("Time (s)"));
/// let output = Canvas::grid(1, 1)?.panel(0, 0, ruler)?.render()?;
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    side: AxisSide,
    options: AxisOptions,
}

impl Axis {
    fn new(side: AxisSide, window: impl TryInto<AxisWindow, Error: Into<Error>>) -> Result<Self> {
        let window = window.try_into().map_err(Into::into)?;
        Ok(Self {
            side,
            options: AxisOptions::new().axis_limits(window.lower, window.upper)?,
        })
    }

    /// Horizontal axis with labels below the spine.
    pub fn bottom(window: impl TryInto<AxisWindow, Error: Into<Error>>) -> Result<Self> {
        Self::new(AxisSide::Bottom, window)
    }
    /// Horizontal axis with labels above the spine.
    pub fn top(window: impl TryInto<AxisWindow, Error: Into<Error>>) -> Result<Self> {
        Self::new(AxisSide::Top, window)
    }
    /// Vertical axis with labels to the left.
    pub fn left(window: impl TryInto<AxisWindow, Error: Into<Error>>) -> Result<Self> {
        Self::new(AxisSide::Left, window)
    }
    /// Vertical axis with labels to the right.
    pub fn right(window: impl TryInto<AxisWindow, Error: Into<Error>>) -> Result<Self> {
        Self::new(AxisSide::Right, window)
    }

    /// Set the major labels. Direction changes only the projection, not their indices.
    #[must_use]
    pub fn major(mut self, ticks: MajorTicks) -> Self {
        self.options = match ticks.0 {
            ExactTicks::Temporal(ticks) => self.options.temporal_ticks(ticks),
            ExactTicks::Numeric(ticks) if ticks.iter().all(|t| t.label.literal_tick()) => {
                self.options.ticks(
                    ticks
                        .into_iter()
                        .map(|t| super::AxisTick::new(t.position, t.label.as_str()))
                        .collect(),
                )
            }
            ExactTicks::Numeric(ticks) => {
                let mut options = self.options.clear_ticks();
                options.patch.exact_ticks_clear = false;
                options.inherited_ticks = Some(ticks);
                options
            }
        };
        self
    }

    /// Replace presentation options. The window and explicit ticks survive
    /// unless explicitly replaced or cleared. Canvas validates the combined declaration.
    #[must_use]
    pub fn options(mut self, mut options: AxisOptions) -> Self {
        if options.window.is_none()
            && !options.patch.window_auto
            && options.temporal_window.is_none()
        {
            options.window = self.options.window;
            options.temporal_window = self.options.temporal_window;
        }
        if options.exact_ticks.is_none()
            && !options.has_display_ticks()
            && !options.patch.exact_ticks_clear
        {
            options.exact_ticks = self.options.exact_ticks;
            options.inherited_ticks = self.options.inherited_ticks;
            options.temporal_exact_ticks = self.options.temporal_exact_ticks;
        }
        self.options = options;
        self
    }

    /// Physical side of this ruler.
    pub const fn side(&self) -> AxisSide {
        self.side
    }

    /// Read the declaration, before tick generation or text fitting.
    pub const fn get_options(&self) -> &AxisOptions {
        &self.options
    }

    /// Read exact positions and original labels before projection or formatting.
    pub fn get_major(&self) -> Option<Vec<(AxisValue, Text)>> {
        let options = &self.options;
        if let Some(ticks) = &options.temporal_exact_ticks {
            return Some(
                ticks
                    .iter()
                    .map(|t| (t.position.clone(), t.label.clone()))
                    .collect(),
            );
        }
        if let Some(ticks) = &options.inherited_ticks {
            return Some(
                ticks
                    .iter()
                    .map(|t| (t.position.into(), t.label.clone()))
                    .collect(),
            );
        }
        options.exact_ticks.as_ref().map(|ticks| {
            ticks
                .iter()
                .map(|t| (t.position.into(), Text::new(t.label.clone())))
                .collect()
        })
    }

    pub(crate) fn admit(self) -> Result<AxisSource> {
        const NAME: &str = "independent Canvas axis";
        let mut spec = AuthoredAxisSpec::default();
        let mut title = None;
        let mut visible = true;
        self.options
            .apply_to_authored(&mut spec, &mut title, &mut visible);
        spec.validate(NAME)?;
        let temporal = if let Some(window) = &spec.temporal_window {
            let unsupported = |field: &str| {
                Error::Data(
                    format!(
                        "{NAME}: {field} is not supported on a {} window",
                        window.kind().label()
                    )
                    .into(),
                )
            };
            // Disabling minor positions preserves a separately configured formatter.
            let minor = &self.options.minor_ticks;
            if minor.is_enabled() || minor.labels_visible() {
                return Err(unsupported("minor_ticks"));
            }
            if minor.get_format().is_some() {
                return Err(unsupported("minor_format"));
            }
            if self.options.result_unit.is_some() {
                return Err(unsupported("result_unit"));
            }
            if self.options.has_numeric_only_fields() {
                return Err(Error::Data(format!(
                    "{NAME}: numeric ticks, formats, scales or breaks cannot be applied to a {} window",
                    window.kind().label()
                ).into()));
            }
            if let Some(policy) = &spec.time_generation {
                policy.validate_for(window.kind(), NAME)?;
            }
            Some(window.prepare()?)
        } else {
            if spec.window.is_none() {
                return Err(Error::Data(
                    format!("{NAME} requires an explicit window").into(),
                ));
            }
            if self.options.has_temporal_fields() {
                return Err(Error::Data(
                    format!("{NAME}: temporal ticks require a temporal window").into(),
                ));
            }
            Self::validate_numeric(&mut spec)?;
            None
        };
        if let Some(label) = &title {
            label.validate_content("independent axis title")?;
        }
        Ok(AxisSource {
            side: self.side,
            spec,
            temporal,
            title,
            visible,
        })
    }

    fn validate_numeric(spec: &mut AuthoredAxisSpec) -> Result<()> {
        spec.breaks = super::scale::normalize_breaks(&spec.breaks, "independent Canvas axis")?;
        let window = spec.window.expect("numeric window").pair();
        // Validate break coverage before replacement, without executing a
        // user transform outside the root operation.
        let scale = if spec.scale.is_function() {
            &super::AxisScale::Linear
        } else {
            spec.scale
                .validate_range(window, "independent Canvas axis")?;
            &spec.scale
        };
        super::scale::PiecewiseBreakMap::build(window, scale, &spec.breaks)?;
        if let Some(ticks) = &spec.exact_ticks {
            for (index, tick) in ticks.iter().enumerate() {
                let next = spec.breaks.partition_point(|b| b.upper() <= tick.position);
                if spec
                    .breaks
                    .get(next)
                    .is_some_and(|b| b.contains_open(tick.position))
                {
                    return Err(Error::Data(
                        format!("independent Canvas axis: exact tick {index} lies inside a break")
                            .into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct AxisSource {
    pub(crate) side: AxisSide,
    pub(crate) spec: AuthoredAxisSpec,
    pub(crate) temporal: Option<PreparedTemporalAxis>,
    pub(crate) title: Option<Text>,
    pub(crate) visible: bool,
}
