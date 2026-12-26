use super::{AxisSide, Projection};
use crate::coordinates::AxisInterval;
use crate::layout::PixelRect;

#[derive(Clone, Copy)]
struct NativeAxisSpec {
    range: (f64, f64),
    start: f64,
    end: f64,
    slot: usize,
    name: &'static str,
}

/// Frozen per-axis mapping used to assemble a selected content projection
/// without re-evaluating scales, breaks or callbacks.
#[derive(Clone)]
pub(crate) struct FrozenProjectionAxis {
    pub(crate) range: (f64, f64),
    pub(crate) scale: crate::coordinates::AxisScale,
    pub(crate) scaled_range: (f64, f64),
    pub(crate) reversed: bool,
    pub(crate) breaks: Vec<crate::coordinates::AxisInterval>,
    pub(crate) break_map: Option<crate::coordinates::scale::PiecewiseBreakMap>,
    pub(crate) category_count: Option<usize>,
}

#[cfg(test)]
thread_local! {
    static PROJECT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Projection {
    #[cfg(test)]
    pub(crate) fn test_projection_calls() -> usize {
        PROJECT_CALLS.with(std::cell::Cell::get)
    }
    /// Construct a new `Projection` for arbitrary data ranges
    /// and a custom pixel box. Used by plot renderers (e.g.
    /// `marginal`) that need to control the panel's exact pixel
    /// placement on the canvas.
    #[must_use]
    pub fn new(x_range: (f64, f64), y_range: (f64, f64), pixel_box: (f64, f64, f64, f64)) -> Self {
        Self {
            x_range,
            y_range,
            pixel_box,
            mark_slot: None,
            category_counts: [None; 2],
            transforms: None,
        }
    }

    /// Project displacements from a data origin without rounding them back
    /// onto the absolute data lattice. Keep the fitted box and axis directions.
    pub(crate) fn linear_offsets(&self, [x, y]: [f64; 2]) -> Option<Self> {
        if self.has_custom_coordinates()
            || self.category_counts.iter().any(Option::is_some)
            || self.has_slot_remap(0)
            || self.has_slot_remap(1)
        {
            return None;
        }
        let relative = |side, origin: f64| {
            let axis = self.axis_mapping(side);
            if !axis.scale.is_linear() || !axis.breaks.is_empty() || axis.map.is_some() {
                return None;
            }
            let (lo, hi) = axis.scaled_range;
            let range = (lo - origin, hi - origin);
            (range.0.is_finite() && range.1.is_finite() && range.0 < range.1).then_some(range)
        };
        let mut local = self.clone();
        local.x_range = relative(AxisSide::Bottom, x)?;
        local.y_range = relative(AxisSide::Left, y)?;
        if let Some(transforms) = &mut local.transforms {
            let axes = std::sync::Arc::make_mut(transforms);
            axes.x_scaled_range = local.x_range;
            axes.y_scaled_range = local.y_range;
        }
        Some(local)
    }

    /// Re-origin an already frozen panel projection to its own logical
    /// viewport without re-evaluating scales, breaks, callbacks or aspect.
    pub(crate) fn with_local_viewport(&self) -> Result<Self, crate::Error> {
        let (x0, x1, y0, y1) = self.pixel_box;
        let width = x1 - x0;
        let height = y1 - y0;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(crate::Error::Data(
                "projected panel has no finite positive logical viewport".into(),
            ));
        }
        let mut local = self.clone();
        local.pixel_box = (0.0, width, 0.0, height);
        if let Some(transforms) = &local.transforms {
            let mut adjusted = (**transforms).clone();
            adjusted.base_pixel_box = local.pixel_box;
            local.transforms = Some(std::sync::Arc::new(adjusted));
        }
        Ok(local)
    }

    /// Borrow one frozen axis mapping without evaluating any scale callbacks.
    pub(crate) fn frozen_axis_input(&self, side: AxisSide) -> FrozenProjectionAxis {
        let mapping = self.axis_mapping(side);
        let (range, category_count, break_map) = match side {
            AxisSide::Bottom => (
                self.x_range,
                self.category_counts[0],
                self.transforms.as_ref().and_then(|t| t.x_break_map.clone()),
            ),
            AxisSide::Left => (
                self.y_range,
                self.category_counts[1],
                self.transforms.as_ref().and_then(|t| t.y_break_map.clone()),
            ),
        };
        FrozenProjectionAxis {
            range,
            scale: mapping.scale.clone(),
            scaled_range: mapping.scaled_range,
            reversed: mapping.reversed,
            breaks: mapping.breaks.to_vec(),
            break_map,
            category_count,
        }
    }

    /// Assemble a separable content projection from frozen axis mappings.
    pub(crate) fn with_frozen_axes(
        &self,
        x: FrozenProjectionAxis,
        y: FrozenProjectionAxis,
    ) -> Self {
        let aspect = self
            .transforms
            .as_ref()
            .map_or(crate::coordinates::Aspect::Auto, |t| t.aspect);
        let transforms = super::ProjectionTransforms {
            x_scale: x.scale,
            y_scale: y.scale,
            x_scaled_range: x.scaled_range,
            y_scaled_range: y.scaled_range,
            x_reversed: x.reversed,
            y_reversed: y.reversed,
            x_breaks: x.breaks,
            y_breaks: y.breaks,
            x_break_map: x.break_map,
            y_break_map: y.break_map,
            aspect,
            base_pixel_box: self.pixel_box,
            coordinates: None,
            coord_projected_ranges: None,
            slot_remap: [None, None],
        };
        Self {
            x_range: x.range,
            y_range: y.range,
            pixel_box: self.pixel_box,
            mark_slot: None,
            category_counts: [x.category_count, y.category_count],
            transforms: Some(std::sync::Arc::new(transforms)),
        }
    }

    pub(crate) fn with_axis_span(&self, horizontal: bool, span: f64) -> Self {
        let mut cloned = self.clone();
        // A shared view has no member offset: (offset + span) - offset
        // would round differently in unequal or aspect-constrained panels.
        let (x0, x1, y0, y1) = cloned.pixel_box;
        let clamped = span.max(1.0);
        cloned.pixel_box = if horizontal {
            (0.0, clamped, y0, y1)
        } else {
            (x0, x1, 0.0, clamped)
        };
        if let Some(t) = &cloned.transforms {
            let mut updated = (**t).clone();
            updated.base_pixel_box = cloned.pixel_box;
            cloned.transforms = Some(std::sync::Arc::new(updated));
        }
        cloned
    }

    /// Build a scaled-space 1D projection for one borrowed axis channel on `panel`.
    ///
    /// Nonlinear suppliers pass already-evaluated scaled tick coordinates so the
    /// borrowed axis projects through `scaled_range`, direction, and any piecewise
    /// break map without invoking `AxisScale::forward` again.
    pub(crate) fn reproject_axis(
        &self,
        source_side: AxisSide,
        target_horizontal: bool,
        panel: PixelRect,
    ) -> Result<Self, crate::Error> {
        let mapping = self.axis_mapping(source_side);
        let scaled_range = mapping.scaled_range;
        let unit = (0., 1.);
        let (x_range, y_range) = if target_horizontal {
            (scaled_range, unit)
        } else {
            (unit, scaled_range)
        };
        let pixel_box = panel.as_tuple();
        let category_count = self.category_counts[usize::from(source_side == AxisSide::Left)];
        let transforms = if !mapping.reversed && mapping.map.is_none() {
            None
        } else {
            let mut transforms = super::ProjectionTransforms {
                x_scale: crate::coordinates::AxisScale::Linear,
                y_scale: crate::coordinates::AxisScale::Linear,
                x_scaled_range: x_range,
                y_scaled_range: y_range,
                x_reversed: false,
                y_reversed: false,
                x_breaks: Vec::new(),
                y_breaks: Vec::new(),
                x_break_map: None,
                y_break_map: None,
                aspect: crate::coordinates::Aspect::Auto,
                base_pixel_box: pixel_box,
                coordinates: None,
                coord_projected_ranges: None,
                slot_remap: [None, None],
            };
            if target_horizontal {
                transforms.x_reversed = mapping.reversed;
                transforms.x_break_map = mapping.map.cloned();
            } else {
                transforms.y_reversed = mapping.reversed;
                transforms.y_break_map = mapping.map.cloned();
            }
            Some(crate::data::source::source_arc(transforms)?)
        };
        Ok(Self {
            x_range,
            y_range,
            pixel_box,
            mark_slot: None,
            category_counts: if target_horizontal {
                [category_count, None]
            } else {
                [None, category_count]
            },
            transforms,
        })
    }

    pub(crate) fn borrowed_mapping(&self, side: AxisSide) -> super::BorrowedAxisMapping {
        let mapping = self.axis_mapping(side);
        super::BorrowedAxisMapping {
            scaled_range: mapping.scaled_range,
            reversed: mapping.reversed,
            map: mapping.map.cloned(),
        }
    }

    /// Build a normalized 1D projection from a supplier's already-evaluated mapping.
    pub(crate) fn from_borrowed_mapping(
        target_horizontal: bool,
        panel: PixelRect,
        mapping: &super::BorrowedAxisMapping,
    ) -> Result<Self, crate::Error> {
        Self::from_borrowed_mapping_with_categories(target_horizontal, panel, mapping, None)
    }

    /// Build a normalized 1D projection retaining the supplier category count.
    pub(crate) fn from_borrowed_mapping_with_categories(
        target_horizontal: bool,
        panel: PixelRect,
        mapping: &super::BorrowedAxisMapping,
        category_count: Option<usize>,
    ) -> Result<Self, crate::Error> {
        let unit = (0., 1.);
        let (x_range, y_range) = if target_horizontal {
            (mapping.scaled_range, unit)
        } else {
            (unit, mapping.scaled_range)
        };
        let pixel_box = panel.as_tuple();
        let transforms = if !mapping.reversed && mapping.map.is_none() {
            None
        } else {
            let mut transforms = super::ProjectionTransforms {
                x_scale: crate::coordinates::AxisScale::Linear,
                y_scale: crate::coordinates::AxisScale::Linear,
                x_scaled_range: x_range,
                y_scaled_range: y_range,
                x_reversed: false,
                y_reversed: false,
                x_breaks: Vec::new(),
                y_breaks: Vec::new(),
                x_break_map: None,
                y_break_map: None,
                aspect: crate::coordinates::Aspect::Auto,
                base_pixel_box: pixel_box,
                coordinates: None,
                coord_projected_ranges: None,
                slot_remap: [None, None],
            };
            if target_horizontal {
                transforms.x_reversed = mapping.reversed;
                transforms.x_break_map.clone_from(&mapping.map);
            } else {
                transforms.y_reversed = mapping.reversed;
                transforms.y_break_map.clone_from(&mapping.map);
            }
            Some(crate::data::source::source_arc(transforms)?)
        };
        Ok(Self {
            x_range,
            y_range,
            pixel_box,
            mark_slot: None,
            category_counts: if target_horizontal {
                [category_count, None]
            } else {
                [None, category_count]
            },
            transforms,
        })
    }

    pub(crate) fn project_axis_with_scaled(
        &self,
        side: AxisSide,
        value: f64,
        other: f64,
    ) -> (f64, Option<f64>) {
        let ((px, py), (sx, sy)) = match side {
            AxisSide::Bottom => self.project_with_scaled(value, other),
            AxisSide::Left => self.project_with_scaled(other, value),
        };
        match side {
            AxisSide::Bottom => (px, sx),
            AxisSide::Left => (py, sy),
        }
    }

    pub(crate) fn with_transforms_from(mut self, other: &Self) -> Self {
        if let Some(t) = &other.transforms {
            if let Ok(mut updated) = self.clone().with_axis_transforms(
                t.x_scale.clone(),
                t.y_scale.clone(),
                t.x_reversed,
                t.y_reversed,
                t.x_breaks.clone(),
                t.y_breaks.clone(),
                t.aspect,
            ) {
                if let Some(coords) = &t.coordinates {
                    if let Ok(with_c) = updated.clone().with_coordinates(coords) {
                        updated = with_c;
                    }
                }
                if t.slot_remap[0].is_some() || t.slot_remap[1].is_some() {
                    updated = updated.with_slots(t.slot_remap.clone());
                }
                return updated;
            }
            self.transforms = Some(std::sync::Arc::clone(t));
        }
        self
    }

    /// Attach exact category slot-center remapping for overlaid categorical scientific layers
    /// so every local category bin `[k, k + 1)` aligns to its host category's exact tick center
    /// while preserving bar widths, dodges, violin curves, and jitter offsets.
    #[must_use]
    pub(crate) fn with_category_slot_remap(
        self,
        remap: [Option<std::sync::Arc<[f64]>>; 2],
    ) -> Self {
        self.with_slots(remap.map(|m| {
            m.map(|centers| {
                std::sync::Arc::new(crate::plots::shared_x::positions::SlotMap::categorical(
                    centers,
                ))
            })
        }))
    }

    pub(crate) fn with_position_slots(
        self,
        side: usize,
        slots: std::sync::Arc<crate::plots::shared_x::positions::SlotMap>,
    ) -> Self {
        let mut remap = self
            .transforms
            .as_ref()
            .map_or([None, None], |t| t.slot_remap.clone());
        remap[side] = Some(slots);
        self.with_slots(remap)
    }

    fn with_slots(
        mut self,
        remap: [Option<std::sync::Arc<crate::plots::shared_x::positions::SlotMap>>; 2],
    ) -> Self {
        if remap[0].is_none() && remap[1].is_none() {
            return self;
        }
        let mut t = if let Some(existing) = self.transforms.as_deref() {
            existing.clone()
        } else {
            super::ProjectionTransforms {
                x_scale: crate::coordinates::AxisScale::Linear,
                y_scale: crate::coordinates::AxisScale::Linear,
                x_scaled_range: self.x_range,
                y_scaled_range: self.y_range,
                x_reversed: false,
                y_reversed: false,
                x_breaks: Vec::new(),
                y_breaks: Vec::new(),
                x_break_map: None,
                y_break_map: None,
                aspect: crate::coordinates::Aspect::Auto,
                base_pixel_box: self.pixel_box,
                coordinates: None,
                coord_projected_ranges: None,
                slot_remap: [None, None],
            }
        };
        t.slot_remap = remap;
        self.transforms = Some(std::sync::Arc::new(t));
        self
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "attaches coherent x/y scale, direction, break and aspect state in one pass"
    )]
    pub(crate) fn with_axis_transforms(
        mut self,
        x_scale: crate::coordinates::AxisScale,
        y_scale: crate::coordinates::AxisScale,
        x_reversed: bool,
        y_reversed: bool,
        x_breaks: Vec<crate::coordinates::AxisInterval>,
        y_breaks: Vec<crate::coordinates::AxisInterval>,
        aspect: crate::coordinates::Aspect,
    ) -> Result<Self, crate::Error> {
        let is_default = x_scale.is_linear()
            && y_scale.is_linear()
            && !x_reversed
            && !y_reversed
            && x_breaks.is_empty()
            && y_breaks.is_empty()
            && aspect == crate::coordinates::Aspect::Auto;
        if is_default {
            self.transforms = None;
            return Ok(self);
        }
        let x_scaled_range = x_scale.validate_range(self.x_range, "x-axis")?;
        let y_scaled_range = y_scale.validate_range(self.y_range, "y-axis")?;
        let x_break_map =
            crate::coordinates::scale::PiecewiseBreakMap::build(self.x_range, &x_scale, &x_breaks)?;
        let y_break_map =
            crate::coordinates::scale::PiecewiseBreakMap::build(self.y_range, &y_scale, &y_breaks)?;
        let base_pixel_box = self.pixel_box;
        self.pixel_box = aspect.apply_to_box(
            base_pixel_box,
            x_scaled_range.1 - x_scaled_range.0,
            y_scaled_range.1 - y_scaled_range.0,
        );
        self.transforms = Some(std::sync::Arc::new(super::ProjectionTransforms {
            x_scale,
            y_scale,
            x_scaled_range,
            y_scaled_range,
            x_reversed,
            y_reversed,
            x_breaks,
            y_breaks,
            x_break_map,
            y_break_map,
            aspect,
            base_pixel_box,
            coordinates: None,
            coord_projected_ranges: None,
            slot_remap: [None, None],
        }));
        Ok(self)
    }

    /// Attach a joint 2D coordinate projection applied after 1D axis scales.
    pub(crate) fn with_coordinates(
        mut self,
        coords: &crate::coordinates::Coordinates,
    ) -> Result<Self, crate::Error> {
        if coords.is_cartesian() {
            return Ok(self);
        }
        let mut t = if let Some(existing) = self.transforms.as_deref() {
            existing.clone()
        } else {
            super::ProjectionTransforms {
                x_scale: crate::coordinates::AxisScale::Linear,
                y_scale: crate::coordinates::AxisScale::Linear,
                x_scaled_range: self.x_range,
                y_scaled_range: self.y_range,
                x_reversed: false,
                y_reversed: false,
                x_breaks: Vec::new(),
                y_breaks: Vec::new(),
                x_break_map: None,
                y_break_map: None,
                aspect: crate::coordinates::Aspect::Auto,
                base_pixel_box: self.pixel_box,
                coordinates: None,
                coord_projected_ranges: None,
                slot_remap: [None, None],
            }
        };
        let proj_bounds = coords.projected_bounds((t.x_scaled_range, t.y_scaled_range))?;
        self.pixel_box = t.aspect.apply_to_box(
            t.base_pixel_box,
            proj_bounds.0 .1 - proj_bounds.0 .0,
            proj_bounds.1 .1 - proj_bounds.1 .0,
        );
        t.coordinates = Some(std::sync::Arc::new(coords.clone()));
        t.coord_projected_ranges = Some(proj_bounds);
        self.transforms = Some(std::sync::Arc::new(t));
        Ok(self)
    }

    /// Borrow any attached joint 2D coordinate projection.
    #[must_use]
    pub(crate) fn coordinates(&self) -> Option<&crate::coordinates::Coordinates> {
        self.transforms
            .as_ref()
            .and_then(|t| t.coordinates.as_deref())
    }

    /// Projected plane ranges `((xmin, xmax), (ymin, ymax))` when custom 2D coordinates are active.
    #[must_use]
    pub(crate) fn coord_projected_ranges(&self) -> Option<((f64, f64), (f64, f64))> {
        self.transforms
            .as_ref()
            .and_then(|t| t.coord_projected_ranges)
    }

    /// Opaque identity of the custom scale attached to one primary axis, if any.
    pub(crate) fn axis_scale_transform_id(
        &self,
        side: AxisSide,
    ) -> Option<&crate::coordinates::ProjectionTransformId> {
        self.axis_mapping(side).scale.transform_identity()
    }

    /// Opaque identity of the attached joint 2D coordinate transform, if any.
    pub(crate) fn coordinates_transform_id(
        &self,
    ) -> Option<&crate::coordinates::ProjectionTransformId> {
        self.transforms
            .as_deref()
            .and_then(|transforms| transforms.coordinates.as_deref())
            .and_then(|coordinates| coordinates.transform_identity())
    }

    /// Lazily yield the custom transform identities referenced by this frozen projection.
    pub(crate) fn custom_transform_ids(
        &self,
    ) -> impl Iterator<Item = &crate::coordinates::ProjectionTransformId> + '_ {
        self.transforms
            .as_deref()
            .into_iter()
            .flat_map(|transforms| {
                let x = transforms.x_scale.transform_identity();
                let y = transforms.y_scale.transform_identity();
                let coordinates = transforms
                    .coordinates
                    .as_deref()
                    .and_then(|coordinates| coordinates.transform_identity());
                [x, y, coordinates].into_iter().flatten()
            })
    }

    /// Map a point already in the joint 2D coordinate projected plane into canvas math-style pixels.
    #[must_use]
    pub(crate) fn project_plane_point(&self, cx: f64, cy: f64) -> Option<(f64, f64)> {
        let tr = self.transforms.as_ref()?;
        let (prx, pry) = tr.coord_projected_ranges?;
        let span_x = prx.1 - prx.0;
        let span_y = pry.1 - pry.0;
        if !cx.is_finite()
            || !cy.is_finite()
            || !span_x.is_finite()
            || !span_y.is_finite()
            || span_x <= 0.0
            || span_y <= 0.0
        {
            return None;
        }
        let mut fx = (cx - prx.0) / span_x;
        let mut fy = (cy - pry.0) / span_y;
        if tr.x_reversed {
            fx = 1.0 - fx;
        }
        if tr.y_reversed {
            fy = 1.0 - fy;
        }
        let (x0, x1, y0, y1) = self.pixel_box;
        Some((x0 + fx * (x1 - x0), y0 + fy * (y1 - y0)))
    }

    /// Whether a non-Cartesian joint 2D coordinate system is attached.
    #[must_use]
    pub(crate) fn has_custom_coordinates(&self) -> bool {
        self.transforms
            .as_ref()
            .is_some_and(|t| t.coordinates.is_some())
    }

    /// True if any attached 1D axis scale or 2D coordinate system carries user callbacks.
    #[must_use]
    pub(crate) fn has_callbacks(&self) -> bool {
        let Some(tr) = &self.transforms else {
            return false;
        };
        tr.x_scale.is_function()
            || tr.y_scale.is_function()
            || tr.coordinates.as_ref().is_some_and(|c| c.has_callbacks())
    }

    /// Invert a math-style canvas pixel position `(px, py)` through joint 2D coordinates
    /// and 1D scales, rejecting candidates inside open break intervals.
    #[allow(
        dead_code,
        reason = "shared 2D coordinate inverse consumed by Plot/PickFrame unproject"
    )]
    pub(crate) fn unproject_2d(
        &self,
        px: f64,
        py: f64,
    ) -> Result<crate::coordinates::Inverse2D, crate::Error> {
        use crate::coordinates::Inverse2D;
        if !px.is_finite() || !py.is_finite() {
            return Ok(Inverse2D::None);
        }
        let (x0, x1, y0, y1) = self.pixel_box;
        let width = x1 - x0;
        let height = y1 - y0;
        if width <= 0.0 || height <= 0.0 || px < x0 || px > x1 || py < y0 || py > y1 {
            return Ok(Inverse2D::None);
        }
        let Some(tr) = &self.transforms else {
            return Ok(self
                .unproject(px, py)
                .map_or(Inverse2D::None, |(x, y)| Inverse2D::Unique([x, y])));
        };
        let (Some(coords), Some((prx, pry))) = (&tr.coordinates, tr.coord_projected_ranges) else {
            return Ok(self
                .unproject(px, py)
                .map_or(Inverse2D::None, |(x, y)| Inverse2D::Unique([x, y])));
        };
        let mut fx = (px - x0) / width;
        let mut fy = (py - y0) / height;
        if tr.x_reversed {
            fx = 1.0 - fx;
        }
        if tr.y_reversed {
            fy = 1.0 - fy;
        }
        let plane = [prx.0 + fx * (prx.1 - prx.0), pry.0 + fy * (pry.1 - pry.0)];
        let raw = coords.inverse(plane)?;
        let x_lo = self.x_range.0.min(self.x_range.1);
        let x_hi = self.x_range.0.max(self.x_range.1);
        let y_lo = self.y_range.0.min(self.y_range.1);
        let y_hi = self.y_range.0.max(self.y_range.1);
        let x_tol = 1e-9 * (x_hi - x_lo).max(1.0);
        let y_tol = 1e-9 * (y_hi - y_lo).max(1.0);
        let invert_candidate = |[su, sv]: [f64; 2]| -> Option<[f64; 2]> {
            let src_u = tr.x_scale.inverse(su).ok()?;
            let src_v = tr.y_scale.inverse(sv).ok()?;
            if !src_u.is_finite()
                || !src_v.is_finite()
                || src_u < x_lo - x_tol
                || src_u > x_hi + x_tol
                || src_v < y_lo - y_tol
                || src_v > y_hi + y_tol
            {
                return None;
            }
            if tr.x_breaks.iter().any(|b| b.contains_open(src_u))
                || tr.y_breaks.iter().any(|b| b.contains_open(src_v))
            {
                return None;
            }
            Some([src_u, src_v])
        };
        Ok(match raw {
            Inverse2D::Unique(p) => invert_candidate(p).map_or(Inverse2D::None, Inverse2D::Unique),
            Inverse2D::Multiple(pts) => {
                Inverse2D::many(pts.into_iter().filter_map(invert_candidate).collect())
            }
            other => other,
        })
    }

    pub(crate) fn x_scale(&self) -> crate::coordinates::AxisScale {
        self.transforms
            .as_ref()
            .map_or(crate::coordinates::AxisScale::Linear, |t| t.x_scale.clone())
    }

    pub(crate) fn y_scale(&self) -> crate::coordinates::AxisScale {
        self.transforms
            .as_ref()
            .map_or(crate::coordinates::AxisScale::Linear, |t| t.y_scale.clone())
    }

    pub(crate) fn x_breaks(&self) -> &[crate::coordinates::AxisInterval] {
        self.transforms.as_ref().map_or(&[], |t| &t.x_breaks)
    }

    pub(crate) fn y_breaks(&self) -> &[crate::coordinates::AxisInterval] {
        self.transforms.as_ref().map_or(&[], |t| &t.y_breaks)
    }

    /// Borrow the same one-dimensional mapping for marks and continuous ticks.
    pub(crate) fn axis_mapping(&self, side: AxisSide) -> AxisMapping<'_> {
        match (self.transforms.as_deref(), side) {
            (Some(t), AxisSide::Bottom) => AxisMapping {
                scale: &t.x_scale,
                scaled_range: t.x_scaled_range,
                reversed: t.x_reversed,
                breaks: &t.x_breaks,
                map: t.x_break_map.as_ref(),
            },
            (Some(t), AxisSide::Left) => AxisMapping {
                scale: &t.y_scale,
                scaled_range: t.y_scaled_range,
                reversed: t.y_reversed,
                breaks: &t.y_breaks,
                map: t.y_break_map.as_ref(),
            },
            (None, _) => AxisMapping {
                scale: &crate::coordinates::AxisScale::Linear,
                scaled_range: match side {
                    AxisSide::Bottom => self.x_range,
                    AxisSide::Left => self.y_range,
                },
                reversed: false,
                breaks: &[],
                map: None,
            },
        }
    }

    /// Fit across a removed strip with the same pixel scale as the retained
    /// pieces. Use this continuous ordinate for distances and curvature. Compute the
    /// drawable ordinate from the same scale evaluation, if it survives.
    pub(crate) fn connection_axis(
        &self,
        side: AxisSide,
        value: f64,
    ) -> crate::Result<(f64, Option<f64>)> {
        let axis = self.native_axis(side);
        let value = self.remap_axis_value(axis.slot, value)?;
        let mapping = self.axis_mapping(side);
        let scaled = mapping
            .scale
            .forward(value)
            .map_err(|e| e.with_prefix(axis.name))?;
        let actual = mapping.project_scaled(
            scaled,
            axis.start,
            axis.end,
            self.category_counts[axis.slot],
        );
        let continuous = match mapping.map {
            Some(map) => {
                let span = axis.end - axis.start;
                map.continuous_fraction(scaled - mapping.scaled_range.0)
                    * if mapping.reversed { -span } else { span }
            }
            None => actual,
        };
        let visible = if mapping.in_break(value) {
            None
        } else if actual.is_finite() {
            Some(actual)
        } else {
            return Err(crate::Error::Data(
                format!(
                    "{} coordinate {value} cannot be projected into the panel domain",
                    axis.name
                )
                .into(),
            ));
        };
        Ok((continuous, visible))
    }

    pub(crate) fn x_reversed(&self) -> bool {
        self.transforms.as_ref().is_some_and(|t| t.x_reversed)
    }

    pub(crate) fn y_reversed(&self) -> bool {
        self.transforms.as_ref().is_some_and(|t| t.y_reversed)
    }

    pub(crate) fn x_gap_fractions(&self) -> &[(f64, f64)] {
        self.transforms
            .as_ref()
            .and_then(|t| t.x_break_map.as_ref())
            .map_or(&[], crate::coordinates::scale::PiecewiseBreakMap::gaps)
    }

    pub(crate) fn y_gap_fractions(&self) -> &[(f64, f64)] {
        self.transforms
            .as_ref()
            .and_then(|t| t.y_break_map.as_ref())
            .map_or(&[], crate::coordinates::scale::PiecewiseBreakMap::gaps)
    }

    /// Open strips in final canvas space, after reversal and quantization.
    pub(crate) fn canvas_breaks(
        &self,
    ) -> Result<(Vec<AxisInterval>, Vec<AxisInterval>), crate::Error> {
        let mut x_breaks = Vec::new();
        let mut y_breaks = Vec::new();
        crate::data::source::reserve_source(&mut x_breaks, self.x_gap_fractions().len())?;
        crate::data::source::reserve_source(&mut y_breaks, self.y_gap_fractions().len())?;
        for (side, breaks) in [
            (AxisSide::Bottom, &mut x_breaks),
            (AxisSide::Left, &mut y_breaks),
        ] {
            for (first, second) in self.axis_scaled_gaps(side) {
                crate::operation::check()?;
                let first = self.try_project_scaled_axis(side, first)?;
                let second = self.try_project_scaled_axis(side, second)?;
                let lower = first.min(second);
                let upper = first.max(second);
                if lower < upper {
                    if breaks.len() == breaks.capacity() {
                        crate::data::source::reserve_source(breaks, 1)?;
                    }
                    breaks.push(AxisInterval::open(lower, upper)?);
                }
            }
        }
        Ok((x_breaks, y_breaks))
    }

    /// Scaled gap boundaries for one axis, matching the frozen break map.
    pub(crate) fn axis_scaled_gaps(&self, side: AxisSide) -> impl Iterator<Item = (f64, f64)> + '_ {
        let map = self.transforms.as_ref().and_then(|transforms| match side {
            AxisSide::Bottom => transforms.x_break_map.as_ref(),
            AxisSide::Left => transforms.y_break_map.as_ref(),
        });
        map.into_iter()
            .flat_map(crate::coordinates::scale::PiecewiseBreakMap::scaled_gaps)
    }

    /// Project an already-scaled axis coordinate through the frozen axis mapping.
    pub(crate) fn try_project_scaled_axis(
        &self,
        side: AxisSide,
        scaled: f64,
    ) -> Result<f64, crate::Error> {
        if !scaled.is_finite() {
            return Err(crate::Error::Data(
                "projected placement coordinates must be finite".into(),
            ));
        }
        self.validate_pixel_box()?;
        self.validate_axis(side)?;
        let mapping = self.axis_mapping(side);
        let (start, end) = match side {
            AxisSide::Bottom => {
                let (x0, x1, _, _) = self.pixel_box;
                (x0, x1)
            }
            AxisSide::Left => {
                let (_, _, y0, y1) = self.pixel_box;
                (y0, y1)
            }
        };
        let px = mapping.project_scaled(
            scaled,
            start,
            end,
            self.category_counts[usize::from(side == AxisSide::Left)],
        );
        if !px.is_finite() {
            return Err(crate::Error::Data(
                "axis gap cannot be projected into the panel domain".into(),
            ));
        }
        Ok(px)
    }

    /// Invert a math-style canvas pixel position `(px, py)` back into raw scientific `(x, y)`.
    /// Returns `None` if outside the panel box, inside an open axis break gap, or outside the inverse domain.
    #[must_use]
    pub fn unproject(&self, px: f64, py: f64) -> Option<(f64, f64)> {
        if !px.is_finite() || !py.is_finite() {
            return None;
        }
        if self.has_custom_coordinates() {
            return match self.unproject_2d(px, py).ok()? {
                crate::coordinates::Inverse2D::Unique([u, v]) => Some((u, v)),
                _ => None,
            };
        }
        let (x0, x1, y0, y1) = self.pixel_box;
        let w = x1 - x0;
        let h = y1 - y0;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let mut fx = (px - x0) / w;
        let mut fy = (py - y0) / h;
        if let Some(t) = &self.transforms {
            if t.x_reversed {
                fx = 1.0 - fx;
            }
            if t.y_reversed {
                fy = 1.0 - fy;
            }
            let sx = match &t.x_break_map {
                Some(map) => map.unproject_fraction(fx)?,
                None => t.x_scaled_range.0 + fx * (t.x_scaled_range.1 - t.x_scaled_range.0),
            };
            let sy = match &t.y_break_map {
                Some(map) => map.unproject_fraction(fy)?,
                None => t.y_scaled_range.0 + fy * (t.y_scaled_range.1 - t.y_scaled_range.0),
            };
            let x = t.x_scale.inverse(sx).ok()?;
            let y = t.y_scale.inverse(sy).ok()?;
            Some((x, y))
        } else {
            let x = self.x_range.0 + fx * (self.x_range.1 - self.x_range.0);
            let y = self.y_range.0 + fy * (self.y_range.1 - self.y_range.0);
            (x.is_finite() && y.is_finite()).then_some((x, y))
        }
    }

    pub(crate) fn with_categories(mut self, counts: [Option<usize>; 2]) -> Self {
        self.category_counts = counts;
        self
    }

    /// All points of a positioned mark, including its outer edges, belong
    /// to one slot even when the next slot is not adjacent in data space.
    pub(crate) fn for_mark_slot(&self, index: usize) -> Self {
        Self {
            mark_slot: Some(index),
            ..self.clone()
        }
    }

    pub(crate) fn has_slot_remap(&self, axis: usize) -> bool {
        self.transforms
            .as_ref()
            .is_some_and(|t| t.slot_remap[axis].is_some())
    }

    pub(crate) fn category_counts(&self) -> [Option<usize>; 2] {
        self.category_counts
    }

    /// Project a data coordinate `(x, y)` returning `None` if outside the valid scale/break domain.
    #[must_use]
    pub(crate) fn project_checked(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let (px, py) = self.project(x, y);
        (px.is_finite() && py.is_finite()).then_some((px, py))
    }

    fn native_axis(&self, side: AxisSide) -> NativeAxisSpec {
        let (x0, x1, y0, y1) = self.pixel_box;
        match side {
            AxisSide::Bottom => NativeAxisSpec {
                range: self.x_range,
                start: x0,
                end: x1,
                slot: 0,
                name: "x-axis",
            },
            AxisSide::Left => NativeAxisSpec {
                range: self.y_range,
                start: y0,
                end: y1,
                slot: 1,
                name: "y-axis",
            },
        }
    }

    fn validate_domain(range: (f64, f64), axis_name: &str) -> Result<(), crate::Error> {
        if !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
            return Err(crate::Error::Data(
                format!("{axis_name} has an invalid projection domain").into(),
            ));
        }
        Ok(())
    }

    fn validate_axis(&self, side: AxisSide) -> Result<(), crate::Error> {
        let axis = self.native_axis(side);
        Self::validate_domain(axis.range, axis.name)?;
        Self::validate_domain(self.axis_mapping(side).scaled_range, axis.name)
    }

    fn validate_pixel_box(&self) -> Result<(), crate::Error> {
        let (x0, x1, y0, y1) = self.pixel_box;
        if ![x0, x1, y0, y1].into_iter().all(f64::is_finite) || x1 <= x0 || y1 <= y0 {
            return Err(crate::Error::Data(
                "panel has an invalid projection box".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn remap_axis_value(&self, slot: usize, value: f64) -> Result<f64, crate::Error> {
        self.transforms
            .as_ref()
            .and_then(|t| t.slot_remap[slot].as_ref())
            .map_or(Ok(value), |map| map.place(value, self.mark_slot))
    }

    pub(crate) fn try_project_physical_axis(
        &self,
        side: AxisSide,
        value: f64,
    ) -> Result<f64, crate::Error> {
        let axis = self.native_axis(side);
        self.axis_mapping(side).try_project(
            value,
            axis.start,
            axis.end,
            self.category_counts[axis.slot],
            axis.name,
        )
    }

    fn try_project_native_axis(&self, side: AxisSide, value: f64) -> Result<f64, crate::Error> {
        let axis = self.native_axis(side);
        let value = self.remap_axis_value(axis.slot, value)?;
        self.try_project_physical_axis(side, value)
    }

    /// Fallibly project an already-remapped physical data coordinate `(x, y)` into
    /// math-style canvas space without applying `slot_remap` again.
    pub(crate) fn try_project_physical(&self, x: f64, y: f64) -> Result<(f64, f64), crate::Error> {
        #[cfg(test)]
        PROJECT_CALLS.with(|calls| calls.set(calls.get() + 1));
        if !x.is_finite() || !y.is_finite() {
            return Err(crate::Error::Data(
                "projected placement coordinates must be finite".into(),
            ));
        }
        self.validate_axis(AxisSide::Bottom)?;
        self.validate_axis(AxisSide::Left)?;
        self.validate_pixel_box()?;
        if let Some(t) = &self.transforms {
            if let Some(coords) = &t.coordinates {
                return self.try_project_coordinates(t, coords, x, y);
            }
        }
        let px = self.try_project_physical_axis(AxisSide::Bottom, x)?;
        let py = self.try_project_physical_axis(AxisSide::Left, y)?;
        Ok((px, py))
    }

    /// Test the actual data coordinates of a mark, including category slot remapping.
    pub(crate) fn in_open_break(&self, x: f64, y: f64) -> crate::Result<bool> {
        for (slot, raw, gaps) in [(0, x, self.x_breaks()), (1, y, self.y_breaks())] {
            if !gaps.is_empty() {
                let value = self.remap_axis_value(slot, raw)?;
                if gaps.iter().any(|g| g.contains_open(value)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Fallibly project a numeric data coordinate `(x, y)` into math-style canvas space,
    /// propagating scale/coordinate errors and rejecting open breaks and invalid domains.
    pub(crate) fn try_project(&self, x: f64, y: f64) -> Result<(f64, f64), crate::Error> {
        let x = self.remap_axis_value(0, x)?;
        let y = self.remap_axis_value(1, y)?;
        self.try_project_physical(x, y)
    }

    /// Validate one primary axis projection without invoking a scale callback.
    pub(crate) fn precheck_primary_axis(
        &self,
        side: AxisSide,
        axis_name: &str,
    ) -> Result<(), crate::Error> {
        if self.has_custom_coordinates() {
            return Err(crate::Error::Data(
                format!(
                    "{axis_name}: cannot project a single scientific axis coordinate on a joint non-separable 2D coordinate projection"
                )
                .into(),
            ));
        }
        self.validate_pixel_box()?;
        self.validate_axis(side)?;
        Ok(())
    }

    /// Validate one primary axis coordinate and break membership without scale callbacks.
    pub(crate) fn precheck_axis_value(
        &self,
        side: AxisSide,
        value: f64,
        axis_name: &str,
    ) -> Result<(), crate::Error> {
        if !value.is_finite() {
            return Err(crate::Error::Data(
                "projected placement coordinates must be finite".into(),
            ));
        }
        self.precheck_primary_axis(side, axis_name)?;
        let mapping = self.axis_mapping(side);
        if mapping.in_break(value) {
            return Err(crate::Error::Data(
                format!("{axis_name} coordinate {value} lies inside an open axis break").into(),
            ));
        }
        let _ = mapping.scale.evaluate_projection_value(value)?;
        Ok(())
    }

    /// Validate a frozen already-scaled secondary mapping without running callbacks.
    pub(crate) fn precheck_scaled_mapping(
        &self,
        mapping: &crate::layout::panel::BorrowedAxisMapping,
        axis_name: &str,
    ) -> Result<(), crate::Error> {
        if self.has_custom_coordinates() {
            return Err(crate::Error::Data(
                format!(
                    "{axis_name}: cannot project a secondary axis on a joint non-separable 2D coordinate projection"
                )
                .into(),
            ));
        }
        self.validate_pixel_box()?;
        if !mapping.scaled_range.0.is_finite()
            || !mapping.scaled_range.1.is_finite()
            || mapping.scaled_range.0 >= mapping.scaled_range.1
        {
            return Err(crate::Error::Data(
                format!("{axis_name} has an invalid projection domain").into(),
            ));
        }
        Ok(())
    }

    /// Project an already-scaled secondary coordinate through its frozen mapping.
    pub(crate) fn try_project_scaled_mapping(
        &self,
        side: AxisSide,
        mapping: &crate::layout::panel::BorrowedAxisMapping,
        scaled: f64,
        axis_name: &str,
    ) -> Result<f64, crate::Error> {
        if !scaled.is_finite() {
            return Err(crate::Error::Data(
                format!("{axis_name} coordinate cannot be projected into the panel domain").into(),
            ));
        }
        self.precheck_scaled_mapping(mapping, axis_name)?;
        let (start, end) = match side {
            AxisSide::Bottom => {
                let (x0, x1, _, _) = self.pixel_box;
                (x0, x1)
            }
            AxisSide::Left => {
                let (_, _, y0, y1) = self.pixel_box;
                (y0, y1)
            }
        };
        let linear = crate::coordinates::AxisScale::Linear;
        let axis_mapping = AxisMapping {
            scale: &linear,
            scaled_range: mapping.scaled_range,
            reversed: mapping.reversed,
            breaks: &[],
            map: mapping.map.as_ref(),
        };
        axis_mapping.try_project(scaled, start, end, None, axis_name)
    }

    /// Fallibly project one numeric data coordinate on a single separable Cartesian axis
    /// into math-style canvas space without touching the perpendicular axis's scale,
    /// breaks, or callbacks. Rejects joint non-separable 2D coordinate projections.
    pub(crate) fn try_project_axis(&self, side: AxisSide, value: f64) -> Result<f64, crate::Error> {
        #[cfg(test)]
        PROJECT_CALLS.with(|calls| calls.set(calls.get() + 1));
        if !value.is_finite() {
            return Err(crate::Error::Data(
                "projected placement coordinates must be finite".into(),
            ));
        }
        if self.has_custom_coordinates() {
            return Err(crate::Error::Data(
                "cannot project a single scientific axis coordinate on a joint non-separable 2D coordinate projection"
                    .into(),
            ));
        }
        self.validate_pixel_box()?;
        self.validate_axis(side)?;
        self.try_project_native_axis(side, value)
    }

    fn try_project_coordinates(
        &self,
        t: &super::ProjectionTransforms,
        coords: &crate::coordinates::Coordinates,
        x: f64,
        y: f64,
    ) -> Result<(f64, f64), crate::Error> {
        if t.x_breaks.iter().any(|b| b.contains_open(x)) {
            return Err(crate::Error::Data(
                format!("x-axis coordinate {x} lies inside an open axis break").into(),
            ));
        }
        if t.y_breaks.iter().any(|b| b.contains_open(y)) {
            return Err(crate::Error::Data(
                format!("y-axis coordinate {y} lies inside an open axis break").into(),
            ));
        }
        let sx = t
            .x_scale
            .forward(x)
            .map_err(|err| err.with_prefix("x-axis"))?;
        let sy = t
            .y_scale
            .forward(y)
            .map_err(|err| err.with_prefix("y-axis"))?;
        let [cx, cy] = coords.forward([sx, sy])?;
        self.project_plane_point(cx, cy)
            .filter(|(px, py)| px.is_finite() && py.is_finite())
            .ok_or_else(|| {
                crate::Error::Data(
                    "coordinate projection has an invalid projected range or non-finite result"
                        .into(),
                )
            })
    }

    /// Project a single data point to pixel coordinates.
    ///
    /// Returns `(px, py)` in math-style canvas space: data `y_max` maps
    /// to `pixel_box.y1` (top of the plot area), and data `y_min` maps
    /// to `pixel_box.y0` (bottom). Backends perform any native coordinate
    /// conversion at the final drawing boundary.
    pub fn project(&self, x: f64, y: f64) -> (f64, f64) {
        self.project_with_scaled(x, y).0
    }

    /// Project a single data point while retaining the unquantized 1D forward-scaled
    /// coordinates produced along the same evaluation path.
    pub(crate) fn project_with_scaled(
        &self,
        x: f64,
        y: f64,
    ) -> ((f64, f64), (Option<f64>, Option<f64>)) {
        let x = self.remap_axis_value(0, x).unwrap_or(f64::NAN);
        let y = self.remap_axis_value(1, y).unwrap_or(f64::NAN);
        self.project_physical_with_scaled(x, y)
    }

    /// Axis-domain feedback already uses physical coordinates. Do not
    /// interpret a physical boundary as a local category index.
    pub(crate) fn project_physical_with_scaled(
        &self,
        x: f64,
        y: f64,
    ) -> ((f64, f64), (Option<f64>, Option<f64>)) {
        #[cfg(test)]
        PROJECT_CALLS.with(|calls| calls.set(calls.get() + 1));
        let (x_min, x_max) = self.x_range;
        let (y_min, y_max) = self.y_range;
        let (x0, x1, y0, y1) = self.pixel_box;
        if let Some(t) = &self.transforms {
            if let (Some(coords), Some((prx, pry))) = (&t.coordinates, t.coord_projected_ranges) {
                if !x.is_finite()
                    || !y.is_finite()
                    || t.x_breaks.iter().any(|b| b.contains_open(x))
                    || t.y_breaks.iter().any(|b| b.contains_open(y))
                {
                    return ((f64::NAN, f64::NAN), (None, None));
                }
                let (Ok(sx), Ok(sy)) = (t.x_scale.forward(x), t.y_scale.forward(y)) else {
                    return ((f64::NAN, f64::NAN), (None, None));
                };
                let Ok([cx, cy]) = coords.forward([sx, sy]) else {
                    return ((f64::NAN, f64::NAN), (None, None));
                };
                let span_x = prx.1 - prx.0;
                let span_y = pry.1 - pry.0;
                if span_x <= 0.0 || span_y <= 0.0 {
                    return ((f64::NAN, f64::NAN), (None, None));
                }
                let mut fx = (cx - prx.0) / span_x;
                let mut fy = (cy - pry.0) / span_y;
                if t.x_reversed {
                    fx = 1.0 - fx;
                }
                if t.y_reversed {
                    fy = 1.0 - fy;
                }
                return ((x0 + fx * (x1 - x0), y0 + fy * (y1 - y0)), (None, None));
            }
            let (sx, px) = self.axis_mapping(AxisSide::Bottom).forward_and_project(
                x,
                x0,
                x1,
                self.category_counts[0],
            );
            let (sy, py) = self.axis_mapping(AxisSide::Left).forward_and_project(
                y,
                y0,
                y1,
                self.category_counts[1],
            );
            return ((px, py), (sx, sy));
        }

        let px = project_axis(x, (x_min, x_max), x0, x1, self.category_counts[0], false);
        let py = project_axis(y, (y_min, y_max), y0, y1, self.category_counts[1], false);
        (
            (px, py),
            (x.is_finite().then_some(x), y.is_finite().then_some(y)),
        )
    }

    pub(crate) fn validate_span(
        &self,
        axis: AxisSide,
        source: (f64, f64),
        projected: (f64, f64),
        nonzero: bool,
        context: &str,
    ) -> Result<(), crate::Error> {
        let slot = usize::from(axis == AxisSide::Left);
        let source = (
            self.remap_axis_value(slot, source.0)?,
            self.remap_axis_value(slot, source.1)?,
        );
        self.validate_physical_span(axis, source, projected, nonzero, context)
    }

    /// Preserve a required scientific extent before retaining quantized operands.
    /// `nonzero` comes from the scientific aggregate, before cumulative addition.
    #[expect(
        clippy::float_cmp,
        reason = "exact projected endpoint identity, not a tolerance"
    )]
    pub(crate) fn validate_physical_span(
        &self,
        axis: AxisSide,
        source: (f64, f64),
        projected: (f64, f64),
        nonzero: bool,
        context: &str,
    ) -> Result<(), crate::Error> {
        let range = match axis {
            AxisSide::Bottom => self.x_range,
            AxisSide::Left => self.y_range,
        };
        // Wholly off-domain spans are not quantized by project_axis. Keep their
        // existing backend validation, without treating clipping as degeneracy.
        if nonzero
            && source.0.min(source.1) <= range.1
            && source.0.max(source.1) >= range.0
            && projected.0.is_finite()
            && projected.0 == projected.1
        {
            return Err(crate::Error::Render(format!(
                "{context}: nonzero span endpoints collapse at 1/1024 CSS-pixel coordinate precision"
            ).into()));
        }
        Ok(())
    }

    /// The data range of the x-axis.
    #[must_use]
    pub fn x_range(&self) -> (f64, f64) {
        self.x_range
    }

    /// The data range of the y-axis.
    #[must_use]
    pub fn y_range(&self) -> (f64, f64) {
        self.y_range
    }

    /// The pixel bounding box of the plot area.
    #[must_use]
    pub fn pixel_box(&self) -> (f64, f64, f64, f64) {
        self.pixel_box
    }

    /// The resolved plot panel in math-style canvas coordinates.
    #[must_use]
    pub fn panel_box(&self) -> PixelRect {
        let (x0, x1, y0, y1) = self.pixel_box;
        PixelRect::new(x0, x1, y0, y1)
    }

    /// Predict the plot-area box after additional side insets shrink or expand
    /// its base body, retaining non-cartesian conservative linear handling.
    /// Solve the minimal additional low-side/high-side inset pixels that place
    /// the actual plot-area edges at the requested physical coordinates.
    ///
    /// The returned pair is ordered as (low-coordinate side, high-coordinate
    /// side): CSS left/right for horizontal and CSS bottom/top for vertical.
    /// A centered aspect-constrained plot only shifts by half of a one-sided
    /// inset until its adjusted body becomes the limiting dimension; solving
    /// that piecewise mapping here avoids feedback-round convergence loops.
    #[expect(
        clippy::too_many_lines,
        reason = "one closed-form piecewise inverse covers linear, centered aspect and both-edge targets"
    )]
    pub(crate) fn alignment_insets_pixels(
        &self,
        pending: [f64; 4],
        horizontal: bool,
        target_low: Option<f64>,
        target_high: Option<f64>,
    ) -> (f64, f64) {
        if target_low.is_none() && target_high.is_none() {
            return (0.0, 0.0);
        }
        let linear = || {
            let current = self.pixel_box_after_inset_deltas(pending);
            let (low, high) = if horizontal {
                (current.x0, current.x1)
            } else {
                (current.y0, current.y1)
            };
            let low_delta = target_low.map_or(0.0, |target| (target - low).max(0.0));
            let high_delta = target_high.map_or(0.0, |target| (high - target).max(0.0));
            (low_delta, high_delta)
        };
        let Some(transforms) = self
            .transforms
            .as_deref()
            .filter(|transforms| transforms.coordinates.is_none())
        else {
            return linear();
        };
        let Some(ratio) = transforms.aspect.numeric_ratio() else {
            return linear();
        };
        let dx = transforms.x_scaled_range.1 - transforms.x_scaled_range.0;
        let dy = transforms.y_scaled_range.1 - transforms.y_scaled_range.0;
        if !dx.is_finite()
            || !dy.is_finite()
            || dx <= 0.0
            || dy <= 0.0
            || !ratio.is_finite()
            || ratio <= 0.0
        {
            return linear();
        }
        let desired = ratio * (dy / dx);
        if !desired.is_finite() || desired <= 0.0 {
            return linear();
        }
        let base = transforms.base_pixel_box;
        let (base_low, base_high, dimension, limit) = if horizontal {
            let low = base.0 + pending[0];
            let high = base.1 - pending[1];
            let other = (base.3 - pending[3]) - (base.2 + pending[2]);
            (low, high, high - low, other / desired)
        } else {
            let low = base.2 + pending[2];
            let high = base.3 - pending[3];
            let other = (base.1 - pending[1]) - (base.0 + pending[0]);
            (low, high, high - low, other * desired)
        };
        if !base_low.is_finite()
            || !base_high.is_finite()
            || !dimension.is_finite()
            || !limit.is_finite()
            || dimension <= 0.0
            || limit <= 0.0
        {
            return linear();
        }
        let current = self.pixel_box_after_inset_deltas(pending);
        let (current_low, current_high) = if horizontal {
            (current.x0, current.x1)
        } else {
            (current.y0, current.y1)
        };
        match (target_low, target_high) {
            (Some(target), None) => {
                if target <= current_low + 1e-9 {
                    return (0.0, 0.0);
                }
                let delta = if dimension <= limit + 1e-9 {
                    target - base_low
                } else {
                    let slack = dimension - limit;
                    let breakpoint = base_low + slack;
                    if target <= breakpoint + 1e-9 {
                        2.0 * (target - current_low)
                    } else {
                        target - base_low
                    }
                };
                (delta.max(0.0), 0.0)
            }
            (None, Some(target)) => {
                if target >= current_high - 1e-9 {
                    return (0.0, 0.0);
                }
                let delta = if dimension <= limit + 1e-9 {
                    base_high - target
                } else {
                    let slack = dimension - limit;
                    let breakpoint = base_high - slack;
                    if target >= breakpoint - 1e-9 {
                        2.0 * (current_high - target)
                    } else {
                        base_high - target
                    }
                };
                (0.0, delta.max(0.0))
            }
            (Some(low_target), Some(high_target)) => {
                if (low_target - current_low).abs() <= 1e-9
                    && (high_target - current_high).abs() <= 1e-9
                {
                    return (0.0, 0.0);
                }
                let low_delta = (low_target - base_low).max(0.0);
                let high_delta = (base_high - high_target).max(0.0);
                (low_delta, high_delta)
            }
            (None, None) => (0.0, 0.0),
        }
    }

    pub(crate) fn pixel_box_after_inset_deltas(&self, deltas: [f64; 4]) -> PixelRect {
        let [left, right, bottom, top] = deltas;
        if let Some(transforms) = self.transforms.as_deref() {
            if transforms.coordinates.is_none() {
                let base = transforms.base_pixel_box;
                let adjusted = (base.0 + left, base.1 - right, base.2 + bottom, base.3 - top);
                let dx = transforms.x_scaled_range.1 - transforms.x_scaled_range.0;
                let dy = transforms.y_scaled_range.1 - transforms.y_scaled_range.0;
                let (x0, x1, y0, y1) = transforms.aspect.apply_to_box(adjusted, dx, dy);
                return PixelRect::new(x0, x1, y0, y1);
            }
        }
        let current = self.pixel_box;
        PixelRect::new(
            current.0 + left,
            current.1 - right,
            current.2 + bottom,
            current.3 - top,
        )
    }

    /// Whether a data-space point lies within both resolved axis ranges.
    #[must_use]
    pub fn contains_data(&self, x: f64, y: f64) -> bool {
        x.is_finite()
            && y.is_finite()
            && x >= self.x_range.0
            && x <= self.x_range.1
            && y >= self.y_range.0
            && y <= self.y_range.1
    }
}

#[allow(clippy::float_cmp, reason = "exact domain endpoint identity")]
fn fraction(value: f64, range: (f64, f64)) -> f64 {
    if !value.is_finite() || !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
        f64::NAN
    } else if value == range.0 {
        0.0
    } else if value == range.1 {
        1.0
    } else {
        let difference = range.1 - range.0;
        let offset = value - range.0;
        if difference.is_finite() && offset.is_finite() {
            offset / difference
        } else {
            let scale = value.abs().max(range.0.abs()).max(range.1.abs());
            ((value / scale) - (range.0 / scale)) / ((range.1 / scale) - (range.0 / scale))
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AxisMapping<'a> {
    pub(crate) scale: &'a crate::coordinates::AxisScale,
    pub(crate) scaled_range: (f64, f64),
    pub(crate) reversed: bool,
    pub(super) breaks: &'a [crate::coordinates::AxisInterval],
    pub(crate) map: Option<&'a crate::coordinates::scale::PiecewiseBreakMap>,
}

impl AxisMapping<'_> {
    pub(super) fn in_break(self, value: f64) -> bool {
        self.breaks.iter().any(|b| b.contains_open(value))
    }

    fn scaled_unit(self, scaled: f64) -> Option<f64> {
        match self.map {
            Some(map) => map.project_scaled(scaled),
            None => Some(fraction(scaled, self.scaled_range)),
        }
    }

    pub(super) fn scaled_key(self, scaled: f64) -> Option<u64> {
        unit_key(self.scaled_unit(scaled)?, self.reversed)
    }

    pub(super) fn key(self, value: f64) -> crate::Result<Option<u64>> {
        Ok(self.scaled_key(self.scale.forward(value)?))
    }

    // Invert a data-directed fraction in scaled space for automatic singleton fallback.
    pub(super) fn scaled_at_offset(self, offset: usize, span: usize) -> crate::Result<Option<f64>> {
        if let Some(map) = self.map {
            return Ok(map.unproject_fraction(offset as f64 / span as f64));
        }
        crate::numeric::binary::affine(self.scaled_range.0, self.scaled_range.1, offset, span)
            .map(Some)
    }

    // Invert a data-directed fraction for the automatic singleton fallback.
    pub(super) fn at_offset(self, offset: usize, span: usize) -> crate::Result<Option<f64>> {
        let Some(scaled) = self.scaled_at_offset(offset, span)? else {
            return Ok(None);
        };
        self.scale.inverse(scaled).map(Some)
    }

    pub(super) fn project_scaled(
        self,
        scaled: f64,
        start: f64,
        end: f64,
        categories: Option<usize>,
    ) -> f64 {
        if !scaled.is_finite() {
            return f64::NAN;
        }
        if self.map.is_none() && self.scale.is_linear() && (!self.reversed || categories.is_some())
        {
            return project_axis(
                scaled,
                self.scaled_range,
                start,
                end,
                categories,
                self.reversed,
            );
        }
        let Some(unit) = self.scaled_unit(scaled) else {
            return f64::NAN;
        };
        if !unit.is_finite() {
            return f64::NAN;
        }
        if !(0.0..=1.0).contains(&unit) {
            let physical = if self.reversed { 1.0 - unit } else { unit };
            return start + physical * (end - start);
        }
        let position = (|| {
            let key = unit_key(unit, self.reversed)?;
            let (origin, span) = axis_quanta(start, end).ok()?;
            ratio_position(origin, span, u128::from(key), u128::from(u64::MAX))
        })();
        position.map_or(f64::NAN, |pos| pos as f64 / 1024.0)
    }

    fn try_project(
        self,
        value: f64,
        start: f64,
        end: f64,
        categories: Option<usize>,
        axis_name: &str,
    ) -> Result<f64, crate::Error> {
        if !self.scaled_range.0.is_finite()
            || !self.scaled_range.1.is_finite()
            || self.scaled_range.0 >= self.scaled_range.1
        {
            return Err(crate::Error::Data(
                format!("{axis_name} has an invalid projection domain").into(),
            ));
        }
        if self.in_break(value) {
            return Err(crate::Error::Data(
                format!("{axis_name} coordinate {value} lies inside an open axis break").into(),
            ));
        }
        let scaled = self
            .scale
            .forward(value)
            .map_err(|error| error.with_prefix(axis_name))?;
        let px = self.project_scaled(scaled, start, end, categories);
        if !px.is_finite() {
            return Err(crate::Error::Data(
                format!("{axis_name} coordinate {value} cannot be projected into the panel domain")
                    .into(),
            ));
        }
        Ok(px)
    }

    fn forward_and_project(
        self,
        value: f64,
        start: f64,
        end: f64,
        categories: Option<usize>,
    ) -> (Option<f64>, f64) {
        if self.scale.is_linear() {
            return (
                value.is_finite().then_some(value),
                self.project_scaled(value, start, end, categories),
            );
        }
        let Ok(scaled) = self.scale.forward(value) else {
            return (None, f64::NAN);
        };
        (
            scaled.is_finite().then_some(scaled),
            self.project_scaled(scaled, start, end, categories),
        )
    }
}

#[allow(
    clippy::float_cmp,
    reason = "exact semantic band-edge and midpoint identity"
)]
fn project_axis(
    value: f64,
    range: (f64, f64),
    start: f64,
    end: f64,
    categories: Option<usize>,
    reversed: bool,
) -> f64 {
    // Clipped marks still need extrapolated coordinates outside the data domain.
    if value < range.0 || value > range.1 {
        let unit = fraction(value, range);
        let physical = if reversed { 1. - unit } else { unit };
        return start + physical * (end - start);
    }
    let position = (|| {
        let key = projection_key(value, range, reversed)?;
        let (origin, span) = axis_quanta(start, end).ok()?;
        if let Some(count) = categories {
            let denominator = (count as u128).checked_mul(2)?;
            let half_index = (fraction(value, range) * denominator as f64).round_ties_even();
            // Multiply before dividing: canonical category inputs i/2 in [0,n]
            // then reconstruct exactly. Jittered positions are not snapped to bands.
            let band_position = range.0 + half_index * (range.1 - range.0) / denominator as f64;
            if value == band_position {
                let index = half_index as u128;
                let physical = if reversed { denominator - index } else { index };
                return ratio_position(origin, span, physical, denominator);
            }
        }
        ratio_position(origin, span, u128::from(key), u128::from(u64::MAX))
    })();
    // This public infallible API propagates invalid geometry to backend validation.
    position.map_or(f64::NAN, |position| position as f64 / 1024.0)
}

pub(super) fn axis_quanta(start: f64, end: f64) -> Result<(i64, i64), crate::Error> {
    let origin = crate::layout::kernel::nearest_spatial_quanta(start)?;
    let end = crate::layout::kernel::nearest_spatial_quanta(end)?;
    let span = end
        .checked_sub(origin)
        .filter(|span| *span >= 0)
        .ok_or_else(|| crate::Error::Render("axis span overflow or reversed edges".into()))?;
    Ok((origin, span))
}

pub(super) fn projection_key(value: f64, range: (f64, f64), reversed: bool) -> Option<u64> {
    unit_key(fraction(value, range), reversed)
}

#[allow(clippy::float_cmp, reason = "exact unit fraction endpoint")]
fn unit_key(fraction: f64, reversed: bool) -> Option<u64> {
    if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    // Orient once, before rounding: complementing the rounded key would
    // move even the exact midpoint by one key unit.
    let fraction = if reversed { 1.0 - fraction } else { fraction };
    if fraction == 1.0 {
        return Some(u64::MAX);
    }
    let bits = fraction.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let mantissa = (bits & ((1_u64 << 52) - 1)) | if exponent == 0 { 0 } else { 1_u64 << 52 };
    let shift = (1075 - exponent.max(1)) as u32;
    let numerator = u128::from(mantissa) * u128::from(u64::MAX);
    if shift >= 128 {
        return Some(0);
    }
    let quotient = numerator >> shift;
    let remainder = numerator & ((1_u128 << shift) - 1);
    let halfway = 1_u128 << (shift - 1);
    u64::try_from(
        quotient
            + u128::from(
                remainder > halfway || (remainder == halfway && !quotient.is_multiple_of(2)),
            ),
    )
    .ok()
}

/// Round the complete position, including the origin's parity at exact ties.
pub(super) fn ratio_position(
    origin: i64,
    span: i64,
    numerator: u128,
    denominator: u128,
) -> Option<i64> {
    let product = u128::try_from(span).ok()?.checked_mul(numerator)?;
    let quotient = product.checked_div(denominator)?;
    let remainder = product % denominator;
    let position = i128::from(origin).checked_add(i128::try_from(quotient).ok()?)?;
    let complement = denominator - remainder;
    i64::try_from(
        position
            + i128::from(remainder > complement || (remainder == complement && position % 2 != 0)),
    )
    .ok()
}

#[cfg(test)]
mod unproject_tests {
    use super::Projection;
    use crate::coordinates::{Aspect, AxisInterval, AxisScale};

    #[test]
    fn reversed_category_edges_and_centers_round_ties_at_the_page_origin() {
        // Both midpoints fall at 512.5 quanta. Going through a rounded
        // continuous fraction instead would put them at 513.
        let projection =
            Projection::new((0., 2.), (0., 3.), (0., 1025. / 1024., 0., 1025. / 1024.))
                .with_axis_transforms(
                    AxisScale::Linear,
                    AxisScale::Linear,
                    true,
                    true,
                    Vec::new(),
                    Vec::new(),
                    Aspect::Auto,
                )
                .unwrap()
                .with_categories([Some(2), Some(3)]);
        assert_eq!(projection.project(1., 1.5), (0.5, 0.5));
        assert!(projection.project(0.5, 0.5).0 > 0.5);
    }

    #[test]
    fn reversed_log_axis_preserves_increasing_tick_values_and_inverts_positions(
    ) -> crate::Result<()> {
        use crate::coordinates::MinorTicks;

        let range = (0.25, 4.);
        let scale = AxisScale::log(4.)?;
        let major = scale.automatic_ticks(range, 5)?;
        let minor = MinorTicks::log_subdivisions()
            .generate(&major, range, &scale, &[])?
            .positions;
        assert_eq!(major, [0.25, 1., 4.]);
        assert_eq!(minor, [0.5, 0.75, 2., 3.]);
        let projection = Projection::new(range, (0., 1.), (0., 400., 0., 100.))
            .with_axis_transforms(
                scale,
                AxisScale::Linear,
                true,
                false,
                vec![],
                vec![],
                Aspect::Auto,
            )?;
        for ticks in [major, minor] {
            let mut previous = f64::INFINITY;
            for x in ticks {
                let (px, py) = projection.project(x, 0.5);
                assert!(px < previous);
                previous = px;
                // Projection rounds page coordinates to 1/1024 px. Invert
                // the ideal position to check the continuous inverse separately.
                let ideal = 200. * (1. - x.log(4.));
                assert!((px - ideal).abs() <= 0.5 / 1024.);
                let (back, _) = projection.unproject(ideal, py).unwrap();
                assert!((back - x).abs() < 1e-10);
            }
        }
        Ok(())
    }

    #[test]
    fn unproject_inverts_log_reversed_and_breaks() {
        let base = Projection::new((1.0, 100.0), (0.0, 10.0), (10.0, 210.0, 20.0, 120.0));
        let proj = base
            .with_axis_transforms(
                AxisScale::Log10,
                AxisScale::Linear,
                false,
                true,
                Vec::new(),
                vec![AxisInterval::open(4.0, 6.0).expect("open break")],
                Aspect::Auto,
            )
            .expect("valid axis transforms");
        let (px, py) = proj.project(10.0, 2.0);
        let (ux, uy) = proj.unproject(px, py).expect("invertible outside break");
        assert!((ux - 10.0).abs() < 1e-9);
        assert!((uy - 2.0).abs() < 1e-9);
        let gap = proj.y_gap_fractions()[0];
        let mid_gap_frac = 1.0 - f64::midpoint(gap.0, gap.1);
        let mid_gap_py = 20.0 + 100.0 * mid_gap_frac;
        assert!(proj.unproject(px, mid_gap_py).is_none());
    }

    #[test]
    fn non_cartesian_coordinates_with_fixed_aspect_apply_aspect_once() {
        use crate::coordinates::{Coordinates, Domain2D};
        // Source is 10:1 ([0,10] x [0,1]); affine swaps axes so projected is 1:10 ([0,1] x [0,10]).
        // On a 400x400 box with Aspect::Equal, applying aspect ONCE produces 40x400 (NOT 4x40!).
        let coords = Coordinates::affine(
            [[0.0, 1.0], [1.0, 0.0]],
            [0.0, 0.0],
            Some(Domain2D::rect((0.0, 10.0), (0.0, 1.0)).expect("rect")),
        )
        .expect("affine");
        let base = Projection::new((0.0, 10.0), (0.0, 1.0), (0.0, 400.0, 0.0, 400.0));
        let proj = base
            .with_axis_transforms(
                AxisScale::Linear,
                AxisScale::Linear,
                false,
                false,
                Vec::new(),
                Vec::new(),
                Aspect::Equal,
            )
            .expect("axis transforms")
            .with_coordinates(&coords)
            .expect("coords");
        let (x0, x1, y0, y1) = proj.pixel_box();
        let w = x1 - x0;
        let h = y1 - y0;
        assert!(
            (w - 40.0).abs() < 1e-6 && (h - 400.0).abs() < 1e-6,
            "expected 40x400 after single aspect application, got {w}x{h}"
        );
        // Public Projection::unproject delegates through joint Coordinates.
        let (px, py) = proj.project(5.0, 0.5);
        let (ux, uy) = proj.unproject(px, py).expect("unique affine inverse");
        assert!((ux - 5.0).abs() < 1e-6 && (uy - 0.5).abs() < 1e-6);
    }
}
