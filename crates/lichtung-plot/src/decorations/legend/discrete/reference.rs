//! Lazy semantic indexing and resolution of native legend references against
//! the already prepared automatic baseline. No index is built unless a plan
//! actually contains native references.

use std::collections::{hash_map::Entry, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use super::super::identity::PrimaryTitleIdentity;
use super::super::source::RgbBinding;
use super::{
    reserve_growth, AuthoredGuideOwner, GuideEntryIdentity, GuideKeySource, GuideSectionBody,
    GuideSectionIdentity, LegendOwnerScope, PreparedGuide, PreparedGuideEntry,
    PreparedGuideSection,
};
use crate::alpha::{AlphaExampleKey, AlphaMapping, AlphaSemantics, AlphaTarget, AlphaUnitKind};
use crate::data::category::RawField;
use crate::data::RawKey;
use crate::guides::reference::{canonical_domain_bits, LegendRefSelector};
use crate::guides::{LegendGroupKind, LegendRef};
use crate::layout::{ComponentAddress, FacetCell, PanelPath, PanelStep};
use crate::scales::ScaleChannel;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResolvedReference {
    Section(usize),
    Member { section: usize, entry: usize },
}

struct SectionCandidate {
    kind: LegendGroupKind,
    fields: Option<Vec<RawField>>,
    target: Option<AlphaTarget>,
    unit: Option<AlphaUnitKind>,
    domain: Option<[u64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum EntryIndexKey {
    Category(RawKey),
    Pair {
        fields: [RawKey; 2],
        values: [RawKey; 2],
    },
    AlphaSample(RawKey),
    AlphaInterval {
        lower: Option<u64>,
        upper: Option<u64>,
    },
}

enum Positions {
    One((usize, usize)),
    Many(Vec<(usize, usize)>),
}

#[derive(Clone, Copy)]
enum ChannelCache {
    Uncomputed,
    Computed(Option<ScaleChannel>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceChannel {
    None,
    One(ScaleChannel),
    Mixed,
}

impl SourceChannel {
    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::None, value) | (value, Self::None) => value,
            (Self::One(left), Self::One(right)) if left == right => Self::One(left),
            _ => Self::Mixed,
        }
    }

    const fn unique(self) -> Option<ScaleChannel> {
        match self {
            Self::One(channel) => Some(channel),
            Self::None | Self::Mixed => None,
        }
    }
}

#[derive(Clone, Copy)]
struct SectionOwnerSummary {
    whole_channel: SourceChannel,
    channels_mask: u16,
    owner_index: usize,
}

struct SectionOwnerIndex<'a> {
    by_address: HashMap<&'a ComponentAddress, SectionOwnerSummary>,
    order: Vec<&'a ComponentAddress>,
    entry_channels: HashMap<(usize, usize), SourceChannel>,
    alpha_source_buckets: Option<Vec<Vec<usize>>>,
}

#[derive(Clone, Copy)]
enum OwnerResolution<'a> {
    Unconstrained,
    Resolved(&'a ComponentAddress),
    Missing,
}

pub(super) struct ReferenceResolver<'a, 'src> {
    baseline: Option<&'a PreparedGuide>,
    owner: String,
    owner_scope: LegendOwnerScope<'a, 'src>,
    operation: &'a crate::font::canonical::OperationContext,
    candidates: Vec<SectionCandidate>,
    channels: Vec<ChannelCache>,
    section_owners: Vec<Option<SectionOwnerIndex<'a>>>,
    canvas_names: Option<HashMap<&'a str, usize>>,
    facet_indices: HashMap<usize, HashMap<&'a FacetCell, usize>>,
    address_labels: Option<HashMap<&'a ComponentAddress, String>>,
    alpha_member_owners: HashMap<(usize, usize), HashSet<usize>>,
    entry_index: Option<HashMap<EntryIndexKey, Positions>>,
    materialized: Vec<Option<Arc<PreparedGuideSection>>>,
}

fn channel_bit(channel: ScaleChannel) -> u16 {
    match channel {
        ScaleChannel::Color => 1 << 0,
        ScaleChannel::PointColor => 1 << 1,
        ScaleChannel::LineColor => 1 << 2,
        ScaleChannel::FillColor => 1 << 3,
        ScaleChannel::EdgeColor => 1 << 4,
        ScaleChannel::TextColor => 1 << 5,
        ScaleChannel::Size => 1 << 6,
        ScaleChannel::PointSize => 1 << 7,
        ScaleChannel::Width => 1 << 8,
        ScaleChannel::LineWidth => 1 << 9,
        ScaleChannel::PointAlpha => 1 << 10,
        ScaleChannel::LineAlpha => 1 << 11,
        ScaleChannel::FillAlpha => 1 << 12,
    }
}

fn channel_mask_matches(requested: ScaleChannel, mask: u16) -> bool {
    if requested == ScaleChannel::Color {
        const COLOR_FAMILY: u16 = (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5);
        (mask & COLOR_FAMILY) != 0
    } else {
        (mask & channel_bit(requested)) != 0
    }
}

fn guide_source_channel(source: &GuideKeySource) -> SourceChannel {
    let paints = &source.mapping.paint_bindings;
    let mut found = SourceChannel::None;
    for (binding, channel) in [
        (&paints.point_fill, ScaleChannel::PointColor),
        (&paints.point_outline, ScaleChannel::EdgeColor),
        (&paints.line_stroke, ScaleChannel::LineColor),
        (&paints.fill_paint, ScaleChannel::FillColor),
        (&paints.fill_outline, ScaleChannel::EdgeColor),
    ] {
        if matches!(binding, Some(RgbBinding::Mapped { .. })) {
            found = found.merge(SourceChannel::One(channel));
            if found == SourceChannel::Mixed {
                return found;
            }
        }
    }
    found
}

fn record_section_owner<'a>(
    index: &mut SectionOwnerIndex<'a>,
    address: &'a ComponentAddress,
    channel: SourceChannel,
) -> Result<usize> {
    let bit = channel.unique().map_or(0, channel_bit);
    if let Some(summary) = index.by_address.get_mut(address) {
        summary.whole_channel = summary.whole_channel.merge(channel);
        summary.channels_mask |= bit;
        return Ok(summary.owner_index);
    }
    crate::operation::check()?;
    index.by_address.try_reserve(1).map_err(|error| {
        Error::Render(format!("legend owner index reservation: {error}").into())
    })?;
    reserve_growth(&mut index.order, 1)?;
    let owner_index = index.order.len();
    index.order.push(address);
    index.by_address.insert(
        address,
        SectionOwnerSummary {
            whole_channel: channel,
            channels_mask: bit,
            owner_index,
        },
    );
    Ok(owner_index)
}

fn build_section_owners(section: &PreparedGuideSection) -> Result<SectionOwnerIndex<'_>> {
    let mut index = SectionOwnerIndex {
        by_address: HashMap::new(),
        order: Vec::new(),
        entry_channels: HashMap::new(),
        alpha_source_buckets: None,
    };
    match &section.body {
        GuideSectionBody::ContinuousColor(color) => {
            for source in color.sources.iter() {
                crate::operation::check()?;
                record_section_owner(
                    &mut index,
                    &source.owner,
                    SourceChannel::One(source.channel),
                )?;
            }
        }
        GuideSectionBody::Alpha(alpha) => {
            let channel = match &section.identity {
                GuideSectionIdentity::Alpha(identity) => {
                    SourceChannel::One(alpha_channel(identity.target))
                }
                _ => SourceChannel::None,
            };
            if matches!(
                section.identity,
                GuideSectionIdentity::Alpha(ref identity)
                    if matches!(
                        identity.semantics,
                        AlphaSemantics::Categorical | AlphaSemantics::Threshold
                    )
            ) {
                index.alpha_source_buckets = Some(Vec::new());
            }
            for (source_index, source) in alpha.sources().iter().enumerate() {
                crate::operation::check()?;
                let owner_index = record_section_owner(&mut index, &source.owner, channel)?;
                if let Some(buckets) = &mut index.alpha_source_buckets {
                    while buckets.len() <= owner_index {
                        reserve_growth(buckets, 1)?;
                        buckets.push(Vec::new());
                    }
                    reserve_growth(&mut buckets[owner_index], 1)?;
                    buckets[owner_index].push(source_index);
                }
            }
        }
        GuideSectionBody::Symbols(entries) => {
            for (entry_index, entry) in entries.iter().enumerate() {
                crate::operation::check()?;
                for source in entry.sources.iter() {
                    crate::operation::check()?;
                    let channel = guide_source_channel(source);
                    let owner_index =
                        record_section_owner(&mut index, &source.contributor_address, channel)?;
                    let key = (owner_index, entry_index);
                    if let Some(existing) = index.entry_channels.get_mut(&key) {
                        let merged = existing.merge(channel);
                        *existing = merged;
                    } else {
                        crate::operation::check()?;
                        index.entry_channels.try_reserve(1).map_err(|error| {
                            Error::Render(
                                format!("legend owner entry index reservation: {error}").into(),
                            )
                        })?;
                        index.entry_channels.insert(key, channel);
                    }
                }
            }
        }
        GuideSectionBody::AuthoredAlpha(_)
        | GuideSectionBody::Swatches(_)
        | GuideSectionBody::Symbol(_) => {}
    }
    Ok(index)
}

fn alpha_member_owned_by(
    alpha: &crate::decorations::legend::alpha::PreparedAlphaSection,
    owners: &SectionOwnerIndex<'_>,
    cache: &mut HashMap<(usize, usize), HashSet<usize>>,
    section_index: usize,
    entry_index: usize,
    owner_index: usize,
) -> Result<bool> {
    let GuideEntryIdentity::AlphaMember(member) = &alpha.entries[entry_index].identity else {
        return Ok(false);
    };
    let ordinal = usize::try_from(member.ordinal)
        .map_err(|_| Error::Render("alpha member ordinal overflow".into()))?;
    let key = (section_index, owner_index);
    if !cache.contains_key(&key) {
        let mut ordinals = HashSet::new();
        if let Some(bucket) = owners
            .alpha_source_buckets
            .as_ref()
            .and_then(|buckets| buckets.get(owner_index))
        {
            for &source_index in bucket {
                crate::operation::check()?;
                let source = alpha.sources().get(source_index).ok_or_else(|| {
                    Error::Render("alpha owner source index is outside its sources".into())
                })?;
                let values = source.input.values().ok_or_else(|| {
                    Error::Render("alpha guide source is missing declared values".into())
                })?;
                for glyph in source.glyphs.iter() {
                    for actual in glyph.members.iter() {
                        crate::operation::check()?;
                        let Some(index) = actual.value.index else {
                            continue;
                        };
                        let Some(found) = values.declaration_ordinal(index)? else {
                            continue;
                        };
                        if !ordinals.contains(&found) {
                            crate::operation::check()?;
                            ordinals.try_reserve(1).map_err(|error| {
                                Error::Render(
                                    format!("alpha owner membership reservation: {error}").into(),
                                )
                            })?;
                            ordinals.insert(found);
                        }
                    }
                }
            }
        }
        cache.try_reserve(1).map_err(|error| {
            Error::Render(format!("alpha owner membership cache reservation: {error}").into())
        })?;
        cache.insert(key, ordinals);
    }
    Ok(cache
        .get(&key)
        .is_some_and(|ordinals| ordinals.contains(&ordinal)))
}

fn member_matches_owner(
    baseline: &PreparedGuide,
    owners: &SectionOwnerIndex<'_>,
    alpha_owners: &mut HashMap<(usize, usize), HashSet<usize>>,
    section_index: usize,
    entry_index: usize,
    address: &ComponentAddress,
    requested_channel: Option<ScaleChannel>,
) -> Result<bool> {
    let section = &baseline.sections[section_index];
    let Some(summary) = owners.by_address.get(address) else {
        return Ok(false);
    };
    match &section.body {
        GuideSectionBody::Symbols(_) => {
            let Some(channel) = owners
                .entry_channels
                .get(&(summary.owner_index, entry_index))
            else {
                return Ok(false);
            };
            Ok(match requested_channel {
                None => true,
                Some(requested) => channel.unique().is_some_and(|actual| {
                    crate::guides::reference::legend_channel_matches(requested, actual)
                }),
            })
        }
        GuideSectionBody::Alpha(alpha) => {
            if let Some(requested) = requested_channel {
                let actual = match &section.identity {
                    GuideSectionIdentity::Alpha(identity) => Some(alpha_channel(identity.target)),
                    _ => None,
                };
                if !actual.is_some_and(|actual| {
                    crate::guides::reference::legend_channel_matches(requested, actual)
                }) {
                    return Ok(false);
                }
            }
            match alpha.mapping() {
                Some(
                    AlphaMapping::Linear { .. }
                    | AlphaMapping::Log10 { .. }
                    | AlphaMapping::Continuous { .. },
                ) => Ok(true),
                Some(AlphaMapping::Categorical(_) | AlphaMapping::Threshold { .. }) => {
                    alpha_member_owned_by(
                        alpha,
                        owners,
                        alpha_owners,
                        section_index,
                        entry_index,
                        summary.owner_index,
                    )
                }
                Some(AlphaMapping::Undeclared) | None => Ok(false),
            }
        }
        GuideSectionBody::ContinuousColor(_)
        | GuideSectionBody::AuthoredAlpha(_)
        | GuideSectionBody::Swatches(_)
        | GuideSectionBody::Symbol(_) => Ok(false),
    }
}

fn format_facet_cell(cell: &FacetCell) -> String {
    if let Some(level) = cell.raw_single() {
        format!("facet({level:?})")
    } else if let Some((row, column)) = cell.raw_grid() {
        format!("facet(({row:?}, {column:?}))")
    } else {
        format!("facet({cell:?})")
    }
}

fn format_panel_path(path: &PanelPath) -> String {
    if path.is_root() {
        return "root".into();
    }
    let mut out = String::new();
    for (index, step) in path.steps().iter().enumerate() {
        if index > 0 {
            out.push_str(" / ");
        }
        match step {
            PanelStep::Cell(row, column) => {
                write!(out, "({row}, {column})").expect("string write");
            }
            PanelStep::Free(id) => {
                write!(out, "free #{id}").expect("string write");
            }
            PanelStep::Named(name) => {
                write!(out, "{name:?}").expect("string write");
            }
            PanelStep::Facet(cell) => out.push_str(&format_facet_cell(cell)),
            PanelStep::Matrix(x, y) => {
                write!(out, "matrix({x:?}, {y:?})").expect("string write");
            }
            PanelStep::Marginal(region) => {
                write!(out, "marginal({region:?})").expect("string write");
            }
            PanelStep::UpsetAttribute(index) => {
                write!(out, "upset_attribute({index})").expect("string write");
            }
            PanelStep::Inset(index) => {
                write!(out, "inset({index})").expect("string write");
            }
            PanelStep::FloatingComponent(index) => {
                write!(out, "floating-component({index})").expect("string write");
            }
            PanelStep::ComponentRail(index) => {
                write!(out, "component-rail({index})").expect("string write");
            }
        }
    }
    out
}

fn section_kind(section: &PreparedGuideSection) -> LegendGroupKind {
    match &section.body {
        GuideSectionBody::Swatches(_) => LegendGroupKind::Swatches,
        GuideSectionBody::ContinuousColor(_) => LegendGroupKind::Colorbar,
        GuideSectionBody::Alpha(_) | GuideSectionBody::AuthoredAlpha(_) => LegendGroupKind::Alpha,
        GuideSectionBody::Symbols(_) | GuideSectionBody::Symbol(_) => LegendGroupKind::Entries,
    }
}

fn section_fields(identity: &GuideSectionIdentity) -> Option<Vec<RawField>> {
    match identity {
        GuideSectionIdentity::Combined(PrimaryTitleIdentity::Field(field)) => {
            Some(vec![field.clone()])
        }
        GuideSectionIdentity::Combined(PrimaryTitleIdentity::Pair { group, hue }) => {
            Some(vec![group.clone(), hue.clone()])
        }
        GuideSectionIdentity::GroupStyle(field)
        | GuideSectionIdentity::Joint(field)
        | GuideSectionIdentity::HueColor(field)
        | GuideSectionIdentity::ContinuousColor(field) => Some(vec![field.clone()]),
        GuideSectionIdentity::Alpha(identity) => Some(vec![identity.field.clone()]),
        GuideSectionIdentity::Combined(
            PrimaryTitleIdentity::Series | PrimaryTitleIdentity::BarSign,
        )
        | GuideSectionIdentity::Literal(_)
        | GuideSectionIdentity::SupplementalSeries
        | GuideSectionIdentity::Authored(_) => None,
    }
}

fn alpha_channel(target: AlphaTarget) -> ScaleChannel {
    match target {
        AlphaTarget::Point => ScaleChannel::PointAlpha,
        AlphaTarget::Line => ScaleChannel::LineAlpha,
        AlphaTarget::Fill => ScaleChannel::FillAlpha,
    }
}

fn section_alpha_identity(section: &PreparedGuideSection) -> Option<(AlphaTarget, AlphaUnitKind)> {
    match (&section.identity, &section.body) {
        (GuideSectionIdentity::Alpha(identity), GuideSectionBody::Alpha(_)) => {
            Some((identity.target, identity.unit))
        }
        _ => None,
    }
}

fn section_domain(section: &PreparedGuideSection) -> Option<[u64; 2]> {
    let pair = match &section.body {
        GuideSectionBody::ContinuousColor(color) => color.mapping.is_some().then_some(color.domain),
        GuideSectionBody::Alpha(alpha) => match alpha.mapping() {
            Some(
                AlphaMapping::Linear {
                    domain: [min, max], ..
                }
                | AlphaMapping::Log10 {
                    domain: [min, max], ..
                }
                | AlphaMapping::Continuous {
                    domain: [min, max], ..
                },
            ) => Some((*min, *max)),
            Some(
                AlphaMapping::Undeclared
                | AlphaMapping::Categorical(_)
                | AlphaMapping::Threshold { .. },
            )
            | None => None,
        },
        GuideSectionBody::AuthoredAlpha(_)
        | GuideSectionBody::Symbols(_)
        | GuideSectionBody::Symbol(_)
        | GuideSectionBody::Swatches(_) => None,
    };
    pair.and_then(|(min, max)| {
        (min.is_finite() && max.is_finite() && min <= max)
            .then(|| [canonical_domain_bits(min), canonical_domain_bits(max)])
    })
}

fn entry_index_key(entry: &PreparedGuideEntry) -> Option<EntryIndexKey> {
    match &entry.identity {
        GuideEntryIdentity::Category { value, .. } => {
            Some(EntryIndexKey::Category(value.key().clone()))
        }
        GuideEntryIdentity::Pair {
            group_field,
            group_value,
            hue_field,
            hue_value,
        } => Some(EntryIndexKey::Pair {
            fields: [group_field.key().clone(), hue_field.key().clone()],
            values: [group_value.key().clone(), hue_value.key().clone()],
        }),
        GuideEntryIdentity::AlphaMember(member) => match &member.key {
            AlphaExampleKey::Sample(raw) | AlphaExampleKey::Category(raw) => {
                Some(EntryIndexKey::AlphaSample(raw.clone()))
            }
            AlphaExampleKey::Interval { lower, upper } => {
                let bits = |value: Option<&RawKey>| match value {
                    Some(RawKey::Float(value)) => Some(value.to_bits()),
                    _ => None,
                };
                Some(EntryIndexKey::AlphaInterval {
                    lower: bits(lower.as_ref()),
                    upper: bits(upper.as_ref()),
                })
            }
        },
        GuideEntryIdentity::Authored(_)
        | GuideEntryIdentity::BarSign { .. }
        | GuideEntryIdentity::Horizon { .. }
        | GuideEntryIdentity::Dependence { .. }
        | GuideEntryIdentity::DumbbellEndpoint { .. }
        | GuideEntryIdentity::RegressionObservation
        | GuideEntryIdentity::RegressionFit { .. }
        | GuideEntryIdentity::SupplementalLayer { .. } => None,
    }
}

fn selector_lookup_key(selector: &LegendRefSelector) -> Option<EntryIndexKey> {
    match selector {
        LegendRefSelector::Entry(value) => Some(EntryIndexKey::Category(value.clone())),
        LegendRefSelector::EntryPair(pairs) => {
            let [first, second] = pairs.as_ref() else {
                return None;
            };
            Some(EntryIndexKey::Pair {
                fields: [first.0.clone(), second.0.clone()],
                values: [first.1.clone(), second.1.clone()],
            })
        }
        LegendRefSelector::AlphaSample(raw) => Some(EntryIndexKey::AlphaSample(raw.clone())),
        LegendRefSelector::AlphaInterval { lower, upper } => Some(EntryIndexKey::AlphaInterval {
            lower: *lower,
            upper: *upper,
        }),
    }
}

impl<'a, 'src> ReferenceResolver<'a, 'src> {
    pub(super) fn new(
        baseline: Option<&'a PreparedGuide>,
        owner: AuthoredGuideOwner<'_>,
        owner_scope: LegendOwnerScope<'a, 'src>,
        operation: &'a crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let owner = owner.description();
        crate::operation::check()?;
        let length = baseline.map_or(0, |baseline| baseline.sections.len());
        let mut candidates = Vec::new();
        reserve_growth(&mut candidates, length)?;
        if let Some(baseline) = baseline {
            for section in baseline.sections.iter() {
                crate::operation::check()?;
                let alpha_identity = section_alpha_identity(section);
                candidates.push(SectionCandidate {
                    kind: section_kind(section),
                    fields: section_fields(&section.identity),
                    target: alpha_identity.map(|(target, _)| target),
                    unit: alpha_identity.map(|(_, unit)| unit),
                    domain: section_domain(section),
                });
            }
        }
        let mut channels = Vec::new();
        reserve_growth(&mut channels, length)?;
        channels.resize_with(length, || ChannelCache::Uncomputed);
        let mut section_owners = Vec::new();
        reserve_growth(&mut section_owners, length)?;
        section_owners.resize_with(length, || None);
        let mut materialized = Vec::new();
        reserve_growth(&mut materialized, length)?;
        materialized.resize_with(length, || None);
        Ok(Self {
            baseline,
            owner,
            owner_scope,
            operation,
            candidates,
            channels,
            section_owners,
            canvas_names: None,
            facet_indices: HashMap::new(),
            address_labels: None,
            alpha_member_owners: HashMap::new(),
            entry_index: None,
            materialized,
        })
    }

    pub(super) fn baseline_section(&self, index: usize) -> &PreparedGuideSection {
        &self
            .baseline
            .expect("resolved reference has a baseline")
            .sections[index]
    }

    fn resolve_facet_owner(
        &mut self,
        panels: &'a [crate::orchestrator::registration::PlotRegistrationBuild<'src>],
        steps: &[PanelStep],
    ) -> Result<OwnerResolution<'a>> {
        let [PanelStep::Facet(cell)] = steps else {
            return Ok(OwnerResolution::Missing);
        };
        let Some(first) = panels.first() else {
            return Ok(OwnerResolution::Missing);
        };
        let key = first.scope.id.slot;
        if !self.facet_indices.contains_key(&key) {
            self.facet_indices
                .try_reserve(1)
                .map_err(|err| Error::Render(format!("facet owners: {err}").into()))?;
            let mut map = HashMap::new();
            map.try_reserve(panels.len()).map_err(|error| {
                Error::Render(format!("facet owner index reservation: {error}").into())
            })?;
            for (slot, panel) in panels.iter().enumerate() {
                crate::operation::check()?;
                if let Some(facet) = &panel.scope.numeric_owner.original_facet {
                    map.insert(facet, slot);
                }
            }
            self.facet_indices.insert(key, map);
        }
        Ok(
            match self
                .facet_indices
                .get(&key)
                .and_then(|map| map.get(cell).copied())
            {
                Some(slot) => OwnerResolution::Resolved(&panels[slot].scope.address),
                None => OwnerResolution::Missing,
            },
        )
    }

    fn resolve_canvas_shared_owner(
        &mut self,
        placements: &'a crate::canvas::Placements,
        slots: &'a [Option<crate::orchestrator::root::CanvasAnchor>],
        panels: &'a [crate::orchestrator::registration::PlotRegistrationBuild<'src>],
        prefix_path: &'a PanelPath,
        path: &PanelPath,
    ) -> Result<OwnerResolution<'a>> {
        let steps = path.steps();
        let local = if !prefix_path.is_root()
            && steps.len() > prefix_path.steps().len()
            && steps.starts_with(prefix_path.steps())
            && !matches!(steps, [_, PanelStep::Facet(_)])
        {
            &steps[prefix_path.steps().len()..]
        } else {
            steps
        };
        let Some((step, tail)) = local.split_first() else {
            return Ok(OwnerResolution::Missing);
        };
        let index = match step {
            PanelStep::Named(name) if !placements.has_name_index() => {
                if self.canvas_names.is_none() {
                    self.canvas_names = Some(placements.build_name_index()?);
                }
                self.canvas_names
                    .as_ref()
                    .and_then(|map| map.get(name.as_str()).copied())
            }
            _ => placements.resolve_step(step).ok(),
        };
        let Some(index) = index else {
            return Ok(OwnerResolution::Missing);
        };
        let Some(anchor) = slots.get(index).and_then(Option::as_ref) else {
            return Ok(OwnerResolution::Missing);
        };
        let Some(range) = anchor.plot_slots() else {
            return Ok(OwnerResolution::Missing);
        };
        let panel = &panels[range.start];
        if panel.source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
            return Ok(OwnerResolution::Missing);
        }
        if panel.source.has_facets() {
            return self.resolve_facet_owner(&panels[range], tail);
        }
        if !tail.is_empty() {
            return Ok(OwnerResolution::Missing);
        }
        Ok(OwnerResolution::Resolved(&panel.scope.address))
    }

    fn resolve_owner(&mut self, path: &PanelPath) -> Result<OwnerResolution<'a>> {
        crate::operation::check()?;
        match self.owner_scope {
            LegendOwnerScope::Standalone { address } => Ok(if path.is_root() {
                OwnerResolution::Resolved(address)
            } else {
                OwnerResolution::Missing
            }),
            LegendOwnerScope::CanvasPlot {
                scope,
                placements,
                slot,
            } => {
                let matches_self = *path == placements.owner_path(slot)
                    || placements.owner_name(slot).is_some_and(|name| {
                        matches!(path.steps(), [PanelStep::Named(requested)] if requested == name)
                    })
                    || (!scope.panel_prefix.is_root() && *path == scope.panel_path());
                Ok(if matches_self {
                    OwnerResolution::Resolved(&scope.address)
                } else {
                    OwnerResolution::Missing
                })
            }
            LegendOwnerScope::Facets { panels } => self.resolve_facet_owner(panels, path.steps()),
            LegendOwnerScope::CanvasShared {
                placements,
                slots,
                panels,
                prefix_path,
            } => self.resolve_canvas_shared_owner(placements, slots, panels, prefix_path, path),
        }
    }

    fn section_owners_for(&mut self, index: usize) -> Result<&SectionOwnerIndex<'a>> {
        if self.section_owners[index].is_none() {
            let section = &self
                .baseline
                .expect("resolved reference has a baseline")
                .sections[index];
            self.section_owners[index] = Some(build_section_owners(section)?);
        }
        Ok(self.section_owners[index]
            .as_ref()
            .expect("populated section owner index"))
    }

    fn describe_address(&mut self, address: &ComponentAddress) -> Result<String> {
        match self.owner_scope {
            LegendOwnerScope::Standalone { address: root } => Ok(if address == root {
                "root".into()
            } else {
                format!("{address:?}")
            }),
            LegendOwnerScope::CanvasPlot {
                scope,
                placements,
                slot,
            } => Ok(if address == &scope.address {
                placements.owner_label(slot)
            } else {
                format!("{address:?}")
            }),
            LegendOwnerScope::Facets { panels } => {
                if self.address_labels.is_none() {
                    let mut map = HashMap::new();
                    map.try_reserve(panels.len()).map_err(|error| {
                        Error::Render(format!("owner label index reservation: {error}").into())
                    })?;
                    for panel in panels {
                        crate::operation::check()?;
                        let label = panel
                            .scope
                            .numeric_owner
                            .original_facet
                            .as_ref()
                            .map_or_else(|| "root".into(), format_facet_cell);
                        map.insert(&panel.scope.address, label);
                    }
                    self.address_labels = Some(map);
                }
                Ok(self
                    .address_labels
                    .as_ref()
                    .and_then(|map| map.get(address))
                    .cloned()
                    .unwrap_or_else(|| format!("{address:?}")))
            }
            LegendOwnerScope::CanvasShared {
                placements,
                slots,
                panels,
                ..
            } => {
                if self.address_labels.is_none() {
                    let mut map = HashMap::new();
                    map.try_reserve(slots.len()).map_err(|error| {
                        Error::Render(format!("owner label index reservation: {error}").into())
                    })?;
                    for (index, slot) in slots.iter().enumerate() {
                        crate::operation::check()?;
                        if let Some(range) = slot
                            .as_ref()
                            .and_then(crate::orchestrator::root::CanvasAnchor::plot_slots)
                        {
                            map.try_reserve(range.len()).map_err(|error| {
                                Error::Render(
                                    format!("owner label index reservation: {error}").into(),
                                )
                            })?;
                            for panel in &panels[range] {
                                crate::operation::check()?;
                                let label = if panel.source.has_facets() {
                                    format!("{:?}", panel.scope.panel_path())
                                } else {
                                    placements.owner_label(index)
                                };
                                map.insert(&panel.scope.address, label);
                            }
                        }
                    }
                    self.address_labels = Some(map);
                }
                Ok(self
                    .address_labels
                    .as_ref()
                    .and_then(|map| map.get(address))
                    .cloned()
                    .unwrap_or_else(|| format!("{address:?}")))
            }
        }
    }

    fn compute_channel(&mut self, index: usize) -> Result<Option<ScaleChannel>> {
        crate::operation::check()?;
        let section = &self
            .baseline
            .expect("resolved reference has a baseline")
            .sections[index];
        let channel = match &section.body {
            GuideSectionBody::ContinuousColor(color) => color.channel,
            GuideSectionBody::Alpha(_) => match &section.identity {
                GuideSectionIdentity::Alpha(identity) => Some(alpha_channel(identity.target)),
                _ => None,
            },
            GuideSectionBody::Symbols(entries) => {
                let mut found = SourceChannel::None;
                for entry in entries.iter() {
                    crate::operation::check()?;
                    for source in entry.sources.iter() {
                        found = found.merge(guide_source_channel(source));
                        if found == SourceChannel::Mixed {
                            return Ok(None);
                        }
                    }
                }
                found.unique()
            }
            GuideSectionBody::AuthoredAlpha(_)
            | GuideSectionBody::Swatches(_)
            | GuideSectionBody::Symbol(_) => None,
        };
        Ok(channel)
    }

    fn channel_for_section(&mut self, index: usize) -> Result<Option<ScaleChannel>> {
        if let ChannelCache::Computed(cached) = self.channels[index] {
            return Ok(cached);
        }
        let computed = self.compute_channel(index)?;
        self.channels[index] = ChannelCache::Computed(computed);
        Ok(computed)
    }

    fn matching_sections(
        &mut self,
        reference: &LegendRef,
        resolved_owner: OwnerResolution<'a>,
    ) -> Result<Vec<usize>> {
        let mut matching = Vec::new();
        for (index, candidate) in self.candidates.iter().enumerate() {
            crate::operation::check()?;
            if candidate.kind != reference.kind() {
                continue;
            }
            if let Some(field) = reference.field_key() {
                let matches = candidate
                    .fields
                    .as_deref()
                    .is_some_and(|fields| fields.len() == 1 && fields[0].key() == field);
                if !matches {
                    continue;
                }
            }
            if let Some(fields) = reference.fields_keys() {
                let matches = candidate.fields.as_deref().is_some_and(|actual| {
                    actual.len() == fields.len()
                        && actual
                            .iter()
                            .zip(fields)
                            .all(|(actual, requested)| actual.key() == requested)
                });
                if !matches {
                    continue;
                }
            }
            if let Some(target) = reference.target_value() {
                if candidate.target != Some(target) {
                    continue;
                }
            }
            if let Some(unit) = reference.unit_value() {
                if candidate.unit != Some(unit) {
                    continue;
                }
            }
            if let Some(domain) = reference.domain_bits() {
                if candidate.domain != Some(domain) {
                    continue;
                }
            }
            reserve_growth(&mut matching, 1)?;
            matching.push(index);
        }
        match resolved_owner {
            OwnerResolution::Missing => Ok(Vec::new()),
            OwnerResolution::Resolved(address) => {
                let requested = reference.channel_value();
                let has_selector = reference.selector().is_some();
                let mut filtered = Vec::new();
                reserve_growth(&mut filtered, matching.len())?;
                for index in matching {
                    crate::operation::check()?;
                    let owners = self.section_owners_for(index)?;
                    let Some(&summary) = owners.by_address.get(address) else {
                        continue;
                    };
                    let channel_ok = match requested {
                        None => true,
                        Some(req) if has_selector => {
                            channel_mask_matches(req, summary.channels_mask)
                        }
                        Some(req) => summary.whole_channel.unique().is_some_and(|actual| {
                            crate::guides::reference::legend_channel_matches(req, actual)
                        }),
                    };
                    if channel_ok {
                        filtered.push(index);
                    }
                }
                Ok(filtered)
            }
            OwnerResolution::Unconstrained => {
                if let Some(requested) = reference.channel_value() {
                    let mut filtered = Vec::new();
                    reserve_growth(&mut filtered, matching.len())?;
                    for index in matching {
                        crate::operation::check()?;
                        if self.channel_for_section(index)?.is_some_and(|actual| {
                            crate::guides::reference::legend_channel_matches(requested, actual)
                        }) {
                            filtered.push(index);
                        }
                    }
                    Ok(filtered)
                } else {
                    Ok(matching)
                }
            }
        }
    }

    fn ensure_entry_index(&mut self) -> Result<()> {
        if self.entry_index.is_some() {
            return Ok(());
        }
        crate::operation::check()?;
        let baseline = self.baseline.expect("entry index belongs to a baseline");
        let total = baseline
            .sections
            .iter()
            .try_fold(0_usize, |total, section| {
                total
                    .checked_add(section.entries().len())
                    .ok_or_else(|| Error::Render("legend reference index count overflow".into()))
            })?;
        let mut index: HashMap<EntryIndexKey, Positions> = HashMap::new();
        index.try_reserve(total).map_err(|error| {
            Error::Render(format!("legend reference index reservation: {error}").into())
        })?;
        for (section_index, section) in baseline.sections.iter().enumerate() {
            crate::operation::check()?;
            for (entry_index, entry) in section.entries().iter().enumerate() {
                crate::operation::check()?;
                let Some(key) = entry_index_key(entry) else {
                    continue;
                };
                match index.entry(key) {
                    Entry::Vacant(slot) => {
                        slot.insert(Positions::One((section_index, entry_index)));
                    }
                    Entry::Occupied(mut slot) => {
                        let position = (section_index, entry_index);
                        match slot.get_mut() {
                            Positions::One(first) => {
                                let first = *first;
                                let mut many = Vec::new();
                                reserve_growth(&mut many, 2)?;
                                many.push(first);
                                many.push(position);
                                *slot.get_mut() = Positions::Many(many);
                            }
                            Positions::Many(many) => {
                                reserve_growth(many, 1)?;
                                many.push(position);
                            }
                        }
                    }
                }
            }
        }
        self.entry_index = Some(index);
        Ok(())
    }

    pub(super) fn resolve(&mut self, reference: &LegendRef) -> Result<ResolvedReference> {
        reference.validate()?;
        if self.baseline.is_none() {
            return Err(Error::Data(
                format!(
                    "cannot resolve native legend reference ({}) for owner {}: no automatic legend baseline is available; independent authored legends cannot resolve references",
                    Self::describe_reference(reference),
                    self.owner
                )
                .into(),
            ));
        }
        let resolved_owner = match reference.owner_path() {
            None => OwnerResolution::Unconstrained,
            Some(path) => self.resolve_owner(path)?,
        };
        if matches!(resolved_owner, OwnerResolution::Missing) {
            return Err(self.missing_group_error(reference)?);
        }
        let sections = self.matching_sections(reference, resolved_owner)?;
        if sections.is_empty() {
            return Err(self.missing_group_error(reference)?);
        }
        let Some(selector) = reference.selector() else {
            if sections.len() == 1 {
                return Ok(ResolvedReference::Section(sections[0]));
            }
            return Err(self.ambiguous_group_error(reference, &sections)?);
        };
        let Some(key) = selector_lookup_key(selector) else {
            return Err(self.missing_member_error(reference, &sections)?);
        };
        self.ensure_entry_index()?;
        // `ensure_entry_index` appends positions in ascending `(section, entry)`
        // order, so filtered matches stay non-decreasing by section ordinal and
        // adjacent deduplication collects unique conflicting sections in O(n).
        let mut first: Option<(usize, usize)> = None;
        let mut duplicate = false;
        let mut matched_sections: Vec<usize> = Vec::new();
        let baseline = self.baseline.expect("resolved reference has a baseline");
        let section_owners = &self.section_owners;
        let entry_index = self.entry_index.as_ref();
        let alpha_owners = &mut self.alpha_member_owners;
        let requested_channel = reference.channel_value();
        if let Some(index) = entry_index {
            if let Some(positions) = index.get(&key) {
                let mut visit = |position: (usize, usize)| -> Result<()> {
                    if sections.binary_search(&position.0).is_ok() {
                        if let OwnerResolution::Resolved(address) = resolved_owner {
                            let owners = section_owners[position.0].as_ref().ok_or_else(|| {
                                Error::Render(
                                    "legend owner index is missing for a matching section".into(),
                                )
                            })?;
                            if !member_matches_owner(
                                baseline,
                                owners,
                                alpha_owners,
                                position.0,
                                position.1,
                                address,
                                requested_channel,
                            )? {
                                return Ok(());
                            }
                        }
                        if let Some(previous) = first {
                            if !duplicate {
                                duplicate = true;
                                reserve_growth(&mut matched_sections, 1)?;
                                matched_sections.push(previous.0);
                            }
                            if matched_sections.last() != Some(&position.0) {
                                reserve_growth(&mut matched_sections, 1)?;
                                matched_sections.push(position.0);
                            }
                        } else {
                            first = Some(position);
                        }
                    }
                    Ok(())
                };
                match positions {
                    Positions::One(position) => visit(*position)?,
                    Positions::Many(positions) => {
                        for &position in positions {
                            crate::operation::check()?;
                            visit(position)?;
                        }
                    }
                }
            }
        }
        let Some((section, entry)) = first else {
            return Err(self.missing_member_error(reference, &sections)?);
        };
        if duplicate {
            return Err(self.ambiguous_member_error(reference, &matched_sections)?);
        }
        Ok(ResolvedReference::Member { section, entry })
    }

    fn materialize_section(&mut self, index: usize) -> Result<()> {
        if self.materialized[index].is_some() {
            return Ok(());
        }
        let baseline = self
            .baseline
            .expect("materialized section belongs to a baseline");
        let pending = match &baseline.sections[index].body {
            GuideSectionBody::Alpha(alpha) => alpha.pending_numeric(),
            GuideSectionBody::ContinuousColor(color) => color.pending.is_some(),
            _ => false,
        };
        if !pending {
            return Ok(());
        }
        crate::operation::check()?;
        let mut section = baseline.sections[index].clone();
        match (&section.identity, &mut section.body) {
            (GuideSectionIdentity::Alpha(identity), GuideSectionBody::Alpha(alpha)) => {
                Arc::make_mut(alpha).materialize_pending(self.operation, identity)?;
            }
            (_, GuideSectionBody::ContinuousColor(color)) => {
                Arc::make_mut(color).materialize_pending_ticks(self.operation)?;
            }
            _ => {}
        }
        self.materialized[index] = Some(Arc::new(section));
        Ok(())
    }

    pub(super) fn section(&mut self, index: usize) -> Result<PreparedGuideSection> {
        self.materialize_section(index)?;
        Ok(match &self.materialized[index] {
            Some(section) => (**section).clone(),
            None => self.baseline_section(index).clone(),
        })
    }

    pub(super) fn entry(
        &mut self,
        section_index: usize,
        entry_index: usize,
    ) -> Result<PreparedGuideEntry> {
        self.materialize_section(section_index)?;
        let section = match &self.materialized[section_index] {
            Some(section) => section.as_ref(),
            None => self.baseline_section(section_index),
        };
        section
            .entries()
            .get(entry_index)
            .cloned()
            .ok_or_else(|| Error::Render("legend reference member index is missing".into()))
    }

    pub(super) fn describe_reference(reference: &LegendRef) -> String {
        let mut description = format!("group kind {}", reference.kind().as_str());
        if let Some(field) = reference.field_key() {
            write!(description, ", field {field:?}").expect("string write");
        }
        if let Some(fields) = reference.fields_keys() {
            description.push_str(", fields [");
            for (index, field) in fields.iter().enumerate() {
                if index > 0 {
                    description.push_str(", ");
                }
                write!(description, "{field:?}").expect("string write");
            }
            description.push(']');
        }
        if let Some(channel) = reference.channel_value() {
            write!(description, ", channel {}", channel.as_str()).expect("string write");
        }
        if let Some(target) = reference.target_value() {
            write!(description, ", target {}", target.as_str()).expect("string write");
        }
        if let Some(unit) = reference.unit_value() {
            write!(description, ", unit {}", unit.as_str()).expect("string write");
        }
        if let Some((min, max)) = reference.domain_bounds() {
            write!(description, ", domain [{min}, {max}]").expect("string write");
        }
        if let Some(owner) = reference.owner_path() {
            write!(description, ", owner {}", format_panel_path(owner)).expect("string write");
        }
        if let Some(selector) = reference.selector() {
            match selector {
                LegendRefSelector::Entry(value) => {
                    write!(description, ", entry {value:?}").expect("string write");
                }
                LegendRefSelector::EntryPair(pairs) => {
                    write!(description, ", entry_pair {pairs:?}").expect("string write");
                }
                LegendRefSelector::AlphaSample(raw) => {
                    write!(description, ", alpha_sample {raw:?}").expect("string write");
                }
                LegendRefSelector::AlphaInterval { lower, upper } => {
                    let lower = lower.map(f64::from_bits);
                    let upper = upper.map(f64::from_bits);
                    write!(description, ", alpha_interval [{lower:?}, {upper:?})")
                        .expect("string write");
                }
            }
        }
        description
    }

    fn fields_summary(fields: Option<&[RawField]>) -> String {
        match fields {
            None => "fields none".into(),
            Some(fields) => {
                let mut summary = String::from("fields [");
                for (index, field) in fields.iter().enumerate() {
                    if index > 0 {
                        summary.push_str(", ");
                    }
                    write!(summary, "{:?} ({:?})", field.as_str(), field.key())
                        .expect("string write");
                }
                summary.push(']');
                summary
            }
        }
    }

    fn candidate_summary(&mut self, index: usize) -> Result<String> {
        let kind = self.candidates[index].kind;
        let fields = Self::fields_summary(self.candidates[index].fields.as_deref());
        let channel = self.channel_for_section(index)?;
        let target = self.candidates[index].target;
        let unit = self.candidates[index].unit;
        let domain = self.candidates[index].domain;
        let mut summary = format!(
            "{} {fields} channel {}",
            kind.as_str(),
            channel.map_or("none", ScaleChannel::as_str)
        );
        if let Some(target) = target {
            write!(summary, " target {}", target.as_str()).expect("string write");
        }
        if let Some(unit) = unit {
            write!(summary, " unit {}", unit.as_str()).expect("string write");
        }
        if let Some([min, max]) = domain {
            write!(
                summary,
                " domain [{}, {}]",
                f64::from_bits(min),
                f64::from_bits(max)
            )
            .expect("string write");
        } else if kind == LegendGroupKind::Alpha {
            summary.push_str(" domain none");
        }
        let owner_entries = {
            let owners = self.section_owners_for(index)?;
            let mut entries = Vec::new();
            reserve_growth(&mut entries, owners.order.len())?;
            for &address in &owners.order {
                let owner_channel = owners
                    .by_address
                    .get(address)
                    .and_then(|summary| summary.whole_channel.unique());
                entries.push((address, owner_channel));
            }
            entries
        };
        if !owner_entries.is_empty() {
            summary.push_str(" owners [");
            for (pos, (address, owner_channel)) in owner_entries.into_iter().enumerate() {
                crate::operation::check()?;
                if pos > 0 {
                    summary.push_str(", ");
                }
                let label = self.describe_address(address)?;
                summary.push_str(&label);
                if channel.is_none() {
                    if let Some(owner_ch) = owner_channel {
                        write!(summary, " ({})", owner_ch.as_str()).expect("string write");
                    }
                }
            }
            summary.push(']');
        }
        Ok(summary)
    }

    fn summarize(&mut self, sections: &[usize]) -> Result<String> {
        let mut summary = String::new();
        for (index, &section) in sections.iter().enumerate() {
            if index > 0 {
                summary.push_str("; ");
            }
            summary.push_str(&self.candidate_summary(section)?);
        }
        Ok(summary)
    }

    fn available_summary(&mut self) -> Result<String> {
        let mut summary = String::new();
        for index in 0..self.candidates.len() {
            if index > 0 {
                summary.push_str("; ");
            }
            summary.push_str(&self.candidate_summary(index)?);
        }
        Ok(summary)
    }

    fn missing_group_error(&mut self, reference: &LegendRef) -> Result<Error> {
        let description = Self::describe_reference(reference);
        let available = self.available_summary()?;
        Ok(Error::Data(
            format!(
                "legend reference ({description}) for owner {} matched no automatic baseline group; available groups: {available}",
                self.owner
            )
            .into(),
        ))
    }

    fn ambiguous_group_error(
        &mut self,
        reference: &LegendRef,
        sections: &[usize],
    ) -> Result<Error> {
        let description = Self::describe_reference(reference);
        let matches = self.summarize(sections)?;
        Ok(Error::Data(
            format!(
                "ambiguous legend reference ({description}) for owner {}: matches {matches}; disambiguate with field, ordered fields, channel, target, unit, domain or owner",
                self.owner
            )
            .into(),
        ))
    }

    fn missing_member_error(&mut self, reference: &LegendRef, sections: &[usize]) -> Result<Error> {
        let description = Self::describe_reference(reference);
        let matches = self.summarize(sections)?;
        Ok(Error::Data(
            format!(
                "legend reference ({description}) for owner {} matched no discrete member in {matches}; paired entries require entry_pair with ordered field/value pairs and alpha members require alpha_sample or alpha_interval",
                self.owner
            )
            .into(),
        ))
    }

    fn ambiguous_member_error(
        &mut self,
        reference: &LegendRef,
        sections: &[usize],
    ) -> Result<Error> {
        let description = Self::describe_reference(reference);
        let candidates = self.summarize(sections)?;
        Ok(Error::Data(
            format!(
                "ambiguous legend member reference ({description}) for owner {}: matching groups {candidates}; disambiguate with field, ordered fields, channel, target, unit, domain or owner",
                self.owner
            )
            .into(),
        ))
    }
}
