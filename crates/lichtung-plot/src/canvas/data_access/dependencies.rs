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
    /// Returns whether this level lost any placement frames.
    fn validate_scientific_placements(
        &self,
        depth: usize,
        changed: &[&Vec<usize>],
    ) -> Result<bool> {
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
        Ok(!retired.is_empty())
    }

    // A direct Plot's non-root rectangle paths are relative to this Canvas,
    // just like Canvas placements. Inset floats instead belong to their Plot.
    // Inspect only surviving consumers in the staged level.
    fn check_nested_frames(&self, after: &Self) -> Result<()> {
        let canvas = after.placements.free_placements().map(|(_, _, pin)| pin);
        let floats = after
            .placements
            .plots()
            .flatten()
            .flat_map(crate::builder::PlotDescription::floating_components_spec)
            .map(|float| &float.placement);
        for placement in canvas.chain(floats).chain(after.connectors.iter()) {
            crate::operation::check()?;
            if placement.empty_scientific_panel() {
                continue;
            }
            let mut check = Ok(());
            placement.visit_target_rect_refs(&mut |target| {
                if let Some(path) = target.panel_path() {
                    if check.is_ok() {
                        check = self.check_nested_frame(after, path);
                    }
                }
            });
            check?;
        }
        Ok(())
    }

    fn check_nested_frame(&self, after: &Self, path: &crate::layout::PanelPath) -> Result<()> {
        let steps = path.steps();
        if steps.len() < 2 {
            return Ok(()); // Direct targets are covered by validate_free_panel_dependents.
        }
        // Element edits preserve panel addresses. Stop at the first unchanged
        // mount, even if several mounts share the same declaration.
        let (mut before, mut staged) = (self, after);
        for (depth, step) in steps.iter().enumerate() {
            crate::operation::check()?;
            let index = match staged.placements.resolve_step(step) {
                Ok(index) => index,
                Err(Error::Data(_)) => return Ok(()),
                Err(error) => return Err(error),
            };
            if depth + 1 == steps.len() {
                let Some(order) = staged.placements.free_order(index) else {
                    return Ok(());
                };
                let retired = |canvas: &Self| {
                    canvas.placements.free_owners()[order]
                        .placement()
                        .is_some_and(crate::composition::Placement::empty_scientific_panel)
                };
                if retired(staged) && !retired(before) {
                    return Err(Error::Data(
                        format!("cannot retire {path:?}: required by a placement target").into(),
                    ));
                }
                break;
            }
            let (Some(old), Some(new)) = (
                before.placements.canvas(index),
                staged.placements.canvas(index),
            ) else {
                break;
            };
            if std::sync::Arc::ptr_eq(&old.placements, &new.placements) {
                break;
            }
            (before, staged) = (old, new);
        }
        Ok(())
    }

    pub(in crate::canvas) fn check_placement_source(&self, reference: &ElementRef) -> Result<()> {
        let resolved = match self.resolve_ref_panel(reference)? {
            ResolvedPanel::Plot(plot) => plot,
            ResolvedPanel::Element(tree, _) => return tree.resolve(reference).map(|_| ()),
            ResolvedPanel::Layout(_) | ResolvedPanel::Empty => {
                return Err(ops::stale_ref_error(reference))
            }
        };
        let (host, _) = ops::read_host(resolved.plot, reference)?;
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
        // Depth-first traversal keeps the current ancestor chain. A level
        // needs its rectangle targets checked at most once per transaction,
        // and only if a descendant actually retired a frame.
        let mut ancestors: Vec<Option<(&Self, &Self)>> = Vec::new();
        while let Some((before, after, depth, changed)) = stack.pop() {
            crate::operation::check()?;
            after.validate_alignments()?;
            // A path ending here identifies a component of this Canvas.
            let (here, changed) = changed.split_at(changed.partition_point(|p| p.len() == depth));
            ancestors.truncate(depth);
            if after.validate_scientific_placements(depth, changed)? {
                for ancestor in ancestors.iter_mut().rev() {
                    let Some((old, new)) = ancestor.take() else {
                        break;
                    };
                    old.check_nested_frames(new)?;
                }
            }
            for (_, owner, placement) in after.placements.free_placements() {
                crate::operation::check()?;
                let Some(reference) = placement.live_element_ref() else {
                    continue;
                };
                if reference.root_id() != &before.placements.root_id {
                    continue;
                }
                if let Some(step) = reference.panel().steps().first() {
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
                } else if here.is_empty() {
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
                if after.placements.canvas(branch[0][depth]).is_some() {
                    if ancestors.len() == depth {
                        super::reserve_growth(&mut ancestors, 1, "Canvas frame dependencies")?;
                        ancestors.push(Some((before, after)));
                    }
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
