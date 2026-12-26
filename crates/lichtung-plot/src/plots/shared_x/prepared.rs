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
use crate::orchestrator::scientific_overlay::OverlayBounds;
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

pub(crate) fn categorical_index(index: usize) -> Result<f64, Error> {
    u32::try_from(index)
        .map(f64::from)
        .map_err(|_| Error::Data("categorical axis exceeds the supported coordinate range".into()))
}

/// Intern first occurrences by exact key, keeping the label separate.
/// A shared facet axis uses the full order even if this panel lacks a level.
pub(crate) fn categorical_positions<T>(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    axis: &crate::data::AxisValues,
    is_x: bool,
    role: &str,
    wrap: fn(f64) -> T,
) -> Result<(Vec<T>, PreparedCategorySource), Error> {
    use crate::data::AxisValues;
    use std::collections::HashMap;
    if !matches!(axis, AxisValues::Category(_) | AxisValues::Keys(_)) {
        return Err(Error::Data(
            format!("{role} requires categorical coordinates").into(),
        ));
    }
    let labels = chart.get_labels();
    let mut map: HashMap<crate::data::RawKey, usize> = HashMap::new();
    let mut order = PreparedCategorySource {
        added_levels: 0,
        raw: Vec::new(),
        keys: Vec::new(),
        source_displays: Vec::new(),
        ticks: Vec::new(),
    };
    let mut register_slot = |slot: usize, key: crate::data::RawKey| -> Result<usize, Error> {
        if let Some(&idx) = map.get(&key) {
            return Ok(idx);
        }
        let idx = order.keys.len();
        map.try_reserve(1)
            .map_err(|e| Error::Render(format!("{role} category index: {e}").into()))?;
        map.insert(key.clone(), idx);
        crate::data::source::reserve_source(&mut order.raw, 1)?;
        // A key column supplies no authored spelling. Preserve collisions for
        // the axis label policy instead of displaying category storage suffixes.
        let raw = match axis
            .get_category()
            .and_then(|values| values.get(slot))
            .flatten()
        {
            Some(label) => crate::data::source::copy_source_string(label)?,
            None => crate::labels::format_raw_key_display(&key),
        };
        crate::data::source::reserve_source(&mut order.source_displays, 1)?;
        order.source_displays.push(
            labels
                .source_explicit_display(&raw, &key)
                .map(crate::data::source::copy_source_string)
                .transpose()?,
        );
        order.raw.push(raw);
        crate::data::source::reserve_source(&mut order.keys, 1)?;
        order.keys.push(key);
        Ok(idx)
    };
    let free_side = match chart.facet_scales_spec() {
        crate::spec::FacetScales::Fixed => false,
        crate::spec::FacetScales::FreeX => is_x,
        crate::spec::FacetScales::FreeY => !is_x,
        crate::spec::FacetScales::Free => true,
    };
    if chart.has_facets() && !free_side {
        for slot in 0..axis.len() {
            crate::operation::check()?;
            if let Some(key) = axis.position_key(slot) {
                register_slot(slot, key)?;
            }
        }
    }
    let count = data.height();
    let mut positions = Vec::new();
    crate::data::source::reserve_source(&mut positions, count)?;
    for row in 0..count {
        crate::operation::check()?;
        let slot = data.row_index(row);
        let key = axis.position_key(slot).ok_or_else(|| {
            Error::Data(
                format!(
                    "{role}: value {:?} contains null at source row {}",
                    axis.name(),
                    data.source_row(row)
                )
                .into(),
            )
        })?;
        let idx = register_slot(slot, key)?;
        positions.push(wrap(categorical_index(idx)? + 0.5));
    }
    Ok((positions, order))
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

fn group_source(levels: Vec<CategoryEntry>, ticks: Vec<AxisTick>) -> PreparedCategorySource {
    let mut raw = Vec::with_capacity(levels.len());
    let mut keys = Vec::with_capacity(levels.len());
    let mut source_displays = Vec::with_capacity(levels.len());
    let mut added_levels = 0;
    for entry in levels {
        debug_assert!(!entry.from_host || added_levels == 0);
        added_levels += usize::from(!entry.from_host);
        raw.push(entry.raw);
        keys.push(entry.key);
        source_displays.push(entry.source_display);
    }
    PreparedCategorySource {
        added_levels,
        raw,
        keys,
        source_displays,
        ticks,
    }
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
    let [x_raw, y_raw] = categories;
    let x_categories = x_raw.map(|raw| {
        let (keys, source_displays) = category_metadata_for_source(build.source, true, &raw);
        PreparedCategorySource {
            added_levels: 0,
            raw,
            keys,
            source_displays,
            ticks: Vec::new(),
        }
    });
    let y_categories = y_raw.map(|raw| {
        let (keys, source_displays) = category_metadata_for_source(build.source, false, &raw);
        PreparedCategorySource {
            added_levels: 0,
            raw,
            keys,
            source_displays,
            ticks: Vec::new(),
        }
    });
    prepare_category_pair(build, ranges, [x_categories, y_categories])
}

fn install_distribution_colors_and_axes(
    panel: &mut PlotRegistrationBuild<'_>,
    source: &PlotDescription,
    marks: &crate::plots::categorical_distribution::PreparedDistribution,
    categories: Vec<String>,
    domains: Vec<String>,
) -> Result<(), Error> {
    let categorical = panel.categorical.as_mut().expect("prepared color binding");
    let (cat_keys, series_keys) = marks.position_keys();
    let supplied = source.boxplot_summary_input().is_some()
        || source.boxenplot_summary_input().is_some()
        || source.supplied_profiles_input().is_some();
    let series = marks.positioned_groups().unwrap_or_default();
    let colors = if !series_keys.is_empty() && series_keys.len() == series.len() {
        Some((
            source.hue_dimension_key().unwrap_or("series"),
            series_keys,
            series,
        ))
    } else if supplied && !cat_keys.is_empty() && cat_keys.len() == categories.len() {
        let field = source
            .input_ref()
            .positions()
            .map_or("category", |(p, _)| p.values().name());
        Some((field, cat_keys, categories.as_slice()))
    } else {
        None
    };
    if let Some((name, keys, levels)) = colors {
        let field = crate::data::category::RawField::new(name)?;
        let ordered =
            crate::data::source::collect_source(keys.iter().zip(levels).map(|(key, label)| {
                Ok(crate::data::category::CategoryKey::from_raw(
                    field.clone(),
                    crate::data::category::RawCategory::from_key(
                        crate::data::category::shared_text(label)?,
                        key.clone(),
                    ),
                ))
            }))?;
        categorical.set_local_keys(ordered)?;
    } else {
        categorical.set_local_hues(domains)?;
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "category lengths are admitted source rows"
    )]
    let slots = if source.kind() == PlotKind::Ridgeline {
        crate::plots::ridgeline::y_slot_range(categories.len(), source.ridgeline_spec())
    } else {
        (0.0, categories.len() as f64)
    };
    let horizontal = source.kind() == PlotKind::Ridgeline
        || (source.kind() == PlotKind::Violin
            && source.violin_orientation() == crate::coordinates::Orientation::Horizontal);
    let ranges = if horizontal {
        [marks.range(), slots]
    } else {
        [slots, marks.range()]
    };
    if !cat_keys.is_empty() && cat_keys.len() == categories.len() {
        let labels = source.get_labels();
        let source_displays = categories
            .iter()
            .zip(cat_keys)
            .map(|(raw, key)| labels.source_explicit_display(raw, key).map(str::to_owned))
            .collect();
        let cat_source = PreparedCategorySource {
            added_levels: 0,
            raw: categories,
            keys: cat_keys.to_vec(),
            source_displays,
            ticks: Vec::new(),
        };
        let cat_pair = if horizontal {
            [None, Some(cat_source)]
        } else {
            [Some(cat_source), None]
        };
        panel.axes = Some(prepare_category_pair(panel, ranges.map(Some), cat_pair)?);
        return Ok(());
    }
    let cats = if horizontal {
        [None, Some(categories)]
    } else {
        [Some(categories), None]
    };
    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), cats)?);
    Ok(())
}

// Stage occurrences are rows in legacy delta mode, and distinct declared stages
// in staged mode. Total shelf labels have no input rows and never participate in this axis.
fn waterfall_pair(
    panel: &PlotRegistrationBuild<'_>,
    data: crate::data::PlotData<'_, '_>,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedAxesOwner, PreparedFamily), Error> {
    let (marks, raw, keys) = crate::plots::waterfall::prepare_scoped(panel.source, data, facet)?;
    let source_displays =
        crate::data::source::collect_source(raw.iter().zip(&keys).map(|(level, key)| {
            panel
                .source
                .get_labels()
                .source_explicit_display(level, key)
                .map(crate::data::source::copy_source_string)
                .transpose()
        }))?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "category lengths are admitted source rows"
    )]
    let slots = (0.0, raw.len() as f64);
    let categories = PreparedCategorySource {
        added_levels: 0,
        raw,
        keys,
        source_displays,
        ticks: Vec::new(),
    };
    let axes = prepare_category_pair(
        panel,
        [marks.range, slots].map(Some),
        [None, Some(categories)],
    )?;
    Ok((axes, PreparedFamily::Waterfall(marks)))
}

fn stage_funnel_pair(
    panel: &PlotRegistrationBuild<'_>,
    data: crate::data::PlotData<'_, '_>,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedAxesOwner, PreparedFamily), Error> {
    let (marks, raw, keys) = crate::plots::stage_funnel::prepare_scoped(panel.source, data, facet)?;
    let source_displays =
        crate::data::source::collect_source(raw.iter().zip(&keys).map(|(level, key)| {
            panel
                .source
                .get_labels()
                .source_explicit_display(level, key)
                .map(crate::data::source::copy_source_string)
                .transpose()
        }))?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "category lengths are admitted source rows"
    )]
    let slots = (0.0, raw.len() as f64);
    let categories = PreparedCategorySource {
        added_levels: 0,
        raw,
        keys,
        source_displays,
        ticks: Vec::new(),
    };
    let axes = prepare_category_pair(
        panel,
        [marks.x_range, slots].map(Some),
        [None, Some(categories)],
    )?;
    Ok((axes, PreparedFamily::StageFunnel(marks)))
}

fn prepare_summary_line(
    panel: &mut PlotRegistrationBuild<'_>,
    operation: &crate::font::canonical::OperationContext,
) -> Result<PreparedFamily, Error> {
    let data = panel.data(operation)?;
    let source = panel.source;
    let occurrence = &panel.scope.occurrence;
    let owner = crate::elements::ElementRef::layer(
        &occurrence.root,
        &occurrence.ancestors,
        &occurrence.placement,
        &source.identity,
        crate::elements::ElementMount::Scientific(crate::elements::LayerSlot::Primary),
        &panel.scope.panel_path(),
        &occurrence.declaring_panel,
    );
    let (marks, ranges, conditions, hues) = crate::plots::summary_line::PreparedSummaryLine::new(
        source,
        data,
        panel
            .parent_orders
            .collectives
            .as_deref()
            .map(Vec::as_slice),
        &owner,
    )?;
    panel
        .categorical
        .as_mut()
        .expect("prepared color binding")
        .set_local_keys(hues)?;
    panel.axes = Some(prepare_category_pair(
        panel,
        ranges.map(Some),
        [conditions, None],
    )?);
    Ok(PreparedFamily::SummaryLine(marks))
}

pub(crate) fn prepare_category_pair(
    build: &PlotRegistrationBuild<'_>,
    ranges: [Option<(f64, f64)>; 2],
    [x_categories, y_categories]: [Option<PreparedCategorySource>; 2],
) -> Result<PreparedAxesOwner, Error> {
    let policies = build
        .source
        .payload
        .axis_order
        .pair(crate::layout::range_policies(build.source.kind()));
    let [x, y] = ranges.map(|range| range.map(|(lower, upper)| DisplayExtent { lower, upper }));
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

fn calendar_axes(
    panel: &PlotRegistrationBuild<'_>,
    marks: &crate::plots::calendar_heatmap::PreparedCalendarHeatmap,
) -> Result<PreparedAxesOwner, Error> {
    let max_weeks = marks
        .result()
        .year_bounds()
        .iter()
        .map(crate::plots::CalendarYearBounds::weeks)
        .max()
        .unwrap_or(53);
    let num_years = marks.result().years().len().max(1);
    #[expect(
        clippy::cast_precision_loss,
        reason = "calendar year count is bounded by MAX_CALENDAR_YEARS"
    )]
    let ranges = [
        Some((0.0, f64::from(max_weeks))),
        Some((0.0, (num_years as f64) * 7.0)),
    ];
    prepare_pair_axes(panel, ranges, [None, None])
}

fn continuous_selection(
    panel: &PlotRegistrationBuild<'_>,
) -> Result<crate::theme::ContinuousColorScale, Error> {
    panel.scope.scales.continuous_selection(
        panel.source,
        panel.appearance.color_scales(),
        crate::scales::ScaleChannel::FillColor,
    )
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
        let numeric = if let Some(group) = self.source.tick_group() {
            crate::numeric::source::NumericBinding::shared(
                &numeric.operation.root_identity(),
                numeric.operation,
                &group.owner,
            )?
        } else {
            numeric
        };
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
        PlotKind::Table => {
            return Err(crate::Error::Data("Table is not a scientific layer".into()))
        }
        PlotKind::Matrix => {
            let (marks, axes, hues) = crate::plots::matrix::prepare_axes(
                source,
                data,
                &panel.policy.labels,
                &panel.scope.id,
                panel
                    .parent_orders
                    .collectives
                    .as_deref()
                    .map(Vec::as_slice),
            )?;
            panel.axes = Some(axes);
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_hues(hues)?;
            Ok(PreparedFamily::Matrix(marks))
        }
        PlotKind::Indicator => {
            let marks = crate::plots::indicator::prepare(source, data, numeric)?;
            Ok(PreparedFamily::Indicator(marks))
        }
        PlotKind::Drawing => {
            let marks = crate::plots::drawing::prepare(
                source,
                [data.primary_input(0), data.primary_input(1)],
                &panel.scientific_overlays,
                [
                    panel.scope.temporal_axes[0].as_ref(),
                    panel.scope.temporal_axes[1].as_ref(),
                ],
                [0, 1].map(|side| panel.policy.is_measurement(side)),
            )?;
            Ok(PreparedFamily::Drawing(marks))
        }
        PlotKind::Waffle => {
            let marks = crate::plots::waffle::prepare(source)?;
            panel
                .categorical
                .as_mut()
                .expect("waffle categorical binding")
                .set_local_hues(marks.categories.iter().map(|c| c.token.clone()).collect())?;
            Ok(PreparedFamily::Waffle(Box::new(marks)))
        }
        PlotKind::Waterfall => {
            let (axes, family) = waterfall_pair(panel, data, None)?;
            if let PreparedFamily::Waterfall(ref marks) = family {
                if let Some(categorical) = panel.categorical.as_mut() {
                    categorical.set_local_hues(marks.series.clone())?;
                }
            }
            panel.axes = Some(axes);
            Ok(family)
        }
        PlotKind::StageFunnel => {
            let (axes, family) = stage_funnel_pair(panel, data, None)?;
            if let PreparedFamily::StageFunnel(ref marks) = family {
                if let Some(categorical) = panel.categorical.as_mut() {
                    categorical.set_local_hues(marks.series.clone())?;
                }
            }
            panel.axes = Some(axes);
            Ok(family)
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
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
            let (marks, levels) = crate::plots::heatmap::prepare(
                source,
                data,
                continuous_selection(panel)?,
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
        PlotKind::CalendarHeatmap => {
            let marks = crate::plots::calendar_heatmap::prepare(
                source,
                data,
                continuous_selection(panel)?,
                numeric,
                panel.policy.continuous_materialization,
            )?;
            panel.axes = Some(calendar_axes(panel, &marks)?);
            Ok(PreparedFamily::CalendarHeatmap(Box::new(marks)))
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
        PlotKind::Boxplot
        | PlotKind::Boxenplot
        | PlotKind::Violin
        | PlotKind::Ridgeline
        | PlotKind::Raincloud => {
            let (marks, categories, domains) =
                crate::plots::categorical_distribution::PreparedDistribution::new(
                    source, data, None,
                )?;
            install_distribution_colors_and_axes(panel, source, &marks, categories, domains)?;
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
                Some(numeric),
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
                ([marks.training_range(), slots], [None, Some(categories)])
            } else {
                ([slots, marks.training_range()], [Some(categories), None])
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
        PlotKind::Stem => {
            let (marks, ranges, cats, hues) =
                crate::plots::stem::PreparedStem::new(source, data, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), cats)?);
            Ok(PreparedFamily::Stem(marks))
        }
        PlotKind::Errorbar => {
            let (marks, ranges, cats, hues) =
                crate::plots::errorbar::PreparedErrorbar::new(source, data)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), cats)?);
            Ok(PreparedFamily::Errorbar(marks))
        }
        PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => {
            let (marks, ranges, cats, hues) = crate::plots::fills::prepare(
                source,
                data,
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
            panel.axes = Some(prepare_category_pair(panel, ranges.map(Some), cats)?);
            Ok(PreparedFamily::Fills {
                kind: source.kind(),
                marks: Box::new(marks),
            })
        }
        PlotKind::Strip => {
            let (marks, ranges, cats, hues) =
                crate::plots::scatter::PreparedScatter::new_strip(source, data, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), cats)?);
            Ok(PreparedFamily::Strip(marks))
        }
        PlotKind::Rugplot => {
            let (marks, cats, hues) =
                crate::plots::rugplot::PreparedRugplot::new(source, data, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(panel, marks.ranges, cats)?);
            Ok(PreparedFamily::Rugplot(marks))
        }
        PlotKind::Eventplot => {
            let (marks, cats, hues) =
                crate::plots::eventplot::PreparedEventplot::new(source, data, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(panel, marks.ranges, cats)?);
            Ok(PreparedFamily::Eventplot(marks))
        }
        PlotKind::Timeline => {
            let (marks, cats, hues) = crate::plots::timeline::PreparedTimeline::new(source, data)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(panel, marks.ranges, cats)?);
            Ok(PreparedFamily::Timeline(marks))
        }
        PlotKind::Euler => {
            let occurrence = &panel.scope.occurrence;
            let owner = crate::elements::ElementRef::layer(
                &occurrence.root,
                &occurrence.ancestors,
                &occurrence.placement,
                &source.identity,
                crate::elements::ElementMount::Scientific(crate::elements::LayerSlot::Primary),
                &panel.scope.panel_path(),
                &occurrence.declaring_panel,
            );
            let marks = crate::plots::euler::prepare(source, &owner)?;
            panel.axes = Some(prepare_pair_axes(
                panel,
                marks.ranges.map(Some),
                [None, None],
            )?);
            Ok(PreparedFamily::Euler(Box::new(marks)))
        }
        PlotKind::Upset => {
            let occurrence = &panel.scope.occurrence;
            let owner = crate::elements::ElementRef::layer(
                &occurrence.root,
                &occurrence.ancestors,
                &occurrence.placement,
                &source.identity,
                crate::elements::ElementMount::Scientific(crate::elements::LayerSlot::Primary),
                &panel.scope.panel_path(),
                &occurrence.declaring_panel,
            );
            let marks = crate::plots::upset::prepare(source, &owner)?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "UpSet set and displayed intersection counts are bounded"
            )]
            let d = marks.displayed_indices.len().max(1) as f64;
            #[expect(
                clippy::cast_precision_loss,
                reason = "UpSet set and displayed intersection counts are bounded"
            )]
            let k = marks.set_keys.len().max(1) as f64;
            panel.axes = Some(prepare_pair_axes(
                panel,
                [Some((0.0, d)), Some((0.0, k))],
                [None, None],
            )?);
            Ok(PreparedFamily::Upset(Box::new(marks)))
        }
        PlotKind::DataEllipse => {
            let marks = crate::plots::ellipse::prepare(source, data)?;
            panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
            Ok(PreparedFamily::DataEllipse(marks))
        }
        PlotKind::CovarianceEllipse => {
            let marks = crate::plots::ellipse::prepare(source, data)?;
            panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
            Ok(PreparedFamily::CovarianceEllipse(marks))
        }
        PlotKind::Ohlc => {
            let marks = crate::plots::ohlc::prepare(source, data)?;
            panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
            Ok(PreparedFamily::Ohlc(marks))
        }
        PlotKind::Dotplot => {
            let (marks, hues) = crate::plots::dotplot::PreparedDotplot::new(source, data, None)?;
            panel
                .categorical
                .as_mut()
                .expect("prepared color binding")
                .set_local_keys(hues)?;
            panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
            Ok(PreparedFamily::Dotplot(marks))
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
                None,
            )?,
        )),
        PlotKind::Ecdf => Ok(PreparedFamily::Ecdf(crate::plots::ecdf::PreparedEcdf::new(
            source,
            data,
            &panel.parent_orders,
            None,
        )?)),
        PlotKind::Stackplot => prepare_stack(
            panel,
            crate::plots::stackplot::PreparedStack::new(source, data)?,
        ),
        PlotKind::SummaryLine => prepare_summary_line(panel, operation),
        PlotKind::Qq => Ok(PreparedFamily::Qq(crate::plots::qq::PreparedQq::new(
            source, data,
        )?)),
        PlotKind::Stairs => Ok(PreparedFamily::Stairs(
            crate::plots::stairs::PreparedStairs::new(source, data)?,
        )),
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

#[derive(Default)]
struct ReferenceAxisConfig<'a, 'src> {
    estimate_fallback: Option<(f64, f64)>,
    explicit_training: bool,
    // Shared measurements defer numeric tick bounds to their owner.
    linked: [bool; 2],
    members: [Option<&'a crate::orchestrator::registration::CanvasAxisMember>; 2],
    labels: Option<&'a crate::formatting::Labels>,
    scientific_overlays:
        &'a [crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'src>],
    appearance: Option<&'a crate::theme::ResolvedTheme>,
    facet_cell: Option<&'a crate::layout::FacetCell>,
    temporal_axes: [Option<&'a crate::coordinates::time::PreparedTemporalAxis>; 2],
}

pub(crate) fn prepare_panel_axes(
    panel: &mut PlotRegistrationBuild<'_>,
    override_labels: bool,
    resources: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    let source = panel.source;
    let family = panel.family.as_mut().expect("prepared family");
    InteriorRoute::classify(family.kind()).validate(source)?;
    if matches!(family, PreparedFamily::Matrix(_)) {
        // Variable and density axes are already complete; there is no outer pair.
        return Ok(());
    }
    // With a mounted Joint there is no native central pair to train.
    // A measurement without a native KDE stays unset until all children
    // have registered their actual training extents.
    if source.payload.joint_panel().is_some() {
        let axes = panel.axes.as_mut().expect("prepared Marginal");
        for (axis, member) in axes.sources_mut().iter_mut().zip(&mut panel.canvas_axes) {
            axis.canvas = member.take();
        }
        return Ok(());
    }
    if override_labels {
        match family {
            PreparedFamily::Beeswarm(marks) => {
                marks.override_color_label(source, &panel.policy.labels)?;
            }
            PreparedFamily::Heatmap(marks) => {
                marks.color_label = source.prepare_color_label(Some(&panel.policy.labels))?;
            }
            _ => {}
        }
    }
    prepare_host_curves(std::slice::from_mut(panel), false, resources)?;
    let family = panel.family.as_mut().expect("prepared family");
    let config = ReferenceAxisConfig {
        explicit_training: panel.scope.facet_shrink.is_some(),
        linked: panel.policy.linked_axes.each_ref().map(Option::is_some),
        members: panel.canvas_axes.each_ref().map(Option::as_ref),
        labels: Some(&panel.policy.labels),
        scientific_overlays: &panel.scientific_overlays,
        appearance: Some(&panel.appearance),
        facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
        temporal_axes: [
            panel.scope.temporal_axes[0].as_ref(),
            panel.scope.temporal_axes[1].as_ref(),
        ],
        ..ReferenceAxisConfig::default()
    };
    let mut axes = prepare(
        source,
        &panel.scope.id,
        None,
        Some(family),
        Some(config),
        panel.axes.take(),
    )?;
    for (axis, member) in axes.sources_mut().iter_mut().zip(&mut panel.canvas_axes) {
        axis.canvas = member.take();
    }
    panel.axes = Some(axes);
    Ok(())
}

/// Collect the same independent numeric contributions as axis training. Pending
/// curves have no prepared marks yet, so cannot contribute to their own domain.
fn independent_x_window(panel: &PlotRegistrationBuild<'_>) -> crate::Result<Option<(f64, f64)>> {
    let input = crate::orchestrator::registration::PrimaryInput::new(
        panel.source.x_axis_spec(),
        panel.canvas_axes[0].as_ref(),
    );
    if let Some(window) = input.window {
        return Ok(Some(window.pair()));
    }
    let mut bounds = panel
        .axes
        .as_ref()
        .and_then(|axes| axes.coordinate())
        .and_then(|axes| axes.sources()[0].base_seed)
        .map(DisplayExtent::pair);
    collect_added_layer_numeric_bounds(
        panel.source,
        true,
        panel.scope.numeric_owner.original_facet.as_ref(),
        &panel.scientific_overlays,
        OverlayBounds::automatic(&input.spec.scale),
        &mut bounds,
    )?;
    Ok(bounds)
}

/// Resolve one occurrence per mounted curve, after every fixed-axis facet
/// contributes its data and before any curve trains the dependent axis.
fn prepare_host_curves(
    panels: &mut [PlotRegistrationBuild<'_>],
    shared_x: bool,
    resources: &crate::font::canonical::OperationContext,
) -> crate::Result<()> {
    use crate::orchestrator::scientific_overlay::{
        has_deferred_host_axis_overlays, resolve_deferred_host_axis_overlays,
    };
    if !panels.iter().any(has_deferred_host_axis_overlays) {
        return Ok(());
    }
    let mut union: Option<(f64, f64)> = None;
    if shared_x {
        for panel in panels.iter() {
            if let Some((lo, hi)) = independent_x_window(panel)? {
                union = Some(union.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
            }
        }
    }
    for panel in panels
        .iter_mut()
        .filter(|panel| has_deferred_host_axis_overlays(panel))
    {
        let range = if shared_x {
            union
        } else {
            independent_x_window(panel)?
        };
        resolve_deferred_host_axis_overlays(panel, range.filter(|(lo, hi)| lo < hi), resources)?;
    }
    Ok(())
}

/// Domain-dependent consumers see the completed group, including automatic
/// expansions from guides and scientific overlays on other members.
pub(crate) fn finish_panel(
    panel: &mut PlotRegistrationBuild<'_>,
    resources: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    let source = panel.source;
    let axes = panel.axes.as_ref().expect("prepared panel axes");
    let family = panel.family.as_mut().expect("prepared panel family");
    if let PreparedFamily::Marginal(marks) = family {
        crate::plots::marginal::finish(marks, axes)?;
    }
    if let PreparedFamily::Waterfall(marks) = family {
        marks.prepare_totals(
            crate::plots::waterfall::WaterfallTotalsPrepare {
                numeric: panel
                    .scope
                    .numeric_binding(panel.source, &panel.row_source, resources)?,
                axes: [axes.axis(panel.source, 0), axes.axis(panel.source, 1)],
                format: source.total_format_spec(),
            },
            axes.sources()[0].base_provenance == crate::layout::RangeProvenance::Shared,
        )?;
    }
    if let PreparedFamily::StageFunnel(marks) = family {
        marks.prepare_labels(crate::plots::stage_funnel::StageFunnelLabelsPrepare {
            numeric: panel
                .scope
                .numeric_binding(panel.source, &panel.row_source, resources)?,
            value_format: source.stage_value_format_spec(),
            percent_format: source.stage_percent_format_spec(),
        })?;
    }
    if let PreparedFamily::Qq(quantiles) = family {
        quantiles.validate_ranges(axes.ranges())?;
    }
    Ok(())
}

/// Complete one single-panel scientific occurrence already reserved in its host
/// registry. This is the same family/axes preparation as a standalone single
/// plot, scoped to the supplied occurrence and its own prefixed panel path.
pub(crate) fn prepare_single_plot_panel(
    panel: &mut PlotRegistrationBuild<'_>,
    resources: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    prepare_single_plot_axes(panel, resources)?;
    if panel.source.payload.joint_panel().is_some() {
        return Ok(());
    }
    finish_panel(panel, resources)
}

pub(crate) fn prepare_single_plot_axes(
    panel: &mut PlotRegistrationBuild<'_>,
    resources: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    let source = panel.source;
    let kind = source.kind();
    match kind {
        PlotKind::Scatter => {
            let (marks, ranges, cats) =
                crate::plots::scatter::PreparedScatter::new(source, panel.data(resources)?)?;
            panel.axes = Some(prepare_category_pair(panel, ranges.map(Some), cats)?);
            panel.family = Some(PreparedFamily::Scatter(marks));
        }
        PlotKind::PartialDependence
        | PlotKind::Line
        | PlotKind::Step
        | PlotKind::Trajectory
        | PlotKind::LinePath => {
            let (marks, ranges, conditions, hues) = crate::plots::line::PreparedLine::new(
                source,
                panel.data(resources)?,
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
            panel.axes = Some(prepare_category_pair(
                panel,
                ranges.map(Some),
                [conditions, None],
            )?);
            panel.family = Some(PreparedFamily::Line { kind, marks });
        }
        _ => prepare_plot_registration(panel, resources)?,
    }
    prepare_panel_axes(panel, false, resources)
}

pub(crate) fn prepare_plot<'src>(
    source: &'src PlotDescription,
    resources: &crate::font::canonical::OperationContext,
    appearance: &crate::theme::ResolvedTheme,
) -> Result<(PlotRegistryBuilder<'src>, PreparedComposition), Error> {
    let mut registry = PlotRegistryBuilder::new(resources.root_identity());
    source.configured_source_rows()?;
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
            crate::orchestrator::facets::FacetHost::Standalone,
        )?)
    };
    prepare_independent(
        source,
        &mut registry.panels,
        &composition,
        resources,
        appearance,
    )?;
    Ok((registry, composition))
}

/// Resolve one independent Plot's declarations against its mounted appearance.
pub(crate) fn reconcile_independent_scales(
    source: &PlotDescription,
    appearance: &crate::theme::ResolvedTheme,
    occurrence: usize,
) -> Result<crate::scales::resolve::ReconciledScales, Error> {
    let mut groups = Vec::new();
    crate::canvas::scale::push_plot_groups(&mut groups, source, occurrence)?;
    for (_, members) in &mut groups {
        for (_, (_, member)) in members {
            crate::scales::resolve::resolve_mounted_continuous(member, source, appearance)?;
        }
    }
    crate::scales::resolve::reconcile_mounted_groups(groups, Vec::new())
}

/// A standalone or inset Plot owns one independent set of scale groups.
pub(crate) fn prepare_independent(
    source: &PlotDescription,
    panels: &mut [PlotRegistrationBuild<'_>],
    composition: &PreparedComposition,
    resources: &crate::font::canonical::OperationContext,
    appearance: &crate::theme::ResolvedTheme,
) -> Result<(), Error> {
    crate::orchestrator::scientific_overlay::unify_plot_temporal_axes(
        panels,
        composition,
        resources.frame.as_deref(),
    )?;
    let mut reconciled_scales = reconcile_independent_scales(source, appearance, 0)?;
    reconciled_scales.resolve_categorical_defaults(
        |_| {
            Some(crate::scales::resolve::CategoricalMount {
                plot: source,
                theme: appearance,
                shared_guide_theme: None,
                guide_hidden: false,
            })
        },
        resources,
    )?;
    prepare_registered(panels, composition, resources, (&reconciled_scales, 0))?;
    if source.has_facets() {
        finish_facets(panels, resources)?;
    }
    Ok(())
}

/// Prepare one complete partition after all its occurrence windows are known.
#[expect(
    clippy::too_many_lines,
    reason = "root preparation retains per-component scientific axes and admitted point/path semantics before fonts"
)]
pub(crate) fn prepare_registered(
    panels: &mut [PlotRegistrationBuild<'_>],
    composition: &PreparedComposition,
    resources: &crate::font::canonical::OperationContext,
    (scales, occurrence): (&crate::scales::resolve::ReconciledScales, usize),
) -> Result<(), Error> {
    let source = panels[0].source;
    let source_rows = source.configured_source_rows()?;
    for panel in panels.iter_mut() {
        if !panel.source.payload.facet_scale_views.is_empty() {
            panel.source = panel.source.scale_view(&panel.scope.local_panel_path());
            panel.row_source =
                crate::data::source::RowSourceContext::new(panel.source, &panel.scope, resources);
        }
        panel.install_scales(resources, scales, occurrence)?;
        crate::scales::resolve::install_facet_channels(panel.source, &mut panel.scope)?;
        crate::orchestrator::scientific_overlay::prepare_panel_scientific_overlays(
            panel, resources,
        )?;
    }
    crate::orchestrator::scientific_overlay::populate_secondary_auto_ranges(panels)?;
    if let PreparedComposition::Facets(topology) = composition {
        // Train before preparing any panel, so even stateful width selectors
        // are called once per observed group within this facet occurrence.
        let density = crate::plots::density::Plan::train(source, None)?;
        let histogram = crate::plots::histogram::Plan::train(source)?;
        let ecdf = crate::plots::ecdf::Plan::train(source)?;
        let dotplot = crate::plots::dotplot::DotplotPlan::train(source)?;
        let mut horizon = None;
        // Parent guide order is resolved after scientific ranges. A positioned
        // distribution already needs the declaration's order for its extents.
        let distribution_order = (matches!(source.kind(), PlotKind::Histogram | PlotKind::Density)
            && source
                .payload
                .position
                .steps()
                .iter()
                .any(|s| s.kind() != crate::plots::PositionKind::Identity)
            && (source.group_col().is_some() || source.hue_col().is_some()))
        .then(|| {
            crate::data::observed_source_collectives(source, "distribution position")
                .map(|groups| groups.identities)
        })
        .transpose()?;
        let interaction_parent = (source.kind() == PlotKind::Interaction)
            .then(|| crate::data::observed_source_collectives(source, "interaction"))
            .transpose()?;
        if matches!(
            source.kind(),
            PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest
        ) {
            for panel in panels.iter_mut() {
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
            for panel in panels.iter() {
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
                        | PlotKind::Boxenplot
                        | PlotKind::Violin
                        | PlotKind::Ridgeline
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
            crate::plots::ticks::facet_levels(source)?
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
                        | PlotKind::Boxenplot
                        | PlotKind::Violin
                        | PlotKind::Ridgeline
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
        let facet = crate::data::FacetAxisSources {
            hues: hues.as_deref(),
            groups: groups.as_deref(),
            conditions: conditions.as_deref(),
        };
        for panel in panels.iter_mut() {
            let source = panel.source;
            let prepared = panel.family.take();
            let data = panel.data(resources)?;
            let family = match source.kind() {
                PlotKind::Table => {
                    return Err(crate::Error::Data("Table is not a scientific layer".into()))
                }
                PlotKind::Euler | PlotKind::Upset => {
                    return Err(crate::Error::Data(
                        "Set membership does not support generic row faceting".into(),
                    ))
                }
                PlotKind::Indicator => {
                    let numeric =
                        panel
                            .scope
                            .numeric_binding(panel.source, &panel.row_source, resources)?;
                    PreparedFamily::Indicator(crate::plots::indicator::prepare(
                        source, data, numeric,
                    )?)
                }
                PlotKind::Drawing => PreparedFamily::Drawing(crate::plots::drawing::prepare(
                    source,
                    [data.primary_input(0), data.primary_input(1)],
                    &panel.scientific_overlays,
                    [
                        panel.scope.temporal_axes[0].as_ref(),
                        panel.scope.temporal_axes[1].as_ref(),
                    ],
                    [0, 1].map(|side| panel.policy.is_measurement(side)),
                )?),
                PlotKind::Scatter => {
                    let (marks, ranges, cats) =
                        crate::plots::scatter::PreparedScatter::new(source, data)?;
                    panel.axes = Some(prepare_category_pair(panel, ranges.map(Some), cats)?);
                    PreparedFamily::Scatter(marks)
                }
                PlotKind::PartialDependence
                | PlotKind::Line
                | PlotKind::Step
                | PlotKind::Trajectory
                | PlotKind::LinePath => {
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
                    panel.axes = Some(prepare_category_pair(
                        panel,
                        ranges.map(Some),
                        [conditions, None],
                    )?);
                    PreparedFamily::Line {
                        kind: source.kind(),
                        marks,
                    }
                }
                PlotKind::Stem => {
                    let (marks, ranges, cats, hues) =
                        crate::plots::stem::PreparedStem::new(source, data, facet.conditions)?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), cats)?);
                    PreparedFamily::Stem(marks)
                }
                PlotKind::Errorbar => {
                    let (marks, ranges, cats, hues) =
                        crate::plots::errorbar::PreparedErrorbar::new(source, data)?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), cats)?);
                    PreparedFamily::Errorbar(marks)
                }
                PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => {
                    let (marks, ranges, cats, hues) = crate::plots::fills::prepare_for_strips(
                        source,
                        data,
                        facet.conditions,
                        panel
                            .parent_orders
                            .collectives
                            .as_deref()
                            .map(Vec::as_slice),
                        &mut horizon,
                    )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_category_pair(panel, ranges.map(Some), cats)?);
                    PreparedFamily::Fills {
                        kind: source.kind(),
                        marks: Box::new(marks),
                    }
                }
                PlotKind::Strip => {
                    let (marks, ranges, cats, hues) =
                        crate::plots::scatter::PreparedScatter::new_strip(
                            source,
                            data,
                            facet.conditions,
                        )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), cats)?);
                    PreparedFamily::Strip(marks)
                }
                PlotKind::Rugplot => {
                    let (marks, cats, hues) = crate::plots::rugplot::PreparedRugplot::new(
                        source,
                        data,
                        facet.conditions,
                    )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(panel, marks.ranges, cats)?);
                    PreparedFamily::Rugplot(marks)
                }
                PlotKind::Eventplot => {
                    let (marks, cats, hues) = crate::plots::eventplot::PreparedEventplot::new(
                        source,
                        data,
                        facet.conditions,
                    )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(panel, marks.ranges, cats)?);
                    PreparedFamily::Eventplot(marks)
                }
                PlotKind::Timeline => {
                    let (marks, cats, hues) =
                        crate::plots::timeline::PreparedTimeline::new(source, data)?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(panel, marks.ranges, cats)?);
                    PreparedFamily::Timeline(marks)
                }
                PlotKind::DataEllipse => {
                    let marks = crate::plots::ellipse::prepare(source, data)?;
                    panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
                    PreparedFamily::DataEllipse(marks)
                }
                PlotKind::CovarianceEllipse => {
                    let marks = crate::plots::ellipse::prepare(source, data)?;
                    panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
                    PreparedFamily::CovarianceEllipse(marks)
                }
                PlotKind::Ohlc => {
                    let marks = crate::plots::ohlc::prepare(source, data)?;
                    panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
                    PreparedFamily::Ohlc(marks)
                }
                PlotKind::Dotplot => {
                    let (marks, hues) = crate::plots::dotplot::PreparedDotplot::new(
                        source,
                        data,
                        dotplot.as_ref(),
                    )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(prepare_pair_axes(panel, marks.ranges, [None, None])?);
                    PreparedFamily::Dotplot(marks)
                }
                PlotKind::SummaryLine => prepare_summary_line(panel, resources)?,
                PlotKind::Histogram => {
                    let (marks, ranges) = crate::plots::histogram::HistogramSemantics::with_plan(
                        source,
                        data,
                        &panel.appearance,
                        histogram.as_ref(),
                        distribution_order.as_deref(),
                    )?;
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), [None, None])?);
                    PreparedFamily::Histogram(marks)
                }
                PlotKind::Density => {
                    PreparedFamily::Density(crate::plots::density::PreparedDensity::new(
                        source,
                        data,
                        distribution_order.as_deref().or_else(|| {
                            panel
                                .parent_orders
                                .collectives
                                .as_deref()
                                .map(Vec::as_slice)
                        }),
                        density.as_ref(),
                    )?)
                }
                PlotKind::Ecdf => PreparedFamily::Ecdf(crate::plots::ecdf::PreparedEcdf::new(
                    source,
                    data,
                    &panel.parent_orders,
                    ecdf.as_ref(),
                )?),
                PlotKind::Stackplot => prepare_stack(
                    panel,
                    crate::plots::stackplot::PreparedStack::new(source, data)?,
                )?,
                PlotKind::Qq => {
                    PreparedFamily::Qq(crate::plots::qq::PreparedQq::new(source, data)?)
                }
                PlotKind::Stairs => {
                    PreparedFamily::Stairs(crate::plots::stairs::PreparedStairs::new(source, data)?)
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
                PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
                    let (marks, levels) = crate::plots::heatmap::prepare(
                        source,
                        data,
                        continuous_selection(panel)?,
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
                PlotKind::CalendarHeatmap => {
                    let marks = crate::plots::calendar_heatmap::prepare(
                        source,
                        data,
                        continuous_selection(panel)?,
                        panel
                            .scope
                            .numeric_binding(source, &panel.row_source, resources)?,
                        panel.policy.continuous_materialization,
                    )?;
                    panel.axes = Some(calendar_axes(panel, &marks)?);
                    PreparedFamily::CalendarHeatmap(Box::new(marks))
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
                    let (axes, family) = waterfall_pair(panel, data, Some(facet))?;
                    if let PreparedFamily::Waterfall(ref marks) = family {
                        if let Some(categorical) = panel.categorical.as_mut() {
                            categorical.set_local_hues(marks.series.clone())?;
                        }
                    }
                    panel.axes = Some(axes);
                    family
                }
                PlotKind::StageFunnel => {
                    let (axes, family) = stage_funnel_pair(panel, data, Some(facet))?;
                    if let PreparedFamily::StageFunnel(ref marks) = family {
                        if let Some(categorical) = panel.categorical.as_mut() {
                            categorical.set_local_hues(marks.series.clone())?;
                        }
                    }
                    panel.axes = Some(axes);
                    family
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
                PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Raincloud => {
                    let (marks, categories, domains) =
                        crate::plots::categorical_distribution::PreparedDistribution::new(
                            source,
                            data,
                            Some(facet),
                        )?;
                    install_distribution_colors_and_axes(
                        panel, source, &marks, categories, domains,
                    )?;
                    PreparedFamily::Distribution {
                        kind: source.kind(),
                        marks,
                    }
                }
                PlotKind::Bar
                | PlotKind::HorizontalBar
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar => {
                    let numeric =
                        panel
                            .scope
                            .numeric_binding(source, &panel.row_source, resources)?;
                    let (marks, categories, domains) = crate::plots::bar_data::prepare_scoped(
                        source,
                        data,
                        crate::plots::bar_data::mode(source),
                        &panel.appearance,
                        Some(facet),
                        panel.significance_annotations(),
                        Some(numeric),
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
                        ([marks.training_range(), slots], [None, Some(categories)])
                    } else {
                        ([slots, marks.training_range()], [Some(categories), None])
                    };
                    panel.axes = Some(prepare_pair_axes(panel, ranges.map(Some), categories)?);
                    PreparedFamily::Bars {
                        kind: source.kind(),
                        mode: crate::plots::bar_data::mode(source),
                        marks,
                    }
                }
                PlotKind::Waffle => {
                    return Err(Error::Data("waffle requires one grid per panel".into()))
                }
                PlotKind::Matrix | PlotKind::Marginal => {
                    panel.axes = Some(prepare(
                        source,
                        &panel.scope.id,
                        Some(facet),
                        None,
                        Some(ReferenceAxisConfig {
                            members: panel.canvas_axes.each_ref().map(Option::as_ref),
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
            panel.family = Some(family);
        }
        prepare_host_curves(
            panels,
            !topology.shared_axis_members[0].is_empty(),
            resources,
        )?;
        for panel in panels.iter_mut() {
            if matches!(panel.source.kind(), PlotKind::Matrix | PlotKind::Marginal) {
                continue;
            }
            let axes = prepare(
                panel.source,
                &panel.scope.id,
                Some(facet),
                panel.family.as_ref(),
                Some(ReferenceAxisConfig {
                    explicit_training: panel.scope.facet_shrink.is_some(),
                    members: panel.canvas_axes.each_ref().map(Option::as_ref),
                    estimate_fallback,
                    scientific_overlays: &panel.scientific_overlays,
                    appearance: Some(&panel.appearance),
                    facet_cell: panel.scope.numeric_owner.original_facet.as_ref(),
                    temporal_axes: [
                        panel.scope.temporal_axes[0].as_ref(),
                        panel.scope.temporal_axes[1].as_ref(),
                    ],
                    ..ReferenceAxisConfig::default()
                }),
                panel.axes.take(),
            )?;
            panel.axes = Some(axes);
            if panel.canvas_axes.iter().any(Option::is_some) {
                let axes = panel.axes.as_mut().expect("prepared facet axes");
                for (axis, member) in axes.sources_mut().iter_mut().zip(&mut panel.canvas_axes) {
                    axis.canvas = member.take();
                }
            }
        }
        for (side, members) in topology.shared_axis_members.iter().enumerate() {
            if !members.is_empty() {
                reconcile_facet_axis(panels, side)?;
            }
        }
    } else {
        prepare_single_plot_panel(&mut panels[0], resources)?;
    }
    Ok(())
}

/// Domain-dependent consumers run after both facet and enclosing range groups.
pub(crate) fn finish_facets(
    panels: &mut [PlotRegistrationBuild<'_>],
    resources: &crate::font::canonical::OperationContext,
) -> Result<(), Error> {
    let source = panels[0].source;
    if matches!(source.kind(), PlotKind::Violin | PlotKind::Ridgeline) {
        let mut violin_panels: Vec<&mut crate::plots::violin::PreparedViolin> = Vec::new();
        for panel in panels.iter_mut() {
            if let Some(PreparedFamily::Distribution {
                marks: crate::plots::categorical_distribution::PreparedDistribution::Violin(marks),
                ..
            }) = &mut panel.family
            {
                violin_panels.push(marks);
            }
        }
        if !violin_panels.is_empty() {
            crate::plots::violin::curves::apply_cross_panel_normalization(
                source,
                &mut violin_panels,
            )?;
        }
    }
    for panel in panels.iter_mut() {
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
        if let Some(PreparedFamily::StageFunnel(marks)) = &mut panel.family {
            marks.prepare_labels(crate::plots::stage_funnel::StageFunnelLabelsPrepare {
                numeric: panel
                    .scope
                    .numeric_binding(panel.source, &panel.row_source, resources)?,
                value_format: source.stage_value_format_spec(),
                percent_format: source.stage_percent_format_spec(),
            })?;
        }
    }
    for panel in panels.iter() {
        let Some(PreparedFamily::Qq(quantiles)) = &panel.family else {
            continue;
        };
        quantiles.validate_ranges(panel.axes.as_ref().expect("prepared facet axes").ranges())?;
    }
    Ok(())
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

#[expect(
    clippy::float_cmp,
    reason = "fixed categories preserve the original derived raw AxisTick equality, including signed zero"
)]
fn reconcile_facet_axis(
    retained: &mut [PlotRegistrationBuild<'_>],
    side: usize,
) -> Result<(), Error> {
    let first = &retained[0];
    let first_source = first.source;
    let first = first.axes.as_ref().expect("prepared facet axes");
    let mut unit = crate::orchestrator::registration::SharedUnit::default();
    for panel in retained.iter() {
        let axes = panel.axes.as_ref().expect("prepared facet axes");
        if axes.categories(side).is_none() && axes.sources()[side].temporal.is_none() {
            unit.include_primary(panel, side)?;
        }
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
        for panel in retained.iter() {
            let axes = panel.axes.as_ref().expect("prepared facet axes");
            if presentation(axes, panel.source, side) != presentation(first, first_source, side) {
                return Err(Error::Data(
                    "fixed facet numeric axes require identical numeric formats and operand contexts"
                        .into(),
                ));
            }
        }
        if first.sources()[side].temporal.is_some() && first.sources()[side].positions.is_none() {
            for panel in retained.iter_mut() {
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
        let union = retained
            .iter()
            .map(|panel| panel.axes.as_ref().expect("prepared facet axes").ranges()[side])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, b| {
                (a.0.min(b.0), a.1.max(b.1))
            });
        validate_range(union)?;

        for panel in retained.iter_mut() {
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
    let inputs = [0, 1].map(|side| {
        crate::orchestrator::registration::PrimaryInput::new(
            [chart.x_axis_spec(), chart.y_axis_spec()][side],
            reference_config
                .as_ref()
                .and_then(|config| config.members[side]),
        )
    });
    let specs = inputs.map(|input| input.spec);
    let windows = inputs.map(|input| input.window.map(crate::layout::RawWindow::pair));
    let mut categories: [Option<Vec<CategoryEntry>>; 2] = [None, None];
    let mut unmeasured = [false; 2];
    let mut ranges = match chart.kind() {
        PlotKind::Table => return Err(crate::Error::Data("Table has no scientific ranges".into())),
        PlotKind::Indicator => [(0.0, 1.0), (0.0, 1.0)],
        PlotKind::Drawing => {
            let owned;
            let marks = if let Some(PreparedFamily::Drawing(marks)) = family {
                marks
            } else {
                owned = crate::plots::drawing::prepare(
                    chart, inputs, scientific_overlays, temporal_axes, [false;2],
                )?;
                &owned
            };
            categories = [marks.x_categories.clone(), marks.y_categories.clone()];
            [
                windows[0].or(marks.x_range).unwrap_or((0.0, 1.0)),
                windows[1].or(marks.y_range).unwrap_or((0.0, 1.0)),
            ]
        }
        PlotKind::Regression => {
            marks!(family, PreparedFamily::Regression(marks) => marks, "Regression axes require prepared semantics");
            let ranges = prepared_axes.as_ref().expect("prepared Regression axes").ranges();
            [
                windows[0].unwrap_or(ranges[0]),
                windows[1].unwrap_or(ranges[1]),
            ]
        }
        PlotKind::Scatter | PlotKind::Errorbar => {
            if chart.kind() == PlotKind::Scatter {
                marks!(family, PreparedFamily::Scatter(marks) => marks, "Scatter axis inputs require prepared semantics");
            } else {
                marks!(family, PreparedFamily::Errorbar(marks) => marks, "Errorbar axis inputs require prepared semantics");
            }
            let axes = prepared_axes.as_mut().expect("prepared observation axes");
            let mut ranges = axes.ranges();
            let temporal_x = axes.sources()[0].temporal.is_some();
            let temporal_y = axes.sources()[1].temporal.is_some();
            categories[0] = axes.sources_mut()[0]
                .categories
                .take()
                .map(take_host_categories);
            categories[1] = axes.sources_mut()[1]
                .categories
                .take()
                .map(take_host_categories);
            if !temporal_x && categories[0].is_none() && windows[0].is_none() {
                extend_range_with_guides(
                    chart,
                    true,
                    active_facet,
                    scientific_overlays,
                    OverlayBounds::automatic(&specs[0].scale),
                    &mut ranges[0],
                )?;
            }
            if !temporal_y && categories[1].is_none() && windows[1].is_none() {
                extend_range_with_guides(
                    chart,
                    false,
                    active_facet,
                    scientific_overlays,
                    OverlayBounds::automatic(&specs[1].scale),
                    &mut ranges[1],
                )?;
            }
            [
                if temporal_x || categories[0].is_some() {
                    ranges[0]
                } else {
                    inputs[0].physical_range(ranges[0], "x-axis")?
                },
                if temporal_y || categories[1].is_some() {
                    ranges[1]
                } else {
                    inputs[1].physical_range(ranges[1], "y-axis")?
                },
            ]
        }
        PlotKind::Histogram => {
            marks!(family, PreparedFamily::Histogram(marks) => marks, "Histogram axes require prepared semantics");
            let ranges = prepared_axes.as_ref().expect("prepared Histogram axes").ranges();
            [
                windows[0].unwrap_or(ranges[0]),
                windows[1].unwrap_or(ranges[1]),
            ]
        }
        PlotKind::Density => marks!(family, PreparedFamily::Density(marks) => marks, "Density axes require prepared semantics").ranges(windows)?,
        PlotKind::Ecdf => marks!(family, PreparedFamily::Ecdf(marks) => marks, "Ecdf axes require prepared semantics").ranges(windows)?,
        PlotKind::Stairs => marks!(family, PreparedFamily::Stairs(marks) => marks, "Stairs axes require prepared semantics").ranges(windows)?,
        PlotKind::Qq => marks!(family, PreparedFamily::Qq(marks) => marks, "Qq axes require prepared semantics").ranges(windows)?,
        PlotKind::Stackplot | PlotKind::PartialDependence | PlotKind::Line | PlotKind::Step | PlotKind::SummaryLine | PlotKind::Trajectory | PlotKind::LinePath => {
            let axes = prepared_axes.as_mut().expect("prepared line axes");
            categories[0] = axes.sources_mut()[0]
                .categories
                .take()
                .map(take_host_categories);
            let mut ranges = axes.ranges();
            let temporal_x = axes.sources()[0].temporal.is_some();
            let temporal_y = axes.sources()[1].temporal.is_some();
            if categories[0].is_none() && !temporal_x && windows[0].is_none() {
                extend_range_with_guides(
                    chart,
                    true,
                    active_facet,
                    scientific_overlays,
                    OverlayBounds::automatic(&specs[0].scale),
                    &mut ranges[0],
                )?;
            }
            if !temporal_y && windows[1].is_none() {
                extend_range_with_guides(
                    chart,
                    false,
                    active_facet,
                    scientific_overlays,
                    OverlayBounds::automatic(&specs[1].scale),
                    &mut ranges[1],
                )?;
            }
            [
                windows[0].unwrap_or(ranges[0]),
                windows[1].unwrap_or(ranges[1]),
            ]
        }
        PlotKind::Marginal => {
            marks!(reference, PreparedFamily::Marginal(marks) => marks, "marginal axes require retained semantics");
            prepared_axes.as_ref().expect("prepared Marginal axes").ranges()
        }
        PlotKind::Stem
        | PlotKind::Rugplot
        | PlotKind::Strip
        | PlotKind::Eventplot | PlotKind::Dotplot | PlotKind::Timeline | PlotKind::DataEllipse | PlotKind::CovarianceEllipse | PlotKind::Ohlc
        | PlotKind::Horizon | PlotKind::Area
        | PlotKind::Ribbon
        | PlotKind::FillBetween => {
            match chart.kind() {
                PlotKind::Stem => {
                    marks!(family, PreparedFamily::Stem(marks) => marks, "Stem axes require prepared semantics");
                }
                PlotKind::Rugplot => {
                    marks!(family, PreparedFamily::Rugplot(marks) => marks, "Rugplot axes require prepared semantics");
                }
                PlotKind::Strip => {
                    marks!(family, PreparedFamily::Strip(marks) => marks, "Strip axes require prepared semantics");
                }
                PlotKind::Eventplot => {
                    marks!(family, PreparedFamily::Eventplot(marks) => marks, "Eventplot axes require prepared semantics");
                }
                PlotKind::Dotplot => {
                    marks!(family, PreparedFamily::Dotplot(marks) => marks, "Dotplot axes require prepared semantics");
                }
                PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween => {
                    marks!(family, PreparedFamily::Fills { marks, .. } => marks, "Fills axes require prepared semantics");
                }
                PlotKind::Timeline => {
                    marks!(family, PreparedFamily::Timeline(marks) => marks, "Timeline axes require prepared semantics");
                }
                PlotKind::DataEllipse => {
                    marks!(family, PreparedFamily::DataEllipse(marks) => marks, "ellipse axes require prepared semantics");
                }
                PlotKind::CovarianceEllipse => {
                    marks!(family, PreparedFamily::CovarianceEllipse(marks) => marks, "ellipse axes require prepared semantics");
                }
                PlotKind::Ohlc => {
                    marks!(family, PreparedFamily::Ohlc(marks) => marks, "OHLC axes require prepared semantics");
                }
                _ => unreachable!(),
            }
            let axes = prepared_axes.as_mut().expect("prepared position axes");
            let mut ranges = [(0., 0.); 2];
            for (side, source) in axes.sources_mut().iter_mut().enumerate() {
                categories[side] = source.categories.take().map(take_host_categories);
                let mut observed = source.base_seed.map(DisplayExtent::pair);
                if categories[side].is_some() || source.temporal.is_some() {
                    ranges[side] = windows[side].or(observed).expect("prepared position domain");
                    continue;
                }
                if windows[side].is_none() {
                    collect_added_layer_numeric_bounds(
                        chart, side == 0, active_facet, scientific_overlays,
                        OverlayBounds::automatic(&specs[side].scale), &mut observed,
                    )?;
                }
                ranges[side] = if let Some(extent) = observed {
                    inputs[side].physical_range(extent, ["x-axis", "y-axis"][side])?
                } else if let Some(window) = windows[side] {
                    window
                } else {
                    // An edge tick has no perpendicular data. Use a local
                    // display interval only when no layer supplies that axis.
                    unmeasured[side] = true;
                    let scale = &specs[side].scale;
                    (scale.inverse(0.)?, scale.inverse(1.)?)
                };
            }
            ranges
        }
        PlotKind::Bar
        | PlotKind::StackedBar
        | PlotKind::HorizontalBar
        | PlotKind::StackedHorizontalBar => {
            let marks = marks!(reference, PreparedFamily::Bars { marks, .. } => marks, "bar axes require prepared semantics");
            let range = marks.training_range();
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
            let value_side = usize::from(!horizontal);
            let temporal = prepared_axes
                .as_ref()
                .and_then(|axes| axes.sources()[value_side].temporal.as_ref())
                .or(temporal_axes[value_side]);
            let values = if let Some(frame) = temporal {
                if let Some(window) = windows[value_side] {
                    window
                } else {
                    frame.display_extent()?
                }
            } else {
                crate::layout::anchored_auto_range(range, windows[value_side], 0.0)?
            };
            if horizontal {
                [values, slots]
            } else {
                [slots, values]
            }
        }
        PlotKind::Boxplot
        | PlotKind::Boxenplot
        | PlotKind::Violin
        | PlotKind::Ridgeline
        | PlotKind::Raincloud => {
            let marks = marks!(reference, PreparedFamily::Distribution { marks, .. } => marks, "categorical distribution axes require retained semantics");
            let horizontal = chart.kind() == PlotKind::Ridgeline
                || (chart.kind() == PlotKind::Violin
                    && chart.violin_orientation() == crate::coordinates::Orientation::Horizontal);
            let cat_axis = usize::from(horizontal);
            let val_axis = 1 - cat_axis;
            let levels = take_host_categories(
                prepared_axes
                    .as_mut()
                    .expect("prepared distribution axes")
                    .sources_mut()[cat_axis]
                    .categories
                    .take()
                    .expect("prepared distribution categories"),
            );
            let values = marks.range();
            let slots = if chart.kind() == PlotKind::Ridgeline {
                crate::plots::ridgeline::y_slot_range(levels.len(), chart.ridgeline_spec())
            } else {
                (0.0, levels.len() as f64)
            };
            categories[cat_axis] = Some(levels);
            let val_range = inputs[val_axis].physical_range(values, ["x-axis", "y-axis"][val_axis])?;
            if horizontal {
                [val_range, slots]
            } else {
                [slots, val_range]
            }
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
                inputs[0].physical_range(marks.range, "x-axis")?,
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
            [slots, inputs[1].physical_range(marks.range, "y-axis")?]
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
            let slots = windows[1].unwrap_or((0.0, levels.len() as f64));
            categories[1] = Some(levels);
            [
                inputs[0].physical_range(marks.x_data, "x-axis")?,
                slots,
            ]
        }
        PlotKind::Waffle => {
            let marks = marks!(reference, PreparedFamily::Waffle(marks) => marks, "waffle requires retained grid");
            [(0.0, marks.columns as f64), (0.0, marks.rows as f64)]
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
            let slots = windows[1].unwrap_or((0.0, levels.len() as f64));
            categories[1] = Some(levels);
            [
                inputs[0].physical_range(marks.range, "x-axis")?,
                slots,
            ]
        }
        PlotKind::StageFunnel => {
            let marks = marks!(reference, PreparedFamily::StageFunnel(marks) => marks, "stage_funnel axes require retained semantics");
            let levels = take_host_categories(
                prepared_axes
                    .as_mut()
                    .expect("prepared StageFunnel axes")
                    .sources_mut()[1]
                    .categories
                    .take()
                    .expect("prepared StageFunnel categories"),
            );
            let slots = windows[1].unwrap_or((0.0, levels.len() as f64));
            categories[1] = Some(levels);
            [windows[0].unwrap_or(marks.x_range), slots]
        }
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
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
        PlotKind::CalendarHeatmap => prepared_axes.as_ref().expect("prepared calendar axes").ranges(),
        PlotKind::Matrix => {
            return Err(Error::Render(
                "Matrix has no single panel axis owner".into(),
            ))
        }
        PlotKind::Euler => marks!(reference, PreparedFamily::Euler(marks) => marks, "Euler requires prepared semantics").ranges,
        PlotKind::Upset => {
            let marks = marks!(reference, PreparedFamily::Upset(marks) => marks, "UpSet axes require prepared semantics");
            [
                (0.0, marks.displayed_indices.len().max(1) as f64),
                (0.0, marks.set_keys.len().max(1) as f64),
            ]
        }
    };
    // Individual observations already occupy their physical coordinates.
    // Only grouped marks need to replace discrete slots with native positions.
    if let Some((side, entries)) = chart
        .native_positions()
        .and_then(|(_, side)| categories[side].take().map(|entries| (side, entries)))
    {
        let source = &mut prepared_axes.as_mut().expect("grouped axes").sources_mut()[side];
        let groups = group_source(entries, Vec::new());
        let positions = super::positions::NativePositions::prepare(
            chart,
            side,
            groups,
            source.temporal.as_ref(),
            &specs[side].scale,
        )?;
        let bars = match reference {
            Some(PreparedFamily::Bars { marks, .. }) => reference_config
                .as_ref()
                .and_then(|config| config.appearance)
                .map(|appearance| (marks, appearance)),
            _ => None,
        };
        ranges[side] = if let Some(window) = windows[side] {
            window
        } else if specs[side].temporal_window.is_some() {
            source
                .temporal
                .as_ref()
                .expect("typed temporal window")
                .display_extent()?
        } else {
            positions.extent(chart, source.temporal.as_ref(), bars)?
        };
        source.positions = Some(Box::new(positions));
    }
    let ReferenceAxisConfig {
        members,
        linked,
        labels,
        explicit_training,
        ..
    } = reference_config.unwrap_or_default();
    // On a nonlinear scale, linear padding can cross the scale boundary.
    // Always start with the retained unpadded physical quantity, never the
    // display seed of this panel or of another member of its range group.
    // These families also supply linear or zero-anchored seeds on ordinary
    // panels. A real baseline belongs to the extent; a synthetic zero from
    // linear padding must never be transformed into a logarithmic coordinate.
    let linear_seed = matches!(
        family,
        Some(
            PreparedFamily::Ecdf(_)
                | PreparedFamily::Qq(_)
                | PreparedFamily::Stairs(_)
                | PreparedFamily::Regression(_)
                | PreparedFamily::Bars { .. }
        )
    );
    if explicit_training || linear_seed {
        for (side, input) in inputs.iter().enumerate() {
            if !input.spec.scale.is_nonlinear()
                || chart.native_positions().is_some_and(|(_, i)| i == side)
            {
                continue;
            }
            if let Some(extent) = family.and_then(|marks| marks.statistical_extent(side)) {
                let axis = if side == 0 { "x-axis" } else { "y-axis" };
                ranges[side] = input.physical_range(extent, axis)?;
            }
        }
    }
    let logarithmic =
        chart.kind() == PlotKind::Forest && chart.axis_scale_spec() == AxisScale::Log10;
    let provenance = inputs.map(|input| {
        if input.window.is_some() || input.spec.temporal_window.is_some() {
            crate::layout::RangeProvenance::Configured
        } else {
            crate::layout::RangeProvenance::Automatic
        }
    });
    // Extend automatic numeric ranges and union unseen automatic category levels from
    // attached Authored and Scientific layers across ALL compatible single-panel families.
    if !chart.added_layers_spec().is_empty() {
        let already_extended_numeric = matches!(
            chart.kind(),
            PlotKind::Rugplot
                | PlotKind::Eventplot
                | PlotKind::Dotplot
                | PlotKind::Timeline
                | PlotKind::DataEllipse
                | PlotKind::CovarianceEllipse
                | PlotKind::Ohlc
                | PlotKind::Stem
                | PlotKind::Stackplot
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
                | PlotKind::Scatter
                | PlotKind::Strip
                | PlotKind::PartialDependence
                | PlotKind::Line
                | PlotKind::Step
                | PlotKind::Trajectory
                | PlotKind::LinePath
        );
        for side in 0..2 {
            if provenance[side] != crate::layout::RangeProvenance::Automatic {
                if inputs[side].grouped
                    && windows[side].is_some()
                    && specs[side].scale.is_nonlinear()
                    && chart.kind() != PlotKind::Drawing
                {
                    let mut observed = None;
                    collect_added_layer_numeric_bounds(
                        chart,
                        side == 0,
                        active_facet,
                        scientific_overlays,
                        OverlayBounds::Observed,
                        &mut observed,
                    )?;
                    if let Some(range) = observed {
                        specs[side].scale.validate_observations(range)?;
                    }
                }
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
                )?;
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
                    OverlayBounds::automatic(&specs[side].scale),
                    &mut acc,
                )?;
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
        if members[side].is_none() && categories[side].is_none() && !(logarithmic && side == 0) {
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
                        | PlotKind::ConfusionMatrix
                );
            let retained =
                crate::layout::panel::category_ticks(display, is_drawing, reverse, AxisTick::new)?;
            prepared_categories[side] = Some(group_source(levels, retained));
        }
        let spec = &specs[side];
        if let Some(exact) = &spec.exact_ticks {
            // A local seed precedes range reconciliation and panel-specific
            // axis edits. Validate these ticks in the actual axis plan instead.
            if members[side].is_some() || linked[side] || facet.is_some() {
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
    let policies = chart
        .payload
        .axis_order
        .pair(crate::layout::range_policies(chart.kind()));
    let mut axes = prepared_axes.unwrap_or_else(|| {
        PreparedAxesOwner::Pair(PreparedAxes {
            sources: std::array::from_fn(|side| PreparedAxisSource {
                canvas: None,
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
                positions: None,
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
        source.range_policy = if source.positions.is_some() {
            crate::layout::RangePolicy::ContinuousMargin
        } else if categories.is_some() {
            crate::layout::RangePolicy::CategorySlots
        } else {
            policies[side]
        };
        // A local display interval must never train a linked measurement.
        let untrained = linked[side]
            && (unmeasured[side]
                || matches!(family, Some(PreparedFamily::Indicator(_)))
                || matches!(family, Some(PreparedFamily::Drawing(m)) if [m.x_range, m.y_range][side].is_none()));
        source.base_seed = (!untrained).then_some(DisplayExtent {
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
    bounds: OverlayBounds,
    range: &mut (f64, f64),
) -> crate::Result<()> {
    let mut include = |value: f64| {
        if value.is_finite() {
            range.0 = range.0.min(value);
            range.1 = range.1.max(value);
        }
    };
    // Include finite numeric coordinates contributed by overlaid/added authored and
    // native scientific layers assigned to the primary axis (`DomainUse::Include` / `XOnly` / `YOnly`, `B04`).
    let mut acc = None;
    collect_added_layer_numeric_bounds(
        chart,
        is_x,
        facet_cell,
        scientific_overlays,
        bounds,
        &mut acc,
    )?;
    if let Some((lo, hi)) = acc {
        include(lo);
        include(hi);
    }
    Ok(())
}

fn collect_added_layer_numeric_bounds(
    chart: &PlotDescription,
    is_x: bool,
    facet_cell: Option<&crate::layout::FacetCell>,
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    kind: OverlayBounds,
    acc: &mut Option<(f64, f64)>,
) -> crate::Result<()> {
    let default_path = crate::layout::PanelPath::root();
    let active_path = facet_cell.map(|c| crate::layout::PanelPath::root().facet(c.clone()));
    let path_ref = active_path.as_ref().unwrap_or(&default_path);
    for entry in chart.added_layers_spec() {
        if entry
            .guide()
            .is_some_and(|guide| !guide.matches_destination(chart, facet_cell))
        {
            continue;
        }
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
                for layer in crate::orchestrator::scientific_overlay::stat::views(
                    scientific_overlays,
                    entry.slot,
                    layer,
                ) {
                    let row_mask = layer.row_mask(facet_cell);
                    let axis = if is_x {
                        chart.x_axis_spec()
                    } else {
                        chart.y_axis_spec()
                    };
                    layer.axis_numeric_bounds_for_axis(
                        is_x,
                        None,
                        row_mask.as_deref(),
                        Some(&axis.scale),
                        acc,
                    )?;
                }
            }
            crate::builder::AddedLayerContent::Scientific(_) => {
                if let Some(ov) = crate::orchestrator::scientific_overlay::find_prepared_overlay(
                    scientific_overlays,
                    entry.slot,
                ) {
                    crate::orchestrator::scientific_overlay::overlay_axis_bounds(
                        kind, ov, is_x, acc,
                    );
                }
            }
        }
    }
    Ok(())
}

fn collect_added_layer_categories(
    chart: &PlotDescription,
    is_x: bool,
    facet_cell: Option<&crate::layout::FacetCell>,
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    out: &mut Vec<CategoryEntry>,
) -> crate::Result<()> {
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
                for layer in crate::orchestrator::scientific_overlay::stat::views(
                    scientific_overlays,
                    entry.slot,
                    layer,
                ) {
                    let row_mask = layer.row_mask(facet_cell);
                    let target_axis = if is_x {
                        crate::coordinates::AxisRef::X
                    } else {
                        crate::coordinates::AxisRef::Y
                    };
                    layer.visit_axis_values(is_x, &target_axis, |col, include_bounds| {
                        if include_bounds {
                            push_authored_axis_categories(
                                chart,
                                Some(col),
                                row_mask.as_deref(),
                                out,
                            );
                        }
                        Ok(())
                    })?;
                }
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
    Ok(())
}

fn prepare_stack(
    panel: &mut PlotRegistrationBuild<'_>,
    marks: crate::plots::stackplot::PreparedStack,
) -> crate::Result<PreparedFamily> {
    panel
        .categorical
        .as_mut()
        .expect("prepared stack colors")
        .set_local_keys(marks.levels.clone())?;
    panel.axes = Some(prepare_pair_axes(
        panel,
        marks.ranges.map(Some),
        [None, None],
    )?);
    Ok(PreparedFamily::Stackplot(marks))
}
