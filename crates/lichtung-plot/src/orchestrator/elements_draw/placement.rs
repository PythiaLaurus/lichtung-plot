//! The source operation owns measurement, caches and sealed fonts. The caller
//! owns the declaration address, pick arena and the reserved paint position.
use super::{
    emit_authored_layer_captured, label_ops, path_text, polyline, AuthoredLayer,
    AuthoredLayerScaleContext, DrawOp, ElementScope, FrameContext, MemberOverrides,
    NativePartitions, PanelLines, PixelRect, TextRequestContext,
};
use crate::builder::PlotDescription;
use crate::composition::{FixedSource, NativeTarget};
use crate::elements::OccurrenceIdentity;
use crate::font::canonical::{OperationContext, SealedTextVerifier};
use crate::layout::{fit, Rect};
use crate::render::backend::Backend;
use crate::{Error, Result};

pub(crate) enum StandaloneInput<'a> {
    Detached(Box<crate::elements::ElementSnapshot>),
    Mounted(PanelCapture<'a>),
}

#[derive(Clone)]
pub(crate) enum StandaloneOutput {
    Frozen(FixedSource),
    Mounted(Rect),
    Empty,
}

pub(crate) struct PanelCapture<'a> {
    pub(crate) host: &'a PlotDescription,
    pub(crate) owner: OccurrenceIdentity,
    pub(crate) parent: &'a OperationContext,
    pub(crate) target: NativeTarget<'a>,
    pub(crate) backend: &'a mut dyn Backend,
    pub(crate) token: usize,
}

impl PanelCapture<'_> {
    pub(crate) fn complete(
        &mut self,
        operation: &OperationContext,
        verifier: Option<&SealedTextVerifier<'_>>,
        local: Rect,
        origin: (f64, f64),
        height: f64,
        mut paint: impl FnMut(&mut dyn Backend) -> Result<()>,
    ) -> Result<StandaloneOutput> {
        let bounds = Rect::new(origin.0, origin.1, local.width(), local.height())?;
        let mut view = self.target.view(bounds, height)?;
        view.local = local;
        let viewport = self
            .backend
            .complete_view(self.token, view, verifier, &mut paint)?;
        let mut entries = operation
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("scientific drawn collector lock poisoned".into()))?;
        self.parent
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?
            .append_local(&mut entries, Some(viewport))?;
        Ok(StandaloneOutput::Mounted(view.frame))
    }
}

/// Capture in the original projection's coordinate system, including
/// secondary axes, instead of projecting the emitted geometry a second time.
#[expect(
    clippy::too_many_arguments,
    reason = "projected capture shares the source operation and installed declaration"
)]
pub(super) fn emit(
    source: &PlotDescription,
    o: &OccurrenceIdentity,
    layer: &AuthoredLayer,
    frame: &FrameContext<'_>,
    clip: PixelRect,
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let panel = &o.declaring_panel;
    let pick = ElementScope {
        root: &o.root,
        ancestors: &o.ancestors,
        placement: &o.placement,
        declaring_panel: panel,
        active_panel: panel,
    };
    let owner = label_ops::Scope {
        root: pick.root,
        ancestors: pick.ancestors,
        placement: pick.placement,
        declaring_panel: panel,
    };
    let partitions = NativePartitions::prepare(source, None)?;
    let carriers = path_text::NativeLayers::new(source, None, panel, request.theme)?;
    let lines = PanelLines {
        gaps: path_text::gap::Panel::default(),
        panel,
        carriers: &carriers,
        members: MemberOverrides::default(),
        primary: None,
        native: &polyline::Sources::new(&partitions),
        installed: std::collections::HashMap::new(),
    };
    let slot = source.added_layers_spec()[0].slot;
    let scales = AuthoredLayerScaleContext::for_layer(source, owner, &lines, None, slot, layer);
    emit_authored_layer_captured(
        &source.layer_mount(crate::elements::LayerSlot::Added(slot)),
        layer,
        Some(&scales),
        frame,
        clip,
        frame.figure_height,
        request.theme,
        request,
        &fit::FitScope::root(),
        None,
        Some(operation),
        Some(pick),
        operation.pick_collector.is_some(),
        ops,
    )
}
