//! A Faceted cell owns its strip, local prose and outside guides. The grid
//! already reserves external axis gutters. Only the remaining scientific
//! rectangles participate in span allocation.
use super::{
    check_cancellation, checked, pixels, required, CanvasScope, FeedbackKind, FitKind,
    GridRequirement, PixelRect, TrackSpec,
};
use crate::layout::kernel::FeedbackRound;
use crate::layout::FacetSpace;
use crate::orchestrator::registration::PlotRegistration;
use crate::Result;

pub(super) fn local_space(
    root: CanvasScope<'_, '_>,
    index: usize,
    plot: &PlotRegistration<'_>,
) -> FacetSpace {
    let Some(facets) = &root.canvas().placements.facets else {
        return FacetSpace::Equal;
    };
    if facets.space != FacetSpace::Equal
        && root.canvas_guide_use(index, plot) == super::GuideUse::Local
    {
        facets.space
    } else {
        FacetSpace::Equal
    }
}

// A very short track must admit its guide even before the first measured
// bands exist. Local prose and strips are added outside this body floor.
pub(super) fn guide_minimum(
    mode: FacetSpace,
    plot: &PlotRegistration<'_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    hard: &mut (f64, f64),
) -> Result<()> {
    use crate::decorations::legend::Legend;
    let Some(guide) = crate::layout::interior::sizing::guided_preference(plot.source, Some(plot))?
    else {
        return Ok(());
    };
    if guide.horizontal() {
        // Horizontal sections wrap at the actual assigned width below.
        if mode.columns() {
            let slot = plot.local_guide_slot()?.expect("local guide");
            let placement =
                crate::decorations::legend::GuidePlacement::Outside { horizontal: true };
            let (minimum, _) = Legend::panel_intrinsics(&slot, placement, theme)?;
            hard.0 = hard.0.max(minimum.0);
        }
    } else {
        if mode.columns() {
            let widths = Legend::vertical_widths(&guide.descriptor, theme)?;
            hard.0 += widths.minimum + widths.outside_gap;
        }
        if mode.rows() {
            hard.1 = hard.1.max(guide.preference(theme)?.1);
        }
    }
    Ok(())
}

pub(super) fn reserve_horizontal_guide(
    root: CanvasScope<'_, '_>,
    index: usize,
    width: f64,
    child: &mut GridRequirement<'_>,
) -> Result<()> {
    let plot = root.canvas_plot(index).expect("occupied facet");
    if root.canvas_guide_use(index, plot) != super::GuideUse::Local {
        return Ok(());
    }
    let Some(guide) = crate::layout::interior::sizing::guided_preference(plot.source, Some(plot))?
        .filter(crate::layout::interior::sizing::GuidedPreference::horizontal)
    else {
        return Ok(());
    };
    let theme = &crate::text::TextRequestContext::new(&plot.appearance, root.request().text);
    let available = if plot.source.prose().iter().any(Option::is_some) {
        theme.root_inner_width(width)?
    } else {
        width
    };
    let scope = super::FitScope::new(&plot.scope.address, 0);
    let height = guide
        .at_width(available, theme, &scope)?
        .allocation_height();
    let extra = required(height + guide.gap(theme)?)?;
    child.hard = checked(i128::from(child.hard) + i128::from(extra))?;
    child.preferred = child.preferred.max(child.hard);
    Ok(())
}

pub(in crate::canvas) fn request_bands(
    mode: FacetSpace,
    cell: PixelRect,
    panel: PixelRect,
    owner: &crate::layout::ComponentAddress,
    round: &mut FeedbackRound,
) -> Result<()> {
    let mut bands = [0.; 4];
    if mode.columns() {
        bands[0] = (panel.x0 - cell.x0).max(0.);
        bands[1] = (cell.x1 - panel.x1).max(0.);
    }
    if mode.rows() {
        bands[2] = (panel.y0 - cell.y0).max(0.);
        bands[3] = (cell.y1 - panel.y1).max(0.);
    }
    if let Some(request) = round.request_insets(owner, owner, FeedbackKind::FacetBands, bands)? {
        round.miss(
            owner,
            FitKind::TrackOrResidual,
            &[Some(request)],
            "facet track requires measured panel decorations",
        )?;
    }
    Ok(())
}

// One axis per mounted level. All probes and guide trials in the same
// round use the same scientific windows, body floors and consumed bands.
// Width-dependent preferences still belong to each individual assignment.
#[derive(Default)]
pub(crate) struct FacetTrackCache([std::cell::RefCell<FacetAxis>; 2]);

#[derive(Default, Clone)]
pub(super) struct FacetAxis(Option<std::sync::Arc<AxisInputs>>);

struct AxisInputs {
    round: usize,
    tracks: Vec<TrackSpec>,
    bands: Vec<[i64; 2]>,
    cells: Vec<Cell>,
}

struct Cell {
    reserve: i64,
    trim: [i64; 2],
}

impl AxisInputs {
    fn measure(
        root: CanvasScope<'_, '_>,
        round: &FeedbackRound,
        side: usize,
        base: &[TrackSpec],
    ) -> Result<Self> {
        use crate::data::source::reserve_source;
        let kind = [
            FeedbackKind::AutomaticDomainX,
            FeedbackKind::AutomaticDomainY,
        ][side];
        let placements = &root.canvas().placements;
        let groups = root.canvas_topology().domains();
        let mut spans = crate::orchestrator::facets::SpanAxis::default();
        let mut tracks = Vec::new();
        reserve_source(&mut tracks, base.len())?;
        tracks.extend_from_slice(base);
        let mut bands = Vec::new();
        reserve_source(&mut bands, base.len())?;
        bands.resize(base.len(), [0_i64; 2]);
        let mut cells = Vec::new();
        reserve_source(&mut cells, placements.grid_len())?;
        for index in 0..placements.grid_len() {
            check_cancellation(index)?;
            let plot = root.canvas_plot(index).expect("occupied facet");
            let rect = placements.footprint(index).expect("occupied facet");
            let track = [rect.column, rect.row][side];
            let owner = &plot.scope.address;
            let feedback = round.feedback_domain(owner, kind);
            spans.include(&mut tracks[track], plot, side, Some(groups), feedback)?;
            let edges = round.insets_quanta(owner, FeedbackKind::FacetBands);
            let local = [edges[side * 2], edges[side * 2 + 1]];
            let reserve = checked(i128::from(local[0]) + i128::from(local[1]))?;
            cells.push(Cell {
                reserve,
                trim: local,
            });
            if reserve == 0 {
                continue;
            }
            for (edge, value) in bands[track].iter_mut().zip(local) {
                *edge = (*edge).max(value);
            }
            // Subtracting a measured legend or wrapped title from the
            // original cell minimum must never eat into the body floor.
            let theme =
                &crate::text::TextRequestContext::new(&plot.appearance, root.request().text);
            let body = crate::layout::interior::intrinsic_body_minimum_for_ranges(
                plot,
                root.plot_intrinsic(&plot.scope.id)?,
                &root.operation,
                theme,
                super::super::sizing::axis_inputs(root, plot, round, false)?
                    .map(|axes| axes.ranges),
            )?;
            let spec = &mut tracks[track];
            spec.min = spec.min.max(required([body.0, body.1][side])?);
            spec.preferred = spec.min;
        }
        // The track owns the maximum on each edge. Leave its unused
        // portion clear in cells with smaller local decorations.
        for (index, cell) in cells.iter_mut().enumerate() {
            check_cancellation(index)?;
            let rect = placements.footprint(index).expect("occupied facet");
            let track = [rect.column, rect.row][side];
            for (edge, maximum) in cell.trim.iter_mut().zip(bands[track]) {
                *edge = maximum - *edge;
            }
        }
        Ok(Self {
            round: round.ordinal(),
            tracks,
            bands,
            cells,
        })
    }
}

impl FacetAxis {
    pub(super) fn prepare(
        root: CanvasScope<'_, '_>,
        round: Option<&FeedbackRound>,
        side: usize,
        specs: &mut [TrackSpec],
        requests: &mut [GridRequirement<'_>],
    ) -> Result<Self> {
        let Some(facets) = &root.canvas().placements.facets else {
            return Ok(Self::default());
        };
        let axis = if [facets.space.columns(), facets.space.rows()][side] {
            Self::spans(root, round, side, specs, requests)?
        } else {
            Self::default()
        };
        // A retained strip spans the outer track, including any measured bands.
        for (index, &floor) in root.canvas_topology().crossings.floors[side]
            .iter()
            .enumerate()
        {
            check_cancellation(index)?;
            axis.reserve_strip(specs, index, floor)?;
        }
        Ok(axis)
    }

    pub(super) fn reserve_strip(
        &self,
        specs: &mut [TrackSpec],
        index: usize,
        floor: f64,
    ) -> Result<()> {
        let [a, b] = self.insets().map_or([0, 0], |edges| edges[index]);
        let spec = &mut specs[index];
        spec.min = spec.min.max(required(floor)? - a - b);
        spec.preferred = spec.preferred.max(spec.min);
        Ok(())
    }

    fn spans(
        root: CanvasScope<'_, '_>,
        round: Option<&FeedbackRound>,
        side: usize,
        specs: &mut [TrackSpec],
        requests: &mut [GridRequirement<'_>],
    ) -> Result<Self> {
        let round = round.expect("facet tracks consume their root round");
        let slot = &root.canvas_topology().facet_tracks.0[side];
        let mut cached = slot.borrow().clone();
        if cached
            .0
            .as_ref()
            .is_none_or(|inputs| inputs.round != round.ordinal())
        {
            cached.0 = Some(crate::data::source::source_arc(AxisInputs::measure(
                root, round, side, specs,
            )?)?);
            slot.replace(cached.clone());
        }
        let inputs = cached.0.as_ref().expect("measured axis");
        specs.copy_from_slice(&inputs.tracks);
        debug_assert_eq!(inputs.cells.len(), requests.len());
        for (cell, req) in inputs.cells.iter().zip(requests) {
            req.hard = (req.hard - cell.reserve).max(0);
            req.preferred = (req.preferred - cell.reserve).max(req.hard);
        }
        Ok(cached)
    }

    pub(super) fn insets(&self) -> Option<&[[i64; 2]]> {
        Some(&self.0.as_ref()?.bands)
    }

    pub(super) fn budget(&self) -> Result<[i64; 2]> {
        let sum = self
            .insets()
            .unwrap_or_default()
            .iter()
            .flatten()
            .map(|&v| i128::from(v))
            .sum();
        Ok([checked(sum)?, 0])
    }

    pub(super) fn restore(&self, sizes: &mut [i64]) -> Result<()> {
        for (size, &[a, b]) in sizes.iter_mut().zip(self.insets().unwrap_or_default()) {
            *size = checked(i128::from(*size) + i128::from(a) + i128::from(b))?;
        }
        Ok(())
    }

    pub(super) fn trim(&self, index: usize) -> [i64; 2] {
        self.0
            .as_ref()
            .map_or([0; 2], |inputs| inputs.cells[index].trim)
    }

    pub(super) fn inset(&self, index: usize, lo: &mut f64, hi: &mut f64) {
        let [a, b] = self.trim(index);
        *lo += pixels(a);
        *hi -= pixels(b);
    }
}
