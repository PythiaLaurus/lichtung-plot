use crate::builder::PlotDescription;
use crate::layout::interior::InteriorRoute;
use crate::layout::AxisTick;
use crate::orchestrator::registration::{
    AxisSlot, AxisSourceWitness, AxisSpace, DisplayExtent, PreparedAxes, PreparedAxesOwner,
    PreparedAxisSource, PreparedCategorySource,
};
use crate::orchestrator::registration::{
    PlotRegistrationBuild, PlotRegistryBuilder, PreparedFamily, RowSelection, Scope,
};
use crate::orchestrator::root::PreparedComposition;
use crate::spec::{AxisScale, FacetScales, PlotKind};
use crate::Error;

/// One ordered category level retaining its exact original [`RawKey`] identity
/// and any source-owned display metadata (`captured`, authored alias, grid label).
#[derive(Debug, Clone)]
pub(crate) struct CategoryEntry {
    pub(crate) raw: String,
    pub(crate) key: crate::data::RawKey,
    pub(crate) source_display: Option<String>,
    pub(crate) from_host: bool,
}

pub(crate) fn push_unique_category(out: &mut Vec<CategoryEntry>, entry: CategoryEntry) {
    if !out.iter().any(|existing| existing.key == entry.key) {
        out.push(entry);
    }
}

pub(crate) fn category_metadata_for_source(
    source: &PlotDescription,
    is_x: bool,
    levels: &[String],
) -> (Vec<crate::data::RawKey>, Vec<Option<String>>) {
    let col = source.automatic_axis_category_values(source.kind(), is_x);
    let labels = source.get_labels();
    let mut keys = Vec::with_capacity(levels.len());
    let mut displays = Vec::with_capacity(levels.len());
    for raw in levels {
        let key = col
            .and_then(|c| c.key_for_level(raw))
            .or_else(|| labels.captured_identity(raw).map(|(k, _)| k.clone()))
            .unwrap_or_else(|| crate::data::RawKey::from(raw.as_str()));
        let display = labels.source_explicit_display(raw, &key).map(str::to_owned);
        keys.push(key);
        displays.push(display);
    }
    (keys, displays)
}

fn take_host_categories(source: PreparedCategorySource) -> Vec<CategoryEntry> {
    source
        .raw
        .into_iter()
        .zip(source.keys)
        .zip(source.source_displays)
        .map(|((raw, key), source_display)| CategoryEntry {
            raw,
            key,
            source_display,
            from_host: true,
        })
        .collect()
}

pub(crate) fn push_authored_axis_categories(
    host: &PlotDescription,
    vals: Option<&crate::data::AxisValues>,
    row_mask: Option<&[bool]>,
    out: &mut Vec<CategoryEntry>,
) {
    let Some(vals) = vals else {
        return;
    };
    let labels = host.get_labels();
    match vals {
        crate::data::AxisValues::Category(cat) => {
            for (i, v) in cat.iter().enumerate() {
                if row_mask.is_some_and(|m| !m.get(i).copied().unwrap_or(false)) {
                    continue;
                }
                if let Some(raw) = v {
                    let key = cat
                        .key_at(i)
                        .or_else(|| labels.captured_identity(raw).map(|(k, _)| k.clone()))
                        .unwrap_or_else(|| crate::data::RawKey::from(raw));
                    let source_display =
                        labels.source_explicit_display(raw, &key).map(str::to_owned);
                    push_unique_category(
                        out,
                        CategoryEntry {
                            raw: raw.to_owned(),
                            key,
                            source_display,
                            from_host: false,
                        },
                    );
                }
            }
        }
        crate::data::AxisValues::Keys(keys) => {
            for (i, v) in keys.iter().enumerate() {
                if row_mask.is_some_and(|m| !m.get(i).copied().unwrap_or(false)) {
                    continue;
                }
                if let Some(key) = v {
                    let raw = crate::labels::format_raw_key_display(key);
                    push_unique_category(
                        out,
                        CategoryEntry {
                            raw,
                            key: key.clone(),
                            source_display: None,
                            from_host: false,
                        },
                    );
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn push_prepared_overlay_categories(
    src_cats: &PreparedCategorySource,
    out: &mut Vec<CategoryEntry>,
) {
    for ((raw, key), source_display) in src_cats
        .raw
        .iter()
        .zip(&src_cats.keys)
        .zip(&src_cats.source_displays)
    {
        push_unique_category(
            out,
            CategoryEntry {
                raw: raw.clone(),
                key: key.clone(),
                source_display: source_display.clone(),
                from_host: false,
            },
        );
    }
}

/// Build-only seeds are consumed by the original policy and parent passes
/// before registration publication; no range helper or formatter runs here.
pub(crate) fn prepare_pair_axes(
    build: &PlotRegistrationBuild<'_>,
    ranges: [Option<(f64, f64)>; 2],
    categories: [Option<Vec<String>>; 2],
) -> Result<PreparedAxesOwner, Error> {
    let policies = crate::layout::range_policies(build.source.kind());
    let [x, y] = ranges.map(|range| range.map(|(lower, upper)| DisplayExtent { lower, upper }));
    let [x_raw, y_raw] = categories;
    let x_categories = x_raw.map(|raw| {
        let (keys, source_displays) = category_metadata_for_source(build.source, true, &raw);
        PreparedCategorySource {
            raw,
            keys,
            source_displays,
            ticks: Vec::new(),
        }
    });
    let y_categories = y_raw.map(|raw| {
        let (keys, source_displays) = category_metadata_for_source(build.source, false, &raw);
        PreparedCategorySource {
            raw,
            keys,
            source_displays,
            ticks: Vec::new(),
        }
    });
    Ok(PreparedAxesOwner::Pair(PreparedAxes {
        sources: [
            crate::orchestrator::registration::prepare_axis_source(
                build,
                AxisSlot::Pair(crate::layout::AxisSide::Bottom),
                x,
                if x_categories.is_some() {
                    crate::layout::RangePolicy::CategorySlots
                } else {
                    policies[0]
                },
                x_categories,
            )?,
            crate::orchestrator::registration::prepare_axis_source(
                build,
                AxisSlot::Pair(crate::layout::AxisSide::Left),
                y,
                if y_categories.is_some() {
                    crate::layout::RangePolicy::CategorySlots
                } else {
                    policies[1]
                },
                y_categories,
            )?,
        ],
    }))
}

fn continuous_selection(
    source: &PlotDescription,
    appearance: &crate::theme::ResolvedTheme,
) -> Result<crate::theme::ContinuousColorScale, Error> {
    source.continuous_selection_in(appearance.color_scales())
}

impl crate::orchestrator::registration::BaseAxisRef<'_> {
    pub(crate) fn empty_numeric_source(self) -> Result<bool, Error> {
        let generation = &self
            .authored()
            .expect("coordinate authored intent")
            .generation;
        crate::numeric::context::DomainInfo::base_axis(self)?.empty_fixed_source(generation)
    }

    pub(crate) fn numeric_probe(
        self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        numeric: crate::numeric::source::NumericBinding<'_>,
    ) -> Result<Option<crate::numeric::set::FormattedSet>, Error> {
        let (AxisSlot::Pair(axis_side) | AxisSlot::MarginalCentral(axis_side)) =
            self.source.witness.slot
        else {
            unreachable!("numeric coordinate source")
        };
        self.numeric_probe_on(theme, numeric, axis_side)
    }

    pub(crate) fn numeric_probe_with(
        self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        numeric: crate::numeric::source::NumericBinding<'_>,
        authored: &crate::layout::AuthoredAxisSpec,
    ) -> Result<Option<crate::numeric::set::FormattedSet>, Error> {
        let (AxisSlot::Pair(axis_side) | AxisSlot::MarginalCentral(axis_side)) =
            self.source.witness.slot
        else {
            unreachable!("numeric coordinate source")
        };
        if authored.exact_ticks.is_some()
            || self.source.categories.is_some()
            || self.source.temporal.is_some()
        {
            return Ok(None);
        }
        let Some(request) =
            crate::numeric::source::AxisRequest::base_authored(numeric, self, axis_side, authored)?
        else {
            return Ok(None);
        };
        request.numeric_probe(theme)
    }

    pub(crate) fn numeric_probe_on(
        self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        numeric: crate::numeric::source::NumericBinding<'_>,
        axis_side: crate::layout::AxisSide,
    ) -> Result<Option<crate::numeric::set::FormattedSet>, Error> {
        if self.exact_ticks().is_some()
            || self.source.categories.is_some()
            || self.source.temporal.is_some()
        {
            return Ok(None);
        }
        let Some(request) = crate::numeric::source::AxisRequest::base(numeric, self, axis_side)?
        else {
            return Ok(None);
        };
        request.numeric_probe(theme)
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "closed scientific dispatch moves each original result into its occurrence before parent completion"
)]
pub(crate) fn prepare_plot_registration(
    panel: &mut PlotRegistrationBuild<'_>,
    operation: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    crate::operation::checkpoint()?;
    let source = panel.source;
    let data = panel.data(operation)?;
    let numeric = panel
        .scope
        .numeric_binding(panel.source, &panel.row_source, operation)?;
    let family = match source.kind() {
        PlotKind::Drawing => {
            let marks = crate::plots::drawing::prepare(
                source,
                &panel.scientific_overlays,
                [
                    panel.scope.temporal_axes[0].as_ref(),
                    panel.scope.temporal_axes[1].as_ref(),
                ],
            )?;
            Ok(PreparedFamily::Drawing(marks))
        }
        PlotKind::Waterfall => {
            let (marks, labels) = crate::plots::waterfall::prepare(source, data)?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let slots = (0.0, labels.len() as f64);
            panel.axes = Some(prepare_pair_axes(
                panel,
                [marks.range, slots].map(Some),
                [None, Some(labels)],
            )?);
            Ok(PreparedFamily::Waterfall(marks))
        }
        PlotKind::Beeswarm => {
            let (marks, levels) = crate::plots::beeswarm::prepare(
                source,
                data,
                &panel.appearance,
                numeric,
                panel.policy.continuous_materialization,
            )?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let slots = (0.0, levels.len() as f64);
            panel.axes = Some(prepare_pair_axes(
                panel,
                [marks.x_data, slots].map(Some),
                [None, Some(levels)],
            )?);
            Ok(PreparedFamily::Beeswarm(marks))
        }
        PlotKind::Marginal => {
            let (marks, axes, hues) =
                crate::plots::marginal::prepare(source, data, &panel.scope.id)?;
            panel.axes = Some(axes);
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_hues(hues)?;
            Ok(PreparedFamily::Marginal(marks))
        }
        PlotKind::Heatmap => {
            let (marks, levels) = crate::plots::heatmap::prepare(
                source,
                data,
                continuous_selection(source, &panel.appearance)?,
                numeric,
                panel.policy.continuous_materialization,
            )?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let ranges = levels.each_ref().map(|levels| (0.0, levels.len() as f64));
            panel.axes = Some(prepare_pair_axes(
                panel,
                ranges.map(Some),
                levels.map(Some),
            )?);
            Ok(PreparedFamily::Heatmap(marks))
        }
        PlotKind::Interaction => {
            let (marks, conditions) = crate::plots::interaction::prepare(
                source,
                data,
                None,
                panel
                    .parent_orders
                    .collectives
                    .as_deref()
                    .map(Vec::as_slice),
            )?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let slots = (0.0, conditions.len() as f64);
            panel.axes = Some(prepare_pair_axes(
                panel,
                [slots, marks.range].map(Some),
                [Some(conditions), None],
            )?);
            Ok(PreparedFamily::Interaction(marks))
        }
        PlotKind::Boxplot | PlotKind::Violin | PlotKind::Raincloud => {
            let (marks, categories, domains) =
                crate::plots::categorical_distribution::PreparedDistribution::new(
                    source, data, None,
                )?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_hues(domains)?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let slots = (0.0, categories.len() as f64);
            panel.axes = Some(prepare_pair_axes(
                panel,
                [slots, marks.range()].map(Some),
                [Some(categories), None],
            )?);
            Ok(PreparedFamily::Distribution {
                kind: source.kind(),
                marks,
            })
        }
        PlotKind::Bar
        | PlotKind::HorizontalBar
        | PlotKind::StackedBar
        | PlotKind::StackedHorizontalBar => {
            let (marks, categories, domains) = crate::plots::bar_data::prepare(
                source,
                data,
                crate::plots::bar_data::mode(source),
                &panel.appearance,
            )?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_hues(domains)?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let slots = (0.0, categories.len() as f64);
            let horizontal = matches!(
                source.kind(),
                PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
            );
            let (ranges, categories) = if horizontal {
                ([marks.value_range, slots], [None, Some(categories)])
            } else {
                ([slots, marks.value_range], [Some(categories), None])
            };
            panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), categories)?);
            Ok(PreparedFamily::Bars {
                kind: source.kind(),
                mode: crate::plots::bar_data::mode(source),
                marks,
            })
        }
        PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest => {
            let (marks, range, labels) = crate::plots::interval_estimate::PreparedEstimate::new(
                source,
                data,
                source.significance_annotations(),
                numeric,
            )?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let slots = (0.0, labels.len() as f64);
            panel.axes = Some(prepare_pair_axes(
                panel,
                [range, Some(slots)],
                [None, Some(labels)],
            )?);
            Ok(PreparedFamily::Estimate {
                kind: source.kind(),
                marks,
            })
        }
        PlotKind::Dumbbell => {
            let (marks, categories) = crate::plots::dumbbell::prepare(source, data)?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "category lengths are admitted source rows"
            )]
            let slots = (0.0, categories.len() as f64);
            panel.axes = Some(prepare_pair_axes(
                panel,
                [marks.range, slots].map(Some),
                [None, Some(categories)],
            )?);
            Ok(PreparedFamily::Dumbbell(marks))
        }
        PlotKind::Histogram => {
            let (marks, ranges) =
                crate::plots::histogram::HistogramSemantics::new(source, data, &panel.appearance)?;
            panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), [None, None])?);
            Ok(PreparedFamily::Histogram(marks))
        }
        PlotKind::Density => Ok(PreparedFamily::Density(
            crate::plots::density::PreparedDensity::new(
                source,
                data,
                panel
                    .parent_orders
                    .collectives
                    .as_deref()
                    .map(Vec::as_slice),
            )?,
        )),
        PlotKind::Qq => Ok(PreparedFamily::Qq(crate::plots::qq::PreparedQq::new(
            source, data,
        )?)),
        PlotKind::Regression => {
            let (marks, ranges) = crate::plots::regression::PreparedRegression::new(source, data)?;
            panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), [None, None])?);
            Ok(PreparedFamily::Regression(marks))
        }
        _ => Err(Error::Render(
            "shared semantics require an extracted reference or paired-endpoint family".into(),
        )),
    }?;
    panel.family = Some(family);
    Ok(())
}

impl PreparedFamily {
    #[expect(
        clippy::cast_precision_loss,
        reason = "category counts are admitted source rows"
    )]
    pub(crate) fn x_range(
        &self,
        source: &PlotDescription,
        axes: Option<&PreparedAxesOwner>,
    ) -> Result<(f64, f64), Error> {
        Ok(match self {
            Self::Drawing(marks) => marks.x_range.unwrap_or((0.0, 1.0)),
            Self::Waterfall(marks) => crate::layout::continuous_auto_range(
                marks.range,
                source
                    .x_axis_spec()
                    .window
                    .map(crate::layout::RawWindow::pair),
            )?,
            Self::Beeswarm(marks) => crate::layout::continuous_auto_range(
                marks.x_data,
                source
                    .x_axis_spec()
                    .window
                    .map(crate::layout::RawWindow::pair),
            )?,
            Self::Marginal(_) => axes.expect("prepared Marginal axes").ranges()[0],
            Self::Heatmap(_) => (
                0.0,
                axes.expect("prepared Heatmap axes")
                    .categories(0)
                    .expect("prepared Heatmap categories")
                    .raw
                    .len() as f64,
            ),
            Self::Interaction(_) => (
                0.0,
                axes.expect("prepared Interaction axes")
                    .categories(0)
                    .expect("prepared Interaction categories")
                    .raw
                    .len() as f64,
            ),
            Self::Distribution { .. } => (
                0.0,
                axes.expect("prepared distribution axes")
                    .categories(0)
                    .expect("prepared distribution categories")
                    .raw
                    .len() as f64,
            ),
            Self::Bars { kind, marks, .. } => {
                if matches!(
                    kind,
                    PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
                ) {
                    crate::layout::anchored_auto_range(
                        marks.value_range,
                        source
                            .x_axis_spec()
                            .window
                            .map(crate::layout::RawWindow::pair),
                        0.0,
                    )?
                } else {
                    (
                        0.0,
                        axes.expect("prepared Bar axes")
                            .categories(0)
                            .expect("prepared Bar categories")
                            .raw
                            .len() as f64,
                    )
                }
            }
            Self::Estimate { kind, .. } => crate::plots::interval_estimate::x_range(
                *kind,
                axes.expect("prepared Estimate axes").sources()[0]
                    .base_seed
                    .map(DisplayExtent::pair),
            )?,
            Self::Dumbbell(marks) => crate::layout::continuous_auto_range(
                marks.range,
                source
                    .x_axis_spec()
                    .window
                    .map(crate::layout::RawWindow::pair),
            )?,
            Self::Histogram(_) => axes.expect("prepared Histogram axes").ranges()[0],
            Self::Density(marks) => marks.ranges(source)?[0],
            Self::Qq(marks) => marks.ranges(source)?[0],
            Self::Regression(_) => axes.expect("prepared Regression axes").ranges()[0],
            Self::Scatter(_) | Self::Line { .. } | Self::Matrix(_) => {
                return Err(Error::Render(
                    "shared semantics require an extracted reference or paired-endpoint family"
                        .into(),
                ))
            }
        })
    }
}

#[derive(Default)]
struct ReferenceAxisConfig<'a, 'src> {
    estimate_fallback: Option<(f64, f64)>,
    x_limits: Option<(f64, f64)>,
    // Scatter/Line install the parent's window before their original range helper.
    shared_x_window: Option<(f64, f64)>,
    labels: Option<&'a crate::formatting::Labels>,
    scientific_overlays:
        &'a [crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'src>],
    facet_cell: Option<&'a crate::layout::FacetCell>,
    temporal_axes: [Option<&'a crate::coordinates::time::PreparedTemporalAxis>; 2],
}

pub(crate) fn prepare_reference_plot(
    source: &PlotDescription,
    panel: &mut PlotRegistrationBuild<'_>,
    x_limits: Option<(f64, f64)>,
    override_labels: bool,
    resources: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    let mut family = match panel.family.take().expect("prepared reference family") {
        PreparedFamily::Beeswarm(mut marks) => {
            if override_labels {
                marks.override_color_label(source, &panel.policy.labels)?;
            }
            PreparedFamily::Beeswarm(marks)
        }
        PreparedFamily::Marginal(marks) => {
            PreparedFamily::Marginal(crate::plots::marginal::finish(
                marks,
                panel.axes.as_mut().expect("prepared Marginal axes"),
                x_limits,
            )?)
        }
        PreparedFamily::Heatmap(mut marks) => {
            if override_labels {
                marks.color_label = source.prepare_color_label(Some(&panel.policy.labels))?;
            }
            PreparedFamily::Heatmap(marks)
        }
        family => family,
    };
    let route = InteriorRoute::classify(family.kind());
    route.validate(source)?;
    let config = ReferenceAxisConfig {
        x_limits,
        labels: Some(&panel.policy.labels),
        scientific_overlays: &panel.scientific_overlays,
        facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
        temporal_axes: [
            panel.scope.temporal_axes[0].as_ref(),
            panel.scope.temporal_axes[1].as_ref(),
        ],
        ..ReferenceAxisConfig::default()
    };
    let axes = prepare(
        source,
        &panel.scope.id,
        None,
        Some(&family),
        Some(config),
        panel.axes.take(),
    )?;
    if let PreparedFamily::Waterfall(marks) = &mut family {
        marks.prepare_totals(
            crate::plots::waterfall::WaterfallTotalsPrepare {
                numeric: panel
                    .scope
                    .numeric_binding(panel.source, &panel.row_source, resources)?,
                axes: [axes.axis(panel.source, 0), axes.axis(panel.source, 1)],
                format: source.total_format_spec(),
            },
            false,
        )?;
    }
    if let PreparedFamily::Qq(quantiles) = &family {
        quantiles.validate_ranges(axes.ranges())?;
    }
    crate::orchestrator::layers::GuideSnapshot::validate_sources(source, axes.ranges())?;
    panel.axes = Some(axes);
    panel.family = Some(family);
    Ok(())
}

/// Complete one single-panel scientific occurrence already reserved in its host
/// registry. This is the same family/axes preparation as a standalone single
/// plot, scoped to the supplied occurrence and its own prefixed panel path.
pub(crate) fn prepare_single_plot_panel(
    panel: &mut PlotRegistrationBuild<'_>,
    resources: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    let source = panel.source;
    let kind = source.kind();
    if matches!(
        kind,
        PlotKind::Histogram
            | PlotKind::Waterfall
            | PlotKind::Beeswarm
            | PlotKind::Heatmap
            | PlotKind::Marginal
            | PlotKind::Density
            | PlotKind::Qq
            | PlotKind::Regression
            | PlotKind::Dumbbell
            | PlotKind::PointInterval
            | PlotKind::Coefficient
            | PlotKind::Forest
            | PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar
            | PlotKind::Boxplot
            | PlotKind::Violin
            | PlotKind::Raincloud
            | PlotKind::Interaction
            | PlotKind::Drawing
    ) {
        prepare_plot_registration(panel, resources)?;
        prepare_reference_plot(source, panel, None, false, resources)?;
        return Ok(());
    }
    let source_data = panel.data(resources)?;
    if kind == PlotKind::Scatter {
        let (marks, ranges) = crate::plots::scatter::PreparedScatter::new(source, source_data)?;
        panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), [None, None])?);
        panel.family = Some(PreparedFamily::Scatter(marks));
        prepare_scatter_plot(source, panel, None)?;
        return Ok(());
    }
    if matches!(
        kind,
        PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath
    ) {
        let (marks, ranges, conditions, hues) = crate::plots::line::PreparedLine::new(
            source,
            source_data,
            None,
            panel
                .parent_orders
                .collectives
                .as_deref()
                .map(Vec::as_slice),
        )?;
        panel
            .categorical
            .as_mut()
            .expect("prepared color binding")
            .set_local_keys(hues)?;
        panel.axes = Some(prepare_pair_axes(
            panel,
            ranges.map(Some),
            [conditions, None],
        )?);
        panel.family = Some(PreparedFamily::Line { kind, marks });
        prepare_line_plot(source, panel, None)?;
        return Ok(());
    }
    if kind == PlotKind::Matrix {
        let (marks, axes, hues) = crate::plots::matrix::prepare_axes(
            source,
            source_data,
            &panel.scope.id,
            panel
                .parent_orders
                .collectives
                .as_deref()
                .map(Vec::as_slice),
        )?;
        panel.family = Some(PreparedFamily::Matrix(marks));
        panel.axes = Some(axes);
        panel
            .categorical
            .as_mut()
            .expect("prepared color binding")
            .set_local_hues(hues)?;
        return Ok(());
    }
    let axes = prepare(
        source,
        &panel.scope.id,
        None,
        None,
        Some(ReferenceAxisConfig {
            scientific_overlays: &panel.scientific_overlays,
            facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
            ..ReferenceAxisConfig::default()
        }),
        None,
    )?;
    panel.axes = Some(axes);
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "root preparation retains per-component scientific axes and admitted point/path semantics before fonts"
)]
pub(crate) fn prepare_plot<'src>(
    source: &'src PlotDescription,
    resources: &crate::font::canonical::OperationContext,
    appearance: &crate::theme::ResolvedTheme,
) -> Result<(PlotRegistryBuilder<'src>, PreparedComposition), Error> {
    let mut registry = PlotRegistryBuilder::new(resources.root_identity());
    let source_rows = source.configured_source_rows()?;
    let source_id = (!source.has_facets())
        .then(|| {
            let scope = Scope::new(
                source,
                resources,
                0,
                crate::layout::ComponentAddress::root()
                    .child(crate::layout::AddressRole::PlotBody, 0)?,
                RowSelection::Full,
                None,
                None,
            )?;
            let policy =
                crate::orchestrator::registration::PlotScopePolicy::for_source(source, None);
            registry.reserve(
                source,
                scope.address,
                scope.numeric_owner,
                scope.axis_numeric_owner,
                scope.rows,
                scope.render_name,
                policy,
                appearance.clone(),
                resources,
            )
        })
        .transpose()?;
    let composition = if let Some(id) = &source_id {
        PreparedComposition::Single {
            plot_id: id.clone(),
        }
    } else {
        PreparedComposition::Facets(crate::orchestrator::prepare_facet_scopes(
            source,
            &mut registry,
            appearance,
            resources,
        )?)
    };
    crate::orchestrator::scientific_overlay::unify_plot_temporal_axes(
        &mut registry.panels,
        &composition,
    )?;
    let mut reconciled_scales = if source.scale_groups_spec().is_empty() {
        crate::scales::resolve::ReconciledScales::default()
    } else {
        crate::scales::resolve::reconcile_scale_groups(source.scale_groups_spec(), |sref| {
            crate::scales::resolve::resolve_plot_scale(source, sref).map(|r| (0, r))
        })?
    };
    reconciled_scales.resolve_categorical_defaults(|_| {
        Some(crate::theme::CategoricalColorScale::from_palette(
            appearance.color_scales().get_qualitative().clone(),
        ))
    })?;
    for panel in &mut registry.panels {
        let local_panel = panel.scope.local_panel_path();
        panel.scope.scales =
            crate::orchestrator::registration::EffectiveScaleOverrides::from_reconciled(
                &reconciled_scales,
                0,
                &local_panel,
                source,
            );
        let shared_cat = panel.scope.scales.primary_categorical_scale_arc().cloned();
        let shared_order = panel.scope.scales.primary_categorical_order().cloned();
        if let Some(binding) = panel.categorical.as_mut() {
            binding.install_shared(shared_cat, shared_order);
        }
        crate::orchestrator::scientific_overlay::prepare_panel_scientific_overlays(
            panel, resources,
        )?;
    }
    crate::orchestrator::scientific_overlay::populate_secondary_auto_ranges(&mut registry.panels);
    if !source.has_facets() {
        prepare_single_plot_panel(&mut registry.panels[0], resources)?;
        return Ok((registry, composition));
    }
    let source_data = source_id
        .as_ref()
        .map(|id| registry.data(id, resources))
        .transpose()?;
    if source.has_facets() {
        let interaction_parent = (source.kind() == PlotKind::Interaction)
            .then(|| crate::data::observed_source_collectives(source, "interaction"))
            .transpose()?;
        if matches!(
            source.kind(),
            PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest
        ) {
            for panel in &mut registry.panels {
                let (marks, range, labels) =
                    crate::plots::interval_estimate::PreparedEstimate::new(
                        source,
                        panel.data(resources)?,
                        panel.significance_annotations(),
                        panel
                            .scope
                            .numeric_binding(source, &panel.row_source, resources)?,
                    )?;
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "category lengths are admitted source rows"
                )]
                let slots = (0.0, labels.len() as f64);
                panel.axes = Some(prepare_pair_axes(
                    panel,
                    [range, Some(slots)],
                    [None, Some(labels)],
                )?);
                panel.family = Some(PreparedFamily::Estimate {
                    kind: source.kind(),
                    marks,
                });
            }
        }
        let mut estimate_fallback: Option<(f64, f64)> = None;
        if matches!(
            source.facet_scales_spec(),
            FacetScales::Fixed | FacetScales::FreeY
        ) {
            for panel in &registry.panels {
                let Some(PreparedFamily::Estimate { .. }) = &panel.family else {
                    continue;
                };
                if let Some(range) = panel
                    .axes
                    .as_ref()
                    .expect("prepared Estimate axes")
                    .sources()[0]
                    .base_seed
                    .map(DisplayExtent::pair)
                {
                    estimate_fallback = Some(
                        estimate_fallback
                            .map_or(range, |prior| (prior.0.min(range.0), prior.1.max(range.1))),
                    );
                }
            }
        }
        let groups = source
            .group_col()
            .filter(|_| {
                matches!(
                    source.kind(),
                    PlotKind::Bar
                        | PlotKind::StackedBar
                        | PlotKind::HorizontalBar
                        | PlotKind::StackedHorizontalBar
                        | PlotKind::Boxplot
                        | PlotKind::Violin
                        | PlotKind::Raincloud
                )
            })
            .map(|column| {
                crate::data::source::source_levels(&facet_source_strings(
                    source,
                    column,
                    source_rows,
                    "facet graphical group",
                    None,
                )?)
            })
            .transpose()?;
        let conditions = if source.kind() == PlotKind::Trajectory
            && source
                .x_col()
                .map(|column| {
                    source
                        .data_column(column)
                        .ok_or_else(|| {
                            Error::Data(format!("unknown semantic value {column:?}").into())
                        })
                        .map(|column| !column.is_numeric() && !column.is_temporal())
                })
                .transpose()?
                .unwrap_or(false)
        {
            Some(crate::data::source::source_levels(&facet_source_strings(
                source,
                source.x_col().expect("categorical x"),
                source_rows,
                "trajectory",
                Some("condition"),
            )?)?)
        } else {
            None
        };
        let hues = source
            .hue_col()
            .filter(|_| {
                matches!(
                    source.kind(),
                    PlotKind::Bar
                        | PlotKind::HorizontalBar
                        | PlotKind::StackedBar
                        | PlotKind::StackedHorizontalBar
                        | PlotKind::Boxplot
                        | PlotKind::Violin
                        | PlotKind::Raincloud
                )
            })
            .map(|column| {
                crate::data::source::source_levels(&facet_source_strings(
                    source,
                    column,
                    source_rows,
                    "facet hue",
                    None,
                )?)
            })
            .transpose()?;
        for panel in &mut registry.panels {
            let prepared = panel.family.take();
            let data = panel.data(resources)?;
            let facet = crate::data::FacetAxisSources {
                hues: hues.as_deref(),
                groups: groups.as_deref(),
                conditions: conditions.as_deref(),
            };
            let family = match source.kind() {
                PlotKind::Drawing => PreparedFamily::Drawing(crate::plots::drawing::prepare(
                    source,
                    &panel.scientific_overlays,
                    [
                        panel.scope.temporal_axes[0].as_ref(),
                        panel.scope.temporal_axes[1].as_ref(),
                    ],
                )?),
                PlotKind::Scatter => {
                    let (marks, ranges) =
                        crate::plots::scatter::PreparedScatter::new(source, data)?;
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), [None, None])?);
                    PreparedFamily::Scatter(marks)
                }
                PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath => {
                    let (marks, ranges, conditions, hues) = crate::plots::line::PreparedLine::new(
                        source,
                        data,
                        facet.conditions,
                        panel
                            .parent_orders
                            .collectives
                            .as_deref()
                            .map(Vec::as_slice),
                    )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(
                        panel,
                        ranges.map(Some),
                        [conditions, None],
                    )?);
                    PreparedFamily::Line {
                        kind: source.kind(),
                        marks,
                    }
                }
                PlotKind::Histogram => {
                    let (marks, ranges) = crate::plots::histogram::HistogramSemantics::new(
                        source,
                        data,
                        &panel.appearance,
                    )?;
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), [None, None])?);
                    PreparedFamily::Histogram(marks)
                }
                PlotKind::Density => {
                    PreparedFamily::Density(crate::plots::density::PreparedDensity::new(
                        source,
                        data,
                        panel
                            .parent_orders
                            .collectives
                            .as_deref()
                            .map(Vec::as_slice),
                    )?)
                }
                PlotKind::Qq => {
                    PreparedFamily::Qq(crate::plots::qq::PreparedQq::new(source, data)?)
                }
                PlotKind::Regression => {
                    let (marks, ranges) =
                        crate::plots::regression::PreparedRegression::new(source, data)?;
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), [None, None])?);
                    PreparedFamily::Regression(marks)
                }
                PlotKind::Dumbbell => {
                    let (marks, categories) = crate::plots::dumbbell::prepare(source, data)?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category lengths are admitted source rows"
                    )]
                    let slots = (0.0, categories.len() as f64);
                    panel.axes = Some(prepare_pair_axes(
                        panel,
                        [marks.range, slots].map(Some),
                        [None, Some(categories)],
                    )?);
                    PreparedFamily::Dumbbell(marks)
                }
                PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest => {
                    prepared.expect("prepared facet estimates")
                }
                PlotKind::Heatmap => {
                    let (marks, levels) = crate::plots::heatmap::prepare(
                        source,
                        data,
                        continuous_selection(source, &panel.appearance)?,
                        panel
                            .scope
                            .numeric_binding(source, &panel.row_source, resources)?,
                        panel.policy.continuous_materialization,
                    )?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category lengths are admitted source rows"
                    )]
                    let ranges = levels.each_ref().map(|levels| (0.0, levels.len() as f64));
                    panel.axes = Some(prepare_pair_axes(
                        panel,
                        ranges.map(Some),
                        levels.map(Some),
                    )?);
                    PreparedFamily::Heatmap(marks)
                }
                PlotKind::Beeswarm => {
                    let (marks, levels) = crate::plots::beeswarm::prepare(
                        source,
                        data,
                        &panel.appearance,
                        panel
                            .scope
                            .numeric_binding(source, &panel.row_source, resources)?,
                        panel.policy.continuous_materialization,
                    )?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category lengths are admitted source rows"
                    )]
                    let slots = (0.0, levels.len() as f64);
                    panel.axes = Some(prepare_pair_axes(
                        panel,
                        [marks.x_data, slots].map(Some),
                        [None, Some(levels)],
                    )?);
                    PreparedFamily::Beeswarm(marks)
                }
                PlotKind::Waterfall => {
                    let (marks, labels) = crate::plots::waterfall::prepare(source, data)?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category lengths are admitted source rows"
                    )]
                    let slots = (0.0, labels.len() as f64);
                    panel.axes = Some(prepare_pair_axes(
                        panel,
                        [marks.range, slots].map(Some),
                        [None, Some(labels)],
                    )?);
                    PreparedFamily::Waterfall(marks)
                }
                PlotKind::Interaction => {
                    let (marks, conditions) = crate::plots::interaction::prepare(
                        source,
                        data,
                        interaction_parent.as_ref(),
                        panel
                            .parent_orders
                            .collectives
                            .as_deref()
                            .map(Vec::as_slice),
                    )?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category lengths are admitted source rows"
                    )]
                    let slots = (0.0, conditions.len() as f64);
                    panel.axes = Some(prepare_pair_axes(
                        panel,
                        [slots, marks.range].map(Some),
                        [Some(conditions), None],
                    )?);
                    PreparedFamily::Interaction(marks)
                }
                PlotKind::Boxplot | PlotKind::Violin | PlotKind::Raincloud => {
                    let (marks, categories, domains) =
                        crate::plots::categorical_distribution::PreparedDistribution::new(
                            source,
                            data,
                            Some(facet),
                        )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_hues(domains)?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category lengths are admitted source rows"
                    )]
                    let slots = (0.0, categories.len() as f64);
                    panel.axes = Some(prepare_pair_axes(
                        panel,
                        [slots, marks.range()].map(Some),
                        [Some(categories), None],
                    )?);
                    PreparedFamily::Distribution {
                        kind: source.kind(),
                        marks,
                    }
                }
                PlotKind::Bar
                | PlotKind::HorizontalBar
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar => {
                    let (marks, categories, domains) = crate::plots::bar_data::prepare_scoped(
                        source,
                        data,
                        crate::plots::bar_data::mode(source),
                        &panel.appearance,
                        Some(facet),
                        panel.significance_annotations(),
                    )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_hues(domains)?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category lengths are admitted source rows"
                    )]
                    let slots = (0.0, categories.len() as f64);
                    let horizontal = matches!(
                        source.kind(),
                        PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
                    );
                    let (ranges, categories) = if horizontal {
                        ([marks.value_range, slots], [None, Some(categories)])
                    } else {
                        ([slots, marks.value_range], [Some(categories), None])
                    };
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), categories)?);
                    PreparedFamily::Bars {
                        kind: source.kind(),
                        mode: crate::plots::bar_data::mode(source),
                        marks,
                    }
                }
                PlotKind::Matrix | PlotKind::Marginal => {
                    panel.axes = Some(prepare(
                        source,
                        &panel.scope.id,
                        Some(facet),
                        None,
                        Some(ReferenceAxisConfig {
                            estimate_fallback,
                            scientific_overlays: &panel.scientific_overlays,
                            facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
                            temporal_axes: [
                                panel.scope.temporal_axes[0].as_ref(),
                                panel.scope.temporal_axes[1].as_ref(),
                            ],
                            ..ReferenceAxisConfig::default()
                        }),
                        panel.axes.take(),
                    )?);
                    continue;
                }
            };
            let axes = prepare(
                source,
                &panel.scope.id,
                Some(facet),
                Some(&family),
                Some(ReferenceAxisConfig {
                    estimate_fallback,
                    scientific_overlays: &panel.scientific_overlays,
                    facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
                    temporal_axes: [
                        panel.scope.temporal_axes[0].as_ref(),
                        panel.scope.temporal_axes[1].as_ref(),
                    ],
                    ..ReferenceAxisConfig::default()
                }),
                panel.axes.take(),
            )?;
            panel.family = Some(family);
            panel.axes = Some(axes);
        }
        complete_shared_bases(&mut registry.panels, &composition)?;
        for panel in &mut registry.panels {
            if let Some(PreparedFamily::Waterfall(marks)) = &mut panel.family {
                marks.prepare_totals(
                    crate::plots::waterfall::WaterfallTotalsPrepare {
                        numeric: panel.scope.numeric_binding(
                            panel.source,
                            &panel.row_source,
                            resources,
                        )?,
                        axes: [
                            panel
                                .axes
                                .as_ref()
                                .expect("prepared facet axes")
                                .axis(panel.source, 0),
                            panel
                                .axes
                                .as_ref()
                                .expect("prepared facet axes")
                                .axis(panel.source, 1),
                        ],
                        format: source.total_format_spec(),
                    },
                    false,
                )?;
            }
        }
        for panel in &registry.panels {
            let Some(PreparedFamily::Qq(quantiles)) = &panel.family else {
                continue;
            };
            quantiles
                .validate_ranges(panel.axes.as_ref().expect("prepared facet axes").ranges())?;
        }
        for panel in &registry.panels {
            let axes = panel.axes.as_ref().expect("prepared facet axes");
            if matches!(
                source.kind(),
                PlotKind::Bar
                    | PlotKind::HorizontalBar
                    | PlotKind::StackedBar
                    | PlotKind::StackedHorizontalBar
            ) {
                for side in 0..2 {
                    if let Some(ticks) = axes.axis(panel.source, side).exact_ticks() {
                        crate::layout::Axis::validate_exact_ticks(
                            &ticks,
                            axes.ranges()[side],
                            if side == 0 { "x-axis" } else { "y-axis" },
                        )?;
                    }
                }
            }
            crate::orchestrator::layers::GuideSnapshot::validate_sources(source, axes.ranges())?;
        }
    } else if source.kind() == PlotKind::Matrix {
        let (marks, axes, hues) = crate::plots::matrix::prepare_axes(
            source,
            source_data.expect("single plot data"),
            &registry.panels[0].scope.id,
            registry.panels[0]
                .parent_orders
                .collectives
                .as_deref()
                .map(Vec::as_slice),
        )?;
        registry.panels[0].family = Some(PreparedFamily::Matrix(marks));
        registry.panels[0].axes = Some(axes);
        registry.panels[0]
            .categorical
            .as_mut()
            .expect("prepared color binding")
            .set_local_hues(hues)?;
    } else {
        let axes = prepare(
            source,
            &registry.panels[0].scope.id,
            None,
            None,
            Some(ReferenceAxisConfig {
                scientific_overlays: &registry.panels[0].scientific_overlays,
                facet_cell: registry.panels[0]
                    .scope
                    .numeric_owner
                    .original_facet
                    .as_ref(),
                ..ReferenceAxisConfig::default()
            }),
            None,
        )?;
        registry.panels[0].axes = Some(axes);
    }
    Ok((registry, composition))
}

fn facet_source_strings(
    source: &crate::builder::PlotDescription,
    key: &str,
    rows: Option<&crate::data::SourceRows>,
    context: &str,
    normalized_role: Option<&str>,
) -> Result<Vec<String>, Error> {
    let column = source
        .data_column(key)
        .ok_or_else(|| Error::Data(format!("unknown semantic value {key:?}").into()))?;
    let crate::data::DataColumn::Category(values) = column else {
        return Err(Error::Data(
            format!("{context}: value {:?} must be categorical", column.name()).into(),
        ));
    };
    normalized_role.map_or_else(
        || crate::data::strict_source_strings(values, rows, context),
        |role| crate::data::strict_source_normalized_strings(values, rows, context, role),
    )
}

/// Complete one already prepared Scatter component after root range coordination.
pub(crate) fn prepare_scatter_plot(
    source: &PlotDescription,
    panel: &mut PlotRegistrationBuild<'_>,
    shared_x_window: Option<(f64, f64)>,
) -> Result<(), Error> {
    InteriorRoute::classify(PlotKind::Scatter).validate(source)?;
    let axes = prepare(
        source,
        &panel.scope.id,
        None,
        panel.family.as_ref(),
        Some(ReferenceAxisConfig {
            shared_x_window,
            labels: Some(&panel.policy.labels),
            scientific_overlays: &panel.scientific_overlays,
            facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
            temporal_axes: [
                panel.scope.temporal_axes[0].as_ref(),
                panel.scope.temporal_axes[1].as_ref(),
            ],
            ..ReferenceAxisConfig::default()
        }),
        panel.axes.take(),
    )?;
    crate::orchestrator::layers::GuideSnapshot::validate_sources(source, axes.ranges())?;
    panel.axes = Some(axes);
    Ok(())
}

/// Complete one retained line component after the parent's range coordination.
pub(crate) fn prepare_line_plot(
    source: &PlotDescription,
    panel: &mut PlotRegistrationBuild<'_>,
    shared_x_window: Option<(f64, f64)>,
) -> Result<(), Error> {
    let axes = prepare(
        source,
        &panel.scope.id,
        None,
        panel.family.as_ref(),
        Some(ReferenceAxisConfig {
            shared_x_window,
            labels: Some(&panel.policy.labels),
            scientific_overlays: &panel.scientific_overlays,
            facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
            temporal_axes: [
                panel.scope.temporal_axes[0].as_ref(),
                panel.scope.temporal_axes[1].as_ref(),
            ],
            ..ReferenceAxisConfig::default()
        }),
        panel.axes.take(),
    )?;
    crate::orchestrator::layers::GuideSnapshot::validate_sources(source, axes.ranges())?;
    panel.axes = Some(axes);
    Ok(())
}

/// Complete only the parent's base-domain coordination. Per-occurrence source
/// completion and numeric passes retain their original caller order.
#[expect(
    clippy::too_many_lines,
    reason = "shared Canvas and facet bases preserve their different original reductions and error order"
)]
pub(crate) fn complete_shared_bases(
    panels: &mut [PlotRegistrationBuild<'_>],
    composition: &PreparedComposition,
) -> Result<(), Error> {
    match composition {
        PreparedComposition::Single { .. } => Ok(()),
        PreparedComposition::Facets(topology) => {
            for (side, members) in topology.shared_axis_members.iter().enumerate() {
                reconcile_facet_axis(panels, members, side)?;
            }
            Ok(())
        }
        PreparedComposition::Canvas(topology) => {
            for members in &topology.range_groups {
                let mut any_categorical = false;
                let mut any_continuous = false;
                let mut category_keys: Option<Vec<crate::data::RawKey>> = None;
                for id in members {
                    crate::operation::check()?;
                    let axes = panels[id.slot].axes.as_ref().ok_or_else(|| {
                        Error::Render("Canvas x range group member has no prepared axes".into())
                    })?;
                    if let Some(categories) = axes.categories(0) {
                        any_categorical = true;
                        if let Some(reference) = &category_keys {
                            if *reference != categories.keys {
                                return Err(Error::Data(
                                    "canvas x-range group requires identical original categorical keys and order"
                                        .into(),
                                ));
                            }
                        } else {
                            category_keys = Some(crate::data::source::collect_source(
                                categories.keys.iter().cloned().map(Ok),
                            )?);
                        }
                    } else {
                        any_continuous = true;
                    }
                }
                if any_categorical && any_continuous {
                    return Err(Error::Data(
                        "canvas x-range group cannot mix categorical and continuous x axes".into(),
                    ));
                }
                if any_categorical {
                    for id in members {
                        crate::operation::check()?;
                        let panel = &mut panels[id.slot];
                        let source = &mut panel
                            .axes
                            .as_mut()
                            .expect("prepared categorical shared x axes")
                            .sources_mut()[0];
                        if source.base_seed.is_none() {
                            let len = source
                                .categories
                                .as_ref()
                                .map_or(0, |categories| categories.raw.len());
                            let upper = f64::from(u32::try_from(len).map_err(|_| {
                                Error::Data(
                                    "Canvas categorical range group count exceeds supported range"
                                        .into(),
                                )
                            })?);
                            source.base_seed = Some(DisplayExtent { lower: 0.0, upper });
                        }
                        source.base_provenance = crate::layout::RangeProvenance::Shared;
                    }
                    continue;
                }
                let mut temporal_kind: Option<crate::coordinates::time::TemporalKind> = None;
                let mut any_temporal = false;
                let mut any_non_temporal = false;
                let mut exact_union: Option<(i128, i128)> = None;
                for id in members {
                    let panel = &panels[id.slot];
                    let temporal = panel
                        .axes
                        .as_ref()
                        .and_then(|axes| axes.sources()[0].temporal.as_ref());
                    if let Some(temporal) = temporal {
                        any_temporal = true;
                        match temporal_kind {
                            None => temporal_kind = Some(temporal.kind()),
                            Some(kind) if kind == temporal.kind() => {}
                            Some(_) => {
                                return Err(Error::Data(
                                    "canvas x-range group cannot mix incompatible temporal axis kinds"
                                        .into(),
                                ));
                            }
                        }
                        let bounds = temporal.exact_bounds();
                        exact_union = Some(exact_union.map_or(bounds, |prior| {
                            (prior.0.min(bounds.0), prior.1.max(bounds.1))
                        }));
                    } else {
                        any_non_temporal = true;
                    }
                }
                if any_temporal && any_non_temporal {
                    return Err(Error::Data(
                        "canvas x-range group cannot mix numeric and temporal x axes".into(),
                    ));
                }
                if let Some((union_lo, union_hi)) = exact_union {
                    let group_configured = members.iter().any(|id| {
                        let panel = &panels[id.slot];
                        let scope = &panel.scope;
                        let effective = panel
                            .source
                            .effective_primary_axis_spec(
                                0,
                                scope.numeric_owner.original_facet.as_ref(),
                                &scope.panel_path(),
                            )
                            .0;
                        effective.temporal_window.is_some()
                            || panel.source.x_axis_spec().temporal_window.is_some()
                    });
                    for id in members {
                        let panel = &mut panels[id.slot];
                        let source = &mut panel
                            .axes
                            .as_mut()
                            .expect("prepared temporal shared x axes")
                            .sources_mut()[0];
                        let updated = source
                            .temporal
                            .as_ref()
                            .expect("temporal source")
                            .with_bounds(union_lo, union_hi);
                        if let Some(exact) =
                            panel.source.x_axis_spec().temporal_exact_ticks.as_deref()
                        {
                            let _ = updated.validate_exact_ticks(
                                exact,
                                (union_lo, union_hi),
                                "x-axis",
                            )?;
                        }
                        let extent = updated.display_extent()?;
                        source.temporal = Some(updated);
                        source.base_seed = Some(DisplayExtent {
                            lower: extent.0,
                            upper: extent.1,
                        });
                        source.base_provenance = if group_configured {
                            crate::layout::RangeProvenance::Configured
                        } else {
                            crate::layout::RangeProvenance::Shared
                        };
                    }
                    continue;
                }
                let mut shared: Option<(f64, f64)> = None;
                let mut explicit_window: Option<(f64, f64)> = None;
                for id in members {
                    crate::operation::check()?;
                    let panel = &panels[id.slot];
                    if let Some(win) = panel
                        .source
                        .x_axis_spec()
                        .window
                        .map(crate::layout::RawWindow::pair)
                    {
                        if let Some(previous) = explicit_window {
                            if (previous.0 - win.0) != 0.0 || (previous.1 - win.1) != 0.0 {
                                return Err(Error::Data(
                                    format!(
                                        "canvas x-range group has conflicting explicit windows ({}, {}) and ({}, {})",
                                        previous.0, previous.1, win.0, win.1
                                    )
                                    .into(),
                                ));
                            }
                        } else {
                            explicit_window = Some(win);
                        }
                    }
                    let family = panel.family.as_ref();
                    let range = if let Some(marks) = family.filter(|family| {
                        !matches!(
                            family,
                            PreparedFamily::Scatter(_) | PreparedFamily::Line { .. }
                        )
                    }) {
                        marks.x_range(panel.source, panel.axes.as_ref())?
                    } else if panel.source.kind() == PlotKind::Scatter {
                        family
                            .filter(|family| matches!(family, PreparedFamily::Scatter(_)))
                            .ok_or_else(|| {
                                Error::Render(
                                    "shared Scatter range requires root-prepared inputs".into(),
                                )
                            })?;
                        panel.source.x_axis_spec().physical_range(
                            panel.axes.as_ref().expect("prepared Scatter axes").ranges()[0],
                            "x-axis",
                        )?
                    } else if matches!(
                        panel.source.kind(),
                        PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath
                    ) {
                        family
                            .filter(|family| matches!(family, PreparedFamily::Line { .. }))
                            .ok_or_else(|| {
                                Error::Render(
                                    "shared line range requires root-prepared inputs".into(),
                                )
                            })?;
                        let axes = panel.axes.as_ref().expect("prepared line axes");
                        if axes.categories(0).is_some() {
                            return Err(Error::Data(
                                "canvas x-range group has a categorical x axis".into(),
                            ));
                        }
                        axes.ranges()[0]
                    } else {
                        return Err(Error::Data(
                            "canvas x-range group requires a continuous single x axis".into(),
                        ));
                    };
                    shared = Some(
                        shared.map_or(range, |prior| (prior.0.min(range.0), prior.1.max(range.1))),
                    );
                }
                let shared = explicit_window
                    .or(shared)
                    .expect("validated nonempty shared x group");
                if !(shared.0.is_finite() && shared.1.is_finite() && shared.0 < shared.1) {
                    return Err(Error::Data(
                        "canvas x-range group shared domain must be finite and strictly ascending"
                            .into(),
                    ));
                }
                for id in members {
                    crate::operation::check()?;
                    panels[id.slot]
                        .source
                        .x_axis_spec()
                        .scale
                        .validate_range(shared, "x-axis")?;
                }
                for id in members {
                    crate::operation::check()?;
                    let panel = &mut panels[id.slot];
                    if let Some(ticks) = panel.source.explicit_x_ticks() {
                        for tick in ticks {
                            let position = if panel.source.kind() == PlotKind::Forest
                                && panel.source.axis_scale_spec() == AxisScale::Log10
                            {
                                crate::numeric::log10(tick.position)?
                            } else {
                                tick.position
                            };
                            if !position.is_finite() || position < shared.0 || position > shared.1 {
                                return Err(Error::Data(format!("x-axis explicit tick position {} is outside resolved shared range {}..{}", tick.position, shared.0, shared.1).into()));
                            }
                        }
                    }
                    if panel.axes.is_none() {
                        panel.axes = Some(prepare_pair_axes(
                            panel,
                            [Some(shared), None],
                            [None, None],
                        )?);
                    }
                    let source = &mut panel
                        .axes
                        .as_mut()
                        .expect("prepared shared x axes")
                        .sources_mut()[0];
                    source.base_seed = Some(DisplayExtent {
                        lower: shared.0,
                        upper: shared.1,
                    });
                    source.base_provenance = if explicit_window.is_some() {
                        crate::layout::RangeProvenance::Configured
                    } else {
                        crate::layout::RangeProvenance::Shared
                    };
                }
            }
            Ok(())
        }
    }
}

#[expect(
    clippy::float_cmp,
    reason = "fixed categories preserve the original derived raw AxisTick equality, including signed zero"
)]
fn reconcile_facet_axis(
    retained: &mut [PlotRegistrationBuild<'_>],
    members: &[crate::orchestrator::registration::PlotOccurrenceId],
    side: usize,
) -> Result<(), Error> {
    let Some(first_id) = members.first() else {
        return Ok(());
    };
    let first = &retained[first_id.slot];
    let first_source = first.source;
    let first = first.axes.as_ref().expect("prepared facet axes");
    for id in members {
        let panel = &retained[id.slot];
        let axes = panel.axes.as_ref().expect("prepared facet axes");
        let same = match (axes.categories(side), first.categories(side)) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.keys == b.keys
                    && a.ticks.len() == b.ticks.len()
                    && a.ticks
                        .iter()
                        .zip(&b.ticks)
                        .all(|(a, b)| a.position == b.position)
            }
            _ => false,
        };
        if !same {
            return Err(Error::Render(format!("fixed facet {} axis requires identical categorical levels and ordering in every panel; use a free scale or provide complete panel data", if side == 0 { "x" } else { "y" }).into()));
        }
    }
    if first.categories(side).is_none() {
        fn presentation<'a>(
            axes: &'a PreparedAxesOwner,
            source: &'a crate::builder::PlotDescription,
            side: usize,
        ) -> (bool, Option<&'a crate::numeric::format::NumericFormat>) {
            let spec = axes
                .axis(source, side)
                .authored()
                .expect("coordinate authored intent");
            (
                axes.logarithmic() && side == 0,
                if spec.has_exact() {
                    None
                } else {
                    spec.format.as_deref()
                },
            )
        }
        for id in members {
            let panel = &retained[id.slot];
            let axes = panel.axes.as_ref().expect("prepared facet axes");
            if presentation(axes, panel.source, side) != presentation(first, first_source, side) {
                return Err(Error::Data(
                    "fixed facet numeric axes require identical numeric formats and operand contexts"
                        .into(),
                ));
            }
        }
        if first.sources()[side].temporal.is_some() {
            for id in members {
                let panel = &mut retained[id.slot];
                let axes = panel.axes.as_mut().expect("prepared facet axes");
                if axes.sources()[side].base_provenance
                    != crate::layout::RangeProvenance::Configured
                {
                    axes.sources_mut()[side].base_provenance =
                        crate::layout::RangeProvenance::Shared;
                }
            }
            return Ok(());
        }
        let union = members
            .iter()
            .map(|id| {
                retained[id.slot]
                    .axes
                    .as_ref()
                    .expect("prepared facet axes")
                    .ranges()[side]
            })
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, b| {
                (a.0.min(b.0), a.1.max(b.1))
            });
        validate_range(union)?;

        for id in members {
            let panel = &mut retained[id.slot];
            let axes = panel.axes.as_mut().expect("prepared facet axes");
            axes.sources_mut()[side].base_seed =
                Some(crate::orchestrator::registration::DisplayExtent {
                    lower: union.0,
                    upper: union.1,
                });
            if axes.sources()[side].base_provenance != crate::layout::RangeProvenance::Configured {
                axes.sources_mut()[side].base_provenance = crate::layout::RangeProvenance::Shared;
            }
        }
    }
    Ok(())
}

fn validate_range(range: (f64, f64)) -> Result<(), Error> {
    if !range.0.is_finite() || !range.1.is_finite() || range.0 >= range.1 {
        return Err(Error::Data(
            "axis domain must be finite and strictly ascending".into(),
        ));
    }
    Ok(())
}

#[expect(
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "closed scientific axis dispatch; category lengths are bounded source rows"
)]
fn prepare(
    chart: &PlotDescription,
    plot_id: &crate::orchestrator::registration::PlotOccurrenceId,

    facet: Option<crate::data::FacetAxisSources<'_>>,
    family: Option<&PreparedFamily>,
    reference_config: Option<ReferenceAxisConfig<'_, '_>>,
    mut prepared_axes: Option<PreparedAxesOwner>,
) -> Result<PreparedAxesOwner, Error> {
    #[cfg(test)]
    super::AXIS_PREPARATIONS.with(|count| count.set(count.get() + 1));
    macro_rules! marks {
        ($source:expr, $pattern:pat => $marks:ident, $error:literal) => {{
            let Some($pattern) = $source else {
                return Err(Error::Render($error.into()));
            };
            $marks
        }};
    }
    let scientific_overlays = reference_config
        .as_ref()
        .map_or(&[][..], |config| config.scientific_overlays);
    let active_facet = reference_config
        .as_ref()
        .and_then(|config| config.facet_cell);
    let temporal_axes = reference_config
        .as_ref()
        .map_or([None, None], |config| config.temporal_axes);
    let reference = reference_config.as_ref().and(family);
    let shared_x_window = reference_config
        .as_ref()
        .and_then(|config| config.shared_x_window);
    let x_window = shared_x_window.or_else(|| {
        chart
            .x_axis_spec()
            .window
            .map(crate::layout::RawWindow::pair)
    });
    let mut categories: [Option<Vec<CategoryEntry>>; 2] = [None, None];
    let mut ranges = match chart.kind() {
        PlotKind::Drawing => {
            let owned;
            let marks = if let Some(PreparedFamily::Drawing(marks)) = family {
                marks
            } else {
                owned = crate::plots::drawing::prepare(chart, scientific_overlays, temporal_axes)?;
                &owned
            };
            categories = [marks.x_categories.clone(), marks.y_categories.clone()];
            [
                x_window.unwrap_or_else(|| marks.x_range.unwrap_or((0.0, 1.0))),
                chart.y_axis_spec().window.map_or_else(
                    || marks.y_range.unwrap_or((0.0, 1.0)),
                    crate::layout::RawWindow::pair,
                ),
            ]
        }
        PlotKind::Regression => {
            marks!(family, PreparedFamily::Regression(marks) => marks, "Regression axes require prepared semantics");
            let ranges = prepared_axes.as_ref().expect("prepared Regression axes").ranges();
            [
                chart
                    .x_axis_spec()
                    .window.map_or(ranges[0], crate::layout::RawWindow::pair),
                chart
                    .y_axis_spec()
                    .window.map_or(ranges[1], crate::layout::RawWindow::pair),
            ]
        }
        PlotKind::Scatter => {
            marks!(family, PreparedFamily::Scatter(marks) => marks, "Scatter axis inputs require prepared semantics");
            let axes = prepared_axes.as_ref().expect("prepared Scatter axes");
            let mut ranges = axes.ranges();
            let temporal_x = axes.sources()[0].temporal.is_some();
            let temporal_y = axes.sources()[1].temporal.is_some();
            if !temporal_x {
                extend_range_with_guides(
                    chart,
                    true,
                    active_facet,
                    scientific_overlays,
                    &mut ranges[0],
                );
            }
            if !temporal_y {
                extend_range_with_guides(
                    chart,
                    false,
                    active_facet,
                    scientific_overlays,
                    &mut ranges[1],
                );
            }
            let x_scale = &chart.x_axis_spec().scale;
            let y_scale = &chart.y_axis_spec().scale;
            let y_window = chart.y_axis_spec().window.map(crate::layout::RawWindow::pair);
            [
                if temporal_x {
                    shared_x_window.unwrap_or(ranges[0])
                } else if let Some(win) = x_window {
                    let _ = x_scale.validate_range(win, "x-axis")?;
                    win
                } else if x_scale.is_nonlinear() {
                    x_scale.auto_range(ranges[0], "x-axis")?
                } else {
                    crate::layout::continuous_auto_range(ranges[0], None)?
                },
                if temporal_y {
                    ranges[1]
                } else if let Some(win) = y_window {
                    let _ = y_scale.validate_range(win, "y-axis")?;
                    win
                } else if y_scale.is_nonlinear() {
                    y_scale.auto_range(ranges[1], "y-axis")?
                } else {
                    crate::layout::continuous_auto_range(ranges[1], None)?
                },
            ]
        }
        PlotKind::Histogram => {
            marks!(family, PreparedFamily::Histogram(marks) => marks, "Histogram axes require prepared semantics");
            let ranges = prepared_axes.as_ref().expect("prepared Histogram axes").ranges();
            [
                chart
                    .x_axis_spec()
                    .window.map_or(ranges[0], crate::layout::RawWindow::pair),
                chart
                    .y_axis_spec()
                    .window.map_or(ranges[1], crate::layout::RawWindow::pair),
            ]
        }
        PlotKind::Density => marks!(family, PreparedFamily::Density(marks) => marks, "Density axes require prepared semantics").ranges(chart)?,
        PlotKind::Qq => marks!(family, PreparedFamily::Qq(marks) => marks, "Qq axes require prepared semantics").ranges(chart)?,
        PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath => {
            marks!(family, PreparedFamily::Line { marks, .. } => marks, "line axis inputs require prepared semantics");
            let axes = prepared_axes.as_mut().expect("prepared line axes");
            categories[0] = axes.sources_mut()[0]
                .categories
                .take()
                .map(take_host_categories);
            let mut ranges = axes.ranges();
            let temporal_x = axes.sources()[0].temporal.is_some();
            let temporal_y = axes.sources()[1].temporal.is_some();
            if categories[0].is_none() && !temporal_x {
                extend_range_with_guides(
                    chart,
                    true,
                    active_facet,
                    scientific_overlays,
                    &mut ranges[0],
                );
            }
            if !temporal_y {
                extend_range_with_guides(
                    chart,
                    false,
                    active_facet,
                    scientific_overlays,
                    &mut ranges[1],
                );
            }
            [
                if let Some(win) = x_window {
                    win
                } else if categories[0].is_none()
                    && !temporal_x
                    && chart.x_axis_spec().scale.is_nonlinear()
                {
                    let _ = chart.x_axis_spec().scale.validate_range(ranges[0], "x-axis")?;
                    ranges[0]
                } else {
                    ranges[0]
                },
                chart
                    .y_axis_spec()
                    .window
                    .map_or(ranges[1], crate::layout::RawWindow::pair),
            ]
        }
        PlotKind::Marginal => {
            marks!(reference, PreparedFamily::Marginal(marks) => marks, "marginal axes require retained semantics");
            prepared_axes.as_ref().expect("prepared Marginal axes").ranges()
        }
        PlotKind::Bar
        | PlotKind::StackedBar
        | PlotKind::HorizontalBar
        | PlotKind::StackedHorizontalBar => {
            let marks = marks!(reference, PreparedFamily::Bars { marks, .. } => marks, "bar axes require prepared semantics");
            let range = marks.value_range;
            let horizontal = matches!(
                chart.kind(),
                PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
            );
            let levels = take_host_categories(
                prepared_axes.as_mut().expect("prepared Bar axes").sources_mut()
                    [usize::from(horizontal)]
                .categories
                .take()
                .expect("prepared Bar categories"),
            );
            let slots = (0.0, levels.len() as f64);
            categories[usize::from(horizontal)] = Some(levels);
            let values = crate::layout::anchored_auto_range(
                range,
                (if horizontal {
                    chart.x_axis_spec()
                } else {
                    chart.y_axis_spec()
                }).window.map(crate::layout::RawWindow::pair),
                0.0,
            )?;
            if horizontal {
                [values, slots]
            } else {
                [slots, values]
            }
        }
        PlotKind::Boxplot | PlotKind::Violin | PlotKind::Raincloud => {
            let marks = marks!(reference, PreparedFamily::Distribution { marks, .. } => marks, "categorical distribution axes require retained semantics");
            let levels = take_host_categories(
                prepared_axes
                    .as_mut()
                    .expect("prepared distribution axes")
                    .sources_mut()[0]
                    .categories
                    .take()
                    .expect("prepared distribution categories"),
            );
            let values = marks.range();
            let slots = (0.0, levels.len() as f64);
            categories[0] = Some(levels);
            [
                slots,
                crate::layout::continuous_auto_range(values, chart.y_axis_spec().window.map(crate::layout::RawWindow::pair))?,
            ]
        }
        PlotKind::Dumbbell => {
            let marks = marks!(reference, PreparedFamily::Dumbbell(marks) => marks, "Dumbbell axes require prepared semantics");
            let levels = take_host_categories(
                prepared_axes
                    .as_mut()
                    .expect("prepared Dumbbell axes")
                    .sources_mut()[1]
                    .categories
                    .take()
                    .expect("prepared Dumbbell categories"),
            );
            let slots = (0.0, levels.len() as f64);
            categories[1] = Some(levels);
            [
                crate::layout::continuous_auto_range(
                    marks.range,
                    chart.x_axis_spec().window.map(crate::layout::RawWindow::pair),
                )?,
                slots,
            ]
        }
        PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest => {
            let config = reference_config.as_ref().ok_or_else(|| {
                Error::Render("estimate axes require root-prepared semantics".into())
            })?;
            marks!(family, PreparedFamily::Estimate { marks, .. } => marks, "estimate axes require retained rows");
            let axes = prepared_axes.as_mut().expect("prepared Estimate axes");
            let levels = take_host_categories(
                axes.sources_mut()[1]
                    .categories
                    .take()
                    .expect("prepared Estimate categories"),
            );
            let slots = (0.0, levels.len() as f64);
            categories[1] = Some(levels);
            let range = crate::plots::interval_estimate::x_range(chart.kind(),
                axes.sources()[0].base_seed.map(DisplayExtent::pair).or(config.estimate_fallback))?;
            [range, slots]
        }
        PlotKind::Interaction => {
            let marks = marks!(reference, PreparedFamily::Interaction(marks) => marks, "interaction axes require retained semantics");
            let levels = take_host_categories(
                prepared_axes
                    .as_mut()
                    .expect("prepared Interaction axes")
                    .sources_mut()[0]
                    .categories
                    .take()
                    .expect("prepared Interaction categories"),
            );
            let slots = (0.0, levels.len() as f64);
            categories[0] = Some(levels);
            [
                slots,
                crate::layout::continuous_auto_range(
                    marks.range,
                    chart.y_axis_spec().window.map(crate::layout::RawWindow::pair),
                )?,
            ]
        }
        PlotKind::Beeswarm => {
            let marks = marks!(reference, PreparedFamily::Beeswarm(marks) => marks, "beeswarm axes require retained semantics");
            let levels = take_host_categories(
                prepared_axes
                    .as_mut()
                    .expect("prepared Beeswarm axes")
                    .sources_mut()[1]
                    .categories
                    .take()
                    .expect("prepared Beeswarm categories"),
            );
            let slots = chart
                .y_axis_spec()
                .window.map_or((0.0, levels.len() as f64), crate::layout::RawWindow::pair);
            categories[1] = Some(levels);
            [
                crate::layout::continuous_auto_range(
                    marks.x_data,
                    chart.x_axis_spec().window.map(crate::layout::RawWindow::pair),
                )?,
                slots,
            ]
        }
        PlotKind::Waterfall => {
            let marks = marks!(reference, PreparedFamily::Waterfall(marks) => marks, "waterfall axes require retained semantics");
            let levels = take_host_categories(
                prepared_axes
                    .as_mut()
                    .expect("prepared Waterfall axes")
                    .sources_mut()[1]
                    .categories
                    .take()
                    .expect("prepared Waterfall categories"),
            );
            let slots = chart
                .y_axis_spec()
                .window.map_or((0.0, levels.len() as f64), crate::layout::RawWindow::pair);
            categories[1] = Some(levels);
            [
                crate::layout::continuous_auto_range(
                    marks.range,
                    chart.x_axis_spec().window.map(crate::layout::RawWindow::pair),
                )?,
                slots,
            ]
        }
        PlotKind::Heatmap => {
            marks!(reference, PreparedFamily::Heatmap(marks) => marks, "heatmap axes require retained semantics");
            let [x, y] = prepared_axes
                .as_mut()
                .expect("prepared Heatmap axes")
                .sources_mut()
                .each_mut()
                .map(|source| {
                    take_host_categories(
                        source
                            .categories
                            .take()
                            .expect("prepared Heatmap categories"),
                    )
                });
            let ranges = [(0.0, x.len() as f64), (0.0, y.len() as f64)];
            categories = [Some(x), Some(y)];
            ranges
        }
        PlotKind::Matrix => {
            return Err(Error::Render(
                "Matrix has no single panel axis owner".into(),
            ))
        }
    };
    let ReferenceAxisConfig {
        x_limits, labels, ..
    } = reference_config.unwrap_or_default();
    if let Some(limits) = x_limits {
        ranges[0] = limits;
    }
    let logarithmic =
        chart.kind() == PlotKind::Forest && chart.axis_scale_spec() == AxisScale::Log10;
    let specs = [chart.x_axis_spec(), chart.y_axis_spec()];
    let mut provenance = specs.map(|spec| {
        if spec.window.is_some() || spec.temporal_window.is_some() {
            crate::layout::RangeProvenance::Configured
        } else {
            crate::layout::RangeProvenance::Automatic
        }
    });
    if (x_limits.is_some() || shared_x_window.is_some())
        && provenance[0] != crate::layout::RangeProvenance::Configured
    {
        provenance[0] = crate::layout::RangeProvenance::Shared;
    }
    // Extend automatic numeric ranges and union unseen automatic category levels from
    // attached Authored and Scientific layers across ALL compatible single-panel families.
    if !chart.added_layers_spec().is_empty() {
        let already_extended_numeric = matches!(
            chart.kind(),
            PlotKind::Scatter | PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath
        );
        for side in 0..2 {
            if provenance[side] != crate::layout::RangeProvenance::Automatic {
                continue;
            }
            let is_x = side == 0;
            if let Some(levels) = categories[side].as_mut() {
                let before = levels.len();
                collect_added_layer_categories(
                    chart,
                    is_x,
                    active_facet,
                    scientific_overlays,
                    levels,
                );
                if levels.len() > before {
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "category counts are admitted source rows"
                    )]
                    {
                        ranges[side] = if chart.kind() == PlotKind::Drawing {
                            (-0.5, (levels.len().saturating_sub(1)) as f64 + 0.5)
                        } else {
                            (0.0, levels.len() as f64)
                        };
                    }
                }
            } else {
                let is_temporal = temporal_axes[side].is_some()
                    || prepared_axes
                        .as_ref()
                        .and_then(PreparedAxesOwner::coordinate)
                        .is_some_and(|c| c.sources()[side].temporal.is_some());
                if already_extended_numeric || is_temporal {
                    continue;
                }
                let mut acc = None;
                collect_added_layer_numeric_bounds(
                    chart,
                    is_x,
                    active_facet,
                    scientific_overlays,
                    &mut acc,
                );
                if let Some((lo, hi)) = acc {
                    let prev = ranges[side];
                    let new_lo = prev.0.min(lo);
                    let new_hi = prev.1.max(hi);
                    if new_lo < prev.0 || new_hi > prev.1 {
                        let span = (new_hi - new_lo).abs();
                        let pad = if span > 0.0 { span * 0.05 } else { 0.5 };
                        let final_lo = if new_lo < prev.0 {
                            if specs[side].scale.is_nonlinear() {
                                new_lo
                            } else {
                                new_lo - pad
                            }
                        } else {
                            prev.0
                        };
                        let final_hi = if new_hi > prev.1 {
                            if specs[side].scale.is_nonlinear() {
                                new_hi
                            } else {
                                new_hi + pad
                            }
                        } else {
                            prev.1
                        };
                        ranges[side] = (final_lo, final_hi);
                    }
                }
            }
        }
    }
    let mut prepared_categories = [None, None];
    for side in 0..2 {
        validate_range(ranges[side])?;
        if categories[side].is_none() && !(logarithmic && side == 0) {
            let axis_name = if side == 0 { "x-axis" } else { "y-axis" };
            let _ = specs[side].scale.validate_range(ranges[side], axis_name)?;
        }
        if categories[side].is_none() && !specs[side].category_labels.is_all() {
            return Err(Error::Data(
                "category label selection requires an actual categorical axis".into(),
            ));
        }
        if let Some(levels) = categories[side].take() {
            if specs[side].format.is_some() {
                return Err(Error::Data(
                    format!(
                        "{}-axis categories do not support a numeric tick format",
                        if side == 0 { "x" } else { "y" },
                    )
                    .into(),
                ));
            }
            if !specs[side].generation.is_automatic() {
                return Err(Error::Data(
                    format!(
                        "{}-axis categories do not support numeric tick generation",
                        if side == 0 { "x" } else { "y" },
                    )
                    .into(),
                ));
            }
            let domain = if side == 0 {
                "x-axis categories"
            } else {
                "y-axis categories"
            };
            let key_entries: Vec<(&str, &crate::data::RawKey, Option<&str>, bool)> = levels
                .iter()
                .map(|entry| {
                    (
                        entry.raw.as_str(),
                        &entry.key,
                        entry.source_display.as_deref(),
                        entry.from_host,
                    )
                })
                .collect();
            let display = if let Some(policy) = labels {
                policy.resolve_key_domain(domain, &key_entries)?
            } else {
                chart.resolve_axis_key_domain(domain, &key_entries)?
            };
            let is_drawing = chart.kind() == PlotKind::Drawing;
            let reverse = side == 1
                && matches!(
                    chart.kind(),
                    PlotKind::PointInterval
                        | PlotKind::Coefficient
                        | PlotKind::Forest
                        | PlotKind::Dumbbell
                        | PlotKind::Heatmap
                );
            let retained =
                crate::layout::panel::category_ticks(display, is_drawing, reverse, AxisTick::new)?;
            let mut raw = Vec::with_capacity(levels.len());
            let mut keys = Vec::with_capacity(levels.len());
            let mut source_displays = Vec::with_capacity(levels.len());
            for entry in levels {
                raw.push(entry.raw);
                keys.push(entry.key);
                source_displays.push(entry.source_display);
            }
            prepared_categories[side] = Some(PreparedCategorySource {
                raw,
                keys,
                source_displays,
                ticks: retained,
            });
        }
        let spec = &specs[side];
        if let Some(exact) = &spec.exact_ticks {
            if facet.is_some()
                && matches!(
                    chart.kind(),
                    PlotKind::Bar
                        | PlotKind::HorizontalBar
                        | PlotKind::StackedBar
                        | PlotKind::StackedHorizontalBar
                )
            {
                continue;
            }

            crate::layout::Axis::validate_exact_ticks(
                &crate::orchestrator::registration::ExactTicksRef {
                    raw: exact,
                    log10: logarithmic && side == 0,
                },
                ranges[side],
                if side == 0 { "x-axis" } else { "y-axis" },
            )?;
        }
    }
    let policies = crate::layout::range_policies(chart.kind());
    let mut axes = prepared_axes.unwrap_or_else(|| {
        PreparedAxesOwner::Pair(PreparedAxes {
            sources: std::array::from_fn(|side| PreparedAxisSource {
                witness: AxisSourceWitness {
                    plot_id: plot_id.clone(),
                    slot: AxisSlot::Pair(if side == 0 {
                        crate::layout::AxisSide::Bottom
                    } else {
                        crate::layout::AxisSide::Left
                    }),
                    space: AxisSpace::Continuous(AxisScale::Linear),
                },
                range_policy: policies[side],
                base_seed: None,
                base_provenance: provenance[side],
                categories: None,
                temporal: temporal_axes[side].cloned(),
                label: std::sync::OnceLock::new(),
            }),
        })
    });
    for (side, source) in axes.sources_mut().iter_mut().enumerate() {
        let categories = prepared_categories[side].take();
        source.witness.space = if categories.is_some() {
            AxisSpace::Categorical
        } else {
            AxisSpace::Continuous(if logarithmic && side == 0 {
                AxisScale::Log10
            } else {
                AxisScale::Linear
            })
        };
        source.range_policy = if categories.is_some() {
            crate::layout::RangePolicy::CategorySlots
        } else {
            policies[side]
        };
        source.base_seed = Some(DisplayExtent {
            lower: ranges[side].0,
            upper: ranges[side].1,
        });
        source.base_provenance = provenance[side];
        source.categories = categories;
    }
    Ok(axes)
}

pub(crate) fn extend_range_with_guides(
    chart: &PlotDescription,
    is_x: bool,
    facet_cell: Option<&crate::layout::FacetCell>,
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    range: &mut (f64, f64),
) {
    use crate::elements::{GuideGeometry, GuideRangeEffect, InfiniteLineSpec};
    let mut include = |value: f64| {
        if value.is_finite() {
            range.0 = range.0.min(value);
            range.1 = range.1.max(value);
        }
    };
    for guide in chart.guides() {
        if guide.get_range_effect() != GuideRangeEffect::Include {
            continue;
        }
        match *guide.geometry() {
            GuideGeometry::Horizontal { y } if !is_x => include(y),
            GuideGeometry::Vertical { x } if is_x => include(x),
            GuideGeometry::Segment { start, end } => {
                if is_x {
                    include(start.0);
                    include(end.0);
                } else {
                    include(start.1);
                    include(end.1);
                }
            }
            GuideGeometry::XBand { lower, upper } if is_x => {
                include(lower);
                include(upper);
            }
            GuideGeometry::YBand { lower, upper } if !is_x => {
                include(lower);
                include(upper);
            }
            GuideGeometry::Infinite {
                anchor, definition, ..
            } => {
                include(if is_x { anchor.0 } else { anchor.1 });
                if let InfiniteLineSpec::Through(other) = definition {
                    include(if is_x { other.0 } else { other.1 });
                }
            }
            _ => {}
        }
    }
    // Also include finite numeric coordinates contributed by overlaid/added authored and
    // native scientific layers assigned to the primary axis (`DomainUse::Include` / `XOnly` / `YOnly`, `B04`).
    let mut acc = None;
    collect_added_layer_numeric_bounds(chart, is_x, facet_cell, scientific_overlays, &mut acc);
    if let Some((lo, hi)) = acc {
        include(lo);
        include(hi);
    }
}

fn collect_added_layer_numeric_bounds(
    chart: &PlotDescription,
    is_x: bool,
    facet_cell: Option<&crate::layout::FacetCell>,
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    acc: &mut Option<(f64, f64)>,
) {
    let default_path = crate::layout::PanelPath::root();
    let active_path = facet_cell.map(|c| crate::layout::PanelPath::root().facet(c.clone()));
    let path_ref = active_path.as_ref().unwrap_or(&default_path);
    for entry in chart.added_layers_spec() {
        let content = &entry.content;
        if !content.visible() {
            continue;
        }
        if let Some(cell) = facet_cell {
            if let Some(ft) = content.facet_target() {
                if !ft.matches_panel(Some(cell), path_ref) {
                    continue;
                }
            }
        }
        let assigned = if is_x {
            content.x_axis()
        } else {
            content.y_axis()
        };
        if matches!(
            assigned,
            Some(crate::coordinates::AxisRef::Secondary { .. })
        ) {
            continue;
        }
        let use_axis = if is_x {
            content.domain_use().includes_x()
        } else {
            content.domain_use().includes_y()
        };
        if !use_axis {
            continue;
        }
        match content {
            crate::builder::AddedLayerContent::Authored(layer) => {
                let row_mask = layer.row_mask(facet_cell);
                layer.axis_numeric_bounds_masked(is_x, row_mask.as_deref(), acc);
            }
            crate::builder::AddedLayerContent::Scientific(_) => {
                if let Some(ov) = crate::orchestrator::scientific_overlay::find_prepared_overlay(
                    scientific_overlays,
                    entry.slot,
                ) {
                    crate::orchestrator::scientific_overlay::overlay_axis_bounds(ov, is_x, acc);
                }
            }
        }
    }
}

fn collect_added_layer_categories(
    chart: &PlotDescription,
    is_x: bool,
    facet_cell: Option<&crate::layout::FacetCell>,
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    out: &mut Vec<CategoryEntry>,
) {
    let default_path = crate::layout::PanelPath::root();
    let active_path = facet_cell.map(|c| crate::layout::PanelPath::root().facet(c.clone()));
    let path_ref = active_path.as_ref().unwrap_or(&default_path);
    for entry in chart.added_layers_spec() {
        let content = &entry.content;
        if !content.visible() {
            continue;
        }
        if let Some(cell) = facet_cell {
            if let Some(ft) = content.facet_target() {
                if !ft.matches_panel(Some(cell), path_ref) {
                    continue;
                }
            }
        }
        let assigned = if is_x {
            content.x_axis()
        } else {
            content.y_axis()
        };
        if matches!(
            assigned,
            Some(crate::coordinates::AxisRef::Secondary { .. })
        ) {
            continue;
        }
        let use_axis = if is_x {
            content.domain_use().includes_x()
        } else {
            content.domain_use().includes_y()
        };
        if !use_axis {
            continue;
        }
        match content {
            crate::builder::AddedLayerContent::Authored(layer) => {
                let row_mask = layer.row_mask(facet_cell);
                let target_axis = if is_x {
                    crate::coordinates::AxisRef::X
                } else {
                    crate::coordinates::AxisRef::Y
                };
                let _ = layer.visit_axis_values(is_x, &target_axis, |col, include_bounds| {
                    if include_bounds {
                        push_authored_axis_categories(chart, Some(col), row_mask.as_deref(), out);
                    }
                    Ok(())
                });
            }
            crate::builder::AddedLayerContent::Scientific(_) => {
                if let Some(src_cats) =
                    crate::orchestrator::scientific_overlay::find_prepared_overlay(
                        scientific_overlays,
                        entry.slot,
                    )
                    .and_then(|ov| {
                        crate::orchestrator::scientific_overlay::overlay_categories(ov, is_x)
                    })
                {
                    push_prepared_overlay_categories(src_cats, out);
                }
            }
        }
    }
}
