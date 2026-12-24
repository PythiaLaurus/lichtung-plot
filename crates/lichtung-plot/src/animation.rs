//! Ordered native figure snapshots and timed, frozen outputs.
//!
//! Give each figure a positive duration. Configured figures share compatible
//! domains and use a fixed layout by default. Mixing them with frozen outputs
//! requires both [`FrameDomains::PerFrame`] and [`FrameLayout::PerFrame`].
//!
//! ```
//! use lichtung_plot::{
//!     animation::{Frames, FrameDuration},
//!     output::{FrameRate, Mp4Options, VideoOptions},
//!     NumericValues, Plot,
//! };
//! use std::time::Duration;
//!
//! let chart = |y| Plot::scatter(NumericValues::new("x", [1., 2.]), NumericValues::new("y", y));
//! let jan = chart([1., 3.]);
//! let feb = chart([2., 5.]);
//! let mut frames = Frames::from_figures([
//!     (&jan, Duration::from_millis(200)),
//!     (&feb, Duration::from_millis(350)),
//! ])?;
//! frames.push(&jan, FrameDuration::from_ratio(1, 30)?)?;
//! let timed = frames.render()?;
//! let options = VideoOptions::from(Mp4Options::h264().fps(FrameRate::from_ratio(30000, 1001)?));
//! let timing = options.timing(timed.iter().map(|frame| frame.duration()))?;
//! assert_eq!(timing.timescale, 30000);
//! assert_eq!(timed[1].duration().as_nanos()?, 350_000_000);
//! // Reuse the frozen scenes to encode an animation in memory.
//! let frozen = Frames::from_outputs(timed);
//! let bytes = frozen.encode(lichtung_plot::output::ApngOptions::default())?;
//! # let _ = bytes;
//! # Ok::<(), lichtung_plot::Error>(())
//! ```

mod domains;
mod layout;
pub(crate) mod measurements;
#[cfg(test)]
mod tests;
mod time;

pub(crate) use time::gcd;
pub use time::FrameDuration;

use crate::{
    composition::{DeclaredContent, FixedSource},
    operation::{self, OperationOptions},
    orchestrator::root::RootSource,
    output::{ItemSelector, PageSnapshot, PageSource},
    Canvas, Error, Faceted, Output, Plot, Result,
};
pub(crate) use domains::FrameTraining;
use std::sync::Arc;

/// Scientific preparation policy for configured frames.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FrameDomains {
    /// Pool compatible axes and aesthetic mappings.
    #[default]
    Shared,
    /// Train each frame independently.
    PerFrame,
}

/// Space allocation policy for configured frames.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FrameLayout {
    /// Keep a common root size and align corresponding panels.
    #[default]
    Fixed,
    /// Use each frame's own layout.
    PerFrame,
}

/// An immutable native scene and its positive presentation duration.
#[derive(Debug, Clone)]
pub struct TimedOutput {
    output: Output,
    duration: FrameDuration,
}

impl TimedOutput {
    /// Retain an existing scene without preparing it again.
    pub fn new(output: Output, duration: impl Into<FrameDuration>) -> Result<Self> {
        let duration = duration.into();
        positive(duration)?;
        Ok(Self { output, duration })
    }
    /// Original frozen output.
    pub const fn output(&self) -> &Output {
        &self.output
    }
    /// Exact time before any device quantization.
    pub const fn duration(&self) -> FrameDuration {
        self.duration
    }
}

enum Figure {
    Plot(Box<Plot>),
    Canvas(Box<Canvas>),
    Faceted(Box<Faceted>),
}

/// An owned native declaration captured before scientific preparation.
#[derive(Clone)]
pub struct ConfiguredFrame {
    figure: Arc<Figure>,
    duration: FrameDuration,
}

impl ConfiguredFrame {
    /// Return a detached editable figure, preserving its exact plot family.
    pub fn figure(&self) -> crate::recipe::RecipeFigure {
        use crate::recipe::RecipeFigure;
        match self.figure.as_ref() {
            Figure::Plot(plot) => RecipeFigure::from_description(plot.description().clone()),
            Figure::Canvas(canvas) => RecipeFigure::Canvas((**canvas).clone()),
            Figure::Faceted(grid) => RecipeFigure::Faceted((**grid).clone()),
        }
    }

    /// Capture a configurable figure. Use [`TimedOutput`] for an existing scene.
    pub fn from_figure(
        figure: impl PageSource,
        duration: impl Into<FrameDuration>,
    ) -> Result<Self> {
        match FrameItem::from_figure(figure, duration)? {
            FrameItem::Configured(item) => Ok(item),
            FrameItem::Output(_) => Err(Error::Data(
                "a configured frame needs a native figure".into(),
            )),
        }
    }
    /// Original plot declaration with its family erased.
    pub fn get_plot(&self) -> Option<&Plot> {
        match self.figure.as_ref() {
            Figure::Plot(plot) => Some(plot),
            _ => None,
        }
    }
    /// Original Canvas, including the canvas of a faceted grid.
    pub fn get_canvas(&self) -> Option<&Canvas> {
        match self.figure.as_ref() {
            Figure::Canvas(canvas) => Some(canvas),
            Figure::Faceted(grid) => Some(&grid.canvas),
            Figure::Plot(_) => None,
        }
    }
    /// Original faceted grid, when present.
    pub fn get_faceted(&self) -> Option<&Faceted> {
        match self.figure.as_ref() {
            Figure::Faceted(grid) => Some(grid),
            _ => None,
        }
    }
    /// Exact presentation duration.
    pub const fn duration(&self) -> FrameDuration {
        self.duration
    }

    fn root(&self) -> RootSource<'_> {
        match self.figure.as_ref() {
            Figure::Plot(plot) => RootSource::Plot(plot.description()),
            Figure::Canvas(canvas) => RootSource::Canvas(canvas),
            Figure::Faceted(grid) => RootSource::Canvas(&grid.canvas),
        }
    }
}

impl PageSource for ConfiguredFrame {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        match self.figure.as_ref() {
            Figure::Plot(plot) => plot.snapshot_page(),
            Figure::Canvas(canvas) => canvas.snapshot_page(),
            Figure::Faceted(grid) => grid.snapshot_page(),
        }
    }
}

/// Actual source at a frame occurrence.
#[derive(Clone)]
pub enum FrameItem {
    /// Native configuration available for joint preparation.
    Configured(ConfiguredFrame),
    /// Finished scene whose science and layout cannot change.
    Output(TimedOutput),
}

impl FrameItem {
    /// Capture one native figure or retain one frozen output.
    pub fn from_figure(
        figure: impl PageSource,
        duration: impl Into<FrameDuration>,
    ) -> Result<Self> {
        let duration = duration.into();
        positive(duration)?;
        let snapshot = figure.snapshot_page()?;
        let figure = match Arc::unwrap_or_clone(snapshot.source).0 {
            DeclaredContent::Plot(plot) => {
                Figure::Plot(Box::new(Plot::from_recipe_description(*plot)))
            }
            DeclaredContent::Canvas(canvas) => Figure::Canvas(canvas),
            DeclaredContent::Faceted(grid) => Figure::Faceted(grid),
            DeclaredContent::Fixed(FixedSource::Frozen { output, .. }) => {
                return Ok(Self::Output(TimedOutput { output, duration }));
            }
            _ => unreachable!("validated page snapshot"),
        };
        Ok(Self::Configured(ConfiguredFrame {
            figure: Arc::new(figure),
            duration,
        }))
    }
    /// Exact presentation duration.
    pub const fn duration(&self) -> FrameDuration {
        match self {
            Self::Configured(item) => item.duration(),
            Self::Output(item) => item.duration(),
        }
    }
}

impl From<TimedOutput> for FrameItem {
    fn from(value: TimedOutput) -> Self {
        Self::Output(value)
    }
}
impl From<ConfiguredFrame> for FrameItem {
    fn from(value: ConfiguredFrame) -> Self {
        Self::Configured(value)
    }
}

#[derive(Clone)]
pub(crate) struct Occurrence {
    pub(crate) name: Option<String>,
    pub(crate) item: FrameItem,
}

/// Ordered snapshots. Each occurrence plays for its own duration, with a
/// direct cut to the next occurrence.
#[derive(Clone)]
pub struct Frames {
    pub(crate) items: Vec<Occurrence>,
    pub(crate) domains: FrameDomains,
    pub(crate) layout: FrameLayout,
    total: Option<FrameDuration>,
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            domains: FrameDomains::Shared,
            layout: FrameLayout::Fixed,
            total: Some(FrameDuration::ZERO),
        }
    }
}

impl Frames {
    /// Start an empty collection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Capture each figure at the point it is yielded.
    pub fn from_figures<S: PageSource>(
        figures: impl IntoIterator<Item = (S, impl Into<FrameDuration>)>,
    ) -> Result<Self> {
        let mut result = Self::new();
        for (figure, duration) in figures {
            result.push(figure, duration)?;
        }
        Ok(result)
    }

    /// Retain frozen frames in order. Render checks the total duration.
    pub fn from_outputs(outputs: impl IntoIterator<Item = TimedOutput>) -> Self {
        let mut result = Self::new();
        for output in outputs {
            result.total = result
                .total
                .and_then(|sum| sum.checked_add(output.duration()));
            result.items.push(Occurrence {
                name: None,
                item: output.into(),
            });
        }
        result
    }

    /// Set the scientific preparation policy.
    #[must_use]
    pub fn domains(mut self, domains: FrameDomains) -> Self {
        self.domains = domains;
        self
    }
    /// Set the space allocation policy.
    #[must_use]
    pub fn layout(mut self, layout: FrameLayout) -> Self {
        self.layout = layout;
        self
    }
    /// Number of input occurrences.
    pub fn len(&self) -> usize {
        self.items.len()
    }
    /// Whether the collection has no occurrences.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Capture one configuration or frozen output immediately.
    pub fn push(
        &mut self,
        figure: impl PageSource,
        duration: impl Into<FrameDuration>,
    ) -> Result<()> {
        self.push_frame(at_frame(
            self.len(),
            FrameItem::from_figure(figure, duration),
        )?)
    }
    /// Append a timed snapshot without restating its duration.
    pub fn push_frame(&mut self, item: impl Into<FrameItem>) -> Result<()> {
        self.append(None, item.into())
    }
    /// Capture an occurrence with a unique local name.
    pub fn push_named(
        &mut self,
        name: impl Into<String>,
        figure: impl PageSource,
        duration: impl Into<FrameDuration>,
    ) -> Result<()> {
        self.append(
            Some(name.into()),
            at_frame(self.len(), FrameItem::from_figure(figure, duration))?,
        )
    }
    fn append(&mut self, name: Option<String>, item: FrameItem) -> Result<()> {
        if let Some(name) = &name {
            if name.trim().is_empty()
                || self
                    .items
                    .iter()
                    .any(|entry| entry.name.as_ref() == Some(name))
            {
                return Err(Error::Data(
                    format!("frames.items: empty or duplicate frame name {name:?}").into(),
                ));
            }
        }
        self.append_validated(name, item)
    }

    // Recipe blueprints already validate the entire name set in one pass.
    pub(crate) fn append_validated(&mut self, name: Option<String>, item: FrameItem) -> Result<()> {
        let total = at_frame(
            self.len(),
            self.total
                .and_then(|sum| sum.checked_add(item.duration()))
                .ok_or_else(overflow),
        )?;
        self.items.push(Occurrence { name, item });
        self.total = Some(total);
        Ok(())
    }
    /// Borrow the optional local name at a zero-based occurrence.
    pub fn frame_name(&self, index: usize) -> Result<Option<&str>> {
        let index = self.frame_index(index)?;
        Ok(self.items[index].name.as_deref())
    }

    /// Resolve an exact name or a zero-based index to the occurrence position.
    pub fn frame_index(&self, selector: impl Into<ItemSelector>) -> Result<usize> {
        selector
            .into()
            .item_index(self.items.iter().map(|f| f.name.as_deref()), "frame")
    }
    /// Select by zero-based position or exact local name.
    pub fn frame(&self, selector: impl Into<ItemSelector>) -> Result<&FrameItem> {
        Ok(&self.items[self.frame_index(selector)?].item)
    }
    /// Replace one source, preserving its occurrence name and duration.
    pub fn replace(
        mut self,
        selector: impl Into<ItemSelector>,
        figure: impl PageSource,
    ) -> Result<Self> {
        let index = self.frame_index(selector)?;
        let item = &mut self.items[index].item;
        *item = at_frame(index, FrameItem::from_figure(figure, item.duration()))?;
        Ok(self)
    }
    /// Replace one entire timed item, preserving the occurrence name.
    pub fn replace_frame(
        mut self,
        selector: impl Into<ItemSelector>,
        item: impl Into<FrameItem>,
    ) -> Result<Self> {
        let index = self.frame_index(selector)?;
        self.items[index].item = item.into();
        self.total = Some(self.checked_total()?);
        Ok(self)
    }
    fn checked_total(&self) -> Result<FrameDuration> {
        self.items
            .iter()
            .enumerate()
            .try_fold(FrameDuration::ZERO, |total, (index, entry)| {
                operation::check()?;
                at_frame(
                    index,
                    total
                        .checked_add(entry.item.duration())
                        .ok_or_else(overflow),
                )
            })
    }
    /// Prepare all occurrences in order, retaining exact presentation times.
    /// Mixed configurations and frozen scenes require both per-frame policies.
    /// Empty sequences and a total time above `std::time::Duration::MAX` are errors.
    pub fn render(&self) -> Result<Vec<TimedOutput>> {
        self.render_with_operation(&OperationOptions::default())
    }
    /// Prepare all frames under one cancellation scope.
    pub fn render_with_operation(&self, options: &OperationOptions) -> Result<Vec<TimedOutput>> {
        operation::run(options, || self.freeze())
    }
    pub(crate) fn freeze(&self) -> Result<Vec<TimedOutput>> {
        self.map_frames(|_, _, frame| Ok(frame))
    }

    pub(crate) fn map_frames<T>(
        &self,
        mut consume: impl FnMut(usize, Option<&str>, TimedOutput) -> Result<T>,
    ) -> Result<Vec<T>> {
        if self.is_empty() {
            return Err(Error::Data("render requires at least one frame".into()));
        }
        self.checked_total()?;
        let configured = self
            .items
            .iter()
            .filter_map(|entry| match &entry.item {
                FrameItem::Configured(frame) => Some(frame.root()),
                FrameItem::Output(_) => None,
            })
            .collect::<Vec<_>>();
        let joint = self.domains == FrameDomains::Shared || self.layout == FrameLayout::Fixed;
        let mut visit = |index: usize, output| {
            let entry = &self.items[index];
            let frame = TimedOutput {
                output,
                duration: entry.item.duration(),
            };
            at_frame(index, consume(index, entry.name.as_deref(), frame))
        };
        if joint && !configured.is_empty() {
            if configured.len() != self.len() {
                return Err(Error::Data("mixed configured and frozen frames require per-frame domains and layout; prepare configurations together first to retain sharing".into()));
            }
            if configured.len() > 1 {
                return layout::map_frames(&configured, self.domains, self.layout, visit);
            }
        }
        crate::data::source::collect_source(self.items.iter().enumerate().map(|(index, entry)| {
            operation::checkpoint()?;
            let output = match &entry.item {
                FrameItem::Output(frame) => frame.output.clone(),
                FrameItem::Configured(frame) => Output::new(at_frame(
                    index,
                    crate::orchestrator::render_scene(frame.root()),
                )?),
            };
            visit(index, output)
        }))
    }
}

fn positive(duration: FrameDuration) -> Result<()> {
    if duration.is_zero() {
        return Err(Error::Data("frame duration must be positive".into()));
    }
    Ok(())
}
fn overflow() -> Error {
    Error::Data(
        "total frame duration exceeds Duration::MAX or the exact time base overflows".into(),
    )
}

fn at_frame<T>(index: usize, value: Result<T>) -> Result<T> {
    value.map_err(|error| {
        let mut error = error.with_prefix(&format!("frame index {index}"));
        if let Error::Data(d) | Error::Render(d) = &mut error {
            *d = d
                .clone()
                .with_context(d.context().clone().with_frame(index));
        }
        error
    })
}
