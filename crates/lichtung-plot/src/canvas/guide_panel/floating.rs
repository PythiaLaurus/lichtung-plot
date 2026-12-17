//! Match editable destinations by mounted owner before scientific preparation.
//! A Canvas path owns its Shared guide; a Plot path owns its PerPlot guide.
//! Only registered occurrences can supply a slot after the source census.
use super::{
    panel_location, resolve_source_path, GuidePanel, PanelPath, PlotRegistration,
    PreparedCanvasTopology, Source,
};
use crate::builder::PlotDescription;
use crate::canvas::CanvasNodeMeta;
use crate::guides::{CanvasLegendPolicy, LegendSource};
use crate::layout::PanelStep;
use crate::{Error, Result};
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
                None => format!("legend of Plot at {source:?}"),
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
        while let Some((current, host, parent)) = stack.pop() {
            crate::operation::check()?;
            for (ordinal, placement) in current.floating_components_spec().iter().enumerate() {
                crate::operation::check()?;
                let Some(legend) = placement.legend_route() else {
                    continue;
                };
                let location = mount.map_or_else(
                    || format!("{host:?}"),
                    |(level, index)| format!("{} ({host:?})", panel_location(nodes, level, index)),
                );
                let location = format!("Plot component placement {ordinal} on {location}");
                let direct = mount.filter(|_| parent.is_none());
                let (source, anchor) = match legend.source() {
                    LegendSource::Shared => {
                        let Some((level, _)) = direct.filter(|&(level, _)| {
                            nodes[level].canvas.legend_policy == CanvasLegendPolicy::Shared
                        }) else {
                            return Err(Error::Data(
                                format!(
                                    "Legend::shared() at {location} requires a Shared host Canvas"
                                )
                                .into(),
                            ));
                        };
                        (nodes[level].prefix_path.clone(), Some(Source::Shared))
                    }
                    LegendSource::Panel(path) if path.is_root() => (
                        host.clone(),
                        direct.map(|(level, index)| Source::Plot { level, index }),
                    ),
                    LegendSource::Panel(path) => {
                        if let Some((level, _)) = direct {
                            mounted_source(nodes, level, path, names)
                                .map_err(|e| e.with_prefix(&location))?
                        } else {
                            // An inset resolves sibling slots from its parent Plot.
                            let scope = PanelPath::from_steps(
                                host.steps().split_last().map_or(&[], |(_, parent)| parent),
                            );
                            let owner = inset_path(parent.unwrap_or(plot), &scope, path.steps())
                                .map_err(|e| e.with_prefix(&location))?;
                            (owner, None)
                        }
                    }
                    LegendSource::Groups(_) => unreachable!("authored legend is not a route"),
                };
                self.claim(&source, location, nodes, anchor)?;
                let shared = direct
                    .filter(|_| anchor == Some(Source::Shared))
                    .map(|(level, _)| level);
                crate::layout::fit::reserve_growth(&mut self.pins, 1, "floating legend claims")?;
                self.pins.push(Pin {
                    anchor,
                    source,
                    shared,
                    host: host.clone(),
                    ordinal,
                });
            }
            current.visit_insets_rev(|cell, slot, _, child| {
                crate::layout::fit::reserve_growth(&mut stack, 1, "inset guide claims")?;
                let mut path = host.clone();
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
            if let Some(slot) = registered.get_mut(&entry.scope.occurrence.declaring_panel) {
                *slot = Some(entry.scope.id.slot);
            }
        }
        let mut facets = super::FacetGuides::default();
        let lookup = |path: &PanelPath| {
            registered[path]
                .ok_or_else(|| Error::Data(format!("no actual Plot at {path:?}").into()))
        };
        guides
            .try_reserve(self.pins.len())
            .map_err(|e| Error::Render(format!("floating guides: {e}").into()))?;
        for pin in &self.pins {
            crate::operation::check()?;
            let Pin {
                anchor,
                ref host,
                ref source,
                shared,
                ordinal,
            } = *pin;
            let host_id = lookup(host)?;
            let alias_host = counts[host] == 1
                && !self.locations.contains_key(host)
                && (plots[host_id].guide.descriptor.is_none()
                    || plots[host_id].policy.discrete_guide_use != GuideUse::Local);
            let partition = match anchor {
                Some(Source::Plot { level, index }) => levels[level].slots[index]
                    .as_mut()
                    .filter(|v| matches!(v, super::CanvasAnchor::Facets(_))),
                _ => None,
            };
            let no_legend = || {
                Error::Data(
                    format!(
                        "Legend::from_panel({source:?}): no effective PerPlot legend for {}",
                        self.locations[source]
                    )
                    .into(),
                )
            };
            let panel = if let Some(anchor) = partition {
                facets.take(anchor, source, plots)?.ok_or_else(no_legend)?
            } else if let Some(level) = shared {
                let slot = levels[level].shared_guide.take().ok_or_else(|| {
                    Error::Data(
                        format!(
                            "Legend::shared(): no effective Shared legend for {}",
                            self.locations[source]
                        )
                        .into(),
                    )
                })?;
                GuidePanel::routed(slot, None)
            } else {
                let index = lookup(source)?;
                let plot = &mut plots[index];
                let slot = plot
                    .local_guide_slot()?
                    .filter(|_| plot.policy.discrete_guide_use == GuideUse::Local)
                    .ok_or_else(no_legend)?;
                plot.policy.discrete_guide_use = GuideUse::SharedSuppressed;
                plot.policy.continuous_guide_use = GuideUse::SharedSuppressed;
                GuidePanel::routed(slot, Some(index))
            };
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

fn mounted_source<'src>(
    nodes: &[CanvasNodeMeta<'src>],
    level: usize,
    path: &PanelPath,
    names: &mut super::SourceIndex<'src>,
) -> Result<(PanelPath, Option<Source>)> {
    let Some(cut) = path
        .steps()
        .iter()
        .position(|step| matches!(step, PanelStep::Inset(_)))
    else {
        let (level, index, owner) = resolve_source_path(nodes, level, path, names)?;
        return Ok((owner, Some(Source::Plot { level, index })));
    };
    let (prefix, steps) = path.steps().split_at(cut);
    let (level, index, _) =
        resolve_source_path(nodes, level, &PanelPath::from_steps(prefix), names)?;
    let parent = nodes[level]
        .canvas
        .placements
        .plot(index)
        .expect("resolved Plot");
    let mut path = panel_path(nodes, level, index);
    if parent.has_facets() {
        let Some(PanelStep::Facet(key)) = prefix.last() else {
            return Err(Error::Data(
                "inset source requires an occupied parent facet".into(),
            ));
        };
        path = path.facet(key.clone());
    }
    let owner = inset_path(parent, &path, steps)?;
    Ok((owner, None))
}

fn inset_path(
    mut plot: &PlotDescription,
    owner: &PanelPath,
    steps: &[PanelStep],
) -> Result<PanelPath> {
    for step in steps {
        crate::operation::check()?;
        let PanelStep::Inset(index) = step else {
            return Err(Error::Data(format!("no actual inset at {steps:?}").into()));
        };
        let cell = match owner.steps().last() {
            Some(PanelStep::Facet(cell)) if plot.has_facets() => Some(cell),
            _ => None,
        };
        plot = plot
            .insets_spec()
            .get(*index)
            .and_then(|inset| inset.child_at(cell))
            .ok_or_else(|| Error::Data(format!("no actual inset at {steps:?}").into()))?;
    }
    Ok(owner.prefixed(&PanelPath::from_steps(steps)))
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
