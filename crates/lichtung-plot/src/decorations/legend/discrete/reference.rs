//! Lazy semantic indexing and resolution of native legend references against
//! the already prepared automatic baseline. No index is built unless a plan
//! actually contains native references.

use std::collections::{hash_map::Entry, HashMap};
use std::fmt::Write as _;
use std::sync::Arc;

use super::super::identity::PrimaryTitleIdentity;
use super::super::source::RgbBinding;
use super::{
    reserve_growth, AuthoredGuideOwner, GuideEntryIdentity, GuideSectionBody, GuideSectionIdentity,
    PreparedGuide, PreparedGuideEntry, PreparedGuideSection,
};
use crate::alpha::{AlphaExampleKey, AlphaMapping, AlphaTarget, AlphaUnitKind};
use crate::data::category::RawField;
use crate::data::RawKey;
use crate::guides::reference::{canonical_domain_bits, LegendRefSelector};
use crate::guides::{LegendGroupKind, LegendRef};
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

pub(super) struct ReferenceResolver<'a> {
    baseline: Option<&'a PreparedGuide>,
    owner: String,
    operation: &'a crate::font::canonical::OperationContext,
    candidates: Vec<SectionCandidate>,
    channels: Vec<ChannelCache>,
    entry_index: Option<HashMap<EntryIndexKey, Positions>>,
    materialized: Vec<Option<Arc<PreparedGuideSection>>>,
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
        GuideSectionBody::Alpha(alpha) => match alpha.declaration.get_mapping() {
            AlphaMapping::Linear {
                domain: [min, max], ..
            }
            | AlphaMapping::Log10 {
                domain: [min, max], ..
            }
            | AlphaMapping::Continuous {
                domain: [min, max], ..
            } => Some((*min, *max)),
            AlphaMapping::Undeclared
            | AlphaMapping::Categorical(_)
            | AlphaMapping::Threshold { .. } => None,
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

impl<'a> ReferenceResolver<'a> {
    pub(super) fn new(
        baseline: Option<&'a PreparedGuide>,
        owner: AuthoredGuideOwner<'_>,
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
        let mut materialized = Vec::new();
        reserve_growth(&mut materialized, length)?;
        materialized.resize_with(length, || None);
        Ok(Self {
            baseline,
            owner,
            operation,
            candidates,
            channels,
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
                let mut found: Option<ScaleChannel> = None;
                for entry in entries.iter() {
                    crate::operation::check()?;
                    for source in entry.sources.iter() {
                        let paints = &source.mapping.paint_bindings;
                        for (binding, channel) in [
                            (&paints.point_fill, ScaleChannel::PointColor),
                            (&paints.point_outline, ScaleChannel::EdgeColor),
                            (&paints.line_stroke, ScaleChannel::LineColor),
                            (&paints.fill_paint, ScaleChannel::FillColor),
                            (&paints.fill_outline, ScaleChannel::EdgeColor),
                        ] {
                            if matches!(binding, Some(RgbBinding::Mapped { .. })) {
                                match found {
                                    None => found = Some(channel),
                                    Some(previous) if previous == channel => {}
                                    Some(_) => return Ok(None),
                                }
                            }
                        }
                    }
                }
                found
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

    fn matching_sections(&mut self, reference: &LegendRef) -> Result<Vec<usize>> {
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
        let sections = self.matching_sections(reference)?;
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
        if let Some(index) = &self.entry_index {
            if let Some(positions) = index.get(&key) {
                let mut visit = |position: (usize, usize)| -> Result<()> {
                    if sections.binary_search(&position.0).is_ok() {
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
                "ambiguous legend reference ({description}) for owner {}: matches {matches}; disambiguate with field, ordered fields, channel, target, unit or domain",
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
                "ambiguous legend member reference ({description}) for owner {}: matching groups {candidates}; disambiguate with field, ordered fields, channel, target, unit or domain",
                self.owner
            )
            .into(),
        ))
    }
}
