//! Standalone one-dimensional kernel density plots.

#![allow(clippy::cast_precision_loss)]

use crate::alpha::{
    marks::{fill_style, line_style},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::data::PlotData;
use crate::Error;

use super::kde::{DensitySample, WidthFit};
use crate::decorations::legend::source::{FillRole, LineRole};
use crate::decorations::legend::GuideSourceKey;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D};
use crate::spec::PlotMeasureContext;
use crate::stats::{Bandwidth, Kernel};
use crate::theme::{AccentColors, CategoryColors};
#[cfg(test)]
use crate::Plot;

use super::kde::grid::{density_grid, SUPPORT_BANDWIDTHS};
mod layer;
pub(crate) use layer::LayerPlan;
mod placement;
mod population;
mod projection;
pub(crate) use population::Plan;
pub(crate) mod result;
pub use result::DensityResult;

#[derive(Debug)]
struct DensityCurve {
    identity: crate::data::CollectivePair,
    grid: Vec<f64>,
    densities: Vec<f64>,
    cumulative: Option<Vec<f64>>,
    line_alpha: Option<ResolvedAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
    capture: Option<DensityCapture>,
    // Empty for independent curves; None denotes an undefined group share.
    bands: Vec<Option<(f64, f64)>>,
}

impl DensityCurve {
    fn ordinates(&self) -> &[f64] {
        self.cumulative.as_deref().unwrap_or(&self.densities)
    }
}

#[derive(Debug)]
struct DensityCapture {
    denominator: Option<population::Mass>,
    bandwidth: Option<f64>,
    kernel: Option<Kernel>,
    slots: Vec<usize>,
    per_node_members: bool,
}

#[derive(Clone, Copy)]
struct DensityPolicy<'a> {
    fit: WidthFit<'a>,
    grid: Option<&'a [f64]>,
    plan: Option<&'a Plan>,
    kernel: &'a Kernel,
    domain: crate::stats::DensityDomain,
    decreasing: bool,
}

impl<'a> DensityPolicy<'a> {
    fn from_chart(chart: &'a crate::builder::PlotDescription, grid: Option<&'a [f64]>) -> Self {
        Self {
            grid,
            fit: WidthFit::axis(chart, 0),
            kernel: chart.density_kernel_spec(),
            domain: chart.payload.density_domain,
            decreasing: false,
            plan: None,
        }
    }

    fn capture_slots(self) -> bool {
        self.plan.is_none() && self.fit.bandwidth.custom()
    }
}

impl Default for DensityPolicy<'_> {
    fn default() -> Self {
        Self {
            kernel: &Kernel::Gaussian,
            fit: WidthFit::default(),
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

#[derive(Clone, Copy)]
enum Curves<'a> {
    All(Option<&'a [crate::data::CollectivePair]>),
    One(
        &'a crate::elements::ElementRef,
        Option<&'a crate::data::GroupKey>,
    ),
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
        let map = binding.resolve(self.hue_levels(), theme, resources)?;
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

    pub(crate) fn hue_levels(&self) -> impl Iterator<Item = &str> + Clone {
        crate::data::CollectivePair::hue_levels(self.curves.iter().map(|c| &c.identity))
    }

    pub(crate) fn group_order(
        &self,
        collectives: Option<&[crate::data::CollectivePair]>,
    ) -> Result<Vec<(usize, usize)>, Error> {
        crate::data::CollectivePair::order(self.curves.iter().map(|s| &s.identity), collectives)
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
        parent: Option<&[crate::data::CollectivePair]>,
        shared: Option<&Plan>,
    ) -> Result<Self, Error> {
        Self::new_selected(chart, data, Curves::All(parent), shared)
    }

    fn new_selected(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        curves: Curves<'_>,
        shared: Option<&Plan>,
    ) -> Result<Self, Error> {
        data.validate_row_source()?;
        let measure = super::distribution_units::Measure::new(chart, 0)?;
        let decreasing = measure.as_ref().is_some_and(|m| m.position.is_decreasing());
        let placement = chart
            .density_placement()?
            .filter(|_| matches!(curves, Curves::All(_)));
        let mut prepared = if chart.is_supplied_density() {
            prepare_supplied_density_for_chart(chart, data, curves, measure.as_deref())?
        } else {
            let column = chart
                .x_col()
                .ok_or_else(|| Error::Data("density: value column not set".into()))?;
            prepare_density_for_chart(chart, data, column, curves, decreasing, shared)?
        };
        if placement.is_some() {
            prepared.check_grids(chart)?;
        }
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
                    if let Some(capture) = &mut curve.capture {
                        if capture.per_node_members {
                            capture.slots.reverse();
                        }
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
                .filter(|_| !chart.payload.position.fills())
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
        if let Some(mode) = placement {
            prepared.stack_curves(chart, mode)?;
        } else if prepared.measure.is_some() || prepared.probability_unit.is_some() {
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
    fills: Vec<Vec<Point2D>>,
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
                for fill in &curve.fills {
                    with_mark_tag(
                        backend,
                        &PrimaryMarkTag::role(ElementRole::DensityFill)
                            .with_group(curve.group_key.clone()),
                        |b| b.draw_polygon(fill, &curve.fill_style),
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
        for fill in &curve.fills {
            area.polygon(fill, &curve.fill_style, None)?;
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

    for &(_, index) in &order {
        let curve = &prepared.curves[index];
        let color = PreparedDensity::curve_color(curve, &colors, &accent)?;
        let group_key = crate::data::group_key::CollectiveKeys::new(
            context.registered.source,
            &curve.identity,
        )?
        .key();
        let mut projected = DensityCurvePayload {
            fills: Vec::new(),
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
        projected.project(curve, layout, prepared.order)?;
        if projected.fills.is_empty() && projected.segments.is_empty() {
            continue;
        }
        payload.curves.push(projected);
    }

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = Some(crate::render::backend::validate_clip_region(payload.clip)?.panel());
    for curve in &payload.curves {
        for fill in &curve.fills {
            geometry.polygon(fill, &curve.fill_style, clip)?;
        }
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
    let channels = crate::data::observed_collectives(data, group_col, hue_col, None, "density")?;
    prepare_density_ordered(
        data,
        value_col,
        &channels,
        &channels.identities,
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
        || (matches!(
            policy.fit.bandwidth,
            Bandwidth::Scott | Bandwidth::Silverman
        ) && samples.len() < 2)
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
    let (weight_sum, bandwidth) = policy
        .fit
        .estimate(samples, weights, slots.iter().copied())
        .map_err(|error| error.with_prefix(&format!("density: {}", description())))?;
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
    let side = chart.payload.axis_order.pair([0, 1])[0];
    grid_coordinates(grid, chart.source_unit(side), chart.payload.density_domain).map(Some)
}

fn grid_coordinates(
    grid: &crate::data::EvaluationGrid,
    source_unit: Option<&crate::units::Unit>,
    domain: crate::stats::DensityDomain,
) -> crate::Result<Vec<f64>> {
    let nodes = grid.density_points()?;
    let convert = nodes
        .get_unit()
        .map(|unit| {
            let sample_unit = source_unit.ok_or_else(|| {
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
    if let Some((lo, hi)) = domain.support {
        if points[0] < lo || points[points.len() - 1] > hi {
            return Err(Error::Data(
                "density grid points must lie within the declared support".into(),
            ));
        }
    }
    Ok(points)
}

struct SuppliedGroupBuilder {
    grid: Vec<f64>,
    densities: Vec<f64>,
    slots: Option<Vec<usize>>,
}

impl SuppliedGroupBuilder {
    fn new(capture_results: bool) -> Self {
        Self {
            grid: Vec::new(),
            densities: Vec::new(),
            slots: capture_results.then(Vec::new),
        }
    }

    fn push(
        &mut self,
        identity: &crate::data::CollectivePair,
        collapsed: bool,
        x: f64,
        y: f64,
        slot: usize,
        source_row: impl std::fmt::Display,
    ) -> Result<(), Error> {
        if let Some(&previous) = self.grid.last() {
            if x <= previous {
                return Err(Error::Data(format!(
                    "density_curve: {} requires strictly increasing x coordinates, got {} followed by {} at source row {}",
                    identity.description(collapsed),
                    previous,
                    x,
                    source_row,
                ).into()));
            }
        }
        if y < 0.0 {
            return Err(Error::Data(
                format!(
                    "density_curve: {} requires non-negative densities, got {} at source row {}",
                    identity.description(collapsed),
                    y,
                    source_row,
                )
                .into(),
            ));
        }
        crate::data::source::push_source(&mut self.grid, x)?;
        crate::data::source::push_source(&mut self.densities, y)?;
        if let Some(slots) = &mut self.slots {
            crate::data::source::push_source(slots, slot)?;
        }
        Ok(())
    }

    fn finish(
        self,
        identity: &crate::data::CollectivePair,
        collapsed: bool,
    ) -> Result<DensityCurve, Error> {
        if self.grid.len() < 2 {
            return Err(Error::Data(
                format!(
                    "density_curve: {} requires at least 2 points, got {}",
                    identity.description(collapsed),
                    self.grid.len(),
                )
                .into(),
            ));
        }
        Ok(DensityCurve {
            identity: crate::data::source::copy_source_pair(identity)?,
            grid: self.grid,
            densities: self.densities,
            cumulative: None,
            line_alpha: None,
            fill_alpha: None,
            bands: Vec::new(),
            capture: self.slots.map(|slots| DensityCapture {
                denominator: None,
                bandwidth: None,
                kernel: None,
                slots,
                per_node_members: true,
            }),
        })
    }
}

fn collect_supplied_curves(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    channels: &crate::data::ObservedCollectives,
    xs: &[f64],
    ys: &[f64],
    curves: Curves<'_>,
) -> Result<Vec<DensityCurve>, Error> {
    let capture_results = data.source_resources().captures_results();
    match curves {
        Curves::One(owner, group) => {
            let index =
                crate::data::group_key::resolve_group(chart, owner, &channels.identities, group)?;
            let selected = &channels.identities[index];
            let mut builder = SuppliedGroupBuilder::new(capture_results);
            for (row, ((pair, &x), &y)) in channels.rows.iter().zip(xs).zip(ys).enumerate() {
                crate::operation::check()?;
                if pair != selected {
                    continue;
                }
                builder.push(
                    selected,
                    channels.collapsed,
                    x,
                    y,
                    data.row_index(row),
                    data.source_row(row),
                )?;
            }
            if builder.grid.is_empty() {
                return Ok(Vec::new());
            }
            Ok(vec![builder.finish(selected, channels.collapsed)?])
        }
        Curves::All(parent) => {
            let local_count = channels.identities.len();
            let mut local_index = std::collections::HashMap::new();
            local_index.try_reserve(local_count).map_err(|_| {
                Error::Render("density_curve: out of memory reserving group index".into())
            })?;
            let mut builders = Vec::new();
            crate::data::source::reserve_source(&mut builders, local_count)?;
            for (index, identity) in channels.identities.iter().enumerate() {
                crate::operation::check()?;
                local_index.insert(identity, index);
                builders.push(Some(SuppliedGroupBuilder::new(capture_results)));
            }
            for (row, ((pair, &x), &y)) in channels.rows.iter().zip(xs).zip(ys).enumerate() {
                crate::operation::check()?;
                let &index = local_index.get(pair).expect("observed panel collective");
                let builder = builders[index].as_mut().expect("allocated panel builder");
                builder.push(
                    pair,
                    channels.collapsed,
                    x,
                    y,
                    data.row_index(row),
                    data.source_row(row),
                )?;
            }
            let mut curves_out = Vec::new();
            crate::data::source::reserve_source(&mut curves_out, local_count)?;
            let ordered = parent.unwrap_or(&channels.identities);
            for identity in ordered {
                crate::operation::check()?;
                let Some(&index) = local_index.get(identity) else {
                    continue;
                };
                let Some(builder) = builders[index].take() else {
                    continue;
                };
                if builder.grid.is_empty() {
                    continue;
                }
                curves_out.push(builder.finish(identity, channels.collapsed)?);
            }
            Ok(curves_out)
        }
    }
}

fn prepare_supplied_density_for_chart(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    curves: Curves<'_>,
    measure: Option<&super::distribution_units::Measure>,
) -> Result<PreparedDensity, Error> {
    let x_col = chart
        .x_col()
        .ok_or_else(|| Error::Data("density_curve: x column not set".into()))?;
    let y_col = chart
        .y_col()
        .ok_or_else(|| Error::Data("density_curve: density column not set".into()))?;
    let channels = crate::data::observed_collectives(
        data,
        chart.group_col(),
        chart.hue_col(),
        None,
        "density_curve",
    )?;
    let xs = crate::data::strict_finite_f64(data, x_col, "density_curve")?;
    let ys = crate::data::strict_finite_f64(data, y_col, "density_curve")?;
    if channels.rows.len() != xs.len() || xs.len() != ys.len() {
        return Err(Error::Data(
            "density_curve: x, density, graphical group, and hue columns must have equal lengths"
                .into(),
        ));
    }
    let y_side = chart.payload.axis_order.pair([0, 1])[1];
    let (_, density_col) = chart
        .supplied_density_curve()
        .expect("supplied density curve");
    let declared_y = density_col.get_unit().or_else(|| chart.source_unit(y_side));
    if measure.is_none()
        && (declared_y.is_some() || chart.payload.axes[y_side].effective_unit().is_some())
    {
        return Err(Error::Data(
            "density_curve: a measured density requires a position unit".into(),
        ));
    }

    let curves_out = collect_supplied_curves(chart, data, &channels, &xs, &ys, curves)?;
    if curves_out.is_empty() {
        return Err(Error::Data(
            "density_curve: x and density columns contain no points".into(),
        ));
    }
    let mut support_low = f64::INFINITY;
    let mut support_high = f64::NEG_INFINITY;
    for curve in &curves_out {
        support_low = support_low.min(curve.grid[0]);
        support_high = support_high.max(curve.grid[curve.grid.len() - 1]);
    }
    Ok(PreparedDensity {
        order: crate::builder::AxisOrder::Direct,
        measure: None,
        probability_unit: None,
        x_range: (support_low, support_high),
        maximum: maximum_ordinate(&curves_out),
        curves: curves_out,
    })
}

fn prepare_density_for_chart(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    value_col: &str,
    curves: Curves<'_>,
    decreasing: bool,
    shared: Option<&Plan>,
) -> Result<PreparedDensity, Error> {
    let channels = crate::data::observed_collectives(
        data,
        chart.group_col(),
        chart.hue_col(),
        None,
        "density",
    )?;
    let (order, slot) = match curves {
        Curves::All(parent) => (parent.unwrap_or(&channels.identities), None),
        Curves::One(owner, group) => {
            let index =
                crate::data::group_key::resolve_group(chart, owner, &channels.identities, group)?;
            let identity = &channels.identities[index];
            let first = crate::data::source::source_position(&channels.rows, |row| row == identity)
                .expect("a selected density group was observed in this panel");
            (std::slice::from_ref(identity), Some(data.row_index(first)))
        }
    };
    let grid = supplied_grid(chart)?;
    let trained;
    let plan = if let Some(plan) = shared {
        Some(plan)
    } else {
        trained = Plan::train(chart, slot)?;
        trained.as_ref()
    };
    let policy = DensityPolicy {
        plan,
        decreasing,
        ..DensityPolicy::from_chart(chart, grid.as_deref())
    };
    prepare_density_ordered(data, value_col, &channels, order, policy)
}

struct DensityNodes {
    grid: Vec<f64>,
    densities: Vec<f64>,
    cumulative: Option<Vec<f64>>,
    bandwidth: Option<f64>,
    denominator: population::Mass,
}

impl DensitySample {
    fn evaluate(
        &self,
        identity: &crate::data::CollectivePair,
        collapsed: bool,
        first: usize,
        slots: Option<Vec<usize>>,
        policy: DensityPolicy<'_>,
    ) -> crate::Result<DensityCurve> {
        let nodes = self.nodes(first, || identity.description(collapsed), policy)?;
        Ok(DensityCurve {
            identity: crate::data::source::copy_source_pair(identity)?,
            grid: nodes.grid,
            densities: nodes.densities,
            cumulative: nodes.cumulative,
            line_alpha: None,
            fill_alpha: None,
            bands: Vec::new(),
            capture: slots.map(|slots| DensityCapture {
                denominator: Some(nodes.denominator),
                bandwidth: nodes.bandwidth,
                kernel: Some(policy.kernel.clone()),
                slots,
                per_node_members: false,
            }),
        })
    }

    fn nodes(
        &self,
        first: usize,
        description: impl Fn() -> String,
        policy: DensityPolicy<'_>,
    ) -> crate::Result<DensityNodes> {
        use crate::stats::distribution::probability::{Distribution, Evaluation};
        let samples = &self.values;
        let weights = self.weights.as_deref();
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
                density_support(samples, weights, &self.callback_slots, &description, policy)?;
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

        Ok(DensityNodes {
            grid,
            densities: evaluation.density,
            cumulative: evaluation.cumulative,
            denominator,
            bandwidth,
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
            self.include(
                value,
                slot,
                policy.fit.weight(slot)?,
                policy.capture_slots(),
            )?;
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
    channels: &crate::data::ObservedCollectives,
    ordered_identities: &[crate::data::CollectivePair],
    policy: DensityPolicy<'_>,
) -> Result<PreparedDensity, Error> {
    let values = crate::data::strict_finite_f64(data, value_col, "density")?;
    if channels.rows.len() != values.len() {
        return Err(Error::Data(
            "density: value, graphical group, and hue columns must have equal lengths".into(),
        ));
    }

    let mut support_low = f64::INFINITY;
    let mut support_high = f64::NEG_INFINITY;
    let mut curves = Vec::new();
    crate::data::source::reserve_source(&mut curves, ordered_identities.len())?;
    let mut sample = DensitySample::new(values.len(), policy.fit.weighted())?;
    for identity in ordered_identities {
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
}
