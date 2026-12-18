//! Facet controls follow original keys. Resolve a regional suffix against
//! the current mount, never a cell ordinal retained from a previous plot.
use std::{collections::HashSet, sync::Arc};

use super::{
    AxisOptions, AxisRef, Faceted, PanelEdits, PanelPath, PlotDescription, Theme, ViewTarget,
};
use crate::{
    builder::data_access::ResolvedInsetPath, elements::OccurrenceIdentity, layout::PanelStep,
    Error, Result,
};

#[derive(Clone, Default)]
pub(super) struct RegionEdits {
    pub(super) controls: Controls,
    pub(super) elements: Option<Box<crate::builder::mount::MountEdits>>,
}

#[derive(Clone, Default)]
pub(super) struct Controls {
    pub(super) axes: usize,
    pub(super) theme: bool,
}

impl Controls {
    pub(super) fn axis(&mut self, plot: &mut PlotDescription, axis: AxisRef, edit: AxisOptions) {
        let overrides = &mut plot.payload_mut().local_axis_overrides;
        // Only the trailing controls belong to this facet. Fold the patches
        // from empty, never from the child's effective axis: a replacement
        // supplies its own defaults, and exact ticks only mask a generator.
        let start = overrides.len() - self.axes;
        let mut merged = None;
        for (_, _, prior) in overrides.extract_if(start.., |(_, key, _)| *key == axis) {
            crate::builder::merge_axis_options(merged.get_or_insert_default(), &prior);
        }
        let options = if let Some(mut prior) = merged {
            crate::builder::merge_axis_options(&mut prior, &edit);
            prior
        } else {
            edit
        };
        overrides.push((ViewTarget::Each, axis, options));
        self.axes = overrides.len() - start;
    }

    pub(super) fn set_theme(&mut self, plot: &mut PlotDescription, theme: Option<Arc<Theme>>) {
        plot.payload_mut().theme = theme;
        self.theme = true;
    }

    pub(super) fn child_axis_count(&self, plot: &PlotDescription) -> Result<usize> {
        plot.local_axis_overrides_spec()
            .len()
            .checked_sub(self.axes)
            .ok_or_else(|| Error::Data("missing mounted facet axis overrides".into()))
    }

    fn validate(&self, plot: &PlotDescription) -> Result<()> {
        let axes = plot.local_axis_overrides_spec();
        for (target, axis, options) in &axes[self.child_axis_count(plot)?..] {
            crate::builder::validate_axis_in_entry(plot, target, axis, options)
                .map_err(|e| e.with_prefix(&format!("{axis:?}")))?;
        }
        Ok(())
    }

    fn strip_axes(&self, plot: &mut PlotDescription) -> Result<()> {
        if self.axes != 0 {
            let child_axes = self.child_axis_count(plot)?;
            plot.payload_mut().local_axis_overrides.truncate(child_axes);
        }
        Ok(())
    }

    fn reattach(&self, old: &PlotDescription, new: &mut PlotDescription) -> Result<()> {
        if self.theme {
            new.payload_mut().theme.clone_from(&old.payload.theme);
        }
        if self.axes > 0 {
            let axes = old.local_axis_overrides_spec();
            new.payload_mut()
                .local_axis_overrides
                .extend_from_slice(&axes[self.child_axis_count(old)?..]);
        }
        Ok(())
    }
}

pub(super) fn region<'a>(
    plot: &'a PlotDescription,
    path: &PanelPath,
) -> Result<ResolvedInsetPath<'a>> {
    let resolved = plot.resolve_inset_path(&OccurrenceIdentity::root_plot(plot), path.steps())?;
    if !matches!(
        resolved.inset_slots.steps(),
        [PanelStep::Matrix(..) | PanelStep::Marginal(_)]
    ) {
        return Err(Error::Data(
            format!("no mounted scientific drawing at {path:?}").into(),
        ));
    }
    Ok(resolved)
}

fn region_mut<'a>(
    plot: &'a mut PlotDescription,
    path: &PanelPath,
) -> Result<&'a mut PlotDescription> {
    let slots = region(plot, path)?.inset_slots;
    plot.inset_child_mut(&slots, crate::builder::mount::MountEdit::FacetControl)
}

impl PanelEdits {
    pub(in crate::canvas) fn record_region(
        &mut self,
        local: PanelPath,
        child: &PlotDescription,
        edit: crate::builder::mount::MountEdit<'_>,
    ) -> Result<()> {
        super::super::reserve_canvas_range_map(&mut self.regions, 1, "facet regions")?;
        // All layers contributed by the draw, including its own overlays,
        // are pre-existing layers from the facet's point of view.
        self.regions
            .entry(local)
            .or_default()
            .elements
            .get_or_insert_with(Default::default)
            .record(child, &[], edit);
        Ok(())
    }

    pub(super) fn retire_region_elements(&mut self) {
        // Element edits belong to the old occurrence, not its replacement.
        self.regions.retain(|_, region| {
            region.elements = None;
            region.controls.axes != 0 || region.controls.theme
        });
    }

    pub(super) fn validate_controls(&self, plot: &PlotDescription) -> Result<()> {
        self.root.validate(plot)?;
        for (path, RegionEdits { controls, .. }) in &self.regions {
            controls
                .validate(region(plot, path)?.plot)
                .map_err(|e| e.with_prefix(&format!("{path:?}")))?;
        }
        Ok(())
    }

    pub(super) fn strip_axes(&self, plot: &mut PlotDescription) -> Result<()> {
        self.root.strip_axes(plot)?;
        self.strip_region_axes(plot)
    }

    pub(super) fn strip_region_axes(&self, plot: &mut PlotDescription) -> Result<()> {
        for (path, RegionEdits { controls, .. }) in &self.regions {
            if controls.axes != 0 {
                controls.strip_axes(region_mut(plot, path)?)?;
            }
        }
        Ok(())
    }

    pub(super) fn reattach_controls(
        &self,
        old: &PlotDescription,
        new: &mut PlotDescription,
    ) -> Result<()> {
        self.root.reattach(old, new)?;
        for (path, RegionEdits { controls, .. }) in &self.regions {
            controls.reattach(region(old, path)?.plot, region_mut(new, path)?)?;
        }
        Ok(())
    }
}

impl Faceted {
    /// Resolve a Python shorthand side on the same scientific child as axis_in.
    #[doc(hidden)]
    pub fn secondary_count_at(
        &self,
        path: &PanelPath,
        side: crate::coordinates::AxisSide,
    ) -> Result<usize> {
        let (root, local) = path
            .split_facet()
            .ok_or_else(|| Error::Data("expected facet path".into()))?;
        let plot = self
            .canvas
            .placements
            .plot(self.index(&root)?)
            .expect("occupied facet");
        let child = if local.is_root() {
            plot
        } else {
            region(plot, &local)?.plot
        };
        Ok(child
            .secondary_axes_spec()
            .iter()
            .filter(|axis| axis.side() == side)
            .count())
    }

    // Only explicit regional paths descend. Whole-facet controls and retained
    // empty crossings are handled by the ordinary facet selectors.
    pub(super) fn edit_regions(
        &mut self,
        target: &mut ViewTarget,
        mut edit: impl FnMut(&mut PlotDescription, &mut Controls) -> Result<()>,
    ) -> Result<bool> {
        let ViewTarget::Members(paths) = target else {
            return Ok(false);
        };
        let regional = |path: &PanelPath| {
            matches!(
                path.steps(),
                [
                    PanelStep::Facet(_),
                    PanelStep::Matrix(..) | PanelStep::Marginal(_)
                ]
            )
        };
        let mut seen = HashSet::new();
        for path in paths.iter().filter(|path| regional(path)) {
            crate::operation::check()?;
            seen.try_reserve(1)
                .map_err(|e| Error::Data(format!("facet regions: {e}").into()))?;
            if !seen.insert(path) {
                continue;
            }
            let placements = Arc::make_mut(&mut self.canvas.placements);
            let index = placements.resolve_step(&path.steps()[0])?;
            let (plot, edits) = placements.facet_edit(index);
            let local = PanelPath::from_steps(&path.steps()[1..]);
            let child = region_mut(plot, &local).map_err(|e| e.at_panel("facet control", path))?;
            super::super::reserve_canvas_range_map(&mut edits.regions, 1, "facet regions")?;
            edit(child, &mut edits.regions.entry(local).or_default().controls)
                .map_err(|e| e.at_panel("facet control", path))?;
        }
        if seen.is_empty() {
            return Ok(false);
        }
        paths.retain(|path| !regional(path));
        Ok(paths.is_empty())
    }
}
