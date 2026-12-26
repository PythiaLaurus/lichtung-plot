//! Long-form categorical heatmap with a continuous colorbar.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]

use crate::alpha::{marks::ObservationAlpha, AlphaEncoding, AlphaTarget, AlphaUnitKind};
use crate::Error;

use crate::builder::PlotDescription;
use crate::layout::{DisplayTick, Layout, PhysicalTextAlignment, PixelRect, TextBlock};
use crate::render::backend::{
    with_clip, Backend, FillStyle, LineStyle, PlacedText, Point2D, TextAnchor,
};
use crate::spec::{CategoryOrder, HeatmapLayout, PlotMeasureContext, PlotRenderResult};
use crate::theme::{ContinuousColorScale, OpaqueColor};
#[cfg(test)]
use crate::Plot;

#[cfg(test)]
mod tests;

pub(crate) const MAX_CELLS: usize = 1_000_000;
#[derive(Debug, PartialEq)]
pub(crate) struct HeatmapData {
    pub(crate) kind: crate::plots::PlotKind,
    x_len: usize,
    y_len: usize,
    cells: Vec<Option<f64>>,
    // A missing input still has an observation; a hole in the Cartesian
    // product does not. Neither is identified by the painted cell ordinal.
    slots: Vec<Option<usize>>,
    fills: Vec<Option<crate::Color>>,
    fill_binding: AlphaEncoding,
    fill_alphas: std::sync::Arc<Vec<Option<ObservationAlpha>>>,
    highlighted: Vec<bool>,
    display_mask: std::sync::Arc<Vec<bool>>,
    null_row_annotations: Vec<Option<crate::Text>>,
    has_missing: bool,
    color: PreparedHeatmapColor,
    colorbar: crate::theme::ColorbarPaint,
    layout: HeatmapLayout,
    value_labels: std::sync::Arc<Vec<Option<String>>>,
    value_owners: Vec<Option<String>>,
    value_presentation: Option<std::sync::Arc<crate::numeric::set::NumericPresentation>>,
    colorbar_values:
        Option<std::sync::Arc<crate::decorations::legend::descriptor::ContinuousTicks>>,
    pending_colorbar:
        Option<std::sync::Arc<crate::decorations::legend::descriptor::PendingContinuous>>,
    color_format: Option<std::sync::Arc<crate::numeric::format::NumericFormat>>,
    pub(crate) color_label: crate::Text,
}

impl HeatmapData {
    pub(crate) fn numeric_explanation(&self) -> Option<&crate::Text> {
        self.value_presentation
            .as_ref()
            .and_then(|numeric| numeric.set.explanation.as_ref())
    }
    pub(crate) fn alpha_guide(
        &self,
        _chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        for (index, alpha) in self.fill_alphas.iter().enumerate() {
            if self.display_mask[index] {
                continue;
            }
            let Some(alpha) = alpha else { continue };
            let highlighted = self.highlighted[index];
            let outline = if highlighted {
                Some(
                    theme
                        .annotations
                        .get_cells()
                        .get_highlight_outline()
                        .clone(),
                )
            } else {
                theme.marks.get_cells().get_cell_outline().cloned()
            };
            let fill = crate::theme::FixedFillTheme::new(
                crate::Color::rgb(0, 0, 0).with_alpha(theme.marks.get_cells().get_fill_alpha()),
                outline,
            )?
            .backend_style();
            guide.fill(
                if highlighted {
                    AlphaGlyphRole::Highlight
                } else {
                    AlphaGlyphRole::Fill
                },
                AlphaUnitKind::Observation,
                AlphaUnit::observation(*alpha),
                alpha.value,
                fill,
                false,
            )?;
        }
        Ok(())
    }

    fn resolved_cell_fill(&self, index: usize, role_alpha: f64) -> Option<crate::Color> {
        self.fills[index].map(|fill| {
            let member = self.fill_alphas[index]
                .expect("finite Heatmap cell retains original alpha membership");
            let base_alpha = member.value.map_or(role_alpha, |value| value.alpha);
            let scale_alpha = fill.get_alpha();
            let final_alpha = if member.value.is_some() || (scale_alpha - 1.0).abs() == 0.0 {
                base_alpha
            } else {
                (base_alpha * scale_alpha).clamp(0.0, 1.0)
            };
            fill.with_alpha(final_alpha)
        })
    }

    pub(crate) fn missing_cell_fill(&self, theme: &crate::theme::ResolvedTheme) -> crate::Color {
        self.color
            .scale
            .missing_color()
            .unwrap_or_else(|| theme.marks.get_cells().get_missing_fill())
    }

    pub(crate) fn guide_semantics(
        &self,
        theme: &crate::theme::ResolvedTheme,
    ) -> Result<crate::decorations::legend::descriptor::ContinuousSemantics, Error> {
        let domain = self.color.domain();
        let missing = self
            .has_missing
            .then(|| missing_key(self.missing_cell_fill(theme), theme))
            .transpose()?;
        Ok(
            crate::decorations::legend::descriptor::ContinuousSemantics {
                domain: (domain.minimum, domain.maximum),
                selection: self.color.selection.clone(),
                missing,
                format: self.color_format.clone(),
            },
        )
    }

    pub(crate) fn guide_samples(&self) -> impl Iterator<Item = f64> + '_ {
        self.cells
            .iter()
            .zip(self.display_mask.iter())
            .filter_map(|(&value, &hidden)| if hidden { None } else { value })
    }

    pub(crate) fn guide_descriptor(
        &self,
        field: crate::data::category::RawField,
        theme: &crate::theme::ResolvedTheme,
    ) -> Result<Option<crate::decorations::legend::descriptor::ContinuousDescriptor>, Error> {
        let Some(values) = &self.colorbar_values else {
            return Ok(None);
        };
        let semantics = self.guide_semantics(theme)?;
        Ok(Some(
            crate::decorations::legend::descriptor::ContinuousDescriptor {
                mapping: Some((
                    field,
                    crate::data::source::source_arc(self.color_label.try_copy()?)?,
                )),
                paint: self.colorbar.clone(),
                center: semantics.selection.get_center(),
                selection: semantics.selection,
                missing: semantics.missing,
                domain: semantics.domain,
                exact: self.color.selection.get_domain().is_some(),
                format: semantics.format,
                ticks: values.clone(),
                channel: Some(crate::scales::ScaleChannel::FillColor),
                sources: std::sync::Arc::default(),
                pending: self.pending_colorbar.clone(),
            },
        ))
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "selected CSS-pixel tracks are bounded by the exact u32 root dimensions"
)]
fn track_pixels(quanta: i64) -> f64 {
    quanta as f64 / 1024.0
}

fn column_track_specs<'a>(
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    labels_visible: bool,
    label: impl Fn(usize) -> &'a str,
    selection: &crate::coordinates::CategoryLabelSelection,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<Vec<crate::layout::kernel::TrackSpec>, Error> {
    use crate::layout::kernel::{ceil_spatial_quanta, TrackSizing, TrackSpec};

    let count = levels[0].len();
    let cell = intrinsic_cell_ink(prepared, levels, theme)?;
    let em = ceil_spatial_quanta(2.0 * theme.typography.axes.tick_label.font_size)?;
    let mut hard =
        crate::data::source::collect_source((0..count).map(|_| Ok(cell.0 / count as f64)))?;
    let mut preferred = crate::data::source::collect_source((0..count).map(|_| Ok(em)))?;
    if labels_visible {
        if selection.is_all() {
            for index in 0..count {
                let (label_hard, label_preferred) =
                    column_label_widths(prepared, label(index), theme)?;
                hard[index] = hard[index].max(label_hard);
                preferred[index] = preferred[index].max(ceil_spatial_quanta(label_preferred)?);
            }
        } else {
            let hard_span = crate::layout::category_label_span(selection, count, |index| {
                Ok(column_label_widths(prepared, label(index), theme)?.0)
            })?;
            let preferred_span = crate::layout::category_label_span(selection, count, |index| {
                Ok(column_label_widths(prepared, label(index), theme)?.1)
            })?;
            let hard_pitch = hard_span / count as f64;
            let preferred_pitch = preferred_span / count as f64;
            let preferred_quanta = ceil_spatial_quanta(preferred_pitch)?;
            for index in 0..count {
                hard[index] = hard[index].max(hard_pitch);
                preferred[index] = preferred[index].max(preferred_quanta);
            }
        }
    }
    let contrast = theme.text_contrast()?;
    for (index, (source, fill)) in prepared
        .value_labels
        .iter()
        .zip(&prepared.fills)
        .enumerate()
    {
        let (Some(source), Some(_)) = (source, fill) else {
            continue;
        };
        let fill = prepared
            .resolved_cell_fill(index, theme.marks.get_cells().get_fill_alpha())
            .expect("prepared finite cell");
        let appearance = contrast.select(fill);
        let widths = crate::layout::fit::intrinsic_widths(
            theme,
            source,
            appearance,
            "Heatmap column value label",
        )?;
        let padding = theme
            .annotations
            .get_cells()
            .value_lengths(appearance.get_font_size())?;
        hard[index % count] = hard[index % count].max(padding.width_with_content(widths.0)?);
    }
    reserve_merged_rows(prepared, &mut hard, None, theme)?;
    crate::data::source::collect_source((0..count).map(|index| {
        let min = ceil_spatial_quanta(hard[index])?;
        Ok(TrackSpec {
            min,
            preferred: preferred[index].max(min),
            max: None,
            flexible: true,
            sizing: TrackSizing::Legacy,
            weight: 0.0,
        })
    }))
}

/// Column maxima precede assigned-width cell text and row requirements.
#[expect(
    clippy::too_many_arguments,
    reason = "the original column fit borrows its category topology from the owning axes"
)]
fn assigned_columns<'a>(
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    labels_visible: bool,
    label: impl Fn(usize) -> &'a str,
    selection: &crate::coordinates::CategoryLabelSelection,
    panel: PixelRect,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<Vec<f64>, crate::layout::fit::PlanError> {
    use crate::layout::fit::FitOutcome;
    use crate::layout::kernel::GridRequirement;

    let count = levels[0].len();
    let base = column_track_specs(prepared, levels, labels_visible, label, selection, theme)?;
    let start = crate::layout::kernel::nearest_spatial_quanta(panel.x0)?;
    let end = crate::layout::kernel::nearest_spatial_quanta(panel.x1)?;
    let total = end
        .checked_sub(start)
        .ok_or_else(|| Error::Render("Heatmap assigned column track span overflowed".into()))?;
    let children: [GridRequirement<'_>; 0] = [];
    let allocation = match crate::layout::kernel::allocate_grid_axis(
        &base,
        &children,
        total,
        [0, 0],
        0,
        None,
        &[],
        true,
        scope,
    )? {
        FitOutcome::Measured(allocation) => allocation,
        FitOutcome::Miss(failure) => return Err(failure.into()),
    };
    let mut edges = Vec::new();
    crate::data::source::reserve_source(&mut edges, count + 1)?;
    let mut edge = start;
    edges.push(track_pixels(edge));
    for width in allocation.sizes {
        edge = edge
            .checked_add(width)
            .ok_or_else(|| Error::Render("Heatmap column edge overflowed spatial quanta".into()))?;
        edges.push(track_pixels(edge));
    }
    Ok(edges)
}

/// Measure each row only after the selected columns constrain its text.
#[expect(
    clippy::too_many_arguments,
    reason = "full cell annotations, independent label eligibility and assigned columns constrain row tracks together"
)]
fn assigned_rows(
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    annotations: &AnnotationPlans,
    columns: &[f64],
    labels: &[String],
    selection: &crate::coordinates::CategoryLabelSelection,
    labels_visible: bool,
    tick_width: f64,
    context: &PlotMeasureContext<'_, '_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    panel: PixelRect,
) -> Result<Vec<f64>, crate::layout::fit::PlanError> {
    use crate::layout::fit::FitOutcome;
    use crate::layout::kernel::{GridRequirement, TrackSpec};

    let count = levels[1].len();
    let width = levels[0].len();
    if labels.len() != count {
        return Err(
            Error::Render("Heatmap prepared row label count differs from tracks".into()).into(),
        );
    }
    let ink = intrinsic_cell_ink(prepared, levels, theme)?;
    let mut hard =
        crate::data::source::collect_source((0..count).map(|_| Ok(ink.1 / count as f64)))?;
    let mut label_heights = crate::data::source::collect_source((0..count).map(|_| Ok(0.0)))?;
    for (index, label) in labels.iter().enumerate().filter(|(index, _)| {
        labels_visible
            && selection.includes(*index, count)
            && !theme
                .tick_text_appearance(crate::layout::AxisSide::Left)
                .hidden()
            && !theme.text_layouts.ticks[1].as_ref().is_some_and(|request| {
                request
                    .instructions()
                    .visibility
                    .as_ref()
                    .is_some_and(crate::text::TextVisibility::reduces)
            })
    }) {
        let text = crate::layout::fit::measured(crate::layout::fit::text(
            theme,
            label,
            theme.tick_text_appearance(crate::layout::AxisSide::Left),
            tick_width,
            PhysicalTextAlignment::End,
            "y-axis tick label",
            &context
                .fit_scope()
                .child(crate::layout::AddressRole::AxisLeft, 0)?,
        ))?;
        if !text.lines.is_empty() {
            label_heights[index] = crate::layout::text::font_fit::hard_height(theme, &text)?.0
                + 2.0 * crate::layout::LABEL_CLEARANCE;
        }
    }
    let pitch = if selection.is_all() {
        0.0
    } else {
        crate::layout::category_label_span(selection, count, |index| Ok(label_heights[index]))?
            / count as f64
    };
    for (index, hard) in hard.iter_mut().enumerate() {
        *hard = hard.max(if selection.is_all() {
            label_heights[index]
        } else {
            pitch
        });
    }
    for (index, plan) in annotations.values.iter().enumerate() {
        if let Some(plan) = plan {
            let (height, size) = crate::layout::text::font_fit::hard_height(theme, plan)?;
            let padding = theme.annotations.get_cells().value_lengths(size)?;
            if !plan.lines.is_empty() {
                hard[index / width] = hard[index / width].max(if height == 0.0 {
                    0.0
                } else {
                    padding.height_with_content(height)?
                });
            }
        }
    }
    for (index, plan) in annotations.rows.iter().enumerate() {
        if let Some(plan) = plan {
            let (height, size) = crate::layout::text::font_fit::hard_height(theme, plan)?;
            let padding = theme.annotations.get_cells().null_row_lengths(size)?;
            if !plan.lines.is_empty() {
                hard[index] = hard[index].max(if height == 0.0 {
                    0.0
                } else {
                    padding.height_with_content(height)?
                });
            }
        }
    }

    let square = columns
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .fold(0.0_f64, f64::max);
    let preferred = crate::layout::kernel::ceil_spatial_quanta(
        square.max(2.0 * theme.typography.axes.tick_label.font_size),
    )?;
    let base = crate::data::source::collect_source(hard.into_iter().map(|height| {
        let min = crate::layout::kernel::ceil_spatial_quanta(height)?;
        Ok(TrackSpec {
            min,
            preferred: min.max(preferred),
            max: None,
            flexible: true,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        })
    }))?;
    let bottom = crate::layout::kernel::nearest_spatial_quanta(panel.y0)?;
    let top = crate::layout::kernel::nearest_spatial_quanta(panel.y1)?;
    let total = top
        .checked_sub(bottom)
        .ok_or_else(|| Error::Render("Heatmap assigned row track span overflowed".into()))?;
    let children: [GridRequirement<'_>; 0] = [];
    let allocation = match crate::layout::kernel::allocate_grid_axis(
        &base,
        &children,
        total,
        [0, 0],
        0,
        None,
        &[],
        true,
        context.fit_scope(),
    )? {
        FitOutcome::Measured(allocation) => allocation,
        FitOutcome::Miss(failure) => return Err(failure.into()),
    };
    let mut edges = Vec::new();
    crate::data::source::reserve_source(&mut edges, count + 1)?;
    let mut edge = top;
    edges.push(track_pixels(edge));
    for height in allocation.sizes {
        edge = edge
            .checked_sub(height)
            .ok_or_else(|| Error::Render("Heatmap row edge overflowed spatial quanta".into()))?;
        edges.push(track_pixels(edge));
    }
    Ok(edges)
}

fn retained_in<'v>(
    registered: Option<&'v crate::orchestrator::registration::PlotRegistration<'_>>,
) -> Result<(&'v HeatmapData, [&'v [String]; 2]), Error> {
    if registered.is_none() {
        return Err(Error::Render(
            "heatmap requires root-prepared semantics".into(),
        ));
    }
    match crate::layout::interior::preference::panel(registered, "Heatmap")?.as_ref() {
        crate::orchestrator::registration::FamilyRef::Heatmap(marks) => Ok((
            marks,
            [0, 1].map(|side| {
                registered
                    .expect("prepared Heatmap occurrence")
                    .axes
                    .categories(side)
                    .expect("prepared Heatmap categories")
                    .raw
                    .as_slice()
            }),
        )),
        _ => Err(Error::Render(
            "heatmap requires root-prepared semantics".into(),
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ResolvedColorDomain {
    minimum: f64,
    maximum: f64,
    center: Option<f64>,
}

#[derive(Debug, PartialEq)]
struct PreparedHeatmapColor {
    selection: ContinuousColorScale,
    scale: crate::theme::ContinuousColors,
}

impl PreparedHeatmapColor {
    fn resolve(
        domain: ResolvedColorDomain,
        selection: ContinuousColorScale,
    ) -> Result<Self, Error> {
        if selection.get_center().map(f64::to_bits) != domain.center.map(f64::to_bits) {
            return Err(Error::Render(
                "resolved Heatmap domain disagrees with its retained scale selection".into(),
            ));
        }
        Ok(Self {
            scale: crate::theme::ContinuousColors::selected(
                (domain.minimum, domain.maximum),
                &selection,
            )?,
            selection,
        })
    }

    fn domain(&self) -> ResolvedColorDomain {
        let (minimum, maximum) = self.scale.domain();
        ResolvedColorDomain {
            minimum,
            maximum,
            center: self.selection.get_center(),
        }
    }
}

/// The one prepared-axis fast path is usable only for the appearance and
/// continuous domain that actually selected the annotation glyph roles.
#[derive(Debug)]
pub(crate) struct HeatmapIntrinsicCache {
    layouts: crate::text::roles::TextRoles,
    minimum: (f64, f64),
    without_y_labels: (f64, f64),
    color_scale: crate::theme::ContinuousColors,
    contrast_light: crate::theme::TextTheme,
    contrast_dark: crate::theme::TextTheme,
    tick_label: crate::theme::TextTheme,
    category_labels: [crate::coordinates::CategoryLabelSelection; 2],
    axis_title: crate::theme::TextTheme,
    titles: [Option<crate::Text>; 2],
    null_rows: Vec<Option<crate::Text>>,
    plot_panel: crate::theme::Color,
    canvas_root: crate::theme::Color,
    canvas_override: Option<crate::theme::Color>,
    backdrop: OpaqueColor,
    cell_marks: crate::theme::mark::CellMarkRoles,
    cell_annotations: crate::theme::annotation::CellAnnotationGeometry,
    value_presentation: Option<std::sync::Arc<crate::numeric::set::NumericPresentation>>,
    fill_binding: AlphaEncoding,
    fill_alphas: std::sync::Arc<Vec<Option<ObservationAlpha>>>,
    value_labels: std::sync::Arc<Vec<Option<String>>>,
    display_mask: std::sync::Arc<Vec<bool>>,
}

impl HeatmapIntrinsicCache {
    fn matches_inputs(
        &self,
        prepared: &HeatmapData,
        axes: &crate::orchestrator::registration::PreparedAxesOwner,
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> bool {
        let source = registered.source;
        self.color_scale.same(&prepared.color.scale)
            && self.layouts == theme.text_layouts
            && self.category_labels
                == [axes.axis(source, 0), axes.axis(source, 1)].map(|axis| {
                    axis.authored()
                        .expect("coordinate authored intent")
                        .category_labels
                        .clone()
                })
            && self.titles.each_ref().map(Option::as_ref) == [axes.label(0), axes.label(1)]
            && self.null_rows == prepared.null_row_annotations
            && self
                .contrast_light
                .same(&theme.typography.annotations.contrast.light)
            && self
                .contrast_dark
                .same(&theme.typography.annotations.contrast.dark)
            && self.tick_label.same(&theme.typography.axes.tick_label)
            && self.axis_title.same(&theme.typography.axes.axis_title)
            && self.plot_panel == theme.surfaces.plot_panel
            && self.canvas_root == theme.surfaces.canvas_root
            && self.canvas_override == theme.canvas_surface_override
            && self.backdrop == theme.annotations.get_planning_backdrop()
            && self.cell_marks == *theme.marks.get_cells()
            && self.cell_annotations == *theme.annotations.get_cells()
            && self.value_presentation == prepared.value_presentation
            && self.fill_binding == prepared.fill_binding
            && self.fill_alphas == prepared.fill_alphas
            && self.value_labels == prepared.value_labels
            && self.display_mask == prepared.display_mask
    }

    fn new(
        minimum: (f64, f64),
        without_y_labels: (f64, f64),
        prepared: &HeatmapData,
        axes: &crate::orchestrator::registration::PreparedAxesOwner,
        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<Self, Error> {
        let source = registered.source;
        let color_scale = prepared.color.scale.clone();
        let text = |role: &crate::theme::TextTheme| -> Result<_, Error> {
            crate::theme::TextTheme::new(
                crate::data::source::copy_font_stack(role.get_stack())?,
                role.get_color(),
                role.get_font_size(),
                role.get_weight(),
                role.get_line_height(),
            )
        };
        Ok(Self {
            minimum,
            layouts: theme.text_layouts.clone(),
            without_y_labels,
            color_scale,
            contrast_light: text(&theme.typography.annotations.contrast.light)?,
            contrast_dark: text(&theme.typography.annotations.contrast.dark)?,
            tick_label: text(&theme.typography.axes.tick_label)?,
            category_labels: [axes.axis(source, 0), axes.axis(source, 1)].map(|axis| {
                axis.authored()
                    .expect("coordinate authored intent")
                    .category_labels
                    .clone()
            }),
            axis_title: text(&theme.typography.axes.axis_title)?,
            titles: [axes.copy_label(0)?, axes.copy_label(1)?],
            null_rows: crate::data::source::collect_source(
                prepared
                    .null_row_annotations
                    .iter()
                    .map(|text| text.as_ref().map(crate::Text::try_copy).transpose()),
            )?,
            plot_panel: theme.surfaces.plot_panel,
            canvas_root: theme.surfaces.canvas_root,
            canvas_override: theme.canvas_surface_override,
            backdrop: theme.annotations.get_planning_backdrop(),
            cell_marks: theme.marks.get_cells().clone(),
            cell_annotations: theme.annotations.get_cells().clone(),
            value_presentation: prepared.value_presentation.clone(),
            fill_binding: prepared.fill_binding.clone(),
            fill_alphas: prepared.fill_alphas.clone(),
            value_labels: prepared.value_labels.clone(),
            display_mask: prepared.display_mask.clone(),
        })
    }
}

/// Hard consequences of the current cell-label algorithm, before a colorbar,
/// frame, or cell is assigned. Category packing and elision remain T5e.
pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    registered
        .and_then(|registered| registered.axes.coordinate())
        .ok_or_else(|| Error::Render("heatmap intrinsics require root-prepared axes".into()))?;
    retained_in(registered)?;
    let (minimum, without_y_labels) = heatmap_minima(
        intrinsic,
        &crate::orchestrator::root::intrinsic_inputs(registered, theme, operation)?,
    )?;
    if crate::orchestrator::registration::axis_tick_labels_visible(registered, 1) {
        Ok(minimum)
    } else {
        Ok(without_y_labels)
    }
}

pub(crate) fn natural_body_preference(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let (prepared, levels) = retained_in(registered)?;
    let hard = intrinsic_body_minimum(registered, intrinsic, operation, theme)?;
    let registered_ref = registered.expect("prepared Heatmap occurrence");
    let axes = registered_ref
        .axes
        .coordinate()
        .ok_or_else(|| Error::Render("natural Heatmap axes missing".into()))?;
    let labels = axes
        .categories(0)
        .ok_or_else(|| Error::Render("natural Heatmap columns missing".into()))?;
    let specs = column_track_specs(
        prepared,
        levels,
        crate::orchestrator::registration::axis_tick_labels_visible(registered, 0),
        |index| &labels.ticks[index].label,
        &axes
            .axis(registered_ref.source, 0)
            .authored()
            .expect("coordinate authored intent")
            .category_labels,
        theme,
    )?;
    let mut preferred_width = 0.0_f64;
    let mut preferred_column = 0_i64;
    for spec in &specs {
        preferred_column = preferred_column.max(spec.preferred);
        preferred_width += spec.preferred as f64 / 1024.0;
        if !preferred_width.is_finite() {
            return Err(Error::Render(
                "heatmap column preferred widths overflowed".into(),
            ));
        }
    }
    let preferred_column = preferred_column as f64 / 1024.0;
    let em = 2.0 * theme.typography.axes.tick_label.font_size;
    let row_labels = visible_row_label_preferences(registered, theme)?;
    let mut preferred_height = 0.0_f64;
    for height in row_labels {
        preferred_height += height.max(preferred_column).max(em);
        if !preferred_height.is_finite() {
            return Err(Error::Render(
                "heatmap row preferred heights overflowed".into(),
            ));
        }
    }
    Ok((hard.0.max(preferred_width), hard.1.max(preferred_height)))
}

pub(crate) fn natural_body_height(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
) -> Result<f64, Error> {
    let (marks, levels) = retained_in(registered)?;
    let axes = registered
        .and_then(|registered| registered.axes.coordinate())
        .ok_or_else(|| Error::Render("natural Heatmap axes missing".into()))?;
    theme.text.prepared_font_environment()?;
    let labels = axes
        .categories(0)
        .ok_or_else(|| Error::Render("natural Heatmap columns missing".into()))?;
    let columns = assigned_columns(
        marks,
        levels,
        crate::orchestrator::registration::axis_tick_labels_visible(registered, 0),
        |index| &labels.ticks[index].label,
        &axes
            .axis(registered.expect("prepared Heatmap occurrence").source, 0)
            .authored()
            .expect("coordinate authored intent")
            .category_labels,
        PixelRect::new(0.0, width, 0.0, 1.0),
        theme,
        &crate::layout::fit::FitScope::root(),
    )
    .map_err(crate::layout::fit::PlanError::into_error)?;
    let annotations = measure_annotations(
        chart,
        marks,
        &columns,
        theme,
        &theme.text_contrast()?,
        &crate::layout::fit::FitScope::root(),
    )
    .map_err(crate::layout::fit::PlanError::into_error)?;
    let preferred = columns
        .windows(2)
        .map(|edge| edge[1] - edge[0])
        .fold(2.0 * theme.typography.axes.tick_label.font_size, f64::max);
    let mut heights = crate::data::source::collect_source(levels[1].iter().map(|_| Ok(preferred)))?;
    let cell = intrinsic_cell_ink(marks, levels, theme)?;
    let row_cell = cell.1 / levels[1].len().max(1) as f64;
    let row_labels = visible_row_label_preferences(registered, theme)?;
    for (height, label) in heights.iter_mut().zip(row_labels) {
        *height = height.max(row_cell).max(label);
    }
    for (index, plan) in annotations.values.iter().enumerate() {
        if let Some(plan) = plan {
            let padding = theme
                .annotations
                .get_cells()
                .value_lengths(plan.style.font_size)?;
            heights[index / marks.x_len] =
                heights[index / marks.x_len].max(if plan.lines.is_empty() {
                    0.0
                } else {
                    padding.height_with_content(plan.occupied_size().1)?
                });
        }
    }
    for (index, plan) in annotations.rows.iter().enumerate() {
        if let Some(plan) = plan {
            let padding = theme
                .annotations
                .get_cells()
                .null_row_lengths(plan.style.font_size)?;
            if !plan.lines.is_empty() {
                heights[index] =
                    heights[index].max(padding.height_with_content(plan.occupied_size().1)?);
            }
        }
    }
    heights.into_iter().try_fold(0.0_f64, |total, height| {
        let next = total + height;
        if !next.is_finite() {
            return Err(Error::Render(
                "Heatmap natural row heights overflowed".into(),
            ));
        }
        Ok(next)
    })
}

fn intrinsic_cell_ink(
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let (columns, rows) = (levels[0].len(), levels[1].len());
    let (data_cols, data_rows) = (prepared.x_len, prepared.y_len);
    let slots = data_cols.checked_mul(data_rows).ok_or_else(|| {
        Error::Render("heatmap declared cell topology exceeds spatial capacity".into())
    })?;
    if columns < data_cols
        || rows < data_rows
        || data_cols == 0
        || data_rows == 0
        || prepared.display_mask.len() != prepared.cells.len()
        || prepared.highlighted.len() != prepared.cells.len()
        || prepared.null_row_annotations.len() != data_rows
        || prepared.cells.len() != slots
    {
        return Err(Error::Render(
            "heatmap cell topology differs from prepared category tracks".into(),
        ));
    }
    let quantum = 1.0 / 1024.0;
    let cell = |outline: Option<&crate::theme::OutlineTheme>, inward: bool| -> Result<_, Error> {
        let mut fill =
            crate::theme::FixedFillTheme::new(crate::theme::Color::rgb(0, 0, 0), outline.cloned())?
                .backend_style();
        if inward {
            fill = fill.inner_stroke();
        }
        let (x, y) = crate::render::geometry::rectangular_fill_ink_outset(&fill)?;
        Ok((x + quantum, y + quantum))
    };
    let mut normal = None;
    let mut highlight = None;
    let mut missing_row = None;
    let mut cross = None;
    let mut pitch = (quantum, quantum);

    for y in 0..data_rows {
        if prepared.null_row_annotations[y].is_some() {
            let ink = if let Some(ink) = missing_row {
                ink
            } else {
                let ink = cell(theme.marks.get_cells().get_missing_row_outline(), false)?;
                missing_row = Some(ink);
                ink
            };
            pitch.0 = pitch.0.max(ink.0);
            pitch.1 = pitch.1.max(ink.1);
        }
        for x in 0..data_cols {
            if !active_cell(prepared.layout, x, y) {
                continue;
            }
            if prepared.null_row_annotations[y].is_some() {
                continue;
            }
            let index = y * data_cols + x;
            if prepared.display_mask[index] {
                continue;
            }
            let ink = if prepared.highlighted[index] {
                if let Some(ink) = highlight {
                    ink
                } else {
                    let ink = cell(
                        Some(theme.annotations.get_cells().get_highlight_outline()),
                        true,
                    )?;
                    highlight = Some(ink);
                    ink
                }
            } else if let Some(ink) = normal {
                ink
            } else {
                let ink = cell(theme.marks.get_cells().get_cell_outline(), false)?;
                normal = Some(ink);
                ink
            };
            pitch.0 = pitch.0.max(ink.0);
            pitch.1 = pitch.1.max(ink.1);
            if prepared.cells[index].is_none() {
                let cross = if let Some(stroke) = cross {
                    stroke
                } else {
                    let stroke = crate::render::geometry::line_ink_width(
                        &theme.marks.get_cells().get_missing_cross().backend_style(),
                    )?;
                    cross = Some(stroke);
                    stroke
                };
                let span = (2.0_f64).max(cross + 2.0 * quantum) + quantum;
                pitch.0 = pitch.0.max(span);
                pitch.1 = pitch.1.max(span);
            }
        }
    }
    let columns = f64::from(
        u32::try_from(columns)
            .map_err(|_| Error::Render("heatmap column count exceeds spatial range".into()))?,
    );
    let rows = f64::from(
        u32::try_from(rows)
            .map_err(|_| Error::Render("heatmap row count exceeds spatial range".into()))?,
    );
    let result = (pitch.0 * columns, pitch.1 * rows);
    if !result.0.is_finite() || !result.1.is_finite() {
        return Err(Error::Render(
            "heatmap painted cell hard span overflowed".into(),
        ));
    }
    Ok(result)
}

fn column_label_widths(
    _prepared: &HeatmapData,
    label: &str,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    if let Some(layout) = &theme.text_layouts.ticks[0] {
        if layout.hidden()
            || layout
                .instructions()
                .visibility
                .as_ref()
                .is_some_and(crate::text::TextVisibility::reduces)
            || layout.instructions().overlap == Some(crate::text::TextOverlap::Allow)
        {
            return Ok((0.0, 0.0));
        }
    }
    let (hard, preferred) = crate::layout::fit::intrinsic_widths(
        theme,
        label,
        theme.tick_text_appearance(crate::layout::AxisSide::Bottom),
        "Heatmap category intrinsic",
    )?;
    let clearance = 2.0 * crate::layout::LABEL_CLEARANCE;
    Ok((hard + clearance, preferred + clearance))
}

fn column_label_hard(
    prepared: &HeatmapData,
    label: &str,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    Ok(column_label_widths(prepared, label, theme)?.0)
}

fn visible_row_label_preferences(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<Vec<f64>, Error> {
    let (_, levels) = retained_in(registered)?;
    let count = levels[1].len();
    let mut heights = crate::data::source::collect_source((0..count).map(|_| Ok(0.0)))?;
    let Some(registered) = registered else {
        return Ok(heights);
    };
    if !crate::orchestrator::registration::axis_tick_labels_visible(Some(registered), 1) {
        return Ok(heights);
    }
    let Some(axes) = registered.axes.coordinate() else {
        return Ok(heights);
    };
    let Some(categories) = axes.categories(1) else {
        return Ok(heights);
    };
    if categories.ticks.len() != count {
        return Err(Error::Render(
            "Heatmap prepared row label count differs from tracks".into(),
        ));
    }
    let appearance = theme.tick_text_appearance(crate::layout::AxisSide::Left);
    if appearance.hidden()
        || theme.text_layouts.ticks[1].as_ref().is_some_and(|layout| {
            layout
                .instructions()
                .visibility
                .as_ref()
                .is_some_and(crate::text::TextVisibility::reduces)
        })
    {
        return Ok(heights);
    }
    let selection = &axes
        .axis(registered.source, 1)
        .authored()
        .expect("coordinate authored intent")
        .category_labels;
    for index in selection.indices(count) {
        let plan = theme.measure_appearance_text(
            &categories.ticks[index].label,
            appearance,
            PhysicalTextAlignment::End,
            "Heatmap row label preference",
        )?;
        if !plan.lines.is_empty() {
            heights[index] = plan.occupied_size().1 + 2.0 * crate::layout::LABEL_CLEARANCE;
        }
    }
    if !selection.is_all() {
        let span =
            crate::layout::category_label_span(selection, count, |index| Ok(heights[index]))?;
        let pitch = span / count as f64;
        for height in &mut heights {
            *height = height.max(pitch);
        }
    }
    Ok(heights)
}

#[expect(
    clippy::type_complexity,
    reason = "visible and hidden-y summaries share one appearance-keyed analysis"
)]
pub(crate) fn heatmap_minima(
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    input: &crate::orchestrator::root::PlotIntrinsicInputs<'_, '_>,
) -> Result<((f64, f64), (f64, f64)), Error> {
    let theme = &input.request;
    let axes = input
        .registered
        .axes
        .coordinate()
        .expect("prepared Heatmap axes");
    let source = input.registered.source;
    let crate::orchestrator::registration::PreparedFamily::Heatmap(prepared) =
        &input.registered.family
    else {
        unreachable!("prepared Heatmap intrinsic family")
    };
    let diagnostic_scope = input.diagnostic_scope;
    theme.text.prepared_font_environment()?;
    let crate::orchestrator::root::PlotIntrinsicKind::Heatmap { value } = intrinsic.kind() else {
        unreachable!("Heatmap intrinsic slot")
    };
    let _ = diagnostic_scope;

    if let Some(cached) = value.get() {
        if cached.matches_inputs(prepared, axes, input.registered, theme) {
            return Ok((cached.minimum, cached.without_y_labels));
        }
    }
    let mut minimum = (1.0_f64 / 1024.0, 1.0_f64 / 1024.0);
    let levels = [0, 1].map(|side| {
        axes.categories(side)
            .expect("prepared Heatmap categories")
            .raw
            .as_slice()
    });
    let cell = intrinsic_cell_ink(prepared, levels, theme)?;
    let columns = levels[0].len();
    let base_column = (cell.0 / columns as f64).max(1.0 / 1024.0);
    let mut column_hard =
        crate::data::source::collect_source((0..columns).map(|_| Ok(base_column)))?;
    let mut row_hard = crate::data::source::collect_source(
        (0..levels[1].len()).map(|_| Ok(cell.1 / levels[1].len() as f64)),
    )?;
    let x_labels = &axes
        .categories(0)
        .ok_or_else(|| Error::Render("Heatmap x intrinsic labels missing".into()))?;
    let y_labels = &axes
        .categories(1)
        .ok_or_else(|| Error::Render("Heatmap y intrinsic labels missing".into()))?;
    let (x_labels, y_labels) = (&x_labels.ticks, &y_labels.ticks);
    for (index, label) in x_labels.iter().enumerate().filter(|(index, _)| {
        input.registered.policy.axis_text.tick_labels[0]
            && axes
                .axis(source, 0)
                .authored()
                .expect("coordinate authored intent")
                .category_labels
                .includes(*index, x_labels.len())
    }) {
        column_hard[index] =
            column_hard[index].max(column_label_hard(prepared, &label.label, theme)?);
    }
    let mut y_label_hard =
        crate::data::source::collect_source((0..y_labels.len()).map(|_| Ok(0.0_f64)))?;
    for (index, label) in y_labels.iter().enumerate().filter(|(index, _)| {
        axes.axis(source, 1)
            .authored()
            .expect("coordinate authored intent")
            .category_labels
            .includes(*index, y_labels.len())
    }) {
        if theme.text_layouts.ticks[1].as_ref().is_some_and(|layout| {
            layout
                .instructions()
                .visibility
                .as_ref()
                .is_some_and(crate::text::TextVisibility::reduces)
        }) {
            continue;
        }
        let plan = theme.measure_appearance_text(
            &label.label,
            theme.tick_text_appearance(crate::layout::AxisSide::Left),
            PhysicalTextAlignment::End,
            "Heatmap row intrinsic",
        )?;
        if !plan.lines.is_empty() {
            y_label_hard[index] = plan.occupied_size().1 + 2.0 * crate::layout::LABEL_CLEARANCE;
        }
    }

    let eligible = crate::data::source::collect_source(
        prepared
            .value_labels
            .iter()
            .enumerate()
            .filter(|(_, label)| label.is_some())
            .map(|(index, _)| Ok(index)),
    )?;
    let contrast = theme.text_contrast()?;
    for (index, (source, _fill)) in prepared
        .value_labels
        .iter()
        .zip(&prepared.fills)
        .enumerate()
        .filter_map(|(index, (source, fill))| Some((index, (source.as_deref()?, (*fill)?))))
    {
        let fill = prepared
            .resolved_cell_fill(index, theme.marks.get_cells().get_fill_alpha())
            .expect("prepared finite cell");
        let appearance = contrast.select(fill);
        let appearance =
            crate::text::TextAppearance::from(appearance).layout(theme.text_layouts.value.as_ref());
        if !appearance.includes(index, &eligible) {
            continue;
        }
        let plan = theme.measure_appearance_text(
            source,
            appearance,
            PhysicalTextAlignment::Center,
            "heatmap value intrinsic",
        )?;
        let padding = theme
            .annotations
            .get_cells()
            .value_lengths(plan.style.font_size)?;
        let hard_width = crate::layout::fit::intrinsic_widths(
            theme,
            source,
            appearance,
            "heatmap value intrinsic",
        )?
        .0;
        if !plan.lines.is_empty() {
            column_hard[index % columns] =
                column_hard[index % columns].max(padding.width_with_content(hard_width)?);
            row_hard[index / columns] =
                row_hard[index / columns].max(padding.height_with_content(plan.occupied_size().1)?);
        }
    }
    reserve_merged_rows(prepared, &mut column_hard, Some(&mut row_hard), theme)?;
    let total_columns = column_hard.into_iter().try_fold(0.0_f64, |total, width| {
        let next = total + width;
        if !next.is_finite() {
            return Err(Error::Render(
                "heatmap column hard widths overflowed".into(),
            ));
        }
        Ok(next)
    })?;
    minimum.0 = minimum.0.max(total_columns);
    minimum.0 = minimum.0.max(cell.0);
    let without_y_height = row_hard.iter().sum::<f64>().max(cell.1);
    minimum.1 = row_hard
        .iter()
        .zip(&y_label_hard)
        .map(|(row, label)| row.max(*label))
        .sum::<f64>()
        .max(cell.1);
    let mut without_y_labels = (minimum.0, without_y_height);
    for (side, title) in [axes.label(0), axes.label(1)].into_iter().enumerate() {
        let Some(title) = title else { continue };
        let hard = crate::layout::Axis::title_minimum(theme, title, side == 1)?;
        if side == 0 {
            minimum.0 = minimum.0.max(hard);
            without_y_labels.0 = without_y_labels.0.max(hard);
        } else {
            minimum.1 = minimum.1.max(hard);
            without_y_labels.1 = without_y_labels.1.max(hard);
        }
    }
    if value.get().is_none() {
        let cache = HeatmapIntrinsicCache::new(
            minimum,
            without_y_labels,
            prepared,
            axes,
            input.registered,
            theme,
        )?;
        let _ = value.set(Box::new(cache));
    }
    Ok((minimum, without_y_labels))
}

/// The minimum and the final allocation must both leave one contiguous
/// visible span for each merged label. The hidden tracks cannot host text.
fn reserve_merged_rows(
    prepared: &HeatmapData,
    column_hard: &mut [f64],
    mut row_heights: Option<&mut [f64]>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(), Error> {
    if !prepared.null_row_annotations.iter().any(Option::is_some) {
        return Ok(());
    }
    let default = theme
        .text_contrast()?
        .select(prepared.missing_cell_fill(theme.theme));
    let eligible = crate::data::source::collect_source(
        prepared
            .null_row_annotations
            .iter()
            .enumerate()
            .filter(|(_, label)| label.is_some())
            .map(|(index, _)| Ok(index)),
    )?;
    for (row, source) in prepared
        .null_row_annotations
        .iter()
        .enumerate()
        .filter_map(|(row, text)| Some((row, text.as_ref()?)))
    {
        let appearance = source.appearance(
            crate::text::TextAppearance::from(default).layout(theme.text_layouts.null_row.as_ref()),
        );
        if !appearance.includes(row, &eligible) {
            continue;
        }
        let authored = theme.authored(source, appearance)?;
        let (request, display) = authored.bind(theme);
        let hard = crate::layout::fit::intrinsic_widths(
            &request,
            display,
            appearance,
            "heatmap fully-null row annotation",
        )?
        .0;
        let padding = theme
            .annotations
            .get_cells()
            .null_row_lengths(appearance.theme.get_font_size())?;
        reserve_row_span(
            column_hard,
            prepared.row_mask(row),
            padding.width_with_content(hard)?,
        );
        let Some(row_hard) = row_heights.as_deref_mut() else {
            continue;
        };
        let unwrapped = request.measure_appearance_text(
            display,
            appearance,
            source
                .resolved_alignment(crate::text::TextAlignment::Center)
                .into(),
            "heatmap fully-null row annotation",
        )?;
        if !unwrapped.lines.is_empty() {
            row_hard[row] =
                row_hard[row].max(padding.height_with_content(unwrapped.occupied_size().1)?);
        }
    }
    Ok(())
}

fn reserve_row_span(widths: &mut [f64], hidden: &[bool], required: f64) {
    let span = |run: std::ops::Range<usize>| (0., widths[run].iter().sum::<f64>());
    if let Some((index, _, available)) = widest_run(hidden, span) {
        if available < required {
            let run = visible_runs(hidden)
                .nth(index)
                .expect("selected visible span");
            let extra = (required - available) / run.len() as f64;
            for width in &mut widths[run] {
                *width += extra;
            }
        }
    }
}

/// Contiguous unmasked cells in display order.
fn visible_runs(hidden: &[bool]) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut cursor = 0;
    std::iter::from_fn(move || {
        while cursor < hidden.len() && hidden[cursor] {
            cursor += 1;
        }
        let start = cursor;
        while cursor < hidden.len() && !hidden[cursor] {
            cursor += 1;
        }
        (cursor > start).then_some(start..cursor)
    })
}

/// Find the first widest physical span. During measurement the caller uses
/// cumulative edges; projected marks supply the actual outer cell boundaries.
fn widest_run(
    hidden: &[bool],
    span: impl Fn(std::ops::Range<usize>) -> (f64, f64),
) -> Option<(usize, f64, f64)> {
    let mut chosen = None;
    let mut width = 0.;
    for (index, run) in visible_runs(hidden).enumerate() {
        let (left, right) = span(run);
        let extent = right - left;
        // Projection may reverse the column axis. Compare the physical
        // left edge on ties, including roundoff at a common boundary.
        let tolerance = 8. * f64::EPSILON * left.abs().max(right.abs()).max(width);
        if extent > width + tolerance
            || ((extent - width).abs() <= tolerance && chosen.is_some_and(|(_, x, _)| left < x))
        {
            chosen = Some((index, left, right));
            width = extent;
        }
    }
    chosen
}

impl HeatmapData {
    fn row_mask(&self, row: usize) -> &[bool] {
        &self.display_mask[row * self.x_len..(row + 1) * self.x_len]
    }

    fn row_text_width(&self, row: usize, columns: &[f64]) -> f64 {
        widest_run(self.row_mask(row), |run| {
            (columns[run.start], columns[run.end])
        })
        .map_or(0., |(_, left, right)| right - left)
    }

    pub(crate) fn null_row_sources(&self) -> impl Iterator<Item = (usize, &crate::Text)> {
        self.null_row_annotations
            .iter()
            .enumerate()
            .filter_map(|(index, source)| source.as_ref().map(|source| (index, source)))
    }

    pub(crate) fn annotation_labels(
        &self,
        alpha: f64,
    ) -> impl Iterator<Item = (usize, &str, crate::theme::Color)> {
        self.value_labels
            .iter()
            .enumerate()
            .filter_map(move |(index, label)| {
                Some((
                    index,
                    label.as_deref()?,
                    self.resolved_cell_fill(index, alpha)?,
                ))
            })
    }
}

pub(crate) fn measure(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<PlotRenderResult, crate::layout::fit::PlanError> {
    let (prepared, levels) = retained_in(Some(context.registered))?;
    let theme = request;

    let minimum = intrinsic_body_minimum(
        Some(context.registered),
        context.intrinsic(),
        context.operation,
        theme,
    )?;
    let (body, colorbar) =
        if crate::orchestrator::registration::continuous_guide_suppressed(Some(context.registered))
            || crate::orchestrator::registration::continuous_guide_use(
                chart,
                Some(context.registered),
            ) != crate::decorations::legend::discrete::scoped::GuideUse::Local
            || context.guides.use_kind
                != crate::decorations::legend::discrete::scoped::GuideUse::Local
            || crate::orchestrator::registration::guide_descriptor(Some(context.registered))?
                .is_none()
        {
            (context.assignment.local.body, None)
        } else {
            let (body, guide) = guide::measure(
                Some(context.registered),
                context.assignment.local.body,
                minimum.0,
                theme,
                &context
                    .fit_scope()
                    .child(crate::layout::AddressRole::OutsideGuideRight, 0)?,
                context.assignment.local.content_height.then_some(context),
            )?;
            (body, Some(guide))
        };
    let mut annotations = None;
    let mut columns = None;
    let mut rows = None;
    let layout = (|| -> Result<_, crate::layout::fit::PlanError> {
        let x_labels = crate::data::source::collect_source(
            context
                .prepared_category_labels(0)
                .ok_or_else(|| Error::Render("heatmap x labels require prepared axes".into()))?
                .iter()
                .map(|tick| crate::data::source::copy_source_string(&tick.label)),
        )?;
        let y_labels = crate::data::source::collect_source(
            context
                .prepared_category_labels(1)
                .ok_or_else(|| Error::Render("heatmap y labels require prepared axes".into()))?
                .iter()
                .map(|tick| crate::data::source::copy_source_string(&tick.label)),
        )?;
        let wrap_labels = theme.text_layouts.ticks[1].as_ref().is_none_or(|layout| {
            layout.instructions().wrapping != Some(crate::text::TextWrapping::NoSoftWrap)
        });
        let available = context.assignment.local.axis_label_width.max(1.0 / 1024.0);
        if available <= 0.0 {
            return Err(context
                .fit_scope()
                .failure(
                    crate::layout::fit::FitKind::TrackOrResidual,
                    "Heatmap y-axis labels have no assigned perpendicular capacity",
                )
                .into());
        }
        let mut natural = 1.0 / 1024.0;
        let eligible = crate::data::source::collect_source(
            chart
                .y_axis_spec()
                .category_labels
                .indices(y_labels.len())
                .map(Ok),
        )?;
        for (_, label) in y_labels.iter().enumerate().filter(|(index, _)| {
            crate::orchestrator::registration::axis_tick_labels_visible(Some(context.registered), 1)
                && theme
                    .tick_text_appearance(crate::layout::AxisSide::Left)
                    .includes(*index, &eligible)
                && chart
                    .y_axis_spec()
                    .category_labels
                    .includes(*index, y_labels.len())
        }) {
            let plan = theme.measure_appearance_text(
                label,
                theme.tick_text_appearance(crate::layout::AxisSide::Left),
                PhysicalTextAlignment::End,
                "y-axis category label",
            )?;
            natural = f64::max(natural, plan.occupied_size().0.max(plan.fit_width()));
        }
        let tick_width = if natural <= available || !wrap_labels {
            natural.min(available)
        } else {
            theme
                .intrinsic_tick_label_width(
                    chart
                        .y_axis_spec()
                        .category_labels
                        .indices(y_labels.len())
                        .map(|index| y_labels[index].as_str()),
                    body.height(),
                )?
                .min(available)
        };
        let panel = body;
        if panel.width() < minimum.0 || panel.height() < minimum.1 {
            return Err(context.fit_scope().failure(crate::layout::fit::FitKind::SpecializedGeometry,
            "heatmap: canvas is too small after reserving categorical labels and the colorbar; increase chart size"
        ).into());
        }

        let x_count = levels[0].len();
        let y_count = levels[1].len();
        let assigned = assigned_columns(
            prepared,
            levels,
            context.registered.policy.axis_text.tick_labels[0],
            |index| &x_labels[index],
            &chart.x_axis_spec().category_labels,
            panel,
            theme,
            context.fit_scope(),
        )?;
        columns = Some(assigned);
        let column_edges = columns.as_ref().expect("assigned Heatmap columns");
        let mut measured = measure_annotations(
            chart,
            prepared,
            column_edges,
            theme,
            &theme.text_contrast()?,
            context.fit_scope(),
        )?;
        let assigned = assigned_rows(
            prepared,
            levels,
            &measured,
            column_edges,
            &y_labels,
            &chart.y_axis_spec().category_labels,
            crate::orchestrator::registration::axis_tick_labels_visible(
                Some(context.registered),
                1,
            ),
            tick_width,
            context,
            request,
            panel,
        )?;
        for (index, plan) in measured.values.iter_mut().enumerate() {
            if let Some(text) = plan {
                let row = index / x_count;
                *text = crate::layout::text::font_fit::assign_height(
                    theme,
                    text,
                    assigned[row] - assigned[row + 1],
                    &context
                        .fit_scope()
                        .child(crate::layout::AddressRole::HeatmapValueLabel, index)?,
                )?;
            }
        }
        for (row, plan) in measured.rows.iter_mut().enumerate() {
            if let Some(text) = plan {
                *text = crate::layout::text::font_fit::assign_height(
                    theme,
                    text,
                    assigned[row] - assigned[row + 1],
                    &context
                        .fit_scope()
                        .child(crate::layout::AddressRole::HeatmapMergedRow, row)?,
                )?;
            }
        }
        crate::layout::text::font_fit::uniform_options(
            theme,
            &mut measured.values,
            context.fit_scope(),
        )?;
        crate::layout::text::font_fit::uniform_options(
            theme,
            &mut measured.rows,
            context.fit_scope(),
        )?;
        check_annotation_tracks(
            prepared,
            levels,
            &measured,
            column_edges,
            &assigned,
            theme,
            context.fit_scope(),
        )?;
        annotations = Some(measured);
        rows = Some(assigned);
        let row_edges = rows.as_ref().expect("assigned Heatmap rows");
        let x_ticks =
            crate::data::source::collect_source(levels[0].iter().enumerate().map(|(index, _)| {
                let middle = f64::midpoint(column_edges[index], column_edges[index + 1]);
                let x = (middle - panel.x0) / panel.width() * x_count as f64;
                Ok(DisplayTick::new(x, ""))
            }))?;
        let y_ticks = crate::data::source::collect_source(y_labels.into_iter().enumerate().map(
            |(index, label)| {
                let middle = f64::midpoint(row_edges[index], row_edges[index + 1]);
                let y = (middle - panel.y0) / panel.height() * y_count as f64;
                Ok(DisplayTick::new(y, label))
            },
        ))?;
        let axes = context
            .registered
            .axes
            .coordinate()
            .ok_or_else(|| Error::Render("Heatmap requires prepared native axes".into()))?;
        let mut layout = Layout {
            projection: crate::layout::Projection::new(
                (0.0, x_count as f64),
                (0.0, y_count as f64),
                panel.as_tuple(),
            ),
            x_axis: crate::layout::Axis {
                label: axes.copy_label(0)?,
                ticks: x_ticks,
                minor_ticks: Vec::new(),
                minor_numeric: None,
                tick_labels_visible: context.registered.policy.axis_text.tick_labels[0],
                category_labels: axes
                    .axis(context.registered.source, 0)
                    .authored()
                    .expect("coordinate authored intent")
                    .category_labels
                    .clone(),
                explicit_ticks: false,
                assigned_tick_width: None,
                assigned_cells: None,
                source: crate::layout::TickSource::SUPPLIED,
                numeric: None,
                temporal_context: None,
            },
            y_axis: crate::layout::Axis {
                label: axes.copy_label(1)?,
                ticks: y_ticks,
                minor_ticks: Vec::new(),
                minor_numeric: None,
                tick_labels_visible: crate::orchestrator::registration::axis_tick_labels_visible(
                    Some(context.registered),
                    1,
                ),
                category_labels: axes
                    .axis(context.registered.source, 1)
                    .authored()
                    .expect("coordinate authored intent")
                    .category_labels
                    .clone(),
                explicit_ticks: false,
                assigned_tick_width: None,
                assigned_cells: None,
                source: crate::layout::TickSource::SUPPLIED,
                numeric: None,
                temporal_context: None,
            },
        };
        layout.y_axis.assigned_tick_width = Some(tick_width);
        layout.x_axis.assigned_cells = Some(crate::data::source::collect_source(
            column_edges.windows(2).map(|edge| Ok((edge[0], edge[1]))),
        )?);
        layout.y_axis.assigned_cells = Some(crate::data::source::collect_source(
            row_edges.windows(2).map(|edge| Ok((edge[1], edge[0]))),
        )?);
        for (tick, label) in layout.x_axis.ticks.iter_mut().zip(x_labels) {
            tick.label = label.into();
        }
        Ok(layout)
    })()?;
    let panel = layout.projection.panel_box();
    let columns = columns
        .as_ref()
        .ok_or_else(|| Error::Render("selected Heatmap has no assigned column tracks".into()))?;
    let rows = rows
        .as_ref()
        .ok_or_else(|| Error::Render("selected Heatmap has no assigned row tracks".into()))?;
    let annotations = annotations
        .ok_or_else(|| Error::Render("selected Heatmap has no measured cell text".into()))?;

    let mut payload = HeatmapPayload {
        clip: panel,
        cross_style: theme.marks.get_cells().get_missing_cross().backend_style(),
        cells: select_cells(
            context.registered.source,
            prepared,
            levels,
            columns,
            rows,
            theme,
            &annotations,
        )?,
        colorbar: colorbar
            .as_ref()
            .map(|guide| guide::select(guide, panel))
            .transpose()?,
    };
    payload.validate_annotation_ink(theme, context.fit_scope())?;
    let geometry = payload.geometry()?;

    let mut result = PlotRenderResult::new(
        layout,
        crate::orchestrator::registration::guide_descriptor(Some(context.registered))?,
    )
    .with_resolved_axis_keys(
        crate::data::source::collect_source(
            levels[0]
                .iter()
                .map(|s| crate::data::source::copy_source_string(s)),
        )?,
        crate::data::source::collect_source(
            levels[1]
                .iter()
                .map(|s| crate::data::source::copy_source_string(s)),
        )?,
    );
    result.x_domain = crate::spec::AxisDomain::Categorical;
    result
        .numeric_presentation
        .clone_from(&prepared.value_presentation);
    result.y_domain = crate::spec::AxisDomain::Categorical;
    result.axes = Some(result.layout.measure_axes_with_capture(
        &theme.with_text_projection(
            context.registered,
            &result.layout,
            context.assignment.local.dimensions,
        ),
        context.fit_scope(),
        context.semantic_inputs(crate::orchestrator::assignment::AxisPairScope::Pair)?,
        [None, None],
        context.registered.policy.replace_default_grid,
        || crate::layout::CoordinateLayoutInputs::for_panel(theme, context.registered),
    )?);

    let texts = payload
        .cells
        .iter()
        .filter_map(|cell| cell.text.as_ref())
        .chain(payload.colorbar.iter().flat_map(|bar| {
            bar.calls.iter().filter_map(|call| match call {
                crate::decorations::legend::LegendCall::Text(_, _, text) => Some(text),
                _ => None,
            })
        }));
    for text in texts {
        crate::data::source::reserve_source(&mut result.producer_text, 1)?;
        result.producer_text.push(text.clone());
    }
    result.marks = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Heatmap(payload),
            geometry,
        },
    )?);
    Ok(result)
}

fn category_levels(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    x: &[String],
    y: &[String],
) -> Result<[Vec<String>; 2], Error> {
    let cartesian = |values: &[String], order: &CategoryOrder, axis: &str| {
        let observed = crate::data::source::source_levels(values)?;
        if let (Some(input), CategoryOrder::Explicit(_)) = (chart.input_ref().confusion(), order) {
            if let Some(names) = input.order_labels(chart.get_labels())? {
                let reordered = resolve_axis_order(&names, order, axis, false)?;
                return crate::data::source::collect_source(reordered.iter().map(|name| {
                    let index = names
                        .iter()
                        .position(|s| s == name)
                        .expect("validated class label");
                    crate::data::source::copy_source_string(&observed[index])
                }));
            }
        }
        resolve_axis_order(&observed, order, axis, !data.is_full_plot())
    };
    match chart.heatmap_layout_spec() {
        HeatmapLayout::Cartesian => Ok([
            cartesian(x, chart.x_category_order_spec(), "x")?,
            cartesian(y, chart.y_category_order_spec(), "y")?,
        ]),
        layout => {
            let observed = triangular_family_order(x, y, layout)?;
            let family = resolve_triangular_order(chart, &observed, !data.is_full_plot())?;
            let copy = crate::data::source::collect_source(
                family
                    .iter()
                    .map(|level| crate::data::source::copy_source_string(level)),
            )?;
            Ok([copy, family])
        }
    }
}

/// Missing blocks are guide compatibility, so discover them before preparation
/// can format any colorbar. A valid grid has one row per admitted cell; a
/// missing observation or fewer rows than active cells needs the missing key.
pub(crate) fn shared_missing_key(
    source: &PlotDescription,
    rows: Option<&[usize]>,
    selection: &ContinuousColorScale,
    theme: &crate::theme::ResolvedTheme,
) -> Result<Option<crate::decorations::legend::descriptor::MissingKey>, Error> {
    use crate::data::DataColumn;
    use std::collections::{HashMap, HashSet};

    let values = source
        .input_ref()
        .continuous_color()
        .expect("native Heatmap colors");
    let selected = || {
        (0..rows.map_or(values.len(), <[usize]>::len)).map(|row| rows.map_or(row, |rows| rows[row]))
    };
    let mask = source
        .display_mask_col()
        .and_then(|key| source.data_column(key));
    let has_null = selected().any(|row| {
        values.get(row).flatten().is_none()
            && !matches!(mask,Some(DataColumn::Boolean(v)) if v.get(row)==Some(Some(true)))
    });
    if !has_null {
        let shape = source.heatmap_layout_spec();
        let triangular = shape != HeatmapLayout::Cartesian;
        let mut normalized = HashMap::new();
        let mut categories = [HashSet::new(), HashSet::new()];
        for (side, column) in [source.x_col(), source.y_col()].into_iter().enumerate() {
            let Some(DataColumn::Category(column)) =
                column.and_then(|column| source.data_column(column))
            else {
                return Err(Error::Data(
                    "heatmap axes require categorical inputs".into(),
                ));
            };
            for row in selected() {
                crate::operation::check()?;
                let value = column
                    .get(row)
                    .flatten()
                    .ok_or_else(|| Error::Data("heatmap category cannot be missing".into()))?;
                let level = if let Some(level) = normalized.get(value) {
                    std::sync::Arc::clone(level)
                } else {
                    let level =
                        std::sync::Arc::new(crate::data::source::normalize_source_string(value)?);
                    normalized.insert(value, std::sync::Arc::clone(&level));
                    level
                };
                categories[if triangular { 0 } else { side }].insert(level);
            }
        }
        let [x, y] = categories.each_ref().map(HashSet::len);
        let expected = match shape {
            HeatmapLayout::Cartesian => x.saturating_mul(y),
            HeatmapLayout::LowerTriangle { diagonal }
            | HeatmapLayout::UpperTriangle { diagonal } => {
                x.saturating_mul(if diagonal {
                    x.saturating_add(1)
                } else {
                    x.saturating_sub(1)
                }) / 2
            }
        };
        if rows.map_or(values.len(), <[usize]>::len) >= expected {
            return Ok(None);
        }
    }
    Ok(Some(missing_key(
        selection
            .get_extremes()
            .missing
            .unwrap_or_else(|| theme.marks.get_cells().get_missing_fill()),
        theme,
    )?))
}

fn missing_key(
    fill: crate::Color,
    theme: &crate::theme::ResolvedTheme,
) -> Result<crate::decorations::legend::descriptor::MissingKey, Error> {
    Ok(crate::decorations::legend::descriptor::MissingKey {
        fill,
        outline: theme.marks.get_cells().get_missing_key_outline().cloned(),
        label: crate::data::source::copy_source_string("Missing")?,
    })
}

pub(crate) fn prepare(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    selection: ContinuousColorScale,
    numeric: crate::numeric::source::NumericBinding<'_>,
    materialization: crate::orchestrator::registration::ContinuousMaterialization,
) -> Result<(HeatmapData, [Vec<String>; 2]), Error> {
    validate_options(chart)?;
    let alpha = chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;
    let x_col = chart
        .x_col()
        .ok_or_else(|| Error::Data("heatmap: x category column not set".into()))?;
    let y_col = chart
        .y_col()
        .ok_or_else(|| Error::Data("heatmap: y category column not set".into()))?;
    let color_col = chart
        .color_col()
        .ok_or_else(|| Error::Data("heatmap: numeric color column not set".into()))?;

    let x_values = normalized_categories(data, x_col, "x")?;
    let y_values = normalized_categories(data, y_col, "y")?;
    let fills = crate::data::nullable_finite_f64(data, color_col, "heatmap")?;
    let confusion = chart.input_ref().confusion();
    let highlights = chart
        .highlight_cells_col()
        .map(|column| crate::data::strict_bool(data, column, "heatmap"))
        .transpose()?;
    if x_values.is_empty() || x_values.len() != y_values.len() || x_values.len() != fills.len() {
        return Err(Error::Data(
            "heatmap: x/y/color columns must have equal non-zero lengths".into(),
        ));
    }
    if highlights
        .as_ref()
        .is_some_and(|values| values.len() != x_values.len())
    {
        return Err(Error::Data(
            "heatmap: highlight column must align with x/y/color columns".into(),
        ));
    }

    let hidden = chart
        .display_mask_col()
        .map(|column| crate::data::strict_bool(data, column, "heatmap display_mask"))
        .transpose()?;
    let annotation = chart.annotation_values_spec();
    let heatmap_layout = chart.heatmap_layout_spec();
    let [x_levels, y_levels] = category_levels(chart, data, &x_values, &y_values)?;
    let cell_count = x_levels
        .len()
        .checked_mul(y_levels.len())
        .ok_or_else(|| Error::Data("heatmap: observed grid cell count overflowed".into()))?;
    if cell_count > MAX_CELLS {
        return Err(Error::Data(format!(
            "heatmap: observed grid has {cell_count} cells, exceeding the safety limit of {MAX_CELLS}"
        ).into()));
    }

    let explicit_triangular_order = heatmap_layout != HeatmapLayout::Cartesian
        && (!matches!(chart.x_category_order_spec(), CategoryOrder::Observed)
            || !matches!(chart.y_category_order_spec(), CategoryOrder::Observed));
    let mut x_indices = crate::data::source::collect_source(
        x_levels
            .iter()
            .enumerate()
            .map(|(index, level)| Ok((level.as_str(), index))),
    )?;
    let mut y_indices = crate::data::source::collect_source(
        y_levels
            .iter()
            .enumerate()
            .map(|(index, level)| Ok((level.as_str(), index))),
    )?;
    crate::data::source::sort_source_by(&mut x_indices, |left, right| left.0.cmp(right.0))?;
    crate::data::source::sort_source_by(&mut y_indices, |left, right| left.0.cmp(right.0))?;
    data.validate_row_source()?;

    let mut slots = crate::data::source::collect_source((0..cell_count).map(|_| Ok(None)))?;
    let mut cells = crate::data::source::collect_source((0..cell_count).map(|_| Ok(None)))?;
    let mut fill_alphas = crate::data::source::collect_source((0..cell_count).map(|_| Ok(None)))?;
    let mut highlighted = crate::data::source::collect_source((0..cell_count).map(|_| Ok(false)))?;
    let mut display_mask = crate::data::source::collect_source((0..cell_count).map(|_| Ok(false)))?;

    for (row, ((x, y), fill)) in x_values.iter().zip(&y_values).zip(&fills).enumerate() {
        let mut x_index = x_indices[x_indices
            .binary_search_by_key(&x.as_str(), |entry| entry.0)
            .expect("observed x level")]
        .1;
        let mut y_index = y_indices[y_indices
            .binary_search_by_key(&y.as_str(), |entry| entry.0)
            .expect("observed y level")]
        .1;
        if explicit_triangular_order && !active_cell(heatmap_layout, x_index, y_index) {
            std::mem::swap(&mut x_index, &mut y_index);
        }
        let index = y_index * x_levels.len() + x_index;
        if slots[index].replace(data.row_index(row)).is_some() {
            let source_row = data.source_row(row);
            return Err(Error::Data(format!(
                "heatmap: duplicate normalized (x, y) pair ({x:?}, {y:?}) at source row {source_row}"
            ).into()));
        }
        if !active_cell(heatmap_layout, x_index, y_index) {
            let source_row = data.source_row(row);
            return Err(Error::Data(format!(
                "heatmap: normalized (x, y) pair ({x:?}, {y:?}) at source row {source_row} is outside the active {heatmap_layout:?} layout"
            ).into()));
        }
        if let Some(crate::AnnotationValues::Numeric(source)) = annotation {
            if source
                .get(data.row_index(row))
                .flatten()
                .is_some_and(|v| !v.is_finite())
            {
                return Err(Error::Data(
                    format!(
                        "heatmap: annotation_values must be finite or null at source row {}",
                        data.source_row(row)
                    )
                    .into(),
                ));
            }
        }
        display_mask[index] = hidden.as_ref().is_some_and(|mask| mask[row]);
        cells[index] = *fill;
        if fill.is_some() {
            fill_alphas[index] = Some(ObservationAlpha::resolve(data, &alpha, row)?);
        }
        highlighted[y_index * x_levels.len() + x_index] =
            highlights.as_ref().is_some_and(|values| values[row])
                || confusion.is_some_and(|c| {
                    c.diagonal && {
                        let k = c.result.labels().len();
                        let slot = data.row_index(row);
                        slot / k == slot % k
                    }
                });
    }
    let mut null_row_annotations = resolve_null_row_annotations(
        chart,
        heatmap_layout,
        &y_levels,
        &cells,
        &highlighted,
        x_levels.len(),
    )?;

    let mut finite = Vec::new();
    crate::data::source::reserve_source(&mut finite, fills.len())?;

    for (mask, label) in display_mask
        .chunks_exact(x_levels.len())
        .zip(&mut null_row_annotations)
    {
        if mask.iter().all(|hidden| *hidden) {
            *label = None;
        }
    }
    for (row, value) in fills.iter().enumerate() {
        if let Some(value) = *value {
            selection
                .get_normalization()
                .validate_input(value)
                .map_err(|error| {
                    error.with_prefix(&format!(
                        "heatmap: fill at source row {}",
                        data.source_row(row)
                    ))
                })?;
            if !hidden.as_ref().is_some_and(|mask| mask[row]) {
                finite.push(value);
            }
        }
    }
    let shared_domain = data
        .scales()
        .numeric_domain(
            crate::elements::LayerSlot::Primary,
            crate::scales::ScaleChannel::FillColor,
            None,
        )
        .or_else(|| chart.shared_channel_domain(crate::scales::ScaleChannel::FillColor));
    let shared_domain = shared_domain.or_else(|| {
        (finite.is_empty()
            && selection.get_domain().is_none()
            && confusion.is_some_and(|c| c.result.proportions().is_some()))
        .then_some((0., 1.))
    });
    if finite.is_empty() && selection.get_domain().is_none() && shared_domain.is_none() {
        return Err(Error::Data(
            "heatmap: color column must contain at least one finite value unless explicit color limits are set; provide an exact domain if all finite cells are masked"
                .into(),
        ));
    }

    let domain = if let Some((lo, hi)) = shared_domain {
        ResolvedColorDomain {
            minimum: lo,
            maximum: hi,
            center: selection.get_center(),
        }
    } else {
        color_domain(&finite, &selection)?
    };
    let color = PreparedHeatmapColor::resolve(domain, selection)?;
    let resolved_fills = crate::data::source::collect_source(cells.iter().zip(&display_mask).map(
        |(value, &masked)| {
            if masked {
                Ok(None)
            } else {
                value.map(|v| color.scale.color_rgba(Some(v))).transpose()
            }
        },
    ))?;

    let has_missing = cells.iter().enumerate().any(|(index, value)| {
        let x_index = index % x_levels.len();
        let y_index = index / x_levels.len();
        active_cell(heatmap_layout, x_index, y_index) && !display_mask[index] && value.is_none()
    });

    // The scientific fill decides eligibility. Gather annotation operands
    // by original record slot, after resolving display order and triangles.
    let visible = |index: usize| {
        chart.heatmap_annotations_spec() && cells[index].is_some() && !display_mask[index]
    };
    let (value_presentation, value_labels) = if let Some(input) = confusion {
        numeric.check_data(data)?;
        confusion_labels(chart, input, numeric, &slots, &cells, visible)?
    } else {
        let number = |index: usize| -> Option<f64> {
            if !visible(index) {
                return None;
            }
            match annotation {
                None => cells[index],
                Some(crate::AnnotationValues::Numeric(values)) => {
                    values.get(slots[index]?).flatten()
                }
                _ => None,
            }
        };
        let numbers = (0..cell_count).filter_map(|i| number(i).map(|v| (i, v)));
        let count = numbers.clone().count();
        let value_presentation = if count > 0 {
            numeric.check_data(data)?;
            let values = crate::numeric::source::collect_values(
                count,
                numbers.map(|(index, value)| {
                    Ok(crate::numeric::context::ContextValue {
                        operand: crate::numeric::operand::Operand::number(value, false),
                        identity: original_identity(
                            chart,
                            slots[index].expect("active annotation"),
                        )?,
                    })
                }),
            )?;
            let info = numeric.context(
                crate::formatting::NumericRole::HeatmapValues,
                crate::formatting::NumericPurpose::ActualSet,
                values,
                None,
            )?;
            Some(crate::numeric::set::NumericPresentation::annotations(
                chart.cell_value_format_spec(),
                numeric,
                info,
            )?)
        } else {
            None
        };
        let mut selected = value_presentation
            .as_ref()
            .map(|presentation| presentation.set.labels.iter());
        let value_labels = crate::data::source::collect_source((0..cell_count).map(|index| {
            if !visible(index) {
                return Ok(None);
            }
            if let Some(crate::AnnotationValues::Text(text)) = annotation {
                return slots[index]
                    .and_then(|row| text.get(row).flatten())
                    .map(|value| crate::data::source::copy_source_string(value.as_str()))
                    .transpose();
            }
            if number(index).is_some() {
                let label = selected.as_mut().and_then(Iterator::next).ok_or_else(|| {
                    Error::Render("prepared Heatmap numeric source missing".into())
                })?;
                crate::data::source::copy_source_string(label).map(Some)
            } else {
                Ok(None)
            }
        }))?;
        (value_presentation, value_labels)
    };
    let value_owners = crate::data::source::collect_source(value_labels.iter().enumerate().map(
        |(index, label)| {
            use std::fmt::Write;
            if label.is_none() {
                return Ok(None);
            }
            let mut owner = String::new();
            crate::data::source::reserve_source_string(&mut owner, 44)?;
            write!(owner, "heatmap value annotation {index}")
                .expect("reserved annotation identity");
            Ok(Some(owner))
        },
    ))?;
    let color_format = data
        .scales()
        .color_format(
            crate::elements::LayerSlot::Primary,
            crate::scales::ScaleChannel::FillColor,
            None,
        )
        .cloned()
        .or_else(|| chart.color_label_format_spec().cloned());
    numeric.check_data(data)?;
    let content = chart.legend_content_spec();
    let local_colorbar =
        materialization == crate::orchestrator::registration::ContinuousMaterialization::Local;
    let suppress_colorbar = local_colorbar && content.is_replace() && !content.has_native_refs();
    let defer_colorbar = local_colorbar
        && (content.has_edits() || (content.is_replace() && content.has_native_refs()));
    let origin = if color.selection.get_domain().is_some() {
        crate::formatting::NumericRangeOrigin::Explicit
    } else {
        crate::formatting::NumericRangeOrigin::Automatic
    };
    let pending_colorbar = defer_colorbar
        .then(|| {
            crate::decorations::legend::descriptor::PendingContinuous::local(numeric, origin)
                .map(std::sync::Arc::new)
        })
        .transpose()?;
    let colorbar_values = if local_colorbar {
        if suppress_colorbar {
            None
        } else if defer_colorbar {
            pending_colorbar.as_ref().map(|_| std::sync::Arc::default())
        } else {
            Some(
                crate::decorations::legend::descriptor::domain_presentation_for_selection(
                    (domain.minimum, domain.maximum),
                    domain.center,
                    Some(&color.selection),
                    color_format
                        .as_deref()
                        .map(|format| (format, numeric, origin)),
                )?,
            )
        }
    } else {
        None
    };
    let colorbar = if local_colorbar && !suppress_colorbar {
        color.scale.guide_paint(finite.iter().copied())?
    } else {
        crate::theme::ColorbarPaint::Gradient(std::sync::Arc::default())
    };
    let prepared = HeatmapData {
        kind: chart.kind(),
        slots,
        x_len: x_levels.len(),
        y_len: y_levels.len(),
        color_label: chart.prepare_color_label(None)?,
        layout: heatmap_layout,
        value_labels: crate::data::source::source_arc(value_labels)?,
        value_owners,
        value_presentation,
        colorbar_values,
        pending_colorbar,
        color_format,
        cells,
        fills: resolved_fills,
        fill_binding: chart.alpha_inputs().get(AlphaTarget::Fill).clone(),
        fill_alphas: crate::data::source::source_arc(fill_alphas)?,
        highlighted,
        display_mask: crate::data::source::source_arc(display_mask)?,
        null_row_annotations,
        has_missing,
        color,
        colorbar,
    };
    Ok((prepared, [x_levels, y_levels]))
}

fn validate_options(chart: &crate::builder::PlotDescription) -> Result<(), Error> {
    if [chart.x_axis_spec(), chart.y_axis_spec()]
        .iter()
        .any(|spec| {
            spec.window.is_some()
                || spec.exact_ticks.is_some()
                || spec.format.is_some()
                || !spec.generation.is_automatic()
        })
    {
        return Err(Error::Data(
            "heatmap: categorical axis limits are not supported".into(),
        ));
    }
    if let Some(hue_col) = chart.hue_col() {
        return Err(Error::Data(
            format!("heatmap: hue column {hue_col:?} is not supported; use color for numeric fill")
                .into(),
        ));
    }
    if !matches!(chart.category_order_spec(), CategoryOrder::Observed) {
        return Err(Error::Data(
            "heatmap: primary category order is ambiguous; use x_category_order(...) and y_category_order(...)"
                .into(),
        ));
    }
    for (axis, order) in [
        ("x", chart.x_category_order_spec()),
        ("y", chart.y_category_order_spec()),
    ] {
        if let CategoryOrder::Value(sort) = order {
            return Err(Error::Data(format!(
                "heatmap: {axis} categories cannot use ValueSort::{sort:?}; each category maps to multiple cells, so supply an explicit order"
            ).into()));
        }
    }
    Ok(())
}

fn resolve_null_row_annotations(
    chart: &crate::builder::PlotDescription,
    layout: HeatmapLayout,
    y_levels: &[String],
    cells: &[Option<f64>],
    highlighted: &[bool],
    x_count: usize,
) -> Result<Vec<Option<crate::Text>>, Error> {
    let annotations = chart.heatmap_null_row_annotations_spec();
    let mut resolved = crate::data::source::collect_source(y_levels.iter().map(|_| Ok(None)))?;
    if annotations.is_empty() {
        return Ok(resolved);
    }
    if layout != HeatmapLayout::Cartesian {
        return Err(Error::Data(
            "heatmap: fully-null row annotations require HeatmapLayout::Cartesian".into(),
        ));
    }

    let mut seen = Vec::new();
    crate::data::source::reserve_source(&mut seen, annotations.len())?;
    for annotation in annotations {
        let row_label = crate::data::source::normalize_source_string(annotation.row_label())?;

        if seen.contains(&row_label) {
            return Err(Error::Data(format!(
                "heatmap: duplicate fully-null row annotation for normalized y category {row_label:?}"
            ).into()));
        }

        let y_index = y_levels
            .iter()
            .position(|level| level == &row_label)
            .ok_or_else(|| {
                Error::Data(format!(
                    "heatmap: fully-null row annotation targets unknown normalized y category {row_label:?}"
                ).into())
            })?;
        let row = &cells[y_index * x_count..(y_index + 1) * x_count];

        if row.iter().any(Option::is_some) {
            return Err(Error::Data(format!(
                "heatmap: row {row_label:?} must be fully null before it can receive a merged row annotation"
            ).into()));
        }

        if highlighted[y_index * x_count..(y_index + 1) * x_count]
            .iter()
            .any(|value| *value)
        {
            return Err(Error::Data(format!(
                "heatmap: fully-null row {row_label:?} cannot combine a merged annotation with true cell highlights"
            ).into()));
        }
        resolved[y_index] = Some(annotation.content().try_copy()?);
        seen.push(row_label);
    }
    Ok(resolved)
}

fn normalized_categories(
    data: crate::data::PlotData<'_, '_>,
    column: &str,
    axis: &str,
) -> Result<Vec<String>, Error> {
    crate::data::source::collect_source(
        crate::data::strict_strings(data, column, "heatmap")?
            .into_iter()
            .enumerate()
            .map(|(row, value)| {
                let normalized = crate::data::source::normalize_source_string(&value)?;
                if normalized.is_empty() {
                    let source_row = data.source_row(row);
                    Err(Error::Data(
                        format!(
                            "heatmap: {axis} category label is empty at source row {source_row}"
                        )
                        .into(),
                    ))
                } else {
                    Ok(normalized)
                }
            }),
    )
}

fn resolve_axis_order(
    observed: &[String],
    order: &CategoryOrder,
    axis: &str,
    is_subset: bool,
) -> Result<Vec<String>, Error> {
    match order {
        CategoryOrder::Observed => crate::data::source::collect_source(observed.iter().map(|level| crate::data::source::copy_source_string(level))),
        CategoryOrder::Explicit(requested) => {
            let requested = crate::data::source::collect_source(requested.iter().map(|level| crate::data::source::normalize_source_string(level)))?;

            if requested.iter().any(String::is_empty) {
                return Err(Error::Data(format!(
                    "heatmap: explicit {axis} category order contains an empty normalized level"
                ).into()));
            }
            crate::data::explicit_category_order(
                observed,
                &requested,
                &format!("heatmap {axis} category order"),
                is_subset,
            )
        }
        CategoryOrder::Value(sort) => Err(Error::Data(format!(
            "heatmap: {axis} categories cannot use ValueSort::{sort:?}; each category maps to multiple cells, so supply an explicit order"
        ).into())),
    }
}

fn resolve_triangular_order(
    chart: &crate::builder::PlotDescription,
    observed: &[String],
    is_subset: bool,
) -> Result<Vec<String>, Error> {
    match (chart.x_category_order_spec(), chart.y_category_order_spec()) {
        (CategoryOrder::Observed, CategoryOrder::Observed) => crate::data::source::collect_source(
            observed
                .iter()
                .map(|level| crate::data::source::copy_source_string(level)),
        ),
        (CategoryOrder::Observed, y) => resolve_axis_order(observed, y, "y", is_subset),
        (x, CategoryOrder::Observed) => resolve_axis_order(observed, x, "x", is_subset),
        (x, y) => {
            let x = resolve_axis_order(observed, x, "x", is_subset)?;
            let y = resolve_axis_order(observed, y, "y", is_subset)?;

            if x != y {
                return Err(Error::Data(
                    "heatmap: triangular x and y category orders must resolve to the same family order"
                        .into(),
                ));
            }
            Ok(x)
        }
    }
}

fn triangular_family_order(
    x_values: &[String],
    y_values: &[String],
    layout: HeatmapLayout,
) -> Result<Vec<String>, Error> {
    let mut levels = Vec::new();
    for (x, y) in x_values.iter().zip(y_values) {
        let pair = match layout {
            HeatmapLayout::UpperTriangle { .. } => [y, x],
            HeatmapLayout::LowerTriangle { .. } | HeatmapLayout::Cartesian => [x, y],
        };
        for value in pair {
            if !levels.contains(value) {
                crate::data::source::reserve_source(&mut levels, 1)?;
                levels.push(crate::data::source::copy_source_string(value)?);
            }
        }
    }
    Ok(levels)
}

const fn active_cell(layout: HeatmapLayout, x_index: usize, y_index: usize) -> bool {
    match layout {
        HeatmapLayout::Cartesian => true,
        HeatmapLayout::LowerTriangle { diagonal } => {
            y_index > x_index || (diagonal && y_index == x_index)
        }
        HeatmapLayout::UpperTriangle { diagonal } => {
            x_index > y_index || (diagonal && x_index == y_index)
        }
    }
}

fn color_domain(
    values: &[f64],
    selection: &ContinuousColorScale,
) -> Result<ResolvedColorDomain, Error> {
    let domain = selection.prepared_domain(values, "heatmap")?;
    Ok(ResolvedColorDomain {
        minimum: domain.minimum(),
        maximum: domain.maximum(),
        center: selection.get_center(),
    })
}

#[derive(Debug)]
pub(crate) struct HeatmapPayload {
    clip: PixelRect,
    cross_style: LineStyle,
    cells: Vec<CellPayload>,
    colorbar: Option<crate::decorations::legend::LegendDrawPlan>,
}

#[derive(Debug)]
struct CellPayload {
    corners: [Point2D; 4],
    fill: FillStyle,
    text: Option<PlacedText>,
    text_owner: Option<CellTextOwner>,
    observation: Option<(usize, Option<usize>)>,
    members: Option<std::sync::Arc<crate::data::SourceMembers>>,
    member_rows: Option<std::sync::Arc<crate::data::SourceRows>>,
    cross: Option<[[Point2D; 2]; 2]>,
    member_key: crate::elements::MemberKey,
}

#[derive(Debug, Clone, Copy)]
enum CellTextOwner {
    Merged(usize),
    Value(usize),
}

impl CellTextOwner {
    fn merged(self) -> bool {
        matches!(self, Self::Merged(_))
    }

    fn index(self) -> usize {
        match self {
            Self::Merged(index) | Self::Value(index) => index,
        }
    }
}

impl CellPayload {
    fn draw(&self, backend: &mut dyn Backend, cross_style: &LineStyle) -> Result<(), Error> {
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::ElementRole;
        let is_merged_row = self.text_owner.is_some_and(CellTextOwner::merged);
        let poly_role = if is_merged_row {
            ElementRole::MissingRow
        } else {
            ElementRole::Cell
        };
        let tag = |role| {
            let tag = PrimaryMarkTag::role(role).with_member(self.member_key.clone());
            if let Some(members) = &self.members {
                let mut tag = tag.with_source_members(std::sync::Arc::clone(members));
                tag.member_rows.clone_from(&self.member_rows);
                return tag;
            }
            match self.observation {
                Some((slot, id)) => tag.with_row(slot, id),
                None => tag,
            }
        };
        with_mark_tag(backend, &tag(poly_role), |b| {
            b.draw_polygon(&self.corners, &self.fill)
        })?;
        if let Some(text) = &self.text {
            let text_role = if is_merged_row {
                ElementRole::MissingRow
            } else {
                ElementRole::DataLabel
            };
            tag(text_role).draw_label(backend, text)?;
        }
        if let Some(cross) = &self.cross {
            with_mark_tag(backend, &tag(ElementRole::MissingMark), |b| {
                for line in cross {
                    b.draw_line(line, cross_style)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn geometry(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
        clip: Option<PixelRect>,
        cross_style: &LineStyle,
    ) -> Result<(), Error> {
        geometry.polygon(&self.corners, &self.fill, clip)?;
        if let Some(text) = &self.text {
            geometry.text(text.placement, &text.plan, clip)?;
        }
        if let Some(cross) = &self.cross {
            for line in cross {
                geometry.line(line, cross_style, clip)?;
            }
        }
        Ok(())
    }
}

impl HeatmapPayload {
    pub(crate) fn legend_draw(&self) -> Option<&crate::decorations::legend::LegendDrawPlan> {
        self.colorbar.as_ref()
    }
    fn validate_annotation_ink(
        &mut self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &crate::layout::fit::FitScope,
    ) -> Result<(), crate::layout::fit::PlanError> {
        for (index, cell) in self.cells.iter_mut().enumerate() {
            let Some(text) = &mut cell.text else { continue };
            let containing = PixelRect::new(
                cell.corners[0].x,
                cell.corners[2].x,
                cell.corners[0].y,
                cell.corners[2].y,
            );
            let geometry = theme.annotations.get_cells();
            let padding = if cell.text_owner.expect("text owner").merged() {
                geometry.null_row_lengths(text.plan.style.font_size)?
            } else {
                geometry.value_lengths(text.plan.style.font_size)?
            };
            text.plan = crate::layout::text::placement::contain(
                text.plan.clone(),
                text.placement,
                padding.inset(containing)?,
                &scope.child(crate::layout::AddressRole::HeatmapCell, index)?,
            )?;
        }
        for merged in [false, true] {
            let members = crate::data::source::collect_source(
                self.cells
                    .iter()
                    .enumerate()
                    .filter(|(_, cell)| {
                        cell.text_owner
                            .is_some_and(|owner| owner.merged() == merged)
                            && cell.text.is_some()
                    })
                    .map(|(index, _)| Ok(index)),
            )?;
            let indices = crate::data::source::collect_source(members.iter().map(|&index| {
                Ok(self.cells[index]
                    .text_owner
                    .expect("selected text owner")
                    .index())
            }))?;
            let mut text = crate::data::source::collect_source(members.iter().map(|&index| {
                Ok(self.cells[index]
                    .text
                    .as_ref()
                    .expect("selected text")
                    .clone())
            }))?;
            crate::layout::text::visibility::apply(&mut text, &indices, self.clip, merged, scope)?;
            for (&index, text) in members.iter().zip(text) {
                self.cells[index].text = Some(text);
            }
        }
        Ok(())
    }

    pub(crate) fn draw(
        &self,
        owner: &crate::layout::PanelPath,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        use crate::{elements::LayerSlot, layout::PaintRole, render::backend::with_paint};
        with_paint(
            backend,
            owner,
            PaintRole::Primary,
            Some(LayerSlot::Primary),
            |backend| {
                with_clip(backend, self.clip, |backend| {
                    for cell in &self.cells {
                        cell.draw(backend, &self.cross_style)?;
                    }
                    Ok(())
                })
            },
        )?;
        if let Some(bar) = &self.colorbar {
            crate::elements::primary_emit::with_mark_tag(
                backend,
                &crate::elements::primary_emit::PrimaryMarkTag::chrome(),
                |backend| {
                    with_paint(backend, owner, PaintRole::Legend, None, |backend| {
                        bar.draw(backend)
                    })
                },
            )?;
        }
        Ok(())
    }

    fn geometry(&self) -> Result<crate::render::geometry::GeometrySnapshot, Error> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        let clip = crate::render::backend::validate_clip_region(self.clip)?.panel();
        for cell in &self.cells {
            cell.geometry(&mut geometry, Some(clip), &self.cross_style)?;
        }
        if let Some(bar) = &self.colorbar {
            bar.geometry(&mut geometry)?;
        }
        Ok(geometry)
    }
}

fn cell_text(
    plan: &crate::layout::ResolvedTextPlan,
    content: PixelRect,
) -> Result<PlacedText, Error> {
    // Position the entire block with canonical quanta before applying its text anchor.
    let position = |value| crate::layout::kernel::nearest_spatial_quanta(value).map(track_pixels);
    let left = position(content.x0 + (content.width() - plan.width()) / 2.0)?;
    let bottom = position(content.y0 + (content.height() - plan.height()) / 2.0)?;
    let half = |value| {
        crate::render::backend::nearest_even_text_half(value)
            .map(track_pixels)
            .ok_or_else(|| Error::Render("heatmap text half extent overflow".into()))
    };
    let (anchor, x) = match plan.style.alignment {
        PhysicalTextAlignment::Start => (TextAnchor::Start, left),
        PhysicalTextAlignment::Center => (TextAnchor::Middle, left + half(plan.width_quanta)?),
        PhysicalTextAlignment::End => (TextAnchor::End, left + plan.width()),
    };
    let y = bottom + plan.height() - half(plan.height_quanta)?;
    Ok(PlacedText {
        plan: plan.clone(),
        placement: crate::layout::text::placement::resolve(
            crate::render::backend::PlannedTextPlacement::middle(Point2D::new(x, y), anchor, 0.0),
            plan,
            Some(content),
        )?,
    })
}

/// Measure native `Heatmap` cells and optional annotations directly on an already-assigned
/// host `Projection` (with category `slot_remap` supporting subsets/permutations/orientation)
/// for native scientific overlays (`B04`). Inline colorbar is suppressed.
pub(crate) fn measure_overlay_marks(
    chart: &PlotDescription,
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    projection: &crate::layout::Projection,
    request: &crate::text::TextRequestContext<'_, '_>,
    contrast: &crate::theme::contrast::TextContrast<'_>,
    fit_scope: &crate::layout::fit::FitScope,
) -> Result<std::sync::Arc<crate::layout::interior::SelectedMarkPlan>, crate::layout::fit::PlanError>
{
    let panel = projection.panel_box();
    let x_count = levels[0].len();
    let y_count = levels[1].len();
    let col_spans: Vec<(f64, f64)> = (0..x_count)
        .map(|xi| {
            #[expect(clippy::cast_precision_loss, reason = "bounded category index")]
            let slot = xi as f64;
            let left = projection.project(slot, 0.5).0;
            let center = projection.project(slot + 0.5, 0.5).0;
            let half = (center - left).abs();
            (center - half, center + half)
        })
        .collect();
    let row_spans: Vec<(f64, f64)> = (0..y_count)
        .map(|yi| {
            // Heatmap y_index 0 corresponds to the top reversed-Y slot `(y_count - 1)..y_count`.
            #[expect(clippy::cast_precision_loss, reason = "bounded category index")]
            let slot = (y_count - yi - 1) as f64;
            let edge = projection.project(0.5, slot).1;
            let center = projection.project(0.5, slot + 0.5).1;
            let half = (center - edge).abs();
            (center - half, center + half)
        })
        .collect();
    // Build synthetic cumulative edges carrying exact per-column widths for annotation sizing.
    let mut synthetic_cols = Vec::with_capacity(x_count + 1);
    synthetic_cols.push(panel.x0);
    let mut cursor = panel.x0;
    for &(lo, hi) in &col_spans {
        cursor += (hi - lo).max(1.0 / 1024.0);
        synthetic_cols.push(cursor);
    }
    let mut annotations =
        if chart.heatmap_annotations_spec() || !prepared.null_row_annotations.is_empty() {
            measure_annotations(
                chart,
                prepared,
                &synthetic_cols,
                request,
                contrast,
                fit_scope,
            )?
        } else {
            AnnotationPlans {
                values: vec![None; prepared.cells.len()],
                rows: vec![None; prepared.null_row_annotations.len()],
            }
        };
    for (index, plan) in annotations.values.iter_mut().enumerate() {
        if let Some(text) = plan {
            let row = index / x_count.max(1);
            let (bottom, top) = row_spans.get(row).copied().unwrap_or((panel.y0, panel.y1));
            *text = crate::layout::text::font_fit::assign_height(
                request,
                text,
                (top - bottom).max(1.0 / 1024.0),
                &fit_scope.child(crate::layout::AddressRole::HeatmapValueLabel, index)?,
            )?;
        }
    }
    for (row, plan) in annotations.rows.iter_mut().enumerate() {
        if let Some(text) = plan {
            let (bottom, top) = row_spans.get(row).copied().unwrap_or((panel.y0, panel.y1));
            *text = crate::layout::text::font_fit::assign_height(
                request,
                text,
                (top - bottom).max(1.0 / 1024.0),
                &fit_scope.child(crate::layout::AddressRole::HeatmapMergedRow, row)?,
            )?;
        }
    }
    crate::layout::text::font_fit::uniform_options(request, &mut annotations.values, fit_scope)?;
    crate::layout::text::font_fit::uniform_options(request, &mut annotations.rows, fit_scope)?;
    let mut payload = HeatmapPayload {
        clip: panel,
        cross_style: request
            .marks
            .get_cells()
            .get_missing_cross()
            .backend_style(),
        cells: select_cells_spans(
            chart,
            prepared,
            levels,
            &col_spans,
            &row_spans,
            request,
            &annotations,
        )?,
        colorbar: None,
    };
    payload.validate_annotation_ink(request, fit_scope)?;
    let geometry = payload.geometry()?;
    Ok(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Heatmap(payload),
            geometry,
        },
    )?)
}

// An explicit triangular order may transpose the displayed pair. The
// original row and column still own the measurement and both label lines.
fn original_keys(
    source: &PlotDescription,
    slot: usize,
) -> Result<(crate::data::RawKey, crate::data::RawKey), Error> {
    let crate::input::PlotInput::Heatmap { x, y, .. } = source.input_ref() else {
        return Err(Error::Render(
            "heatmap cell requires category columns".into(),
        ));
    };
    y.key_at(slot)
        .zip(x.key_at(slot))
        .ok_or_else(|| Error::Render("heatmap cell lost its original coordinate keys".into()))
}

fn original_identity(
    source: &PlotDescription,
    slot: usize,
) -> Result<crate::numeric::context::Identity, Error> {
    let (row, column) = original_keys(source, slot)?;
    Ok(crate::numeric::context::Identity::Heatmap(row, column))
}

fn select_cells(
    source: &PlotDescription,
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    columns: &[f64],
    rows: &[f64],
    theme: &crate::text::TextRequestContext<'_, '_>,
    annotations: &AnnotationPlans,
) -> Result<Vec<CellPayload>, Error> {
    let x_count = levels[0].len();
    let y_count = levels[1].len();
    let col_spans: Vec<(f64, f64)> = (0..x_count).map(|i| (columns[i], columns[i + 1])).collect();
    let row_spans: Vec<(f64, f64)> = (0..y_count).map(|i| (rows[i + 1], rows[i])).collect();
    select_cells_spans(
        source,
        prepared,
        levels,
        &col_spans,
        &row_spans,
        theme,
        annotations,
    )
}

fn select_cells_spans(
    source: &PlotDescription,
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    col_spans: &[(f64, f64)],
    row_spans: &[(f64, f64)],
    theme: &crate::text::TextRequestContext<'_, '_>,
    annotations: &AnnotationPlans,
) -> Result<Vec<CellPayload>, Error> {
    let missing_keys = |axis: usize| {
        let column = source.automatic_axis_category_values(source.kind(), axis == 0);
        crate::data::source::collect_source(
            levels[axis]
                .iter()
                .map(|level| Ok(source.resolve_level_key(column, level))),
        )
    };
    let fallback = prepared
        .slots
        .contains(&None)
        .then(|| -> crate::Result<_> { Ok([missing_keys(0)?, missing_keys(1)?]) })
        .transpose()?;
    let confusion = source.input_ref().confusion();
    let inputs = if confusion.is_some_and(|c| c.pairs.is_some()) {
        source.primary_layer_data(&source.primary_declaration()?)
    } else {
        Vec::new()
    };
    let pair_columns = inputs
        .iter()
        .filter(|value| {
            matches!(
                value.info().role(),
                Some(
                    crate::data::DataRole::TrueLabels
                        | crate::data::DataRole::PredictedLabels
                        | crate::data::DataRole::Weights
                )
            )
        })
        .collect::<Vec<_>>();
    let stride = prepared.x_len;
    let x_count = levels[0].len().min(prepared.x_len);
    let y_count = levels[1].len().min(prepared.y_len);
    let mut cross_width = None;
    let mut cells = Vec::new();
    crate::data::source::reserve_source(&mut cells, prepared.cells.len())?;
    for (y_index, &(bottom, top)) in row_spans.iter().enumerate().take(y_count) {
        if let Some(annotation) = annotations.rows.get(y_index).and_then(Option::as_ref) {
            // All visible backgrounds belong to the same missing row.
            // Place its text only in the widest physical run.
            let span = |run: std::ops::Range<usize>| {
                let first = col_spans[run.start];
                let last = col_spans[run.end - 1];
                (first.0.min(last.0), first.1.max(last.1))
            };
            let hidden = prepared.row_mask(y_index);
            let start = cells.len();
            for (left, right) in visible_runs(hidden).map(span) {
                cells.push(CellPayload {
                    corners: [
                        Point2D::new(left, bottom),
                        Point2D::new(right, bottom),
                        Point2D::new(right, top),
                        Point2D::new(left, top),
                    ],
                    fill: crate::theme::FixedFillTheme::new(
                        prepared.missing_cell_fill(theme),
                        theme.marks.get_cells().get_missing_row_outline().cloned(),
                    )?
                    .backend_style(),
                    cross: None,
                    text_owner: Some(CellTextOwner::Merged(y_index)),
                    observation: None,
                    members: None,
                    member_rows: None,
                    text: None,
                    member_key: crate::elements::MemberKey::level(source.resolve_level_key(
                        source.automatic_axis_category_values(source.kind(), false),
                        &levels[1][y_index],
                    ))?,
                });
            }
            if let Some((offset, left, right)) = widest_run(hidden, span) {
                let index = start + offset;
                let content = theme
                    .annotations
                    .get_cells()
                    .null_row_lengths(annotation.style.font_size)?
                    .inset(PixelRect::new(left, right, bottom, top))?;
                cells[index].text = Some(cell_text(annotation, content)?);
            }
            continue;
        }
        for (x_index, &(left, right)) in col_spans.iter().enumerate().take(x_count) {
            if !active_cell(prepared.layout, x_index, y_index) {
                continue;
            }
            let cell_idx = y_index * stride + x_index;
            if prepared.display_mask[cell_idx] {
                continue;
            }
            let value = prepared.cells[cell_idx];
            let highlighted = prepared.highlighted[cell_idx];
            let color = prepared
                .resolved_cell_fill(cell_idx, theme.marks.get_cells().get_fill_alpha())
                .unwrap_or_else(|| prepared.missing_cell_fill(theme));
            let (row, column) = if let Some(slot) = prepared.slots[cell_idx] {
                original_keys(source, slot)?
            } else {
                let [cols, rows] = fallback.as_ref().expect("sparse heatmap keys");
                (rows[y_index].clone(), cols[x_index].clone())
            };
            let member_key = crate::elements::MemberKey::cell(row, column)?;
            let prediction_slots = confusion.and_then(|input| {
                let k = input.result.labels().len();
                let slot = prepared.slots[cell_idx]?;
                input.result.members([slot / k, slot % k])
            });
            let mut cell = CellPayload {
                corners: [
                    Point2D::new(left, bottom),
                    Point2D::new(right, bottom),
                    Point2D::new(right, top),
                    Point2D::new(left, top),
                ],
                fill: {
                    let style = crate::theme::FixedFillTheme::new(
                        color,
                        if highlighted {
                            Some(
                                theme
                                    .annotations
                                    .get_cells()
                                    .get_highlight_outline()
                                    .clone(),
                            )
                        } else {
                            theme.marks.get_cells().get_cell_outline().cloned()
                        },
                    )?
                    .backend_style();
                    if highlighted {
                        style.inner_stroke()
                    } else {
                        style
                    }
                },
                text: None,
                text_owner: None,
                members: prediction_slots
                    .map(|slots| {
                        crate::data::source::source_arc(crate::data::SourceMembers::from_slots(
                            &pair_columns,
                            slots.iter().copied(),
                        )?)
                    })
                    .transpose()?,
                member_rows: prediction_slots
                    .filter(|slots| !slots.is_empty())
                    .zip(source.bound_row_ids())
                    .map(|(slots, rows)| crate::data::source::source_arc(rows.select(slots)?))
                    .transpose()?,
                observation: prepared.slots[cell_idx]
                    .filter(|_| confusion.is_none())
                    .map(|slot| {
                        (
                            slot,
                            source.source_row_map().and_then(|rows| rows.get(slot)),
                        )
                    }),
                cross: None,
                member_key,
            };
            if value.is_some() {
                if let Some(plan) = annotations.values.get(cell_idx).and_then(Option::as_ref) {
                    let content = theme
                        .annotations
                        .get_cells()
                        .value_lengths(plan.style.font_size)?
                        .inset(PixelRect::new(left, right, bottom, top))?;
                    cell.text_owner = Some(CellTextOwner::Value(cell_idx));
                    cell.text = Some(cell_text(plan, content)?);
                }
            } else {
                let stroke = if let Some(stroke) = cross_width {
                    stroke
                } else {
                    let stroke = crate::render::geometry::line_ink_width(
                        &theme.marks.get_cells().get_missing_cross().backend_style(),
                    )?;
                    cross_width = Some(stroke);
                    stroke
                };
                let metric = crate::theme::LocalMetric::scalar(
                    crate::layout::kernel::LayoutScalar::from_quanta(
                        crate::layout::kernel::nearest_spatial_quanta(
                            (right - left).min(top - bottom),
                        )?,
                    ),
                )?;
                let inset = theme
                    .marks
                    .get_cells()
                    .get_missing_cross_inset()
                    .product(metric)
                    .pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?
                    .clamp(1.0, 4.0)
                    .max(stroke / 2.0 + 1.0 / 1024.0);
                cell.cross = Some([
                    [
                        Point2D::new(left + inset, bottom + inset),
                        Point2D::new(right - inset, top - inset),
                    ],
                    [
                        Point2D::new(left + inset, top - inset),
                        Point2D::new(right - inset, bottom + inset),
                    ],
                ]);
            }
            cells.push(cell);
        }
    }
    Ok(cells)
}

struct AnnotationPlans {
    values: Vec<Option<crate::layout::ResolvedTextPlan>>,
    rows: Vec<Option<crate::layout::ResolvedTextPlan>>,
}

fn measure_annotations(
    chart: &PlotDescription,
    prepared: &HeatmapData,
    columns: &[f64],
    theme: &crate::text::TextRequestContext<'_, '_>,
    contrast: &crate::theme::contrast::TextContrast<'_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<AnnotationPlans, crate::layout::fit::PlanError> {
    use crate::layout::fit::{self, FitFailure, FitOutcome};
    use crate::layout::AddressRole;
    let mut miss = None;

    let mut plans = AnnotationPlans {
        values: Vec::new(),
        rows: Vec::new(),
    };
    crate::operation::check()?;
    plans
        .values
        .try_reserve_exact(prepared.cells.len())
        .map_err(|_| Error::Render("heatmap value plans allocation failed".into()))?;
    crate::operation::check()?;
    plans
        .rows
        .try_reserve_exact(prepared.null_row_annotations.len())
        .map_err(|_| Error::Render("heatmap row plans allocation failed".into()))?;
    plans.values.resize(prepared.cells.len(), None);
    plans.rows.resize(prepared.null_row_annotations.len(), None);
    if chart.heatmap_annotations_spec() {
        let eligible = crate::data::source::collect_source(
            prepared
                .value_labels
                .iter()
                .enumerate()
                .filter(|(_, label)| label.is_some())
                .map(|(index, _)| Ok(index)),
        )?;
        for &index in &eligible {
            let column = index % prepared.x_len;
            let cell_width = columns[column + 1] - columns[column];
            let source = prepared.value_labels[index]
                .as_deref()
                .expect("eligible value");
            let fill = prepared
                .resolved_cell_fill(index, theme.marks.get_cells().get_fill_alpha())
                .ok_or_else(|| {
                    Error::Render("heatmap value has no prepared resolved fill".into())
                })?;
            let assigned_appearance = theme.theme.clone();
            let mut assigned_theme = crate::text::TextRequestContext {
                theme: &assigned_appearance,
                ..*theme
            };
            let geometry = theme.annotations.get_cells();
            assigned_theme.trial.padding = Some(geometry.get_value_padding());
            let appearance = contrast.select(fill);
            let owner = prepared.value_owners[index]
                .as_deref()
                .ok_or_else(|| Error::Render("heatmap value owner missing".into()))?;
            let cell_scope = scope.child(AddressRole::HeatmapValueLabel, index)?;
            let measured = fit::measured(crate::layout::text::request::measure_occurrence(
                &assigned_theme,
                source,
                crate::text::TextAppearance::from(appearance)
                    .layout(theme.text_layouts.value.as_ref()),
                crate::layout::maximum_width_quanta(cell_width)
                    .map_err(|error| Error::Render(error.to_string().into()))?,
                PhysicalTextAlignment::Center,
                owner,
                &cell_scope,
                (index, &eligible),
            ));
            match measured {
                Ok(plan) => plans.values[index] = Some(plan),
                Err(crate::layout::fit::PlanError::Fit(failure)) => {
                    FitFailure::retain_least(&mut miss, failure);
                }
                Err(error) => return Err(error),
            }
        }
    }
    let eligible = crate::data::source::collect_source(
        prepared
            .null_row_annotations
            .iter()
            .enumerate()
            .filter(|(_, label)| label.is_some())
            .map(|(index, _)| Ok(index)),
    )?;
    let default =
        crate::text::TextAppearance::from(contrast.select(prepared.missing_cell_fill(theme.theme)))
            .layout(theme.text_layouts.null_row.as_ref());
    for (y_index, annotation) in prepared.null_row_annotations.iter().enumerate() {
        let Some(annotation) = annotation else {
            continue;
        };
        let appearance = annotation.appearance(default);
        let assigned_appearance = theme.theme.clone();
        let mut assigned_theme = crate::text::TextRequestContext {
            theme: &assigned_appearance,
            ..*theme
        };
        let geometry = theme.annotations.get_cells();
        assigned_theme.trial.padding = Some(geometry.get_null_row_padding());
        let row_scope = scope.child(AddressRole::HeatmapMergedRow, y_index)?;
        let block = match fit::outcome(fit::measured(
            crate::layout::text::request::measure_authored_occurrence(
                &assigned_theme,
                annotation,
                appearance,
                crate::layout::maximum_width_quanta(prepared.row_text_width(y_index, columns))
                    .map_err(|error| Error::Render(error.to_string().into()))?,
                annotation
                    .resolved_alignment(crate::text::TextAlignment::Center)
                    .into(),
                "heatmap fully-null row annotation",
                &row_scope,
                (y_index, &eligible),
            ),
        ))? {
            FitOutcome::Measured(plan) => TextBlock::from_resolved(plan),
            FitOutcome::Miss(failure) => {
                FitFailure::retain_least(&mut miss, failure);
                continue;
            }
        };
        plans.rows[y_index] = Some(block.plan().clone());
    }
    crate::layout::text::font_fit::uniform_options(theme, &mut plans.values, scope)?;
    crate::layout::text::font_fit::uniform_options(theme, &mut plans.rows, scope)?;
    match miss {
        Some(failure) => Err(failure.into()),
        None => Ok(plans),
    }
}

fn check_annotation_tracks(
    prepared: &HeatmapData,
    levels: [&[String]; 2],
    annotations: &AnnotationPlans,
    columns: &[f64],
    rows: &[f64],
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<(), crate::layout::fit::PlanError> {
    use crate::layout::fit::{FitFailure, FitKind};
    use crate::layout::AddressRole;

    let mut miss = None;
    let count = levels[0].len();
    for (index, plan) in annotations.values.iter().enumerate() {
        let Some(plan) = plan else { continue };
        let col = index % count;
        let row = index / count;
        let width = columns[col + 1] - columns[col];
        let height = rows[row] - rows[row + 1];
        let padding = theme
            .annotations
            .get_cells()
            .value_lengths(plan.style.font_size)?;
        let strict = plan
            .request
            .as_ref()
            .and_then(|request| request.instructions().overflow.as_ref())
            .is_none_or(|overflow| overflow.failure == crate::text::TextFailure::Error);
        if strict
            && !plan.lines.is_empty()
            && (width < padding.width_with_content(plan.occupied_size().0)?
                || height < padding.height_with_content(plan.occupied_size().1)?)
        {
            let precision = prepared
                .value_presentation
                .as_ref()
                .map_or_else(String::new, |values| {
                    format!(" at precision {}", values.set.precision)
                });
            FitFailure::retain_least(&mut miss, scope.child(AddressRole::HeatmapValueLabel, index)?.failure(FitKind::Text, format!(
                "heatmap: cell {col},{row} is too small for required value annotation{precision}; increase chart size or hide annotations"
            )));
        }
    }
    for (row, plan) in annotations.rows.iter().enumerate() {
        let Some(plan) = plan else { continue };
        let padding = theme
            .annotations
            .get_cells()
            .null_row_lengths(plan.style.font_size)?;
        let strict = plan
            .request
            .as_ref()
            .and_then(|request| request.instructions().overflow.as_ref())
            .is_none_or(|overflow| overflow.failure == crate::text::TextFailure::Error);
        if strict
            && !plan.lines.is_empty()
            && (rows[row] - rows[row + 1] < padding.height_with_content(plan.occupied_size().1)?
                || prepared.row_text_width(row, columns)
                    < padding.width_with_content(plan.occupied_size().0)?)
        {
            FitFailure::retain_least(&mut miss, scope.child(AddressRole::HeatmapMergedRow, row)?.failure(FitKind::Text,
                "heatmap: required merged row text exceeds its assigned row; increase chart width or height"));
        }
    }
    miss.map_or(Ok(()), |failure| Err(failure.into()))
}

pub(crate) mod guide;

type CellLabels = (
    Option<std::sync::Arc<crate::numeric::set::NumericPresentation>>,
    Vec<Option<String>>,
);

// Use the retained original slot, never the potentially reordered paint index.
// Each quantity forms its own complete annotation set and selects its own precision.
fn confusion_labels(
    chart: &PlotDescription,
    input: &crate::ConfusionInput,
    numeric: crate::numeric::source::NumericBinding<'_>,
    slots: &[Option<usize>],
    fills: &[Option<f64>],
    visible: impl Fn(usize) -> bool,
) -> crate::Result<CellLabels> {
    use crate::{
        data::source::{collect_source, copy_source_string},
        numeric::{context::ContextValue, operand::Operand, set::NumericPresentation},
        ConfusionAnnotation as A,
    };
    let r = &input.result;
    let k = r.labels().len();
    let mut labels = collect_source((0..slots.len()).map(|_| Ok(None::<String>)))?;
    let indices = collect_source((0..slots.len()).filter(|&i| visible(i)).map(Ok))?;
    if indices.is_empty() {
        return Ok((None, labels));
    }
    let mut retained = None;
    let mode = input.label();
    for fraction in [false, true] {
        if !matches!(
            (fraction, mode),
            (false, A::Count | A::Mass | A::Both) | (true, A::Proportion | A::Both)
        ) {
            continue;
        }
        let values = collect_source(indices.iter().map(|&i| {
            let slot = slots[i].expect("visible cell");
            let at = [slot / k, slot % k];
            let operand = if fraction {
                Operand::number(fills[i].expect("defined probability"), false)
            } else if let Some(counts) = r.counts() {
                Operand::from(counts.get(at).flatten().expect("present count").clone())
            } else {
                let mass = if r.proportions().is_some() {
                    *r.mass()
                        .and_then(|m| m.get(at))
                        .flatten()
                        .expect("present mass")
                } else {
                    fills[i].expect("converted mass")
                };
                Operand::number(mass, false)
            };
            Ok(ContextValue {
                operand,
                identity: original_identity(chart, slot)?,
            })
        }))?;
        let info = numeric.context(
            crate::formatting::NumericRole::HeatmapValues,
            crate::formatting::NumericPurpose::ActualSet,
            values,
            None,
        )?;
        let format = if fraction {
            chart.payload.proportion_format.as_ref().or_else(|| {
                (mode != A::Both)
                    .then(|| chart.cell_value_format_spec())
                    .flatten()
            })
        } else {
            chart.cell_value_format_spec()
        };
        let presentation = NumericPresentation::annotations(format, numeric, info)?;
        if mode == A::Both && presentation.set.explanation.is_some() {
            return Err(Error::Data(
                "confusion_matrix: both requires self-contained formats for each line".into(),
            ));
        }
        for (&i, value) in indices.iter().zip(&presentation.set.labels) {
            crate::operation::check()?;
            if let Some(first) = &mut labels[i] {
                first.push('\n');
                first.push_str(value);
            } else {
                labels[i] = Some(copy_source_string(value)?);
            }
        }
        retained = Some(presentation);
    }
    Ok((retained, labels))
}
