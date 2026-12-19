//! Keep each root open while negotiating the common frame. Measurements use
//! that root's own text, palette, numeric, tick and custom-element caches.

use super::{at_frame, domains, FrameDomains, FrameLayout};
use crate::{
    font::canonical::OperationContext,
    layout::{
        kernel::{FeedbackKind, FeedbackRound, RootStages},
        ComponentAddress, MeasuredLayout, PanelPath, PixelRect, RootRequest, RootSize,
    },
    orchestrator::{
        self,
        plan::{MeasuredOwnedPlan, MeasuredRootContent},
        registration::{PlotRegistration, PreparedFamily},
        root::{Root, RootSource},
    },
    Error, Output, Result,
};
use std::collections::HashMap;

type Plan = MeasuredLayout<MeasuredOwnedPlan>;

pub(super) fn render(
    sources: &[RootSource<'_>],
    domains: FrameDomains,
    layout: FrameLayout,
) -> Result<Vec<Output>> {
    orchestrator::RenderStack::NativeRoot.check()?;
    let data = super::measurements::prepare(sources, domains)?;
    let roots = crate::data::source::collect_source(data.iter().map(|root| Ok(root.source())))?;
    render_measured(&roots, domains, layout)
}

/// All measurements, including interpolated points, are now in the effective
/// units of their panels. Train non-position channels before registration.
pub(super) fn render_measured(
    sources: &[RootSource<'_>],
    domains: FrameDomains,
    layout: FrameLayout,
) -> Result<Vec<Output>> {
    let fixed = layout == FrameLayout::Fixed;
    let common = if fixed {
        common_request(sources)?
    } else {
        None
    };
    let mut training = if domains == FrameDomains::Shared {
        domains::train(sources)?.into_iter()
    } else {
        Vec::new().into_iter()
    };
    let mut jobs = Vec::with_capacity(sources.len());
    let mut registered = Vec::with_capacity(sources.len());
    for (index, &source) in sources.iter().enumerate() {
        let mut resources = OperationContext::new();
        resources.frame = training.next().map(std::sync::Arc::new);
        let (job, root) = at_frame(
            index,
            RootStages::prepare(source.request(), resources, |stage| {
                orchestrator::RegisteredRoot::prepare(source, stage)
            }),
        )?;
        jobs.push(job);
        registered.push(root);
    }
    let axes = if fixed || domains == FrameDomains::Shared {
        let mut plots = registered
            .iter_mut()
            .map(orchestrator::RegisteredRoot::plots_mut)
            .collect::<Vec<_>>();
        matrix_tracks(&mut plots, fixed)?;
        (domains == FrameDomains::Shared)
            .then(|| domains::AxisGroups::prepare(&mut plots))
            .transpose()?
    } else {
        None
    };
    let roots = jobs
        .iter_mut()
        .zip(registered)
        .enumerate()
        .map(|(index, (job, root))| {
            at_frame(index, job.finish_preparation(|stage| root.finish(stage)))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut plans = Vec::with_capacity(sources.len());
    for (index, (job, root)) in jobs.iter_mut().zip(&roots).enumerate() {
        let request = common.map_or_else(|| root.source.request(), RootRequest::ExactSize);
        plans.push(at_frame(
            index,
            job.measure(request, |assigned, round| root.measure(assigned, round)),
        )?);
    }
    coordinate(&mut jobs, &roots, &mut plans, fixed, axes.as_ref())?;
    jobs.into_iter()
        .zip(roots)
        .zip(plans)
        .enumerate()
        .map(|(index, ((job, root), plan))| {
            at_frame(index, orchestrator::freeze_frame(job, root, plan))
        })
        .collect()
}

fn matrix_tracks(plots: &mut [&mut [PlotRegistration<'_>]], fixed: bool) -> Result<()> {
    let mut orders = HashMap::new();
    for (frame, root) in plots.iter_mut().enumerate() {
        for plot in root.iter_mut() {
            let PreparedFamily::Matrix(marks) = &mut plot.family else {
                continue;
            };
            let grid = plot.source.matrix_variables().expect("Matrix");
            let path = plot.scope.panel_path();
            if fixed {
                // A native density uses only a fraction of its cell for the
                // statistic. Aligning track edges cannot change that fraction.
                let columns =
                    grid.x_variables()[..grid.width()]
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            let density = plot.source.matrix_density(i).then(|| {
                                plot.appearance
                                    .marks
                                    .get_extents()
                                    .get_matrix_density_fraction()
                                    .as_f64()
                                    .to_bits()
                            });
                            (&v.key, density)
                        });
                let rows = grid
                    .y_variables()
                    .enumerate()
                    .map(|(i, v)| (&v.key, grid.row_width(i)));
                let order = (columns.collect::<Vec<_>>(), rows.collect::<Vec<_>>());
                let (first, previous) =
                    orders.entry(path.clone()).or_insert((frame, order.clone()));
                if *previous != order {
                    let message = format!(
                        "fixed Matrix layout requires the same occupied variable order and diagonal geometry as frame index {first}; use per-frame layout"
                    );
                    return at_frame(
                        frame,
                        Err(Error::Render(message.into()).at_panel("frame layout", &path)),
                    );
                }
            }
            let scope = crate::layout::fit::FitScope::new(&plot.scope.address, 0);
            let mut track = |variable, side, row, col| -> Result<()> {
                let ordinal = grid.cell_ordinal(row, col)?;
                let address = scope
                    .child(crate::layout::AddressRole::MatrixCell, ordinal)?
                    .address;
                marks.frame_tracks.push(crate::plots::matrix::FrameTrack {
                    variable,
                    side,
                    ordinal,
                    address,
                });
                Ok(())
            };
            for col in 0..grid.width() {
                track(col, 0, grid.rows().len() - 1, col)?;
            }
            for (row, &variable) in grid.rows().iter().enumerate() {
                track(variable, 1, row, 0)?;
            }
        }
    }
    Ok(())
}

fn common_request(sources: &[RootSource<'_>]) -> Result<Option<RootSize>> {
    let Some((owner, size)) = sources
        .iter()
        .enumerate()
        .find_map(|(i, source)| source.request().exact_size().map(|s| (i, s)))
    else {
        return Ok(None);
    };
    for (index, source) in sources.iter().enumerate() {
        at_frame(
            index,
            source
                .request()
                .validate_size(size)
                .map_err(|e| e.with_prefix(&format!("fixed frame size from frame index {owner}"))),
        )?;
    }
    Ok(Some(size))
}

fn shared_size(roots: &[Root<'_>], plans: &[Plan]) -> Result<RootSize> {
    if plans.iter().all(|plan| plan.size == plans[0].size) {
        return Ok(plans[0].size);
    }
    let mut width = 0.0_f64;
    let mut height = 0.0_f64;
    let mut limit = f64::INFINITY;
    let mut exact_height = None;
    for (root, plan) in roots.iter().zip(plans) {
        let (w, h) = plan.size.dimensions()?;
        width = width.max(w);
        height = height.max(h);
        match root.source.request() {
            RootRequest::MaxWidth(maximum) => limit = limit.min(f64::from(maximum)),
            RootRequest::ExactWidth(_) => limit = limit.min(w),
            RootRequest::ExactHeight(_) => exact_height = Some(h),
            _ => {}
        }
    }
    let size = RootSize::new(width.min(limit), exact_height.unwrap_or(height));
    for (index, root) in roots.iter().enumerate() {
        at_frame(index, root.source.request().validate_size(size))?;
    }
    Ok(size)
}

struct Panel {
    path: PanelPath,
    address: ComponentAddress,
    bounds: PixelRect,
    tracks: Vec<Track>,
}

fn panels(root: &Root<'_>, plan: &Plan) -> Result<Vec<Panel>> {
    let mut panels = Vec::new();
    let mut visit = |_: usize, plot: &crate::decorations::plan::MeasuredPlotPlan| {
        let registered = root.plot(&plot.plot_id)?;
        let mut tracks = Vec::new();
        if let PreparedFamily::Matrix(marks) = &registered.family {
            let crate::layout::interior::MarkPayload::Matrix(payload) =
                &plot.result.marks.as_ref().expect("measured Matrix").payload
            else {
                unreachable!()
            };
            for track in &marks.frame_tracks {
                let area = payload.child_area(track.ordinal);
                tracks.push(Track {
                    address: track.address.clone(),
                    side: track.side,
                    span: if track.side == 0 {
                        [area.x0, area.x1]
                    } else {
                        [area.y0, area.y1]
                    },
                });
            }
        }
        panels.push(Panel {
            tracks,
            path: plot.panel_path.clone(),
            address: registered.scope.address.clone(),
            bounds: plot.result.layout.projection.panel_box(),
        });
        Ok(())
    };
    match &plan.plan.content {
        MeasuredRootContent::Single { plot, .. } => visit(0, plot)?,
        MeasuredRootContent::Canvas(canvas) => canvas.visit_plots(&mut visit)?,
        MeasuredRootContent::Facets(grid) => {
            for plot in grid.plots() {
                visit(0, plot)?;
            }
        }
        MeasuredRootContent::Table(_) => {}
    }
    Ok(panels)
}

fn coordinate(
    jobs: &mut [RootStages],
    roots: &[Root<'_>],
    plans: &mut [Plan],
    fixed: bool,
    shared: Option<&domains::AxisGroups>,
) -> Result<()> {
    let size = fixed.then(|| shared_size(roots, plans)).transpose()?;
    for (index, plan) in plans.iter_mut().enumerate() {
        if let Some(size) = size.filter(|size| *size != plan.size) {
            *plan = at_frame(
                index,
                jobs[index].measure(RootRequest::ExactSize(size), |assigned, round| {
                    roots[index].measure(assigned, round)
                }),
            )?;
        }
    }
    loop {
        let mut rounds = jobs
            .iter()
            .map(RootStages::parent_feedback)
            .collect::<Result<Vec<_>>>()?;
        let mut changed = vec![false; jobs.len()];
        if let Some(axes) = shared {
            axes.share_feedback(&mut rounds, &mut changed)?;
        }
        if fixed {
            align(roots, plans, &mut rounds, &mut changed)?;
        }
        if !changed.contains(&true) {
            return Ok(());
        }
        for (index, round) in rounds.into_iter().enumerate() {
            if !changed[index] {
                continue;
            }
            let root = &roots[index];
            let job = &mut jobs[index];
            job.apply_parent_feedback(round);
            let assigned = size.map_or_else(|| root.source.request(), RootRequest::ExactSize);
            plans[index] = at_frame(
                index,
                job.measure(assigned, |assigned, round| root.measure(assigned, round)),
            )?;
        }
    }
}

// Additional space is a parent constraint. Reflow inside the measured root
// keeps axes, ink, component positions and frozen projections together.
fn align(
    roots: &[Root<'_>],
    plans: &[Plan],
    rounds: &mut [FeedbackRound],
    changed: &mut [bool],
) -> Result<()> {
    let mut common = HashMap::<PanelPath, PixelRect>::new();
    let mut measured = Vec::new();
    for (root, plan) in roots.iter().zip(plans) {
        let local = panels(root, plan)?;
        for panel in &local {
            let b = panel.bounds;
            let target = common.entry(panel.path.clone()).or_insert(b);
            target.x0 = target.x0.max(b.x0);
            target.x1 = target.x1.min(b.x1);
            target.y0 = target.y0.max(b.y0);
            target.y1 = target.y1.min(b.y1);
        }
        measured.push(local);
    }
    for (index, local) in measured.iter().enumerate() {
        let round = &mut rounds[index];
        for panel in local {
            let target = common[&panel.path];
            let b = panel.bounds;
            if target == b {
                continue;
            }
            if target.width() <= 0.0 || target.height() <= 0.0 {
                return at_frame(
                    index,
                    Err(Error::Render(
                        "fixed layout cannot align panel within the common frame".into(),
                    )
                    .at_panel("frame layout", &panel.path)),
                );
            }
            let extra = [
                target.x0 - b.x0,
                b.x1 - target.x1,
                target.y0 - b.y0,
                b.y1 - target.y1,
            ];
            let kind = FeedbackKind::SharedAlignment;
            let owner = &panel.address;
            let previous = round.insets(owner, kind);
            let reserve = std::array::from_fn(|i| previous[i] + extra[i]);
            changed[index] |= round.request_insets(owner, owner, kind, reserve)?.is_some();
        }
    }
    if !changed.contains(&true) {
        align_tracks(&measured, rounds, changed)?;
    }
    Ok(())
}

struct Track {
    address: ComponentAddress,
    span: [f64; 2],
    side: usize,
}

// Compare actual data areas only after parent alignment. Every cell in an
// occupied column or row uses that track's single measured span, including
// mounted children. Keep child decoration bands local to their own root.
fn align_tracks(
    measured: &[Vec<Panel>],
    rounds: &mut [FeedbackRound],
    changed: &mut [bool],
) -> Result<()> {
    let mut common = HashMap::new();
    for panels in measured {
        for panel in panels {
            for (i, track) in panel.tracks.iter().enumerate() {
                let span = common.entry((&panel.path, i)).or_insert(track.span);
                span[0] = span[0].max(track.span[0]);
                span[1] = span[1].min(track.span[1]);
            }
        }
    }
    for (frame, panels) in measured.iter().enumerate() {
        let round = &mut rounds[frame];
        for panel in panels {
            for (i, track) in panel.tracks.iter().enumerate() {
                let target = common[&(&panel.path, i)];
                let start = target[0] - track.span[0];
                let end = track.span[1] - target[1];
                if start <= 0. && end <= 0. {
                    continue;
                }
                if target[1] <= target[0] {
                    return at_frame(
                        frame,
                        Err(Error::Render(
                            "fixed Matrix layout has no common measurement area".into(),
                        )
                        .at_panel("frame layout", &panel.path)),
                    );
                }
                let address = &track.address;
                let kind = FeedbackKind::SharedAlignment;
                let mut reserve = round.insets(address, kind);
                reserve[2 * track.side] += start;
                reserve[2 * track.side + 1] += end;
                changed[frame] |= round
                    .request_insets(address, address, kind, reserve)?
                    .is_some();
            }
        }
    }
    Ok(())
}
