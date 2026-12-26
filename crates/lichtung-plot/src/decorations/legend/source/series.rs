//! Whole-layer symbols use the registered mark roles. They do not select an
//! arbitrary category, observation, or mapped coefficient as a representative.
use super::{FillRole, GuideSourceKey, LayerLabelContext, LineRole, PointRole};
use crate::{
    builder::PlotDescription,
    elements::{primary_emit::resolve_primary_role_override, ElementRole, LayerSlot},
    layout::PanelPath,
    plots::PlotKind,
    render::backend::{PointOutline, PointStyle},
    style::StyleOverride,
    theme::ResolvedTheme,
    Error, Result,
};

impl GuideSourceKey {
    pub(crate) fn series(
        plot: &PlotDescription,
        theme: &ResolvedTheme,
        label: &crate::Text,
        panel: Option<&PanelPath>,
        complete_band: bool,
    ) -> Result<Option<Self>> {
        let mut key = Self::layer(label, LayerLabelContext::LiteralSeries, LayerSlot::Primary)?;
        let mapped = plot.hue_col().is_some()
            || plot
                .point_color_spec()
                .is_some_and(|c| c.fixed_color().is_none());
        let rgb = if mapped {
            let neutral = theme.typography.guides.legend_label.get_color();
            (neutral.red(), neutral.green(), neutral.blue())
        } else {
            crate::theme::AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?
        };
        if matches!(plot.kind(), PlotKind::Line | PlotKind::Step) {
            let edit = resolve_primary_role_override(plot, ElementRole::Line, None, panel);
            if edit.visible != Some(false) && !matches!(edit.stroke, StyleOverride::Disabled) {
                let mut line = theme
                    .marks
                    .get_data_lines()
                    .get_series_line()
                    .backend_style(rgb);
                if let StyleOverride::Set(stroke) = &edit.stroke {
                    line.color = solid(stroke)?;
                    line.pattern = stroke.get_pattern().clone();
                }
                if let Some(color) = edit
                    .line_color
                    .as_ref()
                    .and_then(crate::scales::ColorChannel::fixed_color)
                {
                    line.color = color;
                }
                if let Some(pattern) = edit.line_pattern {
                    line.pattern = pattern;
                }
                let width = edit
                    .line_width
                    .or_else(|| plot.line_width_fixed_spec())
                    .or_else(|| match &edit.stroke {
                        StyleOverride::Set(s) => Some(s.get_width()),
                        _ => None,
                    });
                if let Some(width) = width {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "same CSS stroke width as the Line mark"
                    )]
                    {
                        line.width = width as f32;
                    }
                }
                key = key.with_line(line, LineRole::SeriesLine);
            }
            if complete_band {
                let band = resolve_primary_role_override(plot, ElementRole::Band, None, panel);
                if band.visible != Some(false) && !matches!(band.fill, StyleOverride::Disabled) {
                    key = key.with_fill(
                        theme.marks.get_fills().get_bands().get_line_band(),
                        rgb,
                        FillRole::LineBand,
                    );
                    if let Some(color) = band
                        .fill_color
                        .as_ref()
                        .and_then(crate::scales::ColorChannel::fixed_color)
                    {
                        key.key.fill.as_mut().expect("configured band").color = color;
                    }
                }
            }
        } else if matches!(
            plot.kind(),
            PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween
        ) {
            key = apply_fill_series_swatch(key, plot, theme, rgb, panel);
        }
        if matches!(plot.kind(), PlotKind::Scatter | PlotKind::Strip) || plot.markers_visible() {
            if let Some(point) = series_point(plot, theme, rgb, panel)? {
                key = key.with_point(point, PointRole::Primary);
            }
        }
        Ok(
            (key.key.line.is_some() || key.key.point.is_some() || key.key.fill.is_some())
                .then_some(key),
        )
    }
}

fn apply_fill_series_swatch(
    mut key: GuideSourceKey,
    plot: &PlotDescription,
    theme: &ResolvedTheme,
    rgb: (u8, u8, u8),
    panel: Option<&PanelPath>,
) -> GuideSourceKey {
    let (elem_role, fill_role, fill_theme) = if plot.kind() == PlotKind::Ribbon {
        (
            ElementRole::Band,
            FillRole::LineBand,
            theme.marks.get_fills().get_bands().get_line_band(),
        )
    } else {
        (
            ElementRole::Area,
            FillRole::DensityArea,
            theme.marks.get_fills().get_densities().get_density_area(),
        )
    };
    let edit = resolve_primary_role_override(plot, elem_role, None, panel);
    if edit.visible != Some(false) && !matches!(edit.fill, StyleOverride::Disabled) {
        key = key.with_fill(fill_theme, rgb, fill_role);
        if let Some(color) = edit
            .fill_color
            .as_ref()
            .and_then(crate::scales::ColorChannel::fixed_color)
            .or_else(|| match &edit.fill {
                StyleOverride::Set(paint) => paint.as_solid(),
                _ => None,
            })
        {
            key.key.fill.as_mut().expect("configured fill").color = color;
        }
    }
    key
}

fn solid(stroke: &crate::style::Stroke) -> Result<crate::Color> {
    stroke
        .get_paint()
        .as_solid()
        .ok_or_else(|| Error::Data("a series key requires a solid stroke paint".into()))
}

fn series_point(
    plot: &PlotDescription,
    theme: &ResolvedTheme,
    rgb: (u8, u8, u8),
    panel: Option<&PanelPath>,
) -> Result<Option<PointStyle>> {
    let edit = resolve_primary_role_override(plot, ElementRole::Point, None, panel);
    if edit.visible == Some(false) {
        return Ok(None);
    }
    let radii = theme.marks.get_points().get_radii();
    let mut point = plot.legend_point_style(
        theme,
        rgb,
        if matches!(plot.kind(), PlotKind::Line | PlotKind::Step) {
            radii.get_path()
        } else {
            radii.get_scatter()
        },
    );
    if let Some(radius) = edit.point_size.or_else(|| plot.point_size_fixed_spec()) {
        if radius <= 0. {
            return Ok(None);
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "positive radius as quantized for a native marker"
        )]
        {
            point.radius = radius.round().max(1.) as u32;
        }
    }
    if let Some(color) = edit
        .point_color
        .as_ref()
        .or_else(|| plot.point_color_spec())
        .and_then(crate::scales::ColorChannel::fixed_color)
    {
        point.color = color;
    }
    if let Some(shape) = edit
        .point_shape
        .as_ref()
        .or_else(|| plot.point_shape_override_spec())
    {
        point.shape = shape.clone();
    }
    let outline = match &edit.point_outline {
        StyleOverride::Inherited => plot.point_outline_stroke_spec(),
        explicit => explicit,
    };
    match outline {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => point.outline = None,
        StyleOverride::Set(stroke) if stroke.is_invisible() => point.outline = None,
        StyleOverride::Set(stroke) => {
            point.outline = Some(PointOutline {
                color: solid(stroke)?,
                width_ratio: crate::theme::RelativeSpacing::from_pixels(
                    stroke.get_width(),
                    point.radius,
                )?,
            });
        }
    }
    if let Some(outline) = &mut point.outline {
        if let Some(color) = edit
            .edge_color
            .as_ref()
            .and_then(crate::scales::ColorChannel::fixed_color)
        {
            outline.color = color;
        }
        if let Some(alpha) = edit
            .edge_alpha
            .as_ref()
            .and_then(crate::alpha::AlphaEncoding::get_fixed)
        {
            outline.color = outline.color.with_alpha(alpha);
        }
        if let Some(width) = edit.edge_width {
            outline.width_ratio = crate::theme::RelativeSpacing::from_pixels(width, point.radius)?;
        }
    }
    Ok(Some(point))
}
