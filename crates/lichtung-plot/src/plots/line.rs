//! Root-prepared ordered series, trajectories, and source-ordered paths.

use super::point_labels::{LabelAnchor, LabelGroup, PlacedLabel, PlacedLabels};
use crate::alpha::{
    marks::{fill_style, line_style, point_ink, push_point, ObservationAlpha},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::builder::PlotDescription;
use crate::coordinates::scale::SegmentPiece;
use crate::data::{category::CategoryKey, CollectivePair, GroupKey, PlotData};
use crate::decorations::legend::source::{FillRole, LayerLabelContext, LineRole, PointRole};
use crate::decorations::legend::GuideSourceKey;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::{
    with_clip, Backend, FillStyle, LineStyle, PlacedText, Point2D, PointStyle, TextAnchor,
};
use crate::spec::{LinePathStyle, PlotMeasureContext};
use crate::theme::{AccentColors, CategoryColors};
#[cfg(test)]
use crate::Plot;
use crate::{plots::PlotKind, Error};

#[cfg(test)]
mod labels_tests;
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(crate) struct PreparedLine {
    mark_ranges: [(f64, f64); 2],
    groups: Vec<LineGroup>,
    layers: Vec<PointLayer>,
    primary_accent_slots: usize,
}

#[derive(Debug)]
struct LineGroup {
    key: Option<GroupKey>,
    identity: Option<CollectivePair>,
    points: Vec<LinePoint>,
    line_alpha: Option<ResolvedAlpha>,
    fill_alpha: Option<ResolvedAlpha>,
}

#[derive(Debug)]
struct LinePoint {
    x: f64,
    exact_x: Option<i128>,
    y: f64,
    interval: Option<(f64, f64)>,
    hue_key: Option<CategoryKey>,
    alpha: ObservationAlpha,
}

#[derive(Debug)]
struct PointLayer {
    points: Vec<(f64, f64)>,
    source_index: usize,
}

#[derive(Debug)]
pub(crate) struct LinePayload {
    clip: crate::layout::PixelRect,
    pub(crate) marks: Vec<LineMark>,
    // Includes routes with no drawable connector in this occurrence.
    routes: Vec<(Option<GroupKey>, usize)>,
    layers: Vec<LineOverlayPayload>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

#[derive(Debug)]
struct LineOverlayPayload {
    source_index: usize,
    points: Vec<Point2D>,
    style: PointStyle,
    labels: LayerText,
}

#[derive(Debug)]
enum LayerText {
    Literal {
        text: Vec<PlacedText>,
        slots: Vec<usize>,
    },
    Bound {
        labels: PlacedLabels,
        meta: Vec<crate::elements::drawn_store::ScatterPointMeta>,
    },
}

/// Point layers are independent row sets, even in a selected Line overlay.
/// A shared range can expose rows outside the source's own requested window.
pub(crate) fn label_census(
    host: &crate::orchestrator::registration::PlotRegistration<'_>,
    reg: &crate::orchestrator::registration::PlotRegistration<'_>,
    filter: [bool; 2],
    mut push: impl FnMut(
        crate::elements::point_labels::LabelRecord,
        &crate::Text,
        &crate::theme::TextTheme,
    ) -> crate::Result<()>,
) -> crate::Result<()> {
    let crate::orchestrator::registration::PreparedFamily::Line { marks, .. } = &reg.family else {
        return Ok(());
    };
    if marks.layers.is_empty() {
        return Ok(());
    }
    let contains = super::point_labels::label_windows(host, reg, filter)?;
    for layer in &marks.layers {
        let index = layer.source_index;
        let source = &reg.source.point_layers()[index];
        if (source.literal_labels().is_none() && source.bound_labels().is_none())
            || !crate::elements::primary_emit::resolve_aux_layer_visible(
                reg.source,
                &source.identity,
            )
        {
            continue;
        }
        let mut rows = Vec::new();
        for (slot, &(x, y)) in layer.points.iter().enumerate() {
            crate::operation::check()?;
            if contains(x, y) {
                crate::render::backend::reserve_text_records(&mut rows, 1)?;
                rows.push((slot, ()));
            }
        }
        if let Some(group) = LabelGroup::supplemental(reg, index) {
            group.census(rows, &mut push)?;
        } else if let Some(values) = source.literal_labels() {
            let role = source
                .label_appearance(&reg.appearance.typography.annotations.point_layer_label)?;
            let appearance =
                crate::text::TextAppearance::from(&role).layout(source.label_layout.as_ref());
            let eligible =
                crate::data::source::collect_source(rows.iter().map(|&(slot, ())| Ok(slot)))?;
            for &slot in &eligible {
                if appearance.includes(slot, &eligible) {
                    let label = values
                        .get(slot)
                        .flatten()
                        .expect("prepared point layer label");
                    push(
                        crate::elements::point_labels::LabelRecord::new(None, slot),
                        &crate::Text::new(label),
                        &role,
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// Resolve one prepared path's painted hard span before parent allocation.
pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Line { marks, .. } => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Line intrinsic requires root-prepared paths".into()))?;

    let count = prepared.groups.iter().try_fold(0_u128, |total, group| {
        total
            .checked_add(group.points.len() as u128)
            .ok_or_else(|| Error::Render("Line primary vertex cardinality overflowed".into()))
    })?;
    if count == 0 {
        return Err(Error::Render(
            "Line has no prepared primary vertices".into(),
        ));
    }
    let path_style = if chart.kind() == PlotKind::Line {
        theme.marks.get_data_lines().get_series_line()
    } else {
        theme.marks.get_data_lines().get_path_line()
    }
    .backend_style((0, 0, 0));
    let mut path = 0.0_f64;
    for group in &prepared.groups {
        path = path.max(crate::render::geometry::line_ink_width(&line_style(
            group.line_alpha,
            path_style.clone(),
        ))?);
    }
    let points_visible = chart.kind() == PlotKind::Trajectory || chart.markers_visible();
    let mark = if points_visible {
        let radius = if chart.kind() == PlotKind::Line {
            theme.marks.get_points().get_radii().get_path()
        } else {
            theme.marks.get_points().get_radii().get_trajectory()
        };
        let point_style = chart.point_style(theme, (0, 0, 0), radius);
        point_ink(
            &point_style,
            prepared.groups.iter().flat_map(|group| {
                group
                    .points
                    .iter()
                    .map(|point| (point.x, point.y, point.alpha))
            }),
        )?
        .map_or((0.0, 0.0), crate::alpha::marks::PointInk::dimensions)
    } else {
        (0.0, 0.0)
    };
    let mut ribbon = (0.0_f64, 0.0_f64);
    if chart.kind() == PlotKind::Line && chart.line_band_configured() {
        for group in &prepared.groups {
            if !group.points.iter().all(|point| point.interval.is_some()) {
                continue;
            }
            let ink = crate::render::geometry::rectangular_fill_ink_outset(&fill_style(
                group.fill_alpha,
                theme
                    .marks
                    .get_fills()
                    .get_bands()
                    .get_line_band()
                    .backend_style((0, 0, 0)),
            ))?;
            ribbon = (ribbon.0.max(ink.0), ribbon.1.max(ink.1));
        }
    }
    let raw_windows = registered.expect("prepared occurrence").raw_windows();
    Ok((
        if raw_windows[0].is_none() {
            mark.0.max(path).max(ribbon.0)
        } else {
            0.0
        },
        if raw_windows[1].is_none() {
            mark.1.max(path).max(ribbon.1)
        } else {
            0.0
        },
    ))
}

#[derive(Debug)]
pub(crate) enum LineMark {
    Ribbon(Vec<Point2D>, FillStyle, Option<GroupKey>),
    Line {
        points: Vec<Point2D>,
        style: LineStyle,
        group_key: Option<GroupKey>,
        /// True only across a paint boundary on the same continuous route.
        continues: bool,
    },
    Points(
        Vec<Point2D>,
        PointStyle,
        Option<GroupKey>,
        Vec<crate::elements::drawn_store::ScatterPointMeta>,
    ),
}

fn subdivide_custom_segment(
    a: (f64, f64),
    b: (f64, f64),
    project: &impl Fn(f64, f64) -> Point2D,
) -> Vec<SegmentPiece<Vec<Point2D>>> {
    const TOL_SQ: f64 = 0.25 * 0.25;
    const MAX_DEPTH: u8 = 10;
    fn is_finite(p: Point2D) -> bool {
        p.x.is_finite() && p.y.is_finite()
    }
    fn point_seg_dist_sq(p: Point2D, a: Point2D, b: Point2D) -> f64 {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len_sq = dx * dx + dy * dy;
        if len_sq == 0.0 {
            let ex = p.x - a.x;
            let ey = p.y - a.y;
            return ex * ex + ey * ey;
        }
        let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0);
        let cx = a.x + t * dx;
        let cy = a.y + t * dy;
        let ex = p.x - cx;
        let ey = p.y - cy;
        ex * ex + ey * ey
    }
    fn rec(
        a: (f64, f64),
        pa: Point2D,
        b: (f64, f64),
        pb: Point2D,
        depth: u8,
        project: &impl Fn(f64, f64) -> Point2D,
        out: &mut Vec<Option<Point2D>>,
    ) {
        let mid = (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1));
        let pm = project(mid.0, mid.1);
        let finite_all = is_finite(pa) && is_finite(pb) && is_finite(pm);
        let need_split = if depth >= MAX_DEPTH {
            false
        } else if !finite_all {
            depth < 6
        } else if depth < 2 {
            true
        } else {
            point_seg_dist_sq(pm, pa, pb) > TOL_SQ
        };
        if need_split {
            rec(a, pa, mid, pm, depth + 1, project, out);
            rec(mid, pm, b, pb, depth + 1, project, out);
        } else {
            out.push(is_finite(pb).then_some(pb));
        }
    }
    let pa = project(a.0, a.1);
    let pb = project(b.0, b.1);
    let mut samples = vec![is_finite(pa).then_some(pa)];
    rec(a, pa, b, pb, 0, project, &mut samples);
    let mut runs = Vec::new();
    let mut cur = Vec::new();
    let mut from_start = true;
    for sample in samples {
        if let Some(pt) = sample {
            if cur.last().is_none_or(|prev: &Point2D| {
                prev.x.to_bits() != pt.x.to_bits() || prev.y.to_bits() != pt.y.to_bits()
            }) {
                cur.push(pt);
            }
        } else {
            if cur.len() >= 2 {
                runs.push(SegmentPiece {
                    points: std::mem::take(&mut cur),
                    from_start,
                    to_end: false,
                });
            } else {
                cur.clear();
            }
            from_start = false;
        }
    }
    // A wholly finite segment collapsed to one point still connects its
    // neighbors. Retain this fact until we decide which strokes to emit.
    if cur.len() >= 2 || (from_start && !cur.is_empty()) {
        runs.push(SegmentPiece {
            points: cur,
            from_start,
            to_end: true,
        });
    }
    runs
}

fn push_custom_runs(
    marks: &mut Vec<LineMark>,
    runs: Vec<SegmentPiece<Vec<Point2D>>>,
    style: &LineStyle,
    group_key: Option<&GroupKey>,
    connected: bool,
) -> Result<bool, Error> {
    if matches!(runs.as_slice(), [piece] if piece.points.len() == 1) {
        return Ok(connected);
    }
    crate::data::source::reserve_source(marks, runs.len())?;
    let reaches_end = runs.last().is_some_and(|last| last.to_end);
    for piece in runs {
        marks.push(LineMark::Line {
            points: piece.points,
            style: style.clone(),
            group_key: group_key.cloned(),
            continues: connected && piece.from_start,
        });
    }
    Ok(reaches_end)
}

impl PreparedLine {
    pub(crate) fn group_keys(&self) -> impl Iterator<Item = &GroupKey> {
        self.groups.iter().filter_map(|group| group.key.as_ref())
    }

    pub(crate) fn complete_band(&self) -> bool {
        !self.groups.is_empty()
            && self
                .groups
                .iter()
                .all(|g| g.points.iter().all(|p| p.interval.is_some()))
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let line = if chart.kind() == PlotKind::Line {
            theme.marks.get_data_lines().get_series_line()
        } else {
            theme.marks.get_data_lines().get_path_line()
        };
        let radius = if chart.kind() == PlotKind::Line {
            theme.marks.get_points().get_radii().get_path()
        } else {
            theme.marks.get_points().get_radii().get_trajectory()
        };
        let point = chart.point_style(theme, (0, 0, 0), radius);
        let band = theme.marks.get_fills().get_bands().get_line_band();
        for group in &self.groups {
            let unit = AlphaUnit::series(chart, group.identity.as_ref())?;
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Series,
                unit.clone(),
                group.line_alpha,
                line.backend_style((0, 0, 0)),
                false,
            )?;
            if chart.kind() == PlotKind::Trajectory || chart.markers_visible() {
                for vertex in &group.points {
                    guide.point(AlphaGlyphRole::Primary, vertex.alpha, point.clone(), false)?;
                }
            }
            if chart.kind() == PlotKind::Line
                && chart.line_band_configured()
                && group.points.iter().all(|point| point.interval.is_some())
            {
                guide.fill(
                    AlphaGlyphRole::Fill,
                    AlphaUnitKind::Series,
                    unit,
                    group.fill_alpha,
                    band.backend_style((0, 0, 0)),
                    band.get_outline()
                        .is_some_and(|outline| outline.mapped_width().is_some()),
                )?;
            }
        }
        Ok(())
    }

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<(CategoryColors, AccentColors), Error> {
        let map = binding.resolve(binding.values(), theme, resources)?;
        let slots = self
            .primary_accent_slots
            .checked_add(self.layers.len())
            .ok_or_else(|| Error::Render("Line accent slot count overflowed".into()))?;
        let accent = AccentColors::resolve(theme.marks.get_accents(), slots)?;
        Ok((map, accent))
    }

    fn group_color(
        chart: &crate::builder::PlotDescription,
        group: &LineGroup,
        theme: &crate::theme::ResolvedTheme,
        map: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<(u8, u8, u8), Error> {
        let hue_paths = chart.kind() == PlotKind::LinePath
            && chart.line_path_style_spec() == LinePathStyle::Hue;
        if chart.kind() == PlotKind::Line {
            if let Some(hue) = group
                .identity
                .as_ref()
                .and_then(|identity| identity.hue.as_deref())
            {
                map.color(hue)
            } else {
                accent.color(0)
            }
        } else if hue_paths {
            let hue = group
                .identity
                .as_ref()
                .and_then(|identity| identity.hue.as_deref())
                .ok_or_else(|| {
                    Error::Render("line path: hue-styled path has no resolved hue index".into())
                })?;
            map.color(hue)
        } else {
            Ok(theme.marks.get_neutral_paints().get_path().as_rgb())
        }
    }
    pub(crate) fn checked_primary_mark_count(&self) -> Result<u128, Error> {
        self.groups.iter().try_fold(0_u128, |count, group| {
            count
                .checked_add(group.points.len() as u128)
                .ok_or_else(|| Error::Render("Line primary vertex count overflowed".into()))
        })
    }

    pub(crate) fn group_order(
        &self,
        chart: &crate::builder::PlotDescription,
        collectives: Option<&[crate::data::CollectivePair]>,
        groups: Option<&[String]>,
    ) -> Result<Vec<usize>, Error> {
        let collective = chart.line_uses_hue_partition();
        let mut order = crate::data::source::collect_source((0..self.groups.len()).map(Ok))?;
        crate::data::source::sort_source_by(&mut order, |a, b| {
            let key = |index: usize| {
                let group = &self.groups[index];
                group
                    .identity
                    .as_ref()
                    .and_then(|identity| {
                        if collective {
                            collectives
                                .and_then(|pairs| pairs.iter().position(|pair| pair == identity))
                        } else {
                            groups.and_then(|levels| {
                                levels
                                    .iter()
                                    .position(|level| Some(level) == identity.group.as_ref())
                            })
                        }
                    })
                    .unwrap_or(index)
            };
            (key(*a), *a).cmp(&(key(*b), *b))
        })?;
        Ok(order)
    }

    /// Exact legend glyphs from prepared semantic groups; no assigned panel,
    /// source reprojection, or font environment is needed.
    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[usize],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let (map, accent) = self.resolved_colors(binding, theme, operation)?;
        self.guide_entries_with_colors(chart, binding, theme, order, &map, &accent)
    }

    fn guide_entries_with_colors(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,

        order: &[usize],
        map: &CategoryColors,
        accent: &AccentColors,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let mut entries = Vec::new();
        let hue_paths = chart.kind() == PlotKind::LinePath
            && chart.line_path_style_spec() == LinePathStyle::Hue;
        for &index in order {
            let group = &self.groups[index];
            let color = Self::group_color(chart, group, theme, map, accent)?;
            let Some(identity) = group
                .identity
                .as_ref()
                .filter(|identity| identity.hue.is_some())
            else {
                continue;
            };

            let has_fill = chart.kind() == PlotKind::Line
                && group.points.iter().all(|point| point.interval.is_some());
            let (line, line_role) = if chart.kind() == PlotKind::Line {
                (
                    theme.marks.get_data_lines().get_series_line(),
                    LineRole::SeriesLine,
                )
            } else {
                (
                    theme.marks.get_data_lines().get_path_line(),
                    LineRole::PathLine,
                )
            };
            crate::data::source::reserve_source(&mut entries, 1)?;
            let identity = chart.collective_legend_identity(identity)?;
            let mut key = GuideSourceKey::collective(identity, chart, false)?
                .with_line(line.backend_style(color), line_role);
            if chart.markers_visible() {
                key = key.with_point(
                    chart.point_style(
                        theme,
                        color,
                        if chart.kind() == PlotKind::Line {
                            theme.marks.get_points().get_radii().get_path()
                        } else {
                            theme.marks.get_points().get_radii().get_trajectory()
                        },
                    ),
                    PointRole::Primary,
                );
            }
            if has_fill {
                key = key.with_fill(
                    theme.marks.get_fills().get_bands().get_line_band(),
                    color,
                    FillRole::LineBand,
                );
            }
            entries.push(key);
        }
        if chart.kind() != PlotKind::Line
            && (chart.kind() == PlotKind::Trajectory || chart.markers_visible())
            && !hue_paths
        {
            let levels = binding.values();
            crate::data::source::reserve_source(&mut entries, levels.clone().count())?;
            for label in levels.filter(|label| binding.local_values().any(|value| value == *label))
            {
                entries.push(
                    GuideSourceKey::row_hue(chart.point_legend_identity(label)?)?.with_point(
                        chart.point_style(
                            theme,
                            map.color(label)?,
                            theme.marks.get_points().get_radii().get_trajectory(),
                        ),
                        PointRole::Primary,
                    ),
                );
            }
        }
        for layer in &self.layers {
            let index = layer.source_index;
            let source = &chart.point_layers()[index];
            if !crate::elements::primary_emit::resolve_aux_layer_visible(chart, &source.identity) {
                continue;
            }
            if let Some(label) = source.legend_content() {
                crate::data::source::reserve_source(&mut entries, 1)?;
                let style = source.point_style(
                    accent.color(self.primary_accent_slots + index)?,
                    theme.marks.get_points().get_supplemental(),
                );
                let key = GuideSourceKey::layer(
                    label,
                    LayerLabelContext::for_plot(chart),
                    crate::elements::LayerSlot::Added(chart.payload.point_layer_slots[index]),
                )?;
                entries.push(if source.get_color().is_some() {
                    key.with_exact_point(style, PointRole::Supplemental)
                } else {
                    key.with_point(style, PointRole::Supplemental)
                });
            }
        }
        Ok(entries)
    }

    #[expect(
        clippy::type_complexity,
        reason = "the original seeds and optional category source move directly to the registration without a second retained record"
    )]
    pub(crate) fn new(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        conditions: Option<&[String]>,
        collectives: Option<&[crate::data::CollectivePair]>,
    ) -> Result<(Self, [(f64, f64); 2], Option<Vec<String>>, Vec<CategoryKey>), Error> {
        let (mut prepared, ranges, conditions, hues) =
            Self::prepare_scientific(chart, data, conditions, collectives)?;
        let include_hue = chart.line_uses_hue_partition();
        let alpha = chart.prepare_collective_alpha(
            AlphaTarget::Line,
            AlphaUnitKind::Series,
            include_hue,
            data.facet_selector()?,
        )?;
        let fill_alpha = (chart.kind() == PlotKind::Line)
            .then(|| {
                chart.prepare_collective_alpha(
                    AlphaTarget::Fill,
                    AlphaUnitKind::Series,
                    true,
                    data.facet_selector()?,
                )
            })
            .transpose()?;
        for group in &mut prepared.groups {
            let identity = group.identity.as_ref().ok_or_else(|| {
                Error::Render("prepared line series has no scientific identity".into())
            })?;
            group.line_alpha = alpha.collective(chart, identity)?;
            if let Some(alpha) = fill_alpha
                .as_ref()
                .filter(|_| group.points.iter().all(|point| point.interval.is_some()))
            {
                group.fill_alpha = alpha.collective(chart, identity)?;
            }
        }
        Ok((prepared, ranges, conditions, hues))
    }

    #[expect(
        clippy::too_many_lines,
        clippy::float_cmp,
        clippy::type_complexity,
        reason = "one normalization preserves family order; duplicate scientific coordinates compare exactly including signed zero"
    )]
    fn prepare_scientific(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        conditions: Option<&[String]>,
        collectives: Option<&[crate::data::CollectivePair]>,
    ) -> Result<(Self, [(f64, f64); 2], Option<Vec<String>>, Vec<CategoryKey>), Error> {
        data.validate_row_source()?;
        let alpha = chart.prepare_alpha(AlphaTarget::Point, AlphaUnitKind::Observation, &[])?;
        let kind = chart.kind();
        let family = match kind {
            PlotKind::Line => "line",
            PlotKind::Trajectory => "trajectory",
            PlotKind::LinePath => "line path",
            _ => {
                return Err(Error::Data(
                    "line preparation requires a line family".into(),
                ))
            }
        };
        let x_col = chart
            .x_col()
            .ok_or_else(|| Error::Data(format!("{family}: x column not set").into()))?;
        let y_col = chart
            .y_col()
            .ok_or_else(|| Error::Data(format!("{family}: y column not set").into()))?;
        if kind == PlotKind::Trajectory && chart.group_col().is_none() {
            return Err(Error::Data(
                format!("{family}: explicit graphical group column not set").into(),
            ));
        }
        let channels = crate::data::observed_collectives(
            data,
            chart.group_col(),
            chart.hue_col(),
            None,
            family,
        )?;
        let hues = crate::data::source::collect_source(channels.hue_levels.iter().map(|label| {
            let source = chart.legend_hue_values().expect("prepared hue source");
            Ok(CategoryKey::from_raw(
                source.raw_field(),
                source.raw_category(label)?,
            ))
        }))?;
        chart.validate_categorical_colors(channels.hue_levels.iter().map(String::as_str))?;
        let y = crate::data::strict_finite_f64(data, y_col, family)?;
        let x_column = data.column(x_col)?;
        let exact_x_values = if x_column.is_temporal() {
            Some(crate::data::source::collect_source(
                (0..data.height()).map(|row| {
                    match x_column.exact_temporal_at(data.row_index(row)) {
                        Some(Some(value)) => Ok(value),
                        Some(None) => Err(Error::Data(
                            format!(
                                "{family}: value {:?} contains null at source row {}",
                                x_column.name(),
                                data.source_row(row)
                            )
                            .into(),
                        )),
                        None => Err(Error::Data(
                            format!(
                                "{family}: value {:?} length mismatch at row {row}",
                                x_column.name()
                            )
                            .into(),
                        )),
                    }
                }),
            )?)
        } else {
            None
        };
        let (x, conditions) = if x_column.is_numeric() || x_column.is_temporal() {
            (crate::data::strict_finite_f64(data, x_col, family)?, None)
        } else if kind == PlotKind::Trajectory {
            let labels = crate::data::strict_normalized_strings(data, x_col, family, "condition")?;
            let levels = if let Some(levels) = conditions {
                crate::data::source::collect_source(
                    levels
                        .iter()
                        .map(|label| crate::data::source::copy_source_string(label)),
                )?
            } else {
                crate::data::source::source_levels(&labels)?
            };
            let positions = crate::data::source::collect_source(labels.iter().map(|label| {
                let index = crate::data::source::source_position(&levels, |level| level == label)
                    .ok_or_else(|| {
                    Error::Data(
                        format!(
                            "trajectory: condition {} is absent from global order",
                            chart.get_labels().describe_identity(label)
                        )
                        .into(),
                    )
                })?;
                Ok(categorical_index(index)? + 0.5)
            }))?;
            (positions, Some(levels))
        } else {
            return Err(Error::Data(format!("{family}: x must be numeric").into()));
        };
        if x.is_empty() || x.len() != y.len() || channels.rows.len() != x.len() {
            return Err(Error::Data(
                format!("{family}: aligned columns must have equal non-zero lengths").into(),
            ));
        }
        let bounds = if kind == PlotKind::Line {
            chart
                .interval_bound_cols()
                .map(|(lower, upper)| {
                    Ok::<_, Error>((
                        crate::data::strict_finite_f64(data, lower, family)?,
                        crate::data::strict_finite_f64(data, upper, family)?,
                    ))
                })
                .transpose()?
        } else {
            None
        };
        let hue_paths =
            kind == PlotKind::LinePath && chart.line_path_style_spec() == LinePathStyle::Hue;
        if hue_paths && chart.hue_col().is_none() {
            return Err(Error::Data(
                "line path: LinePathStyle::Hue requires a categorical hue column".into(),
            ));
        }
        let identities = collectives.unwrap_or(&channels.identities);
        let group_levels = &channels.group_levels;
        let collective = chart.line_uses_hue_partition();
        if kind == PlotKind::Trajectory {
            let mut rows = crate::data::source::collect_source((0..x.len()).map(Ok))?;
            crate::data::source::sort_source_by(&mut rows, |a, b| {
                let normalized = |row: usize| if x[row] == 0.0 { 0.0 } else { x[row] };
                let x_order = match &exact_x_values {
                    Some(exact) => exact[*a].cmp(&exact[*b]),
                    None => normalized(*a).total_cmp(&normalized(*b)),
                };
                channels.rows[*a]
                    .group
                    .cmp(&channels.rows[*b].group)
                    .then(x_order)
                    .then_with(|| a.cmp(b))
            })?;

            if let Some(row) = rows
                .windows(2)
                .filter(|pair| {
                    let same_x = match &exact_x_values {
                        Some(exact) => exact[pair[0]] == exact[pair[1]],
                        None => x[pair[0]] == x[pair[1]],
                    };
                    channels.rows[pair[0]].group == channels.rows[pair[1]].group && same_x
                })
                .map(|pair| pair[1])
                .min()
            {
                return Err(Error::Data(
                    format!(
                        "trajectory: duplicate normalized (group, condition) at source row {}",
                        data.source_row(row)
                    )
                    .into(),
                ));
            }
        }
        let count = if collective {
            identities.len()
        } else if chart.group_col().is_none() {
            1
        } else {
            group_levels.len()
        };
        let mut groups = Vec::new();
        crate::data::source::reserve_source(&mut groups, count)?;
        for index in 0..count {
            let mut rows = Vec::new();
            let (group, hue) = if collective {
                let identity = identities.get(index).expect("collective path position");
                (identity.group.as_deref(), identity.hue.as_deref())
            } else {
                (group_levels.get(index).map(String::as_str), None)
            };
            let belongs = |row: usize| {
                channels.rows[row].group.as_deref() == group
                    && (!collective || channels.rows[row].hue.as_deref() == hue)
            };

            let count = (0..x.len()).filter(|row| belongs(*row)).count();
            crate::data::source::reserve_source(&mut rows, count)?;
            for row in 0..x.len() {
                if belongs(row) {
                    rows.push(row);
                }
            }
            if rows.is_empty() {
                continue;
            }
            let identity = CollectivePair {
                group: group
                    .map(crate::data::source::copy_source_string)
                    .transpose()?,
                hue: hue
                    .map(crate::data::source::copy_source_string)
                    .transpose()?,
            };
            if kind != PlotKind::Line && rows.len() < 2 {
                let units = if kind == PlotKind::Trajectory {
                    "conditions"
                } else {
                    "points"
                };
                return Err(Error::Data(
                    format!(
                        "{family}: {} requires at least two retained {units}",
                        identity.description(channels.collapsed)
                    )
                    .into(),
                ));
            }
            let hue_present = identity
                .hue
                .as_ref()
                .is_some_and(|hue| hues.iter().any(|key| key.as_ref().value == hue));
            if hue_paths && !hue_present {
                return Err(Error::Data(
                    "line path: hue is absent from the resolved hue order".into(),
                ));
            }
            let mut points = crate::data::source::collect_source(rows.iter().map(|row| {
                let row = *row;
                let interval = if let Some((lower, upper)) = &bounds {
                    let (lower, upper) = (lower[row], upper[row]);
                    if lower > y[row] || y[row] > upper {
                        return Err(Error::Data(
                            format!(
                                "line: source row {} must satisfy lower <= y <= upper",
                                data.source_row(row)
                            )
                            .into(),
                        ));
                    }
                    Some((lower, upper))
                } else {
                    None
                };
                Ok(LinePoint {
                    x: x[row],
                    exact_x: exact_x_values.as_ref().map(|exact| exact[row]),
                    y: y[row],
                    alpha: ObservationAlpha::resolve(data, &alpha, row)?,
                    interval,
                    hue_key: channels.rows[row]
                        .hue
                        .as_ref()
                        .and_then(|hue| hues.iter().find(|key| key.as_ref().value == hue).cloned()),
                })
            }))?;
            if kind != PlotKind::LinePath {
                crate::data::source::sort_source_by(&mut points, |a, b| {
                    match (a.exact_x, b.exact_x) {
                        (Some(la), Some(lb)) => la.cmp(&lb),
                        _ => a.x.total_cmp(&b.x),
                    }
                })?;

                if kind == PlotKind::Line
                    && points
                        .windows(2)
                        .any(|pair| match (pair[0].exact_x, pair[1].exact_x) {
                            (Some(la), Some(lb)) => la == lb,
                            _ => pair[0].x == pair[1].x,
                        })
                {
                    return Err(Error::Data(
                        format!(
                            "line: duplicate x value within series {}",
                            identity.description(channels.collapsed)
                        )
                        .into(),
                    ));
                }
            }
            // Every member of this actual collective has the same original
            // connection key. Use its aligned source slot before leaving
            // preparation, never the display label, path index or SourceRows ID.
            let key = if kind == PlotKind::Trajectory {
                chart.resolve_mark_group_key(None, group, None)
            } else {
                crate::elements::ops::primary_row_group_key(chart, data.row_index(rows[0]))
            };
            groups.push(LineGroup {
                key,
                identity: Some(identity),
                points,
                line_alpha: None,
                fill_alpha: None,
            });
        }
        let mut layers = Vec::new();
        crate::data::source::reserve_source(&mut layers, chart.point_layers().len())?;
        for (index, layer) in chart.point_layers().iter().enumerate() {
            let mut buffer = [0_u8; 64];
            let mut cursor = std::io::Cursor::new(buffer.as_mut_slice());
            std::io::Write::write_fmt(&mut cursor, format_args!("line point layer {index}"))
                .expect("bounded layer index");
            let length = usize::try_from(cursor.position()).expect("bounded layer index");
            let context = std::str::from_utf8(&buffer[..length]).expect("ASCII layer index");
            let x = layer.x_values();
            let y = layer.y_values();
            if x.is_empty() || x.len() != y.len() {
                return Err(Error::Data(
                    "line point layer: x and y columns must have equal non-zero lengths".into(),
                ));
            }
            let points = crate::data::source::collect_source((0..x.len()).map(|row| {
                Ok((
                    crate::data::strict_numeric_value(x, row, context)?,
                    crate::data::strict_numeric_value(y, row, context)?,
                ))
            }))?;
            let labels = layer.literal_labels();
            if let Some(values) = labels {
                for row in 0..values.len() {
                    if values.get(row).flatten().is_none() {
                        return Err(Error::Data(
                            format!("{context}: label contains null at source row {row}").into(),
                        ));
                    }
                }
            }
            if labels.is_some_and(|labels| labels.len() != points.len()) {
                return Err(Error::Data(
                    "line point layer: labels must align one-to-one with x and y".into(),
                ));
            }
            if let Some(text) = layer.legend_content() {
                text.validate_content("point layer legend label")?;
            }
            layers.push(PointLayer {
                points,
                source_index: index,
            });
        }
        let mut ranges = [(f64::INFINITY, f64::NEG_INFINITY); 2];
        for group in &groups {
            for point in &group.points {
                ranges[0] = (ranges[0].0.min(point.x), ranges[0].1.max(point.x));
                let (lower, upper) = point.interval.unwrap_or((point.y, point.y));
                ranges[1] = (ranges[1].0.min(lower), ranges[1].1.max(upper));
            }
        }
        for layer in &layers {
            for &(x, y) in &layer.points {
                ranges[0] = (ranges[0].0.min(x), ranges[0].1.max(x));
                ranges[1] = (ranges[1].0.min(y), ranges[1].1.max(y));
            }
        }
        let mark_ranges = ranges;
        ranges[0] = if let Some(levels) = &conditions {
            (0.0, categorical_index(levels.len())?)
        } else {
            crate::layout::continuous_auto_range(
                ranges[0],
                chart
                    .x_axis_spec()
                    .window
                    .map(crate::layout::RawWindow::pair),
            )?
        };
        ranges[1] = crate::layout::continuous_auto_range(
            ranges[1],
            chart
                .y_axis_spec()
                .window
                .map(crate::layout::RawWindow::pair),
        )?;
        let primary_accent_slots = usize::from(chart.hue_col().is_none());
        Ok((
            Self {
                mark_ranges,
                groups,
                layers,
                primary_accent_slots,
            },
            ranges,
            conditions,
            hues,
        ))
    }
}

fn categorical_index(index: usize) -> Result<f64, Error> {
    u32::try_from(index).map(f64::from).map_err(|_| {
        Error::Data(
            "trajectory: categorical condition count exceeds the supported coordinate range".into(),
        )
    })
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Line { marks, .. } => Some(marks),
        _ => None,
    })
    .ok_or_else(|| {
        Error::Render("line measurement requires root-prepared semantics for its component".into())
    })?;
    let theme = request;
    theme.text.prepared_font_environment()?;
    project(
        chart,
        prepared,
        context.registered.axes.categories(0).is_some(),
        layout,
        context,
        request,
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "selected projection retains series, ribbon, marker and label order without a backend"
)]
fn project(
    chart: &PlotDescription,
    prepared: &PreparedLine,
    categorical_x: bool,
    layout: &crate::layout::Layout,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let theme = request;
    let data = context.data()?;
    let scope = context.fit_scope();
    let mut payload = LinePayload {
        clip: layout.projection.panel_box(),
        marks: Vec::new(),
        routes: Vec::new(),
        layers: Vec::new(),
        domain_expansions: [None; 2],
    };
    let project = |x, y| {
        let (x, y) = layout.projection.project(x, y);
        Point2D::new(x, y)
    };
    let hue_paths =
        chart.kind() == PlotKind::LinePath && chart.line_path_style_spec() == LinePathStyle::Hue;
    let order = prepared.group_order(
        chart,
        crate::orchestrator::registration::collective_pairs(Some(context.registered)),
        crate::orchestrator::registration::group_order_levels(Some(context.registered)),
    )?;
    let (map, accent) = prepared.resolved_colors(
        context
            .registered
            .categorical
            .as_ref()
            .expect("prepared color binding"),
        theme,
        data.source_resources(),
    )?;

    let source_rows = chart.payload.source_rows.as_ref();
    let point_meta = |alpha: crate::alpha::marks::ObservationAlpha| {
        crate::elements::drawn_store::ScatterPointMeta::row(
            alpha.slot,
            source_rows
                .and_then(|sr| sr.get(alpha.slot))
                .or_else(|| (alpha.source_row != alpha.slot).then_some(alpha.source_row)),
        )
    };
    let in_break = |point: &LinePoint| {
        layout
            .projection
            .x_breaks()
            .iter()
            .any(|b| b.contains_open(point.x))
            || layout
                .projection
                .y_breaks()
                .iter()
                .any(|b| b.contains_open(point.y))
    };
    let custom_coords = layout.projection.has_custom_coordinates();
    crate::data::source::reserve_source(&mut payload.routes, order.len())?;
    for &index in &order {
        let group = &prepared.groups[index];
        let group_key = &group.key;
        // A group's marks are contiguous, even across breaks and pen
        // changes. Keep empty ranges for groups without retained segments.
        payload
            .routes
            .push((group_key.clone(), payload.marks.len()));
        let color = PreparedLine::group_color(chart, group, theme, &map, &accent)?;
        let fill = fill_style(
            group.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_bands()
                .get_line_band()
                .backend_style(color),
        );

        let has_fill = chart.kind() == PlotKind::Line
            && group.points.iter().all(|point| point.interval.is_some());
        if has_fill {
            let mut polygon = Vec::new();
            let count = group
                .points
                .len()
                .checked_mul(2)
                .ok_or_else(|| Error::Render("line ribbon point count overflow".into()))?;
            crate::data::source::reserve_source(&mut polygon, count)?;
            let mut has_area = false;
            for point in &group.points {
                let (lower, upper) = point.interval.expect("complete ribbon");
                has_area |= lower < upper;
                polygon.push(project(point.x, upper));
            }
            if let Some((first, last)) = group.points.first().zip(group.points.last()) {
                layout.projection.validate_span(
                    crate::layout::AxisSide::Bottom,
                    (first.x, last.x),
                    (polygon[0].x, polygon[polygon.len() - 1].x),
                    has_area && first.x < last.x,
                    "line ribbon polygon width",
                )?;
            }
            for (index, point) in group.points.iter().enumerate().rev() {
                let (lower, upper) = point.interval.expect("complete ribbon");
                let projected = project(point.x, lower);
                layout.projection.validate_span(
                    crate::layout::AxisSide::Left,
                    (lower, upper),
                    (projected.y, polygon[index].y),
                    lower < upper,
                    "line ribbon polygon",
                )?;
                polygon.push(projected);
            }
            crate::data::source::reserve_source(&mut payload.marks, 1)?;
            payload
                .marks
                .push(LineMark::Ribbon(polygon, fill.clone(), group_key.clone()));
        }
        let has_breaks =
            !layout.projection.x_breaks().is_empty() || !layout.projection.y_breaks().is_empty();
        let points = if has_breaks {
            Vec::new()
        } else {
            crate::data::source::collect_source(
                group
                    .points
                    .iter()
                    .map(|point| Ok(project(point.x, point.y))),
            )?
        };
        if has_breaks {
            let line = if chart.kind() == PlotKind::Line {
                theme.marks.get_data_lines().get_series_line()
            } else {
                theme.marks.get_data_lines().get_path_line()
            }
            .backend_style(color);
            let mut line = line_style(group.line_alpha, line);
            if let Some(w_fixed) = chart.line_width_fixed_spec() {
                #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
                {
                    line.width = w_fixed as f32;
                }
            }
            if let Some((vals, _)) = chart.line_width_spec() {
                let row_count = chart.row_count();
                if vals.len() != row_count {
                    return Err(crate::layout::fit::PlanError::Fatal(Error::Data(
                        format!(
                            "line line_width length {} does not match observation row count {row_count}",
                            vals.len()
                        )
                        .into(),
                    )));
                }
            }
            let point_style = chart.point_style(
                theme,
                color,
                if chart.kind() == PlotKind::Line {
                    theme.marks.get_points().get_radii().get_path()
                } else {
                    theme.marks.get_points().get_radii().get_trajectory()
                },
            );
            let line_width_spec = chart.line_width_spec().map(|(vals, scale)| {
                let dom = context
                    .registered
                    .scope
                    .scales
                    .numeric_domain(
                        crate::elements::LayerSlot::Primary,
                        crate::scales::ScaleChannel::LineWidth,
                        None,
                    )
                    .or_else(|| chart.shared_channel_domain(crate::scales::ScaleChannel::LineWidth))
                    .or_else(|| scale.get_domain())
                    .or_else(|| {
                        crate::orchestrator::coordinates_extras::finite_numeric_domain(vals)
                    })
                    .unwrap_or((0.0, 1.0));
                (vals, scale, dom)
            });
            let mut connected = false;
            for pair in group.points.windows(2) {
                let mut seg_style = line.clone();
                if let Some((vals, scale, dom)) = line_width_spec {
                    if let Some(Some(wv)) = vals.get(pair[0].alpha.source_row) {
                        if wv.is_finite() {
                            #[expect(
                                clippy::cast_possible_truncation,
                                reason = "CSS pixel stroke width"
                            )]
                            {
                                seg_style.width = scale.map(wv, dom) as f32;
                            }
                        }
                    }
                }
                let pieces = crate::coordinates::scale::split_segment_by_breaks(
                    (pair[0].x, pair[0].y),
                    (pair[1].x, pair[1].y),
                    layout.projection.x_breaks(),
                    layout.projection.y_breaks(),
                )?;
                let previous = connected;
                connected = false;
                for piece in pieces {
                    let [a, b] = piece.points;
                    let continues = previous && piece.from_start;
                    if custom_coords {
                        connected = push_custom_runs(
                            &mut payload.marks,
                            subdivide_custom_segment(a, b, &project),
                            &seg_style,
                            group_key.as_ref(),
                            continues,
                        )? && piece.to_end;
                    } else {
                        let points = [project(a.0, a.1), project(b.0, b.1)];
                        if points.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
                            crate::data::source::reserve_source(&mut payload.marks, 1)?;
                            payload.marks.push(LineMark::Line {
                                points: points.to_vec(),
                                style: seg_style.clone(),
                                group_key: group_key.clone(),
                                continues,
                            });
                            connected = piece.to_end;
                        }
                    }
                }
            }
            if chart.kind() == PlotKind::Line && chart.markers_visible() {
                let mut markers = Vec::new();
                let mut marker_metas: Vec<Vec<crate::elements::drawn_store::ScatterPointMeta>> =
                    Vec::new();
                for source in &group.points {
                    if in_break(source) {
                        continue;
                    }
                    let pt = project(source.x, source.y);
                    if pt.x.is_finite() && pt.y.is_finite() {
                        let prev = markers.len();
                        push_point(&mut markers, pt, source.alpha.point(point_style.clone()))?;
                        let meta = point_meta(source.alpha).with_group(group_key.clone());
                        if markers.len() > prev {
                            marker_metas.push(vec![meta]);
                        } else if let Some(last) = marker_metas.last_mut() {
                            last.push(meta);
                        }
                    }
                }
                crate::data::source::reserve_source(&mut payload.marks, markers.len())?;
                payload
                    .marks
                    .extend(
                        markers
                            .into_iter()
                            .zip(marker_metas)
                            .map(|((pts, style), metas)| {
                                LineMark::Points(pts, style, group_key.clone(), metas)
                            }),
                    );
            }
            continue;
        }
        if points.len() >= 2 {
            // Match canonical_line_points' global distinction rule, not just
            // adjacent segments. Keep source order and normalize signed zeros.
            let mut indices = crate::data::source::collect_source((0..points.len()).map(Ok))?;
            crate::data::source::sort_source_by(&mut indices, |a, b| {
                let key = |index: usize| {
                    let point = points[index];
                    let bits = |value: f64| if value == 0.0 { 0 } else { value.to_bits() };
                    (bits(point.x), bits(point.y), index)
                };
                key(*a).cmp(&key(*b))
            })?;

            for pair in indices.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if points[a] != points[b] {
                    continue;
                }
                let (first, second) = (&group.points[a], &group.points[b]);
                for (axis, source, projected) in [
                    (
                        crate::layout::AxisSide::Bottom,
                        (first.x, second.x),
                        (points[a].x, points[b].x),
                    ),
                    (
                        crate::layout::AxisSide::Left,
                        (first.y, second.y),
                        (points[a].y, points[b].y),
                    ),
                ] {
                    layout.projection.validate_span(
                        axis,
                        source,
                        projected,
                        source.0.min(source.1) < source.0.max(source.1),
                        "line distinct source points",
                    )?;
                }
            }
        }
        let line = if chart.kind() == PlotKind::Line {
            theme.marks.get_data_lines().get_series_line()
        } else {
            theme.marks.get_data_lines().get_path_line()
        }
        .backend_style(color);
        let mut line = line_style(group.line_alpha, line);
        if let Some(w_fixed) = chart.line_width_fixed_spec() {
            #[expect(clippy::cast_possible_truncation, reason = "CSS pixel stroke width")]
            {
                line.width = w_fixed as f32;
            }
        }
        if let Some((vals, _)) = chart.line_width_spec() {
            let row_count = chart.row_count();
            if vals.len() != row_count {
                return Err(crate::layout::fit::PlanError::Fatal(Error::Data(
                    format!(
                        "line line_width length {} does not match observation row count {row_count}",
                        vals.len()
                    )
                    .into(),
                )));
            }
        }
        let point_style = chart.point_style(
            theme,
            color,
            if chart.kind() == PlotKind::Line {
                theme.marks.get_points().get_radii().get_path()
            } else {
                theme.marks.get_points().get_radii().get_trajectory()
            },
        );
        let line_width_spec = chart.line_width_spec().map(|(vals, scale)| {
            let dom = context
                .registered
                .scope
                .scales
                .numeric_domain(
                    crate::elements::LayerSlot::Primary,
                    crate::scales::ScaleChannel::LineWidth,
                    None,
                )
                .or_else(|| chart.shared_channel_domain(crate::scales::ScaleChannel::LineWidth))
                .or_else(|| scale.get_domain())
                .or_else(|| crate::orchestrator::coordinates_extras::finite_numeric_domain(vals))
                .unwrap_or((0.0, 1.0));
            (vals, scale, dom)
        });
        let push_line_marks = |marks: &mut Vec<LineMark>,
                               pts: Vec<Point2D>,
                               base: &LineStyle|
         -> Result<(), Error> {
            if custom_coords && group.points.len() >= 2 {
                let mut connected = false;
                for src_pair in group.points.windows(2) {
                    let mut seg_style = base.clone();
                    if let Some((vals, scale, dom)) = line_width_spec {
                        if let Some(Some(wv)) = vals.get(src_pair[0].alpha.source_row) {
                            if wv.is_finite() {
                                #[expect(
                                    clippy::cast_possible_truncation,
                                    reason = "CSS pixel stroke width"
                                )]
                                {
                                    seg_style.width = scale.map(wv, dom) as f32;
                                }
                            }
                        }
                    }
                    let runs = subdivide_custom_segment(
                        (src_pair[0].x, src_pair[0].y),
                        (src_pair[1].x, src_pair[1].y),
                        &project,
                    );
                    connected =
                        push_custom_runs(marks, runs, &seg_style, group_key.as_ref(), connected)?;
                }
                return Ok(());
            }
            if let Some((vals, scale, dom)) = line_width_spec {
                if pts.len() >= 2 {
                    crate::data::source::reserve_source(marks, pts.len() - 1)?;
                    for (index, (seg_pts, src_pair)) in
                        pts.windows(2).zip(group.points.windows(2)).enumerate()
                    {
                        let mut seg_style = base.clone();
                        if let Some(Some(wv)) = vals.get(src_pair[0].alpha.source_row) {
                            if wv.is_finite() {
                                #[expect(
                                    clippy::cast_possible_truncation,
                                    reason = "CSS pixel stroke width"
                                )]
                                {
                                    seg_style.width = scale.map(wv, dom) as f32;
                                }
                            }
                        }
                        marks.push(LineMark::Line {
                            points: seg_pts.to_vec(),
                            style: seg_style,
                            group_key: group_key.clone(),
                            continues: index != 0,
                        });
                    }
                    return Ok(());
                }
            }
            crate::data::source::reserve_source(marks, 1)?;
            marks.push(LineMark::Line {
                points: pts,
                style: base.clone(),
                group_key: group_key.clone(),
                continues: false,
            });
            Ok(())
        };
        if chart.kind() == PlotKind::Line && chart.markers_visible() {
            let mut markers = Vec::new();
            let mut marker_metas: Vec<Vec<crate::elements::drawn_store::ScatterPointMeta>> =
                Vec::new();
            for (point, source) in points.iter().zip(&group.points) {
                let prev = markers.len();
                push_point(
                    &mut markers,
                    *point,
                    source.alpha.point(point_style.clone()),
                )?;
                let meta = point_meta(source.alpha).with_group(group_key.clone());
                if markers.len() > prev {
                    marker_metas.push(vec![meta]);
                } else if let Some(last) = marker_metas.last_mut() {
                    last.push(meta);
                }
            }
            push_line_marks(&mut payload.marks, points, &line)?;
            crate::data::source::reserve_source(&mut payload.marks, markers.len())?;
            payload
                .marks
                .extend(
                    markers
                        .into_iter()
                        .zip(marker_metas)
                        .map(|((points, style), metas)| {
                            LineMark::Points(points, style, group_key.clone(), metas)
                        }),
                );
        } else {
            push_line_marks(&mut payload.marks, points, &line)?;
        }
    }
    // Trajectories and paths paint every connector before any point.
    if chart.kind() != PlotKind::Line
        && (chart.kind() == PlotKind::Trajectory || chart.markers_visible())
    {
        for &index in &order {
            let group = &prepared.groups[index];
            let group_key = &group.key;
            for point in &group.points {
                if chart.kind() == PlotKind::LinePath && in_break(point) {
                    continue;
                }
                let color = if hue_paths {
                    let hue = group
                        .identity
                        .as_ref()
                        .and_then(|identity| identity.hue.as_deref())
                        .ok_or_else(|| Error::Render("line path: missing hue index".into()))?;
                    map.color(hue)?
                } else if let Some(key) = &point.hue_key {
                    map.color(key.as_ref().value)?
                } else {
                    accent.color(0)?
                };
                let meta = point_meta(point.alpha);
                let (pt_group, meta) = if chart.kind() == PlotKind::Trajectory {
                    let paint = point
                        .hue_key
                        .as_ref()
                        .and_then(|key| {
                            chart.resolve_mark_group_key(Some(key.as_ref().value), None, None)
                        })
                        .or_else(|| group_key.clone());
                    (paint, meta)
                } else {
                    (group_key.clone(), meta.with_group(group_key.clone()))
                };
                crate::data::source::reserve_source(&mut payload.marks, 1)?;
                payload.marks.push(LineMark::Points(
                    crate::data::source::collect_source(std::iter::once(Ok(project(
                        point.x, point.y,
                    ))))?,
                    point.alpha.point(chart.point_style(
                        theme,
                        color,
                        theme.marks.get_points().get_radii().get_trajectory(),
                    )),
                    pt_group,
                    vec![meta],
                ));
            }
        }
    }
    crate::data::source::reserve_source(&mut payload.layers, prepared.layers.len())?;
    let mut label_source: Option<[(f64, f64); 2]> = None;
    for layer in &prepared.layers {
        let index = layer.source_index;
        let source = &chart.point_layers()[index];
        if !crate::elements::primary_emit::resolve_aux_layer_visible(chart, &source.identity) {
            continue;
        }
        let style = source.point_style(
            accent.color(prepared.primary_accent_slots + index)?,
            theme.marks.get_points().get_supplemental(),
        );
        let points = crate::data::source::collect_source(
            layer.points.iter().map(|&(x, y)| Ok(project(x, y))),
        )?;
        if let Some(group) = LabelGroup::supplemental(context.registered, index) {
            let dimensions = context.assignment.local.dimensions;
            let (w, h) = dimensions.canvas_size().layout_dimensions()?;
            let frame =
                crate::coordinates::space::FrameContext::from_projection(&layout.projection, w, h)
                    .with_secondary_temporal(Some(&context.registered.secondary_temporal));
            let mut anchors = Vec::new();
            let mut meta = Vec::new();
            crate::data::source::reserve_source(&mut meta, points.len())?;
            let projection = &layout.projection;
            let xr = projection.x_range();
            let yr = projection.y_range();
            for (row, (&(x, y), &point)) in layer.points.iter().zip(&points).enumerate() {
                crate::operation::check()?;
                meta.push(
                    crate::elements::drawn_store::ScatterPointMeta::row(row, None)
                        .with_data_pos(Some((x, y))),
                );
                if x < xr.0
                    || x > xr.1
                    || y < yr.0
                    || y > yr.1
                    || projection.x_breaks().iter().any(|b| b.contains_open(x))
                    || projection.y_breaks().iter().any(|b| b.contains_open(y))
                    || !point.x.is_finite()
                    || !point.y.is_finite()
                {
                    continue;
                }
                crate::render::backend::reserve_text_records(&mut anchors, 1)?;
                anchors.push((
                    row,
                    LabelAnchor {
                        point,
                        data: (x, y),
                        radius: f64::from(style.radius),
                    },
                ));
            }
            let labels = group.measure(
                anchors,
                &theme.with_text_projection(context.registered, layout, dimensions),
                &frame,
                payload.clip,
                scope,
            )?;
            for label in &labels.visible {
                let (x, y) = layer.points[label.row()];
                let source = label_source.get_or_insert([(x, x), (y, y)]);
                source[0] = (source[0].0.min(x), source[0].1.max(x));
                source[1] = (source[1].0.min(y), source[1].1.max(y));
            }
            payload.layers.push(LineOverlayPayload {
                source_index: index,
                points,
                style,
                labels: LayerText::Bound { labels, meta },
            });
            continue;
        }
        let mut text = Vec::new();
        let mut label_indices = Vec::new();
        if let Some(labels) = source.literal_labels() {
            let appearance =
                source.label_appearance(&theme.typography.annotations.point_layer_label)?;
            let label_layout = source.label_layout.as_ref();
            crate::data::source::reserve_source(&mut text, labels.len())?;
            crate::data::source::reserve_source(&mut label_indices, labels.len())?;
            let x_range = layout.projection.x_range();
            let y_range = layout.projection.y_range();
            let eligible = crate::data::source::collect_source(
                layer
                    .points
                    .iter()
                    .enumerate()
                    .filter(|(_, point)| {
                        point.0 >= x_range.0
                            && point.0 <= x_range.1
                            && point.1 >= y_range.0
                            && point.1 <= y_range.1
                    })
                    .map(|(index, _)| Ok(index)),
            )?;
            let offset = f64::from(style.radius)
                + theme
                    .annotations
                    .point_label_gap_length(
                        theme
                            .typography
                            .annotations
                            .point_layer_label
                            .get_font_size(),
                    )?
                    .pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?;
            let labels = (0..labels.len()).map(|row| {
                labels
                    .get(row)
                    .flatten()
                    .expect("prepared point layer label")
            });
            for (source_index, ((&(x, y), point), label)) in
                layer.points.iter().zip(&points).zip(labels).enumerate()
            {
                if x < x_range.0 || x > x_range.1 || y < y_range.0 || y > y_range.1 {
                    continue;
                }

                let source = label_source.get_or_insert([(x, x), (y, y)]);
                source[0] = (source[0].0.min(x), source[0].1.max(x));
                source[1] = (source[1].0.min(y), source[1].1.max(y));
                let mut buffer = [0_u8; 80];
                let mut cursor = std::io::Cursor::new(buffer.as_mut_slice());
                std::io::Write::write_fmt(
                    &mut cursor,
                    format_args!("line point layer {index} label"),
                )
                .expect("bounded layer index");
                let length = usize::try_from(cursor.position()).expect("bounded layer index");
                let owner = std::str::from_utf8(&buffer[..length]).expect("ASCII layer index");
                let selected = crate::text::TextAppearance::from(&appearance).layout(label_layout);
                let plan = if label_layout
                    .and_then(|request| request.instructions().visibility.as_ref())
                    .is_some_and(|policy| !policy.includes(source_index, &eligible))
                {
                    crate::layout::ResolvedTextPlan::hidden_source(
                        label,
                        selected,
                        crate::layout::PhysicalTextAlignment::Start,
                        owner,
                    )?
                } else {
                    theme.measure_appearance_text(
                        label,
                        selected,
                        crate::layout::PhysicalTextAlignment::Start,
                        owner,
                    )?
                };
                let position = if label_layout
                    .is_some_and(|request| request.instructions().offset.is_some())
                {
                    *point
                } else {
                    Point2D::new((point.x + offset).round(), (point.y + offset).round())
                };
                text.push(PlacedText::middle(plan, position, TextAnchor::Start, 0.0)?);
                label_indices.push(source_index);
            }
            crate::layout::text::font_fit::uniform_placed(theme, &mut text, scope)?;
            crate::layout::text::visibility::apply(
                &mut text,
                &label_indices,
                layout.projection.panel_box(),
                false,
                scope,
            )?;
        }
        payload.layers.push(LineOverlayPayload {
            source_index: index,
            points,
            style,
            labels: LayerText::Literal {
                text,
                slots: label_indices,
            },
        });
    }
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut label_ink = crate::render::geometry::GeometrySnapshot::new();
    for mark in &payload.marks {
        match mark {
            LineMark::Ribbon(points, style, _) => geometry.polygon(points, style, Some(clip))?,
            LineMark::Line { points, style, .. } => geometry.line(points, style, Some(clip))?,
            LineMark::Points(points, style, _, _) => geometry.scatter(points, style, clip)?,
        }
    }
    for layer in &payload.layers {
        geometry.scatter(&layer.points, &layer.style, clip)?;
        let mut record = |text: &PlacedText| -> crate::Result<()> {
            label_ink.text(text.placement, &text.plan, None)?;
            geometry.text(text.placement, &text.plan, Some(clip))
        };
        match &layer.labels {
            LayerText::Literal { text, .. } => text.iter().try_for_each(&mut record)?,
            LayerText::Bound { labels, .. } => labels
                .visible
                .iter()
                .map(PlacedLabel::text)
                .try_for_each(&mut record)?,
        }
    }
    let raw_windows = context.registered.raw_windows();
    if let (Some(source), Some(bounds)) = (
        label_source,
        label_ink
            .bounds()
            .iter()
            .copied()
            .reduce(crate::render::geometry::GeometryBox::union),
    ) {
        let automatic = [
            raw_windows[0].is_none() && !categorical_x,
            raw_windows[1].is_none(),
        ];
        let additional = crate::layout::interior::automatic_absolute_ink_expansions(
            source,
            &layout.projection,
            bounds,
            automatic,
            scope,
        )?;
        for (axis, (painted, containing)) in [
            ((bounds.left, bounds.right), (clip.x0, clip.x1)),
            ((bounds.bottom, bounds.top), (clip.y0, clip.y1)),
        ]
        .into_iter()
        .enumerate()
        {
            if (painted.0 < containing.0 || painted.1 > containing.1)
                && (!automatic[axis] || additional[axis].is_none())
            {
                return Err(scope
                    .failure(
                        crate::layout::fit::FitKind::OverlayCollision,
                        "required point-layer label ink exceeds its assigned plot panel",
                    )
                    .into());
            }
        }
        payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
            payload.domain_expansions,
            additional,
        );
    }
    let mut mark_ink = crate::render::geometry::GeometrySnapshot::new();

    for mark in &payload.marks {
        match mark {
            LineMark::Ribbon(points, style, _) => mark_ink.polygon(points, style, None)?,
            LineMark::Line { points, style, .. } => mark_ink.line(points, style, None)?,
            LineMark::Points(points, style, _, _) => {
                mark_ink.scatter_with_clip(points, style, None)?;
            }
        }
    }
    for LineOverlayPayload { points, style, .. } in &payload.layers {
        mark_ink.scatter_with_clip(points, style, None)?;
    }
    if let Some(bounds) = mark_ink
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let additional = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.mark_ranges,
            &layout.projection,
            bounds,
            [
                raw_windows[0].is_none() && !categorical_x,
                raw_windows[1].is_none(),
            ],
            scope,
        )?;
        payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
            payload.domain_expansions,
            additional,
        );
    }
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Line(payload),
            geometry,
        })?,
    ))
}

/// A borrowed range of the actual projected marks, in paint order.
pub(crate) struct LineRoute<'a> {
    pub(crate) key: Option<&'a GroupKey>,
    marks: &'a [LineMark],
}

impl LineRoute<'_> {
    /// Adapt the chosen connector operands to the page-space baseline.
    /// No producer, data lookup, projection or style callback runs here.
    pub(crate) fn carrier(
        &self,
        source: &PlotDescription,
        owner: crate::elements::ops::path_text::Scope<'_>,
        occurrence: Option<&crate::layout::PanelPath>,
        height: f64,
    ) -> Result<crate::elements::Path2D, Error> {
        use crate::elements::{ElementRole, Path2D, PathCommand};
        let panel = occurrence.unwrap_or(owner.declaring_panel);
        let group = self.key;
        let mut path = Path2D::new();
        let mut has_length = false;
        for mark in self.marks {
            crate::operation::check()?;
            let LineMark::Line {
                points, continues, ..
            } = mark
            else {
                continue;
            };
            if points.len() < 2 {
                continue;
            }
            for (i, p) in points.iter().enumerate() {
                crate::operation::checkpoint()?;
                if i == 0 && *continues {
                    continue;
                }
                has_length |= i > 0 && points[i - 1] != *p;
                let y = height - p.y;
                path.push_projected(if i == 0 {
                    PathCommand::MoveTo(p.x, y)
                } else {
                    PathCommand::LineTo(p.x, y)
                })?;
            }
        }
        if !has_length {
            return Err(Error::Render(
                format!(
                "primary {:?} carrier group {group:?} has no retained segments in panel {panel:?}",
                source.kind()
            )
                .into(),
            ));
        }
        let edit = crate::elements::ops::resolve_primary_mark_override(
            source,
            Some(owner.placement),
            ElementRole::Line,
            None,
            None,
            None,
            group,
            None,
            occurrence,
        );
        Ok(crate::elements::primary_emit::apply_path_transform(
            path, &edit,
        ))
    }
}

impl LinePayload {
    pub(crate) fn routes(&self) -> impl Iterator<Item = LineRoute<'_>> {
        self.routes.iter().enumerate().map(|(i, (key, start))| {
            let end = self
                .routes
                .get(i + 1)
                .map_or(self.marks.len(), |(_, next)| *next);
            LineRoute {
                key: key.as_ref(),
                marks: &self.marks[*start..end],
            }
        })
    }

    pub(crate) fn route(
        &self,
        selected: Option<&GroupKey>,
        kind: PlotKind,
        panel: &crate::layout::PanelPath,
    ) -> Result<LineRoute<'_>, Error> {
        if let Some(key) = selected {
            return self.routes().find(|r| r.key == Some(key)).ok_or_else(|| {
                Error::Render(
                    format!(
                        "primary {kind:?} carrier group {key:?} has no route in panel {panel:?}"
                    )
                    .into(),
                )
            });
        }
        let route = self.routes().next().ok_or_else(|| {
            Error::Render(
                format!("primary {kind:?} carrier has no route in panel {panel:?}").into(),
            )
        })?;
        if self.routes.len() > 1 {
            return Err(Error::Render(format!(
                "ambiguous primary {kind:?} carrier: {} routes in panel {panel:?}; pathtext requires a single route; select an original key with ElementRef::group",
                self.routes.len()
            ).into()));
        }
        Ok(route)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "emits primary line ribbons, connectors, tagged markers, and attached overlay point layers under shared clip"
    )]
    pub(crate) fn draw(
        &self,
        owner: &crate::layout::PanelPath,
        source: &PlotDescription,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::{
            elements::{ElementRole, LayerSlot},
            layout::PaintRole,
            render::backend::with_paint,
        };
        with_paint(
            backend,
            owner,
            PaintRole::Primary,
            Some(LayerSlot::Primary),
            |backend| {
                with_clip(backend, self.clip, |backend| {
                    for mark in &self.marks {
                        match mark {
                            LineMark::Ribbon(points, style, group_key) => {
                                with_mark_tag(
                                    backend,
                                    &PrimaryMarkTag::role(ElementRole::Band)
                                        .with_group(group_key.clone()),
                                    |b| b.draw_polygon(points, style),
                                )?;
                            }
                            LineMark::Line {
                                points,
                                style,
                                group_key,
                                ..
                            } => {
                                with_mark_tag(
                                    backend,
                                    &PrimaryMarkTag::role(ElementRole::Line)
                                        .with_group(group_key.clone()),
                                    |b| b.draw_line(points, style),
                                )?;
                            }
                            LineMark::Points(points, style, group_key, metas) => {
                                with_mark_tag(
                                    backend,
                                    &PrimaryMarkTag::role(ElementRole::Point)
                                        .with_group(group_key.clone()),
                                    |b| b.draw_scatter_tagged(points, style, metas),
                                )?;
                            }
                        }
                    }
                    Ok(())
                })
            },
        )?;
        if !self.layers.is_empty() {
            // These layers share the actual single closed clip. Its complete
            // group stays intact, including independently attached labels.
            let layer_slot = match self.layers.as_slice() {
                [layer] => source
                    .payload
                    .point_layer_slots
                    .get(layer.source_index)
                    .copied()
                    .or(Some(layer.source_index))
                    .map(LayerSlot::Added),
                _ => None,
            };
            with_paint(backend, owner, PaintRole::Overlay, layer_slot, |backend| {
                with_clip(backend, self.clip, |backend| {
                    for layer in &self.layers {
                        let slot = source
                            .payload
                            .point_layer_slots
                            .get(layer.source_index)
                            .copied()
                            .unwrap_or(layer.source_index);
                        let id = source
                            .payload
                            .point_layers
                            .get(layer.source_index)
                            .map(|pl| pl.identity.clone());
                        let pt_tag = match &id {
                            Some(id) => PrimaryMarkTag::auxiliary(
                                LayerSlot::Added(slot),
                                id.clone(),
                                ElementRole::Point,
                            ),
                            None => PrimaryMarkTag::chrome(),
                        };
                        let lbl_tag = match &id {
                            Some(id) => PrimaryMarkTag::auxiliary(
                                LayerSlot::Added(slot),
                                id.clone(),
                                ElementRole::DataLabel,
                            ),
                            None => PrimaryMarkTag::chrome(),
                        };
                        match &layer.labels {
                            LayerText::Literal { text, slots } => {
                                with_mark_tag(backend, &pt_tag, |b| {
                                    b.draw_scatter(&layer.points, &layer.style)
                                })?;
                                for (label, &row) in text.iter().zip(slots) {
                                    let tag = lbl_tag.clone().literal_label(row);
                                    tag.draw_label(backend, label)?;
                                }
                            }
                            LayerText::Bound { labels, meta } => {
                                with_mark_tag(backend, &pt_tag, |b| {
                                    b.draw_scatter_tagged(&layer.points, &layer.style, meta)
                                })?;
                                labels.record_hidden(backend)?;
                                for label in &labels.visible {
                                    label.draw_in_panel(backend)?;
                                }
                            }
                        }
                    }
                    Ok(())
                })
            })?;
        }
        Ok(())
    }
}
