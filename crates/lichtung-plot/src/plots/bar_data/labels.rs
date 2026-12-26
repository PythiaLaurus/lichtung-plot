//! Preparation, formatting, layout, clipping, margin protection, and picking
//! for attached bar-entity labels (`Bar`, `HorizontalBar`, `StackedBar`,
//! `StackedHorizontalBar`).

use std::collections::HashMap;
use std::sync::Arc;

use crate::builder::PlotDescription;
use crate::coordinates::{DataClip, DataCoordinate, DataPosition, NumericCoordinate};
use crate::data::{CellValueData, CellValues, DataRole, GroupKey, PlotData, RawKey, SourceMembers};
use crate::elements::model::LocalEditRecord;
use crate::elements::ops::resolve_primary_mark_override_on;
use crate::elements::primary_emit::{apply_text_theme_override, PrimaryMarkTag};
use crate::elements::{ElementRole, MemberKey};
use crate::errors::{Diagnostic, DiagnosticKind};
use crate::layout::fit::PlanError;
use crate::layout::text::placement;
use crate::layout::{Layout, PhysicalTextAlignment, PixelRect};
use crate::numeric::context::{ContextValue, Identity, NumericPurpose, NumericRole};
use crate::numeric::operand::Operand;
use crate::numeric::set::NumericPresentation;
use crate::numeric::source::NumericBinding;
use crate::plots::bar_data::{self, geometry::BarEntity, PreparedBar, PreparedBars};
use crate::render::backend::{PlacedText, PlannedTextPlacement, Point2D, TextAnchor};
use crate::spec::{
    BarLabelAnchor, BarLabelPaddingValues, BarLabelText, BarLabelValue, BarLabels,
    PlotMeasureContext,
};
use crate::text::{TextAnchor as LayoutTextAnchor, TextRequestContext};
use crate::theme::TextTheme;
use crate::units::Unit;
use crate::{Error, NumericValues, Result, Text};

/// One prepared bar label resolved during scientific preparation, before font census.
#[derive(Debug, Clone)]
pub(crate) struct PreparedBarLabel {
    pub(crate) bar_index: usize,
    pub(crate) text: Text,
    pub(crate) padding_px: f64,
    pub(crate) text_slot: Option<usize>,
    pub(crate) padding_slot: Option<usize>,
    pub(crate) anchor_data: f64,
    pub(crate) outward_data: f64,
    pub(crate) anchor_kind: BarLabelAnchor,
}

/// Complete prepared bar-label state retained on [`PreparedBars`].
#[derive(Debug, Clone)]
pub(crate) struct PreparedBarLabels {
    pub(crate) labels: Vec<PreparedBarLabel>,
    pub(crate) numeric: Option<Arc<NumericPresentation>>,
}

impl PreparedBarLabels {
    pub(crate) fn numeric_explanation(&self) -> Option<&Text> {
        self.numeric
            .as_ref()
            .and_then(|presentation| presentation.set.explanation.as_ref())
    }
}

/// Measured and placed bar label ready for geometry capture, picking, and drawing.
#[derive(Debug)]
pub(crate) struct BarLabelPayload {
    pub(crate) bar_index: usize,
    pub(crate) group: Option<GroupKey>,
    pub(crate) observation: Option<(usize, Option<usize>)>,
    pub(crate) data_position: Option<DataPosition>,
    pub(crate) anchor_data: f64,
    pub(crate) placed: PlacedText,
    pub(crate) unclipped: bool,
    pub(crate) member_rows: Option<Arc<crate::data::SourceRows>>,
    pub(crate) source_members: Option<Arc<SourceMembers>>,
}

fn error(message: impl Into<String>) -> Error {
    Error::Data(message.into().into())
}

fn bar_label_context(bar: &PreparedBar, categories: &[String], series: &[String]) -> String {
    match bar.series_index {
        Some(series_index) => format!(
            "category {:?}, series {:?}",
            categories[bar.category_index], series[series_index]
        ),
        None => format!("category {:?}", categories[bar.category_index]),
    }
}

fn build_keyed_lookup(
    cells: &CellValues,
    facet_identity: &crate::stats::cell::FacetIdentity,
    has_series: bool,
    role: &str,
) -> Result<HashMap<Vec<RawKey>, usize>> {
    let expected_dimensions = facet_identity.0.len() + 1 + usize::from(has_series);
    let dimensions = cells.keys().dimensions().len();
    if dimensions != expected_dimensions {
        let mut roles = Vec::new();
        if !facet_identity.0.is_empty() {
            roles.push("facet");
        }
        roles.push("position");
        if has_series {
            roles.push("series");
        }
        return Err(error(format!(
            "bar label {role} keyed table requires {expected_dimensions} keys ({}), got {dimensions}",
            roles.join(", ")
        )));
    }
    let mut lookup = HashMap::new();
    lookup
        .try_reserve(cells.keys().len())
        .map_err(|_| error("bar label keyed lookup allocation failed"))?;
    for (row, key) in cells.keys().keys().iter().enumerate() {
        crate::operation::check()?;
        lookup.insert(key.keys().to_vec(), row);
    }
    Ok(lookup)
}

fn entity_key_parts(
    bar: &PreparedBar,
    categories: &[String],
    series: &[String],
    category_column: &crate::CategoryValues,
    series_column: Option<&crate::CategoryValues>,
    facet_identity: &crate::stats::cell::FacetIdentity,
    role: &str,
) -> Result<Vec<RawKey>> {
    let label = bar_label_context(bar, categories, series);
    let category_key = category_column
        .key_for_level(&categories[bar.category_index])
        .ok_or_else(|| error(format!("bar label {role} for {label} has no original key")))?;
    let mut parts = Vec::with_capacity(facet_identity.0.len() + 2);
    parts.extend(facet_identity.0.iter().map(|(_, key)| key.clone()));
    parts.push(category_key);
    if let Some(series_index) = bar.series_index {
        let series_values = series_column.ok_or_else(|| {
            error(format!(
                "bar label {role} for {label} has no series key domain"
            ))
        })?;
        let key = series_values
            .key_for_level(&series[series_index])
            .ok_or_else(|| {
                error(format!(
                    "bar label {role} series for {label} has no original key"
                ))
            })?;
        parts.push(key);
    }
    Ok(parts)
}

fn validate_padding_unit(values: &NumericValues) -> Result<()> {
    let Some(unit) = values.get_unit() else {
        return Ok(());
    };
    let css_px = Unit::parse("CSS_px")?;
    if unit.same_representation(&css_px) {
        return Ok(());
    }
    Err(error(format!(
        "bar label padding must be unitless or CSS_px, got unit {}",
        unit.expression()
    )))
}

fn validate_flat_entity_length(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &PreparedBars,
    actual: usize,
    role: &str,
) -> Result<bool> {
    let aggregated = bar_data::reduces_rows(chart);
    if aggregated {
        if !data.is_full_plot() {
            return Err(error(format!(
                "faceted aggregated bar label {role} requires a keyed CellValues table matching (facet, position[, series])"
            )));
        }
        let expected = prepared.bars.len();
        if actual != expected {
            return Err(Error::Data(Diagnostic::new(
                DiagnosticKind::ShapeMismatch {
                    expected: vec![expected],
                    actual: vec![actual],
                },
                format!(
                    "bar label {role} length {actual} does not match prepared bar entity count {expected} (aggregate bar labels align to entities, not pre-aggregation observations)"
                ),
            )));
        }
        Ok(true)
    } else {
        let expected = if data.is_full_plot() {
            prepared.bars.len()
        } else {
            // Faceted direct bar records index by original source row slot.
            let max_row = prepared
                .bars
                .iter()
                .filter_map(|bar| bar.first_row.map(|row| data.row_index(row)))
                .max()
                .map_or(0, |row| row + 1);
            max_row.max(prepared.bars.len())
        };
        if data.is_full_plot() && actual != expected {
            return Err(Error::Data(Diagnostic::new(
                DiagnosticKind::ShapeMismatch {
                    expected: vec![expected],
                    actual: vec![actual],
                },
                format!(
                    "bar label {role} length {actual} does not match prepared bar entity count {expected}"
                ),
            )));
        }
        if !data.is_full_plot() && actual < expected {
            return Err(Error::Data(Diagnostic::new(
                DiagnosticKind::ShapeMismatch {
                    expected: vec![expected],
                    actual: vec![actual],
                },
                format!(
                    "bar label {role} length {actual} does not cover original bar entity slots (need at least {expected})"
                ),
            )));
        }
        Ok(false)
    }
}

fn flat_slot(
    bar: &PreparedBar,
    data: PlotData<'_, '_>,
    aggregated: bool,
    role: &str,
) -> Result<usize> {
    if aggregated {
        Ok(bar.entity_slot)
    } else {
        let local = bar
            .first_row
            .ok_or_else(|| error(format!("bar label {role} has no original entity slot")))?;
        Ok(data.row_index(local))
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "padding resolution validates flat or keyed bindings against exact bar entities"
)]
fn resolve_paddings(
    spec: &BarLabels,
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &PreparedBars,
    categories: &[String],
    series: &[String],
    category_column: &crate::CategoryValues,
    series_column: Option<&crate::CategoryValues>,
    facet_identity: &crate::stats::cell::FacetIdentity,
) -> Result<Vec<(f64, Option<usize>)>> {
    if let Some(px) = spec.get_padding() {
        return Ok(vec![(px, None); prepared.bars.len()]);
    }
    let Some(binding) = spec.get_padding_values() else {
        return Ok(vec![(spec.default_padding_px(), None); prepared.bars.len()]);
    };
    let mut out = Vec::new();
    crate::data::source::reserve_source(&mut out, prepared.bars.len())?;
    match binding {
        BarLabelPaddingValues::Values(values) => {
            validate_padding_unit(values)?;
            let aggregated =
                validate_flat_entity_length(chart, data, prepared, values.len(), "padding")?;
            for bar in &prepared.bars {
                crate::operation::check()?;
                let slot = flat_slot(bar, data, aggregated, "padding")?;
                let label = bar_label_context(bar, categories, series);
                let value = values
                    .get(slot)
                    .ok_or_else(|| {
                        error(format!(
                            "bar label padding for {label} is missing slot {slot}"
                        ))
                    })?
                    .ok_or_else(|| {
                        error(format!(
                            "bar label padding for {label} contains null at slot {slot}"
                        ))
                    })?;
                if !value.is_finite() {
                    return Err(error(format!(
                        "bar label padding for {label} must be finite CSS px, got {value}"
                    )));
                }
                out.push((value, Some(slot)));
            }
        }
        BarLabelPaddingValues::Keyed(cells) => {
            let CellValueData::Numeric(values) = cells.values() else {
                return Err(error(
                    "keyed bar label padding requires numeric CSS pixel values",
                ));
            };
            validate_padding_unit(values)?;
            let lookup =
                build_keyed_lookup(cells, facet_identity, series_column.is_some(), "padding")?;
            for bar in &prepared.bars {
                crate::operation::check()?;
                let label = bar_label_context(bar, categories, series);
                let parts = entity_key_parts(
                    bar,
                    categories,
                    series,
                    category_column,
                    series_column,
                    facet_identity,
                    "padding",
                )?;
                let row = lookup.get(&parts).copied().ok_or_else(|| {
                    error(format!(
                        "bar label padding keyed table is missing the key for {label}"
                    ))
                })?;
                let value = values
                    .get(row)
                    .ok_or_else(|| {
                        error(format!(
                            "bar label padding for {label} is missing keyed row {row}"
                        ))
                    })?
                    .ok_or_else(|| {
                        error(format!(
                            "bar label padding for {label} contains null at keyed row {row}"
                        ))
                    })?;
                if !value.is_finite() {
                    return Err(error(format!(
                        "bar label padding for {label} must be finite CSS px, got {value}"
                    )));
                }
                out.push((value, Some(row)));
            }
        }
    }
    Ok(out)
}

#[expect(
    clippy::too_many_arguments,
    reason = "authored text resolution validates flat or keyed bindings against exact bar entities"
)]
fn resolve_authored_texts(
    binding: &BarLabelText,
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &PreparedBars,
    categories: &[String],
    series: &[String],
    category_column: &crate::CategoryValues,
    series_column: Option<&crate::CategoryValues>,
    facet_identity: &crate::stats::cell::FacetIdentity,
) -> Result<Vec<Option<(Text, usize)>>> {
    let mut out = Vec::new();
    crate::data::source::reserve_source(&mut out, prepared.bars.len())?;
    match binding {
        BarLabelText::Values(values) => {
            let aggregated =
                validate_flat_entity_length(chart, data, prepared, values.len(), "text")?;
            for bar in &prepared.bars {
                crate::operation::check()?;
                let slot = flat_slot(bar, data, aggregated, "text")?;
                let entry = values.get(slot).flatten();
                if let Some(text) = entry {
                    text.validate_content("bar label")?;
                    out.push(Some((text.try_copy()?, slot)));
                } else {
                    out.push(None);
                }
            }
        }
        BarLabelText::Keyed(cells) => {
            let CellValueData::Text(values) = cells.values() else {
                return Err(error("keyed bar label text requires text values"));
            };
            let lookup =
                build_keyed_lookup(cells, facet_identity, series_column.is_some(), "text")?;
            for bar in &prepared.bars {
                crate::operation::check()?;
                let label = bar_label_context(bar, categories, series);
                let parts = entity_key_parts(
                    bar,
                    categories,
                    series,
                    category_column,
                    series_column,
                    facet_identity,
                    "text",
                )?;
                let row = lookup.get(&parts).copied().ok_or_else(|| {
                    error(format!(
                        "bar label text keyed table is missing the key for {label}"
                    ))
                })?;
                if let Some(text) = values.get(row).flatten() {
                    text.validate_content("bar label")?;
                    out.push(Some((text.try_copy()?, row)));
                } else {
                    out.push(None);
                }
            }
        }
    }
    Ok(out)
}

fn format_duration_text(
    duration: crate::data::Duration,
    unit: crate::data::DurationUnit,
) -> String {
    let ns = duration.nanoseconds();
    let divisor = unit.nanoseconds();
    let suffix = unit.as_str();
    if ns % divisor == 0 {
        format!("{} {suffix}", ns / divisor)
    } else {
        #[expect(
            clippy::cast_precision_loss,
            reason = "display fractional duration label"
        )]
        let value = (ns as f64) / (divisor as f64);
        format!("{value:.3} {suffix}")
    }
}

fn format_temporal_label(bar: &PreparedBar, mode: BarLabelValue) -> Result<Option<String>> {
    let Some(endpoints) = bar.temporal_endpoints.as_ref() else {
        return Ok(None);
    };
    match mode {
        BarLabelValue::Endpoint => match endpoints {
            bar_data::TemporalBarEndpoints::Date {
                end_days: Some(days),
                ..
            } => {
                let day = i64::try_from(*days).map_err(|_| {
                    error("bar date endpoint exceeds exact calendar range for label formatting")
                })?;
                Ok(Some(
                    crate::data::Date::from_days_since_epoch(day)?.to_string(),
                ))
            }
            bar_data::TemporalBarEndpoints::Date { end_days: None, .. } => Err(error(
                "bar endpoint label on a date axis requires an exact date endpoint",
            )),
            bar_data::TemporalBarEndpoints::Instant { end_ns, zone, .. } => {
                let mut ts = crate::data::Timestamp::from_unix_ns(*end_ns)?;
                if let Some(z) = zone.clone() {
                    ts = ts.with_zone(Some(z))?;
                }
                let display_zone = zone.clone().unwrap_or_else(crate::data::TimeZone::utc);
                Ok(Some(display_zone.format_instant(&ts, "%Y-%m-%d %H:%M:%S")?))
            }
            bar_data::TemporalBarEndpoints::Duration { end_ns, unit, .. } => Ok(Some(
                format_duration_text(crate::data::Duration::from_nanos(*end_ns), *unit),
            )),
        },
        BarLabelValue::Segment => {
            let (duration, unit) = bar
                .temporal_segment
                .ok_or_else(|| error("bar temporal segment overflows exact nanoseconds"))?;
            Ok(Some(format_duration_text(duration, unit)))
        }
    }
}

fn compute_anchor_and_direction(
    bar: &PreparedBar,
    anchor_kind: BarLabelAnchor,
    value_scale: &crate::coordinates::AxisScale,
) -> Result<(f64, f64)> {
    let outward_data = if bar.end > bar.start {
        1.0
    } else if bar.end < bar.start {
        -1.0
    } else if let Some((lo, hi)) = bar.drawn_interval() {
        if f64::midpoint(lo, hi) >= bar.end {
            1.0
        } else {
            -1.0
        }
    } else {
        1.0
    };
    let anchor_data = match anchor_kind {
        BarLabelAnchor::Center => {
            if value_scale.is_nonlinear() {
                let s0 = value_scale.forward(bar.start)?;
                let s1 = value_scale.forward(bar.end)?;
                let mid = f64::midpoint(s0, s1);
                let inv = value_scale.inverse(mid)?;
                if !inv.is_finite() {
                    return Err(error(
                        "bar label center anchor on nonlinear scale must be finite",
                    ));
                }
                inv
            } else {
                f64::midpoint(bar.start, bar.end)
            }
        }
        BarLabelAnchor::Edge => bar.end,
        BarLabelAnchor::ErrorEnd => {
            if let Some((lower, upper)) = bar.drawn_interval() {
                if outward_data >= 0.0 {
                    upper
                } else {
                    lower
                }
            } else {
                // No drawn error bar on this entity: fall back to Edge.
                bar.end
            }
        }
    };
    Ok((anchor_data, outward_data))
}

/// Prepare bar labels during scientific preparation, before font discovery.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one preparation pass resolves text/numeric values, padding, and scientific anchors"
)]
pub(crate) fn prepare(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &PreparedBars,
    categories: &[String],
    series: &[String],
    category_column: &crate::CategoryValues,
    series_column: Option<&crate::CategoryValues>,
    facet_identity: &crate::stats::cell::FacetIdentity,
    numeric: Option<NumericBinding<'_>>,
) -> Result<Option<PreparedBarLabels>> {
    let Some(spec) = chart.bar_labels_spec() else {
        return Ok(None);
    };
    let paddings = resolve_paddings(
        spec,
        chart,
        data,
        prepared,
        categories,
        series,
        category_column,
        series_column,
        facet_identity,
    )?;
    let horizontal = matches!(
        chart.kind(),
        crate::plots::PlotKind::HorizontalBar | crate::plots::PlotKind::StackedHorizontalBar
    );
    let value_scale = if horizontal {
        &chart.x_axis_spec().scale
    } else {
        &chart.y_axis_spec().scale
    };

    let mut labels = Vec::new();
    crate::data::source::reserve_source(&mut labels, prepared.bars.len())?;

    if let Some(text_binding) = spec.get_text() {
        let texts = resolve_authored_texts(
            text_binding,
            chart,
            data,
            prepared,
            categories,
            series,
            category_column,
            series_column,
            facet_identity,
        )?;
        for (bar_index, ((bar, entry), (padding_px, padding_slot))) in
            prepared.bars.iter().zip(texts).zip(paddings).enumerate()
        {
            let Some((text, text_slot)) = entry else {
                continue;
            };
            let (anchor_data, outward_data) =
                compute_anchor_and_direction(bar, spec.get_anchor(), value_scale)?;
            labels.push(PreparedBarLabel {
                bar_index,
                text,
                padding_px,
                text_slot: Some(text_slot),
                padding_slot,
                anchor_data,
                outward_data,
                anchor_kind: spec.get_anchor(),
            });
        }
        return Ok(Some(PreparedBarLabels {
            labels,
            numeric: None,
        }));
    }

    let value_mode = spec.get_value().unwrap_or(BarLabelValue::Endpoint);
    let any_temporal = prepared
        .bars
        .iter()
        .any(|bar| bar.temporal_endpoints.is_some());

    if any_temporal {
        for (bar_index, (bar, (padding_px, padding_slot))) in
            prepared.bars.iter().zip(paddings).enumerate()
        {
            let text_str = format_temporal_label(bar, value_mode)?
                .ok_or_else(|| error("temporal bar label is missing temporal endpoint metadata"))?;
            let (anchor_data, outward_data) =
                compute_anchor_and_direction(bar, spec.get_anchor(), value_scale)?;
            labels.push(PreparedBarLabel {
                bar_index,
                text: Text::new(text_str),
                padding_px,
                text_slot: None,
                padding_slot,
                anchor_data,
                outward_data,
                anchor_kind: spec.get_anchor(),
            });
        }
        return Ok(Some(PreparedBarLabels {
            labels,
            numeric: None,
        }));
    }

    let (formatted_labels, presentation) = if let Some(numeric) = numeric {
        let values = crate::numeric::source::collect_values(
            prepared.bars.len(),
            prepared.bars.iter().map(|bar| {
                let raw = match value_mode {
                    BarLabelValue::Endpoint => bar.end,
                    BarLabelValue::Segment => bar.segment,
                };
                if !raw.is_finite() {
                    return Err(error(
                        "bar label numeric value must be finite in the display unit",
                    ));
                }
                let category =
                    crate::data::source::copy_source_string(&categories[bar.category_index])?;
                let series_name = bar
                    .series_index
                    .map(|idx| crate::data::source::copy_source_string(&series[idx]))
                    .transpose()?;
                Ok(ContextValue {
                    operand: Operand::number(raw, false),
                    identity: Identity::BarEntity(category, series_name),
                })
            }),
        )?;
        let info = numeric.context(
            NumericRole::BarLabels,
            NumericPurpose::ActualSet,
            values,
            None,
        )?;
        let presentation =
            NumericPresentation::annotations(chart.bar_label_format_spec(), numeric, info)?;
        let texts = crate::data::source::collect_source(
            presentation
                .set
                .labels
                .iter()
                .map(|s| crate::data::source::copy_source_string(s)),
        )?;
        (texts, Some(presentation))
    } else {
        let mut raw_values = Vec::new();
        crate::data::source::reserve_source(&mut raw_values, prepared.bars.len())?;
        for bar in &prepared.bars {
            let raw = match value_mode {
                BarLabelValue::Endpoint => bar.end,
                BarLabelValue::Segment => bar.segment,
            };
            if !raw.is_finite() {
                return Err(error(
                    "bar label numeric value must be finite in the display unit",
                ));
            }
            raw_values.push(raw);
        }
        let texts = crate::numeric::profiles::format_automatic_values(&raw_values)?;
        (texts, None)
    };

    for (bar_index, ((bar, formatted), (padding_px, padding_slot))) in prepared
        .bars
        .iter()
        .zip(formatted_labels)
        .zip(paddings)
        .enumerate()
    {
        let (anchor_data, outward_data) =
            compute_anchor_and_direction(bar, spec.get_anchor(), value_scale)?;
        labels.push(PreparedBarLabel {
            bar_index,
            text: Text::new(formatted),
            padding_px,
            text_slot: None,
            padding_slot,
            anchor_data,
            outward_data,
            anchor_kind: spec.get_anchor(),
        });
    }

    Ok(Some(PreparedBarLabels {
        labels,
        numeric: presentation,
    }))
}

fn bar_label_edit(
    chart: &PlotDescription,
    bar_index: usize,
    observation: Option<(usize, Option<usize>)>,
    group: Option<&GroupKey>,
    facet_panel: Option<&crate::layout::PanelPath>,
) -> Result<LocalEditRecord> {
    let member = if observation.is_none() {
        Some(MemberKey::index([bar_index])?)
    } else {
        None
    };
    Ok(resolve_primary_mark_override_on(
        chart,
        None,
        ElementRole::DataLabel,
        None,
        None,
        observation.map(|(slot, _)| slot),
        observation.and_then(|(_, id)| id),
        group,
        member.as_ref(),
        facet_panel,
    ))
}

fn build_effective_text(
    spec: &BarLabels,
    label: &PreparedBarLabel,
    edit: &LocalEditRecord,
    base_role: &TextTheme,
) -> Result<(Text, Option<crate::layout::Anchor>)> {
    let mut text = label.text.try_copy()?;
    if spec.has_authored_text() {
        if let Some(replacement) = &edit.text {
            text.replace_from(replacement.try_copy()?)?;
        }
    }
    if text.get_layout().is_none() {
        if let Some(layout) = spec.get_layout() {
            text.edit_layout(layout.clone());
        }
    }
    let mut local_anchor = None;
    crate::orchestrator::elements_draw::apply_text_layout_record(
        &mut text,
        edit,
        &mut local_anchor,
    );
    let color = spec.get_color();
    let alpha = spec.get_alpha();
    if color.is_some()
        || alpha.is_some()
        || edit.text_style.is_some()
        || edit.text_color.is_some()
        || edit.text_alpha.is_some()
        || edit.font_size.is_some()
        || edit.family.is_some()
        || edit.weight.is_some()
        || edit.line_height.is_some()
    {
        let mut base = text.get_style().unwrap_or(base_role).try_copy()?;
        if let Some(color) = color {
            base.paint = color;
        }
        let mut style = apply_text_theme_override(&base, edit);
        if edit.text_alpha.is_none() {
            if let Some(alpha) = alpha {
                style.paint = style.paint.with_alpha(alpha);
            }
        }
        text.edit_style(style);
    }
    Ok((text, local_anchor))
}

/// Register all prepared bar labels (including edited text and numeric explanations)
/// during font census before layout.
pub(crate) fn census_labels(
    chart: &PlotDescription,
    prepared: &PreparedBars,
    theme: &crate::theme::ResolvedTheme,
    facet_panel: Option<&crate::layout::PanelPath>,
    mut push: impl FnMut(&Text, &TextTheme) -> Result<()>,
) -> Result<()> {
    let Some(spec) = chart.bar_labels_spec() else {
        return Ok(());
    };
    let Some(prepared_labels) = &prepared.bar_labels else {
        return Ok(());
    };
    let default_role = &theme.typography.annotations.point_layer_label;
    if let Some(explanation) = prepared_labels.numeric_explanation() {
        push(explanation, default_role)?;
    }
    for label in &prepared_labels.labels {
        let bar = &prepared.bars[label.bar_index];
        let group = bar
            .hue_key
            .as_ref()
            .map(|key| GroupKey::single(key.raw_key().clone()));
        let obs = bar
            .first_row
            .filter(|_| !bar_data::reduces_rows(chart))
            .map(|row| (row, chart.source_row_map().and_then(|ids| ids.get(row))));
        let edit = bar_label_edit(chart, label.bar_index, obs, group.as_ref(), facet_panel)?;
        if edit.visible == Some(false) {
            continue;
        }
        let (text, _) = build_effective_text(spec, label, &edit, default_role)?;
        if text.appearance(default_role).hidden() {
            continue;
        }
        push(&text, default_role)?;
    }
    Ok(())
}

fn temporal_anchor_coordinate(
    endpoints: &bar_data::TemporalBarEndpoints,
    anchor_kind: BarLabelAnchor,
) -> Option<DataCoordinate> {
    match (endpoints, anchor_kind) {
        (
            bar_data::TemporalBarEndpoints::Date {
                end_days: Some(days),
                ..
            },
            BarLabelAnchor::Edge | BarLabelAnchor::ErrorEnd,
        ) => {
            let day = i64::try_from(*days).ok()?;
            Some(DataCoordinate::date(
                crate::data::Date::from_days_since_epoch(day).ok()?,
            ))
        }
        (
            bar_data::TemporalBarEndpoints::Date {
                start_days,
                end_days: Some(end_days),
            },
            BarLabelAnchor::Center,
        ) => {
            let diff = end_days.checked_sub(*start_days)?;
            if diff % 2 != 0 {
                // Fractional half-day midpoint cannot be represented as a calendar Date.
                return None;
            }
            let mid = start_days.checked_add(diff / 2)?;
            let day = i64::try_from(mid).ok()?;
            Some(DataCoordinate::date(
                crate::data::Date::from_days_since_epoch(day).ok()?,
            ))
        }
        (bar_data::TemporalBarEndpoints::Date { end_days: None, .. }, _) => None,
        (
            bar_data::TemporalBarEndpoints::Instant { end_ns, zone, .. },
            BarLabelAnchor::Edge | BarLabelAnchor::ErrorEnd,
        ) => {
            let ts = crate::data::Timestamp::from_unix_ns(*end_ns)
                .ok()?
                .with_zone(zone.clone())
                .ok()?;
            Some(DataCoordinate::instant(ts))
        }
        (
            bar_data::TemporalBarEndpoints::Instant {
                start_ns,
                end_ns,
                zone,
            },
            BarLabelAnchor::Center,
        ) => {
            let diff = end_ns.checked_sub(*start_ns)?;
            if diff % 2 != 0 {
                // Sub-nanosecond midpoint cannot be represented as an exact Timestamp.
                return None;
            }
            let mid = start_ns.checked_add(diff / 2)?;
            let ts = crate::data::Timestamp::from_unix_ns(mid)
                .ok()?
                .with_zone(zone.clone())
                .ok()?;
            Some(DataCoordinate::instant(ts))
        }
        (
            bar_data::TemporalBarEndpoints::Duration { end_ns, .. },
            BarLabelAnchor::Edge | BarLabelAnchor::ErrorEnd,
        ) => Some(DataCoordinate::duration(crate::data::Duration::from_nanos(
            *end_ns,
        ))),
        (
            bar_data::TemporalBarEndpoints::Duration {
                start_ns, end_ns, ..
            },
            BarLabelAnchor::Center,
        ) => {
            let diff = end_ns.checked_sub(*start_ns)?;
            if diff % 2 != 0 {
                // Sub-nanosecond midpoint cannot be represented as an exact Duration.
                return None;
            }
            let mid = start_ns.checked_add(diff / 2)?;
            Some(DataCoordinate::duration(crate::data::Duration::from_nanos(
                mid,
            )))
        }
    }
}

fn bar_label_pick_position(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    groups: Option<&crate::orchestrator::registration::PreparedCategorySource>,
    bar: &PreparedBar,
    label: &PreparedBarLabel,
    horizontal: bool,
) -> Option<DataPosition> {
    let category_coord = bar_data::bar_category_coordinate(chart, data, groups, bar)?;
    let value_side = usize::from(!horizontal);
    let value_coord = if let Some(temporal) = &bar.temporal_endpoints {
        temporal_anchor_coordinate(temporal, label.anchor_kind)?
    } else {
        let value_unit = chart
            .estimate_unit(value_side)
            .or_else(|| chart.source_unit(value_side))
            .cloned();
        DataCoordinate::numeric(NumericCoordinate(label.anchor_data, value_unit)).ok()?
    };
    let logical = if horizontal {
        [value_coord, category_coord]
    } else {
        [category_coord, value_coord]
    };
    let [x, y] = chart.payload.axis_order.pair(logical);
    Some(DataPosition::new(x, y))
}

fn label_source_members(
    base: Option<&bar_data::result::BarMembers>,
    text_domain: Option<&crate::data::DataDomainInfo>,
    text_slot: Option<usize>,
    padding_domain: Option<&crate::data::DataDomainInfo>,
    padding_slot: Option<usize>,
) -> Result<Option<Arc<SourceMembers>>> {
    let mut parts: Vec<Option<SourceMembers>> = Vec::new();
    if let Some(base) = base {
        parts.push(Some((*base.members).clone()));
    }
    if let (Some(domain), Some(slot)) = (text_domain, text_slot) {
        parts.push(Some(SourceMembers::from_domains(&[domain], [slot])?));
    }
    if let (Some(domain), Some(slot)) = (padding_domain, padding_slot) {
        parts.push(Some(SourceMembers::from_domains(&[domain], [slot])?));
    }
    if parts.is_empty() {
        return Ok(None);
    }
    if parts.len() == 1 {
        return Ok(parts.pop().flatten().map(Arc::new));
    }
    Ok(SourceMembers::concatenate(&parts)?.map(Arc::new))
}

fn default_text_anchor_point(
    anchor_kind: BarLabelAnchor,
    horizontal: bool,
    outward_screen: f64,
) -> (LayoutTextAnchor, TextAnchor, PhysicalTextAlignment) {
    match anchor_kind {
        BarLabelAnchor::Center => (
            LayoutTextAnchor::fractions(0.5, 0.5).expect("center fractions"),
            TextAnchor::Middle,
            PhysicalTextAlignment::Center,
        ),
        BarLabelAnchor::Edge | BarLabelAnchor::ErrorEnd => {
            if horizontal {
                if outward_screen >= 0.0 {
                    (
                        LayoutTextAnchor::fractions(0.0, 0.5).expect("center-left fractions"),
                        TextAnchor::Start,
                        PhysicalTextAlignment::Start,
                    )
                } else {
                    (
                        LayoutTextAnchor::fractions(1.0, 0.5).expect("center-right fractions"),
                        TextAnchor::End,
                        PhysicalTextAlignment::End,
                    )
                }
            } else if outward_screen >= 0.0 {
                // Layout space is bottom-up (+Y is up): v = 1.0 places text center
                // at anchor_point.y + height/2, so the text sits ABOVE anchor_point.
                (
                    LayoutTextAnchor::fractions(0.5, 1.0).expect("above-anchor fractions"),
                    TextAnchor::Middle,
                    PhysicalTextAlignment::Center,
                )
            } else {
                // Layout space is bottom-up (-Y is down): v = 0.0 places text center
                // at anchor_point.y - height/2, so the text sits BELOW anchor_point.
                (
                    LayoutTextAnchor::fractions(0.5, 0.0).expect("below-anchor fractions"),
                    TextAnchor::Middle,
                    PhysicalTextAlignment::Center,
                )
            }
        }
    }
}

/// Measure and position prepared bar labels for either vertical or horizontal bars.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "single pass projects anchors, applies element overrides, clips explicit windows, and collects provenance"
)]
pub(crate) fn measure_bar_labels(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &TextRequestContext<'_, '_>,
    layout: &Layout,
    prepared: &PreparedBars,
    entities: &[BarEntity],
    bar_colors: &[(u8, u8, u8)],
    members: &[bar_data::result::BarMembers],
    horizontal: bool,
) -> std::result::Result<
    (
        Vec<BarLabelPayload>,
        Vec<crate::layout::DeferredAnnotationTextPlan>,
    ),
    PlanError,
> {
    let Some(spec) = chart.bar_labels_spec() else {
        return Ok((Vec::new(), Vec::new()));
    };
    let Some(prepared_labels) = &prepared.bar_labels else {
        return Ok((Vec::new(), Vec::new()));
    };
    let data = context.data()?;
    let panel: PixelRect = layout.projection.panel_box();
    let max_width = crate::layout::maximum_width_quanta(panel.width()).map_err(Error::from)?;
    let value_side = usize::from(!horizontal);
    let explicit_value_window = context.registered.raw_windows()[value_side].is_some();
    let value_range = if horizontal {
        layout.projection.x_range()
    } else {
        layout.projection.y_range()
    };
    let axis_screen_dir = if horizontal {
        if layout.projection.x_reversed() {
            -1.0
        } else {
            1.0
        }
    } else if layout.projection.y_reversed() {
        -1.0
    } else {
        1.0
    };
    let (win_lo, win_hi) = (
        value_range.0.min(value_range.1),
        value_range.0.max(value_range.1),
    );
    let facet_panel = context
        .registered
        .scope
        .numeric_owner
        .original_facet
        .as_ref()
        .map(|_| context.registered.scope.local_panel_path());

    // Capture DataRole::Text and DataRole::Padding domains once for pick provenance.
    let (text_domain, padding_domain) =
        if context.operation.pick_collector.is_some() && chart.primary_present_spec() {
            let owner = crate::orchestrator::science::primary(
                context.registered,
                &context.registered.scope.panel_path(),
            )?;
            let originals = chart.primary_layer_data(&owner.declaration());
            let find_domain = |role: DataRole| {
                originals
                    .iter()
                    .find(|v| v.info().role() == Some(role))
                    .and_then(|v| v.info().domains().first().cloned())
            };
            (find_domain(DataRole::Text), find_domain(DataRole::Padding))
        } else {
            (None, None)
        };

    let contrast = request.theme.text_contrast()?;
    let default_role = &request.theme.typography.annotations.point_layer_label;
    let eligible: Vec<usize> = (0..prepared_labels.labels.len()).collect();

    let mut payloads = Vec::new();
    let mut deferred = Vec::new();
    crate::data::source::reserve_source(&mut payloads, prepared_labels.labels.len())?;
    crate::data::source::reserve_source(&mut deferred, prepared_labels.labels.len())?;

    for (label_idx, label) in prepared_labels.labels.iter().enumerate() {
        crate::operation::check()?;
        let bar = &prepared.bars[label.bar_index];
        let entity = &entities[label.bar_index];
        let group = bar
            .hue_key
            .as_ref()
            .map(|key| GroupKey::single(key.raw_key().clone()));
        let observation = bar.observation(chart, data);
        let edit = bar_label_edit(
            chart,
            label.bar_index,
            observation,
            group.as_ref(),
            facet_panel.as_ref(),
        )?;
        if edit.visible == Some(false) {
            continue;
        }
        let unclipped = matches!(edit.clip, Some(DataClip::Visible));
        if explicit_value_window
            && !unclipped
            && (label.anchor_data < win_lo || label.anchor_data > win_hi)
        {
            continue;
        }
        let projection = layout.projection.for_mark_slot(bar.category_index);
        let (x_val, y_val) = if horizontal {
            (label.anchor_data, entity.center)
        } else {
            (entity.center, label.anchor_data)
        };
        let phys_x = projection.remap_axis_value(0, x_val)?;
        let phys_y = projection.remap_axis_value(1, y_val)?;
        let in_break = projection
            .x_breaks()
            .iter()
            .any(|b| b.contains_open(phys_x))
            || projection
                .y_breaks()
                .iter()
                .any(|b| b.contains_open(phys_y));
        if in_break {
            continue;
        }
        let (px, py) = projection.try_project(x_val, y_val)?;
        let outward_screen = label.outward_data * axis_screen_dir;
        let anchor_point = if horizontal {
            Point2D::new(px + outward_screen * label.padding_px, py)
        } else {
            Point2D::new(px, py + outward_screen * label.padding_px)
        };
        let (default_anchor_pt, default_text_anchor, default_align) =
            default_text_anchor_point(label.anchor_kind, horizontal, outward_screen);
        let base_role = if label.anchor_kind == BarLabelAnchor::Center
            && spec.get_color().is_none()
            && edit.text_color.is_none()
            && label.text.get_style().is_none()
        {
            let rgb = bar_colors
                .get(label.bar_index)
                .copied()
                .unwrap_or((128, 128, 128));
            contrast.select(crate::Color::rgb(rgb.0, rgb.1, rgb.2))
        } else {
            default_role
        };
        let (mut text, local_anchor) = build_effective_text(spec, label, &edit, base_role)?;
        if text.appearance(base_role).hidden() {
            continue;
        }
        let has_explicit_anchor = local_anchor.is_some()
            || text
                .get_layout()
                .is_some_and(|layout| layout.get_anchor().is_some());
        if !has_explicit_anchor {
            let mut layout_spec = text.get_layout().cloned().unwrap_or_default();
            layout_spec = layout_spec.anchor(default_anchor_pt);
            text.edit_layout(layout_spec);
        }
        let appearance = text.appearance(base_role);
        let alignment = text
            .get_layout()
            .and_then(crate::text::TextLayout::get_alignment)
            .map_or(default_align, PhysicalTextAlignment::from);
        let plan = crate::layout::fit::measured(
            crate::layout::text::request::measure_authored_occurrence(
                request,
                &text,
                appearance,
                max_width,
                alignment,
                "bar label",
                &context
                    .fit_scope()
                    .child(crate::layout::AddressRole::Annotation, label_idx)?,
                (label_idx, &eligible),
            ),
        )?;
        if plan.lines.is_empty() {
            continue;
        }
        let placed = PlacedText {
            placement: placement::resolve(
                PlannedTextPlacement::middle(anchor_point, default_text_anchor, 0.0),
                &plan,
                None,
            )?,
            plan: plan.clone(),
        };
        let base_member = members.get(label.bar_index);
        let member_rows = base_member.and_then(|m| m.rows.clone());
        let source_members = label_source_members(
            base_member,
            text_domain.as_ref(),
            label.text_slot,
            padding_domain.as_ref(),
            label.padding_slot,
        )?;
        deferred.push(crate::layout::DeferredAnnotationTextPlan::from_resolved(
            plan,
        ));
        let category_groups = context.registered.axes.groups(usize::from(horizontal));
        payloads.push(BarLabelPayload {
            bar_index: label.bar_index,
            group,
            observation,
            data_position: bar_label_pick_position(
                chart,
                data,
                category_groups,
                bar,
                label,
                horizontal,
            ),
            anchor_data: label.anchor_data,
            placed,
            unclipped,
            member_rows,
            source_members,
        });
    }

    Ok((payloads, deferred))
}

fn label_ink_bounds(
    labels: &[BarLabelPayload],
) -> std::result::Result<Option<crate::render::geometry::GeometryBox>, PlanError> {
    let mut ink = crate::render::geometry::GeometrySnapshot::new();
    for label in labels {
        if !label.unclipped {
            ink.text(label.placed.placement, &label.placed.plan, None)?;
        }
    }
    Ok(ink
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union))
}

/// Request an automatic value-axis expansion when measured bar labels extend
/// beyond the panel along the value axis, protecting default margins without
/// altering unlabeled plots or explicit axis windows.
pub(crate) fn automatic_label_domain_expansion(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    projection: &crate::layout::Projection,
    labels: &[BarLabelPayload],
    horizontal: bool,
) -> std::result::Result<[Option<crate::layout::interior::DomainExpansion>; 2], PlanError> {
    use crate::layout::interior::{ClearanceAxis, DomainExpansion};
    use crate::layout::AxisSide;

    let value_side = usize::from(!horizontal);
    if labels.is_empty()
        || registered.raw_windows()[value_side].is_some()
        || projection.has_custom_coordinates()
    {
        return Ok([None, None]);
    }
    let Some(bounds) = label_ink_bounds(labels)? else {
        return Ok([None, None]);
    };
    let panel = projection.panel_box();
    let (panel_start, panel_end, ink_min, ink_max, reversed, side, axis) = if horizontal {
        (
            panel.x0,
            panel.x1,
            bounds.left,
            bounds.right,
            projection.x_reversed(),
            AxisSide::Bottom,
            ClearanceAxis::X,
        )
    } else {
        // Layout coordinates are bottom-up: panel.y0 is bottom (low Y) and panel.y1 is top (high Y),
        // matching GeometryBox { bottom <= top }.
        (
            panel.y0,
            panel.y1,
            bounds.bottom,
            bounds.top,
            projection.y_reversed(),
            AxisSide::Left,
            ClearanceAxis::Y,
        )
    };
    let overflow_start = (panel_start - ink_min).max(0.0);
    let overflow_end = (ink_max - panel_end).max(0.0);
    if overflow_start <= 0.0 && overflow_end <= 0.0 {
        return Ok([None, None]);
    }
    let margin = 2.0;
    let pad_start = if overflow_start > 0.0 {
        overflow_start + margin
    } else {
        0.0
    };
    let pad_end = if overflow_end > 0.0 {
        overflow_end + margin
    } else {
        0.0
    };
    let (data_lo_pad, data_hi_pad) = if reversed {
        (pad_end, pad_start)
    } else {
        (pad_start, pad_end)
    };
    let panel_span = panel_end - panel_start;
    let available = panel_span - data_lo_pad - data_hi_pad;
    if !available.is_finite() || available <= 1.0 {
        return Ok([None, None]);
    }
    let mapping = projection.axis_mapping(side);
    let current = mapping.scaled_range;
    let span = current.1 - current.0;
    if !span.is_finite() || span <= 0.0 {
        return Ok([None, None]);
    }
    let scaled_lo = if data_lo_pad > 0.0 {
        current.0 - span * data_lo_pad / available
    } else {
        current.0
    };
    let scaled_hi = if data_hi_pad > 0.0 {
        current.1 + span * data_hi_pad / available
    } else {
        current.1
    };
    let original = [projection.x_range(), projection.y_range()][value_side];
    let limits = if mapping.scale.is_nonlinear() {
        (
            if scaled_lo < current.0 {
                mapping.scale.inverse(scaled_lo)?.min(original.0)
            } else {
                original.0
            },
            if scaled_hi > current.1 {
                mapping.scale.inverse(scaled_hi)?.max(original.1)
            } else {
                original.1
            },
        )
    } else {
        (original.0.min(scaled_lo), original.1.max(scaled_hi))
    };
    if !limits.0.is_finite() || !limits.1.is_finite() || limits == original {
        return Ok([None, None]);
    }
    let mut out = [None, None];
    out[value_side] = Some(DomainExpansion { axis, limits });
    Ok(out)
}

/// Emit one bar label with its full `ElementRole::DataLabel` picking metadata.
pub(crate) fn draw_bar_label(
    backend: &mut dyn crate::render::backend::Backend,
    label: &BarLabelPayload,
) -> Result<()> {
    let mut mark = PrimaryMarkTag::role(ElementRole::DataLabel).with_group(label.group.clone());
    if let Some((slot, id)) = label.observation {
        mark = mark.with_label_row(slot, id);
    } else {
        mark = mark.with_member(MemberKey::index([label.bar_index])?);
    }
    if let Some(rows) = &label.member_rows {
        mark.member_rows = Some(Arc::clone(rows));
    }
    if let Some(members) = &label.source_members {
        mark.source_members = Some(Arc::clone(members));
    }
    mark.data_pos.clone_from(&label.data_position);
    mark.draw_label(backend, &label.placed)
}
