//! Rigid placement uses the single selected line verbatim, including all
//! positioned glyphs, rules, and image viewports.

mod baseline;

use super::{FrameContext, Transform2D};
use crate::elements::PathTextGuide;
use crate::{Error, Result};

#[expect(
    clippy::cast_precision_loss,
    reason = "selected text coordinates in canonical CSS quanta"
)]
pub(super) fn measure(
    el: &crate::Element,
    text: &crate::Text,
    guide: &PathTextGuide,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<Option<crate::render::backend::PlacedText>> {
    use crate::layout::{fit, text::request::measure_quanta, PhysicalTextAlignment};
    use crate::render::backend::{PlacedText, PlannedTextPlacement, Point2D, TextAnchor};
    let appearance = text
        .appearance(&request.typography.axes.tick_label)
        .require_single()?;
    if appearance.hidden() || el.visible == Some(false) {
        return Ok(None);
    }
    if el.at.is_some()
        || el.anchor.is_some()
        || el.rotation.is_some()
        || !el.path_effects.is_empty()
        || el.range_effect == Some(crate::elements::GuideRangeEffect::Include)
        || appearance.layout.is_some_and(|layout| {
            let r = layout.instructions();
            r.anchor.is_some()
                || r.offset.is_some()
                || r.orientation.is_some()
                || r.rotation_mode.is_some()
                || r.fit.is_some()
                || r.fit_priority.is_some()
                || r.bounds.is_some()
                || r.wrapping.is_some()
                || r.overflow.is_some()
                || r.overlap.is_some()
                || layout.get_alignment().is_some()
        })
    {
        return Err(Error::Data(
            "pathtext requires natural single-line layout and path-owned placement".into(),
        ));
    }
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let plan = fit::measured(measure_quanta(
        &bound,
        display,
        appearance,
        i64::MAX,
        PhysicalTextAlignment::Start,
        "pathtext",
        scope,
    ))
    .map_err(fit::PlanError::into_error)?;
    let [line] = plan.lines.as_slice() else {
        return Err(Error::Render("pathtext requires a single line".into()));
    };
    let atomic = match (line.objects.as_slice(), line.runs.as_slice()) {
        ([_], []) => true,
        ([], [run]) => run
            .glyphs
            .first()
            .is_some_and(|first| run.glyphs.iter().all(|g| g.cluster == first.cluster)),
        _ => false,
    };
    if !atomic {
        return Err(Error::Render(
            "pathtext requires one shaped cluster or one inline box".into(),
        ));
    }
    let advance = line.logical_advance_quanta as f64 / 1024.;
    let station = baseline::locate(guide, tf, frame, advance)?;
    let reading = if station.flipped {
        -station.tangent
    } else {
        station.tangent
    };
    // The backend rotates about its ink-aligned block anchor. Undo the
    // selected line's bearing so its *advance* midpoint hits the station.
    let pivot =
        station.samples[1] - reading * (advance / 2. + line.translation_x_quanta as f64 / 1024.);
    let placement = PlannedTextPlacement::baseline(
        Point2D::new(pivot.x, frame.figure_height - pivot.y),
        TextAnchor::Start,
        reading.angle().to_degrees(),
    );
    // Keep the curve samples at their computed positions even when the
    // device-independent pivot rounds to a different CSS quantum.
    let origin = crate::render::coordinates::canonical_text(
        placement.position,
        placement.rotation,
        crate::render::coordinates::CoordinatePrecision::CssQuantum,
    )?
    .position
    .inverted(frame.figure_height)?
    .value();
    let metrics = crate::text::PathTextMetrics {
        part: guide.part,
        length: station.length,
        closed: station.closed,
        interval: station.interval,
        samples: station.samples.map(|p| (p.x - origin.x, p.y - origin.y)),
        tangent: (station.tangent.x, station.tangent.y),
        flipped: station.flipped,
    };
    Ok(Some(PlacedText {
        placement,
        plan: plan.without_analysis().on_path(metrics),
    }))
}
