use super::{Axis, AxisSide, DisplayTick, Layout, NumericTickPlan, Projection, TickSource};
use crate::layout::PixelRect;
use crate::Error;

impl Layout {
    /// Retain the actual assigned containing box of a self-decorating Grid.
    pub(crate) fn envelope(panel: PixelRect) -> Self {
        Self {
            x_axis: Axis {
                label: None,
                ticks: Vec::new(),
                minor_ticks: Vec::new(),
                minor_numeric: None,
                tick_labels_visible: true,
                category_labels: crate::coordinates::CategoryLabelSelection::all(),
                explicit_ticks: false,
                assigned_tick_width: None,
                assigned_cells: None,
                source: TickSource::SUPPLIED,
                numeric: None,
                temporal_context: None,
            },
            y_axis: Axis {
                label: None,
                ticks: Vec::new(),
                minor_ticks: Vec::new(),
                minor_numeric: None,
                tick_labels_visible: true,
                category_labels: crate::coordinates::CategoryLabelSelection::all(),
                explicit_ticks: false,
                assigned_tick_width: None,
                assigned_cells: None,
                source: TickSource::SUPPLIED,
                numeric: None,
                temporal_context: None,
            },
            projection: Projection::new((0.0, 1.0), (0.0, 1.0), panel.as_tuple()),
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "raw and prepared exact positions share the original tick selection program"
)]
pub(crate) fn layout_axis_ticks<'a>(
    exact: Option<crate::orchestrator::registration::ExactTicksRef<'_>>,
    generation: &crate::coordinates::TickGeneration,
    supplied: Vec<DisplayTick>,
    projection: &Projection,
    side: AxisSide,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
    corner_frame: Option<&crate::theme::FrameTheme>,
    numeric: impl FnOnce() -> Result<Option<crate::numeric::source::AxisRequest<'a>>, Error>,
) -> Result<NumericTickPlan, crate::layout::fit::PlanError> {
    let (range, axis) = match side {
        AxisSide::Bottom => (projection.x_range(), "x-axis"),
        AxisSide::Left => (projection.y_range(), "y-axis"),
    };
    if let Some(ticks) = exact {
        Axis::validate_exact_ticks(&ticks, range, axis)?;

        let mut retained = Vec::new();
        crate::render::backend::reserve_text_records(&mut retained, ticks.raw.len())?;
        for index in 0..ticks.raw.len() {
            let (position, source) = ticks.tick(index)?;
            let label = source.try_copy()?;
            retained.push(DisplayTick::new(position, label));
        }
        return Ok(NumericTickPlan {
            ticks: retained,
            source: TickSource::EXACT,
            numeric: None,
            unlabelled: None,
            temporal_context: None,
        });
    }
    if supplied.is_empty() {
        NumericTickPlan::measure_selected_source(
            range,
            generation.clone(),
            super::TickCoordinates::Data,
            projection,
            side,
            theme,
            numeric()?.as_ref(),
            scope,
            corner_frame,
        )
    } else {
        Ok(NumericTickPlan {
            ticks: supplied,
            source: TickSource::SUPPLIED,
            numeric: None,
            unlabelled: None,
            temporal_context: None,
        })
    }
}

pub(crate) struct MinorRecords {
    pub(crate) ticks: Vec<super::AxisTick>,
    pub(crate) numeric: Option<std::sync::Arc<crate::numeric::set::FormattedSet>>,
    pub(crate) source_indices: Option<Vec<usize>>,
}

impl Axis {
    #[expect(
        clippy::too_many_arguments,
        reason = "minor labels share the selected major lattice, projection and numeric owner"
    )]
    pub(crate) fn minor_records<'a>(
        authored: &super::AuthoredAxisSpec,
        major: &[DisplayTick],
        projection: &Projection,
        side: usize,
        provenance: super::RangeProvenance,
        enabled: bool,
        tick_labels_visible: bool,
        request: &crate::text::TextRequestContext<'_, '_>,
        binding: impl FnOnce() -> crate::Result<crate::numeric::source::NumericBinding<'a>>,
    ) -> crate::Result<MinorRecords> {
        let mut minor_numeric = None;
        let mut source_indices = None;
        let minor_ticks = if enabled && authored.minor_ticks.is_enabled() {
            let (axis_range, edge, reference) = if side == 0 {
                (
                    projection.x_range(),
                    AxisSide::Bottom,
                    crate::coordinates::AxisRef::X,
                )
            } else {
                (
                    projection.y_range(),
                    AxisSide::Left,
                    crate::coordinates::AxisRef::Y,
                )
            };
            let mapping = projection.axis_mapping(edge);
            let major_pos =
                crate::data::source::collect_source(major.iter().map(|t| Ok(t.position)))?;
            let generated = authored.minor_ticks.generate(
                &major_pos,
                axis_range,
                mapping.scale,
                mapping.breaks,
            )?;
            let positions = generated.positions;
            source_indices = generated.source_indices;
            let labels: Vec<String> =
                if tick_labels_visible && authored.minor_ticks.labels_visible() {
                    if let Some(fmt) = authored.minor_ticks.get_format() {
                        let binding = binding()?;
                        let set = crate::numeric::source::format_minor_axis_ticks(
                            binding,
                            &reference,
                            crate::numeric::context::DomainInfo::axis(
                                mapping.scaled_range,
                                mapping.scale.clone(),
                                provenance,
                                Some(axis_range),
                            ),
                            fmt,
                            &positions,
                            source_indices.as_deref(),
                        )?;
                        set.admit_explanation(request, &request.typography.axes.tick_label)?;
                        let labels = set.copy_labels()?;
                        minor_numeric = Some(crate::data::source::source_arc(set)?);
                        labels
                    } else {
                        crate::data::source::collect_source(
                            positions
                                .iter()
                                .map(|&v| crate::layout::panel::format_label(v, false, false, 0)),
                        )?
                    }
                } else {
                    crate::data::source::collect_source(
                        (0..positions.len()).map(|_| Ok(String::new())),
                    )?
                };
            crate::data::source::collect_source(
                positions
                    .into_iter()
                    .zip(labels)
                    .map(|(position, label)| Ok(crate::layout::AxisTick::new(position, label))),
            )?
        } else {
            Vec::new()
        };

        Ok(MinorRecords {
            ticks: minor_ticks,
            numeric: minor_numeric,
            source_indices,
        })
    }
}

impl crate::coordinates::time::PreparedTemporalAxis {
    /// Use exact native bounds for selection and the assigned projection for fit.
    pub(crate) fn layout_ticks(
        &self,
        authored: &super::AuthoredAxisSpec,
        projection: &Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        binding: crate::numeric::source::NumericBinding<'_>,
        tick_labels_visible: bool,
    ) -> crate::Result<NumericTickPlan> {
        self.layout_ticks_with_values(
            authored,
            projection,
            side,
            theme,
            binding,
            tick_labels_visible,
            false,
        )
        .map(|(plan, _)| plan)
    }

    /// Select temporal ticks and optionally retain exact original `AxisValue`s for picking.
    #[expect(
        clippy::too_many_arguments,
        reason = "shares temporal layout selection with optional lossless value capture"
    )]
    pub(crate) fn layout_ticks_with_values(
        &self,
        authored: &super::AuthoredAxisSpec,
        projection: &Projection,
        side: AxisSide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        binding: crate::numeric::source::NumericBinding<'_>,
        tick_labels_visible: bool,
        capture_values: bool,
    ) -> crate::Result<(NumericTickPlan, Vec<crate::coordinates::AxisValue>)> {
        let (range, axis_ref, axis_name, span_pixels) = match side {
            AxisSide::Bottom => (
                projection.x_range(),
                crate::coordinates::AxisRef::X,
                "x-axis",
                projection.panel_box().width(),
            ),
            AxisSide::Left => (
                projection.y_range(),
                crate::coordinates::AxisRef::Y,
                "y-axis",
                projection.panel_box().height(),
            ),
        };
        let bounds = self.effective_bounds(range);
        if let Some(exact) = authored.temporal_exact_ticks.as_deref() {
            let ticks = self.validate_exact_ticks(exact, bounds, axis_name)?;
            let values = if capture_values {
                crate::data::source::collect_source(
                    exact.iter().map(|tick| Ok(tick.position.clone())),
                )?
            } else {
                Vec::new()
            };
            return Ok((
                NumericTickPlan {
                    ticks,
                    source: TickSource::EXACT,
                    numeric: None,
                    unlabelled: None,
                    temporal_context: None,
                },
                values,
            ));
        }
        if let Some(policy) = &authored.time_generation {
            policy.validate_for(self.kind, axis_name)?;
        }
        let source = TickSource::temporal(
            authored
                .time_generation
                .as_ref()
                .is_none_or(crate::coordinates::TimeTicks::automatic_locator),
        );
        let (generated, values) = self.generate_ticks_with_values(
            axis_ref,
            binding,
            span_pixels,
            range,
            authored.time_generation.as_ref(),
            capture_values,
            tick_labels_visible.then_some(
                |candidate: &crate::coordinates::time::GeneratedTemporalTicks| {
                    crate::layout::panel::labels_fit_for_source(
                        &candidate.ticks,
                        projection,
                        side,
                        theme,
                        source,
                    )
                },
            ),
        )?;
        if tick_labels_visible {
            generated.admit(theme, theme.tick_text_appearance(side), axis_name)?;
        }
        Ok((
            NumericTickPlan {
                ticks: generated.ticks,
                source,
                numeric: None,
                unlabelled: None,
                temporal_context: generated.context_note,
            },
            values,
        ))
    }
}
