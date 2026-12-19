//! Identity of selected text in an accepted native scene.

use crate::coordinates::AxisRef;
use crate::elements::{ElementRef, LayerSlot};
use crate::guides::GuideTextRole;
use crate::layout::{LayoutRole, PanelPath};
use crate::render::primitives::CanonicalPlannedText;
use crate::scales::{ScaleChannel, ScaleRef};
use crate::{Error, Result};

/// An actual native declaration or a layout slot in an [`Output`](crate::Output).
///
/// Layout slots select the root by default. Use [`Output::text_metrics_in`](crate::Output::text_metrics_in)
/// for the slot of a specific owner.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextTarget {
    /// The selected Plot or Canvas title.
    Title,
    /// The selected Plot or Canvas subtitle.
    Subtitle,
    /// The selected Plot or Canvas caption.
    Caption,
    /// A Canvas column header by zero-based starting column.
    ColumnHeader(usize),
    /// A Canvas row header by zero-based starting row.
    RowHeader(usize),
    /// A Canvas row title by zero-based row.
    RowTitle(usize),
    /// The title of the selected TextPanel.
    TextPanelTitle,
    /// The body of the selected TextPanel.
    TextPanelBody,
    /// A facet cell's actual strip block, by layout-report ordinal.
    FacetStrip(usize),
    /// Outer Matrix measurement title, including cells with their own child axes.
    MatrixVariableTitle(AxisRef),
    /// Major label on the outer Matrix measurement ruler.
    MatrixVariableTick(AxisRef, usize),
    /// Common numeric explanation on the outer Matrix measurement ruler.
    MatrixVariableExplanation(AxisRef),
    /// The selected scientific axis title.
    AxisTitle(AxisRef),
    /// A major tick's label, by source index on its axis.
    TickLabel(AxisRef, usize),
    /// A minor tick's label, by index in the selected minor set.
    MinorTickLabel(AxisRef, usize),
    /// The selected major numeric set's common explanation.
    AxisExplanation(AxisRef),
    /// The selected minor numeric set's common explanation.
    MinorTickExplanation(AxisRef),
    /// The context note of a generated time axis.
    TimeContext(AxisRef),
    /// An ordered guide section's title (index zero), entry or numeric label.
    Guide(usize, GuideTextRole, usize),
    /// The separate common numeric explanation of a guide section.
    GuideExplanation(usize),
    /// The missing-value key of a continuous color section.
    GuideMissing(usize),
    /// A panel channel guide's title (index zero), category or numeric label.
    Scale(ScaleRef, GuideTextRole, usize),
    /// A common explanation for one channel or component.
    ScaleExplanation(ScaleRef),
    /// The combined color key's formula, at the whole scale.
    ScaleCombination(ScaleRef),
    /// An authored PlotTextAnnotation by declaration index.
    PanelAnnotation(usize),
    /// The selected cell, estimate or total labels' common numeric block.
    ValueExplanation,
    /// An actual text declaration or its unique owning layer, optionally
    /// narrowed to an original member and panel occurrence.
    Element(ElementRef),
}

impl From<ElementRef> for TextTarget {
    fn from(reference: ElementRef) -> Self {
        Self::Element(reference)
    }
}

impl From<&ElementRef> for TextTarget {
    fn from(reference: &ElementRef) -> Self {
        Self::Element(reference.clone())
    }
}

impl TextTarget {
    /// The selected Plot or Canvas title, including a faceted Plot's own title.
    #[must_use]
    pub const fn title() -> Self {
        Self::Title
    }

    /// The selected Plot or Canvas subtitle.
    #[must_use]
    pub const fn subtitle() -> Self {
        Self::Subtitle
    }

    /// The selected Plot or Canvas caption.
    #[must_use]
    pub const fn caption() -> Self {
        Self::Caption
    }

    /// Select a facet strip at its cell. Single and combined strips use
    /// index 0. A split grid strip has row 0 and column 1, even if hidden.
    #[must_use]
    pub const fn facet_strip(index: usize) -> Self {
        Self::FacetStrip(index)
    }

    /// The effective title of the axis at the selected owner. Shared
    /// facet titles belong to the root; a local title belongs to its cell.
    /// In a matrix, select X in a bottom cell for the column variable,
    /// or Y in a leftmost cell for the row variable.
    #[must_use]
    pub const fn axis_title(axis: AxisRef) -> Self {
        Self::AxisTitle(axis)
    }

    /// Select a major tick label by its zero-based original input index
    /// or index in the accepted generated set. Empty labels leave gaps;
    /// axis reversal and visibility never renumber the positions.
    #[must_use]
    pub const fn tick_label(axis: AxisRef, index: usize) -> Self {
        Self::TickLabel(axis, index)
    }

    /// Select a minor tick label by zero-based index in the axis's own
    /// generated minor set, independent of major labels.
    #[must_use]
    pub const fn minor_tick_label(axis: AxisRef, index: usize) -> Self {
        Self::MinorTickLabel(axis, index)
    }

    /// The common numeric explanation of the selected major tick set.
    #[must_use]
    pub const fn axis_explanation(axis: AxisRef) -> Self {
        Self::AxisExplanation(axis)
    }

    /// The common numeric explanation of the selected minor tick set.
    #[must_use]
    pub const fn minor_tick_explanation(axis: AxisRef) -> Self {
        Self::MinorTickExplanation(axis)
    }

    /// The separate context note of the selected generated time labels.
    #[must_use]
    pub const fn time_context(axis: AxisRef) -> Self {
        Self::TimeContext(axis)
    }

    /// Title of a zero-based section in the consuming legend, after
    /// composition and shared union. A shared legend belongs to the root;
    /// an explicit destination and its source select the same frozen text.
    #[must_use]
    pub const fn guide_title(section: usize) -> Self {
        Self::Guide(section, GuideTextRole::Title, 0)
    }

    /// A discrete key (including series, supplemental and alpha keys).
    /// The zero-based entry is local to the final section, before visibility
    /// and flow. Several sources may contribute to the same key.
    #[must_use]
    pub const fn guide_entry(section: usize, entry: usize) -> Self {
        Self::Guide(section, GuideTextRole::Entry, entry)
    }

    /// A continuous color label by zero-based index in the final numeric set.
    #[must_use]
    pub const fn guide_number(section: usize, index: usize) -> Self {
        Self::Guide(section, GuideTextRole::Number, index)
    }

    /// The continuous color or alpha section's separate common explanation.
    #[must_use]
    pub const fn guide_explanation(section: usize) -> Self {
        Self::GuideExplanation(section)
    }

    /// The separate missing-value key of a continuous color section.
    #[must_use]
    pub const fn guide_missing(section: usize) -> Self {
        Self::GuideMissing(section)
    }

    /// Title of a panel channel guide. Use the emitting layer, concrete
    /// channel and, for component color keys, the component's own ScaleRef.
    /// The reference includes its panel; `text_metrics_in` must agree.
    #[must_use]
    pub const fn scale_title(scale: ScaleRef) -> Self {
        Self::Scale(scale, GuideTextRole::Title, 0)
    }

    /// Category label by zero-based index in the resolved channel domain.
    #[must_use]
    pub const fn scale_entry(scale: ScaleRef, index: usize) -> Self {
        Self::Scale(scale, GuideTextRole::Entry, index)
    }

    /// Label by zero-based index in this channel's representative set.
    #[must_use]
    pub const fn scale_number(scale: ScaleRef, index: usize) -> Self {
        Self::Scale(scale, GuideTextRole::Number, index)
    }

    /// Common numeric explanation for this channel or component.
    #[must_use]
    pub const fn scale_explanation(scale: ScaleRef) -> Self {
        Self::ScaleExplanation(scale)
    }

    /// The mode or formula of a combined color scale, without a component.
    #[must_use]
    pub const fn scale_combination(scale: ScaleRef) -> Self {
        Self::ScaleCombination(scale)
    }

    /// A PlotTextAnnotation in original zero-based declaration order.
    /// A figure-relative position does not change the declaring panel.
    #[must_use]
    pub const fn panel_annotation(index: usize) -> Self {
        Self::PanelAnnotation(index)
    }

    /// The panel's common numeric explanation for Heatmap values,
    /// Coefficient estimates or Waterfall totals.
    #[must_use]
    pub const fn value_explanation() -> Self {
        Self::ValueExplanation
    }

    /// Select by zero-based starting column, as in
    /// [`Canvas::get_column_header`](crate::Canvas::get_column_header).
    #[must_use]
    pub const fn column_header(start_column: usize) -> Self {
        Self::ColumnHeader(start_column)
    }

    /// Select by zero-based starting row, as in
    /// [`Canvas::get_row_header`](crate::Canvas::get_row_header).
    #[must_use]
    pub const fn row_header(start_row: usize) -> Self {
        Self::RowHeader(start_row)
    }

    /// Select by zero-based row, as in
    /// [`Canvas::get_row_title`](crate::Canvas::get_row_title).
    #[must_use]
    pub const fn row_title(row: usize) -> Self {
        Self::RowTitle(row)
    }

    /// The title at a [`TextPanel`](crate::layout::TextPanel) anchor.
    /// Absent when a [`crate::Text`] was placed directly.
    #[must_use]
    pub const fn text_panel_title() -> Self {
        Self::TextPanelTitle
    }

    /// The body of a [`TextPanel`](crate::layout::TextPanel) or a directly placed [`crate::Text`].
    #[must_use]
    pub const fn text_panel_body() -> Self {
        Self::TextPanelBody
    }
}

pub(crate) const HEADINGS: [LayoutRole; 3] =
    [LayoutRole::Title, LayoutRole::Subtitle, LayoutRole::Caption];

/// Shared by the measured op and its declaration/member spans. Filled only
/// by the final native capture, never by geometry probes or frozen replay.
pub(crate) type TextCapture = std::sync::OnceLock<CanonicalPlannedText>;

#[derive(Clone)]
pub(crate) enum SelectedText {
    Hidden(f64),
    Placed(CanonicalPlannedText),
}

pub(crate) struct TextOccurrence<'a> {
    pub(crate) viewport: Option<crate::composition::ClippedView>,
    pub(crate) selected: SelectedText,
    pub(crate) scopes: Vec<&'a crate::elements::drawn_store::ScopeKind>,
}

impl TextOccurrence<'_> {
    pub(crate) fn new(selected: SelectedText) -> Self {
        Self {
            selected,
            viewport: None,
            scopes: Vec::new(),
        }
    }
}

/// Decorations use their role and public anchor (zero for singleton prose).
/// TextPanel rows are distinct slots within one layout node. Ownership
/// comes from the open paint batch, even for empty paint.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LayoutTextSlot {
    Axis(AxisRef, AxisText),
    MatrixVariable(AxisRef, AxisText),
    Guide(usize, GuideText),
    Scale(ScaleGuide, GuideText),
    Decoration(LayoutRole, usize),
    PanelAnnotation(usize),
    ValueExplanation,
    TextPanelTitle,
    TextPanelBody,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum GuideText {
    Label(GuideTextRole, usize),
    Explanation,
    Missing,
    Combination,
}

/// Panel comes from the final paint batch, not the numeric callback owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ScaleGuide {
    pub(crate) layer: LayerSlot,
    pub(crate) channel: ScaleChannel,
    pub(crate) component: Option<usize>,
}

impl ScaleGuide {
    pub(crate) fn new(layer: LayerSlot, channel: ScaleChannel) -> Self {
        Self {
            layer,
            channel,
            component: None,
        }
    }

    pub(crate) fn component(self, index: usize) -> Self {
        Self {
            component: Some(index),
            ..self
        }
    }

    pub(crate) fn title(self) -> LayoutTextSlot {
        LayoutTextSlot::Scale(self, GuideText::Label(GuideTextRole::Title, 0))
    }

    pub(crate) fn number(self, index: usize) -> LayoutTextSlot {
        LayoutTextSlot::Scale(self, GuideText::Label(GuideTextRole::Number, index))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum AxisText {
    Title,
    Tick(usize),
    MinorTick(usize),
    Explanation,
    MinorExplanation,
    TimeContext,
}

#[derive(Default)]
pub(crate) struct LayoutTexts {
    guide_views: std::collections::HashMap<PanelPath, crate::composition::ClippedView>,
    entries: std::collections::HashMap<(PanelPath, LayoutTextSlot), (SelectedText, Option<u32>)>,
    scopes: std::sync::Arc<[crate::elements::drawn_store::ScopeNode]>,
    guide_destinations: std::collections::HashMap<PanelPath, PanelPath>,
}

impl LayoutTexts {
    pub(crate) fn new(guide_destinations: std::collections::HashMap<PanelPath, PanelPath>) -> Self {
        Self {
            guide_destinations,
            ..Self::default()
        }
    }

    pub(crate) fn place_guide(
        &mut self,
        owner: &PanelPath,
        viewport: crate::composition::ClippedView,
    ) -> Result<()> {
        self.guide_views
            .try_reserve(1)
            .map_err(|error| Error::Render(format!("placed guide texts: {error}").into()))?;
        self.guide_views.insert(owner.clone(), viewport);
        Ok(())
    }

    pub(crate) fn set_scopes(
        &mut self,
        scopes: std::sync::Arc<[crate::elements::drawn_store::ScopeNode]>,
    ) {
        self.scopes = scopes;
    }

    /// The accepted placement and the captured command share the same
    /// immutable payload, including when two labels have identical content.
    pub(crate) fn placed_slots(
        &self,
    ) -> impl Iterator<Item = (&CanonicalPlannedText, &LayoutTextSlot)> {
        self.entries
            .iter()
            .filter_map(|((_, slot), (selected, _))| match selected {
                SelectedText::Placed(text) => Some((text, slot)),
                SelectedText::Hidden(_) => None,
            })
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn record(
        &mut self,
        owner: &PanelPath,
        slot: LayoutTextSlot,
        text: SelectedText,
        scope: Option<u32>,
    ) -> Result<()> {
        self.entries
            .try_reserve(1)
            .map_err(|error| Error::Render(format!("layout text reservation: {error}").into()))?;
        match self.entries.entry((owner.clone(), slot)) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert((text, scope));
                Ok(())
            }
            std::collections::hash_map::Entry::Occupied(entry) => Err(Error::Render(
                format!("duplicate layout text {:?} at {owner:?}", entry.key().1).into(),
            )),
        }
    }

    pub(crate) fn resolve(
        &self,
        owner: PanelPath,
        slot: LayoutTextSlot,
    ) -> Result<TextOccurrence<'_>> {
        // Only guide targets follow a route; all other text stays at its owner.
        let owner = if matches!(slot, LayoutTextSlot::Guide(..)) {
            self.guide_destinations
                .get(&owner)
                .cloned()
                .unwrap_or(owner)
        } else {
            owner
        };
        let key = (owner, slot);
        let (selected, mut head) = self
            .entries
            .get(&key)
            .or_else(|| {
                // Native cells have only outer variables. A mounted child's
                // own axis slots always take precedence at its path.
                let LayoutTextSlot::Axis(axis, role) = &key.1 else {
                    return None;
                };
                self.entries.get(&(
                    key.0.clone(),
                    LayoutTextSlot::MatrixVariable(axis.clone(), *role),
                ))
            })
            .cloned()
            .ok_or_else(|| {
                Error::Data(format!("layout text {:?} not found at {:?}", key.1, key.0).into())
            })?;
        let mut occurrence = TextOccurrence::new(selected);
        occurrence.viewport = self.guide_views.get(&key.0).copied();
        while let Some(id) = head {
            let node = self
                .scopes
                .get(id as usize)
                .ok_or_else(|| Error::Render("layout text scope node is missing".into()))?;
            crate::layout::fit::reserve_growth(
                &mut occurrence.scopes,
                1,
                "layout text scope chain",
            )?;
            occurrence.scopes.push(&node.kind);
            head = node.parent;
        }
        Ok(occurrence)
    }
}
