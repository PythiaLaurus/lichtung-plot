//! `lichtung-plot::layout` — shared plot layout core.
//!
//! This module centralizes the geometry of a single plot panel:
//! data range, pixel box, projection (data→pixel), the spines
//! (Frame), the gridlines, and the x/y axes (tick positions, tick
//! labels, axis labels).
//!
//! Every plot renderer consumes a `Layout` and only talks to the `Backend`
//! through primitive draw calls. Per the theme-driven defaults
//! policy, the `Plot` render orchestrator applies the theme's
//! resolved-theme layout grammar (frame on/off, grid on/off, etc.)
//! after each plot renderer returns, so callers get a
//! publication-quality canvas by default.

// `Backend::draw_text` takes `u32` pixel coords, so f64 → u32
// rounding is unavoidable when emitting text. The `usize → f64`
// and `usize → u32` casts only occur for indices that are
// bounded by the canvas size (≤ a few thousand), well within
// `f64`/`u32` precision for chart coordinates.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_lossless
)]

mod axis_frame_grid;
mod cells;
mod geometry;
pub(crate) use geometry::{layout_axis_ticks, MinorRecords};
mod projection;
mod range_ticks;
mod semantics;
mod sources;
mod ticks;
mod titles;
pub(crate) use projection::FrozenProjectionAxis;
pub(crate) use semantics::{
    range_policies, AxisSemanticInputs, CoordinateLayoutInputs, RangePolicy, RangeProvenance,
};
pub(crate) use sources::count::positions as count_positions;
pub(crate) use sources::format_guide_label;
pub(crate) use sources::format_label;
pub(crate) use sources::interval::fixed_is_empty as fixed_interval_is_empty;
pub(crate) use sources::{adaptive_positions, decimal_power};
pub(crate) use sources::{
    labels_fit_for_source, NumericTickPlan, TickCoordinates, TickSource, UnlabelledOperands,
};

pub(crate) use axis_frame_grid::{
    build_plot_grid_lines, parallel_tick_requirement, validate_borrowed_axis_source,
    validate_local_grid_lines, AxisOmissions, AxisPanelPlan, AxisSystemPlan, GridPlan,
};
pub(crate) use cells::category_label_span;
pub(crate) use cells::{TickConstraint, LABEL_CLEARANCE};
pub(crate) use range_ticks::{anchored_auto_range, continuous_auto_range};

/// User-configurable axis behavior.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct AuthoredAxisSpec {
    pub(crate) units: Option<Box<crate::builder::measurements::AxisUnits>>,
    /// Explicit visible data range. When `None`, the renderer computes one.
    pub(crate) window: Option<RawWindow>,
    /// Explicit visible temporal window (Date, Instant, or Duration).
    pub(crate) temporal_window: Option<crate::coordinates::time::TemporalWindow>,
    /// Exact numeric tick source, selected before any automatic text is measured.
    pub(crate) exact_ticks: Option<Vec<DisplayTick>>,
    /// Exact temporal tick source, validated in exact native integer precision.
    pub(crate) temporal_exact_ticks: Option<Vec<crate::coordinates::time::TemporalExactTick>>,
    /// Mismatched window endpoints recorded at setter time to surface cleanly on validate/prepare.
    pub(crate) window_type_error: Option<String>,
    pub(crate) generation: crate::coordinates::TickGeneration,
    /// Explicit temporal tick policy (`TimeTicks`).
    pub(crate) time_generation: Option<crate::coordinates::TimeTicks>,
    pub(crate) category_labels: crate::coordinates::CategoryLabelSelection,
    pub(crate) format: Option<std::sync::Arc<crate::numeric::format::NumericFormat>>,
    /// Continuous scale transform along this axis (default `Linear`).
    pub(crate) scale: crate::coordinates::AxisScale,
    /// Reversed visual direction along this axis (`max -> min`).
    pub(crate) reversed: bool,
    /// Open-interval axis breaks removed from the continuous range.
    pub(crate) breaks: Vec<crate::coordinates::AxisInterval>,
    /// Minor tick placement and optional label presentation (shares `*_minor_tick_format` slot).
    pub(crate) minor_ticks: crate::coordinates::MinorTicks,
}

/// Authored raw-data endpoints, distinct from a prepared display extent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RawWindow {
    pub(crate) lower: f64,
    pub(crate) upper: f64,
}

impl RawWindow {
    pub(crate) const fn from_pair((lower, upper): (f64, f64)) -> Self {
        Self { lower, upper }
    }

    pub(crate) const fn pair(self) -> (f64, f64) {
        (self.lower, self.upper)
    }
}

/// Produce ticks in key order. Drawing uses integer centers; some plot
/// families place their first row at the top even before axis reversal.
pub(crate) fn category_ticks<L, T>(
    labels: impl IntoIterator<Item = L, IntoIter: ExactSizeIterator>,
    integer_centers: bool,
    top_first: bool,
    tick: impl Fn(f64, L) -> T,
) -> crate::Result<Vec<T>> {
    let labels = labels.into_iter();
    let count = labels.len();
    crate::data::source::collect_source(labels.enumerate().map(|(index, label)| {
        let slot = if top_first { count - index - 1 } else { index };
        let center = slot as f64 + if integer_centers { 0. } else { 0.5 };
        Ok(tick(center, label))
    }))
}

/// A single tick on an axis: a data-space position and the
/// string label to render next to it.
///
/// Replaces the previous parallel `tick_positions: Vec<f64>` +
/// `tick_labels: Vec<String>` design so categorical labels
/// ("setosa", "versicolor") and numeric labels ("0.5", "10k")
/// share the same type.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisTick<P = f64> {
    /// Data-space position of the tick.
    pub position: P,
    /// String label to render.
    pub label: String,
}

impl<P> From<AxisTick<P>> for (P, crate::Text) {
    fn from(tick: AxisTick<P>) -> Self {
        (tick.position, crate::Text::new(tick.label))
    }
}

/// The label travels with its position through every coordinate conversion.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DisplayTick<P = f64> {
    pub(crate) position: P,
    /// A generated mathematical coordinate, when the physical value would
    /// have to round-trip through the inverse scale to recover its position.
    pub(crate) scaled: Option<f64>,
    pub(crate) label: crate::Text,
    // A generated quantity remains indivisible unless the tick role opts
    // into wrapping. Keep this separate from an author's local layout.
    pub(crate) quantity: bool,
}

impl<P> DisplayTick<P> {
    pub(crate) fn new(position: P, label: impl Into<crate::Text>) -> Self {
        Self {
            position,
            scaled: None,
            label: label.into(),
            quantity: false,
        }
    }

    pub(crate) fn try_copy(&self) -> crate::Result<Self>
    where
        P: Clone,
    {
        Ok(Self {
            position: self.position.clone(),
            scaled: self.scaled,
            label: self.label.try_copy()?,
            quantity: self.quantity,
        })
    }

    pub(crate) fn suppressed(&self) -> bool {
        self.label.empty_tick()
    }
}

impl Axis {
    /// Copy the frozen display state without supplier callback-bearing contexts.
    pub(crate) fn frozen_copy(&self) -> crate::Result<Self> {
        Ok(Self {
            label: self.label.as_ref().map(crate::Text::try_copy).transpose()?,
            ticks: crate::data::source::collect_source(
                self.ticks.iter().map(DisplayTick::try_copy),
            )?,
            minor_ticks: crate::data::source::collect_source(self.minor_ticks.iter().map(
                |tick| {
                    Ok(crate::layout::AxisTick::new(
                        tick.position,
                        crate::data::source::copy_source_string(&tick.label)?,
                    ))
                },
            ))?,
            minor_numeric: self
                .minor_numeric
                .as_deref()
                .map(crate::numeric::set::FormattedSet::try_copy_detached)
                .transpose()?
                .map(std::sync::Arc::new),
            tick_labels_visible: self.tick_labels_visible,
            category_labels: self.category_labels.clone(),
            explicit_ticks: self.explicit_ticks,
            assigned_tick_width: None,
            assigned_cells: self
                .assigned_cells
                .as_ref()
                .map(|cells| crate::data::source::collect_source(cells.iter().copied().map(Ok)))
                .transpose()?,
            source: self.source,
            numeric: self
                .numeric
                .as_deref()
                .map(crate::numeric::set::FormattedSet::try_copy_detached)
                .transpose()?
                .map(std::sync::Arc::new),
            temporal_context: self
                .temporal_context
                .as_ref()
                .map(crate::Text::try_copy)
                .transpose()?,
        })
    }
}

impl AuthoredAxisSpec {
    pub(crate) fn has_exact(&self) -> bool {
        self.exact_ticks.is_some() || self.temporal_exact_ticks.is_some()
    }

    pub(crate) fn exact_labels_mut(&mut self) -> impl Iterator<Item = &mut crate::Text> {
        self.exact_ticks
            .iter_mut()
            .flatten()
            .map(|t| &mut t.label)
            .chain(
                self.temporal_exact_ticks
                    .iter_mut()
                    .flatten()
                    .map(|t| &mut t.label),
            )
    }

    pub(crate) fn exact_labels(&self) -> impl Iterator<Item = &crate::Text> + Clone {
        self.exact_ticks
            .iter()
            .flatten()
            .map(|t| &t.label)
            .chain(self.temporal_exact_ticks.iter().flatten().map(|t| &t.label))
    }
}

impl crate::Text {
    pub(crate) fn empty_tick(&self) -> bool {
        matches!(self.parts(), [run @ crate::text::TextRun::Plain(_)] if run.get_source() == Some(""))
    }

    pub(crate) fn literal_tick(&self) -> bool {
        self.is_provided()
            && !self.needs_prose()
            && self.get_style().is_none()
            && self.get_layout().is_none()
    }

    pub(crate) fn recipe_tick(&self, role: &str) -> crate::Result<&str> {
        let literal = self.required_source(role)?;
        if !self.literal_tick() {
            return Err(crate::Error::Data(
                format!("{role}: a literal tick cannot represent a local text style or layout")
                    .into(),
            ));
        }
        Ok(literal)
    }
}

/// One side of the plot panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisSide {
    /// Bottom (x) axis.
    Bottom,
    /// Left (y) axis.
    Left,
}

/// A title and the selected major and minor records in display space.
#[derive(Debug, Clone)]
pub struct Axis {
    /// Present axis title, including an explicitly authored empty line.
    pub label: Option<crate::Text>,
    /// Tick positions + labels in data space.
    pub(crate) ticks: Vec<DisplayTick>,
    /// Computed minor tick positions and optional formatted labels in data space.
    pub(crate) minor_ticks: Vec<AxisTick>,
    pub(crate) minor_numeric: Option<std::sync::Arc<crate::numeric::set::FormattedSet>>,
    /// Owner-level suppression, separate from an explicitly empty display label.
    pub(crate) tick_labels_visible: bool,
    pub(crate) category_labels: crate::coordinates::CategoryLabelSelection,
    pub(crate) explicit_ticks: bool,
    pub(crate) assigned_tick_width: Option<f64>,
    /// Selected category track edges in panel coordinates, when a producer owns them.
    pub(crate) assigned_cells: Option<Vec<(f64, f64)>>,
    pub(crate) source: TickSource,
    pub(crate) numeric: Option<std::sync::Arc<crate::numeric::set::FormattedSet>>,
    /// Axis-owned temporal context note (distinct from numeric explanations).
    pub(crate) temporal_context: Option<crate::Text>,
}

/// Non-default scale, direction and open-interval break transforms attached to a [`Projection`].
#[derive(Debug, Clone)]
pub(crate) struct ProjectionTransforms {
    pub(crate) x_scale: crate::coordinates::AxisScale,
    pub(crate) y_scale: crate::coordinates::AxisScale,
    pub(crate) x_scaled_range: (f64, f64),
    pub(crate) y_scaled_range: (f64, f64),
    pub(crate) x_reversed: bool,
    pub(crate) y_reversed: bool,
    pub(crate) x_breaks: Vec<crate::coordinates::AxisInterval>,
    pub(crate) y_breaks: Vec<crate::coordinates::AxisInterval>,
    pub(crate) x_break_map: Option<crate::coordinates::scale::PiecewiseBreakMap>,
    pub(crate) y_break_map: Option<crate::coordinates::scale::PiecewiseBreakMap>,
    pub(crate) aspect: crate::coordinates::Aspect,
    pub(crate) base_pixel_box: (f64, f64, f64, f64),
    pub(crate) coordinates: Option<std::sync::Arc<crate::coordinates::Coordinates>>,
    pub(crate) coord_projected_ranges: Option<((f64, f64), (f64, f64))>,
    /// Local slots for grouped marks, separate from the physical frame.
    pub(crate) slot_remap: [Option<std::sync::Arc<crate::plots::shared_x::positions::SlotMap>>; 2],
}

/// A 2D data-to-pixel projection.
#[derive(Debug, Clone)]
pub struct Projection {
    /// Data-space bounding box `(x_min, x_max, y_min, y_max)`.
    x_range: (f64, f64),
    y_range: (f64, f64),
    /// Math-style canvas bounding box `(x0, x1, y0, y1)`: `x0 < x1`,
    /// `y0 < y1`, with `y0` at the panel bottom and `y1` at the top.
    pixel_box: (f64, f64, f64, f64),
    category_counts: [Option<usize>; 2],
    // Local owner for edges and offsets that can cross a slot boundary.
    mark_slot: Option<usize>,
    transforms: Option<std::sync::Arc<ProjectionTransforms>>,
}

/// Fallible shared scalar coordinates retained for live and finalized borrowing.
#[derive(Debug, Clone)]
pub(crate) struct SharedScaled(std::sync::Arc<Vec<f64>>);

impl SharedScaled {
    pub(crate) fn from_vec(values: Vec<f64>) -> crate::Result<Self> {
        Ok(Self(crate::data::source::source_arc(values)?))
    }
}

impl std::ops::Deref for SharedScaled {
    type Target = [f64];

    fn deref(&self) -> &Self::Target {
        self.0.as_slice()
    }
}

/// Supplier tick identities, independent of the pick owner arena. Live
/// measurements also share their pre-evaluated coordinates here.
#[derive(Debug, Default)]
pub(crate) struct BorrowedAxisSource {
    pub(crate) major_scaled: Option<SharedScaled>,
    pub(crate) minor_scaled: Option<SharedScaled>,
    pub(crate) temporal_major: Option<Vec<crate::coordinates::AxisValue>>,
    pub(crate) temporal_source_indices: Option<Vec<usize>>,
    pub(crate) category_keys: Option<Vec<crate::data::RawKey>>,
    pub(crate) unlabelled_major: Option<UnlabelledOperands>,
    pub(crate) unlabelled_minor: Option<UnlabelledOperands>,
    pub(crate) major_source_indices: Option<Vec<usize>>,
    pub(crate) minor_source_indices: Option<Vec<usize>>,
}

impl BorrowedAxisSource {
    pub(crate) fn freeze(self) -> crate::Result<Option<std::sync::Arc<Self>>> {
        if self.temporal_major.is_none()
            && self.category_keys.is_none()
            && self.unlabelled_major.is_none()
            && self.unlabelled_minor.is_none()
            && self.major_source_indices.is_none()
            && self.minor_source_indices.is_none()
        {
            return Ok(None);
        }
        crate::data::source::source_arc(self).map(Some)
    }
}

/// Frozen supplier-side axis state retained by a winning panel for
/// finalized `Axis::from_panel` and `Ticks::major`/`Ticks::minor` copies.
#[derive(Debug, Clone)]
pub(crate) struct FrozenAxis {
    pub(crate) operands: Option<std::sync::Arc<BorrowedAxisSource>>,
    pub(crate) visible: bool,
    pub(crate) mapping: BorrowedAxisMapping,
    pub(crate) category_count: Option<usize>,
    pub(crate) nonlinear: bool,
    /// None for axes without a minor lattice, otherwise whether its labels
    /// have an explicit format (even when no minor ticks survived clipping).
    pub(crate) minor_format: Option<bool>,
    pub(crate) axis: Axis,
    pub(crate) major_scaled: Option<SharedScaled>,
    pub(crate) minor_scaled: Option<SharedScaled>,
}

impl FrozenAxis {
    pub(crate) fn hidden(
        mapping: BorrowedAxisMapping,
        minor_supported: bool,
        minor_has_format: bool,
    ) -> Self {
        Self {
            operands: None,
            visible: false,
            mapping,
            category_count: None,
            nonlinear: false,
            minor_format: minor_supported.then_some(minor_has_format),
            axis: Axis {
                label: None,
                ticks: Vec::new(),
                minor_ticks: Vec::new(),
                minor_numeric: None,
                tick_labels_visible: false,
                category_labels: crate::coordinates::CategoryLabelSelection::all(),
                explicit_ticks: false,
                assigned_tick_width: None,
                assigned_cells: None,
                source: crate::layout::TickSource::EXACT,
                numeric: None,
                temporal_context: None,
            },
            major_scaled: None,
            minor_scaled: None,
        }
    }

    #[expect(
        clippy::fn_params_excessive_bools,
        clippy::too_many_arguments,
        reason = "assembles one frozen secondary axis from its single measurement capture"
    )]
    pub(crate) fn from_secondary(
        visible: bool,
        mapping: BorrowedAxisMapping,
        minor_supported: bool,
        minor_has_format: bool,
        title: Option<crate::Text>,
        operands: Option<std::sync::Arc<BorrowedAxisSource>>,
        major: Vec<BorrowedSecondaryTick>,
        minor: Vec<BorrowedSecondaryMinorTick>,
        major_numeric: Option<&std::sync::Arc<crate::numeric::set::FormattedSet>>,
        minor_numeric: Option<&std::sync::Arc<crate::numeric::set::FormattedSet>>,
        temporal_context: Option<&crate::Text>,
        source: crate::layout::TickSource,
        explicit_ticks: bool,
    ) -> crate::Result<Self> {
        let detached = |set: Option<&std::sync::Arc<crate::numeric::set::FormattedSet>>| {
            set.map(|set| set.try_copy_detached().map(std::sync::Arc::new))
                .transpose()
        };
        let ticks = crate::data::source::collect_source(major.into_iter().map(|tick| {
            Ok(crate::layout::DisplayTick {
                position: tick.position,
                scaled: Some(tick.scaled),
                label: tick.label,
                quantity: false,
            })
        }))?;
        let mut minor_ticks = Vec::new();
        let mut scaled = Vec::new();
        crate::data::source::reserve_source(&mut minor_ticks, minor.len())?;
        crate::data::source::reserve_source(&mut scaled, minor.len())?;
        for tick in minor {
            minor_ticks.push(crate::layout::AxisTick::new(tick.position, tick.label));
            scaled.push(tick.scaled);
        }
        let minor_scaled = if scaled.is_empty() {
            None
        } else {
            Some(SharedScaled::from_vec(scaled)?)
        };
        Ok(Self {
            operands,
            visible,
            mapping,
            category_count: None,
            nonlinear: false,
            minor_format: minor_supported.then_some(minor_has_format),
            axis: Axis {
                label: title,
                ticks,
                minor_ticks,
                minor_numeric: detached(minor_numeric)?,
                tick_labels_visible: visible,
                category_labels: crate::coordinates::CategoryLabelSelection::all(),
                explicit_ticks,
                assigned_tick_width: None,
                assigned_cells: None,
                source,
                numeric: detached(major_numeric)?,
                temporal_context: temporal_context.map(crate::Text::try_copy).transpose()?,
            },
            major_scaled: None,
            minor_scaled,
        })
    }
}

/// Frozen normalized mapping retained from a supplier secondary axis when borrowed.
#[derive(Debug, Clone)]
pub(crate) struct BorrowedAxisMapping {
    pub(crate) scaled_range: (f64, f64),
    pub(crate) reversed: bool,
    pub(crate) map: Option<crate::coordinates::scale::PiecewiseBreakMap>,
}

/// One frozen major tick from a supplier secondary axis.
#[derive(Debug, Clone)]
pub(crate) struct BorrowedSecondaryTick {
    pub(crate) position: f64,
    pub(crate) scaled: f64,
    pub(crate) label: crate::Text,
}

/// One frozen minor tick from a supplier secondary axis.
#[derive(Debug, Clone)]
pub(crate) struct BorrowedSecondaryMinorTick {
    pub(crate) position: f64,
    pub(crate) scaled: f64,
    pub(crate) label: String,
}

/// Unquantized scalar forward results captured during a borrowed supplier axis measurement.
#[derive(Debug, Default)]
pub(crate) struct AxisScaledCapture {
    pub(crate) major: Vec<f64>,
    pub(crate) minor: Vec<f64>,
}

/// Shared frozen scaled coordinates carried from measurement to panel metadata.
#[derive(Debug, Clone, Default)]
pub(crate) struct CapturedAxisScaled {
    pub(crate) major: Option<SharedScaled>,
    pub(crate) minor: Option<SharedScaled>,
}

/// A complete plot layout: scales, projection, frame, grid, axes.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The data-to-pixel projection.
    pub projection: Projection,
    /// The x-axis.
    pub x_axis: Axis,
    /// The y-axis.
    pub y_axis: Axis,
}

#[cfg(test)]
mod tests;
