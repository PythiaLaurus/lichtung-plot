//! Read a directly mounted Element tree without preparing its layout or paint.
use super::{geometry_kinds_for_role, record, stale_ref_error, unknown_key_error};
use crate::elements::{
    Element, ElementInfo, ElementKind, ElementMount, ElementProperties, ElementQuery, ElementRef,
    ElementScope, ElementSelection, OccurrenceIdentity,
};
use crate::{Error, Result};

pub(crate) struct LocalTree<'a> {
    pub(crate) root: &'a Element,
    pub(crate) mount: ElementMount,
    pub(crate) owner: OccurrenceIdentity,
}

pub(crate) struct LocalNode<'a> {
    pub(crate) element: &'a Element,
    parent: Option<ElementRef>,
    order: usize,
}

impl<'a> LocalTree<'a> {
    fn reference(&self, el: &Element, parent: Option<&Element>) -> ElementRef {
        ElementScope {
            root: &self.owner.root,
            ancestors: &self.owner.ancestors,
            placement: &self.owner.placement,
            declaring_panel: &self.owner.declaring_panel,
            active_panel: &self.owner.declaring_panel,
        }
        .element(self.mount, parent.map(|p| &p.id), el)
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
        Ok(nodes
            .iter()
            .filter_map(|el| {
                let r = self.reference(el, parent);
                query.matches(&r, el.name.as_deref()).then_some(r)
            })
            .collect())
    }

    pub(crate) fn resolve(&self, r: &ElementRef) -> Result<LocalNode<'a>> {
        // Only descend into real groups. Keep an iterator per ancestor, even
        // for deeply nested responsive layouts or very wide sibling lists.
        let mut stack = vec![(
            None,
            None,
            std::slice::from_ref(self.root).iter().enumerate(),
        )];
        while let Some((grandparent, parent, siblings)) = stack.last_mut() {
            crate::operation::check()?;
            let Some((order, el)) = siblings.next() else {
                stack.pop();
                continue;
            };
            if &el.id == r.instance() {
                if !self.reference(el, *parent).same_declaration(r) || r.is_occurrence_restricted()
                {
                    return Err(stale_ref_error(r));
                }
                // Only explicit records have original slots, never generated strokes.
                if let Some(selection) = r.selection() {
                    let count = match &el.kind {
                        ElementKind::Point { x: Some(x), .. } => x.len(),
                        _ => record::count(el, None).unwrap_or_default(),
                    };
                    if !matches!(selection, ElementSelection::RowSlot(i) if *i < count) {
                        return Err(unknown_key_error(format!(
                            "no {selection:?} in local {:?}",
                            el.role()
                        )));
                    }
                }
                return Ok(LocalNode {
                    element: el,
                    parent: parent.map(|p| self.reference(p, *grandparent)),
                    order,
                });
            }
            if let ElementKind::Group { children } = &el.kind {
                let next = (*parent, Some(el), children.iter().enumerate());
                stack.push(next);
            }
        }
        Err(stale_ref_error(r))
    }
}

impl LocalNode<'_> {
    pub(crate) fn properties(&self, reference: &ElementRef) -> ElementProperties {
        if reference.selection().is_none() {
            return self.element.properties();
        }
        let mut props = super::selected_element_properties(self.element);
        if record::leaf(self.element) {
            props
                .supported
                .retain(|f| record::member_field(self.element, *f));
        }
        props
    }

    pub(crate) fn info(self, reference: &ElementRef) -> ElementInfo {
        ElementInfo {
            reference: reference.clone(),
            parent: self.parent,
            role: reference.role(),
            name: self.element.name.clone(),
            order: self.order,
            panel: reference.declaring_panel().clone(),
            occurrence: None,
            geometry_kinds: geometry_kinds_for_role(reference.role()),
            axis: None,
            side: None,
            visible: self.element.visible.unwrap_or(true),
            selection: reference.selection().cloned(),
            group_keys: Vec::new(),
            group_dimensions: Vec::new(),
            member_kinds: Vec::new(),
            editable_fields: Vec::new(),
            data_roles: self.element.data_roles(),
        }
    }
}
