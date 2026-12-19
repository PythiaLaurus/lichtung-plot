use crate::alpha::{
    marks::{fill_style, line_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::Error;

use crate::builder::PlotDescription;
use crate::decorations::legend::source::{FillRole, PointRole};
use crate::decorations::legend::GuideSourceKey;
use crate::geometry::{category_value, finite};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::plots::categorical_distribution::DistributionPayload;
use crate::render::backend::Point2D;
use crate::spec::PlotMeasureContext;
use crate::theme::CategoryColors;

#[derive(Debug)]
pub(crate) struct PreparedRaincloud {
    pub(super) geometry: Box<crate::plots::RaincloudGeometry>,
    pub(crate) range: (f64, f64),
    groups: Vec<PreparedRaincloudGroup>,
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let crate::plots::categorical_distribution::PreparedDistribution::Supplied(prepared) =
        crate::plots::categorical_distribution::retained(
            registered.map(|registered| registered.family.as_ref()),
        )?
    else {
        return Err(Error::Render(
            "supplied Raincloud intrinsic requires retained groups".into(),
        ));
    };
    let categories = &registered
        .expect("prepared supplied Raincloud occurrence")
        .axes
        .categories(0)
        .expect("prepared distribution categories")
        .raw;
    if prepared.groups.is_empty() || prepared.groups.len() != categories.len() {
        return Err(Error::Render(
            "supplied Raincloud groups and category slots differ".into(),
        ));
    }

    let width = 0.8_f64;
    let cloud_style = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_violin_body()
        .backend_style((0, 0, 0));
    let mut cloud: Option<crate::render::geometry::GeometryBox> = None;
    let mut cloud_numeric = 0.0_f64;
    let box_style = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_inner_summary()
        .backend_style();
    let box_ink = crate::render::geometry::rectangular_fill_ink_bounds(&box_style)?;
    let (_, box_numeric) = crate::render::geometry::rectangular_fill_ink_outset(&box_style)?;
    let mut median_ink: Option<crate::render::geometry::GeometryBox> = None;
    for group in &prepared.groups {
        let cloud_style = fill_style(group.fill_alpha, cloud_style.clone());
        let next = crate::render::geometry::rectangular_fill_ink_bounds(&cloud_style)?;
        cloud = match (cloud, next) {
            (Some(current), Some(next)) => Some(current.union(next)),
            (current, next) => current.or(next),
        };
        cloud_numeric = cloud_numeric
            .max(crate::render::geometry::rectangular_fill_ink_outset(&cloud_style)?.1);
        let next = crate::render::geometry::line_ink_bounds(&line_style(
            group.line_alpha,
            theme
                .marks
                .get_strokes()
                .get_summaries()
                .get_median()
                .backend_style(),
        ))?;
        median_ink = match (median_ink, next) {
            (Some(current), Some(next)) => Some(current.union(next)),
            (current, next) => current.or(next),
        };
    }
    let median = median_ink.map_or(0.0, |ink| ink.top - ink.bottom);
    let point =
        chart.distribution_point_style(theme.marks.get_points().get_mandatory_strip(), (0, 0, 0));
    let point = crate::alpha::marks::point_ink(
        &point,
        prepared.groups.iter().flat_map(|group| {
            group
                .points
                .iter()
                .zip(&group.alphas)
                .map(|(point, &alpha)| (0.0, point.0, alpha))
        }),
    )?;
    let point_numeric = point.map_or(0.0, |ink| ink.dimensions().1);
    let mut pitch =
        crate::plots::violin::raincloud_strip_pitch(theme, width, point.map(|ink| ink.bounds))?
            .max((1.0 / 1024.0) / (0.4 * width))
            .max((1.0 / 1024.0) / (0.16 * width));
    if let Some(ink) = cloud {
        pitch = pitch.max((-ink.left).max(0.0) / (0.5 - 0.5 * width));
        pitch = pitch.max(ink.right.max(0.0) / (0.5 + 0.1 * width));
    }
    if let Some(ink) = box_ink {
        pitch = pitch.max((-ink.left).max(0.0) / (0.5 - 0.06 * width));
        pitch = pitch.max(ink.right.max(0.0) / (0.5 - 0.10 * width));
    }
    if let Some(ink) = median_ink {
        pitch = pitch.max((-ink.left).max(0.0) / (0.5 - 0.06 * width));
        pitch = pitch.max(ink.right.max(0.0) / (0.5 - 0.10 * width));
    }
    let category_count = u32::try_from(categories.len()).map_err(|_| {
        Error::Render("supplied Raincloud category count exceeds spatial range".into())
    })?;
    let category_span = pitch * f64::from(category_count);
    if !category_span.is_finite() {
        return Err(Error::Render(
            "supplied Raincloud hard pitch overflowed".into(),
        ));
    }
    let numeric = cloud_numeric
        .max(box_numeric)
        .max(median)
        .max(point_numeric);
    Ok((
        category_span,
        if registered.expect("prepared occurrence").raw_windows()[1].is_none() {
            numeric
        } else {
            0.0
        },
    ))
}

impl PreparedRaincloud {
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let input = chart.raincloud_geometry_input().ok_or_else(|| {
            Error::Render("supplied Raincloud alpha guide has no dimensions".into())
        })?;
        let fill = theme.marks.get_fills().get_bodies().get_violin_body();
        let point = chart
            .distribution_point_style(theme.marks.get_points().get_mandatory_strip(), (0, 0, 0));
        for group in &self.groups {
            let category = (
                input.data.category_dimension.as_str(),
                group.category.as_str(),
            );
            let unit = if let Some(hue) = input
                .data
                .hue_dimension
                .as_deref()
                .zip(group.hue.as_deref())
            {
                AlphaUnit::keyed(&[category, hue])?
            } else {
                AlphaUnit::keyed(&[category])?
            };
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Aggregate,
                unit.clone(),
                group.fill_alpha,
                fill.backend_style((0, 0, 0)),
                fill.get_outline()
                    .is_some_and(|outline| outline.mapped_width().is_some()),
            )?;
            guide.line(
                AlphaGlyphRole::Median,
                AlphaUnitKind::Aggregate,
                unit,
                group.line_alpha,
                theme
                    .marks
                    .get_strokes()
                    .get_summaries()
                    .get_median()
                    .backend_style(),
                false,
            )?;
            for &alpha in &group.alphas {
                guide.point(AlphaGlyphRole::MandatoryStrip, alpha, point.clone(), false)?;
            }
        }
        Ok(())
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.groups.len() as u128
    }
}

pub(crate) fn guide_entries(
    chart: &crate::builder::PlotDescription,
    binding: &crate::orchestrator::registration::CategoricalBinding,
    theme: &crate::theme::ResolvedTheme,

    colors: &CategoryColors,
) -> Result<Vec<GuideSourceKey>, Error> {
    crate::data::source::collect_source(binding.local_values().map(|hue| {
        let color = colors.color(hue)?;
        Ok(GuideSourceKey::hue_only(chart.point_legend_identity(hue)?)?
            .with_point(
                chart.distribution_point_style(
                    theme.marks.get_points().get_mandatory_strip(),
                    color,
                ),
                PointRole::MandatoryStrip,
            )
            .with_fill(
                theme.marks.get_fills().get_bodies().get_violin_body(),
                color,
                FillRole::ViolinBody,
            ))
    }))
}

#[derive(Debug)]
struct PreparedRaincloudGroup {
    category: String,
    hue: Option<String>,
    density: Vec<(f64, f64)>,
    q1: f64,
    median: f64,
    q3: f64,
    points: Vec<(f64, f64)>,
    alphas: Vec<ObservationAlpha>,
    line_alpha: Option<ResolvedAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
}

fn supplied_geometry(
    chart: &crate::builder::PlotDescription,
) -> crate::Result<crate::plots::RaincloudGeometry> {
    let mut geometry = chart
        .raincloud_geometry_input()
        .ok_or_else(|| Error::Render("raincloud requires supplied geometry".into()))?
        .clone();
    let position = chart.distribution_position(1)?;
    let Some(position) = position else {
        if [
            geometry.q1(),
            geometry.median(),
            geometry.q3(),
            geometry.point_y(),
        ]
        .iter()
        .any(|v| v.get_unit().is_some())
        {
            return Err(Error::Data(
                "raincloud support requires a measurement unit".into(),
            ));
        }
        if geometry.normalized_width().get_unit().is_some()
            || geometry.normalized_strip().get_unit().is_some()
        {
            normalize_fractions(std::sync::Arc::make_mut(&mut geometry.data))?;
        }
        return Ok(geometry);
    };
    let data = std::sync::Arc::make_mut(&mut geometry.data);
    for column in [
        &mut data.q1,
        &mut data.median,
        &mut data.q3,
        &mut data.density_y,
        &mut data.point_y,
    ] {
        *column = column.convert_measurements(
            column.get_unit().unwrap_or(position.source()),
            position.target(),
        )?;
    }
    normalize_fractions(data)?;
    Ok(geometry)
}

fn normalize_fractions(data: &mut crate::geometry::RaincloudData) -> crate::Result<()> {
    let fraction = crate::units::Unit::parse("1")?;
    for column in [&mut data.normalized_width, &mut data.normalized_strip] {
        *column = column.convert_measurements(column.get_unit().unwrap_or(&fraction), &fraction)?;
    }
    Ok(())
}

pub(crate) fn prepare(
    chart: &crate::builder::PlotDescription,
) -> Result<(PreparedRaincloud, Vec<String>, Vec<String>), Error> {
    let geometry = Box::new(supplied_geometry(chart)?);
    let input = &geometry;
    let membership = input.membership()?;
    let range = membership.range;
    let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
    let mut fields = Vec::new();
    crate::data::source::reserve_source(&mut fields, 2)?;
    fields.push(crate::data::RawKey::from(&input.data.category_dimension));
    fields.extend(
        input
            .data
            .hue_dimension
            .as_deref()
            .map(crate::data::RawKey::from),
    );
    let line_alpha =
        chart.prepare_scoped_alpha(AlphaTarget::Line, AlphaUnitKind::Aggregate, &fields, None)?;
    let fill_alpha =
        chart.prepare_scoped_alpha(AlphaTarget::Fill, AlphaUnitKind::Aggregate, &fields, None)?;
    let categories =
        crate::data::source::collect_source((0..input.data.category.len()).map(|row| {
            crate::data::source::copy_source_string(category_value(
                &input.data.category,
                row,
                "raincloud category",
            )?)
        }))?;
    let mut hues = Vec::new();
    let groups =
        crate::data::source::collect_source(membership.groups.into_iter().enumerate().map(
            |(row, rows)| {
                let category = &categories[row];
                let hue = input
                    .data
                    .hue
                    .as_ref()
                    .map(|hue| category_value(hue, row, "raincloud hue"))
                    .transpose()?;
                if let Some(hue) = hue {
                    if !hues.iter().any(|level| level == hue) {
                        crate::data::source::reserve_source(&mut hues, 1)?;
                        hues.push(crate::data::source::copy_source_string(hue)?);
                    }
                }
                let alphas =
                    crate::data::source::collect_source(rows.points.iter().map(|&slot| {
                        Ok(ObservationAlpha {
                            slot,
                            source_row: slot,
                            value: alpha.observation(slot, slot)?,
                        })
                    }))?;
                let mut units = Vec::new();
                crate::data::source::reserve_source(&mut units, fields.len())?;
                units.push((
                    fields[0].clone(),
                    input
                        .data
                        .category
                        .key_at(row)
                        .expect("validated summary category"),
                ));
                if let Some(values) = &input.data.hue {
                    units.push((
                        fields[1].clone(),
                        values.key_at(row).expect("validated summary hue"),
                    ));
                }
                Ok(PreparedRaincloudGroup {
                    alphas,
                    line_alpha: line_alpha.keyed(&units)?,
                    fill_alpha: fill_alpha.keyed(&units)?,
                    category: crate::data::source::copy_source_string(category)?,
                    hue: hue
                        .map(crate::data::source::copy_source_string)
                        .transpose()?,
                    density: crate::data::source::collect_source(rows.density.iter().map(
                        |&row| {
                            Ok((
                                finite(&input.data.density_y, row, "raincloud density y")?,
                                finite(&input.data.normalized_width, row, "raincloud width")?,
                            ))
                        },
                    ))?,
                    q1: finite(&input.data.q1, row, "raincloud q1")?,
                    median: finite(&input.data.median, row, "raincloud median")?,
                    q3: finite(&input.data.q3, row, "raincloud q3")?,
                    points: crate::data::source::collect_source(rows.points.iter().map(|&row| {
                        Ok((
                            finite(&input.data.point_y, row, "raincloud point y")?,
                            finite(&input.data.normalized_strip, row, "raincloud strip")?,
                        ))
                    }))?,
                })
            },
        ))?;
    Ok((
        PreparedRaincloud {
            geometry,
            range,
            groups,
        },
        categories,
        hues,
    ))
}

pub(super) fn measure_marks(
    chart: &PlotDescription,
    input: &PreparedRaincloud,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let colors = crate::plots::categorical_distribution::retained(Some(context.family()?))?
        .resolved_colors(
            chart,
            &context.registered.axes,
            context
                .registered
                .categorical
                .as_ref()
                .expect("prepared color binding"),
            theme,
            data.source_resources(),
            false,
        )?;

    let box_width_override = crate::elements::primary_emit::resolve_body_width_override(
        chart,
        crate::elements::ElementRole::BoxBody,
    );
    let mut payload = DistributionPayload::new(layout.projection.panel_box());
    for (index, group) in input.groups.iter().enumerate() {
        let color = colors.color(group.hue.as_deref().unwrap_or(&group.category))?;
        let gk = chart.resolve_mark_group_key(group.hue.as_deref(), None, Some(&group.category));
        project_cloud_and_summary(
            layout,
            group,
            gk,
            color,
            index,
            box_width_override,
            theme,
            &mut payload,
        )?;
    }
    for (index, group) in input.groups.iter().enumerate() {
        let color = colors.color(group.hue.as_deref().unwrap_or(&group.category))?;
        let gk = chart.resolve_mark_group_key(group.hue.as_deref(), None, Some(&group.category));
        project_strip(
            layout,
            group,
            gk,
            &chart.distribution_point_style(theme.marks.get_points().get_mandatory_strip(), color),
            index,
            theme,
            &mut payload,
            context.fit_scope(),
        )?;
    }
    payload.retain(layout, context)
}

#[expect(
    clippy::too_many_arguments,
    reason = "precomputed raincloud geometry projection carries resolved group key and style"
)]
fn project_cloud_and_summary(
    layout: &Layout,
    prepared: &PreparedRaincloudGroup,
    gk: Option<crate::data::GroupKey>,
    color: (u8, u8, u8),
    index: usize,
    box_width_override: Option<f64>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    payload: &mut DistributionPayload,
) -> Result<(), Error> {
    let group = prepared;
    let center = index as f64 + 0.5;
    let width = 0.8;
    let baseline = center - width * 0.10;
    let mut cloud = Vec::new();
    let mut left = baseline;
    let mut projected_left = f64::INFINITY;
    crate::data::source::reserve_source(&mut cloud, group.density.len() + 2)?;
    for point in &group.density {
        let offset = point.1 * width * 0.40;
        let (x, y) = layout.projection.project(baseline - offset, point.0);
        left = left.min(baseline - offset);
        projected_left = projected_left.min(x);
        cloud.push(Point2D::new(x, y));
    }
    let support_low = group.density[0].0;
    let support_high = group.density[group.density.len() - 1].0;
    let (baseline_high_x, baseline_high_y) = layout.projection.project(baseline, support_high);
    let (baseline_low_x, baseline_low_y) = layout.projection.project(baseline, support_low);
    layout.projection.validate_span(
        crate::layout::AxisSide::Bottom,
        (left, baseline),
        (projected_left, baseline_low_x),
        true,
        "raincloud polygon width",
    )?;
    layout.projection.validate_span(
        crate::layout::AxisSide::Left,
        (support_low, support_high),
        (baseline_low_y, baseline_high_y),
        support_low < support_high,
        "raincloud polygon support",
    )?;
    cloud.push(Point2D::new(baseline_high_x, baseline_high_y));
    cloud.push(Point2D::new(baseline_low_x, baseline_low_y));
    payload.polygon_tagged(
        cloud,
        fill_style(
            prepared.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_bodies()
                .get_violin_body()
                .backend_style(color),
        ),
        crate::elements::primary_emit::PrimaryMarkTag::role(
            crate::elements::ElementRole::ViolinBody,
        )
        .with_group(gk.clone()),
    )?;

    let box_center = center + width * 0.02;
    let box_half_width = box_width_override.map_or(width * 0.08, |w| w * 0.5);
    let (box_left, _) = layout.projection.project(box_center - box_half_width, 0.0);
    let (box_right, _) = layout.projection.project(box_center + box_half_width, 0.0);
    let (_, q1) = layout.projection.project(box_center, group.q1);
    let (_, q3) = layout.projection.project(box_center, group.q3);
    let (_, median) = layout.projection.project(box_center, group.median);
    layout.projection.validate_span(
        crate::layout::AxisSide::Left,
        (group.q1, group.q3),
        (q1, q3),
        group.q1 < group.q3,
        "raincloud box polygon",
    )?;
    payload.polygon_tagged(
        crate::data::source::collect_source(
            [
                Point2D::new(box_left, q1),
                Point2D::new(box_right, q1),
                Point2D::new(box_right, q3),
                Point2D::new(box_left, q3),
            ]
            .into_iter()
            .map(Ok),
        )?,
        theme
            .marks
            .get_fills()
            .get_bodies()
            .get_inner_summary()
            .backend_style(),
        crate::elements::primary_emit::PrimaryMarkTag::role(crate::elements::ElementRole::BoxBody)
            .with_group(gk.clone()),
    )?;
    payload.line_tagged(
        &[
            Point2D::new(box_left, median),
            Point2D::new(box_right, median),
        ],
        &line_style(
            prepared.line_alpha,
            theme
                .marks
                .get_strokes()
                .get_summaries()
                .get_median()
                .backend_style(),
        ),
        crate::elements::primary_emit::PrimaryMarkTag::role(crate::elements::ElementRole::Median)
            .with_group(gk),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "precomputed raincloud strip projection carries resolved group key and style"
)]
fn project_strip(
    layout: &Layout,
    prepared: &PreparedRaincloudGroup,
    gk: Option<crate::data::GroupKey>,
    style: &crate::render::backend::PointStyle,
    index: usize,
    theme: &crate::text::TextRequestContext<'_, '_>,
    payload: &mut DistributionPayload,

    scope: &crate::layout::fit::FitScope,
) -> Result<(), crate::layout::fit::PlanError> {
    let group = prepared;
    crate::alpha::marks::require_aligned_points(group.points.len(), prepared.alphas.len())?;
    let center = index as f64 + 0.5;
    let width = 0.8;
    let (box_right, _) = layout.projection.project(center + width * 0.10, 0.0);
    let (strip_left, _) = layout.projection.project(center + width * 0.24, 0.0);
    let (strip_right, _) = layout.projection.project(center + width * 0.46, 0.0);
    let point_ink = crate::alpha::marks::point_ink(
        style,
        group
            .points
            .iter()
            .zip(&prepared.alphas)
            .map(|(point, &alpha)| (0.0, point.0, alpha)),
    )?
    .map(|ink| ink.bounds);
    let point_left = point_ink.map_or(0.0, |ink| (-ink.left).max(0.0));
    let point_right = point_ink.map_or(0.0, |ink| ink.right.max(0.0));
    let box_right_ink = crate::render::geometry::rectangular_fill_ink_bounds(
        &theme
            .marks
            .get_fills()
            .get_bodies()
            .get_inner_summary()
            .backend_style(),
    )?
    .map_or(0.0, |ink| ink.right.max(0.0));
    let strip_min = strip_left + point_left;
    let strip_max = strip_right - point_right;
    if strip_min - point_left <= box_right + box_right_ink || strip_max < strip_min {
        return Err(scope.child(crate::layout::AddressRole::CategoricalSeriesSlot, index)?.failure(
            crate::layout::fit::FitKind::SpecializedGeometry,
            "raincloud: panel is too narrow to separate the complete observation strip from the IQR box; increase width",
        ).into());
    }
    let points = crate::data::source::collect_source(group.points.iter().map(|point| {
        let x = strip_min + point.1 * (strip_max - strip_min);
        let (_, y) = layout.projection.project(center, point.0);
        Ok(Point2D::new(x, y))
    }))?;
    Ok(payload.scatter_tagged(
        points,
        style,
        prepared.alphas.iter().copied(),
        crate::elements::primary_emit::PrimaryMarkTag::role(
            crate::elements::ElementRole::StripPoint,
        )
        .with_group(gk),
        None,
        true,
    )?)
}
