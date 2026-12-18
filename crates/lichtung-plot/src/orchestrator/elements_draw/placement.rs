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
    Frozen(&'a PlotDescription),
    Mounted(PanelCapture<'a>),
}

/// The installed host owns bindings and row edits even when the destination
/// is a finalized composition, which has no live capture or pick arena.
pub(super) struct Installation<'a> {
    pub(super) host: &'a PlotDescription,
    pub(super) capture: Option<PanelCapture<'a>>,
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
    // A Plot component belongs to the declaration but paints in one
    // concrete panel. A direct Canvas placement has the same path for both.
    pub(crate) active_panel: &'a crate::layout::PanelPath,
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
    pick: ElementScope<'_>,
    layer: &AuthoredLayer,
    frame: &FrameContext<'_>,
    clip: PixelRect,
    request: &TextRequestContext<'_, '_>,
    operation: &OperationContext,
    ops: &mut Vec<DrawOp>,
) -> Result<()> {
    let panel = pick.active_panel;
    let owner = label_ops::Scope {
        root: pick.root,
        ancestors: pick.ancestors,
        placement: pick.placement,
        declaring_panel: pick.declaring_panel,
    };
    let partitions = NativePartitions::prepare(source, None)?;
    let carriers = path_text::NativeLayers::new(source, None, panel, request.theme)?;
    let lines = PanelLines {
        registered: None,
        gaps: path_text::gap::Panel::default(),
        panel,
        carriers: &carriers,
        members: MemberOverrides::new(source, None),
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

/// Check declaration-time facts only. Frozen ranges, category key lookup
/// and conversions still belong to the successful preparation operation.
pub(crate) fn validate_live_placement_axes(
    host: &PlotDescription,
    provider: &PlotDescription,
    domain: super::StandaloneDomain,
    axes: &crate::composition::ContentAxes,
) -> Result<()> {
    use crate::coordinates::AxisRef;
    use crate::elements::overlay::{plot_axis_domain_kinds, AxisDomainKind};
    let entry = &host.added_layers_spec()[0];
    let defaults = [
        axes.x.as_ref().unwrap_or(&AxisRef::X),
        axes.y.as_ref().unwrap_or(&AxisRef::Y),
    ];
    let kinds = plot_axis_domain_kinds(provider);
    let kind = |i: usize, axis: &AxisRef| -> Result<AxisDomainKind> {
        let AxisRef::Secondary { side, index } = axis else {
            return Ok(kinds[i]);
        };
        if provider.get_secondary_axis_spec(axis).is_none() {
            return Err(Error::Data(
                format!("missing secondary axis {side:?}[{index}]").into(),
            ));
        }
        Ok(provider
            .secondary_axis_temporal_kind(*side, *index)
            .map_or(AxisDomainKind::Numeric, AxisDomainKind::Temporal))
    };
    let layer = entry.as_authored();
    let base = layer.map(|layer| super::layer_base_transform(layer, true));
    for (i, default) in defaults.into_iter().enumerate() {
        if let super::StandaloneDomain::SingleAxis(side) = domain {
            if (side == crate::layout::AxisSide::Bottom) != (i == 0) {
                continue;
            }
        }
        let axis = if let Some(base) = &base {
            let Some(axis) = super::effective_transform_axis(base, i, default) else {
                continue;
            };
            axis
        } else {
            default
        };
        let selected = kind(i, axis)?;
        let source = if let Some(layer) = layer {
            layer
                .training_coordinate(i == 0)
                .map(AxisDomainKind::from_axis_values)
        } else {
            entry
                .as_scientific()
                .map(|sci| plot_axis_domain_kinds(&sci.source)[i])
        };
        if let Some(source) = source {
            if !matches!(selected, AxisDomainKind::None) && !source.compatible_with_host(selected) {
                return Err(Error::Data(
                    format!(
                        "{} data is incompatible with the selected {} axis {axis:?}",
                        source.describe(),
                        selected.describe()
                    )
                    .into(),
                ));
            }
        }
    }
    if let (Some(layer), Some(base)) = (layer, base) {
        let mut check = |transform: &crate::coordinates::Transform2D| -> Result<()> {
            for (i, default) in defaults.into_iter().enumerate() {
                if let Some(axis) = super::effective_transform_axis(transform, i, default) {
                    kind(i, axis)?;
                }
            }
            Ok(())
        };
        if let crate::coordinates::DataClip::Path {
            transform: Some(tf),
            ..
        } = &layer.clip
        {
            check(tf)?;
        }
        super::walk_authored_projected_elements(
            &layer.elements,
            &base,
            |element, transform, _| {
                check(transform)?;
                super::visit_element_auxiliary_transforms(element, transform, &mut check)
            },
        )?;
    }
    Ok(())
}
