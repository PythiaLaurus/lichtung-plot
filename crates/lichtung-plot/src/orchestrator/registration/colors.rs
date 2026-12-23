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
        if !matches!(
            source.kind(),
            PlotKind::Bar
                | PlotKind::HorizontalBar
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar
                | PlotKind::Line
                | PlotKind::Trajectory
                | PlotKind::LinePath
                | PlotKind::Scatter
                | PlotKind::Histogram
                | PlotKind::Density
                | PlotKind::Boxplot
                | PlotKind::Violin
                | PlotKind::Raincloud
                | PlotKind::Interaction
                | PlotKind::Marginal
                | PlotKind::Matrix
        ) {
            return None;
        }
        let local = match source.kind() {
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
            PlotKind::Boxplot | PlotKind::Violin | PlotKind::Raincloud
                if source.hue_dimension_key().is_none() =>
            {
                if source.has_facets() && source.raincloud_geometry_input().is_none() {
                    CategoricalDomainSource::DistributionFacetCategories
                } else {
                    CategoricalDomainSource::Axis(super::AxisSlot::Pair(
                        crate::layout::AxisSide::Bottom,
                    ))
                }
            }
            _ => CategoricalDomainSource::Observed,
        };
        let selection = source
            .categorical_color_scale_spec()
            .filter(|_| !source.colors_by_sign())
            .cloned()
            .map_or(
                CategoricalColorSource::Theme,
                CategoricalColorSource::Explicit,
            );
        Some(Self {
            local,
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

    pub(crate) fn has_source_level(&self, level: &str) -> bool {
        self.source
            .as_ref()
            .is_some_and(|s| s.key_for_level(level).is_some())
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
                &axes
                    .categories(usize::from(side == crate::layout::AxisSide::Left))
                    .expect("prepared categorical color axis")
                    .raw,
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
                    | PreparedFamily::Histogram(_)
                    | PreparedFamily::Density(_)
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
            let has_added = !panel.source.added_layers_spec().is_empty();
            return categories
                .iter()
                .filter(|category| !has_added || binding.has_source_level(category))
                .cloned()
                .collect();
        }
        if matches!(
            binding.local,
            CategoricalDomainSource::DistributionFacetCategories
        ) {
            let categories = &axes
                .categories(0)
                .expect("prepared distribution categories")
                .raw;
            let has_added = !panel.source.added_layers_spec().is_empty();
            return categories
                .iter()
                .filter(|category| !has_added || binding.has_source_level(category))
                .cloned()
                .collect();
        }
    }
    let mut values = Vec::new();
    match panel.family.as_ref() {
        Some(PreparedFamily::Scatter(marks)) => {
            values.extend(marks.hue_levels().map(str::to_owned));
        }
        Some(PreparedFamily::Histogram(marks)) => {
            values.extend(marks.hue_levels().map(str::to_owned));
        }
        Some(PreparedFamily::Density(marks)) => {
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
    if !matches!(panel.family, Some(PreparedFamily::Scatter(_)))
        || panel.source.point_size_spec().is_some()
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
    let field = cats.raw_field();
    let members = collect_local_category_members(panel.source, cats, rows)?;
    let shared_order = panel
        .scope
        .scales
        .categorical_order(slot, ScaleChannel::PointColor, None);
    let is_full = panel
        .scope
        .scales
        .full_group(slot, ScaleChannel::PointColor, None)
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
            .categorical_scale(slot, ScaleChannel::PointColor, None)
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
            let auxiliary =
                panel
                    .scope
                    .scales
                    .categorical_auxiliary_cue(slot, ScaleChannel::PointColor, None);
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
        PlotKind::Heatmap | PlotKind::Drawing | PlotKind::Table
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

fn desc_hue_usage(
    chart: &PlotDescription,
    theme: &ResolvedTheme,
    complete_band: Option<bool>,
) -> Option<CategoricalUse> {
    use crate::alpha::AlphaTarget;

    match chart.kind() {
        PlotKind::Scatter => {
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
        | PlotKind::StackedHorizontalBar)
            if chart.hue_col().is_some() =>
        {
            let body = theme.marks.get_fills().get_bodies().get_bar_body();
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
        if host_plot.kind() != PlotKind::Scatter || host_plot.point_size_spec().is_some() {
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
                            | PlotKind::Table
                            | PlotKind::Heatmap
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
    for panel in panels {
        prepare_panel_categorical_colors(panel, operation)?;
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
    chart.kind() == PlotKind::Scatter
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

pub(crate) fn prepare_panel_categorical_colors_over(
    panel: &mut PlotRegistrationBuild<'_>,
    operation: &OperationContext,
    background: Option<CategoricalBackgrounds>,
    primary_key_visible: bool,
) -> Result<()> {
    let binding_colors = prepare_binding_colors(panel, operation, background)?;
    let mut channels = Vec::new();
    let source = panel.source;
    if source.payload.primary_present
        && panel
            .scope
            .scales
            .categorical_channel(LayerSlot::Primary, ScaleChannel::PointColor, None)
            .is_none()
    {
        if let Some(ColorChannel::Categorical(cats)) = source.point_color_spec() {
            let rows = primary_category_rows(panel);
            channels.push((
                LayerSlot::Primary,
                prepare_category_channel(
                    panel,
                    LayerSlot::Primary,
                    cats,
                    rows,
                    None,
                    primary_key_visible,
                    operation,
                    background,
                )?,
            ));
        }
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
            ScaleChannel::PointColor,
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
            local_category_count(source.description(), &cats, CategoryRows::All)?,
            2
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

    fn theme_with_explicit_point_alpha(base: &crate::Theme, alpha: f64) -> Result<crate::Theme> {
        let primary = base
            .marks()
            .get_points()
            .get_primary()
            .clone()
            .fill_alpha(alpha)?;
        let points = base.marks().get_points().clone().primary(primary)?;
        let marks = base.marks().clone().points(points)?;
        base.customize().marks(marks).build()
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

    fn render_full_scatter_pair(
        left: Plot<crate::kind::Scatter>,
        right: Plot<crate::kind::Scatter>,
    ) -> Result<Vec<(String, Option<String>)>> {
        use crate::canvas::Canvas;
        use crate::layout::PanelPath;
        use crate::scales::{ScaleChannel, ScaleRef, ScaleShare};

        let out = Canvas::grid(1, 2)?
            .size(1200, 480)
            .panel(0, 0, left)?
            .panel(0, 1, right)?
            .scale_group_with(
                ScaleShare::Full,
                [
                    ScaleRef::at(
                        PanelPath::from((0, 0)),
                        LayerSlot::Primary,
                        ScaleChannel::PointColor,
                    ),
                    ScaleRef::at(
                        PanelPath::from((0, 1)),
                        LayerSlot::Primary,
                        ScaleChannel::PointColor,
                    ),
                ],
            )?
            .render()?;
        Ok(extract_circle_fills(&svg_text(&out)?))
    }

    #[test]
    fn scale_share_full_white_and_dark_canvas_is_order_invariant_and_respects_locks() -> Result<()>
    {
        use crate::Theme;

        let white_theme = Theme::publication();
        let dark = dark_theme()?;
        let make_plot = |theme: &Theme| {
            Plot::scatter(
                NumericValues::new("x", [1., 2., 3., 4., 5., 6.]),
                NumericValues::new("y", [1., 2., 3., 4., 5., 6.]),
            )
            .hue(CategoryValues::new("species", ["A", "B", "C", "D", "E", "F"]).unwrap())
            .theme(theme.clone())
            .legend(crate::guides::LegendPolicy::Hidden)
        };

        // Shared scale selection must not silently strengthen either panel's paint.
        let mid_dark = solid_surface_theme(crate::Color::rgb(40, 56, 78))?;
        let forward = render_full_scatter_pair(make_plot(&white_theme), make_plot(&mid_dark))?;
        let reversed = render_full_scatter_pair(make_plot(&mid_dark), make_plot(&white_theme))?;
        assert_eq!(forward.len(), 12);
        assert_eq!(reversed.len(), 12);
        assert_eq!(forward[..6], forward[6..]);
        assert_eq!(forward[..6], reversed[..6]);
        assert_eq!(reversed[..6], reversed[6..]);
        assert!(forward
            .iter()
            .all(|(_, opacity)| opacity.as_deref() == Some("0.8")));

        let explicit_alpha_dark = theme_with_explicit_point_alpha(&mid_dark, 1.0)?;
        let locked_alpha =
            render_full_scatter_pair(make_plot(&white_theme), make_plot(&explicit_alpha_dark))?;
        assert_eq!(locked_alpha.len(), 12);
        assert!(locked_alpha[..6]
            .iter()
            .all(|(_, a)| a.as_deref() == Some("0.8")));
        assert!(locked_alpha[6..]
            .iter()
            .all(|(_, a)| a.as_deref().is_none_or(|v| v == "1")));
        let explicit_setter = render_full_scatter_pair(
            make_plot(&white_theme).point_alpha(crate::scales::AlphaEncoding::fixed(0.6)?)?,
            make_plot(&mid_dark).point_alpha(crate::scales::AlphaEncoding::fixed(0.6)?)?,
        )?;
        assert!(
            explicit_setter
                .iter()
                .all(|(_, opacity)| opacity.as_deref() == Some("0.6")),
            "explicit .point_alpha(0.6) must be honored verbatim: {explicit_setter:?}"
        );

        let explicit_palette = QualitativePalette::extendable([
            OpaqueColor::rgb(200, 30, 40),
            OpaqueColor::rgb(20, 90, 200),
            OpaqueColor::rgb(40, 160, 60),
            OpaqueColor::rgb(170, 80, 190),
            OpaqueColor::rgb(210, 150, 20),
            OpaqueColor::rgb(120, 120, 120),
        ])?;
        let explicit_scales = dark.color_scales().clone().qualitative(explicit_palette)?;
        let locked_theme = dark
            .clone()
            .customize()
            .color_scales(explicit_scales)
            .build()?;
        let locked_fills =
            render_full_scatter_pair(make_plot(&white_theme), make_plot(&locked_theme))?;
        assert_eq!(locked_fills[0].0, "#C81E28");
        assert_eq!(locked_fills[6].0, "#C81E28");

        let other_scale = CategoricalColorScale::from_palette(QualitativePalette::extendable([
            OpaqueColor::rgb(10, 20, 30),
        ])?);
        assert!(
            render_full_scatter_pair(
                make_plot(&white_theme).categorical_color_scale(other_scale),
                make_plot(&locked_theme),
            )
            .is_err(),
            "conflicting explicit CategoricalColorScale and explicit theme palette must fail"
        );
        Ok(())
    }

    #[test]
    fn scale_share_domain_shares_order_while_keeping_independent_white_and_dark_palettes(
    ) -> Result<()> {
        use crate::canvas::Canvas;
        use crate::layout::PanelPath;
        use crate::scales::{ScaleChannel, ScaleRef, ScaleShare};
        use crate::Theme;

        let white = Theme::publication();
        let dark = dark_theme()?;
        // Panel 0 has ["A", "B", "C", "D", "E"]; panel 1 has ["E", "F"] so shared order puts
        // "E" at slot 4 in both panels, where white and dark select different automatic RGBs.
        let p0 = Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4., 5.]),
            NumericValues::new("y", [1., 2., 3., 4., 5.]),
        )
        .hue(CategoryValues::new("g", ["A", "B", "C", "D", "E"])?)
        .theme(white)
        .legend(crate::guides::LegendPolicy::Hidden);
        let p1 = Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [1., 2.]),
        )
        .hue(CategoryValues::new("g", ["E", "F"])?)
        .theme(dark)
        .legend(crate::guides::LegendPolicy::Hidden);

        let canvas = Canvas::grid(1, 2)?
            .size(1200, 480)
            .panel(0, 0, p0)?
            .panel(0, 1, p1)?
            .scale_group_with(
                ScaleShare::Domain,
                [
                    ScaleRef::at(
                        PanelPath::from((0, 0)),
                        LayerSlot::Primary,
                        ScaleChannel::PointColor,
                    ),
                    ScaleRef::at(
                        PanelPath::from((0, 1)),
                        LayerSlot::Primary,
                        ScaleChannel::PointColor,
                    ),
                ],
            )?;
        let out = canvas.render()?;
        let fills = extract_circle_fills(&svg_text(&out)?);
        assert_eq!(fills.len(), 7);
        // Slot 4 ("E") on white (index 4) vs slot 4 ("E") on dark (index 5) use different
        // background-adapted palettes rather than forcing one shared RGB.
        assert_ne!(fills[4].0, fills[5].0);
        // Meanwhile "E" on dark uses slot 4 of the dark palette, not slot 0!
        let dark_solo = Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4., 5., 6.]),
            NumericValues::new("y", [1., 2., 3., 4., 5., 6.]),
        )
        .hue(CategoryValues::new("g", ["A", "B", "C", "D", "E", "F"])?)
        .theme(dark_theme()?)
        .legend(crate::guides::LegendPolicy::Hidden)
        .size(600, 480)
        .render()?;
        let dark_solo_fills = extract_circle_fills(&svg_text(&dark_solo)?);
        assert_eq!(fills[5].0, dark_solo_fills[4].0);
        assert_eq!(fills[6].0, dark_solo_fills[5].0);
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
                NumericValues::new("x", [1., 2., 3., 4., 5.]),
                NumericValues::new("y", [1., 2., 3., 4., 5.]),
            )
            .hue(CategoryValues::new("g", ["A", "B", "C", "D", "E"]).unwrap())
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
        // 5 points in left panel + 5 points in right panel + 5 legend glyphs = 15 circles.
        assert_eq!(forward.len(), 15);
        assert_eq!(forward[..5], forward[5..10]);
        assert_eq!(forward[..5], reversed[..5]);
        assert_eq!(reversed[..5], reversed[5..10]);
        assert_bar_hatch_inset_border_and_shared_legend_invariants()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "verifies clean solid bars, explicit bar_body outline preservation, inset border adaptation, and mixed light+dark Canvas/Facet shared legend merging"
    )]
    fn assert_bar_hatch_inset_border_and_shared_legend_invariants() -> Result<()> {
        use crate::canvas::Canvas;
        use crate::elements::ViewTarget;
        use crate::guides::CanvasLegendPolicy;
        use crate::layout::FacetSpec;
        use crate::plots::BarInput;
        use crate::theme::{DataOutlineTheme, OutlineTheme};
        use crate::{Color, Theme};

        let count_patterns = |svg: &str| {
            let doc = roxmltree::Document::parse(svg).expect("SVG parses");
            doc.descendants()
                .filter(|n| n.has_tag_name("pattern"))
                .count()
        };
        let inset_ring_fills = |svg: &str| -> Vec<String> {
            let doc = roxmltree::Document::parse(svg).expect("SVG parses");
            doc.descendants()
                .filter(|n| n.has_tag_name("path") && n.attribute("fill-rule") == Some("evenodd"))
                .filter_map(|n| n.attribute("fill").map(str::to_owned))
                .collect()
        };

        // 1. Clean single-series accent bar and clean 3-series grouped bar stay completely solid
        //    with no <pattern> hatches and no inset separator rings.
        let single_svg = svg_text(
            &Plot::bar(
                CategoryValues::new("c", ["A", "B", "C", "D"])?,
                BarInput::estimates(NumericValues::new("v", [2.0, 4.0, 3.0, 5.0])),
            )
            .size(560, 380)
            .render()?,
        )?;
        assert_eq!(count_patterns(&single_svg), 0);
        assert!(inset_ring_fills(&single_svg).is_empty());

        let clean_grouped_svg = svg_text(
            &Plot::bar(
                CategoryValues::new("c", ["A", "A", "A", "B", "B", "B"])?,
                BarInput::estimates(NumericValues::new("v", [2.0, 3.0, 4.0, 3.0, 2.0, 5.0])),
            )
            .series(CategoryValues::new(
                "s",
                ["S1", "S2", "S3", "S1", "S2", "S3"],
            )?)
            .size(620, 400)
            .render()?,
        )?;
        assert_eq!(count_patterns(&clean_grouped_svg), 0);
        assert!(inset_ring_fills(&clean_grouped_svg).is_empty());

        // 2. Clean 3-series stacked bar stays solid (0 hatches) but gets 0.8px inset separator
        //    borders matching the panel background (white on light panel, dark on dark panel).
        let clean_stacked = Plot::stacked_bar(
            CategoryValues::new("c", ["A", "A", "A", "B", "B", "B"])?,
            NumericValues::new("v", [2.0, 3.0, 4.0, 3.0, 2.0, 5.0]),
            CategoryValues::new("s", ["S1", "S2", "S3", "S1", "S2", "S3"])?,
        )
        .size(620, 400);
        let light_stacked_svg = svg_text(&clean_stacked.clone().render()?)?;
        assert_eq!(count_patterns(&light_stacked_svg), 0);
        let light_rings = inset_ring_fills(&light_stacked_svg);
        assert_eq!(
            light_rings.len(),
            9,
            "6 stacked segments + 3 legend swatches"
        );
        assert!(light_rings.iter().all(|c| c == "#FFFFFF"));

        let dark = dark_theme()?;
        let dark_stacked_svg = svg_text(&clean_stacked.clone().theme(dark.clone()).render()?)?;
        assert_eq!(count_patterns(&dark_stacked_svg), 0);
        let dark_rings = inset_ring_fills(&dark_stacked_svg);
        assert_eq!(dark_rings.len(), 9);
        assert!(dark_rings.iter().all(|c| c == "#142033"));

        // 3. Explicit bar_body outline (authored Some or authored None) is preserved verbatim.
        let make_theme_with_outline = |outline: Option<DataOutlineTheme>| -> Result<Theme> {
            let base = Theme::publication();
            let bodies = base.marks().get_fills().get_bodies();
            let bar_body = bodies.get_bar_body().clone().outline(outline)?;
            let bodies = bodies.clone().bar_body(bar_body)?;
            let fills = base.marks().get_fills().clone().bodies(bodies)?;
            let marks = base.marks().clone().fills(fills)?;
            base.customize().marks(marks).build()
        };
        let explicit_red = make_theme_with_outline(Some(DataOutlineTheme::fixed(
            OutlineTheme::new(Color::rgb(200, 10, 10), 1.5)?,
        )))?;
        let explicit_svg = svg_text(&clean_stacked.clone().theme(explicit_red).render()?)?;
        assert!(
            inset_ring_fills(&explicit_svg).is_empty(),
            "authored bar_body outline must not be replaced by inset separator border"
        );
        assert!(explicit_svg.contains("stroke=\"#C80A0A\""));

        let authored_none = make_theme_with_outline(None)?;
        let authored_none_svg = svg_text(&clean_stacked.theme(authored_none).render()?)?;
        assert!(
            inset_ring_fills(&authored_none_svg).is_empty(),
            "explicitly authored outline(None) must disable automatic inset separator border"
        );

        // 4. Mixed light + dark panels sharing a Canvas legend (12-category stacked bars)
        //    and a Faceted plot (12-category stacked horizontal bars) merge losslessly:
        //    legend swatches share the white Canvas/root legend background while panel bars
        //    adapt their inset borders to their own light (#FFFFFF) vs dark (#142033) panels.
        let mut cats = Vec::new();
        let mut series = Vec::new();
        let mut vals = Vec::new();
        for g in ["X", "Y"] {
            for s in 0..12_u32 {
                cats.push(g.to_owned());
                series.push(format!("C{s:02}"));
                vals.push(f64::from((s % 3) + 2));
            }
        }
        let make_12_bar = |theme: &Theme| {
            Plot::stacked_bar(
                CategoryValues::new("group", cats.clone()).unwrap(),
                NumericValues::new("value", vals.clone()),
                CategoryValues::new("cat", series.clone()).unwrap(),
            )
            .theme(theme.clone())
        };
        let canvas_out = Canvas::grid(1, 2)?
            .size(1400, 560)
            .legend_policy(CanvasLegendPolicy::Shared)
            .panel(0, 0, make_12_bar(&Theme::publication()))?
            .panel(0, 1, make_12_bar(&dark))?
            .render()?;
        let canvas_svg = svg_text(&canvas_out)?;
        // 2 panels * 20 hatched bars + 10 merged hatched legend swatches = 50 <pattern> defs.
        assert_eq!(count_patterns(&canvas_svg), 50);
        let canvas_rings = inset_ring_fills(&canvas_svg);
        // 24 light panel bars + 12 shared white legend swatches = 36 white rings; 24 dark panel bars = 24 dark rings.
        assert_eq!(
            canvas_rings
                .iter()
                .filter(|c| c.as_str() == "#FFFFFF")
                .count(),
            36
        );
        assert_eq!(
            canvas_rings
                .iter()
                .filter(|c| c.as_str() == "#142033")
                .count(),
            24
        );

        let mut f_cats = Vec::new();
        let mut f_series = Vec::new();
        let mut f_vals = Vec::new();
        let mut f_facets = Vec::new();
        for panel in ["Light", "Dark"] {
            for s in 0..12_u32 {
                f_cats.push("Row".to_owned());
                f_series.push(format!("C{s:02}"));
                f_vals.push(f64::from((s % 3) + 2));
                f_facets.push(panel.to_owned());
            }
        }
        let facet_out = Plot::stacked_horizontal_bar(
            CategoryValues::new("group", f_cats)?,
            NumericValues::new("value", f_vals),
            CategoryValues::new("cat", f_series)?,
        )
        .facet(FacetSpec::wrap(CategoryValues::new("panel", f_facets)?, 2)?)
        .theme_in(ViewTarget::facet("Dark"), dark)?
        .size(1200, 560)
        .render()?;
        let facet_svg = svg_text(&facet_out)?;
        // 2 facet panels * 10 hatched bars + 10 merged hatched legend swatches = 30 <pattern> defs.
        assert_eq!(count_patterns(&facet_svg), 30);
        let facet_rings = inset_ring_fills(&facet_svg);
        // 12 light facet bars + 12 shared white legend swatches = 24 white rings; 12 dark facet bars = 12 dark rings.
        assert_eq!(
            facet_rings
                .iter()
                .filter(|c| c.as_str() == "#FFFFFF")
                .count(),
            24
        );
        assert_eq!(
            facet_rings
                .iter()
                .filter(|c| c.as_str() == "#142033")
                .count(),
            12
        );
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

    fn parse_hex_rgb(hex: &str) -> Option<crate::theme::OpaqueColor> {
        let raw = hex.strip_prefix('#')?;
        if raw.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
        let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
        let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
        Some(crate::theme::OpaqueColor::rgb(r, g, b))
    }

    fn theme_with_explicit_point_shape(
        base: &crate::Theme,
        shape: crate::style::PointShape,
    ) -> Result<crate::Theme> {
        let primary = base
            .marks()
            .get_points()
            .get_primary()
            .clone()
            .shape(shape)?;
        let points = base.marks().get_points().clone().primary(primary)?;
        let marks = base.marks().clone().points(points)?;
        base.customize().marks(marks).build()
    }

    #[test]
    fn scatter_category_keys_match_the_uniform_point_paint() -> Result<()> {
        use crate::scales::{AlphaEncoding, ColorChannel};
        let sample = Plot::scatter(
            NumericValues::new("x", [1., 2.]),
            NumericValues::new("y", [1., 2.]),
        );
        let groups = CategoryValues::new("zone", ["river", "sea"])?;
        let by_hue = sample.clone().hue(groups.clone());
        let by_channel = sample.point_color(ColorChannel::Categorical(groups));
        let assert_key = |plot: Plot<crate::kind::Scatter>, opacity: &str| -> Result<()> {
            let fills = extract_circle_fills(&svg_text(&plot.render()?)?);
            assert_eq!(fills.len(), 4);
            assert_eq!(fills[..2], fills[2..]);
            assert!(
                fills.iter().all(|(_, a)| a.as_deref() == Some(opacity)),
                "{fills:?}"
            );
            Ok(())
        };
        assert_key(by_hue.clone(), "0.8")?;
        assert_key(by_channel.clone(), "0.8")?;
        let theme = theme_with_explicit_point_alpha(&crate::Theme::publication(), 0.55)?;
        assert_key(by_hue.theme(theme), "0.55")?;
        assert_key(by_channel.point_alpha(AlphaEncoding::fixed(0.35)?)?, "0.35")
    }

    #[test]
    fn scatter_auxiliary_shapes_apply_and_respect_size_and_explicit_shape_locks() -> Result<()> {
        let xy4 = Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4.]),
            NumericValues::new("y", [1., 2., 3., 4.]),
        )
        .size(640, 440)
        .point_alpha(crate::scales::AlphaEncoding::fixed(1.)?)?;
        // Opaque points retain the four well-separated seeds through both color routes.
        for (check_legend_circles, plot) in [
            (
                true,
                xy4.clone()
                    .hue(CategoryValues::new("cat", ["A", "B", "C", "D"])?),
            ),
            (
                false,
                xy4.point_color(crate::scales::ColorChannel::Categorical(
                    CategoryValues::new("cat", ["A", "B", "C", "D"])?,
                )),
            ),
        ] {
            let markers = extract_marker_tags(&svg_text(&plot.render()?)?);
            assert_eq!(markers.len(), 8);
            assert!(
                markers[0..4].iter().all(|(tag, _)| tag == "circle"),
                "expected clean circle marks for 4 opaque categories, got {markers:?}"
            );
            if check_legend_circles {
                assert_eq!(&markers[0..4], &markers[4..8]);
            }
            assert_eq!(
                markers[0..4]
                    .iter()
                    .map(|(_, fill)| fill.as_str())
                    .collect::<Vec<_>>(),
                vec!["#0072B2", "#D55E00", "#009E73", "#CC79A7"]
            );
        }

        // 7 categories activate auxiliary shapes on marks and legend for both hue and point_color.
        let cats7 = CategoryValues::new("cat", ["A", "B", "C", "D", "E", "F", "G"])?;
        let base = Plot::scatter(
            NumericValues::new("x", [1., 2., 3., 4., 5., 6., 7.]),
            NumericValues::new("y", [1., 2., 3., 4., 5., 6., 7.]),
        )
        .size(640, 440);
        let hue7 = base.clone().hue(cats7.clone());
        for plot in [
            hue7.clone(),
            base.point_color(crate::scales::ColorChannel::Categorical(cats7)),
        ] {
            let markers = extract_marker_tags(&svg_text(&plot.render()?)?);
            assert_eq!(markers.len(), 14);
            assert_eq!(markers[0].0, "circle");
            assert_eq!(markers[1].0, "path");
            assert_eq!(markers[2].0, "polygon");
            assert_eq!(markers[3].0, "path");
            assert_eq!(markers[4].0, "polygon");
            assert_eq!(markers[5].0, "hollow-circle");
            assert_eq!(markers[6].0, "polygon");
            assert_eq!(&markers[0..7], &markers[7..14]);
        }

        // SizeScale and explicit theme point_shape each suppress automatic auxiliary shapes.
        let sized = hue7.clone().point_size(
            NumericValues::new("sz", [1., 2., 3., 4., 5., 6., 7.]),
            crate::scales::SizeScale::area(3.0, 9.0)?,
        );
        assert!(extract_marker_tags(&svg_text(&sized.render()?)?)
            .iter()
            .all(|(tag, _)| tag == "circle"));
        let explicit_theme = theme_with_explicit_point_shape(
            &crate::Theme::publication(),
            crate::style::PointShape::Circle,
        )?;
        let explicit_markers =
            extract_marker_tags(&svg_text(&hue7.theme(explicit_theme).render()?)?);
        assert_eq!(explicit_markers.len(), 14);
        assert!(explicit_markers.iter().all(|(tag, _)| tag == "circle"));
        Ok(())
    }

    fn contrast_against_white_and_band(hex: &str, band_alpha: f64) -> (f64, f64) {
        let rgb = parse_hex_rgb(hex).expect("hex color");
        let fg = [
            f64::from(rgb.red()) / 255.0,
            f64::from(rgb.green()) / 255.0,
            f64::from(rgb.blue()) / 255.0,
        ];
        let white = [1.0, 1.0, 1.0];
        let band = [
            fg[0] * band_alpha + white[0] * (1.0 - band_alpha),
            fg[1] * band_alpha + white[1] * (1.0 - band_alpha),
            fg[2] * band_alpha + white[2] * (1.0 - band_alpha),
        ];
        let srgb_lum = |c: [f64; 3]| {
            let lin = |v: f64| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
        };
        let ratio = |a: [f64; 3], b: [f64; 3]| {
            let (la, lb) = (srgb_lum(a), srgb_lum(b));
            (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
        };
        (ratio(fg, white), ratio(fg, band))
    }

    fn make_line_with_band(series_count: u16) -> Result<Plot<crate::kind::Line>> {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let mut lo = Vec::new();
        let mut hi = Vec::new();
        let mut names = Vec::new();
        for s in 0..series_count {
            let offset = f64::from(s);
            let label = format!("S{}", s + 1);
            for x in [1.0, 2.0, 3.0] {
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
    fn line_with_band_assigns_auxiliary_patterns_meets_contrast_and_respects_explicit_pattern(
    ) -> Result<()> {
        // 3 well-separated Publication series with bands keep solid lines and >= 3:1 contrast.
        let clean_svg = svg_text(&make_line_with_band(3)?.render()?)?;
        let clean_strokes = extract_series_strokes(&clean_svg);
        assert_eq!(
            clean_strokes.len(),
            6,
            "unexpected strokes: {clean_strokes:?}"
        );
        assert!(
            clean_strokes.iter().all(|(_, dash)| dash.is_none()),
            "3 well-separated series must stay solid: {clean_strokes:?}"
        );
        assert_eq!(&clean_strokes[0..3], &clean_strokes[3..6]);

        let theme = crate::Theme::publication().resolve()?;
        let band_alpha = theme
            .marks
            .get_fills()
            .get_bands()
            .get_line_band()
            .get_fill_alpha();
        for (hex, _) in &clean_strokes[0..3] {
            let (outside, inside) = contrast_against_white_and_band(hex, band_alpha);
            assert!(
                outside >= 3.0 && inside >= 3.0,
                "line color {hex} failed 3:1 contrast: outside={outside:.3}, inside={inside:.3}"
            );
        }

        // 7 series activate auxiliary dash patterns on both curves and legend handles.
        let auto_svg = svg_text(&make_line_with_band(7)?.render()?)?;
        let polylines = extract_series_strokes(&auto_svg);
        assert_eq!(polylines.len(), 14, "unexpected strokes: {polylines:?}");
        assert_eq!(polylines[0].1, None);
        assert!(polylines[1].1.is_some());
        assert!(polylines[2].1.is_some());
        assert_ne!(polylines[1].1, polylines[2].1);
        assert_eq!(&polylines[0..7], &polylines[7..14]);

        for (hex, _) in &polylines[0..7] {
            let (outside, inside) = contrast_against_white_and_band(hex, band_alpha);
            assert!(
                outside >= 3.0 && inside >= 3.0,
                "line color {hex} failed 3:1 contrast: outside={outside:.3}, inside={inside:.3}"
            );
        }

        let explicit_series = crate::Theme::publication()
            .marks()
            .get_data_lines()
            .get_series_line()
            .clone()
            .pattern(crate::style::LinePattern::Solid)?;
        let explicit_lines = crate::Theme::publication()
            .marks()
            .get_data_lines()
            .clone()
            .series_line(explicit_series)?;
        let explicit_marks = crate::Theme::publication()
            .marks()
            .clone()
            .data_lines(explicit_lines)?;
        let explicit_theme = crate::Theme::publication()
            .customize()
            .marks(explicit_marks)
            .build()?;
        let explicit_svg = svg_text(&make_line_with_band(7)?.theme(explicit_theme).render()?)?;
        let dashed_series = extract_series_strokes(&explicit_svg)
            .into_iter()
            .filter(|(_, dash)| dash.is_some())
            .count();
        assert_eq!(
            dashed_series, 0,
            "explicit theme line_pattern must suppress automatic dash patterns"
        );
        Ok(())
    }

    #[test]
    fn faceted_scatter_preserves_identical_slot_color_and_auxiliary_shape_with_empty_facet(
    ) -> Result<()> {
        use crate::layout::{FacetEmpty, FacetSpec};

        // 2x2 grid with ("N","b") empty; ("N","a") has A..G (7 categories trigger auxiliary shapes);
        // ("S","a") has only B (slot 1 -> polygon); ("S","b") has only A (slot 0 -> circle) and C (slot 2 -> polygon).
        let split = FacetSpec::grid(
            CategoryValues::new("row", ["N", "N", "N", "N", "N", "N", "N", "S", "S", "S"])?,
            CategoryValues::new("col", ["a", "a", "a", "a", "a", "a", "a", "a", "b", "b"])?,
        )?
        .empty(FacetEmpty::Keep);
        let svg = svg_text(
            &Plot::scatter(
                NumericValues::new("x", [1., 2., 3., 4., 5., 6., 7., 1., 1., 2.]),
                NumericValues::new("y", [1., 2., 3., 4., 5., 6., 7., 1., 1., 2.]),
            )
            .hue(CategoryValues::new(
                "cat",
                ["A", "B", "C", "D", "E", "F", "G", "B", "A", "C"],
            )?)
            .facet(split)
            .size(1000, 720)
            .render()?,
        )?;
        let markers = extract_marker_tags(&svg);
        // 10 scatter marks + 7 single merged legend glyphs = 17 markers (no second legend section!).
        assert_eq!(markers.len(), 17, "markers: {markers:?}");
        // First 7 entries are ("N","a") slots 0..7 = A..G.
        let slot_a = &markers[0];
        let slot_b = &markers[1];
        let slot_c = &markers[2];
        let slot_d = &markers[3];
        assert_eq!(slot_a.0, "circle");
        assert_eq!(slot_b.0, "path");
        assert_eq!(slot_c.0, "polygon");
        assert_eq!(slot_d.0, "path");
        // Every occurrence across all occupied facets ("N","a"), ("S","a"), ("S","b") and the
        // merged legend preserves the exact slot -> (color, shape) mapping:
        // A appears 3 times, B 3 times, C 3 times, D 2 times.
        assert_eq!(markers.iter().filter(|m| *m == slot_a).count(), 3);
        assert_eq!(markers.iter().filter(|m| *m == slot_b).count(), 3);
        assert_eq!(markers.iter().filter(|m| *m == slot_c).count(), 3);
        assert_eq!(markers.iter().filter(|m| *m == slot_d).count(), 2);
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
