//! Only a selected capture carries its own association. Scopes and operation
//! offsets are local to that capture, even for a layer assembled from children.
use super::{
    DrawOp, DrawnElement, DrawnEntry, DrawnPayload, ElementRef, ElementRole, ElementSelection,
    GroupKey, MemberKey,
};
use crate::elements::drawn_store::{FragmentStream, MemberSpan};
use crate::elements::picking::PickCollector;
use crate::elements::{GeometryKind, PickedElement};
use crate::{Error, Result};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(super) struct Fragment {
    pub(super) ops: Vec<DrawOp>,
    pub(super) parts: Vec<Part>,
}

pub(super) struct Part {
    start: usize,
    declaration: ElementRef,
    panel: crate::layout::PanelPath,
    selection: Option<ElementSelection>,
    spans: Vec<MemberSpan>,
    groups: Arc<[GroupKey]>,
    keys: Arc<[MemberKey]>,
}

impl Fragment {
    pub(super) fn append(
        &mut self,
        entry: &DrawnEntry,
        selection: Option<&ElementSelection>,
    ) -> Result<()> {
        let (stream, groups, keys) = match &entry.payload {
            DrawnPayload::Owned(ops) => (
                FragmentStream {
                    ops: ops.to_vec(),
                    members: Vec::new(),
                },
                Arc::from([]),
                Arc::from([]),
            ),
            DrawnPayload::Indexed(index) => {
                let stream = match selection {
                    Some(sel) if entry.reference.selection() != Some(sel) => {
                        index.extract_member(sel)?
                    }
                    _ => index.materialize_all()?,
                };
                (
                    stream,
                    index.group_palette.clone(),
                    index.member_palette.clone(),
                )
            }
        };
        if stream.ops.is_empty() {
            return Ok(());
        }
        crate::layout::fit::reserve_growth(&mut self.parts, 1, "fragment capture parts")?;
        self.parts.push(Part {
            start: self.ops.len(),
            declaration: entry.reference.clone(),
            panel: entry.panel.clone(),
            selection: selection.or(entry.reference.selection()).cloned(),
            spans: stream.members,
            groups,
            keys,
        });
        if self.ops.is_empty() {
            self.ops = stream.ops;
        } else {
            crate::layout::fit::reserve_growth(
                &mut self.ops,
                stream.ops.len(),
                "fragment operations",
            )?;
            self.ops.extend(stream.ops);
        }
        Ok(())
    }
}

impl DrawnElement {
    pub(crate) fn placement_source(
        &self,
        picks: Option<&mut PickCollector>,
    ) -> Result<crate::composition::FixedSource> {
        if let Some(picks) = picks {
            self.capture_picks(picks)?;
        }
        crate::composition::FixedSource::from_drawn(self)
    }

    fn capture_picks(&self, picks: &mut PickCollector) -> Result<()> {
        let Some(bounds) = self.ink_bounds() else {
            return Ok(());
        };
        let mut owners = Owners {
            parts: &self.parts,
            span: 0,
            ids: HashMap::new(),
            picks,
        };
        let scene = super::pick_ops(
            &self.ops,
            bounds,
            self.source_root_height,
            None,
            self.view.as_ref().map(|v| v.view),
            Some(&mut owners),
        )?;
        picks.set_scene(scene);
        Ok(())
    }
}

pub(super) struct Owners<'a> {
    parts: &'a [Part],
    span: usize,
    ids: HashMap<(Option<ElementSelection>, Option<u32>), u32>,
    picks: &'a mut PickCollector,
}

impl Owners<'_> {
    pub(super) fn owner(&mut self, index: usize, op: &DrawOp) -> Result<Option<u32>> {
        while self.parts.get(1).is_some_and(|next| next.start <= index) {
            self.parts = &self.parts[1..];
            self.span = 0;
            self.ids.clear();
        }
        let Some(part) = self.parts.first() else {
            return Ok(None);
        };
        let Some(kind) = kind(part.declaration.role(), op) else {
            return Ok(None);
        };
        let local = index - part.start;
        while part
            .spans
            .get(self.span)
            .is_some_and(|span| span.end as usize <= local)
        {
            self.span += 1;
        }
        let span = part
            .spans
            .get(self.span)
            .filter(|span| span.start as usize <= local);
        let key = span.and_then(|s| s.member_id);
        let member =
            key.map(|id| part.keys[id as usize].clone())
                .or_else(|| match &part.selection {
                    Some(ElementSelection::Member(key)) => Some(key.clone()),
                    _ => None,
                });
        let selected = span
            .and_then(|s| {
                s.row_id
                    .map(ElementSelection::RowId)
                    .or_else(|| member.clone().map(ElementSelection::Member))
                    .or_else(|| {
                        s.row_slot
                            .map(|slot| ElementSelection::RowSlot(slot as usize))
                    })
                    .or_else(|| {
                        s.group_id
                            .map(|id| ElementSelection::Group(part.groups[id as usize].clone()))
                    })
            })
            .or_else(|| part.selection.clone());
        let identity = (selected, key);
        if let Some(&id) = self.ids.get(&identity) {
            self.picks.add_owner_geometry_kind(id, kind);
            return Ok(Some(id));
        }
        let declaration = &part.declaration;
        let reference = match &identity.0 {
            Some(ElementSelection::RowId(id)) => declaration.row_id(*id),
            Some(ElementSelection::RowSlot(slot)) => declaration.row_slot(*slot),
            Some(ElementSelection::Member(key)) => declaration.member(key.clone()),
            Some(ElementSelection::Group(group)) => declaration.group(group.clone()),
            None => declaration.clone(),
        };
        let source_rows = match &identity.0 {
            Some(ElementSelection::RowId(id)) => Some(crate::data::SourceRows::new([*id])?),
            _ => None,
        };
        let panel = &part.panel;
        let id = self
            .picks
            .register_authored_owner(
                panel,
                PickedElement {
                    placement_index: None,
                    frame_id: self.picks.frame_id(),
                    panel: panel.clone(),
                    layer_slot: declaration.layer_slot(),
                    role: declaration.role(),
                    geometry_kinds: vec![kind],
                    declaration: Some(declaration.declaration()),
                    reference: Some(reference),
                    group_key: span
                        .and_then(|s| s.group_id)
                        .map(|id| part.groups[id as usize].clone()),
                    source_members: None,
                    source_rows,
                    member_key: member,
                    data_position: None,
                    draw_order: 0,
                    ink_bounds: None,
                    visible_bounds: None,
                    parts: Vec::new(),
                },
            )
            .ok_or_else(|| Error::Render("fragment pick owner overflow".into()))?;
        self.ids
            .try_reserve(1)
            .map_err(|e| Error::Render(format!("fragment pick owners: {e}").into()))?;
        self.ids.insert(identity, id);
        Ok(Some(id))
    }
}

fn kind(role: ElementRole, op: &DrawOp) -> Option<GeometryKind> {
    Some(match op {
        DrawOp::Path(_) => match role {
            ElementRole::Point | ElementRole::StemHead => GeometryKind::Point,
            ElementRole::Line => GeometryKind::Line,
            ElementRole::Rectangle => GeometryKind::Rectangle,
            ElementRole::Polygon => GeometryKind::Polygon,
            ElementRole::Segment | ElementRole::Stem => GeometryKind::Segment,
            _ => GeometryKind::Path,
        },
        DrawOp::Text { .. } => GeometryKind::Text,
        DrawOp::Image(_) | DrawOp::Frozen(_) => GeometryKind::Image,
        _ => return None,
    })
}
