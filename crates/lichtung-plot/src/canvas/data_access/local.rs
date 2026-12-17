//! Stage paths against the original installations, then detach only the
//! affected Canvas branches and local declarations.
use super::{Canvas, ElementEdit, ElementRef, LocalTree, Payload, Result};
use crate::canvas::element_panel::ElementPanelSource;
use crate::elements::ops::local;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(super) struct Batch(BTreeMap<Vec<usize>, Vec<local::Target>>);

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
        let targets = self.0.entry(indices).or_default();
        super::reserve_growth(targets, 1, "local Element targets")?;
        targets.push(target);
        Ok(())
    }

    pub(super) fn remove(
        self,
        canvas: &mut Canvas,
        changed: &mut std::collections::BTreeSet<Vec<usize>>,
    ) -> Result<()> {
        for (indices, mut targets) in self.0 {
            let source = canvas.local_mut_at(&indices);
            local::remove(&mut source.layer.elements[0], &mut targets)?;
            source.index = local::LocalIndex::default();
            changed.insert(indices);
        }
        Ok(())
    }

    pub(super) fn edit(self, canvas: &mut Canvas, edits: &[ElementEdit]) -> Result<()> {
        for (indices, mut targets) in self.0 {
            let source = canvas.local_mut_at(&indices);
            local::edit(&mut source.layer.elements[0], &mut targets, edits)?;
        }
        Ok(())
    }
}

impl Canvas {
    pub(super) fn local_mut_at(&mut self, indices: &[usize]) -> &mut ElementPanelSource {
        let (&leaf, parents) = indices.split_last().expect("resolved Element panel");
        let mut current = self;
        for &idx in parents {
            current = Arc::make_mut(&mut current.placements)
                .canvas_mut(idx)
                .expect("resolved Canvas");
        }
        let Some(Payload::Element(source)) =
            Arc::make_mut(&mut current.placements).payload_mut(leaf)
        else {
            unreachable!("resolved local Element panel")
        };
        Arc::make_mut(source)
    }
}
