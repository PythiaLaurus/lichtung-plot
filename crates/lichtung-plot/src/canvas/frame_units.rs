//! Expose the same mounted owners and range edges used by Canvas registration
//! to the finite-frame unit planner without altering the stored declarations.
use super::{collect_canvas_nodes, placement, Canvas};
use crate::{
    animation::measurements::{FrameAxes, Targets},
    coordinates::AxisRef,
    layout::PanelPath,
    Result,
};
use std::sync::Arc;

impl Canvas {
    pub(crate) fn collect_frame_axes<'a>(
        &'a self,
        frame: usize,
        axes: &mut FrameAxes<'a>,
    ) -> Result<()> {
        let nodes = collect_canvas_nodes(self)?;
        for (level, node) in nodes.iter().enumerate() {
            let canvas = node.canvas;
            let placements = &canvas.placements;
            let owner = |index: usize| placements.owner_path_prefixed(&node.prefix_path, index);
            for (index, plot) in placements.plots().enumerate() {
                if let Some(plot) = plot {
                    axes.mount(frame, owner(index), plot);
                }
            }
            for (group, &share) in canvas
                .range_groups
                .x_groups
                .iter()
                .zip(&canvas.range_groups.x_shares)
            {
                axes.share(0, share, group.iter().copied().map(owner));
            }
            for (axis, share, group) in &canvas.range_groups.extra_groups {
                if matches!(axis, AxisRef::X | AxisRef::Y) {
                    axes.share(
                        usize::from(*axis == AxisRef::Y),
                        *share,
                        group.iter().copied().map(owner),
                    );
                }
            }
            if let Some(tree) = canvas.range_groups.tree.as_deref() {
                for (axis, share, paths) in tree.declarations() {
                    if matches!(axis, AxisRef::X | AxisRef::Y) {
                        let owners = crate::data::source::collect_source(paths.map(|path| {
                            let (owner, index, _) =
                                super::scale::resolve_range_path(&nodes, level, path)?;
                            let mounted = &nodes[owner];
                            Ok(mounted
                                .canvas
                                .placements
                                .owner_path_prefixed(&mounted.prefix_path, index))
                        }))?;
                        axes.share(usize::from(*axis == AxisRef::Y), share, owners.into_iter());
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn measured_frame(
        &self,
        prefix: &PanelPath,
        targets: &Targets,
    ) -> Result<Option<Box<Self>>> {
        let mut copy = self.common_scale_targets()?;
        for index in 0..self.placements.len() {
            crate::operation::check()?;
            let path = self.placements.owner_path_prefixed(prefix, index);
            let source = copy.as_deref().unwrap_or(self);
            if let Some(plot) = source.placements.plot(index) {
                let shared = targets
                    .get(&path)
                    .map_or([None; 2], |units| units.each_ref().map(Option::as_ref));
                if let Some(measured) = plot
                    .measured_copy_with(shared)
                    .map_err(|e| e.at_panel("frame units", &path))?
                {
                    let canvas = copy.get_or_insert_with(|| Box::new(self.clone()));
                    *Arc::make_mut(&mut canvas.placements)
                        .plot_mut(index)
                        .expect("mounted plot") = *measured;
                }
            } else if let Some(child) = source.placements.canvas(index) {
                let nested = stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, || {
                    child.measured_frame(&path, targets)
                })?;
                if let Some(measured) = nested {
                    let canvas = copy.get_or_insert_with(|| Box::new(self.clone()));
                    let Some(placement::Payload::Canvas(slot)) =
                        Arc::make_mut(&mut canvas.placements).payload_mut(index)
                    else {
                        unreachable!("mounted canvas")
                    };
                    *slot = Arc::from(measured);
                }
            }
        }
        Ok(copy)
    }
}
