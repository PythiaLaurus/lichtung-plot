//! Sparse directives on the actual declaration. Direct fields stay on Element;
//! only independently clearable subfields and row exceptions need storage.

use super::{Element, ElementKind, ElementRef, ElementSelection, LocalTree};
use crate::elements::model::{ElementEdit, ElementEditField, LocalEditRecord};
use crate::elements::ops;
use crate::layout::fit::reserve_growth;
use crate::{Error, Result};
use std::collections::HashMap;
use std::sync::Arc;

// Keep row_id distinct from row_slot and preserve the address used to
// clear an edit after a detached declaration is mounted again.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Member {
    Layer(ElementSelection),
    Leaf(ElementSelection),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LocalEdits {
    declaration: Option<Box<LocalEditRecord>>,
    rows: HashMap<Member, LocalEditRecord>,
}

impl Element {
    pub(crate) fn local_record(&self) -> Option<&LocalEditRecord> {
        self.local_edits.as_ref()?.declaration.as_deref()
    }

    // A prepared authored declaration can inherit a host edit without
    // materializing its paint before the row or symbol is resolved.
    pub(crate) fn inherit_point_alpha(&mut self, alpha: &crate::alpha::AlphaEncoding) {
        let edits = Arc::make_mut(self.local_edits.get_or_insert_with(Default::default));
        let record = edits.declaration.get_or_insert_with(Default::default);
        record.point_alpha.get_or_insert_with(|| alpha.clone());
    }

    /// A detached guide has one declaration and no row edits. Keep its
    /// requests sparse for direct placement, or move them to a new host.
    pub(in crate::elements::ops) fn snapshot_guide_record(&mut self, record: &LocalEditRecord) {
        self.local_edits = Some(Arc::new(LocalEdits {
            declaration: Some(Box::new(record.clone())),
            ..LocalEdits::default()
        }));
    }

    pub(in crate::elements::ops) fn take_guide_record(&mut self) -> Option<LocalEditRecord> {
        self.get_guide()?;
        let edits = Arc::unwrap_or_clone(self.local_edits.take()?);
        edits.declaration.map(|record| *record)
    }

    pub(crate) fn local_rows(&self) -> Result<Vec<(usize, &LocalEditRecord)>> {
        let Some(edits) = &self.local_edits else {
            return Ok(Vec::new());
        };
        let mut rows = Vec::new();
        reserve_growth(&mut rows, edits.rows.len(), "local element row edits")?;
        for (member, record) in &edits.rows {
            let Member::Leaf(ElementSelection::RowSlot(index)) = member else {
                return Err(Error::Data(
                    "standalone local elements require row_slot selections".into(),
                ));
            };
            rows.push((*index, record));
        }
        rows.sort_unstable_by_key(|(slot, _)| *slot);
        Ok(rows)
    }

    pub(crate) fn local_row(&self, slot: usize) -> Option<&LocalEditRecord> {
        self.local_edits
            .as_ref()?
            .rows
            .get(&Member::Leaf(ElementSelection::RowSlot(slot)))
    }

    pub(in crate::elements::ops) fn snapshot_member(
        &mut self,
        layer: bool,
        selection: &ElementSelection,
        record: &LocalEditRecord,
    ) -> Result<()> {
        let rows = &mut Arc::make_mut(self.local_edits.get_or_insert_with(Default::default)).rows;
        rows.try_reserve(1)
            .map_err(|e| Error::Render(format!("snapshot row edits: {e}").into()))?;
        let key = if layer {
            Member::Layer(selection.clone())
        } else {
            Member::Leaf(selection.clone())
        };
        rows.insert(key, record.clone());
        Ok(())
    }

    pub(in crate::elements::ops) fn install_bracket_members(
        &mut self,
        layer: &crate::data::InstanceId,
        overrides: &mut HashMap<ops::OverrideKey, LocalEditRecord>,
    ) -> Result<()> {
        let Some(edits) = &mut self.local_edits else {
            return Ok(());
        };

        overrides
            .try_reserve(edits.rows.len())
            .map_err(|e| Error::Render(format!("installed row edits: {e}").into()))?;
        for (member, record) in &edits.rows {
            crate::operation::check()?;
            let (instance, selection) = match member {
                Member::Leaf(s) => (&self.id, s),
                Member::Layer(s) => (layer, s),
            };
            overrides.insert(
                ops::OverrideKey {
                    instance: instance.clone(),
                    occurrence: None,
                    selection: Some(selection.clone()),
                },
                record.clone(),
            );
        }
        self.local_edits = edits.declaration.as_ref().map(|record| {
            Arc::new(LocalEdits {
                declaration: Some(record.clone()),
                ..LocalEdits::default()
            })
        });
        Ok(())
    }

    pub(crate) fn apply_local(&mut self, row: Option<usize>, edits: &[ElementEdit]) -> Result<()> {
        use crate::orchestrator::elements_draw::element_local_fields_valid;
        let mut sparse = self
            .local_edits
            .take()
            .map(Arc::unwrap_or_clone)
            .unwrap_or_default();
        if let Some(slot) = row {
            sparse
                .rows
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("local row edits: {e}").into()))?;
            let key = Member::Leaf(ElementSelection::RowSlot(slot));
            let record = sparse.rows.entry(key.clone()).or_default();
            for edit in edits {
                record.apply(edit);
            }
            let mut effective = ops::direct_record(self, sparse.declaration.as_deref());
            effective.merge_from(record);
            ops::validate_effective_fields(&effective, edits)?;
            if record.is_empty() {
                sparse.rows.remove(&key);
            }
        } else {
            let mut record = sparse.declaration.take().map(|r| *r).unwrap_or_default();
            for edit in edits {
                ops::apply_element_field(self, &mut record, edit)?;
            }
            if !element_local_fields_valid(self)
                || (matches!(self.kind, ElementKind::PathText { .. })
                    && !crate::orchestrator::elements_draw::element_is_standalone_local(self)?)
            {
                return Err(Error::Data(
                    "edit requires a standalone local Element".into(),
                ));
            }
            ops::validate_effective_fields(&ops::direct_record(self, Some(&record)), edits)?;
            sparse.declaration = (!record.is_empty()).then(|| Box::new(record));
        }
        if sparse.declaration.is_some() || !sparse.rows.is_empty() {
            self.local_edits = Some(Arc::new(sparse));
        }
        Ok(())
    }
}

pub(crate) struct Target {
    pub(crate) path: Vec<usize>,
    row: Option<usize>,
}

impl LocalTree<'_> {
    pub(crate) fn target(&self, reference: &ElementRef, edits: &[ElementEdit]) -> Result<Target> {
        if reference.is_occurrence_restricted() {
            return Err(crate::Error::Data(
                "edit the local component declaration, not a single facet occurrence".into(),
            ));
        }
        let mut path = Vec::new();
        let node = self.walk(reference, |order| {
            reserve_growth(&mut path, 1, "local Element edit path")?;
            path.push(order);
            Ok(())
        })?;
        let row = match reference.selection() {
            Some(ElementSelection::RowSlot(slot)) => Some(*slot),
            _ => None,
        };
        if !edits.is_empty() {
            let props = node.properties(reference);
            for edit in edits {
                props.check(edit.field)?;
                if ops::edit_is_mapped(edit) {
                    return Err(Error::Data(
                        "local Element edits require fixed values, not mapped channels".into(),
                    ));
                }
                crate::orchestrator::elements_draw::validate_local_edit(edit)?;
            }
        }
        Ok(Target { path, row })
    }
}

pub(crate) fn check_targets(targets: &mut [Target]) -> Result<()> {
    // Ancestor prefixes and identical selections are adjacent in tree order.
    targets.sort_unstable_by(|a, b| a.path.cmp(&b.path).then(a.row.cmp(&b.row)));
    for pair in targets.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if b.path.starts_with(&a.path) && (a.path != b.path || a.row.is_none() || a.row == b.row) {
            return Err(Error::Data(
                "duplicate or overlapping local Element targets".into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn edit(
    root: &mut Element,
    targets: &mut [Target],
    edits: &[ElementEdit],
) -> Result<()> {
    check_targets(targets)?;
    for target in targets {
        crate::operation::check()?;
        let node = ops::descendant_mut(root, &target.path).expect("resolved local Element");
        node.apply_local(target.row, edits)?;
    }
    Ok(())
}

pub(crate) fn fields(element: &Element, selected: bool) -> Vec<ElementEditField> {
    // A standalone tree cannot contain a hosted path-text dependency.
    let mut fields = ops::authored_fields(element);
    if selected {
        if super::record::leaf(element) {
            fields.retain(|f| super::record::member_field(element, *f));
        } else {
            // Per-point marks share one transform, compositing and effect scope.
            use ElementEditField as F;
            fields.retain(|f| {
                !matches!(
                    f,
                    F::Transform | F::Clip | F::Blend | F::PathEffects | F::PlacementAnchor
                )
            });
        }
    }
    fields
}
