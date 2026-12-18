//! Authored text uses the same prepared paragraph and selected geometry as
//! other annotations. Only a literal empty slot reads the layer's column.
use super::{
    authored_row_meta, axis_coord, axis_value_present, is_text_template, AuthoredLayer, DrawOp,
    Element, ElementKind, FrameContext, MemberOverrides, Transform2D,
};
use crate::coordinates::space::{ComponentText, FixedGroupText, FixedText};
use crate::elements::{
    drawn::DrawnEntry,
    drawn_store::{HiddenMember, MemberSpanRecorder, ScatterPointMeta},
    ElementMount, ElementRef, ElementScope, LayerSlot,
};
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
) -> impl Iterator<Item = (usize, &'a str)> {
    (0..column.len()).filter_map(move |i| {
        if mask.is_some_and(|m| m.get(i) != Some(&true)) {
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

pub(super) fn alignment(el: &Element, appearance: TextAppearance<'_>) -> TextAlignment {
    let instructions = appearance.layout.map(crate::text::TextLayout::instructions);
    let anchor = instructions.and_then(|r| r.anchor);
    let fallback = el.anchor.unwrap_or(Anchor::Center);
    match fallback {
        _ if anchor.is_some() => TextAlignment::Start,
        Anchor::Left | Anchor::TopLeft | Anchor::BottomLeft | Anchor::Local(..) => {
            TextAlignment::Start
        }
        Anchor::Center | Anchor::Top | Anchor::Bottom => TextAlignment::Center,
        Anchor::Right | Anchor::TopRight | Anchor::BottomRight => TextAlignment::End,
    }
}

fn element_point(
    el: &Element,
    transform: &Transform2D,
    frame: &FrameContext<'_>,
) -> Option<(f64, f64)> {
    if let Some((point, at)) = &el.at {
        let (dx, dy) = el.offset.unwrap_or_default();
        at.resolve_css(*point, frame).map(|(x, y)| (x + dx, y + dy))
    } else {
        transform.resolve_css((0., 0.), frame)
    }
}

fn place_selected(
    el: &Element,
    appearance: TextAppearance<'_>,
    plan: &crate::layout::ResolvedTextPlan,
    point: (f64, f64),
    height: f64,
) -> Result<crate::render::backend::PlannedTextPlacement> {
    let instructions = appearance.layout.map(crate::text::TextLayout::instructions);
    let anchor = instructions.and_then(|r| r.anchor);
    let fallback = el.anchor.unwrap_or(Anchor::Center);
    let (mut x, mut y) = point;
    if let (None, Anchor::Local(dx, dy)) = (anchor, fallback) {
        x -= dx;
        y -= dy;
    }
    placement::at(
        plan,
        Point2D::new(x, height - y),
        anchor.unwrap_or_else(|| default_anchor(fallback)),
        el.rotation.unwrap_or(0.),
        false,
        instructions.and_then(|r| r.offset),
    )
}

/// Follow the first baseline-bearing placement, in declaration order as
/// in ComponentMeasureContext::finish. Reuse the selected leaf and the
/// emitter's transforms: an anchored group can replace the local origin.
pub(crate) fn component_baseline<'a>(
    mut group: &'a Element,
    mut plan: &'a crate::layout::ComponentPlan,
    height: f64,
    request: &TextRequestContext<'_, '_>,
) -> Result<Option<f64>> {
    let mut frame = FrameContext::local_only(height, height);
    let mut transform = Transform2D::local();
    let mut local = false;
    loop {
        crate::operation::check()?;
        let ElementKind::Group { children } = &group.kind else {
            return Ok(None);
        };
        if group.visible == Some(false) || plan.baseline().is_none() {
            return Ok(None);
        }
        transform = super::effective_element_transform(group, &transform, local)?;
        frame = super::group_child_frame(group, &frame, None);
        local |= group.at.is_some();
        let Some(placed) = plan.baseline_child()? else {
            return Ok(None);
        };
        frame.shift_component(placed.shift, &transform, local)?;
        let child = &children[placed.index];
        if let Some(inner) = placed.plan.nested_group_plan() {
            group = child;
            plan = inner;
            continue;
        }
        let resolved = super::local_leaf(child, request.theme);
        let child = resolved.as_ref();
        let (ElementKind::Text { text, .. }, Some(leaf)) = (&child.kind, placed.plan.text_plan())
        else {
            return Ok(None);
        };
        let transform = super::effective_element_transform(child, &transform, local)?;
        let Some(point) = element_point(child, &transform, &frame) else {
            return Ok(None);
        };
        let appearance = text.appearance(&request.typography.axes.tick_label);
        let placement = place_selected(child, appearance, leaf, point, height)?;
        return Ok(placement.horizontal_baseline(leaf)?.map(|y| height - y));
    }
}

pub(super) fn measure(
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
    // A replacement for one column label is still a member of the same
    // visibility and fit group, even when it brings its own inline tree.
    if column.is_none() {
        appearance.require_single()?;
    }
    let plan = match frame.component_text {
        Some(ComponentText::Leaf(plan)) => plan.without_analysis(),
        Some(ComponentText::Replay(plans)) => {
            let Some(FixedText::Label(plan)) = plans.get(&el.id) else {
                return Err(crate::Error::Render(
                    "missing measured local group text".into(),
                ));
            };
            plan.without_analysis()
        }
        pass => {
            let alignment = alignment(el, appearance);
            let width = frame.figure_width.max(200.);
            let owner = "authored element text";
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
            if let Some(ComponentText::Measure(plans)) = pass {
                remember(plans, el, FixedText::Label(plan.without_analysis()))?;
            }
            plan
        }
    };
    if plan.lines.is_empty() {
        return Ok(None);
    }
    let placement = place_selected(el, appearance, &plan, point, frame.figure_height)?;
    Ok(Some(PlacedText {
        placement,
        plan: plan.without_analysis(),
    }))
}

fn remember(
    plans: &std::cell::RefCell<FixedGroupText>,
    el: &Element,
    plan: FixedText,
) -> Result<()> {
    let mut plans = plans.borrow_mut();
    plans.try_reserve(1).map_err(|e| {
        crate::Error::Render(format!("local group text plan allocation: {e}").into())
    })?;
    plans.insert(el.id.clone(), plan);
    Ok(())
}

// The intrinsic pass uses a bottom-up backend frame. Moving a fixed path
// into its final top-down CSS box only changes the pivot and paint region.
fn replay_path(
    plans: &FixedGroupText,
    el: &Element,
    frame: &FrameContext<'_>,
) -> Result<(Option<PlacedText>, f64)> {
    let Some(FixedText::Path {
        placed,
        height,
        size,
    }) = plans.get(&el.id)
    else {
        return Err(crate::Error::Render(
            "missing measured local path text".into(),
        ));
    };
    let (dx, dy) = frame.local_shift;
    let shifted = placed
        .as_ref()
        .map(|p| p.shifted(dx, frame.figure_height - height - dy));

    Ok((shifted, *size))
}

fn path_recorder<'a>(
    el: &'a Element,
    frame: &'a FrameContext<'_>,
    mut recorder: Option<&'a mut MemberSpanRecorder>,
    ops: &'a mut Vec<DrawOp>,
) -> impl FnMut(Option<&crate::data::GroupKey>, Option<PlacedText>, f64) -> Result<()> + 'a {
    move |key: Option<&crate::data::GroupKey>, placed: Option<PlacedText>, size| {
        if let Some(ComponentText::Measure(plans)) = frame.component_text {
            remember(
                plans,
                el,
                FixedText::Path {
                    placed: placed.clone().map(Box::new),
                    height: frame.figure_height,
                    size,
                },
            )?;
        }
        let meta = key.cloned().map(ScatterPointMeta::group);
        append(ops, recorder.as_deref_mut(), meta, placed, size)
    }
}

pub(super) fn append(
    ops: &mut Vec<DrawOp>,
    recorder: Option<&mut MemberSpanRecorder>,
    member: Option<ScatterPointMeta>,
    placed: Option<PlacedText>,
    size: f64,
) -> Result<()> {
    if let Some(placed) = placed.filter(|p| !p.plan.lines.is_empty()) {
        let start = ops.len();
        ops.push(DrawOp::Text {
            placed,
            capture: recorder.is_some().then(Default::default),
            fonts: None,
        });
        if let (Some(rec), Some(meta)) = (recorder, member) {
            rec.push_range(start, ops.len(), &meta)?;
        }
    } else if let Some(rec) = recorder {
        rec.hidden_members.push(HiddenMember::Text {
            member: None,
            slot: member.as_ref().and_then(|meta| meta.row_slot),
            id: member.as_ref().and_then(|meta| meta.row_id),
            group: member
                .filter(|meta| meta.row_slot.is_none())
                .and_then(|meta| meta.group_key),
            size,
        });
    }
    Ok(())
}

pub(super) fn emit_panel(
    frame: &FrameContext<'_>,
    recorder: Option<&mut MemberSpanRecorder>,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let Some(ComponentText::Panel(placed)) = frame.component_text else {
        return Err(crate::Error::Data(
            "a panel annotation requires a single-element layer".into(),
        ));
    };
    append(
        ops,
        recorder,
        None,
        Some(placed.retained_placement()),
        placed.text_plan.style.font_size,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "one element's transform, layer membership, text request and output spans"
)]
pub(super) fn emit(
    el: &Element,
    text: &Text,
    layer: Option<&AuthoredLayer>,
    scales: Option<&super::AuthoredLayerScaleContext<'_>>,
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
    if let ElementKind::PathText { guide, .. } = &el.kind {
        if let Some(ComponentText::Replay(plans)) = frame.component_text {
            let (shifted, size) = replay_path(plans, el, frame)?;
            return append(ops, recorder, None, shifted, size);
        }
        let record = path_recorder(el, frame, recorder, ops);
        return super::path_text::emit(
            el, guide, layer, mask, scales, transform, frame, request, scope, record,
        )
        .map_err(|e| {
            e.with_prefix(&format!(
                "pathtext {:?} {}",
                text.as_str(),
                guide.part_description()
            ))
        });
    }
    let members = scales.map(|s| &s.lines.members);
    if !is_text_template(text) {
        let point = element_point(el, transform, frame);
        if let Some(point) = point {
            let placed = measure(el, text, None, point, frame, request, scope)?;
            let size = appearance.theme.get_font_size();
            append(ops, recorder, None, placed, size)?;
        }
        return Ok(());
    }
    let Some(layer) = layer else { return Ok(()) };
    let (Some(column), Some(x), Some(y)) = (&layer.text, &layer.x, &layer.y) else {
        return Ok(());
    };
    let eligible = eligible_rows(layer, mask, appearance)?;
    let mut append_row = |idx, placed, size| {
        append(
            ops,
            recorder.as_deref_mut(),
            authored_row_meta(Some(layer), idx),
            placed,
            size,
        )
    };
    let grouped =
        appearance.layout.is_some() || members.is_some_and(|m| !m.member_overrides.is_empty());
    let mut plans = Vec::new();
    let mut indices = Vec::new();
    if grouped {
        crate::data::source::reserve_source(&mut plans, column.len())?;
        crate::data::source::reserve_source(&mut indices, column.len())?;
    }
    for (idx, label) in labels(column, mask) {
        crate::operation::check()?;
        let Some(point) = axis_coord(x, idx, frame, true)
            .zip(axis_coord(y, idx, frame, false))
            .and_then(|point| transform.resolve_css(point, frame))
        else {
            continue;
        };
        if appearance.hidden() || !appearance.includes(idx, &eligible) {
            append_row(idx, None, appearance.theme.get_font_size())?;
            continue;
        }
        let edited = members.and_then(|m| edited_row(m, el, layer, idx, request.theme));
        let row = edited.as_ref().unwrap_or(el);
        let ElementKind::Text { text, .. } = &row.kind else {
            unreachable!()
        };
        let Some(placed) = measure(row, text, Some(label), point, frame, request, scope)? else {
            append_row(
                idx,
                None,
                text.appearance(&request.typography.axes.tick_label)
                    .theme
                    .get_font_size(),
            )?;
            continue;
        };
        if grouped {
            plans.push(placed);
            indices.push(idx);
        } else {
            let size = placed.plan.style.font_size;
            append_row(idx, Some(placed), size)?;
        }
    }
    if !plans.is_empty() {
        font_fit::uniform_placed(request, &mut plans, scope).map_err(fit::PlanError::into_error)?;
        visibility::apply(&mut plans, &indices, panel, false, scope)
            .map_err(fit::PlanError::into_error)?;
        for (placed, idx) in plans.into_iter().zip(indices) {
            let size = placed.plan.style.font_size;
            append_row(idx, Some(placed), size)?;
        }
    }
    Ok(())
}

/// Visibility on an ancestor bypasses emission altogether. Retain only real
/// text declarations and eligible original keys; never expand custom nodes.
pub(super) struct HiddenCapture<'a> {
    layer: &'a AuthoredLayer,
    mount: ElementMount,
    context: ElementScope<'a>,
    height: f64,
    mask: Option<&'a [bool]>,
    theme: &'a crate::theme::ResolvedTheme,
    scales: Option<&'a super::AuthoredLayerScaleContext<'a>>,
}

impl<'a> HiddenCapture<'a> {
    pub(super) fn new(
        layer: &'a AuthoredLayer,
        mount: ElementMount,
        context: ElementScope<'a>,
        height: f64,
        mask: Option<&'a [bool]>,
        theme: &'a crate::theme::ResolvedTheme,
        scales: Option<&'a super::AuthoredLayerScaleContext<'a>>,
    ) -> Self {
        Self {
            layer,
            mount,
            context,
            height,
            mask,
            theme,
            scales,
        }
    }

    fn entry(&self, reference: ElementRef, path: &[usize]) -> DrawnEntry {
        let mut entry = DrawnEntry::owned(
            reference,
            None,
            self.context.active_panel.clone(),
            self.layer
                .y_axis
                .clone()
                .or_else(|| self.layer.x_axis.clone()),
            path.to_vec(),
            Vec::new(),
            self.height,
        );
        entry.metadata_only = true;
        entry
    }

    pub(super) fn record(
        &self,
        element: &Element,
        parent: &crate::data::InstanceId,
        path: &[usize],
        entries: &mut Vec<DrawnEntry>,
    ) -> Result<()> {
        // A suppressed subtree retains only hidden text metadata. In a
        // known-empty local tree, visible geometry still has an extractable
        // zero-size fragment. No additional emission or pick owner is needed.
        let mut path = path.to_vec();
        let mut stack = Vec::new();
        let mut current = Some((element, parent, !self.layer.visible));
        while let Some((el, parent, hidden)) = current.take() {
            crate::operation::check()?;
            let hidden = hidden || el.visible == Some(false);
            if !hidden && self.scales.is_none() && el.kind.declared_text().is_none() {
                let reference = super::captured_reference(
                    self.context,
                    self.mount.clone(),
                    parent,
                    el,
                    self.layer,
                    None,
                );
                let mut entry = self.entry(reference, &path);
                entry.metadata_only = false;
                entry.name = el.name.as_deref().map(Into::into);
                fit::reserve_growth(entries, 1, "empty local geometry")?;
                entries.push(entry);
            }
            if let Some(children) = el.get_elements() {
                fit::reserve_growth(&mut stack, 1, "hidden group stack")?;
                stack.push((&el.id, hidden, children.iter().enumerate(), path.len()));
            } else if el.kind.declared_text().is_some() {
                let resolved = super::local_leaf(el, self.theme);
                let el = resolved.as_ref();
                let text = el.kind.declared_text().expect("text leaf");
                if hidden
                    || (el.get_bracket().is_none()
                        && text.appearance(el.text_role(self.theme)).hidden())
                {
                    self.record_text(el, parent, &path, text, entries)?;
                }
            }
            while let Some((id, suppressed, siblings, depth)) = stack.last_mut() {
                if let Some((index, child)) = siblings.next() {
                    path.truncate(*depth);
                    fit::reserve_growth(&mut path, 1, "hidden group path")?;
                    path.push(index);
                    current = Some((child, *id, *suppressed));
                    break;
                }
                stack.pop();
            }
        }
        Ok(())
    }

    fn record_text(
        &self,
        element: &Element,
        parent: &crate::data::InstanceId,
        path: &[usize],
        text: &Text,
        entries: &mut Vec<DrawnEntry>,
    ) -> Result<()> {
        let reference = super::captured_reference(
            self.context,
            self.mount.clone(),
            parent,
            element,
            self.layer,
            self.scales,
        );
        let mut entry = self.entry(reference, path);
        entry.name = element.name.as_deref().map(Into::into);
        let role = element.text_role(self.theme);
        let size = text.appearance(role).theme.get_font_size();
        let mut hidden = Vec::new();
        if element.get_bracket().is_some() {
            super::bracket::visit_labels(
                element,
                Some(self.layer),
                self.mask,
                self.scales.map(|s| &s.lines.members),
                self.theme,
                |slot, text, _| {
                    fit::reserve_growth(&mut hidden, 1, "hidden bracket labels")?;
                    hidden.push(HiddenMember::Text {
                        group: None,
                        member: None,
                        slot: Some(slot),
                        id: self
                            .layer
                            .source_rows
                            .as_ref()
                            .and_then(|rows| rows.get(slot)),
                        size: text.appearance(role).theme.get_font_size(),
                    });
                    Ok(())
                },
            )?;
        } else if super::label_ops::repeated(element) {
            let ElementKind::PathText { guide, .. } = &element.kind else {
                unreachable!()
            };
            let ctx = self
                .scales
                .expect("repeated labels require a scientific owner");
            super::path_text::visit_keys(guide, ctx, |key| {
                crate::operation::check()?;
                let edited = super::path_text::edited_group(
                    ctx.source,
                    &ctx.lines.members,
                    element,
                    self.layer,
                    key,
                    self.theme,
                );
                let text = edited
                    .as_ref()
                    .unwrap_or(element)
                    .kind
                    .declared_text()
                    .expect("pathtext");
                hidden.push(HiddenMember::Text {
                    group: Some(key.clone()),
                    member: None,
                    slot: None,
                    id: None,
                    size: text.appearance(role).theme.get_font_size(),
                });
                Ok(())
            })?;
        } else if matches!(element.kind, ElementKind::Text { position: None, .. })
            && is_text_template(text)
        {
            if let (Some(column), Some(x), Some(y)) =
                (&self.layer.text, &self.layer.x, &self.layer.y)
            {
                for (i, _) in labels(column, self.mask) {
                    crate::operation::check()?;
                    if axis_value_present(x, i) && axis_value_present(y, i) {
                        hidden.push(HiddenMember::Text {
                            group: None,
                            member: None,
                            slot: Some(i),
                            id: self.layer.source_rows.as_ref().and_then(|rows| rows.get(i)),
                            size,
                        });
                    }
                }
            }
        } else {
            hidden.push(HiddenMember::Text {
                group: None,
                member: None,
                slot: None,
                id: None,
                size,
            });
        }
        entry.hidden_members = Some(hidden.into());
        entries.push(entry);
        Ok(())
    }
}

pub(super) fn hidden_layer(
    layer: &AuthoredLayer,
    scales: &super::AuthoredLayerScaleContext<'_>,
    slot: usize,
    context: ElementScope<'_>,
    height: f64,
    cell: Option<&crate::layout::FacetCell>,
    theme: &crate::theme::ResolvedTheme,
) -> Result<Vec<DrawnEntry>> {
    let mask = layer.row_mask(cell);
    let capture = HiddenCapture::new(
        layer,
        scales.source.layer_mount(LayerSlot::Added(slot)),
        context,
        height,
        mask.as_deref(),
        theme,
        Some(scales),
    );
    let mut entries = Vec::new();
    for (i, element) in layer.elements.iter().enumerate() {
        let path = if scales.source.has_element_root() {
            &[][..]
        } else {
            std::slice::from_ref(&i)
        };
        capture.record(element, &layer.id, path, &mut entries)?;
    }
    if !entries.is_empty() && !scales.source.has_element_root() {
        let ElementScope {
            root,
            ancestors,
            placement,
            declaring_panel: declaring,
            active_panel: panel,
        } = context;
        let reference = ElementRef::layer(
            root,
            ancestors,
            placement,
            &layer.id,
            capture.mount.clone(),
            panel,
            declaring,
        )
        .with_domain_revision(Some(layer.id.clone()))
        .with_authored_layer(scales.source, Some(layer));
        let mut entry = capture.entry(reference, &[]);
        entry.name = layer.name.as_deref().map(Into::into);
        entries.push(entry);
    }
    Ok(entries)
}

pub(crate) fn capture_empty_local_tree(
    mount: ElementMount,
    layer: &AuthoredLayer,
    context: ElementScope<'_>,
    height: f64,
    theme: &crate::theme::ResolvedTheme,
    operation: &crate::font::canonical::OperationContext,
) -> Result<()> {
    let capture = HiddenCapture::new(layer, mount, context, height, None, theme, None);
    let mut entries = Vec::new();
    capture.record(&layer.elements[0], &layer.id, &[], &mut entries)?;
    if let Ok(mut guard) = operation.drawn_collector.lock() {
        for entry in entries {
            guard.push(entry);
        }
    }
    Ok(())
}
