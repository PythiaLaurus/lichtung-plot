//! A single numeric ruler has its own domain and no observation source.
use super::{AxisOptions, AxisSide};
use crate::layout::{AuthoredAxisSpec, DisplayTick};
use crate::{Error, Result, Text};

/// Explicit major positions in increasing data order, with verbatim labels.
#[derive(Debug, Clone, PartialEq)]
pub struct MajorTicks(Vec<DisplayTick>);

impl MajorTicks {
    /// Accept either [`super::AxisTick`] values or `(f64, Text)` pairs.
    pub fn exact<T: Into<(f64, Text)>>(ticks: impl IntoIterator<Item = T>) -> Self {
        Self(
            ticks
                .into_iter()
                .map(|tick| {
                    let (position, label) = tick.into();
                    DisplayTick::new(position, label)
                })
                .collect(),
        )
    }
}

/// A numerical axis for an independent Canvas slot.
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
    fn new(side: AxisSide, (lo, hi): (f64, f64)) -> Result<Self> {
        Ok(Self {
            side,
            options: AxisOptions::new().limits(lo, hi)?,
        })
    }

    /// Horizontal axis with labels below the spine.
    pub fn bottom(window: (f64, f64)) -> Result<Self> {
        Self::new(AxisSide::Bottom, window)
    }
    /// Horizontal axis with labels above the spine.
    pub fn top(window: (f64, f64)) -> Result<Self> {
        Self::new(AxisSide::Top, window)
    }
    /// Vertical axis with labels to the left.
    pub fn left(window: (f64, f64)) -> Result<Self> {
        Self::new(AxisSide::Left, window)
    }
    /// Vertical axis with labels to the right.
    pub fn right(window: (f64, f64)) -> Result<Self> {
        Self::new(AxisSide::Right, window)
    }

    /// Set the major labels. Direction changes only the projection, not their indices.
    #[must_use]
    pub fn major(mut self, ticks: MajorTicks) -> Self {
        if ticks.0.iter().all(|t| t.label.literal_tick()) {
            self.options = self.options.ticks(
                ticks
                    .0
                    .into_iter()
                    .map(|t| super::AxisTick::new(t.position, t.label.as_str()))
                    .collect(),
            );
        } else {
            self.options = self.options.clear_ticks();
            self.options.patch.exact_ticks_clear = false;
            self.options.inherited_ticks = Some(ticks.0);
        }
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
        }
        if options.exact_ticks.is_none()
            && !options.has_display_ticks()
            && !options.patch.exact_ticks_clear
        {
            options.exact_ticks = self.options.exact_ticks;
            options.inherited_ticks = self.options.inherited_ticks;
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

    /// Read explicit numeric ticks including structured text, if supplied.
    pub fn get_major(&self) -> Option<Vec<(f64, Text)>> {
        self.options
            .exact_ticks
            .as_ref()
            .map(|ticks| ticks.iter().cloned().map(Into::into).collect())
            .or_else(|| {
                self.options.inherited_ticks.as_ref().map(|ticks| {
                    ticks
                        .iter()
                        .map(|t| (t.position, t.label.clone()))
                        .collect()
                })
            })
    }

    pub(crate) fn admit(self) -> Result<AxisSource> {
        let mut spec = AuthoredAxisSpec::default();
        let mut title = None;
        let mut visible = true;
        self.options
            .apply_to_authored(&mut spec, &mut title, &mut visible);
        if self.options.has_temporal_fields() || spec.window.is_none() {
            return Err(Error::Data(
                "independent Canvas axis requires a numeric window".into(),
            ));
        }
        spec.validate("independent Canvas axis")?;
        // Like a primary coordinate, ticks enter projection in raw data units,
        // not in the pre-transformed exponent space of a Forest plot.
        spec.generation.validate_scale(false)?;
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
        if let Some(label) = &title {
            label.validate_content("independent axis title")?;
        }
        Ok(AxisSource {
            side: self.side,
            spec,
            title,
            visible,
        })
    }
}

#[derive(Clone)]
pub(crate) struct AxisSource {
    pub(crate) side: AxisSide,
    pub(crate) spec: AuthoredAxisSpec,
    pub(crate) title: Option<Text>,
    pub(crate) visible: bool,
}
