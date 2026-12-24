//! Apply the same sequence of projected adjustments during natural sizing
//! and final layout. Keep screen displacements separate from data anchors.
use super::{swarm, ScatterPoint};
use crate::{
    builder::PlotDescription,
    data::source::{collect_source, sort_source_by},
    layout::{
        fit::{FitScope, PlanError},
        PanelPath, Projection,
    },
    plots::{position::Observations, PositionOffset},
    Error,
};

pub(super) struct Mark<'a> {
    pub(super) point: &'a ScatterPoint,
    pub(super) radius: i64,
    offset: [f64; 2],
    pub(super) target: usize,
    pub(super) delta: [f64; 2],
    pub(super) current: [f64; 2],
}

impl<'a> Mark<'a> {
    pub(super) const fn new(
        point: &'a ScatterPoint,
        radius: i64,
        offset: [f64; 2],
        target: usize,
    ) -> Self {
        Self {
            point,
            radius,
            offset,
            target,
            delta: [0.; 2],
            current: [0.; 2],
        }
    }

    fn advance(&mut self, projection: &Projection, index: usize) -> Result<(), Error> {
        let stop =
            self.point.screen_stops.get(index).ok_or_else(|| {
                Error::Render("scatter is missing a projected position step".into())
            })?;
        let (x, y) = projection.project(stop.data[0], stop.data[1]);
        self.current = [
            x + stop.screen[0] + self.offset[0] + self.delta[0],
            y - stop.screen[1] - self.offset[1] + self.delta[1],
        ];
        if !self.current.iter().all(|v| v.is_finite()) {
            return Err(Error::Render(
                format!(
                    "scatter screen step produced a non-finite anchor at slot {}",
                    self.point.row
                )
                .into(),
            ));
        }
        Ok(())
    }
}

pub(super) fn place(
    marks: &mut [Mark<'_>],
    chart: &PlotDescription,
    projection: &Projection,
    panel_path: &PanelPath,
    fit_scope: Option<&FitScope>,
) -> Result<[f64; 2], PlanError> {
    let mut required = [0.0_f64; 2];
    if marks.is_empty() || !chart.primary_present_spec() || !chart.primary_visible_spec() {
        return Ok(required);
    }
    for mark in marks.iter_mut() {
        mark.delta = [0.; 2];
    }
    let panel = projection.panel_box();
    let axes = chart.payload.axis_order.pair([0, 1]);
    let steps = chart
        .payload
        .position
        .steps()
        .iter()
        .filter(|s| s.projected());
    let last_swarm = steps
        .clone()
        .enumerate()
        .filter_map(|(i, s)| s.get_axis().map(|_| i))
        .last();
    for (index, step) in steps.enumerate() {
        crate::operation::check()?;
        // Natural sizing needs only the prefix through the last swarm.
        if fit_scope.is_none() && last_swarm.is_none_or(|last| index > last) {
            break;
        }
        for mark in marks.iter_mut() {
            crate::operation::check()?;
            mark.advance(projection, index)?;
        }
        if let Some(axis) = step.get_axis() {
            let physical = axes[axis.index()];
            let span = swarm::place(
                marks,
                panel,
                panel_path,
                fit_scope,
                physical,
                ["x", "y"][axis.index()],
            )?;
            required[physical] = required[physical].max(span);
        } else {
            // Neither paint order nor stable-ID packing order is the input order.
            sort_source_by(marks, |a, b| a.point.row.cmp(&b.point.row))?;
            let source = Observations::new(chart)?;
            let items = collect_source(marks.iter().map(|m| {
                let [x, y] = m.current;
                source.item(
                    m.point.row,
                    (x - panel.x0, panel.y1 - y),
                    Some(swarm::quanta_to_px(m.radius)),
                )
            }))?;
            let shifts = source.run(step, &items, panel_path, Some(projection))?;
            for (m, offsets) in marks.iter_mut().zip(shifts) {
                let [PositionOffset::Px(dx), PositionOffset::Px(dy)] = offsets else {
                    return Err(Error::Data(
                        "a projected position requires CSS pixel offsets".into(),
                    )
                    .into());
                };
                m.delta[0] += dx;
                m.delta[1] -= dy;
            }
        }
    }
    Ok(required)
}
