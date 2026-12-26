//! Shared bar entity preparation consumed by marks, errors, points, labels,
//! significance, picking and publication.

mod mixed;
mod placement;

use crate::builder::PlotDescription;
use crate::data::RawKey;
use crate::layout::Projection;
use crate::orchestrator::registration::PlotRegistration;
use crate::plots::bar_data::{self, BarMode, PreparedBars, ResolvedGap, ResolvedWidth};
use crate::plots::PositionOffset;
use crate::spec::{BarAlign, BarSpacing};
use crate::{Error, Result};

/// One prepared entity's category-axis geometry and value-axis endpoints.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BarEntity {
    /// Slot coordinate of the actual body center/error anchor.
    pub(crate) center: f64,
    /// Slot coordinate of the low-coordinate body edge.
    pub(crate) left: f64,
    /// Slot coordinate of the high-coordinate body edge.
    pub(crate) right: f64,
    /// Value-axis start endpoint in display coordinates.
    pub(crate) start: f64,
    /// Value-axis end endpoint in display coordinates.
    pub(crate) end: f64,
    /// Optional drawn interval endpoints in display coordinates.
    pub(crate) interval: Option<(f64, f64)>,
    /// Whether the value-axis span is nonzero before projection.
    pub(crate) nonzero: bool,
}

/// The measured center of each occupied cell. A vacant dodge slot is
/// reserved space, not an entity to which an annotation can be attached.
pub(crate) fn measured_centers(
    prepared: &PreparedBars,
    entities: &[BarEntity],
) -> Result<BarCenters> {
    let centers = bar_index(
        prepared,
        entities.iter().map(|entity| Some(entity.center)),
        |first, next| {
            if first.map(f64::to_bits) != next.map(f64::to_bits) {
                *first = None;
            }
        },
    )?;
    Ok(BarCenters(centers))
}

pub(super) fn bar_index<T: Copy>(
    prepared: &PreparedBars,
    values: impl IntoIterator<Item = T>,
    duplicate: impl Fn(&mut T, T),
) -> Result<std::collections::HashMap<(usize, Option<usize>), T>> {
    let mut centers = std::collections::HashMap::new();
    centers
        .try_reserve(prepared.bars.len())
        .map_err(|e| error(format!("bar anchor index: {e}")))?;
    for (bar, value) in prepared.bars.iter().zip(values) {
        crate::operation::check()?;
        centers
            .entry((bar.category_index, bar.series_index))
            .and_modify(|previous| duplicate(previous, value))
            .or_insert(value);
    }
    Ok(centers)
}

#[derive(Debug)]
pub(crate) struct BarCenters(std::collections::HashMap<(usize, Option<usize>), Option<f64>>);

impl BarCenters {
    pub(crate) fn get(&self, category: usize, series: Option<usize>) -> Option<f64> {
        self.0.get(&(category, series)).copied().flatten()
    }

    pub(crate) fn require(&self, category: usize, series: Option<usize>) -> Result<f64> {
        match self.0.get(&(category, series)) {
            Some(Some(value)) => Ok(*value),
            Some(None) => Err(error(
                "ambiguous bar anchor: repeated records have distinct centers",
            )),
            None => Err(error("category-series pair has no occupied bar")),
        }
    }

    pub(crate) fn attached(
        &self,
        mark: &bar_data::PreparedBarSignificance,
        mode: BarMode,
    ) -> Result<f64> {
        if mode != BarMode::Single && mark.series_index.is_none() {
            return Ok(mark.category_index as f64 + 0.5);
        }
        self.require(mark.category_index, mark.series_index)
    }
}

/// Only categorical coordinates can refer to a vacant, non-compact dodge
/// slot. A comparison or a point attached to a bar still needs the entity.
#[derive(Debug)]
pub(crate) struct BarPositions {
    occupied: BarCenters,
    series_count: usize,
    reserved_pitch: Vec<f64>,
}

impl BarPositions {
    pub(crate) fn project(&self, category: usize, series: usize) -> Result<f64> {
        if let Some(&pitch) = self.reserved_pitch.get(category) {
            if !self.occupied.0.contains_key(&(category, Some(series))) {
                return Ok(category as f64 + 0.5 + pitch * dodge_offset(series, self.series_count));
            }
        }
        self.occupied.require(category, Some(series))
    }
}

fn dodge_offset(index: usize, count: usize) -> f64 {
    index as f64 + 0.5 - count as f64 / 2.
}

impl placement::Placement {
    fn ordinal_span(self, group_span: f64) -> Option<SlotAffine> {
        match self.span {
            Some(PositionOffset::Px(pixels)) => Some(SlotAffine::pixels(pixels)),
            Some(PositionOffset::Slot(width)) => Some(SlotAffine::fixed(width)),
            None => Some(SlotAffine::fixed(group_span)),
            Some(PositionOffset::Data(_) | PositionOffset::Duration(_)) => None,
        }
    }
}

pub(crate) fn positioned_centers(
    registered: &PlotRegistration<'_>,
    marks: &PreparedBars,
    projection: &Projection,
    horizontal: bool,
) -> Result<BarPositions> {
    let entities = prepare_entities(registered.source, registered, marks, horizontal, projection)?;
    let occupied = measured_centers(marks, &entities)?;
    let series_count = marks.series.len();
    let placement = registered.source.bar_placement()?;
    let mut reserved_pitch = Vec::new();
    if placement.grouped && !placement.compact && series_count > 1 {
        let extents = registered.appearance.marks.get_extents().get_categories();
        if let Some(span) = placement.ordinal_span(extents.group_span(horizontal)) {
            let categories = registered
                .axes
                .groups(usize::from(horizontal))
                .ok_or_else(|| error("bar category groups are missing from the prepared axes"))?;
            let pitch = span.scale(1. / series_count as f64);
            // A sparse table needs at most one pitch per category, never a
            // category-by-series grid. CSS widths use the final axis mapping.
            reserved_pitch = crate::data::source::collect_source(
                categories.raw.iter().enumerate().map(|(index, label)| {
                    if pitch.pixels == 0. {
                        return Ok(pitch.fixed);
                    }
                    let local = projection.for_mark_slot(index);
                    let pixels = px_per_slot(&local, index as f64 + 0.5, horizontal)?;
                    pitch.evaluate(pixels, "dodge", label)
                }),
            )?;
        }
    }
    Ok(BarPositions {
        occupied,
        series_count,
        reserved_pitch,
    })
}

/// A slot-space coordinate or width that depends on the final panel scale
/// only through a declared CSS pixel term: `fixed + pixels / pixels_per_slot`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct SlotAffine {
    pub(crate) fixed: f64,
    pub(crate) pixels: f64,
}

impl SlotAffine {
    pub(crate) const fn fixed(value: f64) -> Self {
        Self {
            fixed: value,
            pixels: 0.0,
        }
    }

    pub(crate) const fn pixels(pixels: f64) -> Self {
        Self { fixed: 0.0, pixels }
    }

    pub(crate) fn add(self, other: Self) -> Self {
        Self {
            fixed: self.fixed + other.fixed,
            pixels: self.pixels + other.pixels,
        }
    }

    pub(crate) fn sub(self, other: Self) -> Self {
        Self {
            fixed: self.fixed - other.fixed,
            pixels: self.pixels - other.pixels,
        }
    }

    pub(crate) fn scale(self, factor: f64) -> Self {
        Self {
            fixed: self.fixed * factor,
            pixels: self.pixels * factor,
        }
    }

    pub(crate) fn evaluate(self, pixels_per_slot: f64, role: &str, label: &str) -> Result<f64> {
        if self.pixels == 0.0 {
            return Ok(self.fixed);
        }
        if !pixels_per_slot.is_finite() || pixels_per_slot <= 0.0 {
            return Err(error(format!(
                "bar {role} for {label} requires a finite positive projected slot width"
            )));
        }
        let value = self.fixed + self.pixels / pixels_per_slot;
        if !value.is_finite() {
            return Err(error(format!(
                "bar {role} for {label} is not finite at the projected slot width"
            )));
        }
        Ok(value)
    }
}

/// Shared category-axis slot geometry for one prepared bar before projection.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SlotBarGeometry {
    pub(crate) reference_anchor: f64,
    pub(crate) left: SlotAffine,
    pub(crate) right: SlotAffine,
    pub(crate) center: SlotAffine,
    pub(crate) width: SlotAffine,
    pub(crate) gap: Option<SlotAffine>,
    pub(crate) fit_limit: Option<SlotAffine>,
}

#[derive(Debug, Clone, Copy)]
struct BarWidthShape {
    width: SlotAffine,
    left: SlotAffine,
    right: SlotAffine,
    center: SlotAffine,
}

fn error(message: impl Into<String>) -> Error {
    Error::Data(message.into().into())
}

fn temporal_display_delta(
    frame: &crate::coordinates::time::PreparedTemporalAxis,
    nanoseconds: i128,
) -> Result<f64> {
    use num_bigint::{BigInt, BigUint};
    let (numerator, denominator) = match frame.kind {
        crate::coordinates::time::TemporalKind::Date => {
            let day_ns = 86_400_000_000_000_u128;
            (
                BigInt::from(nanoseconds),
                BigUint::from(day_ns) * BigUint::from(frame.divisor),
            )
        }
        crate::coordinates::time::TemporalKind::Instant
        | crate::coordinates::time::TemporalKind::Duration => {
            (BigInt::from(nanoseconds), BigUint::from(frame.divisor))
        }
    };
    crate::numeric::binary::signed_ratio(numerator, denominator)
}

fn category_key(keys: &[RawKey], category_index: usize, role: &str, label: &str) -> Result<RawKey> {
    keys.get(category_index).cloned().ok_or_else(|| {
        error(format!(
            "bar {role} for {label} has no original category key"
        ))
    })
}

fn exact_unsigned_to_f64(value: u128) -> Option<f64> {
    let bits = u128::BITS - value.leading_zeros();
    let trailing = value.trailing_zeros();
    if bits.saturating_sub(trailing) > f64::MANTISSA_DIGITS {
        return None;
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "only values exactly representable in binary64 reach this cast"
    )]
    {
        Some(value as f64)
    }
}

fn numeric_source_center(key: &RawKey, role: &str, label: &str) -> Result<f64> {
    match key {
        RawKey::Float(value) if value.is_finite() => Ok(*value),
        RawKey::Integer(value) => {
            let exact = value.to_u128().and_then(exact_unsigned_to_f64).or_else(|| {
                value.to_i128().and_then(|integer| {
                    let magnitude = exact_unsigned_to_f64(integer.unsigned_abs())?;
                    Some(if integer.is_negative() {
                        -magnitude
                    } else {
                        magnitude
                    })
                })
            });
            exact.ok_or_else(|| {
                error(format!(
                    "bar {role} for {label} requires a numeric native position that is exactly representable in binary64, got integer {}",
                    crate::labels::format_raw_key_identity(key)
                ))
            })
        }
        _ => Err(error(format!(
            "bar {role} for {label} requires a numeric native position"
        ))),
    }
}

struct CategoryMapping<'a> {
    slots: &'a crate::plots::shared_x::positions::SlotMap,
    converter: Option<crate::units::Converter>,
    temporal: Option<&'a crate::coordinates::time::PreparedTemporalAxis>,
}

impl CategoryMapping<'_> {
    fn display_numeric(&self, source: f64) -> Result<f64> {
        self.converter
            .as_ref()
            .map_or(Ok(source), |converter| converter.convert(source))
    }

    fn slot_for_data(&self, owner: usize, data: f64) -> Result<f64> {
        self.slots.slot_for_data(owner, data)
    }

    fn center_display(&self, owner: usize) -> Result<f64> {
        self.slots
            .center_at(owner)
            .ok_or_else(|| error("bar entity references an absent category slot"))
    }
}

fn aligned_offsets(width: SlotAffine, align: BarAlign) -> (SlotAffine, SlotAffine, SlotAffine) {
    let half = width.scale(0.5);
    match align {
        BarAlign::Center => (half.scale(-1.0), half, SlotAffine::default()),
        BarAlign::Start => (SlotAffine::default(), width, half),
        BarAlign::End => (width.scale(-1.0), SlotAffine::default(), half.scale(-1.0)),
    }
}

/// One occupied position, in the same local coordinates used by the mark
/// projection. A data-space span keeps its original arithmetic center even
/// when its left and right halves project to different lengths.
#[derive(Clone, Copy)]
struct Subslot {
    anchor: SlotAffine,
    span: SlotAffine,
    source: Option<(f64, f64)>,
}

impl CategoryMapping<'_> {
    fn at(&self, category: usize, raw: f64) -> Result<f64> {
        self.slot_for_data(category, self.display_numeric(raw)?)
    }

    fn duration(&self, nanoseconds: i128, category: usize, label: &str) -> Result<f64> {
        let frame = self.temporal.ok_or_else(|| {
            error(format!(
                "bar duration for {label} requires a native temporal position axis"
            ))
        })?;
        let delta = temporal_display_delta(frame, nanoseconds)?;
        if self.slots.scale().is_linear() {
            return Ok(delta / self.slots.step());
        }
        let center = self.center_display(category)?;
        let edge = |x| self.slot_for_data(category, x);
        Ok((edge(center + delta / 2.)? - edge(center - delta / 2.)?).abs())
    }

    fn subslot_for_data(&self, category: usize, center: f64, width: f64) -> Result<Subslot> {
        let lower = self.at(category, center - width / 2.)?;
        let upper = self.at(category, center + width / 2.)?;
        Ok(Subslot {
            anchor: SlotAffine::fixed(self.at(category, center)?),
            span: SlotAffine::fixed((upper - lower).abs()),
            source: Some((center, width)),
        })
    }
}

/// Lay out widths and the two adjacent half-gaps in their declared space.
/// For physical widths, convert each edge only after finding the group origin.
enum Packing {
    Slots,
    Projected,
    Data { cursor: f64 },
}

impl Packing {
    fn for_group(
        group: &[usize],
        prepared: &PreparedBars,
        count: usize,
        distinct: usize,
        placement: placement::Placement,
    ) -> Result<Self> {
        if !placement.grouped
            || placement.span.is_some()
            || group.len() != distinct
            || count != distinct
        {
            return Ok(Self::Slots);
        }
        let mut length = 0.;
        let mut data = true;
        for (rank, &index) in group.iter().enumerate() {
            crate::operation::check()?;
            let bar = &prepared.bars[index];
            match (bar.width, bar.gap) {
                (None, _) | (_, None) => return Ok(Self::Slots),
                (Some(ResolvedWidth::Data(width)), Some(ResolvedGap::Data(gap))) => {
                    length += width;
                    if rank > 0 {
                        length += gap / 2.;
                    }
                    if rank + 1 < count {
                        length += gap / 2.;
                    }
                }
                _ => data = false,
            }
        }
        Ok(if data {
            Self::Data {
                cursor: -length / 2.,
            }
        } else {
            Self::Projected
        })
    }

    fn place(
        &mut self,
        axis: &Axis<'_>,
        bar: &bar_data::PreparedBar,
        ordinal: usize,
        count: usize,
        label: &str,
    ) -> Result<Subslot> {
        let category = bar.category_index;
        let Self::Data { cursor } = self else {
            return axis.subslot(category, ordinal, count, label);
        };
        let (Some(ResolvedWidth::Data(width)), Some(ResolvedGap::Data(gap))) = (bar.width, bar.gap)
        else {
            return Err(error("expected data widths and gaps in the same group"));
        };
        if ordinal > 0 {
            *cursor += gap / 2.;
        }
        let offset = match axis.align {
            BarAlign::Center => *cursor + width / 2.,
            BarAlign::Start => *cursor,
            BarAlign::End => *cursor + width,
        };
        *cursor += width + gap / 2.;
        let origin = axis.source_center(category, label)? + offset;
        Ok(Subslot {
            anchor: SlotAffine::fixed(axis.native(label)?.at(category, origin)?),
            span: SlotAffine::default(),
            source: Some((origin, width)),
        })
    }
}

struct Axis<'a> {
    panel: Option<(&'a Projection, bool)>,
    mapping: Option<CategoryMapping<'a>>,
    keys: &'a [RawKey],
    group_span: f64,
    body_breadth: f64,
    placement: placement::Placement,
    align: BarAlign,
    spacing: &'a BarSpacing,
}

impl Axis<'_> {
    fn pitch(&self, bar: &bar_data::PreparedBar) -> Result<Option<f64>> {
        let Some((projection, horizontal)) = self.panel else {
            return Ok(None);
        };
        let local = projection.for_mark_slot(bar.category_index);
        px_per_slot(&local, bar.category_index as f64 + 0.5, horizontal).map(Some)
    }

    fn locate(
        &self,
        mut slot: Subslot,
        bar: &bar_data::PreparedBar,
        label: &str,
    ) -> Result<Subslot> {
        // A physical width must start from the actual dodged data position.
        if slot.anchor.pixels != 0.
            && (matches!(bar.width, Some(ResolvedWidth::Data(_)))
                || matches!(bar.gap, Some(ResolvedGap::Data(_))))
        {
            if let Some(pitch) = self.pitch(bar)? {
                slot.anchor = SlotAffine::fixed(slot.anchor.evaluate(pitch, "dodge", label)?);
            }
        }
        Ok(slot)
    }

    fn native(&self, label: &str) -> Result<&CategoryMapping<'_>> {
        self.mapping.as_ref().ok_or_else(|| error(format!(
            "bar data or duration span for {label} requires native_scale on a measured or temporal position axis"
        )))
    }

    fn source_center(&self, index: usize, label: &str) -> Result<f64> {
        let key = category_key(self.keys, index, "position", label)?;
        numeric_source_center(&key, "position", label)
    }

    fn subslot(&self, category: usize, index: usize, count: usize, label: &str) -> Result<Subslot> {
        let base = SlotAffine::fixed(category as f64 + 0.5);
        if !self.placement.grouped {
            return Ok(Subslot {
                anchor: base,
                span: SlotAffine::fixed(1.),
                source: None,
            });
        }
        let distance = dodge_offset(index, count);
        let span = match self.placement.span {
            Some(PositionOffset::Data(total)) => {
                let mapping = self.native(label)?;
                let width = total / count as f64;
                let center = width.mul_add(distance, self.source_center(category, label)?);
                return mapping.subslot_for_data(category, center, width);
            }
            Some(PositionOffset::Duration(d)) => SlotAffine::fixed(self.native(label)?.duration(
                d.nanoseconds(),
                category,
                label,
            )?),
            _ => self
                .placement
                .ordinal_span(self.group_span)
                .expect("slot or pixel span"),
        }
        .scale(1. / count as f64);
        Ok(Subslot {
            anchor: base.add(span.scale(distance)),
            span,
            source: None,
        })
    }

    fn data_center(&self, slot: Subslot, category: usize, label: &str) -> Result<f64> {
        if let Some((center, _)) = slot.source {
            return Ok(center);
        }
        let mapping = self.native(label)?;
        if slot.anchor.fixed.to_bits() == (category as f64 + 0.5).to_bits() {
            return self.source_center(category, label);
        }
        let target = mapping.slots.place(slot.anchor.fixed, Some(category))?;
        mapping
            .converter
            .as_ref()
            .map_or(Ok(target), |c| c.inverse()?.convert(target))
    }

    fn gap(
        &self,
        bar: &bar_data::PreparedBar,
        slot: Subslot,
        label: &str,
    ) -> Result<Option<SlotAffine>> {
        let Some(gap) = bar.gap.filter(|_| self.placement.grouped) else {
            return Ok(None);
        };
        let category = bar.category_index;
        let value = match gap {
            ResolvedGap::Fraction(f) => slot.span.scale(f),
            ResolvedGap::Px(pixels) => SlotAffine::pixels(pixels),
            ResolvedGap::Data(delta) => {
                let mapping = self.native(label)?;
                let center = self.data_center(slot, category, label)?;
                SlotAffine::fixed((mapping.at(category, center + delta)? - slot.anchor.fixed).abs())
            }
            ResolvedGap::Duration(ns) => {
                SlotAffine::fixed(self.native(label)?.duration(ns, category, label)?)
            }
        };
        Ok(Some(value))
    }

    fn data_shape(
        &self,
        category: usize,
        slot: Subslot,
        width: f64,
        label: &str,
    ) -> Result<BarWidthShape> {
        let mapping = self.native(label)?;
        let anchor = self.data_center(slot, category, label)?;
        let (low, high, center) = aligned_edges(anchor, width, self.align);
        let offset = |value| {
            Ok::<_, Error>(SlotAffine::fixed(
                mapping.at(category, value)? - slot.anchor.fixed,
            ))
        };
        let (mut left, mut right) = (offset(low)?, offset(high)?);
        if left.fixed > right.fixed {
            std::mem::swap(&mut left, &mut right);
        }
        Ok(BarWidthShape {
            left,
            right,
            width: right.sub(left),
            center: offset(center)?,
        })
    }

    fn shape(
        &self,
        bar: &bar_data::PreparedBar,
        slot: Subslot,
        gap: Option<SlotAffine>,
        label: &str,
    ) -> Result<BarWidthShape> {
        let category = bar.category_index;
        let width = match bar.width {
            Some(ResolvedWidth::AxisSlot(width)) => SlotAffine::fixed(width),
            Some(ResolvedWidth::Slot(fraction)) => slot.span.scale(fraction),
            Some(ResolvedWidth::Px(pixels)) => SlotAffine::pixels(pixels),
            Some(ResolvedWidth::Data(width)) => {
                return self.data_shape(category, slot, width, label)
            }
            Some(ResolvedWidth::Duration(ns)) => {
                SlotAffine::fixed(self.native(label)?.duration(ns, category, label)?)
            }
            None if !self.placement.grouped => SlotAffine::fixed(self.body_breadth),
            None => {
                let fraction = match self.spacing {
                    BarSpacing::Comfort => Some(0.82),
                    BarSpacing::Compact => Some(1.),
                    BarSpacing::Gap { .. } => match bar.gap {
                        Some(ResolvedGap::Fraction(f)) => Some(1. - f),
                        _ => None,
                    },
                };
                if let Some((_, raw_span)) = slot.source {
                    let raw_width = match bar.gap {
                        Some(ResolvedGap::Data(delta)) => Some(raw_span - delta),
                        _ => fraction.map(|f| f * raw_span),
                    };
                    if let Some(width) = raw_width {
                        if width <= 0. {
                            return Err(error(format!(
                                "bar gap leaves no positive width for {label}"
                            )));
                        }
                        return self.data_shape(category, slot, width, label);
                    }
                }
                if let Some(f) = fraction {
                    slot.span.scale(f)
                } else {
                    slot.span.sub(gap.ok_or_else(|| {
                        error(format!("bar gap for {label} has no resolved value"))
                    })?)
                }
            }
        };
        let (left, right, center) = aligned_offsets(width, self.align);
        Ok(BarWidthShape {
            width,
            left,
            right,
            center,
        })
    }
}

/// Resolve the shared slot geometry for every prepared bar. Layout pixels only
/// affect declared `px` width/gap terms, which remain affine until measured.
pub(crate) fn slot_geometries(
    chart: &PlotDescription,
    registered: &PlotRegistration<'_>,
    prepared: &PreparedBars,
    horizontal: bool,
    panel: Option<&Projection>,
) -> Result<Vec<SlotBarGeometry>> {
    let category_side = usize::from(horizontal);
    let groups = registered
        .axes
        .groups(category_side)
        .ok_or_else(|| error("bar category groups are missing from the prepared axes"))?;
    let geometry = registered.appearance.marks.get_extents().get_categories();
    let (_, logical_category) = chart
        .input_ref()
        .positions()
        .ok_or_else(|| error("bar positions are missing"))?;
    let converter = chart.estimate_converter(logical_category)?;
    let native_positions = registered.axes.sources()[category_side]
        .positions
        .as_deref()
        .map(|positions| positions.slots.as_ref());
    let temporal = registered.axes.sources()[category_side].temporal.as_ref();
    resolve_slot_geometries(
        chart,
        prepared,
        geometry.group_span(horizontal),
        geometry.body_breadth(horizontal),
        &groups.raw,
        &groups.keys,
        native_positions,
        converter,
        temporal,
        panel.map(|p| (p, horizontal)),
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "registered marks and automatic axis extents share one slot geometry pass"
)]
pub(crate) fn resolve_slot_geometries(
    chart: &PlotDescription,
    prepared: &PreparedBars,
    group_span: f64,
    body_breadth: f64,
    categories: &[String],
    keys: &[RawKey],
    native_positions: Option<&crate::plots::shared_x::positions::SlotMap>,
    converter: Option<crate::units::Converter>,
    temporal: Option<&crate::coordinates::time::PreparedTemporalAxis>,
    panel: Option<(&Projection, bool)>,
) -> Result<Vec<SlotBarGeometry>> {
    let placement = chart.bar_placement()?;
    let axis = Axis {
        panel,
        placement,
        spacing: chart.bar_spacing_ref(),
        align: chart.bar_align_spec(),
        keys,
        group_span,
        body_breadth,
        mapping: native_positions.map(|slots| CategoryMapping {
            slots,
            converter,
            temporal,
        }),
    };
    axis.resolve_chart(prepared, categories)
}

impl Axis<'_> {
    fn fit_limit(
        &self,
        bar: &bar_data::PreparedBar,
        label: &str,
        shape: BarWidthShape,
        gap: Option<SlotAffine>,
        slot: Subslot,
        packed: bool,
    ) -> Result<Option<SlotAffine>> {
        if !shape.width.fixed.is_finite()
            || !shape.width.pixels.is_finite()
            || (shape.width.fixed <= 0. && shape.width.pixels <= 0.)
        {
            return Err(error(format!(
                "bar width rule leaves no positive width for {label}; adjust spacing/gap or width"
            )));
        }
        if !self.placement.grouped || packed || bar.width.is_none() {
            return Ok(None);
        }
        let too_wide = || {
            error(format!(
            "bar width {:?} and gap {:?} exceed assigned slot span {:?} for {label}; enlarge the dodge span or choose identity",
            bar.width, bar.gap, self.placement.span.unwrap_or(crate::plots::PositionOffset::Slot(self.group_span))
        ))
        };
        if let (Some((_, span)), Some(ResolvedWidth::Data(width))) = (slot.source, bar.width) {
            let padding = match bar.gap {
                Some(ResolvedGap::Data(delta)) => Some(delta),
                Some(ResolvedGap::Fraction(f)) => Some(f * span),
                None => Some(0.),
                _ => None,
            };
            if let Some(delta) = padding {
                if width + delta > span.next_up() {
                    return Err(too_wide());
                }
                return Ok(None);
            }
        }
        let limit = slot.span;
        let total = shape.width.add(gap.unwrap_or_default());
        if total.fixed >= limit.fixed
            && total.pixels >= limit.pixels
            && (total.fixed > limit.fixed + 1e-12 || total.pixels > limit.pixels + 1e-12)
        {
            return Err(too_wide());
        }
        Ok(Some(limit))
    }

    fn resolve_chart(
        &self,
        prepared: &PreparedBars,
        categories: &[String],
    ) -> Result<Vec<SlotBarGeometry>> {
        use crate::data::source::{collect_source, push_source};
        let placement = self.placement;
        let mut by_category = collect_source((0..categories.len()).map(|_| Ok(Vec::new())))?;
        for (index, bar) in prepared.bars.iter().enumerate() {
            crate::operation::check()?;
            let group = by_category
                .get_mut(bar.category_index)
                .ok_or_else(|| error("bar occupied slot exceeds prepared categories"))?;
            push_source(group, index)?;
        }
        let mut geometries = collect_source(prepared.bars.iter().map(|_| Ok(None)))?;
        for (category, mut group) in by_category.into_iter().enumerate() {
            if group.is_empty() {
                continue;
            }
            let series = |index: usize| prepared.bars[index].series_index.unwrap_or(0);
            crate::data::source::sort_source_by(&mut group, |&a, &b| {
                (series(a), a).cmp(&(series(b), b))
            })?;
            let distinct = 1 + group
                .windows(2)
                .filter(|ab| series(ab[0]) != series(ab[1]))
                .count();
            let count = if placement.compact {
                distinct
            } else {
                prepared.series.len().max(1)
            };
            let mut packing = Packing::for_group(&group, prepared, count, distinct, placement)?;
            let mut previous = None;
            let mut rank = 0;
            for &index in &group {
                crate::operation::check()?;
                let bar = &prepared.bars[index];
                if previous
                    .replace(series(index))
                    .is_some_and(|p| p != series(index))
                {
                    rank += 1;
                }
                let label = match bar.series_index.and_then(|k| prepared.series.get(k)) {
                    Some(s) => format!("category {:?}, series {s:?}", categories[category]),
                    None => format!("category {:?}", categories[category]),
                };
                let ordinal = if placement.compact {
                    rank
                } else {
                    series(index)
                };
                let slot = packing.place(self, bar, ordinal, count, &label)?;
                let slot = self.locate(slot, bar, &label)?;
                let gap = if matches!(packing, Packing::Data { .. }) {
                    None
                } else {
                    self.gap(bar, slot, &label)?
                };
                let shape = self.shape(bar, slot, gap, &label)?;
                let limit = self.fit_limit(
                    bar,
                    &label,
                    shape,
                    gap,
                    slot,
                    !matches!(packing, Packing::Slots),
                )?;
                let base = if matches!(packing, Packing::Projected) {
                    SlotAffine::default()
                } else {
                    slot.anchor
                };
                geometries[index] = Some(SlotBarGeometry {
                    reference_anchor: category as f64 + 0.5,
                    left: base.add(shape.left),
                    right: base.add(shape.right),
                    center: base.add(shape.center),
                    width: shape.width,
                    gap,
                    fit_limit: limit,
                });
            }
            if matches!(packing, Packing::Projected)
                && !self.pack_mixed(prepared, &group, &mut geometries)?
            {
                center_packed(&group, &mut geometries, category);
            }
        }
        collect_source(
            geometries
                .into_iter()
                .map(|g| g.ok_or_else(|| error("bar has no assigned geometry"))),
        )
    }
}

fn center_packed(group: &[usize], geometries: &mut [Option<SlotBarGeometry>], category: usize) {
    let mut total = SlotAffine::default();
    for (pos, &index) in group.iter().enumerate() {
        let g = geometries[index].as_mut().expect("occupied bar");
        let half_gap = g.gap.expect("packed gap").scale(0.5);
        if pos > 0 {
            total = total.add(half_gap);
        }
        let shift = total.sub(g.left);
        g.center = shift.add(g.center);
        g.left = total;
        total = total.add(g.width);
        g.right = total;
        if pos + 1 < group.len() {
            total = total.add(half_gap);
        }
    }
    let start = SlotAffine::fixed(category as f64 + 0.5).sub(total.scale(0.5));
    for &index in group {
        let g = geometries[index].as_mut().expect("occupied bar");
        g.center = g.center.add(start);
        g.left = g.left.add(start);
        g.right = g.right.add(start);
    }
}

fn px_per_slot(projection: &Projection, anchor: f64, horizontal: bool) -> Result<f64> {
    use crate::layout::AxisSide;
    let side = if horizontal {
        AxisSide::Left
    } else {
        AxisSide::Bottom
    };
    // Width belongs to one slot; neither the baseline nor the visual
    // gutter between retained pieces contributes to its pixel pitch.
    let (a, _) = projection.connection_axis(side, anchor)?;
    let (b, _) = projection.connection_axis(side, anchor + 1.)?;
    Ok((b - a).abs())
}

pub(crate) fn prepare_entities(
    chart: &PlotDescription,
    registered: &PlotRegistration<'_>,
    prepared: &PreparedBars,
    horizontal: bool,
    panel: &Projection,
) -> Result<Vec<BarEntity>> {
    let groups = registered
        .axes
        .groups(usize::from(horizontal))
        .ok_or_else(|| error("bar category groups are missing from the prepared axes"))?;
    let categories = &groups.raw;
    let slot_geometries = slot_geometries(chart, registered, prepared, horizontal, Some(panel))?;
    let mut entities = Vec::with_capacity(prepared.bars.len());
    for (bar, slots) in prepared.bars.iter().zip(&slot_geometries) {
        let token = &categories[bar.category_index];
        let series_label = bar
            .series_index
            .and_then(|series| prepared.series.get(series))
            .map(String::as_str);
        let label = match series_label {
            Some(series) => format!("category {token:?}, series {series:?}"),
            None => format!("category {token:?}"),
        };
        let projection = panel.for_mark_slot(bar.category_index);
        let pixels_per_slot = px_per_slot(&projection, slots.reference_anchor, horizontal)?;
        let width = slots.width.evaluate(pixels_per_slot, "width", &label)?;
        if !width.is_finite() || width <= 0.0 {
            return Err(error(format!(
                "bar width rule leaves no positive width for {label}; adjust spacing/gap or width"
            )));
        }
        if let Some(limit) = slots.fit_limit {
            let subslot = limit.evaluate(pixels_per_slot, "dodge span", &label)?;
            let gap_value = match slots.gap {
                Some(gap) => gap.evaluate(pixels_per_slot, "gap", &label)?,
                None => 0.0,
            };
            if width + gap_value > subslot + 1e-12 {
                return Err(error(format!(
                    "bar width {width} and gap {gap_value} exceed assigned slot span {subslot} for {label}"
                )));
            }
        }
        let left = slots.left.evaluate(pixels_per_slot, "width", &label)?;
        let right = slots.right.evaluate(pixels_per_slot, "width", &label)?;
        let center = slots.center.evaluate(pixels_per_slot, "width", &label)?;
        entities.push(BarEntity {
            center,
            left,
            right,
            start: bar.start,
            end: bar.end,
            interval: bar.drawn_interval(),
            nonzero: bar.nonzero,
        });
    }
    Ok(entities)
}

fn aligned_edges(anchor: f64, width: f64, align: BarAlign) -> (f64, f64, f64) {
    match align {
        BarAlign::Center => (anchor - width / 2.0, anchor + width / 2.0, anchor),
        BarAlign::Start => (anchor, anchor + width, anchor + width / 2.0),
        BarAlign::End => (anchor - width, anchor, anchor - width / 2.0),
    }
}
