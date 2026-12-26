//! Units belong to numeric mapping inputs. A CSS radius, paint, stroke width,
//! or materialized opacity coefficient is never a measurement.
use super::{
    description::{LineWidthDeclaration, PointSizeDeclaration},
    AddedLayerContent, Plot, PlotDescription, PlotInput,
};
use crate::{
    elements::{AuthoredLayer, LayerSlot},
    layout::PanelPath,
    scales::{
        AlphaTarget, ColorChannel, ColorSource, PhysicalDomain, ScaleChannel as Channel, ScaleRef,
    },
    spec::PlotKind,
    units::{Equivalency, IntoUnit, IntoUnitTarget, Unit, UnitTarget},
    Error, NumericValues, Result,
};
use std::sync::Arc;
mod facets;
mod groups;
pub(crate) use groups::ScalePlan;

#[derive(Clone)]
pub(crate) struct ScaleTarget {
    pub(crate) policy: UnitTarget,
    pub(crate) relation: Option<Equivalency>,
}

const ALPHAS: [(Channel, AlphaTarget); 3] = [
    (Channel::PointAlpha, AlphaTarget::Point),
    (Channel::LineAlpha, AlphaTarget::Line),
    (Channel::FillAlpha, AlphaTarget::Fill),
];

pub(in crate::builder) type FacetRowSlots = [(crate::layout::FacetCell, Arc<[usize]>)];

#[derive(Clone, Copy)]
enum TrainingSlots<'a> {
    Resolve,
    All,
    Selected(&'a [usize]),
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Set the representation used to train and label a numeric scale.
    /// A bare domain set before a change from mm to cm keeps its mm values;
    /// a domain supplied afterwards is interpreted in cm. Use a `ScaleRef`
    /// to address a specific layer or color component.
    pub fn scale_target_unit(
        mut self,
        scale: impl Into<ScaleRef>,
        target: impl IntoUnitTarget,
    ) -> Result<Self> {
        let key = self.description.independent_scale(&scale.into())?;
        self.description
            .edit_scale_target(&key, Some(target.into_unit_target()?))?;
        Ok(self)
    }

    /// Display this measurement through an explicit physical relation.
    pub fn scale_target_unit_with(
        mut self,
        scale: impl Into<ScaleRef>,
        target: impl IntoUnit,
        relation: Equivalency,
    ) -> Result<Self> {
        let key = self.description.independent_scale(&scale.into())?;
        self.description.edit_scale_relation(
            &key,
            Some(UnitTarget::fixed(target)?),
            Some(relation),
        )?;
        Ok(self)
    }

    /// Relation explicitly selected for this scale.
    pub fn get_scale_equivalency(&self, scale: impl Into<ScaleRef>) -> Result<Option<Equivalency>> {
        let (key, _) = self.description.scale_input(&scale.into())?;
        Ok(self.description.scale_relation(&key))
    }

    /// Remove a display policy, retaining the source and captured physical settings.
    pub fn clear_scale_target_unit(mut self, scale: impl Into<ScaleRef>) -> Result<Self> {
        let key = self.description.independent_scale(&scale.into())?;
        self.description.edit_scale_target(&key, None)?;
        Ok(self)
    }

    /// Source measurement of the actual numeric scale, without training it.
    pub fn get_scale_unit(&self, scale: impl Into<ScaleRef>) -> Result<Option<&Unit>> {
        self.description.scale_measurement(&scale.into())
    }

    /// Authored display policy. Automatic selection remains unresolved here.
    pub fn get_scale_target_unit(&self, scale: impl Into<ScaleRef>) -> Result<Option<&UnitTarget>> {
        let (key, _) = self.description.scale_input(&scale.into())?;
        Ok(self.description.scale_policy(&key))
    }

    /// Exact domain and its captured reference. Automatic domains have no
    /// configured endpoints. `get_scale` reports the corresponding trained values.
    pub fn get_scale_physical_domain(
        &self,
        scale: impl Into<ScaleRef>,
    ) -> Result<Option<PhysicalDomain<'_>>> {
        let plot = &self.description;
        let (key, _) = plot.scale_input(&scale.into())?;
        Ok(plot.physical_domain(&key))
    }

    /// Resolve the display measurement against the numeric training data.
    pub fn get_effective_scale_unit(&self, scale: impl Into<ScaleRef>) -> Result<Option<Unit>> {
        let (key, values) = self.description.scale_input(&scale.into())?;
        for (_, member, unit) in self.description.shared_scale_targets()? {
            if member == key {
                return Ok(Some(unit));
            }
        }
        self.description.effective_unit_for(&key, values)
    }
}

impl PlotDescription {
    pub(super) fn layer_content(&self, slot: LayerSlot) -> Option<&AddedLayerContent> {
        let LayerSlot::Added(id) = slot else {
            return None;
        };
        self.payload
            .added_layers
            .iter()
            .find(|e| e.slot == id)
            .map(|e| &e.content)
    }

    fn numeric_color(&self, slot: LayerSlot) -> Option<&ColorChannel> {
        match self.layer_content(slot) {
            Some(AddedLayerContent::Scientific(s)) => s.source.primary_color_spec(),
            Some(AddedLayerContent::Authored(a)) => a.point_color.as_ref(),
            None if slot == LayerSlot::Primary && self.primary_present_spec() => {
                self.primary_color_spec()
            }
            None => None,
        }
    }

    pub(crate) fn physical_domain(&self, key: &ScaleRef) -> Option<PhysicalDomain<'_>> {
        if let Some(i) = key.component_index() {
            let ColorChannel::Components { scale, .. } = self.numeric_color(key.slot())? else {
                return None;
            };
            return Some((
                scale.get_component_domain(i)?.as_pair(),
                scale.reference_unit(i),
            ));
        }
        if let Some(layer) = self.layer_content(key.slot()) {
            return match layer {
                AddedLayerContent::Scientific(s) => s.source.physical_domain(&primary(key)),
                AddedLayerContent::Authored(l) => match key.channel() {
                    Channel::PointColor => {
                        let scale = l
                            .continuous_color_scale
                            .as_ref()
                            .or_else(|| self.continuous_color_scale_spec())?;
                        Some((scale.get_domain()?.as_pair(), scale.get_reference_unit()))
                    }
                    Channel::PointSize => {
                        let scale = &l.point_size.as_ref()?.1;
                        Some((scale.get_domain()?, scale.get_domain_unit()))
                    }
                    Channel::LineWidth => {
                        let scale = &l.line_width.as_ref()?.1;
                        Some((scale.get_domain()?, scale.get_domain_unit()))
                    }
                    _ => None,
                },
            };
        }
        match key.channel() {
            Channel::PointColor | Channel::FillColor | Channel::LineColor => {
                self.continuous_color_scale_spec().and_then(|s| {
                    s.get_domain()
                        .map(|d| (d.as_pair(), s.get_reference_unit()))
                })
            }
            Channel::PointSize => self
                .point_size_spec()
                .and_then(|(_, s)| s.get_domain().map(|d| (d, s.get_domain_unit()))),
            Channel::LineWidth => self
                .line_width_spec()
                .and_then(|(_, s)| s.get_domain().map(|d| (d, s.get_domain_unit()))),
            channel => ALPHAS
                .iter()
                .find(|(ch, _)| *ch == channel)
                .and_then(|(_, target)| self.payload.alpha.get(*target).mapped_values())
                .and_then(|a| {
                    a.get_mapping()
                        .continuous_domain()
                        .ok()
                        .map(|domain| (domain, a.get_reference_unit()))
                }),
        }
    }

    // A domain authored in a former display unit may need its own
    // conversion back to the source. It never authorizes a data conversion.
    fn domain_relation(&self, key: &ScaleRef) -> Option<Equivalency> {
        match self.layer_content(key.slot()) {
            Some(AddedLayerContent::Scientific(layer)) => {
                return layer.source.domain_relation(&primary(key))
            }
            Some(AddedLayerContent::Authored(layer)) => {
                return match key.channel() {
                    Channel::PointColor => {
                        layer
                            .continuous_color_scale
                            .as_ref()
                            .or_else(|| self.continuous_color_scale_spec())?
                            .reference_relation
                    }
                    Channel::PointSize => layer.point_size.as_ref()?.1.domain_relation,
                    Channel::LineWidth => layer.line_width.as_ref()?.1.domain_relation,
                    _ => None,
                }
            }
            None => {}
        }
        match key.channel() {
            Channel::PointColor | Channel::FillColor | Channel::LineColor => {
                self.continuous_color_scale_spec()?.reference_relation
            }
            Channel::PointSize => self.point_size_spec()?.1.domain_relation,
            Channel::LineWidth => self.line_width_spec()?.1.domain_relation,
            _ => None,
        }
    }

    fn effective_unit_for(&self, key: &ScaleRef, values: &NumericValues) -> Result<Option<Unit>> {
        self.effective_unit_for_with(key, values, TrainingSlots::Resolve)
    }

    fn effective_unit_for_with(
        &self,
        key: &ScaleRef,
        values: &NumericValues,
        preselected: TrainingSlots<'_>,
    ) -> Result<Option<Unit>> {
        let policy = self.inherited_scale_policy(key);

        let Some(source) = self.scale_column_unit(key, values) else {
            if policy.is_some() {
                return Err(Error::Data(
                    format!("{} has no source unit", values.name()).into(),
                ));
            }
            return Ok(None);
        };
        let Some(policy) = policy else {
            return Ok(Some(source.clone()));
        };
        if let Some(target) = policy.fixed_unit() {
            source.converter_in(target, self.inherited_relation(key))?;
            return Ok(Some(target.clone()));
        }
        policy
            .resolve(
                source,
                self.training_bounds(key, values, policy, preselected)?
                    .unwrap_or((0., 0.)),
            )
            .map(Some)
    }

    // Test observation membership in the position column's own reference.
    // This never retargets the position axis or feeds a visual size into the
    // automatic unit policy.
    fn visible_columns(
        &self,
        key: &ScaleRef,
        len: usize,
    ) -> Result<Vec<(&NumericValues, f64, f64)>> {
        let mut columns = Vec::new();
        for side in 0..2 {
            let axis = &self.payload.axes[side];
            let Some(window) = axis.window else { continue };
            let positions = match self.layer_content(key.slot()) {
                Some(AddedLayerContent::Scientific(layer)) => layer.source.measurement(side),
                Some(AddedLayerContent::Authored(layer)) => {
                    [layer.x.as_ref(), layer.y.as_ref()][side].and_then(|v| v.as_numeric())
                }
                None => self.measurement(side),
            };
            let Some(positions) = positions.filter(|c| c.len() == len) else {
                continue;
            };
            let mut limits = [window.lower, window.upper];
            if let Some(unit) = positions.get_unit().or_else(|| self.source_unit(side)) {
                for (i, value) in limits.iter_mut().enumerate() {
                    if let Some(from) = axis
                        .units
                        .as_deref()
                        .and_then(|u| u.window[i].as_ref())
                        .or_else(|| self.configuration_unit(side))
                    {
                        *value = from.converter_to(unit)?.convert(*value)?;
                    }
                }
            }
            columns.push((positions, limits[0], limits[1]));
        }
        Ok(columns)
    }

    fn training_bounds(
        &self,
        key: &ScaleRef,
        values: &NumericValues,
        policy: &UnitTarget,
        preselected: TrainingSlots<'_>,
    ) -> Result<Option<(f64, f64)>> {
        let source = self.scale_column_unit(key, values).expect("measured scale");
        if policy.target_domain() == Some(crate::units::UnitTargetDomain::Visible) {
            if let Some((domain, unit)) = self.physical_domain(key) {
                return converted_domain(
                    domain,
                    unit.unwrap_or(source),
                    source,
                    self.domain_relation(key)
                        .or_else(|| self.inherited_relation(key)),
                )
                .map(Some);
            }
        }
        let visible = if policy.target_domain() == Some(crate::units::UnitTargetDomain::Visible) {
            self.visible_columns(key, values.len())?
        } else {
            Vec::new()
        };
        let components = key
            .component_index()
            .and_then(|_| self.numeric_color(key.slot()));
        let owned;
        let selected: Option<&[usize]> = match preselected {
            TrainingSlots::Resolve => {
                owned = self.facet_scale_slots(key, values.len())?;
                owned.as_deref()
            }
            TrainingSlots::All => None,
            TrainingSlots::Selected(slots) => Some(slots),
        };
        let mut domain = (f64::INFINITY, f64::NEG_INFINITY);
        let observe = |i: usize, v: Option<f64>, domain: &mut (f64, f64)| -> Result<()> {
            crate::operation::check()?;
            let Some(v) = v.filter(|v| v.is_finite()) else {
                return Ok(());
            };
            if !visible.iter().all(|(column, lo, hi)| {
                column
                    .get(i)
                    .flatten()
                    .is_some_and(|v| v >= *lo && v <= *hi)
            }) {
                return Ok(());
            }
            if let Some(ColorChannel::Components { values, .. }) = components {
                if !values
                    .iter()
                    .all(|c| c.get(i).flatten().is_some_and(f64::is_finite))
                {
                    return Ok(());
                }
            }
            domain.0 = domain.0.min(v);
            domain.1 = domain.1.max(v);
            Ok(())
        };
        if self.calendar_fill(key) {
            let days = crate::plots::calendar_heatmap::color_samples(self, selected)?;
            for (i, value) in days.iter().enumerate() {
                observe(i, value, &mut domain)?;
            }
        } else if let Some(slots) = selected {
            for &i in slots {
                let value = values.get(i).flatten();
                observe(i, value, &mut domain)?;
            }
        } else {
            for (i, value) in values.iter().enumerate() {
                observe(i, value, &mut domain)?;
            }
        }
        Ok((domain.0 <= domain.1).then_some(domain))
    }

    pub(crate) fn scalar_color(&self) -> Option<&NumericValues> {
        match self.primary_color_spec() {
            Some(ColorChannel::Numeric { values, .. }) => Some(values),
            _ => self.input_ref().continuous_color(),
        }
    }

    fn calendar_fill(&self, key: &ScaleRef) -> bool {
        self.kind() == PlotKind::CalendarHeatmap
            && key.slot() == LayerSlot::Primary
            && key.channel() == Channel::FillColor
    }

    // A count is independent of the measured column whose presence it counts.
    fn scale_column_unit<'a>(
        &'a self,
        key: &ScaleRef,
        values: &'a NumericValues,
    ) -> Option<&'a Unit> {
        if self.calendar_fill(key) {
            if self.calendar_aggregate_spec() == Some(crate::spec::CalendarAggregate::Count) {
                return None;
            }
            if let Some(map) = &self.payload.calendar_color_map {
                return Some(map.target());
            }
        }
        values.get_unit()
    }

    pub(crate) fn scale_measurement(&self, reference: &ScaleRef) -> Result<Option<&Unit>> {
        let (key, values) = self.scale_input(reference)?;
        Ok(self.scale_column_unit(&key, values))
    }

    // Declaration-only lookup. In particular, never evaluate a user normalization
    // or inspect the domain of a different channel while editing a target.
    pub(crate) fn scale_input(&self, reference: &ScaleRef) -> Result<(ScaleRef, &NumericValues)> {
        let key = self.normalize_color_scale_ref(reference);
        let channel = key.channel();
        self.check_panel(reference.panel().steps())?;
        if !matches!(
            reference.panel().steps(),
            [] | [crate::layout::PanelStep::Facet(_)]
        ) {
            return Err(Error::Data(
                "a scale target requires the owning layer's plot panel".into(),
            ));
        }
        let values = if let Some(i) = key.component_index() {
            match (channel, self.numeric_color(key.slot())) {
                (Channel::PointColor, Some(ColorChannel::Components { values, .. })) => {
                    values.get(i)
                }
                _ => None,
            }
        } else if let Some(layer) = self.layer_content(key.slot()) {
            match layer {
                AddedLayerContent::Scientific(s) => Some(s.source.scale_input(&primary(&key))?.1),
                AddedLayerContent::Authored(l) => match channel {
                    Channel::PointColor => match &l.point_color {
                        Some(ColorChannel::Numeric { values, .. }) => Some(values),
                        _ => None,
                    },
                    Channel::PointSize => l.point_size.as_ref().map(|s| &s.0),
                    Channel::LineWidth => l.line_width.as_ref().map(|s| &s.0),
                    _ => None,
                },
            }
        } else if key.slot() == LayerSlot::Primary && self.primary_present_spec() {
            match channel {
                Channel::PointSize => self.point_size_spec().map(|(v, _)| v),
                Channel::LineWidth => self.line_width_spec().map(|(v, _)| v),
                c if c == self.primary_color_channel() => self.scalar_color(),
                c => ALPHAS
                    .iter()
                    .find(|(ch, _)| *ch == c)
                    .and_then(|(_, target)| self.payload.alpha.get(*target).mapped_values())
                    .filter(|values| values.has_numeric_guide())
                    .and_then(crate::scales::AlphaValues::get_numeric_source),
            }
        } else {
            None
        };
        let values = values.ok_or_else(|| Error::Data(format!(
            "no numeric scale for {reference:?}; a fixed, literal, categorical or direct coefficient has no measurement target"
        ).into()))?;
        Ok((key, values))
    }

    pub(crate) fn scale_policy(&self, key: &ScaleRef) -> Option<&UnitTarget> {
        Some(&self.scale_setting(key)?.policy)
    }

    pub(crate) fn scale_relation(&self, key: &ScaleRef) -> Option<Equivalency> {
        self.scale_setting(key)?.relation
    }

    fn inherited_relation(&self, key: &ScaleRef) -> Option<Equivalency> {
        self.scale_setting(key)
            .or_else(|| self.scale_setting(&key.relocated(PanelPath::root(), key.slot())))?
            .relation
    }

    fn scale_setting(&self, key: &ScaleRef) -> Option<&ScaleTarget> {
        if key.panel().steps().is_empty() {
            if let Some(AddedLayerContent::Scientific(s)) = self.layer_content(key.slot()) {
                return s.source.scale_setting(&primary(key));
            }
        }
        self.payload
            .scale_targets
            .iter()
            .find(|(r, _)| r == key)
            .map(|(_, p)| p)
    }

    pub(crate) fn edit_scale_target(
        &mut self,
        reference: &ScaleRef,
        target: Option<UnitTarget>,
    ) -> Result<()> {
        self.edit_scale_relation(reference, target, None)
    }

    pub(crate) fn install_scale_unit(&mut self, key: &ScaleRef, unit: Unit) -> Result<()> {
        self.edit_scale_relation(
            key,
            Some(UnitTarget::Fixed(unit)),
            self.inherited_relation(key),
        )
    }

    pub(crate) fn edit_scale_relation(
        &mut self,
        reference: &ScaleRef,
        target: Option<UnitTarget>,
        relation: Option<Equivalency>,
    ) -> Result<()> {
        let (key, values) = self.scale_input(reference)?;
        if relation.is_some() && target.as_ref().and_then(UnitTarget::fixed_unit).is_none() {
            return Err(Error::Data(
                "scale equivalency requires a fixed unit".into(),
            ));
        }
        if let Some(policy) = &target {
            self.facet_scale_slots(&key, values.len())?;
            let source = self.scale_column_unit(&key, values).ok_or_else(|| {
                Error::Data(
                    format!(
                        "{} ({}) has no source unit",
                        key.channel().as_str(),
                        values.name()
                    )
                    .into(),
                )
            })?;
            if let Some(fixed) = policy.fixed_unit() {
                match relation {
                    Some(eq) => source.converter_to_with(fixed, eq),
                    None => source.converter_to(fixed),
                }
                .map_err(|e| e.with_prefix(key.channel().as_str()))?;
            }
        }
        if let (LayerSlot::Added(id), []) = (key.slot(), key.panel().steps()) {
            if let Some(AddedLayerContent::Scientific(s)) = self
                .payload_mut()
                .added_layers
                .iter_mut()
                .find(|e| e.slot == id)
                .map(|e| &mut e.content)
            {
                return s
                    .source
                    .edit_scale_relation(&primary(&key), target, relation);
            }
        }
        let targets = &mut self.payload_mut().scale_targets;
        targets.retain(|(r, _)| *r != key);
        if let Some(target) = target {
            targets.push((
                key,
                ScaleTarget {
                    policy: target,
                    relation,
                },
            ));
        }
        Ok(())
    }

    fn scale_reference(
        &self,
        channel: Channel,
        values: &NumericValues,
    ) -> Option<(Unit, Option<Equivalency>)> {
        let key = channel.into();
        let reference = self
            .scale_policy(&key)
            .and_then(UnitTarget::fixed_unit)
            .or_else(|| self.scale_column_unit(&key, values))
            .cloned()?;
        let relation = self.scale_relation(&key);
        Some((reference, relation))
    }

    pub(super) fn capture_color_reference(&mut self) {
        if let Some((reference, relation)) = self
            .scalar_color()
            .and_then(|v| self.scale_reference(self.primary_color_channel(), v))
        {
            if let Some(scale) = &mut self.payload_mut().continuous_color_scale {
                scale.capture_reference(reference.clone());
                if scale
                    .get_reference_unit()
                    .is_some_and(|u| u.is_compatible(&reference))
                {
                    scale.reference_relation = scale.reference_relation.or(relation);
                }
            }
        }
    }

    pub(super) fn point_size_scale_reference(&self) -> Option<(Unit, Option<Equivalency>)> {
        self.point_size_spec()
            .and_then(|(v, _)| self.scale_reference(Channel::PointSize, v))
    }

    pub(super) fn capture_size_reference(&mut self) {
        if let Some((reference, relation)) = self.point_size_scale_reference() {
            let payload = self.payload_mut();
            if let Some(PointSizeDeclaration::Mapped(_, scale)) = &mut payload.point_size {
                if scale.get_domain().is_some()
                    && scale
                        .domain_unit
                        .get_or_insert_with(|| reference.clone())
                        .is_compatible(&reference)
                {
                    scale.domain_relation = scale.domain_relation.or(relation);
                }
            }
            if let Some(legend) = &mut payload.point_size_legend_values {
                if legend
                    .unit
                    .get_or_insert_with(|| reference.clone())
                    .is_compatible(&reference)
                {
                    legend.relation = legend.relation.or(relation);
                }
            }
        }
    }

    pub(super) fn capture_width_reference(&mut self) {
        if let Some((reference, relation)) = self
            .line_width_spec()
            .and_then(|(v, _)| self.scale_reference(Channel::LineWidth, v))
        {
            if let Some(LineWidthDeclaration::Mapped(_, scale)) = &mut self.payload_mut().line_width
            {
                if scale.get_domain().is_some()
                    && scale
                        .domain_unit
                        .get_or_insert_with(|| reference.clone())
                        .is_compatible(&reference)
                {
                    scale.domain_relation = scale.domain_relation.or(relation);
                }
            }
        }
    }

    fn shared_scale_targets(&self) -> Result<Vec<(usize, ScaleRef, Unit)>> {
        if self.scale_groups_spec().is_empty() {
            return Ok(Vec::new());
        }
        let mut plan = ScalePlan::default();
        plan.plot(0, self)?;
        plan.targets()
    }

    /// Detach only when a representation or physical setting needs conversion.
    pub(crate) fn measured_scale_copy(&self) -> Result<Option<Box<Self>>> {
        self.measured_scales(None)
    }

    pub(crate) fn measured_scale_copy_with_primary(
        &self,
        primary_rows: Option<&FacetRowSlots>,
    ) -> Result<Option<Box<Self>>> {
        self.measured_scales(primary_rows)
    }

    fn measured_scales(&self, primary_rows: Option<&FacetRowSlots>) -> Result<Option<Box<Self>>> {
        let targets = self.shared_scale_targets()?;
        let mut staged;
        let source = if targets.is_empty() {
            self
        } else {
            staged = Box::new(self.clone());
            for (_, key, unit) in targets {
                staged.install_scale_unit(&key, unit)?;
            }
            &staged
        };
        let mut copy = source.prepare_scales()?;
        source.prepare_facet_scales(&mut copy, primary_rows)?;
        if let Some(plot) = copy.as_deref_mut() {
            crate::scales::resolve::refresh_prepared_groups(plot)?;
        }
        Ok(copy)
    }

    fn prepare_scales(&self) -> Result<Option<Box<Self>>> {
        let mut copy = None;
        for (idx, entry) in self.payload.added_layers.iter().enumerate() {
            if let AddedLayerContent::Scientific(child) = &entry.content {
                if let Some(source) = child.source.measured_scale_copy()? {
                    let plot = copy.get_or_insert_with(|| Box::new(self.clone()));
                    let AddedLayerContent::Scientific(s) =
                        &mut plot.payload_mut().added_layers[idx].content
                    else {
                        unreachable!()
                    };
                    s.source = *source;
                }
            }
        }
        let mut prepare = |key: &ScaleRef| -> Result<()> {
            let (_, values) = self.scale_input(key)?;
            let unit = self
                .effective_unit_for(key, values)?
                .ok_or_else(|| Error::Data(format!("{key:?} requires a source unit").into()))?;
            let plot = copy.get_or_insert_with(|| Box::new(self.clone()));
            plot.convert_scale(key, &unit)
                .map_err(|e| e.with_prefix(key.channel().as_str()))
        };
        // Authored overlays can inherit the host's color definition. Prepare
        // them from its original reference before converting the host itself.
        for (key, _) in &self.payload.scale_targets {
            if key.slot() != LayerSlot::Primary && key.panel().steps().is_empty() {
                prepare(key)?;
            }
        }
        let mut prepared_primary_size = false;
        self.visit_references(|key, reference| {
            if self.scale_policy(&key).is_none()
                && self
                    .scale_measurement(&key)?
                    .is_none_or(|u| !u.same_representation(reference))
            {
                if key == ScaleRef::from(Channel::PointSize) {
                    if prepared_primary_size {
                        return Ok(());
                    }
                    prepared_primary_size = true;
                }
                prepare(&key)?;
            }
            Ok(())
        })?;
        for (key, _) in &self.payload.scale_targets {
            if key.slot() == LayerSlot::Primary && key.panel().steps().is_empty() {
                prepare(key)?;
            }
        }
        for (channel, target) in ALPHAS {
            let key = ScaleRef::from(channel);
            if let Some(alpha) = self.payload.alpha.get(target).mapped_values() {
                if self.scale_policy(&key).is_none()
                    && alpha
                        .get_reference_unit()
                        .zip(alpha.get_numeric_source().and_then(NumericValues::get_unit))
                        .is_some_and(|(a, b)| !a.same_representation(b))
                {
                    prepare(&key)?;
                }
            }
        }
        Ok(copy)
    }

    fn visit_references(&self, mut visit: impl FnMut(ScaleRef, &Unit) -> Result<()>) -> Result<()> {
        let mut layer = |slot,
                         color: Option<&ColorChannel>,
                         continuous: Option<&crate::scales::ContinuousColorScale>,
                         size: Option<&crate::scales::SizeScale>,
                         width: Option<&crate::scales::WidthScale>|
         -> Result<()> {
            let color_key = ScaleRef::at(
                PanelPath::root(),
                slot,
                if slot == LayerSlot::Primary {
                    self.primary_color_channel()
                } else {
                    Channel::PointColor
                },
            );
            if let Some(ColorChannel::Components { scale, .. }) = color {
                for i in 0..scale.arity() {
                    if let Some(reference) = scale.reference_unit(i) {
                        visit(color_key.clone().component(i), reference)?;
                    }
                }
            } else if let Some(reference) = continuous.and_then(|s| s.get_reference_unit()) {
                visit(color_key, reference)?;
            }
            for (channel, unit) in [
                (Channel::PointSize, size.and_then(|s| s.get_domain_unit())),
                (Channel::LineWidth, width.and_then(|s| s.get_domain_unit())),
            ] {
                if let Some(unit) = unit {
                    visit(ScaleRef::at(PanelPath::root(), slot, channel), unit)?;
                }
            }
            Ok(())
        };
        for entry in &self.payload.added_layers {
            if let AddedLayerContent::Authored(l) = &entry.content {
                let inherited = if matches!(l.point_color, Some(ColorChannel::Numeric { .. })) {
                    self.continuous_color_scale_spec()
                } else {
                    None
                };
                layer(
                    LayerSlot::Added(entry.slot),
                    l.point_color.as_ref(),
                    l.continuous_color_scale.as_ref().or(inherited),
                    l.point_size.as_ref().map(|s| &s.1),
                    l.line_width.as_ref().map(|s| &s.1),
                )?;
            }
        }
        if self.primary_present_spec() {
            layer(
                LayerSlot::Primary,
                self.primary_color_spec(),
                self.continuous_color_scale_spec(),
                self.point_size_spec().map(|(_, s)| s),
                self.line_width_spec().map(|(_, s)| s),
            )?;
            if self.point_size_spec().is_some() {
                if let Some(unit) = self
                    .point_size_legend_values_entry()
                    .and_then(|entry| entry.unit.as_ref())
                {
                    visit(
                        ScaleRef::at(PanelPath::root(), LayerSlot::Primary, Channel::PointSize),
                        unit,
                    )?;
                }
            }
        }
        Ok(())
    }

    fn convert_calendar_fill(&mut self, key: &ScaleRef, unit: &Unit) -> Result<()> {
        let relation = self.inherited_relation(key);
        let source = self
            .scale_measurement(key)?
            .cloned()
            .ok_or_else(|| Error::Data("calendar fill has no measurement unit".into()))?;
        // Always apply the mapping to the original daily statistic. A scale group
        // may have already converted the presentation of this measured copy.
        let original = self
            .scale_input(key)?
            .1
            .get_unit()
            .ok_or_else(|| Error::Data("calendar fill has no source unit".into()))?;
        let map = original.converter_in(unit, relation)?;
        let payload = self.payload_mut();
        if let Some(scale) = &mut payload.continuous_color_scale {
            scale.convert_physical(&source, unit, relation)?;
        }
        payload.calendar_color_map = Some(map);
        Ok(())
    }

    fn convert_scale(&mut self, key: &ScaleRef, unit: &Unit) -> Result<()> {
        if self.calendar_fill(key) {
            return self.convert_calendar_fill(key, unit);
        }
        let relation = self.inherited_relation(key);
        let inherited =
            if matches!(key.slot(), LayerSlot::Added(_)) && key.channel() == Channel::PointColor {
                self.continuous_color_scale_spec().cloned()
            } else {
                None
            };
        let payload = self.payload_mut();
        if let LayerSlot::Added(id) = key.slot() {
            let entry = payload
                .added_layers
                .iter_mut()
                .find(|e| e.slot == id)
                .expect("validated layer");
            let AddedLayerContent::Authored(layer) = &mut entry.content else {
                unreachable!("scientific layer prepares its own scales")
            };
            if key.channel() == Channel::PointColor && layer.continuous_color_scale.is_none() {
                layer.continuous_color_scale = inherited;
            }
            return convert_authored(layer, key, unit, relation);
        }
        if let Some(i) = key.component_index() {
            return convert_component(
                payload.point_color.as_mut().expect("validated color"),
                i,
                unit,
                relation,
            );
        }
        match key.channel() {
            Channel::PointColor | Channel::FillColor | Channel::LineColor => {
                let values = if let Some(ColorChannel::Numeric {
                    values,
                    unit: label,
                }) = payload.point_color.as_mut().or_else(|| {
                    payload
                        .path_color
                        .as_mut()
                        .map(crate::scales::PathColor::channel_mut)
                }) {
                    *label = Some(unit.clone());
                    values
                } else {
                    match Arc::make_mut(&mut payload.input) {
                        PlotInput::Heatmap { fill, .. } => fill,
                        PlotInput::Beeswarm {
                            color: Some(ColorSource::Numeric(v)),
                            ..
                        } => v,
                        _ => unreachable!("validated numeric color"),
                    }
                };
                if let Some(scale) = &mut payload.continuous_color_scale {
                    scale.convert_physical(
                        values.get_unit().expect("measured color"),
                        unit,
                        relation,
                    )?;
                }
                *values = convert_column(values, unit, relation)?;
            }
            Channel::PointSize => {
                let Some(PointSizeDeclaration::Mapped(values, scale)) = &mut payload.point_size
                else {
                    unreachable!("validated point size")
                };
                if let Some(legend) = &mut payload.point_size_legend_values {
                    convert_size_legend(legend, values.get_unit(), unit, relation)?;
                }
                convert_size(values, scale, unit, relation)?;
            }
            Channel::LineWidth => {
                let Some(LineWidthDeclaration::Mapped(values, scale)) = &mut payload.line_width
                else {
                    unreachable!("validated line width")
                };
                convert_width(values, scale, unit, relation)?;
            }
            channel => {
                let (_, target) = ALPHAS
                    .into_iter()
                    .find(|(ch, _)| *ch == channel)
                    .expect("validated numeric alpha");
                let mut encoding = payload.alpha.get(target).clone();
                encoding.convert_measurement(unit, relation)?;
                payload.alpha.set(target, encoding);
            }
        }
        Ok(())
    }
}

fn primary(key: &ScaleRef) -> ScaleRef {
    key.relocated(PanelPath::root(), LayerSlot::Primary)
}

fn convert_column(
    values: &NumericValues,
    unit: &Unit,
    relation: Option<Equivalency>,
) -> Result<NumericValues> {
    values.convert_in(
        values.get_unit().expect("validated measurement"),
        unit,
        relation,
    )
}

fn convert_component(
    color: &mut ColorChannel,
    index: usize,
    unit: &Unit,
    relation: Option<Equivalency>,
) -> Result<()> {
    let ColorChannel::Components {
        values,
        units,
        scale,
    } = color
    else {
        unreachable!("validated component")
    };
    let col = &mut values[index];
    scale.convert_measurement(
        index,
        col.get_unit().expect("measured component"),
        unit,
        relation,
    )?;
    *col = convert_column(col, unit, relation)?;
    units[index] = Some(unit.clone());
    Ok(())
}

fn convert_authored(
    layer: &mut AuthoredLayer,
    key: &ScaleRef,
    unit: &Unit,
    relation: Option<Equivalency>,
) -> Result<()> {
    match key.channel() {
        Channel::PointColor => {
            let color = layer.point_color.as_mut().expect("validated color");
            if let Some(index) = key.component_index() {
                return convert_component(color, index, unit, relation);
            }
            let ColorChannel::Numeric {
                values,
                unit: label,
            } = color
            else {
                unreachable!()
            };
            if let Some(scale) = &mut layer.continuous_color_scale {
                scale.convert_physical(
                    values.get_unit().expect("measured color"),
                    unit,
                    relation,
                )?;
            }
            *values = convert_column(values, unit, relation)?;
            *label = Some(unit.clone());
            Ok(())
        }
        Channel::PointSize => {
            let (values, scale) = layer.point_size.as_mut().expect("validated size");
            convert_size(values, scale, unit, relation)
        }
        Channel::LineWidth => {
            let (values, scale) = layer.line_width.as_mut().expect("validated width");
            convert_width(values, scale, unit, relation)
        }
        _ => unreachable!("validated authored layer"),
    }
}

fn convert_size_legend(
    legend: &mut super::description::PointSizeLegendValues,
    values_unit: Option<&Unit>,
    target: &Unit,
    relation: Option<Equivalency>,
) -> Result<()> {
    let source = legend
        .unit
        .as_ref()
        .or(values_unit)
        .expect("measured point_size legend");
    if !source.same_representation(target) {
        let converter = source.converter_in(target, legend.relation.or(relation))?;
        for value in &mut legend.values {
            crate::operation::check()?;
            let next = converter.convert(*value)?;
            if !next.is_finite() {
                return Err(Error::Data(
                    format!("point_size_legend value {value} converted to non-finite {next}")
                        .into(),
                ));
            }
            *value = if next == 0.0 { 0.0 } else { next };
        }
    }
    legend.unit = Some(target.clone());
    legend.relation = None;
    Ok(())
}

fn convert_size(
    values: &mut NumericValues,
    scale: &mut crate::scales::SizeScale,
    unit: &Unit,
    relation: Option<Equivalency>,
) -> Result<()> {
    if let Some(d) = scale.get_domain() {
        let (lo, hi) = converted_domain(
            d,
            scale
                .get_domain_unit()
                .or_else(|| values.get_unit())
                .expect("measured size"),
            unit,
            scale.domain_relation.or(relation),
        )?;
        *scale = scale.clone().domain(lo, hi)?;
    }
    *values = convert_column(values, unit, relation)?;
    Ok(())
}

fn convert_width(
    values: &mut NumericValues,
    scale: &mut crate::scales::WidthScale,
    unit: &Unit,
    relation: Option<Equivalency>,
) -> Result<()> {
    if let Some(d) = scale.get_domain() {
        let (lo, hi) = converted_domain(
            d,
            scale
                .get_domain_unit()
                .or_else(|| values.get_unit())
                .expect("measured width"),
            unit,
            scale.domain_relation.or(relation),
        )?;
        *scale = scale.clone().domain(lo, hi)?;
    }
    *values = convert_column(values, unit, relation)?;
    Ok(())
}

fn converted_domain(
    domain: (f64, f64),
    source: &Unit,
    target: &Unit,
    relation: Option<Equivalency>,
) -> Result<(f64, f64)> {
    source
        .converter_in(target, relation)?
        .convert_interval(domain)
}

#[cfg(test)]
mod tests;
