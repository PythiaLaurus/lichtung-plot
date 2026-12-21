//! Operation-local continuous mapping constraints. Domain and mapping edges are
//! reconciled separately so a Domain receiver retains its own role selection.

use crate::{
    builder::PlotDescription,
    scales::{AlphaTarget, ContinuousColorScale},
    theme::{
        ordered_color::{
            admits_mounted_selection, is_diverging, select_diverging_gradient,
            select_ordered_gradient, OrderedPointUse,
        },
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
        || !admits_mounted_selection(selection)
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
    if !admits_mounted_selection(selection)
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
    if selection.resolved_default_role().is_none() {
        return Ok(selection);
    }
    let Some(point_use) = point_use else {
        return Ok(selection);
    };
    if is_diverging(&selection) {
        return match select_diverging_gradient(&selection, None, &[point_use])? {
            Some(gradient) => Ok(selection.with_diverging_gradient(gradient)),
            None => Ok(selection),
        };
    }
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
            if is_diverging(inherited) {
                if let Some(gradient) =
                    select_diverging_gradient(inherited, self.area.as_ref(), &self.point_uses)?
                {
                    return Ok(inherited.clone().with_diverging_gradient(gradient));
                }
                return Ok(inherited.clone());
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
    use crate::scales::{ColorDomain, ColorStop, DivergingGradient, Normalization};
    use crate::style::OpaqueColor;
    use crate::{Color, Theme};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn dark_theme() -> Result<Theme> {
        let base = Theme::publication();
        let dark = Color::rgb(20, 32, 51);
        let surfaces = base
            .surfaces()
            .clone()
            .canvas_root(dark)?
            .plot_panel(dark)?;
        base.customize().surfaces(surfaces).build()
    }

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
        let light = Theme::publication().resolve()?;
        let dark = dark_theme()?.resolve()?;
        let inherited = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 1.)?))?
            .normalization(normalization)?
            .resolved_in(light.color_scales())?;
        let dark_use = OrderedPointUse::known(&dark, (1., 1.));
        calls.store(0, Ordering::Relaxed);
        let selection = choose_local(inherited.clone(), dark_use)?;
        assert_ne!(
            selection.get_sequential_gradient(),
            inherited.get_sequential_gradient()
        );
        let mut group = ContinuousMapping::default();
        group.include(&inherited, dark_use)?;
        assert_eq!(group.finish()?, selection.without_domain());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        Ok(())
    }

    #[test]
    fn diverging_installation_does_not_revalidate_custom_normalization_and_preserves_center(
    ) -> Result<()> {
        let calls = Arc::new(AtomicUsize::new(0));
        let forward = Arc::clone(&calls);
        let inverse = Arc::clone(&calls);
        let normalization = Normalization::function(
            move |x| {
                forward.fetch_add(1, Ordering::Relaxed);
                Ok((x + 10.0) / 15.0)
            },
            move |t| {
                inverse.fetch_add(1, Ordering::Relaxed);
                Ok(t * 15.0 - 10.0)
            },
        );
        let light = Theme::publication().resolve()?;
        let dark = dark_theme()?.resolve()?;
        let raw = ContinuousColorScale::diverging(-2.5, None, Some(ColorDomain::exact(-10., 5.)?))?
            .normalization(normalization)?;
        let point = raw.resolved_in(light.color_scales())?;
        let area = raw.resolved_area_in(light.color_scales())?;
        let white_use = OrderedPointUse::known(&light, (1., 1.));
        let dark_use = OrderedPointUse::known(&dark, (1., 1.));

        calls.store(0, Ordering::Relaxed);
        let on_light = choose_local(point.clone(), white_use)?;
        let on_dark = choose_local(point.clone(), dark_use)?;
        assert_eq!(on_light.get_center(), Some(-2.5));
        assert_eq!(on_dark.get_center(), Some(-2.5));
        assert_eq!(
            on_light.get_diverging_gradient(),
            point.get_diverging_gradient()
        );
        assert_ne!(
            on_dark.get_diverging_gradient(),
            point.get_diverging_gradient()
        );

        let mut group_ab = ContinuousMapping::default();
        group_ab.include(&point, white_use)?;
        group_ab.include(&area, None)?;
        group_ab.include(&point, dark_use)?;
        let finished_ab = group_ab.finish()?;

        let mut group_ba = ContinuousMapping::default();
        group_ba.include(&point, dark_use)?;
        group_ba.include(&point, white_use)?;
        group_ba.include(&area, None)?;
        let finished_ba = group_ba.finish()?;

        assert_eq!(finished_ab, finished_ba);
        assert_eq!(finished_ab.get_center(), Some(-2.5));
        assert_ne!(
            finished_ab.get_diverging_gradient(),
            on_light.get_diverging_gradient()
        );
        assert_ne!(
            finished_ab.get_diverging_gradient(),
            on_dark.get_diverging_gradient()
        );
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        Ok(())
    }

    fn svg_circle_fills(svg_bytes: &[u8]) -> Vec<String> {
        let text = std::str::from_utf8(svg_bytes).unwrap();
        let doc = roxmltree::Document::parse(text).unwrap();
        doc.descendants()
            .filter(|n| n.has_tag_name("circle"))
            .map(|n| n.attribute("fill").unwrap().to_string())
            .collect()
    }

    #[test]
    fn mounted_diverging_locks_explicit_and_selects_authored_layers() -> Result<()> {
        use crate::{
            elements::{Element, Layer},
            guides::LegendPolicy,
            output::Format,
            scales::ColorChannel,
            NumericValues, Plot,
        };

        let dark = dark_theme()?;
        let default_point = crate::theme::ordered_color::default_point_diverging()?;
        let explicit_seq_dark = dark
            .clone()
            .customize()
            .color_scales(
                dark.color_scales()
                    .clone()
                    .sequential(dark.color_scales().get_sequential().clone())?,
            )
            .build()?;
        let div_scale =
            ContinuousColorScale::diverging(0., None, Some(ColorDomain::exact(-1., 1.)?))?;
        let mut layer = Layer::new([Element::point()])
            .x(NumericValues::new("lx", [10., 50., 90.]))?
            .y(NumericValues::new("ly", [10., 50., 90.]))?
            .point_color(ColorChannel::numeric(NumericValues::new(
                "signal",
                [-1., 0., 1.],
            )))?
            .into_authored()?;
        layer.continuous_color_scale = Some(div_scale.clone());
        let host = Plot::scatter(
            NumericValues::new("x", [0., 100.]),
            NumericValues::new("y", [0., 100.]),
        )
        .theme(explicit_seq_dark)
        .legend(LegendPolicy::Hidden)
        .add(Layer::from_authored(layer))?;
        let out = host.size(400, 300).render()?;
        let svg_bytes = out.encode(Format::svg().preserve_text(true))?;
        let svg_text = std::str::from_utf8(svg_bytes.as_ref()).unwrap();
        for expected in ["#3873C0", "#A2A2A2", "#FFCB93"] {
            assert!(
                svg_text.contains(&format!("fill=\"{expected}\"")),
                "missing {expected} in {svg_text}"
            );
        }

        let same_value_explicit = ContinuousColorScale::diverging(
            0.,
            Some(default_point),
            Some(ColorDomain::exact(-1., 1.)?),
        )?;
        let locked_scale_plot = Plot::scatter(
            NumericValues::new("x", [0., 1., 2.]),
            NumericValues::new("y", [0., 1., 2.]),
        )
        .theme(dark.clone())
        .legend(LegendPolicy::Hidden)
        .point_color(ColorChannel::numeric(NumericValues::new(
            "v",
            [-1., 0., 1.],
        )))
        .continuous_color_scale(same_value_explicit);
        let locked_fills = svg_circle_fills(
            locked_scale_plot
                .size(400, 300)
                .render()?
                .encode(Format::svg().preserve_text(true))?
                .as_ref(),
        );
        assert_eq!(locked_fills, ["#0B2978", "#606060", "#D2691F"]);

        let custom_div = DivergingGradient::new([
            ColorStop::new(0., OpaqueColor::rgb(20, 70, 140))?,
            ColorStop::new(0.5, OpaqueColor::rgb(247, 247, 247))?,
            ColorStop::new(1., OpaqueColor::rgb(170, 45, 35))?,
        ])?;
        let explicit_div_dark = dark
            .clone()
            .customize()
            .color_scales(dark.color_scales().clone().diverging(custom_div)?)
            .build()?;
        let locked_theme_plot = Plot::scatter(
            NumericValues::new("x", [0., 1., 2.]),
            NumericValues::new("y", [0., 1., 2.]),
        )
        .theme(explicit_div_dark)
        .legend(LegendPolicy::Hidden)
        .point_color(ColorChannel::numeric(NumericValues::new(
            "v",
            [-1., 0., 1.],
        )))
        .continuous_color_scale(div_scale);
        let theme_fills = svg_circle_fills(
            locked_theme_plot
                .size(400, 300)
                .render()?
                .encode(Format::svg().preserve_text(true))?
                .as_ref(),
        );
        assert_eq!(theme_fills, ["#14468C", "#F7F7F7", "#AA2D23"]);
        Ok(())
    }

    #[test]
    fn mounted_diverging_reconciles_dual_paper_and_mixed_area_full_groups() -> Result<()> {
        use crate::{
            guides::CanvasLegendPolicy,
            output::Format,
            scales::{ColorChannel, ScaleChannel},
            Canvas, CategoryValues, NumericValues, Plot,
        };

        let light = Theme::publication();
        let dark = dark_theme()?;
        let make_scatter = |t: Theme| {
            Plot::scatter(
                NumericValues::new("x", [0., 1., 2.]),
                NumericValues::new("y", [0., 1., 2.]),
            )
            .theme(t)
            .point_color(ColorChannel::numeric(NumericValues::new(
                "delta",
                [-2., 0., 2.],
            )))
            .continuous_color_scale(ContinuousColorScale::diverging(0., None, None).unwrap())
        };
        let ab = Canvas::grid(1, 2)?
            .size(800, 320)
            .legend_policy(CanvasLegendPolicy::Shared)
            .panel(0, 0, make_scatter(light.clone()))?
            .panel(0, 1, make_scatter(dark.clone()))?
            .scale_group(ScaleChannel::PointColor, [(0, 0), (0, 1)])?
            .render()?;
        let ba = Canvas::grid(1, 2)?
            .size(800, 320)
            .legend_policy(CanvasLegendPolicy::Shared)
            .panel(0, 0, make_scatter(dark.clone()))?
            .panel(0, 1, make_scatter(light))?
            .scale_group(ScaleChannel::PointColor, [(0, 0), (0, 1)])?
            .render()?;
        let fills_ab = svg_circle_fills(ab.encode(Format::svg().preserve_text(true))?.as_ref());
        let fills_ba = svg_circle_fills(ba.encode(Format::svg().preserve_text(true))?.as_ref());
        assert_eq!(
            fills_ab,
            ["#3A6DB8", "#7D7D7D", "#D46E2A", "#3A6DB8", "#7D7D7D", "#D46E2A"]
        );
        assert_eq!(fills_ab, fills_ba);

        let make_heatmap = |t: Theme| {
            Plot::heatmap(
                CategoryValues::new("c", ["a", "b", "c"]).unwrap(),
                CategoryValues::new("r", ["row", "row", "row"]).unwrap(),
                NumericValues::new("delta", [-2., 0., 2.]),
            )
            .theme(t)
            .continuous_color_scale(ContinuousColorScale::diverging(0., None, None).unwrap())
        };
        let area_only = make_heatmap(dark.clone()).size(420, 260).render()?;
        let area_svg = area_only.encode(Format::svg().preserve_text(true))?;
        let area_text = std::str::from_utf8(area_svg.as_ref()).unwrap();
        for color in ["#3182BD", "#F7F7F7", "#DE2D26"] {
            assert!(
                area_text.contains(color),
                "missing {color} in area-only heatmap"
            );
        }

        let make_beeswarm = |t: Theme| {
            Plot::beeswarm_colored(
                CategoryValues::new("g", ["x", "x", "x"]).unwrap(),
                NumericValues::new("y", [-2., 0., 2.]),
                NumericValues::new("delta", [-2., 0., 2.]),
            )
            .theme(t)
            .continuous_color_scale(ContinuousColorScale::diverging(0., None, None).unwrap())
        };
        let mixed_dark = Canvas::grid(1, 2)?
            .size(900, 360)
            .legend_policy(CanvasLegendPolicy::Shared)
            .panel(0, 0, make_heatmap(dark.clone()))?
            .panel(0, 1, make_beeswarm(dark))?
            .render()?;
        let mixed_bytes = mixed_dark.encode(Format::svg().preserve_text(true))?;
        let mixed_doc =
            roxmltree::Document::parse(std::str::from_utf8(mixed_bytes.as_ref()).unwrap()).unwrap();
        for expected in ["#3873C0", "#A2A2A2", "#FFCB93"] {
            for (tag, attr) in [
                ("polygon", "fill"),
                ("circle", "fill"),
                ("stop", "stop-color"),
            ] {
                assert!(
                    mixed_doc
                        .descendants()
                        .any(|n| n.has_tag_name(tag) && n.attribute(attr) == Some(expected)),
                    "missing {tag} {attr}={expected}"
                );
            }
        }
        Ok(())
    }
}
