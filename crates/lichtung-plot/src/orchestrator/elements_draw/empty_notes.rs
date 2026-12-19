//! Explicit notes on retained crossings use the ordinary authored text capture,
//! in a local CSS frame without a scientific projection or row preparation.
use super::{
    apply_authored_layer_overrides, emit_authored_layer_captured, fit, label_ops,
    ordered_added_layer_entries, panel_annotation, path_text, polyline, text,
    AuthoredElementsSnapshot, AuthoredLayer, AuthoredLayerScaleContext, DrawOp, ElementScope,
    FrameContext, GeometrySnapshot, LayerComposite, LayerSlot, MeasuredAddedOp, MemberOverrides,
    NativePartitions, PanelLines, PixelRect, PlotDescription, TextRequestContext,
};
use crate::data::source::source_arc;
use crate::elements::{OccurrenceIdentity, ViewTarget};
use crate::font::canonical::OperationContext;
use crate::layout::{
    interior::SelectedAnnotationPlan, AddressRole, ComponentAddress, FacetCell, PanelPath,
    PreparedTextRequirement, PreparedTextRole,
};
use crate::theme::ResolvedTheme;
use crate::{Error, Result};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone)]
pub(crate) struct Note {
    index: usize,
    slot: usize,
    layer: Arc<AuthoredLayer>,
    group: Option<LayerComposite>,
}

// Index exact destinations once. Repeated member paths name a single occurrence;
// the snapshot shared by those occurrences needs no copy of the selector.
pub(crate) struct Explicit<'a>(HashMap<&'a FacetCell, Vec<Note>>);

impl<'a> Explicit<'a> {
    pub(crate) fn new(plot: &'a PlotDescription) -> Result<Self> {
        let mut notes = HashMap::<&FacetCell, Vec<Note>>::new();
        if !plot.has_panel_annotations() {
            return Ok(Self(notes));
        }
        for item in ordered_added_layer_entries(plot)? {
            let Some(index) = item.note_index else {
                continue;
            };
            let layer = item.entry.as_authored().expect("panel note");
            let Some(target) = layer
                .facet_target
                .as_ref()
                .filter(|t| !matches!(t, ViewTarget::Each))
            else {
                continue;
            };
            let mut snapshot = layer.try_snapshot()?;
            snapshot.facet_target = None;
            let layer = source_arc(snapshot)?;
            let mut add = |key: &'a FacetCell| -> Result<()> {
                crate::operation::check()?;
                notes
                    .try_reserve(1)
                    .map_err(|err| Error::Render(format!("empty facet notes: {err}").into()))?;
                let entries = notes.entry(key).or_default();
                if entries.last().is_none_or(|n| n.index != index) {
                    fit::reserve_growth(entries, 1, "empty facet notes")?;
                    entries.push(Note {
                        index,
                        slot: item.entry.slot,
                        layer: Arc::clone(&layer),
                        group: None,
                    });
                }
                Ok(())
            };
            match target {
                ViewTarget::Facet(cell) => add(cell)?,
                ViewTarget::Members(paths) => {
                    for path in paths {
                        if let [crate::layout::PanelStep::Facet(cell)] = path.steps() {
                            add(cell)?;
                        }
                    }
                }
                ViewTarget::Each => unreachable!(),
            }
        }
        Ok(Self(notes))
    }

    pub(crate) fn select(
        &mut self,
        plot: &PlotDescription,
        cell: &FacetCell,
        theme: &ResolvedTheme,
    ) -> Result<Vec<Note>> {
        let Some(mut notes) = self.0.remove(cell) else {
            return Ok(Vec::new());
        };
        if !plot.payload.element_overrides.is_empty() {
            let local = PanelPath::root().facet(cell.try_copy()?);
            for note in &mut notes {
                let (layer, group) = apply_authored_layer_overrides(
                    &note.layer,
                    &plot.payload.element_overrides,
                    Some(&local),
                    theme,
                )?;
                note.layer = source_arc(layer)?;
                note.group = group;
            }
        }
        Ok(notes)
    }
}

impl Note {
    pub(crate) fn independent(index: usize, note: crate::spec::PlotTextAnnotation) -> Result<Self> {
        Ok(Self {
            index,
            slot: index,
            layer: source_arc(note.into_layer())?,
            group: None,
        })
    }

    pub(crate) fn text_mut(&mut self) -> Result<&mut crate::Text> {
        if Arc::get_mut(&mut self.layer).is_none() {
            self.layer = source_arc(self.layer.try_snapshot()?)?;
        }
        Ok(
            Arc::get_mut(&mut self.layer).expect("unique note").elements[0]
                .kind
                .declared_text_mut()
                .expect("note text"),
        )
    }

    pub(crate) fn declaration(&self) -> Result<crate::spec::PlotTextAnnotation> {
        let element = self.layer.panel_annotation().expect("panel note");
        crate::spec::PlotTextAnnotation::at(
            element.get_at().expect("panel position").clone(),
            element
                .kind
                .declared_text()
                .expect("note text")
                .try_copy()?,
        )
    }

    pub(crate) fn census(
        &self,
        address: &ComponentAddress,
        theme: &ResolvedTheme,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<()> {
        let element = self.layer.panel_annotation().expect("selected note");
        if self.layer.visible && element.visible != Some(false) {
            PreparedTextRequirement::push_authored(
                requirements,
                address.child(
                    AddressRole::Annotation,
                    u32::try_from(self.index)
                        .map_err(|_| Error::Render("panel annotation address overflow".into()))?,
                )?,
                PreparedTextRole::Annotation,
                element.kind.declared_text(),
                element.text_role(theme),
                false,
                Some(stage),
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Destination<'a> {
    // Independent crossings have a placement and text declarations, but no Plot.
    pub source: Option<&'a PlotDescription>,
    pub occurrence: &'a OccurrenceIdentity,
    pub operation: &'a OperationContext,
    pub size: (f64, f64),
}

impl Destination<'_> {
    fn begin_capture<'a>(
        &'a self,
        path: &'a PanelPath,
    ) -> (ElementScope<'a>, label_ops::Scope<'a>) {
        let o = self.occurrence;
        let pick = ElementScope {
            root: &o.root,
            ancestors: &o.ancestors,
            placement: &o.placement,
            declaring_panel: &o.declaring_panel,
            active_panel: path,
        };
        let owner = label_ops::Scope {
            root: pick.root,
            ancestors: pick.ancestors,
            placement: pick.placement,
            declaring_panel: pick.declaring_panel,
        };
        let op = self.operation;
        if let Ok(mut drawn) = op.drawn_collector.lock() {
            drawn.reset_panel_authored(path);
        }
        if let Some(picks) = &op.pick_collector {
            if let Ok(mut picks) = picks.lock() {
                picks.reset_panel_authored(path);
            }
        }
        (pick, owner)
    }

    pub(crate) fn measure(
        &self,
        notes: &[Note],
        cell: &FacetCell,
        path: &PanelPath,
        rect: PixelRect,
        theme: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
    ) -> std::result::Result<Option<Box<SelectedAnnotationPlan>>, fit::PlanError> {
        if notes.is_empty() {
            return Ok(None);
        }
        let (pick, owner) = self.begin_capture(path);
        let op = self.operation;
        let partitions = NativePartitions::default();
        let lines = PanelLines {
            registered: None,
            gaps: path_text::gap::Panel::default(),
            members: MemberOverrides::default(),
            carriers: &path_text::NativeLayers::default(),
            panel: path,
            primary: None,
            native: &polyline::Sources::new(&partitions),
            installed: HashMap::new(),
        };
        let (width, height) = self.size;
        let clip = PixelRect::new(0., width, 0., height);
        let mut batch = panel_annotation::Batch::default();
        let mut order = Vec::new();
        fit::reserve(&mut order, notes.len(), "empty facet note order")?;
        for note in notes {
            crate::operation::check()?;
            let Note {
                index,
                slot,
                layer,
                group,
            } = note;
            let element = layer.panel_annotation().expect("selected note");
            let placed = batch.select(*index, layer, element, theme, scope, Some(rect))?;
            order.push(MeasuredAddedOp::PanelNote(*index));
            let scales = self.source.map(|source| {
                AuthoredLayerScaleContext::for_layer(source, owner, &lines, None, *slot, layer)
            });
            if !layer.visible {
                let entries = text::hidden_layer(
                    layer,
                    scales
                        .as_ref()
                        .expect("only Plot overrides can hide a layer"),
                    *slot,
                    pick,
                    height,
                    Some(cell),
                    theme.theme,
                )?;
                if let Ok(mut drawn) = op.drawn_collector.lock() {
                    for entry in entries {
                        drawn.push(entry);
                    }
                }
                continue;
            }
            let frame = FrameContext {
                panel_left: rect.x0,
                panel_top: height - rect.y1,
                panel_width: rect.width(),
                panel_height: rect.height(),
                component_text: placed.map(crate::coordinates::space::ComponentText::Panel),
                ..FrameContext::local_only(width, height)
            };
            let mut ops = Vec::new();
            if let Some((opacity, blend, isolation)) = *group {
                ops.push(DrawOp::BeginGroup {
                    opacity,
                    blend,
                    isolation,
                });
            }
            emit_authored_layer_captured(
                &self
                    .source
                    .map_or(crate::elements::ElementMount::Panel, |source| {
                        source.layer_mount(LayerSlot::Added(*slot))
                    }),
                layer,
                scales.as_ref(),
                &frame,
                rect,
                height,
                theme.theme,
                theme,
                scope,
                Some(cell),
                Some(op),
                Some(pick),
                op.pick_collector.is_some(),
                &mut ops,
            )?;
            if group.is_some() {
                ops.push(DrawOp::EndGroup);
            }
            batch.record(ops);
        }
        Ok(Some(Box::new(finish(batch, scope, clip, order)?)))
    }
}

fn finish(
    batch: panel_annotation::Batch,
    scope: &fit::FitScope,
    clip: PixelRect,
    order: Vec<MeasuredAddedOp>,
) -> std::result::Result<SelectedAnnotationPlan, fit::PlanError> {
    let mut geometry = GeometrySnapshot::new();
    let text = batch.finish(&mut Vec::new(), scope, clip, &mut geometry)?;
    Ok(SelectedAnnotationPlan {
        extras: None,
        authored: Some(source_arc(AuthoredElementsSnapshot {
            primary_gaps: None,
            before_primary: Vec::new(),
            after_primary: order,
        })?),
        panel_layer: Some("panel-annotations".into()),
        panel_clip: clip,
        auto_tag: None,
        text,
        geometry,
        explanation: None,
    })
}
