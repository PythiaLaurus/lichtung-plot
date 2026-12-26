//! Prepare response paths for the ordinary line and marginal tick projections.
use super::{
    axis_converter, point_ranges, AlphaTarget, AlphaUnitKind, GroupKey, LineGroup, LinePoint,
    LinePreparation, ObservationAlpha, PlotData, PlotDescription, PreparedLine,
};
use crate::{
    data::{source::collect_source, AxisValues, DataRole, DataValue, RawKey, SourceMembers},
    plots::DependenceResult,
    Error, Result,
};

struct FeaturePositions {
    x: Vec<(f64, Option<i128>)>,
    rug: Vec<f64>,
    divisor: Option<u128>,
}

fn feature_positions(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    result: &DependenceResult,
) -> Result<FeaturePositions> {
    let grid = result.grid();
    let temporal = chart.prepared_temporal_axis(0)?;
    let time = data.temporal_axis(0).or(temporal.as_ref());
    let positions = |axis: &AxisValues| {
        let unit = axis.get_numeric().and_then(crate::NumericValues::get_unit);
        let target = chart.payload.axes[0]
            .effective_unit()
            .or_else(|| chart.input_unit(0));
        if unit.is_some() && target.is_none() {
            return Err(Error::Data(
                "rug_values unit requires a measured grid".into(),
            ));
        }
        let converter = unit
            .or_else(|| chart.input_unit(0))
            .zip(target)
            .map(|(a, b)| a.converter_in(b, chart.axis_equivalency(0)))
            .transpose()?;
        collect_source((0..axis.len()).map(|i| {
            let exact = match axis.position_key(i).expect("validated coordinate") {
                RawKey::Float(x) => {
                    return Ok((converter.as_ref().map_or(Ok(x), |c| c.convert(x))?, None))
                }
                RawKey::Date(d) => i128::from(d.days_since_epoch()),
                RawKey::Instant(t) => t.unix_ns(),
                RawKey::Duration(t) => t.nanoseconds(),
                _ => unreachable!(),
            };
            let temporal_axis =
                time.ok_or_else(|| Error::Data("missing temporal feature axis".into()))?;
            Ok((temporal_axis.to_display(exact)?, Some(exact)))
        }))
    };
    let x = positions(grid)?;
    if x.windows(2)
        .any(|w| w[0].0.to_bits() == w[1].0.to_bits() || (w[0].0 == 0. && w[1].0 == 0.))
    {
        return Err(Error::Data(
            "distinct feature grid coordinates collapsed in display units".into(),
        ));
    }
    let rug = if let Some(r) = result.rug_positions() {
        let ticks = collect_source(positions(r)?.into_iter().map(|(v, _)| Ok(v)))?;
        crate::geometry::validate_rug_count(ticks.len())?;
        ticks
    } else {
        Vec::new()
    };
    Ok(FeaturePositions {
        x,
        rug,
        divisor: time.map(|axis| axis.divisor),
    })
}

impl PreparedLine {
    pub(super) fn prepare_dependence(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
    ) -> Result<LinePreparation> {
        data.validate_row_source()?;
        let result = DependenceResult::prepare(chart)?;
        let grid = result.grid();
        let convert = axis_converter(chart, 0, grid.get_numeric().is_some(), None)?;
        let FeaturePositions { x, rug, divisor } = feature_positions(chart, data, &result)?;
        let alpha = chart
            .prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Single, &[])?
            .single()?;
        let mut groups = Vec::new();
        let mut path =
            |key: Option<GroupKey>, values: &mut dyn Iterator<Item = Option<f64>>| -> Result<()> {
                let mut gap = false;
                let mut points = Vec::new();
                for (slot, y) in values.enumerate() {
                    crate::operation::check()?;
                    let Some(y) = y else {
                        gap = true;
                        continue;
                    };
                    let (x, exact_x) = x[slot];
                    crate::data::source::push_source(
                        &mut points,
                        LinePoint {
                            break_before: gap,
                            x,
                            y,
                            source_x: grid.get_numeric().and_then(|v| v.get(slot).flatten()),
                            exact_x,
                            source_y: None,
                            exact_y: None,
                            interval: None,
                            hue_key: None,
                            alpha: ObservationAlpha {
                                slot,
                                source_row: slot,
                                value: None,
                            },
                        },
                    )?;
                    gap = false;
                }
                let line_alpha = key.as_ref().and(alpha);
                crate::data::source::push_source(
                    &mut groups,
                    LineGroup {
                        key,
                        identity: None,
                        points,
                        complete_band: false,
                        has_band_run: false,
                        normal_band_spans: Vec::new(),
                        line_alpha,
                        fill_alpha: None,
                    },
                )
            };
        if let Some(m) = result.display_individual() {
            for row in 0..m.shape()[0] {
                path(
                    Some(GroupKey::single(m.key(row))),
                    &mut m.columns().iter().map(|v| v.get(row).flatten()),
                )?;
            }
        }
        if let Some(v) = result.display_average() {
            path(None, &mut v.iter())?;
        }
        let mut ranges = point_ranges(&groups, &[]);
        if ranges[1].0 > ranges[1].1 {
            return Err(Error::Data(
                "partial_dependence: no valid response to display".into(),
            ));
        }
        for value in x.iter().map(|v| v.0).chain(rug.iter().copied()) {
            ranges[0] = (ranges[0].0.min(value), ranges[0].1.max(value));
        }
        Self {
            groups,
            mark_ranges: ranges,
            layers: Vec::new(),
            primary_accent_slots: 2,
            levels: Vec::new(),
            temporal_divisors: [divisor, None],
            converters: [convert, None],
            categorical_x: false,
            has_normal_band: false,
            sample_result: None,
            dependence: Some(result),
            rug,
        }
        .finish(chart, data, None, Vec::new())
    }
}

pub(super) fn originals(
    context: &crate::spec::PlotMeasureContext<'_, '_>,
    prepared: &PreparedLine,
) -> Result<Vec<DataValue>> {
    if prepared.dependence.is_none() || context.operation.pick_collector.is_none() {
        return Ok(Vec::new());
    }
    let reg = context.registered;
    let layer = crate::orchestrator::science::primary(reg, &reg.scope.panel_path())?;
    Ok(reg.source.primary_layer_data(&layer.declaration()))
}

pub(super) fn members(
    inputs: &[DataValue],
    result: &DependenceResult,
    group: usize,
    individual: bool,
    slots: &[usize],
) -> Result<Option<SourceMembers>> {
    let find = |role| inputs.iter().find(|v| v.info().role() == Some(role));
    let Some(grid) = find(DataRole::Grid) else {
        return Ok(None);
    };
    let mut cells = vec![Some(SourceMembers::from_slots(
        &[grid],
        slots.iter().copied(),
    )?)];
    if individual || result.average_from_individual() {
        let m = find(DataRole::Individual).expect("individual response");
        let rows = &m.info().domains()[0];
        for &j in slots {
            let indices = if individual {
                std::slice::from_ref(&group)
            } else {
                result.members().expect("reduced")[j].as_slice()
            };
            for index in [0, j + 1] {
                cells.push(Some(SourceMembers::from_component_slots(
                    rows,
                    &rows.components()[index],
                    indices.iter().copied(),
                )?));
            }
            if !individual {
                if let Some(w) = find(DataRole::Weights) {
                    cells.push(Some(SourceMembers::from_slots(
                        &[w],
                        indices.iter().copied(),
                    )?));
                }
            }
        }
    } else if let Some(mean) = find(DataRole::Mean) {
        cells.push(Some(SourceMembers::from_slots(
            &[mean],
            slots.iter().copied(),
        )?));
    }
    SourceMembers::concatenate(&cells)
}

#[derive(Debug)]
pub(super) struct Rug {
    pub(super) points: [crate::render::backend::Point2D; 2],
    pub(super) style: crate::render::backend::LineStyle,
    pub(super) tag: crate::elements::primary_emit::PrimaryMarkTag,
}

pub(super) fn ticks(
    prepared: &PreparedLine,
    inputs: &[DataValue],
    theme: &crate::theme::ResolvedTheme,
    layout: &crate::layout::Layout,
) -> Result<Vec<Rug>> {
    let mut out = Vec::new();
    let length = theme.marks.get_extents().get_sampled_rug_height().as_f64();
    let sample = inputs
        .iter()
        .find(|v| v.info().role() == Some(DataRole::RugValues));
    let quantile_members = sample
        .filter(|_| {
            prepared
                .dependence
                .as_ref()
                .is_some_and(DependenceResult::estimated_rug)
        })
        .map(|v| {
            crate::data::source::source_arc(SourceMembers::from_slots(
                &[v],
                0..prepared
                    .dependence
                    .as_ref()
                    .expect("rug")
                    .rug_values()
                    .expect("sample")
                    .len(),
            )?)
        })
        .transpose()?;
    for (slot, &x) in prepared.rug.iter().enumerate() {
        crate::operation::check()?;
        let mut segments = Vec::new();
        crate::plots::rugplot::project_rug_segment(
            &mut segments,
            &layout.projection,
            crate::coordinates::AxisSide::Bottom,
            crate::plots::RugBaseline::Edge,
            x,
            length,
        )?;
        for points in segments {
            let mut tag = crate::elements::primary_emit::PrimaryMarkTag::role(
                crate::elements::ElementRole::Rug,
            )
            .with_member(crate::elements::MemberKey::index([slot])?);
            if let Some(members) = &quantile_members {
                tag = tag.with_source_members(members.clone());
            } else if let Some(v) = sample {
                tag = tag.with_source_members(crate::data::source::source_arc(
                    SourceMembers::from_slots(&[v], [slot])?,
                )?);
            }
            crate::data::source::push_source(
                &mut out,
                Rug {
                    points,
                    style: crate::plots::ticks::base_line_style(theme, None),
                    tag,
                },
            )?;
        }
    }
    Ok(out)
}
