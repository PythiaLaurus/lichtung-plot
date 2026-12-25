//! Native grouped summary-line plots reusing [`crate::stats::grouped`] reductions.

use std::collections::HashMap;
use std::sync::Arc;

use crate::alpha::{
    marks::{fill_style, line_style},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::builder::PlotDescription;
use crate::data::{
    group_key::StatisticalGroups,
    source::{collect_source, push_source, reserve_source, sort_source_by},
    AxisValues, CollectivePair, DataPayload, GroupKey, PlotData, RawKey, SourceMembers,
};
use crate::decorations::legend::source::{FillRole, GuideSourceKey, LineRole, PointRole};
use crate::elements::{
    drawn_store::ScatterPointMeta,
    primary_emit::{with_mark_tag, PrimaryMarkTag},
    ElementRef, ElementRole, MemberKey,
};
use crate::input::PlotInput;
use crate::layout::{interior::MeasuredCoordinateMarks, Layout, PanelPath, PixelRect};
use crate::orchestrator::registration::PreparedCategorySource;
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D, PointStyle};
use crate::spec::PlotMeasureContext;
use crate::stats::{
    grouped::{Group as SummaryGroupRunner, SummaryInput, SummarySpec},
    DisplayInterval, IntervalField, StatResult, SummaryField,
};
use crate::theme::{AccentColors, CategoryColors};
use crate::units::{Converter, Unit};
use crate::{Error, Result};

#[derive(Debug)]
pub(crate) struct PreparedSummaryLine {
    pub(crate) mark_ranges: [(f64, f64); 2],
    groups: Vec<SummaryGroup>,
    hue_levels: Vec<String>,
    has_bands: bool,
}

#[derive(Debug)]
struct SummaryGroup {
    key: Option<GroupKey>,
    identity: CollectivePair,
    result: StatResult,
    points: Vec<SummaryPoint>,
    level_tracks: Vec<LevelTrack>,
    group_members: Option<Arc<SourceMembers>>,
    line_alpha: Option<ResolvedAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
    point_alpha: Option<ResolvedAlpha>,
}

#[derive(Debug)]
struct SummaryPoint {
    center_index: usize,
    x: f64,
    y: f64,
    bounds: Option<(f64, f64)>,
    members: Option<Arc<SourceMembers>>,
}

#[derive(Debug)]
struct LevelTrack {
    level: f64,
    points: Vec<(f64, f64, f64)>,
    members: Option<Arc<SourceMembers>>,
}

#[derive(Debug)]
pub(crate) struct SummaryLinePayload {
    clip: PixelRect,
    marks: Vec<SummaryMark>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

#[derive(Debug)]
enum SummaryMark {
    Band {
        polygon: Vec<Point2D>,
        style: FillStyle,
        group_key: Option<GroupKey>,
        member_key: Option<MemberKey>,
        members: Option<Arc<SourceMembers>>,
    },
    Line {
        points: Vec<Point2D>,
        style: LineStyle,
        group_key: Option<GroupKey>,
        members: Option<Arc<SourceMembers>>,
    },
    Points {
        points: Vec<Point2D>,
        style: PointStyle,
        group_key: Option<GroupKey>,
        metas: Vec<(ScatterPointMeta, Option<Arc<SourceMembers>>)>,
    },
}

enum XProjection {
    Numeric { converter: Option<Converter> },
    Temporal(crate::coordinates::time::PreparedTemporalAxis),
    Categorical { map: HashMap<RawKey, usize> },
}

impl XProjection {
    fn project(&self, key: &RawKey) -> Result<f64> {
        match (self, key) {
            (Self::Numeric { converter }, RawKey::Float(v)) => {
                if let Some(conv) = converter {
                    conv.convert(*v)
                } else {
                    Ok(*v)
                }
            }
            (Self::Temporal(axis), RawKey::Date(d)) => {
                axis.to_display(i128::from(d.days_since_epoch()))
            }
            (Self::Temporal(axis), RawKey::Instant(t)) => axis.to_display(t.unix_ns()),
            (Self::Temporal(axis), RawKey::Duration(d)) => axis.to_display(d.nanoseconds()),
            (Self::Categorical { map }, other) => {
                let idx = map.get(other).copied().ok_or_else(|| {
                    Error::Data(
                        format!("summary_line: category {other:?} absent from x axis").into(),
                    )
                })?;
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "category indices are bounded by in-memory axis cardinality"
                )]
                Ok(idx as f64 + 0.5)
            }
            _ => Err(Error::Data(
                "summary_line: mismatched x key representation".into(),
            )),
        }
    }
}

fn y_converter(
    chart: &PlotDescription,
    spec: &SummarySpec,
    value: &crate::NumericValues,
) -> Result<(Option<Converter>, Option<Unit>)> {
    let natural = spec.unit(Some(value));
    let target = chart.payload.axes[1].effective_unit();
    match (natural, target) {
        (Some(from), Some(to)) if !from.same_representation(to) => {
            let conv = from.converter_in(to, chart.axis_equivalency(1))?;
            Ok((Some(conv), Some(to.clone())))
        }
        (Some(_), Some(to)) => Ok((None, Some(to.clone()))),
        (Some(from), None) => Ok((None, Some(from.clone()))),
        (None, Some(to)) => Err(Error::Data(
            format!(
                "summary_line: statistic has no source unit to convert to {}; declare the sample or output unit first",
                to.expression()
            )
            .into(),
        )),
        (None, None) => Ok((None, None)),
    }
}

fn build_x_projection(
    chart: &PlotDescription,
    data: &PlotData<'_, '_>,
    x: &AxisValues,
) -> Result<(XProjection, Option<PreparedCategorySource>, Option<Unit>)> {
    match x {
        AxisValues::Numeric(xv) => {
            let natural = xv.get_unit();
            let target = chart.payload.axes[0].effective_unit();
            let (converter, unit) = match (natural, target) {
                (Some(from), Some(to)) if !from.same_representation(to) => {
                    let conv = from.converter_in(to, chart.axis_equivalency(0))?;
                    (Some(conv), Some(to.clone()))
                }
                (Some(_), Some(to)) => (None, Some(to.clone())),
                (Some(from), None) => (None, Some(from.clone())),
                (None, Some(to)) => {
                    return Err(Error::Data(
                        format!(
                            "summary_line: x has no source unit to convert to {}; declare x_unit first",
                            to.expression()
                        )
                        .into(),
                    ));
                }
                (None, None) => (None, None),
            };
            Ok((XProjection::Numeric { converter }, None, unit))
        }
        AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
            let axis = data.resolved_temporal_axis(0)?.ok_or_else(|| {
                Error::Data("summary_line: missing prepared temporal x axis".into())
            })?;
            Ok((XProjection::Temporal(axis), None, None))
        }
        AxisValues::Category(_) | AxisValues::Keys(_) => {
            let categories = match x {
                AxisValues::Category(c) => c,
                AxisValues::Keys(keys) => &keys.to_categories()?,
                _ => unreachable!(),
            };
            let mut map = HashMap::new();
            let mut order = PreparedCategorySource {
                raw: Vec::new(),
                keys: Vec::new(),
                source_displays: Vec::new(),
                ticks: Vec::new(),
            };
            for row in 0..data.height() {
                crate::operation::check()?;
                let slot = data.row_index(row);
                let Some(key) = categories.key_at(slot) else {
                    continue;
                };
                if map.contains_key(&key) {
                    continue;
                }
                let label = crate::data::strict_category_at(
                    categories,
                    slot,
                    data.source_row(row),
                    "summary_line x",
                )?;
                map.try_reserve(1)
                    .map_err(|e| Error::Render(format!("summary_line x map: {e}").into()))?;
                map.insert(key.clone(), order.keys.len());
                push_source(
                    &mut order.raw,
                    crate::data::source::copy_source_string(label)?,
                )?;
                push_source(
                    &mut order.source_displays,
                    chart
                        .get_labels()
                        .source_explicit_display(label, &key)
                        .map(crate::data::source::copy_source_string)
                        .transpose()?,
                )?;
                push_source(&mut order.keys, key)?;
            }
            Ok((XProjection::Categorical { map }, Some(order), None))
        }
    }
}

type SummaryColumns<'a> = (
    SummaryInput<'a>,
    &'a AxisValues,
    &'a crate::NumericValues,
    Option<&'a crate::CategoryValues>,
    Option<&'a crate::CategoryValues>,
);

fn summary_input<'a>(
    chart: &'a PlotDescription,
    source_rows: Option<&'a crate::data::SourceRows>,
) -> Result<SummaryColumns<'a>> {
    let PlotInput::SummaryLine {
        x,
        value,
        weights,
        sampling_units,
    } = chart.payload.input.as_ref()
    else {
        return Err(Error::Data(
            "summary_line preparation requires a SummaryLine plot".into(),
        ));
    };
    let len = x.len();
    if len == 0 || value.len() != len {
        return Err(Error::Data(
            "summary_line: x and value must have equal non-zero lengths".into(),
        ));
    }
    if let Some(w) = weights {
        if w.len() != len {
            return Err(Error::Data(
                format!(
                    "summary_line: weights length {} does not match x length {len}",
                    w.len()
                )
                .into(),
            ));
        }
    }
    if let Some(u) = sampling_units {
        if u.len() != len {
            return Err(Error::Data(
                format!(
                    "summary_line: sampling_units length {} does not match x length {len}",
                    u.len()
                )
                .into(),
            ));
        }
    }
    let group = chart.legend_group_values();
    let hue = chart.legend_hue_values();
    if let Some(g) = group {
        if g.len() != len {
            return Err(Error::Data(
                format!(
                    "summary_line: group length {} does not match x length {len}",
                    g.len()
                )
                .into(),
            ));
        }
    }
    if let Some(h) = hue {
        if h.len() != len {
            return Err(Error::Data(
                format!(
                    "summary_line: hue length {} does not match x length {len}",
                    h.len()
                )
                .into(),
            ));
        }
    }
    let input = SummaryInput {
        x: Some(x),
        y: Some(value),
        group,
        hue,
        weights: weights.as_ref(),
        sampling_units: sampling_units.as_ref(),
        source_rows,
    };
    Ok((input, x, value, group, hue))
}

struct PartitionedGroup {
    key: Option<GroupKey>,
    identity: CollectivePair,
    slots: Vec<usize>,
}

fn partition_panel_groups(
    data: PlotData<'_, '_>,
    group: Option<&crate::CategoryValues>,
    hue: Option<&crate::CategoryValues>,
    source_rows: Option<&crate::data::SourceRows>,
) -> Result<(Vec<PartitionedGroup>, Vec<String>)> {
    let columns = StatisticalGroups::new(group, hue);
    let mut mask_vec = Vec::new();
    if let Some(len) = group.or(hue).map(crate::CategoryValues::len) {
        reserve_source(&mut mask_vec, len)?;
        mask_vec.resize(len, false);
        for r in 0..data.height() {
            mask_vec[data.row_index(r)] = true;
        }
        columns.validate_alias(Some(&mask_vec), source_rows)?;
    }

    let mut indices: HashMap<Option<GroupKey>, usize> = HashMap::new();
    let mut groups: Vec<PartitionedGroup> = Vec::new();
    let mut hue_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut hue_levels: Vec<String> = Vec::new();

    for r in 0..data.height() {
        if r.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        let slot = data.row_index(r);
        for (role, column) in [("group", group), ("hue", hue)] {
            if column.is_some_and(|v| v.is_valid(slot) != Some(true)) {
                let row = source_rows.and_then(|ids| ids.get(slot)).unwrap_or(slot);
                return Err(Error::Data(
                    format!("summary_line: missing {role} at source row {row}").into(),
                ));
            }
        }
        let key = columns.key_at(slot);
        let idx = if let Some(&idx) = indices.get(&key) {
            idx
        } else {
            indices
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("summary_line groups: {e}").into()))?;
            let idx = groups.len();
            let g_label = group
                .and_then(|g| g.get(slot).flatten())
                .map(crate::data::source::copy_source_string)
                .transpose()?;
            let h_label = hue
                .and_then(|h| h.get(slot).flatten())
                .map(crate::data::source::copy_source_string)
                .transpose()?;
            if let Some(h) = &h_label {
                if !hue_seen.contains(h) {
                    hue_seen
                        .try_reserve(1)
                        .map_err(|e| Error::Render(format!("summary_line hues: {e}").into()))?;
                    hue_seen.insert(h.clone());
                    push_source(&mut hue_levels, h.clone())?;
                }
            }
            indices.insert(key.clone(), idx);
            push_source(
                &mut groups,
                PartitionedGroup {
                    key,
                    identity: CollectivePair {
                        group: g_label,
                        hue: h_label,
                    },
                    slots: Vec::new(),
                },
            )?;
            idx
        };
        push_source(&mut groups[idx].slots, slot)?;
    }

    Ok((groups, hue_levels))
}

fn convert_y(value: f64, converter: Option<&Converter>) -> Result<f64> {
    let out = match converter {
        Some(conv) => conv.convert(value)?,
        None => value,
    };
    if !out.is_finite() {
        return Err(Error::Data(
            "summary_line: converted display value is not finite".into(),
        ));
    }
    Ok(out)
}

fn concat_members(items: &[Option<SourceMembers>]) -> Result<Option<Arc<SourceMembers>>> {
    let combined = SourceMembers::concatenate(items)?;
    Ok(combined.map(Arc::new))
}

type PreparedSummaryOutput = (
    PreparedSummaryLine,
    [(f64, f64); 2],
    Option<PreparedCategorySource>,
    Vec<crate::data::category::CategoryKey>,
);

struct LevelAccumulator {
    level: f64,
    points: Vec<(f64, f64, f64)>,
    members: Vec<Option<SourceMembers>>,
}

impl PreparedSummaryLine {
    #[expect(
        clippy::too_many_lines,
        reason = "prepares grouped Stat::summary results and extracts display series and level tracks in one pass"
    )]
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        collectives: Option<&[CollectivePair]>,
        owner: &ElementRef,
    ) -> Result<PreparedSummaryOutput> {
        data.validate_row_source()?;
        let source_rows = chart.configured_source_rows()?;
        let (input, x, value, group, hue) = summary_input(chart, source_rows)?;
        let spec = chart.summary_line_spec();
        spec.validate_input(&input)?;
        let (y_conv, _) = y_converter(chart, spec, value)?;
        let (x_proj, out_conditions, _) = build_x_projection(chart, &data, x)?;

        let (mut partitioned, hue_levels) = partition_panel_groups(data, group, hue, source_rows)?;
        if let Some(order) = collectives {
            let mut rank: HashMap<&CollectivePair, usize> = HashMap::new();
            rank.try_reserve(order.len())
                .map_err(|e| Error::Render(format!("summary_line order: {e}").into()))?;
            for (i, id) in order.iter().enumerate() {
                rank.insert(id, i);
            }
            sort_source_by(&mut partitioned, |a, b| {
                let ra = rank.get(&a.identity).copied().unwrap_or(usize::MAX);
                let rb = rank.get(&b.identity).copied().unwrap_or(usize::MAX);
                ra.cmp(&rb)
            })?;
        }
        chart.validate_categorical_colors(hue_levels.iter().map(String::as_str))?;

        let hues = collect_source(hue_levels.iter().map(|label| {
            let source = chart.legend_hue_values().expect("prepared hue source");
            Ok(crate::data::category::CategoryKey::from_raw(
                source.raw_field(),
                source.raw_category(label)?,
            ))
        }))?;

        let inputs = chart.primary_layer_data(&owner.declaration());
        let facet = data.numeric_facet().zip(chart.facet_spec());
        let mut groups = Vec::new();
        reserve_source(&mut groups, partitioned.len())?;
        let mut ranges = [(f64::INFINITY, f64::NEG_INFINITY); 2];

        for pg in partitioned {
            crate::operation::checkpoint()?;
            let runner = SummaryGroupRunner {
                input,
                owner,
                inputs: &inputs,
                slots: &pg.slots,
                key: pg.key.as_ref(),
                facet,
            };
            let result = runner.compute(spec)?;
            let center_domain = result
                .domains()
                .first()
                .ok_or_else(|| Error::Render("summary_line: missing center domain".into()))?;
            let center_ref = center_domain.reference().clone();
            let raw_keys = center_domain
                .keys()
                .ok_or_else(|| Error::Render("summary_line: missing center keys".into()))?;
            let DataPayload::Numeric(estimate_col) = result.values(SummaryField::Estimate)? else {
                return Err(Error::Render(
                    "summary_line: estimate must be numeric".into(),
                ));
            };
            let lower_col = if spec.single_interval() {
                match result.values(SummaryField::Lower)? {
                    DataPayload::Numeric(v) => Some(v),
                    _ => return Err(Error::Render("summary_line: lower must be numeric".into())),
                }
            } else {
                None
            };
            let upper_col = if spec.single_interval() {
                match result.values(SummaryField::Upper)? {
                    DataPayload::Numeric(v) => Some(v),
                    _ => return Err(Error::Render("summary_line: upper must be numeric".into())),
                }
            } else {
                None
            };

            let mut points = Vec::new();
            reserve_source(&mut points, estimate_col.len())?;
            let mut all_members = Vec::new();
            for row in 0..estimate_col.len() {
                let Some(est_raw) = estimate_col.get(row).flatten() else {
                    continue;
                };
                let raw_x =
                    raw_keys.get(row).flatten().cloned().ok_or_else(|| {
                        Error::Render("summary_line: misaligned center x key".into())
                    })?;
                let x_disp = x_proj.project(&raw_x)?;
                let y_disp = convert_y(est_raw, y_conv.as_ref())?;
                let bounds = match (lower_col, upper_col) {
                    (Some(lo), Some(hi)) => match (lo.get(row).flatten(), hi.get(row).flatten()) {
                        (Some(l), Some(u)) => {
                            let ld = convert_y(l, y_conv.as_ref())?;
                            let ud = convert_y(u, y_conv.as_ref())?;
                            Some((ld, ud))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let cell_members = result.members_in(&center_ref, row)?;
                all_members.push(cell_members.clone());
                ranges[0] = (ranges[0].0.min(x_disp), ranges[0].1.max(x_disp));
                ranges[1] = (ranges[1].0.min(y_disp), ranges[1].1.max(y_disp));
                if let Some((ld, ud)) = bounds {
                    ranges[1] = (ranges[1].0.min(ld.min(ud)), ranges[1].1.max(ld.max(ud)));
                }
                points.push(SummaryPoint {
                    center_index: row,
                    x: x_disp,
                    y: y_disp,
                    bounds,
                    members: cell_members.map(Arc::new),
                });
            }

            if out_conditions.is_some() {
                sort_source_by(&mut points, |a, b| a.x.total_cmp(&b.x))?;
            }
            let mut level_tracks = Vec::new();
            if let DisplayInterval::Levels(levels_spec) = &spec.interval {
                let interval_domain = result
                    .domains()
                    .get(1)
                    .ok_or_else(|| Error::Render("summary_line: missing interval domain".into()))?;
                let interval_ref = interval_domain.reference().clone();
                let int_keys = interval_domain
                    .keys()
                    .ok_or_else(|| Error::Render("summary_line: missing interval keys".into()))?;
                let DataPayload::Numeric(level_col) = result.values(IntervalField::Level)? else {
                    return Err(Error::Render("summary_line: level must be numeric".into()));
                };
                let DataPayload::Numeric(lo_col) = result.values(IntervalField::Lower)? else {
                    return Err(Error::Render(
                        "summary_line: interval lower must be numeric".into(),
                    ));
                };
                let DataPayload::Numeric(hi_col) = result.values(IntervalField::Upper)? else {
                    return Err(Error::Render(
                        "summary_line: interval upper must be numeric".into(),
                    ));
                };

                let mut by_level: HashMap<u64, LevelAccumulator> = HashMap::new();
                for &lv in levels_spec.levels() {
                    by_level.try_reserve(1).map_err(|e| {
                        Error::Render(format!("summary_line level map: {e}").into())
                    })?;
                    by_level.insert(
                        lv.to_bits(),
                        LevelAccumulator {
                            level: lv,
                            points: Vec::new(),
                            members: Vec::new(),
                        },
                    );
                }
                for row in 0..level_col.len() {
                    let (Some(lv), Some(lo), Some(hi)) = (
                        level_col.get(row).flatten(),
                        lo_col.get(row).flatten(),
                        hi_col.get(row).flatten(),
                    ) else {
                        continue;
                    };
                    let RawKey::Tuple(parts) = int_keys.get(row).flatten().ok_or_else(|| {
                        Error::Render("summary_line: missing interval tuple key".into())
                    })?
                    else {
                        return Err(Error::Render(
                            "summary_line: interval key must be (x, level)".into(),
                        ));
                    };
                    let x_disp = x_proj.project(&parts[0])?;
                    let lo_disp = convert_y(lo, y_conv.as_ref())?;
                    let hi_disp = convert_y(hi, y_conv.as_ref())?;
                    ranges[0] = (ranges[0].0.min(x_disp), ranges[0].1.max(x_disp));
                    ranges[1] = (
                        ranges[1].0.min(lo_disp.min(hi_disp)),
                        ranges[1].1.max(lo_disp.max(hi_disp)),
                    );
                    let m = result.members_in(&interval_ref, row)?;
                    if let Some(entry) = by_level.get_mut(&lv.to_bits()) {
                        push_source(&mut entry.points, (x_disp, lo_disp, hi_disp))?;
                        entry.members.push(m);
                    }
                }
                for (_, mut acc) in by_level {
                    if out_conditions.is_some() {
                        sort_source_by(&mut acc.points, |a, b| a.0.total_cmp(&b.0))?;
                    }
                    level_tracks.push(LevelTrack {
                        level: acc.level,
                        points: acc.points,
                        members: concat_members(&acc.members)?,
                    });
                }
                // Wider level first (drawn underneath), narrower level on top.
                sort_source_by(&mut level_tracks, |a, b| b.level.total_cmp(&a.level))?;
            }

            groups.push(SummaryGroup {
                key: pg.key,
                identity: pg.identity,
                result,
                points,
                level_tracks,
                group_members: concat_members(&all_members)?,
                line_alpha: None,
                fill_alpha: None,
                point_alpha: None,
            });
        }

        if !ranges[0].0.is_finite() || !ranges[1].0.is_finite() {
            return Err(Error::Data(
                "summary_line: no retained observations after filtering".into(),
            ));
        }

        let mark_ranges = ranges;
        if let Some(categories) = &out_conditions {
            #[expect(
                clippy::cast_precision_loss,
                reason = "slot counts are bounded by in-memory cardinality"
            )]
            let upper = categories.keys.len() as f64;
            ranges[0] = (0., upper);
        } else {
            ranges[0] = data.primary_input(0).physical_range(ranges[0], "x-axis")?;
        }
        ranges[1] = data.primary_input(1).physical_range(ranges[1], "y-axis")?;
        let has_bands = !matches!(spec.interval, DisplayInterval::None);

        let mut prepared = Self {
            mark_ranges,
            groups,
            hue_levels,
            has_bands,
        };
        prepared.resolve_alphas(chart, data)?;
        Ok((prepared, ranges, out_conditions, hues))
    }

    fn resolve_alphas(&mut self, chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<()> {
        let facet = data.facet_selector()?;
        let line_alpha = chart.prepare_collective_alpha(
            AlphaTarget::Line,
            AlphaUnitKind::Series,
            true,
            facet,
        )?;
        let fill_alpha = self
            .has_bands
            .then(|| {
                chart.prepare_collective_alpha(
                    AlphaTarget::Fill,
                    AlphaUnitKind::Series,
                    true,
                    facet,
                )
            })
            .transpose()?;
        let point_alpha = chart.prepare_collective_alpha(
            AlphaTarget::Point,
            AlphaUnitKind::Series,
            true,
            facet,
        )?;
        for group in &mut self.groups {
            group.line_alpha = line_alpha.collective(chart, &group.identity)?;
            if let Some(fa) = &fill_alpha {
                group.fill_alpha = fa.collective(chart, &group.identity)?;
            }
            group.point_alpha = point_alpha.collective(chart, &group.identity)?;
        }
        Ok(())
    }

    pub(crate) fn hue_levels(&self) -> impl Iterator<Item = &str> + Clone {
        self.hue_levels.iter().map(String::as_str)
    }

    pub(crate) fn scientific_results(&self) -> Vec<(Option<GroupKey>, StatResult)> {
        self.groups
            .iter()
            .map(|g| (g.key.clone(), g.result.clone()))
            .collect()
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<(Arc<CategoryColors>, AccentColors)> {
        let map = binding.resolve(self.hue_levels(), theme, resources)?;
        let uncolored = self
            .groups
            .iter()
            .filter(|g| g.identity.hue.is_none())
            .count()
            .max(1);
        let accent = AccentColors::resolve(theme.marks.get_accents(), uncolored)?;
        Ok((map, accent))
    }

    fn group_color(
        chart: &PlotDescription,
        group: &SummaryGroup,
        index: usize,
        map: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<(u8, u8, u8)> {
        if let Some(hue) = group.identity.hue.as_deref() {
            return map.color(hue);
        }
        if chart.group_col().is_some() {
            return accent.color(index);
        }
        accent.color(0)
    }

    pub(crate) fn guide_entries(
        &self,
        chart: &PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>> {
        let (map, accent) = self.resolved_colors(binding, theme, operation)?;
        let use_auxiliary_pattern = map.uses_auxiliary_cue()
            && crate::orchestrator::registration::line_auxiliary_pattern_allowed(chart, theme);
        let mut entries = Vec::new();
        for (index, group) in self.groups.iter().enumerate() {
            if group.identity.hue.is_none() {
                continue;
            }
            let color = Self::group_color(chart, group, index, &map, &accent)?;
            let mut line_style = theme
                .marks
                .get_data_lines()
                .get_series_line()
                .backend_style(color);
            if use_auxiliary_pattern {
                if let Some(hue) = group.identity.hue.as_deref() {
                    if let Some(slot) = map.index_of_token(hue) {
                        line_style.pattern = CategoryColors::auxiliary_line_pattern(slot)?;
                    }
                }
            }
            reserve_source(&mut entries, 1)?;
            let identity = chart.collective_legend_identity(&group.identity)?;
            let mut key = GuideSourceKey::collective(identity, chart, false)?
                .with_line(line_style, LineRole::SeriesLine);
            if use_auxiliary_pattern {
                key = key.with_hue_auxiliary_line_pattern()?;
            }
            if chart.markers_visible() {
                key = key.with_point(
                    chart.legend_point_style(
                        theme,
                        color,
                        theme.marks.get_points().get_radii().get_path(),
                    ),
                    PointRole::Primary,
                );
            }
            if self.has_bands {
                key = key.with_fill(
                    theme.marks.get_fills().get_bands().get_line_band(),
                    color,
                    FillRole::LineBand,
                );
            }
            entries.push(key);
        }
        Ok(entries)
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let line = theme.marks.get_data_lines().get_series_line();
        let band = theme.marks.get_fills().get_bands().get_line_band();
        for group in &self.groups {
            let unit = AlphaUnit::series(chart, Some(&group.identity))?;
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Series,
                unit.clone(),
                group.line_alpha,
                line.backend_style((0, 0, 0)),
                false,
            )?;
            if self.has_bands {
                guide.fill(
                    AlphaGlyphRole::Fill,
                    AlphaUnitKind::Series,
                    unit,
                    group.fill_alpha,
                    band.backend_style((0, 0, 0)),
                    band.get_outline()
                        .is_some_and(|outline| outline.mapped_width().is_some()),
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn mark_ranges(&self) -> [(f64, f64); 2] {
        self.mark_ranges
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.groups.len() as u128
    }
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::SummaryLine(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| {
            Error::Render("SummaryLine intrinsic requires root-prepared marks".into())
        })?;
    if prepared.groups.is_empty() {
        return Err(Error::Render("SummaryLine has no retained groups".into()));
    }
    let line = theme
        .marks
        .get_data_lines()
        .get_series_line()
        .backend_style((0, 0, 0));
    let width = crate::render::geometry::line_ink_width(&line)?;
    let min = (width * 6.0).max(48.0);
    Ok((min, min))
}

pub(crate) fn measure_marks(
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> std::result::Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let prepared = match context.family()? {
        crate::orchestrator::registration::FamilyRef::SummaryLine(marks) => Some(marks),
        _ => None,
    }
    .ok_or_else(|| {
        Error::Render("SummaryLine measurement requires root-prepared semantics".into())
    })?;
    request.text.prepared_font_environment()?;
    let mut result = project(prepared, layout, context, request)?;
    let raw_windows = context.registered.raw_windows();
    let automatic = [raw_windows[0].is_none(), raw_windows[1].is_none()];
    let mut requests = [None; 2];
    let crate::layout::interior::MarkPayload::SummaryLine(payload) = &result.marks.payload else {
        unreachable!("SummaryLine selected its own mark payload")
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    for mark in &payload.marks {
        match mark {
            SummaryMark::Band { polygon, style, .. } => {
                geometry.polygon(polygon, style, None)?;
            }
            SummaryMark::Line { points, style, .. } => {
                geometry.line(points, style, None)?;
            }
            SummaryMark::Points { points, style, .. } => {
                geometry.scatter(points, style, payload.clip)?;
            }
        }
    }
    if let Some(bounds) = geometry
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let additional = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.mark_ranges(),
            &layout.projection,
            bounds,
            automatic,
            context.fit_scope(),
        )?;
        requests = crate::layout::interior::merge_mark_domain_expansions(requests, additional);
    }
    let marks =
        Arc::get_mut(&mut result.marks).expect("newly selected SummaryLine marks have one owner");
    let crate::layout::interior::MarkPayload::SummaryLine(payload) = &mut marks.payload else {
        unreachable!("SummaryLine selected its own mark payload")
    };
    payload.domain_expansions = requests;
    Ok(result)
}

// Cut the reported band at open strips before projecting any vertices.
pub(crate) fn visible_faces(
    points: Vec<[f64; 2]>,
    projection: &crate::layout::Projection,
) -> Result<Vec<Vec<[f64; 2]>>> {
    use crate::coordinates::scale::clip_polygon_axis as clip;
    let mut pieces = vec![points];
    for (axis, breaks) in [projection.x_breaks(), projection.y_breaks()]
        .into_iter()
        .enumerate()
    {
        if breaks.is_empty() {
            continue;
        }
        let mut next = Vec::new();
        for face in pieces {
            let range = face
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[axis]), hi.max(p[axis]))
                });
            for (lo, hi) in crate::coordinates::FloatingAxis::sample_varying_segments(range, breaks)
            {
                crate::operation::check()?;
                let piece = clip(&clip(&face, axis, lo, true), axis, hi, false);
                if piece.len() >= 3 {
                    push_source(&mut next, piece)?;
                }
            }
        }
        pieces = next;
    }
    Ok(pieces)
}

fn visible_lines(
    points: &[[f64; 2]],
    projection: &crate::layout::Projection,
) -> Result<Vec<Vec<[f64; 2]>>> {
    let xb = projection.x_breaks();
    let yb = projection.y_breaks();
    if points.len() < 2 {
        return Ok(Vec::new());
    }
    if xb.is_empty() && yb.is_empty() {
        return Ok(vec![points.to_vec()]);
    }
    let mut lines = Vec::new();
    let mut current = Vec::new();
    for ab in points.windows(2) {
        crate::operation::check()?;
        for part in
            crate::coordinates::scale::split_segment_by_breaks(ab[0].into(), ab[1].into(), xb, yb)?
        {
            if !part.from_start && !current.is_empty() {
                push_source(&mut lines, std::mem::take(&mut current))?;
            }
            if current.is_empty() {
                push_source(&mut current, part.points[0].into())?;
            }
            push_source(&mut current, part.points[1].into())?;
            if !part.to_end {
                push_source(&mut lines, std::mem::take(&mut current))?;
            }
        }
    }
    if !current.is_empty() {
        push_source(&mut lines, current)?;
    }
    Ok(lines)
}

#[expect(
    clippy::too_many_lines,
    reason = "projects bands, center lines, and optional markers in deterministic z-order"
)]
fn project(
    prepared: &PreparedSummaryLine,
    layout: &Layout,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks> {
    let chart = context.registered.source;
    let theme = request;
    let clip = layout.projection.panel_box();
    let binding = context
        .registered
        .categorical
        .as_ref()
        .expect("prepared color binding");
    let (map, accent) =
        prepared.resolved_colors(binding, theme, context.data()?.source_resources())?;
    let use_auxiliary_pattern = map.uses_auxiliary_cue()
        && crate::orchestrator::registration::line_auxiliary_pattern_allowed(chart, theme);

    let projection = &layout.projection;
    let ordered = |x, y| chart.payload.axis_order.pair([x, y]);
    let project_pt = |[x, y]: [f64; 2]| -> Result<Point2D> {
        let (sx, sy) = projection.try_project(x, y)?;
        Ok(Point2D::new(sx, sy))
    };
    let mut marks = Vec::new();
    if chart.primary_present_spec() && chart.primary_visible_spec() {
        for (index, group) in prepared.groups.iter().enumerate() {
            let color = PreparedSummaryLine::group_color(chart, group, index, &map, &accent)?;
            let base_fill = fill_style(
                group.fill_alpha,
                theme
                    .marks
                    .get_fills()
                    .get_bands()
                    .get_line_band()
                    .backend_style(color),
            );

            // 1. Interval bands underneath the center line.
            if !group.level_tracks.is_empty() {
                // Tracks are already sorted widest level first (underneath).
                for track in &group.level_tracks {
                    if track.points.len() < 2 {
                        continue;
                    }
                    let mut polygon = Vec::new();
                    reserve_source(&mut polygon, track.points.len() * 2)?;
                    for &(x, _lo, hi) in &track.points {
                        polygon.push(ordered(x, hi));
                    }
                    for &(x, lo, _hi) in track.points.iter().rev() {
                        polygon.push(ordered(x, lo));
                    }
                    let mut mk = MemberKey::level(RawKey::Float(track.level))?;
                    if let Some(gk) = &group.key {
                        mk = mk.group(gk.clone());
                    }
                    for piece in visible_faces(polygon, projection)? {
                        push_source(
                            &mut marks,
                            SummaryMark::Band {
                                polygon: collect_source(piece.into_iter().map(project_pt))?,
                                style: base_fill.clone(),
                                group_key: group.key.clone(),
                                member_key: Some(mk.clone()),
                                members: track.members.clone(),
                            },
                        )?;
                    }
                }
            } else if prepared.has_bands {
                // Single-level interval: split into contiguous runs where bounds are present.
                let mut run_start = 0;
                while run_start < group.points.len() {
                    if group.points[run_start].bounds.is_none() {
                        run_start += 1;
                        continue;
                    }
                    let mut run_end = run_start + 1;
                    while run_end < group.points.len() && group.points[run_end].bounds.is_some() {
                        run_end += 1;
                    }
                    let run = &group.points[run_start..run_end];
                    if run.len() >= 2 {
                        let mut polygon = Vec::new();
                        reserve_source(&mut polygon, run.len() * 2)?;
                        for pt in run {
                            let (_, hi) = pt.bounds.expect("valid run");
                            polygon.push(ordered(pt.x, hi));
                        }
                        for pt in run.iter().rev() {
                            let (lo, _) = pt.bounds.expect("valid run");
                            polygon.push(ordered(pt.x, lo));
                        }
                        let run_list: Vec<Option<SourceMembers>> =
                            run.iter().map(|p| p.members.as_deref().cloned()).collect();
                        let run_members = SourceMembers::concatenate(&run_list)?.map(Arc::new);
                        for piece in visible_faces(polygon, projection)? {
                            push_source(
                                &mut marks,
                                SummaryMark::Band {
                                    polygon: collect_source(piece.into_iter().map(project_pt))?,
                                    style: base_fill.clone(),
                                    group_key: group.key.clone(),
                                    member_key: None,
                                    members: run_members.clone(),
                                },
                            )?;
                        }
                    }
                    run_start = run_end;
                }
            }

            // 2. Center summary line.
            let data_pts = collect_source(group.points.iter().map(|p| Ok(ordered(p.x, p.y))))?;
            let mut line = theme
                .marks
                .get_data_lines()
                .get_series_line()
                .backend_style(color);
            if use_auxiliary_pattern {
                if let Some(hue) = group.identity.hue.as_deref() {
                    if let Some(slot) = map.index_of_token(hue) {
                        line.pattern = CategoryColors::auxiliary_line_pattern(slot)?;
                    }
                }
            }
            let line = line_style(group.line_alpha, line);
            for path in visible_lines(&data_pts, projection)? {
                push_source(
                    &mut marks,
                    SummaryMark::Line {
                        points: collect_source(path.into_iter().map(project_pt))?,
                        style: line.clone(),
                        group_key: group.key.clone(),
                        members: group.group_members.clone(),
                    },
                )?;
            }

            // 3. Optional markers (or single-point fallback when a group has 1 summary cell).
            if chart.markers_visible() || group.points.len() == 1 {
                let mut pt_style = chart.point_style(
                    theme,
                    color,
                    theme.marks.get_points().get_radii().get_path(),
                );
                if let Some(alpha) = group.point_alpha {
                    pt_style.color = pt_style.color.with_alpha(alpha.alpha);
                }
                let mut metas = Vec::new();
                let mut line_pts = Vec::new();
                for (pt, [dx, dy]) in group.points.iter().zip(data_pts) {
                    if projection.x_breaks().iter().any(|b| b.contains_open(dx))
                        || projection.y_breaks().iter().any(|b| b.contains_open(dy))
                    {
                        continue;
                    }
                    push_source(&mut line_pts, project_pt([dx, dy])?)?;
                    // The member identifies the center in the frozen result, never a sample row.
                    let mut member = MemberKey::index([pt.center_index])?;
                    if let Some(key) = &group.key {
                        member = member.group(key.clone());
                    }
                    let meta = ScatterPointMeta::default()
                        .with_member(Some(member))
                        .with_group(group.key.clone())
                        .with_data_pos(Some((dx, dy)));
                    push_source(&mut metas, (meta, pt.members.clone()))?;
                }
                marks.push(SummaryMark::Points {
                    points: line_pts,
                    style: pt_style,
                    group_key: group.key.clone(),
                    metas,
                });
            }
        }
    }
    let payload = SummaryLinePayload {
        clip,
        marks,
        domain_expansions: [None; 2],
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip_box = Some(crate::render::backend::validate_clip_region(payload.clip)?.panel());
    for mark in &payload.marks {
        match mark {
            SummaryMark::Band { polygon, style, .. } => {
                geometry.polygon(polygon, style, clip_box)?;
            }
            SummaryMark::Line { points, style, .. } => {
                geometry.line(points, style, clip_box)?;
            }
            SummaryMark::Points { points, style, .. } => {
                geometry.scatter(points, style, payload.clip)?;
            }
        }
    }
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::SummaryLine(payload),
            geometry,
        })?,
    ))
}

impl SummaryLinePayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |backend| {
            for mark in &self.marks {
                match mark {
                    SummaryMark::Band {
                        polygon,
                        style,
                        group_key,
                        member_key,
                        members,
                    } => {
                        let mut tag =
                            PrimaryMarkTag::role(ElementRole::Band).with_group(group_key.clone());
                        if let Some(m) = members {
                            tag = tag.with_source_members(Arc::clone(m));
                        }
                        if let Some(mk) = member_key {
                            tag = tag.with_member(mk.clone());
                        }
                        with_mark_tag(backend, &tag, |b| b.draw_polygon(polygon, style))?;
                    }
                    SummaryMark::Line {
                        points,
                        style,
                        group_key,
                        members,
                    } => {
                        let mut tag =
                            PrimaryMarkTag::role(ElementRole::Line).with_group(group_key.clone());
                        if let Some(m) = members {
                            tag = tag.with_source_members(Arc::clone(m));
                        }
                        with_mark_tag(backend, &tag, |b| b.draw_line(points, style))?;
                    }
                    SummaryMark::Points {
                        points,
                        style,
                        group_key,
                        metas,
                    } => {
                        for (point, (meta, members)) in points.iter().zip(metas) {
                            let mut tag = PrimaryMarkTag::role(ElementRole::Point)
                                .with_group(group_key.clone());
                            if let Some(m) = members {
                                tag = tag.with_source_members(Arc::clone(m));
                            }
                            with_mark_tag(backend, &tag, |b| {
                                b.draw_scatter_tagged(
                                    std::slice::from_ref(point),
                                    style,
                                    std::slice::from_ref(meta),
                                )
                            })?;
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

fn compute_single_result(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    layer: &ElementRef,
    group_selection: Option<&GroupKey>,
) -> Result<StatResult> {
    data.validate_row_source()?;
    let source_rows = chart.configured_source_rows()?;
    let (input, _x, _value, group, hue) = summary_input(chart, source_rows)?;
    let spec = chart.summary_line_spec();
    spec.validate_input(&input)?;
    let (partitioned, _) = partition_panel_groups(data, group, hue, source_rows)?;
    let selected = if let Some(target) = group_selection {
        partitioned
            .into_iter()
            .find(|pg| pg.key.as_ref() == Some(target))
            .ok_or_else(|| {
                crate::elements::ops::unknown_key_error(format!(
                    "summary_line: unknown group key {target:?}"
                ))
            })?
    } else {
        if partitioned.is_empty() {
            return Err(Error::Data("summary_line: no retained observations".into()));
        }
        if partitioned.len() > 1 {
            let candidates: Vec<_> = partitioned
                .iter()
                .filter_map(|pg| pg.key.as_ref())
                .map(|k| format!("{k:?}"))
                .collect();
            return Err(Error::Data(
                format!(
                    "summary_line: multiple groups ({}); select one with stat_result_group",
                    candidates.join(", ")
                )
                .into(),
            ));
        }
        partitioned.into_iter().next().expect("single group")
    };
    let inputs = chart.primary_layer_data(&layer.declaration());
    let facet = data.numeric_facet().zip(chart.facet_spec());
    let runner = SummaryGroupRunner {
        input,
        owner: layer,
        inputs: &inputs,
        slots: &selected.slots,
        key: selected.key.as_ref(),
        facet,
    };
    runner.compute(spec)
}

impl crate::Plot<crate::kind::SummaryLine> {
    /// Compute the single unambiguous summary result without layout or rendering.
    pub fn stat_result(&self) -> Result<StatResult> {
        self.stat_result_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Compute the summary result with explicit resource and cancellation options.
    pub fn stat_result_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<StatResult> {
        self.stat_result_in_with_operation(&PanelPath::root(), options)
    }

    /// Compute the summary result for the selected panel without rendering.
    pub fn stat_result_in(&self, panel: &PanelPath) -> Result<StatResult> {
        self.stat_result_in_with_operation(panel, &crate::operation::OperationOptions::default())
    }

    /// Compute the selected panel's summary result with explicit operation options.
    pub fn stat_result_in_with_operation(
        &self,
        panel: &PanelPath,
        options: &crate::operation::OperationOptions,
    ) -> Result<StatResult> {
        crate::orchestrator::science::with_scope(
            self.description(),
            panel,
            options,
            |source, data, layer| compute_single_result(source, data, layer, None),
        )
    }

    /// Compute the summary result for one actual group in the selected panel.
    pub fn stat_result_group(&self, panel: &PanelPath, group: &GroupKey) -> Result<StatResult> {
        self.stat_result_group_with_operation(
            panel,
            group,
            &crate::operation::OperationOptions::default(),
        )
    }

    /// Compute one group's summary result with explicit operation options.
    pub fn stat_result_group_with_operation(
        &self,
        panel: &PanelPath,
        group: &GroupKey,
        options: &crate::operation::OperationOptions,
    ) -> Result<StatResult> {
        crate::orchestrator::science::with_scope(
            self.description(),
            panel,
            options,
            |source, data, layer| compute_single_result(source, data, layer, Some(group)),
        )
    }
}
