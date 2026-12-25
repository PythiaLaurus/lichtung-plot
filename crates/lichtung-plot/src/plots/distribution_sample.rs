//! Shared strict observation sample for categorical distribution summaries.

use crate::alpha::{marks::ObservationAlpha, AlphaTarget, AlphaUnitKind, ResolvedAlpha};
use crate::Error;

use crate::data::PlotData;
use crate::plots::RawOverlay;

#[derive(Debug, Clone, Copy)]
pub(crate) struct DistributionObservation {
    pub(crate) alpha: ObservationAlpha,
    pub(crate) value: f64,
}

#[derive(Debug)]
pub(crate) struct DistributionGroup {
    pub(crate) label: String,
    pub(crate) group_label: Option<String>,
    pub(crate) hue_label: Option<String>,
    pub(crate) x_index: usize,
    pub(crate) group_index: usize,
    pub(crate) observations: Vec<DistributionObservation>,
    pub(crate) line_alpha: Option<ResolvedAlpha>,
    pub(crate) fill_alpha: Option<ResolvedAlpha>,
}

#[derive(Debug)]
pub(crate) struct DistributionSample {
    pub(crate) group_levels: Vec<String>,
    pub(crate) groups: Vec<DistributionGroup>,
}

impl DistributionSample {
    pub(super) fn convert_observations(
        &mut self,
        convert: &crate::units::Converter,
    ) -> crate::Result<()> {
        for observation in self
            .groups
            .iter_mut()
            .flat_map(|group| &mut group.observations)
        {
            crate::operation::check()?;
            observation.value = convert.convert(observation.value).map_err(|e| {
                e.with_prefix(&format!("observation slot {}", observation.alpha.slot))
            })?;
        }
        Ok(())
    }

    pub(crate) fn observes_hue(&self, hue: &str) -> bool {
        self.groups
            .iter()
            .any(|group| group.hue_label.as_deref() == Some(hue))
    }

    pub(crate) fn observed_hue_levels<'a>(
        &'a self,
        hues: impl Iterator<Item = &'a str> + 'a,
    ) -> impl Iterator<Item = &'a str> {
        hues.filter(|hue| self.observes_hue(hue))
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "ordered grouping admits nested source buffers"
)]
pub(crate) fn prepare_scoped(
    chart: &crate::builder::PlotDescription,
    data: PlotData<'_, '_>,
    family: &str,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(DistributionSample, Vec<String>, Vec<String>), Error> {
    let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
    let x_column = chart
        .x_col()
        .ok_or_else(|| Error::Data(format!("{family}: x column not set").into()))?;
    let y_column = chart
        .y_col()
        .ok_or_else(|| Error::Data(format!("{family}: y column not set").into()))?;
    let x_values = crate::data::strict_strings(data, x_column, family)?;
    let y_values = crate::data::strict_finite_f64(data, y_column, family)?;
    if x_values.len() != y_values.len() {
        return Err(Error::Data(format!("{family}: x/y length mismatch").into()));
    }
    let channels = crate::data::collective_channels(
        data,
        chart.group_col(),
        chart.hue_col(),
        Some(&x_values),
        family,
    )?;
    let mut x_levels = Vec::new();
    let mut x_level_keys: Vec<crate::data::RawKey> = Vec::new();
    let crate::data::DataColumn::Category(category_col) = data.column(x_column)? else {
        unreachable!("prepared distribution category")
    };
    let series_col = chart.legend_group_values();
    let group_levels = crate::data::source::collect_source(
        facet
            .and_then(|scope| scope.groups)
            .unwrap_or(&channels.group_levels)
            .iter()
            .map(|level| crate::data::source::copy_source_string(level)),
    )?;
    let hue_levels = crate::data::source::collect_source(
        facet
            .and_then(|scope| scope.hues)
            .unwrap_or(&channels.hue_levels)
            .iter()
            .map(|level| crate::data::source::copy_source_string(level)),
    )?;
    let mut group_level_keys: Vec<crate::data::RawKey> = Vec::new();
    if let Some(sv) = series_col {
        for slot in 0..sv.len() {
            if let Some(sk) = sv.key_at(slot) {
                if !group_level_keys.contains(&sk) {
                    group_level_keys.push(sk);
                }
            }
        }
    }
    let group_levels = if group_level_keys.len() > group_levels.len() {
        group_level_keys
            .iter()
            .map(crate::labels::format_raw_key_display)
            .collect()
    } else {
        group_levels
    };
    let mut groups: Vec<DistributionGroup> = Vec::new();
    let mut group_keys: Vec<(crate::data::RawKey, Option<crate::data::RawKey>)> = Vec::new();
    for (row, (label, value)) in x_values.into_iter().zip(y_values).enumerate() {
        let slot = data.row_index(row);
        let cat_key = category_col
            .key_at(slot)
            .unwrap_or_else(|| crate::data::RawKey::from(label.as_str()));
        let x_index = if let Some(idx) = x_level_keys.iter().position(|k| k == &cat_key) {
            idx
        } else {
            let idx = x_levels.len();
            crate::data::source::reserve_source(&mut x_levels, 1)?;
            x_levels.push(crate::data::source::copy_source_string(&label)?);
            x_level_keys.push(cat_key.clone());
            idx
        };
        let group_label = channels
            .groups
            .as_ref()
            .map(|values| crate::data::source::copy_source_string(&values[row]))
            .transpose()?;
        let series_key = group_label.as_ref().map(|gl| {
            series_col
                .and_then(|sv| sv.key_at(slot))
                .unwrap_or_else(|| crate::data::RawKey::from(gl.as_str()))
        });
        let hue_label = channels
            .hues
            .as_ref()
            .map(|values| crate::data::source::copy_source_string(&values[row]))
            .transpose()?;

        if let Some(pos) = group_keys
            .iter()
            .position(|(ck, sk)| ck == &cat_key && sk == &series_key)
        {
            let group = &mut groups[pos];
            crate::data::source::reserve_source(&mut group.observations, 1)?;
            group.observations.push(DistributionObservation {
                alpha: ObservationAlpha::resolve(data, &alpha, row)?,
                value,
            });
            continue;
        }

        let group_index = if let Some(sk) = &series_key {
            group_level_keys
                .iter()
                .position(|k| k == sk)
                .or_else(|| {
                    group_label
                        .as_ref()
                        .and_then(|g| group_levels.iter().position(|level| level == g))
                })
                .unwrap_or(0)
        } else {
            0
        };
        if let Some(hue) = &hue_label {
            if !hue_levels.iter().any(|level| level == hue) {
                return Err(Error::Data(
                    format!("{family}: hue {hue:?} is absent from the resolved domain").into(),
                ));
            }
        }
        let mut observations = Vec::new();
        crate::data::source::reserve_source(&mut observations, 1)?;
        observations.push(DistributionObservation {
            alpha: ObservationAlpha::resolve(data, &alpha, row)?,
            value,
        });
        crate::data::source::reserve_source(&mut groups, 1)?;
        group_keys.push((cat_key, series_key));
        groups.push(DistributionGroup {
            label,
            group_label,
            hue_label,
            x_index,
            group_index,
            observations,
            line_alpha: None,
            fill_alpha: None,
        });
    }
    if groups.is_empty() {
        return Err(Error::Data(format!("{family}: no groups").into()));
    }
    let crate::data::DataColumn::Category(category) = data.column(x_column)? else {
        unreachable!("prepared distribution category")
    };
    let series_values = chart.legend_group_values();
    let mut fields = Vec::new();
    crate::data::source::reserve_source(&mut fields, 2)?;
    fields.push(category.original_field());
    fields.extend(series_values.map(crate::CategoryValues::original_field));
    let line_alpha = chart.prepare_scoped_alpha(
        AlphaTarget::Line,
        AlphaUnitKind::Aggregate,
        &fields,
        data.facet_selector()?,
    )?;
    let fill_alpha = chart.prepare_scoped_alpha(
        AlphaTarget::Fill,
        AlphaUnitKind::Aggregate,
        &fields,
        data.facet_selector()?,
    )?;
    for group in &mut groups {
        let key = (category, group.label.as_str());
        let series = series_values.zip(group.group_label.as_deref());
        group.line_alpha = line_alpha.aggregate(key, series)?;
        group.fill_alpha = fill_alpha.aggregate(key, series)?;
    }
    Ok((
        DistributionSample {
            group_levels,
            groups,
        },
        x_levels,
        hue_levels,
    ))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "validated category counts are bounded by native input and rendering limits"
)]
pub(crate) fn group_center(slot: usize, group: usize, count: usize) -> f64 {
    let center = slot as f64 + 0.5;
    if count == 0 {
        center
    } else {
        center + ((group as f64 + 0.5) / count as f64 - 0.5) * 0.72
    }
}

pub(crate) fn center(group: &DistributionGroup, group_count: usize) -> f64 {
    group_center(group.x_index, group.group_index, group_count)
}

pub(crate) fn overlay_x(
    overlay: RawOverlay,
    center: f64,
    effective_width: f64,
    source_row: usize,
) -> f64 {
    if overlay != RawOverlay::Jittered {
        return center;
    }
    let unit = source_row_unit(source_row);
    center + (unit * 2.0 - 1.0) * effective_width * 0.20
}

pub(crate) fn source_row_unit(source_row: usize) -> f64 {
    super::position::unit(source_row, 0, 0)
}
