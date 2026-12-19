//! Coordinate native declarations before family preparation, then pool the
//! actual scientific seeds produced by those families (including statistics).

use super::at_frame;
use crate::{
    builder::PlotDescription,
    canvas::scale::{frame_sources, push_plot_groups},
    coordinates::time::TemporalDomainCollector,
    layout::{Axis, PanelPath, PanelStep, RangeProvenance},
    orchestrator::{
        registration::{
            DisplayExtent, EffectiveScaleOverrides, PlotRegistration, PlotRegistrationBuild,
            SharedUnit,
        },
        root::{Root, RootSource},
        scientific_overlay::collect_primary_temporal_domain,
    },
    scales::{
        resolve::{self, DisjointSet, ReconciledScales, ResolvedScaleGroup, SharedScaleKey},
        ScaleRef, ScaleShare,
    },
    theme::ResolvedTheme,
    Error, Result,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Debug)]
pub(crate) struct FrameTraining {
    occurrences: HashMap<PanelPath, usize>,
    scales: Arc<ReconciledScales>,
    temporal: Arc<HashMap<PanelPath, [TimeAxis; 2]>>,
}

fn mount(path: &PanelPath) -> PanelPath {
    match path.steps().split_last() {
        Some((PanelStep::Facet(_), prefix)) => PanelPath::from_steps(prefix),
        _ => path.clone(),
    }
}

impl FrameTraining {
    pub(crate) fn install(&self, panel: &mut PlotRegistrationBuild<'_>) {
        // Only a row partition shares its parent plot's mappings. An
        // independent facet-series key identifies the plot itself.
        let mut path = panel.scope.panel_path();
        if panel.source.has_facets() {
            path = mount(&path);
        }
        let Some(&occurrence) = self.occurrences.get(&path) else {
            return;
        };
        let mut trained = EffectiveScaleOverrides::from_reconciled(
            &self.scales,
            occurrence,
            &panel.scope.local_panel_path(),
            panel.source,
        );
        // Explicit groups outside the matching channels keep their local
        // theme defaults, including those on a single facet.
        for (key, scale) in panel.scope.scales.categorical_scales.drain() {
            trained.categorical_scales.entry(key).or_insert(scale);
        }
        panel.scope.scales = trained;
    }

    /// Merge exact observations before native Canvas pooling, tick validation
    /// and conversion into relative coordinates. Keep each member's own zone.
    pub(crate) fn pool_time(
        &self,
        panel: &PlotRegistrationBuild<'_>,
        side: usize,
        local: &mut (TemporalDomainCollector, Option<(i128, i128)>),
    ) -> Result<()> {
        let path = axis_path(panel.source, &panel.scope.panel_path(), side);
        let Some(axes) = self.temporal.get(&path) else {
            return Ok(());
        };
        let shared = &axes[side];
        local
            .0
            .merge_from(&shared.domain, false, ["x-axis", "y-axis"][side])?;
        if let Some(window) = shared.window {
            local.1 = Some(window);
        }
        Ok(())
    }
}

fn axis_path(plot: &PlotDescription, path: &PanelPath, side: usize) -> PanelPath {
    if plot.has_facets() && plot.facet_scales_spec().shared()[side] {
        mount(path)
    } else {
        path.clone()
    }
}

#[derive(Default, Debug)]
struct TimeAxis {
    domain: TemporalDomainCollector,
    window: Option<(i128, i128)>,
    first: Option<usize>,
}

impl TimeAxis {
    fn include(
        &mut self,
        frame: usize,
        side: usize,
        (domain, window): (TemporalDomainCollector, Option<(i128, i128)>),
    ) -> Result<()> {
        let first = *self.first.get_or_insert(frame);
        let label = format!("{} from frame index {first}", ["x-axis", "y-axis"][side]);
        if matches!((self.domain.duration_unit, domain.duration_unit), (Some(a),Some(b)) if a != b)
        {
            return Err(Error::Data(
                format!("{label}: conflicting duration units").into(),
            ));
        }
        self.domain.merge_from(&domain, false, &label)?;
        if let Some(bounds) = window {
            if self.window.is_some_and(|old| old != bounds) {
                return Err(Error::Data(
                    format!("{label}: conflicting temporal windows").into(),
                ));
            }
            self.window = Some(bounds);
        }
        Ok(())
    }
}

struct Mapping {
    index: usize,
    first: usize,
    window: Option<(usize, (f64, f64))>,
}

#[derive(Default)]
struct Channels {
    by_key: HashMap<(PanelPath, SharedScaleKey), Mapping>,
    groups: Vec<ResolvedScaleGroup>,
    times: HashMap<PanelPath, [TimeAxis; 2]>,
}

impl Channels {
    fn add(
        &mut self,
        frame: usize,
        id: usize,
        path: &PanelPath,
        plot: &PlotDescription,
        theme: &ResolvedTheme,
    ) -> Result<()> {
        for scale in resolve::frame_scales(plot, theme)? {
            let group = self
                .by_key
                .entry((path.clone(), scale.key))
                .or_insert_with(|| {
                    self.groups.push((ScaleShare::Full, Vec::new()));
                    Mapping {
                        index: self.groups.len() - 1,
                        first: frame,
                        window: None,
                    }
                });
            let members = &mut self.groups[group.index].1;
            let channel = scale.key.1.as_str();
            if let Some((_, (_, previous))) = members.first() {
                resolve::check_full_pair_compat(&previous.descriptor, &scale.descriptor).map_err(
                    |e| e.with_prefix(&format!("{channel} from frame index {}", group.first)),
                )?;
            }
            if let Some((bounds, true)) = scale.descriptor.scalar_domain() {
                if let Some((prior, other)) = group.window {
                    if bounds != other {
                        return Err(Error::Data(format!("{channel}: conflicting explicit domains {other:?} at frame index {prior} and {bounds:?}").into()));
                    }
                }
                group.window = Some((frame, bounds));
            }
            let reference = ScaleRef::at(path.clone(), scale.key.0, scale.key.1);
            members.push((reference, (id, scale)));
        }
        let mut collect = |rows: Option<&crate::orchestrator::registration::RowSelection>,
                           facet: Option<&crate::layout::FacetCell>| {
            let local =
                facet.map_or_else(PanelPath::root, |key| PanelPath::root().facet(key.clone()));
            let mounted = facet.map_or_else(|| path.clone(), |key| path.clone().facet(key.clone()));
            for side in 0..2 {
                let values =
                    collect_primary_temporal_domain(plot, side, rows, facet, Some(&local))?;
                if values.0.kind.is_some() {
                    let key = axis_path(plot, &mounted, side);
                    self.times.entry(key).or_default()[side].include(frame, side, values)?;
                }
            }
            Ok(())
        };
        if plot.has_facets() {
            if plot.temporal_axis_values(true).is_some()
                || plot.temporal_axis_values(false).is_some()
                || !plot.added_layers_spec().is_empty()
                || plot.kind() == crate::spec::PlotKind::Drawing
            {
                crate::orchestrator::facets::visit_frame_rows(plot, |rows, key| {
                    collect(Some(rows), Some(key))
                })?;
            }
            Ok(())
        } else {
            collect(None, None)
        }
    }
}

pub(super) fn train(sources: &[RootSource<'_>]) -> Result<Vec<FrameTraining>> {
    let mut channels = Channels::default();
    let mut mounts = Vec::new();
    let mut explicit = Vec::new();
    let mut offset = 0;
    for (index, source) in sources.iter().enumerate() {
        crate::operation::checkpoint()?;
        let mut frame = HashMap::new();
        let mut add = |id, path: PanelPath, plot: &PlotDescription, theme: &ResolvedTheme| {
            channels
                .add(index, id, &path, plot, theme)
                .map_err(|e| e.at_panel("frame training", &path))?;
            frame.insert(path, id);
            Ok(())
        };
        offset = at_frame(
            index,
            (|| match source {
                RootSource::Plot(plot) => {
                    push_plot_groups(&mut explicit, plot, offset)?;
                    add(offset, PanelPath::root(), plot, &plot.resolve_theme()?)?;
                    Ok(offset + 1)
                }
                RootSource::Canvas(canvas) => frame_sources(canvas, offset, &mut explicit, add),
            })(),
        )?;
        mounts.push(frame);
    }
    channels.groups.retain(|(_, members)| members.len() > 1);
    channels.groups.extend(explicit);
    let scales = Arc::new(
        resolve::reconcile_resolved_groups(channels.groups).map_err(|e| {
            e.with_prefix(&format!("shared mappings of frames 0..{}", sources.len()))
        })?,
    );
    let temporal = Arc::new(channels.times);
    Ok(mounts
        .into_iter()
        .map(|occurrences| FrameTraining {
            occurrences,
            scales: scales.clone(),
            temporal: temporal.clone(),
        })
        .collect())
}

type Member = (usize, usize);

/// Connect equal scientific panel paths and the existing Canvas groups. A
/// frame may join two paths that belong to separate groups in another frame.
fn groups(roots: &[&mut [PlotRegistration<'_>]], side: usize) -> Vec<Vec<Member>> {
    let mut paths = HashMap::new();
    let mut members = Vec::new();
    let mut links = DisjointSet::new(roots.iter().map(|r| r.len()).sum());
    for (frame, root) in roots.iter().enumerate() {
        let mut canvas_groups = HashMap::new();
        for (slot, plot) in root.iter().enumerate() {
            let Some(axes) = plot.axes.coordinate() else {
                continue;
            };
            if !plot.primary_has_domain(side) || plot.policy.is_measurement(side) {
                continue;
            }
            let index = members.len();
            members.push((frame, slot));
            let key = axis_path(plot.source, &plot.scope.panel_path(), side);
            links.union(*paths.entry(key).or_insert(index), index);
            if let Some(group) = &axes.sources()[side].canvas {
                links.union(
                    *canvas_groups
                        .entry((group.level, group.ordinal))
                        .or_insert(index),
                    index,
                );
            }
        }
    }
    let mut grouped = vec![Vec::new(); members.len()];
    for (index, member) in members.into_iter().enumerate() {
        grouped[links.find(index)].push(member);
    }
    grouped.retain(|group| group.first().map(|m| m.0) != group.last().map(|m| m.0));
    grouped
}

/// Retain the same connected components for scientific preparation and every
/// subsequent round of automatic ink feedback.
pub(super) struct AxisGroups([Vec<Vec<Member>>; 2]);

impl AxisGroups {
    pub(super) fn prepare(roots: &mut [&mut [PlotRegistration<'_>]]) -> Result<Self> {
        let groups = Self(std::array::from_fn(|side| groups(roots, side)));
        for (side, axis_groups) in groups.0.iter().enumerate() {
            for members in axis_groups {
                let (first, slot) = members[0];
                let path = roots[first][slot].scope.panel_path();
                let label = ["shared x-axis", "shared y-axis"][side];
                share_axis(roots, members, side, label)
                    .map_err(|e| e.at_panel(&format!("{label} from frame index {first}"), &path))?;
            }
        }
        Ok(groups)
    }
    /// Propagate real automatic mark-ink expansions in the same raw coordinates
    /// as Canvas feedback. A measured frame can require more room at either edge.
    pub(super) fn share_feedback(
        &self,
        roots: &[Root<'_>],
        rounds: &mut [crate::layout::kernel::FeedbackRound],
        changed: &mut [bool],
    ) -> Result<()> {
        use crate::layout::kernel::FeedbackKind;
        for (side, kind) in [
            FeedbackKind::AutomaticDomainX,
            FeedbackKind::AutomaticDomainY,
        ]
        .into_iter()
        .enumerate()
        {
            for members in &self.0[side] {
                let mut union: Option<(f64, f64)> = None;
                for &(frame, slot) in members {
                    let address = &roots[frame].plots[slot].scope.address;
                    if let Some(range) = rounds[frame].feedback_domain(address, kind) {
                        union = Some(
                            union.map_or(range, |old| (old.0.min(range.0), old.1.max(range.1))),
                        );
                    }
                }
                let Some(range) = union else { continue };
                for &(frame, slot) in members {
                    let address = &roots[frame].plots[slot].scope.address;
                    changed[frame] |= rounds[frame]
                        .request_domain(address, address, kind, range)?
                        .is_some();
                }
            }
        }
        Ok(())
    }
}

fn share_axis(
    roots: &mut [&mut [PlotRegistration<'_>]],
    members: &[Member],
    side: usize,
    label: &str,
) -> Result<()> {
    let mut unit = SharedUnit::default();
    let mut window = None;
    let mut automatic = (f64::INFINITY, f64::NEG_INFINITY);
    let (first, slot) = members[0];
    let reference = &roots[first][slot].axes;
    let categorical = reference.categories(side);
    let temporal = reference.sources()[side].temporal.as_ref();
    let mut mixed_space = false;
    let mut configured = false;
    for &(frame, slot) in members {
        crate::operation::check()?;
        let plot = &roots[frame][slot];
        let axis = &plot.axes.sources()[side];
        let (spec, _) = plot.local_ticks(side);
        at_frame(
            frame,
            unit.include(spec.format.as_deref(), &plot.scope, label),
        )?;
        if axis.categories.as_ref().map(|c| &c.keys) != categorical.map(|c| &c.keys) {
            return at_frame(
                frame,
                Err(Error::Data(
                    "incompatible categorical keys or order; use per-frame domains".into(),
                )),
            );
        }
        if axis.temporal.as_ref().map(|t| (t.kind, t.exact_bounds()))
            != temporal.map(|t| (t.kind, t.exact_bounds()))
        {
            return at_frame(
                frame,
                Err(Error::Data(
                    "incompatible temporal axes; use per-frame domains".into(),
                )),
            );
        }
        configured |= spec.temporal_window.is_some();
        if let Some(extent) = axis.base_seed {
            automatic = (automatic.0.min(extent.lower), automatic.1.max(extent.upper));
        }
        if categorical.is_some() || temporal.is_some() {
            continue;
        }
        mixed_space |= side == 0 && reference.logarithmic() != plot.axes.logarithmic();
        if let Some(raw) = axis.canvas.as_ref().and_then(|c| c.window).or(spec.window) {
            let bounds = raw.pair();
            if let Some((previous, prior)) = window {
                if previous != bounds {
                    return at_frame(frame, Err(Error::Data(format!("conflicting explicit windows {previous:?} at frame index {prior} and {bounds:?}").into())));
                }
            }
            window = Some((bounds, frame));
        }
    }
    if categorical.is_some() {
        return Ok(());
    }
    if mixed_space && window.is_none() {
        return Err(Error::Data(
            "sharing Forest exponents with raw axes requires an explicit domain".into(),
        ));
    }
    for &(frame, slot) in members {
        let plot = &mut roots[frame][slot];
        let extent = if let Some((bounds, _)) = window {
            at_frame(frame, plot.window_extent(side, bounds))?
        } else {
            DisplayExtent {
                lower: automatic.0,
                upper: automatic.1,
            }
        };
        let base = plot.axes.axis(plot.source, side);
        if !(side == 0 && plot.axes.logarithmic()) {
            let (spec, _) = plot.local_ticks(side);
            // The native projection validates procedural scales when it consumes
            // the assignment. Avoid invoking a user transform during pooling.
            if !matches!(spec.scale, crate::coordinates::AxisScale::Function(_)) {
                at_frame(frame, spec.scale.validate_range(extent.pair(), label))?;
            }
        }
        if let Some(ticks) = base.exact_ticks() {
            at_frame(
                frame,
                Axis::validate_exact_ticks(&ticks, extent.pair(), label),
            )?;
        }
        let axis = &mut plot.axes.sources_mut()[side];
        axis.base_seed = Some(extent);
        axis.base_provenance = if window.is_some() || configured {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Shared
        };
    }
    Ok(())
}
