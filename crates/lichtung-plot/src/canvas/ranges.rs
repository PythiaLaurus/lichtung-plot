//! Current-level scientific domains. The panel owns its scale-aware seed;
//! the parent selects the window before any dependent tick or mark layout.

use super::{Canvas, CanvasAnchor, PlotOccurrenceId, ReconciledCanvasRanges, SharedTickGroupSpec};
use crate::coordinates::AxisRef;
use crate::layout::{fit, Axis, RangeProvenance};
use crate::orchestrator::registration::{
    DisplayExtent, PlotRegistrationBuild, PlotRegistryBuilder,
};
use crate::orchestrator::shared_ticks::SharedTickPolicy;
use crate::scales::RangeShare;
use crate::{Error, Result};

impl Canvas {
    pub(super) fn reconcile_ranges(
        &self,
        registry: &mut PlotRegistryBuilder<'_>,
        slots: &[Option<CanvasAnchor>],
    ) -> Result<ReconciledCanvasRanges> {
        let mut resolved = ReconciledCanvasRanges::default();
        let declarations = &self.range_groups;
        for (ordinal, (indices, &share)) in declarations
            .x_groups
            .iter()
            .zip(&declarations.x_shares)
            .enumerate()
        {
            let members = self.range_members(slots, indices)?;
            if members.is_empty() {
                continue;
            }
            reconcile_primary(
                &mut registry.panels,
                &members,
                0,
                share,
                ordinal,
                &mut resolved.x_tick_groups,
            )?;
            fit::reserve_growth(&mut resolved.x_range_groups, 1, "Canvas x range groups")?;
            resolved.x_range_groups.push(members);
        }
        // An independent secondary with no data can fall back to its primary
        // extent. Resolve both primaries first, irrespective of declaration order.
        for (ordinal, (axis, share, indices)) in declarations.extra_groups.iter().enumerate() {
            if *axis != AxisRef::Y {
                continue;
            }
            let members = self.range_members(slots, indices)?;
            if members.is_empty() {
                continue;
            }
            reconcile_primary(
                &mut registry.panels,
                &members,
                1,
                *share,
                ordinal,
                &mut resolved.y_tick_groups,
            )?;
            fit::reserve_growth(&mut resolved.y_range_groups, 1, "Canvas y range groups")?;
            resolved.y_range_groups.push(members);
        }
        for (ordinal, (axis, share, indices)) in declarations.extra_groups.iter().enumerate() {
            if matches!(axis, AxisRef::Secondary { .. }) {
                fit::reserve_growth(
                    &mut resolved.secondary_tick_groups,
                    1,
                    "Canvas secondary tick groups",
                )?;
                self.reconcile_secondary_range_group(
                    registry,
                    slots,
                    ordinal,
                    axis,
                    *share,
                    indices,
                    &mut resolved.secondary_ranges,
                    &mut resolved.secondary_tick_groups,
                )?;
            }
        }
        Ok(resolved)
    }

    fn range_members(
        &self,
        slots: &[Option<CanvasAnchor>],
        indices: &[usize],
    ) -> Result<Vec<PlotOccurrenceId>> {
        let mut members = Vec::new();
        fit::reserve(&mut members, indices.len(), "Canvas range group members")?;
        for &index in indices {
            crate::operation::check()?;
            if let Some((row, column)) = self.placements.grid_coord(index) {
                self.placements.anchor_index(row, column)?;
            }
            if self.placements.vacant(index) {
                continue;
            }
            let Some(CanvasAnchor::Plot(id)) = &slots[index] else {
                return Err(Error::Data(
                    format!(
                        "canvas range group requires a configured Plot at {}",
                        self.placements.owner_label(index)
                    )
                    .into(),
                ));
            };
            members.push(id.clone());
        }
        Ok(members)
    }
}

#[derive(Default)]
struct NumericWindow {
    explicit: Option<(f64, f64)>,
    automatic: Option<(f64, f64)>,
}

impl NumericWindow {
    fn include(&mut self, range: (f64, f64)) {
        self.automatic = Some(
            self.automatic
                .map_or(range, |prev| (prev.0.min(range.0), prev.1.max(range.1))),
        );
    }

    fn configure(&mut self, window: (f64, f64), axis: &str) -> Result<()> {
        if let Some(previous) = self.explicit {
            if previous != window {
                return Err(Error::Data(format!("canvas {axis}-range group has conflicting explicit windows {previous:?} and {window:?}").into()));
            }
        }
        self.explicit = Some(window);
        Ok(())
    }
}

fn reconcile_primary(
    panels: &mut [PlotRegistrationBuild<'_>],
    members: &[PlotOccurrenceId],
    side: usize,
    share: RangeShare,
    ordinal: usize,
    ticks: &mut Vec<SharedTickGroupSpec>,
) -> Result<()> {
    let label = ["x", "y"][side];
    let name = ["x-axis", "y-axis"][side];
    let first = panels[members[0].slot]
        .axes
        .as_ref()
        .expect("prepared axes");
    let reference = &first.sources()[side];
    let temporal = reference.temporal.is_some();
    let exponent = side == 0 && first.logarithmic();
    let mut configured = false;
    let mut mixed_space = false;
    let mut window = NumericWindow::default();
    let mut specs = Vec::new();
    if share == RangeShare::Ticks {
        fit::reserve(&mut specs, members.len(), "Canvas primary tick specs")?;
    }
    for id in members {
        crate::operation::check()?;
        let panel = &panels[id.slot];
        if panel.source.kind() == crate::spec::PlotKind::Drawing
            && !panel
                .source
                .drawing_axes_spec()
                .contains(&[AxisRef::X, AxisRef::Y][side])
        {
            return Err(Error::Data(
                format!("canvas {label}-range group requires a declared {name}").into(),
            ));
        }
        let axes = panel.axes.as_ref().expect("prepared axes");
        let spec = axes
            .axis(panel.source, side)
            .authored()
            .expect("primary axis");
        if share == RangeShare::Ticks {
            specs.push(spec);
        }
        match (reference.categories.as_ref(), axes.categories(side)) {
            (Some(a), Some(b)) => {
                if a.keys != b.keys {
                    return Err(Error::Data(format!("canvas {label}-range group requires identical original categorical keys and order").into()));
                }
                if share == RangeShare::Ticks && a.ticks != b.ticks {
                    return Err(Error::Data(format!("canvas {label}-range group with mode='ticks' requires matching categorical ticks").into()));
                }
                continue;
            }
            (None, None) => {}
            _ => {
                return Err(Error::Data(
                    format!(
                        "canvas {label}-range group cannot mix categorical and continuous axes"
                    )
                    .into(),
                ))
            }
        }
        if temporal {
            // Exact bounds, origins and divisors were pooled before converting observations.
            configured |= spec.temporal_window.is_some();
            continue;
        }
        if let Some(raw) = spec.window {
            window.configure(raw.pair(), label)?;
            configured = true;
        }
        mixed_space |= exponent != (side == 0 && axes.logarithmic());
        window.include(axes.ranges()[side]);
    }
    // Forest automatic seeds are mathematical exponents; never invent raw
    // endpoints by inverting rounded logs. An authored raw Domain is lossless.
    if mixed_space && (share == RangeShare::Ticks || window.explicit.is_none()) {
        return Err(Error::Data("sharing Forest exponents with raw numeric axes requires an explicit domain and mode='domain'".into()));
    }
    if !specs.is_empty() {
        let context = format!("canvas {label}-range group with mode='ticks'");
        let policy = primary_policy(panels, members, side, &specs, &context)?;
        fit::reserve_growth(ticks, 1, "Canvas primary tick groups")?;
        ticks.push(SharedTickGroupSpec {
            axis: [AxisRef::X, AxisRef::Y][side].clone(),
            members: super::copy_occurrence_members(members, "Canvas tick group members")?,
            ordinal,
            policy,
        });
    }
    install_primary(panels, members, side, &window, configured, name)
}

fn install_primary(
    panels: &mut [PlotRegistrationBuild<'_>],
    members: &[PlotOccurrenceId],
    side: usize,
    window: &NumericWindow,
    configured: bool,
    name: &str,
) -> Result<()> {
    for id in members {
        crate::operation::check()?;
        let panel = &mut panels[id.slot];
        let axes = panel.axes.as_mut().expect("prepared axes");
        if let Some(mut range) = window.explicit.or(window.automatic) {
            let base = axes.axis(panel.source, side);
            if side == 0 && axes.logarithmic() {
                if window.explicit.is_some() {
                    range = (
                        crate::numeric::log10(range.0)?,
                        crate::numeric::log10(range.1)?,
                    );
                    if range.0 >= range.1 {
                        return Err(Error::Data(
                            "Forest shared limits must remain distinguishable after transformation"
                                .into(),
                        ));
                    }
                }
            } else {
                base.authored()
                    .expect("primary axis")
                    .scale
                    .validate_range(range, name)?;
            }
            if let Some(exact) = base.exact_ticks() {
                Axis::validate_exact_ticks(&exact, range, name)?;
            }
            axes.sources_mut()[side].base_seed = Some(DisplayExtent {
                lower: range.0,
                upper: range.1,
            });
        }
        axes.sources_mut()[side].base_provenance = if configured {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Shared
        };
    }
    Ok(())
}

fn primary_policy(
    panels: &[PlotRegistrationBuild<'_>],
    members: &[PlotOccurrenceId],
    side: usize,
    specs: &[&crate::layout::AuthoredAxisSpec],
    context: &str,
) -> Result<SharedTickPolicy> {
    let policy = SharedTickPolicy::resolve_primary(context, specs)?;
    let zone = |id: &PlotOccurrenceId| {
        panels[id.slot]
            .axes
            .as_ref()
            .expect("prepared axes")
            .sources()[side]
            .temporal
            .as_ref()
            .and_then(|axis| axis.effective_zone(policy.time_generation.as_ref()))
    };
    let first_zone = zone(&members[0]);
    for (spec, id) in specs.iter().zip(members).skip(1) {
        crate::scales::resolve::validate_primary_ticks_compatible(
            ["x", "y"][side],
            specs[0],
            spec,
            first_zone.as_ref(),
            zone(id).as_ref(),
        )?;
    }
    Ok(policy)
}
