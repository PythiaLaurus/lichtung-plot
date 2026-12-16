//! Batched incremental edits over one unedited prepared native baseline.

use std::sync::Arc;

use super::reference::{ReferenceResolver, ResolvedReference};
use super::{
    add_section_counts, count, reserve_growth, shared_slice, AuthoredGuideOwner,
    AuthoredResolution, GuideCounts, LegendOwnerScope, PreparedGuide, PreparedGuideEntry,
    PreparedGuideSection,
};
use crate::decorations::legend::GuideEntryIdentity;
use crate::decorations::legend::ResolvedGuideKey;
use crate::guides::{
    LegendEdit, LegendEditItem, LegendEditKind, LegendEntry, LegendEntryContent, LegendGroup,
    LegendRef, LegendSymbol,
};
use crate::{Error, Result, Text};

#[derive(Clone, Copy)]
struct ResolvedTarget<'a> {
    id: ResolvedReference,
    reference: &'a LegendRef,
}

#[derive(Clone, Copy)]
struct ResolvedAnchor<'a> {
    id: ResolvedReference,
    after: bool,
    reference: &'a LegendRef,
}

enum ResolvedGroupItem<'a> {
    Native(usize),
    Authored(&'a LegendGroup, Option<Vec<Option<ResolvedReference>>>),
}

enum ResolvedEntryItem<'a> {
    Authored(&'a LegendEntry),
    Native { section: usize, entry: usize },
}

enum ResolvedOp<'a> {
    InsertGroup {
        anchor: ResolvedAnchor<'a>,
        items: Vec<ResolvedGroupItem<'a>>,
    },
    InsertEntry {
        anchor: ResolvedAnchor<'a>,
        items: Vec<ResolvedEntryItem<'a>>,
    },
    RemoveGroup {
        target: ResolvedTarget<'a>,
    },
    RemoveEntry {
        target: ResolvedTarget<'a>,
    },
    MoveGroup {
        target: ResolvedTarget<'a>,
        anchor: ResolvedAnchor<'a>,
    },
    MoveEntry {
        target: ResolvedTarget<'a>,
        anchor: ResolvedAnchor<'a>,
    },
    UpdateGroup {
        target: ResolvedTarget<'a>,
        label: Option<Arc<Text>>,
    },
    UpdateEntry {
        target: ResolvedTarget<'a>,
        label: Option<Arc<Text>>,
        symbol: Option<&'a LegendSymbol>,
    },
    ReplaceGroup {
        target: ResolvedTarget<'a>,
        item: ResolvedGroupItem<'a>,
    },
    ReplaceEntry {
        target: ResolvedTarget<'a>,
        item: ResolvedEntryItem<'a>,
    },
}

#[derive(Default)]
struct GroupState<'a> {
    removed: Option<usize>,
    replaced: Option<usize>,
    moved: Option<usize>,
    replacement: Option<ResolvedGroupItem<'a>>,
    update_label: Option<(usize, Arc<Text>)>,
}

#[derive(Default)]
struct EntrySlotState<'a> {
    removed: Option<usize>,
    replaced: Option<usize>,
    moved: Option<usize>,
    replacement: Option<ResolvedEntryItem<'a>>,
    update_label: Option<(usize, Arc<Text>)>,
    update_symbol: Option<(usize, &'a LegendSymbol)>,
}

impl EntrySlotState<'_> {
    fn any_edit(&self) -> Option<usize> {
        self.removed
            .or(self.replaced)
            .or(self.moved)
            .or_else(|| self.update_label.as_ref().map(|(index, _)| *index))
            .or_else(|| self.update_symbol.as_ref().map(|(index, _)| *index))
    }
}

enum GroupPlacement<'a> {
    Item(ResolvedGroupItem<'a>),
    Moved(usize),
}

enum EntryPlacement<'a> {
    Item(ResolvedEntryItem<'a>),
    Moved { section: usize, entry: usize },
}

type EntryPlacements<'a> = Vec<Vec<(usize, EntryPlacement<'a>)>>;

pub(super) struct EditPlan<'a, 'src> {
    resolver: ReferenceResolver<'a, 'src>,
    owner: AuthoredGuideOwner<'a>,
    operation: &'a crate::font::canonical::OperationContext,
    baseline_len: usize,
    group_states: Vec<GroupState<'a>>,
    entry_states: Vec<Option<Vec<EntrySlotState<'a>>>>,
    group_placements: Vec<(usize, GroupPlacement<'a>)>,
    entry_placements: EntryPlacements<'a>,
    section_will_exist: Vec<bool>,
    entry_counts: Vec<Option<usize>>,
    final_section_count: usize,
}

fn describe(reference: &LegendRef) -> String {
    ReferenceResolver::describe_reference(reference)
}

fn conflict(owner: &str, index: usize, action: &str, detail: &str) -> Error {
    Error::Data(
        format!("legend edit conflict for {owner}: edit {index} ({action}) {detail}").into(),
    )
}

fn resolve_target<'a>(
    reference: &'a LegendRef,
    resolver: &mut ReferenceResolver<'_, '_>,
) -> Result<ResolvedTarget<'a>> {
    Ok(ResolvedTarget {
        id: resolver.resolve(reference)?,
        reference,
    })
}

fn resolve_anchor<'a>(
    anchor: &'a crate::guides::LegendAnchor,
    resolver: &mut ReferenceResolver<'_, '_>,
) -> Result<ResolvedAnchor<'a>> {
    Ok(ResolvedAnchor {
        id: resolver.resolve(anchor.reference())?,
        after: anchor.after_gap(),
        reference: anchor.reference(),
    })
}

fn resolve_group_item<'a>(
    group: &'a LegendGroup,
    resolver: &mut ReferenceResolver<'_, '_>,
) -> Result<ResolvedGroupItem<'a>> {
    if let Some(native) = group.native_ref() {
        return match resolver.resolve(native)? {
            ResolvedReference::Section(section) => Ok(ResolvedGroupItem::Native(section)),
            ResolvedReference::Member { .. } => Err(Error::Data(
                "a native group reference used as a legend edit item must select a complete group, not a discrete member"
                    .into(),
            )),
        };
    }
    if let crate::guides::LegendBody::Entries(entries) = &group.body {
        if entries.iter().any(crate::guides::LegendEntry::is_native) {
            let mut targets = Vec::new();
            reserve_growth(&mut targets, entries.len())?;
            for entry in entries.iter() {
                crate::operation::check()?;
                if let Some(reference) = entry.native_ref() {
                    let target = resolver.resolve(reference)?;
                    if !matches!(target, ResolvedReference::Member { .. }) {
                        return Err(Error::Data(
                            "native legend entry reference must select a discrete member".into(),
                        ));
                    }
                    targets.push(Some(target));
                } else {
                    targets.push(None);
                }
            }
            return Ok(ResolvedGroupItem::Authored(group, Some(targets)));
        }
    }
    Ok(ResolvedGroupItem::Authored(group, None))
}

fn resolve_entry_item<'a>(
    entry: &'a LegendEntry,
    resolver: &mut ReferenceResolver<'_, '_>,
) -> Result<ResolvedEntryItem<'a>> {
    if let Some(reference) = entry.native_ref() {
        return match resolver.resolve(reference)? {
            ResolvedReference::Member { section, entry } => {
                Ok(ResolvedEntryItem::Native { section, entry })
            }
            ResolvedReference::Section(_) => Err(Error::Data(
                "native legend entry reference must select a discrete member".into(),
            )),
        };
    }
    Ok(ResolvedEntryItem::Authored(entry))
}

#[expect(
    clippy::too_many_lines,
    reason = "one resolver maps each public edit factory into its resolved baseline operation"
)]
fn resolve_op<'a>(
    index: usize,
    edit: &'a LegendEdit,
    resolver: &mut ReferenceResolver<'_, '_>,
) -> Result<ResolvedOp<'a>> {
    edit.validate()
        .map_err(|error| error.with_prefix(&format!("legend edit {index}")))?;
    match &edit.kind {
        LegendEditKind::Insert { anchor, items } => {
            let anchor = resolve_anchor(anchor, resolver)?;
            let entries = anchor.reference.selector().is_some();
            if entries {
                if !matches!(anchor.id, ResolvedReference::Member { .. }) {
                    return Err(Error::Render(
                        "legend edit entry anchor resolved outside a discrete group".into(),
                    ));
                }
                let mut prepared_items = Vec::new();
                reserve_growth(&mut prepared_items, items.len())?;
                for item in items.iter() {
                    crate::operation::check()?;
                    let LegendEditItem::Entry(entry) = item else {
                        return Err(Error::Data(
                            "LegendEdit::insert anchored at a discrete member requires LegendEntry items"
                                .into(),
                        ));
                    };
                    prepared_items.push(resolve_entry_item(entry, resolver)?);
                }
                Ok(ResolvedOp::InsertEntry {
                    anchor,
                    items: prepared_items,
                })
            } else {
                if !matches!(anchor.id, ResolvedReference::Section(_)) {
                    return Err(Error::Render(
                        "legend edit group anchor resolved outside a complete group".into(),
                    ));
                }
                let mut prepared_items = Vec::new();
                reserve_growth(&mut prepared_items, items.len())?;
                for item in items.iter() {
                    crate::operation::check()?;
                    let LegendEditItem::Group(group) = item else {
                        return Err(Error::Data(
                            "LegendEdit::insert anchored at a group requires LegendGroup items"
                                .into(),
                        ));
                    };
                    prepared_items.push(resolve_group_item(group, resolver)?);
                }
                Ok(ResolvedOp::InsertGroup {
                    anchor,
                    items: prepared_items,
                })
            }
        }
        LegendEditKind::Remove { target } => {
            let target = resolve_target(target, resolver)?;
            match target.id {
                ResolvedReference::Section(_) => Ok(ResolvedOp::RemoveGroup { target }),
                ResolvedReference::Member { .. } => Ok(ResolvedOp::RemoveEntry { target }),
            }
        }
        LegendEditKind::MoveTo { target, anchor } => {
            let target = resolve_target(target, resolver)?;
            let anchor = resolve_anchor(anchor, resolver)?;
            match (target.id, anchor.id) {
                (ResolvedReference::Section(_), ResolvedReference::Section(_)) => {
                    Ok(ResolvedOp::MoveGroup { target, anchor })
                }
                (ResolvedReference::Member { .. }, ResolvedReference::Member { .. }) => {
                    Ok(ResolvedOp::MoveEntry { target, anchor })
                }
                _ => Err(Error::Data(
                    "LegendEdit::move_to requires a group-to-group or entry-to-entry reference and anchor"
                        .into(),
                )),
            }
        }
        LegendEditKind::Update(update) => {
            let target = resolve_target(&update.target, resolver)?;
            match target.id {
                ResolvedReference::Section(_) => {
                    if update.symbol.is_some() {
                        return Err(Error::Data(
                            "LegendEdit::update symbol requires a discrete entry reference, not a group"
                                .into(),
                        ));
                    }
                    Ok(ResolvedOp::UpdateGroup {
                        target,
                        label: update.label.clone(),
                    })
                }
                ResolvedReference::Member { .. } => Ok(ResolvedOp::UpdateEntry {
                    target,
                    label: update.label.clone(),
                    symbol: update.symbol.as_ref(),
                }),
            }
        }
        LegendEditKind::Replace { target, item } => {
            let target = resolve_target(target, resolver)?;
            match (target.id, item) {
                (ResolvedReference::Section(_), LegendEditItem::Group(group)) => {
                    Ok(ResolvedOp::ReplaceGroup {
                        target,
                        item: resolve_group_item(group, resolver)?,
                    })
                }
                (ResolvedReference::Member { .. }, LegendEditItem::Entry(entry)) => {
                    Ok(ResolvedOp::ReplaceEntry {
                        target,
                        item: resolve_entry_item(entry, resolver)?,
                    })
                }
                _ => Err(Error::Data(
                    "LegendEdit::replace requires one item matching its target group or entry kind"
                        .into(),
                )),
            }
        }
    }
}

fn ensure_entry_slots<'a, 's>(
    states: &'s mut [Option<Vec<EntrySlotState<'a>>>],
    section: usize,
    resolver: &ReferenceResolver<'_, '_>,
) -> Result<&'s mut Vec<EntrySlotState<'a>>> {
    if states[section].is_none() {
        let length = resolver.baseline_section(section).entries().len();
        let mut slots = Vec::new();
        reserve_growth(&mut slots, length)?;
        slots.resize_with(length, EntrySlotState::default);
        states[section] = Some(slots);
    }
    Ok(states[section].as_mut().expect("entry edit slots"))
}

fn group_block(
    state: &GroupState<'_>,
    allow_move: bool,
    allow_update: bool,
) -> Option<(&'static str, usize)> {
    if let Some(index) = state.removed {
        return Some(("removed", index));
    }
    if let Some(index) = state.replaced {
        return Some(("replaced", index));
    }
    if !allow_move {
        if let Some(index) = state.moved {
            return Some(("moved", index));
        }
    }
    if !allow_update {
        if let Some((index, _)) = &state.update_label {
            return Some(("label-updated", *index));
        }
    }
    None
}

fn entry_block(
    state: &EntrySlotState<'_>,
    allow_move: bool,
    allow_updates: bool,
) -> Option<(&'static str, usize)> {
    if let Some(index) = state.removed {
        return Some(("removed", index));
    }
    if let Some(index) = state.replaced {
        return Some(("replaced", index));
    }
    if !allow_move {
        if let Some(index) = state.moved {
            return Some(("moved", index));
        }
    }
    if !allow_updates {
        if let Some((index, _)) = &state.update_label {
            return Some(("label-updated", *index));
        }
        if let Some((index, _)) = &state.update_symbol {
            return Some(("symbol-updated", *index));
        }
    }
    None
}

fn block_error(
    owner: &str,
    index: usize,
    action: &str,
    reference: &LegendRef,
    blocked: (&'static str, usize),
) -> Error {
    conflict(
        owner,
        index,
        action,
        &format!(
            "on {} is blocked because it was already {} by edit {}",
            describe(reference),
            blocked.0,
            blocked.1
        ),
    )
}

impl<'a, 'src> EditPlan<'a, 'src> {
    pub(super) const fn section_count(&self) -> usize {
        self.final_section_count
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one phase resolves every edit reference and validates ordered original-gap conflicts before materialization"
    )]
    pub(super) fn new(
        baseline: Option<&'a Arc<PreparedGuide>>,
        edits: &'a [LegendEdit],
        owner: AuthoredGuideOwner<'a>,
        owner_scope: LegendOwnerScope<'a, 'src>,
        operation: &'a crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let baseline_len = baseline.map_or(0, |guide| guide.sections.len());
        let mut resolver =
            ReferenceResolver::new(baseline.map(AsRef::as_ref), owner, owner_scope, operation)?;
        let mut ops = Vec::new();
        reserve_growth(&mut ops, edits.len())?;
        for (index, edit) in edits.iter().enumerate() {
            crate::operation::check()?;
            ops.push(resolve_op(index, edit, &mut resolver)?);
        }
        let owner_description = owner.description();
        let mut group_states = Vec::new();
        reserve_growth(&mut group_states, baseline_len)?;
        group_states.resize_with(baseline_len, GroupState::default);
        let mut entry_states: Vec<Option<Vec<EntrySlotState<'a>>>> = Vec::new();
        reserve_growth(&mut entry_states, baseline_len)?;
        entry_states.resize_with(baseline_len, || None);
        let mut group_placements: Vec<(usize, GroupPlacement<'a>)> = Vec::new();
        let mut entry_placements: EntryPlacements<'a> = Vec::new();
        reserve_growth(&mut entry_placements, baseline_len)?;
        entry_placements.resize_with(baseline_len, Vec::new);
        let mut anchors: Vec<(usize, ResolvedAnchor<'a>)> = Vec::new();

        for (index, op) in ops.into_iter().enumerate() {
            crate::operation::check()?;
            match op {
                ResolvedOp::InsertGroup { anchor, items } => {
                    let ResolvedReference::Section(section) = anchor.id else {
                        return Err(Error::Render(
                            "legend edit group anchor resolved outside a complete group".into(),
                        ));
                    };
                    let gap = if anchor.after { section + 1 } else { section };
                    anchors.push((index, anchor));
                    reserve_growth(&mut group_placements, items.len())?;
                    for item in items {
                        group_placements.push((gap, GroupPlacement::Item(item)));
                    }
                }
                ResolvedOp::InsertEntry { anchor, items } => {
                    let ResolvedReference::Member { section, entry } = anchor.id else {
                        return Err(Error::Render(
                            "legend edit entry anchor resolved outside a discrete group".into(),
                        ));
                    };
                    let gap = if anchor.after { entry + 1 } else { entry };
                    anchors.push((index, anchor));
                    reserve_growth(&mut entry_placements[section], items.len())?;
                    for item in items {
                        entry_placements[section].push((gap, EntryPlacement::Item(item)));
                    }
                }
                ResolvedOp::RemoveGroup { target } => {
                    let ResolvedReference::Section(section) = target.id else {
                        return Err(Error::Render("legend edit group target mismatch".into()));
                    };
                    if let Some(blocked) = group_block(&group_states[section], false, false) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "remove",
                            target.reference,
                            blocked,
                        ));
                    }
                    group_states[section].removed = Some(index);
                }
                ResolvedOp::RemoveEntry { target } => {
                    let ResolvedReference::Member { section, entry } = target.id else {
                        return Err(Error::Render("legend edit entry target mismatch".into()));
                    };
                    let slots = ensure_entry_slots(&mut entry_states, section, &resolver)?;
                    if let Some(blocked) = entry_block(&slots[entry], false, false) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "remove",
                            target.reference,
                            blocked,
                        ));
                    }
                    slots[entry].removed = Some(index);
                }
                ResolvedOp::MoveGroup { target, anchor } => {
                    let ResolvedReference::Section(section) = target.id else {
                        return Err(Error::Render("legend edit group target mismatch".into()));
                    };
                    let ResolvedReference::Section(destination) = anchor.id else {
                        return Err(Error::Render("legend edit group anchor mismatch".into()));
                    };
                    if let Some(blocked) = group_block(&group_states[section], false, true) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "move_to",
                            target.reference,
                            blocked,
                        ));
                    }
                    group_states[section].moved = Some(index);
                    let gap = if anchor.after {
                        destination + 1
                    } else {
                        destination
                    };
                    anchors.push((index, anchor));
                    reserve_growth(&mut group_placements, 1)?;
                    group_placements.push((gap, GroupPlacement::Moved(section)));
                }
                ResolvedOp::MoveEntry { target, anchor } => {
                    let ResolvedReference::Member { section, entry } = target.id else {
                        return Err(Error::Render("legend edit entry target mismatch".into()));
                    };
                    let ResolvedReference::Member {
                        section: destination,
                        entry: destination_entry,
                    } = anchor.id
                    else {
                        return Err(Error::Render("legend edit entry anchor mismatch".into()));
                    };
                    let slots = ensure_entry_slots(&mut entry_states, section, &resolver)?;
                    if let Some(blocked) = entry_block(&slots[entry], false, true) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "move_to",
                            target.reference,
                            blocked,
                        ));
                    }
                    slots[entry].moved = Some(index);
                    let gap = if anchor.after {
                        destination_entry + 1
                    } else {
                        destination_entry
                    };
                    anchors.push((index, anchor));
                    reserve_growth(&mut entry_placements[destination], 1)?;
                    entry_placements[destination]
                        .push((gap, EntryPlacement::Moved { section, entry }));
                }
                ResolvedOp::UpdateGroup { target, label } => {
                    let ResolvedReference::Section(section) = target.id else {
                        return Err(Error::Render("legend edit group target mismatch".into()));
                    };
                    if let Some(blocked) = group_block(&group_states[section], true, false) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "update",
                            target.reference,
                            blocked,
                        ));
                    }
                    if let Some(label) = label {
                        group_states[section].update_label = Some((index, label));
                    }
                }
                ResolvedOp::UpdateEntry {
                    target,
                    label,
                    symbol,
                } => {
                    let ResolvedReference::Member { section, entry } = target.id else {
                        return Err(Error::Render("legend edit entry target mismatch".into()));
                    };
                    let slots = ensure_entry_slots(&mut entry_states, section, &resolver)?;
                    if let Some(blocked) = entry_block(&slots[entry], true, true) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "update",
                            target.reference,
                            blocked,
                        ));
                    }
                    if let Some(label) = label {
                        if slots[entry].update_label.is_some() {
                            return Err(conflict(
                                &owner_description,
                                index,
                                "update label",
                                &format!(
                                    "on {} duplicates a label field already written by an earlier edit",
                                    describe(target.reference)
                                ),
                            ));
                        }
                        slots[entry].update_label = Some((index, label));
                    }
                    if let Some(symbol) = symbol {
                        if slots[entry].update_symbol.is_some() {
                            return Err(conflict(
                                &owner_description,
                                index,
                                "update symbol",
                                &format!(
                                    "on {} duplicates a symbol field already written by an earlier edit",
                                    describe(target.reference)
                                ),
                            ));
                        }
                        slots[entry].update_symbol = Some((index, symbol));
                    }
                }
                ResolvedOp::ReplaceGroup { target, item } => {
                    let ResolvedReference::Section(section) = target.id else {
                        return Err(Error::Render("legend edit group target mismatch".into()));
                    };
                    if let Some(blocked) = group_block(&group_states[section], false, false) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "replace",
                            target.reference,
                            blocked,
                        ));
                    }
                    group_states[section].replaced = Some(index);
                    group_states[section].replacement = Some(item);
                }
                ResolvedOp::ReplaceEntry { target, item } => {
                    let ResolvedReference::Member { section, entry } = target.id else {
                        return Err(Error::Render("legend edit entry target mismatch".into()));
                    };
                    let slots = ensure_entry_slots(&mut entry_states, section, &resolver)?;
                    if let Some(blocked) = entry_block(&slots[entry], false, false) {
                        return Err(block_error(
                            &owner_description,
                            index,
                            "replace",
                            target.reference,
                            blocked,
                        ));
                    }
                    slots[entry].replaced = Some(index);
                    slots[entry].replacement = Some(item);
                }
            }
        }

        for section in 0..baseline_len {
            let group_edit = group_states[section]
                .removed
                .map(|index| ("removed", index))
                .or_else(|| {
                    group_states[section]
                        .replaced
                        .map(|index| ("replaced", index))
                });
            let Some((group_action, group_edit)) = group_edit else {
                continue;
            };
            let Some(slots) = entry_states[section].as_ref() else {
                continue;
            };
            for slot in slots {
                if let Some(entry_edit) = slot.any_edit() {
                    return Err(conflict(
                        &owner_description,
                        entry_edit,
                        "entry edit",
                        &format!(
                            "targets a child entry of a group that was {group_action} by edit {group_edit}"
                        ),
                    ));
                }
            }
        }

        for (index, anchor) in &anchors {
            match anchor.id {
                ResolvedReference::Section(section) => {
                    let state = &group_states[section];
                    let blocked = if let Some(previous) = state.removed {
                        Some(("removed", previous))
                    } else if let Some(previous) = state.replaced {
                        Some(("replaced", previous))
                    } else {
                        state.moved.map(|previous| ("moved", previous))
                    };
                    if let Some((action, previous)) = blocked {
                        return Err(conflict(
                            &owner_description,
                            *index,
                            "anchor",
                            &format!(
                                "on {} refers to a group that was {action} by edit {previous}",
                                describe(anchor.reference)
                            ),
                        ));
                    }
                }
                ResolvedReference::Member { section, entry } => {
                    let group = &group_states[section];
                    let blocked_group = if let Some(previous) = group.removed {
                        Some(("removed", previous))
                    } else {
                        group.replaced.map(|previous| ("replaced", previous))
                    };
                    if let Some((action, previous)) = blocked_group {
                        return Err(conflict(
                            &owner_description,
                            *index,
                            "anchor",
                            &format!(
                                "on {} refers to an entry in a group that was {action} by edit {previous}",
                                describe(anchor.reference)
                            ),
                        ));
                    }
                    if let Some(state) = entry_states[section]
                        .as_ref()
                        .and_then(|slots| slots.get(entry))
                    {
                        let blocked = if let Some(previous) = state.removed {
                            Some(("removed", previous))
                        } else if let Some(previous) = state.replaced {
                            Some(("replaced", previous))
                        } else {
                            state.moved.map(|previous| ("moved", previous))
                        };
                        if let Some((action, previous)) = blocked {
                            return Err(conflict(
                                &owner_description,
                                *index,
                                "anchor",
                                &format!(
                                    "on {} refers to an entry that was {action} by edit {previous}",
                                    describe(anchor.reference)
                                ),
                            ));
                        }
                    }
                }
            }
        }

        group_placements.sort_by_key(|(gap, _)| *gap);
        for placements in &mut entry_placements {
            placements.sort_by_key(|(gap, _)| *gap);
        }

        let mut section_will_exist = Vec::new();
        reserve_growth(&mut section_will_exist, baseline_len)?;
        section_will_exist.resize(baseline_len, false);
        let mut entry_counts = Vec::new();
        reserve_growth(&mut entry_counts, baseline_len)?;
        entry_counts.resize(baseline_len, None);
        let mut final_section_count = 0usize;
        for section_index in 0..baseline_len {
            if group_states[section_index].removed.is_some() {
                continue;
            }
            let exists = if group_states[section_index].replaced.is_some() {
                true
            } else {
                let section = resolver.baseline_section(section_index);
                if section_has_entries(section) {
                    let mut removed_or_moved = 0usize;
                    if let Some(slots) = entry_states[section_index].as_ref() {
                        for slot in slots {
                            if slot.removed.is_some() || slot.moved.is_some() {
                                removed_or_moved =
                                    removed_or_moved.checked_add(1).ok_or_else(|| {
                                        Error::Render("legend edit entry count overflow".into())
                                    })?;
                            }
                        }
                    }
                    let count = section
                        .entries()
                        .len()
                        .checked_sub(removed_or_moved)
                        .and_then(|remaining| {
                            remaining.checked_add(entry_placements[section_index].len())
                        })
                        .ok_or_else(|| Error::Render("legend edit entry count overflow".into()))?;
                    entry_counts[section_index] = Some(count);
                    count > 0
                } else {
                    true
                }
            };
            section_will_exist[section_index] = exists;
            if exists {
                final_section_count = final_section_count
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("legend edit section count overflow".into()))?;
            }
        }
        for (_, placement) in &group_placements {
            if matches!(placement, GroupPlacement::Item(_)) {
                final_section_count = final_section_count
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("legend edit section count overflow".into()))?;
            }
        }
        Ok(Self {
            resolver,
            owner,
            operation,
            baseline_len,
            group_states,
            entry_states,
            group_placements,
            entry_placements,
            section_will_exist,
            entry_counts,
            final_section_count,
        })
    }

    pub(super) fn emit(
        self,
        theme: &crate::theme::ResolvedTheme,
        labels: Option<&crate::formatting::Labels>,
        sections: &mut Vec<PreparedGuideSection>,
        counts: &mut GuideCounts,
    ) -> Result<()> {
        let EditPlan {
            mut resolver,
            owner,
            operation,
            baseline_len,
            group_states,
            entry_states,
            group_placements,
            entry_placements,
            section_will_exist,
            entry_counts,
            final_section_count,
        } = self;
        reserve_growth(sections, final_section_count)?;
        let mut placements = group_placements.into_iter().peekable();
        for baseline_index in 0..=baseline_len {
            while placements
                .peek()
                .is_some_and(|(gap, _)| *gap == baseline_index)
            {
                let (_, placement) = placements.next().expect("peeked group placement");
                match placement {
                    GroupPlacement::Item(item) => emit_group_item(
                        &item,
                        owner,
                        theme,
                        labels,
                        operation,
                        &mut resolver,
                        sections,
                        counts,
                    )?,
                    GroupPlacement::Moved(source) => {
                        if section_will_exist[source] {
                            emit_baseline_section(
                                source,
                                theme,
                                operation,
                                &mut resolver,
                                &group_states,
                                &entry_states,
                                &entry_placements,
                                &entry_counts,
                                sections,
                                counts,
                            )?;
                        }
                    }
                }
            }
            if baseline_index == baseline_len {
                break;
            }
            if group_states[baseline_index].moved.is_some()
                || group_states[baseline_index].removed.is_some()
            {
                continue;
            }
            if group_states[baseline_index].replaced.is_some() {
                let item = group_states[baseline_index]
                    .replacement
                    .as_ref()
                    .ok_or_else(|| Error::Render("legend edit replacement group missing".into()))?;
                emit_group_item(
                    item,
                    owner,
                    theme,
                    labels,
                    operation,
                    &mut resolver,
                    sections,
                    counts,
                )?;
            } else if section_will_exist[baseline_index] {
                emit_baseline_section(
                    baseline_index,
                    theme,
                    operation,
                    &mut resolver,
                    &group_states,
                    &entry_states,
                    &entry_placements,
                    &entry_counts,
                    sections,
                    counts,
                )?;
            }
        }
        Ok(())
    }
}

fn section_has_entries(section: &PreparedGuideSection) -> bool {
    matches!(
        section.body,
        super::GuideSectionBody::Symbols(_)
            | super::GuideSectionBody::Alpha(_)
            | super::GuideSectionBody::AuthoredAlpha(_)
    )
}

fn section_pending(section: &PreparedGuideSection) -> bool {
    match &section.body {
        super::GuideSectionBody::Alpha(alpha) => alpha.pending_numeric(),
        super::GuideSectionBody::ContinuousColor(color) => color.pending.is_some(),
        _ => false,
    }
}

fn raw_entry(
    resolver: &ReferenceResolver<'_, '_>,
    section: usize,
    entry: usize,
) -> Result<PreparedGuideEntry> {
    resolver
        .baseline_section(section)
        .entries()
        .get(entry)
        .cloned()
        .ok_or_else(|| Error::Render("legend edit baseline entry is missing".into()))
}

fn apply_entry_updates(
    entry: &mut PreparedGuideEntry,
    state: &EntrySlotState<'_>,
    theme: &crate::theme::ResolvedTheme,
    operation: &crate::font::canonical::OperationContext,
) -> Result<()> {
    crate::operation::check()?;
    if let Some((_, label)) = &state.update_label {
        entry.display_label = Arc::clone(label);
    }
    if let Some((_, symbol)) = &state.update_symbol {
        let mut temporary = GuideCounts::default();
        let ordered =
            PreparedGuide::resolve_symbol_parts(symbol, theme, &mut temporary, operation)?;
        entry.key = ResolvedGuideKey {
            ordered,
            ..ResolvedGuideKey::default()
        };
    }
    Ok(())
}

fn prepare_entry_item(
    item: &ResolvedEntryItem<'_>,
    materialized: bool,
    resolver: &mut ReferenceResolver<'_, '_>,
    theme: &crate::theme::ResolvedTheme,
    ordinal: usize,
    operation: &crate::font::canonical::OperationContext,
) -> Result<PreparedGuideEntry> {
    crate::operation::check()?;
    match item {
        ResolvedEntryItem::Authored(entry) => match &entry.content {
            LegendEntryContent::Authored { label, symbol } => {
                let mut temporary = GuideCounts::default();
                let ordered =
                    PreparedGuide::resolve_symbol_parts(symbol, theme, &mut temporary, operation)?;
                Ok(PreparedGuideEntry {
                    identity: GuideEntryIdentity::Authored(count(ordinal)?),
                    display_label: Arc::clone(label),
                    key: ResolvedGuideKey {
                        ordered,
                        ..ResolvedGuideKey::default()
                    },
                    sources: Arc::default(),
                })
            }
            LegendEntryContent::Native(_) => Err(Error::Render(
                "native legend entry reference was not pre-resolved".into(),
            )),
        },
        ResolvedEntryItem::Native { section, entry } => {
            let mut prepared = if materialized {
                resolver.entry(*section, *entry)?
            } else {
                raw_entry(resolver, *section, *entry)?
            };
            prepared.identity = GuideEntryIdentity::Authored(count(ordinal)?);
            Ok(prepared)
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one order-preserving entry assembly builds the raw count skeleton and final materialized section from the same edit plan"
)]
fn build_entries_section(
    source: usize,
    materialized: bool,
    resolver: &mut ReferenceResolver<'_, '_>,
    group_update_label: Option<&Arc<Text>>,
    entry_states: &[Option<Vec<EntrySlotState<'_>>>],
    entry_placements: &[Vec<(usize, EntryPlacement<'_>)>],
    final_count: usize,
    theme: &crate::theme::ResolvedTheme,
    operation: &crate::font::canonical::OperationContext,
) -> Result<PreparedGuideSection> {
    let mut section = if materialized {
        resolver.section(source)?
    } else {
        resolver.baseline_section(source).clone()
    };
    let mut baseline_entries = Vec::new();
    reserve_growth(&mut baseline_entries, section.entries().len())?;
    baseline_entries.extend(section.entries().iter().cloned());
    let mut entries = Vec::new();
    reserve_growth(&mut entries, final_count)?;
    let states = entry_states
        .get(source)
        .and_then(Option::as_ref)
        .map(Vec::as_slice);
    let placements = entry_placements.get(source).map_or(&[][..], Vec::as_slice);
    let mut placement_index = 0usize;
    for position in 0..=baseline_entries.len() {
        while placement_index < placements.len() && placements[placement_index].0 == position {
            crate::operation::check()?;
            let entry = match &placements[placement_index].1 {
                EntryPlacement::Item(item) => prepare_entry_item(
                    item,
                    materialized,
                    resolver,
                    theme,
                    entries.len(),
                    operation,
                )?,
                EntryPlacement::Moved { section, entry } => {
                    let mut moved = if materialized {
                        resolver.entry(*section, *entry)?
                    } else {
                        raw_entry(resolver, *section, *entry)?
                    };
                    if let Some(state) = entry_states
                        .get(*section)
                        .and_then(Option::as_ref)
                        .and_then(|slots| slots.get(*entry))
                    {
                        apply_entry_updates(&mut moved, state, theme, operation)?;
                    }
                    moved
                }
            };
            entries.push(entry);
            placement_index += 1;
        }
        if position == baseline_entries.len() {
            break;
        }
        let slot = states.and_then(|slots| slots.get(position));
        if let Some(slot) = slot {
            if slot.removed.is_some() || slot.moved.is_some() {
                continue;
            }
            if slot.replaced.is_some() {
                let item = slot
                    .replacement
                    .as_ref()
                    .ok_or_else(|| Error::Render("legend edit replacement entry missing".into()))?;
                let entry = prepare_entry_item(
                    item,
                    materialized,
                    resolver,
                    theme,
                    entries.len(),
                    operation,
                )?;
                entries.push(entry);
            } else {
                let mut entry = baseline_entries[position].clone();
                apply_entry_updates(&mut entry, slot, theme, operation)?;
                entries.push(entry);
            }
        } else {
            entries.push(baseline_entries[position].clone());
        }
    }
    if entries.len() != final_count {
        return Err(Error::Render(
            "legend edit final entry count differs from plan".into(),
        ));
    }
    let entries = shared_slice(entries)?;
    match &mut section.body {
        super::GuideSectionBody::Symbols(_) => {
            section.body = super::GuideSectionBody::Symbols(entries);
        }
        super::GuideSectionBody::Alpha(alpha) => {
            Arc::make_mut(alpha).entries = entries;
        }
        super::GuideSectionBody::AuthoredAlpha(alpha) => {
            Arc::make_mut(alpha).entries = entries;
        }
        _ => {
            return Err(Error::Render(
                "legend edit entry section has no entry body".into(),
            ));
        }
    }
    if let Some(label) = group_update_label {
        section.display_title = Some(Arc::clone(label));
    }
    Ok(section)
}

#[allow(clippy::too_many_arguments)]
fn emit_baseline_section(
    source: usize,
    theme: &crate::theme::ResolvedTheme,
    operation: &crate::font::canonical::OperationContext,
    resolver: &mut ReferenceResolver<'_, '_>,
    group_states: &[GroupState<'_>],
    entry_states: &[Option<Vec<EntrySlotState<'_>>>],
    entry_placements: &[Vec<(usize, EntryPlacement<'_>)>],
    entry_counts: &[Option<usize>],
    sections: &mut Vec<PreparedGuideSection>,
    counts: &mut GuideCounts,
) -> Result<()> {
    let group_update_label = group_states[source]
        .update_label
        .as_ref()
        .map(|(_, label)| label);
    let pending = section_pending(resolver.baseline_section(source));
    let has_entries = section_has_entries(resolver.baseline_section(source));
    let has_entry_edits = entry_states.get(source).and_then(Option::as_ref).is_some()
        || entry_placements
            .get(source)
            .is_some_and(|placements| !placements.is_empty());
    if !has_entries || !has_entry_edits {
        if pending {
            // Baseline counts precede pending formatter materialization.
            add_section_counts(counts, resolver.baseline_section(source))?;
            crate::operation::check()?;
            let mut section = resolver.section(source)?;
            if let Some(label) = group_update_label {
                section.display_title = Some(Arc::clone(label));
            }
            sections.push(section);
            return Ok(());
        }
        let mut section = resolver.section(source)?;
        if let Some(label) = group_update_label {
            section.display_title = Some(Arc::clone(label));
        }
        add_section_counts(counts, &section)?;
        sections.push(section);
        return Ok(());
    }
    // Counts and overflow checks precede both baseline and native-item
    // formatter materialization. The raw skeleton has the exact final keys,
    // sources and entry counts; materialization changes only labels/ticks.
    let final_count = entry_counts[source]
        .ok_or_else(|| Error::Render("legend edit entry count missing".into()))?;
    let skeleton = build_entries_section(
        source,
        false,
        resolver,
        None,
        entry_states,
        entry_placements,
        final_count,
        theme,
        operation,
    )?;
    add_section_counts(counts, &skeleton)?;
    crate::operation::check()?;
    let actual = build_entries_section(
        source,
        true,
        resolver,
        group_update_label,
        entry_states,
        entry_placements,
        final_count,
        theme,
        operation,
    )?;
    sections.push(actual);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_group_item(
    item: &ResolvedGroupItem<'_>,
    owner: AuthoredGuideOwner<'_>,
    theme: &crate::theme::ResolvedTheme,
    labels: Option<&crate::formatting::Labels>,
    operation: &crate::font::canonical::OperationContext,
    resolver: &mut ReferenceResolver<'_, '_>,
    sections: &mut Vec<PreparedGuideSection>,
    counts: &mut GuideCounts,
) -> Result<()> {
    match item {
        ResolvedGroupItem::Native(section_index) => {
            add_section_counts(counts, resolver.baseline_section(*section_index))?;
            crate::operation::check()?;
            let section = resolver.section(*section_index)?;
            sections.push(section);
        }
        ResolvedGroupItem::Authored(group, entries) => match entries {
            Some(entries) => {
                let mut resolution = AuthoredResolution {
                    resolver,
                    entries: entries.as_slice(),
                };
                PreparedGuide::push_authored_group(
                    sections,
                    counts,
                    group,
                    owner,
                    theme,
                    labels,
                    operation,
                    Some(&mut resolution),
                )?;
            }
            None => PreparedGuide::push_authored_group(
                sections, counts, group, owner, theme, labels, operation, None,
            )?,
        },
    }
    Ok(())
}
