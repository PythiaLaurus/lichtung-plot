//! The measured text shares its scientific element's capture and clip.
use super::{text, Anchor, Element, FrameContext, PlacedText, Point2D, TextRequestContext};
use crate::{
    elements::GuideSpec,
    layout::{fit::FitScope, text::placement, PixelRect},
    Error, Result,
};

pub(super) fn label(
    element: &Element,
    guide: &GuideSpec,
    (point, top): (Point2D, bool),
    panel: PixelRect,
    frame: &FrameContext<'_>,
    request: &TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<PlacedText> {
    let mut defaults = element.clone();
    defaults.anchor = Some(if top { Anchor::Top } else { Anchor::Bottom });
    let label = guide.scale_bar_label()?;
    let placed = text::measure(
        &defaults,
        &label,
        None,
        (point.x, frame.figure_height - point.y),
        frame,
        request,
        scope,
    )?
    .ok_or_else(|| Error::Data("scale_bar: distance label is hidden".into()))?;
    let bounds = placement::footprint(placed.placement, &placed.plan)?;
    if bounds.width() > panel.width() || bounds.y0 < panel.y0 || bounds.y1 > panel.y1 {
        return Err(Error::Data(
            "scale_bar: distance label does not fit the panel".into(),
        ));
    }
    // Short intervals still display the full label, shifted just enough to fit.
    let dx = (panel.x0 - bounds.x0).max(0.) - (bounds.x1 - panel.x1).max(0.);
    Ok(placed.shifted(dx, 0.))
}
