//! Choose display units on declarations, before reconciling ranges, scales,
//! ticks or scientific results. All repeated mounts use canonical panel paths.
use super::{at_frame, FrameDomains};
use crate::{
    builder::PlotDescription,
    data::source::collect_source,
    layout::PanelPath,
    orchestrator::root::{MeasurementRoot, RootSource},
    scales::resolve::DisjointSet,
    units::Unit,
    Result,
};
use std::collections::HashMap;

pub(crate) type Targets = HashMap<PanelPath, [Option<Unit>; 2]>;

#[derive(Default)]
pub(crate) struct FrameAxes<'a> {
    members: Vec<(usize, PanelPath, &'a PlotDescription)>,
    links: [Vec<(PanelPath, PanelPath)>; 2],
}

impl<'a> FrameAxes<'a> {
    pub(crate) fn mount(&mut self, frame: usize, path: PanelPath, plot: &'a PlotDescription) {
        self.members.push((frame, path, plot));
    }

    pub(crate) fn share(&mut self, side: usize, mut members: impl Iterator<Item = PanelPath>) {
        if let Some(first) = members.next() {
            self.links[side].extend(members.map(|other| (first.clone(), other)));
        }
    }

    fn targets(&self) -> Result<Targets> {
        let mut result = Targets::new();
        for (side, role) in ["x", "y"].into_iter().enumerate() {
            let mut paths = HashMap::new();
            let mut sets = DisjointSet::new(self.members.len());
            for (index, (_, path, _)) in self.members.iter().enumerate() {
                sets.union(*paths.entry(path).or_insert(index), index);
            }
            for (from, to) in &self.links[side] {
                if let (Some(&a), Some(&b)) = (paths.get(from), paths.get(to)) {
                    sets.union(a, b);
                }
            }
            let mut groups = vec![Vec::new(); self.members.len()];
            for (index, entry) in self.members.iter().enumerate() {
                groups[sets.find(index)].push(entry);
            }
            for group in groups.into_iter().filter(|group| group.len() > 1) {
                let plots = collect_source(group.iter().map(|entry| Ok(entry.2)))?;
                let first = group[0];
                let target = match PlotDescription::shared_axis_target(&plots, side) {
                    Ok(target) => target,
                    Err(error) => {
                        // On failure, locate the conflicting member instead of
                        // assigning every error to the end of a long sequence.
                        // A policy declared later may reconcile an earlier mix.
                        let mut low = plots
                            .iter()
                            .position(|plot| {
                                plot.payload.axes[side]
                                    .units
                                    .as_ref()
                                    .is_some_and(|u| u.target.is_some())
                            })
                            .unwrap_or(0);
                        let mut high = group.len() - 1;
                        while low < high {
                            crate::operation::check()?;
                            let mid = usize::midpoint(low, high);
                            if PlotDescription::shared_axis_target(&plots[..=mid], side).is_ok() {
                                low = mid + 1;
                            } else {
                                high = mid;
                            }
                        }
                        let failed = group[low];
                        let message = format!(
                            "shared {role} axis from frame index {} at {:?}",
                            first.0, first.1
                        );
                        return at_frame(failed.0, Err(error.at_panel(&message, &failed.1)));
                    }
                };
                if let Some(unit) = target {
                    for (_, path, _) in group {
                        result.entry(path.clone()).or_default()[side] = Some(unit.clone());
                    }
                }
            }
        }
        Ok(result)
    }
}

pub(super) fn prepare<'a>(
    sources: &[RootSource<'a>],
    domains: FrameDomains,
) -> Result<Vec<MeasurementRoot<'a>>> {
    let mut axes = FrameAxes::default();
    if domains == FrameDomains::Shared {
        for (frame, source) in sources.iter().enumerate() {
            match source {
                RootSource::Plot(plot) => axes.mount(frame, PanelPath::root(), plot),
                RootSource::Canvas(canvas) => {
                    at_frame(frame, canvas.collect_frame_axes(frame, &mut axes))?;
                }
            }
        }
    }
    let targets = axes.targets()?;
    collect_source(sources.iter().enumerate().map(|(frame, &source)| {
        let prepare = || {
            if targets.is_empty() {
                return MeasurementRoot::prepare(source);
            }
            let path = PanelPath::root();
            Ok(match source {
                RootSource::Plot(plot) => plot
                    .measured_copy_with(
                        targets
                            .get(&path)
                            .map_or([None; 2], |units| units.each_ref().map(Option::as_ref)),
                    )?
                    .map(MeasurementRoot::Plot),
                RootSource::Canvas(canvas) => canvas
                    .measured_frame(&path, &targets)?
                    .map(MeasurementRoot::Canvas),
            }
            .unwrap_or(MeasurementRoot::Original(source)))
        };
        at_frame(frame, prepare())
    }))
}
