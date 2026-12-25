//! `lichtung-plot::plots::scatter` — scatter plot implementation.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    clippy::too_many_lines
)]

use super::point_labels::{LabelAnchor, LabelGroup, PlacedLabel, PlacedLabels};
use super::position::{Anchor, Moves};
use crate::alpha::{
    marks::{point_ink, push_point, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::Error;

use crate::builder::PlotDescription;
use crate::decorations::legend::source::PointRole;
use crate::decorations::legend::GuideSourceKey;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::{with_clip, Backend, Point2D, PointStyle};
use crate::spec::PlotMeasureContext;
use crate::theme::{AccentColors, CategoryColors};
#[cfg(test)]
use crate::Plot;

#[cfg(test)]
mod labels_tests;
mod projected;
mod swarm;
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(crate) struct PreparedScatter {
    groups: Vec<ScatterGroup>,
    // Pre-projection anchor extrema, independent of marker visibility.
    ranges: [(f64, f64); 2],
}

pub(crate) type PreparedStripResult = (
    PreparedScatter,
    [(f64, f64); 2],
    [Option<Vec<String>>; 2],
    Vec<crate::data::category::CategoryKey>,
);

#[derive(Debug)]
struct ScatterGroup {
    label: Option<String>,
    points: Vec<ScatterPoint>,
}

#[derive(Debug)]
struct ScatterPoint {
    row: usize,
    x: f64,
    y: f64,
    anchor: Anchor,
    alpha: ObservationAlpha,
    screen_stops: Vec<Anchor>,
}

struct PendingPoint {
    row_slot: usize,
    row_id: Option<usize>,
    data_x: f64,
    data_y: f64,
    base_screen: [f64; 2],
    final_screen: [f64; 2],
    label_radius: Option<f64>,
    drawn: bool,
    style: Option<PointStyle>,
    record: Option<crate::orchestrator::elements_draw::ScatterPointRecord>,
}

impl PendingPoint {
    fn label_only(
        row_slot: usize,
        row_id: Option<usize>,
        data_x: f64,
        data_y: f64,
        screen: [f64; 2],
        label_radius: f64,
    ) -> Self {
        Self {
            row_slot,
            row_id,
            data_x,
            data_y,
            base_screen: screen,
            final_screen: screen,
            label_radius: Some(label_radius),
            drawn: false,
            style: None,
            record: None,
        }
    }
}

use crate::elements::drawn_store::{ScatterPointMeta, TaggedDrawOps};

#[derive(Debug)]
pub(crate) struct ScatterPayload {
    clip: crate::layout::PixelRect,
    labels: PlacedLabels,
    pub(crate) groups: Vec<(Vec<Point2D>, PointStyle)>,
    pub(crate) point_meta: Vec<Vec<ScatterPointMeta>>,
    pub(crate) vector_override: Option<TaggedDrawOps>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

/// Pre-selection hard size for a complete primary point. Exact data windows
/// may clip a point at their boundary; only automatic axes require full ink.
pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Scatter(marks)
            | crate::orchestrator::registration::FamilyRef::Strip(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Scatter intrinsic requires root-prepared marks".into()))?;
    // This identity is independent of visibility, coincidence, and clipping.

    let count = prepared.groups.iter().try_fold(0_u128, |total, group| {
        total
            .checked_add(group.points.len() as u128)
            .ok_or_else(|| Error::Render("Scatter primary mark cardinality overflowed".into()))
    })?;
    if count == 0 {
        return Err(Error::Render(
            "Scatter has no retained primary marks".into(),
        ));
    }
    let style = chart.point_style(
        theme,
        (0, 0, 0),
        theme.marks.get_points().get_radii().get_scatter(),
    );
    crate::render::backend::validate_point_style(&style)?;
    // Reuse the canonical painted-ink owner on one origin-relative point; no
    // source point is projected or clipped and scratch storage is reserved.
    let (width, height) = point_ink(
        &style,
        prepared.groups.iter().flat_map(|group| {
            group
                .points
                .iter()
                .map(|point| (point.x, point.y, point.alpha))
        }),
    )?
    .map_or((0.0, 0.0), crate::alpha::marks::PointInk::dimensions);
    let raw_windows = registered.expect("prepared occurrence").raw_windows();
    Ok((
        if raw_windows[0].is_none() { width } else { 0.0 },
        if raw_windows[1].is_none() {
            height
        } else {
            0.0
        },
    ))
}

/// Use the registered occurrence, including the selected source rows and the
/// overlay's own theme. No display projection or scale training in the census.
pub(crate) fn label_census(
    host: &crate::orchestrator::registration::PlotRegistration<'_>,
    reg: &crate::orchestrator::registration::PlotRegistration<'_>,
    filter: [bool; 2],
    push: impl FnMut(
        crate::elements::point_labels::LabelRecord,
        &crate::Text,
        &crate::theme::TextTheme,
    ) -> crate::Result<()>,
) -> crate::Result<()> {
    let Some(group) = LabelGroup::new(reg) else {
        return Ok(());
    };
    let (crate::orchestrator::registration::PreparedFamily::Scatter(marks)
    | crate::orchestrator::registration::PreparedFamily::Strip(marks)) = &reg.family
    else {
        return Ok(());
    };
    let contains = super::point_labels::label_windows(host, reg, filter)?;
    let mut rows = Vec::new();
    for point in marks.groups.iter().flat_map(|g| &g.points) {
        crate::operation::check()?;
        // A screen offset can cross a fixed window in either direction.
        // Eligibility (including visibility rules over the whole group)
        // is only known at projection. The selected labels go through
        // normal text admission in LabelGroup::measure there.
        if !point.screen_stops.is_empty() || point.anchor.screen.iter().any(|&d| d != 0.) {
            return Ok(());
        }
        if contains(point.anchor.data[0], point.anchor.data[1]) {
            crate::render::backend::reserve_text_records(&mut rows, 1)?;
            rows.push((point.row, ()));
        }
    }
    group.census(rows, push)
}

impl PreparedScatter {
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        let style = chart.legend_point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_scatter(),
        );
        for point in self.groups.iter().flat_map(|group| &group.points) {
            guide.point(
                crate::decorations::legend::alpha::AlphaGlyphRole::Primary,
                point.alpha,
                style.clone(),
                false,
            )?;
        }
        Ok(())
    }

    pub(crate) fn checked_primary_mark_count(&self) -> Result<u128, Error> {
        self.groups.iter().try_fold(0_u128, |count, group| {
            count
                .checked_add(group.points.len() as u128)
                .ok_or_else(|| Error::Render("Scatter primary mark count overflowed".into()))
        })
    }

    /// Estimate whether automatic sizing needs to grow for swarm collisions by
    /// packing each swarm stop at the provisional natural dimensions through the
    /// real configured projection and window.
    #[expect(
        clippy::too_many_lines,
        reason = "resolves per-observation glyph geometry and iteratively packs provisional projected panel sizes"
    )]
    pub(crate) fn swarm_preferred_extent(
        &self,
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        chart: &PlotDescription,
        theme: &crate::text::TextRequestContext<'_, '_>,
        initial: [f64; 2],
    ) -> Result<[Option<f64>; 2], Error> {
        let mut needed = [None; 2];
        if !chart
            .payload
            .position
            .steps()
            .iter()
            .any(|s| s.kind() == crate::plots::PositionKind::Swarm)
            || !chart.primary_present_spec()
            || !chart.primary_visible_spec()
        {
            return Ok(needed);
        }
        let count = self.groups.iter().try_fold(0_u128, |total, group| {
            total
                .checked_add(group.points.len() as u128)
                .ok_or_else(|| Error::Render("Scatter swarm mark count overflowed".into()))
        })?;
        if count < 2 {
            return Ok(needed);
        }
        let mut base_style = chart.point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_scatter(),
        );
        if let Some(shape) = chart
            .point_shape_override_spec()
            .filter(|shape| !matches!(shape, crate::style::PointShape::Path(_)))
        {
            base_style.shape = shape.clone();
        }
        let fixed_size = chart.point_size_fixed_spec();
        let size_channel = chart.point_size_spec().map(|(vals, scale)| {
            let domain = chart
                .shared_channel_domain(crate::scales::ScaleChannel::PointSize)
                .or_else(|| scale.get_domain())
                .or_else(|| crate::orchestrator::coordinates_extras::finite_numeric_domain(vals))
                .unwrap_or((0.0, 1.0));
            (vals, scale, domain)
        });
        let has_overrides = crate::elements::ops::has_primary_child_overrides(
            chart,
            crate::elements::ElementRole::Point,
            None,
        );
        let glyph_count = usize::try_from(count)
            .map_err(|_| Error::Render("Scatter swarm mark count exceeds storage".into()))?;
        let mut glyphs = Vec::new();
        crate::data::source::reserve_source(&mut glyphs, glyph_count)?;
        for group in &self.groups {
            for point in &group.points {
                crate::operation::check()?;
                if chart.is_label_collection() {
                    continue;
                }
                let row_id = chart.source_row_map().and_then(|sr| sr.get(point.row));
                let row_override = if has_overrides {
                    let gk = crate::elements::ops::primary_row_group_key(chart, point.row);
                    crate::elements::ops::resolve_primary_mark_override(
                        chart,
                        None,
                        crate::elements::ElementRole::Point,
                        None,
                        Some(point.row),
                        row_id,
                        gk.as_ref(),
                        chart.input_ref().cell_member(point.row)?.as_ref(),
                        None,
                    )
                } else {
                    crate::elements::model::LocalEditRecord::default()
                };
                if row_override.visible == Some(false) {
                    continue;
                }
                let radius = if let Some(fixed) = fixed_size {
                    (fixed > 0.0).then_some(fixed)
                } else if let Some((values, scale, domain)) = size_channel {
                    values
                        .get(point.row)
                        .flatten()
                        .filter(|size| size.is_finite())
                        .map(|size| scale.map(size, domain))
                } else {
                    Some(f64::from(base_style.radius))
                };
                let Some(mut radius_f) = radius else {
                    continue;
                };
                let mut resolved_style = base_style.clone();
                if fixed_size.is_some() || size_channel.is_some() {
                    resolved_style.radius = radius_f.round().max(1.0) as u32;
                }
                if let Some(r_ov) = row_override.point_size {
                    if r_ov <= 0.0 {
                        continue;
                    }
                    radius_f = r_ov;
                    resolved_style.radius = r_ov.round().max(1.0) as u32;
                }
                if !radius_f.is_finite() || radius_f <= 0.0 {
                    continue;
                }
                let shape = row_override
                    .point_shape
                    .clone()
                    .or_else(|| chart.point_shape_override_spec().cloned())
                    .unwrap_or_else(|| resolved_style.shape.clone());
                let outline_override = point_outline_override(
                    chart,
                    &row_override,
                    &shape,
                    &resolved_style,
                    radius_f,
                )?;
                let effects = row_override
                    .path_effects
                    .clone()
                    .unwrap_or_else(|| chart.primary_path_effects_spec().to_vec());
                let default_outline = default_point_outline(&resolved_style, &row_override);
                let area_scaled = size_channel
                    .is_some_and(|(_, scale, _)| scale.mode() == crate::scales::SizeMode::Area);
                let collision_radius = swarm::collision_radius(
                    &shape,
                    radius_f,
                    &outline_override,
                    default_outline,
                    &effects,
                    area_scaled,
                    row_override.rotation,
                )?;
                let offset = row_override.placement_offset.unwrap_or((0.0, 0.0));
                crate::data::source::push_source(
                    &mut glyphs,
                    projected::Mark::new(point, collision_radius, [offset.0, offset.1], 0),
                )?;
            }
        }
        if glyphs.len() < 2 {
            return Ok(needed);
        }
        let ranges = [
            registered.initial_display_range(0)?,
            registered.initial_display_range(1)?,
        ];
        let mut guess = initial;
        for _ in 0..4 {
            crate::operation::check()?;
            let panel_rect = crate::layout::PixelRect::new(0.0, guess[0], 0.0, guess[1]);
            let projection = crate::layout::interior::coordinate::projection_for_panel(
                registered,
                panel_rect,
                ranges,
                [None, None],
            )?;
            let panel = projection.panel_box();
            let required = projected::place(
                &mut glyphs,
                chart,
                &projection,
                &registered.scope.panel_path(),
                None,
            )
            .map_err(crate::layout::fit::PlanError::into_error)?;
            let mut changed = false;
            for (axis, available) in [panel.width(), panel.height()].into_iter().enumerate() {
                if available > 0. && required[axis] > available + 1e-9 {
                    guess[axis] += required[axis] - available;
                    needed[axis] = Some(guess[axis]);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        Ok(needed)
    }

    pub(crate) fn hue_levels(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .filter_map(|group| group.label.as_deref())
    }

    pub(crate) fn new(
        chart: &crate::builder::PlotDescription,
        data: crate::data::PlotData<'_, '_>,
    ) -> Result<(Self, [(f64, f64); 2]), Error> {
        data.validate_row_source()?;
        let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
        let x_col = chart
            .x_col()
            .ok_or_else(|| Error::Data("scatter: x column not set".into()))?;
        let y_col = chart
            .y_col()
            .ok_or_else(|| Error::Data("scatter: y column not set".into()))?;
        let mut rows = crate::data::aligned_finite_rows(data, x_col, y_col, "scatter")?;
        if chart.payload.axis_order == crate::builder::AxisOrder::Transposed {
            for (_, x, y) in &mut rows {
                std::mem::swap(x, y);
            }
        }
        if rows.is_empty() {
            return Err(Error::Data("scatter: no rows".into()));
        }

        if let Some(group) = chart.legend_group_values() {
            if group.len() != chart.row_count() {
                return Err(Error::Data(
                    format!(
                        "scatter: group has {} rows for {} observations",
                        group.len(),
                        chart.row_count()
                    )
                    .into(),
                ));
            }
            for row in 0..data.height() {
                crate::operation::check()?;
                crate::data::strict_category_at(
                    group,
                    data.row_index(row),
                    data.source_row(row),
                    "scatter group",
                )?;
            }
            crate::data::group_key::StatisticalGroups::new(
                chart.legend_group_values(),
                chart.legend_hue_values(),
            )
            .validate_alias(
                chart.payload.overlay_row_mask.as_deref(),
                chart.source_row_map(),
            )?;
        }
        let mut moves = Moves::new(&chart.payload.position, chart, data, &rows)?;
        let mut prepare = |index: usize| -> crate::Result<ScatterPoint> {
            let (row, x, y) = rows[index];
            let alpha = ObservationAlpha::resolve(data, &alpha, row)?;
            let placed = moves.place(index, rows[index], data)?;
            Ok(ScatterPoint {
                row: alpha.slot,
                x,
                y,
                anchor: placed.anchor,
                alpha,
                screen_stops: placed.stops,
            })
        };
        let mut groups = Vec::new();
        if let Some(hue_col) = chart.hue_col() {
            let hues = crate::data::strict_strings(data, hue_col, "scatter")?;
            let by_hue = crate::elements::ops::grouped_indices(rows.len(), None, |i| {
                Some(hues[rows[i].0].as_str())
            })?;
            crate::data::source::reserve_source(&mut groups, by_hue.len())?;
            for (indices, label) in by_hue {
                let points =
                    crate::data::source::collect_source(indices.into_iter().map(&mut prepare))?;
                groups.push(ScatterGroup {
                    label: label
                        .map(crate::data::source::copy_source_string)
                        .transpose()?,
                    points,
                });
            }
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(ScatterGroup {
                label: None,
                points: crate::data::source::collect_source((0..rows.len()).map(prepare))?,
            });
        }
        chart.validate_categorical_colors(
            groups.iter().filter_map(|group| group.label.as_deref()),
        )?;
        let points = || groups.iter().flat_map(|group| &group.points);
        let axis_range = |axis: usize| {
            crate::data::min_max(points().map(|point| point.anchor.data[axis]), "scatter")
        };
        let ranges = [axis_range(0)?, axis_range(1)?];
        Ok((Self { groups, ranges }, ranges))
    }

    pub(crate) fn new_strip(
        chart: &crate::builder::PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        facet_conditions: Option<&[String]>,
    ) -> Result<PreparedStripResult, Error> {
        use crate::coordinates::Orientation;
        use crate::data::category::{CategoryKey, RawCategory};
        use crate::data::AxisValues;
        use crate::input::PlotInput;
        use std::collections::HashMap;

        data.validate_row_source()?;
        let PlotInput::Strip {
            category,
            value,
            orientation,
        } = chart.input_ref()
        else {
            return Err(Error::Render("strip: mismatched plot input".into()));
        };
        let orientation = *orientation;
        if category.len() != value.len() {
            return Err(Error::Data(
                format!(
                    "strip: category has {} rows but value has {} rows",
                    category.len(),
                    value.len()
                )
                .into(),
            ));
        }
        let count = data.height();
        if count == 0 {
            return Err(Error::Data("strip: no rows".into()));
        }

        let category_side = usize::from(orientation == Orientation::Horizontal);
        let value_side = 1 - category_side;
        let cat_col = if category_side == 0 {
            chart.x_col()
        } else {
            chart.y_col()
        }
        .ok_or_else(|| Error::Data("strip: category column not set".into()))?;
        let val_col = if value_side == 0 {
            chart.x_col()
        } else {
            chart.y_col()
        }
        .ok_or_else(|| Error::Data("strip: value column not set".into()))?;

        let native = chart.payload.native_scale;
        let is_categorical = !native
            || matches!(
                category.values(),
                AxisValues::Category(_) | AxisValues::Keys(_)
            );

        let mut categories: Option<Vec<String>> = None;
        let mut cat_positions = Vec::new();
        crate::data::source::reserve_source(&mut cat_positions, count)?;

        if is_categorical {
            let grouped = category.groups(false)?;
            let mut levels: Vec<String> = Vec::new();
            let mut index_by_level: HashMap<String, usize> = HashMap::new();
            if let Some(shared) = facet_conditions {
                crate::data::source::reserve_source(&mut levels, shared.len())?;
                for level in shared {
                    if !index_by_level.contains_key(level.as_str()) {
                        let idx = levels.len();
                        let copied = crate::data::source::copy_source_string(level)?;
                        index_by_level.insert(copied.clone(), idx);
                        levels.push(copied);
                    }
                }
            }
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let label = crate::data::strict_category_at(
                    grouped,
                    parent_slot,
                    data.source_row(row),
                    "strip category",
                )?
                .to_owned();
                let idx = if let Some(&existing) = index_by_level.get(&label) {
                    existing
                } else {
                    let idx = levels.len();
                    let copied = crate::data::source::copy_source_string(&label)?;
                    index_by_level.insert(copied.clone(), idx);
                    levels.push(copied);
                    idx
                };
                cat_positions.push(idx as f64 + 0.5);
            }
            categories = Some(levels);
        } else {
            let raw_positions = crate::data::strict_finite_f64(data, cat_col, "strip category")?;
            let converter = chart.estimate_converter(category_side)?;
            let cat_scale = if category_side == 0 {
                &chart.x_axis_spec().scale
            } else {
                &chart.y_axis_spec().scale
            };
            for (row, &raw_pos) in raw_positions.iter().enumerate() {
                crate::operation::check()?;
                if !raw_pos.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "strip category contains non-finite value at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                }
                let pos = converter
                    .as_ref()
                    .map_or(Ok(raw_pos), |map| map.convert(raw_pos))?;
                if cat_scale.forward(pos).is_err() {
                    return Err(Error::Data(
                        format!(
                            "strip: category {pos} is outside the configured axis scale domain"
                        )
                        .into(),
                    ));
                }
                cat_positions.push(pos);
            }
        }

        let values = crate::data::strict_finite_f64(data, val_col, "strip value")?;
        let val_scale = if value_side == 0 {
            &chart.x_axis_spec().scale
        } else {
            &chart.y_axis_spec().scale
        };
        for (row, &v) in values.iter().enumerate() {
            crate::operation::check()?;
            if !v.is_finite() {
                return Err(Error::Data(
                    format!(
                        "strip value contains non-finite value at source row {}",
                        data.source_row(row)
                    )
                    .into(),
                ));
            }
            if val_scale.forward(v).is_err() {
                return Err(Error::Data(
                    format!("strip: value {v} is outside the configured axis scale domain").into(),
                ));
            }
        }

        let mut rows = Vec::new();
        crate::data::source::reserve_source(&mut rows, count)?;
        for row in 0..count {
            let (mut x, mut y) = match orientation {
                Orientation::Vertical => (cat_positions[row], values[row]),
                Orientation::Horizontal => (values[row], cat_positions[row]),
            };
            if chart.payload.axis_order == crate::builder::AxisOrder::Transposed {
                std::mem::swap(&mut x, &mut y);
            }
            rows.push((row, x, y));
        }

        if let Some(group) = chart.legend_group_values() {
            if group.len() != chart.row_count() {
                return Err(Error::Data(
                    format!(
                        "strip: group has {} rows for {} observations",
                        group.len(),
                        chart.row_count()
                    )
                    .into(),
                ));
            }
            for row in 0..count {
                crate::operation::check()?;
                crate::data::strict_category_at(
                    group,
                    data.row_index(row),
                    data.source_row(row),
                    "strip group",
                )?;
            }
            crate::data::group_key::StatisticalGroups::new(
                chart.legend_group_values(),
                chart.legend_hue_values(),
            )
            .validate_alias(
                chart.payload.overlay_row_mask.as_deref(),
                chart.source_row_map(),
            )?;
        }

        let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
        let mut moves = Moves::new(&chart.payload.position, chart, data, &rows)?;
        let mut prepare = |index: usize| -> crate::Result<ScatterPoint> {
            let (row, x, y) = rows[index];
            let alpha = ObservationAlpha::resolve(data, &alpha, row)?;
            let placed = moves.place(index, rows[index], data)?;
            Ok(ScatterPoint {
                row: alpha.slot,
                x,
                y,
                anchor: placed.anchor,
                alpha,
                screen_stops: placed.stops,
            })
        };

        let mut groups = Vec::new();
        let mut hues_out = Vec::new();
        if let Some(hue_col) = chart.hue_col() {
            let hue_field = chart.legend_hue_values().map_or_else(
                || crate::data::category::RawField::new(hue_col),
                |values| crate::data::category::RawField::new(values.name()),
            )?;
            let hues = crate::data::strict_strings(data, hue_col, "strip")?;
            let by_hue = crate::elements::ops::grouped_indices(rows.len(), None, |i| {
                Some(hues[rows[i].0].as_str())
            })?;
            crate::data::source::reserve_source(&mut groups, by_hue.len())?;
            crate::data::source::reserve_source(&mut hues_out, by_hue.len())?;
            for (indices, label) in by_hue {
                let points =
                    crate::data::source::collect_source(indices.into_iter().map(&mut prepare))?;
                let copied = label
                    .map(crate::data::source::copy_source_string)
                    .transpose()?;
                if let Some(ref name) = copied {
                    hues_out.push(CategoryKey::from_raw(
                        hue_field.clone(),
                        RawCategory::new(name)?,
                    ));
                }
                groups.push(ScatterGroup {
                    label: copied,
                    points,
                });
            }
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(ScatterGroup {
                label: None,
                points: crate::data::source::collect_source((0..rows.len()).map(prepare))?,
            });
        }
        chart.validate_categorical_colors(
            groups.iter().filter_map(|group| group.label.as_deref()),
        )?;

        let points = || groups.iter().flat_map(|group| &group.points);
        let axis_range = |axis: usize| {
            crate::data::min_max(points().map(|point| point.anchor.data[axis]), "strip")
        };
        let mut ranges = [axis_range(0)?, axis_range(1)?];
        let mut cats: [Option<Vec<String>>; 2] = [None, None];
        if let Some(levels) = categories {
            let cat_axis = if chart.payload.axis_order == crate::builder::AxisOrder::Transposed {
                1 - category_side
            } else {
                category_side
            };
            let span = (0.0, levels.len() as f64);
            ranges[cat_axis] = (
                ranges[cat_axis].0.min(span.0),
                ranges[cat_axis].1.max(span.1),
            );
            cats[cat_axis] = Some(levels);
        }

        Ok((Self { groups, ranges }, ranges, cats, hues_out))
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<std::sync::Arc<CategoryColors>, Error> {
        let keys = if let Some(global) = binding.parent.as_deref() {
            crate::data::source::collect_source(
                global.values().map(crate::data::source::copy_source_string),
            )?
        } else {
            let mut keys = Vec::new();
            crate::data::source::reserve_source(&mut keys, self.groups.len())?;

            for group in &self.groups {
                if let Some(label) = &group.label {
                    keys.push(crate::data::source::copy_source_string(label)?);
                }
            }
            keys
        };
        binding.resolve(keys.iter().map(String::as_str), theme, resources)
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[usize],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let map = self.resolved_colors(binding, theme, operation)?;
        self.guide_entries_with_colors(chart, theme, order, &map)
    }

    fn guide_entries_with_colors(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,

        order: &[usize],
        map: &CategoryColors,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let mut entries = Vec::new();
        crate::data::source::reserve_source(
            &mut entries,
            self.groups
                .iter()
                .filter(|group| group.label.is_some())
                .count(),
        )?;
        let use_auxiliary_shape = map.uses_auxiliary_cue()
            && crate::orchestrator::registration::scatter_auxiliary_shape_allowed(chart, theme);
        for &group_index in order {
            let Some(label) = &self.groups[group_index].label else {
                continue;
            };
            let color = map.color(label)?;
            let mut style = chart.legend_point_style(
                theme,
                color,
                theme.marks.get_points().get_radii().get_scatter(),
            );
            if use_auxiliary_shape {
                if let Some(slot) = map.index_of_token(label) {
                    style.shape = CategoryColors::auxiliary_point_shape(slot);
                }
            }
            let mut key = GuideSourceKey::hue_only(chart.point_legend_identity(label)?)?
                .with_point(style, PointRole::Primary);
            if use_auxiliary_shape {
                key = key.with_hue_auxiliary_point_shape()?;
            }
            entries.push(key);
        }
        Ok(entries)
    }

    /// Semantic order is independent of panel assignment and font discovery.
    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>, Error> {
        let mut order = crate::data::source::collect_source((0..self.groups.len()).map(Ok))?;
        let ranks = crate::data::source::collect_source(self.groups.iter().enumerate().map(
            |(index, group)| {
                if let Some(label) = &group.label {
                    if let Some(slot) = binding.resolved_slot_for_token(label) {
                        return Ok(slot);
                    }
                    if let Some(parent) = binding.parent.as_deref() {
                        return parent.values().position(|key| key == label).ok_or_else(|| {
                            Error::Data(
                                format!(
                                "scatter hue {label:?} is missing from the prepared parent domain"
                            )
                                .into(),
                            )
                        });
                    }
                }
                Ok(index)
            },
        ))?;
        crate::data::source::sort_source_by(&mut order, |a, b| {
            (ranks[*a], *a).cmp(&(ranks[*b], *b))
        })?;
        Ok(order)
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "projects grouped scatter marks with per-row local overrides and optional picking records"
    )]
    fn project(
        &self,
        chart: &PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        projection: &crate::layout::Projection,
        theme: &crate::text::TextRequestContext<'_, '_>,
        bare_surface: Option<&crate::theme::ResolvedTheme>,
        data: crate::data::PlotData<'_, '_>,
        has_overrides: bool,
        capture_records: bool,
        facet_panel: Option<&crate::layout::PanelPath>,
        label_anchors: &mut Vec<(usize, LabelAnchor)>,
        panel_path: &crate::layout::PanelPath,
        fit_scope: &crate::layout::fit::FitScope,
    ) -> Result<
        (
            ScatterPayload,
            Vec<crate::orchestrator::elements_draw::ScatterPointRecord>,
        ),
        crate::layout::fit::PlanError,
    > {
        let mut groups = Vec::new();
        let mut point_meta: Vec<Vec<ScatterPointMeta>> = Vec::new();
        crate::data::source::reserve_source(&mut groups, self.groups.len())?;
        let order = self.group_order(binding)?;
        let map = self.resolved_colors(binding, theme, data.source_resources())?;

        let scope_scales = data.scales();
        let size_channel = chart.point_size_spec().map(|(vals, scale)| {
            let dom = scope_scales
                .numeric_domain(
                    crate::elements::LayerSlot::Primary,
                    crate::scales::ScaleChannel::PointSize,
                    None,
                )
                .or_else(|| chart.shared_channel_domain(crate::scales::ScaleChannel::PointSize))
                .or_else(|| scale.get_domain())
                .or_else(|| crate::orchestrator::coordinates_extras::finite_numeric_domain(vals))
                .unwrap_or((0.0, 1.0));
            (vals, scale, dom)
        });
        let fixed_size = chart.point_size_fixed_spec();
        let color_channel = chart.point_color_spec();
        let lookup_rgb_alpha = theme.marks.get_points().get_primary().lookup_rgb_alpha();
        let row_count = chart
            .x_col()
            .and_then(|c| chart.data_column(c))
            .map_or(0, crate::data::DataColumn::len);
        if let Some((vals, _, _)) = size_channel {
            if vals.len() != row_count {
                return Err(Error::Data(
                    format!(
                        "scatter point_size length {} does not match observation row count {row_count}",
                        vals.len()
                    )
                    .into(),
                )
                .into());
            }
        }
        if let Some(ch) = color_channel {
            match ch {
                crate::scales::ColorChannel::Literal(cols) if cols.len() != row_count => {
                    return Err(Error::Data(
                        format!(
                            "scatter literal point_color length {} does not match row count {row_count}",
                            cols.len()
                        )
                        .into(),
                    )
                    .into());
                }
                crate::scales::ColorChannel::Numeric { values, .. }
                    if values.len() != row_count =>
                {
                    return Err(Error::Data(
                        format!(
                            "scatter numeric point_color length {} does not match row count {row_count}",
                            values.len()
                        )
                        .into(),
                    )
                    .into());
                }
                crate::scales::ColorChannel::Categorical(cats) if cats.len() != row_count => {
                    return Err(Error::Data(
                        format!(
                            "scatter categorical point_color length {} does not match row count {row_count}",
                            cats.len()
                        )
                        .into(),
                    )
                    .into());
                }
                crate::scales::ColorChannel::Components { values, .. } => {
                    for (idx, col) in values.iter().enumerate() {
                        if col.len() != row_count {
                            return Err(Error::Data(
                                format!(
                                    "scatter component point_color[{idx}] ({:?}) length {} does not match row count {row_count}",
                                    col.name(),
                                    col.len()
                                )
                                .into(),
                            )
                            .into());
                        }
                    }
                }
                _ => {}
            }
        }
        let resolved_numeric_color = match color_channel {
            Some(crate::scales::ColorChannel::Numeric { values, .. }) => {
                let selection = scope_scales.continuous_selection(
                    chart,
                    theme.color_scales(),
                    crate::scales::ScaleChannel::PointColor,
                )?;
                for v in values.iter().flatten() {
                    selection.get_normalization().validate_input(v)?;
                }
                let dom = crate::orchestrator::coordinates_extras::resolve_scatter_color_domain_in(
                    chart,
                    Some(scope_scales),
                    values,
                    &selection,
                )?;
                Some(crate::theme::ContinuousColors::selected(dom, &selection)?)
            }
            _ => None,
        };
        let resolved_component_color = match color_channel {
            Some(crate::scales::ColorChannel::Components { values, scale, .. }) => {
                let mut domains = scale.train_numeric_domains(values, 0..row_count)?;
                for (idx, dom) in domains.iter_mut().enumerate() {
                    if let Some(shared) = scope_scales
                        .numeric_domain(
                            crate::elements::LayerSlot::Primary,
                            crate::scales::ScaleChannel::PointColor,
                            Some(idx),
                        )
                        .or_else(|| {
                            chart.shared_channel_domain_for(
                                crate::elements::LayerSlot::Primary,
                                crate::scales::ScaleChannel::PointColor,
                                Some(idx),
                            )
                        })
                    {
                        *dom = shared;
                    }
                }
                Some(scale.prepare(&domains, Some(theme.color_scales()))?)
            }
            _ => None,
        };
        let resolved_categorical_color: Option<&crate::theme::CategoryColors> = match color_channel
        {
            Some(crate::scales::ColorChannel::Categorical(_)) => Some(
                scope_scales
                    .categorical_colors(
                        crate::elements::LayerSlot::Primary,
                        crate::scales::ScaleChannel::PointColor,
                        None,
                    )
                    .ok_or_else(|| {
                        Error::Render(
                            "scatter categorical point_color mapping was not prepared".into(),
                        )
                    })?
                    .as_ref(),
            ),
            _ => None,
        };
        let accent = self
            .groups
            .iter()
            .any(|group| group.label.is_none())
            .then(|| AccentColors::resolve(theme.marks.get_accents(), 1))
            .transpose()?;
        let track_records = has_overrides || capture_records;
        let mut component_tuple = match color_channel {
            Some(crate::scales::ColorChannel::Components { values, .. }) => {
                vec![None; values.len()]
            }
            _ => Vec::new(),
        };
        let check_outline_omission = matches!(
            color_channel,
            Some(crate::scales::ColorChannel::Numeric { .. })
        ) && chart.payload.point_outline_visible
            && matches!(
                chart.point_outline_stroke_spec(),
                crate::style::StyleOverride::Inherited
            )
            && chart.primary_path_effects_spec().is_empty()
            && theme.erodes_small_point_on_matching_background(bare_surface, 1)?;
        let auxiliary_shape_allowed =
            crate::orchestrator::registration::scatter_auxiliary_shape_allowed(chart, theme);
        let use_aux_hue = map.uses_auxiliary_cue() && auxiliary_shape_allowed;
        let use_aux_cat = resolved_categorical_color
            .is_some_and(CategoryColors::uses_auxiliary_cue)
            && auxiliary_shape_allowed;
        let has_screen_step = chart
            .payload
            .position
            .steps()
            .iter()
            .any(crate::plots::Position::projected);
        let labels = chart.payload.point_labels.as_deref();
        let mut pending: Vec<PendingPoint> = Vec::new();
        let mut marks = Vec::new();
        for group_index in order {
            let group = &self.groups[group_index];
            let color = if let Some(label) = &group.label {
                map.color(label)?
            } else {
                accent
                    .as_ref()
                    .ok_or_else(|| Error::Render("Scatter accent owner is missing".into()))?
                    .color(0)?
            };
            let mut base_style = chart.point_style(
                theme,
                color,
                theme.marks.get_points().get_radii().get_scatter(),
            );
            if let Some(sh) = chart
                .point_shape_override_spec()
                .filter(|sh| !matches!(sh, crate::style::PointShape::Path(_)))
            {
                base_style.shape = sh.clone();
            }
            if let Some(label) = &group.label {
                if use_aux_hue {
                    if let Some(slot) = map.index_of_token(label) {
                        base_style.shape = CategoryColors::auxiliary_point_shape(slot);
                    }
                }
            }
            for point in &group.points {
                crate::operation::check()?;
                if projection
                    .x_breaks()
                    .iter()
                    .any(|b| b.contains_open(point.anchor.data[0]))
                    || projection
                        .y_breaks()
                        .iter()
                        .any(|b| b.contains_open(point.anchor.data[1]))
                {
                    continue;
                }
                let [dx, dy] = point.anchor.screen;
                let [ax, ay] = point.anchor.data;
                let (x, y) = projection.project(ax, ay);
                let (x, y) = (x + dx, y - dy);
                if !x.is_finite() || !y.is_finite() {
                    continue;
                }
                let row_id = chart.source_row_map().and_then(|sr| sr.get(point.row));
                let row_override = if has_overrides {
                    let gk = crate::elements::ops::primary_row_group_key(chart, point.row);
                    crate::elements::ops::resolve_primary_mark_override(
                        chart,
                        None,
                        crate::elements::ElementRole::Point,
                        None,
                        Some(point.row),
                        row_id,
                        gk.as_ref(),
                        chart.input_ref().cell_member(point.row)?.as_ref(),
                        facet_panel,
                    )
                } else {
                    crate::elements::model::LocalEditRecord::default()
                };
                let radius = if let Some(fixed) = fixed_size {
                    (fixed > 0.).then_some(fixed)
                } else if let Some((values, scale, domain)) = size_channel {
                    values
                        .get(point.row)
                        .flatten()
                        .filter(|size| size.is_finite())
                        .map(|size| scale.map(size, domain))
                } else {
                    Some(f64::from(base_style.radius))
                };
                let label_radius = labels.and_then(|labels| {
                    labels
                        .display
                        .get(point.row)
                        .flatten()
                        .is_some()
                        .then(|| row_override.point_size.or(radius).unwrap_or(0.))
                });
                let (off_x, off_y) = row_override.placement_offset.unwrap_or((0.0, 0.0));
                let base_screen = [x + off_x, y - off_y];
                if chart.is_label_collection() || row_override.visible == Some(false) {
                    if label_radius.is_some() {
                        pending.push(PendingPoint::label_only(
                            point.row,
                            row_id,
                            point.x,
                            point.y,
                            base_screen,
                            label_radius.unwrap_or(0.),
                        ));
                    }
                    continue;
                }
                let Some(mut radius_f) = radius else {
                    if label_radius.is_some() {
                        pending.push(PendingPoint::label_only(
                            point.row,
                            row_id,
                            point.x,
                            point.y,
                            base_screen,
                            label_radius.unwrap_or(0.),
                        ));
                    }
                    continue;
                };
                let mut pt_style = base_style.clone();
                if fixed_size.is_some() || size_channel.is_some() {
                    pt_style.radius = radius_f.round().max(1.0) as u32;
                }
                if let Some(ch) = color_channel {
                    match ch {
                        crate::scales::ColorChannel::Fixed(c) => {
                            pt_style.color = *c;
                        }
                        crate::scales::ColorChannel::Literal(cols) => {
                            if let Some(c) = cols.get(point.row) {
                                pt_style.color = *c;
                            }
                        }
                        crate::scales::ColorChannel::Numeric { values, .. } => {
                            let val = values.get(point.row).flatten();
                            let scale = resolved_numeric_color
                                .as_ref()
                                .expect("resolved numeric color scale");
                            if val.is_none() && scale.missing_color().is_none() {
                                if label_radius.is_some() {
                                    pending.push(PendingPoint::label_only(
                                        point.row,
                                        row_id,
                                        point.x,
                                        point.y,
                                        base_screen,
                                        label_radius.unwrap_or(0.),
                                    ));
                                }
                                continue;
                            }
                            pt_style.color = scale.color_with_rgb_alpha(val, lookup_rgb_alpha)?;
                        }
                        crate::scales::ColorChannel::Categorical(cats) => {
                            let key = cats.key_at(point.row).or_else(|| {
                                cats.get(point.row)
                                    .flatten()
                                    .map(|raw| chart.resolve_level_key(Some(cats), raw))
                            });
                            if let Some(key) = key {
                                let colors = resolved_categorical_color.ok_or_else(|| {
                                    Error::Render(
                                        "scatter categorical point_color mapping was not prepared"
                                            .into(),
                                    )
                                })?;
                                let (red, green, blue) = colors.color_key(&key)?;
                                pt_style.color = crate::Color::rgb(red, green, blue)
                                    .with_alpha(pt_style.color.get_alpha());
                                if use_aux_cat {
                                    if let Some(slot) = colors.index_of_key(&key) {
                                        pt_style.shape =
                                            CategoryColors::auxiliary_point_shape(slot);
                                    }
                                }
                            }
                        }
                        crate::scales::ColorChannel::Components {
                            values,
                            scale: comp_spec,
                            ..
                        } => {
                            let mut complete = true;
                            for (value, column) in component_tuple.iter_mut().zip(values) {
                                *value = column.get(point.row).flatten();
                                complete &= value.is_some();
                            }
                            if !complete && comp_spec.get_missing().is_none() {
                                if label_radius.is_some() {
                                    pending.push(PendingPoint::label_only(
                                        point.row,
                                        row_id,
                                        point.x,
                                        point.y,
                                        base_screen,
                                        label_radius.unwrap_or(0.),
                                    ));
                                }
                                continue;
                            }
                            let scale = resolved_component_color
                                .as_ref()
                                .expect("resolved component color scale");
                            pt_style.color = scale.color(&component_tuple)?;
                        }
                    }
                }
                let mut resolved_style = point.alpha.point(pt_style);
                let prev_alpha = resolved_style.color.get_alpha();
                if let Some(col) = row_override
                    .point_color
                    .as_ref()
                    .and_then(crate::scales::ColorChannel::fixed_color)
                {
                    resolved_style.color = if point.alpha.value.is_some() {
                        col.with_alpha(prev_alpha)
                    } else {
                        col
                    };
                }
                if let Some(r_ov) = row_override.point_size {
                    if r_ov <= 0.0 {
                        if label_radius.is_some() {
                            pending.push(PendingPoint::label_only(
                                point.row,
                                row_id,
                                point.x,
                                point.y,
                                base_screen,
                                label_radius.unwrap_or(0.),
                            ));
                        }
                        continue;
                    }
                    radius_f = r_ov;
                    resolved_style.radius = r_ov.round().max(1.0) as u32;
                }
                if let Some(a) = row_override
                    .point_alpha
                    .as_ref()
                    .and_then(crate::alpha::AlphaEncoding::get_fixed)
                {
                    resolved_style.color = resolved_style.color.with_alpha(a);
                }
                if let Some(op) = row_override.opacity {
                    let a = (resolved_style.color.get_alpha() * op).clamp(0.0, 1.0);
                    resolved_style.color = resolved_style.color.with_alpha(a);
                }
                let mut record = None;
                if track_records {
                    let shape = row_override
                        .point_shape
                        .clone()
                        .or_else(|| chart.point_shape_override_spec().cloned())
                        .unwrap_or_else(|| resolved_style.shape.clone());
                    let outline_override = point_outline_override(
                        chart,
                        &row_override,
                        &shape,
                        &resolved_style,
                        radius_f,
                    )?;
                    let effects = row_override
                        .path_effects
                        .clone()
                        .unwrap_or_else(|| chart.primary_path_effects_spec().to_vec());
                    let default_outline = default_point_outline(&resolved_style, &row_override);
                    let area_scaled = size_channel
                        .is_some_and(|(_, sc, _)| sc.mode() == crate::scales::SizeMode::Area);
                    let row_gk = crate::elements::ops::primary_row_group_key(chart, point.row);
                    record = Some(crate::orchestrator::elements_draw::ScatterPointRecord {
                        row_slot: point.row,
                        row_id,
                        group_key: row_gk,
                        data_x: point.x,
                        data_y: point.y,
                        px: base_screen[0],
                        py: base_screen[1],
                        radius: radius_f,
                        area_scaled,
                        rotation: row_override.rotation,
                        fill_rule: row_override.fill_rule,
                        blend: row_override.blend,
                        isolation: row_override.isolation,
                        color: resolved_style.color,
                        shape,
                        default_outline,
                        outline_override,
                        effects,
                    });
                }
                let collision_radius = if has_screen_step {
                    if let Some(rec) = &record {
                        swarm::collision_radius(
                            &rec.shape,
                            rec.radius,
                            &rec.outline_override,
                            rec.default_outline,
                            &rec.effects,
                            rec.area_scaled,
                            rec.rotation,
                        )?
                    } else {
                        let default_outline = default_point_outline(
                            &resolved_style,
                            &crate::elements::model::LocalEditRecord::default(),
                        );
                        swarm::collision_radius(
                            &resolved_style.shape,
                            f64::from(resolved_style.radius),
                            &crate::style::StyleOverride::Inherited,
                            default_outline,
                            &[],
                            false,
                            None,
                        )?
                    }
                } else {
                    1
                };
                if has_screen_step {
                    crate::data::source::push_source(
                        &mut marks,
                        projected::Mark::new(
                            point,
                            collision_radius,
                            [off_x, off_y],
                            pending.len(),
                        ),
                    )?;
                }
                pending.push(PendingPoint {
                    row_slot: point.row,
                    row_id,
                    data_x: point.x,
                    data_y: point.y,
                    base_screen,
                    final_screen: base_screen,
                    label_radius,
                    drawn: true,
                    style: Some(resolved_style),
                    record,
                });
            }
        }
        let panel = projection.panel_box();
        if has_screen_step {
            projected::place(&mut marks, chart, projection, panel_path, Some(fit_scope))?;
            for mark in marks {
                let p = &mut pending[mark.target];
                for (value, delta) in p.final_screen.iter_mut().zip(mark.delta) {
                    *value += delta;
                    if !value.is_finite() {
                        return Err(Error::Render(
                            format!(
                                "scatter position produces a non-finite screen anchor at slot {}",
                                p.row_slot
                            )
                            .into(),
                        )
                        .into());
                    }
                }
            }
        }
        let mut point_records = Vec::new();
        if track_records {
            crate::data::source::reserve_source(&mut point_records, pending.len())?;
        }
        let mut outline_disks: Vec<(f64, f64, f64)> = Vec::new();
        let mut min_visible_radius: Option<u32> = None;
        let mut outline_omission_blocked = false;
        for mut point in pending {
            let [x, y] = point.final_screen;
            if let Some(label_radius) = point.label_radius {
                if labels.is_some()
                    && x >= panel.x0
                    && x <= panel.x1
                    && y >= panel.y0
                    && y <= panel.y1
                {
                    crate::render::backend::reserve_text_records(label_anchors, 1)?;
                    label_anchors.push((
                        point.row_slot,
                        LabelAnchor {
                            point: Point2D::new(x, y),
                            data: (point.data_x, point.data_y),
                            radius: label_radius,
                        },
                    ));
                }
            }
            if !point.drawn {
                continue;
            }
            let Some(resolved_style) = point.style.take() else {
                continue;
            };
            if let Some(rec) = point.record.as_mut() {
                rec.px += x - point.base_screen[0];
                rec.py += y - point.base_screen[1];
            }
            if check_outline_omission && !outline_omission_blocked {
                min_visible_radius =
                    Some(min_visible_radius.map_or(resolved_style.radius, |prev| {
                        prev.min(resolved_style.radius)
                    }));
                let (px, py, active_r, active_shape, active_stroke_w, has_effects) =
                    if let Some(rec) = &point.record {
                        let stroke_w = match &rec.outline_override {
                            crate::style::StyleOverride::Set(st) => {
                                if st.is_invisible() {
                                    0.0
                                } else {
                                    st.get_width()
                                }
                            }
                            crate::style::StyleOverride::Disabled => 0.0,
                            crate::style::StyleOverride::Inherited => {
                                rec.default_outline.map_or(0.0, |(_, w)| w)
                            }
                        };
                        (
                            rec.px,
                            rec.py,
                            rec.radius,
                            &rec.shape,
                            stroke_w,
                            !rec.effects.is_empty(),
                        )
                    } else {
                        let stroke_w = resolved_style
                            .outline
                            .as_ref()
                            .and_then(|o| o.width_for_radius(resolved_style.radius).ok())
                            .map_or(0.0, crate::render::coordinates::CanonicalCoordinate::value);
                        (
                            x,
                            y,
                            f64::from(resolved_style.radius),
                            &resolved_style.shape,
                            stroke_w,
                            false,
                        )
                    };
                if has_effects {
                    outline_omission_blocked = true;
                } else if let Some(outer_r) =
                    marker_outer_radius(active_shape, active_r, active_stroke_w)
                {
                    crate::data::source::reserve_source(&mut outline_disks, 1)?;
                    outline_disks.push((px, py, outer_r));
                } else {
                    outline_omission_blocked = true;
                }
            }
            if let Some(rec) = point.record.take() {
                point_records.push(rec);
            }
            let row_gk = crate::elements::ops::primary_row_group_key(chart, point.row_slot);
            let meta = ScatterPointMeta::row(point.row_slot, point.row_id)
                .with_group(row_gk)
                .with_member(chart.input_ref().cell_member(point.row_slot)?)
                .with_data_pos(Some((point.data_x, point.data_y)));
            let prev_len = groups.len();
            push_point(&mut groups, Point2D::new(x, y), resolved_style)?;
            if groups.len() > prev_len {
                point_meta.push(vec![meta]);
            } else if let Some(last) = point_meta.last_mut() {
                last.push(meta);
            }
        }
        if check_outline_omission
            && !outline_omission_blocked
            && min_visible_radius.is_some_and(|min_r| {
                theme
                    .erodes_small_point_on_matching_background(bare_surface, min_r)
                    .unwrap_or(false)
            })
            && all_marker_bounds_disjoint(&outline_disks)?
        {
            for (_, style) in &mut groups {
                style.outline = None;
            }
            for rec in &mut point_records {
                rec.default_outline = None;
            }
        }
        Ok((
            ScatterPayload {
                clip: panel,
                labels: PlacedLabels::default(),
                groups,
                point_meta,
                vector_override: None,
                domain_expansions: [None; 2],
            },
            point_records,
        ))
    }
}

fn point_outline_override(
    chart: &PlotDescription,
    row_override: &crate::elements::model::LocalEditRecord,
    shape: &crate::style::PointShape,
    resolved_style: &PointStyle,
    radius_f: f64,
) -> Result<crate::style::StyleOverride<crate::style::Stroke>, Error> {
    let mut outline_override = if matches!(
        row_override.point_outline,
        crate::style::StyleOverride::Inherited
    ) {
        chart.point_outline_stroke_spec().clone()
    } else {
        row_override.point_outline.clone()
    };
    if (row_override.edge_color.is_some()
        || row_override.edge_width.is_some()
        || row_override.edge_alpha.is_some())
        && !matches!(outline_override, crate::style::StyleOverride::Disabled)
    {
        let base_stroke = match &outline_override {
            crate::style::StyleOverride::Set(s) => s.clone(),
            crate::style::StyleOverride::Inherited => {
                if shape.is_stroke_only() {
                    shape.builtin_vector_stroke(resolved_style.color, radius_f)?
                } else {
                    let (c, w) = resolved_style
                        .outline
                        .as_ref()
                        .and_then(|o| {
                            o.width_for_radius(resolved_style.radius)
                                .ok()
                                .map(|w| (o.color, w.value()))
                        })
                        .unwrap_or((crate::Color::rgb(255, 255, 255), 1.0));
                    crate::style::Stroke::new(c, w)?
                }
            }
            crate::style::StyleOverride::Disabled => unreachable!(),
        };
        let mut updated = base_stroke;
        if let Some(ec) = row_override
            .edge_color
            .as_ref()
            .and_then(crate::scales::ColorChannel::fixed_color)
        {
            updated = updated.paint(ec);
        }
        if let Some(ew) = row_override.edge_width {
            updated = updated.width(ew)?;
        }
        if let Some(ea) = row_override
            .edge_alpha
            .as_ref()
            .and_then(crate::alpha::AlphaEncoding::get_fixed)
        {
            if let crate::style::Paint::Solid(c) = *updated.get_paint() {
                updated = updated.paint(c.with_alpha(ea.clamp(0.0, 1.0)));
            }
        }
        outline_override = crate::style::StyleOverride::Set(updated);
    }
    if let (Some(op), crate::style::StyleOverride::Set(ref mut st)) =
        (row_override.opacity, &mut outline_override)
    {
        if let crate::style::Paint::Solid(c) = st.get_paint() {
            *st = st
                .clone()
                .paint(c.with_alpha((c.get_alpha() * op).clamp(0.0, 1.0)));
        }
    }
    Ok(outline_override)
}

fn default_point_outline(
    style: &PointStyle,
    row_override: &crate::elements::model::LocalEditRecord,
) -> Option<(crate::Color, f64)> {
    style.outline.as_ref().and_then(|o| {
        o.width_for_radius(style.radius).ok().map(|w| {
            let col = match row_override.opacity {
                Some(op) => o
                    .color
                    .with_alpha((o.color.get_alpha() * op).clamp(0.0, 1.0)),
                None => o.color,
            };
            (col, w.value())
        })
    })
}

fn marker_outer_radius(
    shape: &crate::style::PointShape,
    radius: f64,
    stroke_width: f64,
) -> Option<f64> {
    swarm::builtin_marker_outer_radius(shape, radius, stroke_width)
}

fn ordered_f64(value: f64) -> u64 {
    let bits = value.to_bits();
    if bits >> 63 != 0 {
        !bits
    } else {
        bits ^ (1_u64 << 63)
    }
}

/// Prove marker separation with a sweep over conservative ink bounds.
/// Reserve a coordinate quantum for rounding of the projected centers
/// and paths. Active vertical intervals are disjoint until a collision
/// is found, so each insertion only needs its two neighbors.
fn all_marker_bounds_disjoint(disks: &[(f64, f64, f64)]) -> Result<bool, Error> {
    if disks.len() <= 1 {
        return Ok(true);
    }
    let quantum = crate::render::coordinates::CanonicalCoordinate::from_quanta(1).value();
    let left = |i: usize| disks[i].0 - disks[i].2 - quantum;
    let right = |i: usize| disks[i].0 + disks[i].2 + quantum;
    let top = |i: usize| disks[i].1 - disks[i].2 - quantum;
    let bottom = |i: usize| disks[i].1 + disks[i].2 + quantum;
    let mut left_order = crate::data::source::collect_source((0..disks.len()).map(Ok))?;
    let mut right_order = crate::data::source::collect_source((0..disks.len()).map(Ok))?;
    crate::data::source::sort_source_by(&mut left_order, |&a, &b| left(a).total_cmp(&left(b)))?;
    crate::data::source::sort_source_by(&mut right_order, |&a, &b| right(a).total_cmp(&right(b)))?;

    let key = |i: usize| (ordered_f64(top(i)), i);
    let mut active = std::collections::BTreeSet::new();
    let mut expired = 0;
    for i in left_order {
        crate::operation::check()?;
        while let Some(&j) = right_order.get(expired).filter(|&&j| right(j) < left(i)) {
            active.remove(&key(j));
            expired += 1;
        }
        let current = key(i);
        let above = active.range(..current).next_back();
        let below = active.range(current..).next();
        if above.is_some_and(|&(_, j)| bottom(j) >= top(i))
            || below.is_some_and(|&(_, j)| top(j) <= bottom(i))
        {
            return Ok(false);
        }
        active.insert(current);
    }
    Ok(true)
}

impl ScatterPayload {
    /// Observe the winning paint before panel clipping. Vector markers retain
    /// fractional radii, edited outlines and offsets absent from PointStyle.
    fn record_points(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
        clip: crate::layout::PixelRect,
        root_height: f64,
        measure_ink: bool,
    ) -> Result<Option<crate::render::geometry::GeometryBox>, Error> {
        use crate::render::geometry::GeometryBox;
        let native = measure_ink && self.vector_override.is_none();
        let mut ink: Option<GeometryBox> = None;
        for (points, style) in &self.groups {
            crate::render::geometry::scatter_bounds(points, style, |bounds| {
                crate::operation::check()?;
                if let Some(b) = bounds.filter(|_| native) {
                    ink = Some(ink.map_or(b, |prev| prev.union(b)));
                }
                geometry.record(bounds, Some(clip))
            })?;
        }
        let Some(vector) = self.vector_override.as_ref().filter(|_| measure_ink) else {
            return Ok(ink);
        };
        let bounds = crate::elements::drawn::compute_clipped_ink_bounds(
            &vector.ops,
            &[],
            root_height,
            None,
        )?;
        Ok(bounds.map(|r| GeometryBox {
            left: r.left(),
            right: r.left() + r.width(),
            bottom: root_height - r.top() - r.height(),
            top: root_height - r.top(),
            weight: 1.0,
        }))
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        with_clip(backend, self.clip, |backend| {
            crate::elements::primary_emit::with_mark_tag(
                backend,
                &crate::elements::primary_emit::PrimaryMarkTag::role(
                    crate::elements::ElementRole::Point,
                ),
                |backend| {
                    if let Some(tagged) = &self.vector_override {
                        crate::orchestrator::elements_draw::replay_tagged_draw_ops(
                            tagged,
                            crate::elements::ElementRole::Point,
                            backend,
                        )?;
                        return Ok(());
                    }
                    if self.point_meta.len() == self.groups.len() {
                        for ((points, style), metas) in
                            self.groups.iter().zip(self.point_meta.iter())
                        {
                            backend.draw_scatter_tagged(points, style, metas)?;
                        }
                    } else {
                        for (points, style) in &self.groups {
                            backend.draw_scatter(points, style)?;
                        }
                    }
                    Ok(())
                },
            )
        })?;
        self.labels.record_hidden(backend)?;
        PlacedLabel::draw_all(&self.labels.visible, backend, self.clip)
    }
}

/// Measure the assigned Scatter payload from root-prepared scientific inputs.
/// Projection may change with the assignment; capture only draws this payload.
pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let bare_surface = chart
        .is_first_paint_layer(crate::elements::LayerSlot::Primary)
        .then_some(&**request);
    measure_overlay_marks(chart, context, request, layout, bare_surface)
}

/// Measure Scatter marks on a host or standalone surface; `bare_surface` is
/// `Some` only when no earlier layer paints between that surface and these marks.
pub(crate) fn measure_overlay_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
    bare_surface: Option<&crate::theme::ResolvedTheme>,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let theme = request;
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Scatter(marks)
        | crate::orchestrator::registration::FamilyRef::Strip(marks) => Some(marks),
        _ => None,
    })
    .ok_or_else(|| {
        Error::Render(
            "Scatter measurement requires root-prepared semantics for its component".into(),
        )
    })?;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let shape_ov = chart.point_shape_override_spec();
    let outline_ov = chart.point_outline_stroke_spec();
    let effects_ov = chart.primary_path_effects_spec();
    let has_overrides = crate::elements::ops::has_primary_child_overrides(
        chart,
        crate::elements::ElementRole::Point,
        None,
    );
    let fractional_fixed_size = chart
        .point_size_fixed_spec()
        .is_some_and(|r| r > 0.0 && (r - r.round()).abs() > 1e-9);
    let need_vector = matches!(shape_ov, Some(crate::style::PointShape::Path(_)))
        || (shape_ov.is_some() && chart.point_size_spec().is_some())
        || matches!(outline_ov, crate::style::StyleOverride::Set(_))
        || !effects_ov.is_empty()
        || fractional_fixed_size
        || has_overrides;
    let panel_path = context.registered.scope.local_panel_path();
    let facet_panel = context
        .registered
        .scope
        .numeric_owner
        .original_facet
        .is_some()
        .then_some(&panel_path);
    let mut label_anchors = Vec::new();
    let fit_panel_path = context.registered.scope.panel_path();
    let (mut payload, point_records) = prepared.project(
        chart,
        context
            .registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        &layout.projection,
        theme,
        bare_surface,
        data,
        has_overrides,
        need_vector,
        facet_panel,
        &mut label_anchors,
        &fit_panel_path,
        context.fit_scope(),
    )?;
    let dimensions = context.assignment.local.dimensions;
    let (w, h) = dimensions.canvas_size().layout_dimensions()?;
    if need_vector {
        payload.vector_override = crate::orchestrator::elements_draw::build_scatter_vector_ops(
            &point_records,
            (w, h),
            &layout.projection,
            &context.registered.appearance,
        )?;
    }
    if let Some(tagged) = &mut payload.vector_override {
        if chart.input_ref().paired_shape().is_some() {
            for span in &mut tagged.spans {
                crate::operation::check()?;
                if let Some(slot) = span.meta.row_slot {
                    span.meta.member_key = chart.input_ref().cell_member(slot)?;
                }
            }
        }
    }
    if let Some(labels) = LabelGroup::new(context.registered) {
        let frame =
            crate::coordinates::space::FrameContext::from_projection(&layout.projection, w, h)
                .with_secondary_temporal(Some(&context.registered.secondary_temporal));
        let mut markers = super::point_labels::Markers::default();
        if labels.repels() {
            if let Some(vector) = &payload.vector_override {
                markers.vector(vector)?;
            } else {
                for ((points, style), meta) in payload.groups.iter().zip(&payload.point_meta) {
                    markers.native(points, style, meta, h, |_| true)?;
                }
            }
        }
        payload.labels = labels.measure(
            label_anchors,
            markers,
            &theme.with_text_projection(context.registered, layout, dimensions),
            &frame,
            payload.clip,
            context.fit_scope(),
        )?;
    }
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    let root =
        crate::elements::primary_emit::primary_root_record(chart, &chart.identity, facet_panel);
    let visible = chart.primary_present_spec()
        && root.visible.unwrap_or_else(|| chart.primary_visible_spec())
        && root.opacity != Some(0.0);
    let axes = context
        .axis_pair(crate::orchestrator::assignment::AxisPairScope::Pair)?
        .axes;
    let windows = context.registered.raw_windows();
    let automatic = [0, 1].map(|side| {
        windows[side].is_none()
            && axes[side].domain.provenance != crate::layout::RangeProvenance::Configured
    });
    if let Some(bounds) =
        payload.record_points(&mut geometry, clip, h, visible && automatic.contains(&true))?
    {
        payload.domain_expansions = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.ranges,
            &layout.projection,
            bounds,
            automatic,
            context.fit_scope(),
        )?;
    }
    for label in &payload.labels.visible {
        label.record(&mut geometry, clip)?;
    }
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Scatter(payload),
            geometry,
        })?,
    ))
}
