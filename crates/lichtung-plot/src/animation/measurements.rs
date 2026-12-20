//! Choose display units on declarations, before reconciling ranges, scales,
//! ticks or scientific results. All repeated mounts use canonical panel paths.
use super::{at_frame, FrameDomains};
use crate::{
    builder::PlotDescription,
    data::source::collect_source,
    layout::PanelPath,
    orchestrator::root::{MeasurementRoot, RootSource},
    scales::{resolve::DisjointSet, RangeShare},
    units::{Unit, UnitTarget, UnitTargetDomain},
    Result,
};
use std::collections::HashMap;

pub(crate) type Targets = HashMap<PanelPath, [Option<Unit>; 2]>;

/// One physical component, possibly containing multiple display policies.
#[derive(Default)]
struct PhysicalDomain {
    members: Vec<usize>,
    training: Option<Unit>,
    visible: Option<Unit>,
}

impl PhysicalDomain {
    fn target(
        &mut self,
        axes: &FrameAxes<'_>,
        group: &[usize],
        side: usize,
    ) -> Result<Option<Unit>> {
        if self.members.len() == group.len() {
            return axes.resolve(group, side, |plots| {
                PlotDescription::shared_axis_target(plots, side)
            });
        }
        let policy = axes.resolve(group, side, |plots| {
            PlotDescription::shared_unit_policy(plots, side)
        })?;
        let Some(UnitTarget::Automatic(mode)) = policy else {
            return axes.resolve(group, side, |plots| {
                PlotDescription::resolve_axis_target(plots, side, policy)
            });
        };

        // Train each requested policy once, including fixed-unit neighbours.
        let cached = match mode {
            UnitTargetDomain::Training => &mut self.training,
            UnitTargetDomain::Visible => &mut self.visible,
        };
        if cached.is_none() {
            *cached = axes.resolve(&self.members, side, |plots| {
                PlotDescription::resolve_axis_target(plots, side, policy)
            })?;
        }
        Ok(cached.clone())
    }
}

#[derive(Default)]
pub(crate) struct FrameAxes<'a> {
    members: Vec<(usize, PanelPath, &'a PlotDescription)>,
    links: [Vec<(PanelPath, PanelPath, RangeShare)>; 2],
}

impl<'a> FrameAxes<'a> {
    pub(crate) fn mount(&mut self, frame: usize, path: PanelPath, plot: &'a PlotDescription) {
        self.members.push((frame, path, plot));
    }

    pub(crate) fn share(
        &mut self,
        side: usize,
        share: RangeShare,
        mut members: impl Iterator<Item = PanelPath>,
    ) {
        if let Some(first) = members.next() {
            self.links[side].extend(members.map(|other| (first.clone(), other, share)));
        }
    }

    fn targets(&self) -> Result<Targets> {
        let mut result = Targets::new();
        for side in 0..2 {
            let n = self.members.len();
            let mut paths = HashMap::new();
            let mut displays = DisjointSet::new(n);
            let mut domains = DisjointSet::new(n);
            for (index, (_, path, _)) in self.members.iter().enumerate() {
                let first = *paths.entry(path).or_insert(index);
                displays.union(first, index);
                domains.union(first, index);
            }
            for (from, to, share) in &self.links[side] {
                if let (Some(&a), Some(&b)) = (paths.get(from), paths.get(to)) {
                    domains.union(a, b);
                    if *share == RangeShare::Ticks {
                        displays.union(a, b);
                    }
                }
            }

            // A domain can contain several display groups. Keep observation
            // order stable even when different frames supply the range edges.
            let mut groups = vec![Vec::new(); n];
            let mut training = Vec::new();
            training.resize_with(n, PhysicalDomain::default);
            for index in 0..n {
                groups[displays.find(index)].push(index);
                training[domains.find(index)].members.push(index);
            }
            for group in groups.iter().filter(|g| !g.is_empty()) {
                let domain = &mut training[domains.find(group[0])];
                if domain.members.len() == 1 {
                    continue;
                }
                if let Some(unit) = domain.target(self, group, side)? {
                    for &index in group {
                        result.entry(self.members[index].1.clone()).or_default()[side] =
                            Some(unit.clone());
                    }
                }
            }
        }
        Ok(result)
    }

    fn resolve<T>(
        &self,
        group: &[usize],
        side: usize,
        resolve: impl Fn(&[&'a PlotDescription]) -> Result<T>,
    ) -> Result<T> {
        let plots = collect_source(group.iter().map(|&i| Ok(self.members[i].2)))?;
        let error = match resolve(&plots) {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        // Locate the conflicting declaration without retraining every prefix
        // of a successful sequence.
        let mut low = plots
            .iter()
            .position(|plot| {
                plot.payload.axes[side]
                    .units
                    .as_ref()
                    .is_some_and(|u| u.target.is_some())
            })
            .unwrap_or(0);
        let mut high = plots.len() - 1;
        while low < high {
            crate::operation::check()?;
            let mid = usize::midpoint(low, high);
            if resolve(&plots[..=mid]).is_ok() {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let first = &self.members[group[0]];
        let failed = &self.members[group[low]];
        let role = ["x", "y"][side];
        let message = format!(
            "shared {role} axis from frame index {} at {:?}",
            first.0, first.1
        );
        at_frame(failed.0, Err(error.at_panel(&message, &failed.1)))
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
        // Per-frame independence stops at the frame boundary. A range
        // declared through a nested Canvas still trains on its local mounts.
        let local;
        let targets =
            if let (FrameDomains::PerFrame, RootSource::Canvas(canvas)) = (domains, source) {
                let mut axes = FrameAxes::default();
                at_frame(frame, canvas.collect_frame_axes(frame, &mut axes))?;
                local = axes.targets()?;
                &local
            } else {
                &targets
            };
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
                    .measured_frame(&path, targets)?
                    .map(MeasurementRoot::Canvas),
            }
            .unwrap_or(MeasurementRoot::Original(source)))
        };
        at_frame(frame, prepare())
    }))
}
