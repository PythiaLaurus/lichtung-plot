//! A single ruler owns its domain without a paired coordinate or Plot.
use super::time::{PreparedTemporalAxis, TemporalExactTick};
use super::{AxisOptions, AxisSide, AxisValue, AxisWindow};
use crate::data::AxisValues;
use crate::layout::{AuthoredAxisSpec, DisplayTick, RangeProvenance};
use crate::{Error, Result, Text};
use std::sync::Arc;

mod categories;
mod input;
mod parts;
pub use input::AxisInput;
use input::{AxisData, Observed};
pub use parts::Ticks;

const NAME: &str = "independent Canvas axis";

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

/// A numeric, temporal or categorical axis for an independent Canvas slot.
/// Supply typed values for automatic limits or category bands, or an explicit
/// [`AxisWindow`] or pair of endpoints of the same type.
///
/// ```
/// use lichtung_plot::{coordinates::Axis, data::TimeValues, NumericValues};
/// let pressure = Axis::bottom(NumericValues::nullable("kPa", [Some(98.), None, Some(101.)]))?;
/// let clock = Axis::top(TimeValues::unix_ns("time", [Some(0), Some(13)])?)?;
/// assert!(pressure.get_options().get_axis_limits().is_none());
/// assert_eq!(clock.get_values().unwrap().len(), 2);
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// ```
/// use lichtung_plot::{coordinates::Axis, data::{RawKey, RawKeyValues}, Text};
/// let groups = RawKeyValues::new("group", [1.into(), "1".into(), 1.into()])?;
/// let axis = Axis::left(groups)?
///     .category_order([RawKey::from("1"), 1.into()])?
///     .category_label(1, Text::math("x_1"))?;
/// assert_eq!(axis.get_category_keys().unwrap()[0], RawKey::from("1"));
/// assert_eq!(axis.get_values().unwrap().len(), 3);
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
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
    parts: parts::Parts,
    options: AxisOptions,
    data: Option<Arc<AxisData>>,
}

impl Axis {
    /// Horizontal axis with labels below the spine.
    pub fn bottom<K>(input: impl AxisInput<K>) -> Result<Self> {
        input.into_axis(AxisSide::Bottom)
    }
    /// Horizontal axis with labels above the spine.
    pub fn top<K>(input: impl AxisInput<K>) -> Result<Self> {
        input.into_axis(AxisSide::Top)
    }
    /// Vertical axis with labels to the left.
    pub fn left<K>(input: impl AxisInput<K>) -> Result<Self> {
        input.into_axis(AxisSide::Left)
    }
    /// Vertical axis with labels to the right.
    pub fn right<K>(input: impl AxisInput<K>) -> Result<Self> {
        input.into_axis(AxisSide::Right)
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

    /// The original training vector, including null slots and source metadata.
    /// Explicit limits on a data-backed axis do not replace this vector.
    pub fn get_values(&self) -> Option<&AxisValues> {
        self.data.as_deref().map(|data| &data.values)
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
        let mut spec = AuthoredAxisSpec::default();
        let mut title = None;
        let mut visible = true;
        self.options
            .apply_to_authored(&mut spec, &mut title, &mut visible);
        spec.validate(NAME)?;
        let temporal = self.prepare_time(&spec)?;
        if let Some(categories) = self.categories() {
            self.reject_numeric_options("categorical")?;
            if self.options.has_temporal_fields() {
                return Err(Error::Data(
                    format!("{NAME}: temporal options cannot be applied to categories").into(),
                ));
            }
            spec.category_labels = categories.selection.clone();
        } else if temporal.is_none() {
            if self.options.has_temporal_fields() {
                return Err(Error::Data(
                    format!("{NAME}: temporal options require a temporal axis").into(),
                ));
            }
            spec.breaks = super::scale::normalize_breaks(&spec.breaks, NAME)?;
        }
        if let Some(label) = &title {
            label.validate_content("independent axis title")?;
        }
        let source = AxisSource {
            side: self.side,
            parts: self.parts,
            minor_only: false,
            spec,
            data: self.data,
            temporal,
            title: title.filter(|_| self.parts.title),
            visible,
        };
        if source.category_keys().is_none() && source.temporal.is_none() {
            source.validate_numeric()?;
        }
        Ok(source)
    }

    fn prepare_time(&self, spec: &AuthoredAxisSpec) -> Result<Option<PreparedTemporalAxis>> {
        let window = spec.temporal_window.as_ref();
        let temporal = match self.data.as_deref().map(|data| &data.observed) {
            Some(Observed::Numeric(_) | Observed::Categories(_)) => return Ok(None),
            Some(Observed::Temporal(collector)) => {
                if let Some(window) = window {
                    if Some(window.kind()) != collector.kind {
                        return Err(Error::Data(
                            format!(
                                "{NAME}: {} limits do not match the data kind",
                                window.kind().label()
                            )
                            .into(),
                        ));
                    }
                }
                collector.build(window.map(super::time::TemporalWindow::exact_pair))?
            }
            None => window
                .map(super::time::TemporalWindow::prepare)
                .transpose()?,
        };
        let Some(temporal) = temporal else {
            return Ok(None);
        };
        let kind = temporal.kind();
        self.reject_numeric_options(kind.label())?;
        if let Some(policy) = &spec.time_generation {
            policy.validate_for(kind, NAME)?;
        }
        if window.is_none() {
            if let Some(ticks) = &spec.temporal_exact_ticks {
                temporal.validate_exact_ticks(ticks, temporal.exact_bounds(), NAME)?;
            }
        }
        Ok(Some(temporal))
    }

    fn reject_numeric_options(&self, kind: &str) -> Result<()> {
        let unsupported = |field: &str| {
            Error::Data(format!("{NAME}: {field} is not supported for {kind} axes").into())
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
        let numeric = if self.categories().is_some() {
            self.options.has_category_conflict()
        } else {
            self.options.has_numeric_only_fields()
        };
        if numeric {
            return Err(Error::Data(format!(
                "{NAME}: numeric limits, ticks, formats, scales or breaks cannot be applied to {kind} axes"
            ).into()));
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct AxisSource {
    pub(crate) side: AxisSide,
    pub(crate) parts: parts::Parts,
    pub(crate) minor_only: bool,
    pub(crate) spec: AuthoredAxisSpec,
    data: Option<Arc<AxisData>>,
    pub(crate) temporal: Option<PreparedTemporalAxis>,
    pub(crate) title: Option<Text>,
    pub(crate) visible: bool,
}

impl AxisSource {
    pub(crate) fn major_labels(&self, theme: &crate::text::TextRequestContext<'_, '_>) -> bool {
        self.parts.labels
            && !self.minor_only
            && !theme.tick_text_appearance(self.orientation()).hidden()
    }

    pub(crate) fn provenance(&self) -> RangeProvenance {
        if self.spec.window.is_some() || self.spec.temporal_window.is_some() {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Automatic
        }
    }

    /// Physical numeric limits, origin-relative time coordinates or category edges.
    pub(crate) fn range(&self) -> Result<(f64, f64)> {
        if let Some(keys) = self.category_keys() {
            let count = u32::try_from(keys.len())
                .map_err(|_| Error::Data(format!("{NAME}: too many category bands").into()))?;
            return Ok((0., f64::from(count)));
        }
        if let Some(temporal) = &self.temporal {
            return temporal.display_extent();
        }
        if let Some(window) = self.spec.window {
            return Ok(window.pair());
        }
        let Some(Observed::Numeric(bounds)) = self.data.as_deref().map(|data| &data.observed)
        else {
            return Err(Error::Data(
                format!("{NAME} requires values or an explicit window").into(),
            ));
        };
        let range = self.spec.scale.auto_range(*bounds, NAME)?;
        if let Some(ticks) = &self.spec.exact_ticks {
            crate::layout::Axis::validate_exact_ticks(
                &crate::orchestrator::registration::ExactTicksRef {
                    raw: ticks,
                    log10: false,
                },
                range,
                NAME,
            )?;
        }
        Ok(range)
    }

    fn validate_numeric(&self) -> Result<()> {
        let spec = &self.spec;
        if matches!(
            spec.minor_ticks.kind,
            super::scale::MinorTickKind::LogSubdivisions
        ) && spec.scale.log_base().is_none()
        {
            return Err(Error::Data(
                format!("{NAME}: logarithmic minor subdivisions require a logarithmic scale")
                    .into(),
            ));
        }
        // A custom transform can only run in the root operation. Its automatic
        // limits (and thus break coverage) are not yet available at admission.
        if !spec.scale.is_function() || spec.window.is_some() || self.data.is_none() {
            let range = self.range()?;
            let scale = if spec.scale.is_function() {
                &super::AxisScale::Linear
            } else {
                spec.scale.validate_range(range, NAME)?;
                &spec.scale
            };
            super::scale::PiecewiseBreakMap::build(range, scale, &spec.breaks)?;
        }
        if let Some(ticks) = &spec.exact_ticks {
            for (index, tick) in ticks.iter().enumerate() {
                let next = spec.breaks.partition_point(|b| b.upper() <= tick.position);
                if spec
                    .breaks
                    .get(next)
                    .is_some_and(|b| b.contains_open(tick.position))
                {
                    return Err(Error::Data(
                        format!("{NAME}: exact tick {index} lies inside a break").into(),
                    ));
                }
            }
        }
        Ok(())
    }
}
