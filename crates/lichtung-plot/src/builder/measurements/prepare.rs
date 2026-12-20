//! Resolve a physical representation once, before domain training or text
//! measurement. Only the operation's copy of a bound column is replaced.
use super::{AuthoredAxisSpec, Error, NumericValues, PlotDescription, PlotInput, Result, Unit};
use crate::{
    builder::AddedLayerContent,
    coordinates::{AxisInterval, AxisRef},
    data::{AxisValues, Bounds},
    layout::RawWindow,
    spec::BarSource,
    units::Equivalency,
};
use std::sync::Arc;

fn axis_name(side: usize) -> &'static str {
    ["x", "y"][side]
}

fn include_extent(
    domain: &mut (f64, f64),
    from: &Unit,
    to: &Unit,
    (lo, hi): (f64, f64),
) -> Result<()> {
    if lo <= hi {
        let converter = from.converter_to(to)?;
        let (lo, hi) = converter.convert_interval((lo, hi))?;
        domain.0 = domain.0.min(lo);
        domain.1 = domain.1.max(hi);
    }
    Ok(())
}

fn primary(axis: Option<&AxisRef>) -> bool {
    !matches!(axis, Some(AxisRef::Secondary { .. }))
}

impl PlotDescription {
    pub(super) fn has_measured_axes(&self) -> bool {
        self.payload.axes.iter().any(|a| a.units.is_some())
            || (0..2).any(|side| self.supplied_positions_have_units(side))
            || self
                .input_ref()
                .measurements()
                .into_iter()
                .flatten()
                .any(|v| v.get_unit().is_some() || v.variable_units().is_some())
            || self
                .payload
                .point_layers
                .iter()
                .any(|p| p.x.get_unit().is_some() || p.y.get_unit().is_some())
            || self
                .payload
                .bar_point_layers
                .iter()
                .any(|p| p.values().get_unit().is_some())
    }

    fn measured_layers(&self, side: usize) -> impl Iterator<Item = &Self> {
        self.payload.added_layers.iter().filter_map(move |entry| {
            let AddedLayerContent::Scientific(layer) = &entry.content else {
                return None;
            };
            if matches!(self.input_ref(), PlotInput::Marginal { .. }) {
                if let Some(crate::elements::ViewTarget::Members(paths)) = &layer.facet_target {
                    if !paths.iter().any(|p| {
                        crate::plots::marginal::MarginalStrip::from_path(p)
                            .is_some_and(|s| s.measurements().contains(&side))
                    }) {
                        return None;
                    }
                }
            }
            primary([layer.x_axis.as_ref(), layer.y_axis.as_ref()][side]).then_some(&layer.source)
        })
    }

    pub(super) fn visit_measurements<'a>(
        &'a self,
        side: usize,
        mut visit: impl FnMut(Option<&'a Unit>, &'a NumericValues) -> Result<()>,
    ) -> Result<()> {
        self.visit_axis_inputs(side, false, |source, column| {
            if let Some(variables) = column.variable_units() {
                for field in variables.columns() {
                    visit(field.get_unit().or(source), field)?;
                }
                Ok(())
            } else {
                visit(source, column)
            }
        })
    }

    fn visit_axis_inputs<'a>(
        &'a self,
        side: usize,
        training: bool,
        mut visit: impl FnMut(Option<&'a Unit>, &'a NumericValues) -> Result<()>,
    ) -> Result<()> {
        let host = self.source_unit(side);
        let mounted = self
            .payload
            .strips
            .iter()
            .flatten()
            .filter(|panel| panel.binding.strip.measurements().contains(&side))
            .map(|panel| &panel.child);
        for plot in std::iter::once(self)
            .chain(self.measured_layers(side))
            .chain(mounted)
        {
            let source = plot.source_unit(side).or(host);
            if source.is_none() && plot.supplied_positions_have_units(side) {
                return Err(Error::Data(
                    format!(
                        "{} estimate requires a source unit when its endpoints have units",
                        axis_name(side)
                    )
                    .into(),
                ));
            }
            if let Some(column) = plot.measurement(side) {
                visit(source, column)?;
            }
            if training {
                if plot.distribution_height_side() == Some(1 - side) {
                    if let Some(geometry) = plot.histogram_geometry_input() {
                        let upper = geometry.get_bins().bin_upper();
                        visit(upper.get_unit().or(source), upper)?;
                    }
                }
                for position in plot.estimate_positions(side).into_iter().flatten() {
                    visit(position.get_unit().or(source), position)?;
                }
            }
            for points in &plot.payload.point_layers {
                let values = [&points.x, &points.y][side];
                visit(values.get_unit().or(source), values)?;
            }
            if plot.measurement(side).is_some() {
                for points in &plot.payload.bar_point_layers {
                    let values = points.values();
                    visit(values.get_unit().or(source), values)?;
                }
            }
        }
        Ok(())
    }

    // Resolve the physical axis carrying the measurement first. This can be
    // either side for a mounted strip. A density on a layer uses the same
    // position unit as its host when they occupy the same primary axis.
    fn resolve_targets(&self, shared: [Option<&Unit>; 2]) -> Result<[Option<Unit>; 2]> {
        let derived = [0, 1].map(|side| {
            std::iter::once(self)
                .chain(self.measured_layers(side))
                .any(|plot| plot.distribution_height_side() == Some(side))
        });
        let order = if derived[0] { [1, 0] } else { [0, 1] };
        let mut result: [Option<Unit>; 2] = [None, None];
        for side in order {
            let position = result[1 - side].as_ref();
            result[side] = if let Some(unit) = shared[side] {
                Some(unit.clone())
            } else if derived[side] {
                Self::resolve_with_position(&[self], side, self.target_unit(side), position)?
            } else {
                self.resolve_unit(side)?
            };
        }
        Ok(result)
    }

    fn resolve_unit(&self, side: usize) -> Result<Option<Unit>> {
        Self::shared_axis_target(&[self], side)
    }

    pub(crate) fn shared_axis_target(plots: &[&Self], side: usize) -> Result<Option<Unit>> {
        Self::resolve_axis_target(plots, side, Self::shared_unit_policy(plots, side)?)
    }

    fn shared_unit_policy<'a>(
        plots: &[&'a Self],
        side: usize,
    ) -> Result<Option<&'a crate::units::UnitTarget>> {
        use crate::units::UnitTarget;
        let axis = axis_name(side);
        let mut policy: Option<&UnitTarget> = None;
        for plot in plots {
            let Some(request) = plot.target_unit(side) else {
                continue;
            };
            match (policy, request) {
                (Some(UnitTarget::Fixed(a)), UnitTarget::Fixed(b)) if a.same_representation(b) => {}
                (Some(prior), next) if prior != next => {
                    return Err(Error::Data(
                        format!(
                            "shared {axis} axis has conflicting target units or automatic policies"
                        )
                        .into(),
                    ))
                }
                _ => policy = Some(request),
            }
        }
        Ok(policy)
    }

    pub(crate) fn resolve_axis_target(
        plots: &[&Self],
        side: usize,
        policy: Option<&crate::units::UnitTarget>,
    ) -> Result<Option<Unit>> {
        Self::resolve_with_position(plots, side, policy, None)
    }

    fn resolve_with_position(
        plots: &[&Self],
        side: usize,
        policy: Option<&crate::units::UnitTarget>,
        position: Option<&Unit>,
    ) -> Result<Option<Unit>> {
        use crate::units::UnitTarget;
        let axis = axis_name(side);
        if let Some(target) = policy.and_then(UnitTarget::fixed_unit) {
            for plot in plots {
                plot.validate_measurement_target(side, target, position)?;
            }
            return Ok(Some(target.clone()));
        }
        let mut reference: Option<Unit> = None;
        let mut bare = None;
        let mut mixed = false;
        let mut include = |unit: &Unit| -> Result<()> {
            if let Some(first) = &reference {
                if !first.same_representation(unit) {
                    if policy.is_none() {
                        return Err(Error::Data(
                            format!(
                                "{axis} axis mixes {} and {}; set {axis}_target_unit",
                                first.expression(),
                                unit.expression()
                            )
                            .into(),
                        ));
                    }
                    unit.converter_to(first)?;
                    mixed = true;
                }
            } else {
                reference = Some(unit.clone());
            }
            Ok(())
        };
        for plot in plots {
            if plot.distribution_height_side() != Some(side) {
                if let Some(unit) = plot.source_unit(side) {
                    include(unit)?;
                }
            }
            plot.visit_heights(side, position, &mut include)?;
            plot.visit_measurements(side, |source, column| {
                if let Some(unit) = source {
                    include(unit)?;
                } else {
                    bare = Some(column.name());
                }
                Ok(())
            })?;
        }
        if let Some(name) = bare.filter(|_| reference.is_some() || policy.is_some()) {
            return Err(Error::Data(
                format!(
                    "{axis} input {name} has no source unit; declare {axis}_unit before converting"
                )
                .into(),
            ));
        }
        let Some(source) = reference.as_ref() else {
            if policy.is_some()
                || plots.iter().any(|plot| {
                    plot.payload.axes[side]
                        .units
                        .as_deref()
                        .is_some_and(|u| u.window.iter().any(Option::is_some))
                })
            {
                return Err(Error::Data(
                    format!("{axis} axis has no measurement unit").into(),
                ));
            }
            return Ok(None);
        };
        let Some(policy) = policy else {
            return Ok(Some(source.clone()));
        };
        let domain = Self::training_domain(plots, side, source, policy)?;
        if mixed && domain.0 == 0. && domain.1 == 0. {
            return Self::zero_reference(plots, side, source).map(Some);
        }
        policy.resolve(source, domain).map(Some)
    }

    fn zero_reference(plots: &[&Self], side: usize, source: &Unit) -> Result<Unit> {
        let axis = axis_name(side);
        // A single declared host defines the reference of its layers.
        // Across independent hosts or fields a common prefix family
        // must establish that reference, irrespective of order.
        if let [plot] = plots {
            if let Some(unit) = plot.payload.axes[side]
                .units
                .as_ref()
                .and_then(|u| u.source.as_ref())
            {
                return Ok(unit.clone());
            }
        }
        let missing = || {
            Error::Data(
                format!(
                "mixed {axis} measurements have no common reference at zero; set {axis}_target_unit"
            )
                .into(),
            )
        };
        let base = source.family_reference().ok_or_else(missing)?;
        let check = |unit: &Unit| {
            if !unit
                .family_reference()
                .is_some_and(|u| u.same_representation(&base))
            {
                return Err(missing());
            }
            Ok(())
        };
        for plot in plots {
            if let Some(unit) = plot.source_unit(side) {
                check(unit)?;
            }
            plot.visit_measurements(side, |unit, _| check(unit.ok_or_else(missing)?))?;
        }
        Ok(base)
    }

    fn visit_heights(
        &self,
        side: usize,
        position: Option<&Unit>,
        mut visit: impl FnMut(&Unit) -> Result<()>,
    ) -> Result<()> {
        for layer in std::iter::once(self).chain(self.measured_layers(side)) {
            if layer.distribution_height_side() == Some(side) {
                let position = position
                    .or_else(|| layer.configuration_unit(1 - side))
                    .or_else(|| self.configuration_unit(1 - side));
                if let Some(height) = layer.distribution_height_unit(position)? {
                    visit(&height)?;
                } else if layer.source_unit(side).is_some() {
                    return Err(Error::Data(
                        "distribution height requires a source position unit".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_measurement_target(
        &self,
        side: usize,
        target: &Unit,
        position: Option<&Unit>,
    ) -> Result<()> {
        let relation = self.axis_equivalency(side);
        let mut seen = false;
        let mut check = |source: &Unit| {
            source.converter_in(target, relation)?;
            seen = true;
            Ok::<_, Error>(())
        };
        // A supplied density may have different dimensions in the source
        // and target coordinates. Compare like measures after the Jacobian.
        if self.distribution_height_side() != Some(side) {
            if let Some(source) = self.source_unit(side) {
                check(source)?;
            }
        }
        self.visit_heights(side, position, &mut check)?;
        self.visit_measurements(side, |unit, column| {
            let unit = unit.ok_or_else(|| {
                Error::Data(
                    format!(
                        "{} input {} has no source unit",
                        axis_name(side),
                        column.name()
                    )
                    .into(),
                )
            })?;
            check(unit)
        })?;
        if !seen {
            return Err(Error::Data(
                format!("{} axis has no measurement unit", axis_name(side)).into(),
            ));
        }
        Ok(())
    }

    fn training_domain(
        plots: &[&Self],
        side: usize,
        source: &Unit,
        policy: &crate::units::UnitTarget,
    ) -> Result<(f64, f64)> {
        let mut domain = (f64::INFINITY, f64::NEG_INFINITY);
        // An explicit window on any member fixes the *whole* shared
        // physical domain. Unwindowed members do not enlarge that window.
        if policy.target_domain() == Some(crate::units::UnitTargetDomain::Visible) {
            for plot in plots {
                let mut axis = plot.payload.axes[side].clone();
                if axis.window.is_some() {
                    if let Some(unit) = plot.configuration_unit(side) {
                        axis.capture_pending(unit);
                    }
                    axis.convert_axis(source)?;
                    let window = axis.window.expect("explicit visible domain");
                    return Ok((window.lower, window.upper));
                }
            }
        }
        for plot in plots {
            plot.visit_axis_inputs(side, true, |unit, column| {
                // A gathered rectangle still refers to the original field
                // directory. Only its selected logical slots train this axis.
                if let Some(fields) = column.variable_units() {
                    let mut ranges =
                        crate::data::source::collect_source(fields.columns().map(|field| {
                            let from = field.get_unit().or(unit).ok_or_else(|| {
                                Error::Data("automatic target requires measured fields".into())
                            })?;
                            Ok((from, f64::INFINITY, f64::NEG_INFINITY))
                        }))?;
                    if ranges.is_empty() {
                        return Ok(());
                    }
                    for (i, value) in column.iter().enumerate() {
                        crate::operation::check()?;
                        if let Some(value) = value.filter(|v| v.is_finite()) {
                            let index = column.vector_source().slot(i) % ranges.len();
                            ranges[index].1 = ranges[index].1.min(value);
                            ranges[index].2 = ranges[index].2.max(value);
                        }
                    }
                    for (from, lo, hi) in ranges {
                        include_extent(&mut domain, from, source, (lo, hi))?;
                    }
                } else if let Some(from) = unit {
                    let mut extent = (f64::INFINITY, f64::NEG_INFINITY);
                    let paired = match plot.input_ref() {
                        PlotInput::Marginal { x, y } if std::ptr::eq(column, [x, y][side]) => {
                            Some([y, x][side])
                        }
                        _ => None,
                    };
                    for (slot, value) in column.iter().enumerate() {
                        crate::operation::check()?;
                        let Some(value) = value.filter(|v| v.is_finite()) else {
                            continue;
                        };
                        if paired.is_some_and(|other| {
                            !other.get(slot).flatten().is_some_and(f64::is_finite)
                        }) {
                            continue;
                        }
                        extent.0 = extent.0.min(value);
                        extent.1 = extent.1.max(value);
                    }
                    include_extent(&mut domain, from, source, extent)?;
                }
                Ok(())
            })?;
        }
        if domain.0 > domain.1 {
            domain = (0., 0.);
        }
        Ok(domain)
    }

    pub(crate) fn measured_copy(&self) -> Result<Option<Box<Self>>> {
        self.measured_copy_with([None; 2])
    }

    pub(crate) fn measured_copy_with(
        &self,
        shared: [Option<&Unit>; 2],
    ) -> Result<Option<Box<Self>>> {
        let composite = matches!(
            self.input_ref(),
            PlotInput::Matrix { .. } | PlotInput::Marginal { .. }
        );
        let active = self.has_measured_axes() || !composite && self.payload.added_layers.iter().any(|entry|
            matches!(&entry.content, AddedLayerContent::Scientific(layer) if layer.source.has_measured_axes())
        );
        let mut copy = self.measured_scale_copy()?;
        if active {
            crate::operation::checkpoint()?;
            let targets = self.resolve_targets(shared)?;
            let plot = copy.get_or_insert_with(|| Box::new(self.clone()));
            let targets = targets.each_ref().map(Option::as_ref);
            plot.apply_targets([None; 2], targets)?;
            let inherited = [self.source_unit(0), self.source_unit(1)];
            for entry in plot
                .payload_mut()
                .added_layers
                .iter_mut()
                .filter(|_| !composite)
            {
                if let AddedLayerContent::Scientific(layer) = &mut entry.content {
                    let axes = [layer.x_axis.as_ref(), layer.y_axis.as_ref()];
                    let local = [0, 1].map(|i| primary(axes[i]));
                    let mut own = [None, None];
                    for side in 0..2 {
                        if !local[side] {
                            own[side] = layer.source.resolve_unit(side)?;
                        }
                    }
                    for (side, active) in local.into_iter().enumerate() {
                        if let Some(relation) = self.axis_equivalency(side).filter(|_| active) {
                            layer.source.payload_mut().axes[side]
                                .units_mut()
                                .equivalency = Some(relation);
                        }
                    }
                    layer.source.apply_targets(
                        [0, 1].map(|i| inherited[i].filter(|_| local[i])),
                        [0, 1].map(|i| {
                            if local[i] {
                                targets[i]
                            } else {
                                own[i].as_ref()
                            }
                        }),
                    )?;
                }
            }
        }
        self.regional_measurements(&mut copy)?;
        for (i, inset) in self.payload.insets.iter().enumerate() {
            let update = |value: &Self| {
                stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, || value.measured_copy())
            };
            if let Some(child) = update(&inset.child)? {
                copy.get_or_insert_with(|| Box::new(self.clone()))
                    .payload_mut()
                    .insets[i]
                    .child = *child;
            }
            for (key, source) in &inset.edits {
                if let Some(child) = update(source)? {
                    copy.get_or_insert_with(|| Box::new(self.clone()))
                        .payload_mut()
                        .insets[i]
                        .edits
                        .insert(key.clone(), *child);
                }
            }
        }
        Ok(copy)
    }

    fn apply_targets(
        &mut self,
        inherited: [Option<&Unit>; 2],
        targets: [Option<&Unit>; 2],
    ) -> Result<()> {
        for (side, target) in targets.into_iter().enumerate() {
            let Some(target) = target else { continue };
            let derived = self.distribution_height_side() == Some(side);
            let source = self
                .source_unit(side)
                .or(inherited[side].filter(|_| !derived))
                .cloned();
            let reference = self
                .configuration_unit(side)
                .cloned()
                .or_else(|| source.clone())
                .or(self.distribution_axis_unit(side)?);
            let distribution = matches!(
                self.input_ref(),
                PlotInput::Histogram { .. }
                    | PlotInput::Density { .. }
                    | PlotInput::Boxplot { .. }
                    | PlotInput::Raincloud { .. }
                    | PlotInput::Violin { .. }
            );
            if distribution
                && self
                    .measurement(side)
                    .and_then(NumericValues::variable_units)
                    .is_some()
            {
                return Err(Error::Data("a distribution requires a common source unit before combining mixed measurement columns".into()));
            }
            // A fully typed mixed collection has no common source. Each
            // column supplies its own converter; the fallback is unused.
            let source = source.or_else(|| {
                self.measurement(side)?
                    .variable_units()
                    .map(|_| target.clone())
            });
            let logical = self.payload.axis_order.pair([0, 1])[side];
            let relation = self.axis_equivalency(side);
            let payload = self.payload_mut();
            let spec = &mut payload.axes[side];
            if let Some(reference) = &reference {
                spec.capture_pending(reference);
            }
            if let Some(source) = &source {
                if distribution && !derived {
                    spec.units_mut().source = Some(source.clone());
                }
            }
            spec.convert_axis(target)?;
            if let Some(source) = &source {
                let input = Arc::make_mut(&mut payload.input);
                if matches!(
                    input,
                    PlotInput::Waterfall { .. }
                        | PlotInput::Bar { .. }
                        | PlotInput::HorizontalBar { .. }
                ) {
                    // The base belongs to the original position space, even
                    // when the working column holds converted estimates or deltas.
                    spec.units_mut().source = Some(source.clone());
                }
                input.convert_measurement(logical, source, target, relation)?;
                if logical == 1 {
                    if let Some(band) = &mut payload.line_band {
                        convert_bounds(band, source, target, relation)?;
                    }
                }
                if let PlotInput::Coefficient { .. } = input {
                    if let Some(value) = &mut payload.coefficient_reference_line {
                        *value = source.converter_in(target, relation)?.convert(*value)?;
                    }
                }
                if matches!(
                    input,
                    PlotInput::Bar { .. } | PlotInput::HorizontalBar { .. }
                ) {
                    for points in &mut payload.bar_point_layers {
                        convert(&mut points.value, source, target, relation)?;
                    }
                }
            }
            for points in &mut payload.point_layers {
                let values = if side == 0 {
                    &mut points.x
                } else {
                    &mut points.y
                };
                let from = values
                    .get_unit()
                    .or(source.as_ref())
                    .ok_or_else(|| Error::Data("point has no measurement unit".into()))?;
                *values = values.convert_in(from, target, relation)?;
            }
        }
        Ok(())
    }
}

impl AuthoredAxisSpec {
    pub(crate) fn convert_axis(&mut self, target: &Unit) -> Result<()> {
        self.units_mut().effective = Some(target.clone());
        let units = self.units.as_ref().expect("effective axis");
        let relation = units.equivalency;
        if self
            .exact_ticks
            .as_ref()
            .is_some_and(|ticks| !ticks.is_empty())
            && units.ticks.is_none()
            || !self.breaks.is_empty() && units.breaks.is_none()
            || self.generation.has_data_positions() && units.generation.is_none()
        {
            return Err(Error::Data(
                "ambiguous physical tick or break positions; set a fixed target before specifying them".into(),
            ));
        }
        if let Some(window) = self.window {
            let mut values = [window.lower, window.upper];
            let mut decreasing = None;
            for (value, from) in values.iter_mut().zip(&units.window) {
                let from = from.as_ref().ok_or_else(|| {
                    Error::Data(
                        "ambiguous physical limits; specify Quantity endpoints or a fixed target"
                            .into(),
                    )
                })?;
                let converter = from.converter_in(target, units.captured.window.or(relation))?;
                if decreasing
                    .replace(converter.is_decreasing())
                    .is_some_and(|previous| previous != converter.is_decreasing())
                {
                    return Err(Error::Data(
                        "physical window endpoints must have the same orientation".into(),
                    ));
                }
                *value = converter.convert(*value)?;
            }
            if decreasing == Some(true) {
                values.reverse();
            }
            self.window = Some(RawWindow::from_pair((values[0], values[1])));
        }
        if let (Some(from), Some(ticks)) = (&units.ticks, &mut self.exact_ticks) {
            let convert = from.converter_in(target, units.captured.ticks.or(relation))?;
            for tick in &mut *ticks {
                tick.position = convert.convert(tick.position)?;
            }
            if convert.is_decreasing() {
                ticks.reverse();
            }
        }
        if let Some(from) = &units.breaks {
            let convert = from.converter_in(target, units.captured.breaks.or(relation))?;
            for interval in &mut self.breaks {
                let (lower, upper) =
                    convert.convert_interval((interval.lower(), interval.upper()))?;
                *interval = AxisInterval::open(lower, upper)?;
            }
            if convert.is_decreasing() {
                self.breaks.reverse();
            }
        }
        if let Some(from) = &units.generation {
            self.generation.convert_positions(
                from,
                target,
                units.captured.generation.or(relation),
            )?;
        }
        Ok(())
    }
}

fn convert(
    value: &mut NumericValues,
    source: &Unit,
    target: &Unit,
    relation: Option<Equivalency>,
) -> Result<()> {
    *value = value.convert_in(value.get_unit().unwrap_or(source), target, relation)?;
    Ok(())
}

fn convert_bounds(
    bounds: &mut Bounds,
    source: &Unit,
    target: &Unit,
    relation: Option<Equivalency>,
) -> Result<()> {
    bounds.convert_estimate_positions(source, target, relation)
}

impl PlotInput {
    fn convert_measurement(
        &mut self,
        side: usize,
        source: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
    ) -> Result<()> {
        match self {
            Self::Scatter { x, y }
            | Self::Line { x, y }
            | Self::Trajectory { x, y, .. }
            | Self::LinePath { x, y, .. } => {
                if let AxisValues::Numeric(value) = if side == 0 { x } else { y } {
                    convert(value, source, target, relation)?;
                }
            }
            Self::Regression { x, y } => {
                Self::retain_observations(if side == 0 { x } else { y }, source, target, relation)?;
            }
            Self::Qq { values } => {
                if side == 1 {
                    Self::retain_observations(values, source, target, relation)?;
                } else if !source.same_representation(&Unit::parse("1")?)
                    || !source.same_representation(target)
                {
                    return Err(Error::Data(
                        "Q-Q theoretical quantiles require the standard normal scale".into(),
                    ));
                }
            }
            Self::Beeswarm { value: values, .. } => convert(values, source, target, relation)?,
            Self::StackedBar { value, .. } | Self::StackedHorizontalBar { value, .. } => {
                Self::retain_addends(value, source, target, relation)?;
            }
            Self::Bar { input, .. } | Self::HorizontalBar { input, .. } => {
                match &mut input.source {
                    BarSource::Samples { values, .. } => {
                        Self::retain_observations(values, source, target, relation)?;
                    }
                    BarSource::Estimates { values, bounds } => {
                        convert(values, source, target, relation)?;
                        if let Some(bounds) = bounds {
                            convert_bounds(bounds, source, target, relation)?;
                        }
                    }
                }
            }
            Self::Coefficient { input, .. } => {
                convert(&mut input.values, source, target, relation)?;
                if let Some(bounds) = &mut input.bounds {
                    convert_bounds(bounds, source, target, relation)?;
                }
            }
            Self::Dumbbell { left, right, .. } => {
                convert(left, source, target, relation)?;
                convert(right, source, target, relation)?;
            }
            Self::PointInterval {
                estimate, bounds, ..
            }
            | Self::Interaction {
                estimate, bounds, ..
            } => {
                convert(estimate, source, target, relation)?;
                convert_bounds(bounds, source, target, relation)?;
            }
            Self::Forest {
                estimate,
                bounds,
                reference,
                ..
            } => {
                convert(estimate, source, target, relation)?;
                convert_bounds(bounds, source, target, relation)?;
                *reference = source.converter_in(target, relation)?.convert(*reference)?;
            }
            Self::Waterfall { deltas, .. } => {
                // The base and ordered cumulative pass stay in their original
                // space. Only normalize independently declared contributions.
                let difference = source.difference()?;
                convert(deltas, &difference, &difference, None)?;
            }
            // Distribution input and statistical parameters stay in the
            // authored space. The prepared producer maps its finished fields.
            Self::Drawing
            | Self::Marginal { .. }
            | Self::Histogram { .. }
            | Self::Raincloud { .. }
            | Self::Density { .. }
            | Self::Boxplot { .. }
            | Self::Violin { .. } => {}
            Self::Matrix { .. } | Self::Table(_) | Self::Heatmap { .. } => {
                if !source.same_representation(target) {
                    return Err(Error::Data(
                        "this producer requires a conversion of its computed geometry".into(),
                    ));
                }
            }
        }
        Ok(())
    }
}
