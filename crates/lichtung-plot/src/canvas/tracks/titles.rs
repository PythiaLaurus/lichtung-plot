//! Canvas axis titles occupy two outside bands of the same grid (or free
//! layout). They consume no scientific axis, scale or panel occurrence.

use super::{CanvasHeaderPlan, CanvasScope, FitScope, Measurement, Phase, PixelRect, PlacedText};
use crate::{
    layout::{
        fit::{self, PlanError},
        kernel::{required_length, FitKind},
        text::placement,
        AddressRole, Axis, AxisSide, LayoutRole, ResolvedTextPlan,
    },
    render::backend::Point2D,
    text::TextRequestContext,
    theme::spacing::ExactLength,
    Text,
};

struct Title<'a> {
    source: &'a Text,
    side: AxisSide,
    plan: ResolvedTextPlan,
    gap: ExactLength,
    thickness: f64,
    span: f64,
}

fn gap(
    theme: &TextRequestContext<'_, '_>,
    side: AxisSide,
    font_size: f64,
) -> crate::Result<ExactLength> {
    let lengths = theme
        .axes
        .get_spacing()
        .lengths(theme.typography.axes.tick_label.get_font_size(), font_size)?;
    Ok(match side {
        AxisSide::Bottom => lengths.x_title_without_tick_labels_gap,
        AxisSide::Left => lengths.y_title_tick_label_gap,
    })
}

// A nested title can wrap. An unbroken preferred line is not its hard
// track minimum; the final assigned span selects the actual line breaks.
pub(super) fn minimum(
    theme: &TextRequestContext<'_, '_>,
    source: Option<&Text>,
    side: AxisSide,
) -> crate::Result<(f64, f64)> {
    let Some(source) = source else {
        return Ok((0., 0.));
    };
    let style = source.appearance(&theme.typography.axes.axis_title);
    let (hard, _, depth) = Axis::title_intrinsics(theme, source, style, side == AxisSide::Left)?;
    let cross = if depth > 0. {
        let gap = gap(theme, side, super::super::minimum_text_size(style)?)?;
        crate::theme::composition::hard(&gap.add_pixels(depth)?)?
    } else {
        0.
    };
    Ok((required_length(hard)?, cross))
}

fn span(theme: &TextRequestContext<'_, '_>, text: &Text, side: AxisSide) -> crate::Result<f64> {
    let style = text.appearance(&theme.typography.axes.axis_title);
    let (_, preferred, _) = Axis::title_intrinsics(theme, text, style, side == AxisSide::Left)?;
    required_length(preferred)
}

impl<'a> Title<'a> {
    fn measure(
        source: Option<&'a Text>,
        side: AxisSide,
        available: Option<f64>,
        theme: &TextRequestContext<'_, '_>,
        scope: &FitScope,
    ) -> Result<Option<Box<Self>>, PlanError> {
        let Some(source) = source else {
            return Ok(None);
        };
        let vertical = side == AxisSide::Left;
        let (address, owner) = if vertical {
            (AddressRole::AxisLeft, "Canvas y title")
        } else {
            (AddressRole::AxisBottom, "Canvas x title")
        };
        let width = match available {
            Some(width) => width,
            None => span(theme, source, side)?,
        };
        let Some(plan) = Axis::measure_title(
            theme,
            source,
            source.appearance(&theme.typography.axes.axis_title),
            width,
            vertical,
            owner,
            &scope.child(address, 0)?,
        )?
        else {
            return Ok(None);
        };
        let gap = gap(theme, side, plan.style.font_size)?;
        let local = Axis::title_placement(&plan, Point2D::new(0., 0.), side)?;
        let bounds = placement::footprint(local, &plan)?;
        let (depth, extent) = if vertical {
            (bounds.x1.max(0.) - bounds.x0, bounds.y1.max(-bounds.y0))
        } else {
            (bounds.y1.max(0.) - bounds.y0, bounds.x1.max(-bounds.x0))
        };
        let thickness = crate::theme::composition::hard(&gap.add_pixels(depth)?)?;
        Ok(Some(Box::new(Self {
            source,
            side,
            plan,
            gap,
            thickness,
            span: required_length(2. * extent)?,
        })))
    }

    fn place(self, content: PixelRect, scope: &FitScope) -> Result<CanvasHeaderPlan, PlanError> {
        let (role, anchor) = match self.side {
            AxisSide::Bottom => (LayoutRole::XLabel, content.y0),
            AxisSide::Left => (LayoutRole::YLabel, content.x0),
        };
        let mut gutter = self.gap;
        let (plan, placement) = Axis::place_axis_text(
            self.plan,
            self.side,
            content,
            anchor,
            &mut gutter,
            false,
            scope,
        )?;
        let bounds = placement::footprint(placement, &plan)?;
        Ok(CanvasHeaderPlan {
            request: self.source.try_copy()?,
            text: PlacedText { plan, placement },
            bounds,
            role,
            declaration: 0,
            start: 0,
        })
    }
}

#[derive(Default)]
pub(super) struct Bands<'a> {
    left: f64,
    bottom: f64,
    x: Option<Box<Title<'a>>>,
    y: Option<Box<Title<'a>>>,
}

impl<'a> Bands<'a> {
    pub(super) fn measure(
        root: CanvasScope<'_, 'a>,
        outer: PixelRect,
        phase: Phase,
        natural_height: bool,
        theme: &TextRequestContext<'_, '_>,
        scope: &FitScope,
    ) -> Result<Self, PlanError> {
        let canvas = root.canvas();
        let mut bands = Self::default();
        let fixed_height = phase == Phase::Complete && !natural_height;
        // Each retry strictly decreases the remaining quantized height.
        // Only a newly wrapped y title can then change the column budget.
        loop {
            crate::operation::check()?;
            bands.y = Title::measure(
                canvas.get_y_label(),
                AxisSide::Left,
                fixed_height.then_some(outer.height() - bands.bottom),
                theme,
                scope,
            )?;
            bands.left = bands.left.max(bands.y.as_ref().map_or(0., |t| t.thickness));
            if phase == Phase::AssignedColumns {
                break;
            }
            bands.x = Title::measure(
                canvas.get_x_label(),
                AxisSide::Bottom,
                (phase != Phase::Columns).then_some(outer.width() - bands.left),
                theme,
                scope,
            )?;
            let bottom = bands.x.as_ref().map_or(0., |t| t.thickness);
            let retry = fixed_height
                && bottom > bands.bottom
                && bands
                    .y
                    .as_ref()
                    .is_some_and(|t| t.span > outer.height() - bottom);
            bands.bottom = bands.bottom.max(bottom);
            if !retry {
                break;
            }
        }
        if (phase != Phase::Columns && bands.left >= outer.width())
            || (fixed_height && bands.bottom >= outer.height())
        {
            return Err(scope
                .failure(
                    FitKind::TrackOrResidual,
                    "Canvas axis titles leave no room for panels",
                )
                .into());
        }
        Ok(bands)
    }

    pub(super) fn interior(&self, outer: PixelRect) -> PixelRect {
        PixelRect::new(
            outer.x0 + self.left,
            outer.x1,
            outer.y0 + self.bottom,
            outer.y1,
        )
    }

    fn envelope(&self, size: (f64, f64)) -> (f64, f64) {
        (
            self.left + size.0.max(self.x.as_ref().map_or(0., |x| x.span)),
            self.bottom + size.1.max(self.y.as_ref().map_or(0., |y| y.span)),
        )
    }

    pub(super) fn finish(
        self,
        result: &mut Measurement,
        inner: PixelRect,
        natural_height: bool,
        scope: &FitScope,
    ) -> Result<(), PlanError> {
        match result {
            Measurement::Columns(w, upper) => {
                *w = self.envelope((*w, 0.)).0;
                *upper = upper.map(|v| v + self.left);
            }
            Measurement::AssignedColumns(_) => (),
            Measurement::Complete(grid) => {
                grid.y_upper_max = grid.y_upper_max.map(|v| v + self.bottom);
                if natural_height {
                    grid.size = self.envelope(grid.size);
                } else {
                    grid.size = (grid.size.0 + self.left, grid.size.1 + self.bottom);
                    for title in [self.x, self.y].into_iter().flatten() {
                        fit::reserve_growth(&mut grid.headers, 1, "Canvas axis title")?;
                        grid.headers.push(title.place(inner, scope)?);
                    }
                }
            }
        }
        Ok(())
    }
}
