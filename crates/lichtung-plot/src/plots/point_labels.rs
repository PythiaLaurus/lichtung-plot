//! Shared data-label lifecycle. The family supplies original row slots and
//! projected anchors. Census and layout use the same local display resolver.
use crate::{
    builder::PlotDescription,
    coordinates::{space::FrameContext, DataClip, Transform2D},
    data::source::{reserve_source, sort_source_by},
    elements::{
        ops::{primary_row_group_key, resolve_primary_observation_override},
        point_labels::{label_error, BoundLabels, LabelRecord},
        primary_emit::{apply_text_theme_override, with_mark_tag, PrimaryMarkTag},
        ElementRole, LayerSlot, PointLayer,
    },
    layout::{
        fit::{self, PlanError},
        text::{font_fit, visibility},
        Anchor, PanelPath, PixelRect,
    },
    orchestrator::registration::PlotRegistration,
    render::backend::{with_clip, Backend, PlacedText, Point2D, TextAnchor},
    text::{TextLayout, TextOverlap, TextRequestContext},
    theme::TextTheme,
    Result, Text,
};

mod markers;
mod repel;
pub(crate) mod report;
mod solver;

pub(crate) use markers::Markers;

/// The host supplies the effective primary window, including `axis_in`.
/// Independent secondary assignments replace it on just the selected axis.
pub(crate) fn label_windows(
    host: &PlotRegistration<'_>,
    reg: &PlotRegistration<'_>,
    filter: [bool; 2],
) -> Result<impl Fn(f64, f64) -> bool> {
    use crate::coordinates::{AxisRef, SecondaryAxisKind};

    let overlay = reg.scope.id.layer_slot.and_then(|slot| {
        host.source
            .added_layers_spec()
            .iter()
            .find(|layer| layer.slot == slot)?
            .as_scientific()
    });
    let assigned = [
        overlay.and_then(|s| s.x_axis.as_ref()),
        overlay.and_then(|s| s.y_axis.as_ref()),
    ];
    let mut axes = [0, 1].map(|side| {
        let (spec, _) = host.effective_ticks(side);
        (
            spec.window.map(crate::layout::RawWindow::pair),
            spec.breaks.clone(),
        )
    });
    for (i, (window, breaks)) in axes.iter_mut().enumerate() {
        if let Some(axis @ AxisRef::Secondary { side, index }) = assigned[i] {
            if let Some(base) = host
                .source
                .secondary_axes_spec()
                .iter()
                .filter(|s| s.side() == *side)
                .nth(*index)
            {
                let sec = host.source.effective_secondary_axis_cow(
                    base,
                    *index,
                    host.scope.numeric_owner.original_facet.as_ref(),
                    &host.scope.local_panel_path(),
                )?;
                if matches!(sec.kind(), SecondaryAxisKind::Independent) {
                    let options = sec.get_options();
                    *window = host
                        .shared_secondary_ranges
                        .get(axis)
                        .and_then(|entry| entry.independent)
                        .or(options.window);
                    breaks.clone_from(&options.breaks);
                }
            }
        }
        if assigned[i].is_none()
            && window.is_none()
            && host.axes.coordinate().is_some_and(|axes| {
                axes.sources()[i].base_provenance == crate::layout::RangeProvenance::Configured
            })
        {
            *window = Some(host.axes.ranges()[i]);
        } else if !filter[i] && assigned[i].is_none() {
            *window = None;
        } else if let Some(temporal) = &reg.scope.temporal_axes[i] {
            *window = Some(temporal.display_extent()?);
        }
    }
    Ok(move |x, y| {
        axes.iter().zip([x, y]).all(|((window, breaks), value)| {
            window.is_none_or(|(lo, hi)| value >= lo && value <= hi)
                && !breaks.iter().any(|b| b.contains_open(value))
        })
    })
}

pub(crate) struct LabelGroup<'a> {
    source: &'a PlotDescription,
    labels: &'a BoundLabels,
    supplemental: Option<(&'a PointLayer, LayerSlot)>,
    role: &'a TextTheme,
    panel: Option<PanelPath>,
}

struct Label {
    text: Text,
    local_anchor: Option<Anchor>,
    transform: Option<Transform2D>,
    visible_clip: bool,
}

impl<'a> LabelGroup<'a> {
    pub(crate) fn new(reg: &'a PlotRegistration<'_>) -> Option<Self> {
        let source = reg.source;
        let labels = source.payload.point_labels.as_deref()?;
        (source.primary_present_spec() && source.primary_visible_spec()).then(|| Self {
            source,
            labels,
            supplemental: None,
            role: &reg.appearance.typography.annotations.point_layer_label,
            panel: reg
                .scope
                .numeric_owner
                .original_facet
                .as_ref()
                .map(|_| reg.scope.local_panel_path()),
        })
    }

    pub(crate) fn supplemental(reg: &'a PlotRegistration<'_>, index: usize) -> Option<Self> {
        let source = reg.source;
        let layer = &source.point_layers()[index];
        let labels = layer.bound_labels()?;
        let slot = source.payload.point_layer_slots[index];
        Some(Self {
            source,
            labels,
            supplemental: Some((layer, LayerSlot::Added(slot))),
            role: &reg.appearance.typography.annotations.point_layer_label,
            panel: reg.scope.source_facet_path(source),
        })
    }

    pub(crate) fn repels(&self) -> bool {
        self.labels.options.get_repel().is_some()
    }

    fn rows(&self) -> Option<&crate::data::SourceRows> {
        if self.supplemental.is_some() {
            None
        } else {
            self.source.source_row_map()
        }
    }

    fn tag(&self, slot: usize, data: (f64, f64)) -> Result<PrimaryMarkTag> {
        if let Some((layer, layer_slot)) = self.supplemental {
            use crate::coordinates::{DataCoordinate, DataPosition};
            let mut tag = PrimaryMarkTag::auxiliary(
                layer_slot,
                layer.identity.clone(),
                ElementRole::DataLabel,
            )
            .with_label_row(slot, None);
            tag.data_pos = Some(DataPosition::new(
                DataCoordinate::numeric(data.0)?,
                DataCoordinate::numeric(data.1)?,
            ));
            Ok(tag)
        } else {
            Ok(PrimaryMarkTag::role(ElementRole::DataLabel)
                .with_label_row(slot, self.rows().and_then(|r| r.get(slot)))
                .with_group(primary_row_group_key(self.source, slot)))
        }
    }

    fn label(&self, slot: usize, hidden: impl FnOnce(f64) -> Result<()>) -> Result<Option<Label>> {
        let labels = self.labels;
        let Some(original) = labels.display.get(slot).flatten() else {
            return Ok(None);
        };
        let layer = self.supplemental.map(|(layer, _)| layer);
        let edit = if let Some(layer) = layer {
            crate::elements::primary_emit::aux_layer_override(
                self.source,
                &layer.identity,
                Some(slot),
                None,
                self.panel.as_ref(),
            )
        } else {
            resolve_primary_observation_override(
                self.source,
                ElementRole::DataLabel,
                None,
                slot,
                self.rows().and_then(|rows| rows.get(slot)),
                primary_row_group_key(self.source, slot).as_ref(),
                self.panel.as_ref(),
            )
        };
        if edit.visible == Some(false) {
            let style = edit
                .text
                .as_ref()
                .unwrap_or(original)
                .appearance(self.role)
                .theme;
            hidden(edit.font_size.unwrap_or_else(|| style.get_font_size()))?;
            return Ok(None);
        }
        let mut text = original.try_copy()?;
        if let Some(replacement) = &edit.text {
            text.replace_from(replacement.try_copy()?)?;
        }
        if text.get_layout().is_none() {
            if let Some(layout) = labels
                .options
                .get_layout()
                .or_else(|| layer.and_then(|l| l.label_layout.as_ref()))
            {
                text.edit_layout(layout.clone());
            }
        }
        let mut local_anchor = None;
        crate::orchestrator::elements_draw::apply_text_layout_record(
            &mut text,
            &edit,
            &mut local_anchor,
        );
        if text.appearance(self.role).hidden() {
            hidden(
                edit.font_size
                    .unwrap_or_else(|| text.appearance(self.role).theme.get_font_size()),
            )?;
            return Ok(None);
        }
        let color = labels
            .options
            .get_color()
            .or_else(|| layer.and_then(PointLayer::get_color));
        let alpha = labels
            .options
            .get_alpha()
            .or_else(|| layer.and_then(PointLayer::get_alpha));
        // Preserve role inheritance (including the theme's fit policy) unless
        // this declaration really supplies a local appearance.
        if color.is_some()
            || alpha.is_some()
            || edit.text_style.is_some()
            || edit.text_color.is_some()
            || edit.text_alpha.is_some()
            || edit.font_size.is_some()
            || edit.family.is_some()
            || edit.weight.is_some()
            || edit.line_height.is_some()
        {
            let mut base = text.get_style().unwrap_or(self.role).try_copy()?;
            if let Some(color) = color {
                base.paint = color;
            }
            let mut style = apply_text_theme_override(&base, &edit);
            if edit.text_alpha.is_none() {
                if let Some(alpha) = alpha {
                    style.paint = style.paint.with_alpha(alpha);
                }
            }
            text.edit_style(style);
        }
        Ok(Some(Label {
            text,
            local_anchor,
            transform: edit.transform,
            visible_clip: matches!(edit.clip, Some(DataClip::Visible)),
        }))
    }

    // Hue grouping can change mark order. Visibility programs and endpoint
    // protection address original slots in this occurrence, not hue rank.
    fn visit<A>(
        &self,
        mut entries: Vec<(usize, A)>,
        mut hidden: impl FnMut(usize, &A, f64) -> Result<()>,
        // A visibility program can also exclude a label after eligibility.
        mut visit: impl FnMut(usize, &A, Label, &[usize]) -> std::result::Result<Option<f64>, PlanError>,
    ) -> std::result::Result<(), PlanError> {
        sort_source_by(&mut entries, |a, b| a.0.cmp(&b.0))?;
        let mut eligible = Vec::new();
        let mut labels = Vec::new();
        for (slot, anchor) in entries {
            crate::operation::check()?;
            if let Some(label) = self.label(slot, |size| hidden(slot, &anchor, size))? {
                crate::render::backend::reserve_text_records(&mut eligible, 1)?;
                crate::render::backend::reserve_text_records(&mut labels, 1)?;
                eligible.push(slot);
                labels.push((anchor, label));
            }
        }
        for (&slot, (anchor, label)) in eligible.iter().zip(labels) {
            crate::operation::check()?;
            let hidden_size =
                visit(slot, &anchor, label, &eligible).map_err(|error| match error {
                    PlanError::Fatal(error) => {
                        PlanError::Fatal(label_error(error, self.rows(), Some(slot)))
                    }
                    miss @ PlanError::Fit(_) => miss,
                })?;
            if let Some(size) = hidden_size {
                hidden(slot, &anchor, size)?;
            }
        }
        Ok(())
    }

    pub(crate) fn census(
        &self,
        entries: Vec<(usize, ())>,
        mut push: impl FnMut(LabelRecord, &Text, &TextTheme) -> Result<()>,
    ) -> Result<()> {
        self.visit(
            entries,
            |_, (), _| Ok(()),
            |slot, (), label, eligible| {
                if label.text.appearance(self.role).includes(slot, eligible) {
                    push(LabelRecord::new(self.rows(), slot), &label.text, self.role)?;
                }
                Ok(None)
            },
        )
        .map_err(PlanError::into_error)
    }

    fn position_label(
        &self,
        placed: &mut PlacedText,
        point: Point2D,
        radius: f64,
        request: &TextRequestContext<'_, '_>,
        panel: PixelRect,
    ) -> Result<()> {
        // Resolve em-relative gaps at the selected size, after uniform fitting.
        let gap = request
            .annotations
            .point_label_gap_length(placed.plan.style.font_size)?
            .pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?;
        let offset = radius + gap;
        if self.supplemental.is_some() {
            // Line's nominal position is rounded before text anchoring,
            // even when the result requires automatic domain expansion.
            *placed = placed.shifted(
                (point.x + offset).round() - point.x,
                (point.y + offset).round() - point.y,
            );
            return Ok(());
        }
        let bounds = crate::layout::text::placement::footprint(placed.placement, &placed.plan)?;
        let dx = if bounds.x1 + offset > panel.x1 {
            -offset - bounds.width()
        } else {
            offset
        };
        let dy = if bounds.y1 + offset > panel.y1 {
            -offset
        } else {
            offset
        };
        *placed = placed.shifted(dx, dy);
        Ok(())
    }

    fn explicit_position(&self, label: &Label) -> bool {
        label.local_anchor.is_some()
            || label
                .text
                .appearance(self.role)
                .layout
                .is_some_and(|layout| {
                    (self.supplemental.is_none() && layout.get_anchor().is_some())
                        || layout.get_offset().is_some()
                })
    }

    fn measure_one(
        &self,
        label: &Label,
        slot: usize,
        eligible: &[usize],
        width: i64,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
    ) -> std::result::Result<crate::layout::ResolvedTextPlan, PlanError> {
        let appearance = label.text.appearance(self.role);
        let measure = |width| {
            crate::layout::text::request::measure_authored_occurrence(
                request,
                &label.text,
                appearance,
                width,
                label
                    .text
                    .resolved_alignment(crate::text::TextAlignment::Start)
                    .into(),
                "observation label",
                &scope.child(crate::layout::AddressRole::Annotation, slot)?,
                (slot, eligible),
            )
        };
        // Keep the authored width and wrapping policy. When only the
        // panel width fails, retain the full measured label so the
        // repeller can apply its own failure policy to that member.
        match measure(width)? {
            fit::FitOutcome::Measured(plan) => Ok(plan),
            fit::FitOutcome::Miss(_) if self.repels() => fit::measured(measure(i64::MAX)),
            fit::FitOutcome::Miss(miss) => Err(miss.into()),
        }
    }

    pub(crate) fn measure(
        &self,
        anchors: Vec<(usize, LabelAnchor)>,
        markers: Markers,
        request: &TextRequestContext<'_, '_>,
        frame: &FrameContext<'_>,
        panel: PixelRect,
        scope: &fit::FitScope,
    ) -> std::result::Result<PlacedLabels, PlanError> {
        let mut plans = Vec::new();
        let mut indices = Vec::new();
        let mut metadata = Vec::new();
        reserve_source(&mut plans, anchors.len())?;
        reserve_source(&mut indices, anchors.len())?;
        reserve_source(&mut metadata, anchors.len())?;
        let width =
            crate::layout::maximum_width_quanta(panel.width()).map_err(crate::Error::from)?;
        let mut selected = PlacedLabels::default();
        let mut repeller = self
            .labels
            .options
            .get_repel()
            .map(|policy| repel::Repeller::new(policy, request.theme, frame, panel, markers))
            .transpose()?;
        if repeller.is_some() {
            reserve_source(&mut selected.decisions, anchors.len())?;
        }
        self.visit(
            anchors,
            |slot, anchor, size| {
                let tag = self.tag(slot, anchor.data)?;
                if self.repels() {
                    selected.decisions.push((
                        tag.clone(),
                        repel::hidden(repel::anchor(anchor.point, frame.figure_height)?),
                    ));
                }
                selected.hide(tag, size)
            },
            |slot, anchor, label, eligible| {
                let Some(point) = label.reference(anchor, frame) else {
                    return Ok(None);
                };
                let plan = self.measure_one(&label, slot, eligible, width, request, scope)?;
                if plan.lines.is_empty() {
                    return Ok(Some(plan.style.font_size));
                }
                let explicit = self.repels() || self.explicit_position(&label);
                let placed = PlacedText::middle(plan, point, TextAnchor::Start, 0.)?;
                plans.push(placed);
                indices.push(slot);
                metadata.push((
                    self.tag(slot, anchor.data)?,
                    label.visible_clip,
                    (!explicit).then_some((anchor.radius, point)),
                    anchor.point,
                ));
                Ok(None)
            },
        )?;
        font_fit::uniform_placed(request, &mut plans, scope)?;
        for (placed, (_, _, radius, _)) in plans.iter_mut().zip(&metadata) {
            crate::operation::check()?;
            if let Some((radius, point)) = radius {
                self.position_label(placed, *point, *radius, request, panel)?;
            }
        }
        visibility::apply(&mut plans, &indices, panel, false, scope)?;
        if !self.repels()
            && plans.iter().any(|p| {
                p.plan.request.as_ref().and_then(TextLayout::get_overlap)
                    == Some(TextOverlap::RequireNonOverlap)
            })
        {
            visibility::require_nonoverlap(&mut plans, scope)?;
        }
        reserve_source(&mut selected.visible, plans.len())?;
        for (mut placed, (tag, visible_clip, _, point)) in plans.into_iter().zip(metadata) {
            crate::operation::check()?;
            let leader = if let Some(solver) = &mut repeller {
                let slot = tag.row_slot.expect("label row");
                let record = LabelRecord::new(self.rows(), slot);
                solver
                    .place(&mut placed, &tag, point, scope, &mut selected, record)
                    .map_err(|e| record.annotate(e))?
            } else {
                None
            };
            if placed.plan.lines.is_empty() {
                selected.hide(tag, placed.plan.style.font_size)?;
            } else {
                placed.plan = placed.plan.without_analysis();
                selected.visible.push(PlacedLabel {
                    placed,
                    tag,
                    visible_clip,
                    leader,
                });
            }
        }
        Ok(selected)
    }
}

#[derive(Debug, Default)]
pub(crate) struct PlacedLabels {
    pub(crate) visible: Vec<PlacedLabel>,
    hidden: Vec<(PrimaryMarkTag, f64)>,
    decisions: Vec<(PrimaryMarkTag, report::Decision)>,
    failure: Option<Box<(PrimaryMarkTag, LabelRecord, fit::FitFailure)>>,
}

impl PlacedLabels {
    pub(crate) fn repelled(&self) -> bool {
        !self.decisions.is_empty()
    }
    fn hide(&mut self, tag: PrimaryMarkTag, size: f64) -> Result<()> {
        crate::render::backend::reserve_text_records(&mut self.hidden, 1)?;
        self.hidden.push((tag, size));
        Ok(())
    }

    pub(crate) fn record_hidden(&self, backend: &mut dyn Backend) -> Result<()> {
        if !self.decisions.is_empty() {
            backend.report_repels(self)?;
        }
        self.check_failure(None)?;
        for (tag, size) in &self.hidden {
            crate::operation::check()?;
            backend.hidden_label(tag, *size)?;
        }
        Ok(())
    }
}

pub(crate) struct LabelAnchor {
    pub(crate) point: Point2D,
    pub(crate) data: (f64, f64),
    pub(crate) radius: f64,
}

impl Label {
    fn reference(&self, anchor: &LabelAnchor, frame: &FrameContext<'_>) -> Option<Point2D> {
        let mut point = anchor.point;
        if let Some(transform) = &self.transform {
            let (x, y) = transform.resolve_css(anchor.data, frame)?;
            point = Point2D::new(x, frame.figure_height - y);
        }
        if let Some(Anchor::Local(dx, dy)) = self.local_anchor {
            point.x -= dx;
            point.y += dy;
        }
        Some(point)
    }
}

#[derive(Debug)]
pub(crate) struct PlacedLabel {
    placed: PlacedText,
    tag: PrimaryMarkTag,
    visible_clip: bool,
    leader: Option<repel::Leader>,
}

impl PlacedLabel {
    pub(crate) fn supplemental_anchor(&self) -> [f64; 2] {
        self.tag
            .data_pos
            .as_ref()
            .and_then(crate::coordinates::DataPosition::as_numeric)
            .expect("supplemental label has a numeric anchor")
    }

    pub(crate) fn text(&self) -> &PlacedText {
        &self.placed
    }

    pub(crate) fn draw_leader(&self, backend: &mut dyn Backend) -> Result<()> {
        if let Some(leader) = &self.leader {
            with_mark_tag(backend, &self.tag, |b| {
                crate::orchestrator::elements_draw::replay_draw_ops(&leader.ops, b)
            })?;
        }
        Ok(())
    }

    pub(crate) fn draw_in_panel(&self, backend: &mut dyn Backend) -> Result<()> {
        crate::operation::check()?;
        with_mark_tag(backend, &self.tag, |b| self.placed.draw(b))
    }

    pub(crate) fn record(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
        panel: PixelRect,
    ) -> Result<()> {
        if let Some(leader) = &self.leader {
            geometry.record(Some(leader.ink), Some(panel))?;
        }
        geometry.text(
            self.placed.placement,
            &self.placed.plan,
            (!self.visible_clip).then_some(panel),
        )
    }

    pub(crate) fn draw_all(
        labels: &[Self],
        backend: &mut dyn Backend,
        panel: PixelRect,
    ) -> Result<()> {
        if labels.iter().any(|l| l.leader.is_some()) {
            with_clip(backend, panel, |b| {
                labels.iter().try_for_each(|l| l.draw_leader(b))
            })?;
        }
        // A single panel scope for each contiguous run preserves both paint
        // order and local Visible overrides, including during frozen replay.
        for run in labels.chunk_by(|a, b| a.visible_clip == b.visible_clip) {
            let draw = |backend: &mut dyn Backend| {
                for label in run {
                    label.draw_in_panel(backend)?;
                }
                Ok(())
            };
            if run[0].visible_clip {
                draw(backend)?;
            } else {
                with_clip(backend, panel, draw)?;
            }
        }
        Ok(())
    }
}
