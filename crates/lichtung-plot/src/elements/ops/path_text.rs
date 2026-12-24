//! Live path-label dependencies on terminal native paths and scientific lines.

use super::{
    authored_declarations, element_at_path, resolve_ref, AuthoredLayer, Element, ElementKind,
    ElementRef, ElementRole, Error, InstanceId, PanelPath, PlotDescription, PlotKind,
    ResolvedTarget, Result,
};
use crate::data::GroupKey;
use crate::elements::{
    path_text::conflicting_layout, AncestorChain, ElementEditField, ElementSelection,
    ElementSnapshot, LayerDeclaration, LayerSlot, PathTextCarrier, PathTextGuide,
};
use std::collections::HashSet;

pub(crate) fn repeated(el: &Element) -> bool {
    matches!(&el.kind, ElementKind::PathText { guide, .. } if guide.repeat_groups)
}

/// All operations that write a carrier reference must descend the same
/// group boundaries, including when the root is a detached group snapshot.
pub(crate) fn visit_labels_mut(
    elements: &mut [Element],
    visit: &mut impl FnMut(&mut PathTextGuide, &crate::Text) -> Result<()>,
) -> Result<()> {
    super::visit_authored_mut(elements, |el| {
        match &mut el.kind {
            ElementKind::Markers { symbol, .. } if needs_owner(symbol, true) => {
                return Err(Error::Data(
                    "referenced or LayerXY pathtext cannot be stamped as a marker prototype".into(),
                ));
            }
            ElementKind::PathText { guide, text } => visit(guide, text)?,
            _ => {}
        }
        Ok(())
    })
}

/// A layer is shorthand only for a unique text leaf. Never borrow a
/// sibling's row-backed group domain for the label (or vice versa).
pub(crate) fn label(layer: &AuthoredLayer) -> Option<&Element> {
    if layer.hue.is_some() || layer.group.is_some() {
        return None;
    }
    let mut texts =
        authored_declarations(&layer.elements).filter(|el| el.kind.declared_text().is_some());
    let el = texts.next()?;
    (repeated(el) && texts.next().is_none()).then_some(el)
}

fn repeat_error() -> Error {
    Error::Data("pathtext repeat_groups requires an unselected native polyline or scientific Line or LinePath with original connection groups".into())
}

pub(crate) fn resolve_installed_guide<'a>(
    desc: &'a PlotDescription,
    scope: Scope<'_>,
    reference: &'a ElementRef,
    repeat: bool,
) -> Result<Carrier<'a>> {
    resolve_guide_with(desc, scope, reference, repeat, true)
}

fn resolve_guide_with<'a>(
    desc: &'a PlotDescription,
    scope: Scope<'_>,
    reference: &'a ElementRef,
    repeat: bool,
    installed: bool,
) -> Result<Carrier<'a>> {
    let carrier = if installed {
        resolve_installed(desc, scope, reference)?
    } else {
        resolve(desc, scope, reference)?
    };
    if repeat {
        let grouped = match &carrier {
            Carrier::Native(path) => path.group.is_none() && path.domain().is_some(),
            Carrier::Line { source, group, .. } => {
                group.is_none() && source.line_group_domain().is_some()
            }
        };
        if !grouped {
            return Err(repeat_error());
        }
    }
    Ok(carrier)
}

/// Structural edits may preserve the layer but change which leaf it
/// delegates its original group or row selections to.
pub(super) fn prune_delegated_edits(before: &PlotDescription, after: &mut PlotDescription) {
    if after.payload.element_overrides.is_empty() {
        return;
    }
    let mut retired_rows = HashSet::new();
    let mut changed: std::collections::HashMap<_, _> = before
        .added_layers_spec()
        .iter()
        .filter_map(|e| e.as_authored())
        .map(|l| {
            (
                &l.id,
                (
                    (label(l).map(|el| &el.id), super::polyline::shared(l)),
                    super::record::domain(l),
                ),
            )
        })
        .collect();
    if changed.is_empty() {
        return;
    }
    for layer in after
        .added_layers_spec()
        .iter()
        .filter_map(|e| e.as_authored())
    {
        if let Some((previous, rows)) = changed.get(&layer.id) {
            if super::record::domain(layer) != *rows {
                retired_rows.insert(layer.id.clone());
            }
            if (
                label(layer).map(|el| &el.id),
                super::polyline::shared(layer),
            ) == *previous
            {
                changed.remove(&layer.id);
            }
        }
    }
    after
        .payload_mut()
        .element_overrides
        .retain(|key, _| match key.selection {
            Some(ElementSelection::RowSlot(_) | ElementSelection::RowId(_)) => {
                !retired_rows.contains(&key.instance)
            }
            Some(ElementSelection::Group(_)) => !changed.contains_key(&key.instance),
            _ => true,
        });
}

pub(crate) fn dependency(el: &Element) -> Option<&ElementRef> {
    if let ElementKind::PathText { guide, .. } = &el.kind {
        if let PathTextCarrier::Element(reference) = &guide.carrier {
            return Some(reference);
        }
    }
    None
}

/// The stored dependency is always a leaf, even when supplied as a layer.
/// Check both births before following it into an installed scientific source.
pub(crate) fn installed<'a>(
    host: &'a PlotDescription,
    el: &Element,
) -> Option<(usize, &'a crate::builder::ScientificLayer)> {
    let r = dependency(el)?;
    if r.role() != ElementRole::Line {
        return None;
    }
    let LayerSlot::Added(slot) = r.layer_slot()? else {
        return None;
    };
    let sci = host
        .added_layers_spec()
        .iter()
        .find(|entry| entry.slot == slot)?
        .as_scientific()?;
    let source = &sci.source;
    (r.parent_id() == Some(&source.identity)
        && source
            .payload
            .primary_child_ids
            .get(ElementRole::Line, None, 0)
            == Some(r.instance()))
    .then_some((slot, sci))
}

pub(crate) fn line_source<'a>(
    host: &'a PlotDescription,
    el: &Element,
) -> Option<&'a PlotDescription> {
    match dependency(el)?.layer_slot()? {
        LayerSlot::Primary => Some(host),
        LayerSlot::Added(_) => installed(host, el).map(|(_, sci)| &sci.source),
    }
}

pub(crate) fn native_line<'a>(
    host: &'a PlotDescription,
    label: &Element,
) -> Option<NativePath<'a>> {
    let r = dependency(label)?;
    if r.role() != ElementRole::Line {
        return None;
    }
    let LayerSlot::Added(slot) = r.layer_slot()? else {
        return None;
    };
    let layer = host
        .added_layers_spec()
        .iter()
        .find(|entry| entry.slot == slot)?
        .as_authored()?;
    let path = NativePath::by_id(layer, r.instance()).ok()?;
    (super::polyline::leaf(path.leaf) && r.parent_id() == Some(path.parent())).then_some(path)
}

pub(crate) fn label_domain(
    host: &PlotDescription,
    label: &Element,
) -> Option<std::sync::Arc<crate::data::group_key::LineGroupDomain>> {
    line_source(host, label)
        .and_then(PlotDescription::line_group_domain)
        .or_else(|| native_line(host, label)?.domain())
}

pub(super) fn contains_dependency(el: &Element) -> bool {
    needs_owner(el, false)
}

// A marker prototype has neither a layer of its own nor a live carrier.
fn needs_owner(el: &Element, include_layer: bool) -> bool {
    let mut pending = Vec::new();
    let mut node = el;
    loop {
        match &node.kind {
            ElementKind::Group { children } => pending.extend(children),
            ElementKind::Markers { symbol, .. } => pending.push(symbol),
            _ if repeated(node)
                || dependency(node).is_some()
                || (include_layer && node.kind.layer_xy_guide()) =>
            {
                return true
            }
            _ => {}
        }
        let Some(next) = pending.pop() else {
            return false;
        };
        node = next;
    }
}

pub(crate) fn has_reference(layer: &AuthoredLayer) -> bool {
    layer.elements.iter().any(contains_dependency)
}

fn has_dependencies(desc: &PlotDescription) -> bool {
    desc.added_layers_spec()
        .iter()
        .filter_map(|entry| entry.as_authored())
        .any(has_reference)
}

/// The declaration owner used by queries, structural edits and frozen capture.
/// An occurrence (for example a facet) doesn't own the shared declarations.
#[derive(Clone, Copy)]
pub(crate) struct Scope<'a> {
    pub root: &'a InstanceId,
    pub ancestors: &'a AncestorChain,
    pub placement: &'a InstanceId,
    pub declaring_panel: &'a PanelPath,
}

impl<'a> Scope<'a> {
    fn plot(desc: &'a PlotDescription, panel: &'a PanelPath) -> Self {
        Self {
            root: &desc.identity,
            ancestors: &AncestorChain::EMPTY,
            placement: &desc.identity,
            declaring_panel: panel,
        }
    }

    fn installed_for(&self, reference: &'a ElementRef) -> Option<Self> {
        if reference.placement_id() != self.placement {
            return None;
        }
        let scope_anc = self.ancestors.as_slice();
        let ref_anc = reference.ancestors().as_slice();
        if ref_anc.len() > scope_anc.len() || !scope_anc.ends_with(ref_anc) {
            return None;
        }
        let scope_steps = self.declaring_panel.steps();
        let ref_steps = reference.declaring_panel().steps();
        if !scope_steps.ends_with(ref_steps) {
            return None;
        }
        let mounted_local_root =
            !scope_steps.is_empty() && ref_steps.is_empty() && ref_anc.is_empty();
        if ref_anc.len() == scope_anc.len()
            && reference.root_id() != self.root
            && !mounted_local_root
        {
            return None;
        }
        if scope_steps.is_empty() {
            if !ref_steps.is_empty() || reference.root_id() != self.root {
                return None;
            }
        } else if ref_steps.is_empty() {
            if !ref_anc.is_empty() {
                return None;
            }
        } else if ref_steps.len() != ref_anc.len() + 1 {
            return None;
        }
        Some(Self {
            root: reference.root_id(),
            ancestors: reference.ancestors(),
            placement: self.placement,
            declaring_panel: reference.declaring_panel(),
        })
    }
}

pub(crate) enum Carrier<'a> {
    Native(NativePath<'a>),
    Line {
        source: &'a PlotDescription,
        id: &'a InstanceId,
        group: Option<&'a GroupKey>,
    },
}

/// Indices are ephemeral: resolve them from the live leaf on every access.
/// An override-patched copy has exactly the same structure.
pub(crate) struct NativePath<'a> {
    pub layer: &'a AuthoredLayer,
    pub leaf: &'a Element,
    pub group: Option<&'a GroupKey>,
    /// Original slot for an independent source record, resolved anew
    /// from the stored selection in the current declaration.
    pub row: Option<usize>,
    indices: Vec<usize>,
}

impl<'a> NativePath<'a> {
    pub(crate) fn by_id(layer: &'a AuthoredLayer, id: &InstanceId) -> Result<Self> {
        let indices = super::find_element_path_by_id(&layer.elements, id)?;
        if indices.is_empty() {
            return Err(Error::Data(
                "pathtext carrier is absent from its owning layer".into(),
            ));
        }
        Self::new(layer, indices)
    }

    fn new(layer: &'a AuthoredLayer, indices: Vec<usize>) -> Result<Self> {
        let leaf = element_at_path(layer, &indices).expect("resolved leaf");
        match &leaf.kind {
            ElementKind::Path { .. } => {}
            _ if super::record::carrier(leaf) => {}
            ElementKind::Line { x, y, .. } => {
                if (x.is_none() || y.is_none()) && (layer.x.is_none() || layer.y.is_none()) {
                    return Err(Error::Data(
                        "pathtext Element::line requires both x and y columns on its layer".into(),
                    ));
                }
            }
            _ => {
                return Err(Error::Data(
                    "pathtext carrier must be a native path, segment, arc, curve or polyline leaf"
                        .into(),
                ))
            }
        }
        if (matches!(leaf.kind, ElementKind::Path { .. })
            && (layer.split.is_some() || layer.split_col.is_some()))
            || leaf.viewport.is_some()
        {
            return Err(Error::Data(
                "pathtext carrier with splitting or a leaf viewport is unsupported".into(),
            ));
        }
        Ok(Self {
            layer,
            leaf,
            group: None,
            row: None,
            indices,
        })
    }

    fn domain(&self) -> Option<std::sync::Arc<crate::data::group_key::LineGroupDomain>> {
        if super::polyline::leaf(self.leaf) {
            super::polyline::domain(self.layer)
        } else {
            None
        }
    }

    fn parent(&self) -> &'a InstanceId {
        let parents = &self.indices[..self.indices.len() - 1];
        element_at_path(self.layer, parents).map_or(&self.layer.id, |group| &group.id)
    }

    pub(crate) fn chain<'b>(
        &'b self,
        layer: &'b AuthoredLayer,
    ) -> impl Iterator<Item = &'b Element> {
        let mut elements = layer.elements.as_slice();
        self.indices.iter().map(move |&index| {
            let el = &elements[index];
            if let ElementKind::Group { children } = &el.kind {
                elements = children;
            }
            el
        })
    }
}

/// Groups are transparent to layer shorthand; marker symbols are prototypes,
/// not single declarations. Other line-like candidates still make it ambiguous.
fn unique_candidate(elements: &[Element]) -> Result<&Element> {
    let mut candidates = authored_declarations(elements).filter(|el| {
        super::record::carrier(el)
            || matches!(el.kind, ElementKind::Path { .. } | ElementKind::Line { .. })
    });
    let leaf = candidates
        .next()
        .ok_or_else(|| Error::Data("pathtext carrier layer has no native path".into()))?;
    if candidates.next().is_some() {
        return Err(Error::Data(
            "ambiguous pathtext carrier layer; select a single path leaf".into(),
        ));
    }
    Ok(leaf)
}

/// Resolve an already-installed carrier dependency inside `desc`, accepting
/// a valid inner-canvas binding suffix along the active nesting chain without
/// requiring deep-cloning nested canvases on attachment.
pub(crate) fn resolve_installed<'a>(
    desc: &'a PlotDescription,
    scope: Scope<'_>,
    reference: &'a ElementRef,
) -> Result<Carrier<'a>> {
    let effective = scope
        .installed_for(reference)
        .ok_or_else(|| super::stale_ref_error(reference).with_prefix("pathtext carrier"))?;
    resolve(desc, effective, reference)
}

/// Resolve through the same owner/placement/parent checks as read_element.
/// Never interpret a slot alone as the identity of a path.
pub(crate) fn resolve<'a>(
    desc: &'a PlotDescription,
    scope: Scope<'_>,
    reference: &'a ElementRef,
) -> Result<Carrier<'a>> {
    let (target, _) = resolve_ref(
        desc,
        scope.root,
        scope.ancestors,
        scope.placement,
        scope.declaring_panel,
        reference,
    )
    .map_err(|e| e.with_prefix("pathtext carrier"))?;
    if reference.is_occurrence_restricted() {
        return Err(Error::Data(
            "pathtext requires a carrier declared in the same panel; target the label layer to restrict a facet occurrence".into(),
        ));
    }
    let line = match &target {
        ResolvedTarget::PrimaryRoot
        | ResolvedTarget::PrimaryChild {
            role: ElementRole::Line,
            ..
        } => Some(desc),
        ResolvedTarget::ScientificRoot { vec_index, .. }
        | ResolvedTarget::ScientificChild {
            vec_index,
            role: ElementRole::Line,
            ..
        } => desc.added_layers_spec()[*vec_index]
            .as_scientific()
            .map(|sci| &sci.source),
        _ => None,
    };
    if let Some(source) = line.filter(|s| {
        matches!(
            s.kind(),
            PlotKind::Line | PlotKind::Step | PlotKind::LinePath
        )
    }) {
        let id = source
            .payload
            .primary_child_ids
            .get(ElementRole::Line, None, 0)
            .ok_or_else(|| Error::Data("pathtext: missing Line declaration".into()))?;
        let group = match reference.selection() {
            None => None,
            Some(ElementSelection::Group(key)) => Some(key),
            Some(_) => return Err(Error::Data(
                "pathtext Line accepts only an original group key, not a row or member selection"
                    .into(),
            )),
        };
        return Ok(Carrier::Line { source, id, group });
    }
    let (index, path) = match target {
        ResolvedTarget::AuthoredRoot { vec_index, .. } => (vec_index, None),
        ResolvedTarget::AuthoredElement {
            vec_index, path, ..
        } => (vec_index, Some(path)),
        _ => return Err(Error::Data(format!(
            "pathtext cannot use {:?} {:?} on {:?}; expected a native path, segment, arc, curve or polyline, or a scientific Line or LinePath",
            reference.layer_slot(), reference.role(), desc.kind()
        ).into())),
    };
    let layer = desc.payload.added_layers[index]
        .as_authored()
        .expect("resolved authored layer");
    let mut native = if let Some(path) = path {
        NativePath::new(layer, path)?
    } else {
        let leaf = unique_candidate(&layer.elements)?;
        NativePath::by_id(layer, &leaf.id)?
    };
    if super::record::carrier(native.leaf) {
        native.row = Some(super::record::carrier_slot(layer, native.leaf, reference)?);
    } else if let Some(selection) = reference.selection() {
        let ElementSelection::Group(key) = selection else {
            return Err(Error::Data(
                "native pathtext carriers accept only original connection groups".into(),
            ));
        };
        if native.domain().is_none()
            || (reference.role() == ElementRole::Layer && !super::polyline::shared(layer))
        {
            return Err(Error::Data("pathtext requires a grouped native polyline; select the line leaf for a mixed domain".into()));
        }
        native.group = Some(key);
    }
    Ok(Carrier::Native(native))
}

/// A layer is input shorthand only. Store the leaf's birth identity even
/// in detached snapshots: a sibling fork can replace it under the same layer.
fn bind(
    desc: &PlotDescription,
    source: Scope<'_>,
    target: Scope<'_>,
    guide: &mut PathTextGuide,
    text: &crate::Text,
    installed: bool,
) -> Result<()> {
    guide.validate_parts()?;
    if guide.repeat_groups && !matches!(guide.carrier, PathTextCarrier::Element(_)) {
        return Err(repeat_error());
    }
    if let PathTextCarrier::Element(reference) = &mut guide.carrier {
        let carrier = resolve_guide_with(desc, source, reference, guide.repeat_groups, installed)
            .map_err(|e| e.with_prefix(&format!("pathtext {:?}", text.as_str())))?;
        let (parent, id, role, revision, domain) = match carrier {
            Carrier::Native(path) => {
                if let Some(key) = path.group {
                    super::validate_group_key(
                        &super::polyline::groups(path.layer, Some(path.leaf)).1,
                        key,
                    )
                    .map_err(|e| e.with_prefix(&format!("pathtext {:?} carrier", text.as_str())))?;
                } else if let Some(mask) = &path.layer.overlay_row_mask {
                    if super::polyline::leaf(path.leaf) {
                        let column = super::polyline::column(path.layer);
                        let rows = super::polyline::rows(path.layer, path.leaf);
                        if !(0..rows.min(mask.len()))
                            .any(|i| mask[i] && column.is_none_or(|c| c.key_at(i).is_some()))
                        {
                            return Err(Error::Data(format!(
                                "pathtext {:?}: the source view removes all native polyline routes on {:?}",
                                text.as_str(), reference.layer_slot()
                            ).into()));
                        }
                    }
                }
                (
                    path.parent(),
                    &path.leaf.id,
                    path.leaf.role(),
                    path.layer.id.clone(),
                    path.domain(),
                )
            }
            Carrier::Line { source, id, group } => {
                let parent = match reference.scientific_slot()? {
                    LayerSlot::Primary => target.placement,
                    LayerSlot::Added(_) => &source.identity,
                };
                if let Some(key) = group {
                    // Declaration membership is independent of filtering in the actual panel.
                    super::validate_group_key(&super::primary_group_keys(source).1, key).map_err(
                        |e| e.with_prefix(&format!("pathtext {:?} carrier", text.as_str())),
                    )?;
                }
                (
                    parent,
                    id,
                    ElementRole::Line,
                    super::primary_obs_revision(source, parent),
                    source.line_group_domain(),
                )
            }
        };
        let bound = ElementRef::child(
            target.root,
            target.ancestors,
            target.placement,
            parent,
            id,
            reference.scientific_slot()?,
            role,
            None,
            target.declaring_panel,
            target.declaring_panel,
            Some(revision),
        )
        .with_line_domain(domain);
        *reference = bound.with_carrier_selection(reference);
    }
    Ok(())
}

/// Only a complete Plot installation carries both endpoints across owners.
/// Resolve against the original tree before publishing the fresh placement.
pub(crate) fn install(desc: &mut PlotDescription, target: Scope<'_>) -> Result<()> {
    if !has_dependencies(desc) {
        return Ok(());
    }
    let original = desc.clone();
    let panel = PanelPath::root();
    let source = Scope::plot(&original, &panel);
    for layer in desc
        .added_layers_mut()
        .iter_mut()
        .filter_map(|entry| entry.as_authored_mut())
    {
        visit_labels_mut(&mut layer.elements, &mut |guide, text| {
            bind(&original, source, target, guide, text, false)
        })?;
    }
    Ok(())
}

pub(crate) fn bind_plot_guide(
    desc: &PlotDescription,
    guide: &mut PathTextGuide,
    text: &crate::Text,
) -> Result<()> {
    let panel = PanelPath::root();
    let scope = Scope::plot(desc, &panel);
    bind(desc, scope, scope, guide, text, false)
}

pub(crate) fn bind_layer(desc: &PlotDescription, layer: &mut AuthoredLayer) -> Result<()> {
    visit_labels_mut(&mut layer.elements, &mut |guide, text| {
        bind_plot_guide(desc, guide, text)
    })?;
    validate_placement(desc, layer)
}

pub(super) fn bind_snapshot(
    desc: &PlotDescription,
    scope: Scope<'_>,
    snapshot: &mut ElementSnapshot,
) -> Result<()> {
    bind_snapshot_with(desc, scope, snapshot, false)
}

pub(super) fn bind_installed_snapshot(
    desc: &PlotDescription,
    scope: Scope<'_>,
    snapshot: &mut ElementSnapshot,
) -> Result<()> {
    bind_snapshot_with(desc, scope, snapshot, true)
}

fn bind_snapshot_with(
    desc: &PlotDescription,
    scope: Scope<'_>,
    snapshot: &mut ElementSnapshot,
    installed: bool,
) -> Result<()> {
    // A snapshot can only bind inside its current owner.
    let elements = match snapshot {
        ElementSnapshot::Element(el) => std::slice::from_mut(el),
        ElementSnapshot::Layer(layer) => {
            let LayerDeclaration::Authored(layer) = &mut layer.declaration else {
                return Ok(());
            };
            &mut layer.elements
        }
    };
    visit_labels_mut(elements, &mut |guide, text| {
        bind(desc, scope, scope, guide, text, installed)
    })
}

pub(super) fn placement_field(field: ElementEditField) -> bool {
    matches!(
        field,
        ElementEditField::Transform
            | ElementEditField::PlacementOffset
            | ElementEditField::PlacementAnchor
    )
}

pub(super) fn placement_error() -> Error {
    Error::Data("referenced pathtext takes its placement, transform and axes from the carrier; remove conflicting positioning on the label, ancestor group or layer".into())
}

fn has_position_edit(desc: &PlotDescription, id: &InstanceId) -> bool {
    desc.payload.element_overrides.iter().any(|(key, rec)| {
        &key.instance == id
            && (rec.transform.is_some()
                || rec.placement_offset.is_some()
                || rec.placement_anchor.is_some()
                || rec.rotation.is_some()
                || rec.text_anchor.is_some()
                || rec.text_offset.is_some()
                || rec.text_layout.as_ref().is_some_and(conflicting_layout)
                || rec
                    .text
                    .as_ref()
                    .and_then(crate::Text::get_layout)
                    .is_some_and(conflicting_layout))
    })
}

/// LayerXY admission depends only on declared roles, before reading any rows.
pub(crate) fn validate_layer_xy(has_xy: bool, grouped: bool) -> Result<()> {
    if !has_xy {
        return Err(Error::Data(
            "pathtext LayerXY requires both x and y on the owning layer".into(),
        ));
    }
    if grouped {
        return Err(Error::Data(
            "pathtext LayerXY does not support group or hue bindings".into(),
        ));
    }
    Ok(())
}

/// Check positioning only along branches containing a live guide. Siblings
/// may use their own coordinate systems and placements.
fn validate_label(desc: &PlotDescription, layer: &AuthoredLayer, el: &Element) -> Result<bool> {
    if let Some(reference) = dependency(el) {
        if let Some(LayerSlot::Added(slot)) = reference.layer_slot() {
            if let Some(target) = desc
                .added_layers_spec()
                .iter()
                .find(|entry| entry.slot == slot)
                .and_then(|entry| entry.as_authored())
                .and_then(|carrier| carrier.facet_target.as_ref())
            {
                if layer.facet_target.as_ref() != Some(target) {
                    return Err(Error::Data(
                        "pathtext and its targeted native path require the same panel target"
                            .into(),
                    ));
                }
            }
        }
        if el
            .kind
            .declared_text()
            .expect("pathtext")
            .get_layout()
            .is_some_and(conflicting_layout)
        {
            return Err(placement_error());
        }
    } else if repeated(el) {
        return Err(repeat_error());
    } else {
        if el.kind.layer_xy_guide() {
            validate_layer_xy(
                layer.x.is_some() && layer.y.is_some(),
                super::polyline::column(layer).is_some(),
            )?;
        }
        return Ok(false);
    }
    Ok(true)
}

fn positioned(desc: &PlotDescription, el: &Element) -> bool {
    el.transform.is_some()
        || el.offset.is_some()
        || el.at.is_some()
        || el.anchor.is_some()
        || el.rotation.is_some()
        || el.viewport.is_some()
        || has_position_edit(desc, &el.id)
}

pub(crate) fn validate_placement(desc: &PlotDescription, layer: &AuthoredLayer) -> Result<()> {
    let mut live = false;
    super::visit_authored(&layer.elements, false, |el, conflict| {
        if matches!(el.kind, ElementKind::Group { .. }) {
            return Ok(Some(conflict || positioned(desc, el)));
        }
        if el
            .get_bracket()
            .is_some_and(|spec| spec.endpoints.is_none())
            && layer.x0.is_none()
        {
            return Err(Error::Data(
                "bracket_template requires layer endpoints (x0, y0, x1, y1)".into(),
            ));
        }
        if validate_label(desc, layer, el)? {
            if conflict || positioned(desc, el) {
                return Err(placement_error());
            }
            live = true;
        }
        Ok(None)
    })?;
    if live
        && (layer.transform.is_some()
            || layer.x_axis.is_some()
            || layer.y_axis.is_some()
            || layer.split.is_some()
            || layer.split_col.is_some()
            || has_position_edit(desc, &layer.id))
    {
        return Err(placement_error());
    }
    Ok(())
}

/// Check only dependencies that survive the entire atomic removal. This
/// also catches a replacement that would refer to its own predecessor.
pub(super) fn validate_change(
    before: &PlotDescription,
    after: &PlotDescription,
    scope: Scope<'_>,
    dead: &HashSet<InstanceId>,
) -> Result<()> {
    for layer in after
        .added_layers_spec()
        .iter()
        .filter_map(|entry| entry.as_authored())
    {
        for el in authored_declarations(&layer.elements) {
            let Some(reference) = dependency(el) else {
                continue;
            };
            if dead.contains(reference.instance()) {
                let name = match resolve_installed(before, scope, reference)? {
                    Carrier::Native(path) => path.layer.name.as_deref(),
                    Carrier::Line { .. } => match reference.scientific_slot()? {
                        LayerSlot::Primary => Some("primary Line"),
                        LayerSlot::Added(_) => installed(before, el)
                            .and_then(|(_, sci)| sci.name.as_deref())
                            .or(Some("installed Line")),
                    },
                };
                return Err(Error::Data(format!(
                    "cannot remove or replace pathtext carrier {:?} ({:?}); still required by pathtext {:?}",
                    name, reference.layer_slot(), el.kind.declared_text().expect("pathtext").as_str()
                ).into()));
            }
        }
        validate_placement(after, layer)?;
    }
    Ok(())
}
