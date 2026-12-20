//! Address a mounted plot through the same placement and slot identities
//! used by scale groups. Convert only the occurrence edited by the caller.
use super::{
    node_bases, tree_endpoint, Canvas, LightScaleTopology, PanelPath, ScaleRef, ScaleTopology,
};
use crate::builder::{PlotDescription, ScalePlan};
use crate::units::{Equivalency, IntoUnit, IntoUnitTarget, Unit, UnitTarget};
use crate::{Error, Result};
use std::sync::Arc;

impl Canvas {
    fn scale_mount(&self, key: &ScaleRef) -> Result<(Vec<usize>, ScaleRef)> {
        let mut path = Vec::new();
        let mut current = self;
        for (pos, step) in key.panel().steps().iter().enumerate() {
            crate::operation::check()?;
            let index = current.placements.resolve_step(step)?;
            path.push(index);
            if let Some(child) = current.placements.canvas(index) {
                current = child;
            } else if let Some(plot) = current.placements.plot(index) {
                let local = key.relocated(
                    PanelPath::from_steps(&key.panel().steps()[pos + 1..]),
                    key.slot(),
                );
                return Ok((path, plot.scale_input(&local)?.0));
            } else {
                break;
            }
        }
        Err(Error::Data(
            format!("scale address {key:?} requires a mounted plot").into(),
        ))
    }

    fn scale_plot(&self, path: &[usize]) -> &PlotDescription {
        let (&index, parents) = path.split_last().expect("plot mount");
        let mut current = self;
        for &p in parents {
            current = current.placements.canvas(p).expect("mounted canvas");
        }
        current.placements.plot(index).expect("mounted plot")
    }

    fn scale_plot_mut(&mut self, path: &[usize]) -> &mut PlotDescription {
        let (&index, parents) = path.split_last().expect("plot mount");
        let mut current = self;
        for &p in parents {
            current = Arc::make_mut(&mut current.placements)
                .canvas_mut(p)
                .expect("mounted canvas");
        }
        let placements = Arc::make_mut(&mut current.placements);
        if placements.content_origin(index).is_some() {
            placements.set_content_origin(index, None);
        }
        placements.plot_mut(index).expect("mounted plot")
    }

    fn independent_mount(&self, key: &ScaleRef) -> Result<(Vec<usize>, ScaleRef)> {
        let (path, key) = self.scale_mount(key)?;
        let plot = self.scale_plot(&path);
        let key = plot.independent_scale(&key)?;
        let mut level = self;
        for (i, &index) in path.iter().enumerate() {
            for member in level
                .scale_groups
                .iter()
                .filter(|g| g.share == crate::scales::ScaleShare::Full)
                .flat_map(|g| &g.members)
            {
                let addressed = if let Some(i) = key.component_index() {
                    if member.component_index().is_none() {
                        member.clone().component(i)
                    } else {
                        member.clone()
                    }
                } else {
                    member.clone()
                };
                let Ok((other, local)) = level.scale_mount(&addressed) else {
                    continue;
                };
                if other == path[i..] && plot.shares_scale(&key, &local) {
                    return Err(Error::Data(
                        format!("mounted {key:?} belongs to a full scale_group").into(),
                    ));
                }
            }
            let Some(child) = level.placements.canvas(index) else {
                break;
            };
            level = child;
        }
        Ok((path, key))
    }

    /// Choose a numeric scale's display representation on one mounted layer.
    pub fn scale_target_unit(
        mut self,
        scale: impl Into<ScaleRef>,
        target: impl IntoUnitTarget,
    ) -> Result<Self> {
        let (path, key) = self.independent_mount(&scale.into())?;
        self.scale_plot_mut(&path)
            .edit_scale_target(&key, Some(target.into_unit_target()?))?;
        Ok(self)
    }

    /// Apply an explicit physical relation at one mounted scale.
    pub fn scale_target_unit_with(
        mut self,
        scale: impl Into<ScaleRef>,
        target: impl IntoUnit,
        relation: Equivalency,
    ) -> Result<Self> {
        let (path, key) = self.independent_mount(&scale.into())?;
        self.scale_plot_mut(&path).edit_scale_relation(
            &key,
            Some(UnitTarget::fixed(target)?),
            Some(relation),
        )?;
        Ok(self)
    }

    /// Relation explicitly selected for this mounted scale.
    pub fn get_scale_equivalency(&self, scale: impl Into<ScaleRef>) -> Result<Option<Equivalency>> {
        let (path, key) = self.scale_mount(&scale.into())?;
        Ok(self.scale_plot(&path).scale_relation(&key))
    }

    /// Remove the display policy at a mounted scale, preserving the observations.
    pub fn clear_scale_target_unit(mut self, scale: impl Into<ScaleRef>) -> Result<Self> {
        let (path, key) = self.independent_mount(&scale.into())?;
        self.scale_plot_mut(&path).edit_scale_target(&key, None)?;
        Ok(self)
    }

    /// Source measurement at a mounted scale.
    pub fn get_scale_unit(&self, scale: impl Into<ScaleRef>) -> Result<Option<&Unit>> {
        let (path, key) = self.scale_mount(&scale.into())?;
        Ok(self.scale_plot(&path).scale_input(&key)?.1.get_unit())
    }

    /// Authored policy of a mounted scale before resolving shared targets.
    pub fn get_scale_target_unit(&self, scale: impl Into<ScaleRef>) -> Result<Option<&UnitTarget>> {
        let (path, key) = self.scale_mount(&scale.into())?;
        Ok(self.scale_plot(&path).scale_policy(&key))
    }

    /// Exact domain and captured physical reference on a mounted layer.
    pub fn get_scale_physical_domain(
        &self,
        scale: impl Into<ScaleRef>,
    ) -> Result<Option<crate::builder::PhysicalDomain<'_>>> {
        let (path, key) = self.scale_mount(&scale.into())?;
        Ok(self.scale_plot(&path).physical_domain(&key))
    }

    /// Effective measurement after resolving the complete sharing group.
    pub fn get_effective_scale_unit(&self, scale: impl Into<ScaleRef>) -> Result<Option<Unit>> {
        let (path, key) = self.scale_mount(&scale.into())?;
        let copy = self.measured_scales()?;
        let plot = copy.as_deref().unwrap_or(self).scale_plot(&path);
        Ok(plot
            .scale_view(key.panel())
            .scale_input(&key)?
            .1
            .get_unit()
            .cloned())
    }

    pub(in crate::canvas) fn measured_scales(&self) -> Result<Option<Box<Self>>> {
        self.measured_members(false)
    }

    pub(in crate::canvas) fn measured_members(&self, axes: bool) -> Result<Option<Box<Self>>> {
        let mut result = self.common_scale_targets()?;
        let targets = axes.then(|| self.measurement_targets()).transpose()?;
        for index in 0..self.placements.len() {
            let source = result.as_deref().unwrap_or(self);
            if let Some(plot) = source.placements.plot(index) {
                let measured = if let Some(targets) = &targets {
                    let shared = targets
                        .get(&index)
                        .map_or([None; 2], |t| t.each_ref().map(Option::as_ref));
                    plot.measured_copy_with(shared)?
                } else {
                    plot.measured_scale_copy()?
                };
                if let Some(copy) = measured {
                    *result
                        .get_or_insert_with(|| Box::new(self.clone()))
                        .scale_plot_mut(&[index]) = *copy;
                }
            } else if let Some(child) = source.placements.canvas(index) {
                let nested = stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, || {
                    child.measured_members(axes)
                })?;
                if let Some(copy) = nested {
                    let canvas = result.get_or_insert_with(|| Box::new(self.clone()));
                    let Some(crate::canvas::placement::Payload::Canvas(slot)) =
                        Arc::make_mut(&mut canvas.placements).payload_mut(index)
                    else {
                        unreachable!()
                    };
                    *slot = Arc::from(copy);
                }
            }
        }
        Ok(result)
    }

    pub(in crate::canvas) fn common_scale_targets(&self) -> Result<Option<Box<Self>>> {
        if self.scale_groups.is_empty() {
            return Ok(None);
        }
        let topology = LightScaleTopology::collect(self)?;
        let bases = node_bases(&topology)?;
        let mut plan = ScalePlan::default();
        let mut parent = vec![None; topology.len()];
        for (level, node) in topology.nodes.iter().enumerate() {
            for &(mount, child) in &topology.links[node.links_start..node.links_end] {
                parent[child] = Some((level, mount));
            }
            for (index, plot) in node.canvas.placements.plots().enumerate() {
                if let Some(plot) = plot {
                    plan.plot(bases[level] + index, plot)?;
                }
            }
            for group in &node.canvas.scale_groups {
                plan.group(group, |key| {
                    let (owner, index, tail) = tree_endpoint(&topology, level, key.panel())?;
                    let plot = topology.nodes[owner]
                        .canvas
                        .placements
                        .plot(index)
                        .ok_or_else(|| Error::Data("scale group requires a plot".into()))?;
                    plot.check_panel(tail)?;
                    Ok((
                        bases[owner] + index,
                        plot,
                        key.relocated(PanelPath::from_steps(tail), key.slot()),
                    ))
                })?;
            }
        }
        let mut copy = None;
        for (occurrence, key, unit) in plan.targets()? {
            let mut level = bases.partition_point(|&b| b <= occurrence) - 1;
            let mut path = vec![occurrence - bases[level]];
            while let Some((up, place)) = parent[level] {
                path.push(place);
                level = up;
            }
            path.reverse();
            copy.get_or_insert_with(|| Box::new(self.clone()))
                .scale_plot_mut(&path)
                .install_scale_unit(&key, unit)?;
        }
        Ok(copy)
    }
}
