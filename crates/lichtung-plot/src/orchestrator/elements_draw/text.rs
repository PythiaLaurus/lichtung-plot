//! Authored text uses the same prepared paragraph and selected geometry as
//! other annotations. Only a literal empty slot reads the layer's column.
use super::{
    authored_row_meta, axis_coord, axis_value_present, is_text_template, AuthoredLayer, DrawOp,
    Element, ElementKind, FrameContext, MemberOverrides, Transform2D,
};
use crate::elements::drawn_store::MemberSpanRecorder;
use crate::layout::{
    fit,
    text::{font_fit, placement, visibility},
    Anchor, PixelRect,
};
use crate::render::backend::{PlacedText, Point2D};
use crate::text::{TextAlignment, TextAnchor, TextAppearance, TextRequestContext};
use crate::{CategoryValues, Result, Text};

pub(super) fn eligible_rows(
    layer: &AuthoredLayer,
    mask: Option<&[bool]>,
    appearance: TextAppearance<'_>,
) -> Result<Vec<usize>> {
    let Some((x, y)) = layer.x.as_ref().zip(layer.y.as_ref()) else {
        return Ok(Vec::new());
    };
    let Some(column) = &layer.text else {
        return Ok(Vec::new());
    };
    if !appearance
        .layout
        .and_then(crate::text::TextLayout::get_visibility)
        .is_some_and(crate::text::TextVisibility::reduces)
    {
        return Ok(Vec::new());
    }
    crate::data::source::collect_source(
        (0..column.len())
            .filter(|&i| {
                mask.is_none_or(|m| m.get(i) == Some(&true))
                    && axis_value_present(x, i)
                    && axis_value_present(y, i)
                    && column.get(i).flatten().is_some_and(|s| !s.is_empty())
            })
            .map(Ok),
    )
}

pub(super) fn labels<'a>(
    column: &'a CategoryValues,
    mask: Option<&'a [bool]>,
    appearance: TextAppearance<'a>,
    eligible: &'a [usize],
) -> impl Iterator<Item = (usize, &'a str)> {
    (0..column.len()).filter_map(move |i| {
        if mask.is_some_and(|m| m.get(i) != Some(&true)) || !appearance.includes(i, eligible) {
            return None;
        }
        column
            .get(i)
            .flatten()
            .filter(|s| !s.is_empty())
            .map(|s| (i, s))
    })
}

pub(super) fn default_anchor(anchor: Anchor) -> TextAnchor {
    match anchor {
        Anchor::TopLeft => TextAnchor::top_left(),
        Anchor::Top => TextAnchor::top_center(),
        Anchor::TopRight => TextAnchor::top_right(),
        Anchor::Left | Anchor::Local(..) => TextAnchor::center_left(),
        Anchor::Center => TextAnchor::center(),
        Anchor::Right => TextAnchor::center_right(),
        Anchor::BottomLeft => TextAnchor::bottom_left(),
        Anchor::Bottom => TextAnchor::bottom_center(),
        Anchor::BottomRight => TextAnchor::bottom_right(),
    }
}

/// Apply group, slot and source-row directives to the template, without
/// modifying the column or cloning the layer and its data for each row.
pub(super) fn edited_row(
    members: &MemberOverrides,
    el: &Element,
    layer: &AuthoredLayer,
    index: usize,
    theme: &crate::theme::ResolvedTheme,
) -> Option<Element> {
    let edit = members.resolve_row_override(&el.id, Some(layer), index)?;
    let mut row = el.clone();
    super::apply_text_record_to_element(&mut row, &edit, Some(theme));
    if let Some(visible) = edit.visible {
        row.visible = Some(visible);
    }
    Some(row)
}

fn measure(
    el: &Element,
    text: &Text,
    column: Option<&str>,
    point: (f64, f64),
    frame: &FrameContext<'_>,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
) -> Result<Option<PlacedText>> {
    let appearance = text.appearance(&request.typography.axes.tick_label);
    if el.visible == Some(false) || appearance.hidden() {
        return Ok(None);
    }
    let instructions = appearance.layout.map(crate::text::TextLayout::instructions);
    let anchor = instructions.and_then(|r| r.anchor);
    let fallback = el.anchor.unwrap_or(Anchor::Center);
    let alignment = match fallback {
        _ if anchor.is_some() => TextAlignment::Start,
        Anchor::Left | Anchor::TopLeft | Anchor::BottomLeft | Anchor::Local(..) => {
            TextAlignment::Start
        }
        Anchor::Center | Anchor::Top | Anchor::Bottom => TextAlignment::Center,
        Anchor::Right | Anchor::TopRight | Anchor::BottomRight => TextAlignment::End,
    };
    let width = frame.figure_width.max(200.);
    let owner = "authored element text";
    // A replacement for one column label is still a member of the same
    // visibility and fit group, even when it brings its own inline tree.
    if column.is_none() {
        appearance.require_single()?;
    }
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let source = column.filter(|_| is_text_template(text)).unwrap_or(display);
    let plan = fit::measured(fit::text(
        &bound,
        source,
        appearance,
        width,
        alignment.into(),
        owner,
        scope,
    ))
    .map_err(fit::PlanError::into_error)?;
    if plan.lines.is_empty() {
        return Ok(None);
    }
    let (mut x, mut y) = point;
    if let (None, Anchor::Local(dx, dy)) = (anchor, fallback) {
        x -= dx;
        y -= dy;
    }
    let placement = placement::at(
        &plan,
        Point2D::new(x, frame.figure_height - y),
        anchor.unwrap_or_else(|| default_anchor(fallback)),
        el.rotation.unwrap_or(0.),
        false,
        instructions.and_then(|r| r.offset),
    )?;
    Ok(Some(PlacedText {
        placement,
        plan: plan.without_analysis(),
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "one element's transform, layer membership, text request and output spans"
)]
pub(super) fn emit(
    el: &Element,
    text: &Text,
    layer: Option<&AuthoredLayer>,
    members: Option<&MemberOverrides>,
    mask: Option<&[bool]>,
    transform: &Transform2D,
    frame: &FrameContext<'_>,
    panel: PixelRect,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    mut recorder: Option<&mut MemberSpanRecorder>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let appearance = text.appearance(&request.typography.axes.tick_label);
    if appearance.hidden() {
        return Ok(());
    }
    if !is_text_template(text) {
        let point = if let Some((point, at)) = &el.at {
            let (dx, dy) = el.offset.unwrap_or_default();
            at.resolve_css(*point, frame).map(|(x, y)| (x + dx, y + dy))
        } else {
            transform.resolve_css((0., 0.), frame)
        };
        if let Some(point) = point {
            if let Some(placed) = measure(el, text, None, point, frame, request, scope)? {
                ops.push(DrawOp::Text {
                    placed,
                    fonts: None,
                });
            }
        }
        return Ok(());
    }
    let Some(layer) = layer else { return Ok(()) };
    let (Some(column), Some(x), Some(y)) = (&layer.text, &layer.x, &layer.y) else {
        return Ok(());
    };
    let eligible = eligible_rows(layer, mask, appearance)?;
    let mut append = |placed: Option<PlacedText>, index: usize| -> Result<()> {
        if let Some(placed) = placed.filter(|p| !p.plan.lines.is_empty()) {
            let start = ops.len();
            ops.push(DrawOp::Text {
                placed,
                fonts: None,
            });
            if let Some(rec) = recorder.as_deref_mut() {
                if let Some(meta) = authored_row_meta(Some(layer), index) {
                    rec.push_range(start, ops.len(), &meta)?;
                }
            }
        } else if let Some(rec) = recorder.as_deref_mut() {
            rec.record_hidden_row(index, layer.source_rows.as_ref().and_then(|r| r.get(index)));
        }
        Ok(())
    };
    let grouped =
        appearance.layout.is_some() || members.is_some_and(|m| !m.member_overrides.is_empty());
    let mut plans = Vec::new();
    let mut indices = Vec::new();
    if grouped {
        crate::data::source::reserve_source(&mut plans, column.len())?;
        crate::data::source::reserve_source(&mut indices, column.len())?;
    }
    for (idx, label) in labels(column, mask, appearance, &eligible) {
        crate::operation::check()?;
        let Some(point) = axis_coord(x, idx, frame, true)
            .zip(axis_coord(y, idx, frame, false))
            .and_then(|point| transform.resolve_css(point, frame))
        else {
            continue;
        };
        let edited = members.and_then(|m| edited_row(m, el, layer, idx, request.theme));
        let row = edited.as_ref().unwrap_or(el);
        let ElementKind::Text { text } = &row.kind else {
            unreachable!()
        };
        let Some(placed) = measure(row, text, Some(label), point, frame, request, scope)? else {
            append(None, idx)?;
            continue;
        };
        if grouped {
            plans.push(placed);
            indices.push(idx);
        } else {
            append(Some(placed), idx)?;
        }
    }
    if !plans.is_empty() {
        font_fit::uniform_placed(request, &mut plans, scope).map_err(fit::PlanError::into_error)?;
        visibility::apply(&mut plans, &indices, panel, false, scope)
            .map_err(fit::PlanError::into_error)?;
        for (placed, idx) in plans.into_iter().zip(indices) {
            append(Some(placed), idx)?;
        }
    }
    Ok(())
}
