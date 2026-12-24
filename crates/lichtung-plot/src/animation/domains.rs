//! Coordinate native declarations before family preparation, then pool the
//! actual scientific seeds produced by those families (including statistics).

use super::at_frame;
use crate::{
    builder::PlotDescription,
    canvas::{
        measurements::translate,
        scale::{frame_sources, push_plot_groups},
    },
    coordinates::{time::TemporalDomainCollector, AxisRef, AxisScale},
    layout::{
        kernel::{FeedbackKind, FeedbackRound},
        Axis, ComponentAddress, PanelPath, PanelStep, RangeProvenance,
    },
    orchestrator::{
        assignment::SharedSecondaryRange,
        registration::{
            DisplayExtent, EffectiveScaleOverrides, PlotRegistration, PlotRegistrationBuild,
            PreparedAxesOwner, PreparedFamily, SharedUnit,
        },
        root::RootSource,
        scientific_overlay::{
            collect_primary_temporal_domain, collect_secondary_temporal_domain, secondary_refs,
        },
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
    temporal: Arc<HashMap<(PanelPath, AxisRef), TimeAxis>>,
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
        axis: AxisRef,
        local: &mut (TemporalDomainCollector, Option<(i128, i128)>),
    ) -> Result<()> {
        let path = axis_path(panel.source, &panel.scope.panel_path(), direction(&axis));
        let Some(shared) = self.temporal.get(&(path, axis)) else {
            return Ok(());
        };
        local
            .0
            .merge_from(&shared.domain, false, "shared temporal axis")?;
        if let Some(window) = shared.window {
            local.1 = Some(window);
        }
        Ok(())
    }
}

fn direction(axis: &AxisRef) -> usize {
    match axis {
        AxisRef::X => 0,
        AxisRef::Y => 1,
        AxisRef::Secondary { side, .. } => usize::from(!side.is_horizontal()),
        AxisRef::Floating(_) => unreachable!("floating axes have no domain"),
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
        axis: &AxisRef,
        (domain, window): (TemporalDomainCollector, Option<(i128, i128)>),
    ) -> Result<()> {
        let first = *self.first.get_or_insert(frame);
        let label = format!("{axis:?} from frame index {first}");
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
    times: HashMap<(PanelPath, AxisRef), TimeAxis>,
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
                resolve::check_mounted_full_pair_compat(&previous.descriptor, &scale.descriptor)
                    .map_err(|e| {
                        e.with_prefix(&format!("{channel} from frame index {}", group.first))
                    })?;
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
            for axis in [AxisRef::X, AxisRef::Y]
                .into_iter()
                .chain(secondary_refs(plot))
            {
                let side = direction(&axis);
                let values = if let AxisRef::Secondary { index, .. } = axis {
                    let sec = plot
                        .get_secondary_axis_spec(&axis)
                        .expect("declared secondary");
                    collect_secondary_temporal_domain(plot, sec, index, facet, &local, &[])?
                } else {
                    collect_primary_temporal_domain(plot, side, rows, facet, Some(&local), &[])?
                };
                if values.0.kind.is_some() {
                    let key = axis_path(plot, &mounted, side);
                    self.times
                        .entry((key, axis.clone()))
                        .or_default()
                        .include(frame, &axis, values)?;
                }
            }
            Ok(())
        };
        if plot.has_facets() {
            if plot.temporal_axis_values(true).is_some()
                || plot.temporal_axis_values(false).is_some()
                || !plot.added_layers_spec().is_empty()
                || !plot.secondary_axes_spec().is_empty()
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
    let mut guides = Vec::new();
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
                    let start = explicit.len();
                    push_plot_groups(&mut explicit, plot, offset)?;
                    let theme = plot.resolve_theme()?;
                    for (_, members) in &mut explicit[start..] {
                        for (_, (_, member)) in members {
                            resolve::resolve_mounted_continuous(member, plot, &theme)?;
                        }
                    }
                    add(offset, PanelPath::root(), plot, &theme)?;
                    Ok(offset + 1)
                }
                RootSource::Canvas(canvas) => {
                    frame_sources(canvas, offset, &mut explicit, &mut guides, add)
                }
            })(),
        )?;
        mounts.push(frame);
    }
    channels.groups.retain(|(_, members)| members.len() > 1);
    channels.groups.extend(explicit);
    let scales = Arc::new(
        resolve::reconcile_mounted_groups(channels.groups, guides).map_err(|e| {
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

/// Connect matching paths and side-local axis identities through native
/// Canvas groups. Group ordinals are local to one scientific registration.
fn groups(roots: &[&mut [PlotRegistration<'_>]]) -> Vec<(AxisRef, Vec<Member>)> {
    let mut entries = Vec::new();
    for (frame, root) in roots.iter().enumerate() {
        for (slot, plot) in root.iter().enumerate() {
            for axis in [AxisRef::X, AxisRef::Y]
                .into_iter()
                .chain(secondary_refs(plot.source))
            {
                let side = direction(&axis);
                let canvas = if matches!(axis, AxisRef::Secondary { .. }) {
                    plot.shared_secondary_ranges
                        .get(&axis)
                        .and_then(|r| r.canvas_group)
                } else {
                    let Some(axes) = plot.axes.coordinate() else {
                        continue;
                    };
                    if !plot.primary_has_domain(side) || plot.policy.is_measurement(side) {
                        continue;
                    }
                    axes.sources()[side]
                        .canvas
                        .as_ref()
                        .map(|g| (g.level, g.ordinal))
                };
                let path = axis_path(plot.source, &plot.scope.panel_path(), side);
                entries.push(((frame, slot), path, axis, canvas));
            }
        }
    }
    let mut paths = HashMap::new();
    let mut canvas_groups = HashMap::new();
    let mut links = DisjointSet::new(entries.len());
    for (index, ((frame, _), path, axis, canvas)) in entries.iter().enumerate() {
        links.union(*paths.entry((path, axis)).or_insert(index), index);
        if let Some(group) = canvas {
            links.union(
                *canvas_groups.entry((frame, group, axis)).or_insert(index),
                index,
            );
        }
    }
    let mut grouped = vec![Vec::new(); entries.len()];
    for (index, (member, ..)) in entries.iter().enumerate() {
        grouped[links.find(index)].push(*member);
    }
    entries
        .into_iter()
        .zip(grouped)
        .filter(|(_, group)| group.first().map(|m| m.0) != group.last().map(|m| m.0))
        .map(|((_, _, axis, _), members)| (axis, members))
        .collect()
}

#[derive(Default)]
struct Window {
    explicit: Option<((f64, f64), usize)>,
    automatic: Option<(f64, f64)>,
}

impl Window {
    fn include(&mut self, frame: usize, bounds: (f64, f64), configured: bool) -> Result<()> {
        if configured {
            if let Some((previous, prior)) = self.explicit {
                if previous != bounds {
                    let reason=format!("conflicting explicit windows {previous:?} at frame index {prior} and {bounds:?}");
                    return at_frame(frame, Err(Error::Data(reason.into())));
                }
            }
            self.explicit = Some((bounds, frame));
        } else {
            self.automatic = Some(union(self.automatic, bounds));
        }
        Ok(())
    }

    fn bounds(&self) -> (f64, f64) {
        self.explicit
            .map(|e| e.0)
            .or(self.automatic)
            .expect("active axis extent")
    }
}

fn union(prior: Option<(f64, f64)>, range: (f64, f64)) -> (f64, f64) {
    prior.map_or(range, |old| (old.0.min(range.0), old.1.max(range.1)))
}

fn secondary_extent(panel: &PlotRegistration<'_>, axis: &AxisRef) -> Result<(f64, f64)> {
    if let Some(temporal) = panel.secondary_temporal.get(axis) {
        return temporal.display_extent();
    }
    panel
        .shared_secondary_ranges
        .get(axis)
        .and_then(|r| r.independent)
        .or_else(|| panel.secondary_auto_ranges.get(axis).copied())
        .or_else(|| {
            panel.axes.coordinate()?.sources()[direction(axis)]
                .base_seed
                .map(DisplayExtent::pair)
        })
        .ok_or_else(|| Error::Data("secondary axis has no unique fallback measurement".into()))
}

fn share_secondary(
    roots: &mut [&mut [PlotRegistration<'_>]],
    members: &[Member],
    axis: &AxisRef,
    index: usize,
    label: &str,
) -> Result<()> {
    let mut window = Window::default();
    let mut unit = SharedUnit::default();
    let mut result_unit = None;
    let (first, slot) = members[0];
    let reference = &roots[first][slot];
    let base = reference
        .source
        .get_secondary_axis_spec(axis)
        .expect("declared axis");
    let time = |p: &PlotRegistration<'_>| {
        p.secondary_temporal
            .get(axis)
            .map(|t| (t.kind, t.exact_bounds()))
    };
    let mut declarations = Vec::new();
    for &(frame, slot) in members {
        crate::operation::check()?;
        let panel = &roots[frame][slot];
        let source = panel.source;
        let sec = at_frame(
            frame,
            source.effective_secondary_axis_cow(
                source.get_secondary_axis_spec(axis).expect("declared axis"),
                index,
                panel.scope.numeric_owner.original_facet.as_ref(),
                &panel.scope.local_panel_path(),
            ),
        )?;
        if base.is_converted() && sec.is_converted() {
            continue;
        }
        at_frame(
            frame,
            resolve::validate_secondary_axes_compatible(base, &sec, false),
        )?;
        if time(panel) != time(reference) {
            return at_frame(
                frame,
                Err(Error::Data(
                    "incompatible temporal secondary domains; use per-frame domains".into(),
                )),
            );
        }
        let opts = sec.get_options();
        at_frame(
            frame,
            unit.include(opts.format.as_deref(), &panel.scope, label),
        )?;
        if let Some(name) = sec.display_unit() {
            if result_unit.as_ref().is_some_and(|other| other != name) {
                return at_frame(
                    frame,
                    Err(Error::Data("conflicting secondary result units".into())),
                );
            }
            result_unit = Some(name.clone());
        }
        if let Some(raw) = opts.window {
            window.include(frame, raw, true)?;
        } else {
            window.include(
                frame,
                at_frame(frame, secondary_extent(panel, axis))?,
                false,
            )?;
        }
        declarations.push(sec);
    }
    if base.is_converted() {
        return Ok(());
    }
    let range = window.bounds();
    for (&(frame, slot), sec) in members.iter().zip(declarations) {
        let panel = &mut roots[frame][slot];
        if !panel.secondary_temporal.contains_key(axis) {
            let scale = &sec.get_options().scale;
            if !matches!(scale, AxisScale::Function(_)) {
                at_frame(frame, scale.validate_range(range, label))?;
            }
            at_frame(frame, sec.validate_numeric_ticks(range, label))?;
        }
        panel
            .shared_secondary_ranges
            .entry(axis.clone())
            .or_insert(SharedSecondaryRange {
                canvas_group: None,
                independent: None,
                tick_span: None,
                tick_group: None,
            })
            .independent = Some(range);
    }
    Ok(())
}

#[derive(Clone)]
struct FeedbackTarget {
    frame: usize,
    address: ComponentAddress,
    kind: FeedbackKind,
    unit: Option<crate::units::Unit>,
}

/// Each component keeps the actual feedback owners and physical directions.
/// A Matrix measurement may appear on both X and Y in a single frame.
pub(super) struct AxisGroups(Vec<Vec<FeedbackTarget>>);

impl AxisGroups {
    pub(super) fn prepare(roots: &mut [&mut [PlotRegistration<'_>]]) -> Result<Self> {
        let mut feedback = Self(Vec::new());
        let groups = groups(roots);
        for (axis, members) in &groups {
            if matches!(axis, AxisRef::Secondary { .. }) {
                continue;
            }
            let side = direction(axis);
            let (first, slot) = members[0];
            let path = roots[first][slot].scope.panel_path();
            let label = ["shared x-axis", "shared y-axis"][side];
            share_axis(roots, members, side, label)
                .map_err(|e| e.at_panel(&format!("{label} from frame index {first}"), &path))?;
            feedback.0.push(
                members
                    .iter()
                    .map(|&(frame, slot)| {
                        let plot = &roots[frame][slot];
                        FeedbackTarget {
                            frame,
                            address: plot.scope.address.clone(),
                            kind: DOMAIN[side],
                            unit: plot.source.payload.axes[side].effective_unit().cloned(),
                        }
                    })
                    .collect(),
            );
        }
        feedback.share_matrix(roots)?;
        // Only now are primary fallback ranges known.
        for (axis, members) in groups {
            let AxisRef::Secondary { index, .. } = axis else {
                continue;
            };
            let (first, slot) = members[0];
            let path = roots[first][slot].scope.panel_path();
            let label = format!("shared {axis:?} from frame index {first}");
            share_secondary(roots, &members, &axis, index, &label)
                .map_err(|e| e.at_panel(&label, &path))?;
        }
        Ok(feedback)
    }

    pub(super) fn share_feedback(
        &self,
        rounds: &mut [FeedbackRound],
        changed: &mut [bool],
    ) -> Result<()> {
        for targets in &self.0 {
            let reference = targets[0].unit.as_ref();
            let mut extent = None;
            for target in targets {
                if let Some(range) =
                    rounds[target.frame].feedback_domain(&target.address, target.kind)
                {
                    let range = at_frame(
                        target.frame,
                        translate(range, target.unit.as_ref(), reference),
                    )?;
                    extent = Some(union(extent, range));
                }
            }
            let Some(range) = extent else { continue };
            for target in targets {
                let local = at_frame(
                    target.frame,
                    translate(range, reference, target.unit.as_ref()),
                )?;
                changed[target.frame] |= rounds[target.frame]
                    .request_domain(&target.address, &target.address, target.kind, local)?
                    .is_some();
            }
        }
        Ok(())
    }
}

const DOMAIN: [FeedbackKind; 2] = [
    FeedbackKind::AutomaticDomainX,
    FeedbackKind::AutomaticDomainY,
];

fn share_axis(
    roots: &mut [&mut [PlotRegistration<'_>]],
    members: &[Member],
    side: usize,
    label: &str,
) -> Result<()> {
    let mut unit = SharedUnit::default();
    let mut window = Window::default();
    let (first, slot) = members[0];
    let physical = roots[first][slot].source.payload.axes[side].effective_unit();
    let reference = &roots[first][slot].axes;
    let categorical = reference.categories(side);
    let temporal = reference.sources()[side].temporal.as_ref();
    let mut mixed_space = false;
    let mut configured = false;
    let mut windows = std::collections::HashSet::new();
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
        let local = plot.source.payload.axes[side].effective_unit();
        let to_shared = |range| at_frame(frame, translate(range, local, physical));
        if let Some(extent) = axis.base_seed {
            window.include(frame, to_shared(extent.pair())?, false)?;
        }
        if categorical.is_some() || temporal.is_some() {
            continue;
        }
        mixed_space |= side == 0 && reference.logarithmic() != plot.axes.logarithmic();
        // Canvas already compared the declarations and propagated one window
        // in local units. Rechecking every copy would compare rounded round trips.
        let raw = match &axis.canvas {
            Some(group) if group.window.is_some() => {
                if !windows.insert((frame, group.level, group.ordinal)) {
                    continue;
                }
                group.window
            }
            _ => spec.window,
        };
        if let Some(raw) = raw {
            window.include(frame, to_shared(raw.pair())?, true)?;
        }
    }
    if categorical.is_some() {
        return Ok(());
    }
    if mixed_space && window.explicit.is_none() {
        return Err(Error::Data(
            "sharing Forest exponents with raw axes requires an explicit domain".into(),
        ));
    }
    for &(frame, slot) in members {
        at_frame(
            frame,
            install_primary(
                &mut roots[frame][slot],
                side,
                label,
                &window,
                physical,
                configured,
            ),
        )?;
    }
    Ok(())
}

/// Install and validate ticks in the coordinates consumed by this panel.
fn install_primary(
    plot: &mut PlotRegistration<'_>,
    side: usize,
    label: &str,
    window: &Window,
    physical: Option<&crate::units::Unit>,
    configured: bool,
) -> Result<()> {
    let local = plot.source.payload.axes[side].effective_unit();
    let (lower, upper) = translate(window.bounds(), physical, local)?;
    let extent = if window.explicit.is_some() {
        plot.window_extent(side, (lower, upper))?
    } else {
        DisplayExtent { lower, upper }
    };
    if !(side == 0 && plot.axes.logarithmic()) {
        let (spec, _) = plot.local_ticks(side);
        // The native projection validates procedural scales when it consumes
        // the assignment. Avoid invoking a user transform during pooling.
        if !matches!(spec.scale, AxisScale::Function(_)) {
            spec.scale.validate_range(extent.pair(), label)?;
        }
    }
    if let Some(ticks) = plot.axes.axis(plot.source, side).exact_ticks() {
        Axis::validate_exact_ticks(&ticks, extent.pair(), label)?;
    }
    let axis = &mut plot.axes.sources_mut()[side];
    axis.base_seed = Some(extent);
    axis.base_provenance = if window.explicit.is_some() || configured {
        RangeProvenance::Configured
    } else {
        RangeProvenance::Shared
    };
    Ok(())
}

struct Variable {
    frame: usize,
    slot: usize,
    index: usize,
    children: Vec<(usize, usize)>,
    tracks: Vec<FeedbackTarget>,
}

impl AxisGroups {
    fn share_matrix(&mut self, roots: &mut [&mut [PlotRegistration<'_>]]) -> Result<()> {
        let mut ids = HashMap::new();
        let mut groups: Vec<Vec<Variable>> = Vec::new();
        for (frame, root) in roots.iter().enumerate() {
            for (slot, plot) in root.iter().enumerate() {
                let PreparedFamily::Matrix(marks) = &plot.family else {
                    continue;
                };
                let grid = plot.source.matrix_variables().expect("Matrix");
                let path = plot.scope.panel_path();
                let mut variables: Vec<_> = grid
                    .variables()
                    .iter()
                    .enumerate()
                    .map(|(index, _)| Variable {
                        frame,
                        slot,
                        index,
                        children: Vec::new(),
                        tracks: Vec::new(),
                    })
                    .collect();
                for link in &marks.links {
                    for (side, &variable) in link.slots.iter().enumerate() {
                        if side == 0 || !link.single {
                            variables[variable].children.push((link.child, side));
                        }
                    }
                }
                for track in &marks.frame_tracks {
                    variables[track.variable].tracks.push(FeedbackTarget {
                        frame,
                        address: track.address.clone(),
                        kind: DOMAIN[track.side],
                        unit: None,
                    });
                }
                for (variable, source) in variables.into_iter().zip(grid.variables()) {
                    if variable.tracks.is_empty() {
                        continue;
                    }
                    let id = *ids.entry((path.clone(), &source.key)).or_insert_with(|| {
                        groups.push(Vec::new());
                        groups.len() - 1
                    });
                    groups[id].push(variable);
                }
            }
        }
        for group in groups.iter().filter(|g| g.len() > 1) {
            let first = &group[0];
            let parent = &roots[first.frame][first.slot];
            let path = parent.scope.panel_path();
            let key = &parent
                .source
                .matrix_variables()
                .expect("Matrix")
                .variables()[first.index]
                .key;
            let label = format!(
                "shared Matrix variable {key:?} from frame index {}",
                first.frame
            );
            self.share_variable(roots, group, key, &label)
                .map_err(|e| e.at_panel(&label, &path))?;
        }
        Ok(())
    }

    fn share_variable(
        &mut self,
        roots: &mut [&mut [PlotRegistration<'_>]],
        group: &[Variable],
        key: &crate::data::RawKey,
        label: &str,
    ) -> Result<()> {
        let mut window = Window::default();
        let mut units = SharedUnit::default();
        let mut support = None;
        let mut targets = Vec::new();
        for member in group {
            crate::operation::check()?;
            let root = &roots[member.frame];
            let plot = &root[member.slot];
            let axis = plot.axes.matrix().expect("Matrix")[member.index]
                .as_ref()
                .expect("active variable");
            let PreparedFamily::Matrix(marks) = &plot.family else {
                unreachable!()
            };
            support = Some(union(
                support,
                marks.support[member.index].expect("active variable"),
            ));
            let format = plot.source.matrix_tick_formats().get(key);
            at_frame(
                member.frame,
                units.include(format.map(AsRef::as_ref), &plot.scope, label),
            )?;
            window.include(
                member.frame,
                axis.base_seed.expect("trained variable").pair(),
                axis.base_provenance == RangeProvenance::Configured,
            )?;
            for &(slot, side) in &member.children {
                let child = &root[slot];
                let (spec, _) = child.local_ticks(side);
                at_frame(
                    member.frame,
                    units.include(spec.format.as_deref(), &child.scope, label),
                )?;
                targets.push(FeedbackTarget {
                    frame: member.frame,
                    address: child.scope.address.clone(),
                    kind: DOMAIN[side],
                    unit: None,
                });
            }
        }
        // A margin computed for just one occurrence may be less than a
        // pixel on the pooled scale. Retain wider child extents as well.
        if window.explicit.is_none() {
            let bounds = crate::layout::continuous_auto_range(
                support.expect("nonempty variable group"),
                None,
            )?;
            window.include(group[0].frame, bounds, false)?;
        }
        let (lower, upper) = window.bounds();
        let seed = Some(DisplayExtent { lower, upper });
        // Native Matrix consumes automatic ink requests from either physical
        // direction. A configured measurement must never expand.
        let provenance = if window.explicit.is_some() {
            RangeProvenance::Configured
        } else {
            RangeProvenance::Automatic
        };
        if !targets.is_empty() && window.explicit.is_none() {
            targets.extend(group.iter().flat_map(|m| m.tracks.iter().cloned()));
            self.0.push(targets);
        }
        for member in group {
            let root = &mut roots[member.frame];
            let PreparedAxesOwner::Matrix { variables, .. } = &mut root[member.slot].axes else {
                unreachable!()
            };
            let axis = variables[member.index].as_mut().expect("active variable");
            axis.base_seed = seed;
            axis.base_provenance = provenance;
            for &(slot, side) in &member.children {
                let child = &mut root[slot];
                if let Some(ticks) = child.axes.axis(child.source, side).exact_ticks() {
                    at_frame(
                        member.frame,
                        Axis::validate_exact_ticks(&ticks, (lower, upper), label),
                    )?;
                }
                let source = &mut child.axes.sources_mut()[side];
                source.base_seed = seed;
                source.base_provenance = provenance;
            }
        }
        Ok(())
    }
}
