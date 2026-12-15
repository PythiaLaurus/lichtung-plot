//! Frozen panel projection metadata and typed scientific coordinate resolution.

use crate::builder::PlotDescription;
use crate::coordinates::time::PreparedTemporalAxis;
use crate::coordinates::DataCoordinate;
use crate::data::source::reserve_source;
use crate::data::RawKey;
use crate::layout::Layout;
use crate::orchestrator::registration::{FamilyRef, PlotRegistration, PreparedCategorySource};
use crate::plots::bar_data::BarMode;
use crate::text::position::DataValue;
use crate::{Error, Result};

/// Captured per-axis scientific projection metadata for one frozen panel.
#[derive(Debug, Clone, Default)]
pub(crate) struct PanelProjectionMetadata {
    pub(crate) temporal: [Option<PreparedTemporalAxis>; 2],
    pub(crate) categories: [Option<CategoryProjectionMetadata>; 2],
}

/// Ordered categorical key centers and optional positioned-series geometry.
#[derive(Debug, Clone)]
pub(crate) struct CategoryProjectionMetadata {
    pub(crate) positions: Vec<(RawKey, f64)>,
    pub(crate) series: CategorySeriesProjection,
}

/// Positioned series geometry retained without the source table.
#[derive(Debug, Clone, Default)]
pub(crate) enum CategorySeriesProjection {
    #[default]
    Unsupported,
    Bars {
        series: Vec<RawKey>,
        mode: BarMode,
        group_span: f64,
    },
    Distribution {
        groups: Vec<(RawKey, RawKey, f64)>,
    },
}

impl PanelProjectionMetadata {
    /// Capture the panel's actual temporal and categorical axis metadata once.
    pub(crate) fn capture(registered: &PlotRegistration<'_>, layout: &Layout) -> Result<Self> {
        crate::operation::checkpoint()?;
        let mut metadata = Self::default();
        let Some(axes_owner) = registered.axes.coordinate() else {
            return Ok(metadata);
        };
        let srcs = axes_owner.sources();
        for (side, source) in srcs.iter().enumerate() {
            crate::operation::checkpoint()?;
            metadata.temporal[side].clone_from(&source.temporal);
            let Some(categories) = &source.categories else {
                continue;
            };
            let measured_ticks = if side == 0 {
                &layout.x_axis.ticks
            } else {
                &layout.y_axis.ticks
            };
            let mut positions = Vec::new();
            let count =
                categories
                    .keys
                    .len()
                    .min(if measured_ticks.len() == categories.raw.len() {
                        measured_ticks.len()
                    } else {
                        categories.ticks.len()
                    });
            reserve_source(&mut positions, count)?;
            for index in 0..count {
                crate::operation::check()?;
                let position = if measured_ticks.len() == categories.raw.len() {
                    measured_ticks[index].position
                } else {
                    categories.ticks[index].position
                };
                positions.push((categories.keys[index].clone(), position));
            }
            let series = capture_series(registered, side, categories)?;
            metadata.categories[side] = Some(CategoryProjectionMetadata { positions, series });
        }
        Ok(metadata)
    }

    /// Resolve one typed data coordinate to the display coordinate projected by the panel.
    pub(crate) fn resolve_side(
        &self,
        side: usize,
        coordinate: &DataCoordinate,
        axis_name: &str,
    ) -> Result<Option<f64>> {
        if let Some(temporal) = &self.temporal[side] {
            let raw = match (&coordinate.0, temporal.kind) {
                (DataValue::Date(value), crate::coordinates::time::TemporalKind::Date) => {
                    i128::from(value.days_since_epoch())
                }
                (DataValue::Instant(value), crate::coordinates::time::TemporalKind::Instant) => {
                    value.unix_ns()
                }
                (DataValue::Duration(value), crate::coordinates::time::TemporalKind::Duration) => {
                    value.nanoseconds()
                }
                _ => {
                    return Err(Error::Data(
                        format!(
                            "project {axis_name}: expected {} coordinate matching the actual temporal axis",
                            temporal.kind.label()
                        )
                        .into(),
                    ));
                }
            };
            return temporal.to_display(raw).map(Some);
        }
        if let Some(categories) = &self.categories[side] {
            return match &coordinate.0 {
                DataValue::Category(key) => {
                    for (candidate, position) in &categories.positions {
                        crate::operation::check()?;
                        if candidate == key.as_ref() {
                            return Ok(Some(*position));
                        }
                    }
                    Ok(None)
                }
                DataValue::Series(pair) => {
                    categories.resolve_series(&pair.0, &pair.1).map(Some)
                }
                _ => Err(Error::Data(
                    format!(
                        "project {axis_name}: expected categorical key coordinate matching the actual axis"
                    )
                    .into(),
                )),
            };
        }
        match &coordinate.0 {
            DataValue::Numeric(value) => Ok(Some(value.get())),
            _ => Err(Error::Data(
                format!(
                    "project {axis_name}: expected finite numeric coordinate matching the actual axis"
                )
                .into(),
            )),
        }
    }
}

impl CategoryProjectionMetadata {
    fn resolve_series(&self, category: &RawKey, series_key: &RawKey) -> Result<f64> {
        let mut category_index = None;
        for (index, (candidate, _)) in self.positions.iter().enumerate() {
            crate::operation::check()?;
            if candidate == category {
                category_index = Some(index);
                break;
            }
        }
        let Some(category_index) = category_index else {
            return Err(Error::Data(
                "projected category-series coordinate references an absent category".into(),
            ));
        };
        match &self.series {
            CategorySeriesProjection::Unsupported => Err(Error::Data(
                "category-series projected placement requires positioned series on the actual axis"
                    .into(),
            )),
            CategorySeriesProjection::Bars {
                series,
                mode,
                group_span,
            } => {
                let series_index = series.iter().position(|candidate| candidate == series_key);
                let Some(series_index) = series_index else {
                    return Err(Error::Data(
                        "projected category-series coordinate references an absent series".into(),
                    ));
                };
                Ok(crate::plots::bar_data::category_center(
                    category_index,
                    Some(series_index),
                    series.len(),
                    *mode,
                    *group_span,
                ))
            }
            CategorySeriesProjection::Distribution { groups } => {
                for (category_key, series_candidate, position) in groups {
                    crate::operation::check()?;
                    if category_key == category && series_candidate == series_key {
                        return Ok(*position);
                    }
                }
                Err(Error::Data(
                    "projected category-series coordinate is absent from the actual distribution"
                        .into(),
                ))
            }
        }
    }
}

fn capture_series(
    registered: &PlotRegistration<'_>,
    side: usize,
    categories: &PreparedCategorySource,
) -> Result<CategorySeriesProjection> {
    match registered.family.as_ref() {
        FamilyRef::Bars { mode, marks, .. } => {
            let series = series_level_keys(registered.source, &marks.series)?;
            let group_span = registered
                .appearance
                .marks
                .get_extents()
                .get_categories()
                .group_span(side == 1);
            Ok(CategorySeriesProjection::Bars {
                series,
                mode,
                group_span,
            })
        }
        FamilyRef::Distribution { marks, .. } => {
            let Some((groups, group_count)) = marks.projection_groups() else {
                return Ok(CategorySeriesProjection::Unsupported);
            };
            let values = registered.source.legend_group_values();
            let level_keys = values.map(crate::CategoryValues::level_keys).transpose()?;
            let labels = registered.source.get_labels();
            let mut recorded = Vec::new();
            reserve_source(&mut recorded, groups.len())?;
            for group in groups {
                crate::operation::check()?;
                let Some(series_token) = group.group_label.as_deref() else {
                    continue;
                };
                let Some(category_index) =
                    categories.raw.iter().position(|raw| raw == &group.label)
                else {
                    continue;
                };
                let Some(category_key) = categories.keys.get(category_index) else {
                    continue;
                };
                let series_key =
                    resolve_series_token(values, level_keys.as_deref(), labels, series_token);
                let position = crate::plots::distribution_sample::center(group, group_count);
                recorded.push((category_key.clone(), series_key, position));
            }
            Ok(CategorySeriesProjection::Distribution { groups: recorded })
        }
        _ => Ok(CategorySeriesProjection::Unsupported),
    }
}

fn series_level_keys(source: &PlotDescription, tokens: &[String]) -> Result<Vec<RawKey>> {
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let values = source.legend_group_values();
    let level_keys = values.map(crate::CategoryValues::level_keys).transpose()?;
    let labels = source.get_labels();
    let mut keys = Vec::new();
    reserve_source(&mut keys, tokens.len())?;
    for token in tokens {
        crate::operation::check()?;
        keys.push(resolve_series_token(
            values,
            level_keys.as_deref(),
            labels,
            token,
        ));
    }
    Ok(keys)
}

fn resolve_series_token(
    values: Option<&crate::CategoryValues>,
    level_keys: Option<&[RawKey]>,
    labels: &crate::formatting::Labels,
    token: &str,
) -> RawKey {
    if let (Some(values), Some(level_keys)) = (values, level_keys) {
        if let Some(index) = values.levels().iter().position(|level| level == token) {
            if let Some(key) = level_keys.get(index) {
                return key.clone();
            }
        }
    }
    labels
        .captured_identity(token)
        .map_or_else(|| RawKey::from(token), |(key, _)| key.clone())
}
