//! Typed annotation references and measured block anchors inside one actual view.

use crate::layout::{
    fit::{self, FitKind, FitScope, PlanError},
    PixelRect, ResolvedTextPlan,
};
use crate::render::backend::{PlannedTextPlacement, Point2D};
use crate::text::position::resolve::{self, ReferenceAxis};
use crate::theme::spacing::ExactLength;
use crate::{
    coordinates::DataAreaCorner,
    text::{TextAlignment, TextAnchor, TextFailure, TextOverlap, TextPosition, TextWrapping},
};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub(crate) struct PlotTextAnnotationPlan {
    pub(crate) text_plan: ResolvedTextPlan,
    pub(crate) placement: PlannedTextPlacement,
    bounds: PixelRect,
    source: TextPosition,
    reference: PlotTextAnnotationReference,
    panel: PixelRect,
    minimum_size: (f64, f64),
    overlap: bool,
}
#[derive(Debug, Clone, Copy)]
enum PlotTextAnnotationReference {
    Corner(DataAreaCorner, [f64; 2]),
    Axes([ReferenceAxis; 2]),
}
impl PlotTextAnnotationReference {
    fn point(self, panel: PixelRect) -> Point2D {
        match self {
            Self::Axes(axes) => resolve::point(axes, panel),
            Self::Corner(corner, padding) => Point2D::new(
                match corner {
                    DataAreaCorner::TopLeft | DataAreaCorner::BottomLeft => panel.x0 + padding[0],
                    _ => panel.x1 - padding[0],
                },
                match corner {
                    DataAreaCorner::TopLeft | DataAreaCorner::TopRight => panel.y1 - padding[1],
                    _ => panel.y0 + padding[1],
                },
            ),
        }
    }
}
impl PlotTextAnnotationPlan {
    pub(crate) fn retained_placement(&self) -> crate::render::backend::PlacedText {
        crate::render::backend::PlacedText {
            placement: self.placement,
            plan: self.text_plan.clone(),
        }
    }
    pub(crate) fn placement_in(&self, panel: PixelRect) -> PlannedTextPlacement {
        let old = self.reference.point(self.panel);
        let new = self.reference.point(panel);
        PlannedTextPlacement {
            position: Point2D::new(
                self.placement.position.x + new.x - old.x,
                self.placement.position.y + new.y - old.y,
            ),
            ..self.placement
        }
    }
    pub(crate) fn bounds_in(&self, panel: PixelRect) -> PixelRect {
        let next = self.placement_in(panel).position;
        let old = self.placement.position;
        PixelRect::new(
            self.bounds.x0 + next.x - old.x,
            self.bounds.x1 + next.x - old.x,
            self.bounds.y0 + next.y - old.y,
            self.bounds.y1 + next.y - old.y,
        )
    }
    pub(crate) fn avoids_legend_in(
        &self,
        panel: PixelRect,
        legend: crate::decorations::legend::LegendBox,
    ) -> bool {
        self.text_plan.lines.is_empty()
            || self.overlap
            || (self.minimum_size.0 <= panel.width()
                && self.minimum_size.1 <= panel.height()
                && !overlap_predicate(
                    self.bounds_in(panel),
                    PixelRect::new(legend.left, legend.right, legend.bottom, legend.top),
                ))
    }
}

pub(crate) fn conflicting_legend_annotation(
    plans: &[PlotTextAnnotationPlan],
    legend: crate::decorations::legend::LegendBox,
) -> Option<&TextPosition> {
    plans
        .iter()
        .find(|plan| {
            !plan.overlap
                && overlap_predicate(
                    plan.bounds,
                    PixelRect::new(legend.left, legend.right, legend.bottom, legend.top),
                )
        })
        .map(|plan| &plan.source)
}
pub(crate) fn conflict_resolved_by_assignment(
    plans: &[PlotTextAnnotationPlan],
    next_panel: PixelRect,
    next_legend: crate::decorations::legend::LegendBox,
) -> bool {
    plans
        .iter()
        .all(|plan| plan.avoids_legend_in(next_panel, next_legend))
}

fn corner_anchor(corner: DataAreaCorner) -> TextAnchor {
    match corner {
        DataAreaCorner::TopLeft => TextAnchor::top_left(),
        DataAreaCorner::TopRight => TextAnchor::top_right(),
        DataAreaCorner::BottomLeft => TextAnchor::bottom_left(),
        DataAreaCorner::BottomRight => TextAnchor::bottom_right(),
    }
}

/// A direction uses both axes even when the anchor itself is a corner.
pub(crate) fn data_axes(element: &crate::elements::Element) -> [bool; 2] {
    use crate::text::position::{Coordinate, Position};
    let position = element.get_at().expect("panel annotation");
    let text = element.kind.declared_text().expect("panel annotation");
    if text
        .get_layout()
        .and_then(crate::text::TextLayout::get_orientation)
        .is_some_and(|value| value.get_data_direction().is_some())
    {
        return [true; 2];
    }
    match &position.0 {
        Position::Corner(_) => [false; 2],
        Position::Coordinates(x, y) => [x, y].map(|c| matches!(c.0, Coordinate::Data(_))),
    }
}

pub(crate) fn measure(
    element: &crate::elements::Element,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<PlotTextAnnotationPlan, PlanError> {
    let position = element.get_at().expect("panel annotation");
    let text = element.kind.declared_text().expect("panel annotation");
    let reference = theme
        .reference
        .as_ref()
        .expect("installed panel text reference");
    let registered = reference.registered;
    // An axisless Drawing has pixel fallback ranges for artwork only.
    if let crate::orchestrator::registration::FamilyRef::Drawing(drawing) =
        registered.family.as_ref()
    {
        for (side, needed) in data_axes(element).into_iter().enumerate() {
            if needed
                && [drawing.x_range, drawing.y_range][side].is_none()
                && registered.local_ticks(side).0.window.is_none()
                && registered.axes.sources()[side].canvas.is_none()
            {
                return Err(crate::Error::Data(
                    format!(
                        "panel annotation requires a {}-axis domain",
                        ["x", "y"][side]
                    )
                    .into(),
                )
                .into());
            }
        }
    }
    let coordinates = position
        .as_corner()
        .is_none()
        .then(|| resolve::resolve(position, reference, theme))
        .transpose()?;
    measure_block(
        position,
        text,
        reference.layout.projection.panel_box(),
        coordinates,
        reference.dimensions.figure_size().layout_dimensions()?,
        theme,
        scope,
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "one annotation transaction resolves its actual reference, complete policy, measured transform and collision footprint"
)]
pub(crate) fn measure_block(
    position: &TextPosition,
    text: &crate::Text,
    panel: PixelRect,
    axes: Option<[ReferenceAxis; 2]>,
    (width, height): (f64, f64),
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<PlotTextAnnotationPlan, PlanError> {
    let mut directional = *theme;
    let appearance = text.appearance(&theme.typography.annotations.panel_text);
    let corner = position.as_corner();
    if corner.is_some() {
        directional.trial.padding = Some(theme.annotations.get_panel_text_padding());
    }
    let available = if matches!(axes, Some([ReferenceAxis::Figure(_), _])) {
        width
    } else {
        panel.width()
    };
    let mut request = appearance.layout.cloned().unwrap_or_default();
    let failure = request
        .instructions()
        .overflow
        .as_ref()
        .map_or(TextFailure::Error, |value| value.failure);
    let overlap = request.instructions().overlap == Some(TextOverlap::Allow);
    request
        .edit_instructions()
        .wrapping
        .get_or_insert(TextWrapping::NoSoftWrap);
    let default_alignment = if matches!(
        corner,
        Some(DataAreaCorner::TopRight | DataAreaCorner::BottomRight)
    ) {
        TextAlignment::End
    } else {
        TextAlignment::Start
    };
    let mut text_plan = fit::measured(fit::single_authored(
        &directional,
        text,
        crate::text::TextAppearance {
            layout: Some(&request),
            ..appearance
        },
        available,
        text.resolved_alignment(default_alignment).into(),
        "panel text annotation",
        scope,
    ))?;
    let padding = theme.annotations.get_panel_text_padding().resolve(
        crate::theme::LocalMetric::css_pixels(text_plan.style.font_size)?,
        None,
    )?;
    let reference = if let Some(corner) = corner {
        let content = padding.inset(panel)?;
        let horizontal = match corner {
            DataAreaCorner::TopLeft | DataAreaCorner::BottomLeft => content.x0 - panel.x0,
            _ => panel.x1 - content.x1,
        };
        let vertical = match corner {
            DataAreaCorner::TopLeft | DataAreaCorner::TopRight => panel.y1 - content.y1,
            _ => content.y0 - panel.y0,
        };
        PlotTextAnnotationReference::Corner(corner, [horizontal, vertical])
    } else {
        PlotTextAnnotationReference::Axes(axes.expect("non-corner reference"))
    };
    let (horizontal, vertical) = if corner.is_some() {
        (padding.horizontal(), padding.vertical())
    } else {
        (ExactLength::pixels(0.0)?, ExactLength::pixels(0.0)?)
    };
    let anchor = request
        .instructions()
        .anchor
        .unwrap_or_else(|| corner.map_or_else(TextAnchor::center, corner_anchor));
    let placement = crate::layout::text::placement::at(
        &text_plan,
        reference.point(panel),
        anchor,
        0.0,
        false,
        request.instructions().offset,
    )?;
    let allowed = match reference {
        PlotTextAnnotationReference::Corner(..) => padding.inset(panel)?,
        PlotTextAnnotationReference::Axes(axes) => PixelRect::new(
            if matches!(axes[0], ReferenceAxis::Figure(_)) {
                0.0
            } else {
                panel.x0
            },
            if matches!(axes[0], ReferenceAxis::Figure(_)) {
                width
            } else {
                panel.x1
            },
            if matches!(axes[1], ReferenceAxis::Figure(_)) {
                0.0
            } else {
                panel.y0
            },
            if matches!(axes[1], ReferenceAxis::Figure(_)) {
                height
            } else {
                panel.y1
            },
        ),
    };
    let mut bounds = crate::layout::text::placement::footprint(placement, &text_plan)?;
    if !text_plan.lines.is_empty()
        && (bounds.x0 < allowed.x0
            || bounds.x1 > allowed.x1
            || bounds.y0 < allowed.y0
            || bounds.y1 > allowed.y1)
    {
        match failure {
            TextFailure::Error => {
                return Err(scope
                    .failure(
                        FitKind::Text,
                        "annotation text exceeds its actual referenced region",
                    )
                    .into())
            }
            TextFailure::Hide => {
                text_plan = text_plan.hide()?;
                bounds = PixelRect::new(
                    placement.position.x,
                    placement.position.x,
                    placement.position.y,
                    placement.position.y,
                );
            }
            TextFailure::Clip => {
                text_plan = text_plan.clip_region(allowed);
                bounds = PixelRect::new(
                    bounds.x0.max(allowed.x0),
                    bounds.x1.min(allowed.x1),
                    bounds.y0.max(allowed.y0),
                    bounds.y1.min(allowed.y1),
                );
            }
            TextFailure::Visible => {}
        }
    }
    let minimum_size = if text_plan.lines.is_empty() {
        (0.0, 0.0)
    } else {
        (
            horizontal
                .add_pixels(bounds.width().max(0.0))?
                .pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)?,
            vertical
                .add_pixels(bounds.height().max(0.0))?
                .pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)?,
        )
    };
    Ok(PlotTextAnnotationPlan {
        text_plan,
        placement,
        bounds,
        source: position.clone(),
        reference,
        panel,
        minimum_size,
        overlap,
    })
}

pub(crate) fn check_collisions(
    plans: &[PlotTextAnnotationPlan],
    scope: &FitScope,
) -> Result<(), PlanError> {
    for (index, left) in plans.iter().enumerate() {
        for right in &plans[index + 1..] {
            if !left.overlap && !right.overlap && overlap_predicate(left.bounds, right.bounds) {
                return Err(scope
                    .child(crate::layout::AddressRole::Annotation, index)?
                    .failure(
                        FitKind::OverlayCollision,
                        "required panel annotations overlap",
                    )
                    .into());
            }
        }
    }
    Ok(())
}

fn overlap_predicate(left: PixelRect, right: PixelRect) -> bool {
    left.width() > 0.0
        && left.height() > 0.0
        && right.width() > 0.0
        && right.height() > 0.0
        && left.x0 < right.x1
        && left.x1 > right.x0
        && left.y0 < right.y1
        && left.y1 > right.y0
}

/// Probe the same edited declarations as the selected panel when testing
/// guide reservations and candidate legend positions.
pub(crate) fn measure_plans(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    dimensions: crate::orchestrator::assignment::PlotMeasureDimensions,
    layout: &crate::layout::Layout,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<Vec<PlotTextAnnotationPlan>, PlanError> {
    let request = theme.with_text_projection(registered, layout, dimensions);
    let source = registered.source;
    let mut plans = Vec::new();
    for entry in source.added_layers_spec() {
        let Some(layer) = entry
            .as_authored()
            .filter(|l| l.panel_annotation().is_some())
        else {
            continue;
        };
        let edited;
        let layer = if source.payload.element_overrides.is_empty() {
            layer
        } else {
            (edited, _) = crate::orchestrator::elements_draw::apply_authored_layer_overrides(
                layer,
                &source.payload.element_overrides,
                None,
                theme,
            )?;
            &edited
        };
        if layer.visible && layer.elements[0].visible != Some(false) {
            let child = scope.child(crate::layout::AddressRole::Annotation, plans.len())?;
            fit::reserve_growth(&mut plans, 1, "panel annotations")?;
            plans.push(measure(&layer.elements[0], &request, &child)?);
        }
    }
    check_collisions(&plans, scope)?;
    Ok(plans)
}
