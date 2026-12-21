//! Logical reading order and ownership of the accepted native page.
//! Identifiers are local to a single report. Each placement receives a
//! separate subtree even if the same frozen source is used more than once.
pub(crate) mod capture;
mod freeze;
mod summary;
pub use summary::{AccessibilityStatistic, AccessibilitySummary};

use crate::{
    coordinates::AxisRef,
    elements::LayerSlot,
    layout::{PaintBatchRef, PanelPath},
    Output,
};
use std::sync::Arc;

/// The accepted purpose of a node, independent of its paint and styling.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[non_exhaustive]
pub enum AccessibilityRole {
    /// A native root or a placed occurrence of one.
    Figure,
    /// A real panel in the accepted layout.
    Panel,
    /// Visible title of the figure or panel.
    Heading,
    /// Subtitle.
    Subtitle,
    /// Caption.
    Caption,
    /// Facet strip, panel tag or layout header.
    Header,
    /// A scientific axis.
    Axis,
    /// Axis title.
    AxisTitle,
    /// Major or minor tick label.
    Tick,
    /// Legend or continuous guide.
    Guide,
    /// Guide title.
    GuideTitle,
    /// Guide key or numeric label.
    GuideEntry,
    /// Scale explanation, unit or time context.
    Explanation,
    /// A scientific layer; individual data records are not expanded.
    Series,
    /// A separately mounted scientific layer.
    Overlay,
    /// Annotation or significance mark.
    Annotation,
    /// Other logical text, including the body of a text panel.
    Text,
    /// Fixed image with no native child tree.
    Image,
    /// Native table.
    Table,
    /// Column header of a native table.
    ColumnHeader,
    /// Row header of a native table.
    RowHeader,
    /// Body cell of a native table.
    Cell,
}

impl AccessibilityRole {
    /// Stable lowercase role identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Figure => "figure",
            Self::Panel => "panel",
            Self::Heading => "heading",
            Self::Subtitle => "subtitle",
            Self::Caption => "caption",
            Self::Header => "header",
            Self::Axis => "axis",
            Self::AxisTitle => "axis_title",
            Self::Tick => "tick",
            Self::Guide => "guide",
            Self::GuideTitle => "guide_title",
            Self::GuideEntry => "guide_entry",
            Self::Explanation => "explanation",
            Self::Series => "series",
            Self::Overlay => "overlay",
            Self::Annotation => "annotation",
            Self::Text => "text",
            Self::Image => "image",
            Self::Table => "table",
            Self::ColumnHeader => "column_header",
            Self::RowHeader => "row_header",
            Self::Cell => "cell",
        }
    }
}

/// Reason that an occurrence has no complete logical reading of its own.
/// An enclosing author description may still cover this occurrence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AccessibilityIssue {
    /// An image asset has no author-provided description.
    UnlabelledImage,
    /// A formula graphic lacks a description on it or its containing text.
    UnlabelledFormula,
    /// An explicit author description is empty.
    EmptyDescription,
}

/// One occurrence in a frozen semantic tree. Follow `children` for reading
/// order; numeric indices are identities, not paint or reading positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityNode {
    index: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    role: AccessibilityRole,
    panel: PanelPath,
    batch: Option<PaintBatchRef>,
    layer: Option<LayerSlot>,
    axis: Option<AxisRef>,
    guide: Option<usize>,
    scale: Option<Arc<crate::scales::ScaleRef>>,
    label: Option<Arc<str>>,
    alt: Option<Arc<str>>,
    issue: Option<AccessibilityIssue>,
    placement: Option<usize>,
    markers: usize,
    summaries: Vec<AccessibilitySummary>,
    row: Option<usize>,
    column: Option<usize>,
    span: [usize; 2],
}

impl AccessibilityNode {
    /// Zero-based index in the owning report.
    pub fn index(&self) -> usize {
        self.index
    }
    /// Parent node, absent only for the report root.
    pub fn parent(&self) -> Option<usize> {
        self.parent
    }
    /// Child indices in logical reading order.
    pub fn children(&self) -> &[usize] {
        &self.children
    }
    /// Purpose of this occurrence.
    pub fn role(&self) -> AccessibilityRole {
        self.role
    }
    /// Canonical panel address local to the nearest figure occurrence.
    pub fn panel(&self) -> &PanelPath {
        &self.panel
    }
    /// Actual closed paint owner, when this occurrence belongs to one batch.
    pub fn batch(&self) -> Option<&PaintBatchRef> {
        self.batch.as_ref()
    }
    /// Actual source layer slot when there is a single owner.
    pub fn layer(&self) -> Option<LayerSlot> {
        self.layer
    }
    /// Actual axis identity when supplied by the selected text owner.
    pub fn axis(&self) -> Option<&AxisRef> {
        self.axis.as_ref()
    }
    /// Ordered section index of a local or shared guide, if applicable.
    pub fn guide_section(&self) -> Option<usize> {
        self.guide
    }

    /// Actual panel, layer, channel and optional component of a scale guide.
    pub fn scale(&self) -> Option<&crate::scales::ScaleRef> {
        self.scale.as_deref()
    }

    /// Logical text, including the full original of an abbreviated view.
    /// For a figure or panel this is its own reachable heading, if any.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
    /// Author's alternative description, kept separate from the title.
    pub fn alt_text(&self) -> Option<&str> {
        self.alt.as_deref()
    }
    /// A known gap in this node's own semantics.
    pub fn issue(&self) -> Option<AccessibilityIssue> {
        self.issue
    }
    /// Zero-based composition placement ordinal, local to its parent figure.
    pub fn placement(&self) -> Option<usize> {
        self.placement
    }
    /// Number of scatter markers represented in aggregate at this node.
    /// This is a count of submitted markers, never an inferred source row count.
    pub fn omitted_markers(&self) -> usize {
        self.markers
    }
    /// Actual result domains requested at preparation time. Ordinary rendering
    /// does not compute additional statistics or retain source records.
    pub fn summaries(&self) -> &[AccessibilitySummary] {
        &self.summaries
    }

    /// Zero-based table row anchor, if applicable.
    pub fn row(&self) -> Option<usize> {
        self.row
    }
    /// Zero-based table column anchor, if applicable.
    pub fn column(&self) -> Option<usize> {
        self.column
    }
    /// Row and column spans of a table cell or header.
    pub fn span(&self) -> [usize; 2] {
        self.span
    }
}

/// Immutable semantics shared by an output and its publication pages.
/// The report is independent of device options, fonts and raster density.
#[derive(Clone, Debug)]
pub struct AccessibilityReport(Arc<Tree>);

#[derive(Debug)]
struct Tree {
    nodes: Vec<AccessibilityNode>,
    // (table occurrence, header role, covered position) -> header occurrence.
    headers: std::collections::HashMap<(usize, AccessibilityRole, usize), usize>,
    commands: [Vec<Option<usize>>; 4],
    placements: Vec<Option<usize>>,
    image_base: Option<usize>,
}

impl AccessibilityReport {
    /// The whole figure, always at index zero.
    pub fn root(&self) -> &AccessibilityNode {
        &self.0.nodes[0]
    }
    /// Every occurrence, indexed by `AccessibilityNode::index`.
    pub fn nodes(&self) -> &[AccessibilityNode] {
        &self.0.nodes
    }
    /// Look up a node by its stable page-local index.
    pub fn node(&self, index: usize) -> Option<&AccessibilityNode> {
        self.0.nodes.get(index)
    }
    /// Actual header indices covering any row or column of this body cell,
    /// including spans. Other nodes and unknown indices have no headers.
    pub fn cell_headers(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let cell = self
            .node(index)
            .filter(|n| n.role == AccessibilityRole::Cell);
        cell.into_iter().flat_map(move |cell| {
            let columns = (cell.column, AccessibilityRole::ColumnHeader, cell.span[1]);
            let rows = (cell.row, AccessibilityRole::RowHeader, cell.span[0]);
            [columns, rows]
                .into_iter()
                .flat_map(move |(anchor, role, span)| {
                    let mut previous = None;
                    cell.parent
                        .zip(anchor)
                        .into_iter()
                        .flat_map(move |(table, start)| {
                            (start..start + span).filter_map(move |at| {
                                let &id = self.0.headers.get(&(table, role, at))?;
                                (previous.replace(id) != Some(id)).then_some(id)
                            })
                        })
                })
        })
    }

    /// Whether any reachable label or author description has readable content.
    pub fn has_text(&self) -> bool {
        self.nodes().iter().any(|n| {
            [n.label(), n.alt_text()]
                .into_iter()
                .flatten()
                .any(|s| !s.trim().is_empty())
        })
    }
    pub(super) fn command(&self, buffer: usize, index: usize) -> Option<usize> {
        self.0.commands[buffer][index]
    }
    pub(super) fn placement(&self, index: usize) -> Option<usize> {
        self.0.placements[index]
    }
    pub(super) fn image_base(&self) -> Option<usize> {
        self.0.image_base
    }
}

impl Output {
    /// Read the same semantic tree as the accepted page without rendering again.
    pub fn accessibility(&self) -> &AccessibilityReport {
        &self.scene().accessibility
    }
}
