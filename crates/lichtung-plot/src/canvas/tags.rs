//! Assign identifiers to actual plot occurrences, independently of paint order.

use super::{Canvas, CanvasAnchor, CanvasNodeMeta, PreparedCanvasTopology, PreparedComposition};
use crate::{
    elements::{Element, ElementRole},
    layout::fit,
    orchestrator::registration::PlotRegistration,
    Error, Result,
};
use std::sync::Arc;

/// Horizontal traversal of each row of a grid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReadingDirection {
    /// Smaller column indices first.
    #[default]
    LeftToRight,
    /// Larger column indices first.
    RightToLeft,
}

/// How nested groups consume panel numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TagNesting {
    /// Continue the enclosing counter through child panels.
    #[default]
    Flatten,
    /// Start an independent counter in each child group.
    Restart,
}

/// Numeral system of a panel sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelTagKind {
    /// a, ..., z, aa, ...
    LowerAlpha,
    /// A, ..., Z, AA, ...
    UpperAlpha,
    /// Positive base-ten integers.
    Decimal,
    /// i through mmmcmxcix.
    LowerRoman,
    /// I through MMMCMXCIX.
    UpperRoman,
}

/// A one-based numbering rule with literal prefix and suffix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelTagSequence {
    kind: PanelTagKind,
    start: usize,
    prefix: Arc<str>,
    suffix: Arc<str>,
    direction: ReadingDirection,
    nested: TagNesting,
}

impl PanelTagSequence {
    pub(super) fn new(kind: PanelTagKind) -> Self {
        Self {
            kind,
            start: 1,
            prefix: Arc::default(),
            suffix: Arc::default(),
            direction: ReadingDirection::default(),
            nested: TagNesting::default(),
        }
    }
    /// Start with a, b, c.
    #[must_use]
    pub fn lower_alpha() -> Self {
        Self::new(PanelTagKind::LowerAlpha)
    }
    /// Start with A, B, C.
    #[must_use]
    pub fn upper_alpha() -> Self {
        Self::new(PanelTagKind::UpperAlpha)
    }
    /// Start with 1, 2, 3.
    #[must_use]
    pub fn decimal() -> Self {
        Self::new(PanelTagKind::Decimal)
    }
    /// Start with i, ii, iii.
    #[must_use]
    pub fn lower_roman() -> Self {
        Self::new(PanelTagKind::LowerRoman)
    }
    /// Start with I, II, III.
    #[must_use]
    pub fn upper_roman() -> Self {
        Self::new(PanelTagKind::UpperRoman)
    }
    /// Set the positive initial ordinal. Roman numerals end at 3999.
    pub fn start(mut self, value: usize) -> Result<Self> {
        self.validate(value)?;
        self.start = value;
        Ok(self)
    }
    /// Prepend literal text.
    #[must_use]
    pub fn prefix(mut self, value: impl Into<Arc<str>>) -> Self {
        self.prefix = value.into();
        self
    }
    /// Append literal text.
    #[must_use]
    pub fn suffix(mut self, value: impl Into<Arc<str>>) -> Self {
        self.suffix = value.into();
        self
    }
    /// Set horizontal reading order without moving panels.
    #[must_use]
    pub const fn direction(mut self, value: ReadingDirection) -> Self {
        self.direction = value;
        self
    }
    /// Choose counter ownership across nested groups.
    #[must_use]
    pub const fn nested(mut self, value: TagNesting) -> Self {
        self.nested = value;
        self
    }
    /// Numbering convention.
    pub const fn kind(&self) -> PanelTagKind {
        self.kind
    }
    /// First ordinal.
    pub const fn get_start(&self) -> usize {
        self.start
    }
    /// Literal prefix.
    pub fn get_prefix(&self) -> &str {
        &self.prefix
    }
    /// Literal suffix.
    pub fn get_suffix(&self) -> &str {
        &self.suffix
    }
    /// Horizontal reading order.
    pub const fn get_direction(&self) -> ReadingDirection {
        self.direction
    }
    /// Counter ownership.
    pub const fn get_nested(&self) -> TagNesting {
        self.nested
    }

    fn validate(&self, n: usize) -> Result<()> {
        if n == 0 {
            return Err(Error::Data("panel tag start must be positive".into()));
        }
        if n > 3999
            && matches!(
                self.kind,
                PanelTagKind::LowerRoman | PanelTagKind::UpperRoman
            )
        {
            return Err(Error::Data(
                format!("panel tag {n} exceeds the Roman numeral range 1..=3999").into(),
            ));
        }
        Ok(())
    }
    fn label(&self, mut n: usize) -> Result<crate::Text> {
        self.validate(n)?;
        let mut number = String::new();
        match self.kind {
            PanelTagKind::Decimal => number = n.to_string(),
            PanelTagKind::UpperAlpha | PanelTagKind::LowerAlpha => {
                while n != 0 {
                    n -= 1;
                    number.push(char::from(
                        b'A' + u8::try_from(n % 26).expect("alphabet digit"),
                    ));
                    n /= 26;
                }
                number = number.chars().rev().collect();
            }
            PanelTagKind::UpperRoman | PanelTagKind::LowerRoman => {
                for (value, digits) in [
                    (1000, "M"),
                    (900, "CM"),
                    (500, "D"),
                    (400, "CD"),
                    (100, "C"),
                    (90, "XC"),
                    (50, "L"),
                    (40, "XL"),
                    (10, "X"),
                    (9, "IX"),
                    (5, "V"),
                    (4, "IV"),
                    (1, "I"),
                ] {
                    while n >= value {
                        n -= value;
                        number.push_str(digits);
                    }
                }
            }
        }
        if matches!(
            self.kind,
            PanelTagKind::LowerAlpha | PanelTagKind::LowerRoman
        ) {
            number.make_ascii_lowercase();
        }
        let mut label = String::new();
        for part in [self.get_prefix(), &number, self.get_suffix()] {
            crate::data::source::reserve_source_string(&mut label, part.len())?;
            label.push_str(part);
        }
        Ok(label.into())
    }

    fn order(&self, row: usize, column: usize) -> (usize, usize) {
        (
            row,
            if self.direction == ReadingDirection::RightToLeft {
                usize::MAX - column
            } else {
                column
            },
        )
    }

    fn install(&self, plot: &mut PlotRegistration<'_>, count: &mut usize) -> Result<()> {
        let n = self
            .start
            .checked_add(*count)
            .ok_or_else(|| Error::Data("panel tag counter overflow".into()))?;
        *count += 1;
        let facet = plot.scope.numeric_owner.original_facet.as_ref();
        let explicit = plot
            .source
            .added_layers_spec()
            .iter()
            .filter_map(|e| e.as_authored())
            .any(|layer| {
                layer
                    .panel_annotation()
                    .is_some_and(|el| el.role() == ElementRole::PanelTag)
                    && layer.matches_destination(plot.source, facet, &plot.scope.local_panel_path())
            });
        if !explicit {
            plot.policy.auto_tag = Some(Box::new(Element::panel_annotation(
                crate::text::TextPosition::corner(crate::coordinates::DataAreaCorner::TopLeft),
                self.label(n)?,
                true,
            )));
        }
        Ok(())
    }
}

impl Canvas {
    /// Number occupied plot leaves when preparing the layout. Pass `None` to clear.
    #[must_use]
    pub fn auto_panel_tags(mut self, sequence: impl Into<Option<PanelTagSequence>>) -> Self {
        self.panel_tags = sequence.into().map(Arc::new);
        self
    }
    /// Local numbering rule before inheritance.
    pub fn get_auto_panel_tags(&self) -> Option<&PanelTagSequence> {
        self.panel_tags.as_deref()
    }
}

struct Visit<'a> {
    key: (usize, usize),
    level: usize,
    slot: usize,
    rule: Option<&'a PanelTagSequence>,
    counter: usize,
    child: Option<usize>,
}

fn enter<'a>(
    nodes: &'a [CanvasNodeMeta<'_>],
    topologies: &[PreparedCanvasTopology],
    level: usize,
    parent: Option<&Visit<'a>>,
    stack: &mut Vec<Visit<'a>>,
) -> Result<()> {
    let node = &nodes[level];
    let local = node.canvas.get_auto_panel_tags();
    let rule = local.or_else(|| parent.and_then(|p| p.rule));
    let counter = match parent {
        Some(p) if local.is_none() && rule.is_some_and(|r| r.nested == TagNesting::Flatten) => {
            p.counter
        }
        _ => level,
    };
    let start = stack.len();
    for (slot, anchor) in topologies[level].slots.iter().enumerate() {
        crate::operation::check()?;
        let child = node.children.get(slot).copied().flatten();
        if child.is_none()
            && (rule.is_none()
                || !matches!(
                    anchor,
                    Some(CanvasAnchor::Plot(_) | CanvasAnchor::Facets(_))
                ))
        {
            continue;
        }
        let key = match (rule, node.canvas.placements.grid_coord(slot)) {
            (Some(r), Some((row, col))) => r.order(row, col),
            _ => (usize::MAX, slot),
        };
        fit::reserve_growth(stack, 1, "panel tag traversal")?;
        stack.push(Visit {
            key,
            level,
            slot,
            rule,
            counter,
            child,
        });
    }
    stack[start..].sort_unstable_by_key(|v| std::cmp::Reverse(v.key));
    Ok(())
}

/// Registration is breadth first. This stack visits grid anchors in reading
/// order and then free panels in declaration order, descending before siblings.
pub(super) fn assign(
    nodes: &[CanvasNodeMeta<'_>],
    topologies: &[PreparedCanvasTopology],
    plots: &mut [PlotRegistration<'_>],
) -> Result<()> {
    if nodes.iter().all(|n| n.canvas.panel_tags.is_none()) {
        return Ok(());
    }
    let mut counts = Vec::new();
    fit::reserve(&mut counts, nodes.len(), "panel tag counters")?;
    counts.resize(nodes.len(), 0usize);
    let mut stack = Vec::new();
    enter(nodes, topologies, 0, None, &mut stack)?;
    while let Some(v) = stack.pop() {
        crate::operation::check()?;
        if let Some(child) = v.child {
            enter(nodes, topologies, child, Some(&v), &mut stack)?;
            continue;
        }
        let rule = v.rule.expect("selected sequence");
        match &topologies[v.level].slots[v.slot] {
            Some(CanvasAnchor::Plot(id)) => {
                rule.install(&mut plots[id.slot], &mut counts[v.counter])?;
            }
            Some(CanvasAnchor::Facets(content)) => {
                let PreparedComposition::Facets(grid) = content.as_ref() else {
                    unreachable!("row partition")
                };
                let mut producers = Vec::new();
                fit::reserve(&mut producers, grid.producers.len(), "facet tag order")?;
                producers.extend(grid.producers.iter());
                producers.sort_unstable_by_key(|(cell, _)| {
                    rule.order(cell.0 / grid.columns, cell.0 % grid.columns)
                });
                let mut local = 0;
                let count = if rule.nested == TagNesting::Restart {
                    &mut local
                } else {
                    &mut counts[v.counter]
                };
                for (_, id) in producers {
                    crate::operation::check()?;
                    rule.install(&mut plots[id.slot], count)?;
                }
            }
            _ => unreachable!("selected plot anchor"),
        }
    }
    Ok(())
}
