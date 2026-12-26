//! Resolve text directly in the existing winning declaration and member arena.
//! No fragment materialization: empty paint and isolated children still own text.

use super::{
    DrawOp, DrawnEntry, DrawnPayload, DrawnRegistry, DrawnSelector, ElementRef, ElementRole,
    ElementSelection, Error, HiddenMember, PanelPath, Result,
};
use crate::elements::drawn_store::{IndexedDrawnOps, MemberSpan};
use crate::text::target::{SelectedText, TextOccurrence};

fn text_role(role: ElementRole) -> bool {
    matches!(
        role,
        ElementRole::Text
            | ElementRole::PanelTag
            | ElementRole::Bracket
            | ElementRole::PathText
            | ElementRole::DataLabel
            | ElementRole::MissingRow
            | ElementRole::StatusLabel
            | ElementRole::IndicatorNumber
            | ElementRole::IndicatorDelta
            | ElementRole::Significance
    )
}

impl DrawnRegistry {
    /// Recover the winning declaration, including metadata-only entries.
    /// Leave occurrences and members to the same lookup as a native reference.
    pub(crate) fn text_reference(
        &self,
        selector: &DrawnSelector,
        panel: Option<&PanelPath>,
    ) -> Result<ElementRef> {
        let child = !selector.element_path.is_empty()
            || selector.role.is_some_and(|r| r != ElementRole::Layer)
            || selector.side.is_some();
        // A qualified leaf can be addressed through its owning layer's name.
        // Require the actual installation, not just a coincident slot.
        let mut owners = std::collections::HashMap::new();
        if let Some(name) = selector.name.as_deref().filter(|_| child) {
            for entry in &self.entries {
                crate::operation::check()?;
                if entry.reference.role() == ElementRole::Layer
                    && entry.name.as_deref() == Some(name)
                    && panel.is_none_or(|p| p == &entry.panel)
                {
                    owners.insert(
                        (
                            &entry.panel,
                            entry.reference.layer_slot(),
                            entry.reference.component_root(),
                        ),
                        &entry.reference,
                    );
                }
            }
        }
        let mut found: Option<&ElementRef> = None;
        for entry in &self.entries {
            crate::operation::check()?;
            if !entry.matches_address(selector, panel) {
                continue;
            }
            if let Some(name) = selector.name.as_deref() {
                if entry.name.as_deref() != Some(name)
                    && !owners
                        .get(&(
                            &entry.panel,
                            entry.reference.layer_slot(),
                            entry.reference.component_root(),
                        ))
                        .is_some_and(|owner| entry.child_of_layer(owner))
                {
                    continue;
                }
            } else if !child && entry.reference.parent_id().is_some() {
                continue;
            }
            if let Some(prior) = found {
                if !prior.same_declaration(&entry.reference) {
                    return Err(Error::Data(format!(
                        "ambiguous text selector {selector:?}: multiple declarations at {:?} {:?} and {:?} {:?}; narrow panel, slot, role or element_path",
                        prior.panel(), prior.layer_slot(), entry.panel, entry.reference.layer_slot()
                    ).into()));
                }
            } else {
                found = Some(&entry.reference);
            }
        }
        let reference = found
            .ok_or_else(|| {
                Error::Data(
                    format!("text selector {selector:?} matched no declaration in panel {panel:?}")
                        .into(),
                )
            })?
            .declaration();
        Ok(match &selector.selection {
            None => reference,
            Some(ElementSelection::RowId(id)) => reference.row_id(*id),
            Some(ElementSelection::RowSlot(slot)) => reference.row_slot(*slot),
            Some(ElementSelection::Group(key)) => reference.group(key.clone()),
            Some(ElementSelection::Member(key)) => reference.member(key.clone()),
        })
    }

    pub(crate) fn resolve_text(
        &self,
        reference: &ElementRef,
        panel: Option<&PanelPath>,
    ) -> Result<TextOccurrence<'_>> {
        let restricted = reference
            .is_occurrence_restricted()
            .then(|| reference.panel());
        if matches!((restricted, panel), (Some(a), Some(b)) if a != b) {
            return Err(Error::Data(
                format!(
                    "text reference is restricted to panel {:?}",
                    reference.panel()
                )
                .into(),
            ));
        }
        let panel = restricted.or(panel);
        let mut entries = self
            .entries_for(reference)?
            .iter()
            .filter(|e| e.reference.same_declaration(reference))
            .peekable();
        if entries.peek().is_none() {
            let foreign = self
                .panels
                .iter()
                .all(|p| &p.root_id != reference.root_id());
            let reason = if foreign {
                "foreign"
            } else {
                "stale or absent"
            };
            return Err(Error::Data(
                format!(
                    "{reason} {:?} reference in {:?}: no such declaration in this Output",
                    reference.role(),
                    reference.layer_slot()
                )
                .into(),
            ));
        }
        if !text_role(reference.role()) && reference.role() != ElementRole::Layer {
            return Err(Error::Data(
                format!("{:?} is not a text element", reference.role()).into(),
            ));
        }
        let mut found = None;
        let mut available = Vec::new();
        for entry in entries {
            available.push(&entry.panel);
            if panel.is_some_and(|p| p != &entry.panel) {
                continue;
            }
            if matches!(reference.selection(), Some(ElementSelection::RowSlot(_)))
                && reference.domain_revision() != entry.reference.domain_revision()
            {
                return Err(Error::Data(
                    "stale text row_slot: observation domain has changed".into(),
                ));
            }
            let leaf = if reference.role() == ElementRole::Layer {
                self.text_leaf(entry)?
            } else {
                entry
            };
            if (leaf.reference.is_repeated_label() || reference.is_repeated_label())
                && !reference.matches_group_domain(&leaf.reference)
            {
                return Err(Error::Data(
                    "stale or incompatible text group selection".into(),
                ));
            }
            if let Some((group, text)) = leaf.text_occurrence(reference.selection())? {
                if let Some((prior, previous, _)) = found {
                    if let (Some(a), Some(b), None) = (previous, group, reference.selection()) {
                        if a != b {
                            return Err(Error::Data(format!("multiple text groups {a:?} in panel {prior:?}, {b:?} in panel {:?}; select the label with ElementRef::group", entry.panel).into()));
                        }
                    }
                    return Err(Error::Data(format!("text has multiple panel occurrences ({prior:?}, {:?}); specify a PanelPath with text_metrics_in", entry.panel).into()));
                }
                found = Some((&entry.panel, group, text));
            }
        }
        found.map(|(_, _, text)| text).ok_or_else(|| Error::Data(format!(
            "no text placement for {:?} {:?} in panel {panel:?}; declaration panels: {available:?}", reference.role(), reference.selection()
        ).into()))
    }

    fn text_leaf<'a>(&'a self, layer: &'a DrawnEntry) -> Result<&'a DrawnEntry> {
        let owner = &layer.reference;
        let mut leaves = self.entries_for(owner)?.iter().filter(|e| {
            let r = &e.reference;
            text_role(r.role())
                && r.root_id() == owner.root_id()
                && r.ancestors() == owner.ancestors()
                && r.placement_id() == owner.placement_id()
                && r.layer_slot() == owner.layer_slot()
                && r.component_root() == owner.component_root()
                && r.declaring_panel() == owner.declaring_panel()
                && e.panel == layer.panel
        });
        let Some(first) = leaves.next() else {
            // Supplemental point layers own their labels directly, without a
            // separate child declaration. Only tagged text spans are eligible.
            return Ok(layer);
        };
        if let Some(second) = leaves.next() {
            return Err(Error::Data(format!(
                "multiple text declarations in {:?} panel {:?}: {:?} at {:?}, {:?} at {:?}; select a text leaf",
                owner.layer_slot(), layer.panel, first.name, first.element_path(), second.name, second.element_path()
            ).into()));
        }
        Ok(first)
    }
}

impl DrawnEntry {
    fn text_occurrence(
        &self,
        selection: Option<&ElementSelection>,
    ) -> Result<Option<(Option<&crate::data::GroupKey>, TextOccurrence<'_>)>> {
        let mut found = None;
        let mut add = |slot: Option<usize>, id: Option<usize>, member, group, value| {
            if let Some((first, first_id, first_member, first_group, _)) = found {
                if let (Some(a), Some(b)) = (first_group, group) {
                    return Err(Error::Data(format!(
                        "multiple text placements in panel {:?}: groups {a:?}, {b:?}; select the label with ElementRef::group",
                        self.panel
                    ).into()));
                }
                return Err(Error::Data(format!(
                    "multiple text placements in panel {:?}: row_slot {first:?} row_id {first_id:?} member {first_member:?}, row_slot {slot:?} row_id {id:?} member {member:?}; select an original row or scientific member",
                    self.panel
                ).into()));
            }
            found = Some((slot, id, member, group, value));
            Ok(())
        };
        if let DrawnPayload::Indexed(index) = &self.payload {
            if index.member_spans.is_empty()
                && selection.is_none()
                && self.reference.role() != ElementRole::Layer
            {
                for range in &index.op_ranges {
                    for i in range.clone() {
                        if let Some(text) = index.text_at(i)? {
                            add(None, None, None, None, text)?;
                        }
                    }
                }
            } else {
                for span in &index.member_spans {
                    if !index.matches_text_span(span, selection) {
                        continue;
                    }
                    for i in span.start..span.end {
                        if let Some(text) = index.text_at(i)? {
                            add(
                                span.row_slot.map(|v| v as usize),
                                span.row_id,
                                span.member_id.map(|i| &index.member_palette[i as usize]),
                                span.group_id
                                    .filter(|_| self.reference.is_repeated_label())
                                    .map(|i| &index.group_palette[i as usize]),
                                text,
                            )?;
                        }
                    }
                }
            }
        }
        for bracket in self.brackets.iter().flat_map(|s| s.iter()) {
            if selection
                .is_none_or(|s| matches!(s, ElementSelection::Member(m) if m == &bracket.member))
            {
                let command = bracket
                    .command
                    .get()
                    .ok_or_else(|| Error::Render("missing final bracket command".into()))?;
                add(
                    None,
                    None,
                    Some(&bracket.member),
                    None,
                    TextOccurrence::new(SelectedText::Placed(command.clone())),
                )?;
            }
        }
        for hidden in self.hidden_members.iter().flat_map(|s| s.iter()) {
            if let HiddenMember::Text {
                slot,
                id,
                size,
                member,
                group,
            } = hidden
            {
                if selection.is_none_or(|s| hidden.matches(s)) {
                    add(
                        *slot,
                        *id,
                        member.as_ref(),
                        group.as_ref(),
                        TextOccurrence::new(SelectedText::Hidden(*size)),
                    )?;
                }
            }
        }
        if found.is_none() && self.reference.role() == ElementRole::Layer && selection.is_none() {
            return Err(Error::Data(
                format!(
                    "layer {:?} has no native text declaration",
                    self.reference.layer_slot()
                )
                .into(),
            ));
        }
        Ok(found.map(|(_, _, _, key, mut text)| {
            text.viewport = self.placed.as_deref().copied();
            (key, text)
        }))
    }
}

impl IndexedDrawnOps {
    fn matches_text_span(&self, span: &MemberSpan, selection: Option<&ElementSelection>) -> bool {
        match selection {
            None => true,
            Some(ElementSelection::RowSlot(n)) => {
                span.row_slot.is_some_and(|slot| slot as usize == *n)
            }
            Some(ElementSelection::RowId(n)) => span.row_id == Some(*n),
            Some(ElementSelection::Group(g)) => span
                .group_id
                .is_some_and(|i| self.group_palette[i as usize] == *g),
            Some(ElementSelection::Member(m)) => span
                .member_id
                .is_some_and(|i| self.member_palette[i as usize] == *m),
        }
    }

    fn text_at(&self, index: u32) -> Result<Option<TextOccurrence<'_>>> {
        let i = index as usize;
        let DrawOp::Text {
            capture: Some(capture),
            ..
        } = &self.ops[i]
        else {
            return Ok(None);
        };
        let command = capture
            .get()
            .ok_or_else(|| Error::Render("missing final command for native text".into()))?;
        let mut text = TextOccurrence::new(SelectedText::Placed(command.clone()));
        let mut head = self
            .op_scopes
            .get(i)
            .copied()
            .unwrap_or(self.ancestor_scope);
        while let Some(id) = head {
            let node = &self.scopes[id as usize];
            text.scopes.push(&node.kind);
            head = node.parent;
        }
        Ok(Some(text))
    }
}
