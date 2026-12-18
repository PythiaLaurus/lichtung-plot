//! Stage paths against the original installations, then detach only the
//! affected Canvas branches and local declarations.
use super::{Canvas, ElementEdit, ElementRef, LocalTree, Result};
use crate::canvas::element_panel::ElementPanelSource;
use crate::elements::ops::local;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(super) struct Batch(BTreeMap<Mount, Vec<local::Target>>);

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Mount {
    indices: Vec<usize>,
    connector: Option<usize>,
}

impl Batch {
    pub(super) fn push(
        &mut self,
        tree: &LocalTree<'_>,
        indices: Vec<usize>,
        reference: &ElementRef,
        edits: Option<&[ElementEdit]>,
    ) -> Result<()> {
        let target = match edits {
            Some(fields) => tree.target(reference, fields)?,
            None => tree.declaration(reference)?,
        };
        let connector = tree.root.get_connector().map(|_| tree.order);
        let targets = self.0.entry(Mount { indices, connector }).or_default();
        super::reserve_growth(targets, 1, "local Element targets")?;
        targets.push(target);
        Ok(())
    }

    pub(super) fn remove(
        self,
        canvas: &mut Canvas,
        changed: &mut std::collections::BTreeSet<Vec<usize>>,
    ) -> Result<()> {
        // Descending component ordinals keep the remaining addresses stable.
        for (Mount { indices, connector }, mut targets) in self.0.into_iter().rev() {
            if let Some(order) = connector {
                local::check_targets(&mut targets)?;
                let _ = Arc::make_mut(&mut canvas.canvas_mut_at(&indices).connectors).remove(order);
                changed.insert(indices);
                continue;
            }
            let source = canvas.local_mut_at(&indices);
            local::remove(&mut source.layer.elements[0], &mut targets)?;
            source.index = local::LocalIndex::default();
            changed.insert(indices);
        }
        Ok(())
    }

    pub(super) fn edit(self, canvas: &mut Canvas, edits: &[ElementEdit]) -> Result<()> {
        for (Mount { indices, connector }, mut targets) in self.0 {
            let source = match connector {
                Some(order) => canvas.canvas_mut_at(&indices).connector_mut(order),
                None => canvas.local_mut_at(&indices),
            };
            local::edit(&mut source.layer.elements[0], &mut targets, edits)?;
        }
        Ok(())
    }
}

impl Canvas {
    pub(super) fn connector_mut(&mut self, order: usize) -> &mut ElementPanelSource {
        Arc::make_mut(&mut self.connectors)[order]
            .local_source_mut()
            .expect("installed connector")
    }

    pub(super) fn canvas_mut_at(&mut self, parents: &[usize]) -> &mut Self {
        let mut current = self;
        for &idx in parents {
            current = Arc::make_mut(&mut current.placements)
                .canvas_mut(idx)
                .expect("resolved Canvas");
        }
        current
    }

    pub(super) fn local_mut_at(&mut self, indices: &[usize]) -> &mut ElementPanelSource {
        let (&leaf, parents) = indices.split_last().expect("resolved Element panel");
        Arc::make_mut(&mut self.canvas_mut_at(parents).placements)
            .local_element_mut(leaf)
            .expect("resolved local Element panel")
    }
}
