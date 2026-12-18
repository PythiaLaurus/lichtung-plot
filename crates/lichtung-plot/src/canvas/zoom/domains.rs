//! A zoom axis is a read-only consumer of one domain, not a contributor.
//! Resolve the directed graph by mounted occurrence before training.
use crate::canvas::{
    collect_canvas_nodes,
    ranges::{declare_group, RangeGroup},
    reserve_canvas_range_map,
    scale::resolve_range_path,
    Canvas, CanvasAnchor, CanvasNodeMeta, PreparedCanvasTopology,
};
use crate::coordinates::AxisRef;
use crate::layout::{fit, PanelPath};
use crate::orchestrator::registration::{CanvasAxisMember, PlotRegistrationBuild, SharedUnit};
use crate::scales::RangeShare;
use crate::{Error, Result};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Endpoint {
    level: usize,
    index: usize,
    side: usize,
}

impl Endpoint {
    fn axis(self) -> AxisRef {
        if self.side == 0 {
            AxisRef::X
        } else {
            AxisRef::Y
        }
    }
}

impl Canvas {
    pub(in crate::canvas) fn validate_zoom_dependencies(&self) -> Result<()> {
        if self.zoom_regions.is_empty() {
            return Ok(());
        }
        dependencies(&collect_canvas_nodes(self)?)?;
        Ok(())
    }
}

fn dependencies(nodes: &[CanvasNodeMeta<'_>]) -> Result<Vec<(Endpoint, Endpoint)>> {
    let mut parents = HashMap::new();
    let mut readers = Vec::new();
    for (level, node) in nodes.iter().enumerate() {
        for region in node.canvas.zoom_regions.iter() {
            crate::operation::check()?;
            let resolve = |path: &PanelPath| {
                let (level, index, tail) = resolve_range_path(nodes, level, path)?;
                let source = nodes[level]
                    .canvas
                    .placements
                    .plot(index)
                    .filter(|_| tail.is_empty())
                    .ok_or_else(|| {
                        Error::Data(format!("zoom requires a plot at {path:?}").into())
                    })?;
                super::require_pair(source)?;
                Ok::<_, Error>(Endpoint {
                    level,
                    index,
                    side: 0,
                })
            };
            let source = resolve(&region.context)?;
            let detail = resolve(&region.zoom)?;
            let context = nodes[source.level]
                .canvas
                .placements
                .plot(source.index)
                .expect("resolved context");
            if region.show_region || region.connectors {
                context
                    .validate_inset_window_options(region.source_window.as_ref())
                    .map_err(|e| e.with_prefix(&format!("zoom {:?}", region.context)))?;
            }
            for axis in &region.inherit_axes {
                let side = usize::from(*axis == AxisRef::Y);
                let reader = Endpoint { side, ..detail };
                let canvas = nodes[reader.level].canvas;
                if canvas.range_group_member_exists(axis, reader.index)
                    || canvas.tree_claims_direct(axis, reader.index)
                {
                    return Err(conflict(reader));
                }
                reserve_canvas_range_map(&mut parents, 1, "zoom axis dependencies")?;
                if parents
                    .insert(reader, Endpoint { side, ..source })
                    .is_some()
                {
                    return Err(Error::Data(
                        format!(
                            "zoom {axis:?} axis has multiple contexts at {:?}",
                            region.zoom
                        )
                        .into(),
                    ));
                }
                fit::reserve_growth(&mut readers, 1, "zoom axis readers")?;
                readers.push((reader, reader));
            }
        }
    }
    // Compress paths in declaration order. A walk longer than the number
    // of directed edges contains a cycle, including aliases by name.
    let mut path = Vec::new();
    for (reader, donor) in &mut readers {
        while let Some(parent) = parents.get(donor) {
            crate::operation::check()?;
            if path.len() >= parents.len() {
                return Err(Error::Data(
                    format!("cycle in zoom {:?} axis inheritance", reader.axis()).into(),
                ));
            }
            fit::reserve_growth(&mut path, 1, "zoom dependency chain")?;
            path.push(*donor);
            *donor = *parent;
        }
        for item in path.drain(..) {
            parents.insert(item, *donor);
        }
    }
    Ok(readers)
}

fn conflict(reader: Endpoint) -> Error {
    Error::Data(
        format!(
            "inherited zoom {:?} axis cannot also participate in a range group",
            reader.axis()
        )
        .into(),
    )
}

pub(in crate::canvas) fn declare<'src>(
    panels: &mut [PlotRegistrationBuild<'src>],
    nodes: &[CanvasNodeMeta<'_>],
    topologies: &[PreparedCanvasTopology],
    groups: &mut Vec<RangeGroup<'src>>,
) -> Result<()> {
    let id = |endpoint: Endpoint| {
        let Some(CanvasAnchor::Plot(id)) = &topologies[endpoint.level].slots[endpoint.index] else {
            return Err(Error::Data(
                "zoom requires two scientific plot areas".into(),
            ));
        };
        Ok(id.clone())
    };
    let dependencies = dependencies(nodes)?;
    for (level, node) in nodes.iter().enumerate() {
        for region in node.canvas.zoom_regions.iter() {
            if region.source_window.is_some() || !(region.show_region || region.connectors) {
                continue;
            }
            let owner = |path: &PanelPath| {
                let (level, index, _) = resolve_range_path(nodes, level, path)?;
                id(Endpoint {
                    level,
                    index,
                    side: 0,
                })
            };
            let context = owner(&region.context)?;
            let zoom = owner(&region.zoom)?;
            for (side, axis) in [AxisRef::X, AxisRef::Y].iter().enumerate() {
                if region.inherit_axes.contains(axis) {
                    continue;
                }
                let mut units = SharedUnit::default();
                units.include_primary(&panels[context.slot], side)?;
                units.include_primary(&panels[zoom.slot], side)?;
            }
        }
    }
    for (reader, donor) in dependencies {
        let child = id(reader)?;
        let parent = id(donor)?;
        let side = reader.side;
        if panels[child.slot].canvas_axes[side].is_some() {
            return Err(conflict(reader));
        }
        if panels[parent.slot].canvas_axes[side].is_none() {
            declare_group(
                panels,
                groups,
                donor.level,
                donor.axis(),
                RangeShare::Domain,
                vec![parent.clone()],
            )?;
        }
        let member = panels[parent.slot].canvas_axes[side]
            .as_ref()
            .expect("declared donor");
        let group = &mut groups[member.ordinal];
        let detail = &panels[child.slot];
        let (mut local, _, visible, _) = detail.source.effective_primary_axis_spec(
            side,
            detail.scope.numeric_owner.original_facet.as_ref(),
            &detail.scope.local_panel_path(),
        );
        local.window = member.window;
        local.temporal_window = None;
        panels[child.slot].canvas_axes[side] = Some(CanvasAxisMember {
            level: member.level,
            ordinal: member.ordinal,
            window: member.window,
            local: Some(Box::new((local, visible))),
            ticks: None,
        });
        fit::reserve_growth(&mut group.readers, 1, "zoom range readers")?;
        group.readers.push(child);
    }
    // Check the whole domain: a unitless intermediate panel must not
    // bridge incompatible units on two other members.
    for group in groups.iter().filter(|group| !group.readers.is_empty()) {
        let mut units = SharedUnit::default();
        let side = usize::from(group.axis == AxisRef::Y);
        for id in group.members.iter().chain(&group.readers) {
            crate::operation::check()?;
            units.include_primary(&panels[id.slot], side)?;
        }
    }
    Ok(())
}
