//! A panel note is an ordinary attached text leaf. Retain its selected operations
//! for the original panel-text pass, after guides and value explanations.
use super::{
    AuthoredLayer, AxisRef, Backend, DrawOp, Element, PixelRect, StandaloneDomain,
    TextRequestContext,
};
use crate::decorations::panel_text::{self, PlotTextAnnotationPlan};
use crate::layout::fit::{self, FitScope, PlanError};
use crate::text::position::{Coordinate, Position};

pub(super) fn check_provider(
    target: Option<&crate::elements::ViewTarget>,
    panel: &crate::layout::PanelPath,
    context: &str,
) -> crate::Result<()> {
    let Some(target) = target else {
        return Ok(());
    };
    let facet = panel.steps().iter().rev().find_map(|step| match step {
        crate::layout::PanelStep::Facet(key) => Some(key),
        _ => None,
    });
    if !target.matches_plot_panel(facet) {
        return Err(crate::Error::Data(
            format!("{context} target {target:?} does not match projection_from panel {panel:?}")
                .into(),
        ));
    }
    Ok(())
}

pub(super) fn domain(element: &Element) -> StandaloneDomain {
    if panel_text::data_axes(element).contains(&true) {
        StandaloneDomain::Provider
    } else {
        // A corner or fraction needs the assigned box, not a scientific supplier.
        StandaloneDomain::BoundLayer
    }
}

/// A layer's own axis overrides a placement default on that side only.
pub(super) fn axes<'a>(
    layer: Option<&'a AuthoredLayer>,
    element: &Element,
    defaults: [Option<&'a AxisRef>; 2],
) -> crate::Result<[Option<&'a AxisRef>; 2]> {
    let used = panel_text::data_axes(element);
    let axes = [
        layer.and_then(|l| l.x_axis.as_ref()).or(defaults[0]),
        layer.and_then(|l| l.y_axis.as_ref()).or(defaults[1]),
    ];
    for (side, axis) in axes.iter().enumerate() {
        let Some(axis) = axis else { continue };
        let valid = match axis {
            AxisRef::X => side == 0,
            AxisRef::Y => side == 1,
            AxisRef::Secondary { side: edge, .. } => edge.is_horizontal() == (side == 0),
            AxisRef::Floating(_) => false,
        };
        if !valid || !used[side] {
            return Err(crate::Error::Data(
                format!("panel annotation requires a matching data coordinate for {axis:?}").into(),
            ));
        }
    }
    Ok(axes)
}

/// Project against the same frozen axis and category metadata as placement
/// anchors. Convert only this request's data direction to a screen rotation.
pub(super) fn projected(
    element: &Element,
    theme: &TextRequestContext<'_, '_>,
    [horizontal, vertical]: [Option<&AxisRef>; 2],
    provider: &crate::elements::drawn::CapturedPanelProjection,
    scope: &FitScope,
) -> Result<PlotTextAnnotationPlan, PlanError> {
    use crate::text::position::resolve::ReferenceAxis;
    let position = element.get_at().expect("panel annotation");
    let text = element.kind.declared_text().expect("panel annotation");
    let panel = provider.projection.0.panel_box();
    let (width, height) = provider.root_size;
    let coordinates = match &position.0 {
        Position::Corner(_) => None,
        Position::Coordinates(x, y) => {
            let viewport = crate::layout::Rect::new(0., 0., width, height)?;
            let (px, py) =
                provider.project_text_coordinates_css(x, y, viewport, horizontal, vertical)?;
            let coordinate = |kind: &Coordinate, value: f64, lower: f64, span: f64| {
                if matches!(kind, Coordinate::Figure(_)) {
                    ReferenceAxis::Figure(value)
                } else {
                    ReferenceAxis::Panel((value - lower) / span)
                }
            };
            Some([
                coordinate(&x.0, px, panel.x0, panel.width()),
                coordinate(&y.0, height - py, panel.y0, panel.height()),
            ])
        }
    };
    let rotated;
    let text = if let Some((from, to)) = text
        .get_layout()
        .and_then(crate::text::TextLayout::get_orientation)
        .and_then(crate::text::TextOrientation::get_data_direction)
    {
        let a = provider.project_position_css(from, horizontal, vertical)?;
        let b = provider.project_position_css(to, horizontal, vertical)?;
        if a == b {
            return Err(crate::Error::Render(
                "text data direction projects to coincident points".into(),
            )
            .into());
        }
        let angle = crate::text::TextRotation::degrees((b.1 - a.1).atan2(b.0 - a.0).to_degrees())?;
        rotated = text.clone().layout(
            text.get_layout()
                .cloned()
                .unwrap_or_default()
                .rotation(angle),
        );
        &rotated
    } else {
        text
    };
    panel_text::measure_block(
        element,
        text,
        panel,
        coordinates,
        provider.root_size,
        theme,
        scope,
    )
}

#[derive(Debug, Default)]
pub(crate) struct Batch {
    provider: Option<Box<crate::elements::drawn::CapturedPanelProjection>>,
    entries: Vec<(Option<PlotTextAnnotationPlan>, Command)>,
    pub(crate) figure_clip: bool,
}

#[derive(Debug)]
pub(crate) struct Command {
    pub(crate) index: usize,
    ops: Vec<DrawOp>,
    size: f64,
}

impl Command {
    pub(crate) fn draw(&self, index: usize, backend: &mut dyn Backend) -> crate::Result<()> {
        if self.ops.iter().any(|op| matches!(op, DrawOp::Text { .. })) {
            super::replay(&self.ops, backend, Some(index))
        } else {
            backend.hidden_layout_text(
                crate::text::target::LayoutTextSlot::PanelAnnotation(index),
                self.size,
            )
        }
    }
}

impl Batch {
    pub(crate) fn new(
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        result: &crate::spec::PlotRenderResult,
        size: (f64, f64),
    ) -> crate::Result<Self> {
        let selected = registered
            .source
            .added_layers_spec()
            .iter()
            .filter_map(|entry| entry.as_authored())
            .any(|layer| {
                (layer.x_axis.is_some() || layer.y_axis.is_some())
                    && layer.panel_annotation().is_some()
            });
        let provider = selected
            .then(|| {
                crate::orchestrator::lifecycle::capture_panel_projection(
                    registered,
                    result,
                    registered.scope.panel_path(),
                    size,
                )
                .map(Box::new)
            })
            .transpose()?;
        Ok(Self {
            provider,
            ..Self::default()
        })
    }

    pub(super) fn select(
        &mut self,
        index: usize,
        layer: &AuthoredLayer,
        element: &Element,
        theme: &TextRequestContext<'_, '_>,
        scope: &FitScope,
        empty_panel: Option<PixelRect>,
    ) -> Result<Option<&PlotTextAnnotationPlan>, PlanError> {
        layer.validate_panel_placement()?;
        let text = element.kind.declared_text().expect("panel annotation");
        let appearance = text.appearance(element.text_role(theme));
        let mut size = appearance.theme.get_font_size();
        let plan = if layer.visible && element.visible != Some(false) {
            self.figure_clip |= element.get_at().is_some_and(|p| p.as_corner().is_none())
                || appearance.layout.is_some_and(|layout| {
                    layout
                        .instructions()
                        .overflow
                        .as_ref()
                        .is_some_and(|overflow| {
                            overflow.failure == crate::text::TextFailure::Visible
                        })
                });
            let scope = scope.child(crate::layout::AddressRole::Annotation, index)?;
            let plan = if let Some(rect) = empty_panel {
                axes(Some(layer), element, [None; 2])?;
                let fractions = element
                    .get_at()
                    .and_then(crate::text::TextPosition::panel_fractions)
                    .filter(|_| !panel_text::data_axes(element).contains(&true))
                    .ok_or_else(|| {
                        crate::Error::Data(
                            "empty facet requires TextPosition::axes without a data direction"
                                .into(),
                        )
                    })?;
                panel_text::measure_block(
                    element,
                    text,
                    rect,
                    Some(fractions.map(crate::text::position::resolve::ReferenceAxis::Panel)),
                    (rect.width(), rect.height()),
                    theme,
                    &scope,
                )?
            } else if layer.x_axis.is_some() || layer.y_axis.is_some() {
                projected(
                    element,
                    theme,
                    axes(Some(layer), element, [None; 2])?,
                    self.provider.as_deref().expect("selected panel axes"),
                    &scope,
                )?
            } else {
                panel_text::measure(element, theme, &scope)?
            };
            size = plan.text_plan.style.font_size;
            Some(plan)
        } else {
            None
        };
        fit::reserve_growth(&mut self.entries, 1, "panel annotations")?;
        self.entries.push((
            plan,
            Command {
                index,
                ops: Vec::new(),
                size,
            },
        ));
        Ok(self.entries.last().expect("selected annotation").0.as_ref())
    }

    pub(super) fn record(&mut self, ops: Vec<DrawOp>) {
        let (_, command) = self.entries.last_mut().expect("selected annotation");
        command.ops = ops;
    }

    pub(crate) fn finish(
        mut self,
        plans: &mut Vec<PlotTextAnnotationPlan>,
        scope: &FitScope,
        clip: PixelRect,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> Result<Vec<Command>, PlanError> {
        // Metric targets use the original declaration index, even after moves.
        self.entries
            .sort_unstable_by_key(|(_, command)| command.index);
        fit::reserve(plans, self.entries.len(), "panel annotation geometry")?;
        let mut commands = Vec::new();
        fit::reserve(
            &mut commands,
            self.entries.len(),
            "panel annotation commands",
        )?;
        for (plan, command) in self.entries {
            if let Some(plan) = plan {
                geometry.text(plan.placement, &plan.text_plan, Some(clip))?;
                plans.push(plan);
            }
            commands.push(command);
        }
        panel_text::check_collisions(plans, scope)?;
        Ok(commands)
    }
}
