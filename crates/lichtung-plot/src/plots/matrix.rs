//! `lichtung-plot::plots::matrix` — scatter matrix (pairplot).
//!
//! Each occupied pair shares its original measurement domains. Matching
//! variables show KDE curves; distinct variables show scatter plots.
//! When `hue_col` is set, points and KDE curves are colored
//! per group with a legend.
//!
//! The matrix manages its own decorations (cell frames, ticks,
//! labels, legend) — the global `apply_decorations` is skipped.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::redundant_closure_for_method_calls,
    clippy::if_not_else
)]

use crate::alpha::{
    marks::{
        fill_ink_outset, fill_style, point_ink, push_point, require_aligned_points,
        ObservationAlpha,
    },
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::builder::PlotDescription;
use crate::decorations::legend::source::{FillRole, PointRole};
use crate::decorations::legend::{GuidePlacement, GuideSourceKey, Legend};
use crate::guides::LegendPosition;
use crate::layout::{self, Layout, PixelRect};
use crate::orchestrator::registration::{
    AxisSlot, AxisSourceWitness, AxisSpace, DisplayExtent, PlotOccurrenceId, PreparedAxesOwner,
    PreparedAxisSource,
};
use crate::render::backend::{
    points_share_canonical_position, with_clip, with_layer, Backend, FillStyle, LineStyle, Point2D,
};
use crate::spec::{PlotMeasureContext, PlotRenderResult};
use crate::theme::{AccentColors, CategoryColors};
use crate::Error;

pub(crate) mod regions;
pub(crate) mod result;

/// One graphical group for the matrix plot.
#[derive(Debug)]
struct HueGroup {
    identity: crate::data::CollectivePair,
    collapsed: bool,
    key: Option<crate::data::GroupKey>,
    source_rows: Option<std::sync::Arc<crate::data::SourceRows>>,
    /// Catalog slots; unoccupied columns have no sample.
    columns: Vec<Option<Vec<f64>>>,
    alphas: Vec<ObservationAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
    /// Only variables with a retained density have a fitted bandwidth.
    bandwidths: Vec<Option<f64>>,
}

impl HueGroup {
    fn samples(&self, index: usize) -> &[f64] {
        self.columns[index]
            .as_deref()
            .expect("active Matrix variable")
    }
}

#[derive(Debug)]
pub(crate) struct Link {
    pub(crate) slots: [usize; 2],
    pub(crate) single: bool,
    pub(crate) child: usize,
    pub(crate) address: layout::ComponentAddress,
}

/// One actual edge cell per occupied column or row. Its address owns the
/// frame constraints for every measurement on that track.
#[derive(Debug)]
pub(crate) struct FrameTrack {
    pub(crate) variable: usize,
    pub(crate) side: usize,
    pub(crate) ordinal: usize,
    pub(crate) address: layout::ComponentAddress,
}

/// Per-variable requirements of mounted cells. The frame estimate informs
/// natural sizing only; constrained layout uses the actual linked bands.
#[derive(Debug, Default)]
pub(crate) struct TrackIntrinsics {
    pub(crate) minimum: [f64; 2],
    pub(crate) bands: [f64; 4],
}

#[derive(Debug)]
pub(crate) struct PreparedMatrixAxes {
    pub(crate) frame_tracks: Vec<FrameTrack>,
    /// Unpadded observations or KDE support, before child limits and margins.
    pub(crate) support: Vec<Option<(f64, f64)>>,
    pub(crate) links: Vec<Link>,
    pub(crate) track_intrinsics: std::sync::OnceLock<Vec<TrackIntrinsics>>,
    groups: Vec<HueGroup>,
    diagonals: Vec<Option<MatrixDensity>>,
}

impl PreparedMatrixAxes {
    pub(crate) fn frame_alignment(
        &self,
        variables: &mut [Option<crate::orchestrator::assignment::AxisDomainAssignment>],
        round: &layout::kernel::FeedbackRound,
    ) -> crate::Result<Vec<[f64; 4]>> {
        use layout::kernel::FeedbackKind::{AutomaticDomainX, AutomaticDomainY, SharedAlignment};
        if self.frame_tracks.is_empty() {
            return Ok(Vec::new());
        }
        let mut alignment =
            crate::data::source::collect_source(variables.iter().map(|_| Ok([0.; 4])))?;
        for track in &self.frame_tracks {
            let side = track.side;
            let range = 2 * side..2 * side + 2;
            let reserve = round.insets(&track.address, SharedAlignment);
            alignment[track.variable][range.clone()].copy_from_slice(&reserve[range]);
            let domain = variables[track.variable].as_mut().expect("active variable");
            if let Some((lower, upper)) =
                round.feedback_domain(&track.address, [AutomaticDomainX, AutomaticDomainY][side])
            {
                domain.extent.lower = domain.extent.lower.min(lower);
                domain.extent.upper = domain.extent.upper.max(upper);
            }
        }
        Ok(alignment)
    }

    pub(crate) fn track_feedback(
        &self,
        variables: &mut [Option<crate::orchestrator::assignment::AxisDomainAssignment>],
        round: &layout::kernel::FeedbackRound,
    ) -> crate::Result<Vec<[f64; 4]>> {
        use layout::kernel::FeedbackKind::{AutomaticDomainX, AutomaticDomainY, LinkedFrame};
        if self.links.is_empty() {
            return Ok(Vec::new());
        }
        let mut bands =
            crate::data::source::collect_source(variables.iter().map(|_| Ok([0.0_f64; 4])))?;
        for link in &self.links {
            let measured = round.insets(&link.address, LinkedFrame);
            for (side, &variable) in link.slots.iter().enumerate() {
                for index in [side * 2, side * 2 + 1] {
                    bands[variable][index] = bands[variable][index].max(measured[index]);
                }
                if side == 1 && link.single {
                    continue;
                }
                let domain = variables[variable].as_mut().expect("active variable");
                if domain.provenance == layout::RangeProvenance::Automatic {
                    if let Some((lower, upper)) = round
                        .feedback_domain(&link.address, [AutomaticDomainX, AutomaticDomainY][side])
                    {
                        domain.extent.lower = domain.extent.lower.min(lower);
                        domain.extent.upper = domain.extent.upper.max(upper);
                    }
                }
            }
        }
        Ok(bands)
    }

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
            theme.marks.get_points().get_radii().get_matrix(),
        );
        let fill = theme.marks.get_fills().get_densities().get_matrix_density();
        let density = chart.matrix_has_density();
        for group in &self.groups {
            if chart.matrix_has_points() {
                for &alpha in &group.alphas {
                    guide.point(AlphaGlyphRole::Primary, alpha, point.clone(), false)?;
                }
            }
            if !density {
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

    fn density_ink(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64), Error> {
        if self.diagonals.iter().all(Option::is_none) {
            return Ok((0., 0.));
        }
        fill_ink_outset(
            &theme
                .marks
                .get_fills()
                .get_densities()
                .get_matrix_density()
                .backend_style((0, 0, 0)),
            self.groups.iter().map(|group| group.fill_alpha),
        )
    }

    fn point_dimensions(
        &self,
        chart: &PlotDescription,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64), Error> {
        if !chart.matrix_has_points() {
            return Ok((0., 0.));
        }
        let style = chart.point_style(
            theme,
            (0, 0, 0),
            theme.marks.get_points().get_radii().get_matrix(),
        );
        Ok(point_ink(
            &style,
            self.groups
                .iter()
                .flat_map(|group| group.alphas.iter().map(|&alpha| (0.0, 0.0, alpha))),
        )?
        .map_or((0.0, 0.0), |ink| ink.dimensions()))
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
}

fn variable_label(axis: &PreparedAxisSource) -> &crate::Text {
    axis.label.get().expect("prepared variable label")
}

#[expect(
    clippy::too_many_arguments,
    reason = "matrix track minimum combines variable title, numeric probe, and mark ink geometry"
)]
fn matrix_track_minimum(
    chart: &PlotDescription,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    index: usize,
    numeric: crate::numeric::source::NumericBinding<'_>,
    label: &crate::Text,
    theme: &crate::text::TextRequestContext<'_, '_>,
    point: (f64, f64),
    ink: (f64, f64),
) -> Result<(f64, f64), Error> {
    let mut extents = [0.0_f64; 2];
    let grid = chart.matrix_variables().expect("Matrix variables");
    let base = registered
        .axes
        .axis_at(chart, AxisSlot::MatrixVariable(index));
    for (axis, side) in [layout::AxisSide::Bottom, layout::AxisSide::Left]
        .into_iter()
        .enumerate()
    {
        if !grid.directions(index)[axis] {
            continue;
        }
        let extent = &mut extents[axis];
        *extent = layout::fit::authored_widths(
            theme,
            label,
            crate::text::TextAppearance::from(&theme.typography.axes.axis_title)
                .layout(theme.text_layouts.matrix[1 - axis].as_ref()),
            "matrix variable label",
        )?
        .0;
        let Some(probe) = base.numeric_probe_on(theme, numeric, side)? else {
            continue;
        };
        let appearance = theme.tick_text_appearance(side);
        if !appearance.hidden() {
            *extent = extent.max(layout::Axis::terminal_parallel_minimum(
                theme,
                &probe.labels[1],
                side,
                "matrix numeric terminal source intrinsic",
            )?);
        }
        if let Some(explanation) = &probe.explanation {
            let appearance = explanation.appearance(&theme.typography.axes.tick_label);
            if !appearance.hidden() {
                *extent = extent.max(layout::Axis::title_span(
                    theme,
                    explanation,
                    appearance,
                    side == layout::AxisSide::Left,
                )?);
            }
        }
    }
    if let crate::orchestrator::registration::PreparedFamily::Matrix(marks) = &registered.family {
        if let Some(tracks) = marks.track_intrinsics.get() {
            for (extent, minimum) in extents.iter_mut().zip(tracks[index].minimum) {
                *extent = extent.max(minimum);
            }
        }
    }
    // Both axis titles and scientific marks occupy the inset projection,
    // not the outer track. Reserve the same actual polygon outline clearance
    // that measure() removes from each side.
    Ok((
        extents[0].max(point.0).max(1.0 / 1024.0) + 2.0 * (ink.0 + 2.0 / 1024.0),
        extents[1].max(point.1).max(1.0 / 1024.0) + 2.0 * (ink.1 + 2.0 / 1024.0),
    ))
}

/// Painted primary points and diagonal density outlines
/// determine the hard area of each variable's native tracks.
pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Matrix(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| {
            Error::Render("matrix intrinsic requires prepared variable domains".into())
        })?;
    let registered = registered.expect("prepared Matrix occurrence");
    let variables = registered.axes.matrix().expect("native Matrix axes");
    let numeric = registered.axis_numeric_binding(operation)?;
    let grid = chart.matrix_variables().expect("Matrix variables");
    let ink = prepared.density_ink(theme)?;
    let point = prepared.point_dimensions(chart, theme)?;
    let mut width = 0.0;
    let mut height = 0.0;
    for (index, source) in variables.iter().enumerate() {
        let Some(source) = source else {
            continue;
        };
        let label = variable_label(source);
        let (column, row) =
            matrix_track_minimum(chart, registered, index, numeric, label, theme, point, ink)?;
        let [x, y] = grid.directions(index);
        if x {
            width += column;
        }
        if y {
            height += row;
        }
    }
    let gaps = theme.matrix_gaps()?;
    Ok((
        width + gaps.column * grid.width().saturating_sub(1) as f64,
        height + gaps.row * grid.rows().len().saturating_sub(1) as f64,
    ))
}

pub(crate) fn natural_body_preference(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let marks = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Matrix(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("natural Matrix variables missing".into()))?;
    let hard = intrinsic_body_minimum(chart, registered, operation, theme)?;

    let point = marks.point_dimensions(chart, theme)?;
    let ink = marks.density_ink(theme)?;
    let registered = registered.expect("prepared Matrix occurrence");
    let variables = registered.axes.matrix().expect("native Matrix axes");
    let gaps = theme.matrix_gaps()?;
    let grid = chart.matrix_variables().expect("Matrix variables");
    let numeric = registered.axis_numeric_binding(operation)?;
    let mut sides = [0.0; 2];
    for (index, source) in variables.iter().enumerate() {
        let Some(source) = source else {
            continue;
        };
        let label = variable_label(source);
        let [x, y] = grid.directions(index);
        let (min_col, min_row) =
            matrix_track_minimum(chart, registered, index, numeric, label, theme, point, ink)?;
        let preference = min_col
            .max(min_row)
            .max(12.0 * theme.typography.axes.tick_label.font_size);
        let [left, right, bottom, top] = marks
            .track_intrinsics
            .get()
            .map(|tracks| tracks[index].bands)
            .unwrap_or_default();
        let base = registered
            .axes
            .axis_at(chart, AxisSlot::MatrixVariable(index));
        for ((side, frame, active), total) in [
            (layout::AxisSide::Bottom, left + right, x),
            (layout::AxisSide::Left, bottom + top, y),
        ]
        .into_iter()
        .zip(&mut sides)
        {
            if !active {
                continue;
            }
            let explanation_width = base
                .numeric_probe_on(theme, numeric, side)?
                .and_then(|set| set.explanation)
                .filter(|text| !text.appearance(&theme.typography.axes.tick_label).hidden())
                .map(|text| {
                    crate::numeric::slot::preferred_width(
                        &text,
                        &theme.typography.axes.tick_label,
                        theme,
                    )
                })
                .transpose()?
                .unwrap_or(0.0);
            *total += preference.max(explanation_width) + frame;
        }
    }
    Ok((
        (sides[0] + gaps.column * grid.width().saturating_sub(1) as f64).max(hard.0),
        (sides[1] + gaps.row * grid.rows().len().saturating_sub(1) as f64).max(hard.1),
    ))
}

/// The solved width includes column gaps. Transfer only cell space to the
/// vertical direction, and then add the independent row gaps.
pub(crate) fn body_height(
    chart: &PlotDescription,
    width: f64,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    let grid = chart.matrix_variables().expect("Matrix variables");
    let gaps = theme.matrix_gaps()?;
    let (columns, rows) = (grid.width(), grid.rows().len());
    if rows == columns {
        return Ok(width + (gaps.row - gaps.column) * rows.saturating_sub(1) as f64);
    }
    let side = (width - gaps.column * columns.saturating_sub(1) as f64) / columns as f64;
    Ok(side * rows as f64 + gaps.row * rows.saturating_sub(1) as f64)
}

pub(crate) fn natural_guide_preference(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    if registered.is_some_and(|plot| {
        plot.policy.discrete_guide_use
            != crate::decorations::legend::discrete::scoped::GuideUse::Local
    }) {
        return Ok((0., 0.));
    }
    let Some(descriptor) = crate::orchestrator::registration::guide_descriptor(registered)? else {
        return Ok((0.0, 0.0));
    };
    Legend::natural_preference(&descriptor, theme)
}

impl PreparedMatrixAxes {
    pub(crate) fn guide_sources(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let (colors, accents) = self.resolved_colors(binding, theme, operation)?;
        let mapped = crate::data::source::collect_source(
            self.groups
                .iter()
                .map(|group| Self::group_color(group, &colors, &accents)),
        )?;
        matrix_guide_entries(chart, &self.groups, &mapped, theme)
    }
}

#[derive(Debug)]
struct MatrixDensity {
    units: super::kde_units::KdeUnits,
    positions: Vec<f64>,
    curves: Vec<MatrixCurve>,
    count: usize,
}

#[derive(Debug)]
struct MatrixCurve {
    values: Vec<f64>,
    weight: f64,
}

impl MatrixCurve {
    fn weighted_values(&self) -> impl ExactSizeIterator<Item = f64> + '_ {
        self.values.iter().map(|value| value * self.weight)
    }
}

const KDE_POINTS: usize = 60;

#[derive(Debug)]
enum MatrixPrimitive {
    Scatter(
        Vec<Point2D>,
        Vec<ObservationAlpha>,
        crate::render::backend::PointStyle,
    ),
    Polygon(
        Vec<Point2D>,
        FillStyle,
        Option<crate::data::GroupKey>,
        Option<std::sync::Arc<crate::data::SourceRows>>,
    ),
}

impl MatrixPrimitive {
    fn draw(
        &self,
        backend: &mut dyn Backend,
        panel: &layout::PanelPath,
        source: &PlotDescription,
        slots: [usize; 2],
    ) -> Result<(), Error> {
        use crate::elements::{
            drawn_store::ScatterPointMeta,
            primary_emit::{with_mark_tag, PrimaryMarkTag},
            ElementRole,
        };
        match self {
            Self::Scatter(points, rows, style) => {
                let variables = source
                    .matrix_variables()
                    .expect("Matrix variables")
                    .variables();
                let [x, y] = slots.map(|slot| &variables[slot].values);
                let members = crate::data::source::collect_source(
                    rows.iter()
                        .map(|row| Ok(ScatterPointMeta::paired(source, x, y, row.slot))),
                )?;
                with_mark_tag(
                    backend,
                    &PrimaryMarkTag::role(ElementRole::Point).with_panel(panel.clone()),
                    |b| b.draw_scatter_tagged(points, style, &members),
                )
            }
            Self::Polygon(points, style, group, rows) => {
                let mut tag = PrimaryMarkTag::role(ElementRole::DensityFill)
                    .with_panel(panel.clone())
                    .with_group(group.clone());
                tag.member_rows.clone_from(rows);
                with_mark_tag(backend, &tag, |b| b.draw_polygon(points, style))
            }
        }
    }

    fn geometry(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
        clip: PixelRect,
    ) -> Result<(), Error> {
        match self {
            Self::Scatter(points, _, style) => geometry.scatter(points, style, clip),
            Self::Polygon(points, style, ..) => geometry.polygon(points, style, Some(clip)),
        }
    }
}

#[derive(Debug)]
struct MatrixCellPayload {
    density_unit: Option<crate::units::Unit>,
    mounted: bool,
    address: layout::ComponentAddress,
    clip: PixelRect,
    plot_area: PixelRect,
    slots: [usize; 2],
    projection: layout::Projection,
    frame: [Option<[Point2D; 2]>; 4],
    marks: Vec<MatrixPrimitive>,
    axes: layout::AxisSystemPlan,
}

#[derive(Debug)]
pub(crate) struct MatrixPayload {
    grid: crate::data::VariableValues,
    cells: Vec<MatrixCellPayload>,
    frame_style: Option<LineStyle>,
    endpoint_band: [f64; 4],
    legend: Option<crate::decorations::legend::LegendDrawPlan>,
}

impl MatrixPayload {
    pub(crate) fn native_projection(&self, ordinal: usize) -> Option<&layout::Projection> {
        self.cells
            .get(ordinal)
            .filter(|c| !c.mounted)
            .map(|c| &c.projection)
    }

    pub(crate) fn child_area(&self, ordinal: usize) -> PixelRect {
        self.cells[ordinal].plot_area
    }

    pub(crate) fn legend_draw(&self) -> Option<&crate::decorations::legend::LegendDrawPlan> {
        self.legend.as_ref()
    }
    pub(crate) fn region_projections(
        &self,
    ) -> impl Iterator<
        Item = (
            &crate::data::RawKey,
            &crate::data::RawKey,
            &layout::Projection,
        ),
    > + '_ {
        self.cells.iter().filter(|c| !c.mounted).map(|cell| {
            let [x, y] = cell.slots.map(|i| &self.grid.variables()[i].key);
            (x, y, &cell.projection)
        })
    }

    pub(crate) fn layout_regions(
        &self,
    ) -> impl Iterator<
        Item = (
            [usize; 2],
            PixelRect,
            PixelRect,
            Option<&crate::units::Unit>,
        ),
    > + '_ {
        self.cells.iter().filter(|c| !c.mounted).map(|cell| {
            (
                cell.slots,
                cell.clip,
                cell.plot_area,
                cell.density_unit.as_ref(),
            )
        })
    }

    pub(crate) fn observe_axes(
        &self,
        round: &mut layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        for cell in &self.cells {
            round.begin_owner(&cell.address)?;
            cell.axes.observe_feedback(round)?;
            for mark in &cell.marks {
                if let MatrixPrimitive::Scatter(_, rows, _) = mark {
                    for row in rows {
                        round.observe_count(row.source_row)?;
                    }
                }
            }
        }
        Ok(())
    }
    pub(crate) fn endpoint_band(&self) -> [f64; 4] {
        self.endpoint_band
    }

    pub(crate) fn axis_geometry(&self) -> Result<crate::render::geometry::GeometrySnapshot, Error> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();

        for cell in &self.cells {
            if let Some(style) = &self.frame_style {
                for line in cell.frame.iter().flatten() {
                    geometry.line(line, style, None)?;
                }
            }
            geometry.append(&cell.axes.geometry_snapshot()?)?;
        }
        Ok(geometry)
    }

    pub(crate) fn draw(
        &self,
        owner: &layout::PanelPath,
        source: &crate::builder::PlotDescription,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        use crate::{layout::PaintRole, render::backend::with_paint};
        let variables = source
            .matrix_variables()
            .expect("accepted Matrix variables");
        for cell in &self.cells {
            let [x, y] = cell.slots.map(|i| variables.variables()[i].key.clone());
            let panel = owner.clone().matrix(x, y);
            with_paint(backend, &panel, PaintRole::Body, None, |backend| {
                use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
                if let Some(style) = &self.frame_style {
                    with_mark_tag(backend, &PrimaryMarkTag::chrome(), |b| {
                        for line in cell.frame.iter().flatten() {
                            b.draw_line(line, style)?;
                        }
                        Ok(())
                    })?;
                }
                with_clip(backend, cell.clip, |backend| {
                    for mark in &cell.marks {
                        mark.draw(backend, &panel, source, cell.slots)?;
                    }
                    Ok(())
                })?;
                with_mark_tag(backend, &PrimaryMarkTag::chrome(), |b| {
                    cell.axes.draw_axes(b, true, Default::default())
                })
            })?;
        }
        if let Some(legend) = &self.legend {
            crate::elements::primary_emit::with_mark_tag(
                backend,
                &crate::elements::primary_emit::PrimaryMarkTag::chrome(),
                |backend| {
                    with_paint(backend, owner, PaintRole::Legend, None, |backend| {
                        with_layer(backend, "legend", |backend| legend.draw(backend))
                    })
                },
            )?;
        }
        Ok(())
    }

    fn geometry(&self) -> Result<crate::render::geometry::GeometrySnapshot, Error> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        for cell in &self.cells {
            if let Some(style) = &self.frame_style {
                for line in cell.frame.iter().flatten() {
                    geometry.line(line, style, None)?;
                }
            }
            let clip = crate::render::backend::validate_clip_region(cell.clip)?.panel();
            for mark in &cell.marks {
                mark.geometry(&mut geometry, clip)?;
            }
            geometry.append(&cell.axes.geometry_snapshot()?)?;
        }
        if let Some(legend) = &self.legend {
            legend.geometry(&mut geometry)?;
        }
        Ok(geometry)
    }
}

pub(crate) fn prepare_axes(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    labels: &crate::formatting::Labels,
    plot_id: &PlotOccurrenceId,
    collectives: Option<&[crate::data::CollectivePair]>,
) -> Result<(PreparedMatrixAxes, PreparedAxesOwner, Vec<String>), Error> {
    #[cfg(test)]
    crate::plots::shared_x::AXIS_PREPARATIONS.with(|count| count.set(count.get() + 1));
    let variables = chart
        .matrix_variables()
        .expect("matrix plot owns variables");
    // Validate the full declaration, but read observations only for variables
    // consumed on at least one axis. Keep catalog slots stable across holes.
    let names = labels.resolve_domain(
        "matrix variables",
        variables.columns().map(crate::NumericValues::raw_name),
    )?;
    let cols =
        crate::data::source::collect_source(variables.columns().enumerate().map(
            |(index, column)| Ok((variables.directions(index) != [false; 2]).then_some(column)),
        ))?;
    let channels = observed_groups(chart, data)?;
    let (mut groups, hues) = build_groups(chart, &cols, data, channels, collectives, |i| {
        chart.matrix_density(i).then_some(i)
    })?;
    if chart.matrix_has_density() {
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
    let axis_source = |slot, (lower, upper), label| PreparedAxisSource {
        canvas: None,
        witness: AxisSourceWitness {
            plot_id: plot_id.clone(),
            slot,
            space: AxisSpace::Continuous(crate::coordinates::AxisScale::Linear),
        },
        range_policy: layout::RangePolicy::ContinuousMargin,
        base_seed: Some(DisplayExtent { lower, upper }),
        base_provenance: layout::RangeProvenance::Automatic,
        categories: None,
        positions: None,
        temporal: None,
        label: std::sync::OnceLock::from(label),
    };
    let mut axes = Vec::new();
    let mut support = Vec::new();
    crate::data::source::reserve_source(&mut support, cols.len())?;
    let mut diagonal_density = Vec::new();
    let mut diagonals = Vec::new();
    crate::data::source::reserve_source(&mut axes, cols.len())?;
    crate::data::source::reserve_source(&mut diagonal_density, cols.len())?;
    crate::data::source::reserve_source(&mut diagonals, cols.len())?;
    let count = groups.iter().map(|group| group.alphas.len()).sum();
    for (index, (column, label)) in cols.into_iter().zip(names).enumerate() {
        let Some(column) = column else {
            support.push(None);
            axes.push(None);
            diagonal_density.push(None);
            diagonals.push(None);
            continue;
        };
        let variable = &variables.variables()[index];
        let target = chart.matrix_display(variable);
        let units = super::kde_units::KdeUnits::new(
            chart.matrix_source(variable),
            target,
            chart.matrix_equivalency(&variable.key),
            chart.matrix_density(index),
        )?;
        let label = match target {
            Some(unit)
                if labels
                    .source_explicit_display(column.raw_name(), &variable.key)
                    .is_none() =>
            {
                unit.display_title(&label)?
            }
            _ => crate::Text::from(label),
        };
        let column = column.name();
        let range = if chart.matrix_density(index) {
            let MatrixRange {
                domain: range,
                support: raw,
            } = matrix_support_range(
                &groups,
                index,
                column,
                chart
                    .legend_group_values()
                    .map(crate::CategoryValues::original_name),
                chart
                    .legend_hue_values()
                    .map(crate::CategoryValues::original_name),
            )?;
            support.push(Some(units.display_range(raw)?));
            let display = units.display_range(range)?;
            let grid = matrix_density_grid(chart, &groups, index, range, column)?;
            let (density, maximum) =
                prepare_density(chart, &mut groups, index, column, grid, count, units)?;
            if maximum <= 0.0 {
                return Err(Error::Data(
                    format!("matrix: column {column:?} produced no positive finite KDE density")
                        .into(),
                ));
            }
            diagonal_density.push(Some(axis_source(
                AxisSlot::MatrixDiagonalDensity(index),
                (0.0, maximum),
                crate::Text::UNSET,
            )));
            diagonals.push(Some(density));
            display
        } else {
            diagonal_density.push(None);
            diagonals.push(None);
            let range = crate::data::min_max(
                groups
                    .iter()
                    .flat_map(|group| group.samples(index).iter().copied()),
                "matrix",
            )?;
            let range = units.display_range(range)?;
            support.push(Some(range));
            convert_groups(&mut groups, index, &units)?;
            layout::continuous_auto_range(range, None)?
        };
        axes.push(Some(axis_source(
            AxisSlot::MatrixVariable(index),
            range,
            label,
        )));
    }
    Ok((
        PreparedMatrixAxes {
            groups,
            diagonals,
            links: Vec::new(),
            frame_tracks: Vec::new(),
            support,
            track_intrinsics: std::sync::OnceLock::new(),
        },
        PreparedAxesOwner::Matrix {
            variables: axes,
            diagonal_density,
        },
        hues,
    ))
}

pub(crate) fn measure(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<PlotRenderResult, crate::layout::fit::PlanError> {
    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Matrix(marks) => Some(marks),
        _ => None,
    })
    .ok_or_else(|| Error::Render("matrix requires root-prepared semantics".into()))?;
    let registered = context.registered;
    let variables = registered.axes.matrix().expect("native Matrix axes");
    let grid = chart.matrix_variables().expect("Matrix variables");
    let nx = grid.width();
    let ny = grid.rows().len();

    let groups = &prepared.groups;
    let (colors, accents) = prepared.resolved_colors(
        context
            .registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        theme,
        data.source_resources(),
    )?;
    let group_colors = crate::data::source::collect_source(
        groups
            .iter()
            .map(|group| PreparedMatrixAxes::group_color(group, &colors, &accents)),
    )?;
    let legend = match matrix_legend(
        context,
        (
            context.assignment.local.body.width(),
            (!context.assignment.local.content_height)
                .then_some(context.assignment.local.body.height()),
        ),
        theme,
        context.fit_scope(),
    )? {
        crate::layout::fit::FitOutcome::Measured(legend) => {
            legend.map(crate::data::source::source_arc).transpose()?
        }
        crate::layout::fit::FitOutcome::Miss(reason) => {
            return Err(crate::layout::fit::PlanError::Fit(reason));
        }
    };

    let mut outer = context.assignment.local.body;
    let legend_reserve = if let Some(legend) = &legend {
        legend.allocation_width() + legend.metrics.outside_gap
    } else {
        0.0
    };
    let gaps = theme.matrix_gaps()?;
    let numeric = context.registered.axis_numeric_binding(context.operation)?;
    let ink = prepared.density_ink(theme)?;
    let point = prepared.point_dimensions(chart, theme)?;
    let crate::orchestrator::assignment::AxisDomainAssignments::Matrix {
        bands,
        frame_alignment,
        ..
    } = &context.assignment.local.domains
    else {
        unreachable!("Matrix")
    };
    let specs = crate::data::source::collect_source(variables.iter().enumerate().map(
        |(index, source)| {
            let Some(source) = source else {
                return Ok(None);
            };
            let label = variable_label(source);
            let (width, height) = matrix_track_minimum(
                chart,
                context.registered,
                index,
                numeric,
                label,
                theme,
                point,
                ink,
            )?;
            let [left, right, bottom, top] = bands.get(index).copied().unwrap_or_default();
            let x = layout::kernel::ceil_spatial_quanta(width + left + right)?;
            let y = layout::kernel::ceil_spatial_quanta(height + bottom + top)?;
            let preferred = layout::kernel::ceil_spatial_quanta(
                12.0 * theme.typography.axes.tick_label.font_size,
            )?
            .max(x)
            .max(y);
            let track = |min| layout::kernel::TrackSpec {
                min,
                preferred,
                max: None,
                flexible: true,
                sizing: crate::layout::kernel::TrackSizing::Legacy,
                weight: 0.0,
            };
            Ok(Some((track(x), track(y))))
        },
    ))?;
    let x_specs = crate::data::source::collect_source(
        specs[..nx]
            .iter()
            .map(|spec| Ok(spec.expect("occupied Matrix column").0)),
    )?;
    let y_specs = crate::data::source::collect_source(
        grid.rows()
            .iter()
            .map(|&i| Ok(specs[i].expect("occupied Matrix row").1)),
    )?;
    if context.assignment.local.content_height {
        // Row minima already include the current linked frames. Using the
        // unframed intrinsic again here can leave a tall child short of space.
        let hard = y_specs
            .iter()
            .map(|track| track.min as f64 / 1024.)
            .sum::<f64>()
            + gaps.row * ny.saturating_sub(1) as f64;
        let height = body_height(chart, outer.width() - legend_reserve, theme)?
            .max(hard)
            .max(
                legend
                    .as_ref()
                    .map_or(0.0, |legend| legend.allocation_height()),
            );
        outer.y1 = outer.y0 + height;
    }
    let columns = layout::interior::tracks::assign(
        &x_specs,
        (outer.x0, outer.x1 - legend_reserve),
        gaps.column,
        false,
        context.fit_scope(),
    )?;
    let rows = layout::interior::tracks::assign(
        &y_specs,
        (outer.y0, outer.y1),
        gaps.row,
        true,
        context.fit_scope(),
    )?;
    let (grid_bottom, grid_top) = (outer.y0, outer.y1);
    // --- Styles ---
    let frame_style = theme
        .axes
        .get_cell_frame()
        .map(|frame| crate::theme::axis::stroke_style(frame.get_stroke()))
        .transpose()?;
    // Each cell freezes the selected sides once. Common plans own ticks and
    // outer text without painting a duplicate frame or grid.
    let common_chrome = theme.axes.cell_axis_chrome();
    let mut axis_appearance = theme.theme.clone();
    axis_appearance.axes = axis_appearance
        .axes
        .clone()
        .frame(common_chrome.frame.cloned())?
        .cell_frame(None)?
        .grid(common_chrome.grid.cloned())?;
    let axis_theme = crate::text::TextRequestContext {
        theme: &axis_appearance,
        ..*theme
    };

    // X selection depends only on a column's range and X coordinates; Y
    // selection depends only on a row's range and Y coordinates. Retain the
    // complete sources across capture; outer cells alone paint their labels.

    let x_ticks = crate::data::source::collect_source((0..nx).map(|_| Ok(None)))?;
    let y_ticks = crate::data::source::collect_source((0..ny).map(|_| Ok(None)))?;
    let mut axes = MatrixAxisPlan {
        columns,
        rows,
        x_ticks,
        y_ticks,
    };
    let mut gutters = [0.0_f64; 4];
    let mut endpoint_band = [0.0_f64; 4];
    let clearance = theme.panel_edge_lengths()?;
    let edge_clearance = [
        &clearance.left,
        &clearance.right,
        &clearance.bottom,
        &clearance.top,
    ];

    let mut cells = Vec::new();
    // Only retained positions own axes, membership, geometry or a path.
    for (row, &y_var) in grid.rows().iter().enumerate() {
        let width = grid.row_width(row);
        layout::fit::reserve_growth(&mut cells, width, "Matrix cells")?;
        for col in 0..width {
            let (x0, x1) = axes.columns[col];
            let (y0, y1) = axes.rows[row];
            let cell_panel = PixelRect::new(x0, x1, y0, y1);
            // The native cell owns the polygon outline reserve. All cells in
            // a variable track use the same inset, so pairwise coordinates and
            // diagonal sources remain aligned with their frozen axes.
            let [left, right, ..] = bands.get(col).copied().unwrap_or_default();
            let [_, _, bottom, top] = bands.get(y_var).copied().unwrap_or_default();
            let (x0, x1, y0, y1) = (x0 + left, x1 - right, y0 + bottom, y1 - top);
            // Frame alignment consumes slack inside the assigned tracks.
            // Feeding this back into the track minima would move adjacent cells.
            let [l, r, ..] = frame_alignment.get(col).copied().unwrap_or_default();
            let [_, _, b, t] = frame_alignment.get(y_var).copied().unwrap_or_default();
            let (x0, x1, y0, y1) = (x0 + l, x1 - r, y0 + b, y1 - t);
            let mark_panel = PixelRect::new(
                x0 + ink.0 + 2.0 / 1024.0,
                x1 - ink.0 - 2.0 / 1024.0,
                y0 + ink.1 + 2.0 / 1024.0,
                y1 - ink.1 - 2.0 / 1024.0,
            );
            let scope = context
                .fit_scope()
                .child(layout::AddressRole::MatrixCell, cells.len())?;
            if mark_panel.width() <= 0.0 || mark_panel.height() <= 0.0 {
                return Err(scope
                    .failure(
                        layout::fit::FitKind::SpecializedGeometry,
                        "Matrix density outline reserve leaves no representable cell domain",
                    )
                    .into());
            }
            let assigned =
                context.axis_pair(crate::orchestrator::assignment::AxisPairScope::MatrixCell {
                    x: col,
                    y: y_var,
                })?;
            let projection = layout::Projection::new(
                assigned.axes[0].domain.extent.pair(),
                assigned.axes[1].domain.extent.pair(),
                mark_panel.as_tuple(),
            );
            let axis = |ticks: &layout::NumericTickPlan,
                        label: Option<&crate::Text>,
                        role: usize| {
                Ok::<_, Error>(layout::Axis {
                    source: ticks.source,
                    minor_ticks: Vec::new(),
                    minor_numeric: None,
                    // Inner cells reuse the complete tick positions but do not
                    // consume a number label or a numeric explanation.
                    numeric: if label.is_some() {
                        ticks.numeric.clone()
                    } else {
                        None
                    },
                    temporal_context: None,
                    ticks: crate::data::source::collect_source(
                        ticks.ticks.iter().map(layout::DisplayTick::try_copy),
                    )?,
                    label: label
                        .map(|source| {
                            let text = source.try_copy()?;
                            Ok::<_, Error>(if let Some(layout) = &theme.text_layouts.matrix[role] {
                                text.layout(layout.clone())
                            } else {
                                text
                            })
                        })
                        .transpose()?,
                    tick_labels_visible: label.is_some(),
                    category_labels: crate::coordinates::CategoryLabelSelection::all(),
                    explicit_ticks: false,
                    assigned_tick_width: None,
                    assigned_cells: None,
                })
            };
            let x_axis = axis(
                matrix_ticks(
                    &mut axes.x_ticks[col],
                    assigned.axes[0],
                    numeric,
                    &projection,
                    layout::AxisSide::Bottom,
                    &axis_theme,
                    &scope,
                    theme.axes.get_cell_frame(),
                )?,
                (row == ny - 1).then_some(variable_label(assigned.axes[0].base.source)),
                1,
            )?;
            let y_axis = axis(
                matrix_ticks(
                    &mut axes.y_ticks[row],
                    assigned.axes[1],
                    numeric,
                    &projection,
                    layout::AxisSide::Left,
                    &axis_theme,
                    &scope,
                    theme.axes.get_cell_frame(),
                )?,
                (col == 0).then_some(variable_label(assigned.axes[1].base.source)),
                0,
            )?;
            let cell_layout = Layout {
                projection,
                x_axis,
                y_axis,
            };
            let mut semantics = context.semantic_inputs(
                crate::orchestrator::assignment::AxisPairScope::MatrixCell { x: col, y: y_var },
            )?;
            for (semantic, tick_layout) in semantics.iter_mut().zip(&theme.text_layouts.ticks) {
                semantic.text_layout.clone_from(tick_layout);
            }
            let mounted = chart
                .payload
                .matrix_regions
                .as_ref()
                .is_some_and(|r| r.cells.contains_key(&(y_var, col)));
            let outer_bands = [
                if mounted && col == 0 { left } else { 0. },
                if mounted && row == ny - 1 { bottom } else { 0. },
            ];
            let cell_axes =
                cell_layout.measure_matrix_axes(&axis_theme, &scope, semantics, outer_bands)?;
            let overlay_proj = if y_var == col && chart.matrix_density(col) {
                let diag_y = context
                    .axis_pair(
                        crate::orchestrator::assignment::AxisPairScope::MatrixDiagonalDensity {
                            variable: col,
                        },
                    )?
                    .axes[1]
                    .domain
                    .extent
                    .pair();
                // The inner statistical projection used for overlays and
                // picking must match the actual density height, while the
                // outer frame keeps its shared measurement Y axis.
                let mut panel = mark_panel;
                panel.y1 = panel.y0
                    + panel.height()
                        * theme
                            .marks
                            .get_extents()
                            .get_matrix_density_fraction()
                            .as_f64();
                layout::Projection::new(cell_layout.projection.x_range(), diag_y, panel.as_tuple())
            } else {
                cell_layout.projection.clone()
            };
            let mut cell = MatrixCellPayload {
                density_unit: if y_var == col {
                    prepared.diagonals[col]
                        .as_ref()
                        .and_then(|d| d.units.density().cloned())
                } else {
                    None
                },
                mounted,
                address: scope.address,
                clip: cell_panel,
                plot_area: mark_panel,
                slots: [col, y_var],
                projection: overlay_proj,
                frame: {
                    let sides = theme.axes.get_cell_frame().map(|frame| frame.get_sides());
                    [
                        sides
                            .is_some_and(crate::theme::FrameSides::get_bottom)
                            .then_some([
                                Point2D::new(mark_panel.x0, mark_panel.y0),
                                Point2D::new(mark_panel.x1, mark_panel.y0),
                            ]),
                        sides
                            .is_some_and(crate::theme::FrameSides::get_left)
                            .then_some([
                                Point2D::new(mark_panel.x0, mark_panel.y0),
                                Point2D::new(mark_panel.x0, mark_panel.y1),
                            ]),
                        sides
                            .is_some_and(crate::theme::FrameSides::get_top)
                            .then_some([
                                Point2D::new(mark_panel.x0, mark_panel.y1),
                                Point2D::new(mark_panel.x1, mark_panel.y1),
                            ]),
                        sides
                            .is_some_and(crate::theme::FrameSides::get_right)
                            .then_some([
                                Point2D::new(mark_panel.x1, mark_panel.y0),
                                Point2D::new(mark_panel.x1, mark_panel.y1),
                            ]),
                    ]
                },
                marks: Vec::new(),
                axes: cell_axes,
            };
            let required = cell.axes.requirements();
            let extents = [required.left, required.right, required.bottom, required.top];
            let endpoint = cell.axes.endpoint_band(extents);
            let exposed = [col == 0, col == nx - 1, row == ny - 1, row == 0];
            for (side, exposed) in exposed.into_iter().enumerate() {
                if exposed {
                    let extent = crate::theme::composition::hard(
                        &edge_clearance[side].add_pixels(extents[side])?,
                    )?;
                    gutters[side] = gutters[side].max(extent);
                    if endpoint[side] > 0.0 {
                        endpoint_band[side] = endpoint_band[side].max(extent);
                    }
                }
            }
            if mounted {
                cells.push(cell);
                continue;
            }
            crate::data::source::reserve_source(&mut cell.marks, groups.len())?;

            if y_var == col && chart.matrix_density(col) {
                select_diagonal_kde(
                    theme,
                    &mut cell.marks,
                    &group_colors,
                    groups,
                    prepared.diagonals[col]
                        .as_ref()
                        .expect("active Matrix diagonal"),
                    &cell.projection,
                )?;
            } else {
                for (group, &color) in groups.iter().zip(&group_colors) {
                    let xs = group.samples(col);
                    let ys = group.samples(y_var);
                    require_aligned_points(xs.len(), group.alphas.len())?;
                    let ps = chart.point_style(
                        theme,
                        color,
                        theme.marks.get_points().get_radii().get_matrix(),
                    );
                    let mut batches = Vec::new();
                    for ((&xi, &yi), &alpha) in xs.iter().zip(ys).zip(&group.alphas) {
                        let (x, y) = cell_layout.projection.project(xi, yi);
                        push_point(&mut batches, Point2D::new(x, y), alpha.point(ps.clone()))?;
                    }
                    let mut offset = 0_usize;
                    crate::data::source::reserve_source(&mut cell.marks, batches.len())?;
                    for (points, style) in batches {
                        let end = offset.checked_add(points.len()).ok_or_else(|| {
                            Error::Render("Matrix point membership offset overflow".into())
                        })?;
                        let members = group.alphas.get(offset..end).ok_or_else(|| {
                            Error::Render("Matrix point membership is not aligned".into())
                        })?;
                        let members =
                            crate::data::source::collect_source(members.iter().copied().map(Ok))?;
                        cell.marks
                            .push(MatrixPrimitive::Scatter(points, members, style));
                        offset = end;
                    }
                }
            }

            // Inspect independent, unclipped ink before the selected geometry
            // applies the explicit cell clip. Matrix has no parent per-variable
            // domain feedback owner; an uncontainable automatic mark is a FIT.
            let mut full = crate::render::geometry::GeometrySnapshot::new();
            for mark in &cell.marks {
                match mark {
                    MatrixPrimitive::Scatter(points, _, style) => {
                        full.scatter_with_clip(points, style, None)?;
                    }
                    MatrixPrimitive::Polygon(points, style, ..) => {
                        full.polygon(points, style, None)?;
                    }
                }
            }
            let raw_windows = registered.raw_windows();
            if full.bounds().iter().any(|bounds| {
                (assigned.axes[0].domain.provenance == layout::RangeProvenance::Automatic
                    && raw_windows[0].is_none()
                    && (bounds.left < cell_panel.x0 || bounds.right > cell_panel.x1))
                    || (assigned.axes[1].domain.provenance == layout::RangeProvenance::Automatic
                        && raw_windows[1].is_none()
                        && (bounds.bottom < cell_panel.y0 || bounds.top > cell_panel.y1))
            }) {
                return Err(layout::fit::FitScope::new(&cell.address, 0)
                    .failure(
                        layout::fit::FitKind::SpecializedGeometry,
                        "Matrix automatic point or density ink exceeds its assigned cell",
                    )
                    .into());
            }

            cells.push(cell);
        }
    }

    let mut title_axes =
        crate::data::source::collect_source(cells.iter_mut().map(|cell| Ok(&mut cell.axes)))?;
    for side in [layout::AxisSide::Bottom, layout::AxisSide::Left] {
        layout::AxisSystemPlan::uniform_titles(
            &mut title_axes,
            side,
            &axis_theme,
            context.fit_scope(),
        )?;
    }
    // --- Legend (when hue is active) ---
    let legend_payload = if let Some(legend) = &legend {
        let right_edge = outer.x1;
        let top_edge = grid_top;
        let legend_w = legend.allocation_width();
        let legend_h = legend.allocation_height();
        let left = right_edge - legend_w;
        let bottom = match chart.legend_position_spec() {
            LegendPosition::OutsideRight => f64::midpoint(grid_bottom, top_edge) - legend_h / 2.0,
            LegendPosition::OutsideRightBottom => grid_bottom,
            _ => top_edge - legend_h,
        }
        .max(0.0);
        Some(legend.select(legend.box_at(left, bottom)?)?)
    } else {
        None
    };

    let layout = Layout::envelope(outer);

    let mut result = PlotRenderResult::new(
        layout,
        crate::orchestrator::registration::guide_descriptor(Some(context.registered))?,
    )
    .with_self_managed_decorations();
    result.grid_axis_gutters = Some(gutters.map(f64::ceil));
    let payload = MatrixPayload {
        grid: grid.clone(),
        cells,
        frame_style,
        // Only a band set by endpoint ink on an exposed grid edge persists.
        endpoint_band: std::array::from_fn(|side| {
            if endpoint_band[side] >= gutters[side] {
                endpoint_band[side].ceil()
            } else {
                0.0
            }
        }),
        legend: legend_payload,
    };
    let geometry = payload.geometry()?;
    result.marks = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Matrix(payload),
            geometry,
        },
    )?);
    result.self_managed_legend = legend;
    result.matrix_axes = Some(crate::data::source::source_arc(axes)?);
    Ok(result)
}

#[derive(Debug)]
pub(crate) struct MatrixAxisPlan {
    columns: Vec<(f64, f64)>,
    rows: Vec<(f64, f64)>,
    x_ticks: Vec<Option<MatrixTickCache>>,
    y_ticks: Vec<Option<MatrixTickCache>>,
}

#[derive(Debug)]
struct MatrixTickCache {
    plan: layout::NumericTickPlan,
    standard: layout::CoordinateLayoutInputs,
    range: [u64; 2],
    span: [u64; 2],
    side: layout::AxisSide,
    corner_frame: Option<crate::theme::FrameTheme>,
    operation: crate::font::canonical::OperationContext,
}

#[expect(
    clippy::too_many_arguments,
    reason = "the variable's real assigned axis and checked numeric binding accompany its selected geometry"
)]
fn matrix_ticks<'a>(
    cached: &'a mut Option<MatrixTickCache>,
    axis: crate::orchestrator::assignment::AssignedAxisRef<'_>,
    binding: crate::numeric::source::NumericBinding<'_>,
    projection: &layout::Projection,
    side: layout::AxisSide,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
    corner_frame: Option<&crate::theme::FrameTheme>,
) -> Result<&'a layout::NumericTickPlan, crate::layout::fit::PlanError> {
    let environment = theme.text.prepared_font_environment()?;
    let operation = environment
        .operation()
        .map_err(|error| Error::Render(error.to_string().into()))?;

    let range = axis.domain.extent.pair();
    let range_bits = [range.0.to_bits(), range.1.to_bits()];
    let panel = projection.panel_box();
    let span = match side {
        layout::AxisSide::Bottom => [panel.x0.to_bits(), panel.x1.to_bits()],
        layout::AxisSide::Left => [panel.y0.to_bits(), panel.y1.to_bits()],
    };
    let matches = if let Some(cached) = cached.as_ref() {
        cached.operation.same_operation(&operation)
            && cached.range == range_bits
            && cached.span == span
            && cached.side == side
            && cached.corner_frame.as_ref() == corner_frame
            && cached.standard.matches(theme)?
    } else {
        false
    };
    if !matches {
        // Each cache belongs to exactly one variable and direction in this
        // immutable Matrix occurrence. The operation's numeric presentation
        // identity additionally includes its original key and X/Y role.
        let request = crate::numeric::source::AxisRequest::actual(binding, axis, projection, side)?;
        let plan = layout::NumericTickPlan::measure_selected_source(
            range,
            crate::coordinates::TickGeneration::automatic(),
            layout::panel::TickCoordinates::Data,
            projection,
            side,
            theme,
            request.as_ref(),
            scope,
            corner_frame,
        )?;

        *cached = Some(MatrixTickCache {
            plan,
            standard: layout::CoordinateLayoutInputs::new(theme)?,
            range: range_bits,
            span,
            side,
            corner_frame: corner_frame.cloned(),
            operation,
        });
    }
    cached
        .as_ref()
        .map(|cached| &cached.plan)
        .ok_or_else(|| Error::Render("matrix tick selection is missing".into()).into())
}

fn matrix_legend(
    context: &PlotMeasureContext<'_, '_>,
    available: (f64, Option<f64>),
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<crate::layout::fit::FitOutcome<Option<Legend>>, Error> {
    use crate::layout::fit::FitOutcome;
    if context.guides.use_kind != crate::decorations::legend::discrete::scoped::GuideUse::Local {
        return Ok(FitOutcome::Measured(None));
    }
    let Some(descriptor) =
        crate::orchestrator::registration::guide_descriptor(Some(context.registered))?
    else {
        return Ok(FitOutcome::Measured(None));
    };
    let scope = scope.child(crate::layout::AddressRole::InsideGuide, 0)?;
    match Legend::measure_assigned(
        descriptor,
        available,
        GuidePlacement::Outside { horizontal: false },
        false,
        theme,
        &mut false,
        &scope,
    )? {
        FitOutcome::Measured(legend) => Ok(FitOutcome::Measured(Some(legend))),
        FitOutcome::Miss(reason) => Ok(FitOutcome::Miss(reason)),
    }
}

fn matrix_guide_entries(
    chart: &crate::builder::PlotDescription,
    groups: &[HueGroup],
    group_colors: &[(u8, u8, u8)],
    theme: &crate::theme::ResolvedTheme,
) -> Result<Vec<GuideSourceKey>, Error> {
    if !groups.iter().any(|group| group.identity.hue.is_some())
        || chart.legend_policy_spec() == crate::guides::LegendPolicy::Hidden
    {
        return Ok(Vec::new());
    }
    let density = chart.matrix_has_density();
    if !density && !chart.matrix_has_points() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    crate::data::source::reserve_source(&mut entries, groups.len())?;
    for (group, &color) in groups
        .iter()
        .zip(group_colors)
        .filter(|(group, _)| group.identity.hue.is_some())
    {
        let mut entry = GuideSourceKey::collective(
            chart.collective_legend_identity(&group.identity)?,
            chart,
            false,
        )?;
        if chart.matrix_has_points() {
            entry = entry.with_point(
                chart.legend_point_style(
                    theme,
                    color,
                    theme.marks.get_points().get_radii().get_matrix(),
                ),
                PointRole::Primary,
            );
        }
        if density {
            entry = entry.with_fill(
                theme.marks.get_fills().get_densities().get_matrix_density(),
                color,
                FillRole::MatrixDensity,
            );
        }
        entries.push(entry);
    }
    Ok(entries)
}

fn convert_groups(
    groups: &mut [HueGroup],
    index: usize,
    units: &super::kde_units::KdeUnits,
) -> crate::Result<()> {
    for group in groups {
        units.samples(
            group.columns[index].as_mut().expect("active variable"),
            &mut group.bandwidths[index],
        )?;
    }
    Ok(())
}

fn matrix_density_grid(
    chart: &crate::builder::PlotDescription,
    groups: &[HueGroup],
    col_idx: usize,
    range: (f64, f64),
    column: &str,
) -> Result<Vec<f64>, Error> {
    super::kde::grid::resolved_grid(
        groups.iter().map(|group| {
            (
                group.samples(col_idx),
                group.bandwidths[col_idx].expect("active Matrix diagonal"),
            )
        }),
        range.0,
        range.1,
        chart.density_kernel_spec(),
        KDE_POINTS,
    )
    .map_err(|error| error.with_prefix(&format!("matrix: column {column:?}")))
}

fn prepare_density(
    chart: &crate::builder::PlotDescription,
    groups: &mut [HueGroup],
    col_idx: usize,
    column: &str,
    mut grid_pts: Vec<f64>,
    count: usize,
    units: super::kde_units::KdeUnits,
) -> Result<(MatrixDensity, f64), Error> {
    // The common denominator spans all groups, even if only one group is
    // requested for an independent scientific result.
    let n_total = count as f64;
    let mut curves = crate::data::source::collect_source(groups.iter().map(|group| {
        let values = super::kde::evaluate(
            chart.density_kernel_spec(),
            group.samples(col_idx),
            &grid_pts,
            group.bandwidths[col_idx].expect("active Matrix diagonal"),
        )
        .map_err(|error| {
            let context = matrix_group_context(
                column,
                chart
                    .legend_group_values()
                    .map(crate::CategoryValues::original_name),
                chart
                    .legend_hue_values()
                    .map(crate::CategoryValues::original_name),
                group,
            );
            error.with_prefix(&format!("matrix: {context}"))
        })?;
        let weight = group.samples(col_idx).len() as f64 / n_total;
        let curve = MatrixCurve { values, weight };
        if curve.weighted_values().any(|density| !density.is_finite()) {
            let context = matrix_group_context(
                column,
                chart
                    .legend_group_values()
                    .map(crate::CategoryValues::original_name),
                chart
                    .legend_hue_values()
                    .map(crate::CategoryValues::original_name),
                group,
            );
            return Err(Error::Data(
                format!("matrix: {context} produced non-finite weighted KDE density").into(),
            ));
        }
        Ok(curve)
    }))?;
    units.curve(&mut grid_pts, curves.iter_mut().map(|c| &mut c.values))?;
    convert_groups(groups, col_idx, &units)?;
    let d_max = curves
        .iter()
        .flat_map(MatrixCurve::weighted_values)
        .fold(0.0_f64, f64::max);
    if !d_max.is_finite() {
        return Err(Error::Data(
            format!("matrix: column {column:?} produced non-finite KDE density").into(),
        ));
    }
    Ok((
        MatrixDensity {
            units,
            positions: grid_pts,
            curves,
            count,
        },
        d_max,
    ))
}

/// Project root-prepared KDE curves into admitted cell operands.
fn select_diagonal_kde(
    theme: &crate::text::TextRequestContext<'_, '_>,
    marks: &mut Vec<MatrixPrimitive>,
    group_colors: &[(u8, u8, u8)],
    groups: &[HueGroup],
    density: &MatrixDensity,
    projection: &layout::Projection,
) -> Result<(), Error> {
    let (x0, y0) = projection.project(projection.x_range().0, 0.0);
    let (x1, _) = projection.project(projection.x_range().1, 0.0);

    if density.curves.len() != group_colors.len() || groups.len() != group_colors.len() {
        return Err(Error::Render(
            "matrix density groups differ from mapped colors".into(),
        ));
    }
    for ((curve, &color), group) in density.curves.iter().zip(group_colors).zip(groups) {
        let mut poly = Vec::new();
        crate::data::source::reserve_source(&mut poly, density.positions.len() + 2)?;
        poly.push(Point2D::new(x0, y0));
        for (i, (&x, d)) in density
            .positions
            .iter()
            .zip(curve.weighted_values())
            .enumerate()
        {
            let (px, py) = projection.project(x, d);
            let point = Point2D::new(px, py);
            let closure = if i == 0 {
                Some(Point2D::new(x0, y0))
            } else if i + 1 == curve.values.len() {
                Some(Point2D::new(x1, y0))
            } else {
                None
            };
            if let Some(closure) = closure {
                if points_share_canonical_position(point, closure, "matrix KDE closure")? {
                    poly.push(closure);
                    continue;
                }
            }
            poly.push(point);
        }
        poly.push(Point2D::new(x1, y0));
        let fill = fill_style(
            group.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_densities()
                .get_matrix_density()
                .backend_style(color),
        );
        marks.push(MatrixPrimitive::Polygon(
            poly,
            fill,
            group.key.clone(),
            group.source_rows.clone(),
        ));
    }
    Ok(())
}

fn observed_groups(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
) -> crate::Result<crate::data::ObservedCollectives> {
    crate::data::observed_collectives(data, chart.group_col(), chart.hue_col(), None, "matrix")
}

/// Build graphical groups while preserving hue as color-only metadata.
fn build_groups(
    chart: &crate::builder::PlotDescription,
    cols: &[Option<&crate::NumericValues>],
    data: crate::data::PlotData<'_, '_>,
    channels: crate::data::ObservedCollectives,
    collectives: Option<&[crate::data::CollectivePair]>,
    density: impl Fn(usize) -> Option<usize>,
) -> Result<(Vec<HueGroup>, Vec<String>), Error> {
    let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
    let columns = extract_columns_f64(data, cols)?;
    let hue_levels = channels.hue_levels;
    let identities = collectives.unwrap_or(&channels.identities);
    let capture_members = data.source_resources().pick_collector.is_some()
        && (0..cols.len()).any(|index| density(index).is_some());

    let mut groups = Vec::new();
    crate::data::source::reserve_source(&mut groups, identities.len())?;
    let mut rows = Vec::new();
    crate::data::source::reserve_source(&mut rows, channels.rows.len())?;
    for identity in identities {
        rows.clear();

        rows.extend(
            channels
                .rows
                .iter()
                .enumerate()
                .filter_map(|(row, row_identity)| (row_identity == identity).then_some(row)),
        );
        if rows.is_empty() {
            continue;
        }

        if let Some(hue) = &identity.hue {
            if !hue_levels.contains(hue) {
                return Err(Error::Data(
                    format!("matrix: hue {hue:?} is absent from the prepared domain").into(),
                ));
            }
        }
        groups.push(HueGroup {
            identity: crate::data::source::copy_source_pair(identity)?,
            collapsed: channels.collapsed,
            key: crate::elements::ops::primary_row_group_key(chart, data.row_index(rows[0])),
            source_rows: if capture_members {
                chart
                    .source_row_map()
                    .map(|ids| {
                        let slots = crate::data::source::collect_source(
                            rows.iter().map(|&row| Ok(data.row_index(row))),
                        )?;
                        crate::data::source::source_arc(ids.select(&slots)?)
                    })
                    .transpose()?
            } else {
                None
            },
            fill_alpha: None,
            alphas: crate::data::source::collect_source(
                rows.iter()
                    .map(|row| ObservationAlpha::resolve(data, &alpha, *row)),
            )?,
            columns: crate::data::source::collect_source(columns.iter().map(|column| {
                column
                    .as_ref()
                    .map(|column| {
                        crate::data::source::collect_source(rows.iter().map(|row| Ok(column[*row])))
                    })
                    .transpose()
            }))?,
            bandwidths: Vec::new(),
        });
    }
    if groups.is_empty() {
        return Err(Error::Data("matrix: no valid finite rows".into()));
    }
    validate_group_kdes(
        chart,
        &mut groups,
        cols,
        chart
            .legend_group_values()
            .map(crate::CategoryValues::original_name),
        chart
            .legend_hue_values()
            .map(crate::CategoryValues::original_name),
        density,
    )?;
    Ok((groups, hue_levels))
}

fn validate_group_kdes(
    chart: &crate::builder::PlotDescription,
    groups: &mut [HueGroup],
    columns: &[Option<&crate::NumericValues>],
    group_column: Option<&str>,
    hue_column: Option<&str>,
    density: impl Fn(usize) -> Option<usize>,
) -> Result<(), Error> {
    for group in groups {
        group.bandwidths =
            crate::data::source::collect_source(columns.iter().enumerate().map(|(i, column)| {
                let Some(variable) = density(i) else {
                    return Ok(None);
                };
                let column = column.expect("active Matrix diagonal").name();
                let entry = chart
                    .matrix_variables()
                    .expect("actual matrix")
                    .get_at(variable)
                    .expect("active Matrix diagonal");
                super::kde::WidthFit::new(chart, chart.matrix_source(entry))
                    .unweighted(group.samples(i), group.alphas.iter().map(|a| a.slot))
                    .map(Some)
                    .map_err(|error| {
                        error.with_prefix(&format!(
                            "matrix: {}",
                            matrix_group_context(column, group_column, hue_column, group)
                        ))
                    })
            }))?;
    }
    Ok(())
}

struct MatrixRange {
    support: (f64, f64),
    domain: (f64, f64),
}

fn matrix_support_range(
    groups: &[HueGroup],
    column_index: usize,
    column: &str,
    group_column: Option<&str>,
    hue_column: Option<&str>,
) -> Result<MatrixRange, Error> {
    let mut support_low = f64::INFINITY;
    let mut support_high = f64::NEG_INFINITY;
    for group in groups {
        let samples = group.samples(column_index);
        let minimum = samples.iter().copied().fold(f64::INFINITY, f64::min);
        let maximum = samples.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let bandwidth = group.bandwidths[column_index].expect("active Matrix diagonal");
        let low = minimum - 3.0 * bandwidth;
        let high = maximum + 3.0 * bandwidth;
        if !low.is_finite() || !high.is_finite() || low >= high {
            let context = matrix_group_context(column, group_column, hue_column, group);
            return Err(Error::Data(
                format!("matrix: {context} cannot produce finite KDE support").into(),
            ));
        }
        support_low = support_low.min(low);
        support_high = support_high.max(high);
    }

    let span = support_high - support_low;
    let margin = span * 0.05;
    let range = (support_low - margin, support_high + margin);
    if !span.is_finite()
        || span <= 0.0
        || !range.0.is_finite()
        || !range.1.is_finite()
        || range.0 >= range.1
    {
        let context = match (group_column, hue_column) {
            (Some(group), Some(hue)) => format!(
                "column {column:?} across graphical group {group:?} with hue column {hue:?}"
            ),
            (Some(group), None) => {
                format!("column {column:?} across graphical group column {group:?}")
            }
            (None, Some(hue)) => {
                format!("column {column:?} across hue column {hue:?} groups")
            }
            (None, None) => format!("column {column:?}"),
        };
        return Err(Error::Data(
            format!("matrix: {context} cannot produce a finite shared KDE support range").into(),
        ));
    }
    Ok(MatrixRange {
        support: (support_low, support_high),
        domain: range,
    })
}

fn matrix_group_context(
    column: &str,
    group_column: Option<&str>,
    hue_column: Option<&str>,
    group: &HueGroup,
) -> String {
    match (
        group_column,
        hue_column,
        group.identity.group.as_deref(),
        group.identity.hue.as_deref(),
        group.collapsed,
    ) {
        (Some(group_column), _, Some(value), _, true)
        | (Some(group_column), None, Some(value), None, false) => {
            format!("column {column:?} in graphical group {group_column:?}={value:?}")
        }
        (Some(group_column), Some(hue_column), Some(group_value), Some(hue_value), false) => format!(
            "column {column:?} in graphical group {group_column:?}={group_value:?} with hue {hue_column:?}={hue_value:?}"
        ),
        (None, Some(hue_column), None, Some(value), _) => {
            format!("column {column:?} in hue {hue_column:?}={value:?}")
        }
        _ => format!("column {column:?} in the ungrouped data"),
    }
}

fn extract_columns_f64(
    data: crate::data::PlotData<'_, '_>,
    cols: &[Option<&crate::NumericValues>],
) -> Result<Vec<Option<Vec<f64>>>, Error> {
    let columns = crate::data::source::collect_source(cols.iter().map(|column| {
        column
            .map(|column| crate::data::strict_finite_f64(data, column.raw_name(), "matrix"))
            .transpose()
    }))?;
    if columns
        .iter()
        .flatten()
        .any(|column| column.len() != data.height())
    {
        return Err(Error::Data("matrix: column length mismatch".into()));
    }
    Ok(columns)
}
