//! A live placement stores a reference relative to its own Canvas. Each
//! enclosing Canvas can therefore depend on a different occurrence of the
//! same shared subtree. Check those roots before publishing a structural edit.
use super::{Canvas, ElementRef, Error, ResolvedPanel, Result};
use crate::elements::ops;

impl Canvas {
    fn check_placement_source(&self, reference: &ElementRef) -> Result<()> {
        let resolved = match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Plot(plot) => plot,
            ResolvedPanel::Element(tree, _) => return tree.resolve(reference).map(|_| ()),
            ResolvedPanel::Empty => return Err(ops::stale_ref_error(reference)),
        };
        if let Some(tree) = ops::local::LocalTree::component(
            resolved.plot,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            reference,
        )? {
            return tree.resolve(reference).map(|_| ());
        }
        let (target, _) = ops::resolve_ref(
            resolved.plot,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            reference,
        )?;
        ops::validate_selection(resolved.plot, &resolved.placement, &target, reference)
    }

    /// Paths are sorted physical owner indices, used only to prune unaffected
    /// branches. The actual reference must still resolve in its declaring root.
    pub(super) fn validate_element_dependencies<'a>(
        &self,
        staged: &Self,
        paths: impl IntoIterator<Item = &'a Vec<usize>>,
    ) -> Result<()> {
        let paths: Vec<_> = paths.into_iter().collect();
        let mut stack = vec![(self, staged, 0, paths.as_slice())];
        while let Some((before, after, depth, changed)) = stack.pop() {
            crate::operation::check()?;
            after.validate_alignments()?;
            for (_, owner, placement) in before.placements.free_placements() {
                crate::operation::check()?;
                let Some(reference) = placement.live_element_ref() else {
                    continue;
                };
                if reference.root_id() != &before.placements.root_id {
                    continue;
                }
                let Some(step) = reference.panel().steps().first() else {
                    continue;
                };
                let index = match before.placements.resolve_step(step) {
                    Ok(index) => index,
                    Err(Error::Data(_)) => continue,
                    Err(error) => return Err(error),
                };
                if changed
                    .binary_search_by_key(&index, |path| path[depth])
                    .is_err()
                {
                    continue;
                }
                // Pre-existing stale links are not a veto on unrelated edits.
                match after.check_placement_source(reference) {
                    Ok(()) => {}
                    Err(error @ Error::Data(_)) => match before.check_placement_source(reference) {
                        Ok(()) => {
                            return Err(error.with_prefix(&format!(
                                "cannot retire {reference:?}: required by placement {}",
                                owner.label()
                            )))
                        }
                        Err(Error::Data(_)) => {}
                        Err(other) => return Err(other),
                    },
                    Err(error) => return Err(error),
                }
            }
            for branch in changed.chunk_by(|a, b| a[depth] == b[depth]) {
                if branch[0].len() > depth + 1 {
                    let index = branch[0][depth];
                    super::reserve_growth(&mut stack, 1, "Canvas edit dependencies")?;
                    stack.push((
                        before.placements.canvas(index).expect("validated parent"),
                        after.placements.canvas(index).expect("retained parent"),
                        depth + 1,
                        branch,
                    ));
                }
            }
        }
        Ok(())
    }
}
