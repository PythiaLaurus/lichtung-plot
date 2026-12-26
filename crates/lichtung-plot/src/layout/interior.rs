//! Closed interior boundary. All families consume prepared semantics and
//! selected payloads. Parent composition adapters remain separately classified.
//! Native coordinate axes and frames share one orientation-aware producer.

use crate::builder::PlotDescription;
use crate::layout::kernel::{FeedbackKind, FeedbackRequestId, FeedbackRound};
use crate::layout::ComponentAddress;
use crate::spec::PlotKind;
use crate::Error;

pub(crate) mod coordinate;
pub(crate) mod guide;
pub(crate) mod preference;
pub(crate) mod sizing;
pub(crate) mod tracks;

/// Required categorical pitch for actual outward ink and its available local room.
pub(crate) fn ink_pitch(ink: f64, room: f64) -> Result<f64, Error> {
    if ink <= 0.0 {
        return Ok(0.0);
    }
    if room <= 0.0 {
        return Err(Error::Render(
            "mark ink has no containing category room".into(),
        ));
    }
    let pitch = ink / room;
    if pitch.is_finite() {
        Ok(pitch)
    } else {
        Err(Error::Render(
            "mark containing pitch exceeds spatial range".into(),
        ))
    }
}

macro_rules! interior_routes {
    ($($class:ident { $($kind:ident),+ $(,)? }),+ $(,)?) => {
        $(#[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $class { $($kind),+ })+

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum InteriorRoute { $($class($class)),+ }

        impl InteriorRoute {
            pub(crate) const fn classify(kind: PlotKind) -> Self {
                match kind {
                    $($(PlotKind::$kind => Self::$class($class::$kind),)+)+
                }
            }

            pub(crate) const fn kind(self) -> PlotKind {
                match self {
                    $($(Self::$class($class::$kind) => PlotKind::$kind,)+)+
                }
            }
        }
    };
}

interior_routes! {
    StandardCoordinate { Scatter, Strip, Line, PartialDependence, SummaryLine, Step, Stairs, Trajectory, LinePath, Stem, Errorbar, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, DataEllipse, CovarianceEllipse, Ohlc, Stackplot, Horizon, Area, Ribbon, FillBetween, Qq, Regression },
    OneCategoricalAxis { PointInterval, Coefficient, Forest, Dumbbell, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline, Raincloud, Interaction },
    SpecializedGrid { Heatmap, ConfusionMatrix, CalendarHeatmap, Matrix, Marginal, Beeswarm, Waffle, Waterfall, StageFunnel, Euler, Upset, Indicator, Drawing, Table },
}

impl InteriorRoute {
    /// These producers own their tracks but measure a single native axis pair.
    pub(crate) const fn supports_primary_axis_components(self) -> bool {
        self.supports_secondary_axis_components()
            || matches!(
                self,
                Self::SpecializedGrid(SpecializedGrid::Heatmap | SpecializedGrid::ConfusionMatrix)
            )
    }

    pub(crate) const fn supports_secondary_axis_components(self) -> bool {
        self.is_coordinate()
            || matches!(
                self,
                Self::SpecializedGrid(
                    SpecializedGrid::Beeswarm
                        | SpecializedGrid::Waterfall
                        | SpecializedGrid::StageFunnel
                        | SpecializedGrid::Drawing
                )
            )
    }

    pub(crate) const fn is_coordinate(self) -> bool {
        matches!(
            self,
            Self::StandardCoordinate(_) | Self::OneCategoricalAxis(_)
        )
    }

    pub(crate) fn validate(self, plot: &crate::builder::PlotDescription) -> Result<(), Error> {
        if self.kind() != plot.kind() {
            return Err(Error::Data(
                format!(
                    "interior route {:?} does not match prepared plot {:?}",
                    self.kind(),
                    plot.kind()
                )
                .into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) struct MeasuredCoordinateMarks {
    pub(crate) marks: std::sync::Arc<SelectedMarkPlan>,
    pub(crate) significance: Option<crate::significance::SignificancePlan>,
    pub(crate) deferred_annotation_text: Vec<crate::layout::DeferredAnnotationTextPlan>,
    pub(crate) numeric_presentation:
        Option<std::sync::Arc<crate::numeric::set::NumericPresentation>>,
}

impl MeasuredCoordinateMarks {
    pub(crate) fn new(marks: std::sync::Arc<SelectedMarkPlan>) -> Self {
        Self {
            marks,
            significance: None,
            deferred_annotation_text: Vec::new(),
            numeric_presentation: None,
        }
    }
}

pub(crate) fn measure(
    context: &crate::spec::PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<crate::spec::PlotRenderResult, crate::layout::fit::PlanError> {
    let source = context.registered.source;
    match InteriorRoute::classify(source.kind()) {
        route @ (InteriorRoute::StandardCoordinate(_) | InteriorRoute::OneCategoricalAxis(_)) => {
            route.measure(source, context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Waffle) => {
            crate::plots::waffle::measure(context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Matrix) => {
            crate::plots::matrix::measure(source, context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Marginal) => {
            crate::plots::marginal::measure(source, context, request)
        }
        InteriorRoute::SpecializedGrid(
            SpecializedGrid::Heatmap | SpecializedGrid::ConfusionMatrix,
        ) => crate::plots::heatmap::measure(source, context, request),
        InteriorRoute::SpecializedGrid(SpecializedGrid::CalendarHeatmap) => {
            crate::plots::calendar_heatmap::measure(source, context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Beeswarm) => {
            crate::plots::beeswarm::measure(source, context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Waterfall) => {
            crate::plots::waterfall::measure(context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Euler) => {
            crate::plots::euler::measure(source, context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Upset) => {
            crate::plots::upset::measure(source, context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::StageFunnel) => {
            crate::plots::stage_funnel::measure(context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Indicator) => {
            crate::plots::indicator::measure(context, request)
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Table) => {
            unreachable!("tables have no scientific registration")
        }
        InteriorRoute::SpecializedGrid(SpecializedGrid::Drawing) => {
            crate::plots::drawing::measure(context, request)
        }
    }
}

pub(crate) fn measure_selected_interior(
    context: &crate::spec::PlotMeasureContext<'_, '_>,
    layout: &crate::layout::Layout,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let plot = context.registered.source;
    let placed;
    let layout =
        if let Some(projection) = context.registered.axes.mark_projection(&layout.projection) {
            placed = crate::layout::Layout {
                projection,
                x_axis: layout.x_axis.clone(),
                y_axis: layout.y_axis.clone(),
            };
            &placed
        } else {
            layout
        };
    match plot.kind() {
        PlotKind::Scatter | PlotKind::Strip => {
            crate::plots::scatter::measure_marks(plot, context, request, layout)
        }
        PlotKind::PartialDependence
        | PlotKind::Line
        | PlotKind::Step
        | PlotKind::Trajectory
        | PlotKind::LinePath => crate::plots::line::measure_marks(plot, context, request, layout),
        PlotKind::Stem => crate::plots::stem::measure_marks(plot, context, request, layout),
        PlotKind::Errorbar => crate::plots::errorbar::measure_marks(plot, context, request, layout),
        PlotKind::SummaryLine => {
            crate::plots::summary_line::measure_marks(context, request, layout)
        }
        PlotKind::Histogram => crate::plots::histogram::measure_marks(context, request, layout),
        PlotKind::Density => crate::plots::density::measure_marks(context, request, layout),
        PlotKind::Ecdf => crate::plots::ecdf::measure_marks(context, request, layout),
        PlotKind::Rugplot => crate::plots::rugplot::measure_marks(plot, context, request, layout),
        PlotKind::Eventplot => {
            crate::plots::eventplot::measure_marks(plot, context, request, layout)
        }
        PlotKind::Dotplot => crate::plots::dotplot::measure_marks(context, request, layout),
        PlotKind::Timeline => crate::plots::timeline::measure_marks(plot, context, request, layout),
        PlotKind::DataEllipse | PlotKind::CovarianceEllipse => {
            crate::plots::ellipse::measure_marks(plot, context, request, layout)
        }
        PlotKind::Ohlc => crate::plots::ohlc::measure_marks(plot, context, request, layout),
        PlotKind::Stackplot => {
            crate::plots::stackplot::measure_marks(plot, context, request, layout)
        }
        PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => {
            crate::plots::fills::measure_marks(plot, context, request, layout)
        }
        PlotKind::Stairs => crate::plots::stairs::measure_marks(context, request, layout),
        PlotKind::Qq => crate::plots::qq::measure_marks(plot, context, request, layout),
        PlotKind::Regression => {
            crate::plots::regression::measure_marks(plot, context, request, layout)
        }
        PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest => {
            crate::plots::interval_estimate::measure_marks(plot, context, request, layout)
        }
        PlotKind::Dumbbell => crate::plots::dumbbell::measure_marks(plot, context, request, layout),
        PlotKind::Bar | PlotKind::StackedBar => {
            crate::plots::bar::measure_marks(plot, context, request, layout)
        }
        PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar => {
            crate::plots::horizontal_bar::measure_marks(plot, context, request, layout)
        }
        PlotKind::Boxplot => crate::plots::boxplot::measure_marks(plot, context, request, layout),
        PlotKind::Boxenplot => {
            crate::plots::boxenplot::measure_marks(plot, context, request, layout)
        }
        PlotKind::Violin | PlotKind::Ridgeline | PlotKind::Raincloud => {
            crate::plots::violin::measure_marks(plot, context, request, layout)
        }
        PlotKind::Interaction => {
            crate::plots::interaction::measure_marks(plot, context, request, layout)
        }
        _ => unreachable!("coordinate route selected its own marks"),
    }
}

#[cfg(test)]
pub(crate) fn measure_for_test(
    factory: &crate::orchestrator::assignment::PlotMeasureAssignmentFactory<'_, '_>,
    panel: crate::layout::PixelRect,
    round: &FeedbackRound,
) -> Result<crate::spec::PlotRenderResult, crate::layout::fit::PlanError> {
    let entry = factory.assign(
        crate::orchestrator::assignment::PlotAllocationInputs::for_test(
            factory.root.measurement_size,
            panel,
            round,
            &factory.registered.scope.address,
        ),
        round,
        None,
    )?;
    crate::orchestrator::measure_plot(
        factory,
        entry,
        crate::decorations::legend::discrete::scoped::GuideConsumption {
            use_kind: crate::decorations::legend::discrete::scoped::GuideUse::Local,
            ..crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES
        },
        &crate::layout::fit::FitScope::root(),
    )
    .map(|(_, result)| result)
}

/// Composition support is independent of the child's interior route.
pub(crate) fn validate_facet_child(plot: &crate::builder::PlotDescription) -> Result<(), Error> {
    if matches!(
        plot.kind(),
        PlotKind::Waffle | PlotKind::Matrix | PlotKind::Marginal | PlotKind::Table
    ) {
        return Err(Error::Render(
            format!(
                "{:?} manages its own panels and cannot be nested in generic faceting",
                plot.kind()
            )
            .into(),
        ));
    }
    Ok(())
}

pub(crate) fn intrinsic_body_minimum(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    domains: crate::builder::RootFrameDomainInput<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let ranges = match domains {
        crate::builder::RootFrameDomainInput::Prepared => None,
        crate::builder::RootFrameDomainInput::Selected(assignment) => assignment.ranges(),
    };
    intrinsic_body_minimum_for_ranges(registered, intrinsic, operation, request, ranges)
}

pub(crate) fn intrinsic_body_minimum_for_ranges(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    request: &crate::text::TextRequestContext<'_, '_>,
    ranges: Option<[(f64, f64); 2]>,
) -> Result<(f64, f64), Error> {
    registered.source.intrinsic_body_minimum(
        Some(registered),
        intrinsic,
        operation,
        request,
        ranges,
    )
}

impl PlotDescription {
    fn intrinsic_axes_minimum(
        &self,
        registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
        intrinsic: &crate::orchestrator::root::PlotIntrinsics,
        operation: &crate::font::canonical::OperationContext,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64), Error> {
        if InteriorRoute::classify(self.kind()).is_coordinate() {
            let axes = crate::orchestrator::root::coordinate_intrinsic(
                intrinsic,
                &crate::orchestrator::root::intrinsic_inputs(registered, theme, operation)?,
            )?;
            return Ok(
                axes.minimum(crate::orchestrator::registration::axis_tick_labels_visible(
                    registered, 1,
                )),
            );
        }
        // Beeswarm, Waterfall and Marginal include their cached coordinate
        // intrinsics in the specialized mark minimum below.
        if matches!(
            self.kind(),
            PlotKind::Drawing
                | PlotKind::Heatmap
                | PlotKind::ConfusionMatrix
                | PlotKind::CalendarHeatmap
                | PlotKind::Matrix
        ) {
            if let Some(registered) = registered {
                return coordinate::title_minima(registered, theme);
            }
        }
        Ok((1.0 / 1024.0, 1.0 / 1024.0))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive per-family intrinsic minimum dispatch"
    )]
    fn intrinsic_body_minimum(
        &self,
        registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
        intrinsic: &crate::orchestrator::root::PlotIntrinsics,
        operation: &crate::font::canonical::OperationContext,
        theme: &crate::text::TextRequestContext<'_, '_>,
        ranges: Option<[(f64, f64); 2]>,
    ) -> Result<(f64, f64), Error> {
        let minimum = self.intrinsic_axes_minimum(registered, intrinsic, operation, theme)?;
        let mark = match self.kind() {
            PlotKind::Waffle => Some((48., 48.)),
            PlotKind::Table => return Err(Error::Data("Table has no scientific marks".into())),
            PlotKind::Scatter | PlotKind::Strip => Some(
                crate::plots::scatter::intrinsic_body_minimum(self, registered, theme)?,
            ),
            PlotKind::Stackplot => None,
            PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => Some(
                crate::plots::fills::intrinsic_body_minimum(self, registered, theme)?,
            ),
            PlotKind::Qq => Some(crate::plots::qq::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::Regression => Some(crate::plots::regression::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::PartialDependence
            | PlotKind::Line
            | PlotKind::Step
            | PlotKind::Trajectory
            | PlotKind::LinePath => Some(crate::plots::line::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::Stem => Some(crate::plots::stem::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::Errorbar => Some(crate::plots::errorbar::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::SummaryLine => Some(crate::plots::summary_line::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Density => Some(crate::plots::density::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Ecdf => Some(crate::plots::ecdf::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Rugplot => Some(crate::plots::rugplot::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Eventplot => Some(crate::plots::eventplot::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Dotplot => Some(crate::plots::dotplot::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Timeline => Some(crate::plots::timeline::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::DataEllipse | PlotKind::CovarianceEllipse => Some((4., 4.)),
            PlotKind::Ohlc => Some(crate::plots::ohlc::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Stairs => Some(crate::plots::stairs::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Histogram => Some(crate::plots::histogram::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest => Some(
                crate::plots::interval_estimate::intrinsic_body_minimum(registered, theme)?,
            ),
            PlotKind::Dumbbell => Some(crate::plots::dumbbell::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::Bar
            | PlotKind::StackedBar
            | PlotKind::HorizontalBar
            | PlotKind::StackedHorizontalBar => Some(
                crate::plots::bar_data::intrinsic_body_minimum(self, registered, theme)?,
            ),
            PlotKind::Boxplot => Some(crate::plots::boxplot::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::Boxenplot => Some(crate::plots::boxenplot::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::Raincloud if self.raincloud_geometry_input().is_some() => Some(
                crate::plots::violin::precomputed::intrinsic_body_minimum(self, registered, theme)?,
            ),
            PlotKind::Violin | PlotKind::Ridgeline | PlotKind::Raincloud => Some(
                crate::plots::violin::intrinsic_body_minimum(self, registered, theme)?,
            ),
            PlotKind::Interaction => Some(crate::plots::interaction::intrinsic_body_minimum(
                self, registered, theme,
            )?),
            PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
                Some(crate::plots::heatmap::intrinsic_body_minimum(
                    registered, intrinsic, operation, theme,
                )?)
            }
            PlotKind::CalendarHeatmap => Some(
                crate::plots::calendar_heatmap::intrinsic_body_minimum(registered, theme)?,
            ),
            PlotKind::Beeswarm => Some(crate::plots::beeswarm::intrinsic_body_minimum(
                self, registered, intrinsic, operation, theme,
            )?),
            PlotKind::Waterfall => Some(crate::plots::waterfall::intrinsic_body_minimum(
                self, registered, intrinsic, operation, theme, ranges,
            )?),
            PlotKind::Euler => Some((180., 160.)),
            PlotKind::Upset => Some(crate::plots::upset::intrinsic_body_minimum(
                self, registered, theme,
            )),
            PlotKind::StageFunnel => Some(crate::plots::stage_funnel::intrinsic_body_minimum(
                self, registered, intrinsic, operation, theme, ranges,
            )?),
            PlotKind::Indicator => Some(crate::plots::indicator::intrinsic_body_minimum(
                registered, theme,
            )?),
            PlotKind::Drawing => Some(crate::plots::drawing::intrinsic_body_minimum()),
            PlotKind::Marginal => Some(crate::plots::marginal::intrinsic_body_minimum(
                self, registered, intrinsic, operation, theme,
            )?),
            PlotKind::Matrix => Some(crate::plots::matrix::intrinsic_body_minimum(
                self, registered, operation, theme,
            )?),
        };
        Ok(mark.map_or(minimum, |(width, height)| {
            (minimum.0.max(width), minimum.1.max(height))
        }))
    }
}

/// Shared domain consequence, submitted by its actual producer to the parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClearanceAxis {
    X,
    Y,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DomainExpansion {
    pub(crate) axis: ClearanceAxis,
    pub(crate) limits: (f64, f64),
}

impl DomainExpansion {
    pub(crate) fn submit(
        self,
        round: &mut FeedbackRound,
        source: &ComponentAddress,
        target: &ComponentAddress,
    ) -> Result<Option<FeedbackRequestId>, Error> {
        let kind = match self.axis {
            ClearanceAxis::X => FeedbackKind::AutomaticDomainX,
            ClearanceAxis::Y => FeedbackKind::AutomaticDomainY,
        };
        round.request_domain(source, target, kind, self.limits)
    }
}

/// One automatic data-axis request for the canonical painted extent of an
/// extreme source mark. Exact data windows do not call this producer.
pub(crate) fn automatic_mark_ink_domain(
    axis: ClearanceAxis,
    source: (f64, f64),
    current: (f64, f64),
    pixels: (f64, f64),
    projected: (f64, f64),
    ink: (f64, f64),
    scope: &crate::layout::fit::FitScope,
) -> Result<Option<DomainExpansion>, crate::layout::fit::PlanError> {
    use crate::layout::fit::FitKind;
    if !source.0.is_finite()
        || !source.1.is_finite()
        || !projected.0.is_finite()
        || !projected.1.is_finite()
    {
        return Err(
            Error::Render("automatic mark ink source/projection must be finite".into()).into(),
        );
    }
    let quantum = 1.0 / 1024.0;
    let left = (-ink.0).max(0.0) + 2.0 * quantum;
    let right = ink.1.max(0.0) + 2.0 * quantum;
    if projected.0 + ink.0 >= pixels.0 + quantum && projected.1 + ink.1 <= pixels.1 - quantum {
        return Ok(None);
    }
    let available = pixels.1 - pixels.0 - left - right;
    if !available.is_finite() || available <= 0.0 {
        return Err(scope
            .failure(
                FitKind::TrackOrResidual,
                "automatic mark ink leaves no representable data span in its assigned panel",
            )
            .into());
    }
    let scale = source
        .0
        .abs()
        .max(source.1.abs())
        .max(current.0.abs())
        .max(current.1.abs())
        .max(1.0);
    // A facet can own only a narrow subset of a shared numeric domain. Use
    // the whole assigned domain span when it is wider than local source data;
    // padding against the local span alone could never move an edge already
    // extended by a sibling.
    let span =
        ((source.1 / scale) - (source.0 / scale)).max((current.1 / scale) - (current.0 / scale));
    if !span.is_finite() || span <= 0.0 {
        return Err(scope
            .failure(
                FitKind::SpecializedGeometry,
                "automatic mark ink source span is unrepresentable",
            )
            .into());
    }
    let lower = ((source.0 / scale) - span * left / available) * scale;
    let upper = ((source.1 / scale) + span * right / available) * scale;
    if !lower.is_finite() || !upper.is_finite() {
        return Err(scope
            .failure(
                FitKind::SpecializedGeometry,
                "automatic mark ink cannot obtain a finite data domain",
            )
            .into());
    }
    let limits = (current.0.min(lower), current.1.max(upper));
    if limits == current {
        return Err(scope
            .failure(
                FitKind::SpecializedGeometry,
                "automatic mark ink cannot extend this representable data domain",
            )
            .into());
    }
    Ok(Some(DomainExpansion { axis, limits }))
}

/// Use a single admitted extrema projection for both automatically owned
/// numeric axes. A categorical axis is excluded by the caller's semantic mask.
pub(crate) fn automatic_mark_ink_expansions(
    source: [(f64, f64); 2],
    projection: &crate::layout::Projection,
    bounds: crate::render::geometry::GeometryBox,
    automatic: [bool; 2],

    scope: &crate::layout::fit::FitScope,
) -> Result<[Option<DomainExpansion>; 2], crate::layout::fit::PlanError> {
    ink_expansions(
        source,
        projection,
        bounds,
        automatic,
        InkSpace::Relative,
        scope,
    )
}

/// An already selected polygon/line has exact canonical *absolute* ink. Relate
/// that ink to the retained scientific extrema before requesting a new domain;
/// clipping the candidate first would erase the missing outward region.
pub(crate) fn automatic_absolute_ink_expansions(
    source: [(f64, f64); 2],
    projection: &crate::layout::Projection,
    bounds: crate::render::geometry::GeometryBox,
    automatic: [bool; 2],

    scope: &crate::layout::fit::FitScope,
) -> Result<[Option<DomainExpansion>; 2], crate::layout::fit::PlanError> {
    ink_expansions(
        source,
        projection,
        bounds,
        automatic,
        InkSpace::Absolute,
        scope,
    )
}

#[derive(Clone, Copy)]
enum InkSpace {
    Relative,
    Absolute,
}

fn ink_expansions(
    source: [(f64, f64); 2],
    projection: &crate::layout::Projection,
    bounds: crate::render::geometry::GeometryBox,
    automatic: [bool; 2],
    space: InkSpace,
    scope: &crate::layout::fit::FitScope,
) -> Result<[Option<DomainExpansion>; 2], crate::layout::fit::PlanError> {
    use crate::layout::AxisSide;
    let mut expansions = [None; 2];
    if !automatic.into_iter().any(|axis| axis) || projection.has_custom_coordinates() {
        return Ok(expansions);
    }
    // Pixel distances are proportional to scaled coordinates. Reuse the
    // projected operands, including those of user-defined scale functions.
    let (low, start) = projection.project_physical_with_scaled(source[0].0, source[1].0);
    let (high, end) = projection.project_physical_with_scaled(source[0].1, source[1].1);
    let panel = projection.panel_box();
    let reversed = [projection.x_reversed(), projection.y_reversed()];
    for (index, (axis, side, pixels, raw, scaled, ink)) in [
        (
            ClearanceAxis::X,
            AxisSide::Bottom,
            (panel.x0, panel.x1),
            (low.0, high.0),
            (start.0, end.0),
            (bounds.left, bounds.right),
        ),
        (
            ClearanceAxis::Y,
            AxisSide::Left,
            (panel.y0, panel.y1),
            (low.1, high.1),
            (start.1, end.1),
            (bounds.bottom, bounds.top),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if !automatic[index] {
            continue;
        }
        let reverse = reversed[index] || raw.0 > raw.1;
        let projected = if reverse {
            (pixels.0 + pixels.1 - raw.0, pixels.0 + pixels.1 - raw.1)
        } else {
            raw
        };
        let painted = match (space, reverse) {
            (InkSpace::Relative, false) => ink,
            (InkSpace::Relative, true) => (-ink.1, -ink.0),
            (InkSpace::Absolute, false) => (ink.0 - raw.0, ink.1 - raw.1),
            (InkSpace::Absolute, true) => (raw.0 - ink.1, raw.1 - ink.0),
        };
        let mapping = projection.axis_mapping(side);
        let extrema = scaled.0.zip(scaled.1).ok_or_else(|| {
            Error::Render("automatic mark ink source/projection must be finite".into())
        })?;
        let current = mapping.scaled_range;
        let Some(mut request) =
            automatic_mark_ink_domain(axis, extrema, current, pixels, projected, painted, scope)?
        else {
            continue;
        };
        // Feedback is in the input coordinates of the projection. Preserve
        // an untouched bound exactly, without an inverse round trip.
        if mapping.scale.is_nonlinear() {
            let original = [projection.x_range(), projection.y_range()][index];
            let (lo, hi) = request.limits;
            request.limits = (
                if lo < current.0 {
                    mapping.scale.inverse(lo)?.min(original.0)
                } else {
                    original.0
                },
                if hi > current.1 {
                    mapping.scale.inverse(hi)?.max(original.1)
                } else {
                    original.1
                },
            );
        }
        expansions[index] = Some(request);
    }
    Ok(expansions)
}

pub(crate) fn merge_mark_domain_expansions(
    mut existing: [Option<DomainExpansion>; 2],
    additional: [Option<DomainExpansion>; 2],
) -> [Option<DomainExpansion>; 2] {
    for (target, candidate) in existing.iter_mut().zip(additional) {
        if let Some(candidate) = candidate {
            *target = Some(target.map_or(candidate, |current| DomainExpansion {
                axis: current.axis,
                limits: (
                    current.limits.0.min(candidate.limits.0),
                    current.limits.1.max(candidate.limits.1),
                ),
            }));
        }
    }
    existing
}

/// One selected immutable mark scene and its canonical painted geometry.
#[derive(Debug)]
pub(crate) struct SelectedMarkPlan {
    pub(crate) payload: MarkPayload,
    pub(crate) geometry: crate::render::geometry::GeometrySnapshot,
}

#[derive(Debug)]
pub(crate) enum MarkPayload {
    Drawing(crate::plots::drawing::DrawingPayload),
    Indicator(crate::plots::indicator::IndicatorPayload),
    Waffle(crate::plots::waffle::WafflePayload),
    Waterfall(crate::plots::waterfall::WaterfallPayload),
    Euler(crate::plots::euler::EulerPayload),
    Upset(crate::plots::upset::UpsetPayload),
    StageFunnel(crate::plots::stage_funnel::StageFunnelPayload),
    Beeswarm(crate::plots::beeswarm::BeeswarmPayload),
    Matrix(crate::plots::matrix::MatrixPayload),
    Marginal(crate::plots::marginal::MarginalPayload),
    Heatmap(crate::plots::heatmap::HeatmapPayload),
    CalendarHeatmap(crate::plots::calendar_heatmap::CalendarHeatmapPayload),
    Interaction(crate::plots::interaction::InteractionPayload),
    Distribution(crate::plots::categorical_distribution::DistributionPayload),
    Bars(crate::plots::bar_data::BarPayload),
    Estimate(crate::plots::interval_estimate::EstimatePayload),
    Dumbbell(crate::plots::dumbbell::DumbbellPayload),
    Scatter(crate::plots::scatter::ScatterPayload),
    Line(crate::plots::line::LinePayload),
    Stem(crate::plots::stem::StemPayload),
    Errorbar(crate::plots::errorbar::ErrorbarPayload),
    SummaryLine(crate::plots::summary_line::SummaryLinePayload),
    Histogram(crate::plots::histogram::HistogramPayload),
    Density(crate::plots::density::DensityPayload),
    Ecdf(crate::plots::ecdf::EcdfPayload),
    Dotplot(crate::plots::dotplot::DotplotPayload),
    Ticks(crate::plots::ticks::TickPayload),
    Timeline(crate::plots::timeline::TimelinePayload),
    Ellipse(crate::plots::ellipse::EllipsePayload),
    Ohlc(crate::plots::ohlc::OhlcPayload),
    Stackplot(crate::plots::stackplot::StackPayload),
    Fills(crate::plots::fills::FillPayload),
    Stairs(crate::plots::stairs::StairsPayload),
    Qq(crate::plots::qq::QqPayload),
    Regression(crate::plots::regression::RegressionPayload),
}

impl MarkPayload {
    pub(crate) fn legend_draw(&self) -> Option<&crate::decorations::legend::LegendDrawPlan> {
        match self {
            Self::Matrix(payload) => payload.legend_draw(),
            Self::Heatmap(payload) => payload.legend_draw(),
            Self::CalendarHeatmap(payload) => payload.legend_draw(),
            Self::Beeswarm(payload) => payload.legend_draw(),
            _ => None,
        }
    }
}

impl SelectedMarkPlan {
    pub(crate) fn draw(
        &self,
        owner: &crate::layout::PanelPath,
        source: &PlotDescription,
        backend: &mut dyn crate::render::backend::Backend,
    ) -> Result<(), Error> {
        use crate::{elements::LayerSlot, layout::PaintRole, render::backend::with_paint};
        match &self.payload {
            MarkPayload::Line(payload) => return payload.draw(owner, source, backend),
            MarkPayload::Matrix(payload) => return payload.draw(owner, source, backend),
            MarkPayload::Marginal(payload) => return payload.draw(owner, source, backend),
            MarkPayload::Beeswarm(payload) => return payload.draw(owner, source, backend),
            MarkPayload::Heatmap(payload) => return payload.draw(owner, backend),
            MarkPayload::Euler(payload) => return payload.draw(owner, backend),
            MarkPayload::Upset(payload) => return payload.draw(owner, backend),
            MarkPayload::CalendarHeatmap(payload) => return payload.draw(owner, backend),
            _ => {}
        }
        let combined = matches!(self.payload, MarkPayload::Bars(_))
            && (!source.bar_point_layers().is_empty()
                || !source.significance_annotations().is_empty());
        let (role, layer) = if combined {
            (PaintRole::Body, None)
        } else {
            (PaintRole::Primary, Some(LayerSlot::Primary))
        };
        with_paint(backend, owner, role, layer, |backend| {
            self.draw_combined(source, backend)
        })
    }

    fn draw_combined(
        &self,
        source: &PlotDescription,
        backend: &mut dyn crate::render::backend::Backend,
    ) -> Result<(), Error> {
        match &self.payload {
            MarkPayload::Drawing(payload) => payload.draw(backend),
            MarkPayload::Euler(_) | MarkPayload::Upset(_) => {
                unreachable!("UpSet draws directly in SelectedMarkPlan::draw")
            }
            MarkPayload::Indicator(payload) => payload.draw(backend),
            MarkPayload::Waffle(payload) => payload.draw(backend),
            MarkPayload::Waterfall(payload) => payload.draw(source, backend),
            MarkPayload::StageFunnel(payload) => payload.draw(source, backend),
            MarkPayload::Interaction(payload) => payload.draw(backend),
            MarkPayload::Distribution(payload) => payload.draw(backend),
            MarkPayload::Bars(payload) => payload.draw(source, backend),
            MarkPayload::Estimate(payload) => payload.draw(backend),
            MarkPayload::Dumbbell(payload) => payload.draw(backend),
            MarkPayload::Scatter(payload) => payload.draw(backend),
            MarkPayload::Stem(payload) => payload.draw(backend),
            MarkPayload::Errorbar(payload) => payload.draw(backend),
            MarkPayload::Histogram(payload) => payload.draw(backend),
            MarkPayload::Density(payload) => payload.draw(backend),
            MarkPayload::Ecdf(payload) => payload.draw(backend),
            MarkPayload::Dotplot(payload) => payload.draw(backend),
            MarkPayload::Ticks(payload) => payload.draw(backend),
            MarkPayload::Timeline(payload) => payload.draw(backend),
            MarkPayload::Ellipse(payload) => payload.draw(backend),
            MarkPayload::Ohlc(payload) => payload.draw(backend),
            MarkPayload::Stackplot(payload) => payload.draw(backend),
            MarkPayload::Fills(payload) => payload.draw(backend),
            MarkPayload::Stairs(payload) => payload.draw(backend),
            MarkPayload::SummaryLine(payload) => payload.draw(backend),
            MarkPayload::Qq(payload) => payload.draw(backend),
            MarkPayload::Regression(payload) => payload.draw(backend),
            MarkPayload::Line(_)
            | MarkPayload::Matrix(_)
            | MarkPayload::Marginal(_)
            | MarkPayload::Beeswarm(_)
            | MarkPayload::Heatmap(_)
            | MarkPayload::CalendarHeatmap(_) => {
                unreachable!("individually captured mark batches")
            }
        }
    }
}

/// Selected guide and panel-text operands with frozen annotation geometry.
#[derive(Debug)]
pub(crate) struct SelectedAnnotationPlan {
    pub(crate) extras:
        Option<std::sync::Arc<crate::orchestrator::coordinates_extras::CoordinateExtrasSnapshot>>,
    pub(crate) authored:
        Option<std::sync::Arc<crate::orchestrator::elements_draw::AuthoredElementsSnapshot>>,
    pub(crate) panel_layer: Option<String>,
    pub(crate) auto_tag: Option<Box<crate::render::backend::PlacedText>>,
    pub(crate) panel_clip: crate::layout::PixelRect,
    pub(crate) text: Vec<crate::orchestrator::elements_draw::panel_annotation::Command>,
    pub(crate) geometry: crate::render::geometry::GeometrySnapshot,
    pub(crate) explanation: Option<crate::numeric::values::ValueExplanation>,
}

impl SelectedAnnotationPlan {
    pub(crate) fn draw_after(
        &self,
        backend: &mut dyn crate::render::backend::Backend,
    ) -> Result<(), Error> {
        use crate::orchestrator::elements_draw::replay_added_ops;
        use crate::{numeric::values::ValueExplanation, text::target::LayoutTextSlot};
        // Only trailing notes follow the value explanation. Notes moved among
        // the scientific layers paint at their actual sibling positions.
        let items = self
            .authored
            .as_ref()
            .map_or(&[][..], |a| a.after_primary.as_slice());
        let split = items
            .iter()
            .rposition(|op| !op.is_note())
            .map_or(0, |i| i + 1);
        let (layers, notes) = items.split_at(split);
        replay_added_ops(layers, backend, self)?;
        if let Some(extras) = &self.extras {
            extras.draw_decorations(backend)?;
        }
        match &self.explanation {
            Some(ValueExplanation::Placed(text)) => backend.draw_layout_text(
                LayoutTextSlot::ValueExplanation,
                text.placement,
                &text.plan,
            )?,
            Some(ValueExplanation::Hidden(size)) => {
                backend.hidden_layout_text(LayoutTextSlot::ValueExplanation, *size)?;
            }
            None => {}
        }
        if !notes.is_empty() {
            let layer = self.panel_layer.as_deref().expect("selected panel notes");
            crate::render::backend::with_layer(backend, layer, |backend| {
                replay_added_ops(notes, backend, self)
            })?;
        }
        if let Some(tag) = &self.auto_tag {
            backend.draw_planned_text(tag.placement, &tag.plan)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod automatic_ink_tests {
    use super::{automatic_mark_ink_domain, ClearanceAxis};
    use crate::layout::fit::{FitKind, PlanError, ROOT_SCOPE};

    #[test]
    fn nonlinear_clearance_uses_scaled_distances_and_returns_raw_limits() -> crate::Result<()> {
        use crate::coordinates::{Aspect, AxisScale};
        use crate::layout::Projection;
        use crate::render::geometry::GeometryBox;
        let project = |range| {
            Projection::new(range, (0., 1.), (0., 100., 0., 100.)).with_axis_transforms(
                AxisScale::Log10,
                AxisScale::Linear,
                true,
                false,
                vec![],
                vec![],
                Aspect::Auto,
            )
        };
        let original = project((1., 100.))?;
        let source = [(1., 100.), (0., 1.)];
        // Reversed log axis: only the smallest observation overhangs.
        let ink = GeometryBox {
            left: 0.,
            right: 120.,
            bottom: 0.,
            top: 100.,
            weight: 1.,
        };
        let [Some(expanded), None] = super::automatic_absolute_ink_expansions(
            source,
            &original,
            ink,
            [true, false],
            &ROOT_SCOPE,
        )
        .unwrap() else {
            panic!("expected x clearance")
        };
        assert!(expanded.limits.0 > 0. && expanded.limits.0 < 1.);
        let padded = project(expanded.limits)?;
        assert!(padded.project(1., 0.).0 + 20. <= 100.);
        assert!(padded.project(100., 0.).0 >= 0.);
        Ok(())
    }

    #[test]
    fn painted_extremes_request_one_finite_monotonic_domain_per_automatic_axis() {
        let request = automatic_mark_ink_domain(
            ClearanceAxis::X,
            (0.0, 10.0),
            (-0.5, 10.5),
            (0.0, 100.0),
            (100.0 / 22.0, 100.0 * 21.0 / 22.0),
            (-20.0, 20.0),
            &ROOT_SCOPE,
        )
        .unwrap()
        .unwrap();
        assert!(request.limits.0 < -0.5 && request.limits.1 > 10.5);
        let project =
            |value: f64| (value - request.limits.0) / (request.limits.1 - request.limits.0) * 100.0;
        assert!(project(0.0) - 20.0 > 0.0);
        assert!(project(10.0) + 20.0 < 100.0);
        assert!(
            automatic_mark_ink_domain(
                ClearanceAxis::X,
                (0.0, 10.0),
                request.limits,
                (0.0, 100.0),
                (project(0.0), project(10.0)),
                (-20.0, 20.0),
                &ROOT_SCOPE,
            )
            .unwrap()
            .is_none(),
            "requested={:?} painted=[{}, {}]",
            request.limits,
            project(0.0) - 20.0,
            project(10.0) + 20.0
        );
        let miss = automatic_mark_ink_domain(
            ClearanceAxis::Y,
            (0.0, 10.0),
            (-0.5, 10.5),
            (0.0, 30.0),
            (0.0, 30.0),
            (-20.0, 20.0),
            &ROOT_SCOPE,
        )
        .unwrap_err();
        assert!(
            matches!(miss, PlanError::Fit(failure) if failure.reason.kind == FitKind::TrackOrResidual)
        );
        let extreme = automatic_mark_ink_domain(
            ClearanceAxis::X,
            (-f64::MAX, f64::MAX),
            (-f64::MAX, f64::MAX),
            (0.0, 100.0),
            (0.0, 100.0),
            (-4.0, 4.0),
            &ROOT_SCOPE,
        )
        .unwrap_err();
        assert!(
            matches!(extreme, PlanError::Fit(failure) if failure.reason.kind == FitKind::SpecializedGeometry)
        );
    }
}
