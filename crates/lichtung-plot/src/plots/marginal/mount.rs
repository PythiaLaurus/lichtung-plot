//! Acquisition is independent of scientific preparation and layout feedback.

use crate::{
    builder::PlotDescription,
    data::{
        source::RowSourceContext, DataRole, InstanceId, PanelData, PanelDraw, PanelInputs, PlotData,
    },
    elements::{Overlay, ViewTarget},
    input::PlotInput,
    layout::{ComponentAddress, MarginalRegion, PanelPath},
    orchestrator::registration::{RowSelection, Scope},
    Error, Result,
};

#[derive(Clone)]
pub(crate) struct TopPanel {
    pub(crate) draw: PanelDraw,
    pub(crate) child: PlotDescription,
    pub(crate) identity: InstanceId,
    // Only edits installed by the parent survive regeneration. The draw
    // supplies its own axes, layers and theme afresh on every binding.
    pub(crate) axis_edits: usize,
    pub(crate) theme_edited: bool,
    overlays: Vec<MountedOverlay>,
}

#[derive(Clone)]
struct MountedOverlay {
    source: PlotDescription,
    options: Overlay,
    slots: Vec<usize>,
}

impl TopPanel {
    pub(crate) fn take_recursive_contents(
        self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        use crate::composition::release::Pending;
        pending.push(Pending::Plot(self.child.into_payload()));
        for overlay in self.overlays {
            pending.push(Pending::Plot(overlay.source.into_payload()));
        }
    }

    pub(crate) fn is_top(path: &PanelPath) -> bool {
        matches!(
            path.steps(),
            [crate::layout::PanelStep::Marginal(MarginalRegion::Top)]
        )
    }

    pub(crate) fn overlay(&mut self, source: PlotDescription, options: Overlay) -> Result<()> {
        let slots = self
            .child
            .apply_plot_overlay(&source, &options)
            .map_err(|e| e.with_prefix("marginal.top"))?;
        crate::data::source::reserve_source(&mut self.overlays, 1)?;
        self.overlays.push(MountedOverlay {
            source,
            options,
            slots,
        });
        Ok(())
    }

    pub(crate) fn bind(chart: &PlotDescription, draw: PanelDraw) -> Result<Box<Self>> {
        let path = PanelPath::root().marginal(MarginalRegion::Top);
        let panel = Self::project(chart, &draw, &path).map_err(|error| {
            let mut error = error.with_prefix("marginal.top");
            if let Error::Data(d) = &mut error {
                *d = d.clone().with_context(d.context().clone().with_panel(path));
            }
            error
        })?;
        let mut child = draw.generate(&panel)?.into_description();
        if !child.is_single_scientific_area() {
            return Err(Error::Data(
                "marginal.top requires a child with one measurement x axis".into(),
            ));
        }
        child
            .validate_value_alignment()
            .map_err(|e| e.with_prefix("marginal.top"))?;
        let mut overlays = Vec::new();
        let mut axis_edits = 0;
        let mut theme_edited = false;
        if let Some(previous) = &chart.payload.marginal_top {
            theme_edited = previous.theme_edited;
            if theme_edited {
                child
                    .payload_mut()
                    .theme
                    .clone_from(&previous.child.payload.theme);
            }
            overlays = previous.reattach_overlays(&mut child)?;
            axis_edits = previous.axis_edits;
            let axes = previous.child.local_axis_overrides_spec();
            for (target, axis, options) in &axes[axes.len() - axis_edits..] {
                crate::builder::validate_axis_in_entry(&child, target, axis, options)
                    .map_err(|e| e.with_prefix("marginal.top"))?;
                child.payload_mut().local_axis_overrides.push((
                    target.clone(),
                    axis.clone(),
                    options.clone(),
                ));
            }
        }
        Ok(Box::new(Self {
            overlays,
            axis_edits,
            theme_edited,
            draw,
            child,
            identity: InstanceId::new(),
        }))
    }

    fn reattach_overlays(&self, child: &mut PlotDescription) -> Result<Vec<MountedOverlay>> {
        let mut retained = Vec::new();
        crate::data::source::reserve_source(&mut retained, self.overlays.len())?;
        for overlay in &self.overlays {
            let live = |slot: &usize| {
                self.child
                    .added_layers_spec()
                    .iter()
                    .any(|e| e.slot == *slot)
            };
            if !overlay.slots.iter().any(live) {
                continue;
            }
            let slots = child
                .apply_plot_overlay(&overlay.source, &overlay.options)
                .map_err(|e| e.with_prefix("marginal.top"))?;
            // A new child can start numbering at a different slot. Preserve
            // deletions by the source layer's ordinal in this overlay.
            if slots.len() != overlay.slots.len() {
                return Err(Error::Data(
                    "marginal.top overlay changed its layer count".into(),
                ));
            }
            if !overlay.slots.iter().all(live) {
                crate::builder::strip_layers(child, |slot| {
                    slots
                        .binary_search(&slot)
                        .is_ok_and(|i| !live(&overlay.slots[i]))
                });
            }
            retained.push(MountedOverlay {
                source: overlay.source.clone(),
                options: overlay.options.clone(),
                slots,
            });
        }
        Ok(retained)
    }

    fn project(chart: &PlotDescription, draw: &PanelDraw, path: &PanelPath) -> Result<PanelData> {
        chart.validate_value_alignment()?;
        let PlotInput::Marginal { x, y } = chart.payload.input.as_ref() else {
            return Err(Error::Data("expected a Marginal parent".into()));
        };
        let operation = crate::font::canonical::OperationContext::new();
        let scope = Scope::new(
            chart,
            &operation,
            0,
            ComponentAddress::root(),
            RowSelection::Full,
            None,
            None,
        )?;
        let source = RowSourceContext::new(chart, &scope, &operation);
        let data = PlotData::checked(chart, &scope, &source, &operation)?;
        let slots = super::paired_rows(chart, data)?.slots;
        if slots.is_empty() {
            return Err(Error::Data("no paired observations".into()));
        }
        let mut base = PanelInputs::new().numeric(DataRole::Value, x.clone())?;
        for (role, column) in [
            (DataRole::Hue, chart.payload.hue.as_ref()),
            (DataRole::Group, chart.payload.group.as_ref()),
        ] {
            if let Some(v) = column {
                base = base.category(role, v.clone())?;
            }
        }
        if let Some(ids) = &chart.payload.source_rows {
            base = base.source_rows(ids.clone())?;
        }
        // Y participates in the proof of shared membership, but is not a
        // declared field of the univariate projection.
        let fields = draw.bind_inputs(&base)?;
        let aligned = base.numeric(DataRole::Y, y.clone())?;
        fields.project_on(&aligned, path.clone(), &slots)
    }
}

impl PlotDescription {
    pub(crate) fn targeted_top_mut(
        &mut self,
        target: Option<&ViewTarget>,
    ) -> Option<&mut TopPanel> {
        if matches!(target, Some(ViewTarget::Members(paths))
            if !paths.is_empty() && paths.iter().all(TopPanel::is_top))
        {
            self.payload_mut().marginal_top.as_deref_mut()
        } else {
            None
        }
    }
}
