//! A single ruler owns its domain without a paired coordinate or Plot.
use super::time::{PreparedTemporalAxis, TemporalExactTick};
use super::{AxisOptions, AxisRef, AxisSide, AxisValue, AxisWindow};
use crate::data::AxisValues;
use crate::layout::{AuthoredAxisSpec, DisplayTick, PanelPath, RangeProvenance};
use crate::{Error, Result, Text};
use std::sync::Arc;

mod categories;
mod input;
mod parts;
pub use input::AxisInput;
use input::{AxisData, Observed};
pub(crate) use parts::GridInput;
pub use parts::{GridLines, Ticks};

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

    pub(super) fn validate_declaration(&self) -> Result<()> {
        match &self.0 {
            ExactTicks::Numeric(ticks) if ticks.is_empty() => {
                Err(Error::Data("explicit ticks must not be empty".into()))
            }
            ExactTicks::Numeric(_) => Ok(()),
            ExactTicks::Temporal(ticks) => super::secondary::validate_homogeneous_axis_values(
                ticks.iter().map(|t| &t.position),
            ),
        }
    }

    pub(super) fn apply_to_options(self, options: AxisOptions) -> AxisOptions {
        match self.0 {
            ExactTicks::Temporal(ticks) => options.temporal_ticks(ticks),
            ExactTicks::Numeric(ticks) if ticks.iter().all(|t| t.label.literal_tick()) => options
                .ticks(
                    ticks
                        .into_iter()
                        .map(|t| super::AxisTick::new(t.position, t.label.as_str()))
                        .collect(),
                ),
            ExactTicks::Numeric(ticks) => {
                let mut options = options.clear_ticks();
                options.patch.exact_ticks_clear = false;
                options.inherited_ticks = Some(ticks);
                options
            }
        }
    }

    pub(crate) fn apply_to(self, spec: &mut AuthoredAxisSpec) {
        (spec.exact_ticks, spec.temporal_exact_ticks) = match self.0 {
            ExactTicks::Numeric(ticks) => (Some(ticks), None),
            ExactTicks::Temporal(ticks) => (None, Some(ticks)),
        };
    }
}

/// Declared Canvas panel source and axis reference for [`Axis::from_panel`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BorrowedAxisRef {
    pub(crate) path: PanelPath,
    pub(crate) axis: AxisRef,
}

#[derive(Debug, Clone, PartialEq)]
enum AxisOrigin {
    Window,
    Data(Arc<AxisData>),
    Panel(BorrowedAxisRef),
}

#[derive(Clone, Copy)]
pub(crate) enum ExactNumericTicks<'a> {
    Plain(&'a [super::AxisTick]),
    Display(&'a [DisplayTick]),
}

impl ExactNumericTicks<'_> {
    pub(crate) const fn len(self) -> usize {
        match self {
            Self::Plain(ticks) => ticks.len(),
            Self::Display(ticks) => ticks.len(),
        }
    }

    pub(crate) fn position(self, index: usize) -> f64 {
        match self {
            Self::Plain(ticks) => ticks[index].position,
            Self::Display(ticks) => ticks[index].position,
        }
    }

    fn validate_label(self, index: usize, axis: &str) -> Result<()> {
        let valid = match self {
            Self::Plain(ticks) => Text::validate_plain_content(&ticks[index].label, ""),
            Self::Display(ticks) => ticks[index].label.validate_content(""),
        };
        if valid.is_err() {
            let role = format!("{axis} tick label {index}");
            return match self {
                Self::Plain(ticks) => Text::validate_plain_content(&ticks[index].label, &role),
                Self::Display(ticks) => ticks[index].label.validate_content(&role),
            };
        }
        Ok(())
    }

    pub(crate) fn validate(self, range: Option<(f64, f64)>, axis: &str) -> Result<()> {
        if self.len() == 0 {
            return Err(Error::Data(
                format!("{axis} explicit numeric ticks must not be empty").into(),
            ));
        }
        let mut previous = None;
        for index in 0..self.len() {
            crate::operation::check()?;
            let position = self.position(index);
            self.validate_label(index, axis)?;
            if !position.is_finite() {
                return Err(Error::Data(
                    format!("{axis} explicit tick {index} position must be finite; got {position}")
                        .into(),
                ));
            }
            if let Some((lo, hi)) = range {
                if position < lo || position > hi {
                    return Err(Error::Data(
                        format!(
                            "{axis} explicit tick {index} position {position} is outside resolved range {lo}..{hi}"
                        )
                        .into(),
                    ));
                }
            }
            if previous.is_some_and(|prev| prev >= position) {
                return Err(Error::Data(
                    format!("{axis} explicit tick positions must be strictly ascending at index {index}")
                        .into(),
                ));
            }
            previous = Some(position);
        }
        Ok(())
    }
}

/// A numeric, temporal or categorical axis for a Canvas slot or a
/// [`Plot::component`](crate::Plot::component) rail. Canvas also supports
/// a borrowed view of another panel's effective axis via [`Axis::from_panel`].
/// Supply typed values for automatic limits or category bands, an explicit
/// [`AxisWindow`] or pair of endpoints of the same type, or borrow an existing panel axis.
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
#[derive(Debug, Clone)]
pub struct Axis {
    side: AxisSide,
    parts: parts::Parts,
    options: Arc<AxisOptions>,
    origin: AxisOrigin,
    identity: crate::data::InstanceId,
}

impl PartialEq for Axis {
    fn eq(&self, other: &Self) -> bool {
        self.side == other.side
            && self.parts == other.parts
            && self.options == other.options
            && self.origin == other.origin
    }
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

    /// Borrow one placed panel's effective axis in a [`Canvas`](crate::Canvas).
    ///
    /// Pass an anchor name, a zero-based `(row, column)`, or an actual [`PanelPath`].
    /// Resolution runs on each Canvas layout, so the source panel may be placed later
    /// or replaced. Borrowing reuses the source's selected domain, scale, direction,
    /// breaks, units, title, and major/minor ticks without removing or altering the
    /// supplier's own axis. When attached through [`Plot::component`](crate::Plot::component),
    /// the empty path borrows from that Plot itself. Other paths start at
    /// the Canvas level containing the Plot.
    #[must_use]
    pub fn from_panel(path: impl Into<PanelPath>, axis: AxisRef) -> Self {
        let side = match &axis {
            AxisRef::X | AxisRef::Floating(_) => AxisSide::Bottom,
            AxisRef::Y => AxisSide::Left,
            AxisRef::Secondary { side, .. } => *side,
        };
        Self {
            side,
            parts: parts::Parts::default(),
            options: Arc::new(AxisOptions::default()),
            origin: AxisOrigin::Panel(BorrowedAxisRef {
                path: path.into(),
                axis,
            }),
            identity: crate::data::InstanceId::new(),
        }
    }

    /// Read the declared panel source and axis reference, or `None` for a standalone axis.
    #[must_use]
    pub fn get_source(&self) -> Option<(&PanelPath, &AxisRef)> {
        match &self.origin {
            AxisOrigin::Panel(source) => Some((&source.path, &source.axis)),
            AxisOrigin::Window | AxisOrigin::Data(_) => None,
        }
    }

    fn data(&self) -> Option<&AxisData> {
        match &self.origin {
            AxisOrigin::Data(data) => Some(data),
            AxisOrigin::Window | AxisOrigin::Panel(_) => None,
        }
    }

    /// Set the major labels. Direction changes only the projection, not their indices.
    #[must_use]
    pub fn major(mut self, ticks: MajorTicks) -> Self {
        let options = ticks.apply_to_options(Arc::unwrap_or_clone(self.options));
        self.options = Arc::new(options);
        self.identity = crate::data::InstanceId::new();
        self
    }

    /// Replace presentation options. The window and explicit ticks survive
    /// unless explicitly replaced or cleared. Canvas validates the combined declaration.
    #[must_use]
    pub fn options(mut self, mut options: AxisOptions) -> Self {
        let keep_window = options.window.is_none()
            && !options.patch.window_auto
            && options.temporal_window.is_none();
        let keep_ticks = options.exact_ticks.is_none()
            && !options.has_display_ticks()
            && !options.patch.exact_ticks_clear;
        if keep_window || keep_ticks {
            match Arc::try_unwrap(self.options) {
                Ok(prev) => {
                    if keep_window {
                        options.window = prev.window;
                        options.temporal_window = prev.temporal_window;
                    }
                    if keep_ticks {
                        options.exact_ticks = prev.exact_ticks;
                        options.inherited_ticks = prev.inherited_ticks;
                        options.temporal_exact_ticks = prev.temporal_exact_ticks;
                    }
                }
                Err(prev) => {
                    if keep_window {
                        options.window = prev.window;
                        options.temporal_window.clone_from(&prev.temporal_window);
                    }
                    if keep_ticks {
                        options.exact_ticks.clone_from(&prev.exact_ticks);
                        options.inherited_ticks.clone_from(&prev.inherited_ticks);
                        options
                            .temporal_exact_ticks
                            .clone_from(&prev.temporal_exact_ticks);
                    }
                }
            }
        }
        self.options = Arc::new(options);
        self.identity = crate::data::InstanceId::new();
        self
    }

    /// Physical side of this ruler.
    pub const fn side(&self) -> AxisSide {
        self.side
    }

    pub(crate) const fn orientation(&self) -> crate::layout::panel::AxisSide {
        if self.side.is_horizontal() {
            crate::layout::panel::AxisSide::Bottom
        } else {
            crate::layout::panel::AxisSide::Left
        }
    }

    pub(crate) const fn identity(&self) -> &crate::data::InstanceId {
        &self.identity
    }

    pub(crate) fn borrowed_ref(&self) -> Option<&BorrowedAxisRef> {
        match &self.origin {
            AxisOrigin::Panel(source) => Some(source),
            AxisOrigin::Window | AxisOrigin::Data(_) => None,
        }
    }

    pub(crate) fn numeric_window(&self) -> Option<(f64, f64)> {
        if self.options.patch.window_auto {
            None
        } else {
            self.options.window
        }
    }

    pub(crate) fn numeric_provenance(&self) -> RangeProvenance {
        if self.numeric_window().is_some() {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Automatic
        }
    }

    pub(crate) fn exact_numeric_ticks(&self) -> Option<ExactNumericTicks<'_>> {
        if self.options.patch.exact_ticks_clear {
            return None;
        }
        if let Some(ticks) = self.options.exact_ticks.as_deref() {
            Some(ExactNumericTicks::Plain(ticks))
        } else {
            self.options
                .inherited_ticks
                .as_deref()
                .map(ExactNumericTicks::Display)
        }
    }

    pub(crate) fn numeric_range(&self) -> Result<(f64, f64)> {
        if let Some(window) = self.numeric_window() {
            return Ok(window);
        }
        let Some(Observed::Numeric(bounds)) = self.data().map(|data| &data.observed) else {
            return Err(Error::Data(
                format!("{NAME} requires values or an explicit window").into(),
            ));
        };
        let range = self.options.scale.auto_range(*bounds, NAME)?;
        if let Some(ticks) = self.exact_numeric_ticks() {
            ticks.validate(Some(range), NAME)?;
        }
        Ok(range)
    }

    /// The original training vector, including null slots and source metadata.
    /// Explicit limits on a data-backed axis do not replace this vector.
    pub fn get_values(&self) -> Option<&AxisValues> {
        self.data().map(|data| &data.values)
    }

    /// Read the declaration, before tick generation or text fitting.
    pub fn get_options(&self) -> &AxisOptions {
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
        if let AxisOrigin::Panel(reference) = self.origin {
            if self.options.has_borrowed_conflict() {
                return Err(Error::Data(
                    "borrowed Canvas axis cannot override domain, scale, direction, breaks, ticks, format, or unit".into(),
                ));
            }
            if let Some(label) = &self.options.label {
                label.validate_content("independent axis title")?;
            }
            return Ok(AxisSource {
                side: self.side,
                parts: self.parts,
                minor_only: false,
                visible: self.options.visible,
                kind: AxisSourceKind::Borrowed {
                    reference,
                    title_override: self.options.label.clone().filter(|_| self.parts.title),
                    major_only: false,
                },
            });
        }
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
        let data = match self.origin {
            AxisOrigin::Data(data) => Some(data),
            AxisOrigin::Window => None,
            AxisOrigin::Panel(_) => unreachable!("borrowed axis admitted above"),
        };
        let source = AxisSource {
            side: self.side,
            parts: self.parts,
            minor_only: false,
            visible,
            kind: AxisSourceKind::Standalone(Box::new(StandaloneAxisSource {
                spec,
                data,
                temporal,
                title: title.filter(|_| self.parts.title),
            })),
        };
        if source.category_keys().is_none() && source.temporal().is_none() {
            source.validate_numeric()?;
        }
        Ok(source)
    }

    fn prepare_time(&self, spec: &AuthoredAxisSpec) -> Result<Option<PreparedTemporalAxis>> {
        let window = spec.temporal_window.as_ref();
        let temporal = match self.data().map(|data| &data.observed) {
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
struct StandaloneAxisSource {
    spec: AuthoredAxisSpec,
    data: Option<Arc<AxisData>>,
    temporal: Option<PreparedTemporalAxis>,
    title: Option<Text>,
}

#[derive(Clone)]
enum AxisSourceKind {
    Standalone(Box<StandaloneAxisSource>),
    Borrowed {
        reference: BorrowedAxisRef,
        title_override: Option<Text>,
        major_only: bool,
    },
}

#[derive(Clone)]
pub(crate) struct AxisSource {
    pub(crate) side: AxisSide,
    pub(crate) parts: parts::Parts,
    pub(crate) minor_only: bool,
    pub(crate) visible: bool,
    kind: AxisSourceKind,
}

impl AxisSource {
    pub(crate) const fn is_borrowed(&self) -> bool {
        matches!(self.kind, AxisSourceKind::Borrowed { .. })
    }

    pub(crate) fn borrowed_ref(&self) -> Option<&BorrowedAxisRef> {
        match &self.kind {
            AxisSourceKind::Borrowed { reference, .. } => Some(reference),
            AxisSourceKind::Standalone(_) => None,
        }
    }

    pub(crate) fn borrowed_title_override(&self) -> Option<&Text> {
        match &self.kind {
            AxisSourceKind::Borrowed { title_override, .. } => title_override.as_ref(),
            AxisSourceKind::Standalone(_) => None,
        }
    }

    pub(crate) const fn borrowed_major_only(&self) -> bool {
        matches!(
            self.kind,
            AxisSourceKind::Borrowed {
                major_only: true,
                ..
            }
        )
    }

    pub(crate) fn standalone_spec(&self) -> &AuthoredAxisSpec {
        match &self.kind {
            AxisSourceKind::Standalone(standalone) => &standalone.spec,
            AxisSourceKind::Borrowed { .. } => {
                unreachable!("borrowed axis has no standalone authored spec")
            }
        }
    }

    pub(crate) fn standalone_title(&self) -> Option<&Text> {
        match &self.kind {
            AxisSourceKind::Standalone(standalone) => standalone.title.as_ref(),
            AxisSourceKind::Borrowed { .. } => None,
        }
    }

    pub(crate) fn temporal(&self) -> Option<&PreparedTemporalAxis> {
        match &self.kind {
            AxisSourceKind::Standalone(standalone) => standalone.temporal.as_ref(),
            AxisSourceKind::Borrowed { .. } => None,
        }
    }

    fn standalone_data(&self) -> Option<&AxisData> {
        match &self.kind {
            AxisSourceKind::Standalone(standalone) => standalone.data.as_deref(),
            AxisSourceKind::Borrowed { .. } => None,
        }
    }

    pub(crate) fn major_labels(&self, theme: &crate::text::TextRequestContext<'_, '_>) -> bool {
        self.parts.labels
            && !self.minor_only
            && !theme.tick_text_appearance(self.orientation()).hidden()
    }

    pub(crate) fn provenance(&self) -> RangeProvenance {
        let spec = self.standalone_spec();
        if spec.window.is_some() || spec.temporal_window.is_some() {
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
        if let Some(temporal) = self.temporal() {
            return temporal.display_extent();
        }
        let spec = self.standalone_spec();
        if let Some(window) = spec.window {
            return Ok(window.pair());
        }
        let Some(Observed::Numeric(bounds)) = self.standalone_data().map(|data| &data.observed)
        else {
            return Err(Error::Data(
                format!("{NAME} requires values or an explicit window").into(),
            ));
        };
        let range = spec.scale.auto_range(*bounds, NAME)?;
        if let Some(ticks) = &spec.exact_ticks {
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
        let spec = self.standalone_spec();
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
        if !spec.scale.is_function() || spec.window.is_some() || self.standalone_data().is_none() {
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
