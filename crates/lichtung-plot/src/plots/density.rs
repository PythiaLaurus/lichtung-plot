//! Standalone one-dimensional kernel density plots.

#![allow(clippy::cast_precision_loss)]

use crate::alpha::{
    marks::{fill_style, line_style},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::data::PlotData;
use crate::Error;

use crate::decorations::legend::source::{FillRole, LineRole};
use crate::decorations::legend::GuideSourceKey;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D};
use crate::spec::PlotMeasureContext;
use crate::stats::distribution::{strict_scott_bandwidth, strict_silverman_bandwidth};
use crate::stats::{Bandwidth, Kernel, WidthRule};
use crate::theme::{AccentColors, CategoryColors};
#[cfg(test)]
use crate::Plot;

mod grid;
use grid::density_grid;
mod population;
pub(crate) use population::Plan;
pub(crate) mod result;
pub use result::DensityResult;

const MIN_GRID_POINTS: usize = 128;
const MAX_GRID_POINTS: usize = 2_048;
const POINTS_PER_BANDWIDTH: f64 = 12.0;
const SUPPORT_BANDWIDTHS: f64 = 3.0;

#[derive(Debug)]
struct DensityCurve {
    identity: crate::data::CollectivePair,
    grid: Vec<f64>,
    densities: Vec<f64>,
    cumulative: Option<Vec<f64>>,
    line_alpha: Option<ResolvedAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
    capture: Option<DensityCapture>,
}

impl DensityCurve {
    fn ordinates(&self) -> &[f64] {
        self.cumulative.as_deref().unwrap_or(&self.densities)
    }
}

#[derive(Debug)]
struct DensityCapture {
    denominator: population::Mass,
    bandwidth: Option<f64>,
    kernel: Kernel,
    slots: Vec<usize>,
}

#[derive(Clone, Copy)]
struct DensityPolicy<'a> {
    weights: Option<&'a crate::NumericValues>,
    grid: Option<&'a [f64]>,
    plan: Option<&'a Plan>,
    kernel: &'a Kernel,
    bandwidth: &'a Bandwidth,
    chart: Option<&'a crate::builder::PlotDescription>,
    adjust: f64,
    domain: crate::stats::DensityDomain,
    decreasing: bool,
}

impl<'a> DensityPolicy<'a> {
    fn from_chart(chart: &'a crate::builder::PlotDescription, grid: Option<&'a [f64]>) -> Self {
        Self {
            grid,
            weights: match chart.payload.input.as_ref() {
                crate::input::PlotInput::Density { weights, .. } => weights.as_ref(),
                _ => None,
            },
            kernel: chart.density_kernel_spec(),
            bandwidth: chart.density_bandwidth_spec(),
            chart: Some(chart),
            adjust: chart.density_adjust_spec(),
            domain: chart.payload.density_domain,
            decreasing: false,
            plan: None,
        }
    }

    fn weight(self, slot: usize) -> crate::Result<Option<f64>> {
        self.weights
            .map(|column| {
                column.get(slot).flatten().ok_or_else(|| {
                    Error::Data(format!("density weights: missing mass at slot {slot}").into())
                })
            })
            .transpose()
    }

    fn width_rule(self, values: &[f64], slots: &[usize]) -> crate::Result<WidthRule> {
        use crate::{
            data::source::collect_source,
            stats::{FitWeights, PopulationKeys, SampleRows, SampleView},
        };
        let function = match self.bandwidth {
            Bandwidth::Scott => return Ok(WidthRule::Scott),
            Bandwidth::Silverman => return Ok(WidthRule::Silverman),
            Bandwidth::Absolute(h) => {
                if !h.is_finite() || *h <= 0. {
                    return Err(Error::Data(
                        format!("absolute bandwidth must be positive and finite, got {h}").into(),
                    ));
                }
                return Ok(WidthRule::Absolute(*h));
            }
            Bandwidth::Function(f) | Bandwidth::FactorFunction(f) => f,
        };
        let (Some(chart), Some(&first)) = (self.chart, slots.first()) else {
            return Err(Error::Render(
                "density bandwidth callback has no sample".into(),
            ));
        };
        let keys = PopulationKeys::new(chart).roles(first)?;
        let rows = SampleRows {
            slots: collect_source(slots.iter().map(|&s| Ok(chart.observation_slot(s))))?,
            ids: chart
                .configured_source_rows()?
                .map(|ids| collect_source(slots.iter().map(|&i| Ok(ids.as_slice()[i]))))
                .transpose()?,
            units: None,
            weights: self
                .weights
                .map(|w| w.select(slots).map(FitWeights::Numeric))
                .transpose()?,
        };
        let view = SampleView {
            values,
            rows: &rows,
            category: None,
            series: None,
            estimate: None,
            dimensions: &keys,
            unit: chart.source_unit(chart.payload.axis_order.pair([0, 1])[0]),
        };
        let h = function
            .apply(&view)
            .map_err(|error| error.with_prefix(&format!("bandwidth for {keys:?}")))?;
        Ok(if matches!(self.bandwidth, Bandwidth::FactorFunction(_)) {
            WidthRule::Factor(h)
        } else {
            WidthRule::Absolute(h)
        })
    }
}

impl Default for DensityPolicy<'_> {
    fn default() -> Self {
        Self {
            kernel: &Kernel::Gaussian,
            bandwidth: &Bandwidth::Scott,
            chart: None,
            adjust: 1.0,
            weights: None,
            grid: None,
            plan: None,
            domain: crate::stats::DensityDomain::default(),
            decreasing: false,
        }
    }
}

#[derive(Debug)]
pub(crate) struct PreparedDensity {
    order: crate::builder::AxisOrder,
    x_range: (f64, f64),
    maximum: f64,
    probability_unit: Option<crate::units::Unit>,
    curves: Vec<DensityCurve>,
    measure: Option<Box<super::distribution_units::Measure>>,
}

/// Group curves, rather than their generated KDE vertices, are the semantic
/// primary marks. The resolved stroke is measured before parent assignment.
pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Density(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Density intrinsic requires root-prepared curves".into()))?;
    if prepared.curves.is_empty() {
        return Err(Error::Render("Density has no retained group curves".into()));
    }
    let line = theme
        .marks
        .get_data_lines()
        .get_density_line()
        .backend_style((0, 0, 0));
    let mut ink = 0.0_f64;
    let mut area = (0.0_f64, 0.0_f64);
    for curve in &prepared.curves {
        ink = ink.max(crate::render::geometry::line_ink_width(&line_style(
            curve.line_alpha,
            line.clone(),
        ))?);
        let next = crate::render::geometry::rectangular_fill_ink_outset(&fill_style(
            curve.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_densities()
                .get_density_area()
                .backend_style((0, 0, 0)),
        ))?;
        area = (area.0.max(next.0), area.1.max(next.1));
    }
    let raw_windows = registered.expect("prepared occurrence").raw_windows();
    Ok((
        if raw_windows[0].is_none() {
            ink.max(area.0)
        } else {
            0.0
        },
        if raw_windows[1].is_none() {
            ink.max(area.1)
        } else {
            0.0
        },
    ))
}

impl PreparedDensity {
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let fill = theme.marks.get_fills().get_densities().get_density_area();
        for curve in &self.curves {
            let unit = AlphaUnit::series(chart, Some(&curve.identity))?;
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Series,
                unit.clone(),
                curve.line_alpha,
                theme
                    .marks
                    .get_data_lines()
                    .get_density_line()
                    .backend_style((0, 0, 0)),
                false,
            )?;
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Series,
                unit,
                curve.fill_alpha,
                fill.backend_style((0, 0, 0)),
                fill.get_outline()
                    .is_some_and(|outline| outline.mapped_width().is_some()),
            )?;
        }
        Ok(())
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<(std::sync::Arc<CategoryColors>, AccentColors), Error> {
        let keys = if let Some(global) = binding.parent.as_deref() {
            crate::data::source::collect_source(
                global.values().map(crate::data::source::copy_source_string),
            )?
        } else {
            let mut observed = Vec::new();
            crate::data::source::reserve_source(&mut observed, self.curves.len())?;

            for curve in &self.curves {
                if let Some(hue) = &curve.identity.hue {
                    observed.push(crate::data::source::copy_source_string(hue)?);
                }
            }
            crate::data::source::source_levels(&observed)?
        };
        let map = binding.resolve(keys.iter().map(String::as_str), theme, resources)?;
        let accent = AccentColors::resolve(
            theme.marks.get_accents(),
            usize::from(self.curves.iter().any(|curve| curve.identity.hue.is_none())),
        )?;
        Ok((map, accent))
    }

    fn curve_color(
        curve: &DensityCurve,
        colors: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<(u8, u8, u8), Error> {
        if let Some(hue) = &curve.identity.hue {
            colors.color(hue)
        } else {
            accent.color(0)
        }
    }
    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.curves.len() as u128
    }

    pub(crate) fn hue_levels(&self) -> impl Iterator<Item = &str> {
        self.curves
            .iter()
            .filter_map(|curve| curve.identity.hue.as_deref())
    }

    pub(crate) fn group_order(
        &self,
        collectives: Option<&[crate::data::CollectivePair]>,
    ) -> Result<Vec<(usize, usize)>, Error> {
        let mut order = crate::data::source::collect_source(self.curves.iter().enumerate().map(
            |(index, curve)| {
                let pairs = collectives.unwrap_or(&[]);

                let key = pairs
                    .iter()
                    .position(|pair| pair == &curve.identity)
                    .unwrap_or(index);
                Ok((key, index))
            },
        ))?;
        crate::data::source::sort_source_by(&mut order, |a, b| (a.0, a.1).cmp(&(b.0, b.1)))?;
        Ok(order)
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[(usize, usize)],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let (colors, accent) = self.resolved_colors(binding, theme, operation)?;
        self.guide_entries_with_colors(chart, theme, order, &colors, &accent)
    }

    fn guide_entries_with_colors(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,

        order: &[(usize, usize)],
        colors: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let mut entries = Vec::new();
        crate::data::source::reserve_source(&mut entries, order.len())?;
        for &(_, index) in order {
            let curve = &self.curves[index];
            if curve.identity.hue.is_none() {
                continue;
            }
            let color = Self::curve_color(curve, colors, accent)?;
            entries.push(
                GuideSourceKey::collective(
                    chart.collective_legend_identity(&curve.identity)?,
                    chart,
                    false,
                )?
                .with_line(
                    theme
                        .marks
                        .get_data_lines()
                        .get_density_line()
                        .backend_style(color),
                    LineRole::DensityLine,
                )
                .with_fill(
                    theme.marks.get_fills().get_densities().get_density_area(),
                    color,
                    FillRole::DensityArea,
                ),
            );
        }
        Ok(entries)
    }

    pub(crate) fn new(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        parent: &crate::orchestrator::registration::ParentOrders,
        shared: Option<&Plan>,
    ) -> Result<Self, Error> {
        Self::new_selected(
            chart,
            data,
            parent.collectives.as_deref().map(Vec::as_slice),
            None,
            shared,
        )
    }

    fn new_selected(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        collectives: Option<&[crate::data::CollectivePair]>,
        group: Option<&crate::data::GroupKey>,
        shared: Option<&Plan>,
    ) -> Result<Self, Error> {
        data.validate_row_source()?;
        let column = chart
            .x_col()
            .ok_or_else(|| Error::Data("density: value column not set".into()))?;
        let measure = super::distribution_units::Measure::new(chart, 0)?;
        let decreasing = measure.as_ref().is_some_and(|m| m.position.is_decreasing());
        let mut prepared =
            prepare_density_for_chart(chart, data, column, collectives, group, decreasing, shared)?;
        prepared.measure = measure;
        if let Some(units) = prepared.measure.as_deref() {
            prepared.x_range = units.position.convert_interval(prepared.x_range)?;
            for curve in &mut prepared.curves {
                units.densities(&curve.grid, &mut curve.densities)?;
                units.grid(&mut curve.grid)?;
                if decreasing {
                    if let Some(values) = &mut curve.cumulative {
                        values.reverse();
                    }
                }
                if let Some(capture) = &mut curve.capture {
                    capture.bandwidth = capture
                        .bandwidth
                        .map(|h| units.bandwidth.convert(h))
                        .transpose()?;
                }
            }
        }
        prepared.order = chart.payload.axis_order;
        if chart.payload.density_domain.cumulative {
            let side = prepared.order.pair([0, 1])[1];
            let probability = crate::units::Unit::parse("1")?;
            if chart
                .source_unit(side)
                .is_some_and(|u| !u.same_representation(&probability))
            {
                return Err(Error::Data(
                    "computed cumulative probability is dimensionless; use a target to change it"
                        .into(),
                ));
            }
            let unit = chart.payload.axes[side]
                .effective_unit()
                .unwrap_or(&probability);
            let converter = probability.converter_to(unit)?;
            for curve in &mut prepared.curves {
                if let Some(values) = &mut curve.cumulative {
                    for y in values {
                        crate::operation::check()?;
                        *y = converter.convert(*y)?;
                    }
                }
            }
            prepared.probability_unit = Some(unit.clone());
        }
        if prepared.measure.is_some() || prepared.probability_unit.is_some() {
            prepared.maximum = maximum_ordinate(&prepared.curves);
        }
        let alpha = chart.prepare_collective_alpha(
            AlphaTarget::Line,
            AlphaUnitKind::Series,
            true,
            data.facet_selector()?,
        )?;
        let fill_alpha = chart.prepare_collective_alpha(
            AlphaTarget::Fill,
            AlphaUnitKind::Series,
            true,
            data.facet_selector()?,
        )?;
        for curve in &mut prepared.curves {
            curve.line_alpha = alpha.collective(chart, &curve.identity)?;
            curve.fill_alpha = fill_alpha.collective(chart, &curve.identity)?;
        }
        chart.validate_categorical_colors(prepared.hue_levels())?;
        Ok(prepared)
    }

    pub(crate) fn mark_ranges(&self) -> [(f64, f64); 2] {
        self.order.pair([self.x_range, (0.0, self.maximum)])
    }

    pub(crate) fn ranges(
        &self,
        windows: [Option<(f64, f64)>; 2],
    ) -> Result<[(f64, f64); 2], Error> {
        let windows = self.order.pair(windows);
        Ok(self.order.pair([
            windows[0].unwrap_or(self.x_range),
            crate::layout::anchored_auto_range((0.0, self.maximum), windows[1], 0.0)?,
        ]))
    }
}

#[derive(Debug)]
pub(crate) struct DensityPayload {
    clip: crate::layout::PixelRect,
    pub(crate) curves: Vec<DensityCurvePayload>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

#[derive(Debug)]
pub(crate) struct DensityCurvePayload {
    pub(crate) fill: Vec<Point2D>,
    segments: Vec<Vec<Point2D>>,
    pub(crate) fill_style: FillStyle,
    line_style: LineStyle,
    group_key: Option<crate::data::GroupKey>,
}

impl DensityPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::ElementRole;
        with_clip(backend, self.clip, |backend| {
            for curve in &self.curves {
                if curve.fill.len() >= 3 {
                    with_mark_tag(
                        backend,
                        &PrimaryMarkTag::role(ElementRole::DensityFill)
                            .with_group(curve.group_key.clone()),
                        |b| b.draw_polygon(&curve.fill, &curve.fill_style),
                    )?;
                }
                with_mark_tag(
                    backend,
                    &PrimaryMarkTag::role(ElementRole::DensityCurve)
                        .with_group(curve.group_key.clone()),
                    |b| {
                        for segment in &curve.segments {
                            b.draw_line(segment, &curve.line_style)?;
                        }
                        Ok(())
                    },
                )?;
            }
            Ok(())
        })
    }
}

pub(crate) fn measure_marks(
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Density(marks) => Some(marks),
        _ => None,
    })
    .ok_or_else(|| {
        Error::Render(
            "Density measurement requires root-prepared semantics for its component".into(),
        )
    })?;
    let theme = request;
    theme.text.prepared_font_environment()?;
    let projection = layout.projection.clone();
    let mut result = project(prepared, layout, context, request)?;
    let raw_windows = context.registered.raw_windows();
    let automatic = [raw_windows[0].is_none(), raw_windows[1].is_none()];
    let mut requests = [None; 2];
    let crate::layout::interior::MarkPayload::Density(payload) = &result.marks.payload else {
        unreachable!("Density selected its own mark payload")
    };
    let mut area = crate::render::geometry::GeometrySnapshot::new();
    for curve in &payload.curves {
        if curve.fill.len() >= 3 {
            area.polygon(&curve.fill, &curve.fill_style, None)?;
        }
        for segment in &curve.segments {
            area.line(segment, &curve.line_style, None)?;
        }
    }
    if let Some(bounds) = area
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let additional = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.mark_ranges(),
            &projection,
            bounds,
            automatic,
            context.fit_scope(),
        )?;
        requests = crate::layout::interior::merge_mark_domain_expansions(requests, additional);
    }
    let marks = std::sync::Arc::get_mut(&mut result.marks)
        .expect("newly selected Density marks have one owner");
    let crate::layout::interior::MarkPayload::Density(payload) = &mut marks.payload else {
        unreachable!("Density selected its own mark payload")
    };
    payload.domain_expansions = requests;
    Ok(result)
}

pub(crate) fn project(
    prepared: &PreparedDensity,
    layout: &Layout,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, Error> {
    let theme = request;
    let data = context.data()?;
    let mut payload = DensityPayload {
        clip: layout.projection.panel_box(),
        curves: Vec::new(),
        domain_expansions: [None; 2],
    };
    crate::data::source::reserve_source(&mut payload.curves, prepared.curves.len())?;
    let order = prepared.group_order(crate::orchestrator::registration::collective_pairs(Some(
        context.registered,
    )))?;
    let (colors, accent) = prepared.resolved_colors(
        context
            .registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        theme,
        data.source_resources(),
    )?;

    let [value, density] = prepared
        .order
        .pair([layout.projection.x_range(), layout.projection.y_range()]);
    for &(_, index) in &order {
        let curve = &prepared.curves[index];
        let visible = visible_curve(curve, value)?;
        if visible.len() < 2 {
            continue;
        }
        let color = PreparedDensity::curve_color(curve, &colors, &accent)?;
        let mut fill = Vec::new();
        crate::data::source::reserve_source(&mut fill, visible.len() + 2)?;
        fill.push((visible[0].0, 0.0));
        fill.extend(visible.iter().copied());
        fill.push((visible[visible.len() - 1].0, 0.0));
        let fill = clip_polygon_y(fill, density)?;
        let group_key = context.registered.source.resolve_mark_group_key(
            curve.identity.hue.as_deref(),
            curve.identity.group.as_deref(),
            None,
        );
        let mut projected = DensityCurvePayload {
            fill: if fill.len() >= 3 {
                project_points(&fill, layout, prepared.order, true)?
            } else {
                Vec::new()
            },
            segments: Vec::new(),
            fill_style: fill_style(
                curve.fill_alpha,
                theme
                    .marks
                    .get_fills()
                    .get_densities()
                    .get_density_area()
                    .backend_style(color),
            ),
            line_style: line_style(
                curve.line_alpha,
                theme
                    .marks
                    .get_data_lines()
                    .get_density_line()
                    .backend_style(color),
            ),
            group_key,
        };
        crate::data::source::reserve_source(&mut projected.segments, visible.len() - 1)?;
        for pair in visible.windows(2) {
            if let Some(segment) = clip_line_y(pair[0], pair[1], density) {
                projected
                    .segments
                    .push(project_points(&segment, layout, prepared.order, false)?);
            }
        }
        payload.curves.push(projected);
    }

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = Some(crate::render::backend::validate_clip_region(payload.clip)?.panel());
    for curve in &payload.curves {
        geometry.polygon(&curve.fill, &curve.fill_style, clip)?;
        for segment in &curve.segments {
            geometry.line(segment, &curve.line_style, clip)?;
        }
    }
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Density(payload),
            geometry,
        })?,
    ))
}

#[cfg(test)]
fn prepare_density(
    data: crate::data::PlotData<'_, '_>,
    value_col: &str,
    group_col: Option<&str>,
    hue_col: Option<&str>,
) -> Result<PreparedDensity, Error> {
    prepare_density_ordered(
        data,
        value_col,
        group_col,
        hue_col,
        None,
        None,
        DensityPolicy::default(),
    )
}

fn density_support(
    samples: &[f64],
    weights: Option<&[f64]>,
    slots: &[usize],
    description: impl Fn() -> String,
    policy: DensityPolicy<'_>,
) -> Result<(f64, f64, f64, Option<f64>), Error> {
    if weights.is_some() && samples.is_empty() {
        return Err(Error::Data(
            format!("density: {} requires positive total weight", description()).into(),
        ));
    }
    if samples.is_empty()
        || (matches!(policy.bandwidth, Bandwidth::Scott | Bandwidth::Silverman)
            && samples.len() < 2)
    {
        return Err(Error::Data(
            format!(
                "density: {} requires at least 2 observations, got {}",
                description(),
                samples.len()
            )
            .into(),
        ));
    }
    let policy_error =
        |message: String| Error::Data(format!("density: {}: {message}", description()).into());
    if !policy.adjust.is_finite() || policy.adjust <= 0.0 {
        return Err(policy_error(format!(
            "adjust must be positive and finite, got {}",
            policy.adjust
        )));
    }
    let context = |error: Error| error.with_prefix(&format!("density: {}", description()));
    let rule = policy.width_rule(samples, slots).map_err(&context)?;
    let (weight_sum, base) = if let Some(weights) = weights {
        let (total, width) =
            crate::stats::distribution::mass_bandwidth(samples, weights, rule).map_err(&context)?;
        (Some(total), width)
    } else {
        (
            None,
            match rule {
                WidthRule::Scott => strict_scott_bandwidth(samples).map_err(&context)?,
                WidthRule::Silverman => strict_silverman_bandwidth(samples).map_err(&context)?,
                WidthRule::Absolute(h) => h,
                WidthRule::Factor(factor) => {
                    crate::stats::distribution::rule_bandwidth(samples, "factor", |_| factor, None)
                        .map_err(&context)?
                }
            },
        )
    };
    let bandwidth = base * policy.adjust;
    if !bandwidth.is_finite() || bandwidth <= 0.0 {
        return Err(policy_error(
            "adjusted bandwidth must remain positive and finite".into(),
        ));
    }
    if let Some((low, high)) = policy.domain.support {
        if !low.is_finite() || !high.is_finite() || low >= high {
            return Err(policy_error(format!(
                "support must be finite and increasing, got [{low}, {high}]"
            )));
        }
        return Ok((low, high, bandwidth, weight_sum));
    }
    if policy.domain.boundary == crate::stats::DensityBoundary::Reflect {
        return Err(policy_error(
            "reflect requires an explicit physical support".into(),
        ));
    }
    if let Some(grid) = policy.grid {
        return Ok((grid[0], grid[grid.len() - 1], bandwidth, weight_sum));
    }
    let (minimum, maximum) = crate::data::min_max(samples.iter().copied(), "density")?;
    let low = minimum - SUPPORT_BANDWIDTHS * bandwidth;
    let high = maximum + SUPPORT_BANDWIDTHS * bandwidth;
    if !low.is_finite() || !high.is_finite() || low >= high {
        return Err(Error::Data(
            format!(
                "density: {} cannot produce finite KDE support",
                description()
            )
            .into(),
        ));
    }
    Ok((low, high, bandwidth, weight_sum))
}

fn supplied_grid(chart: &crate::builder::PlotDescription) -> crate::Result<Option<Vec<f64>>> {
    let crate::input::PlotInput::Density {
        grid: Some(grid), ..
    } = chart.payload.input.as_ref()
    else {
        return Ok(None);
    };
    let nodes = grid.density_points()?;
    let side = chart.payload.axis_order.pair([0, 1])[0];
    let convert = nodes
        .get_unit()
        .map(|unit| {
            let sample_unit = chart.source_unit(side).ok_or_else(|| {
                Error::Data("density: measured grid requires a sample unit".into())
            })?;
            unit.converter_to(sample_unit)
        })
        .transpose()?;
    let points = crate::data::source::collect_source((0..nodes.len()).map(|i| {
        let x = nodes.get(i).flatten().expect("validated grid");
        convert.as_ref().map_or(Ok(x), |c| c.convert(x))
    }))?;
    if points.windows(2).any(|v| v[0] >= v[1]) {
        return Err(Error::Data(
            "density grid collapses or reverses in sample units".into(),
        ));
    }
    if let Some((lo, hi)) = chart.payload.density_domain.support {
        if points[0] < lo || points[points.len() - 1] > hi {
            return Err(Error::Data(
                "density grid points must lie within the declared support".into(),
            ));
        }
    }
    Ok(Some(points))
}

fn prepare_density_for_chart(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    value_col: &str,
    collectives: Option<&[crate::data::CollectivePair]>,
    group: Option<&crate::data::GroupKey>,
    decreasing: bool,
    shared: Option<&Plan>,
) -> Result<PreparedDensity, Error> {
    let grid = supplied_grid(chart)?;
    let trained;
    let plan = if let Some(plan) = shared {
        Some(plan)
    } else {
        trained = Plan::train(chart, Some((data, group)))?;
        trained.as_ref()
    };
    let policy = DensityPolicy {
        plan,
        decreasing,
        ..DensityPolicy::from_chart(chart, grid.as_deref())
    };
    prepare_density_ordered(
        data,
        value_col,
        chart.group_col(),
        chart.hue_col(),
        collectives,
        group.map(|group| (chart, group)),
        policy,
    )
}

// Keep every original member. Only positive-mass observations participate
// in the support, bandwidth and kernel mixture.
struct DensitySample {
    values: Vec<f64>,
    weights: Option<Vec<f64>>,
    callback_slots: Vec<usize>,
}

impl DensitySample {
    fn new(len: usize, weighted: bool) -> crate::Result<Self> {
        let mut values = Vec::new();
        crate::data::source::reserve_source(&mut values, len)?;
        let mut weights = weighted.then(Vec::new);
        if let Some(w) = &mut weights {
            crate::data::source::reserve_source(w, len)?;
        }
        Ok(Self {
            values,
            weights,
            callback_slots: Vec::new(),
        })
    }

    fn include(
        &mut self,
        value: f64,
        slot: usize,
        weight: Option<f64>,
        policy: DensityPolicy<'_>,
    ) -> crate::Result<()> {
        if let Some(w) = weight {
            if w == 0. {
                return Ok(());
            }
            population::push(self.weights.as_mut().expect("weighted sample"), w)?;
        }
        population::push(&mut self.values, value)?;
        if policy.plan.is_none() && policy.bandwidth.custom() {
            population::push(&mut self.callback_slots, slot)?;
        }
        Ok(())
    }

    fn evaluate(
        &self,
        identity: &crate::data::CollectivePair,
        collapsed: bool,
        first: usize,
        slots: Option<Vec<usize>>,
        policy: DensityPolicy<'_>,
    ) -> crate::Result<DensityCurve> {
        use crate::stats::distribution::probability::{Distribution, Evaluation};
        let samples = &self.values;
        let weights = self.weights.as_deref();
        let description = || identity.description(collapsed);
        let (grid, bandwidth, mass, denominator) = if let Some(plan) = policy.plan {
            let (points, bandwidth, mass, denominator) = plan.resolve(first);
            (
                crate::data::source::collect_source(points.iter().copied().map(Ok))?,
                bandwidth,
                mass,
                denominator,
            )
        } else {
            let (low, high, bandwidth, weight_sum) =
                density_support(samples, weights, &self.callback_slots, description, policy)?;
            let grid = if let Some(points) = policy.grid {
                crate::data::source::collect_source(points.iter().copied().map(Ok))?
            } else {
                density_grid(samples, low, high, bandwidth, policy.kernel)
                    .map_err(|error| error.with_prefix(&format!("density: {}", description())))?
            };
            let mass = population::Mass {
                count: samples.len(),
                weight: weight_sum,
            };
            (grid, Some(bandwidth), mass, mass)
        };
        let evaluation = if let Some(h) = bandwidth {
            let share = (mass.value().to_bits() != denominator.value().to_bits())
                .then_some((mass.value(), denominator.value()));
            Distribution {
                weights,
                share,
                support: policy.domain.support,
                boundary: policy.domain.boundary,
                norm: policy.domain.norm,
                cumulative: policy.domain.cumulative,
                decreasing: policy.decreasing,
            }
            .evaluate(samples, &grid, h, policy.kernel)
            .map_err(|error| error.with_prefix(&format!("density: {}", description())))?
        } else {
            let zeros = || crate::data::source::collect_source(grid.iter().map(|_| Ok(0.)));
            Evaluation {
                density: zeros()?,
                cumulative: policy.domain.cumulative.then(zeros).transpose()?,
            }
        };

        Ok(DensityCurve {
            identity: crate::data::source::copy_source_pair(identity)?,
            grid,
            densities: evaluation.density,
            cumulative: evaluation.cumulative,
            line_alpha: None,
            fill_alpha: None,
            capture: slots.map(|slots| DensityCapture {
                denominator,
                bandwidth,
                kernel: policy.kernel.clone(),
                slots,
            }),
        })
    }

    fn gather(
        &mut self,
        data: PlotData<'_, '_>,
        rows: &[crate::data::CollectivePair],
        values: &[f64],
        identity: &crate::data::CollectivePair,
        policy: DensityPolicy<'_>,
        slots: &mut Option<Vec<usize>>,
    ) -> crate::Result<Option<usize>> {
        self.values.clear();
        self.callback_slots.clear();
        if let Some(w) = &mut self.weights {
            w.clear();
        }
        let mut observed = None;
        for (row, (pair, &value)) in rows.iter().zip(values).enumerate() {
            crate::operation::check()?;
            if pair != identity {
                continue;
            }
            let slot = data.row_index(row);
            observed.get_or_insert(slot);
            if let Some(slots) = slots {
                if slots.len() == slots.capacity() {
                    crate::data::source::reserve_source(slots, slots.len().max(1))?;
                }
                slots.push(slot);
            }
            self.include(value, slot, policy.weight(slot)?, policy)?;
        }
        Ok(observed)
    }
}

fn maximum_ordinate(curves: &[DensityCurve]) -> f64 {
    curves
        .iter()
        .flat_map(DensityCurve::ordinates)
        .copied()
        .fold(0., f64::max)
}

fn prepare_density_ordered(
    data: crate::data::PlotData<'_, '_>,
    value_col: &str,
    group_col: Option<&str>,
    hue_col: Option<&str>,
    identity_order: Option<&[crate::data::CollectivePair]>,
    selected: Option<(&crate::builder::PlotDescription, &crate::data::GroupKey)>,
    policy: DensityPolicy<'_>,
) -> Result<PreparedDensity, Error> {
    let values = crate::data::strict_finite_f64(data, value_col, "density")?;
    let channels = crate::data::observed_collectives(data, group_col, hue_col, None, "density")?;
    if channels.rows.len() != values.len() {
        return Err(Error::Data(
            "density: value, graphical group, and hue columns must have equal lengths".into(),
        ));
    }

    let ordered_identities = identity_order.unwrap_or(&channels.identities);
    let mut support_low = f64::INFINITY;
    let mut support_high = f64::NEG_INFINITY;
    let mut curves = Vec::new();
    crate::data::source::reserve_source(&mut curves, ordered_identities.len())?;
    let mut sample = DensitySample::new(values.len(), policy.weights.is_some())?;
    for identity in ordered_identities {
        if let Some((chart, group)) = selected {
            if crate::data::group_key::CollectiveKeys::new(chart, identity)?
                .key()
                .as_ref()
                != Some(group)
            {
                continue;
            }
        }
        let mut slots = data.source_resources().captures_results().then(Vec::new);
        let Some(first) =
            sample.gather(data, &channels.rows, &values, identity, policy, &mut slots)?
        else {
            continue;
        };
        let curve = sample.evaluate(identity, channels.collapsed, first, slots, policy)?;
        support_low = support_low.min(curve.grid[0]);
        support_high = support_high.max(curve.grid[curve.grid.len() - 1]);
        curves.push(curve);
    }
    if curves.is_empty() {
        if let Some((_, selected)) = selected {
            return Err(Error::Data(
                crate::errors::Diagnostic::new(
                    crate::errors::DiagnosticKind::UnknownKey {
                        key: Some(crate::data::RawKey::Tuple(selected.keys().to_vec())),
                    },
                    "density has no result for the selected group",
                )
                .with_context(
                    crate::errors::ErrorContext::new()
                        .with_operation(crate::errors::OperationPhase::Prepare),
                ),
            ));
        }
        return Err(Error::Data(
            "density: value column contains no observations".into(),
        ));
    }
    Ok(PreparedDensity {
        order: crate::builder::AxisOrder::Direct,
        measure: None,
        probability_unit: None,
        x_range: (support_low, support_high),
        maximum: maximum_ordinate(&curves),
        curves,
    })
}

fn visible_curve(curve: &DensityCurve, x_range: (f64, f64)) -> Result<Vec<(f64, f64)>, Error> {
    let first = curve.grid[0];
    let last = curve.grid[curve.grid.len() - 1];
    if x_range.1 < first || x_range.0 > last {
        return Ok(Vec::new());
    }
    let low = x_range.0.max(first);
    let high = x_range.1.min(last);
    let mut visible = Vec::new();
    crate::data::source::reserve_source(&mut visible, curve.grid.len() + 2)?;

    visible.push((low, density_at(curve, low)));
    visible.extend(
        curve
            .grid
            .iter()
            .copied()
            .zip(curve.ordinates().iter().copied())
            .filter(|(x, _)| *x > low && *x < high),
    );
    if high > low {
        visible.push((high, density_at(curve, high)));
    }
    Ok(visible)
}

fn density_at(curve: &DensityCurve, x: f64) -> f64 {
    match curve
        .grid
        .binary_search_by(|coordinate| coordinate.total_cmp(&x))
    {
        Ok(index) => curve.ordinates()[index],
        Err(index) => {
            let left = index.saturating_sub(1);
            let right = index.min(curve.grid.len() - 1);
            let fraction = scaled_fraction(x, curve.grid[left], curve.grid[right]);
            scaled_lerp(curve.ordinates()[left], curve.ordinates()[right], fraction)
        }
    }
}

fn clip_line_y(
    first: (f64, f64),
    second: (f64, f64),
    y_range: (f64, f64),
) -> Option<[(f64, f64); 2]> {
    if (first.1 < y_range.0 && second.1 < y_range.0)
        || (first.1 > y_range.1 && second.1 > y_range.1)
    {
        return None;
    }
    let mut clipped = [first, second];
    if clipped[0].1 < y_range.0 || clipped[0].1 > y_range.1 {
        let boundary = clipped[0].1.clamp(y_range.0, y_range.1);
        let fraction = scaled_fraction(boundary, first.1, second.1);
        clipped[0] = (scaled_lerp(first.0, second.0, fraction), boundary);
    }
    if clipped[1].1 < y_range.0 || clipped[1].1 > y_range.1 {
        let boundary = clipped[1].1.clamp(y_range.0, y_range.1);
        let fraction = scaled_fraction(boundary, first.1, second.1);
        clipped[1] = (scaled_lerp(first.0, second.0, fraction), boundary);
    }
    Some(clipped)
}

fn clip_polygon_y(
    mut polygon: Vec<(f64, f64)>,
    y_range: (f64, f64),
) -> Result<Vec<(f64, f64)>, Error> {
    polygon = clip_polygon_boundary(polygon, y_range.0, true)?;
    clip_polygon_boundary(polygon, y_range.1, false)
}

fn clip_polygon_boundary(
    polygon: Vec<(f64, f64)>,
    boundary: f64,
    keep_above: bool,
) -> Result<Vec<(f64, f64)>, Error> {
    let Some(mut previous) = polygon.last().copied() else {
        return Ok(polygon);
    };
    let mut output = Vec::new();
    let count = polygon
        .len()
        .checked_mul(2)
        .ok_or_else(|| Error::Render("density clip storage overflow".into()))?;
    crate::data::source::reserve_source(&mut output, count)?;

    for current in polygon {
        let previous_inside = if keep_above {
            previous.1 >= boundary
        } else {
            previous.1 <= boundary
        };
        let current_inside = if keep_above {
            current.1 >= boundary
        } else {
            current.1 <= boundary
        };
        if previous_inside != current_inside {
            let fraction = scaled_fraction(boundary, previous.1, current.1);
            output.push((scaled_lerp(previous.0, current.0, fraction), boundary));
        }
        if current_inside {
            output.push(current);
        }
        previous = current;
    }
    Ok(output)
}

fn project_points(
    points: &[(f64, f64)],
    layout: &Layout,
    order: crate::builder::AxisOrder,
    polygon: bool,
) -> Result<Vec<Point2D>, Error> {
    let mut source_extents = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    let mut projected_extents = source_extents;
    let points = crate::data::source::collect_source(points.iter().map(|&(a, b)| {
        let [source_x, source_y] = order.pair([a, b]);
        let (x, y) = layout.projection.project(source_x, source_y);
        for (index, (source, projected)) in [(source_x, x), (source_y, y)].into_iter().enumerate() {
            source_extents[index].0 = source_extents[index].0.min(source);
            source_extents[index].1 = source_extents[index].1.max(source);
            projected_extents[index].0 = projected_extents[index].0.min(projected);
            projected_extents[index].1 = projected_extents[index].1.max(projected);
        }
        if x.is_finite() && y.is_finite() {
            Ok(Point2D::new(x, y))
        } else {
            Err(Error::Data(
                "density: visible curve cannot be projected at this numeric scale".into(),
            ))
        }
    }))?;
    // A filled density needs both extents. A line only requires distinct points,
    // not a positive extent on each axis (horizontal/vertical lines are valid).
    if polygon || points.first() == points.last() {
        for (index, axis) in [
            crate::layout::AxisSide::Bottom,
            crate::layout::AxisSide::Left,
        ]
        .into_iter()
        .enumerate()
        {
            layout.projection.validate_span(
                axis,
                source_extents[index],
                projected_extents[index],
                source_extents[index].0 < source_extents[index].1,
                if polygon {
                    "density polygon"
                } else {
                    "density line"
                },
            )?;
        }
    }
    Ok(points)
}

fn scaled_fraction(value: f64, first: f64, second: f64) -> f64 {
    let scale = value
        .abs()
        .max(first.abs())
        .max(second.abs())
        .max(f64::MIN_POSITIVE);
    (value / scale - first / scale) / (second / scale - first / scale)
}

fn scaled_lerp(first: f64, second: f64, fraction: f64) -> f64 {
    if fraction <= 0. {
        return first;
    }
    if fraction >= 1. {
        return second;
    }
    let scale = first.abs().max(second.abs()).max(f64::MIN_POSITIVE);
    ((first / scale) * (1.0 - fraction) + (second / scale) * fraction) * scale
}

fn scaled_difference_ratio(high: f64, low: f64, denominator: f64) -> f64 {
    let scale = high.abs().max(low.abs()).max(f64::MIN_POSITIVE);
    ((high / scale - low / scale) / denominator) * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::{CategoryValues, NumericValues};

    struct DensityValues {
        values: NumericValues,
        group: Option<CategoryValues>,
    }

    fn density_values(values: &[f64], labels: Option<&[&str]>) -> DensityValues {
        DensityValues {
            values: NumericValues::new("value", values.iter().copied()),
            group: labels
                .map(|labels| CategoryValues::new("group", labels.iter().copied()).unwrap()),
        }
    }

    fn prepare_values(
        data: &DensityValues,
        grouped: bool,
        hued: bool,
    ) -> Result<PreparedDensity, Error> {
        let mut plot = Plot::density(data.values.clone());
        if grouped {
            plot = plot.group(data.group.as_ref().unwrap().clone());
        }
        if hued {
            plot = plot.hue(data.group.as_ref().unwrap().clone());
        }
        let plot = plot.erase();
        crate::data::with_source_data_for_test(
            &plot,
            &crate::font::canonical::OperationContext::new(),
            crate::orchestrator::registration::RowSelection::Full,
            |data| {
                prepare_density(
                    data,
                    crate::data::X,
                    grouped.then_some(crate::data::GROUP),
                    hued.then_some(crate::data::HUE),
                )
            },
        )?
    }

    #[test]
    fn separated_groups_use_local_bandwidth_resolving_grids_without_bridge() {
        let data = density_values(
            &[0.0, 0.01, 0.02, 100.0, 110.0, 120.0],
            Some(&["sharp", "sharp", "sharp", "broad", "broad", "broad"]),
        );

        let prepared = prepare_values(&data, true, true).unwrap();
        let sharp = &prepared.curves[0];
        let broad = &prepared.curves[1];

        assert!(sharp.grid[sharp.grid.len() - 1] < broad.grid[0]);
        assert!((curve_integral(sharp) - 1.0).abs() < 0.01);
        assert!((curve_integral(broad) - 1.0).abs() < 0.01);
        assert!(!(sharp.grid[1] - sharp.grid[0])
            .total_cmp(&(broad.grid[1] - broad.grid[0]))
            .is_eq());
    }

    fn curve_integral(curve: &DensityCurve) -> f64 {
        curve
            .grid
            .windows(2)
            .zip(curve.densities.windows(2))
            .map(|(x, y)| (x[1] - x[0]) * (y[0] + y[1]) / 2.0)
            .sum()
    }

    #[test]
    fn absolute_bandwidth_bypasses_scale_estimation_but_must_remain_positive() -> Result<(), Error>
    {
        let support = |values: &[f64], bandwidth, adjust| {
            density_support(
                values,
                None,
                &[],
                || "sample".into(),
                DensityPolicy {
                    bandwidth: &bandwidth,
                    adjust,
                    ..DensityPolicy::default()
                },
            )
            .map(|(a, b, h, _)| (a, b, h))
        };
        assert_eq!(
            support(&[5.], Bandwidth::Absolute(2.), 1.5)?,
            (-4., 14., 3.)
        );
        assert_eq!(
            support(&[5., 5.], Bandwidth::Absolute(1.), 1.)?,
            (2., 8., 1.)
        );
        assert!(support(&[5., 5.], Bandwidth::Scott, 1.).is_err());
        assert!(support(&[5.], Bandwidth::Silverman, 1.).is_err());
        for invalid in [0., -1., f64::NAN, f64::INFINITY] {
            assert!(support(&[5.], Bandwidth::Absolute(invalid), 1.).is_err());
            assert!(support(&[5.], Bandwidth::Absolute(1.), invalid).is_err());
        }
        assert!(support(&[0.], Bandwidth::Absolute(f64::MAX), 2.).is_err());
        Ok(())
    }

    #[test]
    fn bandwidth_function_receives_aligned_positive_mass_before_adjustment() -> crate::Result<()> {
        use crate::data::{GroupDimension, RawKey, SourceRows};
        let width = Bandwidth::factor_function(|group| {
            assert_eq!(group.category(), None);
            assert_eq!(
                group.dimension(GroupDimension::Hue),
                Some(&RawKey::from("a"))
            );
            assert_eq!(group.slots(), [0, 2]);
            assert_eq!(group.row_ids(), Some([41, 7].as_slice()));
            assert_eq!(group.values(), [2., 6.]);
            let weights = group.weights().unwrap().get_numeric().unwrap();
            assert_eq!(weights.iter().collect::<Vec<_>>(), [Some(1.), Some(3.)]);
            Ok(0.5)
        });
        let plot = Plot::density(NumericValues::new("value", [2., 300., 6.]))
            .weights(NumericValues::new("w", [1., 0., 3.]))?
            .source_rows(SourceRows::new([41, 20, 7])?)
            .hue(CategoryValues::new("arm", ["a"; 3])?)
            .bandwidth(width)
            .adjust(1.5);
        let policy = DensityPolicy::from_chart(plot.description(), None);
        let mut sample = DensitySample::new(3, true)?;
        for (i, v) in [2., 300., 6.].into_iter().enumerate() {
            sample.include(v, i, policy.weight(i)?, policy)?;
        }
        let (_, _, h, mass) = density_support(
            &sample.values,
            sample.weights.as_deref(),
            &sample.callback_slots,
            || "arm a".into(),
            policy,
        )?;
        assert_eq!(mass, Some(4.));
        assert!((h - 0.75 * 8_f64.sqrt()).abs() < 1e-14);
        Ok(())
    }

    #[test]
    fn narrow_kernels_keep_both_peaks_and_no_mass_across_long_gaps() -> Result<(), Error> {
        let values = [1000., 0.];
        let h = 0.01;
        // An authored interval may begin in a gap or extend far beyond
        // the observed data. Excluded observations must not extend its grid.
        let clipped = density_grid(&values, 50., 3000., h, &Kernel::Triangular)?;
        assert_eq!((clipped[0], clipped.last().copied()), (50., Some(3000.)));
        assert!(clipped.iter().any(|v| (*v - 1000.).abs() < h / 10.));
        for kernel in [Kernel::Triangular, Kernel::Gaussian] {
            let grid = density_grid(&values, -0.03, 1000.03, h, &kernel)?;
            assert!((MIN_GRID_POINTS..=MAX_GRID_POINTS).contains(&grid.len()));
            let y = crate::stats::distribution::density_kde(&values, &grid, h, &kernel)?;
            let mut masses = [0., 0.];
            for (x, d) in grid.windows(2).zip(y.windows(2)) {
                let area = (x[1] - x[0]) * (d[0] + d[1]) * 0.5;
                if x[0] < 500. && x[1] > 500. {
                    assert_eq!(area.to_bits(), 0_f64.to_bits());
                }
                masses[usize::from(x[0] > 500.)] += area;
            }
            assert!(
                masses.iter().all(|mass| (mass - 0.5).abs() < 0.002),
                "{masses:?}"
            );
        }
        Ok(())
    }
}
