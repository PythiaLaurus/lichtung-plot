//! Match editable destinations by mounted owner before scientific preparation.
//! A Canvas path owns its Shared guide; a Plot path owns its PerPlot guide.
//! Only registered occurrences can supply a slot after the source census.
use super::{
    inset_path, panel_location, GuidePanel, PanelPath, PlotRegistration, PreparedCanvasTopology,
    Source,
};
use crate::builder::PlotDescription;
use crate::canvas::CanvasNodeMeta;
use crate::guides::{CanvasLegendPolicy, LegendSource};
use crate::layout::{PanelSelection, PanelStep};
use crate::orchestrator::root::{CanvasAnchor, PreparedComposition};
use crate::{Error, Result};
use std::borrow::Cow;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Claims {
    locations: HashMap<PanelPath, String>,
    pins: Vec<Pin>,
}

struct Pin {
    anchor: Option<Source>,
    source: PanelPath,
    shared: Option<usize>,
    host: PanelPath,
    ordinal: usize,
}

pub(crate) type FloatingGuides = HashMap<(usize, usize), FloatingGuide>;

pub(crate) struct FloatingGuide {
    pub(crate) panel: GuidePanel,
    pub(crate) source: PanelPath,
    pub(crate) shared: Option<usize>,
    pub(crate) owner: PanelPath,
    pub(super) alias_host: bool,
}

// A row partition shares a declaring path, but each producer has its own
// floating placements. Independent series still use their declaring anchor.
pub(super) fn registered_path<'a>(plot: &'a PlotRegistration<'_>) -> Cow<'a, PanelPath> {
    if plot.source.has_facets() {
        Cow::Owned(plot.scope.panel_path())
    } else {
        Cow::Borrowed(&plot.scope.occurrence.declaring_panel)
    }
}

pub(super) fn guide_path<'a>(plot: &'a PlotRegistration<'_>) -> Cow<'a, PanelPath> {
    if plot.scope.inset_partition.is_some() && !super::individual_guides(plot.source) {
        Cow::Borrowed(&plot.scope.occurrence.declaring_panel)
    } else {
        registered_path(plot)
    }
}

struct Origin<'a> {
    plot: &'a PlotDescription,
    base: PanelPath,
    parent: Option<&'a PlotDescription>,
    mount: Option<(usize, usize)>,
}

impl<'src> Origin<'src> {
    fn resolve(
        &self,
        legend: &crate::guides::Legend,
        host: &PanelPath,
        nodes: &[CanvasNodeMeta<'src>],
        names: &mut super::SourceIndex<'src>,
    ) -> Result<(PanelPath, Option<Source>)> {
        let direct = self.mount.filter(|_| self.parent.is_none());
        let anchor = direct.map(|(level, index)| Source::Plot { level, index });
        let path = match legend.source() {
            LegendSource::Shared => {
                let Some((level, _)) = direct.filter(|&(level, _)| {
                    nodes[level].canvas.legend_policy == CanvasLegendPolicy::Shared
                }) else {
                    return Err(Error::Data(
                        "Legend::shared() requires a Shared host Canvas".into(),
                    ));
                };
                return Ok((nodes[level].prefix_path.clone(), Some(Source::Shared)));
            }
            LegendSource::Panel(path) => path,
            LegendSource::Groups(_) => unreachable!("authored legend is not a route"),
        };
        let (owner, source, policy) = if path.is_root() {
            let owner = if super::individual_guides(self.plot) {
                host
            } else {
                &self.base
            };
            (owner.clone(), anchor, self.plot.legend_policy_spec())
        } else if let (Some(spec), [PanelStep::Facet(cell), rest @ ..]) =
            (self.plot.facet_spec(), path.steps())
        {
            names.check_facet(spec, cell, path)?;
            let panel = self.base.clone().facet(cell.clone());
            if rest.is_empty() {
                let owner = if super::individual_guides(self.plot) {
                    panel
                } else {
                    self.base.clone()
                };
                (owner, anchor, self.plot.legend_policy_spec())
            } else {
                let (owner, policy) = inset_path(self.plot, &panel, rest)?;
                (owner, None, policy)
            }
        } else if let Some((level, _)) = direct {
            let (owner, source, policy) = super::mounted_source(nodes, level, path, names)?;
            (owner, Some(source), policy)
        } else {
            // An inset resolves sibling slots from its parent Plot.
            let scope = PanelPath::from_steps(
                self.base
                    .steps()
                    .split_last()
                    .map_or(&[], |(_, parent)| parent),
            );
            let (owner, policy) =
                inset_path(self.parent.unwrap_or(self.plot), &scope, path.steps())?;
            (owner, None, policy)
        };
        if policy == crate::guides::LegendPolicy::Hidden
            || matches!(source, Some(Source::Plot { level, .. }) if nodes[level].canvas.legend_policy != CanvasLegendPolicy::PerPlot)
        {
            return Err(Error::Data(
                format!("Legend::from_panel({owner:?}): no effective PerPlot legend").into(),
            ));
        }
        Ok((owner, source))
    }
}

impl Pin {
    // Native cells, direct Plots and insets already have a registered slot.
    // Only a merged guide lives on a partition instead of a producer.
    fn take(
        &self,
        slot: Option<usize>,
        plots: &mut [PlotRegistration<'_>],
        levels: &mut [PreparedCanvasTopology],
        standalone: Option<&mut PreparedComposition>,
        location: &str,
        insets: &mut crate::orchestrator::insets::PreparedInsets,
    ) -> Result<GuidePanel> {
        if let Some(level) = self.shared {
            let slot = levels[level].shared_guide.take().ok_or_else(|| {
                Error::Data(
                    format!("Legend::shared(): no effective Shared legend for {location}").into(),
                )
            })?;
            return Ok(GuidePanel::routed(slot, None));
        }
        let panel = if let Some(id) = slot {
            super::take_registered_guide(plots, id, insets)?
        } else {
            let composition = match self.anchor {
                Some(Source::Plot { level, index }) => match levels[level].slots[index].as_mut() {
                    Some(CanvasAnchor::Facets(grid)) => Some(grid.as_mut()),
                    _ => None,
                },
                None => standalone,
                _ => None,
            };
            match composition {
                Some(PreparedComposition::Facets(grid)) if grid.owner == self.source => {
                    super::take_parent_guide(grid)
                }
                _ => {
                    return Err(Error::Data(
                        format!("no actual Plot at {:?}", self.source).into(),
                    ))
                }
            }
        };
        panel.ok_or_else(|| {
            Error::Data(
                format!(
                    "Legend::from_panel({:?}): no effective PerPlot legend for {location}",
                    self.source
                )
                .into(),
            )
        })
    }
}

impl Claims {
    pub(super) fn claim(
        &mut self,
        source: &PanelPath,
        location: String,
        nodes: &[CanvasNodeMeta<'_>],
        anchor: Option<Source>,
    ) -> Result<()> {
        if let Some(first) = self.locations.get(source) {
            let description = match anchor {
                Some(Source::Shared) => format!("Canvas shared legend at {source:?}"),
                Some(Source::Plot { level, index }) => {
                    format!("legend of Plot {}", panel_location(nodes, level, index))
                }
                Some(Source::Inset { .. }) | None => format!("legend of Plot at {source:?}"),
            };
            return Err(Error::Data(
                format!("{description} claimed by both {first} and {location}").into(),
            ));
        }
        self.locations
            .try_reserve(1)
            .map_err(|e| Error::Render(format!("guide claims: {e}").into()))?;
        self.locations.insert(source.clone(), location);
        Ok(())
    }

    pub(crate) fn standalone(plot: &PlotDescription) -> Result<Self> {
        let mut claims = Self::default();
        claims.collect(plot, None, &[], &mut super::SourceIndex::default())?;
        Ok(claims)
    }

    pub(super) fn collect<'src>(
        &mut self,
        plot: &'src PlotDescription,
        mount: Option<(usize, usize)>,
        nodes: &[CanvasNodeMeta<'src>],
        names: &mut super::SourceIndex<'src>,
    ) -> Result<()> {
        if plot.insets_spec().is_empty() && plot.floating_components_spec().is_empty() {
            return Ok(());
        }
        let root = mount.map_or_else(PanelPath::root, |(level, index)| {
            panel_path(nodes, level, index)
        });
        let mut stack = vec![(plot, root, None)];
        while let Some((current, base, parent)) = stack.pop() {
            crate::operation::check()?;
            let origin = Origin {
                plot: current,
                base,
                parent,
                mount,
            };
            let mut occupied = None;
            for (ordinal, float) in current.floating_components_spec().iter().enumerate() {
                crate::operation::check()?;
                let Some(legend) = float.placement.legend_route() else {
                    continue;
                };
                let mut pin = |host: PanelPath| -> Result<()> {
                    let location = mount.map_or_else(
                        || format!("{host:?}"),
                        |(level, index)| {
                            format!("{} ({host:?})", panel_location(nodes, level, index))
                        },
                    );
                    let location = format!("Plot component placement {ordinal} on {location}");
                    let (source, anchor) = origin
                        .resolve(legend, &host, nodes, names)
                        .map_err(|e| e.with_prefix(&location))?;
                    self.claim(&source, location, nodes, anchor)?;
                    let shared = mount
                        .filter(|_| anchor == Some(Source::Shared))
                        .map(|(level, _)| level);
                    crate::layout::fit::reserve_growth(
                        &mut self.pins,
                        1,
                        "floating legend claims",
                    )?;
                    self.pins.push(Pin {
                        anchor,
                        source,
                        shared,
                        host,
                        ordinal,
                    });
                    Ok(())
                };
                if current.has_facets() {
                    // Expand the occupied paths once per mount, in display order.
                    // Repeated Members paths identify one physical destination.
                    if occupied.is_none() {
                        occupied = Some(current.select_panels(&PanelSelection::new())?);
                    }
                    for path in occupied.as_ref().expect("occupied paths") {
                        crate::operation::check()?;
                        let [PanelStep::Facet(cell)] = path.steps() else {
                            unreachable!("local facet")
                        };
                        if float
                            .target
                            .as_ref()
                            .is_none_or(|t| t.matches_plot_panel(Some(cell)))
                        {
                            pin(origin.base.prefixed(path))?;
                        }
                    }
                } else {
                    pin(origin.base.clone())?;
                }
            }
            current.visit_insets_rev(|cell, slot, _, child| {
                crate::layout::fit::reserve_growth(&mut stack, 1, "inset guide claims")?;
                let mut path = origin.base.clone();
                if let Some(key) = cell {
                    path = path.facet(key.clone());
                }
                stack.push((child, path.inset(slot), Some(current)));
                Ok(())
            })?;
        }
        Ok(())
    }

    pub(crate) fn install(
        self,
        plots: &mut [PlotRegistration<'_>],
        levels: &mut [PreparedCanvasTopology],
        mut standalone: Option<&mut PreparedComposition>,
        insets: &mut crate::orchestrator::insets::PreparedInsets,
    ) -> Result<FloatingGuides> {
        use crate::decorations::legend::discrete::scoped::GuideUse;
        let mut guides = HashMap::new();
        if self.pins.is_empty() {
            return Ok(guides);
        }
        // Index only requested occurrences; do not copy all mounted paths
        // merely because one Plot moved a guide.
        let mut registered = HashMap::new();
        let mut counts = HashMap::new();
        counts
            .try_reserve(self.pins.len())
            .map_err(|e| Error::Render(format!("floating hosts: {e}").into()))?;
        for pin in &self.pins {
            crate::operation::check()?;
            registered
                .try_reserve(2)
                .map_err(|e| Error::Render(format!("guide mount index: {e}").into()))?;
            registered.insert(&pin.host, None);
            if pin.shared.is_none() {
                registered.insert(&pin.source, None);
            }
            *counts.entry(&pin.host).or_insert(0usize) += 1;
        }
        for entry in plots.iter() {
            crate::operation::check()?;
            if entry.scope.inset_partition.is_some() && !super::individual_guides(entry.source) {
                if let Some(slot) = registered.get_mut(&entry.scope.occurrence.declaring_panel) {
                    *slot = Some(entry.scope.id.slot);
                }
            }
            if let Some(slot) = registered.get_mut(registered_path(entry).as_ref()) {
                *slot = Some(entry.scope.id.slot);
            }
        }
        guides
            .try_reserve(self.pins.len())
            .map_err(|e| Error::Render(format!("floating guides: {e}").into()))?;
        for pin in &self.pins {
            crate::operation::check()?;
            let Pin {
                ref host,
                ref source,
                shared,
                ordinal,
                ..
            } = *pin;
            let host_id = registered[host]
                .ok_or_else(|| Error::Data(format!("no actual Plot at {host:?}").into()))?;
            let host_plot = &plots[host_id];
            let alias_host = counts[host] == 1
                && !self.locations.contains_key(host)
                && !self
                    .locations
                    .contains_key(&host_plot.scope.occurrence.declaring_panel)
                && (host_plot.guide.descriptor.is_none()
                    || host_plot.policy.discrete_guide_use != GuideUse::Local);
            let panel = pin.take(
                registered.get(source).copied().flatten(),
                plots,
                levels,
                standalone.as_deref_mut(),
                &self.locations[source],
                insets,
            )?;
            guides.insert(
                (host_id, ordinal),
                FloatingGuide {
                    panel,
                    source: source.clone(),
                    shared,
                    alias_host,
                    owner: host.clone().floating_component(ordinal),
                },
            );
        }
        Ok(guides)
    }
}

pub(super) fn panel_path(nodes: &[CanvasNodeMeta<'_>], level: usize, index: usize) -> PanelPath {
    let node = &nodes[level];
    node.canvas
        .placements
        .owner_path_prefixed(&node.prefix_path, index)
}

impl FloatingGuide {
    pub(crate) fn visit_sources(
        &self,
        root: &super::Root<'_>,
        visit: impl FnMut(PanelPath) -> Result<()>,
    ) -> Result<()> {
        self.panel.visit_sources(root, &self.source, visit)
    }
}
