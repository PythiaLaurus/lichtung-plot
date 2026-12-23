//! Merge source-local owner namespaces only after each winning capture.
use super::{PanelProjectionRecord, PickCollector, PickFrame, PickOwner, PickScene};
use crate::layout::fit::reserve_growth;
use crate::{Error, Output, Result};

impl PickCollector {
    pub(crate) fn register_prose(&mut self) -> Result<u32> {
        let panel = crate::layout::PanelPath::root();
        self.register_authored_owner(
            &panel,
            super::PickedElement {
                placement_index: None,
                frame_id: self.frame_id(),
                panel: panel.clone(),
                layer_slot: None,
                role: super::ElementRole::Text,
                geometry_kinds: vec![super::GeometryKind::Text],
                declaration: None,
                reference: None,
                member_key: None,
                source_members: None,
                source_rows: None,
                data_position: None,
                draw_order: 0,
                ink_bounds: None,
                visible_bounds: None,
                parts: Vec::new(),
            },
        )
        .ok_or_else(|| Error::Render("text pick owner overflow".into()))
    }
}

pub(crate) struct CompositionPicks {
    pub(crate) base: PickCollector,
    placements: Vec<(u32, Option<PickScene>)>,
}

impl CompositionPicks {
    pub(crate) fn new() -> Self {
        Self {
            base: PickCollector::new(),
            placements: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, local: PickCollector) -> Result<()> {
        let index = self.placements.len();
        let offset = u32::try_from(self.base.owners.len())
            .map_err(|_| Error::Render("composition pick owner offset overflow".into()))?;
        let count = u32::try_from(local.owners.len())
            .map_err(|_| Error::Render("composition pick owner count overflow".into()))?;
        offset
            .checked_add(count)
            .ok_or_else(|| Error::Render("composition pick owner overflow".into()))?;
        reserve_growth(&mut self.placements, 1, "composition pick placements")?;
        self.placements.push((offset, local.scene));
        reserve_growth(
            &mut self.base.owners,
            local.owners.len(),
            "composition pick owners",
        )?;
        for mut owner in local.owners {
            crate::operation::check()?;
            match &mut owner {
                PickOwner::Element(element) => element.placement_index = Some(index),
                PickOwner::Layout(layout) => layout.placement_index = Some(index),
            }
            self.base.owners.push(owner);
        }
        // Retain even fully clipped declarations, but never turn a source's
        // local axes into additional base panels.
        for (path, bucket) in local.panels {
            let ids = &mut self.base.panels.entry(path).or_default().authored_owners;
            for group in [bucket.primary_owners, bucket.authored_owners] {
                reserve_growth(ids, group.len(), "composition pick panel owners")?;
                ids.extend(group.into_iter().map(|id| id + offset));
            }
        }
        Ok(())
    }

    pub(crate) fn finish(mut self, output: Output) -> Result<PickFrame> {
        let plan = output.scene().composition().expect("completed composition");
        if let Some(registry) = plan.base_drawn_registry() {
            for panel in registry.panels() {
                crate::operation::check()?;
                self.base
                    .panels
                    .entry(panel.panel.clone())
                    .or_default()
                    .projection
                    .get_or_insert_with(|| PanelProjectionRecord {
                        panel: panel.panel.clone(),
                        projection: panel.projection.0.clone(),
                        root_height: panel.root_size.1,
                        metadata: panel.metadata.clone(),
                    });
            }
        }
        let scene = PickScene::compose(plan, self.base.scene.take(), &mut self.placements)?;
        self.base.set_scene(scene);
        self.base.finish(output)
    }
}
