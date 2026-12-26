//! Scientific declarations stay with the actual owning axis. A display target
//! never changes the meaning of an observation or an already authored window.
use super::{Plot, PlotDescription, PlotInput};
use crate::{
    elements::overlay::{plot_axis_domain_kinds, AxisDomainKind},
    layout::AuthoredAxisSpec,
    units::{Equivalency, IntoUnit, IntoUnitTarget, QuantityKind, Unit, UnitTarget},
    Error, NumericValues, Result,
};

mod anchors;
mod estimates;
mod prepare;
mod reductions;
mod regional;
mod scale_bar;

/// A coordinate set while a physical relation is active retains the
/// relation needed to get back to the observed quantity after retargeting.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CoordinateRelations {
    pub(crate) window: Option<Equivalency>,
    pub(crate) ticks: Option<Equivalency>,
    pub(crate) minor_ticks: Option<Equivalency>,
    pub(crate) breaks: Option<Equivalency>,
    pub(crate) generation: Option<Equivalency>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct AxisUnits {
    pub(crate) source: Option<Unit>,
    /// Statistical coordinate captured by a recipe, independent of its next binding.
    pub(crate) analysis: Option<Unit>,
    pub(crate) target: Option<UnitTarget>,
    pub(crate) equivalency: Option<Equivalency>,
    pub(crate) captured: CoordinateRelations,
    pub(crate) window: [Option<Unit>; 2],
    pub(crate) ticks: Option<Unit>,
    pub(crate) minor_ticks: Option<Unit>,
    pub(crate) breaks: Option<Unit>,
    pub(crate) generation: Option<Unit>,
    /// Exists only on the operation's working copy.
    pub(crate) effective: Option<Unit>,
    /// Keep original field values for fit diagnostics on a normalized working copy.
    pub(crate) original_samples: Option<std::sync::Arc<NumericValues>>,
}

impl AxisUnits {
    // Coordinates captured before the role was supplied still carry the
    // original CF scale. Never complete them from a display target.
    fn complete_temperature(&mut self) {
        let Some(source) = &self.source else {
            return;
        };
        if !matches!(
            source.kind(),
            QuantityKind::Temperature | QuantityKind::TemperatureDifference
        ) {
            return;
        }
        for slot in self
            .window
            .iter_mut()
            .chain([
                &mut self.ticks,
                &mut self.minor_ticks,
                &mut self.breaks,
                &mut self.generation,
                &mut self.analysis,
            ])
            .flatten()
        {
            if slot.completes_temperature_with(source) {
                *slot = source.clone();
            }
        }
    }
}

impl AuthoredAxisSpec {
    pub(crate) fn units_mut(&mut self) -> &mut AxisUnits {
        self.units.get_or_insert_with(Box::default)
    }

    pub(crate) fn effective_unit(&self) -> Option<&Unit> {
        self.units.as_ref()?.effective.as_ref()
    }

    pub(crate) fn capture_pending(&mut self, reference: &Unit) {
        let has_window = self.window.is_some();
        let has_ticks = self.exact_ticks.is_some();
        let has_breaks = !self.breaks.is_empty();
        let has_generation = self.generation.has_data_positions();
        let has_minor = matches!(
            self.minor_ticks.kind,
            crate::coordinates::scale::MinorTickKind::Positions(_)
        );
        if has_window || has_ticks || has_breaks || has_generation || has_minor {
            let state = self.units_mut();
            if has_window {
                for slot in &mut state.window {
                    if slot.is_none() {
                        *slot = Some(reference.clone());
                        state.captured.window = state.equivalency;
                    }
                }
            }
            if has_ticks && state.ticks.is_none() {
                state.ticks = Some(reference.clone());
                state.captured.ticks = state.equivalency;
            }
            if has_minor && state.minor_ticks.is_none() {
                state.minor_ticks = Some(reference.clone());
                state.captured.minor_ticks = state.equivalency;
            }
            if has_breaks && state.breaks.is_none() {
                state.breaks = Some(reference.clone());
                state.captured.breaks = state.equivalency;
            }
            if has_generation && state.generation.is_none() {
                state.generation = Some(reference.clone());
                state.captured.generation = state.equivalency;
            }
        }
    }
}

// Optional summary columns may be the only ones with an authored unit.
fn summary_measurement<'a>(
    median: &'a NumericValues,
    columns: impl IntoIterator<Item = &'a NumericValues>,
    outliers: Option<&'a crate::data::GroupedObservations>,
) -> &'a NumericValues {
    std::iter::once(median)
        .chain(columns)
        .chain(outliers.map(crate::data::GroupedObservations::values))
        .find(|c| c.get_unit().is_some())
        .unwrap_or(median)
}

impl crate::plots::BoxSummary {
    fn measurement(&self) -> &NumericValues {
        let columns = [self.q1(), self.q3(), self.low(), self.high()]
            .into_iter()
            .chain(self.get_means())
            .chain(
                [self.get_notches(), self.get_fences()]
                    .into_iter()
                    .flatten()
                    .flat_map(|b| [b.lower(), b.upper()]),
            );
        summary_measurement(self.median(), columns, self.get_outliers())
    }
}

impl crate::plots::LetterValues {
    fn measurement(&self) -> &NumericValues {
        let layers = self.get_layers();
        summary_measurement(
            self.get_centers().median(),
            [layers.lower(), layers.upper()],
            self.get_outliers(),
        )
    }
}

impl PlotInput {
    /// Primary measured column in producer order. Derived axes (e.g. density)
    /// have no observed column and obtain their units from the producer.
    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive plot-input measurement axis dispatch"
    )]
    fn measurements(&self) -> [Option<&NumericValues>; 2] {
        use crate::coordinates::Orientation::{Horizontal, Vertical};
        use PlotInput as P;
        match self {
            P::PartialDependence(input) => [input.grid.as_numeric(), Some(input.response())],
            P::Stackplot(input) => [input.x.as_numeric(), Some(&input.value)],
            P::Horizon { x, value }
            | P::Area { x, value }
            | P::SummaryLine { x, value, .. }
            | P::Step { x, y: value } => [x.as_numeric(), Some(value)],
            P::Ribbon {
                x, lower, upper, ..
            }
            | P::FillBetween {
                x,
                first: lower,
                second: upper,
                ..
            } => {
                let response = lower.get_unit().map_or(upper, |_| lower);
                [x.as_numeric(), Some(response)]
            }
            P::Scatter { x, y, .. }
            | P::Errorbar { x, y, .. }
            | P::Line { x, y }
            | P::LinePath { x, y, .. }
            | P::Trajectory { x, y, .. } => [x.as_numeric(), y.as_numeric()],
            P::Stairs { edges, values, .. } => [edges.as_numeric(), Some(values)],
            P::Stem {
                position,
                value,
                orientation,
            } => match orientation {
                Vertical => [position.as_numeric(), Some(value)],
                Horizontal => [Some(value), position.as_numeric()],
            },
            P::Rugplot { values, side } => {
                let mut axes = [None, None];
                axes[crate::plots::rugplot::value_axis_index(*side)] = values.as_numeric();
                axes
            }
            P::Strip {
                value, orientation, ..
            } => match orientation {
                Vertical => [None, Some(value)],
                Horizontal => [Some(value), None],
            },
            P::Eventplot {
                times,
                line_offsets,
                orientation,
                ..
            } => {
                let off = line_offsets
                    .as_ref()
                    .and_then(crate::input::AxisValues::as_numeric);
                match orientation {
                    Horizontal => [times.as_numeric(), off],
                    Vertical => [off, times.as_numeric()],
                }
            }
            P::Dotplot(input) => [Some(input.measurement()), None],
            P::Timeline { .. } => [0, 1].map(|side| self.timeline_axis(side)?.as_numeric()),
            P::Ohlc {
                time,
                open,
                high,
                low,
                close,
                ..
            } => [
                time.as_numeric(),
                Some(if open.get_unit().is_some() {
                    open
                } else if high.get_unit().is_some() {
                    high
                } else if low.get_unit().is_some() {
                    low
                } else {
                    close
                }),
            ],
            P::EllipseSamples { x, y, .. } | P::Regression { x, y } | P::Marginal { x, y } => {
                [Some(x), Some(y)]
            }
            P::Histogram { input } => [Some(input.measurement()), None],
            P::Density { values, .. }
            | P::DensityCurve { x: values, .. }
            | P::Ecdf { values, .. }
            | P::PointInterval {
                estimate: values, ..
            }
            | P::Forest {
                estimate: values, ..
            }
            | P::Dumbbell { left: values, .. }
            | P::Beeswarm { value: values, .. }
            | P::Ridgeline { value: values, .. }
            | P::StackedHorizontalBar { value: values, .. } => [Some(values), None],
            P::Waterfall { input } => [Some(input.numeric()), None],
            P::StageFunnel { value, .. } => [Some(value), None],
            P::Coefficient { input, .. } => [Some(input.values()), None],
            P::HorizontalBar { input, .. } => [input.position_column(), None],
            P::Bar { input, .. } => [None, input.position_column()],
            P::Qq { values }
            | P::StackedBar { value: values, .. }
            | P::Boxplot { value: values, .. }
            | P::Boxenplot { value: values, .. }
            | P::Violin { value: values, .. }
            | P::Interaction {
                estimate: values, ..
            } => [None, Some(values)],
            P::BoxplotSummary { summary, .. } => [None, Some(summary.measurement())],
            P::BoxenplotSummary { summary, .. } => [None, Some(summary.measurement())],
            P::ViolinCurves { profiles, .. } => [None, Some(profiles.coordinate())],
            P::RidgelineCurves { profiles, .. } => [Some(profiles.coordinate()), None],
            P::Raincloud { input } => [None, Some(input.measurement())],
            P::SuppliedEllipse { .. }
            | P::Drawing
            | P::Indicator(_)
            | P::Matrix { .. }
            | P::Euler { .. }
            | P::Upset { .. }
            | P::Waffle(_)
            | P::Table(_)
            | P::Heatmap { .. }
            | P::CalendarHeatmap { .. }
            | P::LineFunction(_)
            | P::LinePathFunction(_) => [None, None],
        }
    }
}

impl PlotDescription {
    fn distribution_height_side(&self) -> Option<usize> {
        matches!(
            self.input_ref(),
            PlotInput::Histogram { .. }
                | PlotInput::Density { .. }
                | PlotInput::DensityCurve { .. }
                | PlotInput::Ecdf { .. }
        )
        .then(|| self.payload.axis_order.pair([0, 1])[1])
    }

    fn distribution_axis_unit(&self, side: usize) -> Result<Option<Unit>> {
        if self.distribution_height_side() != Some(side) {
            return Ok(None);
        }
        let position = 1 - side;
        self.displayed_height_unit(self.configuration_unit(position))
    }

    fn custom_bar_axis(&self, side: usize) -> bool {
        let logical = self.payload.axis_order.pair([0, 1])[side];
        match (self.input_ref(), logical) {
            (PlotInput::HorizontalBar { input, .. }, 0) | (PlotInput::Bar { input, .. }, 1) => {
                input.custom_summary()
            }
            (PlotInput::SummaryLine { .. }, 1) => matches!(
                self.payload.summary_line_spec.statistic,
                crate::stats::Summary::Function(_)
            ),
            _ => false,
        }
    }

    fn stack_share_side(&self) -> Option<usize> {
        self.stack
            .normalization
            .share_axis(self.kind())
            .map(|logical| self.payload.axis_order.pair([0, 1])[logical])
    }

    pub(super) fn measurement(&self, side: usize) -> Option<&NumericValues> {
        // The contribution column is not an observation of the share axis.
        if self.stack_share_side() == Some(side) {
            return None;
        }
        self.input_measurement(side)
    }

    fn input_measurement(&self, side: usize) -> Option<&NumericValues> {
        if let PlotInput::Dotplot(input) = self.input_ref() {
            let pair = match self.payload.dotplot.orientation {
                crate::coordinates::Orientation::Horizontal => [Some(input.measurement()), None],
                crate::coordinates::Orientation::Vertical => [None, Some(input.measurement())],
            };
            return self.payload.axis_order.pair(pair)[side];
        }
        if let PlotInput::Stairs { edges, values, .. } = self.input_ref() {
            let pair = match self.payload.stairs_orientation {
                crate::coordinates::Orientation::Vertical => [edges.as_numeric(), Some(values)],
                crate::coordinates::Orientation::Horizontal => [Some(values), edges.as_numeric()],
            };
            return self.payload.axis_order.pair(pair)[side];
        }
        if matches!(
            self.input_ref(),
            PlotInput::Horizon { .. }
                | PlotInput::Area { .. }
                | PlotInput::Ribbon { .. }
                | PlotInput::FillBetween { .. }
        ) {
            let [pred, resp] = self.input_ref().measurements();
            let pair = match self.payload.fill_orientation {
                crate::coordinates::Orientation::Vertical => [pred, resp],
                crate::coordinates::Orientation::Horizontal => [resp, pred],
            };
            return self.payload.axis_order.pair(pair)[side];
        }
        if let Some((values, logical)) = self.native_positions() {
            if self.payload.axis_order.pair([0, 1])[logical] == side {
                return values.as_numeric();
            }
        }
        self.payload
            .axis_order
            .pair(self.input_ref().measurements())[side]
    }

    fn mounted_axis_edits(
        &self,
        side: usize,
    ) -> impl Iterator<Item = &crate::coordinates::AxisOptions> {
        let key = [
            crate::coordinates::AxisRef::X,
            crate::coordinates::AxisRef::Y,
        ][side]
            .clone();
        self.local_axis_overrides_spec()
            .iter()
            .rev()
            .filter_map(move |(target, axis, edit)| {
                (matches!(target, crate::elements::ViewTarget::Each) && *axis == key)
                    .then_some(edit)
            })
    }

    pub(crate) fn source_unit(&self, side: usize) -> Option<&Unit> {
        if let PlotInput::PartialDependence(input) = self.input_ref() {
            if side == 1 && input.centered {
                return input.difference.as_ref();
            }
        }
        if self.stack_share_side() == Some(side) {
            return Some(crate::plots::stack::share_unit());
        }
        self.input_unit(side)
    }

    fn declared_input_unit(&self, side: usize) -> Option<&Unit> {
        self.mounted_axis_edits(side)
            .find(|edit| edit.get_unit().is_some() || edit.patch.unit_clear)
            .map_or_else(
                || self.payload.axes[side].units.as_ref()?.source.as_ref(),
                crate::coordinates::AxisOptions::get_unit,
            )
    }

    /// Original operand, independent of any derived vertical coordinate.
    pub(crate) fn input_unit(&self, side: usize) -> Option<&Unit> {
        self.declared_input_unit(side)
            .or_else(|| {
                if side == 0 {
                    self.waterfall_input()?.base_column()?.get_unit()
                } else {
                    None
                }
            })
            .or_else(|| self.input_measurement(side)?.get_unit())
            .or_else(|| {
                let logical = self.payload.axis_order.pair([0, 1])[side];
                if logical == 0 {
                    self.line_function_input()
                        .and_then(|input| input.domain.get_unit())
                } else {
                    None
                }
            })
            .or_else(|| {
                if self.distribution_height_side() == Some(side) {
                    self.histogram_geometry_input()
                        .map(|g| g.get_bins().bin_height())
                        .or_else(|| self.supplied_density_curve().map(|(_, density)| density))
                        .and_then(NumericValues::get_unit)
                } else {
                    None
                }
            })
    }

    pub(super) fn target_unit(&self, side: usize) -> Option<&UnitTarget> {
        self.mounted_axis_edits(side)
            .find(|edit| edit.get_target_unit().is_some() || edit.patch.target_unit_clear)
            .map_or_else(
                || self.payload.axes[side].units.as_ref()?.target.as_ref(),
                crate::coordinates::AxisOptions::get_target_unit,
            )
    }

    pub(crate) fn axis_equivalency(&self, side: usize) -> Option<Equivalency> {
        self.mounted_axis_edits(side)
            .find(|edit| edit.get_target_unit().is_some() || edit.patch.target_unit_clear)
            .map_or_else(
                || self.payload.axes[side].units.as_ref()?.equivalency,
                crate::coordinates::AxisOptions::get_equivalency,
            )
    }

    pub(crate) fn area_value_side(&self) -> Option<usize> {
        if !matches!(
            self.kind(),
            crate::plots::PlotKind::Area | crate::plots::PlotKind::Horizon
        ) {
            return None;
        }
        let logical = match self.fill_orientation_spec() {
            crate::coordinates::Orientation::Vertical => 1,
            crate::coordinates::Orientation::Horizontal => 0,
        };
        Some(self.payload.axis_order.pair([0, 1])[logical])
    }

    pub(crate) fn area_configuration_unit(&self) -> Option<&Unit> {
        self.area_value_side()
            .and_then(|side| self.configuration_unit(side))
    }

    pub(crate) fn capture_area_baseline_in(&mut self, side: usize, reference: &Unit) {
        if self.area_value_side() == Some(side) {
            if self.kind() == crate::plots::PlotKind::Horizon
                && self.payload.horizon.width.is_some()
                && self.payload.horizon.unit.is_none()
            {
                self.payload_mut().horizon.unit = Some(reference.clone());
            }
            if let Some(baseline) = &mut self.payload_mut().bar_baseline {
                baseline.capture_unit(reference);
            }
        }
    }

    pub(crate) fn capture_area_baseline_pending(&mut self) {
        let Some(side) = self.area_value_side() else {
            return;
        };
        if let Some(reference) = self.configuration_unit(side).cloned() {
            self.capture_area_baseline_in(side, &reference);
        }
    }

    pub(super) fn configuration_unit(&self, side: usize) -> Option<&Unit> {
        self.target_unit(side)
            .and_then(UnitTarget::fixed_unit)
            .or_else(|| self.source_unit(side))
    }

    pub(super) fn capture_axis_config(&mut self, side: usize) {
        if self.payload.interval_selection.is_some() {
            let unit = self.interval_source_unit().cloned();
            if let Some(selection) = &mut self.payload_mut().interval_selection {
                selection.bind_range(unit.as_ref());
            }
        }
        if self.kind() == crate::plots::PlotKind::Errorbar {
            let logical = self.payload.axis_order.pair([0, 1])[side];
            let unit = self.errorbar_axis_source_unit(logical).cloned();
            if self.payload.axis_interval_selections[logical].is_some() {
                if let Some(selection) = &mut self.payload_mut().axis_interval_selections[logical] {
                    selection.bind_range(unit.as_ref());
                }
            }
            if let Some(unit) = unit.as_ref() {
                if let PlotInput::Errorbar { arms, .. } =
                    std::sync::Arc::make_mut(&mut self.payload_mut().input)
                {
                    arms.bind_scalar_unit_for_axis(logical, Some(unit));
                }
            }
        }
        // The default density reference follows its position target, even
        // when supplied heights retained a different original inverse unit.
        let reference = self
            .target_unit(side)
            .and_then(UnitTarget::fixed_unit)
            .cloned()
            .or_else(|| self.distribution_axis_unit(side).ok().flatten())
            .or_else(|| self.source_unit(side).cloned());
        if let Some(unit) = reference {
            self.capture_area_baseline_in(side, &unit);
            self.payload_mut().axes[side].capture_pending(&unit);
        }
    }

    pub(crate) fn edit_units(
        &mut self,
        side: usize,
        edit: impl FnOnce(&mut AxisUnits),
    ) -> Result<()> {
        if self.matrix_variables().is_some() {
            return Err(Error::Data("Matrix has no global measurement axes; select a variable with matrix_unit or matrix_target_unit".into()));
        }
        let axis = ["x", "y"][side];
        let kind = self.payload.axis_order.pair(plot_axis_domain_kinds(self))[side];
        if !matches!(kind, AxisDomainKind::Numeric | AxisDomainKind::Any) {
            return Err(Error::Data(
                format!("{axis} unit requires a numeric axis").into(),
            ));
        }
        self.capture_attached_coordinates(side);
        if side == 0 {
            self.capture_scale_bars()?;
        }
        let before = self.configuration_unit(side).cloned();
        if self.distribution_height_side() == Some(1 - side) {
            self.capture_axis_config(1 - side);
        }
        if let Some(unit) = &before {
            self.capture_area_baseline_in(side, unit);
        }
        let spec = &mut self.payload_mut().axes[side];
        if let Some(unit) = before {
            spec.capture_pending(&unit);
        }
        let units = spec.units_mut();
        let had_declaration = units.source.is_some();
        edit(units);
        units.complete_temperature();
        // Clearing a bare column's declaration also clears the calculation
        // coordinate captured from it. A measured replacement keeps its own
        // identity and its recipe's estimator, even after a redundant clear.
        if had_declaration
            && units.source.is_none()
            && self.measurement(side).is_none_or(|column| {
                column.get_unit().is_none() && column.variable_units().is_none()
            })
        {
            self.payload_mut().axes[side].units_mut().analysis = None;
            if self.kind() == crate::plots::PlotKind::Errorbar {
                let logical = self.payload.axis_order.pair([0, 1])[side];
                if let PlotInput::Errorbar { arms, .. } =
                    std::sync::Arc::make_mut(&mut self.payload_mut().input)
                {
                    arms.clear_scalar_reference_unit_for_axis(logical);
                }
            }
        }
        if side == 1 {
            self.refresh_dependence_unit()?;
        }
        self.validate_measurement_declaration(side)?;
        self.capture_axis_config(side);
        self.capture_attached_coordinates(side);
        if side == 0 {
            self.capture_scale_bars()?;
        }
        if self.distribution_height_side() == Some(1 - side) {
            self.capture_axis_config(1 - side);
        }
        self.capture_secondary_references(side)
    }

    /// Validate a declared measurement against the current producer. Replacing
    /// an estimator can restore a measured input to an otherwise derived axis.
    pub(super) fn validate_measurement_declaration(&self, side: usize) -> Result<()> {
        let axis = ["x", "y"][side];
        if let (PlotInput::Stackplot(input), Some(declared)) =
            (self.input_ref(), self.declared_input_unit(side))
        {
            input.validate_declaration(self.payload.axis_order.pair([0, 1])[side], declared)?;
        }
        if matches!(self.input_ref(), PlotInput::Dotplot(_))
            && self.input_measurement(side).is_none()
            && self.declared_input_unit(side).is_some()
        {
            return Err(Error::Data(
                format!("dotplot: the {axis} stack axis has no measured source").into(),
            ));
        }
        let column = if self.distribution_height_side() == Some(side) {
            self.histogram_geometry_input()
                .map(|g| g.get_bins().bin_height())
                .or_else(|| self.supplied_density_curve().map(|(_, density)| density))
        } else {
            self.input_measurement(side)
        };
        if let (Some(declared), Some(domain_unit)) = (
            self.declared_input_unit(side),
            (self.payload.axis_order.pair([0, 1])[side] == 0)
                .then(|| {
                    self.line_function_input()
                        .and_then(|input| input.domain.get_unit())
                })
                .flatten(),
        ) {
            if !domain_unit.accepts_declaration(declared) {
                return Err(Error::Data(
                    format!(
                        "{axis} source unit {} conflicts with curve domain unit {}; use {axis}_target_unit to convert",
                        declared.expression(),
                        domain_unit.expression()
                    )
                    .into(),
                ));
            }
        }
        if let (Some(declared), Some(column)) = (
            self.input_unit(side),
            column.and_then(NumericValues::get_unit),
        ) {
            if matches!(self.input_ref(), PlotInput::Waterfall { .. }) {
                column.converter_to(&declared.difference()?)?;
            } else if !column.accepts_declaration(declared) {
                return Err(Error::Data(format!("{axis} source unit {} conflicts with column {}; use {axis}_target_unit to convert", declared.expression(), column.expression()).into()));
            }
        }
        if side == 0 {
            if let (Some(declared), Some(base_col)) = (
                self.source_unit(side),
                self.waterfall_input()
                    .and_then(crate::input::WaterfallInput::base_column),
            ) {
                if let Some(base_unit) = base_col.get_unit() {
                    if !base_unit.accepts_declaration(declared) {
                        return Err(Error::Data(format!("{axis} source unit {} conflicts with baseline column {}; use {axis}_target_unit to convert", declared.expression(), base_unit.expression()).into()));
                    }
                }
            }
        }
        self.validate_target_measurement(side)?;
        if let Some(column) = self
            .input_measurement(side)
            .and_then(NumericValues::variable_units)
        {
            if let Some(declared) = self.input_unit(side) {
                for field in column.columns() {
                    if field
                        .get_unit()
                        .is_some_and(|unit| !unit.accepts_declaration(declared))
                    {
                        return Err(Error::Data(format!("{axis} source conflicts with column {}; use a common target instead", field.name()).into()));
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_target_measurement(&self, side: usize) -> Result<()> {
        if side == 0 && matches!(self.input_ref(), PlotInput::StageFunnel { .. }) {
            if let Some(source) = self.source_unit(side) {
                if !source.is_additive() {
                    return Err(Error::Data(
                        format!(
                            "stage_funnel: source unit {} is not an additive ratio scale with a physical zero",
                            source.expression()
                        )
                        .into(),
                    ));
                }
            }
            if let Some(target) = self.target_unit(side).and_then(UnitTarget::fixed_unit) {
                if !target.is_additive() {
                    return Err(Error::Data(
                        format!(
                            "stage_funnel: target unit {} is not an additive ratio scale with a physical zero",
                            target.expression()
                        )
                        .into(),
                    ));
                }
            }
        }
        // A supplied density can use a different physical measure after
        // changing the position axis. Validate its target against that measure.
        let derived = self.distribution_axis_unit(side)?;
        if let (Some(source), Some(target)) = (
            derived.as_ref().or_else(|| self.source_unit(side)),
            self.target_unit(side).and_then(UnitTarget::fixed_unit),
        ) {
            if self.stack_share_side() == Some(side) {
                crate::plots::stack::share_converter(target, self.axis_equivalency(side))?;
            } else if matches!(self.input_ref(), PlotInput::StageFunnel { .. }) && side == 0 {
                let converter = source.converter_in(target, self.axis_equivalency(side))?;
                if !converter.is_affine()
                    || converter.convert(0.0)? != 0.0
                    || converter.convert(1.0)? <= 0.0
                {
                    return Err(Error::Data(
                        format!(
                            "stage_funnel: conversion from {} to {} is not a positive zero-preserving ratio scale",
                            source.expression(),
                            target.expression()
                        )
                        .into(),
                    ));
                }
            } else if let Some(relation) = self.axis_equivalency(side) {
                source.converter_to_with(target, relation)?;
            } else {
                source.converter_to(target)?;
            }
        }
        Ok(())
    }
}

macro_rules! measure_axis {
    ($side:literal, $unit:ident, $target:ident, $with:ident, $relation:ident, $get:ident, $get_target:ident, $declaration:ident, $clear:ident, $clear_target:ident, $window:ident) => {
        /// Declare the source unit of bare measurements on this axis.
        /// An existing unit must match. For a CF temperature of unknown role,
        /// specify a point or difference on the original scale.
        pub fn $unit(mut self, unit: impl IntoUnit) -> Result<Self> {
            let unit = unit.into_unit()?;
            if self.description.payload.axes[$side].units.as_ref()
                .and_then(|u|u.source.as_ref()).is_some_and(|old| !old.accepts_declaration(&unit)) {
                return Err(Error::Data("cannot change the source unit of an existing measurement; set a target unit or clear the explicit declaration first".into()));
            }
            self.description
                .edit_units($side, |u| u.source = Some(unit))?;
            Ok(self)
        }

        /// Set the display unit or an automatic policy. Existing physical windows
        /// retain their reference: 0–20 set in mm displays as 0–2 in cm.
        /// A subsequent bare window of 0–20 is interpreted in the fixed cm target.
        pub fn $target(mut self, target: impl IntoUnitTarget) -> Result<Self> {
            let target = target.into_unit_target()?;
            self.description.edit_units($side, |u| {
                u.target = Some(target);
                u.equivalency = None;
            })?;
            Ok(self)
        }

        /// Display measurements using an explicit physical relation on this axis.
        /// For example, spectral equivalency converts positive vacuum wavelengths
        /// into frequencies. The original observations keep their own units.
        pub fn $with(mut self, target: impl IntoUnit, relation: Equivalency) -> Result<Self> {
            let target = UnitTarget::fixed(target)?;
            self.description.edit_units($side, |u| {
                u.target = Some(target);
                u.equivalency = Some(relation);
            })?;
            Ok(self)
        }

        /// Source unit, including a column's own measurement metadata.
        #[must_use]
        pub fn $get(&self) -> Option<&Unit> {
            self.description.input_unit($side)
        }

        /// Explicit physical relation selected on this axis.
        #[must_use]
        pub fn $relation(&self) -> Option<Equivalency> {
            self.description.axis_equivalency($side)
        }

        /// Display policy as authored, without training the axis.
        #[must_use]
        pub fn $get_target(&self) -> Option<&UnitTarget> {
            self.description.target_unit($side)
        }

        /// Original expression of the resolved source declaration.
        #[must_use]
        pub fn $declaration(&self) -> Option<&str> {
            self.$get().map(Unit::expression)
        }

        /// Remove the explicit source declaration. Column metadata is preserved.
        pub fn $clear(mut self) -> Result<Self> {
            self.description.edit_units($side, |u| u.source = None)?;
            Ok(self)
        }

        /// Return to inferring the display unit from the participating sources.
        pub fn $clear_target(mut self) -> Result<Self> {
            self.description.edit_units($side, |u| {
                u.target = None;
                u.equivalency = None;
            })?;
            Ok(self)
        }

        /// Authored numeric limits and the physical reference of each endpoint.
        /// An unbound endpoint has no reference until a unit is established.
        #[must_use]
        pub fn $window(&self) -> Option<[(f64, Option<&Unit>); 2]> {
            let spec = &self.description.payload.axes[$side];
            let window = spec.window?;
            Some([0, 1].map(|i| {
                (
                    [window.lower, window.upper][i],
                    spec.units
                        .as_deref()
                        .and_then(|u| u.window[i].as_ref())
                        .or_else(|| self.description.configuration_unit($side)),
                )
            }))
        }
    };
}

impl<K: crate::kind::Marker> Plot<K> {
    measure_axis!(
        0,
        x_unit,
        x_target_unit,
        x_target_unit_with,
        get_x_equivalency,
        get_x_unit,
        get_x_target_unit,
        get_x_unit_declaration,
        clear_x_unit,
        clear_x_target_unit,
        get_x_physical_limits
    );
    measure_axis!(
        1,
        y_unit,
        y_target_unit,
        y_target_unit_with,
        get_y_equivalency,
        get_y_unit,
        get_y_target_unit,
        get_y_unit_declaration,
        clear_y_unit,
        clear_y_target_unit,
        get_y_physical_limits
    );
}
