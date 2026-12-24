//! Axis controls are ordered patches. Keep addresses (including validations
//! after a new split), but do not retain overwritten policies in Full.
use super::PlotDescription;
use crate::{
    coordinates::{AxisOptions, AxisRef, AxisScale, TickGeneration, TimeTicks},
    elements::ViewTarget,
    layout::PanelPath,
};
use std::collections::HashSet;

impl super::Plot {
    /// A single-area Canvas panel owns its primary window outright. Store it
    /// on the plot before training, so a reset cannot recover a fixed seed
    /// from the source snapshot. All other edits use ordinary local patches.
    pub(crate) fn panel_axis(
        mut self,
        axis: AxisRef,
        mut edit: AxisOptions,
    ) -> crate::Result<Self> {
        if self.description.is_single_scientific_area()
            && matches!(axis, AxisRef::X | AxisRef::Y)
            && (edit.window.is_some() || edit.temporal_window.is_some() || edit.patch.window_auto)
        {
            super::validate_axis_in_entry(&self.description, &ViewTarget::Each, &axis, &edit)?;
            self.description
                .capture_local_units(&ViewTarget::Each, &axis, &mut edit)?;
            let payload = self.description.payload_mut();
            let spec = &mut payload.axes[usize::from(axis == AxisRef::Y)];
            if edit.units.is_some() || spec.units.is_some() {
                spec.units_mut().captured.window =
                    edit.units.as_mut().and_then(|u| u.captured.window.take());
                spec.units_mut().window = edit
                    .units
                    .as_mut()
                    .map(|u| std::mem::take(&mut u.window))
                    .unwrap_or_default();
            }
            spec.window = edit.window.take().map(crate::layout::RawWindow::from_pair);
            spec.temporal_window = edit.temporal_window.take();
            spec.window_type_error = None;
            edit.patch.window_auto = false;
            for (_, key, prior) in &mut payload.local_axis_overrides {
                if *key == axis {
                    prior.window = None;
                    if let Some(units) = &mut prior.units {
                        units.window = [None, None];
                        units.captured.window = None;
                    }
                    prior.temporal_window = None;
                    prior.patch.window_auto = false;
                }
            }
            if edit == AxisOptions::new() {
                return Ok(self);
            }
        }
        self.axis_in(ViewTarget::Each, axis, edit)
    }
}

impl PlotDescription {
    pub(crate) fn merge_parent_axis(
        &mut self,
        count: &mut usize,
        axis: AxisRef,
        mut edit: AxisOptions,
    ) -> crate::Result<()> {
        // A parent control must survive replacement of a mounted child. Keep
        // its declarations in the patch, and capture the coordinates now.
        if matches!(axis, AxisRef::X | AxisRef::Y) {
            let side = usize::from(axis == AxisRef::Y);
            let mut candidate = self.clone();
            let start = self.local_axis_overrides_spec().len() - *count;
            let mut options = AxisOptions::new();
            for (_, key, prior) in &self.local_axis_overrides_spec()[start..] {
                if key == &axis {
                    super::merge_axis_options(&mut options, prior);
                }
            }
            candidate.payload_mut().local_axis_overrides.truncate(start);
            super::merge_axis_options(&mut options, &edit);
            candidate.capture_local_units(&ViewTarget::Each, &axis, &mut options)?;
            if let Some(unit) = candidate.configuration_unit(side) {
                edit.capture_in(unit, candidate.axis_equivalency(side));
            }
        } else {
            self.capture_local_units(&ViewTarget::Each, &axis, &mut edit)?;
        }
        let overrides = &mut self.payload_mut().local_axis_overrides;
        // Only the trailing controls belong to this owner. Fold from empty:
        // a replacement supplies its own defaults.
        let start = overrides.len() - *count;
        let mut merged = None;
        for (_, _, prior) in overrides.extract_if(start.., |(_, key, _)| *key == axis) {
            super::merge_axis_options(merged.get_or_insert_default(), &prior);
        }
        let options = if let Some(mut prior) = merged {
            super::merge_axis_options(&mut prior, &edit);
            prior
        } else {
            edit
        };
        let primary = match axis {
            AxisRef::X => Some(0),
            AxisRef::Y => Some(1),
            _ => None,
        };
        overrides.push((ViewTarget::Each, axis, options));
        *count = overrides.len() - start;
        if let Some(side) = primary {
            self.capture_secondary_references(side)?;
        } else {
            self.capture_secondary_coordinates();
        }
        Ok(())
    }
}

// Keep each request in its original slot, even if it becomes empty: its
// address must still validate after a new split or a Full rebind. Combining
// separate requests could also invent a window/tick constraint on replay.
pub(super) fn retire_callbacks(edits: &mut [(ViewTarget, AxisRef, AxisOptions)]) {
    let Some(((target, axis, edit), previous)) = edits.split_last_mut() else {
        return;
    };
    // Only another Each can cover a broadcast. Explicit paths accumulate
    // across later writes to the same field, including the facet shorthand.
    let mut retire = |writes: fn(&AxisOptions) -> bool, remove: fn(&mut AxisOptions)| {
        if !writes(edit) {
            return;
        }
        let mut each = false;
        let mut covered = HashSet::new();
        let mut cover = |selector: &ViewTarget| {
            each || match selector {
                ViewTarget::Each => {
                    each = true;
                    false
                }
                ViewTarget::Facet(cell) => !covered.insert(PanelPath::root().facet(cell.clone())),
                ViewTarget::Members(paths) => {
                    let before = covered.len();
                    covered.extend(paths.iter().cloned());
                    covered.len() == before
                }
            }
        };
        cover(target);
        for (selector, key, options) in previous.iter_mut().rev() {
            if key == axis && writes(options) && cover(selector) {
                remove(options);
            }
        }
    };
    retire(
        |o| o.patch.scale || o.scale.is_nonlinear(),
        |o| {
            if o.scale.is_function() {
                o.scale = AxisScale::Linear;
                o.patch.scale = false;
            }
        },
    );
    // Exact ticks, including their reset, never replace a locator.
    retire(
        |o| o.patch.generation || !o.generation.is_automatic(),
        |o| {
            if o.generation.is_function() {
                o.generation = TickGeneration::automatic();
                o.patch.generation = false;
            }
        },
    );
    retire(
        |o| o.patch.time_generation_clear || o.time_generation.is_some(),
        |o| {
            if o.time_generation
                .as_ref()
                .is_some_and(TimeTicks::is_function)
            {
                o.time_generation = None;
            }
        },
    );
    retire(
        |o| o.patch.format_clear || o.format.is_some(),
        |o| {
            if o.format.as_ref().is_some_and(|f| !f.is_declarative()) {
                o.format = None;
            }
        },
    );
    retire(
        |o| o.patch.minor_format_clear || o.minor_ticks.format.is_some(),
        |o| {
            if o.minor_ticks
                .format
                .as_ref()
                .is_some_and(|f| !f.is_declarative())
            {
                // A formatted MinorTicks also writes geometry.
                o.patch.minor_ticks = true;
                o.minor_ticks.format = None;
            }
        },
    );
}
