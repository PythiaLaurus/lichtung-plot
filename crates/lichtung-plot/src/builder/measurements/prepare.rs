//! Resolve a physical representation once, before domain training or text
//! measurement. Only the operation's copy of a bound column is replaced.
use super::{AuthoredAxisSpec, Error, NumericValues, PlotDescription, PlotInput, Result, Unit};
use crate::{
    builder::AddedLayerContent,
    coordinates::{AxisInterval, AxisRef},
    data::{AxisValues, Bounds},
    layout::RawWindow,
    spec::BarSource,
};
use std::sync::Arc;

fn axis_name(side: usize) -> &'static str {
    ["x", "y"][side]
}

fn primary(axis: Option<&AxisRef>) -> bool {
    !matches!(axis, Some(AxisRef::Secondary { .. }))
}

impl PlotDescription {
    fn has_measured_axes(&self) -> bool {
        self.has_secondary_measurements()
            || self.payload.axes.iter().any(|a| a.units.is_some())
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

    pub(in crate::builder) fn visit_measurements<'a>(
        &'a self,
        side: usize,
        key: Option<&AxisRef>,
        host: Option<&'a Unit>,
        mut visit: impl FnMut(Option<&'a Unit>, &'a NumericValues) -> Result<()>,
    ) -> Result<()> {
        let layers = self.payload.added_layers.iter().filter_map(|entry| {
            let AddedLayerContent::Scientific(layer) = &entry.content else {
                return None;
            };
            let assigned = [layer.x_axis.as_ref(), layer.y_axis.as_ref()][side];
            let owner = assigned.filter(|axis| !primary(Some(axis)));
            (owner == key).then_some(&layer.source)
        });
        for plot in key.is_none().then_some(self).into_iter().chain(layers) {
            let source = plot.source_unit(side).or(host);
            if let Some(column) = plot.measurement(side) {
                if let Some(variables) = column.variable_units() {
                    for field in variables.columns() {
                        visit(field.get_unit().or(source), field)?;
                    }
                } else {
                    visit(source, column)?;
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

    fn resolve_unit(&self, side: usize) -> Result<Option<Unit>> {
        Self::shared_axis_target(&[self], side)
    }

    /// One policy is resolved once for all physical members. Never use the
    /// result of independently rounding each member to a display prefix.
    pub(crate) fn shared_axis_target(plots: &[&Self], side: usize) -> Result<Option<Unit>> {
        Self::measurement_target(plots, side, None)
    }

    pub(in crate::builder) fn resolve_unit_for(
        &self,
        side: usize,
        key: &AxisRef,
        spec: &AuthoredAxisSpec,
    ) -> Result<Option<Unit>> {
        Self::measurement_target(&[self], side, Some((key, spec)))
    }

    fn measurement_target(
        plots: &[&Self],
        side: usize,
        secondary: Option<(&AxisRef, &AuthoredAxisSpec)>,
    ) -> Result<Option<Unit>> {
        use crate::units::UnitTarget;
        let axis = axis_name(side);
        let key = secondary.map(|(key, _)| key);
        let mut policy: Option<&UnitTarget> = None;
        for plot in plots {
            let request = match secondary {
                None => plot.target_unit(side),
                Some((_, spec)) => spec.units.as_ref().and_then(|u| u.target.as_ref()),
            };
            let Some(request) = request else {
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
        let mut reference: Option<Unit> = None;
        let mut bare = None;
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
                }
            } else {
                reference = Some(unit.clone());
            }
            Ok(())
        };
        for plot in plots {
            let host = match secondary {
                None => plot.source_unit(side),
                Some((_, spec)) => spec.units.as_ref().and_then(|u| u.source.as_ref()),
            };
            if let Some(unit) = host {
                include(unit)?;
            }
            plot.visit_measurements(side, key, host, |source, column| {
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
                    secondary
                        .map_or(&plot.payload.axes[side], |(_, spec)| spec)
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
        if let Some(target) = policy.fixed_unit() {
            source.converter_to(target)?;
            return Ok(Some(target.clone()));
        }
        let domain = Self::training_domain(plots, side, source, policy, secondary)?;
        policy.resolve(source, domain).map(Some)
    }

    fn training_domain(
        plots: &[&Self],
        side: usize,
        source: &Unit,
        policy: &crate::units::UnitTarget,
        secondary: Option<(&AxisRef, &AuthoredAxisSpec)>,
    ) -> Result<(f64, f64)> {
        let mut domain = (f64::INFINITY, f64::NEG_INFINITY);
        for plot in plots {
            let (key, spec, host) = match secondary {
                None => (None, &plot.payload.axes[side], plot.source_unit(side)),
                Some((key, spec)) => (
                    Some(key),
                    spec,
                    spec.units.as_ref().and_then(|u| u.source.as_ref()),
                ),
            };
            if policy.target_domain() == Some(crate::units::UnitTargetDomain::Visible) {
                let mut axis = spec.clone();
                if key.is_none() {
                    let owner = [AxisRef::X, AxisRef::Y][side].clone();
                    for (target, axis_ref, edit) in plot.local_axis_overrides_spec() {
                        if *axis_ref == owner
                            && (plot.is_single_scientific_area()
                                || matches!(target, crate::elements::ViewTarget::Each))
                        {
                            edit.apply_to_authored(&mut axis, &mut None, &mut true);
                        }
                    }
                }
                if axis.window.is_some() {
                    if let Some(unit) = host {
                        axis.capture_pending(unit);
                    }
                    axis.convert_axis(source)?;
                    let window = axis.window.expect("explicit visible domain");
                    domain.0 = domain.0.min(window.lower);
                    domain.1 = domain.1.max(window.upper);
                    continue;
                }
            }
            plot.visit_measurements(side, key, host, |unit, column| {
                let convert = unit
                    .expect("every observation has a reference")
                    .converter_to(source)?;
                for value in column.iter().flatten().filter(|v| v.is_finite()) {
                    crate::operation::check()?;
                    let measured = convert.convert(value)?;
                    domain.0 = domain.0.min(measured);
                    domain.1 = domain.1.max(measured);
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
        let active = self.has_measured_axes() || self.payload.added_layers.iter().any(|entry|
            matches!(&entry.content, AddedLayerContent::Scientific(layer) if layer.source.has_measured_axes())
        );
        let mut copy = None;
        if active {
            crate::operation::checkpoint()?;
            let resolve = |side: usize| match shared[side] {
                Some(unit) => Ok(Some(unit.clone())),
                None => self.resolve_unit(side),
            };
            let targets = [resolve(0)?, resolve(1)?];
            let plot = copy.insert(Box::new(self.clone()));
            let targets = targets.each_ref().map(Option::as_ref);
            plot.apply_targets([None; 2], targets)?;
            plot.prepare_secondary_axes(targets)?;
            let inherited = [self.source_unit(0), self.source_unit(1)];
            let payload = plot.payload_mut();
            for entry in &mut payload.added_layers {
                if let AddedLayerContent::Scientific(layer) = &mut entry.content {
                    let axes = [layer.x_axis.as_ref(), layer.y_axis.as_ref()];
                    let mut sources = inherited;
                    let mut display = targets;
                    for side in 0..2 {
                        if let Some(axis @ AxisRef::Secondary { .. }) = axes[side] {
                            let slot = self.secondary_axis_slot(axis).ok_or_else(|| {
                                Error::Data(format!("undeclared measurement axis {axis:?}").into())
                            })?;
                            let options = payload.secondary_axes[slot]
                                .get_independent()
                                .ok_or_else(|| {
                                    Error::Data(
                                        format!("converted axis {axis:?} cannot own measurements")
                                            .into(),
                                    )
                                })?;
                            sources[side] = options.get_unit();
                            display[side] = options
                                .units
                                .as_ref()
                                .and_then(|units| units.effective.as_ref());
                        }
                    }
                    layer.source.apply_targets(sources, display)?;
                }
            }
        }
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
            let source = self.source_unit(side).or(inherited[side]).cloned();
            let reference = self
                .configuration_unit(side)
                .cloned()
                .or_else(|| source.clone());
            // A fully typed mixed collection has no common source. Each
            // column supplies its own converter; the fallback is unused.
            let source = source.or_else(|| {
                self.measurement(side)?
                    .variable_units()
                    .map(|_| target.clone())
            });
            let logical = self.payload.axis_order.pair([0, 1])[side];
            let payload = self.payload_mut();
            let spec = &mut payload.axes[side];
            if let Some(reference) = &reference {
                spec.capture_pending(reference);
            }
            spec.convert_axis(target)?;
            if let Some(source) = &source {
                let input = Arc::make_mut(&mut payload.input);
                input.convert_measurement(logical, source, target)?;
                if logical == 1 {
                    if let Some(band) = &mut payload.line_band {
                        convert_bounds(band, source, target)?;
                    }
                }
                if let PlotInput::Coefficient { .. } = input {
                    if let Some(value) = &mut payload.coefficient_reference_line {
                        *value = source.converter_to(target)?.convert(*value)?;
                    }
                }
                if matches!(
                    input,
                    PlotInput::Bar { .. } | PlotInput::HorizontalBar { .. }
                ) {
                    for points in &mut payload.bar_point_layers {
                        convert(&mut points.value, source, target)?;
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
                *values = values.convert_measurements(from, target)?;
            }
        }
        Ok(())
    }
}

impl AuthoredAxisSpec {
    pub(crate) fn convert_axis(&mut self, target: &Unit) -> Result<()> {
        self.units_mut().effective = Some(target.clone());
        let units = self.units.as_ref().expect("effective axis");
        if let Some(window) = self.window {
            let mut values = [window.lower, window.upper];
            for (value, from) in values.iter_mut().zip(&units.window) {
                let from = from.as_ref().ok_or_else(|| {
                    Error::Data(
                        "ambiguous physical limits; specify Quantity endpoints or a fixed target"
                            .into(),
                    )
                })?;
                *value = from.converter_to(target)?.convert(*value)?;
            }
            self.window = Some(RawWindow::from_pair((values[0], values[1])));
        }
        if let (Some(from), Some(ticks)) = (&units.ticks, &mut self.exact_ticks) {
            let convert = from.converter_to(target)?;
            for tick in ticks {
                tick.position = convert.convert(tick.position)?;
            }
        }
        if let (Some(from), crate::coordinates::scale::MinorTickKind::Positions(values)) =
            (&units.minor_ticks, &mut self.minor_ticks.kind)
        {
            let convert = from.converter_to(target)?;
            for value in values {
                *value = convert.convert(*value)?;
            }
        }
        if let Some(from) = &units.breaks {
            let convert = from.converter_to(target)?;
            for interval in &mut self.breaks {
                *interval = AxisInterval::open(
                    convert.convert(interval.lower())?,
                    convert.convert(interval.upper())?,
                )?;
            }
        }
        if let Some(from) = &units.generation {
            self.generation.convert_positions(from, target)?;
        }
        Ok(())
    }
}

fn convert(value: &mut NumericValues, source: &Unit, target: &Unit) -> Result<()> {
    *value = value.convert_measurements(value.get_unit().unwrap_or(source), target)?;
    Ok(())
}

fn convert_bounds(bounds: &mut Bounds, source: &Unit, target: &Unit) -> Result<()> {
    convert(&mut bounds.lower, source, target)?;
    convert(&mut bounds.upper, source, target)
}

impl PlotInput {
    fn convert_measurement(&mut self, side: usize, source: &Unit, target: &Unit) -> Result<()> {
        match self {
            Self::Scatter { x, y }
            | Self::Line { x, y }
            | Self::Trajectory { x, y, .. }
            | Self::LinePath { x, y, .. } => {
                if let AxisValues::Numeric(value) = if side == 0 { x } else { y } {
                    convert(value, source, target)?;
                }
            }
            Self::Regression { x, y } | Self::Marginal { x, y } => {
                convert(if side == 0 { x } else { y }, source, target)?;
            }
            Self::Qq { values }
            | Self::Boxplot { value: values, .. }
            | Self::Beeswarm { value: values, .. }
            | Self::Violin { value: values, .. }
            | Self::StackedBar { value: values, .. }
            | Self::StackedHorizontalBar { value: values, .. } => convert(values, source, target)?,
            Self::Bar { input, .. } | Self::HorizontalBar { input, .. } => {
                match &mut input.source {
                    BarSource::Samples { values, .. } => convert(values, source, target)?,
                    BarSource::Estimates { values, bounds } => {
                        convert(values, source, target)?;
                        if let Some(bounds) = bounds {
                            convert_bounds(bounds, source, target)?;
                        }
                    }
                }
            }
            Self::Coefficient { input, .. } => {
                convert(&mut input.values, source, target)?;
                if let Some(bounds) = &mut input.bounds {
                    convert_bounds(bounds, source, target)?;
                }
            }
            Self::Dumbbell { left, right, .. } => {
                convert(left, source, target)?;
                convert(right, source, target)?;
            }
            Self::PointInterval {
                estimate, bounds, ..
            }
            | Self::Interaction {
                estimate, bounds, ..
            } => {
                convert(estimate, source, target)?;
                convert_bounds(bounds, source, target)?;
            }
            Self::Forest {
                estimate,
                bounds,
                reference,
                ..
            } => {
                convert(estimate, source, target)?;
                convert_bounds(bounds, source, target)?;
                *reference = source.converter_to(target)?.convert(*reference)?;
            }
            Self::Waterfall { deltas, base, .. } => {
                *base = source.converter_to(target)?.convert(*base)?;
                convert(deltas, &source.difference()?, &target.difference()?)?;
            }
            Self::Drawing => {}
            Self::Histogram { .. }
            | Self::Raincloud { .. }
            | Self::Density { .. }
            | Self::Matrix { .. }
            | Self::Table(_)
            | Self::Heatmap { .. } => {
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
