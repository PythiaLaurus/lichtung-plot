//! Units belong to numeric mapping inputs. A CSS radius, paint, stroke width,
//! or materialized opacity coefficient is never a measurement.
use super::{
    description::{LineWidthDeclaration, PointSizeDeclaration},
    Plot, PlotDescription, PlotInput,
};
use crate::{
    elements::LayerSlot,
    scales::{AlphaTarget, ColorChannel, ColorSource, ScaleChannel as Channel, ScaleRef},
    spec::PlotKind,
    units::{IntoUnitTarget, Unit, UnitTarget},
    Error, NumericValues, Result,
};
use std::sync::Arc;

type PhysicalDomain<'a> = ((f64, f64), Option<&'a Unit>);

const ALPHAS: [(Channel, AlphaTarget); 3] = [
    (Channel::PointAlpha, AlphaTarget::Point),
    (Channel::LineAlpha, AlphaTarget::Line),
    (Channel::FillAlpha, AlphaTarget::Fill),
];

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
        self.description
            .edit_scale_target(&scale.into(), Some(target.into_unit_target()?))?;
        Ok(self)
    }

    /// Remove a display policy, retaining the source and captured physical settings.
    pub fn clear_scale_target_unit(mut self, scale: impl Into<ScaleRef>) -> Result<Self> {
        self.description.edit_scale_target(&scale.into(), None)?;
        Ok(self)
    }

    /// Source measurement of the actual numeric scale, without training it.
    pub fn get_scale_unit(&self, scale: impl Into<ScaleRef>) -> Result<Option<&Unit>> {
        let (_, values) = self.description.scale_input(&scale.into())?;
        Ok(values.get_unit())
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
        self.description.effective_unit_for(&key, values)
    }
}

impl PlotDescription {
    fn physical_domain(&self, key: &ScaleRef) -> Option<PhysicalDomain<'_>> {
        match key.channel() {
            Channel::PointColor | Channel::FillColor => {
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

    fn effective_unit_for(&self, key: &ScaleRef, values: &NumericValues) -> Result<Option<Unit>> {
        let policy = self.scale_policy(key);

        let Some(source) = values.get_unit() else {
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
            source.converter_to(target)?;
            return Ok(Some(target.clone()));
        }
        if policy.target_domain() == Some(crate::units::UnitTargetDomain::Visible) {
            if let Some((domain, unit)) = self.physical_domain(key) {
                let bounds = converted_domain(domain, unit.unwrap_or(source), source)?;
                return policy.resolve(source, bounds).map(Some);
            }
        }
        let mut domain = (f64::INFINITY, f64::NEG_INFINITY);
        for v in values.iter().flatten().filter(|v| v.is_finite()) {
            crate::operation::check()?;
            domain = (domain.0.min(v), domain.1.max(v));
        }
        policy
            .resolve(
                source,
                if domain.0 <= domain.1 {
                    domain
                } else {
                    (0., 0.)
                },
            )
            .map(Some)
    }

    pub(super) fn scalar_color(&self) -> Option<&NumericValues> {
        match self.point_color_spec() {
            Some(ColorChannel::Numeric { values, .. }) => Some(values),
            _ => self.input_ref().continuous_color(),
        }
    }

    fn color_channel(&self) -> Channel {
        if self.kind() == PlotKind::Heatmap {
            Channel::FillColor
        } else {
            Channel::PointColor
        }
    }

    // Declaration-only lookup. In particular, never evaluate a user normalization
    // or inspect the domain of a different channel while editing a target.
    pub(crate) fn scale_input(&self, reference: &ScaleRef) -> Result<(ScaleRef, &NumericValues)> {
        let key = self.normalize_color_scale_ref(reference);
        let channel = key.channel();
        let primary = matches!(reference.slot(), LayerSlot::Primary)
            && self.primary_present_spec()
            && reference.panel().steps().is_empty()
            && reference.component_index().is_none();
        let values = if primary {
            match channel {
                Channel::PointSize => self.point_size_spec().map(|(v, _)| v),
                Channel::LineWidth => self.line_width_spec().map(|(v, _)| v),
                c if c == self.color_channel() => self.scalar_color(),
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

    fn scale_policy(&self, key: &ScaleRef) -> Option<&UnitTarget> {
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
        let (key, values) = self.scale_input(reference)?;
        if let Some(policy) = &target {
            let source = values.get_unit().ok_or_else(|| {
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
                source
                    .converter_to(fixed)
                    .map_err(|e| e.with_prefix(key.channel().as_str()))?;
            }
        }
        let targets = &mut self.payload_mut().scale_targets;
        targets.retain(|(r, _)| *r != key);
        if let Some(target) = target {
            targets.push((key, target));
        }
        Ok(())
    }

    fn scale_reference(&self, channel: Channel, values: &NumericValues) -> Option<Unit> {
        self.scale_policy(&channel.into())
            .and_then(UnitTarget::fixed_unit)
            .or_else(|| values.get_unit())
            .cloned()
    }

    pub(super) fn capture_color_reference(&mut self) {
        if let Some(reference) = self
            .scalar_color()
            .and_then(|v| self.scale_reference(self.color_channel(), v))
        {
            if let Some(scale) = &mut self.payload_mut().continuous_color_scale {
                scale.capture_reference(reference);
            }
        }
    }

    pub(super) fn capture_size_reference(&mut self) {
        if let Some(reference) = self
            .point_size_spec()
            .and_then(|(v, _)| self.scale_reference(Channel::PointSize, v))
        {
            if let Some(PointSizeDeclaration::Mapped(_, scale)) = &mut self.payload_mut().point_size
            {
                if scale.get_domain().is_some() {
                    scale.domain_unit.get_or_insert(reference);
                }
            }
        }
    }

    pub(super) fn capture_width_reference(&mut self) {
        if let Some(reference) = self
            .line_width_spec()
            .and_then(|(v, _)| self.scale_reference(Channel::LineWidth, v))
        {
            if let Some(LineWidthDeclaration::Mapped(_, scale)) = &mut self.payload_mut().line_width
            {
                if scale.get_domain().is_some() {
                    scale.domain_unit.get_or_insert(reference);
                }
            }
        }
    }

    /// Detach only when a representation or physical setting needs conversion.
    pub(crate) fn measured_scale_copy(&self) -> Result<Option<Box<Self>>> {
        let mut copy = None;
        let mut prepare = |key: ScaleRef| -> Result<()> {
            let (_, values) = self.scale_input(&key)?;
            let unit = self
                .effective_unit_for(&key, values)?
                .ok_or_else(|| Error::Data(format!("{key:?} requires a source unit").into()))?;
            let plot = copy.get_or_insert_with(|| Box::new(self.clone()));
            plot.convert_scale(&key, &unit)
                .map_err(|e| e.with_prefix(key.channel().as_str()))
        };
        for (key, _) in &self.payload.scale_targets {
            prepare(key.clone())?;
        }
        for (channel, physical) in [
            (
                self.color_channel(),
                self.continuous_color_scale_spec()
                    .and_then(|s| s.get_reference_unit()),
            ),
            (
                Channel::PointSize,
                self.point_size_spec()
                    .and_then(|(_, s)| s.get_domain_unit()),
            ),
            (
                Channel::LineWidth,
                self.line_width_spec()
                    .and_then(|(_, s)| s.get_domain_unit()),
            ),
        ] {
            let key = ScaleRef::from(channel);
            if let Some(reference) = physical {
                if self.scale_policy(&key).is_none()
                    && self
                        .scale_input(&key)?
                        .1
                        .get_unit()
                        .is_none_or(|u| !u.same_representation(reference))
                {
                    prepare(key)?;
                }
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
                    prepare(key)?;
                }
            }
        }
        Ok(copy)
    }

    fn convert_scale(&mut self, key: &ScaleRef, unit: &Unit) -> Result<()> {
        let payload = self.payload_mut();
        match key.channel() {
            Channel::PointColor | Channel::FillColor => {
                let values = if let Some(ColorChannel::Numeric {
                    values,
                    unit: label,
                }) = &mut payload.point_color
                {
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
                    scale.convert_physical(values.get_unit().expect("measured color"), unit)?;
                }
                *values = values.converted(unit.clone())?;
            }
            Channel::PointSize => {
                let Some(PointSizeDeclaration::Mapped(values, scale)) = &mut payload.point_size
                else {
                    unreachable!("validated point size")
                };
                if let Some(d) = scale.get_domain() {
                    let (lo, hi) = converted_domain(
                        d,
                        scale
                            .get_domain_unit()
                            .or_else(|| values.get_unit())
                            .expect("measured size"),
                        unit,
                    )?;
                    *scale = scale.clone().domain(lo, hi)?;
                }
                *values = values.converted(unit.clone())?;
            }
            Channel::LineWidth => {
                let Some(LineWidthDeclaration::Mapped(values, scale)) = &mut payload.line_width
                else {
                    unreachable!("validated line width")
                };
                if let Some(d) = scale.get_domain() {
                    let (lo, hi) = converted_domain(
                        d,
                        scale
                            .get_domain_unit()
                            .or_else(|| values.get_unit())
                            .expect("measured width"),
                        unit,
                    )?;
                    *scale = scale.clone().domain(lo, hi)?;
                }
                *values = values.converted(unit.clone())?;
            }
            channel => {
                let (_, target) = ALPHAS
                    .into_iter()
                    .find(|(ch, _)| *ch == channel)
                    .expect("validated numeric alpha");
                let mut encoding = payload.alpha.get(target).clone();
                encoding.convert_measurement(unit)?;
                payload.alpha.set(target, encoding);
            }
        }
        Ok(())
    }
}

fn converted_domain(domain: (f64, f64), source: &Unit, target: &Unit) -> Result<(f64, f64)> {
    source.converter_to(target)?.convert_interval(domain)
}

#[cfg(test)]
mod tests;
