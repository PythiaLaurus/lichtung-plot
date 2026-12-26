//! Occurrence-local color inputs are independent of scientific and guide order.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::builder::{AddedLayerContent, PlotDescription};
use crate::data::category::{CategoryDomain, RawField};
use crate::data::RawKey;
use crate::elements::LayerSlot;
use crate::font::canonical::OperationContext;
use crate::plots::PlotKind;
use crate::scales::{CategoricalColorScale, ColorChannel, ScaleChannel};
use crate::theme::{
    CategoricalBackgrounds, CategoricalConditions, CategoricalUse, CategoryColors, ResolvedTheme,
};
use crate::{Error, Result};

use super::{PlotRegistrationBuild, PreparedFamily};

#[derive(Debug)]
pub(crate) enum CategoricalDomainSource {
    Prepared(Arc<CategoryDomain>),
    Axis(super::AxisSlot),
    DistributionFacetCategories,
    Observed,
}

#[derive(Debug)]
enum CategoricalColorSource {
    Explicit(CategoricalColorScale),
    Theme,
}

#[derive(Clone, Copy)]
pub(crate) enum CategoryRows<'a> {
    All,
    Slots(&'a [usize]),
    Mask(&'a [bool]),
}

#[derive(Debug, Clone)]
pub(crate) struct LocalCategoryEntry {
    pub(crate) token: String,
    pub(crate) key: RawKey,
    pub(crate) slot: usize,
}

#[derive(Debug)]
pub(crate) struct PreparedCategoryChannel {
    colors: Arc<CategoryColors>,
    entries: Vec<LocalCategoryEntry>,
    labels: Vec<String>,
    pub(crate) key_alpha: f64,
}

impl PreparedCategoryChannel {
    pub(crate) fn colors_arc(&self) -> &Arc<CategoryColors> {
        &self.colors
    }

    pub(crate) fn entries(&self) -> &[LocalCategoryEntry] {
        &self.entries
    }

    pub(crate) fn labels(&self) -> &[String] {
        &self.labels
    }

    pub(crate) fn dedup_signature(&self) -> String {
        format!(
            "{}|{}|{:?}|{:?}",
            self.colors.mapping_signature(),
            self.key_alpha,
            self.entries,
            self.labels
        )
    }
}

#[derive(Debug)]
pub(crate) struct CategoricalBinding {
    pub(crate) local: CategoricalDomainSource,
    pub(crate) parent: Option<Arc<CategoryDomain>>,
    field: Option<RawField>,
    source: Option<crate::CategoryValues>,
    selection: CategoricalColorSource,
    shared: Option<std::sync::Arc<CategoricalColorScale>>,
    shared_auxiliary_cue: bool,
    shared_order: Option<std::sync::Arc<Vec<crate::data::RawKey>>>,
    resolved: Option<Arc<CategoryColors>>,
}

impl CategoricalBinding {
    pub(crate) fn for_source(source: &PlotDescription) -> Option<Self> {
        let supported = matches!(
            source.kind(),
            PlotKind::Bar
                | PlotKind::HorizontalBar
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar
                | PlotKind::Line
                | PlotKind::Step
                | PlotKind::PartialDependence
                | PlotKind::SummaryLine
                | PlotKind::Trajectory
                | PlotKind::Stackplot
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
                | PlotKind::LinePath
                | PlotKind::Stem
                | PlotKind::Errorbar
                | PlotKind::Scatter
                | PlotKind::Strip
                | PlotKind::Histogram
                | PlotKind::Density
                | PlotKind::Ecdf
                | PlotKind::Rugplot
                | PlotKind::Eventplot
                | PlotKind::Dotplot
                | PlotKind::Timeline
                | PlotKind::DataEllipse
                | PlotKind::CovarianceEllipse
                | PlotKind::Ohlc
                | PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Raincloud
                | PlotKind::Interaction
                | PlotKind::Marginal
                | PlotKind::Waffle
                | PlotKind::Matrix
        ) || (matches!(source.kind(), PlotKind::Waterfall | PlotKind::StageFunnel)
            && source.series_values().is_some());
        if !supported {
            return None;
        }
        let selection = source
            .categorical_color_scale_spec()
            .filter(|_| !source.colors_by_sign())
            .cloned()
            .map_or(
                CategoricalColorSource::Theme,
                CategoricalColorSource::Explicit,
            );
        Some(Self {
            local: Self::local_domain(source),
            parent: None,
            field: source.categorical_field(),
            source: source.color_category_values().cloned(),
            selection,
            shared: None,
            shared_auxiliary_cue: false,
            shared_order: None,
            resolved: None,
        })
    }

    fn local_domain(source: &PlotDescription) -> CategoricalDomainSource {
        match source.kind() {
            PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar
                if source.hue_dimension_key().is_none() =>
            {
                CategoricalDomainSource::Axis(super::AxisSlot::Pair(
                    if matches!(
                        source.kind(),
                        PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
                    ) {
                        crate::layout::AxisSide::Left
                    } else {
                        crate::layout::AxisSide::Bottom
                    },
                ))
            }
            PlotKind::Boxplot
            | PlotKind::Boxenplot
            | PlotKind::Violin
            | PlotKind::Ridgeline
            | PlotKind::Raincloud
                if source.hue_dimension_key().is_none() =>
            {
                if source.has_facets()
                    && source.raincloud_geometry_input().is_none()
                    && source.boxplot_summary_input().is_none()
                    && source.boxenplot_summary_input().is_none()
                    && source.supplied_profiles_input().is_none()
                {
                    CategoricalDomainSource::DistributionFacetCategories
                } else {
                    let side = if source.kind() == PlotKind::Ridgeline
                        || (source.kind() == PlotKind::Violin
                            && source.violin_orientation()
                                == crate::coordinates::Orientation::Horizontal)
                    {
                        crate::layout::AxisSide::Left
                    } else {
                        crate::layout::AxisSide::Bottom
                    };
                    CategoricalDomainSource::Axis(super::AxisSlot::Pair(side))
                }
            }
            _ => CategoricalDomainSource::Observed,
        }
    }

    pub(crate) fn install_shared(
        &mut self,
        scale: Option<std::sync::Arc<CategoricalColorScale>>,
        order: Option<std::sync::Arc<Vec<crate::data::RawKey>>>,
        auxiliary_cue: bool,
    ) {
        if scale.is_some() {
            self.shared = scale;
            self.shared_auxiliary_cue = auxiliary_cue;
        }
        if order.is_some() {
            self.shared_order = order;
        }
    }

    pub(crate) fn set_local_hues(&mut self, hues: Vec<String>) -> Result<()> {
        if !hues.is_empty() || matches!(self.local, CategoricalDomainSource::Observed) {
            self.local = CategoricalDomainSource::Prepared(crate::data::source::source_arc(
                self.domain(hues)?,
            )?);
        }
        Ok(())
    }

    fn domain(&self, levels: impl IntoIterator<Item = impl AsRef<str>>) -> Result<CategoryDomain> {
        let mut levels = levels.into_iter().peekable();
        if levels.peek().is_none() {
            return Ok(CategoryDomain {
                ordered: Vec::new(),
            });
        }
        let (field, source) = self
            .field
            .as_ref()
            .zip(self.source.as_ref())
            .ok_or_else(|| Error::Render("categorical domain has no original source".into()))?;
        CategoryDomain::from_source(field, levels, source)
    }

    pub(crate) fn set_local_keys(
        &mut self,
        ordered: Vec<crate::data::category::CategoryKey>,
    ) -> Result<()> {
        self.local =
            CategoricalDomainSource::Prepared(crate::data::source::source_arc(CategoryDomain {
                ordered,
            })?);
        Ok(())
    }

    pub(crate) fn local_values(&self) -> impl Iterator<Item = &str> + Clone {
        let domain = match &self.local {
            CategoricalDomainSource::Prepared(domain) => Some(domain.as_ref()),
            _ => None,
        };
        domain.into_iter().flat_map(CategoryDomain::values)
    }

    pub(crate) fn axis_categories<'a>(
        &self,
        axes: &'a super::PreparedAxesOwner,
    ) -> Option<&'a [String]> {
        match self.local {
            CategoricalDomainSource::Axis(super::AxisSlot::Pair(side)) => Some(
                axes.groups(usize::from(side == crate::layout::AxisSide::Left))
                    .expect("prepared categorical color axis")
                    .primary_levels(),
            ),
            _ => None,
        }
    }

    pub(crate) fn local_len(&self) -> usize {
        match &self.local {
            CategoricalDomainSource::Prepared(domain) => domain.ordered.len(),
            _ => 0,
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &str> + Clone {
        self.parent
            .as_deref()
            .into_iter()
            .flat_map(CategoryDomain::values)
            .chain(self.local_values().filter(|_| self.parent.is_none()))
    }

    pub(crate) fn resolved_colors(&self) -> Option<&Arc<CategoryColors>> {
        self.resolved.as_ref()
    }

    pub(crate) fn resolved_slot_for_token(&self, token: &str) -> Option<usize> {
        self.resolved
            .as_ref()
            .and_then(|colors| colors.index_of_token(token))
    }

    pub(crate) fn resolve<'a>(
        &self,
        values: impl Iterator<Item = &'a str> + Clone,
        theme: &ResolvedTheme,
        operation: &OperationContext,
    ) -> Result<Arc<CategoryColors>> {
        if let Some(colors) = &self.resolved {
            return Ok(Arc::clone(colors));
        }
        self.resolve_for(values, theme, operation)
    }

    pub(crate) fn resolve_for<'a>(
        &self,
        values: impl Iterator<Item = &'a str> + Clone,
        theme: &ResolvedTheme,
        operation: &OperationContext,
    ) -> Result<Arc<CategoryColors>> {
        let palette = theme.color_scales.get_qualitative();
        let selection = self.shared.as_deref().or(match &self.selection {
            CategoricalColorSource::Explicit(selection) => Some(selection),
            CategoricalColorSource::Theme => None,
        });
        let (domain, active) = self.resolve_domain_and_active(values)?;
        let resolved = CategoryColors::resolve_domain_active(
            &domain,
            active.as_ref(),
            palette,
            selection,
            operation,
        )?
        .with_auxiliary_cue(self.shared.is_some() && self.shared_auxiliary_cue);
        Ok(Arc::new(resolved))
    }

    fn resolve_domain_and_active<'a>(
        &self,
        values: impl Iterator<Item = &'a str> + Clone,
    ) -> Result<(CategoryDomain, Option<HashSet<RawKey>>)> {
        if let Some(order) = &self.shared_order {
            if let Some(resolved) = self.shared_domain(order.as_slice(), values.clone())? {
                return Ok(resolved);
            }
            let active = self.prepared_active_keys()?;
            if let Some(parent) = &self.parent {
                return Ok(((**parent).clone(), active));
            }
            return Ok((self.local_or_values_domain(values)?, active));
        }
        if let Some(parent) = &self.parent {
            return Ok(((**parent).clone(), None));
        }
        Ok((self.local_or_values_domain(values)?, None))
    }

    fn prepared_active_keys(&self) -> Result<Option<HashSet<RawKey>>> {
        if self.shared.is_some() {
            return Ok(None);
        }
        let CategoricalDomainSource::Prepared(domain) = &self.local else {
            return Ok(None);
        };
        let mut keys = HashSet::new();
        keys.try_reserve(domain.ordered.len())
            .map_err(|_| Error::Render("cannot reserve local categorical keys".into()))?;
        for key in &domain.ordered {
            keys.insert(key.raw_key().clone());
        }
        Ok(Some(keys))
    }

    fn local_or_values_domain<'a>(
        &self,
        values: impl Iterator<Item = &'a str> + Clone,
    ) -> Result<CategoryDomain> {
        if let CategoricalDomainSource::Prepared(domain) = &self.local {
            return Ok((**domain).clone());
        }
        self.domain(values)
    }

    /// Project one shared order onto actual local tokens and return the local
    /// active keys for Domain sharing; Full sharing still requires the union.
    fn shared_domain<'a>(
        &self,
        order: &[RawKey],
        values: impl Iterator<Item = &'a str> + Clone,
    ) -> Result<Option<(CategoryDomain, Option<HashSet<RawKey>>)>> {
        let (Some(field), Some(source)) = (&self.field, &self.source) else {
            return Ok(None);
        };
        let base = CategoryDomain::from_raw_order(field, order)?;
        if let CategoricalDomainSource::Prepared(local) = &self.local {
            let projected = base.project_for_tokens(
                field,
                local.ordered.iter().map(|key| (key.raw_key(), key.token())),
            )?;
            let active = if self.shared.is_some() {
                None
            } else {
                Some(
                    local
                        .ordered
                        .iter()
                        .map(|key| key.raw_key().clone())
                        .collect(),
                )
            };
            return Ok(Some((projected, active)));
        }
        let local_values: Vec<&'a str> = values.collect();
        if local_values.is_empty() {
            return Ok(Some((base.project_for(field, source)?, None)));
        }
        let keys = source.level_keys()?;
        let mut key_by_level = HashMap::new();
        key_by_level
            .try_reserve(source.levels().len())
            .map_err(|_| Error::Render("cannot reserve categorical level index".into()))?;
        for (level, key) in source.levels().iter().zip(keys.iter()) {
            key_by_level.insert(level.as_str(), key);
        }
        let mut projected_pairs = Vec::new();
        crate::data::source::reserve_source(&mut projected_pairs, local_values.len())?;
        let mut active = if self.shared.is_some() {
            None
        } else {
            Some(HashSet::new())
        };
        let mut mapped = true;
        for token in local_values {
            let Some(key) = key_by_level.get(token) else {
                mapped = false;
                break;
            };
            if let Some(active) = &mut active {
                crate::operation::check()?;
                active.insert((*key).clone());
            }
            projected_pairs.push((*key, token));
        }
        if !mapped || projected_pairs.is_empty() {
            return Ok(Some((base.project_for(field, source)?, None)));
        }
        let projected = base.project_for_tokens(field, projected_pairs)?;
        Ok(Some((projected, active)))
    }
}

fn should_prepare_binding(panel: &PlotRegistrationBuild<'_>, binding: &CategoricalBinding) -> bool {
    if binding.resolved.is_some() || panel.source.colors_by_sign() {
        return false;
    }
    if binding.shared_order.is_none()
        && binding.parent.is_none()
        && matches!(binding.local, CategoricalDomainSource::Observed)
        && binding.field.is_none()
        && panel.family.as_ref().is_none_or(|family| {
            !matches!(
                family,
                PreparedFamily::Scatter(_)
                    | PreparedFamily::Strip(_)
                    | PreparedFamily::Histogram(_)
                    | PreparedFamily::Density(_)
                    | PreparedFamily::Ecdf(_)
                    | PreparedFamily::Dotplot(_)
                    | PreparedFamily::SummaryLine(_)
                    | PreparedFamily::Interaction(_)
            )
        })
    {
        return false;
    }
    true
}

fn binding_values_for_panel(panel: &PlotRegistrationBuild<'_>) -> Vec<String> {
    let Some(binding) = panel.categorical.as_ref() else {
        return Vec::new();
    };
    if binding.parent.is_some()
        || matches!(binding.local, CategoricalDomainSource::Prepared(_))
        || (binding.shared_order.is_some() && binding.shared.is_some())
    {
        return Vec::new();
    }
    if let Some(axes) = panel.axes.as_ref() {
        if let Some(categories) = binding.axis_categories(axes) {
            return categories.to_vec();
        }
        if matches!(
            binding.local,
            CategoricalDomainSource::DistributionFacetCategories
        ) {
            let cat_axis = usize::from(
                panel.source.kind() == PlotKind::Ridgeline
                    || (panel.source.kind() == PlotKind::Violin
                        && panel.source.violin_orientation()
                            == crate::coordinates::Orientation::Horizontal),
            );
            return axes
                .groups(cat_axis)
                .expect("prepared distribution categories")
                .primary_levels()
                .to_vec();
        }
    }
    let mut values = Vec::new();
    match panel.family.as_ref() {
        Some(PreparedFamily::Scatter(marks) | PreparedFamily::Strip(marks)) => {
            values.extend(marks.hue_levels().map(str::to_owned));
        }
        Some(PreparedFamily::Histogram(marks)) => {
            values.extend(marks.hue_levels().map(str::to_owned));
        }
        Some(PreparedFamily::Density(marks)) => {
            values.extend(marks.hue_levels().map(str::to_owned));
        }
        Some(PreparedFamily::Ecdf(marks)) => {
            values.extend(marks.hue_levels().map(str::to_owned));
        }
        Some(PreparedFamily::Dotplot(marks)) => {
            values.extend(marks.hue_levels().into_iter().map(str::to_owned));
        }
        Some(PreparedFamily::SummaryLine(marks)) => {
            values.extend(marks.hue_levels().map(str::to_owned));
        }
        Some(PreparedFamily::Interaction(marks)) => {
            let mut seen = HashSet::new();
            for key in marks.color_keys() {
                if seen.insert(key) {
                    values.push(key.to_owned());
                }
            }
        }
        _ => {}
    }
    values
}

struct LocalCategoryMembers {
    values: Vec<(RawKey, String)>,
    keys: HashSet<RawKey>,
}

fn visit_category_rows(
    rows: CategoryRows<'_>,
    len: usize,
    mut visit: impl FnMut(usize) -> Result<()>,
) -> Result<()> {
    match rows {
        CategoryRows::All => {
            for row in 0..len {
                visit(row)?;
            }
        }
        CategoryRows::Slots(slots) => {
            for &row in slots {
                visit(row)?;
            }
        }
        CategoryRows::Mask(mask) => {
            for (row, keep) in mask.iter().enumerate() {
                if *keep {
                    visit(row)?;
                }
            }
        }
    }
    Ok(())
}

fn collect_local_category_members(
    source: &PlotDescription,
    cats: &crate::CategoryValues,
    rows: CategoryRows<'_>,
) -> Result<LocalCategoryMembers> {
    let mut values = Vec::new();
    let mut keys = HashSet::new();
    visit_category_rows(rows, cats.len(), |row| {
        crate::operation::check()?;
        let Some(token) = cats.get(row).flatten() else {
            return Ok(());
        };
        let key = cats
            .key_at(row)
            .or_else(|| Some(source.resolve_level_key(Some(cats), token)));
        let Some(key) = key else {
            return Err(Error::Render(
                "categorical value has no original key".into(),
            ));
        };
        if keys.insert(key.clone()) {
            crate::data::source::reserve_source(&mut values, 1)?;
            values.push((key, token.to_owned()));
        }
        Ok(())
    })?;
    Ok(LocalCategoryMembers { values, keys })
}

fn first_seen_raw_keys(
    source: &PlotDescription,
    cats: &crate::CategoryValues,
    rows: CategoryRows<'_>,
) -> Result<Vec<RawKey>> {
    Ok(collect_local_category_members(source, cats, rows)?
        .values
        .into_iter()
        .map(|(key, _)| key)
        .collect())
}

pub(crate) fn local_category_count(
    source: &PlotDescription,
    cats: &crate::CategoryValues,
    rows: CategoryRows<'_>,
) -> Result<usize> {
    Ok(first_seen_raw_keys(source, cats, rows)?.len())
}

#[cfg(test)]
pub(crate) fn local_category_entries(
    source: &PlotDescription,
    cats: &crate::CategoryValues,
    colors: &CategoryColors,
    rows: CategoryRows<'_>,
) -> Result<Vec<LocalCategoryEntry>> {
    let members = collect_local_category_members(source, cats, rows)?;
    let mut entries: Vec<LocalCategoryEntry> = Vec::new();
    crate::data::source::reserve_source(&mut entries, members.values.len())?;
    for (key, token) in members.values {
        let slot = colors.index_of_key(&key).ok_or_else(|| {
            Error::Render(
                format!("categorical color domain is missing used raw key {key:?}").into(),
            )
        })?;
        entries.push(LocalCategoryEntry { token, key, slot });
    }
    crate::data::source::sort_source_by(&mut entries, |left, right| left.slot.cmp(&right.slot))?;
    Ok(entries)
}

pub(crate) fn resolve_channel_category_labels(
    source: &PlotDescription,
    entries: &[LocalCategoryEntry],
) -> Result<Vec<String>> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let labels = source.get_labels();
    let displays: Vec<Option<String>> = entries
        .iter()
        .map(|entry| {
            labels
                .source_explicit_display(&entry.token, &entry.key)
                .map(str::to_owned)
        })
        .collect();
    let refs: Vec<(&str, &RawKey, Option<&str>, bool)> = entries
        .iter()
        .zip(displays.iter())
        .map(|(entry, display)| (entry.token.as_str(), &entry.key, display.as_deref(), true))
        .collect();
    labels.resolve_key_domain("point color legend", &refs)
}

pub(crate) fn prepare_paint_category_channel(
    source: &PlotDescription,
    colors: Arc<CategoryColors>,
    keys: &[RawKey],
    alpha: f64,
) -> Result<Arc<PreparedCategoryChannel>> {
    let mut entries = Vec::new();
    crate::data::source::reserve_source(&mut entries, keys.len())?;
    for key in keys {
        crate::operation::check()?;
        let slot = colors.index_of_key(key).ok_or_else(|| {
            Error::Render(
                format!("categorical paint domain is missing used raw key {key:?}").into(),
            )
        })?;
        entries.push(LocalCategoryEntry {
            token: crate::labels::format_raw_key_display(key),
            key: key.clone(),
            slot,
        });
    }
    crate::data::source::sort_source_by(&mut entries, |left, right| left.slot.cmp(&right.slot))?;
    let labels = resolve_channel_category_labels(source, &entries)?;
    Ok(Arc::new(PreparedCategoryChannel {
        colors,
        entries,
        labels,
        key_alpha: alpha.clamp(0.0, 1.0),
    }))
}

fn primary_category_rows<'a>(panel: &'a PlotRegistrationBuild<'_>) -> CategoryRows<'a> {
    panel
        .scope
        .rows
        .selected()
        .map_or(CategoryRows::All, |(slots, _)| CategoryRows::Slots(slots))
}

/// Categorical point colors use the same role alpha as hue. Do not train
/// on row-dependent alpha, data-sized marks, or exact style edits.
fn automatic_point_alpha(panel: &PlotRegistrationBuild<'_>) -> Option<f64> {
    if !matches!(
        panel.family,
        Some(PreparedFamily::Scatter(_) | PreparedFamily::Strip(_))
    ) || panel.source.point_size_spec().is_some()
        || crate::elements::ops::has_any_primary_overrides(panel.source)
    {
        return None;
    }
    let role = panel
        .appearance
        .marks
        .get_points()
        .get_primary()
        .get_fill_alpha();
    uniform_alpha(panel, crate::alpha::AlphaTarget::Point, role)
}

fn channel_automatic_conditions(
    panel: &PlotRegistrationBuild<'_>,
    slot: LayerSlot,
    labels_needed: bool,
    background: Option<CategoricalBackgrounds>,
) -> Option<CategoricalConditions> {
    let mut backgrounds = background.filter(|bg| !labels_needed || bg.key.is_some())?;
    let (alpha, radius, aux_period) = match slot {
        LayerSlot::Primary => {
            let alpha = automatic_point_alpha(panel)?;
            let radius = panel.source.point_size_fixed_spec().unwrap_or_else(|| {
                f64::from(
                    panel
                        .appearance
                        .marks
                        .get_points()
                        .get_radii()
                        .get_scatter(),
                )
            });
            let aux_period = scatter_auxiliary_shape_allowed(panel.source, &panel.appearance)
                .then_some(CategoryColors::AUXILIARY_POINT_SHAPE_COUNT);
            (alpha, radius, aux_period)
        }
        LayerSlot::Added(slot_id) => {
            let entry = panel
                .source
                .added_layers_spec()
                .iter()
                .find(|e| e.slot == slot_id)?;
            let AddedLayerContent::Authored(layer) = &entry.content else {
                return None;
            };
            let alpha = authored_point_layer_alpha(panel.source, layer)?;
            let radius = f64::from(
                panel
                    .appearance
                    .marks
                    .get_points()
                    .get_radii()
                    .get_scatter(),
            );
            (alpha, radius, None)
        }
    };
    if !labels_needed {
        backgrounds.key = None;
    }
    Some(CategoricalConditions {
        backgrounds,
        alternate_key: None,
        usage: CategoricalUse::Point {
            alpha,
            legend_alpha: if slot == LayerSlot::Primary {
                alpha
            } else {
                1.0
            },
            radius,
            aux_period,
        },
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "preparation uses the actual routed slot, row membership and structural background"
)]
fn prepare_category_channel(
    panel: &PlotRegistrationBuild<'_>,
    slot: LayerSlot,
    cats: &crate::CategoryValues,
    rows: CategoryRows<'_>,
    layer_scale: Option<&CategoricalColorScale>,
    labels_needed: bool,
    operation: &OperationContext,
    background: Option<CategoricalBackgrounds>,
) -> Result<Arc<PreparedCategoryChannel>> {
    let concrete = if slot == LayerSlot::Primary {
        panel.source.primary_color_channel()
    } else {
        ScaleChannel::PointColor
    };
    let field = cats.raw_field();
    let members = collect_local_category_members(panel.source, cats, rows)?;
    let shared_order = panel.scope.scales.categorical_order(slot, concrete, None);
    let is_full = panel
        .scope
        .scales
        .full_group(slot, concrete, None)
        .is_some();
    let order: Vec<RawKey> = match shared_order {
        Some(order) => order.to_vec(),
        None => members.values.iter().map(|(key, _)| key.clone()).collect(),
    };
    let base = CategoryDomain::from_raw_order(&field, &order)?;
    let projected = base.project_for_tokens(
        &field,
        members
            .values
            .iter()
            .map(|(key, token)| (key, token.as_str())),
    )?;
    let colors = {
        let active = (shared_order.is_some() && !is_full).then_some(&members.keys);
        let selected = panel
            .scope
            .scales
            .categorical_scale(slot, concrete, None)
            .or(layer_scale)
            .or_else(|| panel.source.categorical_color_scale_spec());
        let palette = panel.appearance.color_scales().get_qualitative();
        // Frame preparation can replace local scope overrides. Keep its
        // current mappings until automatic colors are solved jointly there.
        let automatic = operation.frame.is_none()
            && selected.is_none()
            && !is_full
            && panel
                .appearance
                .color_scales()
                .origins
                .qualitative
                .is_some()
            && palette.capacity() == crate::theme::PaletteCapacity::Extendable;
        let conditions = automatic
            .then(|| channel_automatic_conditions(panel, slot, labels_needed, background))
            .flatten();
        if let Some(conditions) = conditions {
            CategoryColors::automatic_colors(&projected, palette, &[conditions], operation)?
        } else {
            let auxiliary = panel
                .scope
                .scales
                .categorical_auxiliary_cue(slot, concrete, None);
            CategoryColors::resolve_domain_active(&projected, active, palette, selected, operation)?
                .with_auxiliary_cue(auxiliary)
        }
    };
    let mut entries = Vec::new();
    let mut labels = Vec::new();
    if labels_needed {
        crate::data::source::reserve_source(&mut entries, members.values.len())?;
        for (key, token) in members.values {
            let slot = colors.index_of_key(&key).ok_or_else(|| {
                Error::Render(
                    format!("categorical color domain is missing used raw key {key:?}").into(),
                )
            })?;
            entries.push(LocalCategoryEntry { token, key, slot });
        }
        crate::data::source::sort_source_by(&mut entries, |left, right| {
            left.slot.cmp(&right.slot)
        })?;
        labels = resolve_channel_category_labels(panel.source, &entries)?;
    }
    Ok(Arc::new(PreparedCategoryChannel {
        colors: Arc::new(colors),
        entries,
        labels,
        key_alpha: match slot {
            LayerSlot::Primary if concrete == ScaleChannel::LineColor => panel
                .source
                .alpha_inputs()
                .get(crate::alpha::AlphaTarget::Line)
                .discrete_key_alpha(1.0),
            LayerSlot::Primary => panel
                .source
                .alpha_inputs()
                .get(crate::alpha::AlphaTarget::Point)
                .discrete_key_alpha(
                    panel
                        .appearance
                        .marks
                        .get_points()
                        .get_primary()
                        .get_fill_alpha(),
                ),
            LayerSlot::Added(_) => 1.0,
        },
    }))
}

fn authored_point_layer_alpha(
    host: &PlotDescription,
    layer: &crate::elements::scene::AuthoredLayer,
) -> Option<f64> {
    let [element] = layer.elements.as_slice() else {
        return None;
    };
    if matches!(
        host.kind(),
        PlotKind::Heatmap
            | PlotKind::ConfusionMatrix
            | PlotKind::CalendarHeatmap
            | PlotKind::Indicator
            | PlotKind::Drawing
            | PlotKind::Table
    ) || host.has_element_root()
        || crate::elements::ops::has_any_primary_overrides(host)
        || !matches!(element.kind(), crate::elements::ElementKind::Point { .. })
        || !matches!(element.get_fill(), crate::style::StyleOverride::Inherited)
        || element.local_edits.is_some()
        || element.get_blend().is_some()
    {
        return None;
    }
    let alpha = element.get_opacity().unwrap_or(1.0);
    (alpha > 0.0).then_some(alpha)
}

fn resolve_legend_key_backgrounds(
    backgrounds: &mut CategoricalBackgrounds,
    alternate_key: &mut Option<crate::theme::contrast::Background>,
    chart: &PlotDescription,
    key_theme: &ResolvedTheme,
    visible: bool,
    shared_outside_only: bool,
) -> bool {
    use crate::guides::LegendPosition;

    *alternate_key = None;
    if !visible {
        backgrounds.key = None;
        return true;
    }
    let frame = key_theme.legend.get_frame();
    let covered = |background: crate::theme::contrast::Background| {
        frame.map_or(background, |frame| background.with_cover(frame.get_fill()))
    };
    if shared_outside_only {
        let Some(key_surface) = key_theme.categorical_backgrounds().and_then(|bg| bg.key) else {
            return false;
        };
        backgrounds.key = Some(covered(key_surface));
        return true;
    }
    let position = chart.legend_position_spec();
    if position == LegendPosition::Auto || crate::decorations::plan::is_outside(position) {
        let Some(key_surface) = key_theme.categorical_backgrounds().and_then(|bg| bg.key) else {
            return false;
        };
        backgrounds.key = Some(covered(key_surface));
        if position == LegendPosition::Auto {
            // Auto can fall back inside. Compare both structural surfaces.
            *alternate_key = Some(covered(backgrounds.surface));
        }
    } else {
        backgrounds.key = Some(covered(backgrounds.surface));
    }
    true
}

#[expect(
    clippy::too_many_lines,
    reason = "dispatches categorical color usage across all plot families"
)]
fn desc_hue_usage(
    chart: &PlotDescription,
    theme: &ResolvedTheme,
    complete_band: Option<bool>,
) -> Option<CategoricalUse> {
    use crate::alpha::AlphaTarget;

    match chart.kind() {
        PlotKind::Scatter | PlotKind::Strip => {
            if chart.point_size_spec().is_some() {
                return None;
            }
            let points = theme.marks.get_points();
            let alpha = uniform_alpha_for(
                chart,
                AlphaTarget::Point,
                points.get_primary().get_fill_alpha(),
            )?;
            let radius = chart
                .point_size_fixed_spec()
                .unwrap_or_else(|| f64::from(points.get_radii().get_scatter()));
            let aux_period = scatter_auxiliary_shape_allowed(chart, theme)
                .then_some(CategoryColors::AUXILIARY_POINT_SHAPE_COUNT);
            Some(CategoricalUse::Point {
                alpha,
                legend_alpha: alpha,
                radius,
                aux_period,
            })
        }
        PlotKind::Line => {
            if chart.group_col().is_some() || chart.line_width_spec().is_some() {
                return None;
            }
            let line = theme.marks.get_data_lines().get_series_line();
            let band = theme.marks.get_fills().get_bands().get_line_band();
            let alpha = uniform_alpha_for(chart, AlphaTarget::Line, line.get_alpha())?;
            let band_alpha = if chart.line_band_configured() {
                if complete_band == Some(false) {
                    return None;
                }
                Some(uniform_alpha_for(
                    chart,
                    AlphaTarget::Fill,
                    band.get_fill_alpha(),
                )?)
            } else {
                None
            };
            let marker = if chart.markers_visible() {
                let points = theme.marks.get_points();
                let alpha = uniform_alpha_for(
                    chart,
                    AlphaTarget::Point,
                    points.get_primary().get_fill_alpha(),
                )?;
                Some((alpha, f64::from(points.get_radii().get_path())))
            } else {
                None
            };
            let aux_period = line_auxiliary_pattern_allowed(chart, theme)
                .then_some(CategoryColors::AUXILIARY_LINE_PATTERN_COUNT);
            Some(CategoricalUse::Line {
                alpha,
                width: chart
                    .line_width_fixed_spec()
                    .unwrap_or_else(|| f64::from(line.get_width())),
                band_alpha,
                marker,
                legend_alpha: line.get_alpha(),
                legend_band_alpha: band_alpha.map(|_| band.get_fill_alpha()),
                aux_period,
            })
        }
        kind @ (PlotKind::Bar
        | PlotKind::HorizontalBar
        | PlotKind::StackedBar
        | PlotKind::StackedHorizontalBar
        | PlotKind::Waffle
        | PlotKind::Waterfall
        | PlotKind::StageFunnel)
            if kind == PlotKind::Waffle || chart.hue_col().is_some() =>
        {
            let body = if matches!(kind, PlotKind::Waterfall | PlotKind::StageFunnel) {
                theme.marks.get_fills().get_bodies().get_waterfall_bar()
            } else {
                theme.marks.get_fills().get_bodies().get_bar_body()
            };
            let alpha = uniform_alpha_for(chart, AlphaTarget::Fill, body.get_fill_alpha())?;
            let horizontal = matches!(
                kind,
                PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
            );
            let breadth = crate::elements::primary_emit::resolve_bar_width_override(chart)
                .unwrap_or_else(|| {
                    theme
                        .marks
                        .get_extents()
                        .get_categories()
                        .group_span(horizontal)
                });
            let aux_period = bar_auxiliary_hatch_allowed(chart, theme)
                .then_some(CategoryColors::AUXILIARY_AREA_HATCH_COUNT);
            Some(CategoricalUse::Area {
                alpha,
                legend_alpha: body.get_fill_alpha(),
                breadth,
                aux_period,
            })
        }
        _ => None,
    }
}

fn primary_member_conditions(
    host_plot: &PlotDescription,
    channel: ScaleChannel,
    host_theme: &ResolvedTheme,
    layer_theme: &ResolvedTheme,
    shared_guide_theme: Option<&ResolvedTheme>,
    guide_hidden: bool,
    is_overlay: bool,
) -> Option<CategoricalConditions> {
    use crate::alpha::AlphaTarget;

    if host_plot.colors_by_sign()
        || host_plot.legend_content_spec().has_native_refs()
        || crate::elements::ops::has_any_primary_overrides(host_plot)
    {
        return None;
    }
    let mut backgrounds = host_theme.categorical_backgrounds()?;
    if matches!(
        host_plot.point_color_spec(),
        Some(ColorChannel::Categorical(_))
    ) && channel == ScaleChannel::PointColor
    {
        if !matches!(host_plot.kind(), PlotKind::Scatter | PlotKind::Strip)
            || host_plot.point_size_spec().is_some()
        {
            return None;
        }
        let role = layer_theme
            .marks
            .get_points()
            .get_primary()
            .get_fill_alpha();
        let alpha = uniform_alpha_for(host_plot, AlphaTarget::Point, role)?;
        let radius = host_plot
            .point_size_fixed_spec()
            .unwrap_or_else(|| f64::from(layer_theme.marks.get_points().get_radii().get_scatter()));
        let visible =
            !guide_hidden && host_plot.legend_policy_spec() != crate::guides::LegendPolicy::Hidden;
        if visible {
            backgrounds.key = Some(
                shared_guide_theme
                    .unwrap_or(host_theme)
                    .categorical_backgrounds()?
                    .key?,
            );
        } else {
            backgrounds.key = None;
        }
        let aux_period = scatter_auxiliary_shape_allowed(host_plot, layer_theme)
            .then_some(CategoryColors::AUXILIARY_POINT_SHAPE_COUNT);
        return Some(CategoricalConditions {
            backgrounds,
            alternate_key: None,
            usage: CategoricalUse::Point {
                alpha,
                legend_alpha: alpha,
                radius,
                aux_period,
            },
        });
    }
    if host_plot.point_color_spec().is_some() || host_plot.hue_col().is_none() {
        return None;
    }
    let usage = desc_hue_usage(host_plot, layer_theme, None)?;
    let visible = !is_overlay
        && !guide_hidden
        && host_plot.legend_policy_spec() != crate::guides::LegendPolicy::Hidden;
    let mut alternate_key = None;
    if !resolve_legend_key_backgrounds(
        &mut backgrounds,
        &mut alternate_key,
        host_plot,
        shared_guide_theme.unwrap_or(host_theme),
        visible,
        shared_guide_theme.is_some(),
    ) {
        return None;
    }
    Some(CategoricalConditions {
        backgrounds,
        alternate_key,
        usage,
    })
}

/// Compute automatic categorical conditions for one mounted member of a
/// `ScaleShare::Full` group before family preparation.
#[expect(
    clippy::too_many_arguments,
    reason = "Full group evaluation combines mount slot, host/layer appearances and shared guide policy"
)]
pub(crate) fn member_categorical_conditions(
    host_plot: &PlotDescription,
    slot: LayerSlot,
    channel: ScaleChannel,
    host_theme: &ResolvedTheme,
    layer_theme: &ResolvedTheme,
    shared_guide_theme: Option<&ResolvedTheme>,
    guide_hidden: bool,
    is_overlay: bool,
) -> Option<CategoricalConditions> {
    match slot {
        LayerSlot::Primary => primary_member_conditions(
            host_plot,
            channel,
            host_theme,
            layer_theme,
            shared_guide_theme,
            guide_hidden,
            is_overlay,
        ),
        LayerSlot::Added(slot_id) => {
            let entry = host_plot
                .added_layers_spec()
                .iter()
                .find(|entry| entry.slot == slot_id)?;
            match &entry.content {
                AddedLayerContent::Scientific(sci) => {
                    if matches!(
                        host_plot.kind(),
                        PlotKind::Marginal
                            | PlotKind::Matrix
                            | PlotKind::Drawing
                            | PlotKind::Indicator
                            | PlotKind::Table
                            | PlotKind::Heatmap
                            | PlotKind::CalendarHeatmap
                            | PlotKind::ConfusionMatrix
                    ) || host_plot.has_element_root()
                        || sci.from_read_element
                    {
                        return None;
                    }
                    let hidden = guide_hidden
                        || !entry.content.visible()
                        || matches!(entry.content.layer_key(), crate::elements::LayerKey::Hidden);
                    primary_member_conditions(
                        &sci.source,
                        channel,
                        host_theme,
                        layer_theme,
                        shared_guide_theme,
                        hidden,
                        true,
                    )
                }
                AddedLayerContent::Authored(layer) => {
                    let alpha = authored_point_layer_alpha(host_plot, layer)?;
                    let mut backgrounds = host_theme.categorical_backgrounds()?;
                    let visible = !guide_hidden
                        && host_plot.legend_policy_spec() != crate::guides::LegendPolicy::Hidden
                        && entry.content.visible()
                        && !matches!(entry.content.layer_key(), crate::elements::LayerKey::Hidden)
                        && matches!(layer.point_color, Some(ColorChannel::Categorical(_)));
                    if visible {
                        backgrounds.key = Some(
                            shared_guide_theme
                                .unwrap_or(host_theme)
                                .categorical_backgrounds()?
                                .key?,
                        );
                    } else {
                        backgrounds.key = None;
                    }
                    let radius = f64::from(host_theme.marks.get_points().get_radii().get_scatter());
                    Some(CategoricalConditions {
                        backgrounds,
                        alternate_key: None,
                        usage: CategoricalUse::Point {
                            alpha,
                            legend_alpha: 1.0,
                            radius,
                            aux_period: None,
                        },
                    })
                }
            }
        }
    }
}

fn panel_hue_conditions(
    panel: &PlotRegistrationBuild<'_>,
    background: Option<CategoricalBackgrounds>,
    key_theme: Option<&ResolvedTheme>,
    key_visible: bool,
    shared_outside_only: bool,
) -> Option<CategoricalConditions> {
    let chart = panel.source;
    if chart.colors_by_sign()
        || chart.point_color_spec().is_some()
        || chart.hue_col().is_none()
        || chart.legend_content_spec().has_native_refs()
        || crate::elements::ops::has_any_primary_overrides(chart)
    {
        return None;
    }
    let usage = hue_usage(panel)?;
    let mut backgrounds = background?;
    let mut alternate_key = None;
    if !resolve_legend_key_backgrounds(
        &mut backgrounds,
        &mut alternate_key,
        chart,
        key_theme.unwrap_or(&panel.appearance),
        key_visible,
        shared_outside_only,
    ) {
        return None;
    }
    Some(CategoricalConditions {
        backgrounds,
        alternate_key,
        usage,
    })
}

fn automatic_hue_conditions(
    panel: &PlotRegistrationBuild<'_>,
    background: Option<CategoricalBackgrounds>,
) -> Option<CategoricalConditions> {
    if panel.source.has_facets()
        || panel.policy.discrete_guide_use
            == crate::decorations::legend::discrete::scoped::GuideUse::SharedSuppressed
    {
        return None;
    }
    let key_visible = panel.scope.id.layer_slot.is_none() && channel_guides_visible(panel);
    panel_hue_conditions(panel, background, None, key_visible, false)
}

fn hue_usage(panel: &PlotRegistrationBuild<'_>) -> Option<CategoricalUse> {
    use crate::plots::bar_data::BarMode;

    let complete_band = match panel.family.as_ref()? {
        PreparedFamily::Line {
            kind: PlotKind::Line,
            marks,
        } => Some(marks.complete_band()),
        PreparedFamily::Scatter(_)
        | PreparedFamily::Strip(_)
        | PreparedFamily::Bars {
            mode: BarMode::Grouped | BarMode::Stacked,
            ..
        } => None,
        _ => return None,
    };
    desc_hue_usage(panel.source, &panel.appearance, complete_band)
}

fn uniform_alpha_for(
    chart: &PlotDescription,
    target: crate::alpha::AlphaTarget,
    role: f64,
) -> Option<f64> {
    let encoding = chart.alpha_inputs().get(target);
    let alpha = encoding
        .get_fixed()
        .or_else(|| encoding.is_theme().then_some(role))?;
    (alpha > 0.0).then_some(alpha)
}

fn uniform_alpha(
    panel: &PlotRegistrationBuild<'_>,
    target: crate::alpha::AlphaTarget,
    role: f64,
) -> Option<f64> {
    uniform_alpha_for(panel.source, target, role)
}

fn prepare_binding_colors(
    panel: &PlotRegistrationBuild<'_>,
    operation: &OperationContext,
    background: Option<CategoricalBackgrounds>,
) -> Result<Option<Arc<CategoryColors>>> {
    let Some(binding) = panel.categorical.as_ref() else {
        return Ok(None);
    };
    if !should_prepare_binding(panel, binding) {
        return Ok(None);
    }
    let values = binding_values_for_panel(panel);
    if matches!(binding.selection, CategoricalColorSource::Theme)
        && binding.shared.is_none()
        && binding.parent.is_none()
        && panel.appearance.color_scales.origins.qualitative.is_some()
        && panel.appearance.color_scales.get_qualitative().capacity()
            != crate::theme::PaletteCapacity::Fixed
    {
        if binding.shared_order.is_none() {
            if let Some(accent) = crate::plots::bar_data::position_accent(panel)? {
                let domain = binding.local_or_values_domain(values.iter().map(String::as_str))?;
                return crate::data::source::source_arc(CategoryColors::position_accent(
                    &domain, accent,
                )?)
                .map(Some);
            }
        }
        if operation.frame.is_none() {
            if let Some(conditions) = automatic_hue_conditions(panel, background) {
                let (domain, _) =
                    binding.resolve_domain_and_active(values.iter().map(String::as_str))?;
                let colors = CategoryColors::automatic_colors(
                    &domain,
                    panel.appearance.color_scales().get_qualitative(),
                    &[conditions],
                    operation,
                )?;
                return crate::data::source::source_arc(colors).map(Some);
            }
        }
    }
    Ok(Some(binding.resolve_for(
        values.iter().map(String::as_str),
        &panel.appearance,
        operation,
    )?))
}

/// Jointly select automatic categorical hue colors for a faceted scope over
/// all occupied facet panels and the parent legend surface, preserving exact
/// parent `RawKey` slots even with empty panels or hidden legends.
pub(crate) fn prepare_scope_categorical_colors(
    panels: &mut [PlotRegistrationBuild<'_>],
    parent_theme: Option<&ResolvedTheme>,
    operation: &OperationContext,
) -> Result<()> {
    if let Some(parent_theme) = parent_theme {
        if operation.frame.is_none() && !panels.is_empty() {
            prepare_facet_hue_colors(panels, parent_theme, operation)?;
        }
    }
    for panel in panels.iter_mut() {
        prepare_panel_categorical_colors(panel, operation)?;
    }
    for panel in panels.iter_mut() {
        crate::orchestrator::paint_scales::prepare_panel_paint_mappings(panel, operation)?;
    }
    Ok(())
}

fn prepare_facet_hue_colors(
    panels: &mut [PlotRegistrationBuild<'_>],
    parent_theme: &ResolvedTheme,
    operation: &OperationContext,
) -> Result<()> {
    let parent_palette = parent_theme.color_scales().get_qualitative();
    if parent_theme.color_scales().origins.qualitative.is_none()
        || parent_palette.capacity() != crate::theme::PaletteCapacity::Extendable
    {
        return Ok(());
    }
    let mut conditions = Vec::new();
    let mut has_any_binding = false;
    for panel in panels.iter() {
        let Some(binding) = panel.categorical.as_ref() else {
            return Ok(());
        };
        if binding.resolved.is_some()
            || !matches!(binding.selection, CategoricalColorSource::Theme)
            || binding.shared.is_some()
            || binding.parent.is_none()
            || panel.policy.discrete_guide_use
                == crate::decorations::legend::discrete::scoped::GuideUse::SharedSuppressed
        {
            return Ok(());
        }
        let palette = panel.appearance.color_scales().get_qualitative();
        if panel
            .appearance
            .color_scales()
            .origins
            .qualitative
            .is_none()
            || palette != parent_palette
        {
            return Ok(());
        }
        let key_visible = channel_guides_visible(panel);
        let Some(sample) = panel_hue_conditions(
            panel,
            panel.appearance.categorical_backgrounds(),
            Some(parent_theme),
            key_visible,
            false,
        ) else {
            return Ok(());
        };
        crate::data::source::reserve_source(&mut conditions, 1)?;
        conditions.push(sample);
        has_any_binding = true;
    }
    if !has_any_binding || conditions.is_empty() {
        return Ok(());
    }
    let first_binding = panels[0].categorical.as_ref().expect("facet binding");
    let (domain, _) = first_binding.resolve_domain_and_active(std::iter::empty())?;
    let colors = crate::data::source::source_arc(CategoryColors::automatic_colors(
        &domain,
        parent_palette,
        &conditions,
        operation,
    )?)?;
    for panel in panels.iter_mut() {
        if let Some(binding) = panel.categorical.as_mut() {
            binding.resolved = Some(Arc::clone(&colors));
        }
    }
    Ok(())
}

/// Jointly select automatic categorical hue colors for one Canvas shared-legend
/// `RawField` group across all participating panels (including facets) and the
/// Canvas root legend key surface.
pub(crate) fn prepare_shared_legend_categorical_colors(
    panels: &mut [PlotRegistrationBuild<'_>],
    indices: &[usize],
    root_theme: &ResolvedTheme,
    operation: &OperationContext,
) -> Result<()> {
    if operation.frame.is_some() || indices.is_empty() {
        return Ok(());
    }
    let mut common_palette: Option<&crate::theme::QualitativePalette> = None;
    let mut conditions = Vec::new();
    for &idx in indices {
        let panel = &panels[idx];
        let Some(binding) = panel.categorical.as_ref() else {
            return Ok(());
        };
        if binding.resolved.is_some()
            || !matches!(binding.selection, CategoricalColorSource::Theme)
            || binding.shared.is_some()
            || binding.parent.is_none()
        {
            return Ok(());
        }
        let palette = panel.appearance.color_scales().get_qualitative();
        if panel
            .appearance
            .color_scales()
            .origins
            .qualitative
            .is_none()
            || palette.capacity() != crate::theme::PaletteCapacity::Extendable
            || palette != common_palette.unwrap_or(palette)
        {
            return Ok(());
        }
        common_palette = Some(palette);
        let Some(sample) = panel_hue_conditions(
            panel,
            panel.appearance.categorical_backgrounds(),
            Some(root_theme),
            true,
            true,
        ) else {
            return Ok(());
        };
        crate::data::source::reserve_source(&mut conditions, 1)?;
        conditions.push(sample);
    }
    let Some(palette) = common_palette else {
        return Ok(());
    };
    if conditions.is_empty() {
        return Ok(());
    }
    let palette = palette.clone();
    for &idx in indices {
        let panel = &mut panels[idx];
        let Some(binding) = panel.categorical.as_mut() else {
            continue;
        };
        let (domain, _) = binding.resolve_domain_and_active(std::iter::empty())?;
        let colors = crate::data::source::source_arc(CategoryColors::automatic_colors(
            &domain,
            &palette,
            &conditions,
            operation,
        )?)?;
        binding.resolved = Some(colors);
    }
    Ok(())
}

pub(crate) fn scatter_auxiliary_shape_allowed(
    chart: &PlotDescription,
    theme: &ResolvedTheme,
) -> bool {
    matches!(chart.kind(), PlotKind::Scatter | PlotKind::Strip)
        && chart.point_size_spec().is_none()
        && chart.point_shape_override_spec().is_none()
        && chart.group_col().is_none()
        && theme
            .marks
            .get_points()
            .get_primary()
            .origins
            .shape
            .is_some()
}

pub(crate) fn line_auxiliary_pattern_allowed(
    chart: &PlotDescription,
    theme: &ResolvedTheme,
) -> bool {
    chart.kind() == PlotKind::Line
        && chart.group_col().is_none()
        && theme
            .marks
            .get_data_lines()
            .get_series_line()
            .origins
            .pattern
            .is_some()
}

pub(crate) fn bar_auxiliary_hatch_allowed(chart: &PlotDescription, theme: &ResolvedTheme) -> bool {
    matches!(
        chart.kind(),
        PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar
    ) && chart.hue_col().is_some()
        && !chart.colors_by_sign()
        && !crate::elements::ops::has_any_primary_overrides(chart)
        && theme
            .marks
            .get_fills()
            .get_bodies()
            .get_bar_body()
            .origins
            .fill_alpha
            .is_some()
}

pub(crate) fn channel_guides_visible(panel: &PlotRegistrationBuild<'_>) -> bool {
    panel.source.legend_policy_spec() != crate::guides::LegendPolicy::Hidden
        && !matches!(
            panel.policy.discrete_guide_use,
            crate::decorations::legend::discrete::scoped::GuideUse::Hidden
        )
}

pub(crate) fn prepare_panel_categorical_colors(
    panel: &mut PlotRegistrationBuild<'_>,
    operation: &OperationContext,
) -> Result<()> {
    let background = panel.appearance.categorical_backgrounds();
    let guides_visible = channel_guides_visible(panel);
    prepare_panel_categorical_colors_over(panel, operation, background, guides_visible)
}

fn primary_category_channel(
    panel: &PlotRegistrationBuild<'_>,
    operation: &OperationContext,
    background: Option<CategoricalBackgrounds>,
    key_visible: bool,
) -> Result<Option<Arc<PreparedCategoryChannel>>> {
    let source = panel.source;
    if !source.payload.primary_present
        || panel
            .scope
            .scales
            .categorical_channel(LayerSlot::Primary, source.primary_color_channel(), None)
            .is_some()
    {
        return Ok(None);
    }
    let Some(ColorChannel::Categorical(cats)) = source.primary_color_spec() else {
        return Ok(None);
    };
    let rows = primary_category_rows(panel);
    let selected = source.path_color_rows(match rows {
        CategoryRows::Slots(slots) => Some(slots),
        _ => None,
    })?;
    prepare_category_channel(
        panel,
        LayerSlot::Primary,
        cats,
        selected.as_deref().map_or(rows, CategoryRows::Slots),
        None,
        key_visible,
        operation,
        background,
    )
    .map(Some)
}

pub(crate) fn prepare_panel_categorical_colors_over(
    panel: &mut PlotRegistrationBuild<'_>,
    operation: &OperationContext,
    background: Option<CategoricalBackgrounds>,
    primary_key_visible: bool,
) -> Result<()> {
    let binding_colors = prepare_binding_colors(panel, operation, background)?;
    let mut channels = Vec::new();
    let source = panel.source;
    if let Some(channel) =
        primary_category_channel(panel, operation, background, primary_key_visible)?
    {
        channels.push((LayerSlot::Primary, channel));
    }
    let guides_visible = channel_guides_visible(panel);
    let facet_cell = panel.scope.numeric_owner.original_facet.as_ref();
    let panel_path = panel.scope.local_panel_path();
    for entry in source.added_layers_spec() {
        let AddedLayerContent::Authored(layer) = &entry.content else {
            continue;
        };
        let layer_guide_visible = guides_visible
            && entry.content.visible()
            && !matches!(entry.content.layer_key(), crate::elements::LayerKey::Hidden)
            && entry
                .content
                .facet_target()
                .is_none_or(|target| target.matches_panel(facet_cell, &panel_path));
        let (cats, labels_needed, layer_scale) = match &layer.point_color {
            Some(ColorChannel::Categorical(cats)) => (
                cats,
                layer_guide_visible,
                layer.categorical_color_scale.as_ref(),
            ),
            Some(_) => continue,
            None => match layer.hue.as_ref() {
                Some(cats) => (cats, false, layer.categorical_color_scale.as_ref()),
                None => continue,
            },
        };
        let slot = LayerSlot::Added(entry.slot);
        if panel
            .scope
            .scales
            .categorical_channel(slot, ScaleChannel::PointColor, None)
            .is_some()
        {
            continue;
        }
        let mask = layer.row_mask(facet_cell);
        let rows = mask
            .as_deref()
            .map_or(CategoryRows::All, CategoryRows::Mask);
        channels.push((
            slot,
            prepare_category_channel(
                panel,
                slot,
                cats,
                rows,
                layer_scale,
                labels_needed,
                operation,
                background,
            )?,
        ));
    }
    if let (Some(colors), Some(binding)) = (binding_colors, panel.categorical.as_mut()) {
        if binding.resolved.is_none() {
            binding.resolved = Some(colors);
        }
    }
    for (slot, channel) in channels {
        panel.scope.scales.insert_categorical_channel(
            slot,
            if slot == LayerSlot::Primary {
                source.primary_color_channel()
            } else {
                ScaleChannel::PointColor
            },
            None,
            channel,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::category::RawField;
    use crate::scales::{CategoricalColorMap, CategoricalColorScale, QualitativePalette};
    use crate::style::OpaqueColor;
    use crate::{CategoryValues, NumericValues, Plot, Result};
    use std::collections::HashSet;

    fn field() -> RawField {
        RawField::from_shared(Arc::from("cat"))
    }

    fn scale_map(entries: &[(&str, (u8, u8, u8))]) -> Result<CategoricalColorScale> {
        Ok(CategoricalColorScale::from_map(CategoricalColorMap::new(
            entries.iter().map(|(key, color)| {
                (
                    (*key).to_owned(),
                    OpaqueColor::rgb(color.0, color.1, color.2),
                )
            }),
        )?))
    }

    fn palette() -> Result<QualitativePalette> {
        QualitativePalette::extendable([OpaqueColor::rgb(1, 2, 3)])
    }

    #[test]
    fn local_category_entries_keep_first_seen_raw_order_and_shared_slots() -> Result<()> {
        let source = Plot::scatter(
            NumericValues::new("x", [1., 2., 3.]),
            NumericValues::new("y", [1., 2., 3.]),
        );
        let cats = CategoryValues::new("cat", ["B", "A", "B"])?;
        let domain = CategoryDomain::from_raw_order(
            &field(),
            &[RawKey::from("C"), RawKey::from("A"), RawKey::from("B")],
        )?;
        let colors = CategoryColors::resolve_domain(
            &domain,
            &QualitativePalette::fixed([
                OpaqueColor::rgb(1, 2, 3),
                OpaqueColor::rgb(4, 5, 6),
                OpaqueColor::rgb(7, 8, 9),
            ])?,
            None,
            &OperationContext::new(),
        )?;
        let entries = local_category_entries(
            source.description(),
            &cats,
            &colors,
            CategoryRows::Mask(&[true, false, true]),
        )?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].token, "B");
        assert_eq!(entries[0].key, RawKey::from("B"));
        assert_eq!(entries[0].slot, 2);
        assert_eq!(
            first_seen_raw_keys(source.description(), &cats, CategoryRows::All)?,
            [RawKey::from("B"), RawKey::from("A")]
        );
        Ok(())
    }

    #[test]
    fn domain_projection_keeps_absent_slots_without_requiring_their_map_entries() -> Result<()> {
        let field = field();
        let base = CategoryDomain::from_raw_order(
            &field,
            &[RawKey::from("A"), RawKey::from("B"), RawKey::from("C")],
        )?;
        let local_a = [
            (RawKey::from("A"), "local_a"),
            (RawKey::from("B"), "local_b"),
        ];
        let projected_a =
            base.project_for_tokens(&field, local_a.iter().map(|(key, token)| (key, *token)))?;
        let active_a: HashSet<RawKey> =
            [RawKey::from("A"), RawKey::from("B")].into_iter().collect();
        let colors_a = CategoryColors::resolve_domain_active(
            &projected_a,
            Some(&active_a),
            &palette()?,
            Some(&scale_map(&[("A", (200, 30, 40)), ("B", (20, 90, 200))])?),
            &OperationContext::new(),
        )?;
        assert_eq!(colors_a.index_of_key(&RawKey::from("A")), Some(0));
        assert_eq!(colors_a.index_of_key(&RawKey::from("B")), Some(1));
        assert_eq!(colors_a.index_of_key(&RawKey::from("C")), Some(2));
        assert_eq!(colors_a.index_of_token("local_a"), Some(0));
        assert_eq!(colors_a.index_of_token("local_b"), Some(1));
        assert_eq!(colors_a.color_at(0)?, (200, 30, 40));
        assert_eq!(colors_a.color_at(1)?, (20, 90, 200));
        assert!(colors_a.color_at(2).is_err());
        let tokens_a: Vec<_> = projected_a.values().collect();
        assert_ne!(tokens_a[2], "local_a");
        assert_ne!(tokens_a[2], "local_b");

        let local_b = [
            (RawKey::from("B"), "local_b2"),
            (RawKey::from("C"), "local_c"),
        ];
        let projected_b =
            base.project_for_tokens(&field, local_b.iter().map(|(key, token)| (key, *token)))?;
        let active_b: HashSet<RawKey> =
            [RawKey::from("B"), RawKey::from("C")].into_iter().collect();
        let colors_b = CategoryColors::resolve_domain_active(
            &projected_b,
            Some(&active_b),
            &palette()?,
            Some(&scale_map(&[("B", (30, 180, 70)), ("C", (122, 60, 200))])?),
            &OperationContext::new(),
        )?;
        assert_eq!(colors_b.index_of_key(&RawKey::from("A")), Some(0));
        assert_eq!(colors_b.index_of_key(&RawKey::from("B")), Some(1));
        assert_eq!(colors_b.index_of_key(&RawKey::from("C")), Some(2));
        assert!(colors_b.color_at(0).is_err());
        assert_eq!(colors_b.color_at(1)?, (30, 180, 70));
        assert_eq!(colors_b.color_at(2)?, (122, 60, 200));
        assert_ne!(colors_a.color_at(1)?, colors_b.color_at(1)?);
        let tokens_b: Vec<_> = projected_b.values().collect();
        assert_ne!(tokens_b[0], "local_b2");
        assert_ne!(tokens_b[0], "local_c");
        Ok(())
    }

    #[test]
    fn domain_maps_require_local_members_and_full_requires_the_union() -> Result<()> {
        let field = field();
        let base = CategoryDomain::from_raw_order(
            &field,
            &[RawKey::from("A"), RawKey::from("B"), RawKey::from("C")],
        )?;
        let local = [
            (RawKey::from("A"), "local_a"),
            (RawKey::from("B"), "local_b"),
        ];
        let projected =
            base.project_for_tokens(&field, local.iter().map(|(key, token)| (key, *token)))?;
        let active: HashSet<RawKey> = [RawKey::from("A"), RawKey::from("B")].into_iter().collect();
        let missing_local = CategoryColors::resolve_domain_active(
            &projected,
            Some(&active),
            &palette()?,
            Some(&scale_map(&[("A", (200, 30, 40))])?),
            &OperationContext::new(),
        )
        .expect_err("domain must require a map entry for a local actual key");
        assert!(
            missing_local
                .to_string()
                .contains("categorical color map has no color for used raw key String(\"B\")"),
            "{missing_local}"
        );

        let missing_union = CategoryColors::resolve_domain_active(
            &base,
            None,
            &palette()?,
            Some(&scale_map(&[("A", (200, 30, 40)), ("B", (20, 90, 200))])?),
            &OperationContext::new(),
        )
        .expect_err("full sharing must require the active union");
        assert!(
            missing_union
                .to_string()
                .contains("categorical color map has no color for used raw key String(\"C\")"),
            "{missing_union}"
        );

        let complete = CategoryColors::resolve_domain_active(
            &base,
            None,
            &palette()?,
            Some(&scale_map(&[
                ("A", (200, 30, 40)),
                ("B", (20, 90, 200)),
                ("C", (122, 60, 200)),
            ])?),
            &OperationContext::new(),
        )?;
        assert_eq!(complete.color_at(2)?, (122, 60, 200));
        Ok(())
    }

    #[test]
    fn token_index_matches_first_identity_and_avoids_absent_marker_collisions() -> Result<()> {
        let field = field();
        let base = CategoryDomain::from_raw_order(
            &field,
            &[RawKey::from("A"), RawKey::from("B"), RawKey::from("C")],
        )?;
        let local = [
            (RawKey::from("A"), "C"),
            (RawKey::from("B"), "__lichtung_unused_color_2"),
        ];
        let projected =
            base.project_for_tokens(&field, local.iter().map(|(key, token)| (key, *token)))?;
        let tokens: Vec<_> = projected.values().collect();
        assert_eq!(tokens[0], "C");
        assert_eq!(tokens[1], "__lichtung_unused_color_2");
        assert_ne!(tokens[2], "C");
        assert_ne!(tokens[2], "__lichtung_unused_color_2");
        let active: HashSet<RawKey> = [RawKey::from("A"), RawKey::from("B")].into_iter().collect();
        let colors = CategoryColors::resolve_domain_active(
            &projected,
            Some(&active),
            &palette()?,
            Some(&scale_map(&[("A", (200, 30, 40)), ("B", (20, 90, 200))])?),
            &OperationContext::new(),
        )?;
        assert_eq!(colors.index_of_token("C"), Some(0));
        assert_eq!(colors.index_of_token("__lichtung_unused_color_2"), Some(1));
        assert_eq!(colors.color("C")?, (200, 30, 40));
        assert_eq!(colors.color("__lichtung_unused_color_2")?, (20, 90, 200));
        assert!(colors.color_at(2).is_err());
        assert_eq!(colors.index_of_token(tokens[2]), Some(2));
        assert!(colors.color(tokens[2]).is_err());

        let duplicate_base =
            CategoryDomain::from_raw_order(&field, &[RawKey::from("A"), RawKey::from("B")])?;
        let duplicate = duplicate_base.project_for_tokens(
            &field,
            [(&RawKey::from("A"), "dup"), (&RawKey::from("B"), "dup")],
        )?;
        let duplicate_colors = CategoryColors::resolve_domain(
            &duplicate,
            &QualitativePalette::fixed([OpaqueColor::rgb(1, 2, 3), OpaqueColor::rgb(4, 5, 6)])?,
            None,
            &OperationContext::new(),
        )?;
        assert_eq!(duplicate_colors.index_of_token("dup"), Some(0));
        assert_eq!(duplicate_colors.color("dup")?, (1, 2, 3));
        assert_eq!(duplicate_colors.index_of_key(&RawKey::from("B")), Some(1));
        assert_eq!(duplicate_colors.color_at(1)?, (4, 5, 6));
        Ok(())
    }

    fn solid_surface_theme(color: crate::Color) -> Result<crate::Theme> {
        let surfaces = crate::Theme::publication()
            .surfaces()
            .clone()
            .canvas_root(color)?
            .plot_panel(color)?;
        crate::Theme::publication()
            .customize()
            .surfaces(surfaces)
            .build()
    }

    fn dark_theme() -> Result<crate::Theme> {
        solid_surface_theme(crate::Color::rgb(20, 32, 51))
    }

    fn extract_circle_fills(svg: &str) -> Vec<(String, Option<String>)> {
        let doc = roxmltree::Document::parse(svg).expect("SVG parses");
        doc.descendants()
            .filter(|node| node.ancestors().all(|a| !a.has_tag_name("defs")))
            .filter_map(|node| {
                if node.has_tag_name("circle") || node.has_tag_name("polygon") {
                    let fill = node.attribute("fill")?;
                    if fill != "none" {
                        return Some((
                            fill.to_owned(),
                            node.attribute("fill-opacity").map(str::to_owned),
                        ));
                    }
                    let stroke = node.attribute("stroke")?;
                    return Some((
                        stroke.to_owned(),
                        node.attribute("stroke-opacity").map(str::to_owned),
                    ));
                }
                if node.has_tag_name("path")
                    && node.attribute("fill") == Some("none")
                    && node.attribute("stroke-linecap") == Some("round")
                {
                    let stroke = node.attribute("stroke")?;
                    return Some((
                        stroke.to_owned(),
                        node.attribute("stroke-opacity").map(str::to_owned),
                    ));
                }
                None
            })
            .collect()
    }

    fn svg_text(output: &crate::Output) -> Result<String> {
        let bytes = output.encode(crate::output::Format::svg().preserve_text(true))?;
        Ok(String::from_utf8(bytes.to_vec()).expect("utf-8 SVG"))
    }

    #[test]
    fn full_sharing_rejects_incompatible_theme_and_plot_palettes() -> Result<()> {
        use crate::scales::{ScaleChannel, ScaleShare};
        let plot = Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [2., 1.]),
        )
        .hue(CategoryValues::new("cohort", ["A", "B"])?);
        let theme = dark_theme()?;
        let selected = QualitativePalette::extendable([
            OpaqueColor::rgb(10, 20, 30),
            OpaqueColor::rgb(90, 80, 70),
        ])?;
        let colors = theme.color_scales().clone().qualitative(selected)?;
        let panel = plot
            .clone()
            .theme(theme.customize().color_scales(colors).build()?);
        let other = plot.categorical_color_scale(CategoricalColorScale::from_palette(palette()?));
        let page = crate::Canvas::grid(1, 2)?
            .panel(0, 0, panel)?
            .panel(0, 1, other)?;
        let conflict = page
            .scale_group_channel_with(ScaleShare::Full, ScaleChannel::PointColor, [(0, 0), (0, 1)])
            .and_then(|shared| shared.preflight())
            .unwrap_err();
        assert!(conflict.to_string().contains("categorical"), "{conflict}");
        Ok(())
    }

    #[test]
    fn domain_sharing_keeps_missing_slots_in_the_local_palette() -> Result<()> {
        use crate::scales::{ScaleChannel, ScaleShare};
        let plot = |labels| -> Result<_> {
            Ok(Plot::scatter(
                NumericValues::new("x", [1., 2.]),
                NumericValues::new("y", [2., 1.]),
            )
            .hue(CategoryValues::new("cohort", labels)?)
            .legend(crate::guides::LegendPolicy::Hidden))
        };
        let local = QualitativePalette::extendable([
            OpaqueColor::rgb(220, 10, 30),
            OpaqueColor::rgb(20, 30, 140),
            OpaqueColor::rgb(60, 170, 30),
        ])?;
        let right =
            plot(["B", "C"])?.categorical_color_scale(CategoricalColorScale::from_palette(local));
        let out = crate::Canvas::grid(1, 2)?
            .size(960, 400)
            .panel(0, 0, plot(["A", "B"])?)?
            .panel(0, 1, right)?
            .scale_group_channel_with(
                ScaleShare::Domain,
                ScaleChannel::PointColor,
                [(0, 0), (0, 1)],
            )?
            .render()?;
        // The second panel starts with B, which owns the second authored color.
        let fills = extract_circle_fills(&svg_text(&out)?);
        assert_eq!(fills[2].0, "#141E8C");
        Ok(())
    }

    #[test]
    fn shared_canvas_legend_selects_order_invariant_dual_background_palette() -> Result<()> {
        use crate::canvas::Canvas;
        use crate::guides::CanvasLegendPolicy;
        use crate::Theme;

        let white = Theme::publication();
        let dark = dark_theme()?;
        let make = |theme: &Theme| {
            Plot::scatter(
                NumericValues::new("x", [1., 2.]),
                NumericValues::new("y", [1., 2.]),
            )
            .hue(CategoryValues::new("g", ["A", "B"]).unwrap())
            .theme(theme.clone())
        };
        let render = |left: &Theme, right: &Theme| -> Result<Vec<(String, Option<String>)>> {
            let out = Canvas::grid(1, 2)?
                .size(1400, 520)
                .legend_policy(CanvasLegendPolicy::Shared)
                .panel(0, 0, make(left))?
                .panel(0, 1, make(right))?
                .render()?;
            Ok(extract_circle_fills(&svg_text(&out)?))
        };
        let forward = render(&white, &dark)?;
        let reversed = render(&dark, &white)?;
        // Both panels and the shared key must show the same two colors.
        assert_eq!(forward.len(), 6);
        assert_ne!(forward[0], forward[1]);
        assert_eq!(forward[..2], forward[2..4]);
        assert_eq!(forward[..2], forward[4..]);
        assert_eq!(reversed, forward);
        Ok(())
    }

    #[test]
    fn faceted_plot_with_empty_cell_hidden_legend_and_mixed_themes_preserves_parent_slots(
    ) -> Result<()> {
        use crate::elements::ViewTarget;
        use crate::layout::{FacetEmpty, FacetSpec};
        use crate::Theme;

        // 2x2 grid with ("N", "b") empty; ("N", "a") has only ["A", "B", "C", "D", "E"],
        // ("S", "a") has only ["E"] (slot 4!), ("S", "b") has ["B", "E"] on dark background.
        let split = FacetSpec::grid(
            CategoryValues::new("row", ["N", "N", "N", "N", "N", "S", "S", "S"])?,
            CategoryValues::new("col", ["a", "a", "a", "a", "a", "a", "b", "b"])?,
        )?
        .empty(FacetEmpty::Keep);
        let plot = Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4., 5., 1., 1., 2.]),
            NumericValues::new("y", [1., 2., 3., 4., 5., 1., 1., 2.]),
        )
        .hue(CategoryValues::new(
            "cat",
            ["A", "B", "C", "D", "E", "E", "B", "E"],
        )?)
        .facet(split)
        .theme_in(ViewTarget::facet(("S", "b")), dark_theme()?)?
        .legend(crate::guides::LegendPolicy::Hidden)
        .size(1000, 720);

        let out = plot.render()?;
        let fills = extract_circle_fills(&svg_text(&out)?);
        assert_eq!(fills.len(), 8);
        // Panel ("N", "a"): slots 0..5 -> indices 0..5.
        // Panel ("S", "a"): slot 4 ("E") -> index 5 must match index 4!
        assert_eq!(fills[5].0, fills[4].0);
        // Panel ("S", "b"): slot 1 ("B") -> index 6 matches index 1; slot 4 ("E") -> index 7 matches index 4!
        assert_eq!(fills[6].0, fills[1].0);
        assert_eq!(fills[7].0, fills[4].0);
        // Automatic palette must NOT use Publication's raw yellow #F0E442 at slot 4 on white+dark.
        let raw_slot_4 = Theme::publication()
            .color_scales()
            .get_qualitative()
            .colors()[4];
        let raw_hex = format!(
            "#{:02X}{:02X}{:02X}",
            raw_slot_4.red(),
            raw_slot_4.green(),
            raw_slot_4.blue()
        );
        assert_ne!(fills[4].0, raw_hex);
        Ok(())
    }

    #[test]
    fn scientific_overlay_hue_adapts_to_known_dark_host_surface() -> Result<()> {
        let host = Plot::scatter(
            NumericValues::new("x", [0., 5.]),
            NumericValues::new("y", [0., 5.]),
        )
        .theme(dark_theme()?)
        .legend(crate::guides::LegendPolicy::Hidden);
        let overlay = Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4., 5.]),
            NumericValues::new("y", [1., 2., 3., 4., 5.]),
        )
        .hue(CategoryValues::new("g", ["A", "B", "C", "D", "E"])?)
        .legend(crate::guides::LegendPolicy::Hidden);
        let combined = host.overlay(overlay)?.size(700, 480).render()?;
        let fills = extract_circle_fills(&svg_text(&combined)?);
        // 2 host points + 5 overlay points = 7 circles; overlay circles are last 5.
        assert_eq!(fills.len(), 7);
        let dark_solo = Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4., 5.]),
            NumericValues::new("y", [1., 2., 3., 4., 5.]),
        )
        .hue(CategoryValues::new("g", ["A", "B", "C", "D", "E"])?)
        .theme(dark_theme()?)
        .legend(crate::guides::LegendPolicy::Hidden)
        .size(700, 480)
        .render()?;
        let solo_fills = extract_circle_fills(&svg_text(&dark_solo)?);
        assert_eq!(&fills[2..], solo_fills.as_slice());
        Ok(())
    }

    fn extract_marker_tags(svg: &str) -> Vec<(String, String)> {
        let doc = roxmltree::Document::parse(svg).expect("SVG parses");
        doc.descendants()
            .filter(|node| node.ancestors().all(|a| !a.has_tag_name("defs")))
            .filter_map(|node| {
                if node.has_tag_name("circle") || node.has_tag_name("polygon") {
                    let fill = node.attribute("fill")?;
                    if fill != "none" {
                        return Some((node.tag_name().name().to_owned(), fill.to_owned()));
                    }
                    let stroke = node.attribute("stroke")?;
                    return Some((
                        format!("hollow-{}", node.tag_name().name()),
                        stroke.to_owned(),
                    ));
                }
                if node.has_tag_name("path")
                    && node.attribute("fill") == Some("none")
                    && node.attribute("stroke-linecap") == Some("round")
                {
                    let stroke = node.attribute("stroke")?;
                    return Some(("path".to_owned(), stroke.to_owned()));
                }
                None
            })
            .collect()
    }

    fn seven_banded_series() -> Result<Plot<crate::kind::Line>> {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let mut lo = Vec::new();
        let mut hi = Vec::new();
        let mut names = Vec::new();
        for s in 0..7_u16 {
            let offset = f64::from(s);
            let label = format!("S{}", s + 1);
            for x in [1.0, 2.0] {
                let y = x + 1.0 + offset;
                xs.push(x);
                ys.push(y);
                lo.push(y - 0.5);
                hi.push(y + 0.5);
                names.push(label.clone());
            }
        }
        Ok(
            Plot::line(NumericValues::new("x", xs), NumericValues::new("y", ys))
                .band(crate::spec::Bounds::new(
                    NumericValues::new("lo", lo),
                    NumericValues::new("hi", hi),
                ))
                .hue(CategoryValues::new("series", names)?)
                .size(700, 440),
        )
    }

    fn extract_series_strokes(svg: &str) -> Vec<(String, Option<String>)> {
        let doc = roxmltree::Document::parse(svg).expect("SVG parses");
        doc.descendants()
            .filter(|node| node.has_tag_name("polyline") || node.has_tag_name("line"))
            .filter_map(|node| {
                let stroke = node.attribute("stroke")?.to_owned();
                let width: f64 = node.attribute("stroke-width")?.parse().ok()?;
                (width >= 1.5).then(|| {
                    (
                        stroke,
                        node.attribute("stroke-dasharray").map(str::to_owned),
                    )
                })
            })
            .collect()
    }

    #[test]
    fn a_dashed_curve_has_its_own_matching_legend_key() -> Result<()> {
        let out = seven_banded_series()?.render()?;
        let lines = extract_series_strokes(&svg_text(&out)?);
        let (curves, keys) = lines.split_at(7);
        let i = curves
            .iter()
            .position(|(_, dash)| dash.is_some())
            .expect("auxiliary dash pattern");
        assert_eq!(keys[i], curves[i]);
        Ok(())
    }

    #[test]
    fn sparse_facets_keep_the_same_auxiliary_shape_for_a_missing_predecessor() -> Result<()> {
        use crate::layout::FacetSpec;
        let positions = NumericValues::new("x", [1., 2., 3., 4., 5., 6., 7., 1.]);
        let out = Plot::scatter(positions.clone(), positions)
            .hue(CategoryValues::new(
                "cat",
                ["A", "B", "C", "D", "E", "F", "G", "B"],
            )?)
            .facet(FacetSpec::column(CategoryValues::new(
                "visit",
                ["a", "a", "a", "a", "a", "a", "a", "b"],
            )?))
            .legend(crate::guides::LegendPolicy::Hidden)
            .size(960, 400)
            .render()?;
        let markers = extract_marker_tags(&svg_text(&out)?);
        assert_ne!(markers[0].0, markers[1].0);
        assert_eq!(markers[7], markers[1]);
        Ok(())
    }

    #[test]
    fn dark_panel_scatter_adapts_inherited_outline_while_authored_white_stays_white() -> Result<()>
    {
        use crate::theme::{PointOutlineTheme, RelativeSpacing};

        let dark = dark_theme()?;
        let plot = Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [1., 2.]),
        )
        .hue(CategoryValues::new("g", ["A", "B"])?)
        .size(640, 440);

        let dark_svg = svg_text(&plot.clone().theme(dark.clone()).render()?)?;
        let dark_doc = roxmltree::Document::parse(&dark_svg).expect("SVG parses");
        let dark_strokes: Vec<Option<&str>> = dark_doc
            .descendants()
            .filter(|n| n.has_tag_name("circle"))
            .map(|n| n.attribute("stroke"))
            .collect();
        // 2 scatter marks + 2 legend glyphs = 4 circles, all with #142033 outline.
        assert_eq!(dark_strokes, vec![Some("#142033"); 4]);

        // Authoring an explicit white outline retains #FFFFFF on both marks and legend glyphs.
        let authored_outline =
            PointOutlineTheme::new(crate::Color::rgb(255, 255, 255), RelativeSpacing::new(0.1)?)?;
        let marks = dark.marks();
        let points = marks.get_points();
        let authored_primary = points
            .get_primary()
            .clone()
            .outline(Some(authored_outline))?;
        let authored_dark = dark
            .customize()
            .marks(
                marks
                    .clone()
                    .points(points.clone().primary(authored_primary)?)?,
            )
            .build()?;
        let authored_svg = svg_text(&plot.theme(authored_dark).render()?)?;
        let authored_doc = roxmltree::Document::parse(&authored_svg).expect("SVG parses");
        let authored_strokes: Vec<Option<&str>> = authored_doc
            .descendants()
            .filter(|n| n.has_tag_name("circle"))
            .map(|n| n.attribute("stroke"))
            .collect();
        assert_eq!(authored_strokes, vec![Some("#FFFFFF"); 4]);
        Ok(())
    }
}
