//! Frozen panel projection metadata and typed scientific coordinate resolution.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::coordinates::time::PreparedTemporalAxis;
use crate::coordinates::{
    AxisInterval, AxisRef, AxisScale, DataCoordinate, ProjectionTransformId, UnitTransform,
};
use crate::data::source::{reserve_source, source_arc};
use crate::data::RawKey;
use crate::layout::panel::BorrowedAxisMapping;
use crate::layout::Layout;
use crate::orchestrator::registration::{FamilyRef, PlotRegistration};
use crate::plots::bar_data::BarMode;
use crate::text::position::DataValue;
use crate::{Error, Result};

/// Compact frozen mapping for one declared secondary axis of a winning panel.
#[derive(Debug)]
pub(crate) struct CapturedSecondaryAxis {
    pub(crate) axis: AxisRef,
    pub(crate) projection: CapturedSecondaryProjection,
}

/// Frozen secondary-axis transform and mapping metadata, without source tables.
#[derive(Debug)]
pub(crate) enum CapturedSecondaryProjection {
    Converted {
        transform: UnitTransform,
    },
    Independent {
        scale: AxisScale,
        mapping: BorrowedAxisMapping,
        breaks: Vec<AxisInterval>,
        temporal: Option<PreparedTemporalAxis>,
    },
}

/// Captured per-axis scientific projection metadata for one frozen panel.
#[derive(Debug, Default)]
pub(crate) struct PanelProjectionMetadata {
    pub(crate) temporal: [Option<PreparedTemporalAxis>; 2],
    pub(crate) categories: [Option<CategoryProjectionMetadata>; 2],
    pub(crate) primary: [Option<crate::layout::panel::FrozenPrimaryAxis>; 2],
    pub(crate) secondary: Arc<Vec<CapturedSecondaryAxis>>,
}

/// Ordered categorical key centers and optional positioned-series geometry.
#[derive(Debug)]
pub(crate) struct CategoryProjectionMetadata {
    pub(crate) positions: Vec<(RawKey, f64)>,
    index: HashMap<RawKey, usize>,
    series: CategorySeriesProjection,
}

/// Positioned series geometry retained without the source table.
#[derive(Debug, Default)]
pub(crate) enum CategorySeriesProjection {
    #[default]
    Unsupported,
    Bars {
        series_index: HashMap<RawKey, usize>,
        series_count: usize,
        mode: BarMode,
        group_span: f64,
    },
    Distribution {
        centers: HashMap<usize, HashMap<RawKey, f64>>,
    },
}

fn reserve_map<K: Eq + std::hash::Hash, V>(
    map: &mut HashMap<K, V>,
    additional: usize,
    what: &str,
) -> Result<()> {
    crate::operation::check()?;
    map.try_reserve(additional)
        .map_err(|error| Error::Render(format!("{what} storage: {error}").into()))
}

fn capture_frozen_primary_axis(
    registered: &PlotRegistration<'_>,
    layout: &Layout,
    axes_owner: &crate::orchestrator::registration::PreparedAxesOwner,
    side: usize,
    scaled: Option<&crate::layout::panel::AxisScaledCapture>,
) -> Result<crate::layout::panel::FrozenPrimaryAxis> {
    crate::operation::checkpoint()?;
    let axis_side = if side == 0 {
        crate::layout::AxisSide::Bottom
    } else {
        crate::layout::AxisSide::Left
    };
    let nonlinear = !layout.projection.axis_mapping(axis_side).scale.is_linear();
    let major_scaled = scaled
        .filter(|capture| nonlinear && !capture.major.is_empty())
        .map(|capture| crate::data::source::collect_source(capture.major.iter().copied().map(Ok)))
        .transpose()?;
    let minor_scaled = scaled
        .filter(|capture| nonlinear && !capture.minor.is_empty())
        .map(|capture| crate::data::source::collect_source(capture.minor.iter().copied().map(Ok)))
        .transpose()?;
    let source_axis = if side == 0 {
        &layout.x_axis
    } else {
        &layout.y_axis
    };
    let source = &axes_owner.sources()[side];
    let (spec, _) = registered.effective_ticks(side);
    Ok(crate::layout::panel::FrozenPrimaryAxis {
        mapping: layout.projection.borrowed_mapping(axis_side),
        category_count: layout.projection.category_counts()[side],
        nonlinear,
        minor_supported: source.temporal.is_none()
            && source.categories.is_none()
            && spec.minor_ticks.is_enabled(),
        minor_has_format: spec.minor_ticks.get_format().is_some(),
        axis: source_axis.frozen_copy()?,
        major_scaled,
        minor_scaled,
    })
}

impl PanelProjectionMetadata {
    /// Shared metadata for panels without temporal or categorical primary axes.
    pub(crate) fn empty() -> Arc<Self> {
        static EMPTY: OnceLock<Arc<PanelProjectionMetadata>> = OnceLock::new();
        Arc::clone(EMPTY.get_or_init(|| Arc::new(Self::default())))
    }

    /// Capture the panel's actual primary, temporal, categorical and secondary
    /// axis metadata once without retaining supplier callbacks or picking data.
    pub(crate) fn capture(
        registered: &PlotRegistration<'_>,
        layout: &Layout,
        secondary: Option<Arc<Vec<CapturedSecondaryAxis>>>,
        primary_scaled: &[Option<crate::layout::panel::AxisScaledCapture>; 2],
    ) -> Result<Arc<Self>> {
        crate::operation::checkpoint()?;
        let mut metadata = Self {
            secondary: secondary.unwrap_or_default(),
            ..Self::default()
        };
        let Some(axes_owner) = registered.axes.coordinate() else {
            return if metadata.secondary.is_empty() {
                Ok(Self::empty())
            } else {
                source_arc(metadata)
            };
        };
        let capture_primary = !registered.source.has_facets()
            && registered.source.coordinates_spec().is_cartesian()
            && crate::layout::interior::InteriorRoute::classify(registered.source.kind())
                .is_coordinate()
            && !layout.projection.has_custom_coordinates();
        if capture_primary {
            for (side, scaled) in primary_scaled.iter().enumerate() {
                metadata.primary[side] = Some(capture_frozen_primary_axis(
                    registered,
                    layout,
                    axes_owner,
                    side,
                    scaled.as_ref(),
                )?);
            }
        }
        let sources = axes_owner.sources();
        if sources
            .iter()
            .all(|source| source.temporal.is_none() && source.categories.is_none())
            && metadata.secondary.is_empty()
            && metadata.primary.iter().all(Option::is_none)
        {
            crate::operation::checkpoint()?;
            return Ok(Self::empty());
        }
        for (side, source) in sources.iter().enumerate() {
            crate::operation::checkpoint()?;
            if source.temporal.is_some() {
                metadata.temporal[side].clone_from(&source.temporal);
            }
            let Some(categories) = &source.categories else {
                continue;
            };
            let measured_ticks = if side == 0 {
                &layout.x_axis.ticks
            } else {
                &layout.y_axis.ticks
            };
            let count = categories.keys.len();
            if categories.raw.len() != count
                || (measured_ticks.len() != count && categories.ticks.len() != count)
            {
                return Err(Error::Render(
                    "native category projection metadata is not aligned".into(),
                ));
            }
            let mut positions = Vec::new();
            reserve_source(&mut positions, count)?;
            let mut index = HashMap::new();
            reserve_map(&mut index, count, "projected category index")?;
            let use_measured = measured_ticks.len() == count;
            for (slot, key) in categories.keys.iter().enumerate() {
                crate::operation::check()?;
                let position = if use_measured {
                    measured_ticks[slot].position
                } else {
                    categories.ticks[slot].position
                };
                let key = key.clone();
                index.entry(key.clone()).or_insert(slot);
                positions.push((key, position));
            }
            let series = capture_series(registered, side, count)?;
            metadata.categories[side] = Some(CategoryProjectionMetadata {
                positions,
                index,
                series,
            });
        }
        source_arc(metadata)
    }

    /// Borrow one frozen primary axis captured for finalized `Axis::from_panel`.
    pub(crate) fn primary_axis(
        &self,
        side: usize,
    ) -> Option<&crate::layout::panel::FrozenPrimaryAxis> {
        self.primary.get(side).and_then(Option::as_ref)
    }

    /// Lazily yield custom transform identities referenced by selected secondary axes.
    pub(crate) fn custom_transform_ids(&self) -> impl Iterator<Item = &ProjectionTransformId> + '_ {
        self.secondary
            .iter()
            .filter_map(|entry| match &entry.projection {
                CapturedSecondaryProjection::Converted { transform } => {
                    transform.transform_identity()
                }
                CapturedSecondaryProjection::Independent { scale, .. } => {
                    scale.transform_identity()
                }
            })
    }

    /// Resolve one typed data coordinate to the display coordinate projected by the panel.
    pub(crate) fn resolve_side(
        &self,
        side: usize,
        coordinate: &DataCoordinate,
        axis_name: &str,
    ) -> Result<Option<f64>> {
        crate::operation::check()?;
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
                    crate::operation::check()?;
                    Ok(categories
                        .index
                        .get(&**key)
                        .and_then(|&slot| categories.positions.get(slot))
                        .map(|&(_, position)| position))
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
    pub(crate) fn contains_key(&self, key: &RawKey) -> bool {
        self.index.contains_key(key)
    }

    fn resolve_series(&self, category: &RawKey, series_key: &RawKey) -> Result<f64> {
        crate::operation::check()?;
        let Some(&category_index) = self.index.get(category) else {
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
                series_index,
                series_count,
                mode,
                group_span,
            } => {
                let Some(&series_index) = series_index.get(series_key) else {
                    return Err(Error::Data(
                        "projected category-series coordinate references an absent series".into(),
                    ));
                };
                Ok(crate::plots::bar_data::category_center(
                    category_index,
                    Some(series_index),
                    *series_count,
                    *mode,
                    *group_span,
                ))
            }
            CategorySeriesProjection::Distribution { centers } => centers
                .get(&category_index)
                .and_then(|by_series| by_series.get(series_key))
                .copied()
                .ok_or_else(|| {
                    Error::Data(
                        "projected category-series coordinate is absent from the actual distribution"
                            .into(),
                    )
                }),
        }
    }
}

fn capture_series(
    registered: &PlotRegistration<'_>,
    side: usize,
    category_count: usize,
) -> Result<CategorySeriesProjection> {
    match registered.family.as_ref() {
        FamilyRef::Bars { mode, marks, .. } => {
            let keys = crate::significance::series_keys(registered.source, &marks.series)?;
            let series_count = marks.series.len();
            if keys.len() != series_count {
                return Err(Error::Render(
                    "prepared bar series keys are not aligned".into(),
                ));
            }
            let mut series_index = HashMap::new();
            reserve_map(
                &mut series_index,
                series_count,
                "projected bar series index",
            )?;
            for (index, key) in keys.into_iter().enumerate() {
                crate::operation::check()?;
                if series_index.insert(key, index).is_some() {
                    return Err(Error::Data(
                        "projected bar series contains duplicate original keys".into(),
                    ));
                }
            }
            let group_span = registered
                .appearance
                .marks
                .get_extents()
                .get_categories()
                .group_span(side == 1);
            Ok(CategorySeriesProjection::Bars {
                series_index,
                series_count,
                mode,
                group_span,
            })
        }
        FamilyRef::Distribution { marks, .. } => {
            let Some((groups, group_levels)) = marks.projection_groups() else {
                return Ok(CategorySeriesProjection::Unsupported);
            };
            let group_count = group_levels.len();
            let series_keys = crate::significance::series_keys(registered.source, group_levels)?;
            let mut centers: HashMap<usize, HashMap<RawKey, f64>> = HashMap::new();
            reserve_map(
                &mut centers,
                groups.len().min(category_count),
                "distribution projected category index",
            )?;
            for group in groups {
                crate::operation::check()?;
                let Some(series_token) = group.group_label.as_deref() else {
                    continue;
                };
                if group.x_index >= category_count {
                    return Err(Error::Data(
                        format!(
                            "distribution category {:?} has no original projection key",
                            group.label
                        )
                        .into(),
                    ));
                }
                let Some(level) = group_levels.get(group.group_index) else {
                    return Err(Error::Data(
                        format!("distribution series {series_token:?} has no original key").into(),
                    ));
                };
                if level.as_str() != series_token {
                    return Err(Error::Render(
                        "prepared distribution series metadata is not aligned".into(),
                    ));
                }
                let Some(series_key) = series_keys.get(group.group_index) else {
                    return Err(Error::Data(
                        format!("distribution series {series_token:?} has no original key").into(),
                    ));
                };
                let position = crate::plots::distribution_sample::center(group, group_count);
                let by_series = centers.entry(group.x_index).or_default();
                reserve_map(by_series, 1, "distribution projected series index")?;
                if by_series.insert(series_key.clone(), position).is_some() {
                    return Err(Error::Data(
                        "distribution projected series contains duplicate original keys".into(),
                    ));
                }
            }
            Ok(CategorySeriesProjection::Distribution { centers })
        }
        _ => Ok(CategorySeriesProjection::Unsupported),
    }
}
