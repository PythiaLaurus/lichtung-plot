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
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(crate) struct PreparedScatter {
    groups: Vec<ScatterGroup>,
    // Scientific extrema remain independent of marker visibility.
    ranges: [(f64, f64); 2],
}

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
    alpha: ObservationAlpha,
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
            crate::orchestrator::registration::FamilyRef::Scatter(marks) => Some(marks),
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
    let crate::orchestrator::registration::PreparedFamily::Scatter(marks) = &reg.family else {
        return Ok(());
    };
    let contains = super::point_labels::label_windows(host, reg, filter)?;
    let mut rows = Vec::new();
    for point in marks.groups.iter().flat_map(|g| &g.points) {
        crate::operation::check()?;
        if contains(point.x, point.y) {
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
        let style = chart.point_style(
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

        let ranges = [
            crate::data::min_max(rows.iter().map(|(_, x, _)| *x), "scatter")?,
            crate::data::min_max(rows.iter().map(|(_, _, y)| *y), "scatter")?,
        ];
        let mut groups = Vec::new();
        if let Some(hue_col) = chart.hue_col() {
            let hues = crate::data::strict_strings(data, hue_col, "scatter")?;
            let retained_hues = crate::data::source::collect_source(
                rows.iter()
                    .map(|(row, _, _)| crate::data::source::copy_source_string(&hues[*row])),
            )?;
            let keys = crate::data::source::source_levels(&retained_hues)?;
            crate::data::source::reserve_source(&mut groups, keys.len())?;
            for label in keys {
                let count = rows
                    .iter()
                    .filter(|(row, _, _)| hues[*row] == label)
                    .count();
                let mut points = Vec::new();
                crate::data::source::reserve_source(&mut points, count)?;

                for &(row, x, y) in rows.iter().filter(|(row, _, _)| hues[*row] == label) {
                    points.push(ScatterPoint {
                        row: data.row_index(row),
                        x,
                        y,
                        alpha: ObservationAlpha::resolve(data, &alpha, row)?,
                    });
                }
                groups.push(ScatterGroup {
                    label: Some(label),
                    points,
                });
            }
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(ScatterGroup {
                label: None,
                points: crate::data::source::collect_source(rows.iter().map(|&(row, x, y)| {
                    Ok(ScatterPoint {
                        row: data.row_index(row),
                        x,
                        y,
                        alpha: ObservationAlpha::resolve(data, &alpha, row)?,
                    })
                }))?,
            });
        }
        chart.validate_categorical_colors(
            groups.iter().filter_map(|group| group.label.as_deref()),
        )?;
        Ok((Self { groups, ranges }, ranges))
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<CategoryColors, Error> {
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
        for &group_index in order {
            let Some(label) = &self.groups[group_index].label else {
                continue;
            };
            let color = map.color(label)?;
            entries.push(
                GuideSourceKey::hue_only(chart.point_legend_identity(label)?)?.with_point(
                    chart.legend_point_style(
                        theme,
                        color,
                        theme.marks.get_points().get_radii().get_scatter(),
                    ),
                    PointRole::Primary,
                ),
            );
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
        data: crate::data::PlotData<'_, '_>,
        has_overrides: bool,
        capture_records: bool,
        facet_panel: Option<&crate::layout::PanelPath>,
        label_anchors: &mut Vec<(usize, LabelAnchor)>,
    ) -> Result<
        (
            ScatterPayload,
            Vec<crate::orchestrator::elements_draw::ScatterPointRecord>,
        ),
        Error,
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
                ));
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
                    ));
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
                    ));
                }
                crate::scales::ColorChannel::Categorical(cats) if cats.len() != row_count => {
                    return Err(Error::Data(
                        format!(
                            "scatter categorical point_color length {} does not match row count {row_count}",
                            cats.len()
                        )
                        .into(),
                    ));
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
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        let resolved_numeric_color = match color_channel {
            Some(crate::scales::ColorChannel::Numeric { values, .. }) => {
                let selection = chart.continuous_selection_in(theme.color_scales())?;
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
                let raw_cols: Vec<Vec<Option<f64>>> = values
                    .iter()
                    .map(|col| (0..col.len()).map(|i| col.get(i).flatten()).collect())
                    .collect();
                let slices: Vec<&[Option<f64>]> = raw_cols.iter().map(Vec::as_slice).collect();
                let mut domains = scale.train_domains(&slices)?;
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
        let resolved_categorical_color: Option<
            std::collections::HashMap<crate::data::RawKey, crate::Color>,
        > = match color_channel {
            Some(crate::scales::ColorChannel::Categorical(cats)) => {
                let mut order = Vec::new();
                if let Some(shared_order) = scope_scales.categorical_order(
                    crate::elements::LayerSlot::Primary,
                    crate::scales::ScaleChannel::PointColor,
                    None,
                ) {
                    order.extend_from_slice(shared_order);
                } else {
                    for i in 0..cats.len() {
                        if let Some(key) = cats.key_at(i).or_else(|| {
                            cats.get(i)
                                .flatten()
                                .map(|raw| chart.resolve_level_key(Some(cats), raw))
                        }) {
                            if !order.contains(&key) {
                                order.push(key);
                            }
                        }
                    }
                }
                let explicit_cat = scope_scales
                    .categorical_scale(
                        crate::elements::LayerSlot::Primary,
                        crate::scales::ScaleChannel::PointColor,
                        None,
                    )
                    .or_else(|| chart.categorical_color_scale_spec());
                let palette = explicit_cat
                    .and_then(crate::theme::CategoricalColorScale::palette)
                    .map(crate::theme::QualitativePalette::colors);
                let mapping = explicit_cat.and_then(crate::theme::CategoricalColorScale::map);
                let count = order.len().max(1);
                let acc = AccentColors::resolve(theme.marks.get_accents(), count)?;
                let mut table = std::collections::HashMap::with_capacity(order.len());
                for (idx, key) in order.into_iter().enumerate() {
                    let mapped = mapping.and_then(|m| {
                        let key_str = match &key {
                            crate::data::RawKey::String(s) => Some(s.as_str()),
                            _ => None,
                        };
                        key_str.and_then(|ks| m.entries().find(|&(k, _)| k == ks).map(|(_, c)| c))
                    });
                    let col = if let Some(c) = mapped {
                        crate::Color::from(c)
                    } else if let Some(seeds) = palette.filter(|s| !s.is_empty()) {
                        crate::Color::from(seeds[idx % seeds.len()])
                    } else {
                        let (r, g, b) = acc.color(idx)?;
                        crate::Color::rgb(r, g, b)
                    };
                    table.insert(key, col);
                }
                Some(table)
            }
            _ => None,
        };
        let accent = self
            .groups
            .iter()
            .any(|group| group.label.is_none())
            .then(|| AccentColors::resolve(theme.marks.get_accents(), 1))
            .transpose()?;
        let mut point_records = Vec::new();
        let track_records = has_overrides || capture_records;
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
            let base_style = chart.point_style(
                theme,
                color,
                theme.marks.get_points().get_radii().get_scatter(),
            );
            for point in &group.points {
                crate::operation::check()?;
                if projection
                    .x_breaks()
                    .iter()
                    .any(|b| b.contains_open(point.x))
                    || projection
                        .y_breaks()
                        .iter()
                        .any(|b| b.contains_open(point.y))
                {
                    continue;
                }
                let (x, y) = projection.project(point.x, point.y);
                if !x.is_finite() || !y.is_finite() {
                    continue;
                }
                let row_id = chart.source_row_map().and_then(|sr| sr.get(point.row));
                let row_override = if has_overrides {
                    let gk = crate::elements::ops::primary_row_group_key(chart, point.row);
                    crate::elements::ops::resolve_primary_observation_override(
                        chart,
                        crate::elements::ElementRole::Point,
                        None,
                        point.row,
                        row_id,
                        gk.as_ref(),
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
                // Marker and label visibility are independent. The label uses
                // the original observation's projected center and resolved radius.
                if let Some(labels) = &chart.payload.point_labels {
                    let panel = projection.panel_box();
                    if labels.display.get(point.row).flatten().is_some()
                        && x >= panel.x0
                        && x <= panel.x1
                        && y >= panel.y0
                        && y <= panel.y1
                    {
                        crate::render::backend::reserve_text_records(label_anchors, 1)?;
                        label_anchors.push((
                            point.row,
                            LabelAnchor {
                                point: Point2D::new(x, y),
                                data: (point.x, point.y),
                                radius: row_override.point_size.or(radius).unwrap_or(0.),
                            },
                        ));
                    }
                }
                if chart.is_label_collection() || row_override.visible == Some(false) {
                    continue;
                }
                let Some(mut radius_f) = radius else { continue };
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
                            match val {
                                None => {
                                    if let Some(miss) = scale.missing_color() {
                                        pt_style.color = miss;
                                    } else {
                                        continue;
                                    }
                                }
                                Some(cv) => {
                                    pt_style.color = scale.color_rgba(Some(cv))?;
                                }
                            }
                        }
                        crate::scales::ColorChannel::Categorical(cats) => {
                            let key = cats.key_at(point.row).or_else(|| {
                                cats.get(point.row)
                                    .flatten()
                                    .map(|raw| chart.resolve_level_key(Some(cats), raw))
                            });
                            if let Some(key) = key {
                                if let Some(col) = resolved_categorical_color
                                    .as_ref()
                                    .and_then(|t| t.get(&key))
                                {
                                    pt_style.color = *col;
                                }
                            }
                        }
                        crate::scales::ColorChannel::Components {
                            values,
                            scale: comp_spec,
                            ..
                        } => {
                            let tuple: Vec<Option<f64>> = values
                                .iter()
                                .map(|col| col.get(point.row).flatten())
                                .collect();
                            if tuple.iter().any(Option::is_none)
                                && comp_spec.get_missing().is_none()
                            {
                                continue;
                            }
                            let scale = resolved_component_color
                                .as_ref()
                                .expect("resolved component color scale");
                            pt_style.color = scale.color(&tuple)?;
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
                if track_records {
                    let shape = row_override
                        .point_shape
                        .clone()
                        .or_else(|| chart.point_shape_override_spec().cloned())
                        .unwrap_or_else(|| resolved_style.shape.clone());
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
                    let effects = row_override
                        .path_effects
                        .clone()
                        .unwrap_or_else(|| chart.primary_path_effects_spec().to_vec());
                    let default_outline = resolved_style.outline.as_ref().and_then(|o| {
                        o.width_for_radius(resolved_style.radius).ok().map(|w| {
                            let col = match row_override.opacity {
                                Some(op) => o
                                    .color
                                    .with_alpha((o.color.get_alpha() * op).clamp(0.0, 1.0)),
                                None => o.color,
                            };
                            (col, w.value())
                        })
                    });
                    if let (Some(op), crate::style::StyleOverride::Set(ref mut st)) =
                        (row_override.opacity, &mut outline_override)
                    {
                        if let crate::style::Paint::Solid(c) = st.get_paint() {
                            *st = st
                                .clone()
                                .paint(c.with_alpha((c.get_alpha() * op).clamp(0.0, 1.0)));
                        }
                    }
                    let area_scaled = size_channel
                        .is_some_and(|(_, sc, _)| sc.mode() == crate::scales::SizeMode::Area);
                    let (off_x, off_y) = row_override.placement_offset.unwrap_or((0.0, 0.0));
                    let row_gk = crate::elements::ops::primary_row_group_key(chart, point.row);
                    point_records.push(crate::orchestrator::elements_draw::ScatterPointRecord {
                        row_slot: point.row,
                        row_id,
                        group_key: row_gk,
                        data_x: point.x,
                        data_y: point.y,
                        px: x + off_x,
                        py: y - off_y,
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
                let row_gk = crate::elements::ops::primary_row_group_key(chart, point.row);
                let meta = ScatterPointMeta::row(point.row, row_id)
                    .with_group(row_gk)
                    .with_data_pos(Some((point.x, point.y)));
                let prev_len = groups.len();
                push_point(&mut groups, Point2D::new(x, y), resolved_style)?;
                if groups.len() > prev_len {
                    point_meta.push(vec![meta]);
                } else if let Some(last) = point_meta.last_mut() {
                    last.push(meta);
                }
            }
        }
        Ok((
            ScatterPayload {
                clip: projection.panel_box(),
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
    let theme = request;
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Scatter(marks) => Some(marks),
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
    let need_vector = shape_ov.is_some()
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
    let (mut payload, point_records) = prepared.project(
        chart,
        context
            .registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        &layout.projection,
        theme,
        data,
        has_overrides,
        need_vector,
        facet_panel,
        &mut label_anchors,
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
