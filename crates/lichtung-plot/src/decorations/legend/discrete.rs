//! The single immutable guide: typed sections, resolved keys and
//! actual source occurrences, prepared before fonts or panel assignment.

mod composition;
mod edit;
mod projection;
mod reference;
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

impl PreparedGuideEntry {
    pub(crate) fn detached(&self) -> Result<Self> {
        crate::operation::checkpoint()?;
        Ok(Self {
            identity: self.identity.clone(),
            display_label: std::sync::Arc::clone(&self.display_label),
            key: self.key.detached()?,
            sources: std::sync::Arc::clone(&self.sources),
        })
    }
}

impl PreparedGuideSection {
    pub(crate) fn detached(&self) -> Result<Self> {
        crate::operation::checkpoint()?;
        let body = match &self.body {
            GuideSectionBody::Swatches(strip) => GuideSectionBody::Swatches(strip.clone()),
            GuideSectionBody::Symbols(entries) => {
                let entries = crate::data::source::collect_source(
                    entries.iter().map(PreparedGuideEntry::detached),
                )?;
                GuideSectionBody::Symbols(shared_slice(entries)?)
            }
            GuideSectionBody::Symbol(key) => {
                GuideSectionBody::Symbol(crate::data::source::source_arc(key.detached()?)?)
            }
            GuideSectionBody::ContinuousColor(color) => GuideSectionBody::ContinuousColor(
                crate::data::source::source_arc(color.detached()?)?,
            ),
            GuideSectionBody::Alpha(alpha) => GuideSectionBody::Alpha(alpha.detached()?),
            GuideSectionBody::AuthoredAlpha(alpha) => {
                GuideSectionBody::AuthoredAlpha(alpha.detached()?)
            }
        };
        Ok(Self {
            identity: self.identity.clone(),
            display_title: self.display_title.clone(),
            orientation: self.orientation,
            body,
        })
    }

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
    pub(crate) builds: u32,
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

/// Checked, cancellable growth for guide section/group tables. Existing
/// capacity is retained; unknown streams grow geometrically through
/// `Vec::try_reserve` instead of exact per-element reallocation.
pub(crate) fn reserve_growth<T>(values: &mut Vec<T>, additional: usize) -> Result<()> {
    values
        .len()
        .checked_add(additional)
        .and_then(|n| n.checked_mul(std::mem::size_of::<T>()))
        .ok_or_else(|| Error::Render("discrete guide storage overflow".into()))?;
    crate::operation::check()?;
    values
        .try_reserve(additional)
        .map_err(|error| Error::Render(format!("discrete guide reservation: {error}").into()))
}

#[derive(Clone, Copy)]
pub(crate) struct AuthoredGuideOwner<'a> {
    kind: Option<crate::plots::PlotKind>,
    canvas: Option<(usize, usize)>,
    free_panel: Option<usize>,
    facet: Option<&'a crate::layout::FacetCell>,
    original_facet: Option<&'a crate::layout::FacetCell>,
    shared: bool,
    canvas_occurrence: Option<usize>,
    component_rail: Option<u32>,
    plot_occurrence: Option<usize>,
    plot_id: Option<&'a crate::orchestrator::registration::PlotOccurrenceId>,
    scope_prefix: &'static str,
}

impl<'a> AuthoredGuideOwner<'a> {
    pub(crate) const fn standalone(origin: crate::numeric::context::CanvasPanelOrigin) -> Self {
        Self {
            kind: None,
            canvas: origin.grid_cell(),
            free_panel: origin.free_panel(),
            facet: None,
            original_facet: None,
            shared: false,
            canvas_occurrence: None,
            component_rail: None,
            plot_occurrence: None,
            plot_id: None,
            scope_prefix: "standalone",
        }
    }

    pub(crate) const fn detached() -> Self {
        Self {
            kind: None,
            canvas: None,
            free_panel: None,
            facet: None,
            original_facet: None,
            shared: false,
            canvas_occurrence: None,
            component_rail: None,
            plot_occurrence: None,
            plot_id: None,
            scope_prefix: "standalone",
        }
    }

    pub(crate) const fn with_canvas_occurrence(mut self, occurrence: Option<usize>) -> Self {
        self.canvas_occurrence = occurrence;
        self
    }

    pub(crate) fn for_panel(scope: &'a crate::orchestrator::registration::Scope) -> Self {
        Self {
            kind: scope.numeric_owner.kind,
            canvas: scope.numeric_owner.canvas,
            free_panel: scope.numeric_owner.free_panel,
            facet: scope.numeric_owner.facet.as_ref(),
            original_facet: scope.numeric_owner.original_facet.as_ref(),
            shared: false,
            canvas_occurrence: scope.numeric_owner.canvas_occurrence,
            component_rail: None,
            plot_occurrence: None,
            plot_id: Some(&scope.id),
            scope_prefix: "legend",
        }
    }

    pub(crate) fn for_rail(
        scope: &'a crate::orchestrator::registration::Scope,
        rail: usize,
    ) -> Result<Self> {
        let mut owner = Self::for_panel(scope);
        owner.component_rail =
            Some(u32::try_from(rail).map_err(|_| {
                Error::Render("component rail numeric owner index overflowed".into())
            })?);
        owner.plot_occurrence = Some(scope.id.slot);
        Ok(owner)
    }

    pub(crate) const fn faceted_plot(kind: crate::plots::PlotKind) -> Self {
        Self {
            kind: Some(kind),
            canvas: None,
            free_panel: None,
            facet: None,
            original_facet: None,
            shared: true,
            canvas_occurrence: None,
            component_rail: None,
            plot_occurrence: None,
            plot_id: None,
            scope_prefix: "legend",
        }
    }

    pub(crate) const fn shared(canvas_occurrence: Option<usize>) -> Self {
        Self {
            kind: None,
            canvas: None,
            free_panel: None,
            facet: None,
            original_facet: None,
            shared: true,
            canvas_occurrence,
            component_rail: None,
            plot_occurrence: None,
            plot_id: None,
            scope_prefix: "shared legend",
        }
    }

    pub(super) fn numeric_owner(
        &self,
        kind_label: &str,
        section: usize,
    ) -> Result<crate::numeric::context::OwnerInfo> {
        use std::fmt::Write as _;

        let mut scope = String::new();
        let capacity = self
            .scope_prefix
            .len()
            .checked_add(kind_label.len())
            .and_then(|n| n.checked_add(32))
            .ok_or_else(|| Error::Render("authored guide numeric scope overflow".into()))?;
        crate::data::source::reserve_source_string(&mut scope, capacity)?;
        write!(
            scope,
            "{} {kind_label} section {section}",
            self.scope_prefix
        )
        .expect("admitted authored guide numeric scope");
        if let Some(rail) = self.component_rail {
            write!(scope, " rail {rail}").expect("admitted authored guide numeric scope");
        }
        Ok(crate::numeric::context::OwnerInfo {
            kind: self.kind,
            layer_slot: crate::elements::LayerSlot::Primary,
            canvas: self.canvas,
            free_panel: self.free_panel,
            facet: self
                .facet
                .map(crate::layout::FacetCell::try_copy)
                .transpose()?,
            original_facet: self
                .original_facet
                .map(crate::layout::FacetCell::try_copy)
                .transpose()?,
            shared: self.shared,
            canvas_occurrence: self.canvas_occurrence,
            component_rail: self.component_rail,
            plot_occurrence: self.plot_occurrence,
            scope: Some(scope),
            alpha_guide: None,
            matrix_variable: None,
        })
    }

    pub(super) const fn numeric_binding<'v>(
        &self,
        operation: &'v crate::font::canonical::OperationContext,
        owner: &'v crate::numeric::context::OwnerInfo,
    ) -> crate::numeric::source::NumericBinding<'v>
    where
        'a: 'v,
    {
        crate::numeric::source::NumericBinding {
            operation,
            owner,
            plot_id: self.plot_id,
        }
    }

    pub(super) fn description(&self) -> String {
        if self.shared {
            if let Some(kind) = self.kind {
                return format!("faceted {kind:?} legend owner");
            }
            return "Canvas shared legend owner".into();
        }
        if let Some(cell) = self.canvas {
            return format!("standalone legend owner at cell ({}, {})", cell.0, cell.1);
        }
        match (self.kind, self.plot_id) {
            (Some(kind), Some(id)) => {
                format!(
                    "{kind:?} plot legend owner (slot {}, cell {:?})",
                    id.slot, self.canvas
                )
            }
            (Some(kind), None) => format!("{kind:?} plot legend owner"),
            (None, Some(id)) => format!(
                "plot legend owner (slot {}, cell {:?})",
                id.slot, self.canvas
            ),
            (None, None) => "standalone legend owner".into(),
        }
    }
}

pub(crate) struct SharedPlotLegendGroups<'a> {
    pub(crate) groups: &'a [crate::guides::LegendGroup],
    pub(crate) theme: &'a crate::theme::ResolvedTheme,
    pub(crate) labels: &'a crate::formatting::Labels,
}

#[derive(Clone, Copy)]
pub(crate) enum LegendOwnerScope<'a, 'src> {
    Standalone {
        address: &'a ComponentAddress,
    },
    CanvasPlot {
        scope: &'a crate::orchestrator::registration::Scope,
        placements: &'a crate::canvas::Placements,
        slot: usize,
    },
    Facets {
        panels: &'a [crate::orchestrator::registration::PlotRegistrationBuild<'src>],
    },
    CanvasShared {
        placements: &'a crate::canvas::Placements,
        slots: &'a [Option<crate::orchestrator::root::CanvasAnchor>],
        panels: &'a [crate::orchestrator::registration::PlotRegistrationBuild<'src>],
        prefix_path: &'a crate::layout::PanelPath,
    },
}

struct AuthoredResolution<'r, 'b, 'src> {
    resolver: &'r mut reference::ReferenceResolver<'b, 'src>,
    entries: &'r [Option<reference::ResolvedReference>],
}

enum PlannedGroup<'a> {
    Native(reference::ResolvedReference),
    Authored(&'a crate::guides::LegendGroup),
    AuthoredWithRefs(
        &'a crate::guides::LegendGroup,
        Vec<Option<reference::ResolvedReference>>,
    ),
}

fn add_counts(target: &mut GuideCounts, source: GuideCounts) -> Result<()> {
    add(&mut target.sections, source.sections)?;
    add(&mut target.entries, source.entries)?;
    add(&mut target.points, source.points)?;
    add(&mut target.lines, source.lines)?;
    add(&mut target.fills, source.fills)?;
    add(&mut target.images, source.images)?;
    add(&mut target.builds, source.builds)?;
    add(&mut target.primary_source_keys, source.primary_source_keys)?;
    add(
        &mut target.observed_pair_source_keys,
        source.observed_pair_source_keys,
    )?;
    add(
        &mut target.labeled_layer_source_keys,
        source.labeled_layer_source_keys,
    )?;
    add(&mut target.source_occurrences, source.source_occurrences)?;
    Ok(())
}

fn add_key_counts(counts: &mut GuideCounts, key: &ResolvedGuideKey) -> Result<()> {
    use super::Glyph;
    for glyph in key.ordered.iter() {
        crate::operation::check()?;
        match glyph {
            Glyph::Point(_) => add(&mut counts.points, 1)?,
            Glyph::Line(_) => add(&mut counts.lines, 1)?,
            Glyph::Fill(_) => add(&mut counts.fills, 1)?,
            Glyph::Image(_) => add(&mut counts.images, 1)?,
            Glyph::Build(_) => add(&mut counts.builds, 1)?,
        }
    }
    if key.point.is_some() {
        add(&mut counts.points, 1)?;
    }
    if key.line.is_some() {
        add(&mut counts.lines, 1)?;
    }
    if key.fill.is_some() {
        add(&mut counts.fills, 1)?;
    }
    Ok(())
}

fn add_entry_source_counts(counts: &mut GuideCounts, entry: &PreparedGuideEntry) -> Result<()> {
    if entry.sources.is_empty() {
        return Ok(());
    }
    let sources = count(entry.sources.len())?;
    add(&mut counts.source_occurrences, sources)?;
    if entry.identity.primary_title().is_some() {
        add(&mut counts.primary_source_keys, sources)?;
    } else {
        add(&mut counts.labeled_layer_source_keys, sources)?;
    }
    if matches!(entry.identity, GuideEntryIdentity::Pair { .. }) {
        add(&mut counts.observed_pair_source_keys, sources)?;
    }
    Ok(())
}

fn add_entry_counts(counts: &mut GuideCounts, entry: &PreparedGuideEntry) -> Result<()> {
    add_key_counts(counts, &entry.key)?;
    add_entry_source_counts(counts, entry)
}

fn add_section_counts(counts: &mut GuideCounts, section: &PreparedGuideSection) -> Result<()> {
    add(&mut counts.sections, 1)?;
    match &section.body {
        GuideSectionBody::Swatches(strip) => {
            add(&mut counts.entries, count(strip.labels.len())?)?;
            add(&mut counts.fills, count(strip.colors.len())?)?;
        }
        GuideSectionBody::Symbols(entries) => {
            add(&mut counts.entries, count(entries.len())?)?;
            for entry in entries.iter() {
                crate::operation::check()?;
                add_entry_counts(counts, entry)?;
            }
        }
        GuideSectionBody::Symbol(key) => add_key_counts(counts, key)?,
        GuideSectionBody::ContinuousColor(_) => {}
        GuideSectionBody::Alpha(alpha) => {
            add(&mut counts.entries, count(alpha.entries.len())?)?;
            for entry in alpha.entries.iter() {
                crate::operation::check()?;
                add_entry_counts(counts, entry)?;
            }
            add(
                &mut counts.source_occurrences,
                count(alpha.source_occurrences()?)?,
            )?;
        }
        GuideSectionBody::AuthoredAlpha(alpha) => {
            add(&mut counts.entries, count(alpha.entries.len())?)?;
            for entry in alpha.entries.iter() {
                crate::operation::check()?;
                add_entry_counts(counts, entry)?;
            }
        }
    }
    Ok(())
}

fn add_member_section_counts(
    counts: &mut GuideCounts,
    section: &PreparedGuideSection,
    entry_index: usize,
) -> Result<()> {
    add(&mut counts.sections, 1)?;
    add(&mut counts.entries, 1)?;
    let entry = section
        .entries()
        .get(entry_index)
        .ok_or_else(|| Error::Render("legend reference member is missing".into()))?;
    add_entry_counts(counts, entry)
}

impl PreparedGuide {
    #[expect(
        clippy::too_many_arguments,
        reason = "authored group preparation keeps section storage, counts, theme, labels, operation and optional native resolver together"
    )]
    fn push_authored_group(
        sections: &mut Vec<PreparedGuideSection>,
        counts: &mut GuideCounts,
        group: &crate::guides::LegendGroup,
        owner: AuthoredGuideOwner<'_>,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
        resolution: Option<&mut AuthoredResolution<'_, '_, '_>>,
    ) -> Result<()> {
        use crate::guides::LegendBody;

        if group.native_ref().is_some() {
            return Err(Error::Data(
                format!(
                    "cannot resolve native LegendRef group for {}: native group references require LegendContent::replace with an automatic baseline",
                    owner.description()
                )
                .into(),
            ));
        }
        if group.has_native_reference() && resolution.is_none() {
            return Err(Error::Data(
                format!(
                    "cannot resolve native LegendRef entry for {}: native references require LegendContent::replace with an automatic baseline",
                    owner.description()
                )
                .into(),
            ));
        }
        crate::operation::check()?;
        let ordinal = sections.len();
        let section_ordinal = count(ordinal)?;
        let mut next_sections = counts.sections;
        add(&mut next_sections, 1)?;
        let (body, orientation) = match &group.body {
            LegendBody::Swatches(strip) => {
                add(&mut counts.fills, count(strip.colors.len())?)?;
                (
                    GuideSectionBody::Swatches(strip.clone()),
                    Some(group.orientation),
                )
            }
            LegendBody::Entries(entries) => (
                Self::authored_symbols(entries, theme, counts, operation, resolution)?,
                None,
            ),
            LegendBody::Native(_) => unreachable!("native body rejected above"),
            LegendBody::Colorbar(scale) => (
                GuideSectionBody::ContinuousColor(crate::data::source::source_arc(
                    super::descriptor::ContinuousDescriptor::authored(
                        scale,
                        group.format.clone(),
                        owner,
                        ordinal,
                        theme,
                        operation,
                    )?,
                )?),
                Some(group.orientation),
            ),
            LegendBody::Alpha(alpha) => (
                GuideSectionBody::AuthoredAlpha(
                    super::alpha::PreparedAuthoredAlphaSection::prepare(
                        alpha,
                        super::alpha::AuthoredAlphaContext {
                            owner,
                            section: ordinal,
                            format: group.format.as_ref(),
                            theme,
                            labels,
                            operation,
                        },
                        counts,
                    )?,
                ),
                None,
            ),
        };
        let section = PreparedGuideSection {
            identity: GuideSectionIdentity::Authored(section_ordinal),
            display_title: group.title.clone(),
            orientation,
            body,
        };
        let entries = count(section.labels().count())?;
        add(&mut counts.sections, 1)?;
        add(&mut counts.entries, entries)?;
        reserve_growth(sections, 1)?;
        sections.push(section);
        Ok(())
    }

    fn authored_sections(
        groups: &[crate::guides::LegendGroup],
        composition: LegendComposition,
        owner: AuthoredGuideOwner<'_>,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        let mut sections = Vec::new();
        reserve_growth(&mut sections, groups.len())?;
        let mut counts = GuideCounts::default();
        for group in groups {
            Self::push_authored_group(
                &mut sections,
                &mut counts,
                group,
                owner,
                theme,
                labels,
                operation,
                None,
            )?;
        }
        crate::data::source::source_arc(Self {
            composition,
            counts,
            sections: shared_slice(sections)?,
        })
    }

    pub(crate) fn authored(
        groups: &[crate::guides::LegendGroup],
        origin: crate::numeric::context::CanvasPanelOrigin,
        canvas_occurrence: Option<usize>,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        Self::authored_with_owner(
            groups,
            AuthoredGuideOwner::standalone(origin).with_canvas_occurrence(canvas_occurrence),
            theme,
            labels,
            operation,
        )
    }

    pub(crate) fn authored_detached(
        groups: &[crate::guides::LegendGroup],
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        Self::authored_with_owner(
            groups,
            AuthoredGuideOwner::detached(),
            theme,
            labels,
            operation,
        )
    }

    pub(crate) fn authored_for_rail(
        groups: &[crate::guides::LegendGroup],
        scope: &crate::orchestrator::registration::Scope,
        rail: usize,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        Self::authored_with_owner(
            groups,
            AuthoredGuideOwner::for_rail(scope, rail)?,
            theme,
            labels,
            operation,
        )
    }

    pub(crate) fn authored_entry_for_rail(
        entry: &crate::guides::LegendEntry,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        use crate::guides::LegendEntryContent;
        crate::operation::check()?;
        let LegendEntryContent::Authored { label, symbol } = &entry.content else {
            return Err(Error::Data(
                "Plot component rails require independent authored legend declarations; native LegendRef requires an automatic legend baseline"
                    .into(),
            ));
        };
        let mut counts = GuideCounts::default();
        let ordered = Self::resolve_symbol_parts(symbol, theme, &mut counts, operation)?;
        let prepared = PreparedGuideEntry {
            identity: GuideEntryIdentity::Authored(0),
            display_label: Arc::clone(label),
            key: ResolvedGuideKey {
                ordered,
                ..ResolvedGuideKey::default()
            },
            sources: Arc::default(),
        };
        let section = PreparedGuideSection {
            identity: GuideSectionIdentity::Authored(0),
            display_title: None,
            orientation: None,
            body: GuideSectionBody::Symbols(shared_slice(vec![prepared])?),
        };
        add(&mut counts.sections, 1)?;
        add(&mut counts.entries, 1)?;
        crate::data::source::source_arc(Self {
            composition: LegendComposition::Separate,
            counts,
            sections: shared_slice(vec![section])?,
        })
    }

    fn authored_with_owner(
        groups: &[crate::guides::LegendGroup],
        owner: AuthoredGuideOwner<'_>,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        if groups.is_empty() {
            return Err(Error::Render(
                "authored guide requires at least one group".into(),
            ));
        }
        Self::authored_sections(
            groups,
            LegendComposition::Separate,
            owner,
            theme,
            labels,
            operation,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "two-phase reference validation and section assembly stay in one replacement boundary"
    )]
    fn replace_sections(
        baseline: Option<&Arc<Self>>,
        groups: &[crate::guides::LegendGroup],
        composition: LegendComposition,
        owner: AuthoredGuideOwner<'_>,
        owner_scope: LegendOwnerScope<'_, '_>,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<Self>> {
        if !groups
            .iter()
            .any(crate::guides::LegendGroup::has_native_reference)
        {
            return Self::authored_sections(groups, composition, owner, theme, labels, operation);
        }
        let mut resolver = reference::ReferenceResolver::new(
            baseline.map(AsRef::as_ref),
            owner,
            owner_scope,
            operation,
        )?;
        let mut plan = Vec::new();
        reserve_growth(&mut plan, groups.len())?;
        for group in groups {
            crate::operation::check()?;
            if let Some(native) = group.native_ref() {
                plan.push(PlannedGroup::Native(resolver.resolve(native)?));
            } else if let crate::guides::LegendBody::Entries(entries) = &group.body {
                if entries.iter().any(crate::guides::LegendEntry::is_native) {
                    let mut entry_targets = Vec::new();
                    reserve_growth(&mut entry_targets, entries.len())?;
                    for entry in entries.iter() {
                        if let Some(reference) = entry.native_ref() {
                            let target = resolver.resolve(reference)?;
                            if !matches!(target, reference::ResolvedReference::Member { .. }) {
                                return Err(Error::Data(
                                    "native legend entry reference must select a discrete member"
                                        .into(),
                                ));
                            }
                            entry_targets.push(Some(target));
                        } else {
                            entry_targets.push(None);
                        }
                    }
                    plan.push(PlannedGroup::AuthoredWithRefs(group, entry_targets));
                } else {
                    plan.push(PlannedGroup::Authored(group));
                }
            } else {
                plan.push(PlannedGroup::Authored(group));
            }
        }
        let mut sections = Vec::new();
        reserve_growth(&mut sections, groups.len())?;
        let mut counts = GuideCounts::default();
        for item in plan {
            crate::operation::check()?;
            let section_ordinal = count(sections.len())?;
            match item {
                PlannedGroup::Native(reference::ResolvedReference::Section(index)) => {
                    add_section_counts(&mut counts, resolver.baseline_section(index))?;
                    let section = resolver.section(index)?;
                    reserve_growth(&mut sections, 1)?;
                    sections.push(section);
                }
                PlannedGroup::Native(reference::ResolvedReference::Member { section, entry }) => {
                    let (display_title, orientation) = {
                        let baseline_section = resolver.baseline_section(section);
                        (
                            baseline_section.display_title.clone(),
                            baseline_section.orientation,
                        )
                    };
                    add_member_section_counts(
                        &mut counts,
                        resolver.baseline_section(section),
                        entry,
                    )?;
                    let mut member = resolver.entry(section, entry)?;
                    member.identity = GuideEntryIdentity::Authored(0);
                    let mut entries = Vec::new();
                    reserve_growth(&mut entries, 1)?;
                    entries.push(member);
                    let section = PreparedGuideSection {
                        identity: GuideSectionIdentity::Authored(section_ordinal),
                        display_title,
                        orientation,
                        body: GuideSectionBody::Symbols(shared_slice(entries)?),
                    };
                    reserve_growth(&mut sections, 1)?;
                    sections.push(section);
                }
                PlannedGroup::Authored(group) => Self::push_authored_group(
                    &mut sections,
                    &mut counts,
                    group,
                    owner,
                    theme,
                    labels,
                    operation,
                    None,
                )?,
                PlannedGroup::AuthoredWithRefs(group, entry_targets) => {
                    let mut resolution = AuthoredResolution {
                        resolver: &mut resolver,
                        entries: &entry_targets,
                    };
                    Self::push_authored_group(
                        &mut sections,
                        &mut counts,
                        group,
                        owner,
                        theme,
                        labels,
                        operation,
                        Some(&mut resolution),
                    )?;
                }
            }
        }
        crate::data::source::source_arc(Self {
            composition,
            counts,
            sections: shared_slice(sections)?,
        })
    }

    /// Apply a Plot's declarative [`LegendContent`](crate::guides::LegendContent)
    /// around an optional automatic baseline, preserving the zero-cost path when
    /// `Auto`.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "one preparation boundary owns baseline finalization, theme, labels and owner identity"
    )]
    pub(crate) fn apply_content(
        baseline: Option<Arc<Self>>,
        content: &crate::guides::LegendContent,
        composition: LegendComposition,
        owner: AuthoredGuideOwner<'_>,
        owner_scope: LegendOwnerScope<'_, '_>,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
        finalize_alpha: bool,
    ) -> Result<Option<Arc<Self>>> {
        if content.is_auto() {
            return if finalize_alpha {
                Self::finalize_shared_alpha(baseline, operation, owner.canvas_occurrence)
            } else {
                Ok(baseline)
            };
        }
        if let Some(groups) = content.replace_groups() {
            return Self::replace_sections(
                baseline.as_ref(),
                groups,
                composition,
                owner,
                owner_scope,
                theme,
                labels,
                operation,
            )
            .map(Some);
        }
        let prepend = content.prepend_groups();
        let append = content.append_groups();
        let edits = content.edits();
        if !edits.is_empty() {
            // Reference and conflict validation precedes every selected
            // formatter, including authored prepend/append groups.
            let plan =
                edit::EditPlan::new(baseline.as_ref(), edits, owner, owner_scope, operation)?;
            let total = prepend
                .len()
                .checked_add(plan.section_count())
                .and_then(|n| n.checked_add(append.len()))
                .ok_or_else(|| Error::Render("discrete guide storage overflow".into()))?;
            let mut sections = Vec::new();
            reserve_growth(&mut sections, total)?;
            let mut counts = GuideCounts::default();
            for group in prepend {
                Self::push_authored_group(
                    &mut sections,
                    &mut counts,
                    group,
                    owner,
                    theme,
                    labels,
                    operation,
                    None,
                )?;
            }
            plan.emit(theme, labels, &mut sections, &mut counts)?;
            for group in append {
                Self::push_authored_group(
                    &mut sections,
                    &mut counts,
                    group,
                    owner,
                    theme,
                    labels,
                    operation,
                    None,
                )?;
            }
            if sections.is_empty() {
                return Ok(None);
            }
            return crate::data::source::source_arc(Self {
                composition,
                counts,
                sections: shared_slice(sections)?,
            })
            .map(Some);
        }
        let baseline_len = baseline.as_ref().map_or(0, |base| base.sections.len());
        let total = prepend
            .len()
            .checked_add(baseline_len)
            .and_then(|n| n.checked_add(append.len()))
            .ok_or_else(|| Error::Render("discrete guide storage overflow".into()))?;
        let mut sections = Vec::new();
        reserve_growth(&mut sections, total)?;
        let mut counts = GuideCounts::default();
        for group in prepend {
            Self::push_authored_group(
                &mut sections,
                &mut counts,
                group,
                owner,
                theme,
                labels,
                operation,
                None,
            )?;
        }
        if let Some(base) = baseline {
            add_counts(&mut counts, base.counts)?;
            let base = if finalize_alpha {
                Self::finalize_shared_alpha(Some(base), operation, owner.canvas_occurrence)?
                    .expect("nonempty baseline guide")
            } else {
                base
            };
            sections.extend(base.sections.iter().cloned());
        }
        for group in append {
            Self::push_authored_group(
                &mut sections,
                &mut counts,
                group,
                owner,
                theme,
                labels,
                operation,
                None,
            )?;
        }
        crate::data::source::source_arc(Self {
            composition,
            counts,
            sections: shared_slice(sections)?,
        })
        .map(Some)
    }

    /// Compose a Canvas Shared guide from Canvas-level and participating Plot-level
    /// [`LegendContent`](crate::guides::LegendContent) declarations around the
    /// merged automatic baseline in canonical order.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "Shared composition keeps Canvas and per-Plot owners, themes, labels and baseline together"
    )]
    pub(crate) fn compose_shared(
        merged: Option<Arc<Self>>,
        canvas_content: &crate::guides::LegendContent,
        plot_prepend: &[SharedPlotLegendGroups<'_>],
        plot_append: &[SharedPlotLegendGroups<'_>],
        composition: LegendComposition,
        owner_scope: LegendOwnerScope<'_, '_>,
        canvas_occurrence: Option<usize>,
        canvas_theme: &crate::theme::ResolvedTheme,
        canvas_labels: Option<&crate::formatting::Labels>,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Option<Arc<Self>>> {
        let owner = AuthoredGuideOwner::shared(canvas_occurrence);
        if let Some(groups) = canvas_content.replace_groups() {
            return Self::replace_sections(
                merged.as_ref(),
                groups,
                composition,
                owner,
                owner_scope,
                canvas_theme,
                canvas_labels,
                operation,
            )
            .map(Some);
        }
        if canvas_content.is_auto() && plot_prepend.is_empty() && plot_append.is_empty() {
            return Self::finalize_shared_alpha(merged, operation, canvas_occurrence);
        }
        let edits = canvas_content.edits();
        let plan = if edits.is_empty() {
            None
        } else {
            // Canvas edits alone target the merged automatic baseline, and all
            // references/conflicts validate before any selected formatter runs.
            Some(edit::EditPlan::new(
                merged.as_ref(),
                edits,
                owner,
                owner_scope,
                operation,
            )?)
        };
        let child_groups =
            plot_prepend
                .iter()
                .chain(plot_append)
                .try_fold(0_usize, |total, plot| {
                    total
                        .checked_add(plot.groups.len())
                        .ok_or_else(|| Error::Render("discrete guide storage overflow".into()))
                })?;
        let baseline_sections = plan.as_ref().map_or_else(
            || merged.as_ref().map_or(0, |base| base.sections.len()),
            edit::EditPlan::section_count,
        );
        let total = [
            canvas_content.prepend_groups().len(),
            child_groups,
            baseline_sections,
            canvas_content.append_groups().len(),
        ]
        .into_iter()
        .try_fold(0_usize, |total, len| {
            total
                .checked_add(len)
                .ok_or_else(|| Error::Render("discrete guide storage overflow".into()))
        })?;
        let mut sections = Vec::new();
        reserve_growth(&mut sections, total)?;
        let mut counts = GuideCounts::default();
        for group in canvas_content.prepend_groups() {
            Self::push_authored_group(
                &mut sections,
                &mut counts,
                group,
                owner,
                canvas_theme,
                canvas_labels,
                operation,
                None,
            )?;
        }
        for plot in plot_prepend {
            for group in plot.groups {
                Self::push_authored_group(
                    &mut sections,
                    &mut counts,
                    group,
                    owner,
                    plot.theme,
                    Some(plot.labels),
                    operation,
                    None,
                )?;
            }
        }
        if let Some(plan) = plan {
            plan.emit(canvas_theme, canvas_labels, &mut sections, &mut counts)?;
        } else if let Some(base) = merged {
            add_counts(&mut counts, base.counts)?;
            let base = Self::finalize_shared_alpha(Some(base), operation, canvas_occurrence)?
                .expect("nonempty merged guide");
            sections.extend(base.sections.iter().cloned());
        }
        for plot in plot_append {
            for group in plot.groups {
                Self::push_authored_group(
                    &mut sections,
                    &mut counts,
                    group,
                    owner,
                    plot.theme,
                    Some(plot.labels),
                    operation,
                    None,
                )?;
            }
        }
        for group in canvas_content.append_groups() {
            Self::push_authored_group(
                &mut sections,
                &mut counts,
                group,
                owner,
                canvas_theme,
                canvas_labels,
                operation,
                None,
            )?;
        }
        if sections.is_empty() {
            return Ok(None);
        }
        crate::data::source::source_arc(Self {
            composition,
            counts,
            sections: shared_slice(sections)?,
        })
        .map(Some)
    }

    /// A single standalone authored symbol without frame chrome, title or label text.
    pub(crate) fn authored_symbol(
        symbol: &crate::guides::LegendSymbol,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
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
        let ordered = Self::resolve_symbol_parts(symbol, theme, &mut counts, operation)?;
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
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Arc<[super::Glyph]>> {
        use super::Glyph;
        let parts = crate::data::source::collect_source(symbol.0.iter().map(|part| {
            let glyph = Glyph::resolve(part, theme, Some(operation))?;
            let counter = match &glyph {
                Glyph::Point(_) => &mut counts.points,
                Glyph::Line(_) => &mut counts.lines,
                Glyph::Fill(_) => &mut counts.fills,
                Glyph::Image(_) => &mut counts.images,
                Glyph::Build(_) => &mut counts.builds,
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
        operation: &crate::font::canonical::OperationContext,
        mut resolution: Option<&mut AuthoredResolution<'_, '_, '_>>,
    ) -> Result<GuideSectionBody> {
        use crate::guides::LegendEntryContent;
        let mut prepared = Vec::new();
        reserve_growth(&mut prepared, entries.len())?;
        for (ordinal, entry) in entries.iter().enumerate() {
            crate::operation::check()?;
            match &entry.content {
                LegendEntryContent::Authored { label, symbol } => {
                    let ordered = Self::resolve_symbol_parts(symbol, theme, counts, operation)?;
                    prepared.push(PreparedGuideEntry {
                        identity: GuideEntryIdentity::Authored(count(ordinal)?),
                        display_label: Arc::clone(label),
                        key: ResolvedGuideKey {
                            ordered,
                            ..ResolvedGuideKey::default()
                        },
                        sources: Arc::default(),
                    });
                }
                LegendEntryContent::Native(_) => {
                    let Some(resolution) = resolution.as_deref_mut() else {
                        return Err(Error::Data(
                            "native legend entry references require LegendContent::replace with an available automatic baseline"
                                .into(),
                        ));
                    };
                    let Some(reference::ResolvedReference::Member { section, entry }) =
                        resolution.entries.get(ordinal).copied().flatten()
                    else {
                        return Err(Error::Data(
                            "native legend entry reference must select a discrete member".into(),
                        ));
                    };
                    add_entry_counts(
                        counts,
                        resolution
                            .resolver
                            .baseline_section(section)
                            .entries()
                            .get(entry)
                            .ok_or_else(|| {
                                Error::Render("legend reference member is missing".into())
                            })?,
                    )?;
                    let mut prepared_entry = resolution.resolver.entry(section, entry)?;
                    prepared_entry.identity = GuideEntryIdentity::Authored(count(ordinal)?);
                    prepared.push(prepared_entry);
                }
            }
        }
        Ok(GuideSectionBody::Symbols(shared_slice(prepared)?))
    }

    /// A shared alpha guide first merges its complete declarations and
    /// formats the final numeric set once, under the actual shared owner.
    pub(crate) fn finalize_shared_alpha(
        guide: Option<Arc<Self>>,
        operation: &crate::font::canonical::OperationContext,
        canvas_occurrence: Option<usize>,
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
                Arc::make_mut(alpha).materialize_shared(operation, identity, canvas_occurrence)?;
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
            None,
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
    /// Copy the final resolved guide without retaining formatter or build callbacks.
    pub(crate) fn detached(&self) -> Result<Arc<Self>> {
        let sections = crate::data::source::collect_source(self.sections.iter().map(|section| {
            crate::operation::checkpoint()?;
            section.detached()
        }))?;
        crate::data::source::source_arc(Self {
            composition: self.composition,
            counts: self.counts,
            sections: shared_slice(sections)?,
        })
    }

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

#[test]
fn legend_content_overflow_includes_preceding_sections_before_formatting() -> Result<()> {
    use crate::guides::{LegendContent, LegendGroup, LegendSymbol};
    use crate::scales::AlphaMapping;

    let theme = crate::Theme::publication().resolve()?;
    let op = crate::font::canonical::OperationContext::new();
    let baseline = Arc::new(PreparedGuide {
        composition: LegendComposition::Combined,
        counts: GuideCounts {
            sections: 1,
            entries: 1,
            fills: u32::MAX - 2,
            ..GuideCounts::default()
        },
        sections: Arc::default(),
    });
    let alpha = LegendGroup::alpha(
        AlphaMapping::Linear {
            domain: [0., 1.],
            range: [0.2, 1.0],
        },
        LegendSymbol::fill(crate::Color::rgb(10, 20, 30)),
    )?
    .examples([0., 0.5, 1.])?
    .format(
        crate::NumericFormat::default()
            .set_function(|_| panic!("formatter must not run when preceding sections overflow")),
    );
    let content = LegendContent::append(alpha)?;
    let err = PreparedGuide::apply_content(
        Some(baseline),
        &content,
        LegendComposition::Combined,
        AuthoredGuideOwner::shared(None),
        LegendOwnerScope::Facets { panels: &[] },
        &theme,
        None,
        &op,
        false,
    );
    assert!(err.is_err());
    Ok(())
}
