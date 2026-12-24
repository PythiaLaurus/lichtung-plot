//! `lichtung-plot::plots::marginal` — marginal plot.
//!
//! Visual composite: a central scatter of `(x, y)` with
//! marginal KDE curves on the top (x) and right (y).
//! This is the standard "marginal plot" idiom in
//! seaborn (`sns.jointplot`) and ggplot2 (`ggmarginal`).
//!
//! Supports explicit graphical grouping with independent hue color and legend identity.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::redundant_closure_for_method_calls,
    clippy::unnecessary_cast
)]

use std::sync::Arc;

use crate::alpha::{
    marks::{
        fill_ink_outset, fill_style, point_ink, push_point, require_aligned_points,
        ObservationAlpha,
    },
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::builder::PlotDescription;
use crate::decorations::legend::source::{FillRole, PointRole};
use crate::decorations::legend::GuideSourceKey;
use crate::layout::fit::PlanError;
use crate::layout::{self, AuthoredAxisSpec, PixelRect};
use crate::orchestrator::assignment::AxisPairScope;
use crate::orchestrator::registration::{
    AxisSlot, AxisSourceWitness, AxisSpace, DisplayExtent, PlotOccurrenceId, PreparedAxesOwner,
    PreparedAxisSource,
};
use crate::render::backend::{with_clip, Backend, FillStyle, Point2D};
use crate::spec::{PlotMeasureContext, PlotRenderResult};
use crate::theme::{AccentColors, CategoryColors};
use crate::Error;
#[cfg(test)]
use crate::Plot;

mod measurements;
mod mount;
pub(crate) use mount::{MarginalStrip, StripPanel};
pub(crate) mod result;

const MARGINAL_KDE_CUT: f64 = 3.0;
const MARGINAL_KDE_GRID_POINTS: usize = 256;
const MARGINAL_KDE_REGION_GRID_POINTS: usize = 80;
const MARGINAL_KDE_VISIBLE_FRACTION: f64 = 0.02;
const MARGINAL_DATA_MARGIN_FRACTION: f64 = 0.06;

/// One graphical group's data and optional color identity.
#[derive(Debug)]
struct HueGroup {
    identity: crate::data::CollectivePair,
    collapsed: bool,
    x: Vec<f64>,
    y: Vec<f64>,
    // KDE membership exists independently of the optional native points.
    density_slots: Vec<usize>,
    alphas: Arc<Vec<ObservationAlpha>>,
    member_rows: Option<Arc<crate::data::SourceRows>>,
    fill_alpha: Option<ResolvedAlpha>,
    bandwidths: [Option<f64>; 2],
}

impl HueGroup {
    fn samples(&self, side: usize) -> &[f64] {
        if side == 0 {
            &self.x
        } else {
            &self.y
        }
    }

    fn distribution(&self, side: usize) -> (&[f64], f64) {
        (
            self.samples(side),
            self.bandwidths[side].expect("prepared marginal bandwidth"),
        )
    }
}

#[derive(Debug)]
pub(crate) struct PreparedMarginal {
    measures: [measurements::StripMeasure; 2],
    groups: Vec<HueGroup>,
    curves: MarginalCurves,
    pub(crate) reversed: [bool; 2],
    pub(crate) strip_minima: [std::sync::OnceLock<(f64, f64)>; 3],
}

impl PreparedMarginal {
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let point = chart.legend_point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_marginal(),
        );
        let fill = theme
            .marks
            .get_fills()
            .get_densities()
            .get_marginal_density();
        for group in &self.groups {
            for &alpha in group.alphas.iter() {
                guide.point(AlphaGlyphRole::Primary, alpha, point.clone(), false)?;
            }
            if group.density_slots.is_empty() {
                continue;
            }
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Series,
                AlphaUnit::series(chart, Some(&group.identity))?,
                group.fill_alpha,
                fill.backend_style((0, 0, 0)),
                fill.get_outline()
                    .is_some_and(|outline| outline.mapped_width().is_some()),
            )?;
        }
        Ok(())
    }

    pub(crate) fn checked_primary_mark_count(&self) -> Result<u128, Error> {
        let mut count = 0_u128;
        for group in &self.groups {
            count = count
                .checked_add(group.alphas.len() as u128)
                .ok_or_else(|| Error::Render("Marginal mark count overflow".into()))?;
        }
        Ok(count)
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<(std::sync::Arc<CategoryColors>, AccentColors), Error> {
        let colors = binding.resolve(binding.values(), theme, resources)?;
        let accents = AccentColors::resolve(
            theme.marks.get_accents(),
            usize::from(self.groups.iter().any(|group| group.identity.hue.is_none())),
        )?;
        Ok((colors, accents))
    }

    fn group_color(
        group: &HueGroup,
        colors: &CategoryColors,
        accents: &AccentColors,
    ) -> Result<(u8, u8, u8), Error> {
        if let Some(hue) = &group.identity.hue {
            colors.color(hue)
        } else {
            accents.color(0)
        }
    }

    pub(crate) fn hue_levels(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .filter_map(|group| group.identity.hue.as_deref())
    }

    pub(crate) fn guide_entries(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let (colors, accents) = self.resolved_colors(binding, theme, operation)?;
        self.guide_entries_with_colors(chart, theme, &colors, &accents)
    }

    fn guide_entries_with_colors(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,

        colors: &CategoryColors,
        accents: &AccentColors,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let mut entries = Vec::new();
        crate::data::source::reserve_source(&mut entries, self.groups.len())?;
        for group in &self.groups {
            if group.identity.hue.is_none() {
                continue;
            }
            let color = Self::group_color(group, colors, accents)?;
            let mut entry = GuideSourceKey::collective(
                chart.collective_legend_identity(&group.identity)?,
                chart,
                false,
            )?;
            if !group.alphas.is_empty() {
                entry = entry.with_point(
                    chart.legend_point_style(
                        theme,
                        color,
                        theme.marks.get_points().get_radii().get_marginal(),
                    ),
                    PointRole::Primary,
                );
            }
            if !group.density_slots.is_empty() {
                entry = entry.with_fill(
                    theme
                        .marks
                        .get_fills()
                        .get_densities()
                        .get_marginal_density(),
                    color,
                    FillRole::MarginalDensity,
                );
            }
            entries.push(entry);
        }
        Ok(entries)
    }
}

/// The common span has to fit the actual central scientific area and
/// the measurement dimension of each mounted strip.
fn central_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Marginal(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("marginal intrinsic requires prepared groups".into()))?;
    let mut central =
        if let Some(&minimum) = prepared.strip_minima[MarginalStrip::Joint.slot()].get() {
            minimum
        } else {
            crate::orchestrator::root::coordinate_intrinsic(
                intrinsic,
                &crate::orchestrator::root::intrinsic_inputs(registered, theme, operation)?,
            )?
            .minimum(crate::orchestrator::registration::axis_tick_labels_visible(
                registered, 1,
            ))
        };

    for group in &prepared.groups {
        if group.alphas.is_empty() {
            continue;
        }
        let style = chart.point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_marginal(),
        );
        require_aligned_points(group.x.len(), group.alphas.len())?;
        if let Some(ink) = point_ink(
            &style,
            group
                .x
                .iter()
                .zip(&group.y)
                .zip(group.alphas.iter())
                .map(|((&x, &y), &alpha)| (x, y, alpha)),
        )? {
            let (x, y) = ink.dimensions();
            central.0 = central.0.max(x);
            central.1 = central.1.max(y);
        }
    }
    if let Some(&(width, _)) = prepared.strip_minima[0].get() {
        central.0 = central.0.max(width);
    }
    if let Some(&(_, height)) = prepared.strip_minima[1].get() {
        central.1 = central.1.max(height);
    }
    Ok(central)
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let central = central_minimum(chart, registered, intrinsic, operation, theme)?;
    let (out_x, out_y) = density_ink(registered, theme)?;
    // Each filled KDE strip has a positive extent even when its paint is
    // transparent. Its stroke is measured by the same canonical geometry as
    // selection, not inferred from the nominal line width.
    Ok((
        central.0
            + theme.marginal_gaps()?.column
            + strip_minimum(registered, MarginalStrip::Right, out_x),
        central.1
            + theme.marginal_gaps()?.row
            + strip_minimum(registered, MarginalStrip::Top, out_y),
    ))
}

fn density_ink(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Marginal(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Marginal density ink requires prepared groups".into()))?;
    fill_ink_outset(
        &theme
            .marks
            .get_fills()
            .get_densities()
            .get_marginal_density()
            .backend_style((0, 0, 0)),
        prepared.groups.iter().map(|group| group.fill_alpha),
    )
}

fn strip_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    strip: MarginalStrip,
    outset: f64,
) -> f64 {
    if let Some(crate::orchestrator::registration::FamilyRef::Marginal(marks)) =
        registered.map(|r| r.family.as_ref())
    {
        if let Some(&(width, height)) = marks.strip_minima[strip.slot()].get() {
            return match strip {
                MarginalStrip::Top => height,
                MarginalStrip::Right => width,
                MarginalStrip::Joint => unreachable!("Joint has two dimensions"),
            };
        }
    }
    (2. * outset).max(1. / 1024.)
}

#[derive(Debug, Default)]
struct MarginalCurves {
    x_grid: Vec<f64>,
    y_grid: Vec<f64>,
    x_densities: Vec<Vec<f64>>,
    y_densities: Vec<Vec<f64>>,
}

impl MarginalCurves {
    fn region(&self, side: usize) -> (&[f64], &[Vec<f64>]) {
        if side == 0 {
            (&self.x_grid, &self.x_densities)
        } else {
            (&self.y_grid, &self.y_densities)
        }
    }
}

fn display_maximum(densities: &[Vec<f64>]) -> f64 {
    densities
        .iter()
        .flat_map(|density| crate::stats::distribution::closed_density(density))
        .fold(0.0_f64, f64::max)
}

#[derive(Debug)]
struct MarginalGroupPayload {
    first_slot: usize,
    point_batches: Vec<(Vec<Point2D>, crate::render::backend::PointStyle)>,
    rows: Arc<Vec<ObservationAlpha>>,
    member_rows: Option<Arc<crate::data::SourceRows>>,
    polygons: [Vec<Point2D>; 2],
    fill: FillStyle,
}

#[derive(Debug)]
struct MarginalRegionProjection {
    address: crate::layout::ComponentAddress,
    projection: layout::Projection,
}

fn measure_linked_panel(
    panel: PixelRect,
    ranges: [(f64, f64); 2],
    role: layout::AddressRole,
    reversed: [bool; 2],
    context: &PlotMeasureContext<'_, '_>,
) -> Result<MarginalRegionProjection, crate::layout::fit::PlanError> {
    if ![panel.x0, panel.x1, panel.y0, panel.y1]
        .into_iter()
        .all(f64::is_finite)
        || ranges
            .iter()
            .any(|range| !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1)
    {
        return Err(Error::Render(
            "Marginal linked subpanel assignment/domain is not finite and ordered".into(),
        )
        .into());
    }

    let address = context.fit_scope().address.child(role, 0)?;
    if panel.width() <= 0.0 || panel.height() <= 0.0 {
        return Err(crate::layout::fit::FitScope::new(&address, 0)
            .failure(
                crate::layout::fit::FitKind::AssignedChild,
                "Marginal linked subpanel has no positive assigned extent",
            )
            .into());
    }
    // Strip amplitudes have their own direction. Only measurement axes
    // inherit Joint's physical mapping, including its rounding of positions.
    let x_reversed = role != layout::AddressRole::MarginalRight && reversed[0];
    let y_reversed = role != layout::AddressRole::MarginalTop && reversed[1];
    let projection = layout::Projection::new(ranges[0], ranges[1], panel.as_tuple())
        .with_axis_transforms(
            crate::coordinates::AxisScale::Linear,
            crate::coordinates::AxisScale::Linear,
            x_reversed,
            y_reversed,
            Vec::new(),
            Vec::new(),
            crate::coordinates::Aspect::Auto,
        )?;
    Ok(MarginalRegionProjection {
        address,
        projection,
    })
}

#[derive(Debug)]
enum StripTrack {
    Native(MarginalRegionProjection),
    Mounted(PixelRect),
}

#[derive(Debug)]
pub(crate) struct MarginalPayload {
    tracks: [StripTrack; 3],
    ticks: Vec<[Point2D; 2]>,
    tick_style: Option<crate::render::backend::LineStyle>,
    groups: Vec<MarginalGroupPayload>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl MarginalPayload {
    pub(crate) fn mounted_track(&self, strip: MarginalStrip) -> Result<PixelRect, Error> {
        match self.tracks[strip.slot()] {
            StripTrack::Mounted(track) => Ok(track),
            StripTrack::Native(_) => Err(Error::Render("mounted region has a native track".into())),
        }
    }

    fn native_panels(
        &self,
    ) -> impl Iterator<Item = (layout::MarginalRegion, &MarginalRegionProjection)> {
        MarginalStrip::ALL
            .into_iter()
            .zip(&self.tracks)
            .filter_map(|(strip, track)| match track {
                StripTrack::Native(panel) => Some((strip.region(), panel)),
                StripTrack::Mounted(_) => None,
            })
    }

    pub(crate) fn layout_regions(
        &self,
    ) -> impl Iterator<Item = (layout::MarginalRegion, PixelRect)> + '_ {
        self.native_panels()
            .map(|(region, p)| (region, p.projection.panel_box()))
    }

    pub(crate) fn region_projections(
        &self,
    ) -> impl Iterator<Item = (layout::MarginalRegion, &layout::Projection)> + '_ {
        self.native_panels()
            .map(|(region, p)| (region, &p.projection))
    }

    pub(crate) fn observe_subpanels(
        &self,
        round: &mut layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        for (_, panel) in self.native_panels() {
            round.begin_owner(&panel.address)?;
            round.observe_box(panel.projection.panel_box())?;
            let ranges = [panel.projection.x_range(), panel.projection.y_range()];
            for (lower, upper) in ranges {
                round.observe_number(lower)?;
                round.observe_number(upper)?;
            }
        }
        let StripTrack::Native(panel) = &self.tracks[MarginalStrip::Joint.slot()] else {
            return Ok(());
        };
        round.begin_owner(&panel.address)?;
        for group in &self.groups {
            for row in group.rows.iter() {
                round.observe_count(row.source_row)?;
            }
        }
        Ok(())
    }

    pub(crate) fn draw(
        &self,
        owner: &layout::PanelPath,
        source: &PlotDescription,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::{drawn_store::ScatterPointMeta, ElementRole};
        use crate::{
            elements::LayerSlot,
            layout::{MarginalRegion, PaintRole},
            render::backend::with_paint,
        };
        if let Some(style) = &self.tick_style {
            with_mark_tag(backend, &PrimaryMarkTag::chrome(), |backend| {
                with_paint(backend, owner, PaintRole::Axes, None, |backend| {
                    for tick in &self.ticks {
                        backend.draw_line(tick, style)?;
                    }
                    Ok(())
                })
            })?;
        }
        let [joint, top, right] = [
            MarginalRegion::Joint,
            MarginalRegion::Top,
            MarginalRegion::Right,
        ]
        .map(|region| owner.clone().marginal(region));
        let crate::input::PlotInput::Marginal { x, y } = source.input_ref() else {
            unreachable!("registered Marginal")
        };
        for group in &self.groups {
            let key = crate::elements::ops::primary_row_group_key(source, group.first_slot);
            if let StripTrack::Native(panel) = &self.tracks[MarginalStrip::Joint.slot()] {
                with_paint(
                    backend,
                    &joint,
                    PaintRole::Primary,
                    Some(LayerSlot::Primary),
                    |backend| {
                        with_clip(backend, panel.projection.panel_box(), |backend| {
                            with_mark_tag(
                                backend,
                                &PrimaryMarkTag::role(ElementRole::Point)
                                    .with_panel(joint.clone())
                                    .with_group(key.clone()),
                                |b| {
                                    let mut rows = group.rows.iter();
                                    for (points, style) in &group.point_batches {
                                        let members = crate::data::source::collect_source(
                                            rows.by_ref().take(points.len()).map(|row| {
                                                Ok(ScatterPointMeta::paired(source, x, y, row.slot))
                                            }),
                                        )?;
                                        b.draw_scatter_tagged(points, style, &members)?;
                                    }
                                    Ok(())
                                },
                            )
                        })
                    },
                )?;
            }
            for (side, path) in [&top, &right].into_iter().enumerate() {
                let StripTrack::Native(panel) = &self.tracks[side] else {
                    continue;
                };
                with_paint(
                    backend,
                    path,
                    PaintRole::Primary,
                    Some(LayerSlot::Primary),
                    |backend| {
                        with_clip(backend, panel.projection.panel_box(), |backend| {
                            let mut tag = PrimaryMarkTag::role(ElementRole::DensityFill)
                                .with_panel(path.clone())
                                .with_group(key.clone());
                            tag.member_rows.clone_from(&group.member_rows);
                            with_mark_tag(backend, &tag, |b| {
                                b.draw_polygon(&group.polygons[side], &group.fill)
                            })
                        })
                    },
                )?;
            }
        }
        Ok(())
    }
}

pub(crate) fn natural_body_preference(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let central = central_minimum(chart, registered, intrinsic, operation, theme)?;
    let gaps = theme.marginal_gaps()?;
    let ink = density_ink(registered, theme)?;
    let preference = layout::interior::preference::mark_preference(
        registered.expect("prepared Marginal preference"),
        crate::builder::RootFrameDomainInput::Prepared,
        theme,
        central,
    )?;
    let width = preference.body_quanta.0 as f64 / 1024.0;
    let height = preference.body_quanta.1 as f64 / 1024.0;
    let quarter = |value: i64| -> Result<f64, Error> {
        let quanta = i64::try_from((i128::from(value) + 3) / 4)
            .map_err(|_| Error::Render("Marginal quarter preference overflowed".into()))?;
        Ok(quanta as f64 / 1024.0)
    };
    Ok((
        width
            + quarter(preference.body_quanta.0)?.max(strip_minimum(
                registered,
                MarginalStrip::Right,
                ink.0,
            ))
            + gaps.column,
        height
            + quarter(preference.body_quanta.1)?.max(strip_minimum(
                registered,
                MarginalStrip::Top,
                ink.1,
            ))
            + gaps.row,
    ))
}

pub(crate) fn natural_body_height(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
) -> Result<f64, Error> {
    let gaps = theme.marginal_gaps()?;
    let central_hard = central_minimum(chart, registered, intrinsic, operation, theme)?;
    let ink = density_ink(registered, theme)?;
    let right_hard = strip_minimum(registered, MarginalStrip::Right, ink.0);
    let top_hard = strip_minimum(registered, MarginalStrip::Top, ink.1);
    let preference = layout::interior::preference::mark_preference(
        registered.expect("prepared Marginal preference"),
        crate::builder::RootFrameDomainInput::Prepared,
        theme,
        central_hard,
    )?;
    let track = |min: f64, preferred: i64| -> Result<_, Error> {
        let min = layout::kernel::ceil_spatial_quanta(min)?;
        Ok(layout::kernel::TrackSpec {
            min,
            preferred: preferred.max(min),
            max: None,
            flexible: true,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        })
    };
    let quarter = i64::try_from((i128::from(preference.body_quanta.0) + 3) / 4)
        .map_err(|_| Error::Render("Marginal quarter width overflowed".into()))?;

    let columns = layout::interior::tracks::assign(
        &[
            track(central_hard.0, preference.body_quanta.0)?,
            track(right_hard, quarter)?,
        ],
        (0.0, width),
        gaps.column,
        false,
        &layout::fit::FitScope::root(),
    )
    .map_err(layout::fit::PlanError::into_error)?;
    let central_width = columns[0].1 - columns[0].0;
    let quarter_height = i64::try_from((i128::from(preference.body_quanta.1) + 3) / 4)
        .map_err(|_| Error::Render("Marginal quarter height overflowed".into()))?;
    let top = (quarter_height as f64 / 1024.0).max(top_hard);
    Ok(central_hard
        .1
        .max(3.0 * central_width / 4.0)
        .max(preference.density_side)
        + top
        + gaps.row)
}

pub(crate) struct LinkedRegions {
    pub(crate) joint: PixelRect,
    top: PixelRect,
    right: PixelRect,
    ink: (f64, f64),
}

/// Split off the two density strips before choosing the common tick span.
/// This is also the allocation consumed by the selected central projection.
#[expect(
    clippy::too_many_arguments,
    reason = "the same assignment including measured Joint chrome is used by shared ticks and final layout"
)]
pub(crate) fn linked_regions(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    outer: PixelRect,
    joint_bands: [f64; 4],
    domains: crate::builder::RootFrameDomainInput<'_>,
    scope: &layout::fit::FitScope,
) -> Result<LinkedRegions, PlanError> {
    let [left, right, bottom, top] = joint_bands;
    let outer = PixelRect::new(
        outer.x0 + left,
        outer.x1 - right,
        outer.y0 + bottom,
        outer.y1 - top,
    );
    let gaps = theme.marginal_gaps()?;
    let central_hard = central_minimum(
        registered.source,
        Some(registered),
        intrinsic,
        operation,
        theme,
    )?;
    let ink = density_ink(Some(registered), theme)?;
    let right_hard = strip_minimum(Some(registered), MarginalStrip::Right, ink.0);
    let top_hard = strip_minimum(Some(registered), MarginalStrip::Top, ink.1);
    if outer.width() < central_hard.0 + gaps.column + right_hard
        || outer.height() < central_hard.1 + gaps.row + top_hard
    {
        return Err(scope.failure(
            crate::layout::fit::FitKind::SpecializedGeometry,
            "Marginal linked tracks leave less than the prepared minimum for their scientific areas",
        ).into());
    }
    let preference =
        layout::interior::preference::mark_preference(registered, domains, theme, central_hard)?;
    let track = |min: f64, preferred: i64| -> Result<_, Error> {
        let min = layout::kernel::ceil_spatial_quanta(min)?;
        Ok(layout::kernel::TrackSpec {
            min,
            preferred: preferred.max(min),
            max: None,
            flexible: true,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        })
    };
    let quarter = |value: i64| -> Result<i64, Error> {
        i64::try_from((i128::from(value) + 3) / 4)
            .map_err(|_| Error::Render("Marginal quarter preference overflow".into()))
    };
    let columns = layout::interior::tracks::assign(
        &[
            track(central_hard.0, preference.body_quanta.0)?,
            track(right_hard, quarter(preference.body_quanta.0)?)?,
        ],
        (outer.x0, outer.x1),
        gaps.column,
        false,
        scope,
    )?;
    let rows = layout::interior::tracks::assign(
        &[
            track(top_hard, quarter(preference.body_quanta.1)?)?,
            track(central_hard.1, preference.body_quanta.1)?,
        ],
        (outer.y0, outer.y1),
        gaps.row,
        true,
        scope,
    )?;
    let (central_x0, central_x1) = columns[0];
    let (central_y0, central_y1) = rows[1];
    let (top_y0, top_y1) = (rows[0].0 + top, rows[0].1 + top);
    let (right_x0, right_x1) = (columns[1].0 + right, columns[1].1 + right);

    Ok(LinkedRegions {
        joint: PixelRect::new(central_x0, central_x1, central_y0, central_y1),
        top: PixelRect::new(central_x0, central_x1, top_y0, top_y1),
        right: PixelRect::new(right_x0, right_x1, central_y0, central_y1),
        ink,
    })
}

pub(crate) fn measure(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<PlotRenderResult, crate::layout::fit::PlanError> {
    let theme = request;
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Marginal(marks) => Some(marks),
        _ => None,
    })
    .ok_or_else(|| Error::Render("marginal requires root-prepared semantics".into()))?;
    let groups = &prepared.groups;
    let registered = context.registered;
    let base_ranges = registered.axes.ranges();
    theme.text.prepared_font_environment()?;
    let data = context.data()?;

    let LinkedRegions {
        joint: central_panel,
        top: top_panel,
        right: right_panel,
        ink,
    } = linked_regions(
        registered,
        context.intrinsic(),
        context.operation,
        theme,
        context.assignment.local.body,
        context.assignment.local.joint_bands(),
        crate::builder::RootFrameDomainInput::Selected(context.assignment.local),
        context.fit_scope(),
    )?;
    let (central_x0, central_x1, central_y0, central_y1) = central_panel.as_tuple();
    let (top_y0, right_x0) = (top_panel.y0, right_panel.x0);

    // --- Data ranges ---
    let (x_low, x_high) = context.axis_range(layout::AxisSide::Bottom)?;
    let (y_low, y_high) = context.axis_range(layout::AxisSide::Left)?;
    let ranges = [(x_low, x_high), (y_low, y_high)];
    // Automatic clearance expands the projection around the retained density
    // source. Regenerating endpoints on each expanded boundary would recreate
    // the same clipped outline and could never discharge that feedback.
    let curves = &prepared.curves;
    let native = MarginalStrip::DENSITIES.map(|s| chart.payload.strips[s.slot()].is_none());
    let native_joint = chart.payload.joint_panel().is_none();

    let joint = measure_linked_panel(
        central_panel,
        ranges,
        layout::AddressRole::MarginalCentral,
        prepared.reversed,
        context,
    )?;
    let projection = joint.projection.clone();
    let assigned = context
        .axis_pair(crate::orchestrator::assignment::AxisPairScope::MarginalCentral)?
        .axes;
    let (x_axis, y_axis) = if native_joint {
        let labels = [
            registered.axes.copy_label(0)?,
            registered.axes.copy_label(1)?,
        ];
        let specs = [chart.x_axis_spec(), chart.y_axis_spec()];
        let numeric = registered.axis_numeric_binding(context.operation)?;
        let ticks = [layout::AxisSide::Bottom, layout::AxisSide::Left].map(|side| {
            let index = usize::from(side == layout::AxisSide::Left);
            assigned[index].layout_ticks(
                context.registered,
                &projection,
                side,
                theme,
                context.fit_scope(),
                numeric,
            )
        });
        let [x_ticks, y_ticks] = ticks;
        // Both siblings run before the original later-fatal/least-fit decision.
        let (x_ticks, y_ticks) = match (x_ticks, y_ticks) {
            (Err(error @ PlanError::Fatal(_)), _)
            | (_, Err(error @ PlanError::Fatal(_)))
            | (Err(error), Ok(_))
            | (Ok(_), Err(error)) => return Err(error),
            (Err(PlanError::Fit(x)), Err(PlanError::Fit(y))) => {
                return Err(PlanError::Fit(if x.reason <= y.reason { x } else { y }));
            }
            (Ok(x), Ok(y)) => (x, y),
        };
        let make_axis =
            |spec: &AuthoredAxisSpec, label, ticks: layout::NumericTickPlan| layout::Axis {
                label,
                ticks: ticks.ticks,
                minor_ticks: Vec::new(),
                minor_numeric: None,
                tick_labels_visible: true,
                category_labels: spec.category_labels.clone(),
                explicit_ticks: ticks.source == layout::TickSource::EXACT,
                assigned_tick_width: None,
                assigned_cells: None,
                source: ticks.source,
                numeric: ticks.numeric,
                temporal_context: ticks.temporal_context,
            };
        let [x_label, y_label] = labels;
        let x_axis = make_axis(specs[0], x_label, x_ticks);
        let y_axis = make_axis(specs[1], y_label, y_ticks);
        (x_axis, y_axis)
    } else {
        (layout::Axis::empty(), layout::Axis::empty())
    };
    let layout = layout::Layout {
        projection,
        x_axis,
        y_axis,
    };

    let proj = &layout.projection;

    // --- Tick marks on marginal panels (no labels, matching seaborn) ---
    let tick_len = theme
        .axes
        .ticks
        .as_ref()
        .map_or(0.0, |appearance| f64::from(appearance.length));
    let tick_style = theme
        .axes
        .ticks
        .as_ref()
        .map(|appearance| appearance.stroke.backend_style());

    // Top KDE panel: x-axis ticks along the bottom edge (y = top_y0).
    // Positions match the central scatter's x-axis ticks.
    let mut ticks = Vec::new();
    crate::data::source::reserve_source(
        &mut ticks,
        layout.x_axis.ticks.len() + layout.y_axis.ticks.len(),
    )?;
    if tick_style.is_some() {
        if native[0] {
            for tick in &layout.x_axis.ticks {
                let (x_px, _) = proj.project(tick.position, y_low);
                if x_px >= central_x0 && x_px <= central_x1 {
                    ticks.push([
                        Point2D::new(x_px, top_y0),
                        Point2D::new(x_px, top_y0 - tick_len),
                    ]);
                }
            }
        }
        // Right KDE panel: y-axis ticks along the left edge (x = right_x0).
        // Positions match the central scatter's y-axis ticks.
        if native[1] {
            for tick in &layout.y_axis.ticks {
                let (_, y_px) = proj.project(x_low, tick.position);
                if y_px >= central_y0 && y_px <= central_y1 {
                    ticks.push([
                        Point2D::new(right_x0, y_px),
                        Point2D::new(right_x0 - tick_len, y_px),
                    ]);
                }
            }
        }
    }
    let maxima = [0, 1].map(|side| display_maximum(curves.region(side).1));
    let tracks = [top_panel, right_panel];
    let mut panels = [None, None];
    for strip in MarginalStrip::DENSITIES {
        let side = strip.slot();
        if !native[side] {
            continue;
        }
        if !maxima[side].is_finite() || maxima[side] <= 0. {
            return Err(context
                .fit_scope()
                .failure(
                    layout::fit::FitKind::SpecializedGeometry,
                    "marginal KDE has no positive representable density in a required linked strip",
                )
                .into());
        }
        let (scope, role) = match strip {
            MarginalStrip::Top => (AxisPairScope::MarginalTop, layout::AddressRole::MarginalTop),
            MarginalStrip::Joint => unreachable!("Joint has no density axis"),
            MarginalStrip::Right => (
                AxisPairScope::MarginalRight,
                layout::AddressRole::MarginalRight,
            ),
        };
        let mut window = ranges;
        window[1 - side] = context.axis_pair(scope)?.axes[1 - side]
            .domain
            .extent
            .pair();
        panels[side] = Some(measure_linked_panel(
            tracks[side],
            window,
            role,
            prepared.reversed,
            context,
        )?);
    }
    let mut selected = Vec::new();
    crate::data::source::reserve_source(&mut selected, groups.len())?;
    let (colors, accents) = prepared.resolved_colors(
        registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        theme,
        data.source_resources(),
    )?;
    let mut source = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    let mut point_bounds: Option<crate::render::geometry::GeometryBox> = None;
    for (gi, group) in groups.iter().enumerate() {
        let color = PreparedMarginal::group_color(group, &colors, &accents)?;
        let mut point_batches = Vec::new();
        if native_joint {
            let point_style = chart.point_style(
                theme,
                color,
                theme.marks.get_points().get_radii().get_marginal(),
            );
            require_aligned_points(group.x.len(), group.alphas.len())?;
            if let Some(ink) = point_ink(
                &point_style,
                group
                    .x
                    .iter()
                    .zip(&group.y)
                    .zip(group.alphas.iter())
                    .map(|((&x, &y), &alpha)| (x, y, alpha)),
            )? {
                point_bounds =
                    Some(point_bounds.map_or(ink.bounds, |previous| previous.union(ink.bounds)));
                for (source, range) in source.iter_mut().zip(ink.ranges) {
                    source.0 = source.0.min(range.0);
                    source.1 = source.1.max(range.1);
                }
            }
            for ((&x, &y), &alpha) in group.x.iter().zip(&group.y).zip(group.alphas.iter()) {
                let (x, y) = joint.projection.project(x, y);
                push_point(
                    &mut point_batches,
                    Point2D::new(x, y),
                    alpha.point(point_style.clone()),
                )?;
            }
        }
        let fraction = theme
            .marks
            .get_extents()
            .get_marginal_density_fraction()
            .as_f64();
        let strip_polygon = |panel: &MarginalRegionProjection,
                             side: usize,
                             baseline,
                             span: f64,
                             maximum|
         -> Result<_, PlanError> {
            if span <= 0.0 {
                return Err(context
                    .fit_scope()
                    .failure(
                        layout::fit::FitKind::SpecializedGeometry,
                        "Marginal density outline reserve leaves no representable strip",
                    )
                    .into());
            }
            let (grid, densities) = curves.region(side);
            // The measurement coordinate already uses the panel's spatial
            // quantum. Project the independent strip amplitude at the same
            // precision before deciding whether it adds a vertex.
            let mut polygon = Vec::new();
            crate::data::source::reserve_source(&mut polygon, grid.len())?;
            let display = crate::stats::distribution::closed_density(&densities[gi]);
            for (&coordinate, height) in grid.iter().zip(display) {
                let amplitude = baseline + height / maximum * fraction * span;
                let amplitude = layout::kernel::nearest_spatial_quanta(amplitude)? as f64 / 1024.;
                let point = if side == 0 {
                    Point2D::new(panel.projection.project(coordinate, 0.).0, amplitude)
                } else {
                    Point2D::new(amplitude, panel.projection.project(0., coordinate).1)
                };
                if polygon.last() != Some(&point) {
                    polygon.push(point);
                }
            }
            Ok(polygon)
        };
        let mut polygons = [Vec::new(), Vec::new()];
        for (side, panel) in panels.iter().enumerate() {
            let Some(panel) = panel else {
                continue;
            };
            let (edge, span, outset) = if side == 0 {
                (top_y0, top_panel.height(), ink.1)
            } else {
                (right_x0, right_panel.width(), ink.0)
            };
            polygons[side] = strip_polygon(
                panel,
                side,
                edge + outset + 2. / 1024.,
                span - 2. * outset - 4. / 1024.,
                maxima[side],
            )?;
        }
        let fill = fill_style(
            group.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_densities()
                .get_marginal_density()
                .backend_style(color),
        );
        selected.push(MarginalGroupPayload {
            first_slot: group
                .density_slots
                .first()
                .copied()
                .or_else(|| group.alphas.first().map(|a| a.slot))
                .expect("nonempty paired group"),
            point_batches,
            rows: group.alphas.clone(),
            member_rows: group.member_rows.clone(),
            polygons,
            fill,
        });
    }
    let raw_windows = registered.raw_windows();
    let mut domain_expansions = if let Some(ink) = point_bounds {
        crate::layout::interior::automatic_mark_ink_expansions(
            source,
            proj,
            ink,
            [raw_windows[0].is_none(), raw_windows[1].is_none()],
            context.fit_scope(),
        )?
    } else {
        [None; 2]
    };
    for (side, panel) in panels.iter().enumerate() {
        let Some(panel) = panel else {
            continue;
        };
        let mut full = crate::render::geometry::GeometrySnapshot::new();
        for group in &selected {
            full.polygon(&group.polygons[side], &group.fill, None)?;
        }
        if let Some(bounds) = full
            .bounds()
            .iter()
            .copied()
            .reduce(crate::render::geometry::GeometryBox::union)
        {
            let assigned = panel.projection.panel_box();
            if (side == 0 && (bounds.bottom < assigned.y0 || bounds.top > assigned.y1))
                || (side == 1 && (bounds.left < assigned.x0 || bounds.right > assigned.x1))
            {
                return Err(layout::fit::FitScope::new(&panel.address, 0)
                    .failure(
                        layout::fit::FitKind::SpecializedGeometry,
                        "Marginal density outline exceeds its assigned amplitude reserve",
                    )
                    .into());
            }
            let requests = crate::layout::interior::automatic_absolute_ink_expansions(
                if side == 0 {
                    [base_ranges[0], (0.0, 1.0)]
                } else {
                    [(0.0, 1.0), base_ranges[1]]
                },
                &panel.projection,
                bounds,
                [
                    side == 0 && raw_windows[0].is_none(),
                    side == 1 && raw_windows[1].is_none(),
                ],
                context.fit_scope(),
            )?;
            domain_expansions =
                crate::layout::interior::merge_mark_domain_expansions(domain_expansions, requests);
        }
    }
    let mut track = |side: usize| match panels[side].take() {
        Some(panel) => StripTrack::Native(panel),
        None => StripTrack::Mounted(tracks[side]),
    };
    let payload = MarginalPayload {
        tracks: [
            track(0),
            track(1),
            if native_joint {
                StripTrack::Native(joint)
            } else {
                StripTrack::Mounted(central_panel)
            },
        ],
        ticks,
        tick_style,
        groups: selected,
        domain_expansions,
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    if let Some(style) = &payload.tick_style {
        for tick in &payload.ticks {
            geometry.line(tick, style, None)?;
        }
    }
    for group in &payload.groups {
        for (points, style) in &group.point_batches {
            geometry.scatter(points, style, central_panel)?;
        }
        for (side, track) in tracks.into_iter().enumerate() {
            if native[side] {
                geometry.polygon(&group.polygons[side], &group.fill, Some(track))?;
            }
        }
    }
    let mut result = PlotRenderResult::new(
        layout,
        crate::orchestrator::registration::guide_descriptor(Some(context.registered))?,
    );
    if native_joint {
        result.axes = Some(result.layout.measure_axes_with_inputs(
            &theme.with_text_projection(
                context.registered,
                &result.layout,
                context.assignment.local.dimensions,
            ),
            context.fit_scope(),
            std::array::from_fn(|side| {
                let mut input = assigned[side].semantic_inputs();
                input
                    .text_layout
                    .clone_from(&theme.text_layouts.ticks[side]);
                input
            }),
            || layout::CoordinateLayoutInputs::new(theme),
        )?);
    } else {
        result.decoration_mode = crate::spec::DecorationMode::ChildAxes;
    }
    result.marks = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Marginal(payload),
            geometry,
        },
    )?);
    Ok(result)
}

pub(crate) fn prepare(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    plot_id: &PlotOccurrenceId,
) -> Result<(PreparedMarginal, PreparedAxesOwner, Vec<String>), Error> {
    let native = MarginalStrip::DENSITIES.map(|s| chart.payload.strips[s.slot()].is_none());
    let native_joint = chart.payload.joint_panel().is_none();
    let (mut groups, hues) = if !native_joint && !native.contains(&true) {
        (Vec::new(), Vec::new())
    } else {
        build_groups(chart, data, native)?
    };
    if native.contains(&true) {
        let fill_alpha = chart.prepare_collective_alpha(
            AlphaTarget::Fill,
            AlphaUnitKind::Series,
            true,
            data.facet_selector()?,
        )?;
        for group in &mut groups {
            group.fill_alpha = fill_alpha.collective(chart, &group.identity)?;
        }
    }
    chart.validate_categorical_colors(hues.iter().map(String::as_str))?;
    let windows = [0, 1].map(|side| data.primary_input(side).window);
    // An explicit reversal of the mounted Joint also governs its peers.
    // An unconfigured child inherits the Marginal declaration.
    let reversed = [0, 1].map(|side| {
        data.primary_input(side).spec.reversed
            || chart.payload.joint_panel().is_some_and(|panel| {
                panel
                    .child
                    .effective_primary_axis_spec(side, None, &layout::PanelPath::root())
                    .0
                    .reversed
            })
    });
    let measure = |side: usize| {
        measurements::StripMeasure::prepare(
            chart,
            &groups,
            side,
            windows[side],
            native_joint || native[side],
        )
    };
    let measures = [measure(0)?, measure(1)?];
    let ranges = measures.each_ref().map(|m| {
        m.display_range
            .map(|(lower, upper)| DisplayExtent { lower, upper })
    });
    let axis_source = |slot, range, range_policy, base_provenance, label| PreparedAxisSource {
        canvas: None,
        witness: AxisSourceWitness {
            plot_id: plot_id.clone(),
            slot,
            space: AxisSpace::Continuous(crate::coordinates::AxisScale::Linear),
        },
        range_policy,
        base_seed: range,
        base_provenance,
        categories: None,
        temporal: None,
        label,
    };
    let central = std::array::from_fn(|side| {
        axis_source(
            AxisSlot::MarginalCentral(if side == 0 {
                layout::AxisSide::Bottom
            } else {
                layout::AxisSide::Left
            }),
            ranges[side],
            layout::RangePolicy::MarginalSupport,
            if windows[side].is_some() {
                layout::RangeProvenance::Configured
            } else {
                layout::RangeProvenance::Automatic
            },
            std::sync::OnceLock::new(),
        )
    });
    let strip_density = MarginalStrip::DENSITIES.map(|strip| {
        native[strip.slot()].then(|| {
            axis_source(
                AxisSlot::MarginalStripDensity(strip),
                Some(DisplayExtent {
                    lower: 0.0,
                    upper: 1.0,
                }),
                layout::RangePolicy::ContinuousMargin,
                layout::RangeProvenance::Automatic,
                std::sync::OnceLock::from(crate::Text::UNSET),
            )
        })
    });
    Ok((
        PreparedMarginal {
            measures,
            groups,
            curves: MarginalCurves::default(),
            reversed,
            strip_minima: Default::default(),
        },
        PreparedAxesOwner::Marginal {
            central,
            strip_density,
        },
        hues,
    ))
}

pub(crate) fn finish(
    prepared: &mut PreparedMarginal,
    axes: &PreparedAxesOwner,
) -> Result<(), Error> {
    let ranges = axes.ranges();
    let (x_grid, x_densities) = prepared.measures[0].finish(&mut prepared.groups, 0, ranges[0])?;
    let (y_grid, y_densities) = prepared.measures[1].finish(&mut prepared.groups, 1, ranges[1])?;
    prepared.curves = MarginalCurves {
        x_grid,
        y_grid,
        x_densities,
        y_densities,
    };
    Ok(())
}

fn region_curves(
    kernels: &[crate::stats::distribution::Evaluator],
    kernel: &crate::stats::Kernel,
    groups: &[HueGroup],
    range: (f64, f64),
    side: usize,
) -> Result<(Vec<f64>, Vec<Vec<f64>>), Error> {
    let channel = if side == 0 { "x" } else { "y" };
    let grid = super::kde::grid::resolved_grid(
        groups.iter().map(|group| group.distribution(side)),
        range.0,
        range.1,
        kernel,
        MARGINAL_KDE_REGION_GRID_POINTS,
    )
    .map_err(|error| error.with_prefix(&format!("marginal: {channel} distribution")))?;
    let densities =
        crate::data::source::collect_source(groups.iter().zip(kernels).map(|(group, kernel)| {
            let (samples, bandwidth) = group.distribution(side);
            super::kde::evaluate_fitted(kernel, samples, &grid, bandwidth).map_err(|error| {
                error.with_prefix(&format!(
                    "marginal: {channel} distribution for {}",
                    group.identity.description(group.collapsed)
                ))
            })
        }))?;
    if display_maximum(&densities) <= 0.0 {
        return Err(Error::Data(
            format!("marginal: {channel} strip has no positive representable density").into(),
        ));
    }
    Ok((grid, densities))
}

fn range_from_groups(
    kernels: &[crate::stats::distribution::Evaluator],
    kernel: &crate::stats::Kernel,
    groups: &[HueGroup],
    side: usize,
) -> Result<(f64, f64), Error> {
    let range = crate::data::min_max(
        groups
            .iter()
            .flat_map(|group| group.samples(side).iter().copied()),
        "marginal",
    )?;
    let range = marginal_display_range(kernels, kernel, groups, side, range)?;
    if !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
        let channel = if side == 0 { "x" } else { "y" };
        return Err(Error::Data(
            format!("marginal: {channel} support/grid is not representable at this numeric scale")
                .into(),
        ));
    }
    Ok(range)
}

struct PairedRows {
    observations: Vec<(usize, f64, f64)>,
    slots: Vec<usize>,
    channels: crate::data::ObservedCollectives,
}

// Both the joint marks and regional consumers select the original observation
// slots before grouping. Never gather by group iteration order.
fn paired_rows(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
) -> crate::Result<PairedRows> {
    let x_col = chart
        .x_col()
        .ok_or_else(|| Error::Data("marginal: x column not set".into()))?;
    let y_col = chart
        .y_col()
        .ok_or_else(|| Error::Data("marginal: y column not set".into()))?;
    let rows = crate::data::aligned_finite_rows(data, x_col, y_col, "marginal")?;
    data.validate_row_source()?;
    let retained_rows =
        crate::data::source::collect_source(rows.iter().map(|(row, _, _)| Ok(*row)))?;
    let channels = crate::data::observed_collectives(
        data,
        chart.group_col(),
        chart.hue_col(),
        Some(&retained_rows),
        "marginal",
    )?;
    Ok(PairedRows {
        observations: rows,
        slots: retained_rows,
        channels,
    })
}

fn build_groups(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    kde: [bool; 2],
) -> Result<(Vec<HueGroup>, Vec<String>), Error> {
    let alpha = chart
        .payload
        .joint_panel()
        .is_none()
        .then(|| chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[]))
        .transpose()?;

    let PairedRows {
        observations: rows,
        slots,
        channels,
    } = paired_rows(chart, data)?;
    if slots.is_empty() {
        return Err(Error::Data("marginal: no paired observations".into()));
    }
    let hue_levels = crate::data::source::collect_source(
        channels
            .hue_levels
            .iter()
            .map(|level| crate::data::source::copy_source_string(level)),
    )?;
    let mut groups = Vec::new();

    crate::data::source::reserve_source(&mut groups, channels.identities.len())?;
    for identity in &channels.identities {
        let count = channels.rows.iter().filter(|row| *row == identity).count();
        let selected = rows
            .iter()
            .zip(&channels.rows)
            .filter(|(_, row_identity)| *row_identity == identity);
        let mut x = Vec::new();
        let mut y = Vec::new();
        let mut alphas = Vec::new();
        let mut density_slots = Vec::new();
        let keep = kde.map(|density| density || alpha.is_some());
        for (values, needed) in [(&mut x, keep[0]), (&mut y, keep[1])] {
            if needed {
                crate::data::source::reserve_source(values, count)?;
            }
        }
        if alpha.is_some() {
            crate::data::source::reserve_source(&mut alphas, count)?;
        }
        if kde.contains(&true) {
            crate::data::source::reserve_source(&mut density_slots, count)?;
        }

        for ((row, x_value, y_value), _) in selected {
            if keep[0] {
                x.push(*x_value);
            }
            if keep[1] {
                y.push(*y_value);
            }
            if kde.contains(&true) {
                density_slots.push(data.row_index(*row));
            }
            if let Some(alpha) = &alpha {
                alphas.push(ObservationAlpha::resolve(data, alpha, *row)?);
            }
        }
        if count == 0 {
            continue;
        }

        let mut bandwidths = [None; 2];
        for (side, (samples, channel)) in [(&x, "x"), (&y, "y")].into_iter().enumerate() {
            if kde[side] {
                bandwidths[side] = Some(
                    super::kde::WidthFit::new(chart, chart.source_unit(side))
                        .unweighted(samples, density_slots.iter().copied())
                        .map_err(|error| {
                            error.with_prefix(&format!(
                                "marginal: {channel} distribution for {}",
                                identity.description(channels.collapsed)
                            ))
                        })?,
                );
            }
        }
        if let Some(hue) = &identity.hue {
            if !hue_levels.contains(hue) {
                return Err(Error::Data(
                    format!("marginal: hue {hue:?} is absent from the prepared domain").into(),
                ));
            }
        }
        groups.push(HueGroup {
            identity: crate::data::source::copy_source_pair(identity)?,
            collapsed: channels.collapsed,
            x,
            y,
            member_rows: chart
                .source_row_map()
                .filter(|_| data.source_resources().pick_collector.is_some() && kde.contains(&true))
                .map(|ids| crate::data::source::source_arc(ids.select(&density_slots)?))
                .transpose()?,
            density_slots,
            alphas: crate::data::source::source_arc(alphas)?,
            fill_alpha: None,
            bandwidths,
        });
    }
    Ok((groups, hue_levels))
}

fn marginal_display_range(
    kernels: &[crate::stats::distribution::Evaluator],
    kernel: &crate::stats::Kernel,
    groups: &[HueGroup],
    side: usize,
    data_range: (f64, f64),
) -> Result<(f64, f64), Error> {
    let data_display_range = marginal_data_display_range(data_range);
    let Some(visible_kde_range) = kde_visible_support_range(kernels, kernel, groups, side)? else {
        return Ok(data_display_range);
    };

    Ok((
        data_display_range.0.min(visible_kde_range.0),
        data_display_range.1.max(visible_kde_range.1),
    ))
}

fn marginal_data_display_range(data_range: (f64, f64)) -> (f64, f64) {
    let lo = data_range.0.min(data_range.1);
    let hi = data_range.0.max(data_range.1);
    if !(lo.is_finite() && hi.is_finite()) {
        return data_range;
    }
    if hi <= lo {
        return (lo - 1.0, hi + 1.0);
    }
    let span = hi - lo;
    let pad = if span.is_finite() {
        span * MARGINAL_DATA_MARGIN_FRACTION
    } else {
        hi * MARGINAL_DATA_MARGIN_FRACTION - lo * MARGINAL_DATA_MARGIN_FRACTION
    };
    (lo - pad, hi + pad)
}

fn kde_visible_support_range(
    kernels: &[crate::stats::distribution::Evaluator],
    kernel: &crate::stats::Kernel,
    groups: &[HueGroup],
    side: usize,
) -> Result<Option<(f64, f64)>, Error> {
    let mut support_low = f64::INFINITY;
    let mut support_high = f64::NEG_INFINITY;
    for group in groups {
        let (samples, bandwidth) = group.distribution(side);
        let (low, high) = crate::data::min_max(samples.iter().copied(), "marginal")?;
        let lower = low - MARGINAL_KDE_CUT * bandwidth;
        let upper = high + MARGINAL_KDE_CUT * bandwidth;
        if !lower.is_finite() || !upper.is_finite() || lower >= upper {
            let channel = if side == 0 { "x" } else { "y" };
            return Err(Error::Data(format!(
                "marginal: {channel} distribution for {}: support/grid is not representable at this numeric scale",
                group.identity.description(group.collapsed)
            ).into()));
        }
        support_low = support_low.min(lower);
        support_high = support_high.max(upper);
    }
    let channel = if side == 0 { "x" } else { "y" };
    let grid = super::kde::grid::resolved_grid(
        groups.iter().map(|group| group.distribution(side)),
        support_low,
        support_high,
        kernel,
        MARGINAL_KDE_GRID_POINTS,
    )
    .map_err(|error| error.with_prefix(&format!("marginal: {channel} distribution")))?;

    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for (group, kernel) in groups.iter().zip(kernels) {
        let (samples, bandwidth) = group.distribution(side);
        let densities =
            super::kde::evaluate_fitted(kernel, samples, &grid, bandwidth).map_err(|e| {
                e.with_prefix(&format!(
                    "marginal: {} distribution for {}",
                    if side == 0 { "x" } else { "y" },
                    group.identity.description(group.collapsed)
                ))
            })?;

        let max_density = densities.iter().fold(0.0_f64, |acc, value| acc.max(*value));
        if max_density <= 0.0 {
            continue;
        }
        let threshold = max_density * MARGINAL_KDE_VISIBLE_FRACTION;

        for (&x, &density) in grid.iter().zip(densities.iter()) {
            if density >= threshold {
                low = low.min(x);
                high = high.max(x);
            }
        }
    }

    Ok((low.is_finite() && high.is_finite() && low < high).then_some((low, high)))
}

#[cfg(test)]
mod tests;
