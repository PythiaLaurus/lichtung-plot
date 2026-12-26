use std::sync::Arc;

use crate::Error;

use super::{Plot, PlotDescription};
use crate::data::{
    DataColumn, ANNOTATION_VALUES, BAR_INTERVAL_LOWER, BAR_INTERVAL_UPPER, BAR_UNITS, COLOR,
    DISPLAY_MASK, DUMBBELL_RIGHT, FACET_COLUMN, FACET_ROW, FACET_WRAP, GROUP, HIGHLIGHT_CELLS, HUE,
    INTERVAL_LOWER, INTERVAL_UPPER, SERIES, X, Y,
};
use crate::input::{AxisValues, PlotInput};
use crate::layers::{BarPointLayer, GuideSpec, PointLayer};
use crate::layout::AuthoredAxisSpec;
use crate::layout::DisplayTick;
use crate::render::backend::PointStyle;
use crate::spec::{
    AxisScale, BarInput, BarSpacing, Bootstrap, CategoryOrder, ConfidenceIntervalAlgorithm,
    DumbbellEndpoints, ErrorBarKind, HeatmapLayout, HeatmapNullRowAnnotation, HistogramBins,
    HistogramComposite, HistogramStat, LegendPolicy, LegendPosition, LinePathStyle, PlotKind,
    QqLine, RawOverlay, RegressionBand, WaterfallLabels,
};
use crate::{
    plots::{HistogramGeometry, RaincloudGeometry},
    stats::{Bandwidth, Kernel},
    NumericFormat,
};

fn temporal_axis_value(
    value: &crate::coordinates::AxisValue,
) -> Option<(
    crate::coordinates::time::TemporalKind,
    i128,
    Option<&crate::data::TimeZone>,
)> {
    use crate::coordinates::AxisValue;
    match value {
        AxisValue::Date(value) => Some((
            crate::coordinates::time::TemporalKind::Date,
            i128::from(value.days_since_epoch()),
            None,
        )),
        AxisValue::Instant(value) => Some((
            crate::coordinates::time::TemporalKind::Instant,
            value.unix_ns(),
            value.zone(),
        )),
        AxisValue::Duration(value) => Some((
            crate::coordinates::time::TemporalKind::Duration,
            value.nanoseconds(),
            None,
        )),
        AxisValue::Numeric(_) => None,
    }
}

fn temporal_axis_value_at(
    values: &AxisValues,
    index: usize,
) -> Option<(
    crate::coordinates::time::TemporalKind,
    i128,
    Option<&crate::data::TimeZone>,
)> {
    match values {
        AxisValues::Date(dates) => dates.get(index).flatten().map(|day| {
            (
                crate::coordinates::time::TemporalKind::Date,
                i128::from(day.days_since_epoch()),
                None,
            )
        }),
        AxisValues::Instant(times) => times.get(index).flatten().map(|instant| {
            (
                crate::coordinates::time::TemporalKind::Instant,
                instant.unix_ns(),
                instant.zone(),
            )
        }),
        AxisValues::Duration(durations) => durations.get(index).flatten().map(|duration| {
            (
                crate::coordinates::time::TemporalKind::Duration,
                duration.nanoseconds(),
                None,
            )
        }),
        AxisValues::Numeric(_) | AxisValues::Category(_) | AxisValues::Keys(_) => None,
    }
}

fn bar_baseline_temporal_kind(
    baseline: &crate::plots::Baseline,
) -> Option<crate::coordinates::time::TemporalKind> {
    if let Some(value) = baseline.get_constant() {
        return temporal_axis_value(value).map(|(kind, _, _)| kind);
    }
    baseline.get_values().and_then(|values| match values {
        crate::data::QuantityValues::Scalar(value) => {
            temporal_axis_value(value).map(|(kind, _, _)| kind)
        }
        crate::data::QuantityValues::Vector(values) => values.temporal_kind(),
        crate::data::QuantityValues::Keyed(cells) => match cells.values() {
            crate::data::CellValueData::Axis(AxisValues::Date(_)) => {
                Some(crate::coordinates::time::TemporalKind::Date)
            }
            crate::data::CellValueData::Axis(AxisValues::Instant(_)) => {
                Some(crate::coordinates::time::TemporalKind::Instant)
            }
            crate::data::CellValueData::Axis(AxisValues::Duration(_))
            | crate::data::CellValueData::Duration(_) => {
                Some(crate::coordinates::time::TemporalKind::Duration)
            }
            _ => None,
        },
        crate::data::QuantityValues::Matrix(_) => None,
    })
}

fn bar_value_column(input: &BarInput) -> Option<DataColumn<'_>> {
    if let Some(values) = input.numeric_values() {
        return Some(DataColumn::Numeric(values));
    }
    let values = input
        .heights_values()
        .or_else(|| input.spans_values().map(|(_, end)| end))?;
    match values {
        AxisValues::Numeric(values) => Some(DataColumn::Numeric(values)),
        AxisValues::Category(values) => Some(DataColumn::Category(values)),
        AxisValues::Date(values) => Some(DataColumn::Date(values)),
        AxisValues::Instant(values) => Some(DataColumn::Instant(values)),
        AxisValues::Duration(values) => Some(DataColumn::Duration(values)),
        AxisValues::Keys(_) => None,
    }
}

impl PlotInput {
    /// Only a complete pair of generated axes establishes a grid. Ordinary
    /// heatmap records can have the same keys without owning a rectangle.
    pub(crate) fn grid_primary(&self) -> crate::Result<Option<&crate::NumericValues>> {
        use crate::data::BindingGeneration::GridPosition;
        let Self::Heatmap { x, y, fill, .. } = self else {
            return Ok(None);
        };
        // Gathering a subset as records retains the provenance of the
        // positions, but no longer supplies a complete column cycle.
        if x.get_source().generation() != Some(GridPosition)
            || x.vector_source().column_cycle().is_none()
        {
            return Ok(None);
        }
        let origin = fill.get_source();
        for (axis, values) in [(1, x), (0, y)] {
            let source = values.get_source();
            if source.generation() != Some(GridPosition)
                || source.grid_axis() != Some(axis)
                || source.reference() != origin.reference()
                || source.selector() != origin.selector()
                || source.selected_shape() != origin.selected_shape()
            {
                return Err(Error::Data(
                    "grid axes must belong to the same actual rectangle".into(),
                ));
            }
        }
        Ok(Some(fill))
    }

    /// The actual collection-bearing role, independent of its current width.
    pub(crate) fn wide_primary(&self) -> Option<(crate::data::DataRole, &crate::NumericValues)> {
        use crate::data::{BindingGeneration, DataRole};
        let (role, values) = match self {
            Self::LinePath {
                x: AxisValues::Numeric(x),
                y: AxisValues::Numeric(y),
                layout: crate::input::series::PathLayout::Columns(pairing),
                ..
            } => {
                if *pairing == crate::input::paired::Pairing::SharedY {
                    (DataRole::X, x)
                } else {
                    (DataRole::Y, y)
                }
            }
            Self::Scatter {
                y: AxisValues::Numeric(y),
                ..
            }
            | Self::Line {
                y: AxisValues::Numeric(y),
                ..
            } => (DataRole::Y, y),
            Self::Boxplot { value, .. }
            | Self::Violin { value, .. }
            | Self::Ridgeline { value, .. } => (DataRole::Value, value),
            Self::Raincloud { input } => (DataRole::Value, input.samples_input()?.1),
            _ => return None,
        };
        (values.get_source().generation() == Some(BindingGeneration::WideExpansion))
            .then_some((role, values))
    }
}

fn compose_color_text(
    source: Option<String>,
    unit: Option<&crate::units::Unit>,
) -> Result<Option<crate::Text>, Error> {
    let source = source.filter(|source| !source.is_empty());
    match (source, unit) {
        (Some(source), Some(unit)) => unit.display_title(&source).map(Some),
        (Some(source), None) => Ok(Some(crate::Text::new(source))),
        (None, Some(unit)) => unit.display_text("", "").map(Some),
        (None, None) => Ok(None),
    }
}

fn compose_color_title(
    labels: &crate::formatting::Labels,
    source: Option<&str>,
    unit: Option<&crate::units::Unit>,
) -> Result<Option<crate::Text>, Error> {
    let source = match source.filter(|source| !source.is_empty()) {
        Some(raw) => {
            let resolved = labels.resolve_color_source(raw)?;
            (!resolved.is_empty()).then_some(resolved)
        }
        None => None,
    };
    compose_color_text(source, unit)
}

fn omitted_color_title(configured: &crate::Text) -> Result<crate::Text, Error> {
    let text = configured.try_copy_with_source(String::new())?;
    let layout = text
        .get_layout()
        .cloned()
        .unwrap_or_else(crate::text::TextLayout::default)
        .visibility(crate::text::TextVisibility::hidden());
    Ok(text.layout(layout))
}

fn component_color_titles(
    configured: &crate::Text,
    labels: &crate::formatting::Labels,
    values: &[crate::NumericValues],
    scale: &crate::scales::ComponentColorScale,
) -> Result<Vec<crate::Text>, Error> {
    let mut titles = Vec::new();
    titles.try_reserve_exact(scale.arity()).map_err(|error| {
        Error::Render(format!("component color titles allocation: {error}").into())
    })?;
    for index in 0..scale.arity() {
        let value = values.get(index).ok_or_else(|| {
            Error::Render("component color title is missing a scale component".into())
        })?;
        let unit = value.get_unit();
        let base = scale
            .get_labels()
            .get(index)
            .and_then(Option::as_deref)
            .filter(|label| !label.is_empty());
        let automatic = match base {
            Some(base) => compose_color_text(Some(base.to_owned()), unit)?,
            None => compose_color_title(labels, Some(value.raw_name()), unit)?,
        };
        titles.push(match automatic {
            Some(text) => configured.resolve_generated(text)?,
            None => omitted_color_title(configured)?,
        });
    }
    Ok(titles)
}

enum BarBaselineDomain<'a> {
    Constant(crate::coordinates::AxisValue),
    Values(&'a AxisValues),
    Keyed(&'a crate::CellValues),
    None,
}

impl PlotDescription {
    pub(crate) fn text_layouts(&self) -> &crate::text::roles::TextRoles {
        &self.payload.text_layouts
    }

    pub(crate) fn theme_spec(&self) -> Option<&crate::theme::Theme> {
        self.payload.theme.as_deref()
    }

    /// Local choice before the Publication fallback, only for a parentless plot.
    pub(crate) fn standalone_theme_spec(&self) -> Option<&crate::Theme> {
        self.theme_spec().or(self.payload.default_theme.as_deref())
    }

    pub(crate) fn resolve_theme(&self) -> Result<crate::theme::ResolvedTheme, Error> {
        let mut theme = match self.standalone_theme_spec() {
            Some(theme) => theme.resolve(),
            None => crate::theme::Theme::publication().resolve(),
        }?;
        theme.text_layouts = self.payload.text_layouts.clone();
        theme.apply_text_defaults(self.kind());
        Ok(theme)
    }

    /// A confusion grid is indexed by cells. Prediction IDs belong to
    /// the original pairs, even when both domains have the same length.
    pub(crate) fn source_row_map(&self) -> Option<&crate::data::SourceRows> {
        if self.input_ref().confusion().is_some() {
            return None;
        }
        self.bound_row_ids()
    }

    pub(crate) fn bound_row_ids(&self) -> Option<&crate::data::SourceRows> {
        self.payload
            .source_rows
            .as_ref()
            .or_else(|| self.payload.panel_rows.as_ref()?.ids.as_ref())
    }

    /// Internal indexing stays dense. Only externally addressed observations
    /// and diagnostics use the original aligned slot.
    pub(crate) fn observation_slot(&self, local: usize) -> usize {
        self.payload
            .panel_rows
            .as_ref()
            .map_or(local, |panel| panel.slots[local])
    }

    pub(crate) fn observation_index(&self, slot: usize) -> Option<usize> {
        match &self.payload.panel_rows {
            None => (slot < self.row_count()).then_some(slot),
            Some(panel) => panel.slots.iter().position(|&original| original == slot),
        }
    }

    pub(crate) fn configured_source_rows(&self) -> Result<Option<&crate::data::SourceRows>, Error> {
        if let (Some(input), Some(rows)) = (self.input_ref().confusion(), self.bound_row_ids()) {
            let pairs = input.pairs.as_ref().ok_or_else(|| {
                Error::Data("confusion_matrix: source rows require prediction records".into())
            })?;
            if pairs.actual.len() != rows.len() {
                return Err(Error::Data(
                    format!(
                        "confusion_matrix: {} row IDs for {} predictions",
                        rows.len(),
                        pairs.actual.len()
                    )
                    .into(),
                ));
            }
            return Ok(None);
        }
        if let Some(rows) = self.source_row_map() {
            if rows.len() != self.row_count() {
                return Err(Error::Data(
                    format!(
                        "chart source-row map has length {}, but chart data has {} rows",
                        rows.len(),
                        self.row_count()
                    )
                    .into(),
                ));
            }
        }
        Ok(self.source_row_map())
    }

    pub(crate) fn has_raw_key_axis(&self) -> bool {
        matches!(
            self.payload.input.as_ref(),
            PlotInput::Line {
                y: AxisValues::Keys(_),
                ..
            } | PlotInput::Trajectory {
                x: AxisValues::Keys(_),
                ..
            } | PlotInput::Trajectory {
                y: AxisValues::Keys(_),
                ..
            } | PlotInput::Errorbar {
                x: AxisValues::Keys(_),
                ..
            } | PlotInput::Errorbar {
                y: AxisValues::Keys(_),
                ..
            } | PlotInput::Step {
                x: AxisValues::Keys(_),
                ..
            } | PlotInput::LinePath {
                x: AxisValues::Keys(_),
                ..
            } | PlotInput::LinePath {
                y: AxisValues::Keys(_),
                ..
            }
        )
    }

    /// Group position axis in producer order. Category and raw-key variables
    /// retain a categorical domain regardless of the declared setting.
    pub(crate) fn native_positions(&self) -> Option<(&AxisValues, usize)> {
        let (positions, mut logical) = self.input_ref().positions()?;
        if self.kind == PlotKind::Violin
            && self.payload.violin.orientation == crate::coordinates::Orientation::Horizontal
        {
            logical = 1;
        }
        (self.payload.native_scale
            && !matches!(
                positions.values(),
                AxisValues::Category(_) | AxisValues::Keys(_)
            ))
        .then_some((positions.values(), logical))
    }

    pub(crate) fn boxplot_spec(&self) -> &crate::spec::BoxplotSpec {
        &self.payload.boxplot
    }

    pub(crate) fn boxplot_summary_input(&self) -> Option<&crate::plots::BoxSummary> {
        match self.payload.input.as_ref() {
            PlotInput::BoxplotSummary { summary, .. } => Some(summary),
            _ => None,
        }
    }

    pub(crate) fn boxenplot_spec(&self) -> &crate::spec::BoxenplotSpec {
        &self.payload.boxenplot
    }

    pub(crate) fn boxenplot_summary_input(&self) -> Option<&crate::plots::LetterValues> {
        match self.payload.input.as_ref() {
            PlotInput::BoxenplotSummary { summary, .. } => Some(summary),
            _ => None,
        }
    }

    pub(crate) fn violin_spec(&self) -> &crate::spec::ViolinSpec {
        &self.payload.violin
    }

    pub(crate) fn violin_orientation(&self) -> crate::coordinates::Orientation {
        self.payload.violin.orientation
    }

    pub(crate) fn violin_curves_input(&self) -> Option<&crate::plots::DensityProfiles> {
        match self.payload.input.as_ref() {
            PlotInput::ViolinCurves { profiles, .. } => Some(profiles),
            _ => None,
        }
    }

    pub(crate) fn ridgeline_spec(&self) -> &crate::spec::RidgelineSpec {
        &self.payload.ridgeline
    }

    pub(crate) fn errorbar_spec(&self) -> &crate::spec::ErrorbarSpec {
        &self.payload.errorbar
    }

    pub(crate) fn errorbar_arms(&self) -> Option<&crate::data::ErrorArms> {
        match self.payload.input.as_ref() {
            PlotInput::Errorbar { arms, .. } => Some(arms),
            _ => None,
        }
    }

    pub(crate) fn ridgeline_curves_input(&self) -> Option<&crate::plots::DensityProfiles> {
        match self.payload.input.as_ref() {
            PlotInput::RidgelineCurves { profiles, .. } => Some(profiles),
            _ => None,
        }
    }

    pub(crate) fn supplied_profiles_input(&self) -> Option<&crate::plots::DensityProfiles> {
        match self.payload.input.as_ref() {
            PlotInput::ViolinCurves { profiles, .. }
            | PlotInput::RidgelineCurves { profiles, .. } => Some(profiles),
            _ => None,
        }
    }

    pub(crate) fn profile_normalization(&self) -> crate::plots::ViolinNormalization {
        if self.kind == PlotKind::Ridgeline {
            self.payload.ridgeline.normalization
        } else {
            self.payload.violin.normalization
        }
    }

    pub(crate) fn profile_scope(&self) -> &crate::stats::DistributionScope {
        if self.kind == PlotKind::Ridgeline {
            &self.payload.ridgeline.profile_scope
        } else {
            &self.payload.violin.profile_scope
        }
    }

    pub(crate) fn profile_grid_scope(&self) -> &crate::stats::DistributionScope {
        if self.kind == PlotKind::Ridgeline {
            self.payload.ridgeline.effective_grid_scope()
        } else {
            self.payload.violin.effective_grid_scope()
        }
    }

    pub(crate) fn profile_grid_scope_explicit(&self) -> Option<&crate::stats::DistributionScope> {
        if self.kind == PlotKind::Ridgeline {
            self.payload.ridgeline.grid_scope.as_ref()
        } else {
            self.payload.violin.grid_scope.as_ref()
        }
    }

    pub(crate) fn profile_series_order(&self) -> Option<&[String]> {
        if self.kind == PlotKind::Ridgeline {
            self.payload.ridgeline.series_order.as_deref()
        } else {
            self.payload.violin.series_order.as_deref()
        }
    }

    pub(crate) fn temporal_axis_values(&self, x: bool) -> Option<&AxisValues> {
        if let Some((axis, side)) = self.native_positions() {
            if x == (side == 0) && axis.temporal_kind().is_some() {
                return Some(axis);
            }
        }
        if let PlotInput::Bar { input, .. } | PlotInput::HorizontalBar { input, .. } =
            self.payload.input.as_ref()
        {
            let value_side = usize::from(!matches!(
                self.kind(),
                PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
            ));
            if x == (value_side == 0) {
                if let Some(values) = input.temporal_axis_values() {
                    return Some(values);
                }
            }
        }
        let axis = match (self.payload.input.as_ref(), x) {
            (PlotInput::PartialDependence(input), true) => &input.grid,
            (PlotInput::Stackplot(input), true) => &input.x,
            (
                PlotInput::Horizon { x, .. }
                | PlotInput::Area { x, .. }
                | PlotInput::Ribbon { x, .. }
                | PlotInput::FillBetween { x, .. },
                is_x,
            ) if is_x
                == (self.payload.fill_orientation == crate::coordinates::Orientation::Vertical) =>
            {
                x
            }
            (PlotInput::Stairs { edges, .. }, is_x)
                if is_x
                    == (self.payload.stairs_orientation
                        == crate::coordinates::Orientation::Vertical) =>
            {
                edges
            }
            (
                PlotInput::Scatter { x, .. }
                | PlotInput::Errorbar { x, .. }
                | PlotInput::Line { x, .. }
                | PlotInput::Step { x, .. }
                | PlotInput::SummaryLine { x, .. }
                | PlotInput::Trajectory { x, .. }
                | PlotInput::LinePath { x, .. },
                true,
            ) => x,
            (
                PlotInput::Scatter { y, .. }
                | PlotInput::Errorbar { y, .. }
                | PlotInput::Line { y, .. }
                | PlotInput::Trajectory { y, .. }
                | PlotInput::LinePath { y, .. },
                false,
            ) => y,
            (
                PlotInput::Stem {
                    position,
                    orientation: crate::coordinates::Orientation::Vertical,
                    ..
                },
                true,
            )
            | (
                PlotInput::Stem {
                    position,
                    orientation: crate::coordinates::Orientation::Horizontal,
                    ..
                },
                false,
            ) => position,
            (
                PlotInput::Rugplot {
                    values,
                    side: crate::coordinates::AxisSide::Bottom | crate::coordinates::AxisSide::Top,
                },
                true,
            )
            | (
                PlotInput::Rugplot {
                    values,
                    side: crate::coordinates::AxisSide::Left | crate::coordinates::AxisSide::Right,
                },
                false,
            ) => values,
            (input @ PlotInput::Eventplot { .. }, x) => input.event_axis(usize::from(!x))?,
            (input @ PlotInput::Timeline { .. }, x) => input.timeline_axis(usize::from(!x))?,
            (PlotInput::Ohlc { time, .. }, true) => time,
            _ => return None,
        };
        axis.temporal_kind().map(|_| axis)
    }

    pub(crate) fn temporal_axis_kind(
        &self,
        x: bool,
    ) -> Option<crate::coordinates::time::TemporalKind> {
        if let Some(kind) = self.bar_temporal_kind(x) {
            return Some(kind);
        }
        if let Some(kind) = self.payload.input.timeline_temporal_kind(x) {
            return Some(kind);
        }
        if let Some(kind) = self
            .temporal_axis_values(x)
            .and_then(AxisValues::temporal_kind)
        {
            return Some(kind);
        }
        if self.kind() == PlotKind::Drawing {
            let spec = if x {
                self.x_axis_spec()
            } else {
                self.y_axis_spec()
            };
            if let Some(win) = &spec.temporal_window {
                return Some(win.kind());
            }
            if let Some(ticks) = &spec.temporal_exact_ticks {
                if let Some(kind) = ticks.first().and_then(|t| t.position.temporal_kind()) {
                    return Some(kind);
                }
            }
            let target_axis = if x {
                crate::coordinates::AxisRef::X
            } else {
                crate::coordinates::AxisRef::Y
            };
            for entry in self.added_layers_spec() {
                if !entry.visible() {
                    continue;
                }
                match &entry.content {
                    crate::builder::AddedLayerContent::Authored(layer) => {
                        let mut found = None;
                        if layer.stat.is_some() {
                            if let Some(crate::elements::overlay::AxisDomainKind::Temporal(k)) =
                                layer.stat_axis_kind(x, &target_axis)
                            {
                                return Some(k);
                            }
                            continue;
                        }
                        let _ = layer.visit_axis_values(x, &target_axis, |col, _| {
                            if found.is_none() {
                                found = col.temporal_kind();
                            }
                            Ok(())
                        });
                        if let Some(k) = found {
                            return Some(k);
                        }
                    }
                    crate::builder::AddedLayerContent::Scientific(sci) => {
                        let assigned = if x {
                            entry.content.x_axis()
                        } else {
                            entry.content.y_axis()
                        };
                        if matches!(
                            assigned,
                            Some(crate::coordinates::AxisRef::Secondary { .. })
                        ) {
                            continue;
                        }
                        if let Some(k) = sci.source.temporal_axis_kind(x) {
                            return Some(k);
                        }
                    }
                }
            }
        }
        None
    }

    /// Observe both `start` and `end` (or exact `start + duration`), and on Y both
    /// `lane_lower` and exact `lane_lower + lane_height`, into `TemporalDomainCollector`.
    #[expect(
        clippy::too_many_lines,
        reason = "temporal timeline domain discovery handles endpoints and duration offsets for both axes in one pass"
    )]
    pub(crate) fn observe_timeline_temporal_domain(
        &self,
        side: usize,
        selected: Option<&[usize]>,
        include_bounds: bool,
        collector: &mut crate::coordinates::time::TemporalDomainCollector,
        axis_name: &str,
    ) -> crate::Result<bool> {
        use crate::coordinates::time::TemporalKind;
        use crate::input::timeline::TimelineSpanInput;

        let PlotInput::Timeline {
            start,
            span,
            lane_extent,
            ..
        } = self.payload.input.as_ref()
        else {
            return Ok(false);
        };

        let day_ns: i128 = 86_400_000_000_000;
        let observe_start_plus_duration =
            |base: &AxisValues,
             durations: &AxisValues,
             role_label: &str,
             collector: &mut crate::coordinates::time::TemporalDomainCollector|
             -> crate::Result<bool> {
                let Some(kind) = base.temporal_kind() else {
                    return Ok(false);
                };
                let AxisValues::Duration(durs) = durations else {
                    return Err(Error::Data(
                    format!("timeline {role_label} on a temporal axis requires exact duration values")
                        .into(),
                ));
                };
                let observed = collector.observe_axis_values(
                    base,
                    selected,
                    None,
                    include_bounds,
                    axis_name,
                )?;
                if kind == TemporalKind::Duration {
                    collector.duration_unit.get_or_insert(durs.unit());
                }
                if !include_bounds {
                    return Ok(observed);
                }
                if base.len() != durs.len() {
                    return Err(Error::Data(
                        format!("timeline {role_label} length mismatch").into(),
                    ));
                }
                let iter_len = selected.map_or(base.len(), <[usize]>::len);
                for pos in 0..iter_len {
                    crate::operation::check()?;
                    let slot = selected.map_or(pos, |slots| slots[pos]);
                    if slot >= base.len() {
                        continue;
                    }
                    let Some((_, base_raw, _)) = temporal_axis_value_at(base, slot) else {
                        continue;
                    };
                    let Some(dur) = durs.get(slot).flatten() else {
                        continue;
                    };
                    let d_ns = dur.nanoseconds();
                    if d_ns < 0 {
                        // Preserve source-row diagnostic in PreparedTimeline::new without overflowing here.
                        continue;
                    }
                    match kind {
                        TemporalKind::Instant | TemporalKind::Duration => {
                            if let Some(end) = base_raw.checked_add(d_ns) {
                                collector.observe_exact(kind, end, None, axis_name)?;
                            }
                        }
                        TemporalKind::Date => {
                            if d_ns % day_ns == 0 {
                                if let Some(end) = base_raw.checked_add(d_ns / day_ns) {
                                    collector.observe_exact(kind, end, None, axis_name)?;
                                }
                            } else {
                                let floor = d_ns.div_euclid(day_ns);
                                let ceil = floor + i128::from(d_ns.rem_euclid(day_ns) != 0);
                                if let Some(lo) = base_raw.checked_add(floor) {
                                    collector.observe_exact(kind, lo, None, axis_name)?;
                                }
                                if let Some(hi) = base_raw.checked_add(ceil) {
                                    collector.observe_exact(kind, hi, None, axis_name)?;
                                }
                            }
                        }
                    }
                }
                Ok(true)
            };

        if side == 0 {
            match span {
                TimelineSpanInput::End(end) => {
                    let a = collector.observe_axis_values(
                        start,
                        selected,
                        None,
                        include_bounds,
                        axis_name,
                    )?;
                    let b = collector.observe_axis_values(
                        end,
                        selected,
                        None,
                        include_bounds,
                        axis_name,
                    )?;
                    Ok(a || b)
                }
                TimelineSpanInput::Duration(duration) => {
                    observe_start_plus_duration(start, duration, "duration", collector)
                }
            }
        } else if let Some(extent) = lane_extent {
            observe_start_plus_duration(&extent.lower, &extent.height, "lane_height", collector)
        } else {
            Ok(false)
        }
    }

    fn bar_value_side(&self) -> Option<usize> {
        matches!(self.kind(), PlotKind::Bar | PlotKind::HorizontalBar).then(|| {
            usize::from(!matches!(
                self.kind(),
                PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
            ))
        })
    }

    fn bar_temporal_kind(&self, x: bool) -> Option<crate::coordinates::time::TemporalKind> {
        let value_side = self.bar_value_side()?;
        if x != (value_side == 0) {
            return None;
        }
        let input = self.bar_input()?;
        match &input.source {
            crate::spec::BarSource::Spans { start, end, .. } => {
                start.temporal_kind().or_else(|| end.temporal_kind())
            }
            crate::spec::BarSource::Heights { values, .. } => {
                if let Some(kind) = self
                    .bar_baseline_spec()
                    .and_then(bar_baseline_temporal_kind)
                {
                    return Some(kind);
                }
                values.temporal_kind()
            }
            _ => None,
        }
    }

    #[expect(
        clippy::too_many_lines,
        clippy::type_complexity,
        reason = "temporal bar domain discovery handles constant, vector, keyed and missing baselines in one pass"
    )]
    pub(crate) fn observe_bar_temporal_domain(
        &self,
        side: usize,
        selected: Option<&[usize]>,
        collector: &mut crate::coordinates::time::TemporalDomainCollector,
        axis_name: &str,
    ) -> crate::Result<bool> {
        use crate::coordinates::time::TemporalKind;
        let Some(value_side) = self.bar_value_side() else {
            return Ok(false);
        };
        if side != value_side {
            return Ok(false);
        }
        let Some(input) = self.bar_input() else {
            return Ok(false);
        };
        match &input.source {
            crate::spec::BarSource::Spans { start, end, .. } => {
                let a = collector.observe_axis_values(start, selected, None, true, axis_name)?;
                let b = collector.observe_axis_values(end, selected, None, true, axis_name)?;
                Ok(a || b)
            }
            crate::spec::BarSource::Heights { values, .. } => {
                let AxisValues::Duration(durations) = values else {
                    if self.bar_temporal_kind(side == 0).is_some() {
                        return Err(Error::Data(
                            "bar heights on a time value axis require exact duration deltas".into(),
                        ));
                    }
                    return Ok(false);
                };
                collector.duration_unit.get_or_insert(durations.unit());
                let baseline = self.bar_baseline_spec();
                let domain = match baseline.and_then(|baseline| {
                    if let Some(value) = baseline.get_constant() {
                        return Some(BarBaselineDomain::Constant(value.clone()));
                    }
                    baseline.get_values().map(|values| match values {
                        crate::data::QuantityValues::Scalar(value) => {
                            BarBaselineDomain::Constant(value.clone())
                        }
                        crate::data::QuantityValues::Vector(values) => {
                            BarBaselineDomain::Values(values)
                        }
                        crate::data::QuantityValues::Keyed(cells) => {
                            BarBaselineDomain::Keyed(cells)
                        }
                        crate::data::QuantityValues::Matrix(_) => BarBaselineDomain::None,
                    })
                }) {
                    Some(domain) => domain,
                    None => BarBaselineDomain::None,
                };
                let mut observe = |kind: TemporalKind,
                                   raw: i128,
                                   zone: Option<&crate::data::TimeZone>|
                 -> crate::Result<()> {
                    collector.observe_exact(kind, raw, zone, axis_name)
                };
                let day_ns: i128 = 86_400_000_000_000;
                let add_height = |kind: TemporalKind,
                                  baseline_raw: i128,
                                  height_ns: i128,
                                  observe: &mut dyn FnMut(
                    TemporalKind,
                    i128,
                    Option<&crate::data::TimeZone>,
                ) -> crate::Result<()>|
                 -> crate::Result<()> {
                    match kind {
                        TemporalKind::Instant | TemporalKind::Duration => {
                            let end = baseline_raw.checked_add(height_ns).ok_or_else(|| {
                                Error::Data(
                                    "bar temporal height endpoint overflows exact range".into(),
                                )
                            })?;
                            observe(kind, end, None)
                        }
                        TemporalKind::Date => {
                            if height_ns % day_ns == 0 {
                                let days = height_ns / day_ns;
                                let end = baseline_raw.checked_add(days).ok_or_else(|| {
                                    Error::Data(
                                        "bar date height endpoint overflows exact days".into(),
                                    )
                                })?;
                                observe(kind, end, None)
                            } else {
                                let floor = height_ns.div_euclid(day_ns);
                                let ceil = floor + i128::from(height_ns.rem_euclid(day_ns) != 0);
                                observe(kind, baseline_raw + floor, None)?;
                                observe(kind, baseline_raw + ceil, None)
                            }
                        }
                    }
                };
                let rows: Vec<usize> = match selected {
                    Some(slots) => slots.to_vec(),
                    None => (0..durations.len()).collect(),
                };
                match domain {
                    BarBaselineDomain::Constant(value) => {
                        let (kind, base_raw, zone) =
                            temporal_axis_value(&value).ok_or_else(|| {
                                Error::Data(
                                    "bar heights on a time value axis require a temporal baseline"
                                        .into(),
                                )
                            })?;
                        observe(kind, base_raw, zone)?;
                        for index in rows {
                            let Some(height) = durations.get(index).flatten() else {
                                continue;
                            };
                            add_height(kind, base_raw, height.nanoseconds(), &mut observe)?;
                        }
                        Ok(true)
                    }
                    BarBaselineDomain::Values(values) => {
                        let Some(kind) = values.temporal_kind() else {
                            return Err(Error::Data(
                                "bar heights on a time value axis require a temporal baseline"
                                    .into(),
                            ));
                        };
                        if values.len() != durations.len() {
                            return Err(Error::Data(
                                "bar temporal baseline/height length mismatch".into(),
                            ));
                        }
                        for index in rows {
                            let Some((_, base_raw, zone)) = temporal_axis_value_at(values, index)
                            else {
                                continue;
                            };
                            let Some(height) = durations.get(index).flatten() else {
                                continue;
                            };
                            observe(kind, base_raw, zone)?;
                            add_height(kind, base_raw, height.nanoseconds(), &mut observe)?;
                        }
                        Ok(true)
                    }
                    BarBaselineDomain::Keyed(cells) => {
                        let (kind, raw_values): (
                            TemporalKind,
                            Vec<(i128, Option<&crate::data::TimeZone>)>,
                        ) = match cells.values() {
                            crate::data::CellValueData::Axis(AxisValues::Date(dates)) => (
                                TemporalKind::Date,
                                dates
                                    .iter()
                                    .flatten()
                                    .map(|day| (i128::from(day.days_since_epoch()), None))
                                    .collect(),
                            ),
                            crate::data::CellValueData::Axis(AxisValues::Instant(times)) => (
                                TemporalKind::Instant,
                                times
                                    .iter()
                                    .flatten()
                                    .map(|instant| (instant.unix_ns(), instant.zone()))
                                    .collect(),
                            ),
                            crate::data::CellValueData::Axis(AxisValues::Duration(vals)) => (
                                TemporalKind::Duration,
                                vals.iter()
                                    .flatten()
                                    .map(|duration| (duration.nanoseconds(), None))
                                    .collect(),
                            ),
                            crate::data::CellValueData::Duration(vals) => (
                                TemporalKind::Duration,
                                vals.iter()
                                    .flatten()
                                    .map(|duration| (duration.nanoseconds(), None))
                                    .collect(),
                            ),
                            _ => {
                                return Err(Error::Data(
                                    "bar keyed temporal baseline requires temporal values".into(),
                                ))
                            }
                        };
                        let mut heights = Vec::new();
                        for &index in &rows {
                            if let Some(height) = durations.get(index).flatten() {
                                heights.push(height.nanoseconds());
                            }
                        }
                        if heights.is_empty() {
                            return Ok(true);
                        }
                        let min_height = *heights.iter().min().expect("nonempty");
                        let max_height = *heights.iter().max().expect("nonempty");
                        let (mut min_base, mut max_base) = (i128::MAX, i128::MIN);
                        for (raw, zone) in raw_values {
                            observe(kind, raw, zone)?;
                            min_base = min_base.min(raw);
                            max_base = max_base.max(raw);
                        }
                        if min_base <= max_base {
                            add_height(kind, min_base, min_height, &mut observe)?;
                            add_height(kind, max_base, max_height, &mut observe)?;
                        }
                        Ok(true)
                    }
                    BarBaselineDomain::None => {
                        observe(TemporalKind::Duration, 0, None)?;
                        for index in rows {
                            let Some(height) = durations.get(index).flatten() else {
                                continue;
                            };
                            observe(TemporalKind::Duration, height.nanoseconds(), None)?;
                        }
                        Ok(true)
                    }
                }
            }
            _ => Ok(false),
        }
    }

    pub(crate) fn secondary_axis_temporal_kind(
        &self,
        side: crate::coordinates::AxisSide,
        index: usize,
    ) -> Option<crate::coordinates::time::TemporalKind> {
        let sec = self
            .secondary_axes_spec()
            .iter()
            .filter(|s| s.side() == side)
            .nth(index)?;
        if sec.is_converted() {
            return None;
        }
        let opts = sec.get_options();
        if let Some(win) = &opts.temporal_window {
            return Some(win.kind());
        }
        if let Some(ticks) = &opts.temporal_exact_ticks {
            if let Some(k) = ticks.first().and_then(|t| t.position.temporal_kind()) {
                return Some(k);
            }
        }
        let target = crate::coordinates::AxisRef::Secondary { side, index };
        let horiz = side.is_horizontal();
        for entry in self.added_layers_spec() {
            if !entry.visible() {
                continue;
            }
            match &entry.content {
                crate::builder::AddedLayerContent::Authored(layer) => {
                    let mut found = None;
                    if layer.stat.is_some() {
                        if let Some(crate::elements::overlay::AxisDomainKind::Temporal(k)) =
                            layer.stat_axis_kind(horiz, &target)
                        {
                            return Some(k);
                        }
                        continue;
                    }
                    let _ = layer.visit_axis_values(horiz, &target, |col, _| {
                        if found.is_none() {
                            found = col.temporal_kind();
                        }
                        Ok(())
                    });
                    if let Some(k) = found {
                        return Some(k);
                    }
                }
                crate::builder::AddedLayerContent::Scientific(sci) => {
                    let assigned = if horiz {
                        entry.content.x_axis()
                    } else {
                        entry.content.y_axis()
                    };
                    if assigned != Some(&target) {
                        continue;
                    }
                    if let Some(k) = sci.source.temporal_axis_kind(horiz) {
                        return Some(k);
                    }
                }
            }
        }
        None
    }

    pub(crate) fn validate_primary_temporal_spec(
        &self,
        side: usize,
        kind: Option<crate::coordinates::time::TemporalKind>,
    ) -> Result<Option<(i128, i128)>, Error> {
        let is_x = side == 0;
        let axis_name = if is_x { "x-axis" } else { "y-axis" };
        let spec = if is_x {
            self.x_axis_spec()
        } else {
            self.y_axis_spec()
        };
        let Some(kind) = kind else {
            if let Some(window) = &spec.temporal_window {
                return Err(Error::Data(
                    format!(
                        "{axis_name}: {} limits cannot be applied to a non-temporal axis",
                        window.kind().label()
                    )
                    .into(),
                ));
            }
            if let Some(ticks) = &spec.temporal_exact_ticks {
                let tick_kind = ticks
                    .first()
                    .map_or("temporal", |tick| tick.position.type_name());
                return Err(Error::Data(
                    format!(
                        "{axis_name}: {tick_kind} exact ticks cannot be applied to a non-temporal axis"
                    )
                    .into(),
                ));
            }
            if spec.time_generation.is_some() {
                return Err(Error::Data(
                    format!("{axis_name}: TimeTicks cannot be applied to a non-temporal axis")
                        .into(),
                ));
            }
            return Ok(None);
        };
        if spec.format.is_some() {
            return Err(Error::Data(
                format!(
                    "{axis_name}: NumericFormat cannot be applied to a {} axis; use TimeTicks with TimeFormat",
                    kind.label()
                )
                .into(),
            ));
        }
        if !spec.generation.is_automatic() {
            return Err(Error::Data(
                format!(
                    "{axis_name}: numeric TickGeneration cannot be applied to a {} axis; use TimeTicks",
                    kind.label()
                )
                .into(),
            ));
        }
        if spec.window.is_some() {
            return Err(Error::Data(
                format!(
                    "{axis_name}: numeric limits cannot be applied to a {} axis",
                    kind.label()
                )
                .into(),
            ));
        }
        if spec.exact_ticks.is_some() {
            return Err(Error::Data(
                format!(
                    "{axis_name}: numeric exact ticks cannot be applied to a {} axis",
                    kind.label()
                )
                .into(),
            ));
        }
        if let Some(policy) = &spec.time_generation {
            policy.validate_for(kind, axis_name)?;
        }
        let explicit_window = match &spec.temporal_window {
            Some(window) => {
                if window.kind() != kind {
                    return Err(Error::Data(
                        format!(
                            "{axis_name}: {} limits do not match {} axis",
                            window.kind().label(),
                            kind.label()
                        )
                        .into(),
                    ));
                }
                window.validate(axis_name)?;
                Some(window.exact_pair())
            }
            None => None,
        };
        Ok(explicit_window)
    }

    pub(crate) fn prepared_temporal_axis(
        &self,
        side: usize,
    ) -> Result<Option<crate::coordinates::time::PreparedTemporalAxis>, Error> {
        let (collector, explicit_window) =
            crate::orchestrator::scientific_overlay::collect_primary_temporal_domain(
                self,
                side,
                None,
                None,
                None,
                &[],
            )?;
        collector.build(explicit_window)
    }

    pub(crate) fn row_count(&self) -> usize {
        self.payload.input.len()
    }

    pub(crate) fn series_values(&self) -> Option<&crate::CategoryValues> {
        self.payload
            .input
            .required_series()
            .or_else(|| {
                self.bar_input()
                    .and_then(|input| input.matrix())
                    .map(|matrix| &matrix.expanded_series)
            })
            .or(self.payload.series.as_ref())
    }

    pub(crate) fn group_values(&self) -> Option<&crate::CategoryValues> {
        self.payload
            .input
            .required_group()
            .or(self.payload.group.as_ref())
    }

    fn color_values(&self) -> Option<&crate::NumericValues> {
        self.payload.input.continuous_color()
    }

    pub(crate) fn beeswarm_fixed_color(&self) -> Option<crate::Color> {
        match self.payload.input.as_ref() {
            PlotInput::Beeswarm {
                color: Some(crate::scales::ColorSource::Fixed(color)),
                ..
            } => Some(*color),
            _ => None,
        }
    }

    pub(crate) fn x_col(&self) -> Option<&'static str> {
        (!self.is_function_curve() && self.payload.input.x_name().is_some()).then_some(X)
    }

    pub(crate) fn y_col(&self) -> Option<&'static str> {
        (!self.is_function_curve() && self.payload.input.y_name().is_some()).then_some(Y)
    }

    pub(crate) fn hue_col(&self) -> Option<&'static str> {
        if self.kind.uses_unified_series() {
            self.series_values().map(|_| SERIES)
        } else {
            self.payload.hue.as_ref().map(|_| HUE)
        }
    }

    pub(crate) fn hue_name(&self) -> Option<&str> {
        if self.kind.uses_unified_series() {
            self.series_values().map(crate::CategoryValues::name)
        } else {
            self.payload.hue.as_ref().map(crate::CategoryValues::name)
        }
    }

    pub(crate) fn hue_field(&self) -> Option<crate::data::category::RawField> {
        if self.kind.uses_unified_series() {
            self.series_values().map(crate::CategoryValues::raw_field)
        } else {
            self.payload
                .hue
                .as_ref()
                .map(crate::CategoryValues::raw_field)
        }
    }

    pub(crate) fn group_col(&self) -> Option<&'static str> {
        if self.kind.uses_unified_series() {
            self.series_values().map(|_| SERIES)
        } else {
            self.group_values().map(|_| GROUP)
        }
    }

    pub(crate) fn group_name(&self) -> Option<&str> {
        if self.kind.uses_unified_series() {
            self.series_values().map(crate::CategoryValues::name)
        } else {
            self.group_values().map(crate::CategoryValues::name)
        }
    }

    pub(crate) fn color_col(&self) -> Option<&'static str> {
        self.color_values().map(|_| COLOR)
    }

    pub(crate) fn data_column(&self, key: &str) -> Option<DataColumn<'_>> {
        if key == X {
            return self.x_data_column();
        }
        if key == Y {
            return self.y_data_column();
        }
        match key {
            HUE => self.payload.hue.as_ref().map(DataColumn::Category),
            GROUP => self.group_values().map(DataColumn::Category),
            SERIES => self.series_values().map(DataColumn::Category),
            COLOR => self.color_values().map(DataColumn::Numeric),
            HIGHLIGHT_CELLS => self
                .payload
                .highlight_cells
                .as_ref()
                .map(DataColumn::Boolean),
            DISPLAY_MASK => self
                .payload
                .display_mask
                .as_ref()
                .map(|mask| DataColumn::Boolean(&mask.aligned)),
            ANNOTATION_VALUES => match self.annotation_values_spec()? {
                crate::AnnotationValues::Numeric(values) => Some(DataColumn::Numeric(values)),
                crate::AnnotationValues::Text(_) => None,
            },
            INTERVAL_LOWER => self
                .drawable_bounds()
                .map(|bounds| DataColumn::Numeric(bounds.lower())),
            INTERVAL_UPPER => self
                .drawable_bounds()
                .map(|bounds| DataColumn::Numeric(bounds.upper())),
            BAR_INTERVAL_LOWER => self
                .bar_input()
                .and_then(BarInput::bounds)
                .map(|bounds| DataColumn::Numeric(bounds.lower())),
            BAR_INTERVAL_UPPER => self
                .bar_input()
                .and_then(BarInput::bounds)
                .map(|bounds| DataColumn::Numeric(bounds.upper())),
            BAR_UNITS => self
                .bar_input()
                .and_then(BarInput::error_bar)
                .and_then(|error_bar| match error_bar.kind() {
                    ErrorBarKind::ConfidenceInterval(interval) => match &interval.algorithm {
                        ConfidenceIntervalAlgorithm::Bootstrap(Bootstrap {
                            units: Some(units),
                            ..
                        }) => Some(DataColumn::Category(units)),
                        ConfidenceIntervalAlgorithm::Bootstrap(Bootstrap {
                            units: None, ..
                        })
                        | ConfidenceIntervalAlgorithm::StudentT => None,
                    },
                    ErrorBarKind::Hidden
                    | ErrorBarKind::StandardDeviation(_)
                    | ErrorBarKind::PercentileInterval(_)
                    | ErrorBarKind::StandardError(_)
                    | ErrorBarKind::Function(_) => None,
                }),
            DUMBBELL_RIGHT => match self.payload.input.as_ref() {
                PlotInput::Dumbbell { right, .. } => Some(DataColumn::Numeric(right)),
                _ => None,
            },
            FACET_ROW => self
                .payload
                .facet
                .as_ref()
                .and_then(crate::layout::FacetSpec::row_values)
                .map(DataColumn::Category),
            FACET_COLUMN => self
                .payload
                .facet
                .as_ref()
                .and_then(crate::layout::FacetSpec::column_values)
                .map(DataColumn::Category),
            FACET_WRAP => self
                .payload
                .facet
                .as_ref()
                .and_then(crate::layout::FacetSpec::wrap_values)
                .map(DataColumn::Category),
            _ => self
                .payload
                .facet
                .as_ref()
                .and_then(|facet| facet.values().find(|values| values.name() == key))
                .map(DataColumn::Category)
                .or_else(|| match self.payload.input.as_ref() {
                    PlotInput::Matrix { variables } => variables
                        .columns()
                        .find(|values| values.raw_name() == key)
                        .map(DataColumn::Numeric),
                    _ => None,
                }),
        }
    }

    // Resolve the renderer's private input slot through its actual family
    // declaration. These are the original scientific roles, not axis aliases.
    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive column-role lookup across all closed plot families"
    )]
    pub(crate) fn column_role(&self, key: &str) -> Option<crate::data::DataRole> {
        use crate::data::DataRole as Role;
        use crate::plots::PlotKind;
        Some(match key {
            X => match self.kind() {
                PlotKind::Histogram | PlotKind::Ecdf => Role::Samples,
                PlotKind::Stem => match self.stem_orientation_spec() {
                    crate::coordinates::Orientation::Vertical => Role::Position,
                    crate::coordinates::Orientation::Horizontal => Role::Value,
                },
                PlotKind::Strip => match self.strip_orientation_spec() {
                    crate::coordinates::Orientation::Vertical => Role::Category,
                    crate::coordinates::Orientation::Horizontal => Role::Value,
                },
                PlotKind::Density if self.is_supplied_density() => Role::X,
                PlotKind::Density
                | PlotKind::Qq
                | PlotKind::Beeswarm
                | PlotKind::Rugplot
                | PlotKind::StageFunnel => Role::Value,
                PlotKind::Eventplot => self.event_axis_role(0),
                PlotKind::Dotplot => self.dotplot_axis_role(0)?,
                PlotKind::Timeline => Role::Start,
                PlotKind::Ohlc => Role::Time,
                PlotKind::PointInterval | PlotKind::Forest | PlotKind::Coefficient => {
                    Role::Estimate
                }
                PlotKind::Interaction => Role::Condition,
                PlotKind::Dumbbell
                | PlotKind::Bar
                | PlotKind::HorizontalBar
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar
                | PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Raincloud
                | PlotKind::Waterfall => Role::Category,
                _ => Role::X,
            },
            Y => match self.kind() {
                PlotKind::PointInterval | PlotKind::Beeswarm => Role::Category,
                PlotKind::StageFunnel => Role::Stage,
                PlotKind::Stem => match self.stem_orientation_spec() {
                    crate::coordinates::Orientation::Vertical => Role::Value,
                    crate::coordinates::Orientation::Horizontal => Role::Position,
                },
                PlotKind::Strip => match self.strip_orientation_spec() {
                    crate::coordinates::Orientation::Vertical => Role::Value,
                    crate::coordinates::Orientation::Horizontal => Role::Category,
                },
                PlotKind::Density if self.is_supplied_density() => Role::Density,
                PlotKind::Forest | PlotKind::Coefficient => Role::Term,
                PlotKind::Interaction => Role::Estimate,
                PlotKind::Dumbbell => Role::Left,
                PlotKind::Bar | PlotKind::HorizontalBar => {
                    let input = self.bar_input()?;
                    if input.is_counts() {
                        input.count_weights()?;
                        Role::Weights
                    } else if input.is_samples() {
                        Role::Samples
                    } else {
                        Role::Estimate
                    }
                }
                PlotKind::Eventplot => self.event_axis_role(1),
                PlotKind::Dotplot => self.dotplot_axis_role(1)?,
                PlotKind::Timeline => {
                    if self.payload.input.timeline_axis(1).is_some() {
                        Role::LaneLower
                    } else {
                        Role::Lane
                    }
                }
                PlotKind::Ohlc => Role::Close,
                PlotKind::Rugplot
                | PlotKind::Stackplot
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar
                | PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Raincloud => Role::Value,
                PlotKind::Waterfall => {
                    if self
                        .waterfall_input()
                        .is_some_and(crate::input::WaterfallInput::is_stages)
                    {
                        Role::Value
                    } else {
                        Role::Delta
                    }
                }
                _ => Role::Y,
            },
            HUE => Role::Hue,
            GROUP => Role::Group,
            SERIES => Role::Series,
            COLOR
                if matches!(
                    self.kind(),
                    PlotKind::Heatmap | PlotKind::ConfusionMatrix | PlotKind::CalendarHeatmap
                ) =>
            {
                Role::Fill
            }
            COLOR => Role::Color,
            HIGHLIGHT_CELLS => Role::HighlightCells,
            DISPLAY_MASK => Role::DisplayMask,
            ANNOTATION_VALUES => Role::AnnotationValues,
            INTERVAL_LOWER | BAR_INTERVAL_LOWER => Role::Lower,
            INTERVAL_UPPER | BAR_INTERVAL_UPPER => Role::Upper,
            BAR_UNITS => Role::SamplingUnits,
            DUMBBELL_RIGHT => Role::Right,
            FACET_ROW => Role::FacetRow,
            FACET_COLUMN => Role::FacetColumn,
            FACET_WRAP => Role::FacetWrap,
            _ => return None,
        })
    }

    pub(crate) fn axis_column(values: &AxisValues) -> Option<DataColumn<'_>> {
        match values {
            AxisValues::Numeric(values) => Some(DataColumn::Numeric(values)),
            AxisValues::Category(values) => Some(DataColumn::Category(values)),
            AxisValues::Keys(_) => None,
            AxisValues::Date(values) => Some(DataColumn::Date(values)),
            AxisValues::Instant(values) => Some(DataColumn::Instant(values)),
            AxisValues::Duration(values) => Some(DataColumn::Duration(values)),
        }
    }

    fn position_column(position: &crate::input::Positions) -> crate::Result<DataColumn<'_>> {
        if let Some(column) = Self::axis_column(position.values()) {
            return Ok(column);
        }
        Ok(DataColumn::Category(position.groups(false)?))
    }

    /// The same axis order and category representation are used for working
    /// coordinates and for the original declaration that trains slot spacing.
    pub(crate) fn strip_columns<'a>(
        &self,
        input: &'a PlotInput,
    ) -> crate::Result<[DataColumn<'a>; 2]> {
        let PlotInput::Strip {
            category,
            value,
            orientation,
        } = input
        else {
            return Err(Error::Render(
                "strip columns require strip observations".into(),
            ));
        };
        let category = if self.payload.native_scale {
            Self::position_column(category)?
        } else {
            DataColumn::Category(category.groups(false)?)
        };
        let value = DataColumn::Numeric(value);
        Ok(match orientation {
            crate::coordinates::Orientation::Vertical => [category, value],
            crate::coordinates::Orientation::Horizontal => [value, category],
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive plot-input x-column dispatch"
    )]
    pub(crate) fn x_data_column(&self) -> Option<DataColumn<'_>> {
        match self.payload.input.as_ref() {
            PlotInput::EllipseSamples { x, .. }
            | PlotInput::Regression { x, .. }
            | PlotInput::DensityCurve { x, .. }
            | PlotInput::Marginal { x, .. } => Some(DataColumn::Numeric(x)),
            PlotInput::Scatter { x, .. }
            | PlotInput::Errorbar { x, .. }
            | PlotInput::Line { x, .. }
            | PlotInput::Step { x, .. }
            | PlotInput::SummaryLine { x, .. }
            | PlotInput::Trajectory { x, .. }
            | PlotInput::LinePath { x, .. } => Self::axis_column(x),
            PlotInput::PartialDependence(input) => Self::axis_column(&input.grid),
            PlotInput::Stackplot(input) => Self::axis_column(&input.x),
            PlotInput::Horizon { x, value: first }
            | PlotInput::Area { x, value: first }
            | PlotInput::Ribbon {
                x, upper: first, ..
            }
            | PlotInput::FillBetween { x, first, .. } => match self.payload.fill_orientation {
                crate::coordinates::Orientation::Vertical => Self::axis_column(x),
                crate::coordinates::Orientation::Horizontal => Some(DataColumn::Numeric(first)),
            },
            PlotInput::Stairs { edges, values, .. } => match self.payload.stairs_orientation {
                crate::coordinates::Orientation::Vertical => Self::axis_column(edges),
                crate::coordinates::Orientation::Horizontal => Some(DataColumn::Numeric(values)),
            },
            PlotInput::Stem {
                position,
                value,
                orientation,
            } => match orientation {
                crate::coordinates::Orientation::Vertical => Self::axis_column(position),
                crate::coordinates::Orientation::Horizontal => Some(DataColumn::Numeric(value)),
            },
            input @ PlotInput::Rugplot { .. } => Self::axis_column(input.rug_axis(0)?),
            input @ PlotInput::Strip { .. } => Some(self.strip_columns(input).ok()?[0]),
            PlotInput::Eventplot { .. } => self.event_time_column(0),
            PlotInput::Dotplot(input) => self.dotplot_axis_column(input, 0),
            PlotInput::Timeline { start, .. } => Self::axis_column(start),
            PlotInput::Ohlc { time, .. } => Self::axis_column(time),
            PlotInput::Histogram { input } => input.samples_input().map(DataColumn::Numeric),
            PlotInput::Density { values, .. }
            | PlotInput::Ecdf { values, .. }
            | PlotInput::Qq { values } => Some(DataColumn::Numeric(values)),
            PlotInput::PointInterval { estimate, .. } | PlotInput::Forest { estimate, .. } => {
                Some(DataColumn::Numeric(estimate))
            }
            PlotInput::Coefficient { input, .. } => Some(DataColumn::Numeric(input.values())),
            PlotInput::Interaction { condition, .. } | PlotInput::Heatmap { x: condition, .. } => {
                Some(DataColumn::Category(condition))
            }
            PlotInput::CalendarHeatmap { dates, .. } => Self::axis_column(dates),
            PlotInput::Waterfall { input } => Some(DataColumn::Category(input.category())),
            PlotInput::Dumbbell {
                category: condition,
                ..
            }
            | PlotInput::Bar {
                category: condition,
                ..
            }
            | PlotInput::HorizontalBar {
                category: condition,
                ..
            }
            | PlotInput::StackedBar {
                category: condition,
                ..
            }
            | PlotInput::StackedHorizontalBar {
                category: condition,
                ..
            }
            | PlotInput::Boxplot {
                category: condition,
                ..
            }
            | PlotInput::BoxplotSummary {
                category: condition,
                ..
            }
            | PlotInput::Boxenplot {
                category: condition,
                ..
            }
            | PlotInput::BoxenplotSummary {
                category: condition,
                ..
            }
            | PlotInput::Violin {
                category: condition,
                ..
            }
            | PlotInput::ViolinCurves {
                category: condition,
                ..
            }
            | PlotInput::Ridgeline {
                category: condition,
                ..
            }
            | PlotInput::RidgelineCurves {
                category: condition,
                ..
            } => condition
                .groups(self.payload.native_scale)
                .ok()
                .map(DataColumn::Category),
            PlotInput::Raincloud { input } => input
                .samples_input()
                .and_then(|(category, _)| category.groups(self.payload.native_scale).ok())
                .map(DataColumn::Category),
            PlotInput::StageFunnel { value, .. } | PlotInput::Beeswarm { value, .. } => {
                Some(DataColumn::Numeric(value))
            }
            PlotInput::SuppliedEllipse { .. }
            | PlotInput::Drawing
            | PlotInput::Indicator(_)
            | PlotInput::Waffle(_)
            | PlotInput::Table(_)
            | PlotInput::Matrix { .. }
            | PlotInput::Euler { .. }
            | PlotInput::Upset { .. }
            | PlotInput::LineFunction(_)
            | PlotInput::LinePathFunction(_) => None,
        }
    }

    pub(crate) fn y_data_column(&self) -> Option<DataColumn<'_>> {
        match self.payload.input.as_ref() {
            PlotInput::PartialDependence(input) => input.mean.as_ref().map(DataColumn::Numeric),
            PlotInput::Stackplot(input) => Some(DataColumn::Numeric(&input.value)),
            PlotInput::Horizon { x, value: first }
            | PlotInput::Area { x, value: first }
            | PlotInput::Ribbon {
                x, upper: first, ..
            }
            | PlotInput::FillBetween { x, first, .. } => match self.payload.fill_orientation {
                crate::coordinates::Orientation::Vertical => Some(DataColumn::Numeric(first)),
                crate::coordinates::Orientation::Horizontal => Self::axis_column(x),
            },
            PlotInput::Scatter { y, .. }
            | PlotInput::Errorbar { y, .. }
            | PlotInput::Line { y, .. }
            | PlotInput::Trajectory { y, .. }
            | PlotInput::LinePath { y, .. } => Self::axis_column(y),
            PlotInput::Ohlc { close: y, .. }
            | PlotInput::Step { y, .. }
            | PlotInput::EllipseSamples { y, .. }
            | PlotInput::DensityCurve { density: y, .. }
            | PlotInput::Regression { y, .. }
            | PlotInput::Marginal { y, .. } => Some(DataColumn::Numeric(y)),
            PlotInput::Stairs { edges, values, .. } => match self.payload.stairs_orientation {
                crate::coordinates::Orientation::Vertical => Some(DataColumn::Numeric(values)),
                crate::coordinates::Orientation::Horizontal => Self::axis_column(edges),
            },
            PlotInput::Stem {
                position,
                value,
                orientation,
            } => match orientation {
                crate::coordinates::Orientation::Vertical => Some(DataColumn::Numeric(value)),
                crate::coordinates::Orientation::Horizontal => Self::axis_column(position),
            },
            input @ PlotInput::Rugplot { .. } => Self::axis_column(input.rug_axis(1)?),
            input @ PlotInput::Strip { .. } => Some(self.strip_columns(input).ok()?[1]),
            PlotInput::Eventplot { .. } => self.event_time_column(1),
            PlotInput::Dotplot(input) => self.dotplot_axis_column(input, 1),
            PlotInput::Timeline {
                lane_extent: Some(extent),
                ..
            } => Self::axis_column(&extent.lower),
            PlotInput::Timeline { lanes, .. } => lanes.as_ref().map(DataColumn::Category),
            PlotInput::PointInterval { category, .. } | PlotInput::Beeswarm { category, .. } => {
                category
                    .groups(self.payload.native_scale)
                    .ok()
                    .map(DataColumn::Category)
            }
            PlotInput::StageFunnel {
                stage: category, ..
            }
            | PlotInput::Heatmap { y: category, .. }
            | PlotInput::Coefficient { term: category, .. }
            | PlotInput::Forest { term: category, .. } => Some(DataColumn::Category(category)),
            PlotInput::Interaction {
                estimate: value, ..
            }
            | PlotInput::SummaryLine { value, .. }
            | PlotInput::Dumbbell { left: value, .. }
            | PlotInput::StackedBar { value, .. }
            | PlotInput::StackedHorizontalBar { value, .. }
            | PlotInput::Boxplot { value, .. }
            | PlotInput::Boxenplot { value, .. }
            | PlotInput::Violin { value, .. }
            | PlotInput::Ridgeline { value, .. } => Some(DataColumn::Numeric(value)),
            PlotInput::Waterfall { input } => Some(DataColumn::Numeric(input.numeric())),
            PlotInput::ViolinCurves { profiles, .. }
            | PlotInput::RidgelineCurves { profiles, .. } => {
                Some(DataColumn::Numeric(profiles.coordinate()))
            }
            PlotInput::BoxplotSummary { summary, .. } => {
                Some(DataColumn::Numeric(summary.median()))
            }
            PlotInput::BoxenplotSummary { summary, .. } => {
                Some(DataColumn::Numeric(summary.get_centers().median()))
            }
            PlotInput::Raincloud { input } => input
                .samples_input()
                .map(|(_, values)| DataColumn::Numeric(values)),
            PlotInput::Bar { input, .. } | PlotInput::HorizontalBar { input, .. } => {
                bar_value_column(input)
            }
            PlotInput::CalendarHeatmap { values, .. } => Some(DataColumn::Numeric(values)),
            PlotInput::SuppliedEllipse { .. }
            | PlotInput::Drawing
            | PlotInput::Indicator(_)
            | PlotInput::Waffle(_)
            | PlotInput::Table(_)
            | PlotInput::Histogram { .. }
            | PlotInput::Density { .. }
            | PlotInput::Ecdf { .. }
            | PlotInput::Qq { .. }
            | PlotInput::Matrix { .. }
            | PlotInput::Euler { .. }
            | PlotInput::Upset { .. }
            | PlotInput::LineFunction(_)
            | PlotInput::LinePathFunction(_) => None,
        }
    }

    fn event_axis_role(&self, side: usize) -> crate::data::DataRole {
        use crate::data::DataRole;
        if side == crate::plots::eventplot::time_axis_index(self.event_orientation_spec()) {
            DataRole::Time
        } else if self.payload.input.event_axis(side).is_some() {
            DataRole::LineOffsets
        } else {
            DataRole::Lane
        }
    }

    // Only the clock column follows observation rows. Lane positions are per track.
    fn event_time_column(&self, side: usize) -> Option<DataColumn<'_>> {
        if self.event_axis_role(side) == crate::data::DataRole::Time {
            Self::axis_column(self.payload.input.event_axis(side)?)
        } else {
            None
        }
    }

    fn eventplot_axis_column(&self, side: usize) -> Option<DataColumn<'_>> {
        let PlotInput::Eventplot { layout, .. } = self.payload.input.as_ref() else {
            return None;
        };
        if self.event_axis_role(side) == crate::data::DataRole::Lane {
            layout.categorical_lane_values().map(DataColumn::Category)
        } else {
            self.event_time_column(side)
        }
    }

    pub(crate) fn automatic_axis_category_values(
        &self,
        kind: PlotKind,
        x_axis: bool,
    ) -> Option<&crate::CategoryValues> {
        let column = if x_axis {
            match kind {
                PlotKind::Raincloud => {
                    if let Some(col) = self.x_data_column() {
                        Some(col)
                    } else if let PlotInput::Raincloud { input } = self.payload.input.as_ref() {
                        input
                            .geometry_input()
                            .and_then(|g| g.data.category.groups(self.payload.native_scale).ok())
                            .map(DataColumn::Category)
                    } else {
                        None
                    }
                }
                PlotKind::Interaction
                | PlotKind::Heatmap
                | PlotKind::Scatter
                | PlotKind::ConfusionMatrix
                | PlotKind::Bar
                | PlotKind::StackedBar
                | PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Line
                | PlotKind::Errorbar
                | PlotKind::Step
                | PlotKind::PartialDependence
                | PlotKind::SummaryLine
                | PlotKind::Trajectory
                | PlotKind::LinePath
                | PlotKind::Stem
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
                | PlotKind::Rugplot
                | PlotKind::Strip => self.x_data_column(),
                PlotKind::Eventplot => self.eventplot_axis_column(0),
                PlotKind::Violin => {
                    if self.violin_orientation() == crate::coordinates::Orientation::Horizontal {
                        None
                    } else {
                        self.x_data_column()
                    }
                }
                _ => None,
            }
        } else {
            match kind {
                PlotKind::PointInterval
                | PlotKind::Scatter
                | PlotKind::Errorbar
                | PlotKind::Coefficient
                | PlotKind::Forest
                | PlotKind::Beeswarm
                | PlotKind::Heatmap
                | PlotKind::ConfusionMatrix
                | PlotKind::Stem
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
                | PlotKind::Rugplot
                | PlotKind::Strip
                | PlotKind::Timeline
                | PlotKind::Ohlc
                | PlotKind::StageFunnel => self.y_data_column(),
                PlotKind::Eventplot => self.eventplot_axis_column(1),
                PlotKind::Dumbbell
                | PlotKind::HorizontalBar
                | PlotKind::StackedHorizontalBar
                | PlotKind::Ridgeline
                | PlotKind::Waterfall => self.x_data_column(),
                PlotKind::Violin => {
                    if self.violin_orientation() == crate::coordinates::Orientation::Horizontal {
                        self.x_data_column()
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };
        match column {
            Some(DataColumn::Category(values)) => Some(values),
            Some(
                DataColumn::Numeric(_)
                | DataColumn::Boolean(_)
                | DataColumn::Date(_)
                | DataColumn::Instant(_)
                | DataColumn::Duration(_),
            )
            | None => None,
        }
    }

    pub(crate) fn automatic_axis_raw_keys(
        &self,
        x_axis: bool,
    ) -> Option<&crate::data::RawKeyValues> {
        match (self.input_ref(), x_axis) {
            (PlotInput::Scatter { x, .. } | PlotInput::Line { x, .. }, true) => x.get_keys(),
            (PlotInput::Scatter { y, .. }, false) => y.get_keys(),
            _ => None,
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive closed-input match keeps every family's aligned channels auditable"
    )]
    pub(crate) fn aligned_columns(&self) -> crate::Result<Vec<DataColumn<'_>>> {
        let mut columns = match self.payload.input.as_ref() {
            PlotInput::Scatter { x, y, .. } => Self::axis_column(x)
                .into_iter()
                .chain(Self::axis_column(y))
                .collect(),
            PlotInput::Errorbar { x, y, arms } => {
                let mut cols: Vec<DataColumn<'_>> = Self::axis_column(x)
                    .into_iter()
                    .chain(Self::axis_column(y))
                    .collect();
                for vec in arms.aligned_vectors() {
                    if let Some(col) = Self::axis_column(vec) {
                        cols.push(col);
                    }
                }
                for mask in arms.aligned_booleans() {
                    cols.push(DataColumn::Boolean(mask));
                }
                cols
            }
            PlotInput::Stem {
                position, value, ..
            } => Self::axis_column(position)
                .into_iter()
                .chain(std::iter::once(DataColumn::Numeric(value)))
                .collect(),
            PlotInput::Rugplot { values, .. } => Self::axis_column(values).into_iter().collect(),
            PlotInput::Strip {
                category, value, ..
            } => {
                let cat = if self.native_positions().is_some() {
                    Self::axis_column(category.values())
                } else {
                    category
                        .groups(self.payload.native_scale)
                        .ok()
                        .map(DataColumn::Category)
                };
                cat.into_iter()
                    .chain(std::iter::once(DataColumn::Numeric(value)))
                    .collect()
            }
            PlotInput::Eventplot { times, layout, .. } => Self::axis_column(times)
                .into_iter()
                .chain(layout.flat_lanes().map(DataColumn::Category))
                .collect(),
            PlotInput::Dotplot(input) => match input {
                crate::input::dotplot::DotplotInput::Samples { values, weights } => {
                    let mut cols = vec![DataColumn::Numeric(values)];
                    if let Some(crate::stats::FitWeights::Numeric(w)) = weights {
                        cols.push(DataColumn::Numeric(w));
                    }
                    cols
                }
                crate::input::dotplot::DotplotInput::BinCenters { centers, .. } => {
                    vec![DataColumn::Numeric(centers)]
                }
                crate::input::dotplot::DotplotInput::BinEdges { .. } => Vec::new(),
                crate::input::dotplot::DotplotInput::Quantiles {
                    probabilities,
                    values,
                } => vec![
                    DataColumn::Numeric(probabilities),
                    DataColumn::Numeric(values),
                ],
            },
            PlotInput::Timeline {
                start,
                span,
                lanes,
                lane_extent,
                ..
            } => Self::axis_column(start)
                .into_iter()
                .chain(Self::axis_column(span.values()))
                .chain(lanes.as_ref().map(DataColumn::Category))
                .chain(lane_extent.as_ref().into_iter().flat_map(|extent| {
                    Self::axis_column(&extent.lower)
                        .into_iter()
                        .chain(Self::axis_column(&extent.height))
                }))
                .collect(),
            PlotInput::Ohlc {
                time,
                open,
                high,
                low,
                close,
                ..
            } => Self::axis_column(time)
                .into_iter()
                .chain([
                    DataColumn::Numeric(open),
                    DataColumn::Numeric(high),
                    DataColumn::Numeric(low),
                    DataColumn::Numeric(close),
                ])
                .collect(),
            PlotInput::EllipseSamples {
                x,
                y,
                weights: Some(w),
                ..
            } => vec![
                DataColumn::Numeric(x),
                DataColumn::Numeric(y),
                DataColumn::Numeric(w),
            ],
            PlotInput::EllipseSamples { x, y, .. }
            | PlotInput::Regression { x, y }
            | PlotInput::Marginal { x, y } => {
                vec![DataColumn::Numeric(x), DataColumn::Numeric(y)]
            }
            PlotInput::Histogram { input } => input
                .samples_input()
                .into_iter()
                .chain(input.weights())
                .map(DataColumn::Numeric)
                .chain(
                    self.payload
                        .input
                        .required_group()
                        .map(DataColumn::Category),
                )
                .collect(),
            PlotInput::Density {
                values, weights, ..
            }
            | PlotInput::Ecdf {
                values, weights, ..
            } => std::iter::once(values)
                .chain(weights)
                .map(DataColumn::Numeric)
                .collect(),
            PlotInput::DensityCurve { x, density } => {
                vec![DataColumn::Numeric(x), DataColumn::Numeric(density)]
            }
            PlotInput::Qq { values } | PlotInput::Stairs { values, .. } => {
                vec![DataColumn::Numeric(values)]
            }
            PlotInput::PointInterval {
                estimate, category, ..
            } => vec![
                DataColumn::Numeric(estimate),
                Self::position_column(category)?,
            ],
            PlotInput::Forest {
                estimate,
                term: category,
                ..
            } => vec![
                DataColumn::Numeric(estimate),
                DataColumn::Category(category),
            ],
            PlotInput::Coefficient { input, term } => vec![
                DataColumn::Numeric(input.values()),
                DataColumn::Category(term),
            ],
            PlotInput::Line { y, .. } | PlotInput::Trajectory { y, .. } => {
                let mut columns = self.x_data_column().into_iter().collect::<Vec<_>>();
                columns.extend(Self::axis_column(y));
                if let PlotInput::Trajectory { group, .. } = self.payload.input.as_ref() {
                    columns.push(DataColumn::Category(group));
                }
                columns
            }
            PlotInput::PartialDependence(input) => {
                Self::axis_column(&input.grid).into_iter().collect()
            }
            PlotInput::Stackplot(input) => Self::axis_column(&input.x)
                .into_iter()
                .chain([
                    DataColumn::Numeric(&input.value),
                    DataColumn::Category(&input.series),
                ])
                .collect(),
            PlotInput::Horizon { x, value } | PlotInput::Area { x, value } => Self::axis_column(x)
                .into_iter()
                .chain(std::iter::once(DataColumn::Numeric(value)))
                .collect(),
            PlotInput::Ribbon {
                x, lower, upper, ..
            } => Self::axis_column(x)
                .into_iter()
                .chain([DataColumn::Numeric(lower), DataColumn::Numeric(upper)])
                .collect(),
            PlotInput::FillBetween {
                x, first, second, ..
            } => Self::axis_column(x)
                .into_iter()
                .chain([DataColumn::Numeric(first), DataColumn::Numeric(second)])
                .collect(),
            PlotInput::Step { x, y } => Self::axis_column(x)
                .into_iter()
                .chain(std::iter::once(DataColumn::Numeric(y)))
                .collect(),
            PlotInput::SummaryLine {
                x,
                value,
                weights,
                sampling_units,
            } => {
                let mut columns: Vec<DataColumn<'_>> = Self::axis_column(x)
                    .into_iter()
                    .chain(std::iter::once(DataColumn::Numeric(value)))
                    .collect();
                if let Some(crate::stats::FitWeights::Numeric(w)) = weights {
                    columns.push(DataColumn::Numeric(w));
                }
                if let Some(u) = sampling_units {
                    columns.push(DataColumn::Category(u));
                }
                columns
            }
            PlotInput::LinePath { x, y, group, .. } => {
                let mut columns: Vec<DataColumn<'_>> = Self::axis_column(x)
                    .into_iter()
                    .chain(Self::axis_column(y))
                    .collect();
                columns.extend(group.iter().map(DataColumn::Category));
                columns
            }
            PlotInput::Interaction {
                condition,
                estimate,
                group,
                ..
            } => vec![
                DataColumn::Category(condition),
                DataColumn::Numeric(estimate),
                DataColumn::Category(group),
            ],
            PlotInput::Dumbbell {
                category,
                left,
                right,
                ..
            } => vec![
                Self::position_column(category)?,
                DataColumn::Numeric(left),
                DataColumn::Numeric(right),
            ],
            PlotInput::Heatmap { x, y, fill, .. } => vec![
                DataColumn::Category(x),
                DataColumn::Category(y),
                DataColumn::Numeric(fill),
            ],
            PlotInput::CalendarHeatmap { dates, values } => {
                let mut cols = Vec::with_capacity(2);
                if let Some(col) = Self::axis_column(dates) {
                    cols.push(col);
                }
                cols.push(DataColumn::Numeric(values));
                cols
            }
            PlotInput::Bar { category, input } | PlotInput::HorizontalBar { category, input } => {
                let mut columns = vec![Self::position_column(category)?];
                if let Some(column) = bar_value_column(input) {
                    columns.push(column);
                }
                if let Some(weights) = input.count_weights() {
                    columns.push(DataColumn::Numeric(weights));
                }
                if let Some(bounds) = input.bounds() {
                    columns.push(DataColumn::Numeric(bounds.lower()));
                    columns.push(DataColumn::Numeric(bounds.upper()));
                }
                if let Some(DataColumn::Category(units)) = self.data_column(BAR_UNITS) {
                    columns.push(DataColumn::Category(units));
                }
                columns
            }
            PlotInput::StackedBar {
                category,
                value,
                series,
            }
            | PlotInput::StackedHorizontalBar {
                category,
                value,
                series,
            } => vec![
                Self::position_column(category)?,
                DataColumn::Numeric(value),
                DataColumn::Category(series),
            ],
            PlotInput::Boxplot {
                category, value, ..
            }
            | PlotInput::Boxenplot { category, value }
            | PlotInput::Violin {
                category, value, ..
            }
            | PlotInput::Ridgeline { category, value } => {
                vec![Self::position_column(category)?, DataColumn::Numeric(value)]
            }
            PlotInput::Beeswarm {
                category, value, ..
            } => {
                let mut columns =
                    vec![Self::position_column(category)?, DataColumn::Numeric(value)];
                columns.extend(self.color_values().map(DataColumn::Numeric));
                columns
            }
            PlotInput::Raincloud { input } => match input.samples_input() {
                Some((category, values)) => vec![
                    Self::position_column(category)?,
                    DataColumn::Numeric(values),
                ],
                None => Vec::new(),
            },
            PlotInput::Matrix { variables } => {
                variables.columns().map(DataColumn::Numeric).collect()
            }
            PlotInput::Waffle(input) => {
                let mut cols = vec![DataColumn::Category(input.categories())];
                if let Some(m) = input.mass_values() {
                    cols.push(DataColumn::Numeric(m));
                }
                cols
            }
            PlotInput::Waterfall { input } => {
                let mut cols = vec![
                    DataColumn::Category(input.category()),
                    DataColumn::Numeric(input.numeric()),
                ];
                if let Some(base_col) = input.base_column() {
                    cols.push(DataColumn::Numeric(base_col));
                }
                cols
            }
            PlotInput::Euler {
                membership,
                weights,
                ..
            }
            | PlotInput::Upset {
                membership,
                weights,
                ..
            } => {
                let mut cols: Vec<DataColumn<'_>> = Vec::new();
                if let Some(ind_cols) = membership.indicator_columns() {
                    cols.extend(ind_cols.iter().map(DataColumn::Boolean));
                }
                if let Some(w) = weights {
                    cols.push(DataColumn::Numeric(w));
                }
                cols
            }
            PlotInput::StageFunnel {
                stage,
                value,
                series,
            } => {
                let mut cols = vec![DataColumn::Category(stage), DataColumn::Numeric(value)];
                if let Some(series) = series {
                    cols.push(DataColumn::Category(series));
                }
                cols
            }
            PlotInput::Indicator(input) => match input {
                crate::input::indicator::IndicatorInput::Value {
                    value: crate::input::indicator::IndicatorSource::NumericColumn { values, .. },
                    reference,
                    ..
                } => {
                    let mut cols = vec![DataColumn::Numeric(values)];
                    if let Some(crate::input::indicator::IndicatorSource::NumericColumn {
                        values: ref_values,
                        ..
                    }) = reference
                    {
                        if ref_values.len() == values.len() {
                            cols.push(DataColumn::Numeric(ref_values));
                        }
                    }
                    cols
                }
                _ => Vec::new(),
            },
            PlotInput::BoxplotSummary { .. }
            | PlotInput::BoxenplotSummary { .. }
            | PlotInput::ViolinCurves { .. }
            | PlotInput::LineFunction(_)
            | PlotInput::LinePathFunction(_)
            | PlotInput::RidgelineCurves { .. }
            | PlotInput::Drawing
            | PlotInput::SuppliedEllipse { .. }
            | PlotInput::Table(_) => Vec::new(),
        };
        columns.extend(self.payload.series.iter().map(DataColumn::Category));
        columns.extend(self.payload.hue.iter().map(DataColumn::Category));
        columns.extend(self.payload.group.iter().map(DataColumn::Category));
        if let Some(bounds) = self.drawable_bounds() {
            columns.push(DataColumn::Numeric(bounds.lower()));
            columns.push(DataColumn::Numeric(bounds.upper()));
        }
        columns.extend(self.payload.highlight_cells.iter().map(DataColumn::Boolean));
        columns.extend(
            self.payload
                .display_mask
                .iter()
                .map(|mask| DataColumn::Boolean(&mask.aligned)),
        );
        if let Some(values) = self.data_column(ANNOTATION_VALUES) {
            columns.push(values);
        }
        if let Some(facet) = &self.payload.facet {
            columns.extend(facet.values().map(DataColumn::Category));
        }
        Ok(columns)
    }

    /// Authored continuous color title, including explicit empty content.
    #[must_use]
    pub(crate) fn color_label_spec(&self) -> &crate::Text {
        &self.payload.color_label
    }

    pub(crate) fn copy_color_title(&self) -> Result<crate::Text, Error> {
        self.payload.color_label.try_copy()
    }

    pub(crate) fn same_color_title(&self, title: &crate::Text) -> bool {
        self.payload.color_label == *title
    }

    pub(crate) fn raincloud_hue_title(&self) -> Option<(&str, &crate::Text)> {
        let raw_hue = self
            .raincloud_geometry_input()?
            .data
            .hue_dimension
            .as_deref()?;
        Some((raw_hue, &self.payload.raincloud_hue_label))
    }

    pub(crate) fn copy_raincloud_hue_title(&self) -> Result<crate::Text, Error> {
        self.payload.raincloud_hue_label.try_copy()
    }

    pub(crate) fn same_raincloud_hue_title(&self, title: &crate::Text) -> bool {
        self.payload.raincloud_hue_label == *title
    }

    /// Requested heatmap coordinate layout.
    #[must_use]
    pub(crate) fn heatmap_layout_spec(&self) -> HeatmapLayout {
        self.payload.heatmap_layout
    }

    /// Requested categorical heatmap label-fit policy.
    #[must_use]
    pub(crate) fn continuous_color_scale_spec(
        &self,
    ) -> Option<&crate::scales::ContinuousColorScale> {
        self.payload.continuous_color_scale.as_ref()
    }

    /// Resolve the complete caller selection against its owning default mapping.
    pub(crate) fn continuous_selection_in(
        &self,
        owner: &crate::theme::ColorScales,
    ) -> Result<crate::theme::ContinuousColorScale, crate::Error> {
        use crate::theme::ContinuousColorScale;
        let family = match self.kind() {
            crate::plots::PlotKind::Heatmap | crate::plots::PlotKind::ConfusionMatrix => "heatmap",
            crate::plots::PlotKind::CalendarHeatmap => "calendar_heatmap",
            crate::plots::PlotKind::Beeswarm => "beeswarm",
            crate::plots::PlotKind::Scatter => "scatter",
            crate::plots::PlotKind::Strip => "strip",
            crate::plots::PlotKind::Line => "line",
            crate::plots::PlotKind::LinePath => "line_path",
            _ => {
                return Err(crate::Error::Render(
                    "continuous selection requires a supported scalar color channel".into(),
                ))
            }
        };
        let context = |error| match error {
            crate::Error::Data(message) => crate::Error::Data(message.with_prefix(family)),
            error => error,
        };
        let default;
        let selection = if let Some(selection) = self.continuous_color_scale_spec() {
            selection
        } else {
            default = ContinuousColorScale::sequential(None, None)?;
            &default
        };
        let role = if matches!(
            self.kind(),
            crate::plots::PlotKind::Heatmap
                | crate::plots::PlotKind::ConfusionMatrix
                | crate::plots::PlotKind::CalendarHeatmap
        ) {
            crate::theme::ContinuousColorRole::Area
        } else {
            crate::theme::ContinuousColorRole::Point
        };
        selection.resolved_for(owner, role).map_err(context)
    }

    /// Requested heatmap annotation policy.
    #[must_use]
    pub(crate) fn heatmap_annotations_spec(&self) -> bool {
        self.input_ref()
            .confusion()
            .map_or(self.payload.heatmap_annotations, |input| {
                input.label() != crate::ConfusionAnnotation::None
            })
    }

    #[must_use]
    pub(crate) fn calendar_week_start_spec(&self) -> crate::spec::WeekStart {
        self.payload.calendar_week_start
    }

    #[must_use]
    pub(crate) fn calendar_month_borders_spec(&self) -> bool {
        self.payload.calendar_month_borders
    }

    #[must_use]
    pub(crate) fn calendar_aggregate_spec(&self) -> Option<crate::spec::CalendarAggregate> {
        self.payload.calendar_aggregate
    }

    #[must_use]
    pub(crate) fn calendar_timezone_spec(&self) -> Option<&crate::data::TimeZone> {
        self.payload.calendar_timezone.as_ref()
    }

    #[must_use]
    pub(crate) fn calendar_locale_spec(&self) -> Option<&str> {
        self.payload.calendar_locale.as_deref()
    }

    #[must_use]
    pub(crate) fn calendar_show_values_spec(&self) -> bool {
        self.payload.calendar_show_values
    }

    /// Caller-owned annotations for fully-null heatmap rows.
    #[must_use]
    pub(crate) fn heatmap_null_row_annotations_spec(&self) -> &[HeatmapNullRowAnnotation] {
        &self.payload.heatmap_null_row_annotations
    }

    pub(crate) fn highlight_cells_col(&self) -> Option<&'static str> {
        self.payload
            .highlight_cells
            .as_ref()
            .map(|_| HIGHLIGHT_CELLS)
    }

    pub(crate) fn display_mask_col(&self) -> Option<&'static str> {
        self.payload.display_mask.as_ref().map(|_| DISPLAY_MASK)
    }

    pub(crate) fn annotation_values_spec(&self) -> Option<&crate::AnnotationValues> {
        self.payload
            .annotation_values
            .as_ref()
            .map(|values| &values.aligned)
    }

    /// Fixed numeric labels configured for point-only coefficient estimates.
    #[must_use]
    pub(crate) fn estimate_labels_spec(&self) -> bool {
        self.payload.estimate_labels
    }

    pub(crate) fn cell_value_format_spec(&self) -> Option<&Arc<NumericFormat>> {
        self.payload.cell_value_format.as_ref()
    }

    pub(crate) fn estimate_label_format_spec(&self) -> Option<&Arc<NumericFormat>> {
        self.payload.estimate_label_format.as_ref()
    }

    pub(crate) fn numeric_format_spec(
        &self,
        target: &crate::formatting::NumericTarget,
    ) -> Option<&NumericFormat> {
        use crate::numeric::target::Target;
        let payload = &self.payload;
        let slot = match &target.0 {
            Target::XTick => &payload.axes[0].format,
            Target::YTick => &payload.axes[1].format,
            Target::XMinorTick => &payload.axes[0].minor_ticks.format,
            Target::YMinorTick => &payload.axes[1].minor_ticks.format,
            Target::SecondaryTick(axis_ref) => {
                return self
                    .get_secondary_axis_spec(axis_ref)
                    .and_then(|sec| sec.get_options().format.as_deref());
            }
            Target::SecondaryMinorTick(axis_ref) => {
                return self
                    .get_secondary_axis_spec(axis_ref)
                    .and_then(|sec| sec.get_options().minor_ticks.format.as_deref());
            }
            Target::FloatingTick(name) => {
                return payload
                    .floating_axes
                    .iter()
                    .find(|f| f.name.as_deref() == Some(name.as_str()))
                    .and_then(|f| f.options.format.as_deref());
            }
            Target::FloatingMinorTick(name) => {
                return payload
                    .floating_axes
                    .iter()
                    .find(|f| f.name.as_deref() == Some(name.as_str()))
                    .and_then(|f| f.options.minor_ticks.format.as_deref());
            }
            Target::ColorLabel => &payload.color_label_format,
            Target::ColorLabelFor(scale_ref) => {
                let norm = self.normalize_color_scale_ref(scale_ref);
                if let Some(fmt) = payload
                    .scale_color_formats
                    .get(scale_ref)
                    .or_else(|| payload.scale_color_formats.get(&norm))
                {
                    return Some(fmt.as_ref());
                }
                for (k, v) in &payload.scale_color_formats {
                    if self.normalize_color_scale_ref(k) == norm {
                        return Some(v.as_ref());
                    }
                }
                let primary_ch = self.primary_color_channel();
                if norm.panel().steps().is_empty()
                    && norm.slot() == crate::elements::LayerSlot::Primary
                    && norm.channel() == primary_ch
                    && norm.component_index().is_none()
                {
                    return payload.color_label_format.as_deref();
                }
                return None;
            }
            Target::PointSizeLabel => &payload.point_size_label_format,
            Target::LineWidthLabel => &payload.line_width_label_format,
            Target::TableValue(key) => {
                let PlotInput::Table(data) = self.input_ref() else {
                    return None;
                };
                return data.formats.get(key).map(Arc::as_ref);
            }
            Target::ConfusionProportion => &payload.proportion_format,
            Target::CellValue => &payload.cell_value_format,
            Target::EstimateLabel => &payload.estimate_label_format,
            Target::BarLabel => &payload.bar_label_format,
            Target::Total => &payload.total_format,
            Target::StageValue => &payload.stage_value_format,
            Target::StagePercent => &payload.stage_percent_format,
            Target::IndicatorNumber => &payload.indicator.number_format,
            Target::IndicatorDelta => &payload.indicator.delta_format,
            Target::AlphaLabel(target) => &payload.alpha_label_formats[target.index()],
            Target::MatrixTick(variable) => {
                return payload.matrix_tick_formats.get(variable).map(Arc::as_ref);
            }
        };
        slot.as_deref()
    }

    pub(crate) fn categorical_axis(&self, index: usize) -> bool {
        self.native_positions()
            .is_none_or(|(_, side)| side != index)
            && self
                .automatic_axis_category_values(self.kind(), index == 0)
                .is_some()
    }

    pub(crate) fn numeric_axis(&self, index: usize) -> bool {
        use crate::kind::Capability;
        [Capability::NumericX, Capability::NumericY][index].admits(self.kind())
            && !self.categorical_axis(index)
            && self.temporal_axis_kind(index == 0).is_none()
    }

    pub(crate) fn validate_numeric_target(
        &self,
        target: &crate::formatting::NumericTarget,
    ) -> crate::Result<()> {
        use crate::{kind::Capability, numeric::target::Target};
        let kind = self.kind();
        let supported = match &target.0 {
            Target::XTick | Target::XMinorTick => self.numeric_axis(0),
            Target::YTick | Target::YMinorTick => self.numeric_axis(1),
            Target::SecondaryTick(axis_ref) | Target::SecondaryMinorTick(axis_ref) => {
                self.get_secondary_axis_spec(axis_ref).is_some()
            }
            Target::FloatingTick(name) | Target::FloatingMinorTick(name) => self
                .payload
                .floating_axes
                .iter()
                .any(|f| f.name.as_deref() == Some(name.as_str())),
            Target::ColorLabel => {
                Capability::ContinuousColor.admits(kind)
                    && (self.scalar_color().is_some()
                        || matches!(
                            self.point_color_spec(),
                            Some(crate::scales::ColorChannel::Components { .. })
                        ))
            }
            Target::ColorLabelFor(scale_ref) => {
                crate::scales::resolve::resolve_plot_scale(self, scale_ref).is_ok_and(|r| {
                    matches!(
                        r.descriptor,
                        crate::scales::resolve::ScaleDescriptor::ContinuousColor { .. }
                            | crate::scales::resolve::ScaleDescriptor::ComponentColorFull { .. }
                            | crate::scales::resolve::ScaleDescriptor::ComponentColorSlice { .. }
                    )
                })
            }
            Target::PointSizeLabel => {
                matches!(kind, PlotKind::Scatter | PlotKind::Strip)
                    && self.payload.point_size.is_some()
            }
            Target::LineWidthLabel => {
                matches!(
                    kind,
                    PlotKind::Line | PlotKind::Step | PlotKind::Trajectory | PlotKind::LinePath
                ) && self.payload.line_width.is_some()
            }
            Target::TableValue(key) => {
                if let PlotInput::Table(data) = self.input_ref() {
                    data.column_slot(key).map_err(|e| {
                        e.with_prefix(
                            "table_value owner: use table_value_format with an original column key",
                        )
                    })?;
                    true
                } else {
                    false
                }
            }
            Target::ConfusionProportion => kind == PlotKind::ConfusionMatrix,
            Target::CellValue => Capability::CellOptions.admits(kind),
            Target::EstimateLabel => Capability::CoefficientOptions.admits(kind),
            Target::BarLabel => matches!(
                kind,
                PlotKind::Bar
                    | PlotKind::HorizontalBar
                    | PlotKind::StackedBar
                    | PlotKind::StackedHorizontalBar
            ),
            Target::Total => kind == PlotKind::Waterfall,
            Target::StageValue | Target::StagePercent => kind == PlotKind::StageFunnel,
            Target::IndicatorNumber | Target::IndicatorDelta => kind == PlotKind::Indicator,
            Target::AlphaLabel(target) => [
                Capability::PointAlpha,
                Capability::LineAlpha,
                Capability::FillAlpha,
            ][target.index()]
            .admits(kind),
            Target::MatrixTick(variable) => {
                if let Some(variables) = self.matrix_variables() {
                    variables.get(variable)?;
                    true
                } else {
                    false
                }
            }
        };
        if !supported {
            return Err(crate::Error::Data(
                format!(
                    "plot kind {kind:?}: no compatible numeric target {:?}",
                    target.0
                )
                .into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn alpha_label_formats(&self) -> &[Option<Arc<NumericFormat>>; 3] {
        &self.payload.alpha_label_formats
    }

    pub(crate) fn matrix_tick_formats(
        &self,
    ) -> &std::collections::HashMap<crate::data::RawKey, Arc<NumericFormat>> {
        &self.payload.matrix_tick_formats
    }

    pub(crate) const fn significance_mark_style_override(
        &self,
    ) -> Option<crate::elements::SignificanceMarkStyle> {
        self.significance_mark_style
    }

    pub(crate) fn category_order_spec(&self) -> &CategoryOrder {
        &self.payload.category_orders.primary
    }

    pub(crate) fn x_category_order_spec(&self) -> &CategoryOrder {
        &self.payload.category_orders.x
    }

    pub(crate) fn y_category_order_spec(&self) -> &CategoryOrder {
        &self.payload.category_orders.y
    }

    /// Requested histogram bin-selection strategy.
    #[must_use]
    pub(crate) fn histogram_bins_spec(&self) -> &HistogramBins {
        &self.payload.histogram_bins
    }

    /// Requested histogram vertical-axis normalization.
    #[must_use]
    pub(crate) fn histogram_stat_spec(&self) -> HistogramStat {
        self.histogram_geometry_input().map_or_else(
            || self.payload.histogram_stat.unwrap_or_default(),
            |geometry| geometry.get_bins().bin_stat(),
        )
    }

    pub(crate) fn cumulative_label(&self) -> &'static str {
        use crate::stats::Cumulative;
        let direction = self.payload.histogram_cumulative;
        match (
            direction == Cumulative::Reverse,
            direction.height(self.histogram_stat_spec()),
        ) {
            (true, HistogramStat::Percent) => "Reverse cumulative percent",
            (false, HistogramStat::Percent) => "Cumulative percent",
            (true, HistogramStat::Probability) => "Reverse cumulative probability",
            (false, HistogramStat::Probability) => "Cumulative probability",
            (true, _) => "Reverse cumulative mass",
            (false, _) => "Cumulative mass",
        }
    }

    pub(crate) fn histogram_sample_stat(&self) -> Option<HistogramStat> {
        self.payload.histogram_stat
    }

    /// Requested optional histogram density-and-rug composition.
    #[must_use]
    pub(crate) fn histogram_composite_spec(&self) -> &HistogramComposite {
        &self.payload.histogram_composite
    }

    pub(crate) fn histogram_kde_overlay_spec(&self) -> Option<crate::spec::KdeOverlay> {
        self.payload.histogram_kde_overlay
    }

    pub(crate) fn histogram_element_spec(&self) -> crate::spec::HistogramElement {
        self.payload.histogram_element
    }

    pub(crate) fn histogram_geometry_input(&self) -> Option<&HistogramGeometry> {
        match self.payload.input.as_ref() {
            PlotInput::Histogram { input } => input.get_geometry(),
            _ => None,
        }
    }

    /// Whether this plot uses supplied `(x, density)` coordinates rather than samples.
    #[must_use]
    pub(crate) fn is_supplied_density(&self) -> bool {
        matches!(self.payload.input.as_ref(), PlotInput::DensityCurve { .. })
    }

    pub(crate) fn supplied_density_curve(
        &self,
    ) -> Option<(&crate::NumericValues, &crate::NumericValues)> {
        match self.payload.input.as_ref() {
            PlotInput::DensityCurve { x, density } => Some((x, density)),
            _ => None,
        }
    }

    /// Requested sample density kernel.
    #[must_use]
    pub(crate) fn density_kernel_spec(&self) -> &Kernel {
        &self.payload.density_kernel
    }

    /// Requested sample density bandwidth policy.
    #[must_use]
    pub(crate) fn density_bandwidth_spec(&self) -> &Bandwidth {
        &self.payload.density_bandwidth
    }

    /// Requested sample density bandwidth adjustment factor.
    #[must_use]
    pub(crate) fn density_adjust_spec(&self) -> f64 {
        self.payload.density_adjust
    }

    /// Requested normal Q-Q reference-line policy.
    #[must_use]
    pub(crate) fn qq_line_spec(&self) -> QqLine {
        self.payload.qq_line
    }

    /// Whether values should be colored according to their sign.
    #[must_use]
    pub(crate) fn colors_by_sign(&self) -> bool {
        self.payload.color_by_sign
    }

    /// Whether the renderer should draw a zero reference line.
    #[must_use]
    pub(crate) fn zero_line_visible(&self) -> bool {
        self.payload.zero_line
    }

    pub(crate) fn interval_bound_cols(&self) -> Option<(&'static str, &'static str)> {
        self.drawable_bounds()
            .map(|_| (INTERVAL_LOWER, INTERVAL_UPPER))
    }

    fn drawable_bounds(&self) -> Option<&crate::data::Bounds> {
        match self.payload.input.as_ref() {
            PlotInput::PointInterval { bounds, .. } => bounds.as_single(),
            PlotInput::Interaction { bounds, .. } | PlotInput::Forest { bounds, .. } => {
                Some(bounds)
            }
            PlotInput::Coefficient { input, .. } => input.bounds(),
            _ => self
                .payload
                .line_band
                .as_ref()
                .and_then(crate::input::SuppliedIntervals::as_single),
        }
    }

    pub(crate) fn interval_bands(&self) -> Option<&crate::data::IntervalBands> {
        match self.payload.input.as_ref() {
            PlotInput::PointInterval { bounds, .. } => bounds.as_levels(),
            _ => self.line_band_levels(),
        }
    }

    pub(crate) fn line_band_levels(&self) -> Option<&crate::data::IntervalBands> {
        self.payload
            .line_band
            .as_ref()
            .and_then(crate::input::SuppliedIntervals::as_levels)
    }

    pub(crate) fn line_band_configured(&self) -> bool {
        self.payload.line_band.is_some()
    }

    pub(crate) fn normal_band_spec(&self) -> Option<&crate::input::NormalBandInput> {
        self.payload.normal_band.as_ref()
    }

    pub(crate) fn normal_band_configured(&self) -> bool {
        self.payload.normal_band.is_some()
    }

    pub(crate) fn normal_metric_spec(&self) -> Option<crate::plots::NormalMetric> {
        self.payload.normal_band.as_ref().map(|b| b.metric)
    }

    pub(crate) fn bar_input(&self) -> Option<&BarInput> {
        match self.payload.input.as_ref() {
            PlotInput::Bar { input, .. } | PlotInput::HorizontalBar { input, .. } => Some(input),
            _ => None,
        }
    }

    pub(crate) fn bar_bound_cols(&self) -> Option<(&'static str, &'static str)> {
        self.bar_input()
            .and_then(BarInput::bounds)
            .map(|_| (BAR_INTERVAL_LOWER, BAR_INTERVAL_UPPER))
    }

    pub(crate) fn bar_units_col(&self) -> Option<&'static str> {
        self.data_column(BAR_UNITS).map(|_| BAR_UNITS)
    }

    pub(crate) fn estimate_status_values(&self) -> Option<&[crate::data::EstimateStatus]> {
        self.payload
            .estimate_status
            .as_ref()
            .map(crate::data::EstimateStatusBinding::statuses)
    }

    pub(crate) fn markers_visible(&self) -> bool {
        self.payload.markers_visible
    }

    /// Configured confidence-band policy for generated regression plots.
    #[must_use]
    pub(crate) const fn regression_band_spec(&self) -> RegressionBand {
        self.regression_band
    }

    /// Configured complete-path color and legend policy.
    #[must_use]
    pub(crate) const fn line_path_style_spec(&self) -> LinePathStyle {
        self.line_path_style
    }

    pub(crate) fn line_connection_spec(&self) -> Option<&crate::plots::ConnectionTemplate> {
        if self.kind == PlotKind::Step {
            Some(self.step_where.connection_template())
        } else {
            self.line_connection.as_deref()
        }
    }

    pub(crate) const fn step_where_spec(&self) -> crate::spec::StepWhere {
        self.step_where
    }

    /// Configured original-observation overlay.
    #[must_use]
    pub(crate) const fn raw_overlay_spec(&self) -> RawOverlay {
        self.raw_overlay
    }

    pub(crate) fn raincloud_geometry_input(&self) -> Option<&RaincloudGeometry> {
        match self.payload.input.as_ref() {
            PlotInput::Raincloud { input } => input.geometry_input(),
            _ => None,
        }
    }

    pub(crate) fn coefficient_reference_line_value(&self) -> Option<f64> {
        self.payload.coefficient_reference_line
    }

    pub(crate) fn forest_reference_value(&self) -> f64 {
        match self.payload.input.as_ref() {
            PlotInput::Forest { reference, .. } => *reference,
            _ => 0.0,
        }
    }

    pub(crate) fn axis_scale_spec(&self) -> AxisScale {
        self.payload.axes[0].scale.clone()
    }

    pub(crate) fn aspect_spec(&self) -> crate::coordinates::Aspect {
        self.payload.aspect
    }

    pub(crate) fn secondary_axes_spec(&self) -> &[crate::coordinates::SecondaryAxis] {
        &self.payload.secondary_axes
    }

    pub(crate) fn secondary_axis_slot(
        &self,
        axis_ref: &crate::coordinates::AxisRef,
    ) -> Option<usize> {
        let crate::coordinates::AxisRef::Secondary { side, index } = *axis_ref else {
            return None;
        };
        let mut seen = 0_usize;
        for (pos, sec) in self.payload.secondary_axes.iter().enumerate() {
            if sec.side() == side {
                if seen == index {
                    return Some(pos);
                }
                seen += 1;
            }
        }
        None
    }

    pub(crate) fn get_secondary_axis_spec(
        &self,
        axis_ref: &crate::coordinates::AxisRef,
    ) -> Option<&crate::coordinates::SecondaryAxis> {
        let pos = self.secondary_axis_slot(axis_ref)?;
        self.payload.secondary_axes.get(pos)
    }

    pub(crate) fn coordinates_spec(&self) -> &crate::coordinates::Coordinates {
        &self.payload.coordinates
    }

    pub(crate) fn coordinate_grids_spec(&self) -> &[crate::coordinates::CoordinateGrid] {
        &self.payload.coordinate_grids
    }

    pub(crate) fn floating_axes_spec(&self) -> &[crate::coordinates::FloatingAxis] {
        &self.payload.floating_axes
    }

    pub(crate) fn point_size_spec(
        &self,
    ) -> Option<(&crate::NumericValues, &crate::scales::SizeScale)> {
        matches!(self.kind, PlotKind::Scatter | PlotKind::Strip)
            .then(|| self.payload.point_size.as_ref()?.mapped())
            .flatten()
    }

    pub(crate) fn point_size_fixed_spec(&self) -> Option<f64> {
        matches!(self.kind, PlotKind::Scatter | PlotKind::Strip)
            .then(|| self.payload.point_size.as_ref()?.fixed())
            .flatten()
    }

    pub(crate) fn point_size_legend_spec(&self) -> bool {
        self.payload.point_size_legend
    }

    pub(crate) fn point_size_legend_values_spec(&self) -> Option<&[f64]> {
        self.payload
            .point_size_legend_values
            .as_ref()
            .map(|entry| entry.values.as_slice())
    }

    pub(crate) fn point_size_legend_values_entry(
        &self,
    ) -> Option<&super::description::PointSizeLegendValues> {
        self.payload.point_size_legend_values.as_ref()
    }

    pub(crate) fn point_size_label_spec(&self) -> &crate::Text {
        &self.payload.point_size_label
    }

    pub(crate) fn point_size_label_format_spec(&self) -> Option<&NumericFormat> {
        self.payload.point_size_label_format.as_deref()
    }

    pub(crate) fn point_color_spec(&self) -> Option<&crate::scales::ColorChannel> {
        matches!(self.kind, PlotKind::Scatter | PlotKind::Strip)
            .then_some(self.payload.point_color.as_ref())
            .flatten()
    }

    pub(crate) fn line_width_spec(
        &self,
    ) -> Option<(&crate::NumericValues, &crate::scales::WidthScale)> {
        (self.kind == PlotKind::Line)
            .then(|| self.payload.line_width.as_ref()?.mapped())
            .flatten()
    }

    pub(crate) fn line_width_fixed_spec(&self) -> Option<f64> {
        (self.kind == PlotKind::Line)
            .then(|| self.payload.line_width.as_ref()?.fixed())
            .flatten()
    }

    pub(crate) fn line_width_legend_spec(&self) -> bool {
        self.payload.line_width_legend
    }

    pub(crate) fn line_width_label_spec(&self) -> &crate::Text {
        &self.payload.line_width_label
    }

    pub(crate) fn line_width_label_format_spec(&self) -> Option<&NumericFormat> {
        self.payload.line_width_label_format.as_deref()
    }

    pub(crate) fn scale_groups_spec(&self) -> &[crate::scales::ScaleGroup] {
        &self.payload.scale_groups
    }

    pub(crate) fn shared_channel_domain(
        &self,
        channel: crate::scales::ScaleChannel,
    ) -> Option<(f64, f64)> {
        self.shared_channel_domain_for(crate::elements::LayerSlot::Primary, channel, None)
    }

    pub(crate) fn shared_channel_domain_for(
        &self,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<(f64, f64)> {
        self.payload
            .shared_channel_domains
            .get(&(slot, channel, component))
            .copied()
    }

    pub(crate) fn effective_scale_domain(
        &self,
        reference: &crate::scales::ScaleRef,
    ) -> Option<(f64, f64)> {
        let resolved = crate::scales::resolve::resolve_plot_scale(self, reference).ok()?;
        if !self.payload.scale_groups.is_empty() {
            let reconciled = crate::scales::resolve::reconcile_scale_groups(
                &self.payload.scale_groups,
                |sref| crate::scales::resolve::resolve_plot_scale(self, sref).map(|r| (0, r)),
            )
            .ok()?;
            let root_key = (
                crate::layout::PanelPath::root(),
                resolved.key.0,
                resolved.key.1,
                resolved.key.2,
            );
            if let Some(dom) = reconciled
                .numeric_domain(0, &resolved.scoped_key)
                .or_else(|| reconciled.numeric_domain(0, &root_key))
            {
                return Some(dom);
            }
        }
        self.payload
            .shared_channel_domains
            .get(&resolved.key)
            .copied()
            .or_else(|| resolved.descriptor.local_domain().ok().flatten())
    }

    pub(crate) const fn interaction_connectors_spec(&self) -> Option<bool> {
        self.interaction_connectors
    }

    pub(crate) const fn interaction_connectors_visible(&self) -> bool {
        match self.interaction_connectors {
            Some(visible) => visible,
            None => true,
        }
    }

    pub(crate) fn interaction_styles_spec(&self) -> Option<&[crate::plots::InteractionStyle]> {
        self.payload.interaction_styles.as_deref()
    }

    pub(crate) fn categorical_color_scale_spec(
        &self,
    ) -> Option<&crate::scales::CategoricalColorScale> {
        self.payload.categorical_color_scale.as_ref()
    }

    pub(crate) fn validate_categorical_colors<'a>(
        &self,
        levels: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), Error> {
        let Some(map) = self
            .categorical_color_scale_spec()
            .and_then(crate::scales::CategoricalColorScale::map)
            .filter(|_| !self.colors_by_sign())
        else {
            return Ok(());
        };
        for level in levels {
            let values = self
                .color_category_values()
                .ok_or_else(|| Error::Render("categorical map has no original source".into()))?;
            let key = crate::data::category::CategoryKey::from_raw(
                self.categorical_field()
                    .expect("prepared categorical field"),
                values.raw_category(level)?,
            );
            key.mapped_color(map)?;
        }
        Ok(())
    }

    /// Whether any attachment needs a single chart panel for annotation layout.
    #[must_use]
    pub(crate) fn has_panel_annotations(&self) -> bool {
        self.payload.added_layers.iter().any(|entry| {
            entry
                .as_authored()
                .and_then(crate::elements::AuthoredLayer::panel_annotation)
                .is_some()
        })
    }

    pub(crate) fn waterfall_input(&self) -> Option<&crate::input::WaterfallInput> {
        match self.payload.input.as_ref() {
            PlotInput::Waterfall { input } => Some(input),
            _ => None,
        }
    }

    pub(crate) fn waterfall_connectors(&self) -> bool {
        self.payload.waterfall_display.connectors.unwrap_or(true)
    }

    pub(crate) fn waterfall_terminal_total(&self) -> bool {
        self.payload
            .waterfall_display
            .terminal_total
            .unwrap_or_else(|| {
                !self
                    .waterfall_input()
                    .is_some_and(crate::input::WaterfallInput::is_stages)
            })
    }

    pub(crate) fn waterfall_direction_cues(&self) -> bool {
        self.payload
            .waterfall_display
            .direction_cues
            .unwrap_or_else(|| {
                !(self
                    .waterfall_input()
                    .is_some_and(crate::input::WaterfallInput::is_stages)
                    && self.series_values().is_some())
            })
    }

    /// Caller-owned waterfall annotation labels, if configured.
    #[must_use]
    pub(crate) fn waterfall_labels_spec(&self) -> Option<&WaterfallLabels> {
        self.payload.waterfall_labels.as_ref()
    }

    pub(crate) fn total_format_spec(
        &self,
    ) -> Option<&std::sync::Arc<crate::numeric::format::NumericFormat>> {
        self.payload.total_format.as_ref()
    }

    pub(crate) fn stage_funnel_encoding(&self) -> crate::plots::StageFunnelEncoding {
        self.payload.stage_funnel_display.encoding
    }

    pub(crate) fn stage_funnel_connectors(&self) -> bool {
        self.payload.stage_funnel_display.connectors
    }

    pub(crate) fn stage_funnel_show_values(&self) -> bool {
        self.payload.stage_funnel_display.show_values
    }

    pub(crate) fn stage_funnel_percent_labels(&self) -> &[crate::plots::StageFunnelDenominator] {
        &self.payload.stage_funnel_display.percent_labels
    }

    pub(crate) fn stage_value_format_spec(
        &self,
    ) -> Option<&std::sync::Arc<crate::numeric::format::NumericFormat>> {
        self.payload.stage_value_format.as_ref()
    }

    pub(crate) fn stage_percent_format_spec(
        &self,
    ) -> Option<&std::sync::Arc<crate::numeric::format::NumericFormat>> {
        self.payload.stage_percent_format.as_ref()
    }

    pub(crate) fn dumbbell_right_col(&self) -> Option<&'static str> {
        matches!(self.payload.input.as_ref(), PlotInput::Dumbbell { .. }).then_some(DUMBBELL_RIGHT)
    }

    /// Required endpoint labels and colors for a dumbbell plot.
    #[must_use]
    pub(crate) fn dumbbell_endpoints_spec(&self) -> Option<&DumbbellEndpoints> {
        match self.payload.input.as_ref() {
            PlotInput::Dumbbell { endpoints, .. } => Some(endpoints),
            _ => None,
        }
    }

    pub(crate) fn prose(&self) -> [Option<&crate::Text>; 3] {
        [&self.title, &self.subtitle, &self.payload.caption].map(crate::Text::provided)
    }

    pub(crate) fn prose_alignments(&self) -> [Option<crate::text::TextAlignment>; 3] {
        [&self.title, &self.subtitle, &self.payload.caption].map(crate::Text::alignment_request)
    }

    pub(crate) fn copy_prose(&self) -> Result<[crate::Text; 3], Error> {
        Ok([
            self.title.try_copy()?,
            self.subtitle.try_copy()?,
            self.payload.caption.try_copy()?,
        ])
    }

    pub(crate) fn same_prose(&self, prose: &[crate::Text; 3]) -> bool {
        [&self.title, &self.subtitle, &self.payload.caption]
            .into_iter()
            .zip(prose)
            .all(|(left, right)| left == right)
    }

    pub(super) fn validate_recipe_text(&self) -> Result<(), Error> {
        self.visit_display_text(crate::Text::validate_recipe_text)
    }

    pub(crate) fn validate_display_text(&self) -> Result<(), Error> {
        self.visit_display_text(crate::Text::validate_content)
    }

    fn visit_display_text(
        &self,
        mut authored: impl FnMut(&crate::Text, &str) -> crate::Result<()>,
    ) -> Result<(), Error> {
        let payload = &self.payload;
        for (value, role) in [
            (&self.title, "plot title"),
            (&self.subtitle, "plot subtitle"),
            (&payload.caption, "plot caption"),
            (&payload.x_label, "x-axis title"),
            (&payload.y_label, "y-axis title"),
            (&payload.raincloud_hue_label, "raincloud hue guide title"),
            (&payload.color_label, "color guide title"),
            (&payload.point_size_label, "point-size guide title"),
            (&payload.line_width_label, "line-width guide title"),
        ] {
            if value.is_provided() {
                authored(value, role)?;
            }
        }
        for (axis, name) in payload.axes.iter().zip(["x-axis", "y-axis"]) {
            for (index, label) in axis.exact_labels().enumerate() {
                authored(label, &format!("{name} tick label {index}"))?;
            }
        }
        for (options, role) in payload
            .secondary_axes
            .iter()
            .map(|a| (a.get_options(), "secondary axis title"))
            .chain(
                payload
                    .floating_axes
                    .iter()
                    .map(|a| (&a.options, "floating axis title")),
            )
            .chain(
                payload
                    .local_axis_overrides
                    .iter()
                    .map(|(_, _, a)| (a, "panel axis title")),
            )
        {
            for (index, label) in options.display_labels().enumerate() {
                authored(
                    label,
                    &format!("{} tick label {index}", role.trim_end_matches(" title")),
                )?;
            }
            if let Some(text) = &options.label {
                authored(text, role)?;
            }
        }
        if let crate::elements::LayerKey::Label(text) = &payload.series_key {
            authored(text, "series key")?;
        }
        for layer in &payload.point_layers {
            if let Some(text) = layer.legend_content() {
                authored(text, "point layer legend label")?;
            }
        }
        for entry in &payload.added_layers {
            let key = entry.as_scientific().map_or_else(
                || entry.content.layer_key(),
                |s| &s.source.payload.series_key,
            );
            if let crate::elements::LayerKey::Label(text) = key {
                authored(text, "layer key")?;
            }
        }
        for annotation in &payload.heatmap_null_row_annotations {
            authored(annotation.get_text(), "heatmap fully-null row annotation")?;
        }
        if let Some(labels) = &payload.waterfall_labels {
            authored(labels.get_base(), "waterfall base label")?;
            authored(labels.get_terminal(), "waterfall terminal label")?;
        }
        for entry in &payload.added_layers {
            if let Some(layer) = entry.as_authored() {
                for element in &layer.elements {
                    element.visit_text(&mut authored)?;
                }
            }
        }
        for edit in payload.element_overrides.values() {
            if let Some(text) = &edit.text {
                authored(text, "element text edit")?;
            }
        }
        Ok(())
    }

    pub(crate) fn resolve_label(&self, raw: &str) -> Result<String, Error> {
        self.payload.labels.resolve(raw)
    }

    pub(crate) fn get_labels(&self) -> &crate::formatting::Labels {
        &self.payload.labels
    }

    pub(crate) fn resolve_level_key(
        &self,
        col: Option<&crate::CategoryValues>,
        raw: &str,
    ) -> crate::data::RawKey {
        col.and_then(|c| c.key_for_level(raw))
            .or_else(|| {
                self.payload
                    .labels
                    .captured_identity(raw)
                    .map(|(k, _)| k.clone())
            })
            .unwrap_or_else(|| crate::data::RawKey::from(raw))
    }

    /// Neutral LinePath and Trajectory use hue only for point paint.
    pub(crate) fn line_uses_hue_partition(&self) -> bool {
        matches!(
            self.kind(),
            PlotKind::Line
                | PlotKind::Step
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
        ) || (self.kind() == PlotKind::LinePath
            && self.line_path_style_spec() == LinePathStyle::Hue)
    }

    /// Actual connection dimensions, in ElementInfo order. A constructor
    /// group takes priority over optional channels on an erased owner.
    pub(crate) fn line_group_columns(
        &self,
    ) -> (
        Option<&crate::CategoryValues>,
        Option<&crate::CategoryValues>,
    ) {
        let group = self.legend_group_values();
        let hue = self
            .legend_hue_values()
            .filter(|_| self.line_uses_hue_partition() && !self.same_group_hue_field());
        (hue, group)
    }

    pub(crate) fn line_group_domain(&self) -> Option<Arc<crate::data::group_key::LineGroupDomain>> {
        if !matches!(
            self.kind(),
            PlotKind::Line
                | PlotKind::Step
                | PlotKind::LinePath
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
        ) {
            return None;
        }
        let (hue, group) = self.line_group_columns();
        (hue.is_some() || group.is_some()).then(|| {
            Arc::new(crate::data::group_key::LineGroupDomain {
                fields: [
                    hue.map(crate::CategoryValues::original_field),
                    group.map(crate::CategoryValues::original_field),
                ],
                label: None,
            })
        })
    }

    pub(crate) fn distribution_aggregate_key(&self, slot: usize) -> Option<crate::data::GroupKey> {
        if let Some(summary) = self.boxplot_summary_input() {
            return summary.groups().keys().get(slot).cloned();
        }
        if let Some(summary) = self.boxenplot_summary_input() {
            return summary.get_centers().groups().keys().get(slot).cloned();
        }
        if let Some(profiles) = self.supplied_profiles_input() {
            return profiles.groups().keys().get(slot).cloned();
        }
        let (positions, _) = self.input_ref().positions()?;
        let category = positions.values().position_key(slot)?;
        Some(match self.legend_group_values() {
            Some(series) => crate::data::GroupKey::tuple([category, series.key_at(slot)?]),
            None => crate::data::GroupKey::single(category),
        })
    }

    pub(crate) fn resolve_mark_group_key(
        &self,
        hue: Option<&str>,
        group: Option<&str>,
        category: Option<&str>,
    ) -> Option<crate::data::GroupKey> {
        if let Some(raw) = hue {
            let col = self
                .hue_col()
                .and_then(|name| match self.data_column(name) {
                    Some(DataColumn::Category(cv)) => Some(cv),
                    _ => None,
                })
                .or_else(|| match self.payload.input.as_ref() {
                    PlotInput::Raincloud { input } => {
                        input.geometry_input().and_then(|g| g.data.hue.as_ref())
                    }
                    _ => None,
                })
                .or_else(|| self.color_category_values());
            return Some(crate::data::GroupKey::single(
                self.resolve_level_key(col, raw),
            ));
        }
        if let Some(raw) = group {
            let col = self
                .group_col()
                .and_then(|name| match self.data_column(name) {
                    Some(DataColumn::Category(cv)) => Some(cv),
                    _ => None,
                })
                .or(self.payload.series.as_ref())
                .or_else(|| self.payload.input.required_series());
            return Some(crate::data::GroupKey::single(
                self.resolve_level_key(col, raw),
            ));
        }
        let raw = category?;
        let col = self
            .automatic_axis_category_values(self.kind(), true)
            .or_else(|| self.automatic_axis_category_values(self.kind(), false));
        Some(crate::data::GroupKey::single(
            self.resolve_level_key(col, raw),
        ))
    }

    pub(crate) fn resolve_axis_key_domain(
        &self,
        domain: &str,
        entries: &[(&str, &crate::data::RawKey, Option<&str>, bool)],
    ) -> Result<Vec<String>, Error> {
        self.payload.labels.resolve_key_domain(domain, entries)
    }

    pub(crate) fn resolve_axis_label_domain<'b>(
        &self,
        domain: &str,
        raw_labels: impl IntoIterator<Item = &'b str>,
    ) -> Result<Vec<String>, Error> {
        self.payload.labels.resolve_domain(domain, raw_labels)
    }

    pub(crate) fn copy_axis_titles(&self) -> Result<[crate::Text; 2], Error> {
        Ok([
            self.payload.x_label.try_copy()?,
            self.payload.y_label.try_copy()?,
        ])
    }

    pub(crate) fn same_axis_titles(&self, titles: &[crate::Text; 2]) -> bool {
        self.payload.x_label == titles[0] && self.payload.y_label == titles[1]
    }

    pub(crate) fn prepare_axis_labels(
        &self,
        policy: Option<&crate::formatting::Labels>,
        ticks_present_unit: impl Fn(usize) -> bool,
    ) -> Result<[Option<crate::Text>; 2], Error> {
        let mut labels = [None, None];
        for (side, ((target, source), authored)) in labels
            .iter_mut()
            .zip(self.axis_label_sources(self.kind))
            .zip([
                self.payload.x_label.provided(),
                self.payload.y_label.provided(),
            ])
            .enumerate()
        {
            *target = if let Some(text) = authored {
                text.validate_content("axis title")?;
                Some(text.try_copy()?)
            } else {
                source
                    .map(|(raw, inferred)| {
                        if inferred {
                            policy
                                .unwrap_or(&self.payload.labels)
                                .resolve(raw)
                                .map(crate::Text::from)
                        } else if self.kind == PlotKind::Density
                            || self.kind == PlotKind::Ecdf
                            || (self.kind == PlotKind::Histogram
                                && matches!(
                                    self.histogram_stat_spec(),
                                    HistogramStat::Percent
                                        | HistogramStat::Probability
                                        | HistogramStat::Density
                                ))
                        {
                            self.payload
                                .distribution_normalization
                                .axis_title(raw, policy.unwrap_or(&self.payload.labels))
                                .map(crate::Text::from)
                        } else {
                            crate::text::validate_for(raw, "axis title")?;
                            crate::data::source::copy_source_string(raw).map(crate::Text::from)
                        }
                    })
                    .transpose()?
            };
            if authored.is_none() {
                if self.payload.position.fills() && side == self.payload.axis_order.pair([0, 1])[1]
                {
                    if let Some(title) = target {
                        *title = crate::Text::from(format!("Group share of {}", title.as_str()));
                    }
                }
                if let Some(unit) = self.payload.axes[side]
                    .effective_unit()
                    .filter(|_| !ticks_present_unit(side))
                {
                    let name = target.as_ref().map_or("", crate::Text::as_str);
                    *target = Some(unit.display_title(name)?);
                }
            }
        }
        Ok(labels)
    }

    pub(crate) fn resolve_label_domain<'b>(
        &self,
        domain: &str,
        raw_labels: impl IntoIterator<Item = &'b str>,
    ) -> Result<Vec<String>, crate::Error> {
        self.payload.labels.resolve_domain(domain, raw_labels)
    }

    fn axis_label_sources(&self, kind: PlotKind) -> [Option<(&str, bool)>; 2] {
        let x_name = self.payload.input.x_name().map(|name| (name, true));
        let y_name = self.payload.input.y_name().map(|name| (name, true));
        if kind == PlotKind::Dotplot {
            let mut names = [None, None];
            names[self.dotplot_value_axis()] = x_name;
            return names;
        }
        let x = match kind {
            PlotKind::HorizontalBar
            | PlotKind::StackedHorizontalBar
            | PlotKind::Waterfall
            | PlotKind::Ridgeline
            | PlotKind::Dumbbell => y_name,
            PlotKind::Qq => Some(("Theoretical normal quantiles", false)),
            PlotKind::Histogram => self
                .histogram_geometry_input()
                .map_or_else(|| x_name, |input| Some((input.get_value_dimension(), true))),
            PlotKind::Raincloud => self.raincloud_geometry_input().map_or_else(
                || x_name,
                |input| Some((input.data.category_dimension.as_str(), true)),
            ),
            PlotKind::Matrix => None,
            _ => x_name,
        };
        let y = match kind {
            PlotKind::HorizontalBar
            | PlotKind::StackedHorizontalBar
            | PlotKind::Waterfall
            | PlotKind::Ridgeline
            | PlotKind::Dumbbell
            | PlotKind::Qq => x_name,
            PlotKind::Histogram
                if self.payload.histogram_cumulative != crate::stats::Cumulative::Off =>
            {
                Some((self.cumulative_label(), false))
            }
            PlotKind::Histogram => self.histogram_geometry_input().map_or_else(
                || match self.histogram_stat_spec() {
                    HistogramStat::Count if self.payload.input.distribution_weights().is_some() => {
                        Some(("Mass", false))
                    }
                    HistogramStat::Count => Some(("Count", false)),
                    HistogramStat::Frequency => Some(("Frequency", false)),
                    HistogramStat::Percent => Some(("Percent", false)),
                    HistogramStat::Probability => Some(("Probability", false)),
                    HistogramStat::Density => Some(("Density", false)),
                },
                |input| Some((input.get_height_dimension(), true)),
            ),
            PlotKind::Raincloud => self.raincloud_geometry_input().map_or_else(
                || y_name,
                |input| Some((input.data.value_dimension.as_str(), true)),
            ),
            PlotKind::Density if self.is_supplied_density() => y_name,
            PlotKind::Density if self.payload.density_domain.cumulative => {
                Some(("Cumulative probability", false))
            }
            PlotKind::Density => Some(("Density", false)),
            PlotKind::Ecdf => Some((
                match self.ecdf_stat_spec() {
                    crate::spec::EcdfStat::Proportion => "Proportion",
                    crate::spec::EcdfStat::Count => "Count",
                    crate::spec::EcdfStat::Percent => "Percent",
                },
                false,
            )),
            PlotKind::Matrix => None,
            _ => y_name,
        };
        self.payload.axis_order.pair([x, y])
    }

    fn prepare_color_title(
        &self,
        policy: Option<&crate::formatting::Labels>,
        source: Option<&str>,
        unit: Option<&crate::units::Unit>,
    ) -> Result<crate::Text, Error> {
        if let Some(label) = self.payload.color_label.provided() {
            label.validate_content("color guide title")?;
            return label.try_copy();
        }
        let labels = policy.unwrap_or(&self.payload.labels);
        match compose_color_title(labels, source, unit)? {
            Some(text) => self.payload.color_label.resolve_generated(text),
            None => omitted_color_title(&self.payload.color_label),
        }
    }

    pub(crate) fn prepare_color_label(
        &self,
        policy: Option<&crate::formatting::Labels>,
    ) -> Result<crate::Text, Error> {
        if let Some(label) = self.payload.color_label.provided() {
            label.validate_content("color guide title")?;
            return label.try_copy();
        }
        if self.kind() == PlotKind::CalendarHeatmap
            && self.calendar_aggregate_spec() == Some(crate::spec::CalendarAggregate::Count)
        {
            return self.prepare_color_title(policy, Some("Count"), None);
        }
        let Some(values) = self.color_values() else {
            return omitted_color_title(&self.payload.color_label);
        };
        let labels = policy.unwrap_or(&self.payload.labels);
        let mut source = Some(values.raw_name());
        if self.kind().uses_heatmap()
            && self.payload.input.grid_primary()?.is_some()
            && values.name() == "Value"
            && labels.resolve_color_source(values.raw_name())? == "Value"
        {
            source = None;
        }
        let unit = self
            .payload
            .calendar_color_map
            .as_ref()
            .map(crate::units::Converter::target)
            .or_else(|| values.get_unit());
        self.prepare_color_title(policy, source, unit)
    }

    pub(crate) fn prepare_numeric_color_label(
        &self,
        policy: Option<&crate::formatting::Labels>,
        values: &crate::NumericValues,
        unit: Option<&crate::units::Unit>,
    ) -> Result<crate::Text, Error> {
        let unit = unit.or_else(|| values.get_unit());
        self.prepare_color_title(policy, Some(values.raw_name()), unit)
    }

    pub(crate) fn prepare_categorical_color_label(
        &self,
        policy: Option<&crate::formatting::Labels>,
        values: &crate::CategoryValues,
    ) -> Result<crate::Text, Error> {
        self.prepare_color_title(policy, Some(values.name()), None)
    }

    pub(crate) fn prepare_component_color_labels(
        &self,
        policy: Option<&crate::formatting::Labels>,
        values: &[crate::NumericValues],
        scale: &crate::scales::ComponentColorScale,
    ) -> Result<Vec<crate::Text>, Error> {
        if let Some(label) = self.payload.color_label.provided() {
            label.validate_content("color guide title")?;
            let mut titles = Vec::new();
            titles.try_reserve_exact(scale.arity()).map_err(|error| {
                Error::Render(format!("component color titles allocation: {error}").into())
            })?;
            for _ in 0..scale.arity() {
                titles.push(label.try_copy()?);
            }
            return Ok(titles);
        }
        let labels = policy.unwrap_or(&self.payload.labels);
        component_color_titles(&self.payload.color_label, labels, values, scale)
    }

    pub(crate) fn automatic_color_title(
        labels: &crate::formatting::Labels,
        source: Option<&str>,
        unit: Option<&crate::units::Unit>,
    ) -> Result<crate::Text, Error> {
        match compose_color_title(labels, source, unit)? {
            Some(text) => Ok(text),
            None => omitted_color_title(&crate::Text::UNSET),
        }
    }

    pub(crate) fn automatic_component_color_titles(
        labels: &crate::formatting::Labels,
        values: &[crate::NumericValues],
        scale: &crate::scales::ComponentColorScale,
    ) -> Result<Vec<crate::Text>, Error> {
        component_color_titles(&crate::Text::UNSET, labels, values, scale)
    }

    pub(crate) fn color_dimension_key(&self) -> Option<&str> {
        self.color_values().map(crate::NumericValues::raw_name)
    }

    pub(crate) fn legend_group_values(&self) -> Option<&crate::CategoryValues> {
        if let Some(series) = self.input_ref().supplied_series() {
            return series.groups(false).ok();
        }
        if self.kind.uses_unified_series() {
            self.series_values()
        } else {
            self.group_values()
        }
    }

    pub(crate) fn legend_hue_values(&self) -> Option<&crate::CategoryValues> {
        if let PlotInput::Waffle(input) = self.input_ref() {
            return Some(input.categories());
        }
        if let Some(input) = self.raincloud_geometry_input() {
            return input.data.hue.as_ref();
        }
        if let Some(series) = self.input_ref().supplied_series() {
            return series.groups(false).ok();
        }
        if self.kind.uses_unified_series() {
            self.series_values()
        } else {
            self.payload.hue.as_ref()
        }
    }

    pub(crate) fn same_group_hue_field(&self) -> bool {
        crate::data::group_key::StatisticalGroups::new(
            self.legend_group_values(),
            self.legend_hue_values(),
        )
        .collapsed()
    }

    pub(crate) fn collective_legend_identity(
        &self,
        pair: &crate::data::CollectivePair,
    ) -> Result<crate::decorations::legend::GuideEntryIdentity, Error> {
        use crate::decorations::legend::GuideEntryIdentity;
        let group = self.legend_group_values().zip(pair.group.as_deref());
        let hue = self.legend_hue_values().zip(pair.hue.as_deref());
        Ok(match (group, hue) {
            (Some((group, group_value)), Some((hue, hue_value))) => {
                let group_field = group.raw_field();
                let hue_field = hue.raw_field();
                let group_value = group.raw_category(group_value)?;
                let hue_value = hue.raw_category(hue_value)?;
                if group_field == hue_field {
                    if group_value != hue_value {
                        return Err(Error::Render(
                            "same-field collective legend identity contains different original values".into(),
                        ));
                    }
                    GuideEntryIdentity::category(group_field, group_value)
                } else {
                    GuideEntryIdentity::pair(group_field, group_value, hue_field, hue_value)
                }
            }
            (Some((field, value)), None) | (None, Some((field, value))) => {
                GuideEntryIdentity::category(field.raw_field(), field.raw_category(value)?)
            }
            _ => {
                return Err(Error::Render(
                    "collective legend identity has no resolved group or hue value".into(),
                ))
            }
        })
    }

    /// Resolve the actual field and category behind a prepared renderer level.
    pub(crate) fn guide_category_identity(
        &self,
        field: &str,
        label: &str,
    ) -> Result<crate::decorations::legend::GuideEntryIdentity, Error> {
        use crate::{data::category::RawField, decorations::legend::GuideEntryIdentity};
        if let Some(input) = self.raincloud_geometry_input() {
            if input.data.hue_dimension.as_deref() == Some(field) {
                let values =
                    input.data.hue.as_ref().ok_or_else(|| {
                        Error::Render("supplied hue dimension has no values".into())
                    })?;
                return Ok(GuideEntryIdentity::category(
                    RawField::new(field)?,
                    values.raw_category(label)?,
                ));
            }
        }
        let values = [self.legend_group_values(), self.legend_hue_values()]
            .into_iter()
            .flatten()
            .find(|values| values.name() == field)
            .ok_or_else(|| Error::Render("categorical guide entry has no prepared field".into()))?;
        Ok(GuideEntryIdentity::category(
            values.raw_field(),
            values.raw_category(label)?,
        ))
    }

    pub(crate) fn point_legend_identity(
        &self,
        label: &str,
    ) -> Result<crate::decorations::legend::GuideEntryIdentity, Error> {
        let field = self
            .payload
            .interaction_styles
            .as_ref()
            .and(self.group_name())
            .or_else(|| self.hue_dimension_key())
            .ok_or_else(|| Error::Render("categorical guide entry has no prepared field".into()))?;
        self.guide_category_identity(field, label)
    }

    pub(crate) fn color_guide_field(&self) -> Option<crate::data::category::RawField> {
        self.color_values().map(crate::NumericValues::raw_field)
    }

    pub(crate) fn hue_dimension_key(&self) -> Option<&str> {
        if let PlotInput::Waffle(input) = self.input_ref() {
            return Some(input.categories().name());
        }
        self.hue_name()
            .or_else(|| {
                self.raincloud_geometry_input()
                    .and_then(|input| input.data.hue_dimension.as_deref())
            })
            .or_else(|| {
                self.input_ref()
                    .supplied_series()
                    .map(|p| p.values().name())
            })
    }

    pub(crate) fn categorical_color_field(&self) -> Option<crate::data::category::RawField> {
        if self.colors_by_sign() {
            return None;
        }
        if self.hue_dimension_key().is_some()
            || (self.kind() == crate::plots::PlotKind::Interaction && self.group_name().is_some())
        {
            self.categorical_field()
        } else {
            None
        }
    }

    pub(crate) fn color_category_values(&self) -> Option<&crate::CategoryValues> {
        if let Some(hue) = self.legend_hue_values() {
            return Some(hue);
        }
        match self.kind() {
            crate::plots::PlotKind::Interaction => self.legend_group_values(),
            crate::plots::PlotKind::Bar
            | crate::plots::PlotKind::HorizontalBar
            | crate::plots::PlotKind::StackedBar
            | crate::plots::PlotKind::StackedHorizontalBar
            | crate::plots::PlotKind::Boxplot
            | crate::plots::PlotKind::Boxenplot
            | crate::plots::PlotKind::Violin
            | crate::plots::PlotKind::Ridgeline
            | crate::plots::PlotKind::Raincloud => self
                .x_data_column()
                .and_then(|column| match column {
                    DataColumn::Category(values) => Some(values),
                    _ => None,
                })
                .or_else(|| {
                    self.raincloud_geometry_input().and_then(|input| {
                        input.data.category.groups(self.payload.native_scale).ok()
                    })
                }),
            _ => None,
        }
    }

    pub(crate) fn categorical_field(&self) -> Option<crate::data::category::RawField> {
        if let PlotInput::Waffle(input) = self.input_ref() {
            return Some(input.categories().raw_field());
        }
        self.hue_field()
            .or_else(|| {
                self.raincloud_geometry_input()
                    .and_then(|input| input.data.hue_dimension.as_deref())
                    .map(|field| {
                        crate::data::category::RawField::from_shared(std::sync::Arc::from(field))
                    })
            })
            .or_else(|| {
                if self.kind() == crate::plots::PlotKind::Interaction {
                    self.group_values().map(crate::CategoryValues::raw_field)
                } else if matches!(
                    self.kind(),
                    crate::plots::PlotKind::Bar
                        | crate::plots::PlotKind::HorizontalBar
                        | crate::plots::PlotKind::StackedBar
                        | crate::plots::PlotKind::StackedHorizontalBar
                        | crate::plots::PlotKind::Boxplot
                        | crate::plots::PlotKind::Boxenplot
                        | crate::plots::PlotKind::Violin
                        | crate::plots::PlotKind::Ridgeline
                        | crate::plots::PlotKind::Raincloud
                ) {
                    self.x_data_column()
                        .and_then(|column| match column {
                            DataColumn::Category(values) => Some(values.raw_field()),
                            _ => None,
                        })
                        .or_else(|| {
                            self.raincloud_geometry_input().map(|input| {
                                crate::data::category::RawField::from_shared(std::sync::Arc::from(
                                    input.data.category_dimension.as_str(),
                                ))
                            })
                        })
                } else {
                    None
                }
            })
    }

    /// Borrow x-axis scale configuration.
    #[must_use]
    pub(crate) fn x_axis_spec(&self) -> &AuthoredAxisSpec {
        &self.payload.axes[0]
    }

    pub(crate) fn explicit_x_ticks(&self) -> Option<&[DisplayTick]> {
        self.payload.axes[0].exact_ticks.as_deref()
    }

    pub(crate) fn stem_head_spec(&self) -> crate::plots::StemHead {
        self.payload.stem_head
    }

    pub(crate) fn stem_orientation_spec(&self) -> crate::coordinates::Orientation {
        match self.payload.input.as_ref() {
            PlotInput::Stem { orientation, .. } => *orientation,
            _ => crate::coordinates::Orientation::Vertical,
        }
    }

    pub(crate) fn rug_side_spec(&self) -> crate::coordinates::AxisSide {
        match self.payload.input.as_ref() {
            PlotInput::Rugplot { side, .. } => *side,
            _ => crate::coordinates::AxisSide::Bottom,
        }
    }

    pub(crate) fn rug_length_spec(&self) -> Option<&crate::theme::RelativeSpacing> {
        self.payload.rug_length.as_ref()
    }

    pub(crate) fn rug_baseline_spec(&self) -> crate::plots::RugBaseline {
        self.payload.rug_baseline
    }

    pub(crate) fn strip_orientation_spec(&self) -> crate::coordinates::Orientation {
        match self.payload.input.as_ref() {
            PlotInput::Strip { orientation, .. } => *orientation,
            _ => crate::coordinates::Orientation::Vertical,
        }
    }

    pub(crate) fn event_orientation_spec(&self) -> crate::coordinates::Orientation {
        match self.payload.input.as_ref() {
            PlotInput::Eventplot { orientation, .. } => *orientation,
            _ => crate::coordinates::Orientation::Horizontal,
        }
    }

    pub(crate) fn event_length_spec(&self) -> Option<&crate::theme::RelativeSpacing> {
        self.payload.event_length.as_ref()
    }

    /// Physical axis of the sample or supplied positions, including mounted strips.
    pub(crate) fn dotplot_value_axis(&self) -> usize {
        let logical = crate::plots::dotplot::value_axis_index(self.payload.dotplot.orientation);
        self.payload.axis_order.pair([0, 1])[logical]
    }

    fn dotplot_axis_role(&self, side: usize) -> Option<crate::data::DataRole> {
        let value_side = crate::plots::dotplot::value_axis_index(self.payload.dotplot.orientation);
        if side != value_side {
            return None;
        }
        Some(match self.payload.input.as_ref() {
            PlotInput::Dotplot(crate::input::dotplot::DotplotInput::BinCenters { .. }) => {
                crate::data::DataRole::Center
            }
            PlotInput::Dotplot(crate::input::dotplot::DotplotInput::BinEdges { .. }) => {
                crate::data::DataRole::Edges
            }
            PlotInput::Dotplot(crate::input::dotplot::DotplotInput::Quantiles { .. }) => {
                crate::data::DataRole::QuantileValues
            }
            _ => crate::data::DataRole::Value,
        })
    }

    fn dotplot_axis_column<'a>(
        &self,
        input: &'a crate::input::dotplot::DotplotInput,
        side: usize,
    ) -> Option<DataColumn<'a>> {
        (side == crate::plots::dotplot::value_axis_index(self.payload.dotplot.orientation))
            .then(|| DataColumn::Numeric(input.measurement()))
    }

    pub(crate) fn timeline_overlap_spec(&self) -> crate::plots::TimelineOverlap {
        match self.payload.input.as_ref() {
            PlotInput::Timeline { overlap, .. } => *overlap,
            _ => crate::plots::TimelineOverlap::Overlay,
        }
    }

    pub(crate) fn ohlc_style_spec(&self) -> crate::plots::OhlcStyle {
        match self.payload.input.as_ref() {
            PlotInput::Ohlc { style, .. } => *style,
            _ => crate::plots::OhlcStyle::Candle,
        }
    }

    pub(crate) fn indicator_input(&self) -> Option<&crate::input::indicator::IndicatorInput> {
        match self.payload.input.as_ref() {
            PlotInput::Indicator(input) => Some(input),
            _ => None,
        }
    }

    pub(crate) fn indicator_spec(&self) -> &crate::plots::indicator::IndicatorSpec {
        &self.payload.indicator
    }

    pub(crate) fn indicator_number_format_spec(&self) -> Option<&Arc<NumericFormat>> {
        self.payload.indicator.number_format.as_ref()
    }

    pub(crate) fn indicator_delta_format_spec(&self) -> Option<&Arc<NumericFormat>> {
        self.payload.indicator.delta_format.as_ref()
    }

    pub(crate) fn y_axis_spec(&self) -> &AuthoredAxisSpec {
        &self.payload.axes[1]
    }

    pub(crate) fn explicit_y_ticks(&self) -> Option<&[DisplayTick]> {
        self.payload.axes[1].exact_ticks.as_deref()
    }

    pub(crate) fn guides(&self) -> impl Iterator<Item = &GuideSpec> {
        self.added_layers_spec()
            .iter()
            .filter_map(super::AddedLayerEntry::guide)
    }

    pub(crate) fn point_layers(&self) -> &[PointLayer] {
        &self.payload.point_layers
    }

    pub(crate) fn bar_point_layers(&self) -> &[BarPointLayer] {
        &self.payload.bar_point_layers
    }

    pub(crate) fn significance_annotations(
        &self,
    ) -> &[crate::significance::SignificanceAnnotation] {
        &self.payload.significance
    }

    pub(crate) const fn sizing_request(&self) -> crate::layout::RootRequest {
        self.root_size
    }

    pub(crate) fn set_sizing_request(&mut self, request: crate::layout::RootRequest) {
        self.root_size = request;
    }

    pub(crate) fn inherit_composition_theme(&mut self, parent: &crate::Theme) {
        if self.payload.theme.is_none() {
            self.payload_mut().theme = Some(std::sync::Arc::new(parent.clone()));
        }
    }

    pub(crate) fn matrix_variables(&self) -> Option<&crate::data::VariableValues> {
        match self.payload.input.as_ref() {
            PlotInput::Matrix { variables } => Some(variables),
            _ => None,
        }
    }

    pub(crate) fn bar_width_spec(&self) -> Option<&crate::plots::MarkWidth> {
        self.payload.bar_width.as_ref()
    }

    pub(crate) fn bar_align_spec(&self) -> crate::plots::BarAlign {
        self.payload.bar_align
    }

    pub(crate) fn bar_baseline_spec(&self) -> Option<&crate::plots::Baseline> {
        self.payload.bar_baseline.as_ref()
    }

    pub(crate) fn bar_labels_spec(&self) -> Option<&crate::plots::BarLabels> {
        self.payload.bar_labels.as_ref()
    }

    pub(crate) fn bar_label_format_spec(&self) -> Option<&Arc<NumericFormat>> {
        self.payload.bar_label_format.as_ref()
    }

    pub(crate) fn stairs_orientation_spec(&self) -> crate::coordinates::Orientation {
        self.payload.stairs_orientation
    }

    pub(crate) fn stairs_fill_spec(&self) -> bool {
        self.payload.stairs_fill
    }

    pub(crate) fn stairs_close_chord_spec(&self) -> bool {
        self.payload.stairs_close_chord
    }

    pub(crate) fn fill_orientation_spec(&self) -> crate::coordinates::Orientation {
        self.payload.fill_orientation
    }

    pub(crate) fn fill_interpolate_spec(&self) -> crate::plots::FillInterpolate {
        self.payload.fill_interpolate
    }

    pub(crate) fn bar_spacing_ref(&self) -> &BarSpacing {
        &self.payload.bar_spacing
    }

    pub(crate) fn legend_uses_panel_backdrop(&self) -> bool {
        let position = self.legend_position_spec();
        position != LegendPosition::Auto && !crate::decorations::plan::is_outside(position)
    }

    pub(crate) fn point_style(
        &self,
        theme: &crate::theme::ResolvedTheme,
        color: (u8, u8, u8),
        radius: u32,
    ) -> PointStyle {
        theme.marks.get_points().get_primary().backend_style(
            color,
            radius,
            self.payload.point_outline_visible,
            theme.known_panel_background(),
        )
    }

    pub(crate) fn legend_point_style(
        &self,
        theme: &crate::theme::ResolvedTheme,
        color: (u8, u8, u8),
        radius: u32,
    ) -> PointStyle {
        theme.marks.get_points().get_primary().backend_style(
            color,
            radius,
            self.payload.point_outline_visible,
            theme.known_legend_background(self.legend_uses_panel_backdrop()),
        )
    }

    pub(crate) fn distribution_point_style(
        &self,
        theme: &crate::theme::ResolvedTheme,
        role: &crate::theme::mark::SizedPointTheme,
        color: (u8, u8, u8),
    ) -> PointStyle {
        role.backend_style(
            color,
            self.payload.point_outline_visible,
            theme.known_panel_background(),
        )
    }

    pub(crate) fn legend_distribution_point_style(
        &self,
        theme: &crate::theme::ResolvedTheme,
        role: &crate::theme::mark::SizedPointTheme,
        color: (u8, u8, u8),
    ) -> PointStyle {
        role.backend_style(
            color,
            self.payload.point_outline_visible,
            theme.known_legend_background(self.legend_uses_panel_backdrop()),
        )
    }

    pub(crate) fn legend_policy_spec(&self) -> LegendPolicy {
        self.payload.legend_policy
    }

    pub(crate) fn legend_content_spec(&self) -> &crate::guides::LegendContent {
        &self.payload.legend_content
    }

    pub(crate) fn legend_position_spec(&self) -> LegendPosition {
        self.payload.legend_policy.position()
    }

    pub(crate) fn color_label_format_spec(
        &self,
    ) -> Option<&std::sync::Arc<crate::numeric::format::NumericFormat>> {
        self.payload.color_label_format.as_ref()
    }

    pub(crate) fn normalize_color_scale_ref(
        &self,
        scale_ref: &crate::scales::ScaleRef,
    ) -> crate::scales::ScaleRef {
        use crate::scales::ScaleChannel;
        let concrete = match scale_ref.channel() {
            ScaleChannel::Color => match scale_ref.slot() {
                crate::elements::LayerSlot::Primary => self.primary_color_channel(),
                slot => match self.layer_content(slot) {
                    Some(crate::builder::AddedLayerContent::Scientific(layer)) => {
                        layer.source.primary_color_channel()
                    }
                    _ => ScaleChannel::PointColor,
                },
            },
            ScaleChannel::Size => ScaleChannel::PointSize,
            ScaleChannel::Width => ScaleChannel::LineWidth,
            other => other,
        };
        let mut out =
            crate::scales::ScaleRef::at(scale_ref.panel().clone(), scale_ref.slot(), concrete);
        if let Some(c) = scale_ref.component_index() {
            out = out.component(c);
        }
        out
    }

    pub(crate) fn collect_normalized_color_formats_for_panel(
        &self,
        panel: &crate::layout::PanelPath,
        out: &mut std::collections::HashMap<
            crate::scales::resolve::SharedScaleKey,
            Arc<crate::numeric::format::NumericFormat>,
        >,
    ) {
        if panel.steps().is_empty() {
            if let Some(fmt) = &self.payload.color_label_format {
                let primary_ch = self.primary_color_channel();
                out.insert(
                    (crate::elements::LayerSlot::Primary, primary_ch, None),
                    Arc::clone(fmt),
                );
            }
        }
        for (raw_ref, fmt) in &self.payload.scale_color_formats {
            let norm = self.normalize_color_scale_ref(raw_ref);
            if norm.panel() == panel {
                out.insert(
                    (norm.slot(), norm.channel(), norm.component_index()),
                    Arc::clone(fmt),
                );
            }
        }
    }

    pub(crate) fn effective_color_format_for(
        &self,
        panel: &crate::layout::PanelPath,
        slot: crate::elements::LayerSlot,
        channel: crate::scales::ScaleChannel,
        component: Option<usize>,
    ) -> Option<&crate::numeric::format::NumericFormat> {
        let lookup = |p: &crate::layout::PanelPath, comp: Option<usize>| {
            for (raw_ref, fmt) in &self.payload.scale_color_formats {
                let norm = self.normalize_color_scale_ref(raw_ref);
                if norm.panel() == p
                    && norm.slot() == slot
                    && norm.channel() == channel
                    && norm.component_index() == comp
                {
                    return Some(fmt.as_ref());
                }
            }
            None
        };
        let root = crate::layout::PanelPath::root();
        lookup(panel, component)
            .or_else(|| (panel != &root).then(|| lookup(&root, component)).flatten())
            .or_else(|| component.and_then(|_| lookup(panel, None)))
            .or_else(|| {
                (component.is_some() && panel != &root)
                    .then(|| lookup(&root, None))
                    .flatten()
            })
            .or_else(|| {
                (slot == crate::elements::LayerSlot::Primary)
                    .then(|| self.payload.color_label_format.as_deref())
                    .flatten()
            })
    }

    /// Resolve an explicit numeric formatter targeted at component `index` of a multi-component
    /// color guide (`owner=ScaleRef::component(index)`), falling back to the general `color_label` formatter.
    pub(crate) fn component_color_format_spec(
        &self,
        index: usize,
    ) -> Option<&crate::numeric::format::NumericFormat> {
        self.effective_color_format_for(
            &crate::layout::PanelPath::root(),
            crate::elements::LayerSlot::Primary,
            crate::scales::ScaleChannel::PointColor,
            Some(index),
        )
    }

    pub(crate) const fn kind(&self) -> PlotKind {
        self.kind
    }
}

impl<K: crate::kind::Facet> Plot<K> {
    /// Borrow the currently bound facet without validating or rebinding its data.
    #[must_use]
    pub fn get_facet(&self) -> Option<&crate::layout::FacetSpec> {
        self.description.payload.facet.as_ref()
    }
}

impl<K: crate::kind::ObservationPoints> Plot<K> {
    /// Fixed point marker radius in CSS pixels, if configured via `point_radius`.
    #[must_use]
    pub fn get_point_radius(&self) -> Option<f64> {
        self.description.point_size_fixed_spec()
    }

    /// Whether the proportional point-size legend guide is enabled.
    #[must_use]
    pub fn get_show_point_size_legend(&self) -> bool {
        self.description.payload.point_size_legend
    }

    /// Borrow explicit representative values configured for the point-size legend guide.
    #[must_use]
    pub fn get_point_size_legend_values(&self) -> Option<&[f64]> {
        self.description.point_size_legend_values_spec()
    }

    /// Borrow the authored `point_size_label` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_point_size_label(&self) -> Option<&crate::Text> {
        self.description.payload.point_size_label.provided()
    }
}

impl Plot<crate::kind::Line> {
    /// Borrow the authored `line_width_label` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_line_width_label(&self) -> Option<&crate::Text> {
        self.description.payload.line_width_label.provided()
    }
}

impl Plot<crate::kind::Raincloud> {
    /// Borrow the authored `hue_label` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_hue_label(&self) -> Option<&crate::Text> {
        self.description.payload.raincloud_hue_label.provided()
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Borrow the authored `title` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_title(&self) -> Option<&crate::Text> {
        self.description.title.provided()
    }

    /// Borrow the authored `subtitle` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_subtitle(&self) -> Option<&crate::Text> {
        self.description.subtitle.provided()
    }

    /// Inspect single-element reference layers in declaration order.
    pub fn get_guides(&self) -> impl Iterator<Item = &GuideSpec> {
        self.description.guides()
    }

    /// Borrow the authored `caption` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_caption(&self) -> Option<&crate::Text> {
        self.description.payload.caption.provided()
    }

    /// Borrow the authored `x_label` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_x_label(&self) -> Option<&crate::Text> {
        self.description.payload.x_label.provided()
    }

    /// Borrow the authored `y_label` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_y_label(&self) -> Option<&crate::Text> {
        self.description.payload.y_label.provided()
    }

    /// Borrow the authored `color_label` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_color_label(&self) -> Option<&crate::Text>
    where
        K: crate::kind::ContinuousColor,
    {
        self.description.payload.color_label.provided()
    }

    /// The local policy for pairwise brackets, if supplied.
    pub fn get_significance_layout(&self) -> Option<crate::elements::SignificanceLayout> {
        self.description.payload.significance_layout
    }

    /// Inspect the original supplied significance annotations in declared order.
    pub fn get_significance(&self) -> Option<&[crate::elements::SignificanceAnnotation]> {
        let annotations = self.description.significance_annotations();
        (!annotations.is_empty()).then_some(annotations)
    }

    /// Borrow the explicitly selected local theme, if any.
    pub fn get_theme(&self) -> Option<&crate::Theme> {
        self.description.theme_spec()
    }

    /// Borrow the captured or explicitly set construction default, if any.
    pub fn get_default_theme(&self) -> Option<&crate::Theme> {
        self.description.payload.default_theme.as_deref()
    }

    /// Inspect the actual authored collection mode for an adapter bridge.
    #[doc(hidden)]
    pub fn captured_collection(&self) -> Option<crate::data::CapturedCollection<'_>> {
        use crate::data::CapturedCollection;
        let input = self.description.payload.input.as_ref();
        match input {
            PlotInput::Heatmap { x, y, fill, .. } if input.grid_primary().ok()?.is_some() => {
                Some(CapturedCollection::Grid {
                    source: fill.get_source(),
                    x,
                    y,
                })
            }
            PlotInput::Matrix { variables } => Some(CapturedCollection::Matrix(variables)),
            _ => input
                .wide_primary()
                .map(|(_, v)| CapturedCollection::Wide(v.get_source())),
        }
    }

    /// Current authored label policy.
    #[must_use]
    pub fn get_labels(&self) -> &crate::formatting::Labels {
        self.description.get_labels()
    }

    pub(crate) const fn description(&self) -> &PlotDescription {
        &self.description
    }

    pub(crate) fn into_description(self) -> PlotDescription {
        self.description
    }

    /// Selected semantic plot kind.
    #[must_use]
    pub const fn kind(&self) -> PlotKind {
        self.description.kind
    }
}
