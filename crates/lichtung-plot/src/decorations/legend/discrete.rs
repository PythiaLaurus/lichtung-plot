//! The single immutable guide: typed sections, resolved keys and
//! actual source occurrences, prepared before fonts or panel assignment.

mod composition;
mod projection;
pub(crate) mod scoped;

use std::sync::Arc;

use super::identity::PrimaryTitleIdentity;
use super::source::{LiteralDomain, Projection, SourceMapping};
use super::{GuideEntryIdentity, ResolvedGuideKey};
use crate::data::category::RawField;
use crate::layout::{AddressRole, ComponentAddress, PreparedTextRequirement, PreparedTextRole};
use crate::{guides::LegendComposition, Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GuideSectionIdentity {
    Authored(u32),
    Combined(PrimaryTitleIdentity),
    GroupStyle(RawField),
    Joint(RawField),
    HueColor(RawField),
    Literal(LiteralDomain),
    SupplementalSeries,
    ContinuousColor(RawField),
    Alpha(super::alpha::AlphaSectionIdentity),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GuideKeySource {
    producer: crate::plots::PlotKind,
    contributor_address: ComponentAddress,
    source_ordinal: u32,
    layer_slot: crate::elements::LayerSlot,
    mapping: SourceMapping,
    projection: Projection,
    group_neutral_rgb: Option<crate::theme::OpaqueColor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedGuideEntry {
    pub(crate) identity: GuideEntryIdentity,
    pub(crate) display_label: Arc<crate::Text>,
    pub(crate) key: ResolvedGuideKey,
    pub(super) sources: Arc<[GuideKeySource]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedGuideSection {
    pub(crate) identity: GuideSectionIdentity,
    pub(crate) display_title: Option<Arc<crate::Text>>,
    pub(crate) orientation: Option<crate::coordinates::Orientation>,
    pub(crate) body: GuideSectionBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GuideSectionBody {
    Swatches(crate::guides::Swatches),
    Symbols(Arc<[PreparedGuideEntry]>),
    Symbol(Arc<ResolvedGuideKey>),
    ContinuousColor(Arc<super::descriptor::ContinuousDescriptor>),
    Alpha(Arc<super::alpha::PreparedAlphaSection>),
    AuthoredAlpha(Arc<super::alpha::PreparedAuthoredAlphaSection>),
}

impl PreparedGuideSection {
    pub(crate) fn is_horizontal(&self, placement: super::GuidePlacement) -> bool {
        self.orientation.map_or_else(
            || placement.horizontal(),
            |orientation| orientation == crate::coordinates::Orientation::Horizontal,
        )
    }

    pub(crate) fn entries(&self) -> &[PreparedGuideEntry] {
        match &self.body {
            GuideSectionBody::Symbols(entries) => entries,
            GuideSectionBody::Alpha(alpha) => &alpha.entries,
            GuideSectionBody::AuthoredAlpha(alpha) => &alpha.entries,
            GuideSectionBody::ContinuousColor(_)
            | GuideSectionBody::Swatches(_)
            | GuideSectionBody::Symbol(_) => &[],
        }
    }

    pub(super) fn labels(&self) -> impl Iterator<Item = &crate::Text> {
        let labels: &[crate::Text] = match &self.body {
            GuideSectionBody::Swatches(strip) => &strip.labels,
            _ => &[],
        };
        self.entries()
            .iter()
            .map(|entry| entry.display_label.as_ref())
            .chain(labels)
    }

    pub(super) fn symbol_explanation(&self) -> Option<&crate::Text> {
        match &self.body {
            GuideSectionBody::Alpha(alpha) => alpha.numeric.as_ref()?.explanation.as_ref(),
            GuideSectionBody::AuthoredAlpha(alpha) => alpha.numeric.as_ref()?.explanation.as_ref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct GuideCounts {
    pub(crate) sections: u32,
    pub(crate) entries: u32,
    pub(crate) points: u32,
    pub(crate) lines: u32,
    pub(crate) fills: u32,
    pub(crate) images: u32,
    pub(crate) primary_source_keys: u32,
    pub(crate) observed_pair_source_keys: u32,
    pub(crate) labeled_layer_source_keys: u32,
    pub(crate) source_occurrences: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PreparedGuide {
    pub(crate) composition: LegendComposition,
    pub(crate) counts: GuideCounts,
    pub(crate) sections: Arc<[PreparedGuideSection]>,
}

/// A consumed guide retains its semantic owner even when routed to a facet
/// cell. Placement never reparents its section/title/entry addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GuideSlot {
    pub(crate) descriptor: Arc<PreparedGuide>,
    pub(crate) owner: ComponentAddress,
}

impl GuideSlot {
    pub(crate) fn new(
        descriptor: Arc<PreparedGuide>,
        parent: &ComponentAddress,
        position: crate::guides::LegendPosition,
    ) -> Result<Self> {
        Ok(Self {
            descriptor,
            owner: parent.child(super::address_role(position), 0)?,
        })
    }
}

pub(super) fn count(value: usize) -> Result<u32> {
    u32::try_from(value).map_err(|_| Error::Render("discrete guide count overflow".into()))
}

pub(crate) fn shared_slice<T>(values: Vec<T>) -> Result<Arc<[T]>> {
    let storage = std::alloc::Layout::array::<T>(values.len())
        .map_err(|_| Error::Render("discrete guide storage overflow".into()))?;
    std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(storage)
        .map_err(|_| Error::Render("discrete guide Arc layout overflow".into()))?;
    Ok(values.into())
}

impl PreparedGuide {
    pub(crate) fn authored(
        groups: &[crate::guides::LegendGroup],
        cell: (usize, usize),
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        use crate::guides::LegendBody;
        if groups.is_empty() {
            return Err(Error::Render(
                "authored guide requires at least one group".into(),
            ));
        }
        let mut sections = Vec::new();
        crate::data::source::reserve_source(&mut sections, groups.len())?;
        let mut counts = GuideCounts::default();
        for (ordinal, group) in groups.iter().enumerate() {
            crate::operation::check()?;
            let section_ordinal = count(ordinal)?;
            let body = match &group.body {
                LegendBody::Swatches(strip) => {
                    add(&mut counts.fills, count(strip.colors.len())?)?;
                    GuideSectionBody::Swatches(strip.clone())
                }
                LegendBody::Entries(entries) => {
                    Self::authored_symbols(entries, theme, &mut counts)?
                }
                LegendBody::Colorbar(scale) => {
                    GuideSectionBody::ContinuousColor(crate::data::source::source_arc(
                        super::descriptor::ContinuousDescriptor::authored(
                            scale,
                            group.format.clone(),
                            cell,
                            ordinal,
                            theme,
                            operation,
                        )?,
                    )?)
                }
                LegendBody::Alpha(alpha) => GuideSectionBody::AuthoredAlpha(
                    super::alpha::PreparedAuthoredAlphaSection::prepare(
                        alpha,
                        super::alpha::AuthoredAlphaContext {
                            cell,
                            section: ordinal,
                            format: group.format.as_ref(),
                            theme,
                            labels,
                            operation,
                        },
                        &mut counts,
                    )?,
                ),
            };
            let section = PreparedGuideSection {
                identity: GuideSectionIdentity::Authored(section_ordinal),
                display_title: group.title.clone(),
                orientation: Some(group.orientation),
                body,
            };
            let entries = count(section.labels().count())?;
            add(&mut counts.sections, 1)?;
            add(&mut counts.entries, entries)?;
            sections.push(section);
        }
        crate::data::source::source_arc(Self {
            composition: LegendComposition::Separate,
            counts,
            sections: shared_slice(sections)?,
        })
    }

    /// A single standalone authored symbol without frame chrome, title or label text.
    pub(crate) fn authored_symbol(
        symbol: &crate::guides::LegendSymbol,
        theme: &crate::theme::ResolvedTheme,
    ) -> Result<Arc<Self>> {
        crate::operation::check()?;
        if symbol.0.is_empty() {
            return Err(Error::Data(
                "a legend symbol requires at least one part".into(),
            ));
        }
        let mut counts = GuideCounts {
            sections: 1,
            ..GuideCounts::default()
        };
        let ordered = Self::resolve_symbol_parts(symbol, theme, &mut counts)?;
        let section = PreparedGuideSection {
            identity: GuideSectionIdentity::Authored(0),
            display_title: None,
            orientation: None,
            body: GuideSectionBody::Symbol(crate::data::source::source_arc(ResolvedGuideKey {
                ordered,
                ..ResolvedGuideKey::default()
            })?),
        };
        crate::data::source::source_arc(Self {
            composition: LegendComposition::Separate,
            counts,
            sections: shared_slice(vec![section])?,
        })
    }

    fn resolve_symbol_parts(
        symbol: &crate::guides::LegendSymbol,
        theme: &crate::theme::ResolvedTheme,
        counts: &mut GuideCounts,
    ) -> Result<Arc<[super::Glyph]>> {
        use super::Glyph;
        let parts = crate::data::source::collect_source(symbol.0.iter().map(|part| {
            let glyph = Glyph::resolve(part, theme)?;
            let counter = match &glyph {
                Glyph::Point(_) => &mut counts.points,
                Glyph::Line(_) => &mut counts.lines,
                Glyph::Fill(_) => &mut counts.fills,
                Glyph::Image(_) => &mut counts.images,
            };
            add(counter, 1)?;
            Ok(glyph)
        }))?;
        shared_slice(parts)
    }

    /// Literal keys have declaration ordinals, never producer occurrences.
    fn authored_symbols(
        entries: &[crate::guides::LegendEntry],
        theme: &crate::theme::ResolvedTheme,
        counts: &mut GuideCounts,
    ) -> Result<GuideSectionBody> {
        let entries = crate::data::source::collect_source(entries.iter().enumerate().map(
            |(ordinal, entry)| {
                let ordered = Self::resolve_symbol_parts(&entry.symbol, theme, counts)?;
                Ok(PreparedGuideEntry {
                    identity: GuideEntryIdentity::Authored(count(ordinal)?),
                    display_label: Arc::clone(&entry.label),
                    key: ResolvedGuideKey {
                        ordered,
                        ..ResolvedGuideKey::default()
                    },
                    sources: Arc::default(),
                })
            },
        ))?;
        Ok(GuideSectionBody::Symbols(shared_slice(entries)?))
    }

    /// A shared alpha guide first merges its complete declarations and
    /// formats the final numeric set once, under the actual shared owner.
    pub(crate) fn finalize_shared_alpha(
        guide: Option<Arc<Self>>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Option<Arc<Self>>> {
        let Some(guide) = guide else {
            return Ok(None);
        };
        if !guide.sections.iter().any(|section| {
            matches!(&section.body, GuideSectionBody::Alpha(alpha) if alpha.pending_numeric())
        }) {
            return Ok(Some(guide));
        }
        let sections = crate::data::source::collect_source(guide.sections.iter().map(|section| {
            let mut section = section.clone();
            if let (GuideSectionIdentity::Alpha(identity), GuideSectionBody::Alpha(alpha)) =
                (&section.identity, &mut section.body)
            {
                Arc::make_mut(alpha).materialize_shared(operation, identity)?;
            }
            Ok(section)
        }))?;
        Ok(Some(crate::data::source::source_arc(Self {
            composition: guide.composition,
            counts: guide.counts,
            sections: shared_slice(sections)?,
        })?))
    }

    #[cfg(test)]
    pub(crate) fn prepare_for_test(
        plot: &crate::Plot,
        theme: &crate::text::TextRequestContext<'_, '_>,
        composition: LegendComposition,
    ) -> Result<Option<Arc<Self>>> {
        let operation = crate::font::canonical::OperationContext::new();
        let (mut inputs, _) =
            crate::plots::shared_x::prepare_plot(plot.description(), &operation, theme)?;
        for registered in &mut inputs.panels {
            registered.policy.guide_composition = composition;
        }
        crate::layout::interior::guide::prepare_discrete_guides(
            plot.description(),
            &mut inputs.panels,
            &operation,
            false,
        )
    }

    pub(crate) fn append_requirements(
        &self,
        requirements: &mut Vec<PreparedTextRequirement>,
        theme: &crate::text::TextRequestContext<'_, '_>,
        owner: &ComponentAddress,
        mut stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    ) -> Result<()> {
        for (ordinal, section) in self.sections.iter().enumerate() {
            crate::operation::check()?;
            if matches!(&section.body, GuideSectionBody::Alpha(alpha) if alpha.pending_numeric()) {
                return Err(Error::Render(
                    "shared alpha guide numeric source is not finalized".into(),
                ));
            }
            let section_owner = owner.child(AddressRole::LegendSection, count(ordinal)?)?;
            PreparedTextRequirement::push_authored(
                requirements,
                section_owner.child(AddressRole::LegendTitle, 0)?,
                PreparedTextRole::LegendTitle,
                section.display_title.as_deref(),
                theme.guide_text_appearance(crate::guides::GuideTextRole::Title),
                false,
                stage.as_deref_mut(),
            )?;
            let eligible =
                crate::data::source::collect_source((0..section.labels().count()).map(Ok))?;
            for (index, label) in section.labels().enumerate() {
                if !label
                    .appearance(theme.guide_text_appearance(crate::guides::GuideTextRole::Entry))
                    .includes(index, &eligible)
                {
                    continue;
                }
                PreparedTextRequirement::push_authored(
                    requirements,
                    section_owner
                        .child(AddressRole::LegendEntry, count(index)?)?
                        .child(AddressRole::LegendLabel, 0)?,
                    PreparedTextRole::LegendLabel,
                    Some(label),
                    theme.guide_text_appearance(crate::guides::GuideTextRole::Entry),
                    false,
                    stage.as_deref_mut(),
                )?;
            }
            PreparedTextRequirement::push_authored(
                requirements,
                section_owner.child(AddressRole::GuideLabel, 0)?,
                PreparedTextRole::LegendLabel,
                section.symbol_explanation(),
                theme.guide_text_appearance(crate::guides::GuideTextRole::Number),
                false,
                stage.as_deref_mut(),
            )?;
            if let GuideSectionBody::ContinuousColor(color) = &section.body {
                let eligible = crate::data::source::collect_source(
                    (0..color.ticks.numeric.labels.len()).map(Ok),
                )?;
                for (index, label) in color.ticks.numeric.labels.iter().enumerate() {
                    if !theme
                        .guide_text_appearance(crate::guides::GuideTextRole::Number)
                        .includes(index, &eligible)
                    {
                        continue;
                    }
                    PreparedTextRequirement::push_into(
                        requirements,
                        section_owner.child(AddressRole::GuideLabel, count(index)?)?,
                        PreparedTextRole::LegendLabel,
                        count(index)?,
                        label,
                        &[],
                        theme.guide_text_appearance(crate::guides::GuideTextRole::Number),
                        stage.as_deref_mut(),
                    )?;
                }
                PreparedTextRequirement::push_authored(
                    requirements,
                    section_owner.child(
                        AddressRole::GuideLabel,
                        count(color.ticks.numeric.labels.len())?,
                    )?,
                    PreparedTextRole::LegendLabel,
                    color.ticks.numeric.explanation.as_ref(),
                    theme.guide_text_appearance(crate::guides::GuideTextRole::Number),
                    false,
                    stage.as_deref_mut(),
                )?;
                if let Some(missing) = &color.missing {
                    PreparedTextRequirement::push_into(
                        requirements,
                        section_owner.child(AddressRole::GuideMissingBlock, 0)?,
                        PreparedTextRole::LegendLabel,
                        0,
                        &missing.label,
                        &[],
                        theme.guide_text_appearance(crate::guides::GuideTextRole::Entry),
                        stage.as_deref_mut(),
                    )?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn add(target: &mut u32, value: u32) -> Result<()> {
    *target = u32::try_from(u128::from(*target) + u128::from(value))
        .map_err(|_| Error::Render("discrete guide count overflow".into()))?;
    Ok(())
}

fn incompatible(context: &str) -> Error {
    use crate::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
    let constraint = "compatible semantic titles, labels, and styles; glyphs must match exactly";
    Error::Render(
        Diagnostic::new(
            DiagnosticKind::InvalidValue {
                value: None,
                constraint: constraint.into(),
            },
            format!("{context} requires {constraint}"),
        )
        .with_context(
            ErrorContext::new().with_operation(
                crate::operation::current_phase().unwrap_or(OperationPhase::Prepare),
            ),
        ),
    )
}

fn incompatible_entry(context: &str, entry: &PreparedGuideEntry, reason: &str) -> Error {
    use crate::data::RawKey;
    use crate::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
    let (binding, value) = match &entry.identity {
        GuideEntryIdentity::Category { field, value } => {
            (Some(field.key().clone()), Some(value.key().clone()))
        }
        GuideEntryIdentity::Pair {
            group_field,
            group_value,
            hue_field,
            hue_value,
        } => (
            Some(RawKey::Tuple(vec![
                group_field.key().clone(),
                hue_field.key().clone(),
            ])),
            Some(RawKey::Tuple(vec![
                group_value.key().clone(),
                hue_value.key().clone(),
            ])),
        ),
        _ => (None, None),
    };
    let message = if let Some(value) = &value {
        format!("{context} requires compatible semantic titles, labels, and styles: raw identity {value:?} has {reason}")
    } else {
        format!("{context} requires compatible semantic titles, labels, and styles: {reason}")
    };
    let mut error_context = ErrorContext::new()
        .with_operation(crate::operation::current_phase().unwrap_or(OperationPhase::Prepare));
    if let Some(binding) = binding {
        error_context = error_context.with_binding(binding);
    }
    Error::Render(
        Diagnostic::new(
            DiagnosticKind::InvalidValue {
                value,
                constraint: "one raw guide identity must have a consistent display label and glyph"
                    .into(),
            },
            message,
        )
        .with_context(error_context),
    )
}

fn merge_entry(
    entries: &mut Vec<PreparedGuideEntry>,
    entry: PreparedGuideEntry,
    context: &str,
) -> Result<()> {
    for existing in entries.iter_mut() {
        if existing.identity == entry.identity {
            if existing.display_label != entry.display_label {
                return Err(incompatible_entry(context, &entry, "conflicting labels"));
            }
            if existing.key != entry.key {
                return Err(incompatible_entry(
                    context,
                    &entry,
                    &format!(
                        "incompatible {}; glyphs must match exactly",
                        existing.key.mismatched_component(&entry.key),
                    ),
                ));
            }
            let length = existing
                .sources
                .len()
                .checked_add(entry.sources.len())
                .ok_or_else(|| Error::Render("guide source occurrence count overflow".into()))?;
            let mut sources = Vec::new();
            crate::data::source::reserve_source(&mut sources, length)?;
            sources.extend(existing.sources.iter().chain(entry.sources.iter()).cloned());
            existing.sources = shared_slice(sources)?;
            return Ok(());
        }
    }
    crate::data::source::reserve_source(entries, 1)?;
    entries.push(entry);
    Ok(())
}

impl PreparedGuide {
    pub(crate) fn continuous(&self) -> Option<&Arc<super::descriptor::ContinuousDescriptor>> {
        self.sections
            .iter()
            .find_map(|section| match &section.body {
                GuideSectionBody::ContinuousColor(color) => Some(color),
                GuideSectionBody::Symbols(_)
                | GuideSectionBody::Symbol(_)
                | GuideSectionBody::Alpha(_)
                | GuideSectionBody::AuthoredAlpha(_)
                | GuideSectionBody::Swatches(_) => None,
            })
    }

    pub(crate) fn has_symbols(&self) -> bool {
        self.sections
            .iter()
            .any(|section| !section.entries().is_empty())
    }

    pub(super) fn is_bare_symbol(&self) -> bool {
        matches!(
            self.sections.as_ref(),
            [section] if matches!(section.body, GuideSectionBody::Symbol(_))
        )
    }
}

#[test]
fn supplemental_entry_retains_the_actual_added_layer_slot() {
    use crate::elements::{LayerSlot, PointLayer};
    let values = || {
        (
            crate::NumericValues::new("x", [1., 2.]),
            crate::NumericValues::new("y", [3., 4.]),
        )
    };
    let (x, y) = values();
    let (unlabeled_x, unlabeled_y) = values();
    let (labeled_x, labeled_y) = values();
    let plot = crate::Plot::line(x, y)
        .point_layer(PointLayer::new(unlabeled_x, unlabeled_y))
        .point_layer(PointLayer::new(labeled_x, labeled_y).legend_label("Measured"))
        .erase();
    let appearance = crate::Theme::publication().resolve().unwrap();
    let service = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&appearance, &service);
    let descriptor = PreparedGuide::prepare_for_test(&plot, &theme, LegendComposition::Combined)
        .unwrap()
        .unwrap();
    let entries = descriptor.sections[0].entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].display_label.as_str(), "Measured");
    assert_eq!(entries[0].sources.len(), 1);
    assert_eq!(entries[0].sources[0].layer_slot, LayerSlot::Added(1));
}

#[test]
fn unmapped_series_uses_the_primary_symbol_and_resets_to_absence() -> Result<()> {
    use crate::elements::{LayerKey, LayerSlot};
    use crate::style::PointShape;
    let appearance = crate::Theme::publication().resolve()?;
    let service = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&appearance, &service);
    let color = crate::Color::rgba(43, 64, 85, 0.31)?;
    let plot = crate::Plot::scatter(
        crate::NumericValues::new("x", [1., 2.]),
        crate::NumericValues::new("y", [3., 4.]),
    )
    .point_color(crate::scales::ColorChannel::fixed(color))
    .point_shape(PointShape::TriangleUp)
    .series_key(LayerKey::Label("observed".into()));
    let guide = PreparedGuide::prepare_for_test(
        &plot.clone().erase(),
        &theme,
        LegendComposition::Combined,
    )?
    .unwrap();
    let entry = &guide.sections[0].entries()[0];
    assert_eq!(entry.sources[0].layer_slot, LayerSlot::Primary);
    let point = entry.key.point.as_ref().unwrap();
    assert_eq!(
        (point.color, &point.shape),
        (color, &PointShape::TriangleUp)
    );
    let recipe = plot.get_recipe()?;
    let projected = recipe.style()?;
    let bindings = crate::recipe::Bindings::new()
        .bind("x", crate::NumericValues::new("x", [4., 5.]))?
        .bind("y", crate::NumericValues::new("y", [7., 8.]))?;
    let crate::recipe::RecipeFigure::Scatter(restored) = recipe.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    assert_eq!(restored.get_series_key(), plot.get_series_key());
    let direct = plot.get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)?;
    for style in [direct, projected] {
        let hidden = restored
            .clone()
            .series_key(LayerKey::Hidden)
            .apply_style(&style)?;
        assert_eq!(hidden.get_series_key(), &LayerKey::Hidden);
    }
    let reset = plot.series_key(LayerKey::Auto);
    reset.get_recipe()?;
    assert!(
        PreparedGuide::prepare_for_test(&reset.erase(), &theme, LegendComposition::Combined)?
            .is_none()
    );
    Ok(())
}
