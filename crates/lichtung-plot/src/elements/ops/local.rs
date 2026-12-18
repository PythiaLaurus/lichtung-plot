//! Access a directly mounted Element tree without preparing its layout or paint.
pub(super) mod component;
mod edits;
mod structure;
pub(crate) use edits::{check_targets, edit, fields, LocalEdits, Target};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};
pub(crate) use structure::{remove, Siblings};

use super::{geometry_kinds_for_role, record, stale_ref_error, unknown_key_error};
use crate::data::InstanceId;
use crate::elements::{
    Element, ElementInfo, ElementKind, ElementMount, ElementProperties, ElementQuery, ElementRef,
    ElementScope, ElementSelection, OccurrenceIdentity,
};
use crate::layout::fit::reserve_growth;
use crate::{Error, Result};

#[derive(Debug)]
struct Edge {
    parent: InstanceId,
    order: usize,
}

type Edges = HashMap<InstanceId, Edge>;

/// Derived from one immutable installation. A structural replacement starts
/// cold. Neither the index nor the handles store nodes or full child paths.
#[derive(Clone, Debug, Default)]
pub(crate) struct LocalIndex(OnceLock<Arc<Edges>>);

impl LocalIndex {
    /// A scientific installation has a real Layer or a private training
    /// Layer above its Elements. Both use the same immutable parent edges.
    pub(super) fn layer_path(
        &self,
        layer: &crate::elements::AuthoredLayer,
        reference: &ElementRef,
    ) -> Result<Vec<usize>> {
        let edges = self.edges(&layer.id, &layer.elements)?;
        let mut id = reference.instance();
        let mut path = Vec::new();
        while id != &layer.id {
            crate::operation::check()?;
            let edge = edges.get(id).ok_or_else(|| stale_ref_error(reference))?;
            reserve_growth(&mut path, 1, "scientific component ancestor path")?;
            path.push(edge.order);
            id = &edge.parent;
        }
        path.reverse();
        Ok(path)
    }

    fn edges(&self, root: &InstanceId, children: &[Element]) -> Result<&Edges> {
        if let Some(edges) = self.0.get() {
            return Ok(edges);
        }
        let mut edges = Edges::new();
        let mut stack = Vec::new();
        reserve_growth(&mut stack, 1, "local Element index stack")?;
        stack.push((root, children.iter().enumerate()));
        while let Some((parent, siblings)) = stack.last_mut() {
            crate::operation::check()?;
            let Some((order, child)) = siblings.next() else {
                stack.pop();
                continue;
            };
            edges.try_reserve(1).map_err(|e| {
                Error::Render(format!("local Element index allocation: {e}").into())
            })?;
            edges.insert(
                child.id.clone(),
                Edge {
                    parent: (*parent).clone(),
                    order,
                },
            );
            if let Some(children) = child.get_elements() {
                reserve_growth(&mut stack, 1, "local Element index stack")?;
                stack.push((&child.id, children.iter().enumerate()));
            }
        }
        // Cancellation or allocation failure never publishes a partial index.
        Ok(self.0.get_or_init(|| Arc::new(edges)))
    }
}

pub(crate) struct LocalTree<'a> {
    pub(crate) root: &'a Element,
    pub(crate) index: &'a LocalIndex,
    pub(crate) mount: ElementMount,
    pub(crate) owner: OccurrenceIdentity,
    pub(crate) order: usize,
}

pub(crate) struct LocalNode<'a> {
    pub(crate) element: &'a Element,
    parent: Option<ElementRef>,
    order: usize,
}

impl<'a> LocalTree<'a> {
    pub(crate) fn component(
        desc: &'a crate::builder::PlotDescription,
        root: &InstanceId,
        ancestors: &crate::elements::AncestorChain,
        placement: &InstanceId,
        declaring_panel: &crate::layout::PanelPath,
        reference: &ElementRef,
    ) -> Result<Option<Self>> {
        let Some(id) = reference.component_root() else {
            return Ok(None);
        };
        super::check_reference_owner(root, ancestors, placement, declaring_panel, reference)?;
        if desc.component_birth() == Some(id) {
            // Already routed to the installed scientific host.
            return Ok(None);
        }
        let (order, source) = desc
            .element_component(id)
            .ok_or_else(|| stale_ref_error(reference))?;
        if reference.is_occurrence_restricted() {
            let steps = reference
                .panel()
                .steps()
                .strip_prefix(declaring_panel.steps())
                .ok_or_else(|| stale_ref_error(reference))?;
            if desc.check_panel(steps).is_err()
                || !desc.component_at_panel(
                    desc.component_order_spec()[order],
                    reference.panel(),
                    declaring_panel,
                )
            {
                return Err(stale_ref_error(reference));
            }
        }
        let owner = OccurrenceIdentity {
            root: root.clone(),
            ancestors: ancestors.clone(),
            placement: placement.clone(),
            declaring_panel: declaring_panel.clone(),
        };
        Ok(Some(source.tree(owner, order)))
    }

    fn scope(&self) -> ElementScope<'_> {
        ElementScope {
            root: &self.owner.root,
            ancestors: &self.owner.ancestors,
            placement: &self.owner.placement,
            declaring_panel: &self.owner.declaring_panel,
            active_panel: &self.owner.declaring_panel,
        }
    }

    fn reference(
        &self,
        el: &Element,
        parent: Option<&Element>,
        active_panel: &crate::layout::PanelPath,
    ) -> ElementRef {
        ElementScope {
            active_panel,
            ..self.scope()
        }
        .element(self.mount.clone(), parent.map(|p| &p.id), el)
    }

    pub(crate) fn query(&self, query: &ElementQuery) -> Result<Vec<ElementRef>> {
        if query
            .parent
            .as_ref()
            .is_some_and(|r| r.selection().is_some())
        {
            return Err(Error::Data(
                "cannot query children of a member selection; use its declaration".into(),
            ));
        }
        let parent = query.parent.as_ref().map(|r| self.resolve(r)).transpose()?;
        let (nodes, parent) = match parent {
            None => (std::slice::from_ref(self.root), None),
            Some(node) => (
                node.element.get_elements().unwrap_or_default(),
                Some(node.element),
            ),
        };
        let mut out = Vec::new();
        for el in nodes {
            crate::operation::check()?;
            let panel = query
                .parent
                .as_ref()
                .map_or(&self.owner.declaring_panel, ElementRef::panel);
            let reference = self.reference(el, parent, panel);
            if query.matches(&reference, el.name.as_deref()) {
                reserve_growth(&mut out, 1, "local Element query results")?;
                out.push(reference);
            }
        }
        Ok(out)
    }

    pub(crate) fn resolve(&self, r: &ElementRef) -> Result<LocalNode<'a>> {
        self.walk(r, |_| Ok(()))
    }

    fn walk(
        &self,
        r: &ElementRef,
        mut step: impl FnMut(usize) -> Result<()>,
    ) -> Result<LocalNode<'a>> {
        crate::operation::check()?;
        let stale = || stale_ref_error(r);
        let mut element = self.root;
        let mut parent = None;
        let mut grandparent = None;
        let mut order = self.order;
        if r.parent_id().is_some() {
            let edges = self
                .index
                .edges(&self.root.id, self.root.get_elements().unwrap_or_default())?;
            let leaf = edges.get(r.instance()).ok_or_else(stale)?;
            // Keep only this lookup's ancestors. Direct children need no stack.
            let mut ancestors = Vec::new();
            let mut id = &leaf.parent;
            while id != &self.root.id {
                let edge = edges.get(id).ok_or_else(stale)?;
                reserve_growth(&mut ancestors, 1, "local Element ancestor path")?;
                ancestors.push(edge);
                id = &edge.parent;
            }
            for edge in ancestors.into_iter().rev().chain([leaf]) {
                crate::operation::check()?;
                if element.id != edge.parent {
                    return Err(stale());
                }
                grandparent = parent;
                parent = Some(element);
                order = edge.order;
                step(order)?;
                element = element
                    .get_elements()
                    .and_then(|children| children.get(order))
                    .ok_or_else(stale)?;
            }
        }
        // A position locates a candidate, never establishes its identity.
        if !self
            .reference(element, parent, r.panel())
            .same_declaration(r)
        {
            return Err(stale());
        }
        if let Some(selection) = r.selection() {
            let count = row_count(element);
            if !matches!(selection, ElementSelection::RowSlot(i) if *i < count) {
                return Err(unknown_key_error(format!(
                    "no {selection:?} in local {:?}",
                    element.role()
                )));
            }
        }
        Ok(LocalNode {
            element,
            parent: parent.map(|p| self.reference(p, grandparent, r.panel())),
            order,
        })
    }
}

pub(crate) fn row_count(element: &Element) -> usize {
    match &element.kind {
        ElementKind::Point { x: Some(x), .. } => x.len(),
        _ => record::count(element, None).unwrap_or_default(),
    }
}

impl LocalNode<'_> {
    pub(crate) fn properties(&self, reference: &ElementRef) -> ElementProperties {
        let record = match reference.selection() {
            Some(ElementSelection::RowSlot(slot)) => {
                self.element.local_row(*slot).cloned().unwrap_or_default()
            }
            _ => super::direct_record(self.element, self.element.local_record()),
        };
        ElementProperties {
            label: format!("element role '{}'", self.element.role().as_str()),
            supported: edits::fields(self.element, reference.selection().is_some()),
            ambiguous: HashMap::new(),
            record,
        }
    }

    pub(crate) fn info(self, reference: &ElementRef) -> ElementInfo {
        ElementInfo {
            reference: reference.clone(),
            parent: self.parent,
            role: reference.role(),
            name: self.element.name.clone(),
            order: self.order,
            panel: reference.declaring_panel().clone(),
            occurrence: reference
                .is_occurrence_restricted()
                .then(|| reference.panel().clone()),
            geometry_kinds: if self.element.get_connector().is_some() {
                vec![crate::elements::GeometryKind::Path]
            } else {
                geometry_kinds_for_role(reference.role())
            },
            axis: None,
            side: None,
            visible: self.element.visible.unwrap_or(true)
                && !matches!(reference.selection(), Some(ElementSelection::RowSlot(slot)) if self.element.local_row(*slot).is_some_and(|r| r.visible == Some(false))),
            selection: reference.selection().cloned(),
            group_keys: Vec::new(),
            group_dimensions: Vec::new(),
            member_kinds: Vec::new(),
            editable_fields: edits::fields(self.element, reference.selection().is_some()),
            data_roles: self.element.data_roles(),
        }
    }
}
