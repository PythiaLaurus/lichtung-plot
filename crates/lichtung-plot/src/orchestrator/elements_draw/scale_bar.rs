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
    margins: [f64; 4],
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
    let [left, right, bottom, top] = margins;
    let x0 = panel.x0 + left;
    let x1 = panel.x1 - right;
    let y0 = panel.y0 + bottom;
    let y1 = panel.y1 - top;
    if x1 <= x0 || y1 <= y0 || bounds.width() > x1 - x0 || bounds.y0 < y0 || bounds.y1 > y1 {
        return Err(Error::Data(
            "scale_bar: distance label does not fit the panel".into(),
        ));
    }
    // Short intervals still display the full label, shifted just enough to fit
    // inside the frame's inner reading margin.
    let dx = (x0 - bounds.x0).max(0.) - (bounds.x1 - x1).max(0.);
    Ok(placed.shifted(dx, 0.))
}
