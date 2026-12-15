//! Declarative incremental edits over one unedited native legend baseline.

use std::sync::Arc;

use crate::guides::{LegendEntry, LegendEntryContent, LegendGroup, LegendRef, LegendSymbol};
use crate::{Error, Result, Text};

/// Original-baseline gap immediately before or after a native reference.
///
/// Adjacent `after(a)` and `before(b)` anchors denote the same original gap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendAnchor {
    reference: LegendRef,
    after: bool,
}

impl LegendAnchor {
    /// Place an inserted or moved item immediately before `reference`.
    #[must_use]
    pub fn before(reference: LegendRef) -> Self {
        Self {
            reference,
            after: false,
        }
    }

    /// Place an inserted or moved item immediately after `reference`.
    #[must_use]
    pub fn after(reference: LegendRef) -> Self {
        Self {
            reference,
            after: true,
        }
    }

    /// Borrow the anchor's original native reference.
    #[must_use]
    pub fn reference(&self) -> &LegendRef {
        &self.reference
    }

    /// Whether the anchor is before its reference.
    #[must_use]
    pub const fn is_before(&self) -> bool {
        !self.after
    }

    /// Whether the anchor is after its reference.
    #[must_use]
    pub const fn is_after(&self) -> bool {
        self.after
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.reference.validate()
    }

    pub(crate) const fn after_gap(&self) -> bool {
        self.after
    }
}

/// One inserted or replacement authored/native legend group or entry item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegendEditItem {
    /// A complete legend group section.
    Group(LegendGroup),
    /// One legend entry.
    Entry(LegendEntry),
}

impl LegendEditItem {
    /// Borrow the group item, if this is a group.
    #[must_use]
    pub fn as_group(&self) -> Option<&LegendGroup> {
        match self {
            Self::Group(group) => Some(group),
            Self::Entry(_) => None,
        }
    }

    /// Borrow the entry item, if this is an entry.
    #[must_use]
    pub fn as_entry(&self) -> Option<&LegendEntry> {
        match self {
            Self::Entry(entry) => Some(entry),
            Self::Group(_) => None,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        match self {
            Self::Group(group) => group.validate(),
            Self::Entry(entry) => validate_entry(entry),
        }
    }
}

fn validate_entry(entry: &LegendEntry) -> Result<()> {
    match &entry.content {
        LegendEntryContent::Authored { label, .. } => {
            label.validate_content("legend edit entry label")?;
            Ok(())
        }
        LegendEntryContent::Native(reference) => reference.validate_entry(),
    }
}

impl From<LegendGroup> for LegendEditItem {
    fn from(group: LegendGroup) -> Self {
        Self::Group(group)
    }
}

impl From<LegendEntry> for LegendEditItem {
    fn from(entry: LegendEntry) -> Self {
        Self::Entry(entry)
    }
}

impl From<LegendRef> for LegendEditItem {
    fn from(reference: LegendRef) -> Self {
        if reference.selector().is_some() {
            Self::Entry(LegendEntry::from(reference))
        } else {
            Self::Group(LegendGroup::from(reference))
        }
    }
}

/// Builder for an independent label and/or symbol update on one native target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendUpdate {
    pub(crate) target: LegendRef,
    pub(crate) label: Option<Arc<Text>>,
    pub(crate) symbol: Option<LegendSymbol>,
    pub(crate) duplicate_label: bool,
    pub(crate) duplicate_symbol: bool,
}

impl LegendUpdate {
    /// Replace the target entry's display label or group title.
    ///
    /// Calling this field more than once in one update is rejected.
    #[must_use]
    pub fn label(mut self, label: impl Into<Text>) -> Self {
        if self.label.is_some() {
            self.duplicate_label = true;
        } else {
            self.label = Some(Arc::new(label.into()));
        }
        self
    }

    /// Replace one native discrete entry's key with a literal native symbol.
    ///
    /// Group references reject this field; entries preserve their identity,
    /// sources and label when only the symbol is updated.
    #[must_use]
    pub fn symbol(mut self, symbol: LegendSymbol) -> Self {
        if self.symbol.is_some() {
            self.duplicate_symbol = true;
        } else {
            self.symbol = Some(symbol);
        }
        self
    }
}

impl From<LegendUpdate> for LegendEdit {
    fn from(update: LegendUpdate) -> Self {
        Self {
            kind: LegendEditKind::Update(update),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LegendEditKind {
    Insert {
        anchor: LegendAnchor,
        items: Arc<[LegendEditItem]>,
    },
    Remove {
        target: LegendRef,
    },
    MoveTo {
        target: LegendRef,
        anchor: LegendAnchor,
    },
    Update(LegendUpdate),
    Replace {
        target: LegendRef,
        item: LegendEditItem,
    },
}

/// One incremental native legend edit declared against the unedited baseline.
///
/// All edits in one plan resolve against that same original baseline before
/// any selected formatter runs; conflicts are reported rather than resolved
/// in execution order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendEdit {
    pub(crate) kind: LegendEditKind,
}

impl LegendEdit {
    /// Insert one or more legend groups or entries at an original gap.
    ///
    /// The anchor selects the item kind: a group reference accepts
    /// `LegendGroup` items and a discrete member reference accepts
    /// `LegendEntry` items. Multiple inserts at one gap retain declaration order.
    pub fn insert(
        anchor: LegendAnchor,
        items: impl IntoIterator<Item = impl Into<LegendEditItem>>,
    ) -> Result<Self> {
        crate::operation::check()?;
        let items =
            crate::data::source::collect_source(items.into_iter().map(|item| Ok(item.into())))?;
        if items.is_empty() {
            return Err(Error::Data(
                "LegendEdit::insert requires at least one item".into(),
            ));
        }
        Ok(Self {
            kind: LegendEditKind::Insert {
                anchor,
                items: crate::decorations::legend::discrete::shared_slice(items)?,
            },
        })
    }

    /// Remove one native group or discrete entry.
    #[must_use]
    pub fn remove(target: LegendRef) -> Self {
        Self {
            kind: LegendEditKind::Remove { target },
        }
    }

    /// Move one native group or entry to an original-baseline anchor gap.
    #[must_use]
    pub fn move_to(target: LegendRef, anchor: LegendAnchor) -> Self {
        Self {
            kind: LegendEditKind::MoveTo { target, anchor },
        }
    }

    /// Begin an independent label and/or symbol update on a native target.
    #[must_use]
    pub fn update(target: LegendRef) -> LegendUpdate {
        LegendUpdate {
            target,
            label: None,
            symbol: None,
            duplicate_label: false,
            duplicate_symbol: false,
        }
    }

    /// Replace one native group or entry in place with one item of matching kind.
    #[must_use]
    pub fn replace(target: LegendRef, item: impl Into<LegendEditItem>) -> Self {
        Self {
            kind: LegendEditKind::Replace {
                target,
                item: item.into(),
            },
        }
    }

    /// Read an insertion's anchor and ordered items.
    #[must_use]
    pub fn insert_spec(&self) -> Option<(&LegendAnchor, &[LegendEditItem])> {
        match &self.kind {
            LegendEditKind::Insert { anchor, items } => Some((anchor, items)),
            _ => None,
        }
    }

    /// Read a removal target.
    #[must_use]
    pub fn remove_target(&self) -> Option<&LegendRef> {
        match &self.kind {
            LegendEditKind::Remove { target } => Some(target),
            _ => None,
        }
    }

    /// Read a move's target and destination anchor.
    #[must_use]
    pub fn move_spec(&self) -> Option<(&LegendRef, &LegendAnchor)> {
        match &self.kind {
            LegendEditKind::MoveTo { target, anchor } => Some((target, anchor)),
            _ => None,
        }
    }

    /// Read an update's target and declared label and/or symbol fields.
    #[must_use]
    pub fn update_spec(&self) -> Option<(&LegendRef, Option<&Text>, Option<&LegendSymbol>)> {
        match &self.kind {
            LegendEditKind::Update(update) => Some((
                &update.target,
                update.label.as_deref(),
                update.symbol.as_ref(),
            )),
            _ => None,
        }
    }

    /// Read a replacement's target and replacement item.
    #[must_use]
    pub fn replace_spec(&self) -> Option<(&LegendRef, &LegendEditItem)> {
        match &self.kind {
            LegendEditKind::Replace { target, item } => Some((target, item)),
            _ => None,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        match &self.kind {
            LegendEditKind::Insert { anchor, items } => {
                anchor.validate()?;
                let entries = anchor.reference().selector().is_some();
                if items.is_empty() {
                    return Err(Error::Data(
                        "LegendEdit::insert requires at least one item".into(),
                    ));
                }
                for (index, item) in items.iter().enumerate() {
                    item.validate()
                        .map_err(|error| error.with_prefix(&format!("legend edit item {index}")))?;
                    let matches = matches!(
                        (entries, item),
                        (true, LegendEditItem::Entry(_)) | (false, LegendEditItem::Group(_))
                    );
                    if !matches {
                        return Err(Error::Data(
                            if entries {
                                "LegendEdit::insert anchored at a discrete member requires LegendEntry items"
                            } else {
                                "LegendEdit::insert anchored at a group requires LegendGroup items"
                            }
                            .into(),
                        ));
                    }
                }
                Ok(())
            }
            LegendEditKind::Remove { target } => target.validate(),
            LegendEditKind::MoveTo { target, anchor } => {
                target.validate()?;
                anchor.validate()?;
                if target.selector().is_some() != anchor.reference().selector().is_some() {
                    return Err(Error::Data(
                        "LegendEdit::move_to requires a group-to-group or entry-to-entry reference and anchor"
                            .into(),
                    ));
                }
                Ok(())
            }
            LegendEditKind::Update(update) => {
                update.target.validate()?;
                if update.duplicate_label {
                    return Err(Error::Data(
                        "LegendEdit::update cannot write the label field more than once".into(),
                    ));
                }
                if update.duplicate_symbol {
                    return Err(Error::Data(
                        "LegendEdit::update cannot write the symbol field more than once".into(),
                    ));
                }
                if update.label.is_none() && update.symbol.is_none() {
                    return Err(Error::Data(
                        "LegendEdit::update requires a label and/or symbol field".into(),
                    ));
                }
                if let Some(label) = &update.label {
                    label.validate_content("legend edit label")?;
                }
                if let Some(symbol) = &update.symbol {
                    if update.target.selector().is_none() {
                        return Err(Error::Data(
                            "LegendEdit::update symbol requires a discrete entry reference, not a group"
                                .into(),
                        ));
                    }
                    if symbol.0.is_empty() {
                        return Err(Error::Data(
                            "legend edit symbol requires at least one part".into(),
                        ));
                    }
                }
                Ok(())
            }
            LegendEditKind::Replace { target, item } => {
                target.validate()?;
                item.validate()?;
                let group = target.selector().is_none();
                let matches = matches!(
                    (group, item),
                    (true, LegendEditItem::Group(_)) | (false, LegendEditItem::Entry(_))
                );
                if !matches {
                    return Err(Error::Data(
                        if group {
                            "LegendEdit::replace of a native group requires one LegendGroup item"
                        } else {
                            "LegendEdit::replace of a native entry requires one LegendEntry item"
                        }
                        .into(),
                    ));
                }
                Ok(())
            }
        }
    }
}
