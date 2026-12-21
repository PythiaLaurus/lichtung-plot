//! Operation-local continuous mapping constraints. Domain and mapping edges are
//! reconciled separately so a Domain receiver retains its own role selection.

use crate::{
    builder::PlotDescription,
    scales::{AlphaTarget, ContinuousColorScale},
    theme::{
        ordered_color::{is_ordered, select_ordered_gradient, OrderedPointUse},
        ContinuousColorRole, ResolvedTheme,
    },
    Error, Result,
};

pub(crate) fn native_point_use(
    selection: &ContinuousColorScale,
    source: &PlotDescription,
    appearance: &ResolvedTheme,
    destination: Option<&ResolvedTheme>,
) -> Option<OrderedPointUse> {
    if selection.resolved_default_role() != Some(ContinuousColorRole::Point)
        || !is_ordered(selection)
        || !source.payload.element_overrides.is_empty()
    {
        return None;
    }
    let destination = destination?;
    let encoding = source.alpha_inputs().get(AlphaTarget::Point);
    let alpha = if let Some(fixed) = encoding.get_fixed() {
        (fixed, fixed)
    } else if encoding.is_theme() {
        let role_alpha = appearance
            .marks
            .get_points()
            .get_primary()
            .lookup_rgb_alpha()
            .unwrap_or(1.);
        selection
            .get_alpha_range()
            .unwrap_or((role_alpha, role_alpha))
    } else {
        return None;
    };
    OrderedPointUse::known(destination, alpha)
}

pub(crate) fn authored_point_use(
    selection: &ContinuousColorScale,
    host: &PlotDescription,
    layer: &crate::elements::scene::AuthoredLayer,
    destination: Option<&ResolvedTheme>,
) -> Option<OrderedPointUse> {
    let [element] = layer.elements.as_slice() else {
        return None;
    };
    // A composed or edited element can replace the mapped paint or its alpha.
    // Only a simple leaf with its mapped fill intact supplies paper evidence.
    if !is_ordered(selection)
        || host.kind() == crate::plots::PlotKind::Heatmap
        || !host.payload.element_overrides.is_empty()
        || !matches!(element.kind(), crate::elements::ElementKind::Point { .. })
        || !matches!(element.get_fill(), crate::style::StyleOverride::Inherited)
        || element.local_edits.is_some()
        || element.get_blend().is_some()
    {
        return None;
    }
    let opacity = element.get_opacity().unwrap_or(1.);
    let (low, high) = selection.get_alpha_range().unwrap_or((1., 1.));
    OrderedPointUse::known(destination?, (low * opacity, high * opacity))
}

/// Select an unconstrained mounted use by the same path as a Full component.
pub(crate) fn choose_local(
    selection: ContinuousColorScale,
    point_use: Option<OrderedPointUse>,
) -> Result<ContinuousColorScale> {
    let Some(point_use) = point_use else {
        return Ok(selection);
    };
    match select_ordered_gradient(&selection, None, &[point_use])? {
        Some(gradient) => Ok(selection.with_ordered_gradient(gradient)),
        None => Ok(selection),
    }
}

/// A declaration without a gradient leaves that part of its mapping to the
/// mounted appearance. Every other constraint is already known.
pub(super) fn check_declarations(a: &ContinuousColorScale, b: &ContinuousColorScale) -> Result<()> {
    if !a.compatible_mapping_declarations(b) {
        return Err(Error::Data(
            "full scale_group requires identical continuous color scale kind, gradient, normalization, extremes, and alpha_range; use ScaleShare::Domain to share only the numeric domain"
                .into(),
        ));
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct ContinuousMapping {
    area: Option<ContinuousColorScale>,
    point: Option<ContinuousColorScale>,
    explicit: Option<ContinuousColorScale>,
    point_uses: Vec<OrderedPointUse>,
}

impl ContinuousMapping {
    pub(super) fn include(
        &mut self,
        selection: &ContinuousColorScale,
        point_use: Option<OrderedPointUse>,
    ) -> Result<()> {
        let slot = match selection.resolved_default_role() {
            Some(ContinuousColorRole::Area) => &mut self.area,
            Some(ContinuousColorRole::Point) => &mut self.point,
            None => &mut self.explicit,
        };
        if let Some(previous) = slot {
            if !same_mapping(previous, selection)? {
                return Err(incompatible());
            }
        } else {
            *slot = Some(selection.without_domain());
        }
        if let Some(point_use) = point_use {
            if !self.point_uses.contains(&point_use) {
                crate::layout::fit::reserve_growth(
                    &mut self.point_uses,
                    1,
                    "ordered color point uses",
                )?;
                self.point_uses.push(point_use);
            }
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<ContinuousColorScale> {
        if let (Some(point), Some(area)) = (&self.point, &self.area) {
            if !point.same_builtin_default_definition(area) && !same_mapping(point, area)? {
                return Err(incompatible());
            }
        }
        if let Some(inherited) = self.point.as_ref().or(self.area.as_ref()) {
            if let Some(explicit) = self.explicit {
                if !same_mapping(inherited, &explicit)? {
                    return Err(incompatible());
                }
                // An authored constraint still locks the shared definition
                // when it happens to match the inherited palette.
                return Ok(explicit);
            }
            if let Some(gradient) =
                select_ordered_gradient(inherited, self.area.as_ref(), &self.point_uses)?
            {
                return Ok(inherited.clone().with_ordered_gradient(gradient));
            }
            return Ok(inherited.clone());
        }
        self.explicit
            .ok_or_else(|| Error::Render("continuous mapping has no member".into()))
    }
}

fn same_mapping(a: &ContinuousColorScale, b: &ContinuousColorScale) -> Result<bool> {
    Ok(a.without_domain().without_resolved_default()
        == b.without_domain().without_resolved_default()
        && a.stops()? == b.stops()?)
}

fn incompatible() -> Error {
    Error::Data(
        "incompatible continuous color mappings in full scale_group or shared continuous guide; use ScaleShare::Domain to share only the numeric domain"
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scales::{ColorDomain, Normalization};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn ordered_installation_does_not_revalidate_a_custom_normalization() -> Result<()> {
        let calls = Arc::new(AtomicUsize::new(0));
        let forward = Arc::clone(&calls);
        let inverse = Arc::clone(&calls);
        let normalization = Normalization::function(
            move |x| {
                forward.fetch_add(1, Ordering::Relaxed);
                Ok(x)
            },
            move |x| {
                inverse.fetch_add(1, Ordering::Relaxed);
                Ok(x)
            },
        );
        let theme = crate::Theme::publication().resolve()?;
        let inherited = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 1.)?))?
            .normalization(normalization)?
            .resolved_in(theme.color_scales())?;
        let point_use = OrderedPointUse::known(&theme, (1., 1.));
        calls.store(0, Ordering::Relaxed);
        let selection = choose_local(inherited.clone(), point_use)?;
        assert_ne!(
            selection.get_sequential_gradient(),
            inherited.get_sequential_gradient()
        );
        let mut group = ContinuousMapping::default();
        group.include(&inherited, point_use)?;
        assert_eq!(group.finish()?, selection.without_domain());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        Ok(())
    }
}
