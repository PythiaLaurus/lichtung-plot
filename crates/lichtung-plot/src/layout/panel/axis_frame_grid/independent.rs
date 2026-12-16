//! Measure a single owner on the same projected cells as a primary axis.
mod picking;
pub(super) use picking::TickOwnerEmitter;

use super::super::cells::LabelCell;
use super::{Axis, AxisRef, AxisSide, FrozenAxisPlan, LineStyle, Point2D};
use crate::coordinates::{Aspect, AxisScale, AxisSide as Edge, AxisSource};
use crate::layout::fit::{FitKind, FitScope, PlanError};
use crate::layout::{CoordinateLayoutInputs, Layout, PanelPath, PixelRect, Projection};
use crate::numeric::source::{AxisNumericPhase, AxisRequest, NumericBinding};
use crate::render::backend::{Backend, PlacedText};
use crate::render::geometry::{GeometryBox, GeometrySnapshot};
use crate::text::TextRequestContext;
use crate::{Error, Result};

// A bounded wide cell used only to measure intrinsic label footprints.
const UNBOUNDED_LABEL_HALF: f64 = 1_125_899_906_842_624.0; // 2^50 CSS px

#[expect(
    clippy::too_many_arguments,
    reason = "shared label projection carries ticks, scale coordinates, side and theme"
)]
fn measure_major_label_extents(
    labels: &mut Vec<(f64, i64, i64, i64)>,
    ticks: &[crate::layout::DisplayTick],
    eligible: &[usize],
    scaled: Option<&[f64]>,
    projection: &Projection,
    panel: PixelRect,
    horizontal: bool,
    side: AxisSide,
    theme: &TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<()> {
    let role = theme.tick_text_appearance(side);
    if role.hidden() {
        return Ok(());
    }
    let wide_panel = PixelRect::new(
        -UNBOUNDED_LABEL_HALF,
        UNBOUNDED_LABEL_HALF,
        -UNBOUNDED_LABEL_HALF,
        UNBOUNDED_LABEL_HALF,
    );
    for (index, tick) in ticks.iter().enumerate() {
        if !tick.label.tick_visible(role, index, eligible) {
            continue;
        }
        let cell = LabelCell {
            center: 0.,
            start: -UNBOUNDED_LABEL_HALF,
            end: UNBOUNDED_LABEL_HALF,
            inward: None,
        };
        let plan = tick
            .measure_label(
                index,
                cell,
                side,
                wide_panel,
                UNBOUNDED_LABEL_HALF,
                theme,
                scope,
            )
            .map_err(PlanError::into_error)?;
        let local = LabelCell::local(&plan, side)?;
        let bounds = crate::layout::text::placement::footprint(local, &plan)?;
        let (low, high) = if side == AxisSide::Bottom {
            (bounds.x0, bounds.x1)
        } else {
            (bounds.y0, bounds.y1)
        };
        let start_need = crate::layout::kernel::ceil_spatial_quanta(-low)?;
        let end_need = crate::layout::kernel::ceil_spatial_quanta(high)?;
        let fit_need = crate::layout::kernel::ceil_spatial_quanta(plan.fit_width())?;
        let value = match scaled {
            Some(values) => values.get(index).copied().ok_or_else(|| {
                Error::Render(
                    "borrowed nonlinear axis missing supplier scaled major coordinates".into(),
                )
            })?,
            None => tick.scaled.unwrap_or(tick.position),
        };
        let position = if horizontal {
            let (x, _) = projection.project(value, projection.y_range().0);
            x / panel.width()
        } else {
            let (_, y) = projection.project(projection.x_range().0, value);
            y / panel.height()
        };
        labels.push((position, start_need, end_need, fit_need));
    }
    Ok(())
}

fn parallel_label_span(
    mut labels: Vec<(f64, i64, i64, i64)>,
    horizontal: bool,
) -> Result<Option<f64>> {
    if labels.len() < 2 {
        return Ok(None);
    }
    labels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut required = 0.0_f64;
    for (index, pair) in labels.windows(2).enumerate() {
        let gap = pair[1].0 - pair[0].0;
        if !gap.is_finite() || gap <= 0.0 {
            return Ok(None);
        }
        let mut extent = pair[0].2.max(pair[1].1);
        if index == 0 {
            extent = extent.max(pair[0].1);
        }
        if index + 2 == labels.len() {
            extent = extent.max(pair[1].2);
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "label extents are root-bounded layout quanta"
        )]
        let extent = extent as f64 / 1024.0;
        let needed = 2.0 * (extent + crate::layout::LABEL_CLEARANCE) / gap;
        required = required.max(needed);
    }
    for (index, label) in labels.iter().enumerate() {
        let width_fraction = if index == 0 {
            let mid = 0.5 * (label.0 + labels[1].0);
            let start = 0.0_f64.min(2.0 * label.0 - mid);
            mid - start
        } else if index + 1 == labels.len() {
            let previous = labels[index - 1].0;
            let mid = 0.5 * (previous + label.0);
            let end = 1.0_f64.max(2.0 * label.0 - mid);
            end - mid
        } else {
            0.5 * (labels[index + 1].0 - labels[index - 1].0)
        };
        if !width_fraction.is_finite() || width_fraction <= 0.0 {
            return Ok(None);
        }
        if horizontal {
            #[expect(
                clippy::cast_precision_loss,
                reason = "fit extent is a root-bounded layout quantum"
            )]
            let fit = label.3 as f64 / 1024.0;
            let needed = (fit + 2.0 * crate::layout::LABEL_CLEARANCE) / width_fraction;
            required = required.max(needed);
        }
    }
    if required <= 0.0 {
        return Ok(None);
    }
    Ok(Some(crate::layout::kernel::required_length(required)?))
}

#[expect(
    clippy::too_many_arguments,
    reason = "standalone natural span carries ticks, coordinates, projection, orientation and theme"
)]
fn parallel_tick_span(
    ticks: &[crate::layout::DisplayTick],
    eligible: &[usize],
    scaled: Option<&[f64]>,
    projection: &Projection,
    panel: PixelRect,
    horizontal: bool,
    side: AxisSide,
    theme: &TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<Option<f64>> {
    let role = theme.tick_text_appearance(side);
    if role.hidden() {
        return Ok(None);
    }
    let mut labels: Vec<(f64, i64, i64, i64)> = Vec::new();
    crate::data::source::reserve_source(&mut labels, ticks.len())?;
    measure_major_label_extents(
        &mut labels,
        ticks,
        eligible,
        scaled,
        projection,
        panel,
        horizontal,
        side,
        theme,
        scope,
    )?;
    parallel_label_span(labels, horizontal)
}

pub(crate) struct AxisPanelPlan {
    edge: Edge,
    reference: AxisRef,
    spine: [Point2D; 2],
    spine_ink: Option<GeometryBox>,
    style: Option<LineStyle>,
    axis: FrozenAxisPlan,
    tick_picking: Option<picking::AxisTickPickData>,
}

pub(super) fn single_channel_projection(
    horizontal: bool,
    panel: PixelRect,
    range: (f64, f64),
    scale: AxisScale,
    reverse: bool,
    breaks: Vec<crate::coordinates::AxisInterval>,
) -> Result<Projection> {
    // Projection has two coordinate channels. Only the selected channel
    // has a scientific mapping, tick source or text owner.
    let unit = (0., 1.);
    if horizontal {
        Projection::new(range, unit, panel.as_tuple()).with_axis_transforms(
            scale,
            AxisScale::Linear,
            reverse,
            false,
            breaks,
            Vec::new(),
            Aspect::Auto,
        )
    } else {
        Projection::new(unit, range, panel.as_tuple()).with_axis_transforms(
            AxisScale::Linear,
            scale,
            false,
            reverse,
            Vec::new(),
            breaks,
            Aspect::Auto,
        )
    }
}

impl AxisSource {
    pub(crate) const fn orientation(&self) -> AxisSide {
        if self.side.is_horizontal() {
            AxisSide::Bottom
        } else {
            AxisSide::Left
        }
    }

    pub(crate) fn numeric_request<'a>(
        &'a self,
        binding: NumericBinding<'a>,
        raw: (f64, f64),
        limits: (f64, f64),
        phase: AxisNumericPhase,
    ) -> AxisRequest<'a> {
        let spec = self.standalone_spec();
        AxisRequest::for_axis(
            binding,
            if self.side.is_horizontal() {
                AxisRef::X
            } else {
                AxisRef::Y
            },
            spec.format.as_deref(),
            &spec.generation,
            crate::numeric::context::DomainInfo::axis(
                limits,
                spec.scale.clone(),
                self.provenance(),
                Some(raw),
            ),
            phase,
        )
    }

    pub(super) fn projection(&self, panel: PixelRect, range: (f64, f64)) -> Result<Projection> {
        let spec = self.standalone_spec();
        single_channel_projection(
            self.side.is_horizontal(),
            panel,
            range,
            spec.scale.clone(),
            spec.reversed,
            spec.breaks.clone(),
        )
    }

    pub(crate) fn layout_inputs(
        &self,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<CoordinateLayoutInputs> {
        let mut standard = CoordinateLayoutInputs::new(theme)?;
        if !self.parts.spine {
            standard.axes.frame = None;
        }
        if !self.parts.ticks {
            standard.axes.ticks = None;
        }
        // A present frame supplies this one spine, regardless of Plot frame sides.
        if let Some(frame) = &mut standard.axes.frame {
            let horizontal = self.side.is_horizontal();
            frame.sides = crate::theme::FrameSides::new(false, false, horizontal, !horizontal)?;
        }
        Ok(standard)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shares major tick selection across temporal, categorical and numeric independent axes"
    )]
    fn select_major_ticks(
        &self,
        projection: &Projection,
        range: (f64, f64),
        categories: &[crate::layout::DisplayTick],
        theme: &TextRequestContext<'_, '_>,
        binding: NumericBinding<'_>,
        scope: &FitScope,
        major_labels: bool,
        capture_major_picking: bool,
    ) -> std::result::Result<
        (
            crate::layout::NumericTickPlan,
            Option<Vec<crate::coordinates::AxisValue>>,
        ),
        PlanError,
    > {
        let side = self.orientation();
        let spec = self.standalone_spec();
        if let Some(temporal) = self.temporal() {
            let (plan, values) = temporal.layout_ticks_with_values(
                spec,
                projection,
                side,
                theme,
                binding,
                major_labels,
                capture_major_picking,
            )?;
            return Ok((plan, capture_major_picking.then_some(values)));
        }
        let parallel_span = if self.side.is_horizontal() {
            projection.panel_box().width()
        } else {
            projection.panel_box().height()
        };
        let plan = crate::layout::layout_axis_ticks(
            spec.exact_ticks
                .as_deref()
                .map(|raw| crate::orchestrator::registration::ExactTicksRef { raw, log10: false }),
            &spec.generation,
            crate::data::source::collect_source(
                categories.iter().map(crate::layout::DisplayTick::try_copy),
            )?,
            projection,
            side,
            theme,
            scope,
            None,
            || {
                let limits = projection.axis_mapping(side).scaled_range;
                let phase = if major_labels {
                    AxisNumericPhase::Actual { parallel_span }
                } else {
                    AxisNumericPhase::Positions {
                        parallel_span,
                        capture_operands: capture_major_picking,
                    }
                };
                Ok(Some(self.numeric_request(binding, range, limits, phase)))
            },
        )?;
        Ok((plan, None))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "standalone axis measurement carries its canonical owner path alongside projection and binding inputs"
    )]
    pub(crate) fn measure(
        &self,
        panel: PixelRect,
        range: (f64, f64),
        categories: &[crate::layout::DisplayTick],
        theme: &TextRequestContext<'_, '_>,
        binding: NumericBinding<'_>,
        owner: &crate::layout::PanelPath,
        scope: &FitScope,
    ) -> std::result::Result<Option<AxisPanelPlan>, PlanError> {
        self.measure_inner(
            panel, range, categories, theme, binding, owner, scope, false,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "standalone measurement shares exact tick and label planning while allowing endpoint label overhang"
    )]
    pub(crate) fn measure_standalone(
        &self,
        panel: PixelRect,
        range: (f64, f64),
        categories: &[crate::layout::DisplayTick],
        theme: &TextRequestContext<'_, '_>,
        binding: NumericBinding<'_>,
        owner: &crate::layout::PanelPath,
        scope: &FitScope,
    ) -> std::result::Result<Option<AxisPanelPlan>, PlanError> {
        self.measure_inner(panel, range, categories, theme, binding, owner, scope, true)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one axis measurement path owns endpoint-overhang admission for Canvas and standalone roots"
    )]
    fn measure_inner(
        &self,
        panel: PixelRect,
        range: (f64, f64),
        categories: &[crate::layout::DisplayTick],
        theme: &TextRequestContext<'_, '_>,
        binding: NumericBinding<'_>,
        owner: &crate::layout::PanelPath,
        scope: &FitScope,
        endpoint_overhang: bool,
    ) -> std::result::Result<Option<AxisPanelPlan>, PlanError> {
        let horizontal = self.side.is_horizontal();
        let mut counts = [None; 2];
        if !categories.is_empty() {
            counts[usize::from(!horizontal)] = Some(categories.len());
        }
        let projection = self.projection(panel, range)?.with_categories(counts);
        if !self.visible {
            return Ok(None);
        }
        let side = self.orientation();
        let reference = if horizontal { AxisRef::X } else { AxisRef::Y };
        let spec = self.standalone_spec();
        let labels = self.parts.labels && !theme.tick_text_appearance(side).hidden();
        let major_labels = self.major_labels(theme);
        let categorical = !categories.is_empty();
        let capture_picking = binding.operation.pick_collector.is_some();
        let capture_major_picking = capture_picking && !self.minor_only;
        let category_keys = self.category_keys();
        if categorical && category_keys.is_none_or(|keys| keys.len() != categories.len()) {
            return Err(
                Error::Render("independent category axis tick metadata mismatch".into()).into(),
            );
        }
        let (mut ticks, temporal_major) = self.select_major_ticks(
            &projection,
            range,
            categories,
            theme,
            binding,
            scope,
            major_labels,
            capture_major_picking,
        )?;
        let minor = Axis::minor_records(
            spec,
            &ticks.ticks,
            &projection,
            usize::from(!horizontal),
            self.provenance(),
            self.temporal().is_none() && categories.is_empty(),
            labels,
            theme,
            || Ok(binding),
        )?;
        if self.minor_only {
            // The major lattice was needed for subdivision and exclusion only.
            ticks.ticks.clear();
            ticks.numeric = None;
            ticks.unlabelled = None;
        }
        let tick_picking = picking::AxisTickPickData::capture(
            capture_picking,
            temporal_major,
            None,
            (!self.minor_only).then_some(category_keys).flatten(),
            ticks.unlabelled,
            None,
            &minor.ticks,
            minor.numeric.as_deref(),
            minor.source_indices,
        )?;
        let axis = Axis {
            label: self.standalone_title().cloned(),
            ticks: ticks.ticks,
            minor_ticks: minor.ticks,
            minor_numeric: minor.numeric,
            tick_labels_visible: labels,
            category_labels: spec.category_labels.clone(),
            explicit_ticks: spec.has_exact(),
            // Independent labels own their full perpendicular gutter. A
            // string-only wrapping probe would lose local styles and math.
            assigned_tick_width: categorical.then_some(f64::from(u32::MAX)),
            assigned_cells: None,
            source: ticks.source,
            numeric: ticks.numeric,
            temporal_context: ticks.temporal_context,
        };
        self.freeze_panel_plan(
            panel,
            &projection,
            side,
            reference,
            &axis,
            None,
            tick_picking,
            theme,
            binding.operation,
            owner,
            scope,
            endpoint_overhang,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "consumes the supplier Plot's selected layout and optional borrowed-axis capture on the target panel span"
    )]
    pub(crate) fn measure_borrowed(
        &self,
        panel: PixelRect,
        source_layout: &Layout,
        source_side: usize,
        source_capture: Option<&crate::layout::panel::BorrowedAxisSource>,
        theme: &TextRequestContext<'_, '_>,
        operation: &crate::font::canonical::OperationContext,
        owner: &crate::layout::PanelPath,
        scope: &FitScope,
    ) -> std::result::Result<Option<AxisPanelPlan>, PlanError> {
        crate::operation::check()?;
        if !self.visible {
            return Ok(None);
        }
        assert!(
            self.is_borrowed(),
            "borrowed measurement called on standalone axis"
        );
        let horizontal = self.side.is_horizontal();
        let side = self.orientation();
        let reference = if horizontal { AxisRef::X } else { AxisRef::Y };
        let source_axis_side = if source_side == 0 {
            AxisSide::Bottom
        } else {
            AxisSide::Left
        };
        let source_nonlinear = !source_layout
            .projection
            .axis_mapping(source_axis_side)
            .scale
            .is_linear();
        let projection =
            source_layout
                .projection
                .reproject_axis(source_axis_side, horizontal, panel)?;
        let source_axis = if source_side == 0 {
            &source_layout.x_axis
        } else {
            &source_layout.y_axis
        };
        let built = self.build_borrowed_axis(
            BorrowedBuild {
                axis: source_axis,
                capture: source_capture,
                major_scaled: source_capture.and_then(|capture| capture.major_scaled.as_deref()),
                minor_scaled: source_capture.and_then(|capture| capture.minor_scaled.as_deref()),
                nonlinear: source_nonlinear,
                side,
                capture_picking: operation.pick_collector.is_some(),
            },
            theme,
        )?;
        self.freeze_panel_plan(
            panel,
            &projection,
            side,
            reference,
            &built.axis,
            built.minor_scaled,
            built.tick_picking,
            theme,
            operation,
            owner,
            scope,
            false,
        )
    }

    /// Re-measure one finalized borrowed primary axis on the destination span
    /// from frozen ticks, labels, explanations and pre-evaluated scale state.
    pub(crate) fn measure_borrowed_frozen(
        &self,
        panel: PixelRect,
        source: &crate::layout::panel::FrozenPrimaryAxis,
        theme: &TextRequestContext<'_, '_>,
        operation: &crate::font::canonical::OperationContext,
        owner: &crate::layout::PanelPath,
        scope: &FitScope,
    ) -> std::result::Result<Option<AxisPanelPlan>, PlanError> {
        crate::operation::checkpoint()?;
        if !self.visible {
            return Ok(None);
        }
        assert!(
            self.is_borrowed(),
            "frozen borrowed measurement called on standalone axis"
        );
        let horizontal = self.side.is_horizontal();
        let side = self.orientation();
        let reference = if horizontal { AxisRef::X } else { AxisRef::Y };
        let projection = Projection::from_borrowed_mapping_with_categories(
            horizontal,
            panel,
            &source.mapping,
            source.category_count,
        )?;
        let built = self.build_borrowed_axis(
            BorrowedBuild {
                axis: &source.axis,
                capture: None,
                major_scaled: source.major_scaled.as_deref(),
                minor_scaled: source.minor_scaled.as_deref(),
                nonlinear: source.nonlinear,
                side,
                capture_picking: false,
            },
            theme,
        )?;
        let plan = self.freeze_panel_plan(
            panel,
            &projection,
            side,
            reference,
            &built.axis,
            built.minor_scaled,
            built.tick_picking,
            theme,
            operation,
            owner,
            scope,
            true,
        )?;
        if let Some(plan) = &plan {
            plan.validate_borrowed_label_spacing(scope)?;
        }
        Ok(plan)
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "consumes the supplier Plot's frozen secondary axis on the destination panel span"
    )]
    pub(crate) fn measure_borrowed_secondary(
        &self,
        panel: PixelRect,
        supplier: &crate::spec::PlotRenderResult,
        reference: &AxisRef,
        theme: &TextRequestContext<'_, '_>,
        operation: &crate::font::canonical::OperationContext,
        owner: &crate::layout::PanelPath,
        scope: &FitScope,
    ) -> std::result::Result<Option<AxisPanelPlan>, PlanError> {
        crate::operation::check()?;
        if !self.visible {
            return Ok(None);
        }
        let AxisRef::Secondary {
            side: sec_side,
            index,
        } = reference
        else {
            return Err(Error::Render(
                "secondary measurement requires a secondary axis reference".into(),
            )
            .into());
        };
        let source = supplier
            .borrowed_secondary
            .as_deref()
            .and_then(|axes| {
                axes.iter()
                    .find(|axis| axis.side == *sec_side && axis.index == *index)
            })
            .ok_or_else(|| {
                Error::Render("borrowed secondary axis source was not captured".into())
            })?;
        if !source.visible {
            return Ok(None);
        }
        let horizontal = self.side.is_horizontal();
        let side = self.orientation();
        let labels = self.parts.labels && !theme.tick_text_appearance(side).hidden();
        let major_labels = self.major_labels(theme);
        let capture_picking = operation.pick_collector.is_some();
        let major_source: &[crate::layout::panel::BorrowedSecondaryTick] =
            if self.minor_only { &[] } else { &source.major };
        let ticks = crate::data::source::collect_source(major_source.iter().map(|tick| {
            let label = if major_labels {
                tick.label.try_copy()?
            } else if tick.label.empty_tick() {
                crate::Text::new("")
            } else {
                tick.label.appearance_only()
            };
            Ok(crate::layout::DisplayTick {
                position: tick.position,
                scaled: Some(tick.scaled),
                label,
            })
        }))?;
        let minor_source: &[crate::layout::panel::BorrowedSecondaryMinorTick] =
            if self.borrowed_major_only() {
                &[]
            } else {
                &source.minor
            };
        let minor_ticks = crate::data::source::collect_source(minor_source.iter().map(|tick| {
            let label = if labels {
                crate::data::source::copy_source_string(&tick.label)?
            } else {
                String::new()
            };
            Ok(crate::layout::AxisTick::new(tick.position, label))
        }))?;
        let minor_scaled =
            crate::data::source::collect_source(minor_source.iter().map(|tick| Ok(tick.scaled)))?;
        let major_numeric = if major_labels && !ticks.is_empty() {
            source.major_numeric.clone()
        } else {
            None
        };
        let minor_numeric = if labels && !minor_ticks.is_empty() {
            source.minor_numeric.clone()
        } else {
            None
        };
        let temporal_context = if major_labels {
            source
                .temporal_context
                .as_ref()
                .map(crate::Text::try_copy)
                .transpose()?
        } else {
            None
        };
        admit_borrowed_text(
            theme,
            side,
            source.explicit_ticks,
            major_labels,
            labels,
            &ticks,
            major_numeric.as_deref(),
            &minor_ticks,
            minor_numeric.as_deref(),
            temporal_context.as_ref(),
            None,
        )?;
        let title = if self.parts.title {
            self.borrowed_title_override()
                .or(source.title.as_ref())
                .map(crate::Text::try_copy)
                .transpose()?
        } else {
            None
        };
        let (temporal_major, temporal_source_indices, unlabelled_major, unlabelled_minor) =
            if capture_picking {
                let picking = source.picking.as_ref();
                let temporal_major = if major_source.is_empty() {
                    None
                } else {
                    picking
                        .and_then(|p| p.temporal_major.as_deref())
                        .map(|values| {
                            crate::data::source::collect_source(values.iter().cloned().map(Ok))
                        })
                        .transpose()?
                };
                let temporal_source_indices = if temporal_major.is_some() {
                    picking
                        .and_then(|p| p.temporal_source_indices.as_deref())
                        .map(|indices| {
                            crate::data::source::collect_source(indices.iter().copied().map(Ok))
                        })
                        .transpose()?
                } else {
                    None
                };
                let unlabelled_major = if !major_source.is_empty() && temporal_major.is_none() {
                    picking
                        .and_then(|p| p.major_operands.as_ref())
                        .map(picking::try_copy_unlabelled)
                        .transpose()?
                } else {
                    None
                };
                let unlabelled_minor = if minor_source.is_empty() {
                    None
                } else {
                    picking
                        .and_then(|p| p.minor_operands.as_ref())
                        .map(picking::try_copy_unlabelled)
                        .transpose()?
                };
                (
                    temporal_major,
                    temporal_source_indices,
                    unlabelled_major,
                    unlabelled_minor,
                )
            } else {
                (None, None, None, None)
            };
        let tick_picking = picking::AxisTickPickData::capture(
            capture_picking,
            temporal_major,
            temporal_source_indices,
            None,
            unlabelled_major,
            unlabelled_minor,
            &minor_ticks,
            minor_numeric.as_deref(),
            None,
        )?;
        let axis = Axis {
            label: title,
            ticks,
            minor_ticks,
            minor_numeric,
            tick_labels_visible: labels,
            category_labels: crate::coordinates::CategoryLabelSelection::all(),
            explicit_ticks: source.explicit_ticks,
            assigned_tick_width: None,
            assigned_cells: None,
            source: source.source,
            numeric: major_numeric,
            temporal_context,
        };
        let projection = Projection::from_borrowed_mapping(horizontal, panel, &source.mapping)?;
        let minor_scaled = (!minor_scaled.is_empty()).then_some(minor_scaled.as_slice());
        self.freeze_panel_plan(
            panel,
            &projection,
            side,
            reference.clone(),
            &axis,
            minor_scaled,
            tick_picking,
            theme,
            operation,
            owner,
            scope,
            false,
        )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "assembles live or finalized borrowed ticks, labels, explanations and picking slots in one path"
    )]
    fn build_borrowed_axis<'a>(
        &self,
        build: BorrowedBuild<'a>,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<BuiltBorrowedAxis<'a>> {
        let BorrowedBuild {
            axis: source_axis,
            capture: source_capture,
            major_scaled: source_major_scaled,
            minor_scaled: source_minor_scaled,
            nonlinear: source_nonlinear,
            side,
            capture_picking,
        } = build;
        let labels = self.parts.labels && !theme.tick_text_appearance(side).hidden();
        let major_labels = self.major_labels(theme);
        let major_scaled = if self.minor_only {
            None
        } else {
            validated_scaled(
                source_major_scaled,
                source_axis.ticks.len(),
                source_nonlinear,
                "major",
            )?
        };
        let (ticks, numeric, unlabelled_major) = borrowed_major_payload(
            source_axis,
            source_capture,
            major_scaled,
            self.minor_only,
            major_labels,
            capture_picking,
        )?;
        let (minor_ticks, minor_numeric, unlabelled_minor, minor_source_indices) =
            borrowed_minor_payload(
                source_axis,
                source_capture,
                self.borrowed_major_only(),
                labels,
                capture_picking,
            )?;
        let minor_scaled = validated_scaled(
            source_minor_scaled,
            minor_ticks.len(),
            source_nonlinear,
            "minor",
        )?;
        let temporal_context = if labels && source_axis.tick_labels_visible {
            source_axis
                .temporal_context
                .as_ref()
                .map(crate::Text::try_copy)
                .transpose()?
        } else {
            None
        };
        let category_selection = (source_axis.source == crate::layout::TickSource::SUPPLIED)
            .then_some(&source_axis.category_labels);
        admit_borrowed_text(
            theme,
            side,
            source_axis.explicit_ticks,
            major_labels,
            labels,
            &ticks,
            numeric.as_deref(),
            &minor_ticks,
            minor_numeric.as_deref(),
            temporal_context.as_ref(),
            category_selection,
        )?;
        let title = if self.parts.title {
            self.borrowed_title_override()
                .or(source_axis.label.as_ref())
                .map(crate::Text::try_copy)
                .transpose()?
        } else {
            None
        };
        let tick_picking = borrowed_pick_data(
            capture_picking,
            source_capture,
            unlabelled_major,
            unlabelled_minor,
            &minor_ticks,
            minor_numeric.as_deref(),
            minor_source_indices,
        )?;
        let axis = Axis {
            label: title,
            ticks,
            minor_ticks,
            minor_numeric,
            tick_labels_visible: labels,
            category_labels: source_axis.category_labels.clone(),
            explicit_ticks: source_axis.explicit_ticks,
            assigned_tick_width: None,
            assigned_cells: None,
            source: source_axis.source,
            numeric,
            temporal_context,
        };
        Ok(BuiltBorrowedAxis {
            axis,
            minor_scaled,
            tick_picking,
        })
    }

    /// Parallel spacing burden for fixed exact labels: their actual ink
    /// extents around centered anchors plus internal neighbor clearance. Root
    /// feedback reserves the measured first/last overhang around the final spine.
    pub(crate) fn fixed_parallel_span(
        &self,
        theme: &TextRequestContext<'_, '_>,
        categories: &[crate::layout::DisplayTick],
        range: (f64, f64),
        binding: NumericBinding<'_>,
        scope: &FitScope,
    ) -> Result<Option<f64>> {
        if self.is_borrowed()
            || !self.visible
            || self.minor_only
            || !categories.is_empty()
            || !self.major_labels(theme)
        {
            return Ok(None);
        }
        let spec = self.standalone_spec();
        if !spec.has_exact() {
            return Ok(None);
        }
        let role = theme.tick_text_appearance(self.orientation());
        if role.hidden() {
            return Ok(None);
        }
        let panel = PixelRect::new(0., 1024., 0., 1024.);
        let projection = self.projection(panel, range)?;
        let (tick_plan, _) = self
            .select_major_ticks(
                &projection,
                range,
                categories,
                theme,
                binding,
                scope,
                true,
                false,
            )
            .map_err(PlanError::into_error)?;
        if tick_plan.source != crate::layout::TickSource::EXACT || tick_plan.ticks.is_empty() {
            return Ok(None);
        }
        let eligible = crate::data::source::collect_source((0..tick_plan.ticks.len()).map(Ok))?;
        parallel_tick_span(
            &tick_plan.ticks,
            &eligible,
            None,
            &projection,
            panel,
            self.side.is_horizontal(),
            self.orientation(),
            theme,
            scope,
        )
    }

    /// Natural parallel spacing for a finalized borrowed primary axis from its
    /// frozen tick positions, scaled coordinates and labels.
    #[expect(
        clippy::too_many_lines,
        reason = "frozen major and minor labels share natural span and endpoint spacing"
    )]
    pub(crate) fn fixed_borrowed_parallel_span(
        &self,
        theme: &TextRequestContext<'_, '_>,
        source: &crate::layout::panel::FrozenPrimaryAxis,
        scope: &FitScope,
    ) -> Result<Option<f64>> {
        if !self.visible {
            return Ok(None);
        }
        let side = self.orientation();
        let role = theme.tick_text_appearance(side);
        if role.hidden() {
            return Ok(None);
        }
        let major_visible = !self.minor_only && self.major_labels(theme);
        let minor_visible = !self.borrowed_major_only() && self.parts.labels;
        if !major_visible && !minor_visible {
            return Ok(None);
        }
        let panel = PixelRect::new(0., 1024., 0., 1024.);
        let horizontal = self.side.is_horizontal();
        let projection = Projection::from_borrowed_mapping_with_categories(
            horizontal,
            panel,
            &source.mapping,
            source.category_count,
        )?;
        let mut labels: Vec<(f64, i64, i64, i64)> = Vec::new();
        if major_visible && !source.axis.ticks.is_empty() {
            let ticks = &source.axis.ticks;
            let scaled = if source.nonlinear {
                validated_scaled(source.major_scaled.as_deref(), ticks.len(), true, "major")?
            } else {
                None
            };
            let categorical = source.axis.source == crate::layout::TickSource::SUPPLIED;
            let eligible = if categorical {
                crate::data::source::collect_source(
                    source.axis.category_labels.indices(ticks.len()).map(Ok),
                )?
            } else {
                crate::data::source::collect_source(
                    (0..ticks.len())
                        .filter(|&index| !ticks[index].suppressed())
                        .map(Ok),
                )?
            };
            crate::data::source::reserve_source(&mut labels, ticks.len())?;
            measure_major_label_extents(
                &mut labels,
                ticks,
                &eligible,
                scaled,
                &projection,
                panel,
                horizontal,
                side,
                theme,
                scope,
            )?;
        }
        if minor_visible && !source.axis.minor_ticks.is_empty() {
            let ticks = &source.axis.minor_ticks;
            let scaled = if source.nonlinear {
                validated_scaled(source.minor_scaled.as_deref(), ticks.len(), true, "minor")?
            } else {
                None
            };
            let standard = self.layout_inputs(theme)?;
            crate::data::source::reserve_source(&mut labels, ticks.len())?;
            for (index, tick) in ticks.iter().enumerate() {
                if tick.label.is_empty() {
                    continue;
                }
                let plan = super::minor_label_plan(
                    theme,
                    &standard,
                    side,
                    &tick.label,
                    UNBOUNDED_LABEL_HALF,
                    scope,
                )
                .map_err(PlanError::into_error)?;
                let placement = super::minor_label_placement(&plan, side, 0.0, 0.0, 0.0);
                let bounds = crate::layout::text::placement::footprint(placement, &plan)?;
                let (low, high) = if side == AxisSide::Bottom {
                    (bounds.x0, bounds.x1)
                } else {
                    (bounds.y0, bounds.y1)
                };
                let start_need = crate::layout::kernel::ceil_spatial_quanta(-low)?;
                let end_need = crate::layout::kernel::ceil_spatial_quanta(high)?;
                let fit_need = crate::layout::kernel::ceil_spatial_quanta(plan.fit_width())?;
                let value = match scaled {
                    Some(values) => values.get(index).copied().ok_or_else(|| {
                        Error::Render(
                            "borrowed nonlinear axis missing supplier scaled minor coordinates"
                                .into(),
                        )
                    })?,
                    None => tick.position,
                };
                let position = if horizontal {
                    let (x, _) = projection.project(value, projection.y_range().0);
                    x / panel.width()
                } else {
                    let (_, y) = projection.project(projection.x_range().0, value);
                    y / panel.height()
                };
                labels.push((position, start_need, end_need, fit_need));
            }
        }
        parallel_label_span(labels, horizontal)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "freezes both standalone and borrowed axis plans through one measurement path"
    )]
    fn freeze_panel_plan(
        &self,
        panel: PixelRect,
        projection: &Projection,
        side: AxisSide,
        reference: AxisRef,
        axis: &Axis,
        minor_scaled: Option<&[f64]>,
        tick_picking: Option<picking::AxisTickPickData>,
        theme: &TextRequestContext<'_, '_>,
        operation: &crate::font::canonical::OperationContext,
        owner: &crate::layout::PanelPath,
        scope: &FitScope,
        endpoint_overhang: bool,
    ) -> std::result::Result<Option<AxisPanelPlan>, PlanError> {
        let horizontal = self.side.is_horizontal();
        let standard = self.layout_inputs(theme)?;
        let style = standard
            .axes
            .get_frame()
            .map(|frame| crate::theme::axis::stroke_style(frame.get_stroke()))
            .transpose()?;
        let mut axis = axis.measure_with_scaled(
            projection,
            side,
            theme,
            &standard,
            scope,
            minor_scaled,
            endpoint_overhang,
            None,
        )?;
        // Discontinuities belong to this spine, even with tick strokes off.
        axis.break_style.clone_from(&style);
        if matches!(self.side, Edge::Top | Edge::Right) {
            axis.opposite(panel, horizontal)?;
        }
        if axis.temporal_context.is_some() {
            axis.register_context_owner(operation, owner, reference.clone())?;
        }
        AxisPanelPlan::new(self.side, reference, panel, style, axis, tick_picking)
            .map(Some)
            .map_err(Into::into)
    }
}

#[derive(Clone, Copy)]
struct BorrowedBuild<'a> {
    axis: &'a Axis,
    capture: Option<&'a crate::layout::panel::BorrowedAxisSource>,
    major_scaled: Option<&'a [f64]>,
    minor_scaled: Option<&'a [f64]>,
    nonlinear: bool,
    side: AxisSide,
    capture_picking: bool,
}

struct BuiltBorrowedAxis<'a> {
    axis: Axis,
    minor_scaled: Option<&'a [f64]>,
    tick_picking: Option<picking::AxisTickPickData>,
}

fn borrowed_pick_data(
    capture_picking: bool,
    source_capture: Option<&crate::layout::panel::BorrowedAxisSource>,
    unlabelled_major: Option<crate::layout::panel::UnlabelledOperands>,
    unlabelled_minor: Option<crate::layout::panel::UnlabelledOperands>,
    minor_ticks: &[crate::layout::AxisTick],
    minor_numeric: Option<&crate::numeric::set::FormattedSet>,
    minor_source_indices: Option<Vec<usize>>,
) -> Result<Option<picking::AxisTickPickData>> {
    let temporal_major = if capture_picking {
        source_capture
            .and_then(|capture| capture.temporal_major.as_deref())
            .map(|values| crate::data::source::collect_source(values.iter().cloned().map(Ok)))
            .transpose()?
    } else {
        None
    };
    let category_keys = if capture_picking {
        source_capture.and_then(|capture| capture.category_keys.as_deref())
    } else {
        None
    };
    picking::AxisTickPickData::capture(
        capture_picking,
        temporal_major,
        None,
        category_keys,
        unlabelled_major,
        unlabelled_minor,
        minor_ticks,
        minor_numeric,
        minor_source_indices,
    )
}

type BorrowedMajorPayload = (
    Vec<crate::layout::DisplayTick>,
    Option<std::sync::Arc<crate::numeric::set::FormattedSet>>,
    Option<crate::layout::panel::UnlabelledOperands>,
);

type BorrowedMinorPayload = (
    Vec<crate::layout::AxisTick>,
    Option<std::sync::Arc<crate::numeric::set::FormattedSet>>,
    Option<crate::layout::panel::UnlabelledOperands>,
    Option<Vec<usize>>,
);

pub(super) fn validated_scaled<'a>(
    values: Option<&'a [f64]>,
    expected_len: usize,
    nonlinear: bool,
    kind: &str,
) -> Result<Option<&'a [f64]>> {
    if expected_len == 0 {
        return Ok(None);
    }
    if nonlinear && values.is_none_or(|scaled| scaled.len() != expected_len) {
        return Err(Error::Render(
            format!("borrowed nonlinear axis missing supplier scaled {kind} coordinates").into(),
        ));
    }
    Ok(values)
}

fn borrowed_major_payload(
    source_axis: &Axis,
    source_capture: Option<&crate::layout::panel::BorrowedAxisSource>,
    major_scaled: Option<&[f64]>,
    minor_only: bool,
    major_labels: bool,
    capture_picking: bool,
) -> Result<BorrowedMajorPayload> {
    if minor_only {
        return Ok((Vec::new(), None, None));
    }
    let ticks = crate::data::source::collect_source(source_axis.ticks.iter().enumerate().map(
        |(index, tick)| {
            let scaled = major_scaled.map(|values| values[index]).or(tick.scaled);
            let label = if major_labels {
                tick.label.try_copy()?
            } else if tick.suppressed() {
                crate::Text::new("")
            } else {
                tick.label.appearance_only()
            };
            Ok(crate::layout::DisplayTick {
                position: tick.position,
                scaled,
                label,
            })
        },
    ))?;
    let has_major = !ticks.is_empty();
    if major_labels && has_major {
        let numeric = source_axis.numeric.clone();
        let unlabelled = if capture_picking && numeric.is_none() {
            source_capture
                .and_then(|pick| pick.unlabelled_major.as_ref())
                .map(picking::try_copy_unlabelled)
                .transpose()?
        } else {
            None
        };
        return Ok((ticks, numeric, unlabelled));
    }
    let unlabelled = if capture_picking && has_major {
        match source_axis.numeric.as_deref() {
            Some(set) => Some(picking::unlabelled_from_set(set)?),
            None => source_capture
                .and_then(|pick| pick.unlabelled_major.as_ref())
                .map(picking::try_copy_unlabelled)
                .transpose()?,
        }
    } else {
        None
    };
    Ok((ticks, None, unlabelled))
}

fn borrowed_minor_payload(
    source_axis: &Axis,
    source_capture: Option<&crate::layout::panel::BorrowedAxisSource>,
    major_only: bool,
    labels: bool,
    capture_picking: bool,
) -> Result<BorrowedMinorPayload> {
    if major_only {
        return Ok((Vec::new(), None, None, None));
    }
    let minor_ticks =
        crate::data::source::collect_source(source_axis.minor_ticks.iter().map(|tick| {
            let label = if labels {
                crate::data::source::copy_source_string(&tick.label)?
            } else {
                String::new()
            };
            Ok(crate::layout::AxisTick::new(tick.position, label))
        }))?;
    let has_minor = !minor_ticks.is_empty();
    let copy_slots = || {
        source_capture
            .and_then(|pick| pick.minor_source_indices.as_deref())
            .map(|indices| crate::data::source::collect_source(indices.iter().copied().map(Ok)))
            .transpose()
    };
    if labels && has_minor {
        let minor_numeric = source_axis.minor_numeric.clone();
        let minor_slots = if capture_picking && minor_numeric.is_none() {
            copy_slots()?
        } else {
            None
        };
        return Ok((minor_ticks, minor_numeric, None, minor_slots));
    }
    if capture_picking && has_minor {
        if let Some(set) = source_axis.minor_numeric.as_deref() {
            return Ok((
                minor_ticks,
                None,
                Some(picking::unlabelled_from_set(set)?),
                None,
            ));
        }
        return Ok((minor_ticks, None, None, copy_slots()?));
    }
    Ok((minor_ticks, None, None, None))
}

#[expect(
    clippy::too_many_arguments,
    reason = "admits visible borrowed tick labels and explanations under the destination Canvas theme"
)]
fn admit_borrowed_text(
    theme: &TextRequestContext<'_, '_>,
    side: AxisSide,
    explicit_ticks: bool,
    major_labels: bool,
    labels: bool,
    ticks: &[crate::layout::DisplayTick],
    numeric: Option<&crate::numeric::set::FormattedSet>,
    minor_ticks: &[crate::layout::AxisTick],
    minor_numeric: Option<&crate::numeric::set::FormattedSet>,
    temporal_context: Option<&crate::Text>,
    category_selection: Option<&crate::coordinates::CategoryLabelSelection>,
) -> Result<()> {
    if major_labels && !ticks.is_empty() {
        if let Some(set) = numeric {
            set.admit_explanation(theme, &theme.typography.axes.tick_label)?;
        }
        if !explicit_ticks {
            let tick_role = theme.tick_text_appearance(side);
            let environment = theme.text.prepared_font_environment()?;
            for (index, tick) in ticks.iter().enumerate() {
                crate::operation::check()?;
                if category_selection
                    .is_some_and(|selection| !selection.includes(index, ticks.len()))
                {
                    continue;
                }
                if tick.suppressed() {
                    continue;
                }
                if tick.label.needs_prose() || tick.label.get_style().is_some() {
                    theme.text.admit_explanation(&tick.label, tick_role.theme)?;
                } else {
                    environment
                        .admit_text(
                            tick_role.theme.get_stack(),
                            tick_role.theme.get_weight().into(),
                            tick.label.as_str(),
                            None,
                        )
                        .map_err(Error::from)?;
                }
            }
        }
    }
    if major_labels {
        if let Some(context) = temporal_context {
            let tick_role = theme.tick_text_appearance(side);
            if context.needs_prose() || context.get_style().is_some() {
                theme.text.admit_explanation(context, tick_role.theme)?;
            } else {
                let environment = theme.text.prepared_font_environment()?;
                environment
                    .admit_text(
                        tick_role.theme.get_stack(),
                        tick_role.theme.get_weight().into(),
                        context.as_str(),
                        None,
                    )
                    .map_err(Error::from)?;
            }
        }
    }
    if labels && !minor_ticks.is_empty() {
        if let Some(set) = minor_numeric {
            set.admit_explanation(theme, &theme.typography.axes.tick_label)?;
        }
        if minor_ticks.iter().any(|tick| !tick.label.is_empty()) {
            let tick_role = theme.tick_text_appearance(side);
            let environment = theme.text.prepared_font_environment()?;
            for minor in minor_ticks {
                crate::operation::check()?;
                if !minor.label.is_empty() {
                    environment
                        .admit_text(
                            tick_role.theme.get_stack(),
                            tick_role.theme.get_weight().into(),
                            &minor.label,
                            None,
                        )
                        .map_err(Error::from)?;
                }
            }
        }
    }
    Ok(())
}

impl AxisPanelPlan {
    fn new(
        edge: Edge,
        reference: AxisRef,
        panel: PixelRect,
        style: Option<LineStyle>,
        axis: FrozenAxisPlan,
        tick_picking: Option<picking::AxisTickPickData>,
    ) -> Result<Self> {
        let x = if edge == Edge::Right {
            panel.x1
        } else {
            panel.x0
        };
        let y = if edge == Edge::Top {
            panel.y1
        } else {
            panel.y0
        };
        let spine = [
            Point2D::new(x, y),
            if edge.is_horizontal() {
                Point2D::new(panel.x1, y)
            } else {
                Point2D::new(x, panel.y1)
            },
        ];
        let mut geometry = GeometrySnapshot::new();
        if let Some(stroke) = &style {
            geometry.line(&spine, stroke, None)?;
        }
        Ok(Self {
            edge,
            reference,
            spine,
            spine_ink: geometry.bounds().iter().copied().reduce(GeometryBox::union),
            style,
            axis,
            tick_picking,
        })
    }
}

impl FrozenAxisPlan {
    // Reverse the outward normal, not the text or the source order.
    // Translate the entire fitted footprint including its local paint clip.
    fn opposite(&mut self, panel: PixelRect, horizontal: bool) -> Result<()> {
        let sum = if horizontal {
            panel.y0 + panel.y1
        } else {
            panel.x0 + panel.x1
        };
        for point in self
            .ticks
            .iter_mut()
            .map(|t| &mut t.segment)
            .chain(self.minor_ticks.iter_mut().map(|t| &mut t.1))
            .chain(&mut self.break_marks)
            .flatten()
        {
            if horizontal {
                point.y = sum - point.y;
            } else {
                point.x = sum - point.x;
            }
        }
        for (plan, placement) in self
            .ticks
            .iter_mut()
            .filter_map(|t| t.label.as_mut())
            .chain(self.minor_ticks.iter_mut().filter_map(|t| t.2.as_mut()))
            .chain(&mut self.title)
            .chain(&mut self.temporal_context)
            .chain(self.explanations.iter_mut().map(|t| &mut t.1))
        {
            let bounds = crate::layout::text::placement::footprint(*placement, plan)?;
            let text = PlacedText {
                plan: plan.clone(),
                placement: *placement,
            };
            let moved = if horizontal {
                text.shifted(0., sum - bounds.y1 - bounds.y0)
            } else {
                text.shifted(sum - bounds.x1 - bounds.x0, 0.)
            };
            *plan = moved.plan;
            *placement = moved.placement;
        }
        Ok(())
    }
}

impl AxisPanelPlan {
    pub(crate) fn spine(&self) -> PixelRect {
        let [a, b] = self.spine;
        PixelRect::new(a.x, b.x, a.y, b.y)
    }

    pub(crate) fn spine_ink(&self) -> Option<PixelRect> {
        self.spine_ink
            .map(|b| PixelRect::new(b.left, b.right, b.bottom, b.top))
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        if let Some(style) = &self.style {
            backend.draw_line(&self.spine, style)?;
        }
        self.axis.draw(&self.reference, backend)
    }

    /// Only the final Canvas assignment has a canonical anchor and emits tick pick owners.
    pub(crate) fn draw_panel(
        &self,
        backend: &mut dyn Backend,
        panel: &PanelPath,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<()> {
        let Some(picking) = picking else {
            return self.draw(backend);
        };
        let data = self.tick_picking.as_ref().ok_or_else(|| {
            Error::Render("independent axis picking metadata missing during capture".into())
        })?;
        if let Some(style) = &self.style {
            backend.draw_line(&self.spine, style)?;
        }
        let mut emitter = TickOwnerEmitter::new(panel, &self.reference, data, picking);
        self.axis
            .draw_with_ticks(&self.reference, backend, Some(&mut emitter))
    }

    pub(crate) fn requirements(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<[f64; 4]> {
        let (start, end, out) = (
            self.axis.start_overhang,
            self.axis.end_overhang,
            self.axis.gutter,
        );
        let mut bands = match self.edge {
            Edge::Bottom => [start, end, out, 0.],
            Edge::Top => [start, end, 0., out],
            Edge::Left => [out, 0., start, end],
            Edge::Right => [0., out, start, end],
        };
        let mut geometry = GeometrySnapshot::new();
        geometry.record(self.spine_ink, None)?;
        self.axis.geometry(&mut geometry)?;
        let spine = self.spine();
        round.observe_box(spine)?;
        self.axis.observe_feedback(round)?;
        geometry.observe_feedback(round)?;
        for ink in geometry.bounds() {
            for (band, value) in bands.iter_mut().zip([
                spine.x0 - ink.left,
                ink.right - spine.x1,
                spine.y0 - ink.bottom,
                ink.top - spine.y1,
            ]) {
                *band = band.max(value);
            }
        }
        Ok(bands)
    }

    /// Reject a frozen borrowed axis whose visible major/minor labels overlap
    /// along the axis direction in the assigned span.
    pub(super) fn validate_borrowed_label_spacing(
        &self,
        scope: &FitScope,
    ) -> std::result::Result<(), PlanError> {
        let horizontal = self.edge.is_horizontal();
        let count = self
            .axis
            .ticks
            .len()
            .checked_add(self.axis.minor_ticks.len())
            .ok_or_else(|| Error::Render("axis label spacing count overflow".into()))?;
        let mut intervals: Vec<(f64, f64)> = Vec::new();
        crate::data::source::reserve_source(&mut intervals, count)?;
        for tick in &self.axis.ticks {
            if let Some((plan, placement)) = &tick.label {
                let bounds = crate::layout::text::placement::footprint(*placement, plan)?;
                let (low, high) = if horizontal {
                    (bounds.x0, bounds.x1)
                } else {
                    (bounds.y0, bounds.y1)
                };
                intervals.push((low, high));
            }
        }
        for (_, _, label) in &self.axis.minor_ticks {
            if let Some((plan, placement)) = label {
                let bounds = crate::layout::text::placement::footprint(*placement, plan)?;
                let (low, high) = if horizontal {
                    (bounds.x0, bounds.x1)
                } else {
                    (bounds.y0, bounds.y1)
                };
                intervals.push((low, high));
            }
        }
        intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
        if intervals.windows(2).any(|pair| pair[1].0 < pair[0].1) {
            let axis = if horizontal { "x" } else { "y" };
            return Err(scope
                .failure(
                    FitKind::Tick,
                    format!("{axis}-axis tick labels overlap within the assigned span"),
                )
                .into());
        }
        Ok(())
    }
}
