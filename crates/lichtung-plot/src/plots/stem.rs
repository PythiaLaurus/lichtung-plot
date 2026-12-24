//! Two-dimensional stem (lollipop) plot implementation.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated row and category counts are converted to bounded plotting coordinates"
)]

use std::collections::HashMap;

use crate::alpha::{
    marks::{line_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::coordinates::{AxisValue, Orientation};
use crate::data::category::{CategoryKey, RawCategory};
use crate::data::{AxisValues, PlotData, QuantityValues};
use crate::decorations::legend::source::PointRole;
use crate::decorations::legend::GuideSourceKey;
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::ElementRole;
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::{with_clip, Backend, LineStyle, Point2D, PointStyle};
use crate::spec::{PlotMeasureContext, StemHead};
use crate::theme::{AccentColors, CategoryColors};
use crate::units::Unit;
use crate::{Color, Error};

#[derive(Debug)]
struct StemRecord {
    row: usize,
    position: f64,
    value: f64,
    baseline: f64,
    point_alpha: ObservationAlpha,
    line_alpha: ObservationAlpha,
}

#[derive(Debug)]
struct StemGroup {
    label: Option<String>,
    stems: Vec<StemRecord>,
}

#[derive(Debug)]
pub(crate) struct PreparedStem {
    groups: Vec<StemGroup>,
    orientation: Orientation,
    head: StemHead,
    pub(crate) ranges: [(f64, f64); 2],
}

fn axis_spec(chart: &PlotDescription, side: usize) -> &crate::layout::AuthoredAxisSpec {
    if side == 0 {
        chart.x_axis_spec()
    } else {
        chart.y_axis_spec()
    }
}

fn convert_baseline_unit(
    chart: &PlotDescription,
    value_side: usize,
    value: f64,
    from: Option<&Unit>,
    to: Option<&Unit>,
) -> Result<f64, Error> {
    match (from, to) {
        (Some(from), Some(to)) => from
            .converter_in(to, chart.axis_equivalency(value_side))?
            .convert(value),
        (Some(from), None) => Err(Error::Data(
            format!("stem baseline has unit {from:?}, but the value axis has no declared unit")
                .into(),
        )),
        (None, _) => Ok(value),
    }
}

fn resolve_stem_baselines(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    value_side: usize,
) -> Result<Vec<f64>, Error> {
    let converter = chart.estimate_converter(value_side)?;
    let source_unit = chart.source_unit(value_side).cloned();
    let count = data.height();
    let declaration = chart.bar_baseline_spec();
    let Some(declaration) = declaration else {
        let target = converter.as_ref().map_or(Ok(0.0), |map| map.convert(0.0))?;
        return Ok(vec![target; count]);
    };

    let convert_scalar = |value: &AxisValue, unit: Option<&Unit>| -> Result<f64, Error> {
        let AxisValue::Numeric(raw) = value else {
            return Err(Error::Data(
                format!(
                    "stem baseline requires numeric values, got {}",
                    value.type_name()
                )
                .into(),
            ));
        };
        if !raw.is_finite() {
            return Err(Error::Data("stem baseline must be finite".into()));
        }
        let in_source = convert_baseline_unit(chart, value_side, *raw, unit, source_unit.as_ref())?;
        converter
            .as_ref()
            .map_or(Ok(in_source), |map| map.convert(in_source))
    };

    if let Some(constant) = declaration.get_constant() {
        let resolved = convert_scalar(constant, None)?;
        return Ok(vec![resolved; count]);
    }

    let Some(values) = declaration.get_values() else {
        return Err(Error::Data(
            "stem baseline has neither constant nor bound values".into(),
        ));
    };

    match values {
        QuantityValues::Scalar(value) => {
            let resolved = convert_scalar(value, None)?;
            Ok(vec![resolved; count])
        }
        QuantityValues::Vector(axis) => {
            let AxisValues::Numeric(column) = axis else {
                return Err(Error::Data(
                    format!("stem baseline requires numeric values, got {}", axis.name()).into(),
                ));
            };
            let parent_len = chart.row_count();
            if column.len() != parent_len {
                return Err(Error::Data(
                    format!(
                        "stem baseline has {} rows for {} observations",
                        column.len(),
                        parent_len
                    )
                    .into(),
                ));
            }
            let unit = column.get_unit();
            let mut out = Vec::new();
            crate::data::source::reserve_source(&mut out, count)?;
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let raw = column.get(parent_slot).flatten().ok_or_else(|| {
                    Error::Data(
                        format!(
                            "stem baseline contains null at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    )
                })?;
                if !raw.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "stem baseline contains non-finite value at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                }
                let in_source =
                    convert_baseline_unit(chart, value_side, raw, unit, source_unit.as_ref())?;
                let target = converter
                    .as_ref()
                    .map_or(Ok(in_source), |map| map.convert(in_source))?;
                out.push(target);
            }
            Ok(out)
        }
        QuantityValues::Matrix(_) | QuantityValues::Keyed(_) => Err(Error::Data(
            "stem baseline accepts a scalar constant or observation-aligned numeric values".into(),
        )),
    }
}

fn validate_scale_domain(
    scale: &crate::coordinates::AxisScale,
    value: f64,
    what: &str,
    default_zero: bool,
) -> Result<(), Error> {
    if scale.forward(value).is_err() {
        if default_zero {
            return Err(Error::Data(
                format!(
                    "stem: nonlinear value axis cannot use default baseline {value}; specify an explicit in-domain baseline"
                )
                .into(),
            ));
        }
        return Err(Error::Data(
            format!("stem: {what} {value} is outside the configured axis scale domain").into(),
        ));
    }
    Ok(())
}

pub(crate) type PreparedStemResult = (
    PreparedStem,
    [(f64, f64); 2],
    [Option<Vec<String>>; 2],
    Vec<CategoryKey>,
);

impl PreparedStem {
    #[expect(
        clippy::too_many_lines,
        reason = "resolves categorical/numeric/temporal positions, baselines, groups and domains in one pass"
    )]
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        facet_conditions: Option<&[String]>,
    ) -> Result<PreparedStemResult, Error> {
        data.validate_row_source()?;
        let PlotInput::Stem {
            position,
            value,
            orientation,
        } = chart.input_ref()
        else {
            return Err(Error::Render("stem: mismatched plot input".into()));
        };
        let orientation = *orientation;
        let head = chart.stem_head_spec();
        if position.len() != value.len() {
            return Err(Error::Data(
                format!(
                    "stem: position has {} rows but value has {} rows",
                    position.len(),
                    value.len()
                )
                .into(),
            ));
        }
        let count = data.height();
        if count == 0 {
            return Err(Error::Data("stem: no rows".into()));
        }

        let position_side = usize::from(orientation == Orientation::Horizontal);
        let value_side = 1 - position_side;
        let pos_col = if position_side == 0 {
            chart.x_col()
        } else {
            chart.y_col()
        }
        .ok_or_else(|| Error::Data("stem: position column not set".into()))?;
        let val_col = if value_side == 0 {
            chart.x_col()
        } else {
            chart.y_col()
        }
        .ok_or_else(|| Error::Data("stem: value column not set".into()))?;

        // Resolve positions (categorical, numeric, or temporal).
        let mut categories: Option<Vec<String>> = None;
        let mut positions = Vec::new();
        crate::data::source::reserve_source(&mut positions, count)?;

        let is_categorical = matches!(position, AxisValues::Category(_) | AxisValues::Keys(_));
        if is_categorical {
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
                let label = match position {
                    AxisValues::Category(cat) => crate::data::strict_category_at(
                        cat,
                        parent_slot,
                        data.source_row(row),
                        "stem position",
                    )?
                    .to_owned(),
                    AxisValues::Keys(keys) => {
                        let key = keys.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!(
                                    "stem position contains null at source row {}",
                                    data.source_row(row)
                                )
                                .into(),
                            )
                        })?;
                        crate::labels::format_raw_key_identity(key)
                    }
                    _ => unreachable!("checked categorical"),
                };
                let idx = if let Some(&existing) = index_by_level.get(&label) {
                    existing
                } else {
                    let idx = levels.len();
                    let copied = crate::data::source::copy_source_string(&label)?;
                    index_by_level.insert(copied.clone(), idx);
                    levels.push(copied);
                    idx
                };
                positions.push(idx as f64 + 0.5);
            }
            categories = Some(levels);
        } else {
            let raw_positions = crate::data::strict_finite_f64(data, pos_col, "stem position")?;
            let pos_scale = &axis_spec(chart, position_side).scale;
            for (row, &pos) in raw_positions.iter().enumerate() {
                crate::operation::check()?;
                if !pos.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "stem position contains non-finite value at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                }
                validate_scale_domain(pos_scale, pos, "position", false)?;
                positions.push(pos);
            }
        }

        // Resolve numeric values and baselines.
        let values = crate::data::strict_finite_f64(data, val_col, "stem value")?;
        let baselines = resolve_stem_baselines(chart, data, value_side)?;
        let value_scale = &axis_spec(chart, value_side).scale;
        let default_zero = chart.bar_baseline_spec().is_none();
        for row in 0..count {
            crate::operation::check()?;
            let v = values[row];
            let b = baselines[row];
            if !v.is_finite() {
                return Err(Error::Data(
                    format!(
                        "stem value contains non-finite value at source row {}",
                        data.source_row(row)
                    )
                    .into(),
                ));
            }
            validate_scale_domain(value_scale, b, "baseline", default_zero)?;
            validate_scale_domain(value_scale, v, "value", false)?;
        }

        // Validate optional group and hue.
        if let Some(group) = chart.legend_group_values() {
            if group.len() != chart.row_count() {
                return Err(Error::Data(
                    format!(
                        "stem: group has {} rows for {} observations",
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
                    "stem group",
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

        let point_alpha_spec =
            chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
        let line_alpha_spec =
            chart.prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Observation, &[])?;

        let make_record = |row: usize| -> Result<StemRecord, Error> {
            let point_alpha = ObservationAlpha::resolve(data, &point_alpha_spec, row)?;
            let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;
            Ok(StemRecord {
                row: point_alpha.slot,
                position: positions[row],
                value: values[row],
                baseline: baselines[row],
                point_alpha,
                line_alpha,
            })
        };

        let mut groups = Vec::new();
        let mut hues_out = Vec::new();
        if let Some(hue_col) = chart.hue_col() {
            let hue_field = chart.legend_hue_values().map_or_else(
                || crate::data::category::RawField::new(hue_col),
                |values| crate::data::category::RawField::new(values.name()),
            )?;
            let hues = crate::data::strict_strings(data, hue_col, "stem")?;
            let by_hue =
                crate::elements::ops::grouped_indices(count, None, |row| Some(hues[row].as_str()))?;
            crate::data::source::reserve_source(&mut groups, by_hue.len())?;
            crate::data::source::reserve_source(&mut hues_out, by_hue.len())?;
            for (indices, label) in by_hue {
                let stems =
                    crate::data::source::collect_source(indices.into_iter().map(make_record))?;
                let copied = label
                    .map(crate::data::source::copy_source_string)
                    .transpose()?;
                if let Some(ref name) = copied {
                    hues_out.push(CategoryKey::from_raw(
                        hue_field.clone(),
                        RawCategory::new(name)?,
                    ));
                }
                groups.push(StemGroup {
                    label: copied,
                    stems,
                });
            }
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(StemGroup {
                label: None,
                stems: crate::data::source::collect_source((0..count).map(make_record))?,
            });
        }

        chart.validate_categorical_colors(
            groups.iter().filter_map(|group| group.label.as_deref()),
        )?;

        let pos_range = if let Some(ref levels) = categories {
            (0.0, levels.len() as f64)
        } else {
            crate::data::min_max(positions.iter().copied(), "stem position")?
        };
        let val_range = crate::data::min_max(
            values.iter().copied().chain(baselines.iter().copied()),
            "stem value",
        )?;

        let (ranges, cat_pair) = match orientation {
            Orientation::Vertical => ([pos_range, val_range], [categories, None]),
            Orientation::Horizontal => ([val_range, pos_range], [None, categories]),
        };

        Ok((
            Self {
                groups,
                orientation,
                head,
                ranges,
            },
            ranges,
            cat_pair,
            hues_out,
        ))
    }

    pub(crate) fn checked_primary_mark_count(&self) -> Result<u128, Error> {
        self.groups.iter().try_fold(0_u128, |count, group| {
            count
                .checked_add(group.stems.len() as u128)
                .ok_or_else(|| Error::Render("stem primary mark count overflowed".into()))
        })
    }

    pub(crate) fn color_keys(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .filter_map(|group| group.label.as_deref())
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<(), Error> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let point_style = chart.legend_point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_scatter(),
        );
        let stroke_style = stem_base_line_style(theme, (0, 0, 0));
        for stem in self.groups.iter().flat_map(|g| &g.stems) {
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Observation,
                AlphaUnit::observation(stem.line_alpha),
                stem.line_alpha.value,
                stroke_style.clone(),
                false,
            )?;
            if self.head != StemHead::None {
                guide.point(
                    AlphaGlyphRole::Primary,
                    stem.point_alpha,
                    point_style.clone(),
                    false,
                )?;
            }
        }
        Ok(())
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

    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>, Error> {
        if let Some(global) = binding.parent.as_deref() {
            let mut order = Vec::new();
            crate::data::source::reserve_source(&mut order, self.groups.len())?;
            for key in global.values() {
                if let Some(idx) = self
                    .groups
                    .iter()
                    .position(|g| g.label.as_deref() == Some(key))
                {
                    order.push(idx);
                }
            }
            for (idx, group) in self.groups.iter().enumerate() {
                if group.label.is_none() || !order.contains(&idx) {
                    order.push(idx);
                }
            }
            Ok(order)
        } else {
            Ok((0..self.groups.len()).collect())
        }
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[usize],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let colors = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        if chart.hue_col().is_some() {
            crate::data::source::reserve_source(&mut entries, order.len())?;
            for &idx in order {
                let Some(group) = self.groups.get(idx) else {
                    continue;
                };
                let Some(label) = group.label.as_deref() else {
                    continue;
                };
                let color = colors.color(label)?;
                let identity = chart.point_legend_identity(label)?;
                let entry = match self.head {
                    StemHead::Circle => GuideSourceKey::hue_only(identity)?.with_point(
                        chart.legend_point_style(
                            theme,
                            color,
                            theme.marks.get_points().get_radii().get_scatter(),
                        ),
                        PointRole::Primary,
                    ),
                    StemHead::None => GuideSourceKey::hue_only(identity)?.with_line(
                        stem_base_line_style(theme, color),
                        crate::decorations::legend::source::LineRole::SeriesLine,
                    ),
                };
                entries.push(entry);
            }
        }
        Ok(entries)
    }
}

fn stem_base_line_style(theme: &crate::theme::ResolvedTheme, color: (u8, u8, u8)) -> LineStyle {
    let mut style = theme
        .marks
        .get_strokes()
        .get_connectors()
        .get_dumbbell_connector()
        .backend_style();
    style.color = Color::rgb(color.0, color.1, color.2);
    style
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Stem(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Stem intrinsic requires root-prepared marks".into()))?;
    let count = prepared.checked_primary_mark_count()?;
    if count == 0 {
        return Err(Error::Render("Stem has no retained primary marks".into()));
    }

    let mut head_w = 0.0_f64;
    let mut head_h = 0.0_f64;
    if prepared.head != StemHead::None {
        let style = chart.point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_scatter(),
        );
        crate::render::backend::validate_point_style(&style)?;
        if let Some(ink) = crate::render::geometry::point_ink_bounds(&style)? {
            head_w = ink.right - ink.left;
            head_h = ink.top - ink.bottom;
        }
    }
    let stem_w = crate::render::geometry::line_ink_width(&stem_base_line_style(theme, (0, 0, 0)))?;
    let width = head_w.max(stem_w);
    let height = head_h.max(stem_w);

    let reg = registered.expect("prepared Stem occurrence");
    let raw_windows = reg.raw_windows();
    let position_side = usize::from(prepared.orientation == Orientation::Horizontal);
    let min_x = if position_side == 0 {
        if let Some(cats) = reg.axes.groups(0) {
            let n = cats.raw.len().max(1) as f64;
            width.max(1.0 / 1024.0) * n
        } else if raw_windows[0].is_none() {
            width
        } else {
            0.0
        }
    } else if raw_windows[0].is_none() {
        width
    } else {
        0.0
    };
    let min_y = if position_side == 1 {
        if let Some(cats) = reg.axes.groups(1) {
            let n = cats.raw.len().max(1) as f64;
            height.max(1.0 / 1024.0) * n
        } else if raw_windows[1].is_none() {
            height
        } else {
            0.0
        }
    } else if raw_windows[1].is_none() {
        height
    } else {
        0.0
    };
    Ok((min_x, min_y))
}

#[derive(Debug)]
struct DrawnStemItem {
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<crate::data::GroupKey>,
    segments: std::ops::Range<usize>,
    stem_style: LineStyle,
    head: Option<(Point2D, PointStyle)>,
}

#[derive(Debug)]
pub(crate) struct StemPayload {
    clip: crate::layout::PixelRect,
    zero_line: Option<(std::ops::Range<usize>, LineStyle)>,
    segments: Vec<[Point2D; 2]>,
    items: Vec<DrawnStemItem>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl StemPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        with_clip(backend, self.clip, |backend| {
            if let Some((seg, style)) = &self.zero_line {
                with_mark_tag(
                    backend,
                    &PrimaryMarkTag::role(ElementRole::ReferenceLine),
                    |b| {
                        self.segments[seg.clone()]
                            .iter()
                            .try_for_each(|piece| b.draw_line(piece, style))
                    },
                )?;
            }
            for item in &self.items {
                let tag = PrimaryMarkTag::role(ElementRole::Stem)
                    .with_row(item.row_slot, item.row_id)
                    .with_group(item.group_key.clone());
                with_mark_tag(backend, &tag, |b| {
                    self.segments[item.segments.clone()]
                        .iter()
                        .try_for_each(|piece| b.draw_line(piece, &item.stem_style))
                })?;
            }
            for item in &self.items {
                if let Some((point, style)) = &item.head {
                    let tag = PrimaryMarkTag::role(ElementRole::StemHead)
                        .with_row(item.row_slot, item.row_id)
                        .with_group(item.group_key.clone());
                    with_mark_tag(backend, &tag, |b| {
                        b.draw_scatter(std::slice::from_ref(point), style)
                    })?;
                }
            }
            Ok(())
        })
    }
}

// Keep a row's visible pieces together. The tip is projected separately:
// it can be inside the gap, or on a retained edge with no adjacent line.
fn append_segments(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    start: (f64, f64),
    end: (f64, f64),
) -> Result<std::ops::Range<usize>, Error> {
    let first = segments.len();
    let mut append = |[(x0, y0), (x1, y1)]: [(f64, f64); 2]| -> Result<(), Error> {
        let start = projection.try_project(x0, y0)?;
        let end = projection.try_project(x1, y1)?;
        segments.push([Point2D::new(start.0, start.1), Point2D::new(end.0, end.1)]);
        Ok(())
    };
    let x = projection.x_breaks();
    let y = projection.y_breaks();
    if x.is_empty() && y.is_empty() {
        append([start, end])?;
    } else {
        for piece in crate::coordinates::scale::split_segment_by_breaks(start, end, x, y)? {
            append(piece.points)?;
        }
    }
    Ok(first..segments.len())
}

#[expect(
    clippy::too_many_lines,
    reason = "projects stem segments, optional heads, zero line and domain ink expansions together"
)]
pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let reg = context.registered;
    let crate::orchestrator::registration::FamilyRef::Stem(prepared) = reg.family.as_ref() else {
        return Err(Error::Render("Stem measurement requires root-prepared marks".into()).into());
    };
    let theme = request;
    let colors = prepared.resolved_colors(
        reg.categorical
            .as_ref()
            .ok_or_else(|| Error::Render("Stem requires prepared categorical colors".into()))?,
        theme,
        context.operation,
    )?;
    let default_rgb = AccentColors::resolve(theme.marks.get_accents(), 1)?.color(0)?;

    let visible = chart.primary_present_spec() && chart.primary_visible_spec();
    let clip = layout.projection.panel_box();

    let mut items = Vec::new();
    let mut segments = Vec::new();
    let projection = &layout.projection;
    let total = usize::try_from(prepared.checked_primary_mark_count()?)
        .map_err(|_| Error::Render("Stem mark count exceeds storage".into()))?;
    crate::data::source::reserve_source(&mut items, total)?;
    crate::data::source::reserve_source(&mut segments, total)?;

    let base_radius = theme.marks.get_points().get_radii().get_scatter();

    if visible {
        for group in &prepared.groups {
            let group_rgb = match group.label.as_deref() {
                Some(label) => colors.color(label)?,
                None => default_rgb,
            };
            let base_line = stem_base_line_style(theme, group_rgb);
            let base_point = chart.point_style(theme, group_rgb, base_radius);

            for stem in &group.stems {
                crate::operation::check()?;
                let (base_data, tip_data) = match prepared.orientation {
                    Orientation::Vertical => {
                        ((stem.position, stem.baseline), (stem.position, stem.value))
                    }
                    Orientation::Horizontal => {
                        ((stem.baseline, stem.position), (stem.value, stem.position))
                    }
                };
                let pieces = append_segments(&mut segments, projection, base_data, tip_data)?;
                let head = if prepared.head == StemHead::None
                    || projection
                        .x_breaks()
                        .iter()
                        .any(|gap| gap.contains_open(tip_data.0))
                    || projection
                        .y_breaks()
                        .iter()
                        .any(|gap| gap.contains_open(tip_data.1))
                {
                    None
                } else {
                    let (x, y) = projection.try_project(tip_data.0, tip_data.1)?;
                    Some((
                        Point2D::new(x, y),
                        stem.point_alpha.point(base_point.clone()),
                    ))
                };
                if !pieces.is_empty() || head.is_some() {
                    items.push(DrawnStemItem {
                        row_slot: stem.row,
                        row_id: chart.source_row_map().and_then(|sr| sr.get(stem.row)),
                        group_key: crate::elements::ops::primary_row_group_key(chart, stem.row),
                        segments: pieces,
                        stem_style: line_style(stem.line_alpha.value, base_line.clone()),
                        head,
                    });
                }
            }
        }
    }

    let zero_line = if visible && chart.payload.zero_line {
        let value_side = usize::from(prepared.orientation == Orientation::Vertical);
        if axis_spec(chart, value_side).scale.forward(0.0).is_ok() {
            let (start, end) = match prepared.orientation {
                Orientation::Vertical => {
                    let (left, right) = projection.x_range();
                    ((left, 0.), (right, 0.))
                }
                Orientation::Horizontal => {
                    let (bottom, top) = projection.y_range();
                    ((0., bottom), (0., top))
                }
            };
            let seg = append_segments(&mut segments, projection, start, end)?;
            let style = theme
                .marks
                .get_strokes()
                .get_references()
                .get_beeswarm_reference()
                .backend_style();
            Some((seg, style))
        } else {
            None
        }
    } else {
        None
    };

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut full = crate::render::geometry::GeometrySnapshot::new();
    if let Some((seg, style)) = &zero_line {
        for piece in &segments[seg.clone()] {
            geometry.line(piece, style, Some(clip))?;
        }
    }
    for item in &items {
        for piece in &segments[item.segments.clone()] {
            geometry.line(piece, &item.stem_style, Some(clip))?;
            full.line(piece, &item.stem_style, None)?;
        }
        if let Some((point, style)) = &item.head {
            geometry.scatter(std::slice::from_ref(point), style, clip)?;
            full.scatter_with_clip(std::slice::from_ref(point), style, None)?;
        }
    }

    let domain_expansions = if let Some(ink) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.ranges,
            &layout.projection,
            ink,
            [
                reg.raw_windows()[0].is_none() && reg.axes.groups(0).is_none(),
                reg.raw_windows()[1].is_none() && reg.axes.groups(1).is_none(),
            ],
            context.fit_scope(),
        )?
    } else {
        [None, None]
    };

    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Stem(StemPayload {
                clip,
                zero_line,
                segments,
                items,
                domain_expansions,
            }),
            geometry,
        })?,
    ))
}
