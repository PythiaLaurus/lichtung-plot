//! Layout of already evaluated densities. Compare the grids before unit
//! conversion, then stack the ordinates in the actual measurement space.
use super::{DensityCurve, PreparedDensity};
use crate::{
    builder::PlotDescription,
    data::source::reserve_source,
    plots::{
        position::stack::{share_target, Column},
        PositionKind,
    },
    Error, Result,
};

impl PlotDescription {
    pub(crate) fn density_placement(&self) -> Result<Option<PositionKind>> {
        let mut mode = None;
        for step in self.payload.position.steps() {
            step.validate()?;
            match step.kind() {
                PositionKind::Identity => {}
                PositionKind::Stack | PositionKind::Fill if mode.is_none() => {
                    mode = Some(step.kind());
                }
                _ => {
                    return Err(Error::Data(
                        "density position accepts identity and at most one stack or fill".into(),
                    ))
                }
            }
        }
        Ok(mode)
    }
}

impl PreparedDensity {
    pub(super) fn check_grids(&self, chart: &PlotDescription) -> Result<()> {
        let Some((first, rest)) = self.curves.split_first() else {
            return Ok(());
        };
        let collapsed = chart.same_group_hue_field();
        for curve in rest {
            for i in 0..first.grid.len().max(curve.grid.len()) {
                crate::operation::check()?;
                if first.grid.get(i) != curve.grid.get(i) {
                    let node = |c: &DensityCurve| {
                        c.grid
                            .get(i)
                            .map_or_else(|| "absent".into(), f64::to_string)
                    };
                    let hint = if chart.is_supplied_density() {
                        "supply matching x coordinates for stacked or filled density curves"
                    } else {
                        "use panel grid_scope or explicit common coordinates"
                    };
                    return Err(Error::Data(format!(
                        "density position requires matching original evaluation grids in the panel: node {i} is {} for {} and {} for {}; {hint}",
                        node(first), first.identity.description(collapsed),
                        node(curve), curve.identity.description(collapsed),
                    ).into()));
                }
            }
        }
        Ok(())
    }

    pub(super) fn stack_curves(
        &mut self,
        chart: &PlotDescription,
        mode: PositionKind,
    ) -> Result<()> {
        let fill = mode == PositionKind::Fill;
        let side = self.order.pair([0, 1])[1];
        let target = if fill {
            share_target(chart.payload.axes[side].effective_unit())?
        } else {
            None
        };
        let count = self.curves[0].grid.len();
        for curve in &mut self.curves {
            reserve_source(&mut curve.bands, count)?;
        }
        let mut peak = 0_f64;
        for node in 0..count {
            let mut column = Column::new(
                fill,
                target.as_ref(),
                self.curves.iter().map(|c| c.ordinates()[node]),
            )?;
            // The curves were prepared in declaration order, omitting absent
            // groups. A zero total breaks *every* share at this coordinate.
            for curve in &mut self.curves {
                let band = if column.undefined() {
                    None
                } else {
                    let bounds = column
                        .push_continuous(curve.ordinates()[node])
                        .map_err(|e| {
                            e.with_prefix(&format!(
                                "density position at node {node}, {}",
                                curve.identity.description(chart.same_group_hue_field())
                            ))
                        })?;
                    peak = peak.max(bounds.1);
                    Some(bounds)
                };
                curve.bands.push(band);
            }
        }
        self.maximum = if fill && peak == 0. {
            target.as_ref().map_or(Ok(1.), |unit| unit.convert(1.))?
        } else {
            peak
        };
        Ok(())
    }
}
