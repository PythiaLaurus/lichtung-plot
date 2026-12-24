//! Actual component membership and declared alpha-only symbol explanations.

use std::sync::Arc;

use crate::alpha::{
    marks::ObservationAlpha, AlphaEncoding, AlphaInputs, AlphaSemantics, AlphaTarget,
    AlphaUnitKind, AlphaValues, ResolvedAlpha,
};
use crate::builder::PlotDescription;
use crate::data::source::{
    collect_source, copy_source_string, reserve_source, reserve_source_string, source_arc,
};
use crate::layout::ComponentAddress;
use crate::render::backend::{FillStyle, LineStyle, PointStyle};
use crate::theme::{Color, OpaqueColor};
use crate::{plots::PlotKind, Error, Result};

use super::discrete::{
    shared_slice, GuideSectionBody, GuideSectionIdentity, PreparedGuideEntry, PreparedGuideSection,
};
use super::source::{
    AlphaExplanation, AlphaExplanationMask, GuideExplanation, GuideExplanationMask, RgbExplanation,
    StyleExplanation,
};
use super::{identity::AlphaGuideMember, GuideEntryIdentity, ResolvedGuideKey};
use crate::data::category::{shared_text, RawField};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlphaSectionIdentity {
    pub(crate) field: RawField,
    pub(crate) semantics: AlphaSemantics,
    pub(crate) target: AlphaTarget,
    pub(crate) unit: AlphaUnitKind,
}

/// Roles establish a producer's deterministic component order, independently of
/// row order, alpha magnitude or category labels. All active glyphs are retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum AlphaGlyphRole {
    Primary,
    Outlier,
    RawOverlay,
    MandatoryStrip,
    LeftEndpoint,
    RightEndpoint,
    Line,
    Summary,
    Median,
    Fill,
    Highlight,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AlphaUnit {
    Observation { slot: usize, source_row: usize },
    Keyed(Arc<[(String, String)]>),
    Bin([u64; 2]),
    Single,
}

impl AlphaUnit {
    pub(crate) const fn observation(alpha: ObservationAlpha) -> Self {
        Self::Observation {
            slot: alpha.slot,
            source_row: alpha.source_row,
        }
    }

    pub(crate) fn bin(bounds: (f64, f64)) -> Self {
        let key = |value: f64| if value == 0.0 { 0 } else { value.to_bits() };
        Self::Bin([key(bounds.0), key(bounds.1)])
    }

    pub(crate) fn keyed(keys: &[(&str, &str)]) -> Result<Self> {
        let mut keys =
            collect_source(keys.iter().map(|&(field, value)| {
                Ok((copy_source_string(field)?, copy_source_string(value)?))
            }))?;
        crate::data::source::sort_source_by(&mut keys, |left, right| left.0.cmp(&right.0))?;
        keys.dedup();
        Ok(Self::Keyed(shared_slice(keys)?))
    }

    pub(crate) fn series(
        plot: &PlotDescription,
        identity: Option<&crate::data::CollectivePair>,
    ) -> Result<Self> {
        let group = plot
            .group_name()
            .zip(identity.and_then(|pair| pair.group.as_deref()));
        let hue = plot
            .hue_name()
            .zip(identity.and_then(|pair| pair.hue.as_deref()));
        match (group, hue) {
            (Some(group), Some(hue)) => Self::keyed(&[group, hue]),
            (Some(group), None) => Self::keyed(&[group]),
            (None, Some(hue)) => Self::keyed(&[hue]),
            (None, None) => Self::keyed(&[]),
        }
    }

    pub(crate) fn aggregate(
        plot: &PlotDescription,
        category: &str,
        series: Option<&str>,
    ) -> Result<Self> {
        let field = plot
            .x_col()
            .and_then(|key| plot.data_column(key))
            .ok_or_else(|| Error::Render("alpha aggregate guide has no category field".into()))?;
        let category = (field.name(), category);
        if let Some(series) = plot.group_name().zip(series) {
            Self::keyed(&[category, series])
        } else {
            Self::keyed(&[category])
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlphaActualMember {
    pub(crate) unit: AlphaUnit,
    pub(crate) value: ResolvedAlpha,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlphaGlyphSource {
    role: AlphaGlyphRole,
    pub(crate) key: ResolvedGuideKey,
    pub(crate) members: Arc<[AlphaActualMember]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlphaGuideSource {
    pub(crate) target: AlphaTarget,
    pub(crate) unit: AlphaUnitKind,
    pub(crate) producer: PlotKind,
    pub(crate) owner: ComponentAddress,
    pub(crate) scope: Option<Arc<str>>,
    pub(crate) input: AlphaEncoding,
    pub(crate) neutral: OpaqueColor,
    pub(crate) glyphs: Arc<[AlphaGlyphSource]>,
}

/// Complete scientific alpha identity survives Hidden and Undeclared policies.
/// Explanatory sections borrow these same sources; they are not another census.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedAlphaInputs {
    pub(crate) inputs: AlphaInputs,
    pub(crate) sources: Arc<[AlphaGuideSource]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlphaMaterialization {
    Immediate,
    DeferredLocal,
    Shared,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingAlphaOwner {
    owner: crate::numeric::context::OwnerInfo,
    plot_id: Option<crate::orchestrator::registration::PlotOccurrenceId>,
}

impl PreparedAlphaInputs {
    pub(crate) fn sections(
        &self,
        labels: &crate::formatting::Labels,
        plot: &PlotDescription,
        binding: crate::numeric::source::NumericBinding<'_>,
        mode: AlphaMaterialization,
    ) -> Result<Vec<PreparedGuideSection>> {
        let mut sections = Vec::new();
        reserve_source(&mut sections, self.sources.len())?;
        for source in self.sources.iter() {
            let values = source.input.values().expect("actual source retains values");
            if values.semantics() == AlphaSemantics::Undeclared {
                continue;
            }
            sections.push(alpha_section(
                labels,
                source,
                values,
                plot.alpha_label_formats()[source.target.index()].as_ref(),
                binding,
                mode,
            )?);
        }
        Ok(sections)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedAlphaSource {
    declaration: AlphaValues,
    sources: Arc<[AlphaGuideSource]>,
    format: Option<Arc<crate::NumericFormat>>,
    pending_owner: Option<Arc<PendingAlphaOwner>>,
    shared_occurrence: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedAlphaSection {
    pub(crate) entries: Arc<[PreparedGuideEntry]>,
    pub(crate) numeric: Option<Arc<crate::numeric::set::FormattedSet>>,
    source: Option<PreparedAlphaSource>,
}

/// Complete prepared state of an independent authored [`LegendGroup::alpha`](crate::guides::LegendGroup::alpha)
/// section, retaining the full original mapping without fabricating scientific sources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedAuthoredAlphaSection {
    declaration: Option<Arc<crate::guides::AuthoredAlpha>>,
    pub(crate) entries: Arc<[PreparedGuideEntry]>,
    format: Option<Arc<crate::NumericFormat>>,
    pub(crate) numeric: Option<Arc<crate::numeric::set::FormattedSet>>,
}

#[derive(Clone, Copy)]
pub(super) struct AuthoredAlphaContext<'a> {
    pub(super) owner: super::discrete::AuthoredGuideOwner<'a>,
    pub(super) section: usize,
    pub(super) format: Option<&'a Arc<crate::NumericFormat>>,
    pub(super) theme: &'a crate::theme::ResolvedTheme,
    pub(super) labels: Option<&'a crate::formatting::Labels>,
    pub(super) operation: &'a crate::font::canonical::OperationContext,
}

fn reserve_authored_counts(
    declaration: &crate::guides::AuthoredAlpha,
    counts: &mut super::discrete::GuideCounts,
) -> Result<(usize, Option<Vec<f64>>)> {
    use super::discrete::{add, count};
    use crate::alpha::AlphaMapping;
    use crate::guides::symbol::SymbolPart;

    let component = declaration.component.ok_or_else(|| {
        Error::Data("multi-part alpha legend symbol requires explicit component".into())
    })?;
    if component >= declaration.symbol.0.len() {
        return Err(Error::Data(
            "alpha legend component is out of range for symbol".into(),
        ));
    }
    if matches!(
        declaration.symbol.0.get(component),
        Some(SymbolPart::Image(_) | SymbolPart::Build(_))
    ) {
        return Err(Error::Data(
            "alpha legend cannot target an image or callback symbol part".into(),
        ));
    }
    let (entry_count, default_samples) = match declaration.mapping.as_ref() {
        AlphaMapping::Linear { .. }
        | AlphaMapping::Log10 { .. }
        | AlphaMapping::Continuous { .. } => match &declaration.examples {
            Some(explicit) if !explicit.as_slice().is_empty() => (explicit.as_slice().len(), None),
            Some(_) => {
                return Err(Error::Data(
                    "alpha legend examples require at least one sample".into(),
                ));
            }
            None => {
                let defaults = declaration.mapping.default_continuous_examples()?;
                (defaults.len(), Some(defaults))
            }
        },
        AlphaMapping::Threshold { boundaries, alphas } => {
            if boundaries.len().checked_add(1) != Some(alphas.len()) {
                return Err(Error::Data(
                    "alpha thresholds require one more coefficient than boundaries".into(),
                ));
            }
            (alphas.len(), None)
        }
        AlphaMapping::Categorical(table) => {
            if table.is_empty() {
                return Err(Error::Data(
                    "categorical alpha mapping requires at least one entry".into(),
                ));
            }
            (table.len(), None)
        }
        AlphaMapping::Undeclared => {
            return Err(Error::Data(
                "alpha legend group requires a declared alpha mapping".into(),
            ));
        }
    };

    let (mut points, mut lines, mut fills, mut images, mut builds) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for part in &declaration.symbol.0 {
        crate::operation::check()?;
        match part {
            SymbolPart::Point { .. } => points += 1,
            SymbolPart::Line { .. } => lines += 1,
            SymbolPart::Fill { .. } => fills += 1,
            SymbolPart::Image(_) => images += 1,
            SymbolPart::Build(_) => builds += 1,
        }
    }
    let add_product = |target: &mut u32, parts: usize| -> Result<()> {
        let total = entry_count
            .checked_mul(parts)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| Error::Render("discrete guide count overflow".into()))?;
        add(target, total)
    };
    let mut next = *counts;
    let (mut next_sections, mut next_entries) = (next.sections, next.entries);
    add(&mut next_sections, 1)?;
    add(&mut next_entries, count(entry_count)?)?;
    add_product(&mut next.points, points)?;
    add_product(&mut next.lines, lines)?;
    add_product(&mut next.fills, fills)?;
    add_product(&mut next.images, images)?;
    add_product(&mut next.builds, builds)?;
    *counts = next;
    Ok((component, default_samples))
}

fn format_authored_numeric(
    values: &[f64],
    domain: Option<(f64, f64)>,
    target: &super::Glyph,
    context: AuthoredAlphaContext<'_>,
) -> Result<crate::numeric::set::FormattedSet> {
    let Some(format) = context.format else {
        return crate::numeric::set::guide_presentation(values, None);
    };
    let role = match target {
        super::Glyph::Point(_) => crate::formatting::NumericRole::PointAlphaLabels,
        super::Glyph::Line(_) => crate::formatting::NumericRole::LineAlphaLabels,
        super::Glyph::Fill(_) => crate::formatting::NumericRole::FillAlphaLabels,
        super::Glyph::Image(_) | super::Glyph::Build(_) => {
            return Err(Error::Data(
                "alpha legend cannot target an image or callback symbol part".into(),
            ))
        }
    };
    let owner = context.owner.numeric_owner("alpha", context.section)?;
    let binding = context.owner.numeric_binding(context.operation, &owner);
    crate::numeric::set::guide_presentation_with_domain(
        values,
        Some((
            format,
            binding,
            crate::formatting::NumericRangeOrigin::Explicit,
            role,
        )),
        domain,
    )
}

fn build_authored_entry(
    ordinal: usize,
    key: crate::alpha::AlphaExampleKey,
    label: String,
    alpha: f64,
    base_parts: &[super::Glyph],
    component: usize,
) -> Result<PreparedGuideEntry> {
    use super::Glyph;

    let alpha = crate::alpha::validated_alpha(alpha)?;
    let mut parts = collect_source(base_parts.iter().cloned().map(Ok))?;
    match &mut parts[component] {
        Glyph::Point(style) => style.color = style.color.with_alpha(alpha),
        Glyph::Line(style) => style.color = style.color.with_alpha(alpha),
        Glyph::Fill(style) => style.color = style.color.with_alpha(alpha),
        Glyph::Image(_) | Glyph::Build(_) => {
            return Err(Error::Data(
                "alpha legend cannot target an image or callback symbol part".into(),
            ))
        }
    }
    Ok(PreparedGuideEntry {
        identity: GuideEntryIdentity::AlphaMember(AlphaGuideMember {
            key,
            ordinal: super::discrete::count(ordinal)?,
        }),
        display_label: source_arc(crate::Text::from(label))?,
        key: ResolvedGuideKey {
            ordered: shared_slice(parts)?,
            ..ResolvedGuideKey::default()
        },
        sources: Arc::default(),
    })
}

fn prepare_authored_threshold(
    boundaries: &[f64],
    alphas: &[f64],
    base_parts: &[super::Glyph],
    component: usize,
    context: AuthoredAlphaContext<'_>,
) -> Result<(
    Vec<PreparedGuideEntry>,
    Option<Arc<crate::numeric::set::FormattedSet>>,
)> {
    use crate::alpha::AlphaExampleKey;
    use crate::data::RawKey;

    if boundaries.is_empty() {
        let entry = build_authored_entry(
            0,
            AlphaExampleKey::Interval {
                lower: None,
                upper: None,
            },
            copy_source_string("all values")?,
            alphas[0],
            base_parts,
            component,
        )?;
        return Ok((collect_source(std::iter::once(Ok(entry)))?, None));
    }
    let formatted = if context.format.is_some() {
        format_authored_numeric(boundaries, None, &base_parts[component], context)?
    } else {
        let display_boundaries = collect_source(
            boundaries
                .iter()
                .map(|&value| Ok(if value == 0.0 { 0.0 } else { value })),
        )?;
        crate::numeric::set::guide_presentation(&display_boundaries, None)?
    };
    let interval_labels = crate::alpha::threshold_labels(&formatted.labels)?;
    let entries = collect_source(interval_labels.into_iter().zip(alphas).enumerate().map(
        |(ordinal, (label, &alpha))| {
            let key = AlphaExampleKey::Interval {
                lower: ordinal
                    .checked_sub(1)
                    .and_then(|index| boundaries.get(index))
                    .copied()
                    .map(RawKey::Float),
                upper: boundaries.get(ordinal).copied().map(RawKey::Float),
            };
            build_authored_entry(ordinal, key, label, alpha, base_parts, component)
        },
    ))?;
    Ok((entries, Some(source_arc(formatted)?)))
}

impl PreparedAuthoredAlphaSection {
    pub(crate) fn detached(&self) -> Result<Arc<Self>> {
        crate::operation::checkpoint()?;
        let entries = crate::data::source::collect_source(
            self.entries.iter().map(PreparedGuideEntry::detached),
        )?;
        let numeric = self
            .numeric
            .as_ref()
            .map(|numeric| crate::data::source::source_arc(numeric.try_copy_detached()?))
            .transpose()?;
        crate::data::source::source_arc(Self {
            declaration: None,
            entries: shared_slice(entries)?,
            format: None,
            numeric,
        })
    }

    pub(super) fn prepare(
        declaration: &Arc<crate::guides::AuthoredAlpha>,
        context: AuthoredAlphaContext<'_>,
        counts: &mut super::discrete::GuideCounts,
    ) -> Result<Arc<Self>> {
        use super::Glyph;
        use crate::alpha::{AlphaExampleKey, AlphaMapping};

        crate::operation::check()?;
        let (component, default_samples) = reserve_authored_counts(declaration, counts)?;
        let base_parts = collect_source(
            declaration
                .symbol
                .0
                .iter()
                .map(|part| Glyph::resolve(part, context.theme, Some(context.operation))),
        )?;
        let (entries, numeric) = match declaration.mapping.as_ref() {
            AlphaMapping::Linear { .. }
            | AlphaMapping::Log10 { .. }
            | AlphaMapping::Continuous { .. } => {
                let domain = declaration.mapping.continuous_domain()?;
                let samples = declaration.examples.as_ref().map_or_else(
                    || default_samples.as_deref().unwrap_or(&[]),
                    |s| s.as_slice(),
                );
                let alphas = declaration.mapping.evaluate_continuous_samples(samples)?;
                let formatted = format_authored_numeric(
                    samples,
                    Some(domain),
                    &base_parts[component],
                    context,
                )?;
                let entries = collect_source(
                    samples
                        .iter()
                        .zip(&alphas)
                        .zip(&formatted.labels)
                        .enumerate()
                        .map(|(ordinal, ((&raw, &alpha), label))| {
                            build_authored_entry(
                                ordinal,
                                AlphaExampleKey::Sample(crate::data::RawKey::Float(raw)),
                                copy_source_string(label)?,
                                alpha,
                                &base_parts,
                                component,
                            )
                        }),
                )?;
                (entries, Some(source_arc(formatted)?))
            }
            AlphaMapping::Threshold { boundaries, alphas } => {
                prepare_authored_threshold(boundaries, alphas, &base_parts, component, context)?
            }
            AlphaMapping::Categorical(table) => {
                let default_labels = crate::formatting::Labels::default();
                let resolved = context
                    .labels
                    .unwrap_or(&default_labels)
                    .resolve_alpha_categories(table)?;
                let entries = collect_source(table.iter().zip(resolved).enumerate().map(
                    |(ordinal, ((key, alpha), label))| {
                        build_authored_entry(
                            ordinal,
                            AlphaExampleKey::Category(key.clone()),
                            label,
                            *alpha,
                            &base_parts,
                            component,
                        )
                    },
                ))?;
                (entries, None)
            }
            AlphaMapping::Undeclared => unreachable!("undeclared mapping rejected before prepare"),
        };

        source_arc(Self {
            declaration: Some(Arc::clone(declaration)),
            entries: shared_slice(entries)?,
            format: context.format.cloned(),
            numeric,
        })
    }
}

impl PreparedAlphaSection {
    pub(crate) fn detached(&self) -> Result<Arc<Self>> {
        crate::operation::checkpoint()?;
        if self.pending_numeric() {
            return Err(Error::Render(
                "cannot copy an alpha legend before its numeric presentation is materialized"
                    .into(),
            ));
        }
        let entries = crate::data::source::collect_source(
            self.entries.iter().map(PreparedGuideEntry::detached),
        )?;
        let numeric = self
            .numeric
            .as_ref()
            .map(|numeric| crate::data::source::source_arc(numeric.try_copy_detached()?))
            .transpose()?;
        crate::data::source::source_arc(Self {
            entries: shared_slice(entries)?,
            numeric,
            source: None,
        })
    }

    pub(crate) fn declaration(&self) -> Option<&AlphaValues> {
        self.source.as_ref().map(|source| &source.declaration)
    }

    pub(crate) fn mapping(&self) -> Option<&crate::alpha::AlphaMapping> {
        self.declaration().map(AlphaValues::get_mapping)
    }

    pub(crate) fn sources(&self) -> &[AlphaGuideSource] {
        self.source
            .as_ref()
            .map_or(&[], |source| source.sources.as_ref())
    }

    pub(super) fn pending_numeric(&self) -> bool {
        self.source
            .as_ref()
            .is_some_and(|source| source.format.is_some() && self.numeric.is_none())
    }

    fn materialize_numeric(
        &mut self,
        binding: crate::numeric::source::NumericBinding<'_>,
        identity: &AlphaSectionIdentity,
    ) -> Result<()> {
        if !self.pending_numeric() {
            return Ok(());
        }
        let role = match identity.target {
            AlphaTarget::Point => crate::formatting::NumericRole::PointAlphaLabels,
            AlphaTarget::Line => crate::formatting::NumericRole::LineAlphaLabels,
            AlphaTarget::Fill => crate::formatting::NumericRole::FillAlphaLabels,
        };
        let mut owner = binding.owner.try_copy()?;
        owner.alpha_guide = Some(identity.clone());
        let numeric = {
            let Some(source) = self.source.as_ref() else {
                return Err(Error::Render(
                    "cannot materialize a terminal frozen alpha legend".into(),
                ));
            };
            let numeric = source.declaration.numeric_guide(
                source.format.as_deref().expect("pending numeric format"),
                crate::numeric::source::NumericBinding {
                    owner: &owner,
                    ..binding
                },
                role,
            )?;
            let thresholds = if source.declaration.semantics() == AlphaSemantics::Threshold {
                Some(crate::alpha::threshold_labels(&numeric.labels)?)
            } else {
                None
            };
            (numeric, thresholds)
        };
        let (numeric, thresholds) = numeric;
        let labels = thresholds.as_deref().unwrap_or(&numeric.labels);
        let entries = collect_source(self.entries.iter().map(|entry| {
            let mut entry = entry.clone();
            let label = labels
                .get(ordinal(&entry) as usize)
                .ok_or_else(|| Error::Render("alpha numeric guide ordinal is absent".into()))?;
            entry.display_label = source_arc(crate::Text::from(copy_source_string(label)?))?;
            Ok(entry)
        }))?;
        self.entries = shared_slice(entries)?;
        self.numeric = Some(source_arc(numeric)?);
        Ok(())
    }

    pub(crate) fn materialize_pending(
        &mut self,
        operation: &crate::font::canonical::OperationContext,
        identity: &AlphaSectionIdentity,
    ) -> Result<()> {
        if !self.pending_numeric() {
            return Ok(());
        }
        let Some(source) = self.source.as_ref() else {
            return Err(Error::Render(
                "cannot materialize a terminal frozen alpha legend".into(),
            ));
        };
        let pending = source.pending_owner.clone();
        let occurrence = source.shared_occurrence;
        if let Some(pending) = pending {
            let binding = crate::numeric::source::NumericBinding {
                operation,
                owner: &pending.owner,
                plot_id: pending.plot_id.as_ref(),
            };
            self.materialize_numeric(binding, identity)
        } else {
            self.materialize_shared(operation, identity, occurrence)
        }
    }

    pub(super) fn materialize_shared(
        &mut self,
        operation: &crate::font::canonical::OperationContext,
        identity: &AlphaSectionIdentity,
        canvas_occurrence: Option<usize>,
    ) -> Result<()> {
        if !self.pending_numeric() {
            return Ok(());
        }
        let Some(source) = self.source.as_mut() else {
            return Err(Error::Render(
                "cannot materialize a terminal frozen alpha legend".into(),
            ));
        };
        source.shared_occurrence = canvas_occurrence;
        let kind = source.sources.first().expect("alpha guide source").producer;
        let owner = crate::numeric::context::OwnerInfo {
            kind: source
                .sources
                .iter()
                .all(|source| source.producer == kind)
                .then_some(kind),
            layer_slot: crate::elements::LayerSlot::Primary,
            canvas: None,
            free_panel: None,
            facet: None,
            original_facet: None,
            shared: true,
            canvas_occurrence,
            component_rail: None,
            plot_occurrence: None,
            scope: None,
            alpha_guide: None,
            matrix_variable: None,
        };
        self.materialize_numeric(
            crate::numeric::source::NumericBinding::shared(
                &operation.root_identity(),
                operation,
                &owner,
            )?,
            identity,
        )
    }

    pub(crate) fn source_occurrences(&self) -> Result<usize> {
        let Some(source) = self.source.as_ref() else {
            return Ok(0);
        };
        source
            .sources
            .iter()
            .flat_map(|source| source.glyphs.iter())
            .try_fold(0_usize, |count, glyph| {
                count
                    .checked_add(glyph.members.len())
                    .ok_or_else(|| Error::Render("alpha guide membership count overflow".into()))
            })
    }

    pub(super) fn merge(&self, other: &Self, context: &str) -> Result<Arc<Self>> {
        let (Some(left_source), Some(right_source)) = (self.source.as_ref(), other.source.as_ref())
        else {
            return Err(Error::Render(
                format!("{context} cannot merge a terminal frozen alpha legend").into(),
            ));
        };
        if !left_source
            .declaration
            .same_declaration(&right_source.declaration)
            || !compatible_glyphs(left_source, right_source)
            || !compatible_numeric(self, other)
        {
            return Err(Error::Render(format!("{context} requires compatible semantic titles, labels, and styles: alpha declarations, numeric policies, and complete projected glyphs must match").into()));
        }
        let mut entries = collect_source(self.entries.iter().cloned().map(Ok))?;
        for entry in other.entries.iter() {
            if let Some(existing) = entries
                .iter()
                .find(|existing| existing.identity == entry.identity)
            {
                if existing.display_label != entry.display_label || existing.key != entry.key {
                    return Err(Error::Render(format!("{context} requires compatible semantic titles, labels, and styles: alpha member labels and glyphs must match").into()));
                }
            } else {
                reserve_source(&mut entries, 1)?;
                entries.push(entry.clone());
            }
        }
        crate::data::source::sort_source_by(&mut entries, |left, right| {
            ordinal(left).cmp(&ordinal(right))
        })?;
        let mut sources = collect_source(left_source.sources.iter().cloned().map(Ok))?;
        reserve_source(&mut sources, right_source.sources.len())?;
        sources.extend_from_slice(&right_source.sources);
        let pending_owner = if left_source.pending_owner == right_source.pending_owner {
            left_source.pending_owner.clone()
        } else {
            None
        };
        let shared_occurrence = if left_source.shared_occurrence == right_source.shared_occurrence {
            left_source.shared_occurrence
        } else {
            None
        };
        source_arc(Self {
            entries: shared_slice(entries)?,
            numeric: self.numeric.clone(),
            source: Some(PreparedAlphaSource {
                declaration: left_source.declaration.clone(),
                sources: shared_slice(sources)?,
                format: left_source.format.clone(),
                pending_owner,
                shared_occurrence,
            }),
        })
    }
}

fn compatible_numeric(left: &PreparedAlphaSection, right: &PreparedAlphaSection) -> bool {
    if left.source.as_ref().map(|source| &source.format)
        != right.source.as_ref().map(|source| &source.format)
    {
        return false;
    }
    match (&left.numeric, &right.numeric) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            left.members == right.members
                && left.labels == right.labels
                && left.precision == right.precision
                && left.scales == right.scales
                && left.unit == right.unit
                && left.explanation == right.explanation
        }
        _ => false,
    }
}

fn ordinal(entry: &PreparedGuideEntry) -> u32 {
    let GuideEntryIdentity::AlphaMember(member) = &entry.identity else {
        unreachable!("alpha section retains alpha entry identities")
    };
    member.ordinal
}

fn compatible_glyphs(left: &PreparedAlphaSource, right: &PreparedAlphaSource) -> bool {
    fn glyphs(source: &PreparedAlphaSource) -> Option<&[AlphaGlyphSource]> {
        source.sources.first().map(|source| source.glyphs.as_ref())
    }
    let (Some(left), Some(right)) = (glyphs(left), glyphs(right)) else {
        return false;
    };
    left.iter()
        .all(|glyph| right.iter().any(|other| other.key == glyph.key))
        && right
            .iter()
            .all(|glyph| left.iter().any(|other| other.key == glyph.key))
}

struct PendingGlyph {
    role: AlphaGlyphRole,
    key: ResolvedGuideKey,
    members: Vec<AlphaActualMember>,
}

struct PendingTarget {
    unit: AlphaUnitKind,
    glyphs: Vec<PendingGlyph>,
}

pub(crate) struct AlphaGuideBuilder<'a> {
    plot: &'a PlotDescription,
    scope: Option<&'a str>,
    owner: &'a ComponentAddress,
    neutral: OpaqueColor,
    targets: [Option<PendingTarget>; 3],
}

impl<'a> AlphaGuideBuilder<'a> {
    pub(crate) fn new(
        plot: &'a PlotDescription,
        scope: Option<&'a str>,
        theme: &crate::theme::ResolvedTheme,
        owner: &'a ComponentAddress,
    ) -> Self {
        let paint = theme.typography.guides.legend_label.get_color();
        Self {
            plot,
            scope,
            owner,
            neutral: OpaqueColor::rgb(paint.red(), paint.green(), paint.blue()),
            targets: [None, None, None],
        }
    }

    pub(crate) fn enabled(&self, target: AlphaTarget) -> bool {
        self.plot.alpha_inputs().get(target).values().is_some()
    }

    pub(crate) fn any_enabled(&self) -> bool {
        [AlphaTarget::Point, AlphaTarget::Line, AlphaTarget::Fill]
            .into_iter()
            .any(|target| self.enabled(target))
    }

    pub(crate) fn point(
        &mut self,
        role: AlphaGlyphRole,
        alpha: ObservationAlpha,
        mut style: PointStyle,
        mapped_shape: bool,
    ) -> Result<()> {
        if !self.enabled(AlphaTarget::Point) {
            return Ok(());
        }
        style.color = Color::from(self.neutral);
        if mapped_shape {
            style.shape = crate::style::PointShape::Circle;
        }
        let key = ResolvedGuideKey {
            explanation: GuideExplanation::Projected(GuideExplanationMask {
                alpha: AlphaExplanationMask {
                    point_fill: Some(AlphaExplanation::Explained),
                    point_outline: style.outline.as_ref().map(|_| AlphaExplanation::Constant),
                    ..AlphaExplanationMask::default()
                },
                point_fill: Some(RgbExplanation::NeutralizedColor),
                point_outline: style.outline.as_ref().map(|_| RgbExplanation::Constant),
                point_shape: Some(if mapped_shape {
                    StyleExplanation::NeutralizedGroup
                } else {
                    StyleExplanation::Constant
                }),
                line_stroke: None,
                fill_paint: None,
                fill_outline: None,
                line_pattern: None,
                area_hatch: None,
            }),
            point: Some(style),
            ..ResolvedGuideKey::default()
        };
        self.push(
            AlphaTarget::Point,
            AlphaUnitKind::Observation,
            role,
            AlphaUnit::Observation {
                slot: alpha.slot,
                source_row: alpha.source_row,
            },
            alpha.value,
            key,
        )
    }

    pub(crate) fn line(
        &mut self,
        role: AlphaGlyphRole,
        unit: AlphaUnitKind,
        identity: AlphaUnit,
        alpha: Option<ResolvedAlpha>,
        style: LineStyle,
        mapped_pattern: bool,
    ) -> Result<()> {
        self.line_for_target(
            AlphaTarget::Line,
            role,
            unit,
            identity,
            alpha,
            style,
            mapped_pattern,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors AlphaGuideBuilder::line with an explicit owning alpha target"
    )]
    pub(crate) fn line_for_target(
        &mut self,
        target: AlphaTarget,
        role: AlphaGlyphRole,
        unit: AlphaUnitKind,
        identity: AlphaUnit,
        alpha: Option<ResolvedAlpha>,
        mut style: LineStyle,
        mapped_pattern: bool,
    ) -> Result<()> {
        if !self.enabled(target) {
            return Ok(());
        }
        style.color = Color::from(self.neutral);
        if mapped_pattern {
            style.pattern = crate::style::LinePattern::Solid;
        }
        let key = ResolvedGuideKey {
            explanation: GuideExplanation::Projected(GuideExplanationMask {
                alpha: AlphaExplanationMask {
                    line_stroke: Some(AlphaExplanation::Explained),
                    ..AlphaExplanationMask::default()
                },
                line_stroke: Some(RgbExplanation::NeutralizedColor),
                line_pattern: Some(if mapped_pattern {
                    StyleExplanation::NeutralizedGroup
                } else {
                    StyleExplanation::Constant
                }),
                point_fill: None,
                point_outline: None,
                fill_paint: None,
                fill_outline: None,
                point_shape: None,
                area_hatch: None,
            }),
            line: Some(style),
            ..ResolvedGuideKey::default()
        };
        self.push(target, unit, role, identity, alpha, key)
    }

    pub(crate) fn fill(
        &mut self,
        role: AlphaGlyphRole,
        unit: AlphaUnitKind,
        identity: AlphaUnit,
        alpha: Option<ResolvedAlpha>,
        mut style: FillStyle,
        mapped_outline: bool,
    ) -> Result<()> {
        if !self.enabled(AlphaTarget::Fill) {
            return Ok(());
        }
        style.color = Color::from(self.neutral);
        style.hatch = None;
        if mapped_outline {
            style.stroke = Color::from(self.neutral).with_alpha(style.stroke.get_alpha());
        }
        let outline = style.stroke_width > 0.0;
        let key = ResolvedGuideKey {
            explanation: GuideExplanation::Projected(GuideExplanationMask {
                alpha: AlphaExplanationMask {
                    fill_paint: Some(AlphaExplanation::Explained),
                    fill_outline: outline.then_some(AlphaExplanation::Constant),
                    ..AlphaExplanationMask::default()
                },
                fill_paint: Some(RgbExplanation::NeutralizedColor),
                fill_outline: outline.then_some(if mapped_outline {
                    RgbExplanation::NeutralizedColor
                } else {
                    RgbExplanation::Constant
                }),
                point_fill: None,
                point_outline: None,
                line_stroke: None,
                point_shape: None,
                line_pattern: None,
                area_hatch: Some(StyleExplanation::Constant),
            }),
            fill: Some(style),
            ..ResolvedGuideKey::default()
        };
        self.push(AlphaTarget::Fill, unit, role, identity, alpha, key)
    }

    fn push(
        &mut self,
        target: AlphaTarget,
        unit: AlphaUnitKind,
        role: AlphaGlyphRole,
        identity: AlphaUnit,
        alpha: Option<ResolvedAlpha>,
        key: ResolvedGuideKey,
    ) -> Result<()> {
        let value = alpha.ok_or_else(|| {
            Error::Render("actual alpha guide component has no retained member".into())
        })?;
        let pending = self.targets[target.index()].get_or_insert_with(|| PendingTarget {
            unit,
            glyphs: Vec::new(),
        });
        if pending.unit != unit {
            return Err(Error::Render(
                "one alpha target has conflicting scientific units".into(),
            ));
        }
        let index = if let Some(index) = pending
            .glyphs
            .iter()
            .position(|glyph| glyph.role == role && glyph.key == key)
        {
            index
        } else {
            reserve_source(&mut pending.glyphs, 1)?;
            pending.glyphs.push(PendingGlyph {
                role,
                key,
                members: Vec::new(),
            });
            pending.glyphs.len() - 1
        };
        let members = &mut pending.glyphs[index].members;
        if members.len() == members.capacity() {
            let additional = members.capacity().max(1);
            reserve_source(members, additional)?;
        }
        members.push(AlphaActualMember {
            unit: identity,
            value,
        });
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<Arc<PreparedAlphaInputs>> {
        let mut sources = Vec::new();
        reserve_source(&mut sources, self.targets.iter().flatten().count())?;
        for (target, pending) in [AlphaTarget::Point, AlphaTarget::Line, AlphaTarget::Fill]
            .into_iter()
            .zip(self.targets)
        {
            let Some(mut pending) = pending else { continue };
            // Preserve first actual component order between distinct keys of
            // one role; an unstable sort could change the selected geometry.
            for index in 1..pending.glyphs.len() {
                let mut current = index;
                while current > 0 && pending.glyphs[current - 1].role > pending.glyphs[current].role
                {
                    pending.glyphs.swap(current - 1, current);
                    current -= 1;
                }
            }
            let input = self.plot.alpha_inputs().get(target);
            let glyphs = collect_source(pending.glyphs.into_iter().map(|glyph| {
                Ok(AlphaGlyphSource {
                    role: glyph.role,
                    key: glyph.key,
                    members: shared_slice(glyph.members)?,
                })
            }))?;
            sources.push(AlphaGuideSource {
                target,
                unit: pending.unit,
                producer: self.plot.kind(),
                owner: self.owner.clone(),
                scope: self.scope.map(shared_text).transpose()?,
                input: input.clone(),
                neutral: self.neutral,
                glyphs: shared_slice(glyphs)?,
            });
        }
        source_arc(PreparedAlphaInputs {
            inputs: self.plot.alpha_inputs().clone(),
            sources: shared_slice(sources)?,
        })
    }
}

fn alpha_section(
    labels: &crate::formatting::Labels,
    source: &AlphaGuideSource,
    values: &AlphaValues,
    format: Option<&Arc<crate::NumericFormat>>,
    binding: crate::numeric::source::NumericBinding<'_>,
    mode: AlphaMaterialization,
) -> Result<PreparedGuideSection> {
    let examples = values.guide_examples(
        source
            .glyphs
            .iter()
            .flat_map(|glyph| glyph.members.iter().map(|member| member.value)),
    )?;
    let prototype = &source
        .glyphs
        .first()
        .ok_or_else(|| Error::Render("alpha section has no actual component glyph".into()))?
        .key;
    let entries = collect_source(examples.into_iter().map(|example| {
        let label = if values.semantics() == AlphaSemantics::Categorical {
            labels.resolve(example.label)?
        } else {
            copy_source_string(example.label)?
        };
        Ok(PreparedGuideEntry {
            identity: GuideEntryIdentity::AlphaMember(AlphaGuideMember {
                key: example.key,
                ordinal: u32::try_from(example.ordinal)
                    .map_err(|_| Error::Render("alpha guide ordinal overflow".into()))?,
            }),
            display_label: source_arc(crate::Text::from(label))?,
            key: sample_key(prototype, example.alpha)?,
            sources: shared_slice(Vec::new())?,
        })
    }))?;
    let identity = AlphaSectionIdentity {
        field: values.guide_field()?,
        semantics: values.semantics(),
        target: source.target,
        unit: source.unit,
    };
    let title = title(labels, values.raw_name(), source.target, source.unit)?;
    let display_title = match values
        .get_numeric_source()
        .and_then(crate::NumericValues::get_unit)
    {
        Some(unit) => unit.display_title(&title)?,
        None => crate::Text::from(title),
    };
    let pending_owner = match mode {
        AlphaMaterialization::DeferredLocal => Some(Arc::new(PendingAlphaOwner {
            owner: binding.owner.try_copy()?,
            plot_id: binding.plot_id.cloned(),
        })),
        AlphaMaterialization::Immediate | AlphaMaterialization::Shared => None,
    };
    let mut body = PreparedAlphaSection {
        entries: shared_slice(entries)?,
        numeric: None,
        source: Some(PreparedAlphaSource {
            declaration: values.clone(),
            sources: shared_slice(collect_source(std::iter::once(Ok(source.clone())))?)?,
            format: format.filter(|_| values.has_numeric_guide()).cloned(),
            pending_owner,
            shared_occurrence: if mode == AlphaMaterialization::Shared {
                binding.owner.canvas_occurrence
            } else {
                None
            },
        }),
    };
    if mode == AlphaMaterialization::Immediate {
        body.materialize_numeric(binding, &identity)?;
    }
    Ok(PreparedGuideSection {
        identity: GuideSectionIdentity::Alpha(identity),
        display_title: Some(crate::data::source::source_arc(display_title)?),
        orientation: None,
        body: GuideSectionBody::Alpha(source_arc(body)?),
    })
}

fn sample_key(prototype: &ResolvedGuideKey, alpha: f64) -> Result<ResolvedGuideKey> {
    let mut key = prototype.clone();
    if let Some(point) = key.point.as_mut() {
        point.color = point.color.with_alpha(alpha);
    } else if let Some(line) = key.line.as_mut() {
        line.color = line.color.with_alpha(alpha);
    } else if let Some(fill) = key.fill.as_mut() {
        fill.color = fill.color.with_alpha(alpha);
    } else {
        return Err(Error::Render(
            "alpha section prototype has no actual glyph".into(),
        ));
    }
    Ok(key)
}

fn title(
    labels: &crate::formatting::Labels,
    source: &str,
    target: AlphaTarget,
    unit: AlphaUnitKind,
) -> Result<String> {
    let target = target.as_str();
    let unit = unit.as_str();
    let mut title = labels.resolve(source)?;
    let extra = unit
        .len()
        .checked_add(target.len())
        .and_then(|count| count.checked_add(" (  alpha)".len()))
        .ok_or_else(|| Error::Render("alpha guide title length overflow".into()))?;
    reserve_source_string(&mut title, extra)?;
    title.push_str(" (");
    title.push_str(unit);
    title.push(' ');
    title.push_str(target);
    title.push_str(" alpha)");
    Ok(title)
}

#[cfg(test)]
mod tests {
    use super::super::discrete::{GuideCounts, PreparedGuide};
    use super::*;
    use crate::alpha::AlphaMapping;
    use crate::guides::{LegendBody, LegendGroup, LegendSymbol};

    #[test]
    fn authored_alpha_retains_full_declaration_identity() -> Result<()> {
        let theme = crate::Theme::publication().resolve()?;
        let op = crate::font::canonical::OperationContext::new();
        let sym = LegendSymbol::point(Color::rgb(20, 40, 60));
        let map = |extra| AlphaMapping::Continuous {
            domain: [0., 1.],
            evaluated: [0., 0.125, 0.25, 0.5, 0.75, 1.]
                .into_iter()
                .enumerate()
                .map(|(i, x)| (x, if i == 1 { extra } else { x }))
                .collect(),
        };
        let group_a = LegendGroup::alpha(map(0.2), sym.clone())?.examples([0., 0.5, 1.])?;
        let group_b = LegendGroup::alpha(map(0.9), sym)?.examples([0., 0.5, 1.])?;
        let guide_a = PreparedGuide::authored(
            &[group_a],
            crate::numeric::context::CanvasPanelOrigin::Grid(0, 0),
            None,
            &theme,
            None,
            &op,
        )?;
        let guide_b = PreparedGuide::authored(
            &[group_b],
            crate::numeric::context::CanvasPanelOrigin::Grid(0, 0),
            None,
            &theme,
            None,
            &op,
        )?;
        assert_eq!(guide_a.sections[0].entries(), guide_b.sections[0].entries());
        assert_ne!(guide_a.sections[0], guide_b.sections[0]);
        Ok(())
    }

    #[test]
    fn authored_alpha_rejects_product_count_overflow_before_formatting() -> Result<()> {
        let theme = crate::Theme::publication().resolve()?;
        let op = crate::font::canonical::OperationContext::new();
        let fill = LegendSymbol::fill(Color::rgb(20, 40, 60));
        let symbol = LegendSymbol::combine([fill.clone(), fill])?;
        let mapping = AlphaMapping::Linear {
            domain: [0., 1.],
            range: [0.2, 0.8],
        };
        let group = LegendGroup::alpha(mapping, symbol)?
            .component(0)?
            .examples([0., 0.5, 1.])?;
        let LegendBody::Alpha(declaration) = &group.body else {
            unreachable!()
        };
        let format = Arc::new(
            crate::NumericFormat::default()
                .set_function(|_| panic!("formatter must not run on count overflow")),
        );
        let mut counts = GuideCounts {
            sections: 1,
            entries: 1,
            fills: u32::MAX - 5,
            ..GuideCounts::default()
        };
        let result = PreparedAuthoredAlphaSection::prepare(
            declaration,
            AuthoredAlphaContext {
                owner: super::super::discrete::AuthoredGuideOwner::standalone(
                    crate::numeric::context::CanvasPanelOrigin::Grid(0, 0),
                ),
                section: 1,
                format: Some(&format),
                theme: &theme,
                labels: None,
                operation: &op,
            },
            &mut counts,
        );
        assert!(result.is_err());
        assert_eq!(counts.fills, u32::MAX - 5);
        Ok(())
    }
}
