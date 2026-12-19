//! Style preserves component order and the receiving mount. Compare each
//! retained rail with that same occurrence in the committed candidate.
use super::{CallbackRoots, ComponentRoots, PlotComponents, PlotScopeRoots};
use lichtung_plot::{guides::LegendSource, layout::PlotComponentRef};

fn ruler<'a>(view: &'a PlotComponentRef<'_>) -> Option<&'a lichtung_plot::coordinates::Axis> {
    view.get_axis().or_else(|| {
        view.get_ticks()
            .map(lichtung_plot::coordinates::Ticks::get_axis)
    })
}

impl PlotScopeRoots {
    pub(in crate::owner) fn has_rail_callbacks(&self) -> bool {
        self.components.iter().any(|slot| match slot {
            ComponentRoots::Axis(pins) | ComponentRoots::Ticks(pins) => {
                !pins.format.is_empty() || !pins.minor.is_empty()
            }
            ComponentRoots::Legend(groups) => groups.iter().any(|pins| !pins.is_empty()),
            ComponentRoots::LegendGroup(pins) => !pins.is_empty(),
            _ => false,
        })
    }

    pub(in crate::owner) fn retire_rails(
        &mut self,
        old: PlotComponents<'_>,
        new: PlotComponents<'_>,
        retired: &mut Vec<CallbackRoots>,
    ) {
        let mut take = |pins: &mut CallbackRoots| {
            if !pins.is_empty() {
                retired.push(std::mem::take(pins));
            }
        };
        for ((slot, old), new) in self.components.iter_mut().zip(old).zip(new) {
            match slot {
                ComponentRoots::Axis(pins) | ComponentRoots::Ticks(pins) => {
                    let (Some(old), Some(new)) = (ruler(&old), ruler(&new)) else {
                        continue;
                    };
                    let (old, new) = (old.get_options(), new.get_options());
                    // An omitted formatter preserves its native identity.
                    // Scales and locators always stay with the receiving axis.
                    if old.format != new.format {
                        take(&mut pins.format);
                    }
                    if old.minor_ticks.get_format() != new.minor_ticks.get_format() {
                        take(&mut pins.minor);
                    }
                }
                // A portable group replaces the complete colorbar scale and
                // numeric format. Callback symbol parts cannot match a style.
                ComponentRoots::LegendGroup(pins)
                    if old.get_legend_group() != new.get_legend_group() =>
                {
                    take(pins);
                }
                ComponentRoots::Legend(groups) => {
                    let (Some(old), Some(new)) = (old.get_legend(), new.get_legend()) else {
                        continue;
                    };
                    if let (LegendSource::Groups(old), LegendSource::Groups(new)) =
                        (old.source(), new.source())
                    {
                        for ((pins, a), b) in groups.iter_mut().zip(old).zip(new) {
                            if a != b {
                                take(pins);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
