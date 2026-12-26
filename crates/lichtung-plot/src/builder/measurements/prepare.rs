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
    relation: Option<Equivalency>,
    (lo, hi): (f64, f64),
) -> Result<()> {
    if lo <= hi {
        let converter = from.converter_in(to, relation)?;
        let (lo, hi) = converter.convert_interval((lo, hi))?;
        domain.0 = domain.0.min(lo);
        domain.1 = domain.1.max(hi);
    }
    Ok(())
}

fn primary(axis: Option<&AxisRef>) -> bool {
    !matches!(axis, Some(AxisRef::Secondary { .. }))
}

pub(super) fn observation_slots<'a>(
    column: &NumericValues,
    rows: Option<&'a [usize]>,
) -> impl Iterator<Item = usize> + 'a {
    (0..rows.map_or_else(|| column.len(), <[usize]>::len)).map(move |i| rows.map_or(i, |r| r[i]))
}

type Secondary<'a> = Option<(&'a AxisRef, &'a AuthoredAxisSpec)>;

impl PlotDescription {
    fn owner_source<'a>(&'a self, side: usize, secondary: Secondary<'a>) -> Option<&'a Unit> {
        match secondary {
            Some((_, spec)) => spec.units.as_ref()?.source.as_ref(),
            None => self.source_unit(side),
        }
    }

    fn primary_measurements(&self) -> impl Iterator<Item = &NumericValues> {
        (0..2).filter_map(|side| self.measurement(side))
    }

    pub(super) fn has_measured_axes(&self) -> bool {
        self.has_secondary_measurements()
            || self.stack_share_side().is_some()
            || self
                .added_layers_spec()
                .iter()
                .filter_map(|entry| entry.as_authored())
                .any(|layer| {
                    layer
                        .stat_coordinates()
                        .any(|(_, _, field)| field.unit.is_some())
                })
            || (self
                .secondary_axes_spec()
                .iter()
                .any(crate::coordinates::SecondaryAxis::is_converted)
                && self
                    .authored_layers()
                    .any(crate::elements::AuthoredLayer::owns_observations))
            || self
                .line_function_input()
                .is_some_and(|input| input.domain.get_unit().is_some())
            || self.payload.axes.iter().any(|a| a.units.is_some())
            || (0..2).any(|side| self.supplied_positions_have_units(side))
            || self
                .authored_layers()
                .any(crate::elements::AuthoredLayer::has_measurements)
            || self
                .primary_measurements()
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

    fn measured_layers<'a>(
        &'a self,
        side: usize,
        key: Option<&'a AxisRef>,
    ) -> impl Iterator<Item = &'a Self> {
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
            let assigned = [layer.x_axis.as_ref(), layer.y_axis.as_ref()][side];
            (assigned.filter(|axis| !primary(Some(axis))) == key).then_some(&layer.source)
        })
    }

    pub(in crate::builder) fn visit_measurements<'a>(
        &'a self,
        side: usize,
        key: Option<&'a AxisRef>,
        host: Option<&'a Unit>,
        mut visit: impl FnMut(Option<&Unit>, &'a str) -> Result<()>,
    ) -> Result<()> {
        self.visit_observations(side, key, host, |unit, column| visit(unit, column.name()))?;
        for plot in key
            .is_none()
            .then_some(self)
            .into_iter()
            .chain(self.measured_layers(side, key))
        {
            if plot.stack_share_side() == Some(side) {
                visit(plot.source_unit(side), "stack share")?;
            }
            if plot.custom_bar_axis(side) {
                visit(plot.source_unit(side).or(host), "custom bar estimate")?;
            }
            if plot.is_function_curve() {
                visit(plot.source_unit(side).or(host), "function curve")?;
            }
        }
        let primary = [AxisRef::X, AxisRef::Y];
        let axis = key.unwrap_or(&primary[side]);
        for layer in self
            .added_layers_spec()
            .iter()
            .filter_map(|entry| entry.as_authored())
        {
            if layer.stat.is_none() || !layer.visible || !layer.uses_axis(side, axis)? {
                continue;
            }
            for (direction, name, field) in layer.stat_coordinates() {
                if direction == side
                    && matches!(
                        field.kind,
                        crate::data::DataValueType::Numeric | crate::data::DataValueType::Integer
                    )
                {
                    visit(field.unit.as_ref().or(host), name)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn visit_observations<'a>(
        &'a self,
        side: usize,
        key: Option<&'a AxisRef>,
        host: Option<&'a Unit>,
        mut visit: impl FnMut(Option<&'a Unit>, &'a NumericValues) -> Result<()>,
    ) -> Result<()> {
        self.visit_axis_inputs(side, key, host, false, |_, source, column| {
            if let Some(variables) = column.variable_units() {
                for field in variables.columns() {
                    visit(field.declared_source(source), field)?;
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
        key: Option<&'a AxisRef>,
        host: Option<&'a Unit>,
        training: bool,
        mut visit: impl FnMut(&'a Self, Option<&'a Unit>, &'a NumericValues) -> Result<()>,
    ) -> Result<()> {
        let mounted = self
            .payload
            .strips
            .iter()
            .flatten()
            .filter(|panel| panel.binding.strip.measurements().contains(&side))
            .map(|panel| &panel.child);
        for plot in key
            .is_none()
            .then_some(self)
            .into_iter()
            .chain(self.measured_layers(side, key))
            .chain(mounted.filter(|_| key.is_none()))
        {
            if plot.payload.measurement_rows[side]
                .as_deref()
                .is_some_and(<[usize]>::is_empty)
            {
                continue;
            }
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
                visit(plot, source, column)?;
            }
            if training {
                if plot.distribution_height_side() == Some(1 - side) {
                    if let Some(geometry) = plot.histogram_geometry_input() {
                        let upper = geometry.get_bins().bin_upper();
                        visit(plot, upper.get_unit().or(source), upper)?;
                    }
                }
                for position in plot.estimate_positions(side).into_iter().flatten() {
                    visit(plot, position.get_unit().or(source), position)?;
                }
            }
            // Authored bounds are trained together with their inline geometry,
            // respecting masks, visibility and the owner's range policy.
            if !training {
                plot.visit_authored_columns(side, None, |column| {
                    visit(plot, column.get_unit().or(source), column)
                })?;
            }
            for points in &plot.payload.point_layers {
                let values = [&points.x, &points.y][side];
                visit(plot, values.get_unit().or(source), values)?;
            }
            if plot
                .input_ref()
                .positions()
                .is_some_and(|(_, pos)| plot.payload.axis_order.pair([0, 1])[side] != pos)
            {
                for points in &plot.payload.bar_point_layers {
                    let values = points.values();
                    visit(plot, values.get_unit().or(source), values)?;
                }
            }
        }
        if !training && key.is_some() {
            self.visit_authored_columns(side, key, |column| {
                visit(self, column.get_unit().or(host), column)
            })?;
        }
        Ok(())
    }

    // Resolve the physical axis carrying the measurement first. This can be
    // either side for a mounted strip. A density on a layer uses the same
    // position unit as its host when they occupy the same primary axis.
    fn resolve_targets(&self, shared: [Option<&Unit>; 2]) -> Result<[Option<Unit>; 2]> {
        let derived = [0, 1].map(|side| {
            std::iter::once(self)
                .chain(self.measured_layers(side, None))
                .any(|plot| plot.distribution_height_side() == Some(side))
        });
        let order = if derived[0] { [1, 0] } else { [0, 1] };
        let mut result: [Option<Unit>; 2] = [None, None];
        for side in order {
            let position = result[1 - side].as_ref();
            result[side] = if let Some(unit) = shared[side] {
                Some(unit.clone())
            } else if derived[side] {
                Self::resolve_with_position(&[self], side, self.target_unit(side), position, None)?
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

    pub(crate) fn shared_unit_policy<'a>(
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
        Self::resolve_with_position(plots, side, policy, None, None)
    }

    pub(in crate::builder) fn resolve_unit_for(
        &self,
        side: usize,
        key: &AxisRef,
        spec: &AuthoredAxisSpec,
    ) -> Result<Option<Unit>> {
        let policy = spec.units.as_ref().and_then(|units| units.target.as_ref());
        Self::resolve_with_position(&[self], side, policy, None, Some((key, spec)))
    }

    fn resolve_with_position(
        plots: &[&Self],
        side: usize,
        policy: Option<&crate::units::UnitTarget>,
        position: Option<&Unit>,
        secondary: Secondary<'_>,
    ) -> Result<Option<Unit>> {
        use crate::units::UnitTarget;
        let axis = axis_name(side);
        if let Some(target) = policy.and_then(UnitTarget::fixed_unit) {
            for plot in plots {
                plot.validate_measurement_target(side, target, position, secondary)?;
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
            // A domain-only neighbour with an explicit equivalency contributes
            // the quantity displayed on its axis, e.g. Hz for wavelengths.
            if let Some(target) = plot.equivalent_target(side, secondary) {
                plot.validate_measurement_target(side, target, position, secondary)?;
                include(target)?;
                continue;
            }
            let host = plot.owner_source(side, secondary);
            if secondary.is_some() || plot.distribution_height_side() != Some(side) {
                if let Some(unit) = host {
                    include(unit)?;
                }
            }
            plot.visit_heights(side, position, secondary, &mut include)?;
            plot.visit_measurements(side, secondary.map(|s| s.0), host, |source, name| {
                if let Some(unit) = source {
                    include(unit)?;
                } else {
                    bare = Some(name);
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
                        .map_or(&plot.payload.axes[side], |s| s.1)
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
        let domain = Self::training_domain(plots, side, source, policy, secondary)?;
        if mixed && domain.0 == 0. && domain.1 == 0. {
            return Self::zero_reference(plots, side, source, secondary).map(Some);
        }
        policy.resolve(source, domain).map(Some)
    }

    fn owner_relation(&self, side: usize, secondary: Secondary<'_>) -> Option<Equivalency> {
        secondary.map_or_else(
            || self.axis_equivalency(side),
            |s| s.1.units.as_ref().and_then(|u| u.equivalency),
        )
    }

    fn equivalent_target(&self, side: usize, secondary: Secondary<'_>) -> Option<&Unit> {
        // Only primary axes participate in the cross-panel domain pool.
        if secondary.is_some() {
            return None;
        }
        self.axis_equivalency(side)?;
        self.target_unit(side)?.fixed_unit()
    }

    fn zero_reference(
        plots: &[&Self],
        side: usize,
        source: &Unit,
        secondary: Secondary<'_>,
    ) -> Result<Unit> {
        let axis = axis_name(side);
        // A single declared host defines the reference of its layers.
        // Across independent hosts or fields a common prefix family
        // must establish that reference, irrespective of order.
        if let [plot] = plots {
            if let Some(unit) = secondary
                .map_or(&plot.payload.axes[side], |s| s.1)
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
            if let Some(target) = plot.equivalent_target(side, secondary) {
                check(target)?;
                continue;
            }
            let host = plot.owner_source(side, secondary);
            if let Some(unit) = host {
                check(unit)?;
            }
            plot.visit_measurements(side, secondary.map(|s| s.0), host, |unit, _| {
                check(unit.ok_or_else(missing)?)
            })?;
        }
        Ok(base)
    }

    fn visit_heights(
        &self,
        side: usize,
        position: Option<&Unit>,
        secondary: Secondary<'_>,
        mut visit: impl FnMut(&Unit) -> Result<()>,
    ) -> Result<()> {
        for layer in secondary
            .is_none()
            .then_some(self)
            .into_iter()
            .chain(self.measured_layers(side, secondary.map(|s| s.0)))
        {
            if layer.distribution_height_side() == Some(side) {
                let position = position
                    .or_else(|| layer.configuration_unit(1 - side))
                    .or_else(|| self.configuration_unit(1 - side));
                if let Some(height) = layer.displayed_height_unit(position)? {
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
        secondary: Secondary<'_>,
    ) -> Result<()> {
        let host = self.owner_source(side, secondary);
        let relation = self.owner_relation(side, secondary);
        let mut seen = false;
        let mut check = |source: &Unit| {
            source.converter_in(target, relation)?;
            seen = true;
            Ok::<_, Error>(())
        };
        // A supplied density may have different dimensions in the source
        // and target coordinates. Compare like measures after the Jacobian.
        if secondary.is_some() || self.distribution_height_side() != Some(side) {
            if let Some(source) = host {
                check(source)?;
            }
        }
        self.visit_heights(side, position, secondary, &mut check)?;
        self.visit_measurements(side, secondary.map(|s| s.0), host, |unit, name| {
            let unit = unit.ok_or_else(|| {
                Error::Data(format!("{} input {} has no source unit", axis_name(side), name).into())
            })?;
            check(unit)
        })?;
        if secondary.is_none() {
            if let Some(unit) = self
                .supplied_interval_bands(side)
                .and_then(crate::data::IntervalBands::get_unit)
            {
                check(unit)?;
            }
        }
        if !seen {
            return Err(Error::Data(
                format!("{} axis has no measurement unit", axis_name(side)).into(),
            ));
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "collects shared measurement training bounds across authored plots, secondary axes, and curve domains"
    )]
    fn training_domain(
        plots: &[&Self],
        side: usize,
        source: &Unit,
        policy: &crate::units::UnitTarget,
        secondary: Secondary<'_>,
    ) -> Result<(f64, f64)> {
        let mut domain = (f64::INFINITY, f64::NEG_INFINITY);
        // An explicit window on any member fixes the *whole* shared
        // physical domain. Unwindowed members do not enlarge that window.
        if policy.target_domain() == Some(crate::units::UnitTargetDomain::Visible) {
            for plot in plots {
                let spec = secondary.map_or(&plot.payload.axes[side], |s| s.1);
                let key = secondary.map(|s| s.0);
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
                    if let Some(unit) = secondary.map_or_else(
                        || plot.configuration_unit(side),
                        |s| s.1.units.as_ref().and_then(|u| u.source.as_ref()),
                    ) {
                        axis.capture_pending(unit);
                    }
                    axis.convert_axis(source)?;
                    let window = axis.window.expect("explicit visible domain");
                    return Ok((window.lower, window.upper));
                }
            }
        }
        for plot in plots {
            let key = secondary.map(|s| s.0);
            let host = plot.owner_source(side, secondary);
            let relation = plot.owner_relation(side, secondary);
            plot.train_authored(side, key, host, source, &mut domain)?;
            for member in plot.measured_layers(side, key) {
                member.train_authored(
                    side,
                    None,
                    member.source_unit(side).or(host),
                    source,
                    &mut domain,
                )?;
            }
            plot.visit_axis_inputs(
                side,
                secondary.map(|s| s.0),
                host,
                true,
                |owner, unit, column| {
                    if side == 1
                        && matches!(owner.input_ref(), PlotInput::PartialDependence(_))
                        && owner
                            .measurement(side)
                            .is_some_and(|v| std::ptr::eq(column, v))
                    {
                        if let Some(from) = unit {
                            let result = crate::plots::DependenceResult::prepare(owner)?;
                            include_extent(
                                &mut domain,
                                from,
                                source,
                                relation,
                                result.display_extent(),
                            )?;
                        }
                        return Ok(());
                    }
                    let rows = owner.payload.measurement_rows[side].as_deref().filter(|_| {
                        owner
                            .measurement(side)
                            .is_some_and(|v| std::ptr::eq(column, v))
                            || owner
                                .estimate_positions(side)
                                .into_iter()
                                .flatten()
                                .any(|v| std::ptr::eq(column, v))
                    });
                    // A gathered rectangle still refers to the original field
                    // directory. Only its selected logical slots train this axis.
                    if let Some(fields) = column.variable_units() {
                        let mut ranges =
                            crate::data::source::collect_source(fields.columns().map(|field| {
                                let from = field.declared_source(unit).ok_or_else(|| {
                                    Error::Data("automatic target requires measured fields".into())
                                })?;
                                Ok((from, f64::INFINITY, f64::NEG_INFINITY))
                            }))?;
                        if ranges.is_empty() {
                            return Ok(());
                        }
                        for i in observation_slots(column, rows) {
                            let value = column.get(i).flatten();
                            crate::operation::check()?;
                            if let Some(value) = value.filter(|v| v.is_finite()) {
                                if !owner.paired_observation(column, i) {
                                    continue;
                                }
                                let index = column.vector_source().slot(i) % ranges.len();
                                ranges[index].1 = ranges[index].1.min(value);
                                ranges[index].2 = ranges[index].2.max(value);
                            }
                        }
                        for (from, lo, hi) in ranges {
                            include_extent(&mut domain, from, source, relation, (lo, hi))?;
                        }
                    } else if let Some(from) = unit {
                        let extent = owner.observation_extent(column, from, rows)?;
                        include_extent(&mut domain, from, source, relation, extent)?;
                    }
                    Ok(())
                },
            )?;
            plot.train_interval_bands(side, key, host, source, relation, &mut domain)?;
            if key.is_none() {
                if let Some(input) = plot.line_function_input() {
                    if plot.payload.axis_order.pair([0, 1])[side] == 0 {
                        if let Some(from) = plot.source_unit(side).or(host) {
                            match &input.domain {
                                crate::stats::CurveDomain::Interval { start, end, .. }
                                    if start.is_finite() && end.is_finite() =>
                                {
                                    include_extent(
                                        &mut domain,
                                        from,
                                        source,
                                        relation,
                                        (start.min(*end), start.max(*end)),
                                    )?;
                                }
                                crate::stats::CurveDomain::Nodes { values, .. } => {
                                    let extent = plot.observation_extent(values, from, None)?;
                                    include_extent(&mut domain, from, source, relation, extent)?;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        if domain.0 > domain.1 {
            domain = (0., 0.);
        }
        Ok(domain)
    }

    fn train_interval_bands(
        &self,
        side: usize,
        key: Option<&AxisRef>,
        host: Option<&Unit>,
        source: &Unit,
        relation: Option<Equivalency>,
        domain: &mut (f64, f64),
    ) -> Result<()> {
        if key.is_some() {
            return Ok(());
        }
        let Some(bands) = self.supplied_interval_bands(side) else {
            return Ok(());
        };
        let Some(from) = bands.get_unit().or(host) else {
            return Ok(());
        };
        let rows = self.payload.measurement_rows[side].as_deref();
        let mut extent = (f64::INFINITY, f64::NEG_INFINITY);
        let n = bands.len();
        let count = rows.map_or(n, <[usize]>::len);
        for i in 0..count {
            let obs = rows.map_or(i, |r| r[i]);
            for li in 0..bands.level_count() {
                if let Some((lo, hi)) = bands.bounds_at(li, obs).flatten() {
                    if lo.is_finite() && hi.is_finite() {
                        extent.0 = extent.0.min(lo);
                        extent.1 = extent.1.max(hi);
                    }
                }
            }
        }
        include_extent(domain, from, source, relation, extent)
    }

    pub(crate) fn measured_copy(&self) -> Result<Option<Box<Self>>> {
        self.measured_copy_with([None; 2])
    }

    pub(crate) fn measured_copy_with(
        &self,
        shared: [Option<&Unit>; 2],
    ) -> Result<Option<Box<Self>>> {
        self.validate_supplied_interval_bands()?;
        if !self.has_facets()
            || !self
                .local_axis_overrides_spec()
                .iter()
                .any(|(target, _, edit)| {
                    !matches!(target, crate::elements::ViewTarget::Each)
                        && (edit.get_target_unit().is_some() || edit.patch.target_unit_clear)
                })
        {
            // Apply shared/global axes once on the complete owner. Facet scale
            // views are then cloned from the converted source and share those
            // coordinate columns instead of repeating full-column conversions.
            let mut copy = None;
            if self.owner_axes_active() {
                let mut plot = Box::new(self.clone());
                self.apply_owner_axes(&mut plot, shared)?;
                copy = Some(plot);
            }
            let source = copy.as_deref().unwrap_or(self);
            if let Some(prepared) = source.measured_scale_copy()? {
                copy = Some(prepared);
            }
            self.finish_measured_owner(&mut copy)?;
            return Ok(copy);
        }
        // One owner partition supplies both the axis split and sparse local
        // scale views. Scale groups resolve over the complete root before any
        // panel sees its own selected slots.
        let mut facet_rows: Vec<(crate::layout::FacetCell, Arc<[usize]>)> = Vec::new();
        crate::orchestrator::facets::visit_frame_rows(self, |rows, cell| {
            let slots = rows.selected().expect("facet partition").0;
            let selected = crate::data::source::collect_source(slots.iter().copied().map(Ok))?;
            crate::data::source::reserve_source(&mut facet_rows, 1)?;
            facet_rows.push((cell.clone(), selected.into()));
            Ok(())
        })?;
        let mut root = self
            .measured_scale_copy_with_primary(Some(&facet_rows))?
            .unwrap_or_else(|| Box::new(self.clone()));
        let views = std::mem::take(&mut root.payload_mut().facet_scale_views);
        let mut panels = std::collections::HashMap::new();
        let fixed = self.facet_scales_spec().shared();
        for (cell, slots) in &facet_rows {
            let mut panel = views
                .iter()
                .find_map(|(path, view)| {
                    matches!(path.steps(), [crate::layout::PanelStep::Facet(key)] if key == cell)
                        .then_some(view)
                })
                .unwrap_or(&root)
                .clone();
            let payload = panel.payload_mut();
            payload.local_axis_overrides.retain_mut(|(target, _, _)| {
                if !target.matches_plot_panel(Some(cell)) {
                    return false;
                }
                *target = crate::elements::ViewTarget::Each;
                true
            });
            payload.measurement_facet = Some(cell.clone());
            payload.measurement_rows = fixed.map(|shared| (!shared).then(|| Arc::clone(slots)));
            for entry in &mut payload.added_layers {
                let AddedLayerContent::Scientific(layer) = &mut entry.content else {
                    continue;
                };
                let selected = if layer
                    .facet_target
                    .as_ref()
                    .is_none_or(|t| t.matches_plot_panel(Some(cell)))
                {
                    crate::orchestrator::scientific_overlay::build_row_selection(
                        layer,
                        Some(cell),
                        None,
                    )?
                } else {
                    None
                };
                let layer_slots: Option<Arc<[usize]>> = match selected {
                    None => Some(Arc::from([])),
                    Some(rows) => rows.selected().map(|(slots, _)| slots.into()),
                };
                layer.source.payload_mut().measurement_rows =
                    fixed.map(|shared| if shared { None } else { layer_slots.clone() });
            }
            let measured = panel
                .measure_owner(shared, None)
                .map_err(|e| e.with_prefix(&format!("facet {cell:?}")))?;
            if !panels.contains_key(cell) {
                panels.try_reserve(1).map_err(|error| {
                    Error::Render(format!("facet preparation map reservation: {error}").into())
                })?;
            }
            panels.insert(cell.clone(), measured.map_or(panel, |plot| *plot));
        }
        let payload = root.payload_mut();
        payload.measured_facets = panels;
        payload.facet_scale_views = views;
        Ok(Some(root))
    }

    fn owner_axes_active(&self) -> bool {
        let composite = matches!(
            self.input_ref(),
            PlotInput::Matrix { .. } | PlotInput::Marginal { .. }
        );
        self.has_measured_axes()
            || !composite
                && self.payload.added_layers.iter().any(|entry| {
                    matches!(&entry.content, AddedLayerContent::Scientific(layer) if layer.source.has_measured_axes())
                })
    }

    fn apply_owner_axes(&self, plot: &mut Self, shared: [Option<&Unit>; 2]) -> Result<()> {
        if !self.owner_axes_active() {
            return Ok(());
        }
        let composite = matches!(
            self.input_ref(),
            PlotInput::Matrix { .. } | PlotInput::Marginal { .. }
        );
        crate::operation::checkpoint()?;
        let targets = self.resolve_targets(shared)?;
        let targets = targets.each_ref().map(Option::as_ref);
        plot.prepare_secondary_axes(targets)?;
        plot.apply_targets([None; 2], targets)?;
        let inherited = [self.source_unit(0), self.source_unit(1)];
        let payload = plot.payload_mut();
        for entry in payload.added_layers.iter_mut().filter(|_| !composite) {
            if let AddedLayerContent::Scientific(layer) = &mut entry.content {
                let axes = [layer.x_axis.as_ref(), layer.y_axis.as_ref()];
                let mut relations = [0, 1].map(|i| self.axis_equivalency(i));
                let mut sources = inherited;
                let mut display = targets;
                for side in 0..2 {
                    if let Some(axis @ AxisRef::Secondary { .. }) = axes[side] {
                        let slot = self.secondary_axis_slot(axis).ok_or_else(|| {
                            Error::Data(format!("undeclared measurement axis {axis:?}").into())
                        })?;
                        let options =
                            payload.secondary_axes[slot]
                                .get_independent()
                                .ok_or_else(|| {
                                    Error::Data(
                                        format!("converted axis {axis:?} cannot own measurements")
                                            .into(),
                                    )
                                })?;
                        sources[side] = options.get_unit();
                        relations[side] = options.units.as_ref().and_then(|u| u.equivalency);
                        display[side] = options
                            .units
                            .as_ref()
                            .and_then(|units| units.effective.as_ref());
                    }
                }
                for (side, relation) in relations.into_iter().enumerate() {
                    if relation.is_some() || layer.source.axis_equivalency(side).is_some() {
                        layer.source.payload_mut().axes[side]
                            .units_mut()
                            .equivalency = relation;
                    }
                }
                layer.source.apply_targets(sources, display)?;
            }
        }
        Ok(())
    }

    fn finish_measured_owner(&self, copy: &mut Option<Box<Self>>) -> Result<()> {
        self.regional_measurements(copy)?;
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
        Ok(())
    }

    fn measure_owner(
        &self,
        shared: [Option<&Unit>; 2],
        mut copy: Option<Box<Self>>,
    ) -> Result<Option<Box<Self>>> {
        if self.owner_axes_active() {
            if let Some(plot) = copy.as_deref_mut() {
                self.apply_owner_axes(plot, shared)?;
            } else {
                let mut plot = Box::new(self.clone());
                self.apply_owner_axes(&mut plot, shared)?;
                copy = Some(plot);
            }
        }
        self.finish_measured_owner(&mut copy)?;
        Ok(copy)
    }

    fn conversion_units(
        &self,
        side: usize,
        inherited: Option<&Unit>,
    ) -> Result<(Option<Unit>, Option<Unit>)> {
        // A recipe, a later policy change or an inherited target can reach
        // preparation without passing through the unit setters.
        if matches!(
            self.input_ref(),
            PlotInput::PartialDependence(_) | PlotInput::Stackplot(_) | PlotInput::Dotplot(_)
        ) || self.stack_share_side() == Some(side)
        {
            self.validate_measurement_declaration(side)?;
        }
        let source = self.source_unit(side).or(inherited).cloned();
        let reference = self
            .configuration_unit(side)
            .cloned()
            .or_else(|| source.clone())
            .or(self.distribution_axis_unit(side)?);
        Ok((source, reference))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one sequential axis target conversion pass over primary inputs and paired bounds/baselines"
    )]
    pub(super) fn apply_targets(
        &mut self,
        inherited: [Option<&Unit>; 2],
        targets: [Option<&Unit>; 2],
    ) -> Result<()> {
        if let PlotInput::Stackplot(input) = self.input_ref() {
            let side = self.payload.axis_order.pair([0, 1])[1];
            input.validate_addends(self.input_unit(side).or(inherited[side]))?;
        }
        self.prepare_authored(inherited, targets)?;
        for (side, target) in targets.into_iter().enumerate() {
            let Some(target) = target else { continue };
            if self.payload.measurement_rows[side]
                .as_deref()
                .is_some_and(<[usize]>::is_empty)
            {
                continue;
            }
            let stack = matches!(
                self.input_ref(),
                PlotInput::Stackplot(_)
                    | PlotInput::Horizon { .. }
                    | PlotInput::Area { .. }
                    | PlotInput::Ribbon { .. }
                    | PlotInput::FillBetween { .. }
            );
            let shares = self.stack_share_side() == Some(side);
            let derived = self.distribution_height_side() == Some(side);
            let (source, reference) =
                self.conversion_units(side, inherited[side].filter(|_| !derived))?;
            let distribution = self.distribution_height_side().is_some()
                || matches!(
                    self.input_ref(),
                    PlotInput::Boxplot { .. }
                        | PlotInput::BoxplotSummary { .. }
                        | PlotInput::Boxenplot { .. }
                        | PlotInput::BoxenplotSummary { .. }
                        | PlotInput::Raincloud { .. }
                        | PlotInput::Violin { .. }
                        | PlotInput::ViolinCurves { .. }
                        | PlotInput::Ridgeline { .. }
                        | PlotInput::RidgelineCurves { .. }
                        | PlotInput::Dotplot(_)
                );
            let source = self.normalize_samples(side, source, distribution)?;
            // A fully typed mixed collection has no common source. Each
            // column supplies its own converter; the fallback is unused.
            let source = source.or_else(|| {
                self.measurement(side)?
                    .variable_units()
                    .map(|_| target.clone())
            });
            let logical = self.payload.axis_order.pair([0, 1])[side];
            let relation = self.axis_equivalency(side);
            let native = self
                .native_positions()
                .is_some_and(|(_, position)| position == logical);
            let payload = self.payload_mut();
            payload.retain_slot_coordinates();
            let spec = &mut payload.axes[side];
            if let Some(reference) = &reference {
                spec.capture_pending(reference);
            }
            if let Some(source) = &source {
                if native || (distribution && !derived) || (stack && !shares) {
                    spec.units_mut().source = Some(source.clone());
                }
            }
            spec.units_mut().equivalency = relation;
            spec.convert_axis(target)?;
            if let Some(source) = &source {
                // The estimator groups in the authored representation. Convert
                // only the finished anchors, independently of the response.
                if !native && !stack && !shares {
                    let input = Arc::make_mut(&mut payload.input);
                    if !payload.position.steps().is_empty()
                        || matches!(
                            input,
                            PlotInput::Waterfall { .. }
                                | PlotInput::StageFunnel { .. }
                                | PlotInput::Bar { .. }
                                | PlotInput::HorizontalBar { .. }
                                | PlotInput::Stem { .. }
                                | PlotInput::Errorbar { .. }
                                | PlotInput::Strip { .. }
                                | PlotInput::Eventplot { .. }
                                | PlotInput::Timeline { .. }
                                | PlotInput::Ohlc { .. }
                                | PlotInput::EllipseSamples { .. }
                                | PlotInput::SuppliedEllipse { .. }
                        )
                    {
                        // Position offsets and bar bases belong to the source
                        // unit even when working values have been converted.
                        spec.units_mut().source = Some(source.clone());
                    }
                    let rows = payload.measurement_rows[side].as_deref();
                    if payload.bar_labels.is_some() {
                        match input {
                            PlotInput::Bar { input: bar, .. } if logical == 1 => {
                                match &bar.source {
                                    BarSource::Estimates { values, .. }
                                    | BarSource::Intervals { values, .. } => {
                                        payload.bar_source_values = Some(values.clone());
                                    }
                                    BarSource::Spans {
                                        start: AxisValues::Numeric(s),
                                        end: AxisValues::Numeric(e),
                                        ..
                                    } => {
                                        payload.bar_source_span_start = Some(s.clone());
                                        payload.bar_source_span_end = Some(e.clone());
                                    }
                                    _ => {}
                                }
                            }
                            PlotInput::HorizontalBar { input: bar, .. } if logical == 0 => {
                                match &bar.source {
                                    BarSource::Estimates { values, .. }
                                    | BarSource::Intervals { values, .. } => {
                                        payload.bar_source_values = Some(values.clone());
                                    }
                                    BarSource::Spans {
                                        start: AxisValues::Numeric(s),
                                        end: AxisValues::Numeric(e),
                                        ..
                                    } => {
                                        payload.bar_source_span_start = Some(s.clone());
                                        payload.bar_source_span_end = Some(e.clone());
                                    }
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }
                    if matches!(input, PlotInput::Stairs { .. }) {
                        convert_stairs_measurement(
                            input,
                            payload.stairs_orientation,
                            &mut payload.bar_baseline,
                            logical,
                            source,
                            target,
                            relation,
                            rows,
                        )?;
                    } else {
                        input.convert_measurement(logical, source, target, relation, rows)?;
                    }
                    if logical == 1 {
                        if let Some(band) = &mut payload.line_band {
                            match band {
                                crate::input::SuppliedIntervals::Single(bounds) => {
                                    convert_bounds(bounds, source, target, relation, rows)?;
                                }
                                crate::input::SuppliedIntervals::Levels(bands) => {
                                    bands.convert_positions(source, target, relation, rows)?;
                                }
                            }
                        }
                    }
                    if let PlotInput::Coefficient { .. } = input {
                        if let Some(value) = &mut payload.coefficient_reference_line {
                            *value = source.converter_in(target, relation)?.convert(*value)?;
                        }
                    }
                    if let PlotInput::Rugplot { side: rug_side, .. } = input {
                        if logical == 1 - crate::plots::rugplot::value_axis_index(*rug_side) {
                            if let crate::plots::RugBaseline::Coordinate(coord) =
                                &mut payload.rug_baseline
                            {
                                *coord = source.converter_in(target, relation)?.convert(*coord)?;
                            }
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
            || matches!(&self.minor_ticks.kind, crate::coordinates::scale::MinorTickKind::Positions(v) if !v.is_empty())
                && units.minor_ticks.is_none()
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
        if let (Some(from), crate::coordinates::scale::MinorTickKind::Positions(values)) =
            (&units.minor_ticks, &mut self.minor_ticks.kind)
        {
            let convert = from.converter_in(target, units.captured.minor_ticks.or(relation))?;
            for value in &mut *values {
                *value = convert.convert(*value)?;
            }
            if convert.is_decreasing() {
                values.reverse();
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
    *value = value.convert_in(
        value.declared_source(Some(source)).unwrap_or(source),
        target,
        relation,
    )?;
    Ok(())
}

fn convert_delta(
    value: &mut NumericValues,
    source: &Unit,
    target: &Unit,
    relation: Option<Equivalency>,
    rows: Option<&[usize]>,
) -> Result<()> {
    value.restrict_measurements(rows)?;
    if relation.is_some() {
        return Err(Error::Data(
            "signed heights and relative errors require an affine unit conversion".into(),
        ));
    }
    let declared = value.declared_source(Some(source)).unwrap_or(source);
    let source_delta = declared.difference()?;
    let target_delta = target.difference()?;
    *value = value.convert_in(&source_delta, &target_delta, None)?;
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "forwarded measurement conversion parameters"
)]
fn convert_stairs_measurement(
    input: &mut PlotInput,
    orientation: crate::coordinates::Orientation,
    bar_baseline: &mut Option<crate::plots::Baseline>,
    logical: usize,
    source: &Unit,
    target: &Unit,
    relation: Option<Equivalency>,
    rows: Option<&[usize]>,
) -> Result<()> {
    let PlotInput::Stairs { edges, values, .. } = input else {
        return Ok(());
    };
    let edge_logical = usize::from(orientation == crate::coordinates::Orientation::Horizontal);
    if logical == edge_logical {
        if let AxisValues::Numeric(col) = edges {
            convert(col, source, target, relation)?;
        }
    } else {
        values.restrict_measurements(rows)?;
        convert(values, source, target, relation)?;
        if let Some(baseline) = bar_baseline {
            convert_stairs_baseline(baseline, source, target, relation, rows)?;
        }
    }
    Ok(())
}

fn convert_stairs_baseline(
    baseline: &mut crate::plots::Baseline,
    source: &Unit,
    target: &Unit,
    relation: Option<Equivalency>,
    rows: Option<&[usize]>,
) -> Result<()> {
    if let Some(crate::coordinates::AxisValue::Numeric(c)) = baseline.get_constant() {
        let converted = source.converter_in(target, relation)?.convert(*c)?;
        *baseline = crate::plots::Baseline::constant(converted);
        return Ok(());
    }
    if let Some(values) = baseline.get_values() {
        match values {
            crate::data::QuantityValues::Scalar(crate::coordinates::AxisValue::Numeric(c)) => {
                let converted = source.converter_in(target, relation)?.convert(*c)?;
                *baseline = crate::plots::Baseline::constant(converted);
            }
            crate::data::QuantityValues::Vector(AxisValues::Numeric(col)) => {
                let mut converted = col.clone();
                converted.restrict_measurements(rows)?;
                convert(&mut converted, source, target, relation)?;
                *baseline = crate::plots::Baseline::values(converted);
            }
            _ => {}
        }
    }
    Ok(())
}

fn convert_bounds(
    bounds: &mut Bounds,
    source: &Unit,
    target: &Unit,
    relation: Option<Equivalency>,
    rows: Option<&[usize]>,
) -> Result<()> {
    bounds.lower.restrict_measurements(rows)?;
    bounds.upper.restrict_measurements(rows)?;
    bounds.convert_estimate_positions(source, target, relation)
}

impl PlotInput {
    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive measurement conversion dispatch across all native plot inputs"
    )]
    fn convert_measurement(
        &mut self,
        side: usize,
        source: &Unit,
        target: &Unit,
        relation: Option<Equivalency>,
        rows: Option<&[usize]>,
    ) -> Result<()> {
        let convert = |value: &mut NumericValues, source: &Unit, target: &Unit, relation| {
            value.restrict_measurements(rows)?;
            convert(value, source, target, relation)
        };
        match self {
            Self::Scatter { x, y, .. } => {
                if let AxisValues::Numeric(value) = if side == 0 { x } else { y } {
                    convert(value, source, target, relation)?;
                }
            }
            Self::Line { x, y }
            | Self::LinePath { x, y, .. }
            | Self::Trajectory { x, y, .. }
            | Self::Errorbar { x, y, .. } => {
                // Retain authored units on both logical axes so x-sorting and explicit
                // connection templates evaluate in original scientific coordinates before
                // converting to display units.
                if let AxisValues::Numeric(value) = if side == 0 { x } else { y } {
                    value.restrict_measurements(rows)?;
                    Self::retain_samples(value, source);
                }
            }
            Self::Step { x, y } => {
                if side == 0 {
                    if let AxisValues::Numeric(value) = x {
                        value.restrict_measurements(rows)?;
                        Self::retain_samples(value, source);
                    }
                } else {
                    y.restrict_measurements(rows)?;
                    Self::retain_samples(y, source);
                }
            }
            Self::Stem {
                position,
                value,
                orientation,
            } => {
                let value_side =
                    usize::from(*orientation == crate::coordinates::Orientation::Vertical);
                if side == value_side {
                    convert(value, source, target, relation)?;
                } else if let AxisValues::Numeric(pos) = position {
                    convert(pos, source, target, relation)?;
                }
            }
            Self::Rugplot {
                values,
                side: rug_side,
            } => {
                if side == crate::plots::rugplot::value_axis_index(*rug_side) {
                    if let AxisValues::Numeric(val) = values {
                        convert(val, source, target, relation)?;
                    }
                }
            }
            Self::Strip {
                value, orientation, ..
            } => {
                let value_side =
                    usize::from(*orientation == crate::coordinates::Orientation::Vertical);
                if side == value_side {
                    convert(value, source, target, relation)?;
                }
            }
            Self::Eventplot {
                times, orientation, ..
            } => {
                // Only convert the time axis here; lane `line_offsets` and `line_lengths`
                // are kept in their raw units so `[center - len/2, center + len/2]` is
                // computed BEFORE converting endpoints to the lane axis display unit.
                if side == crate::plots::eventplot::time_axis_index(*orientation) {
                    if let AxisValues::Numeric(val) = times {
                        convert(val, source, target, relation)?;
                    }
                    // Independent source vectors keep their original unit and row domain.
                }
            }
            Self::SummaryLine { x, value, .. } => {
                if side == 0 {
                    if let AxisValues::Numeric(xv) = x {
                        Self::retain_samples(xv, source);
                    }
                } else {
                    Self::retain_samples(value, source);
                }
            }
            Self::EllipseSamples { x, y, .. } => {
                convert(if side == 0 { x } else { y }, source, target, relation)?;
            }
            Self::Regression { x, y } => {
                Self::retain_observations(if side == 0 { x } else { y }, source, target, relation)?;
            }
            Self::Qq { values } => {
                if side == 1 {
                    Self::retain_samples(values, source);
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
                    BarSource::Samples {
                        values, statistic, ..
                    } => {
                        match statistic {
                            crate::stats::Summary::Sum => {
                                Self::retain_addends(values, source, target, relation)?;
                            }
                            // The axis declares the output; the sample keeps its own unit.
                            crate::stats::Summary::Function(_) => {}
                            _ => Self::retain_samples(values, source),
                        }
                    }
                    BarSource::Estimates {
                        values,
                        bounds: None,
                    } => convert(values, source, target, relation)?,
                    BarSource::Estimates {
                        values,
                        bounds: Some(bounds),
                    }
                    | BarSource::Intervals { values, bounds } => {
                        convert(values, source, target, relation)?;
                        convert_bounds(bounds, source, target, relation, rows)?;
                    }
                    BarSource::Heights { values, error } => {
                        if let AxisValues::Numeric(values) = values {
                            convert_delta(values, source, target, relation, rows)?;
                        }
                        if let Some(crate::spec::BarErrorSpec::Bounds(bounds)) = error {
                            convert_bounds(bounds, source, target, relation, rows)?;
                        } else if let Some(crate::spec::BarErrorSpec::Offsets { minus, plus }) =
                            error
                        {
                            convert_delta(minus, source, target, relation, rows)?;
                            convert_delta(plus, source, target, relation, rows)?;
                        }
                    }
                    BarSource::Spans { start, end, error } => {
                        if let AxisValues::Numeric(start) = start {
                            convert(start, source, target, relation)?;
                        }
                        if let AxisValues::Numeric(end) = end {
                            convert(end, source, target, relation)?;
                        }
                        if let Some(crate::spec::BarErrorSpec::Bounds(bounds)) = error {
                            convert_bounds(bounds, source, target, relation, rows)?;
                        } else if let Some(crate::spec::BarErrorSpec::Offsets { minus, plus }) =
                            error
                        {
                            convert_delta(minus, source, target, relation, rows)?;
                            convert_delta(plus, source, target, relation, rows)?;
                        }
                    }
                    BarSource::Counts { weights } => {
                        if let Some(crate::stats::FitWeights::Numeric(weights)) = weights {
                            Self::retain_addends(weights, source, target, relation)?;
                        }
                    }
                }
            }
            Self::Coefficient { input, .. } => {
                convert(&mut input.values, source, target, relation)?;
                if let Some(bounds) = &mut input.bounds {
                    convert_bounds(bounds, source, target, relation, rows)?;
                }
            }
            Self::Dumbbell { left, right, .. } => {
                convert(left, source, target, relation)?;
                convert(right, source, target, relation)?;
            }
            Self::PointInterval {
                estimate, bounds, ..
            } => {
                convert(estimate, source, target, relation)?;
                match bounds {
                    crate::input::SuppliedIntervals::Single(bounds) => {
                        convert_bounds(bounds, source, target, relation, rows)?;
                    }
                    crate::input::SuppliedIntervals::Levels(bands) => {
                        bands.convert_positions(source, target, relation, rows)?;
                    }
                }
            }
            Self::Interaction {
                estimate, bounds, ..
            } => {
                convert(estimate, source, target, relation)?;
                convert_bounds(bounds, source, target, relation, rows)?;
            }
            Self::Forest {
                estimate,
                bounds,
                reference,
                ..
            } => {
                convert(estimate, source, target, relation)?;
                convert_bounds(bounds, source, target, relation, rows)?;
                *reference = source.converter_in(target, relation)?.convert(*reference)?;
            }
            Self::Waterfall { input } => {
                // The base and ordered cumulative pass stay in their original
                // space. Only normalize independently declared contributions and baselines.
                let difference = source.difference()?;
                match input {
                    crate::input::WaterfallInput::Deltas { deltas, .. } => {
                        convert(deltas, &difference, &difference, None)?;
                    }
                    crate::input::WaterfallInput::Stages { value, base, .. } => {
                        convert(value, &difference, &difference, None)?;
                        if let crate::input::WaterfallBase::Column(baseline) = base {
                            convert(baseline, source, source, None)?;
                        }
                    }
                }
            }
            // The prepared producer maps its finished fields.
            Self::PartialDependence(_)
            | Self::StageFunnel { .. }
            | Self::Timeline { .. }
            | Self::Ohlc { .. }
            | Self::Stackplot(_)
            | Self::Horizon { .. }
            | Self::Area { .. }
            | Self::Ribbon { .. }
            | Self::FillBetween { .. }
            | Self::Drawing
            | Self::Indicator(_)
            | Self::LineFunction(_)
            | Self::LinePathFunction(_)
            | Self::Stairs { .. }
            | Self::Marginal { .. }
            | Self::Histogram { .. }
            | Self::Dotplot(_)
            | Self::Raincloud { .. }
            | Self::Density { .. }
            | Self::DensityCurve { .. }
            | Self::Ecdf { .. }
            | Self::Boxplot { .. }
            | Self::BoxplotSummary { .. }
            | Self::Boxenplot { .. }
            | Self::BoxenplotSummary { .. }
            | Self::Violin { .. }
            | Self::ViolinCurves { .. }
            | Self::Ridgeline { .. }
            | Self::SuppliedEllipse { .. }
            | Self::RidgelineCurves { .. }
            | Self::Euler { .. }
            | Self::Upset { .. } => {}
            Self::Waffle(_)
            | Self::Matrix { .. }
            | Self::Table(_)
            | Self::Heatmap { .. }
            | Self::CalendarHeatmap { .. } => {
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
