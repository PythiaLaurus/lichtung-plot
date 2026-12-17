//! Structural edits operate on paths verified against one immutable installation.
//! No edit changes the identity of a surviving node.

use super::{edits::check_targets, Element, ElementKind, LocalTree, Target};
use crate::elements::{ops, ElementRef, ElementSnapshot, LayerAnchor, LayerOrder};
use crate::{Error, Result};
use std::collections::HashSet;

impl LocalTree<'_> {
    pub(crate) fn declaration(&self, reference: &ElementRef) -> Result<Target> {
        let target = self.target(reference, &[])?;
        if reference.selection().is_some() {
            return Err(Error::Data(
                "structural edits require a declaration, not a member".into(),
            ));
        }
        Ok(target)
    }

    pub(crate) fn movement(&self, refs: &[ElementRef], order: &LayerOrder) -> Result<Movement> {
        let first = &refs[0];
        let mut parent = self.declaration(first)?.path;
        let Some(index) = parent.pop() else {
            return Err(panel_order_error());
        };
        let mut selected = HashSet::new();
        selected
            .try_reserve(refs.len())
            .map_err(|e| Error::Render(format!("local movement: {e}").into()))?;
        selected.insert(index);
        let sibling = |r: &ElementRef| {
            let node = self.resolve(r)?;
            if r.selection().is_some() || r.parent_id() != first.parent_id() {
                return Err(Error::Data(
                    "move_elements requires direct sibling declarations in one group".into(),
                ));
            }
            Ok(node.order)
        };
        for r in &refs[1..] {
            if !selected.insert(sibling(r)?) {
                return Err(Error::Data("duplicate local movement target".into()));
            }
        }
        let position = match order {
            LayerOrder::Above => ops::ReorderTarget::End,
            LayerOrder::Below => ops::ReorderTarget::Start,
            LayerOrder::Before(anchor) | LayerOrder::After(anchor) => {
                let LayerAnchor::Ref(reference) = anchor else {
                    return Err(Error::Data(
                        "a local group has no scientific layer slots".into(),
                    ));
                };
                let index = sibling(reference)?;
                if selected.contains(&index) {
                    return Err(Error::Data(
                        "the movement anchor cannot be a moved element".into(),
                    ));
                }
                if matches!(order, LayerOrder::Before(_)) {
                    ops::ReorderTarget::Before(index)
                } else {
                    ops::ReorderTarget::After(index)
                }
            }
        };
        Ok(Movement {
            parent,
            selected,
            position,
        })
    }
}

fn panel_order_error() -> Error {
    Error::Data(
        "a panel root is not a group child; edit the grid anchor or free panel instead".into(),
    )
}

pub(crate) struct Movement {
    parent: Vec<usize>,
    selected: HashSet<usize>,
    position: ops::ReorderTarget,
}

fn children_mut<'a>(root: &'a mut Element, path: &[usize]) -> &'a mut Vec<Element> {
    let parent = ops::descendant_mut(root, path).expect("resolved parent");
    let ElementKind::Group { children } = &mut parent.kind else {
        unreachable!("parent of a local child is a group")
    };
    children
}

impl Movement {
    pub(crate) fn apply(self, root: &mut Element) -> bool {
        ops::reorder_siblings(
            children_mut(root, &self.parent),
            &self.selected,
            self.position,
        )
    }
}

pub(crate) fn remove(root: &mut Element, targets: &mut [Target]) -> Result<()> {
    check_targets(targets)?;
    if targets.first().is_some_and(|t| t.path.is_empty()) {
        return Err(panel_order_error());
    }
    // Process deeper groups before compacting their ancestors. Even when
    // selections interleave with retained branches, each list is visited once.
    let parent = |t: &Target| t.path.len() - 1;
    targets.sort_unstable_by(|a, b| parent(b).cmp(&parent(a)).then(a.path.cmp(&b.path)));
    for group in targets.chunk_by(|a, b| a.path[..parent(a)] == b.path[..parent(b)]) {
        crate::operation::check()?;
        let depth = parent(&group[0]);
        let children = children_mut(root, &group[0].path[..depth]);
        let mut remove = group.iter().map(|target| target.path[depth]).peekable();
        let mut index = 0;
        children.retain(|_| {
            let keep = remove.next_if_eq(&index).is_none();
            index += 1;
            keep
        });
    }
    Ok(())
}

impl Target {
    pub(crate) fn replace(&self, root: &mut Element, replacement: ElementSnapshot) -> Result<()> {
        let ElementSnapshot::Element(mut element) = replacement else {
            return Err(Error::Data(
                "a local Element can only be replaced by an Element".into(),
            ));
        };
        if !crate::orchestrator::elements_draw::element_is_standalone_local(&element) {
            return Err(Error::Data(
                "replacement requires an unhosted standalone local Element".into(),
            ));
        }
        element.visit_text(&mut crate::Text::validate_content)?;
        let slot = ops::descendant_mut(root, &self.path).expect("resolved local Element");
        element.name = slot.name.take();
        *slot = element.with_fresh_identity();
        Ok(())
    }
}
