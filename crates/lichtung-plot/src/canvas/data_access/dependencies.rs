//! A live placement stores a reference relative to its own Canvas. Each
//! enclosing Canvas can therefore depend on a different occurrence of the
//! same shared subtree. Check those roots before publishing a structural edit.
use super::{Canvas, ElementRef, Error, ResolvedPanel, Result};
use crate::elements::ops;

impl Canvas {
    pub(super) fn validate_edited_floats<'a>(
        &self,
        refs: impl IntoIterator<Item = &'a ElementRef>,
    ) -> Result<()> {
        crate::composition::PlotFloatingOccurrence::validate_edited(refs, |path| {
            match self.resolve_panel_path(path)? {
                ResolvedPanel::Plot(plot) if plot.layout_panel => Ok(Some(plot.plot)),
                _ => Err(Error::Data(
                    format!("invalid Plot component provider: {path:?}").into(),
                )),
            }
        })
    }

    /// Validate the whole staged batch. Resolve an implicit supplier at most
    /// once per Canvas level, without enrolling any deferred training host.
    fn validate_scientific_placements(&self, depth: usize, changed: &[&Vec<usize>]) -> Result<()> {
        let mut retired = Vec::new();
        let mut unique = None;
        for path in changed.iter().filter(|path| path.len() == depth + 1) {
            crate::operation::check()?;
            let Some(order) = self.placements.free_order(path[depth]) else {
                continue;
            };
            let Some(placement) = self.placements.free_owners()[order].placement() else {
                continue;
            };
            if placement.scientific_host().is_none() {
                continue;
            }
            if placement.empty_scientific_panel() {
                super::reserve_growth(&mut retired, 1, "retired placement frames")?;
                retired.push(order);
                continue;
            }
            let provider = if let Some(path) = placement.projection_from_path() {
                path
            } else if placement.content_borrows_unique_base_projection()? {
                if unique.is_none() {
                    unique = Some(self.unique_plot_panel_path(false)?);
                }
                // Missing or ambiguous providers are diagnosed at preparation.
                let Some(Some(path)) = &unique else { continue };
                path
            } else {
                continue;
            };
            match self.resolve_panel_path(provider)? {
                ResolvedPanel::Plot(plot) if plot.layout_panel => {
                    placement.validate_live_axes(plot.plot)?;
                }
                _ => {
                    return Err(Error::Data(
                        format!("invalid projection_from panel: {provider:?}").into(),
                    ))
                }
            }
        }
        if !retired.is_empty() {
            self.validate_free_panel_dependents(&retired)?;
        }
        Ok(())
    }

    fn check_target_frames(
        &self,
        after: &Self,
        placement: &crate::composition::Placement,
    ) -> Result<()> {
        crate::operation::check()?;
        let mut check = Ok(());
        placement.visit_target_rect_refs(&mut |target| {
            if let Some(path) = target.panel_path() {
                if check.is_ok() {
                    check = self.check_nested_frame(after, path);
                }
            }
        });
        check
    }

    fn check_nested_frame(&self, after: &Self, path: &crate::layout::PanelPath) -> Result<()> {
        if path.steps().len() < 2 {
            return Ok(());
        }
        let retired = match after.resolve_panel_path(path) {
            Ok(ResolvedPanel::Plot(plot)) => {
                !plot.layout_panel && plot.plot.added_layers_spec().is_empty()
            }
            Ok(_) | Err(Error::Data(_)) => false,
            Err(error) => return Err(error),
        };
        if retired {
            if let ResolvedPanel::Plot(plot) = self.resolve_panel_path(path)? {
                if !plot.plot.added_layers_spec().is_empty() {
                    return Err(Error::Data(
                        format!("cannot retire {path:?}: required by a placement target").into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_placement_source(&self, reference: &ElementRef) -> Result<()> {
        let resolved = match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Plot(plot) => plot,
            ResolvedPanel::Element(tree, _) => return tree.resolve(reference).map(|_| ()),
            ResolvedPanel::Empty => return Err(ops::stale_ref_error(reference)),
        };
        let (host, _) = ops::read_host(resolved.plot, reference);
        if let Some(tree) = ops::local::LocalTree::component(
            host,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            reference,
        )? {
            return tree.resolve(reference).map(|_| ());
        }
        let (target, _) = ops::resolve_ref(
            host,
            &self.placements.root_id,
            &resolved.ancestors,
            &resolved.placement,
            &resolved.declaring_panel,
            reference,
        )?;
        ops::validate_selection(host, &resolved.placement, &target, reference)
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
            after.validate_scientific_placements(depth, changed)?;
            // Direct Plot floats can target a nested Canvas frame at this
            // level. Insets resolve within their parent Plot instead.
            if changed.iter().any(|path| path.len() > depth + 1) {
                for index in 0..after.placements.len() {
                    crate::operation::check()?;
                    let Some(plot) = after.placements.plot(index) else {
                        continue;
                    };
                    for float in plot.floating_components_spec() {
                        before.check_target_frames(after, float)?;
                    }
                }
            }
            for (_, owner, placement) in after.placements.free_placements() {
                crate::operation::check()?;
                if placement.empty_scientific_panel() {
                    continue;
                }
                before.check_target_frames(after, placement)?;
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
