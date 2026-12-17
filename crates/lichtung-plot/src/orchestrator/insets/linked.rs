//! Coordination of scientific children that own a linked track.

use super::PlotRegistryBuilder;
use crate::{
    coordinates::AxisScale,
    layout::RangeProvenance,
    orchestrator::registration::{AxisSpace, DisplayExtent},
    Error, Result,
};

/// Both producers have already trained their scientific ranges. Reconcile
/// only measurement X. Neither histogram statistics nor Right's Y is pooled.
pub(super) fn link_top(
    registry: &mut PlotRegistryBuilder<'_>,
    parent: usize,
    child: usize,
) -> Result<()> {
    let (parents, children) = registry.panels.split_at_mut(child);
    let top = &mut children[0];
    let spec = top.source.x_axis_spec();
    let child_x = &mut top.axes.as_mut().expect("prepared Top axes").sources_mut()[0];
    if !matches!(
        child_x.witness.space,
        AxisSpace::Continuous(AxisScale::Linear)
    ) || child_x.temporal.is_some()
        || !top.source.coordinates_spec().is_cartesian()
        || spec.reversed
        || !spec.breaks.is_empty()
    {
        return Err(Error::Data(
            "marginal.top: x must align with Joint's linear numeric measurement axis".into(),
        ));
    }
    let joint = &mut parents[parent];
    let joint_x = &mut joint
        .axes
        .as_mut()
        .expect("prepared Joint axes")
        .sources_mut()[0];
    let joint_window = joint_x
        .canvas
        .as_ref()
        .map_or(joint.source.x_axis_spec().window, |axis| axis.window);
    let (extent, provenance) = match (joint_window, spec.window) {
        (Some(a), Some(b)) if a.pair() != b.pair() => {
            return Err(Error::Data(
                format!(
                    "marginal.top: x limits {:?} conflict with Joint {:?}",
                    b.pair(),
                    a.pair()
                )
                .into(),
            ))
        }
        (Some(window), _) | (_, Some(window)) => {
            let (lower, upper) = window.pair();
            (DisplayExtent { lower, upper }, RangeProvenance::Configured)
        }
        (None, None) => {
            let a = joint_x.base_seed.expect("trained Joint x");
            let b = child_x.base_seed.expect("trained Top x");
            (
                DisplayExtent {
                    lower: a.lower.min(b.lower),
                    upper: a.upper.max(b.upper),
                },
                RangeProvenance::Automatic,
            )
        }
    };
    for axis in [joint_x, child_x] {
        axis.base_seed = Some(extent);
        axis.base_provenance = provenance;
    }
    Ok(())
}
