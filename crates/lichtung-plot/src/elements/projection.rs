//! Frozen panel projection metadata and typed scientific coordinate resolution.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::coordinates::time::PreparedTemporalAxis;
use crate::coordinates::{
    AxisInterval, AxisRef, AxisScale, DataCoordinate, ProjectionTransformId, UnitTransform,
};
use crate::data::source::{collect_source, reserve_source, source_arc};
use crate::data::RawKey;
use crate::elements::drawn::{CapturedPanelProjection, PanelAxisKind};
use crate::layout::panel::{BorrowedAxisMapping, FrozenAxis};
use crate::layout::{FrozenProjectionAxis, Layout, Projection};
use crate::orchestrator::registration::{FamilyRef, PlotRegistration};
use crate::text::position::DataValue;
use crate::{Error, Result};

/// Compact frozen mapping for one declared secondary axis of a winning panel.
#[derive(Debug)]
pub(crate) struct CapturedSecondaryAxis {
    pub(crate) axis: AxisRef,
    pub(crate) projection: CapturedSecondaryProjection,
    pub(crate) frozen: FrozenAxis,
    pub(crate) borrowable: bool,
}

/// Frozen secondary-axis transform and mapping metadata, without source tables.
#[derive(Debug)]
pub(crate) enum CapturedSecondaryProjection {
    Converted {
        transform: UnitTransform,
        domain: (f64, f64),
    },
    Independent {
        range: (f64, f64),
        scale: AxisScale,
        mapping: BorrowedAxisMapping,
        breaks: Vec<AxisInterval>,
        temporal: Option<PreparedTemporalAxis>,
    },
}

/// Effective frozen behavior of one selected content axis.
#[derive(Clone, Copy)]
pub(crate) enum SelectedAxisBehavior<'a> {
    Primary,
    Independent {
        range: (f64, f64),
        scale: &'a AxisScale,
        mapping: &'a BorrowedAxisMapping,
        breaks: &'a [AxisInterval],
    },
    Converted {
        transform: &'a UnitTransform,
        domain: (f64, f64),
    },
}

/// One resolved content-provider axis and its frozen metadata.
pub(crate) struct SelectedPanelAxis<'a> {
    pub(crate) axis: AxisRef,
    pub(crate) kind: PanelAxisKind,
    pub(crate) temporal: Option<&'a PreparedTemporalAxis>,
    pub(crate) categories: Option<&'a CategoryProjectionMetadata>,
    pub(crate) behavior: SelectedAxisBehavior<'a>,
}

/// Resolved x/y content-provider axes from one captured scientific panel.
pub(crate) struct SelectedPanelAxes<'a> {
    pub(crate) axes: [SelectedPanelAxis<'a>; 2],
}

impl<'a> SelectedPanelAxes<'a> {
    pub(crate) fn temporal_axes(&self) -> [Option<&'a PreparedTemporalAxis>; 2] {
        [self.axes[0].temporal, self.axes[1].temporal]
    }

    pub(crate) fn host_categories(
        &self,
    ) -> [Option<&'a crate::coordinates::space::HostCategoryMap>; 2] {
        [
            self.axes[0]
                .categories
                .map(|categories| categories.positions.as_slice()),
            self.axes[1]
                .categories
                .map(|categories| categories.positions.as_slice()),
        ]
    }

    pub(crate) fn frame_default_axes(&self) -> [Option<&AxisRef>; 2] {
        [
            matches!(self.axes[0].axis, AxisRef::Secondary { .. }).then_some(&self.axes[0].axis),
            matches!(self.axes[1].axis, AxisRef::Secondary { .. }).then_some(&self.axes[1].axis),
        ]
    }

    pub(crate) fn effective_projection(&self, primary: &Projection) -> Result<Projection> {
        if matches!(self.axes[0].behavior, SelectedAxisBehavior::Primary)
            && matches!(self.axes[1].behavior, SelectedAxisBehavior::Primary)
        {
            return Ok(primary.clone());
        }
        let x = self.frozen_axis_input(0, primary)?;
        let y = self.frozen_axis_input(1, primary)?;
        Ok(primary.with_frozen_axes(x, y))
    }

    fn frozen_axis_input(&self, side: usize, primary: &Projection) -> Result<FrozenProjectionAxis> {
        let primary_side = if side == 0 {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        };
        match self.axes[side].behavior {
            SelectedAxisBehavior::Primary => Ok(primary.frozen_axis_input(primary_side)),
            SelectedAxisBehavior::Independent {
                range,
                scale,
                mapping,
                breaks,
            } => Ok(FrozenProjectionAxis {
                range,
                scale: scale.clone(),
                scaled_range: mapping.scaled_range,
                reversed: mapping.reversed,
                breaks: breaks.to_vec(),
                break_map: mapping.map.clone(),
                category_count: None,
            }),
            SelectedAxisBehavior::Converted { transform, domain } => {
                let base = primary.frozen_axis_input(primary_side);
                converted_axis_input(base, transform, domain)
            }
        }
    }
}

pub(crate) fn converted_axis_input(
    base: FrozenProjectionAxis,
    transform: &UnitTransform,
    domain: (f64, f64),
) -> Result<FrozenProjectionAxis> {
    let mut transformed = Vec::new();
    reserve_source(&mut transformed, base.breaks.len())?;
    for interval in &base.breaks {
        crate::operation::check()?;
        let a = transform.forward(interval.lower())?;
        let b = transform.forward(interval.upper())?;
        let (lower, upper) = if a <= b { (a, b) } else { (b, a) };
        transformed.push(AxisInterval::open(lower, upper)?);
    }
    let transformed = crate::coordinates::scale::normalize_breaks(&transformed, "converted axis")?;
    let FrozenProjectionAxis {
        scaled_range,
        reversed,
        break_map,
        scale: primary_scale,
        ..
    } = base;
    let inv_transform = transform.clone();
    let fwd_transform = transform.clone();
    let primary_fwd = primary_scale.clone();
    let primary_inv = primary_scale;
    let scale = AxisScale::function(
        move |value| {
            let primary = inv_transform.inverse(value)?;
            primary_fwd.forward(primary)
        },
        move |scaled| {
            let primary = primary_inv.inverse(scaled)?;
            fwd_transform.forward(primary)
        },
    );
    Ok(FrozenProjectionAxis {
        range: domain,
        scale,
        scaled_range,
        reversed,
        breaks: transformed,
        break_map,
        category_count: None,
    })
}

impl CapturedPanelProjection {
    /// Resolve one optional content axis against this frozen panel's actual
    /// primary and secondary metadata without evaluating callbacks.
    pub(crate) fn resolve_axis(
        &self,
        side: usize,
        selected: Option<&AxisRef>,
    ) -> Result<SelectedPanelAxis<'_>> {
        let (primary, name) = if side == 0 {
            (AxisRef::X, "x-axis")
        } else {
            (AxisRef::Y, "y-axis")
        };
        let axis = selected.cloned().unwrap_or(primary.clone());
        match &axis {
            AxisRef::Floating(_) => Err(Error::Data(
                format!("content {name} requires a scientific axis, not a floating axis").into(),
            )),
            AxisRef::X | AxisRef::Y => {
                if axis != primary {
                    return Err(Error::Data(
                        format!("content {name} has the wrong orientation for {axis:?}").into(),
                    ));
                }
                Ok(SelectedPanelAxis {
                    axis,
                    kind: self.axis_kinds[side],
                    temporal: self.metadata.temporal[side].as_ref(),
                    categories: self.metadata.categories[side].as_ref(),
                    behavior: SelectedAxisBehavior::Primary,
                })
            }
            AxisRef::Secondary { side: sec_side, .. } => {
                if sec_side.is_horizontal() != (side == 0) {
                    return Err(Error::Data(
                        format!("content {name} has the wrong orientation for {axis:?}").into(),
                    ));
                }
                let entry = self
                    .metadata
                    .secondary
                    .iter()
                    .find(|entry| entry.axis == axis)
                    .ok_or_else(|| {
                        Error::Data(
                            format!(
                                "panel {:?} has no frozen secondary {name} {axis:?}",
                                self.panel
                            )
                            .into(),
                        )
                    })?;
                match &entry.projection {
                    CapturedSecondaryProjection::Converted { transform, domain } => {
                        if matches!(
                            self.axis_kinds[side],
                            PanelAxisKind::Categorical | PanelAxisKind::Unprojected
                        ) {
                            return Err(Error::Data(
                                format!(
                                    "panel {:?} cannot select converted {name} {axis:?} on a non-continuous primary axis",
                                    self.panel
                                )
                                .into(),
                            ));
                        }
                        Ok(SelectedPanelAxis {
                            axis,
                            kind: PanelAxisKind::Numeric,
                            temporal: None,
                            categories: None,
                            behavior: SelectedAxisBehavior::Converted {
                                transform,
                                domain: *domain,
                            },
                        })
                    }
                    CapturedSecondaryProjection::Independent {
                        range,
                        scale,
                        mapping,
                        breaks,
                        temporal,
                    } => {
                        let kind = temporal
                            .as_ref()
                            .map_or(PanelAxisKind::Numeric, |t| PanelAxisKind::Temporal(t.kind));
                        Ok(SelectedPanelAxis {
                            axis,
                            kind,
                            temporal: temporal.as_ref(),
                            categories: None,
                            behavior: SelectedAxisBehavior::Independent {
                                range: *range,
                                scale,
                                mapping,
                                breaks,
                            },
                        })
                    }
                }
            }
        }
    }

    /// Resolve optional explicit x/y content axes against this frozen panel's
    /// actual primary and secondary metadata without evaluating callbacks.
    pub(crate) fn select_axes(
        &self,
        x_axis: Option<&AxisRef>,
        y_axis: Option<&AxisRef>,
    ) -> Result<SelectedPanelAxes<'_>> {
        let axes = [self.resolve_axis(0, x_axis)?, self.resolve_axis(1, y_axis)?];
        if axes
            .iter()
            .any(|selected| matches!(selected.axis, AxisRef::Secondary { .. }))
            && self.projection.0.has_custom_coordinates()
        {
            return Err(Error::Data(
                "content secondary axes cannot be used with a joint non-separable 2D coordinate projection"
                    .into(),
            ));
        }
        Ok(SelectedPanelAxes { axes })
    }
}

/// A frozen axis retains its effective representation and the source
/// declaration available to bare layers. Column metadata types only that column.
#[derive(Debug)]
pub(crate) struct FrozenMeasurement {
    pub(crate) effective: crate::units::Unit,
    pub(crate) default: Option<crate::units::Unit>,
    /// Only the relation explicitly enabled on this frozen axis applies.
    pub(crate) equivalency: Option<crate::units::Equivalency>,
}

/// Captured per-axis scientific projection metadata for one frozen panel.
#[derive(Debug, Default)]
pub(crate) struct PanelProjectionMetadata {
    pub(crate) measurements: Vec<(AxisRef, FrozenMeasurement)>,
    pub(crate) forest_log: bool,
    pub(crate) temporal: [Option<PreparedTemporalAxis>; 2],
    pub(crate) categories: [Option<CategoryProjectionMetadata>; 2],
    pub(crate) primary: [Option<crate::layout::panel::FrozenAxis>; 2],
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
        centers: crate::plots::bar_data::geometry::BarCenters,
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
    side: usize,
    scaled: Option<&crate::layout::panel::CapturedAxisScaled>,
    supplied: Option<&crate::layout::panel::BorrowedAxisSource>,
) -> Result<crate::layout::panel::FrozenAxis> {
    crate::operation::checkpoint()?;
    let axis_side = if side == 0 {
        crate::layout::AxisSide::Bottom
    } else {
        crate::layout::AxisSide::Left
    };
    let nonlinear = !layout.projection.axis_mapping(axis_side).scale.is_linear();
    let major_scaled = scaled
        .filter(|_| nonlinear)
        .and_then(|capture| capture.major.clone());
    let minor_scaled = scaled
        .filter(|_| nonlinear)
        .and_then(|capture| capture.minor.clone());
    let source_axis = if side == 0 {
        &layout.x_axis
    } else {
        &layout.y_axis
    };
    let (spec, _) = registered.effective_ticks(side);
    // The detached formatted sets retain their operands but not the
    // callback context. Save non-identity slots before that context is dropped.
    let mut operands = crate::layout::panel::BorrowedAxisSource::default();
    if let Some(source) = supplied {
        operands.temporal_major = source
            .temporal_major
            .as_deref()
            .map(|values| collect_source(values.iter().cloned().map(Ok)))
            .transpose()?;
        operands.unlabelled_major = source
            .unlabelled_major
            .as_ref()
            .map(crate::layout::panel::UnlabelledOperands::try_copy)
            .transpose()?;
        operands.minor_source_indices = source
            .minor_source_indices
            .as_deref()
            .map(|slots| collect_source(slots.iter().copied().map(Ok)))
            .transpose()?;
    }
    if let Some(set) = source_axis.numeric.as_deref() {
        operands.major_source_indices =
            crate::layout::panel::UnlabelledOperands::nontrivial_slots(set)?;
    }
    if let Some(set) = source_axis.minor_numeric.as_deref() {
        if let Some(slots) = crate::layout::panel::UnlabelledOperands::nontrivial_slots(set)? {
            operands.minor_source_indices = Some(slots);
        }
    }
    if let Some(categories) = registered.axes.categories(side) {
        if !source_axis.ticks.is_empty() && source_axis.ticks.len() == categories.keys.len() {
            operands.category_keys = Some(collect_source(categories.keys.iter().cloned().map(Ok))?);
        }
    }
    let operands = operands.freeze()?;
    Ok(crate::layout::panel::FrozenAxis {
        operands,
        visible: registered.component_axis_visible(side),
        mapping: layout.projection.borrowed_mapping(axis_side),
        category_count: layout.projection.category_counts()[side],
        nonlinear,
        minor_format: registered
            .supplies_minor_ticks(side)
            .then_some(spec.minor_ticks.get_format().is_some()),
        axis: source_axis.frozen_copy()?,
        major_scaled,
        minor_scaled,
    })
}

impl PanelProjectionMetadata {
    pub(crate) fn measurement(&self, axis: &AxisRef) -> Option<&FrozenMeasurement> {
        self.measurements
            .iter()
            .find(|(key, _)| key == axis)
            .map(|(_, unit)| unit)
    }

    /// Shared metadata for panels without temporal or categorical primary axes.
    pub(crate) fn empty() -> Arc<Self> {
        static EMPTY: OnceLock<Arc<PanelProjectionMetadata>> = OnceLock::new();
        Arc::clone(EMPTY.get_or_init(|| Arc::new(Self::default())))
    }

    fn capture_measurements(&mut self, registered: &PlotRegistration<'_>) {
        for (axis, spec) in [AxisRef::X, AxisRef::Y]
            .into_iter()
            .zip(&registered.source.payload.axes)
        {
            if let Some(unit) = spec.effective_unit() {
                self.measurements.push((
                    axis,
                    FrozenMeasurement {
                        effective: unit.clone(),
                        default: spec.units.as_ref().and_then(|u| u.source.clone()),
                        equivalency: spec.units.as_ref().and_then(|u| u.equivalency),
                    },
                ));
            }
        }
        for entry in self.secondary.iter() {
            if let Some(axis) = registered.source.get_secondary_axis_spec(&entry.axis) {
                if let Some(unit) = axis.display_unit() {
                    self.measurements.push((
                        entry.axis.clone(),
                        FrozenMeasurement {
                            effective: unit.clone(),
                            default: axis
                                .get_independent()
                                .and_then(|opts| opts.get_unit())
                                .cloned(),
                            equivalency: axis.get_equivalency(),
                        },
                    ));
                }
            }
        }
    }

    /// Capture the panel's actual primary, temporal, categorical and secondary
    /// axis metadata once without retaining supplier callbacks or picking data.
    pub(crate) fn capture(
        registered: &PlotRegistration<'_>,
        layout: &Layout,
        secondary: Option<Arc<Vec<CapturedSecondaryAxis>>>,
        primary_scaled: &[Option<crate::layout::panel::CapturedAxisScaled>; 2],
        supplied: Option<&[Option<crate::layout::panel::BorrowedAxisSource>; 2]>,
    ) -> Result<Arc<Self>> {
        crate::operation::checkpoint()?;
        let mut metadata = Self {
            forest_log: registered.source.forest_log(),
            secondary: secondary.unwrap_or_default(),
            ..Self::default()
        };
        metadata.capture_measurements(registered);
        let Some(axes_owner) = registered.axes.coordinate() else {
            return if metadata.secondary.is_empty() && metadata.measurements.is_empty() {
                Ok(Self::empty())
            } else {
                source_arc(metadata)
            };
        };
        if registered.freezes_primary_axes(&layout.projection) {
            for (side, scaled) in primary_scaled.iter().enumerate() {
                if !registered.component_axis_declared(side) {
                    continue;
                }
                metadata.primary[side] = Some(capture_frozen_primary_axis(
                    registered,
                    layout,
                    side,
                    scaled.as_ref(),
                    supplied.and_then(|axes| axes[side].as_ref()),
                )?);
            }
        }
        let sources = axes_owner.sources();
        if sources
            .iter()
            .all(|source| source.temporal.is_none() && source.categories.is_none())
            && metadata.secondary.is_empty()
            && metadata.measurements.is_empty()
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
            let series = capture_series(registered, side, &positions, layout)?;
            metadata.categories[side] = Some(CategoryProjectionMetadata {
                positions,
                index,
                series,
            });
        }
        source_arc(metadata)
    }

    /// Borrow one frozen primary axis captured for finalized `Axis::from_panel`.
    pub(crate) fn primary_axis(&self, side: usize) -> Option<&crate::layout::panel::FrozenAxis> {
        self.primary.get(side).and_then(Option::as_ref)
    }

    /// Borrow one frozen secondary axis captured for finalized `Axis::from_panel`.
    pub(crate) fn secondary_axis(&self, axis: &AxisRef) -> Option<&FrozenAxis> {
        self.secondary
            .iter()
            .find(|entry| entry.borrowable && &entry.axis == axis)
            .map(|entry| &entry.frozen)
    }

    /// Lazily yield custom transform identities referenced by selected secondary axes.
    pub(crate) fn custom_transform_ids(&self) -> impl Iterator<Item = &ProjectionTransformId> + '_ {
        self.secondary
            .iter()
            .filter_map(|entry| match &entry.projection {
                CapturedSecondaryProjection::Converted { transform, .. } => {
                    transform.transform_identity()
                }
                CapturedSecondaryProjection::Independent { scale, .. } => {
                    scale.transform_identity()
                }
            })
    }

    pub(crate) fn resolve_number(
        &self,
        axis: &AxisRef,
        value: &crate::text::position::Number,
        axis_name: &str,
    ) -> Result<f64> {
        let unit = self.measurement(axis);
        value.resolve(
            unit.map(|u| &u.effective),
            unit.and_then(|u| u.equivalency),
            axis_name,
        )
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
            return resolve_temporal(temporal, coordinate, axis_name).map(Some);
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
            DataValue::Numeric(value) => self.resolve_number(&[AxisRef::X,AxisRef::Y][side], value, axis_name).map(Some),
            _ => Err(Error::Data(
                format!(
                    "project {axis_name}: expected finite numeric coordinate matching the actual axis"
                )
                .into(),
            )),
        }
    }
}

/// Convert a raw temporal coordinate against the selected axis, including
/// the exact origin of a secondary or frozen provider.
pub(crate) fn resolve_temporal(
    temporal: &PreparedTemporalAxis,
    coordinate: &DataCoordinate,
    axis_name: &str,
) -> Result<f64> {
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
    temporal.to_display(raw)
}

impl CategoryProjectionMetadata {
    pub(crate) fn drawing(
        entries: Vec<crate::plots::shared_x::prepared::CategoryEntry>,
    ) -> Result<Self> {
        let positions =
            crate::layout::panel::category_ticks(entries, true, false, |position, entry| {
                (entry.key, position)
            })?;
        let mut index = HashMap::new();
        reserve_map(&mut index, positions.len(), "Drawing category index")?;
        for (slot, (key, _)) in positions.iter().enumerate() {
            crate::operation::check()?;
            index.insert(key.clone(), slot);
        }
        Ok(Self {
            positions,
            index,
            series: CategorySeriesProjection::Unsupported,
        })
    }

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
                centers,
            } => {
                let Some(&series_index) = series_index.get(series_key) else {
                    return Err(Error::Data(
                        "projected category-series coordinate references an absent series".into(),
                    ));
                };
                centers.require(category_index, Some(series_index))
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
    positions: &[(RawKey, f64)],
    layout: &crate::layout::Layout,
) -> Result<CategorySeriesProjection> {
    let category_count = positions.len();
    match registered.family.as_ref() {
        FamilyRef::Bars { marks, .. } => {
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
            let centers = crate::plots::bar_data::geometry::positioned_centers(
                registered,
                marks,
                &layout.projection,
                side == 1,
            )?;
            Ok(CategorySeriesProjection::Bars {
                series_index,
                centers,
            })
        }
        FamilyRef::Distribution { marks, .. } => {
            if let crate::plots::categorical_distribution::PreparedDistribution::Violin(violin) =
                marks
            {
                if matches!(
                    registered.source.kind(),
                    crate::spec::PlotKind::Violin | crate::spec::PlotKind::Ridgeline
                ) {
                    return capture_profile_series(registered, violin, positions);
                }
            }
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

fn capture_profile_series(
    registered: &PlotRegistration<'_>,
    violin: &crate::plots::violin::PreparedViolin,
    positions: &[(RawKey, f64)],
) -> Result<CategorySeriesProjection> {
    let category_count = positions.len();
    let placement = (registered.source.kind() == crate::spec::PlotKind::Violin)
        .then(|| crate::plots::violin::geometry::resolve_placement(registered.source))
        .transpose()?;
    let body_width_override = crate::elements::primary_emit::resolve_body_width_override(
        registered.source,
        crate::elements::ElementRole::ViolinBody,
    );
    let group_count = violin.sample.group_levels.len();
    let mut centers: HashMap<usize, HashMap<RawKey, f64>> = HashMap::new();
    reserve_map(
        &mut centers,
        violin.profiles.len().min(category_count),
        "distribution projected category index",
    )?;
    for profile in &violin.profiles {
        crate::operation::check()?;
        let Some(series_key) = &profile.series_key else {
            continue;
        };
        if profile.x_index >= category_count {
            return Err(Error::Data(
                format!(
                    "distribution category {:?} has no original projection key",
                    profile.category_key
                )
                .into(),
            ));
        }
        let center = if let Some(placement) = placement {
            crate::plots::violin::geometry::compute_slot_geometry(
                registered.source,
                placement,
                profile.x_index,
                profile.series_label.as_deref(),
                profile.full_series_index,
                group_count,
                profile.slot_series_index,
                profile.slot_series_count,
                body_width_override,
            )
            .center
        } else {
            // All series in a ridge share the measured category baseline.
            positions[profile.x_index].1
        };
        let by_series = centers.entry(profile.x_index).or_default();
        reserve_map(by_series, 1, "distribution projected series index")?;
        if by_series
            .insert(series_key.clone(), center)
            .is_some_and(|old| old.to_bits() != center.to_bits())
        {
            return Err(Error::Data(
                "distribution projected series contains duplicate original keys".into(),
            ));
        }
    }
    Ok(CategorySeriesProjection::Distribution { centers })
}
