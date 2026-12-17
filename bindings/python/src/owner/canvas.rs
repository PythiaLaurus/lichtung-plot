//! Canvas captures native configurations, never external Python Plot or Canvas objects.

use std::sync::Arc;

use crate::operation::{self, PyCancelToken};
use lichtung_plot::operation::OperationOptions;
use lichtung_plot::{
    composition::CompositionSource,
    elements::{ElementEditField, ElementRef, ElementRole, LayerSlot},
    layout::{
        FreePanelTarget, LayoutRect, PanelContent, PanelOrder, PanelPath, PanelPlacement,
        PositionComponent, ReservedSlot,
    },
    scales::{RangeShare, ScaleShare},
    AlignmentEdges, AlignmentOptions, Canvas, Text,
};
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyList, PyString, PyTuple, PyType};
use pyo3::{PyTraverseError, PyVisit};

use super::{
    cleared_owner, native_snapshot, policy, ElementRootSlot, NativePlot, PyPlotOwner, RootCapture,
};
use crate::callbacks::{self, clone_roots, CallbackRoots};
use crate::output::PyOutput;
use crate::values::data::access::{panel_selector, PyPanelPath};
use crate::values::layout_report::{parse_layout_rect, PyFreePanel, PyLayoutRect};
use crate::values::{self, PyLabels, PyTextLayout, PyTheme, PyTrackSize, TextIntent};

#[derive(Clone)]
enum PanelAnchor {
    Grid(usize, usize),
    Free(PanelPath),
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ElementRootKey {
    panel: PanelPath,
    slot: ElementRootSlot,
}

struct RootKeys {
    ordered: Vec<ElementRootKey>,
    lookup: std::collections::HashSet<ElementRootKey>,
}

impl RootKeys {
    fn new(capacity: usize) -> PyResult<Self> {
        let mut ordered = Vec::new();
        ordered
            .try_reserve(capacity)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let mut lookup = std::collections::HashSet::new();
        lookup
            .try_reserve(capacity)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        Ok(Self { ordered, lookup })
    }

    fn insert(&mut self, key: ElementRootKey) {
        if self.lookup.insert(key.clone()) {
            self.ordered.push(key);
        }
    }

    fn is_empty(&self) -> bool {
        self.ordered.is_empty()
    }

    fn first(&self) -> Option<&ElementRootKey> {
        self.ordered.first()
    }

    fn contains(&self, key: &ElementRootKey) -> bool {
        self.lookup.contains(key)
    }
}

fn layer_root_matches(key: &ElementRootKey, panel: &PanelPath, slot: LayerSlot) -> bool {
    key.panel == *panel
        && match (&key.slot, slot) {
            (ElementRootSlot::PointColor(owner) | ElementRootSlot::Extra(owner), slot) => {
                *owner == slot
            }
            (ElementRootSlot::LayerExtra(slot_id), LayerSlot::Added(expected)) => {
                *slot_id == expected
            }
            _ => false,
        }
}

struct PanelRoots {
    anchor: PanelAnchor,
    key: Option<ElementRootKey>,
    roots: CallbackRoots,
    projection_roots: CallbackRoots,
    supplier_projection_roots: CallbackRoots,
}

fn panel_roots_are_projection(panel: &PanelRoots) -> bool {
    panel
        .key
        .as_ref()
        .is_some_and(|key| key.slot == ElementRootSlot::Projection)
}

fn anchor_panel(anchor: &PanelAnchor) -> PanelPath {
    match anchor {
        PanelAnchor::Grid(row, column) => PanelPath::root().panel(*row, *column),
        PanelAnchor::Free(path) => path.clone(),
    }
}

fn element_root_key(reference: &ElementRef, slot: ElementRootSlot) -> ElementRootKey {
    ElementRootKey {
        panel: reference.declaration().panel().clone(),
        slot,
    }
}

fn point_color_root_keys(refs: &[ElementRef]) -> PyResult<RootKeys> {
    let mut keys = RootKeys::new(refs.len())?;
    for reference in refs {
        if reference.selection().is_some() || reference.is_occurrence_restricted() {
            continue;
        }
        keys.insert(element_root_key(
            reference,
            ElementRootSlot::PointColor(reference.layer_slot()),
        ));
    }
    Ok(keys)
}

fn removal_root_keys(refs: &[ElementRef]) -> PyResult<RootKeys> {
    let capacity = refs
        .len()
        .checked_mul(3)
        .ok_or_else(|| PyMemoryError::new_err("callback root key count overflow"))?;
    let mut keys = RootKeys::new(capacity)?;
    for reference in refs {
        if reference.role() != ElementRole::Layer {
            continue;
        }
        let slot = reference.layer_slot();
        let panel = reference.declaration().panel().clone();
        let mut push = |slot| {
            keys.insert(ElementRootKey {
                panel: panel.clone(),
                slot,
            });
        };
        push(ElementRootSlot::PointColor(slot));
        push(ElementRootSlot::Extra(slot));
        if let LayerSlot::Added(slot_id) = slot {
            push(ElementRootSlot::LayerExtra(slot_id));
        }
    }
    Ok(keys)
}

fn matching_keyed_roots(
    py: Python<'_>,
    panels: &[PanelRoots],
    mut matches: impl FnMut(&ElementRootKey) -> bool,
) -> PyResult<CallbackRoots> {
    let count = panels
        .iter()
        .filter_map(|panel| panel.key.as_ref().map(|key| (key, panel.roots.len())))
        .try_fold(0usize, |count, (key, roots)| {
            if matches(key) {
                count
                    .checked_add(roots)
                    .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
            } else {
                Ok(count)
            }
        })?;
    let mut pins = Vec::new();
    pins.try_reserve(count)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for panel in panels {
        if let Some(key) = &panel.key {
            if matches(key) {
                pins.extend(panel.roots.iter().map(|root| root.clone_ref(py)));
            }
        }
    }
    Ok(pins)
}

fn remove_root_entries(
    roots: &mut Vec<PanelRoots>,
    keys: &RootKeys,
    retired: &mut Vec<PanelRoots>,
) {
    if keys.is_empty() {
        return;
    }
    let mut index = 0;
    while index < roots.len() {
        if roots[index]
            .key
            .as_ref()
            .is_some_and(|key| keys.contains(key))
        {
            retired.push(roots.swap_remove(index));
        } else {
            index += 1;
        }
    }
}

fn parse_panel_name(name: Option<&Bound<'_, PyAny>>) -> PyResult<Option<String>> {
    match name {
        None => Ok(None),
        Some(value) if value.is_none() => Ok(None),
        Some(value) => {
            let Some(text) = value.cast::<PyString>().ok() else {
                return Err(PyTypeError::new_err("panel name must be a string or None"));
            };
            Ok(Some(text.to_str()?.to_owned()))
        }
    }
}

enum PanelTarget {
    Grid {
        row: usize,
        column: usize,
        row_span: usize,
        column_span: usize,
    },
    Named(String),
    Free {
        name: Option<String>,
        rect: LayoutRect,
    },
}

impl PanelTarget {
    fn parse(target: &Bound<'_, PyAny>, row_span: usize, column_span: usize) -> PyResult<Self> {
        if let Ok(name) = target.cast::<PyString>() {
            if (row_span, column_span) != (1, 1) {
                return Err(PyTypeError::new_err(
                    "a named panel uses its declared footprint",
                ));
            }
            return Ok(Self::Named(name.to_str()?.to_owned()));
        }
        let pair = target.cast::<PyTuple>()?;
        if pair.len() != 2 {
            return Err(PyTypeError::new_err("a grid panel requires row and column"));
        }
        Ok(Self::Grid {
            row: crate::input::numeric_argument(&pair.get_item(0)?)?,
            column: crate::input::numeric_argument(&pair.get_item(1)?)?,
            row_span,
            column_span,
        })
    }

    fn free(rect: &Bound<'_, PyAny>, name: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let rect = parse_layout_rect(rect)?;
        Ok(Self::Free {
            name: parse_panel_name(name)?,
            rect,
        })
    }

    fn place(
        self,
        canvas: &mut Canvas,
        content: PanelContent,
        overwrite: bool,
    ) -> lichtung_plot::Result<PanelAnchor> {
        match self {
            Self::Grid {
                row,
                column,
                row_span,
                column_span,
            } => {
                canvas.place_panel(row, column, row_span, column_span, content, overwrite)?;
                Ok(PanelAnchor::Grid(row, column))
            }
            Self::Named(name) => {
                let (row, column) = canvas.place_panel_named(&name, content, overwrite)?;
                Ok(PanelAnchor::Grid(row, column))
            }
            Self::Free { name, rect } => {
                if overwrite {
                    return Err(lichtung_plot::Error::Data(
                        "free panels do not support overwrite".into(),
                    ));
                }
                let target = match name {
                    Some(name) => FreePanelTarget::named(name, rect)?,
                    None => FreePanelTarget::new(rect),
                };
                let path = canvas.place_panel_at(content, target)?;
                Ok(PanelAnchor::Free(path))
            }
        }
    }
}

fn native_panel_content(
    py: Python<'_>,
    content: &Bound<'_, PyAny>,
) -> PyResult<(PanelContent, CallbackRoots)> {
    if let Ok(drawn) = content.extract::<PyRef<'_, values::object_model::PyDrawnElement>>() {
        Ok((
            PanelContent::try_from(&drawn.native).map_err(crate::native_error)?,
            Vec::new(),
        ))
    } else if let Ok(text) = content.extract::<PyRef<'_, values::PyText>>() {
        Ok((
            PanelContent::try_from(&text.native).map_err(crate::native_error)?,
            Vec::new(),
        ))
    } else if let Ok(panel) = content.extract::<PyRef<'_, values::text_owners::PyTextPanel>>() {
        Ok((panel.native.clone().into(), Vec::new()))
    } else if let Ok(axis) = content.cast::<values::numeric::PyAxis>() {
        axis.get().panel_content(py)
    } else if let Ok(ticks) = content.cast::<values::numeric::PyTicks>() {
        ticks.try_borrow()?.panel_content(py)
    } else if let Ok(legend) = content.cast::<values::PyLegend>() {
        legend.get().panel_content(py)
    } else if let Ok(group) = content.cast::<values::PyLegendGroup>() {
        group.get().panel_content(py)
    } else if let Ok(entry) = content.cast::<values::PyLegendEntry>() {
        entry.get().panel_content(py)
    } else if let Ok(symbol) = content.cast::<values::PyLegendSymbol>() {
        symbol.get().panel_content(py)
    } else if let Ok(layer) = content.extract::<PyRef<'_, values::data::access::PyLayer>>() {
        let (native, roots) = layer.snapshot_parts(py)?;
        Ok((
            PanelContent::try_from(native).map_err(crate::native_error)?,
            roots,
        ))
    } else if let Ok(el) = content.extract::<PyRef<'_, values::elements::PyElement>>() {
        let (native, roots) = el.snapshot(py)?;
        Ok((
            PanelContent::try_from(native).map_err(crate::native_error)?,
            roots,
        ))
    } else if let Ok(geom) = values::elements::extract_geometry(content) {
        Ok((
            PanelContent::try_from(geom).map_err(crate::native_error)?,
            Vec::new(),
        ))
    } else {
        Err(PyTypeError::new_err(
            "panel content expects Text, TextPanel, Axis, Ticks, Legend, LegendGroup, LegendEntry, LegendSymbol, Layer, Element, Path2D, Polygon, MultiPolygon, Geometry2D, or DrawnElement",
        ))
    }
}

fn free_panel_path_selector(value: &Bound<'_, PyAny>) -> PyResult<PanelPath> {
    if let Ok(path) = value.extract::<PyRef<'_, values::data::access::PyPanelPath>>() {
        return Ok(path.native.clone());
    }
    if let Ok(name) = value.cast::<PyString>() {
        return Ok(PanelPath::from(name.to_str()?));
    }
    Err(PyTypeError::new_err(
        "free panel selector must be a str or PanelPath",
    ))
}

fn type_has_len(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = value.py();
    let type_dict = py.get_type::<PyType>().getattr("__dict__")?;
    // Invoke the concrete `type` descriptors directly so neither a metaclass
    // attribute override nor a data descriptor can hide or invent __mro__/__dict__.
    let mro_descriptor = type_dict.get_item("__mro__")?;
    let dict_descriptor = type_dict.get_item("__dict__")?;
    let mro = mro_descriptor
        .call_method1("__get__", (value.get_type(),))?
        .cast_into::<PyTuple>()?;
    let len_name = PyString::new(py, "__len__");
    for base in mro.iter() {
        let dict = dict_descriptor.call_method1("__get__", (&base,))?;
        if dict.contains(len_name.as_any())? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn panel_batch<T>(
    value: &Bound<'_, PyAny>,
    mut convert: impl FnMut(&Bound<'_, PyAny>) -> PyResult<T>,
) -> PyResult<Vec<T>> {
    let mut items = Vec::new();
    if value.is_exact_instance_of::<PyList>() || value.is_exact_instance_of::<PyTuple>() {
        let length = value.len()?;
        items
            .try_reserve(length)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    } else if type_has_len(value)? {
        // Preserve Python length exceptions and reentrant side effects without
        // trusting a non-builtin type's length hint for allocation.
        let _ = value.len()?;
    }
    for item in value.try_iter()? {
        let item = item?;
        let converted = convert(&item)?;
        items
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        items.push(converted);
    }
    Ok(items)
}

fn alignment_panels(value: &Bound<'_, PyAny>) -> PyResult<Vec<PanelPath>> {
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<PyBytes>()
        || value.is_instance_of::<PyByteArray>()
    {
        return Err(PyTypeError::new_err(
            "align panels must be an iterable of panel selectors, not a string or bytes",
        ));
    }
    panel_batch(value, panel_selector)
}

fn alignment_box(value: &str) -> PyResult<()> {
    match value {
        "plot_area" => Ok(()),
        other => Err(PyValueError::new_err(format!(
            "align box must be 'plot_area'; got {other:?}"
        ))),
    }
}

type AlignmentReadback = (&'static str, Vec<PyPanelPath>, &'static str, &'static str);

fn alignment_edges(value: &str) -> PyResult<AlignmentEdges> {
    match value {
        "both" => Ok(AlignmentEdges::Both),
        "start" => Ok(AlignmentEdges::Start),
        "end" => Ok(AlignmentEdges::End),
        "center" => Ok(AlignmentEdges::Center),
        other => Err(PyValueError::new_err(format!(
            "align edges must be 'both', 'start', 'end' or 'center'; got {other:?}"
        ))),
    }
}

fn free_panel_targets(value: &Bound<'_, PyAny>) -> PyResult<Vec<PanelPath>> {
    if let Ok(path) = value.extract::<PyRef<'_, values::data::access::PyPanelPath>>() {
        return Ok(vec![path.native.clone()]);
    }
    if let Ok(name) = value.cast::<PyString>() {
        return Ok(vec![PanelPath::from(name.to_str()?)]);
    }
    panel_batch(value, free_panel_path_selector)
}

fn free_panel_order(
    before: Option<&Bound<'_, PyAny>>,
    after: Option<&Bound<'_, PyAny>>,
    to: Option<&str>,
) -> PyResult<PanelOrder> {
    let count =
        usize::from(before.is_some()) + usize::from(after.is_some()) + usize::from(to.is_some());
    if count != 1 {
        return Err(PyValueError::new_err(
            "move_free_panels() requires exactly one of before=, after=, or to='above'|'below'",
        ));
    }
    if let Some(before) = before {
        return Ok(PanelOrder::Before(free_panel_path_selector(before)?));
    }
    if let Some(after) = after {
        return Ok(PanelOrder::After(free_panel_path_selector(after)?));
    }
    match to.expect("one present") {
        "above" => Ok(PanelOrder::Above),
        "below" => Ok(PanelOrder::Below),
        other => Err(PyValueError::new_err(format!(
            "move_free_panels(to=...) must be 'above' or 'below'; got {other:?}"
        ))),
    }
}

fn retire_free_roots(
    roots: &mut Vec<PanelRoots>,
    retired: &mut Vec<PanelRoots>,
    mut retire: impl FnMut(&PanelAnchor) -> bool,
) {
    let mut index = 0;
    while index < roots.len() {
        if retire(&roots[index].anchor) {
            retired.push(roots.swap_remove(index));
        } else {
            index += 1;
        }
    }
}

struct SplitCut(Result<PositionComponent, lichtung_plot::Error>);

impl TryInto<PositionComponent> for SplitCut {
    type Error = lichtung_plot::Error;

    fn try_into(self) -> Result<PositionComponent, Self::Error> {
        self.0
    }
}

fn parse_cuts(cuts: &Bound<'_, PyAny>) -> PyResult<Vec<SplitCut>> {
    let cuts = values::ordered_sequence(cuts)?;
    let length = cuts.len()?;
    let mut parsed = Vec::new();
    parsed
        .try_reserve(length)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for item in cuts.try_iter()? {
        let item = item?;
        let cut = if let Ok(component) =
            item.extract::<PyRef<'_, values::composition::PyPositionComponent>>()
        {
            Ok(component.native)
        } else {
            let px = crate::input::numeric_argument::<f64>(&item)?;
            PositionComponent::px(px)
        };
        parsed
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        parsed.push(SplitCut(cut));
    }
    Ok(parsed)
}

#[pyclass(name = "_CanvasOwner", module = "lichtung_plot._native")]
pub(crate) struct PyCanvasOwner {
    native: Option<Arc<Canvas>>,
    // Only actual Python references live here; core placements own all topology.
    roots: Vec<PanelRoots>,
    slot_roots: CallbackRoots,
    recipe_projection_roots: CallbackRoots,
    legend_content_roots: values::LegendContentRoots,
}

#[derive(Clone, Copy)]
enum TextSlot {
    Title,
    Subtitle,
    Caption,
}

fn fresh_text(intent: TextIntent) -> Text {
    let mut text = intent.native;
    if intent.clear_style {
        text = text.clear_style();
    }
    if intent.clear_layout {
        text = text.clear_layout();
    }
    text
}

impl PyCanvasOwner {
    pub(crate) fn from_recipe(
        py: Python<'_>,
        canvas: Canvas,
        slot_roots: CallbackRoots,
        recipe_projection_roots: CallbackRoots,
    ) -> PyResult<Py<PyAny>> {
        let owner = Self {
            native: Some(Arc::new(canvas)),
            roots: Vec::new(),
            slot_roots,
            recipe_projection_roots,
            legend_content_roots: values::LegendContentRoots::default(),
        };
        Ok(py
            .import("lichtung_plot._owners")?
            .getattr("Canvas")?
            .call_method1("_from_owner", (Py::new(py, owner)?,))?
            .unbind())
    }

    fn current_native(slf: &Bound<'_, Self>) -> PyResult<Arc<Canvas>> {
        let owner = slf.try_borrow()?;
        native_snapshot(owner.native.as_ref())
    }

    fn capture_nested_canvas(
        py: Python<'_>,
        canvas: &Bound<'_, Self>,
    ) -> PyResult<(PanelContent, RootCapture)> {
        let (child, roots) = canvas.try_borrow()?.snapshot_embed(py)?;
        let content = PanelContent::try_from(child.as_ref()).map_err(crate::native_error)?;
        Ok((content, roots))
    }

    fn panel_anchor(canvas: &Canvas, panel: &PanelPath) -> Option<PanelAnchor> {
        if let Some((row, column)) = canvas.top_level_grid_anchor(panel) {
            return Some(PanelAnchor::Grid(row, column));
        }
        canvas.top_level_free_path(panel).map(PanelAnchor::Free)
    }

    fn place_content(
        slf: &Bound<'_, Self>,
        expected: Arc<Canvas>,
        target: PanelTarget,
        content: PanelContent,
        mut incoming: RootCapture,
        overwrite: bool,
    ) -> PyResult<()> {
        let mut retired = Vec::new();
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            {
                let current = owner.native.as_ref().ok_or_else(cleared_owner)?;
                if !Arc::ptr_eq(current, &expected) {
                    return Err(PyRuntimeError::new_err(
                        "canvas changed during configuration preparation; the stale edit was not committed",
                    ));
                }
            }
            drop(expected);
            incoming.scoped.retain(|(_, _, roots)| !roots.is_empty());
            let Self { native, roots, .. } = &mut *owner;
            let native = native.as_mut().ok_or_else(cleared_owner)?;
            // Prepare every binding-owned allocation before core commits placement.
            let unscoped = !incoming.roots.is_empty() || !incoming.projection_roots.is_empty();
            let entries = incoming
                .scoped
                .len()
                .checked_add(usize::from(unscoped))
                .ok_or_else(|| PyMemoryError::new_err("callback root entry count overflow"))?;
            roots
                .try_reserve(entries)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            let free_target = matches!(target, PanelTarget::Free { .. });
            if !free_target {
                retired
                    .try_reserve(roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            let canvas = Arc::make_mut(native);
            let replaces_region = overwrite && matches!(target, PanelTarget::Grid { .. });
            let placed = target
                .place(canvas, content, overwrite)
                .map_err(crate::native_error)?;
            if !free_target {
                // A grid overwrite can also evict a span whose anchor lies outside it.
                let mut index = 0;
                while index < roots.len() {
                    let retire = match (&roots[index].anchor, &placed) {
                        (
                            PanelAnchor::Grid(row, column),
                            PanelAnchor::Grid(placed_row, placed_column),
                        ) => {
                            (row == placed_row && column == placed_column)
                                || (replaces_region && !canvas.contains_slot_anchor(*row, *column))
                        }
                        (PanelAnchor::Free(existing), _) => {
                            debug_assert!(!existing.is_root());
                            false
                        }
                        _ => false,
                    };
                    if retire {
                        retired.push(roots.swap_remove(index));
                    } else {
                        index += 1;
                    }
                }
            }
            if !incoming.roots.is_empty() || !incoming.projection_roots.is_empty() {
                roots.push(PanelRoots {
                    anchor: placed.clone(),
                    key: None,
                    roots: std::mem::take(&mut incoming.roots),
                    projection_roots: std::mem::take(&mut incoming.projection_roots),
                    supplier_projection_roots: Vec::new(),
                });
            }
            if !incoming.scoped.is_empty() {
                let prefix = anchor_panel(&placed);
                for (relative, slot, group_roots) in incoming.scoped.drain(..) {
                    roots.push(PanelRoots {
                        anchor: placed.clone(),
                        key: Some(ElementRootKey {
                            panel: prefix.prefixed(&relative),
                            slot,
                        }),
                        roots: group_roots,
                        projection_roots: Vec::new(),
                        supplier_projection_roots: Vec::new(),
                    });
                }
            }
            Ok(())
        })();
        // Callable finalizers must run after the mutable owner borrow ends.
        drop(retired);
        drop(incoming);
        result
    }

    fn commit_free_replacement(
        slf: &Bound<'_, Self>,
        expected: Arc<Canvas>,
        canonical: &PanelPath,
        candidate: Arc<Canvas>,
        mut incoming: RootCapture,
        mut new_supplier_projection_roots: CallbackRoots,
        preserve_supplier: bool,
    ) -> PyResult<()> {
        incoming.scoped.retain(|(_, _, roots)| !roots.is_empty());
        let unscoped = !incoming.roots.is_empty()
            || !incoming.projection_roots.is_empty()
            || !new_supplier_projection_roots.is_empty();
        let new_entries = incoming
            .scoped
            .len()
            .checked_add(usize::from(unscoped))
            .ok_or_else(|| PyMemoryError::new_err("callback root entry count overflow"))?;
        let mut retired = Vec::new();
        let mut retired_native = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during configuration preparation; the stale replacement was not committed",
                ));
            }
            let reserve_entries = new_entries
                .checked_add(1)
                .ok_or_else(|| PyMemoryError::new_err("callback root entry count overflow"))?;
            retired
                .try_reserve(owner.roots.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            owner
                .roots
                .try_reserve(reserve_entries)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            let mut supplier_count = 0usize;
            if preserve_supplier {
                for panel in &owner.roots {
                    if matches!(&panel.anchor, PanelAnchor::Free(existing) if existing == canonical)
                    {
                        supplier_count = supplier_count
                            .checked_add(panel.supplier_projection_roots.len())
                            .ok_or_else(|| {
                                PyMemoryError::new_err("callback root count overflows storage")
                            })?;
                    }
                }
            }
            let mut supplier_projection_roots = Vec::new();
            if preserve_supplier {
                supplier_projection_roots
                    .try_reserve(supplier_count)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            retired_native = owner.native.replace(candidate);
            let mut index = 0;
            while index < owner.roots.len() {
                if matches!(&owner.roots[index].anchor, PanelAnchor::Free(existing) if existing == canonical)
                {
                    let mut entry = owner.roots.swap_remove(index);
                    if preserve_supplier {
                        supplier_projection_roots.append(&mut entry.supplier_projection_roots);
                    }
                    retired.push(entry);
                } else {
                    index += 1;
                }
            }
            if unscoped || !supplier_projection_roots.is_empty() {
                let supplier = if preserve_supplier {
                    supplier_projection_roots
                } else {
                    std::mem::take(&mut new_supplier_projection_roots)
                };
                owner.roots.push(PanelRoots {
                    anchor: PanelAnchor::Free(canonical.clone()),
                    key: None,
                    roots: std::mem::take(&mut incoming.roots),
                    projection_roots: std::mem::take(&mut incoming.projection_roots),
                    supplier_projection_roots: supplier,
                });
            }
            for (relative, slot, group_roots) in incoming.scoped.drain(..) {
                owner.roots.push(PanelRoots {
                    anchor: PanelAnchor::Free(canonical.clone()),
                    key: Some(ElementRootKey {
                        panel: canonical.prefixed(&relative),
                        slot,
                    }),
                    roots: group_roots,
                    projection_roots: Vec::new(),
                    supplier_projection_roots: Vec::new(),
                });
            }
            Ok(())
        })();
        drop(expected);
        drop((
            retired,
            incoming,
            retired_native,
            new_supplier_projection_roots,
        ));
        result
    }

    fn clone_free_supplier_projection_roots(
        slf: &Bound<'_, Self>,
        canonical: &PanelPath,
    ) -> PyResult<CallbackRoots> {
        let py = slf.py();
        let owner = slf.try_borrow()?;
        let mut count = 0usize;
        for panel in &owner.roots {
            if matches!(&panel.anchor, PanelAnchor::Free(existing) if existing == canonical) {
                count = count
                    .checked_add(panel.supplier_projection_roots.len())
                    .ok_or_else(|| {
                        PyMemoryError::new_err("callback root count overflows storage")
                    })?;
            }
        }
        let mut roots = Vec::new();
        roots
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for panel in &owner.roots {
            if matches!(&panel.anchor, PanelAnchor::Free(existing) if existing == canonical) {
                roots.extend(
                    panel
                        .supplier_projection_roots
                        .iter()
                        .map(|root| root.clone_ref(py)),
                );
            }
        }
        Ok(roots)
    }

    fn replace_free_placement_source(
        slf: &Bound<'_, Self>,
        expected: Arc<Canvas>,
        path: PanelPath,
        source: CompositionSource,
        roots: CallbackRoots,
        projection_roots: CallbackRoots,
    ) -> PyResult<()> {
        let py = slf.py();
        let lookup = path.clone();
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .replace_free_placement_source(path, source)
                .map_err(crate::native_error)?,
        );
        let canonical = candidate.free_panel_path(lookup).ok_or_else(|| {
            PyRuntimeError::new_err(
                "canvas free-panel identity could not be resolved for callback roots",
            )
        })?;
        let placement = candidate.free_panel_placement(&canonical).ok_or_else(|| {
            PyRuntimeError::new_err(
                "canvas free-panel placement identity could not be resolved for callback roots",
            )
        })?;
        let required_ids = placement
            .external_projection_transform_ids()
            .map_err(crate::native_error)?;
        let mut required = std::collections::HashSet::new();
        required
            .try_reserve(required_ids.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        required.extend(required_ids);
        let old_supplier = Self::clone_free_supplier_projection_roots(slf, &canonical)?;
        let old_identities = callbacks::projection_root_identities(py, &old_supplier)?;
        if required
            .iter()
            .any(|identity| !old_identities.contains(identity))
        {
            return Err(crate::data_error(
                "replacing free placement content requires an external projection supplier callback that is no longer retained; pass a complete Placement replacement to retain the required supplier transforms",
            ));
        }
        let supplier_projection_roots =
            callbacks::retain_projection_roots(py, old_supplier, required)?;
        Self::commit_free_replacement(
            slf,
            expected,
            &canonical,
            candidate,
            RootCapture {
                scoped: Vec::new(),
                roots,
                projection_roots,
            },
            supplier_projection_roots,
            false,
        )
    }

    fn replace_free_content(
        slf: &Bound<'_, Self>,
        expected: Arc<Canvas>,
        path: &PanelPath,
        content: PanelContent,
        incoming: RootCapture,
    ) -> PyResult<()> {
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .replace_free_panel(path, content)
                .map_err(crate::native_error)?,
        );
        let canonical = candidate.free_panel_path(path).ok_or_else(|| {
            PyRuntimeError::new_err(
                "canvas free-panel identity could not be resolved for callback roots",
            )
        })?;
        Self::commit_free_replacement(
            slf,
            expected,
            &canonical,
            candidate,
            incoming,
            Vec::new(),
            true,
        )
    }

    fn update(
        slf: &Bound<'_, Self>,
        edit: impl FnOnce(Canvas) -> lichtung_plot::Result<Canvas>,
    ) -> PyResult<()> {
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            let candidate = edit(current.as_ref().clone()).map_err(crate::native_error)?;
            owner.native.replace(Arc::new(candidate))
        };
        drop(retired);
        Ok(())
    }

    fn edit_in_place(
        slf: &Bound<'_, Self>,
        edit: impl FnOnce(&mut Canvas) -> lichtung_plot::Result<()>,
    ) -> PyResult<()> {
        let mut owner = slf.try_borrow_mut()?;
        let native = owner.native.as_mut().ok_or_else(cleared_owner)?;
        let canvas = Arc::make_mut(native);
        edit(canvas).map_err(crate::native_error)
    }

    fn edit_text(
        slf: &Bound<'_, Self>,
        slot: TextSlot,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let intent = values::text_intent(text, style, layout, unset)?;
        Self::update(slf, |canvas| {
            Ok(match slot {
                TextSlot::Title => {
                    let mut canvas = canvas.title(intent.native);
                    if intent.clear_style {
                        canvas = canvas.clear_title_style();
                    }
                    if intent.clear_layout {
                        canvas = canvas.clear_title_layout();
                    }
                    canvas
                }
                TextSlot::Subtitle => {
                    let mut canvas = canvas.subtitle(intent.native);
                    if intent.clear_style {
                        canvas = canvas.clear_subtitle_style();
                    }
                    if intent.clear_layout {
                        canvas = canvas.clear_subtitle_layout();
                    }
                    canvas
                }
                TextSlot::Caption => {
                    let mut canvas = canvas.caption(intent.native);
                    if intent.clear_style {
                        canvas = canvas.clear_caption_style();
                    }
                    if intent.clear_layout {
                        canvas = canvas.clear_caption_layout();
                    }
                    canvas
                }
            })
        })
    }

    pub(super) fn with_snapshot<T: Send>(
        slf: &Bound<'_, Self>,
        options: OperationOptions,
        operation: impl FnOnce(&Canvas, &OperationOptions) -> lichtung_plot::Result<T> + Send,
    ) -> PyResult<T> {
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let context = lichtung_plot::errors::ErrorContext::new()
            .with_panel(lichtung_plot::layout::PanelPath::root());
        callbacks::with_operation(
            slf.py(),
            pins,
            Some((slf.as_ptr() as usize, context)),
            options,
            move |options| operation(native.as_ref(), options),
        )
    }

    fn count_non_projection_roots(&self) -> PyResult<usize> {
        let count = self
            .roots
            .iter()
            .try_fold(self.slot_roots.len(), |count, panel| {
                if panel_roots_are_projection(panel) {
                    Ok(count)
                } else {
                    count.checked_add(panel.roots.len()).ok_or_else(|| {
                        PyMemoryError::new_err("callback root count overflows storage")
                    })
                }
            })?;
        self.legend_content_roots
            .checked_len()?
            .checked_add(count)
            .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
    }

    fn pin_non_projection_roots(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self.count_non_projection_roots()?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for panel in &self.roots {
            if !panel_roots_are_projection(panel) {
                pins.extend(panel.roots.iter().map(|root| root.clone_ref(py)));
            }
        }
        pins.extend(self.slot_roots.iter().map(|root| root.clone_ref(py)));
        pins.extend(
            self.legend_content_roots
                .iter()
                .flatten()
                .map(|root| root.clone_ref(py)),
        );
        Ok(pins)
    }

    fn count_projection_roots(&self) -> PyResult<usize> {
        self.roots
            .iter()
            .try_fold(self.recipe_projection_roots.len(), |count, panel| {
                let count = if panel_roots_are_projection(panel) {
                    count.checked_add(panel.roots.len()).ok_or_else(|| {
                        PyMemoryError::new_err("callback root count overflows storage")
                    })?
                } else {
                    count
                };
                count
                    .checked_add(panel.projection_roots.len())
                    .and_then(|count| count.checked_add(panel.supplier_projection_roots.len()))
                    .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
            })
    }

    fn pin_projection_roots(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self.count_projection_roots()?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for panel in &self.roots {
            if panel_roots_are_projection(panel) {
                pins.extend(panel.roots.iter().map(|root| root.clone_ref(py)));
            }
            pins.extend(panel.projection_roots.iter().map(|root| root.clone_ref(py)));
            pins.extend(
                panel
                    .supplier_projection_roots
                    .iter()
                    .map(|root| root.clone_ref(py)),
            );
        }
        pins.extend(
            self.recipe_projection_roots
                .iter()
                .map(|root| root.clone_ref(py)),
        );
        Ok(pins)
    }

    fn pin_all_roots(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self
            .count_non_projection_roots()?
            .checked_add(self.count_projection_roots()?)
            .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for panel in &self.roots {
            pins.extend(panel.roots.iter().map(|root| root.clone_ref(py)));
            pins.extend(panel.projection_roots.iter().map(|root| root.clone_ref(py)));
            pins.extend(
                panel
                    .supplier_projection_roots
                    .iter()
                    .map(|root| root.clone_ref(py)),
            );
        }
        pins.extend(self.slot_roots.iter().map(|root| root.clone_ref(py)));
        pins.extend(
            self.legend_content_roots
                .iter()
                .flatten()
                .map(|root| root.clone_ref(py)),
        );
        pins.extend(
            self.recipe_projection_roots
                .iter()
                .map(|root| root.clone_ref(py)),
        );
        Ok(pins)
    }

    pub(super) fn snapshot(&self, py: Python<'_>) -> PyResult<(Arc<Canvas>, CallbackRoots)> {
        let native = native_snapshot(self.native.as_ref())?;
        let roots = self.pin_all_roots(py)?;
        Ok((native, roots))
    }

    pub(super) fn projection_pins(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        self.pin_projection_roots(py)
    }

    fn snapshot_embed(&self, py: Python<'_>) -> PyResult<(Arc<Canvas>, RootCapture)> {
        let native = native_snapshot(self.native.as_ref())?;
        let scoped_count = self
            .roots
            .iter()
            .filter(|panel| panel.key.is_some() && !panel.roots.is_empty())
            .count();
        let mut scoped = Vec::new();
        scoped
            .try_reserve(scoped_count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for panel in &self.roots {
            if let Some(key) = &panel.key {
                if !panel.roots.is_empty() {
                    scoped.push((key.panel.clone(), key.slot, clone_roots(py, &panel.roots)?));
                }
            }
        }
        let mut roots = Vec::new();
        let root_count = self
            .roots
            .iter()
            .try_fold(self.slot_roots.len(), |count, panel| {
                if panel.key.is_none() {
                    count.checked_add(panel.roots.len()).ok_or_else(|| {
                        PyMemoryError::new_err("callback root count overflows storage")
                    })
                } else {
                    Ok(count)
                }
            })?
            .checked_add(self.legend_content_roots.checked_len()?)
            .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))?;
        roots
            .try_reserve(root_count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        roots.extend(
            self.roots
                .iter()
                .filter(|panel| panel.key.is_none())
                .flat_map(|panel| panel.roots.iter())
                .chain(self.slot_roots.iter())
                .chain(self.legend_content_roots.iter().flatten())
                .map(|root| root.clone_ref(py)),
        );
        let projection_count =
            self.roots
                .iter()
                .try_fold(self.recipe_projection_roots.len(), |count, panel| {
                    count
                        .checked_add(panel.projection_roots.len())
                        .and_then(|count| count.checked_add(panel.supplier_projection_roots.len()))
                        .ok_or_else(|| {
                            PyMemoryError::new_err("callback root count overflows storage")
                        })
                })?;
        let mut projection_roots = Vec::new();
        projection_roots
            .try_reserve(projection_count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        projection_roots.extend(
            self.roots
                .iter()
                .flat_map(|panel| {
                    panel
                        .projection_roots
                        .iter()
                        .chain(panel.supplier_projection_roots.iter())
                })
                .chain(self.recipe_projection_roots.iter())
                .map(|root| root.clone_ref(py)),
        );
        Ok((
            native,
            RootCapture {
                scoped,
                roots,
                projection_roots,
            },
        ))
    }

    pub(super) fn snapshot_split(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Arc<Canvas>, CallbackRoots, CallbackRoots)> {
        let native = native_snapshot(self.native.as_ref())?;
        let pins = self.pin_non_projection_roots(py)?;
        let proj = self.pin_projection_roots(py)?;
        Ok((native, pins, proj))
    }
}

#[pymethods]
impl PyCanvasOwner {
    #[staticmethod]
    fn grid(py: Python<'_>, rows: &Bound<'_, PyAny>, columns: &Bound<'_, PyAny>) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let rows = crate::input::numeric_argument(rows)?;
        let columns = crate::input::numeric_argument(columns)?;
        Ok(Self {
            native: Some(Arc::new(
                Canvas::grid(rows, columns)
                    .map_err(crate::native_error)?
                    .default_theme(default_theme),
            )),
            roots: Vec::new(),
            slot_roots: Vec::new(),
            recipe_projection_roots: Vec::new(),
            legend_content_roots: values::LegendContentRoots::default(),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (*, x_cuts, y_cuts))]
    fn split(py: Python<'_>, x_cuts: Py<PyAny>, y_cuts: Py<PyAny>) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let x_cuts = x_cuts.into_bound(py);
        let y_cuts = y_cuts.into_bound(py);
        let x_cuts = parse_cuts(&x_cuts)?;
        let y_cuts = parse_cuts(&y_cuts)?;
        let canvas = Canvas::split(x_cuts, y_cuts)
            .map_err(crate::native_error)?
            .default_theme(default_theme);
        Ok(Self {
            native: Some(Arc::new(canvas)),
            roots: Vec::new(),
            slot_roots: Vec::new(),
            recipe_projection_roots: Vec::new(),
            legend_content_roots: values::LegendContentRoots::default(),
        })
    }

    #[staticmethod]
    fn free(py: Python<'_>) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        Ok(Self {
            native: Some(Arc::new(Canvas::free().default_theme(default_theme))),
            roots: Vec::new(),
            slot_roots: Vec::new(),
            recipe_projection_roots: Vec::new(),
            legend_content_roots: values::LegendContentRoots::default(),
        })
    }

    fn get_x_cuts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let native = native_snapshot(self.native.as_ref())?;
        PyTuple::new(
            py,
            native
                .get_x_cuts()
                .iter()
                .copied()
                .map(|native| values::composition::PyPositionComponent { native }),
        )
    }

    fn get_y_cuts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let native = native_snapshot(self.native.as_ref())?;
        PyTuple::new(
            py,
            native
                .get_y_cuts()
                .iter()
                .copied()
                .map(|native| values::composition::PyPositionComponent { native }),
        )
    }

    #[pyo3(signature=(*,scope="full",cancel=None))]
    fn get_recipe(
        slf: &Bound<'_, Self>,
        scope: &str,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let scope = crate::recipe::canvas_scope(scope)?;
        let declaration =
            Self::with_snapshot(slf, operation::options(cancel), move |canvas, options| {
                canvas.get_recipe_with_scope_and_operation(scope, options)
            })?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[pyo3(signature=(path,*,scope="full",cancel=None))]
    fn recipe(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        scope: &str,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let scope = crate::recipe::canvas_scope(scope)?;
        let path = path.extract::<std::path::PathBuf>()?;
        let declaration =
            Self::with_snapshot(slf, operation::options(cancel), move |canvas, options| {
                canvas.recipe_with_scope_and_operation(path, scope, options)
            })?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[pyo3(signature=(source,*,cancel=None))]
    fn apply_style(
        slf: &Bound<'_, Self>,
        source: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        let source = crate::recipe::StyleArgument::parse(source)?;
        let (expected, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let snapshot = Arc::clone(&expected);
        let prepared = callbacks::with_operation(
            slf.py(),
            pins,
            None,
            operation::options(cancel),
            move |operation| {
                snapshot
                    .as_ref()
                    .clone()
                    .apply_style_with_operation(source.source(), operation)
            },
        )?;
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "Canvas changed during style preparation; the stale edit was not committed",
                ));
            }
            owner.native.replace(Arc::new(prepared))
        };
        drop(retired);
        Ok(())
    }

    fn copy(slf: &Bound<'_, Self>) -> PyResult<Self> {
        let mut roots = Vec::new();
        let (native, slot_roots, recipe_projection_roots, legend_content_roots) = {
            let owner = slf.try_borrow()?;
            let native = native_snapshot(owner.native.as_ref())?;
            roots
                .try_reserve(owner.roots.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for panel in &owner.roots {
                roots.push(PanelRoots {
                    anchor: panel.anchor.clone(),
                    key: panel.key.clone(),
                    roots: clone_roots(slf.py(), &panel.roots)?,
                    projection_roots: clone_roots(slf.py(), &panel.projection_roots)?,
                    supplier_projection_roots: clone_roots(
                        slf.py(),
                        &panel.supplier_projection_roots,
                    )?,
                });
            }
            (
                native,
                clone_roots(slf.py(), &owner.slot_roots)?,
                clone_roots(slf.py(), &owner.recipe_projection_roots)?,
                owner.legend_content_roots.clone_roots(slf.py())?,
            )
        };
        Ok(Self {
            native: Some(native),
            roots,
            slot_roots,
            recipe_projection_roots,
            legend_content_roots,
        })
    }

    #[pyo3(signature = (target, plot, *, row_span=1, column_span=1, overwrite=false))]
    fn panel(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        plot: &Bound<'_, PyPlotOwner>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row_span: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column_span: usize,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let (plot, roots) = plot.try_borrow()?.snapshot_embed(slf.py())?;
        let content = all_families!(call_configs, plot.as_ref(), config => PanelContent::from(&config.native));
        Self::place_content(slf, expected, target, content, roots, overwrite)
    }

    #[pyo3(signature = (target, canvas, *, row_span, column_span, overwrite=false))]
    fn panel_canvas(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        canvas: &Bound<'_, Self>,
        row_span: &Bound<'_, PyAny>,
        column_span: &Bound<'_, PyAny>,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let row_span = crate::input::numeric_argument(row_span)?;
        let column_span = crate::input::numeric_argument(column_span)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let (content, roots) = Self::capture_nested_canvas(slf.py(), canvas)?;
        Self::place_content(slf, expected, target, content, roots, overwrite)
    }

    #[pyo3(signature = (target, title, body, unset, *, row_span=1, column_span=1, overwrite=false))]
    #[expect(
        clippy::too_many_arguments,
        reason = "text content and its placement options are independent"
    )]
    fn panel_text(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        title: &Bound<'_, PyAny>,
        body: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row_span: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column_span: usize,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let title = values::text_intent(title, unset, unset, unset)?.native;
        let body = values::text_intent(body, unset, unset, unset)?.native;
        let panel =
            lichtung_plot::layout::TextPanel::new(title, body).map_err(crate::native_error)?;
        Self::place_content(
            slf,
            expected,
            target,
            panel.into(),
            RootCapture::plain(Vec::new(), Vec::new()),
            overwrite,
        )
    }

    #[pyo3(signature = (target, content, *, row_span=1, column_span=1, overwrite=false))]
    fn panel_native_content(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        content: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row_span: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column_span: usize,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let (panel_content, roots) = native_panel_content(slf.py(), content)?;
        Self::place_content(
            slf,
            expected,
            target,
            panel_content,
            RootCapture::plain(roots, Vec::new()),
            overwrite,
        )
    }

    #[pyo3(signature=(target, source, *, width=None, height=None, fit, position, image_rendering, row_span=1, column_span=1, overwrite=false))]
    #[expect(
        clippy::too_many_arguments,
        reason = "fixed content and its independent sizing and grid placement options"
    )]
    fn panel_fixed(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        source: &Bound<'_, PyAny>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] width: Option<f64>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] height: Option<f64>,
        fit: &str,
        position: &Bound<'_, PyAny>,
        image_rendering: &str,
        #[pyo3(from_py_with=crate::input::numeric_argument)] row_span: usize,
        #[pyo3(from_py_with=crate::input::numeric_argument)] column_span: usize,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let image = values::composition::panel_image(
            source,
            width,
            height,
            fit,
            position,
            image_rendering,
        )?;
        let content = PanelContent::try_from(image).map_err(crate::native_error)?;
        Self::place_content(
            slf,
            expected,
            target,
            content,
            RootCapture::plain(Vec::new(), Vec::new()),
            overwrite,
        )
    }

    #[pyo3(signature=(plot, rect, name=None))]
    fn panel_free(
        slf: &Bound<'_, Self>,
        plot: &Bound<'_, PyPlotOwner>,
        rect: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::free(rect, name)?;
        let (plot, roots) = plot.try_borrow()?.snapshot_embed(slf.py())?;
        let content = all_families!(call_configs, plot.as_ref(), config => PanelContent::from(&config.native));
        Self::place_content(slf, expected, target, content, roots, false)
    }

    #[pyo3(signature=(canvas, rect, name=None))]
    fn panel_free_canvas(
        slf: &Bound<'_, Self>,
        canvas: &Bound<'_, Self>,
        rect: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::free(rect, name)?;
        let (content, roots) = Self::capture_nested_canvas(slf.py(), canvas)?;
        Self::place_content(slf, expected, target, content, roots, false)
    }

    #[pyo3(signature=(content, rect, name=None))]
    fn panel_free_native_content(
        slf: &Bound<'_, Self>,
        content: &Bound<'_, PyAny>,
        rect: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::free(rect, name)?;
        let (panel_content, roots) = native_panel_content(slf.py(), content)?;
        Self::place_content(
            slf,
            expected,
            target,
            panel_content,
            RootCapture::plain(roots, Vec::new()),
            false,
        )
    }

    #[pyo3(signature=(source, *, width=None, height=None, fit, position, image_rendering, rect, name=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "fixed content and its independent sizing and free-panel options"
    )]
    fn panel_free_fixed(
        slf: &Bound<'_, Self>,
        source: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: Option<f64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: Option<f64>,
        fit: &str,
        position: &Bound<'_, PyAny>,
        image_rendering: &str,
        rect: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::free(rect, name)?;
        let image = values::composition::panel_image(
            source,
            width,
            height,
            fit,
            position,
            image_rendering,
        )?;
        let content = PanelContent::try_from(image).map_err(crate::native_error)?;
        Self::place_content(
            slf,
            expected,
            target,
            content,
            RootCapture::plain(Vec::new(), Vec::new()),
            false,
        )
    }

    #[pyo3(signature = (placement, name=None))]
    fn panel_placement(
        slf: &Bound<'_, Self>,
        placement: &Bound<'_, super::composition::PyPlacement>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let name = parse_panel_name(name)?;
        let expected = Self::current_native(slf)?;
        let (native, roots, projection_roots, supplier_projection_roots) =
            placement.try_borrow()?.snapshot_canvas(slf.py())?;
        let placement = match name {
            Some(name) => PanelPlacement::named(name, native).map_err(crate::native_error)?,
            None => PanelPlacement::new(native),
        };
        let mut incoming = (roots, projection_roots, supplier_projection_roots);
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            {
                let current = owner.native.as_ref().ok_or_else(cleared_owner)?;
                if !Arc::ptr_eq(current, &expected) {
                    return Err(PyRuntimeError::new_err(
                        "canvas changed during configuration preparation; the stale edit was not committed",
                    ));
                }
            }
            drop(expected);
            let has_roots =
                !incoming.0.is_empty() || !incoming.1.is_empty() || !incoming.2.is_empty();
            if has_roots {
                owner
                    .roots
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            let canvas = owner.native.as_mut().ok_or_else(cleared_owner)?;
            let path = Arc::make_mut(canvas)
                .place_panel_placement(placement)
                .map_err(crate::native_error)?;
            if has_roots {
                owner.roots.push(PanelRoots {
                    anchor: PanelAnchor::Free(path),
                    key: None,
                    roots: std::mem::take(&mut incoming.0),
                    projection_roots: std::mem::take(&mut incoming.1),
                    supplier_projection_roots: std::mem::take(&mut incoming.2),
                });
            }
            Ok(())
        })();
        drop(incoming);
        result
    }

    fn name_panel(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column: usize,
        name: &str,
    ) -> PyResult<()> {
        Self::update(slf, |canvas| canvas.name_panel(row, column, name))
    }

    fn slots(&self) -> PyResult<Vec<values::data::access::PyPanelSlot>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native
            .slots()
            .into_iter()
            .map(|native| values::data::access::PyPanelSlot { native })
            .collect())
    }

    fn free_panels(&self) -> PyResult<Vec<PyFreePanel>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native
            .free_panels()
            .into_iter()
            .map(|native| PyFreePanel { native })
            .collect())
    }

    fn get_rect(&self, path: &Bound<'_, PyAny>) -> PyResult<Option<PyLayoutRect>> {
        let path = panel_selector(path)?;
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native.get_rect(path).map(|native| PyLayoutRect { native }))
    }

    fn set_rect(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        new_rect: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let path = panel_selector(path)?;
        let rect = parse_layout_rect(new_rect)?;
        let candidate = expected
            .as_ref()
            .clone()
            .set_rect(path, rect)
            .map_err(crate::native_error)?;
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            let current = owner.native.as_ref().ok_or_else(cleared_owner)?;
            if !Arc::ptr_eq(current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during configuration preparation; the stale edit was not committed",
                ));
            }
            owner.native.replace(Arc::new(candidate))
        };
        drop(retired);
        Ok(())
    }

    #[pyo3(signature=(targets, /, *, before=None, after=None, to=None))]
    fn move_free_panels(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        before: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        to: Option<&str>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let targets = free_panel_targets(targets)?;
        let order = free_panel_order(before, after, to)?;
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .move_free_panels(targets, order)
                .map_err(crate::native_error)?,
        );
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during configuration preparation; the stale move was not committed",
                ));
            }
            owner.native.replace(candidate)
        };
        drop(retired);
        Ok(())
    }

    #[pyo3(signature=(targets, /))]
    fn remove_free_panels(slf: &Bound<'_, Self>, targets: &Bound<'_, PyAny>) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let targets = free_panel_targets(targets)?;
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .remove_free_panels(targets.iter())
                .map_err(crate::native_error)?,
        );
        let mut removed = std::collections::HashSet::new();
        removed
            .try_reserve(targets.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for path in &targets {
            let canonical = expected.as_ref().free_panel_path(path).ok_or_else(|| {
                PyRuntimeError::new_err(
                    "canvas free-panel identity could not be resolved for callback roots",
                )
            })?;
            removed.insert(canonical);
        }
        let mut retired = Vec::new();
        let mut retired_native = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during configuration preparation; the stale removal was not committed",
                ));
            }
            if !removed.is_empty() {
                retired
                    .try_reserve(owner.roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            retired_native = owner.native.replace(candidate);
            retire_free_roots(
                &mut owner.roots,
                &mut retired,
                |anchor| matches!(anchor, PanelAnchor::Free(path) if removed.contains(path)),
            );
            Ok(())
        })();
        drop((retired, retired_native));
        result
    }

    #[pyo3(signature=(path, plot, /))]
    fn replace_free_panel_plot(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        plot: &Bound<'_, PyPlotOwner>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let path = free_panel_path_selector(path)?;
        if expected.free_panel_placement(path.clone()).is_some() {
            let (native, roots, projection_roots) = plot.try_borrow()?.snapshot_split(py)?;
            let source = all_families!(call_configs, native.as_ref(), config => CompositionSource::from(&config.native));
            return Self::replace_free_placement_source(
                slf,
                expected,
                path,
                source,
                roots,
                projection_roots,
            );
        }
        let (plot, roots) = plot.try_borrow()?.snapshot_embed(py)?;
        let content = all_families!(call_configs, plot.as_ref(), config => PanelContent::from(&config.native));
        Self::replace_free_content(slf, expected, &path, content, roots)
    }

    #[pyo3(signature=(path, canvas, /))]
    fn replace_free_panel_canvas(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        canvas: &Bound<'_, Self>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let path = free_panel_path_selector(path)?;
        if expected.free_panel_placement(path.clone()).is_some() {
            let (native, roots, projection_roots) = canvas.try_borrow()?.snapshot_split(py)?;
            let source: CompositionSource = native.as_ref().into();
            return Self::replace_free_placement_source(
                slf,
                expected,
                path,
                source,
                roots,
                projection_roots,
            );
        }
        let (content, roots) = Self::capture_nested_canvas(slf.py(), canvas)?;
        Self::replace_free_content(slf, expected, &path, content, roots)
    }

    #[pyo3(signature=(path, content, /))]
    fn replace_free_panel_native_content(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        content: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let path = free_panel_path_selector(path)?;
        if expected.free_panel_placement(path.clone()).is_some() {
            let (source, roots, projection_roots) = super::composition::capture_source(content)?;
            return Self::replace_free_placement_source(
                slf,
                expected,
                path,
                source,
                roots,
                projection_roots,
            );
        }
        let (content, roots) = native_panel_content(slf.py(), content)?;
        Self::replace_free_content(
            slf,
            expected,
            &path,
            content,
            RootCapture::plain(roots, Vec::new()),
        )
    }

    #[pyo3(signature=(path, placement, /))]
    fn replace_free_panel_placement(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        placement: &Bound<'_, super::composition::PyPlacement>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let path = free_panel_path_selector(path)?;
        let lookup = path.clone();
        let (native, roots, projection_roots, supplier_projection_roots) =
            placement.try_borrow()?.snapshot_canvas(py)?;
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .replace_free_panel(path, native)
                .map_err(crate::native_error)?,
        );
        let canonical = candidate.free_panel_path(lookup).ok_or_else(|| {
            PyRuntimeError::new_err(
                "canvas free-panel identity could not be resolved for callback roots",
            )
        })?;
        Self::commit_free_replacement(
            slf,
            expected,
            &canonical,
            candidate,
            RootCapture {
                scoped: Vec::new(),
                roots,
                projection_roots,
            },
            supplier_projection_roots,
            false,
        )
    }

    #[pyo3(signature=(path, source, /))]
    fn replace_free_panel_fixed(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        source: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let path = free_panel_path_selector(path)?;
        if expected.free_panel_placement(path.clone()).is_some() {
            let (source, roots, projection_roots) = super::composition::capture_source(source)?;
            return Self::replace_free_placement_source(
                slf,
                expected,
                path,
                source,
                roots,
                projection_roots,
            );
        }
        let center = PyString::new(py, "center");
        let image = values::composition::panel_image(
            source,
            None,
            None,
            "contain",
            center.as_any(),
            "auto",
        )?;
        let content = PanelContent::try_from(image).map_err(crate::native_error)?;
        Self::replace_free_content(
            slf,
            expected,
            &path,
            content,
            RootCapture::plain(Vec::new(), Vec::new()),
        )
    }

    #[pyo3(signature = (row, column, *, min_width, min_height, row_span=1, column_span=1))]
    fn reserve(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] min_width: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] min_height: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row_span: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column_span: usize,
    ) -> PyResult<()> {
        let reservation = ReservedSlot::at_least(min_width, min_height)
            .and_then(|slot| slot.span(row_span, column_span))
            .map_err(crate::native_error)?;
        Self::update(slf, |canvas| canvas.reserve(row, column, reservation))
    }

    fn get_column_track(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> PyResult<Option<PyTrackSize>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        Ok(native
            .get_column_track(index)
            .map(|native| PyTrackSize { native }))
    }

    fn column_track(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
        size: &PyTrackSize,
    ) -> PyResult<()> {
        let size = size.native;
        Self::update(slf, |canvas| canvas.column_track(index, size))
    }

    fn clear_column_track(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> PyResult<()> {
        Self::update(slf, |canvas| canvas.clear_column_track(index))
    }

    fn get_row_track(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> PyResult<Option<PyTrackSize>> {
        let native = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        Ok(native
            .get_row_track(index)
            .map(|native| PyTrackSize { native }))
    }

    fn row_track(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
        size: &PyTrackSize,
    ) -> PyResult<()> {
        let size = size.native;
        Self::update(slf, |canvas| canvas.row_track(index, size))
    }

    fn clear_row_track(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> PyResult<()> {
        Self::update(slf, |canvas| canvas.clear_row_track(index))
    }

    fn get_title(&self) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_title()
            .map(Into::into))
    }

    fn get_subtitle(&self) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_subtitle()
            .map(Into::into))
    }

    fn get_caption(&self) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_caption()
            .map(Into::into))
    }

    fn get_column_header(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] start_column: usize,
    ) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_column_header(start_column)
            .map(Into::into))
    }

    fn get_row_header(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] start_row: usize,
    ) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_row_header(start_row)
            .map(Into::into))
    }

    fn get_row_title(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row: usize,
    ) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_row_title(row)
            .map(Into::into))
    }

    fn title(
        slf: &Bound<'_, Self>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::edit_text(slf, TextSlot::Title, text, style, layout, unset)
    }

    fn subtitle(
        slf: &Bound<'_, Self>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::edit_text(slf, TextSlot::Subtitle, text, style, layout, unset)
    }

    fn caption(
        slf: &Bound<'_, Self>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::edit_text(slf, TextSlot::Caption, text, style, layout, unset)
    }

    fn column_header(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] start_column: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] span: usize,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let text = fresh_text(values::text_intent(text, style, layout, unset)?);
        Self::update(slf, |canvas| canvas.column_header(start_column, span, text))
    }

    fn row_header(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] start_row: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] span: usize,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let text = fresh_text(values::text_intent(text, style, layout, unset)?);
        Self::update(slf, |canvas| canvas.row_header(start_row, span, text))
    }

    fn row_title(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row: usize,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let text = fresh_text(values::text_intent(text, style, layout, unset)?);
        Self::update(slf, |canvas| canvas.row_title(row, text))
    }

    fn theme(slf: &Bound<'_, Self>, theme: Option<PyRef<'_, PyTheme>>) -> PyResult<()> {
        let native = theme.map(|theme| theme.native.clone());
        Self::update(slf, |canvas| Ok(canvas.theme(native)))
    }

    #[pyo3(signature=(*, slot=None, panel=None, parent=None, name=None, role=None, axis=None, side=None))]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete ElementQuery keyword filters"
    )]
    fn elements<'py>(
        &self,
        py: Python<'py>,
        slot: Option<&Bound<'_, PyAny>>,
        panel: Option<&values::data::access::PyPanelPath>,
        parent: Option<&values::data::access::PyElementRef>,
        name: Option<String>,
        role: Option<&Bound<'_, PyAny>>,
        axis: Option<&values::numeric::coords::PyAxisRef>,
        side: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        use values::{data::access::PyElementRef, object_model::extended_query};
        let query = extended_query(slot, panel, parent, name, role, axis, side)?;
        let native = native_snapshot(self.native.as_ref())?;
        let references = native.elements(query).map_err(crate::native_error)?;
        PyTuple::new(
            py,
            references.into_iter().map(|native| PyElementRef { native }),
        )
    }

    #[pyo3(signature=(target=None, /, *, panel=None, parent=None, name=None, role=None, axis=None, side=None))]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete ElementQuery keyword filters"
    )]
    fn element_ref(
        &self,
        target: Option<&Bound<'_, PyAny>>,
        panel: Option<&values::data::access::PyPanelPath>,
        parent: Option<&values::data::access::PyElementRef>,
        name: Option<String>,
        role: Option<&Bound<'_, PyAny>>,
        axis: Option<&values::numeric::coords::PyAxisRef>,
        side: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<values::data::access::PyElementRef> {
        use values::{data::access::PyElementRef, object_model::extended_query};
        let query = extended_query(target, panel, parent, name, role, axis, side)?;
        let native = native_snapshot(self.native.as_ref())?;
        Ok(PyElementRef {
            native: native.element_ref(query).map_err(crate::native_error)?,
        })
    }

    fn element_info(
        &self,
        reference: &values::data::access::PyElementRef,
    ) -> PyResult<values::object_model::PyElementInfo> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(values::object_model::PyElementInfo {
            native: native
                .element_info(&reference.native)
                .map_err(crate::native_error)?,
        })
    }

    fn element_properties(
        &self,
        py: Python<'_>,
        reference: &values::data::access::PyElementRef,
    ) -> PyResult<values::object_model::PyElementProperties> {
        let native = native_snapshot(self.native.as_ref())?;
        let props = native
            .element_properties(&reference.native)
            .map_err(crate::native_error)?;
        let kept = if matches!(
            props.point_color(),
            Ok(Some(lichtung_plot::scales::ColorChannel::Components { .. }))
        ) {
            let declaration = reference.native.declaration();
            let panel = declaration.panel().clone();
            let slot = reference.native.layer_slot();
            matching_keyed_roots(py, &self.roots, |key| layer_root_matches(key, &panel, slot))?
        } else {
            Vec::new()
        };
        Ok(values::object_model::PyElementProperties::from_parts(
            props, kept,
        ))
    }

    fn read_element(
        &self,
        py: Python<'_>,
        reference: &values::data::access::PyElementRef,
    ) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        let snap = native
            .read_element(&reference.native)
            .map_err(crate::native_error)?;
        let declaration = reference.native.declaration();
        let panel = declaration.panel().clone();
        let slot = reference.native.layer_slot();
        let whole_plot =
            reference.native.role() == ElementRole::Layer && slot == LayerSlot::Primary;
        let pins = matching_keyed_roots(py, &self.roots, |key| {
            if whole_plot {
                key.panel == panel
            } else {
                layer_root_matches(key, &panel, slot)
            }
        })?;
        values::object_model::snapshot_to_py_with_roots(py, snap, pins)
    }

    fn edit_elements_dict(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        edits: &Bound<'_, pyo3::types::PyDict>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let refs = values::object_model::extract_target_refs(targets)?;
        let first_panel = refs.first().map(|r| r.panel().clone());
        let (edit_list, pc_roots) = values::object_model::extract_edits_dict(edits)?;
        let keys = if edit_list
            .iter()
            .any(|edit| edit.field() == ElementEditField::PointColor)
        {
            point_color_root_keys(&refs)?
        } else {
            RootKeys::new(0)?
        };
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .edit_elements(refs, edit_list)
                .map_err(crate::native_error)?,
        );
        let target_anchor = first_panel
            .as_ref()
            .and_then(|p| Self::panel_anchor(&candidate, p));
        let mut incoming_roots = Some(pc_roots);
        let mut retired = Vec::new();
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during configuration preparation; the stale edit was not committed",
                ));
            }
            let incoming_nonempty = incoming_roots
                .as_ref()
                .is_some_and(|roots| !roots.is_empty());
            if !keys.is_empty() || incoming_nonempty {
                retired
                    .try_reserve(owner.roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            if incoming_nonempty {
                let Some(_) = target_anchor else {
                    return Err(PyRuntimeError::new_err(
                        "canvas panel identity could not be resolved for element roots",
                    ));
                };
                owner
                    .roots
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            let new_entry = incoming_roots.take().filter(|roots| !roots.is_empty());
            let new_entry = new_entry.map(|roots| PanelRoots {
                anchor: target_anchor.expect("validated root anchor"),
                key: keys.first().cloned(),
                roots,
                projection_roots: Vec::new(),
                supplier_projection_roots: Vec::new(),
            });
            owner.native.replace(candidate);
            remove_root_entries(&mut owner.roots, &keys, &mut retired);
            if let Some(entry) = new_entry {
                owner.roots.push(entry);
            }
            Ok(())
        })();
        drop((retired, incoming_roots));
        result
    }

    #[expect(
        clippy::too_many_lines,
        reason = "prepares fallible keyed callback root retirement and commits replacement atomically"
    )]
    fn replace_element(
        slf: &Bound<'_, Self>,
        reference: &values::data::access::PyElementRef,
        replacement: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let target = reference.native.clone();
        let target_panel = target.declaration().panel().clone();
        let target_slot = target.layer_slot();
        let is_root = target.role() == ElementRole::Layer;
        let key = |slot| ElementRootKey {
            panel: target_panel.clone(),
            slot,
        };
        let mut retire_keys = RootKeys::new(3)?;
        let (store_key, append) = match target_slot {
            LayerSlot::Primary if is_root => {
                retire_keys.insert(key(ElementRootSlot::PointColor(LayerSlot::Primary)));
                (key(ElementRootSlot::PointColor(LayerSlot::Primary)), false)
            }
            LayerSlot::Primary => (key(ElementRootSlot::Extra(LayerSlot::Primary)), true),
            LayerSlot::Added(slot_id) if is_root => {
                retire_keys.insert(key(ElementRootSlot::PointColor(LayerSlot::Added(slot_id))));
                retire_keys.insert(key(ElementRootSlot::Extra(LayerSlot::Added(slot_id))));
                retire_keys.insert(key(ElementRootSlot::LayerExtra(slot_id)));
                (key(ElementRootSlot::LayerExtra(slot_id)), false)
            }
            LayerSlot::Added(slot_id) => (key(ElementRootSlot::LayerExtra(slot_id)), true),
            _ if is_root => {
                retire_keys.insert(key(ElementRootSlot::PointColor(target_slot)));
                (key(ElementRootSlot::PointColor(target_slot)), false)
            }
            _ => (key(ElementRootSlot::Extra(target_slot)), true),
        };
        let (snap, roots) = values::object_model::extract_replacement_snapshot(py, replacement)?;
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .replace_element(&target, snap)
                .map_err(crate::native_error)?,
        );
        let target_anchor = Self::panel_anchor(&candidate, target.panel());
        let mut incoming_roots = Some(roots);
        let mut retired = Vec::new();
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during configuration preparation; the stale replacement was not committed",
                ));
            }
            let incoming_nonempty = incoming_roots
                .as_ref()
                .is_some_and(|roots| !roots.is_empty());
            if !retire_keys.is_empty() {
                retired
                    .try_reserve(owner.roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            let mut append_index = None;
            if append && incoming_nonempty {
                if let Some(index) = owner
                    .roots
                    .iter()
                    .position(|panel| panel.key.as_ref() == Some(&store_key))
                {
                    let additional = incoming_roots.as_ref().map_or(0, Vec::len);
                    owner.roots[index]
                        .roots
                        .try_reserve(additional)
                        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                    append_index = Some(index);
                }
            }
            let push_new = incoming_nonempty && append_index.is_none();
            if push_new {
                let Some(_) = target_anchor else {
                    return Err(PyRuntimeError::new_err(
                        "canvas panel identity could not be resolved for element roots",
                    ));
                };
                owner
                    .roots
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            let new_roots = incoming_roots.take().filter(|roots| !roots.is_empty());
            owner.native.replace(candidate);
            remove_root_entries(&mut owner.roots, &retire_keys, &mut retired);
            if let Some(index) = append_index {
                owner.roots[index]
                    .roots
                    .extend(new_roots.expect("nonempty append roots"));
            } else if push_new {
                owner.roots.push(PanelRoots {
                    anchor: target_anchor.clone().expect("validated root anchor"),
                    key: Some(store_key),
                    roots: new_roots.expect("nonempty replacement roots"),
                    projection_roots: Vec::new(),
                    supplier_projection_roots: Vec::new(),
                });
            }
            Ok(())
        })();
        drop((retired, incoming_roots));
        result
    }

    #[pyo3(signature=(targets, *, before=None, after=None, to=None))]
    fn move_elements(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        before: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        to: Option<&str>,
    ) -> PyResult<()> {
        let refs = values::object_model::extract_target_refs(targets)?;
        let order = values::object_model::extract_layer_order(before, after, to)?;
        Self::update(slf, |native| native.move_elements(refs, order))
    }

    fn remove_elements(slf: &Bound<'_, Self>, targets: &Bound<'_, PyAny>) -> PyResult<()> {
        let refs = values::object_model::extract_target_refs(targets)?;
        let keys = removal_root_keys(&refs)?;
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let candidate = Arc::new(
            expected
                .as_ref()
                .clone()
                .remove_elements(refs)
                .map_err(crate::native_error)?,
        );
        let mut retired = Vec::new();
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during configuration preparation; the stale edit was not committed",
                ));
            }
            if !keys.is_empty() {
                retired
                    .try_reserve(owner.roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            owner.native.replace(candidate);
            remove_root_entries(&mut owner.roots, &keys, &mut retired);
            Ok(())
        })();
        drop(retired);
        result
    }

    #[pyo3(signature=(*, cancel=None))]
    fn render_for_picking(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<values::object_model::PyPickFrame> {
        let py = slf.py();
        let frame_roots = slf.try_borrow()?.projection_pins(py)?;
        let frame =
            Self::with_snapshot(slf, operation::options(cancel), move |native, options| {
                native.render_for_picking_with_operation(options)
            })?;
        let frame_roots =
            callbacks::retain_frozen_projection_roots(py, frame_roots, frame.output())?;
        Ok(values::object_model::PyPickFrame::with_roots(
            frame,
            frame_roots,
        ))
    }

    #[pyo3(signature=(*, target=None, panel=None, role=None))]
    fn data_roles<'py>(
        &self,
        py: Python<'py>,
        target: Option<&values::data::access::PyElementRef>,
        panel: Option<&values::data::access::PyPanelPath>,
        role: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        if target.is_some() && panel.is_some() {
            return Err(PyTypeError::new_err(
                "target and panel are mutually exclusive",
            ));
        }
        let native = native_snapshot(self.native.as_ref())?;
        let roles = match (&target, &panel) {
            (Some(target), None) => native.data_roles_at(&target.native),
            (None, Some(panel)) => native.data_roles_in(&panel.native),
            _ => native.data_roles(),
        }
        .map_err(crate::native_error)?;
        values::data::access::roles_tuple(py, roles, role)
    }

    fn data(&self, value: &Bound<'_, PyAny>) -> PyResult<values::data::access::PyDataValue> {
        use lichtung_plot::{data::DataSelector, elements::LayerSlot};
        let selector = values::data::access::selector(value)?;
        let native = native_snapshot(self.native.as_ref())?;
        let snapshot = match &selector {
            DataSelector::Reference(reference) => {
                native.read_element(reference.owner().expect("actual bound role owner"))
            }
            _ => native
                .element_ref(LayerSlot::Primary)
                .and_then(|reference| native.read_element(&reference)),
        }
        .map_err(crate::native_error)?;
        values::data::access::PyLayer::snapshot(snapshot)?.read(selector)
    }
    fn get_theme(&self) -> PyResult<Option<PyTheme>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native.get_theme().cloned().map(|native| PyTheme { native }))
    }

    fn default_theme(slf: &Bound<'_, Self>, theme: Option<PyRef<'_, PyTheme>>) -> PyResult<()> {
        let native = theme.map(|theme| theme.native.clone());
        Self::update(slf, |canvas| Ok(canvas.default_theme(native)))
    }

    fn get_default_theme(&self) -> PyResult<Option<PyTheme>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native
            .get_default_theme()
            .cloned()
            .map(|native| PyTheme { native }))
    }

    fn labels(slf: &Bound<'_, Self>, labels: PyRef<'_, PyLabels>) -> PyResult<()> {
        let native = labels.native.clone();
        drop(labels);
        Self::update(slf, |canvas| Ok(canvas.labels(native)))
    }

    fn width(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: u32,
    ) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.width(width)))
    }

    fn max_width(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] maximum: u32,
    ) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.max_width(maximum)))
    }

    fn size(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: u32,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: u32,
    ) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.size(width, height)))
    }

    fn size_with_unit(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: f64,
        unit: &str,
    ) -> PyResult<()> {
        let unit = policy::size_unit(unit)?;
        Self::update(slf, |canvas| canvas.size_with_unit(width, height, unit))
    }

    fn legend_policy(slf: &Bound<'_, Self>, policy: &str) -> PyResult<()> {
        let policy = policy::canvas_legend(policy)?;
        Self::update(slf, |canvas| Ok(canvas.legend_policy(policy)))
    }

    fn legend_composition(slf: &Bound<'_, Self>, composition: &str) -> PyResult<()> {
        let composition = policy::composition(composition)?;
        Self::update(slf, |canvas| Ok(canvas.legend_composition(composition)))
    }

    fn legend_content(
        slf: &Bound<'_, Self>,
        prepend: &Bound<'_, PyAny>,
        append: &Bound<'_, PyAny>,
        edit: &Bound<'_, PyAny>,
        replace: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let expected = {
            let owner = slf.try_borrow()?;
            native_snapshot(owner.native.as_ref())?
        };
        let (content, roots) =
            values::parse_legend_content(slf.py(), prepend, append, edit, replace, unset)?;
        let candidate = Arc::new(expected.as_ref().clone().legend_content(content));
        let mut incoming_roots = Some(roots);
        let mut retired = None;
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            let current = native_snapshot(owner.native.as_ref())?;
            if !Arc::ptr_eq(&current, &expected) {
                return Err(PyRuntimeError::new_err(
                    "canvas changed during legend content preparation; the stale edit was not committed",
                ));
            }
            let old_roots = std::mem::replace(
                &mut owner.legend_content_roots,
                incoming_roots
                    .take()
                    .expect("prepared legend content roots are committed once"),
            );
            retired = Some((owner.native.replace(candidate), old_roots));
            Ok(())
        })();
        drop(retired);
        drop(incoming_roots);
        result
    }

    fn get_legend_content(&self, py: Python<'_>) -> PyResult<values::PyLegendContent> {
        let native = native_snapshot(self.native.as_ref())?;
        let content = native.get_legend_content().clone();
        let roots = self.legend_content_roots.clone_roots(py)?;
        Ok(values::PyLegendContent::new(content, roots))
    }

    fn guide_text_layout(
        slf: &Bound<'_, Self>,
        role: &str,
        layout: PyRef<'_, PyTextLayout>,
    ) -> PyResult<()> {
        let layout_native = layout.native.clone();
        drop(layout);
        let role = policy::guide_role(role)?;
        Self::update(slf, |canvas| {
            Ok(canvas.guide_text_layout(role, layout_native))
        })
    }

    fn panel_title_alignment(slf: &Bound<'_, Self>, alignment: &str) -> PyResult<()> {
        let alignment = policy::alignment(alignment)?;
        Self::update(slf, |canvas| Ok(canvas.panel_title_alignment(alignment)))
    }

    fn panel_subtitle_alignment(slf: &Bound<'_, Self>, alignment: &str) -> PyResult<()> {
        let alignment = policy::alignment(alignment)?;
        Self::update(slf, |canvas| Ok(canvas.panel_subtitle_alignment(alignment)))
    }

    fn category_labels(slf: &Bound<'_, Self>, policy: &str) -> PyResult<()> {
        let policy = policy::canvas_categories(policy)?;
        Self::update(slf, |canvas| Ok(canvas.category_labels(policy)))
    }

    #[pyo3(signature = (axis, panels, *, r#box="plot_area", edges="both"))]
    fn align(
        slf: &Bound<'_, Self>,
        axis: &Bound<'_, PyAny>,
        panels: &Bound<'_, PyAny>,
        r#box: &str,
        edges: &str,
    ) -> PyResult<()> {
        let axis = crate::values::numeric::coords::extract_axis_ref(axis)?;
        alignment_box(r#box)?;
        let options = AlignmentOptions::edges(alignment_edges(edges)?);
        let panels = alignment_panels(panels)?;
        Self::edit_in_place(slf, |canvas| {
            canvas.place_alignment_with(axis, panels, options)
        })
    }

    fn alignments(&self) -> PyResult<Vec<AlignmentReadback>> {
        let native = native_snapshot(self.native.as_ref())?;
        let groups = native.alignments();
        let mut result = Vec::new();
        result
            .try_reserve(groups.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for group in groups {
            let axis = match group.axis() {
                lichtung_plot::coordinates::AxisRef::X => "x",
                lichtung_plot::coordinates::AxisRef::Y => "y",
                _ => {
                    return Err(PyRuntimeError::new_err(
                        "Canvas alignment supports only primary x and y axes",
                    ));
                }
            };
            let edges = match group.edges() {
                AlignmentEdges::Both => "both",
                AlignmentEdges::Start => "start",
                AlignmentEdges::End => "end",
                AlignmentEdges::Center => "center",
            };
            let mut panels = Vec::new();
            panels
                .try_reserve(group.panels().len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for panel in group.panels() {
                panels.push(PyPanelPath {
                    native: panel.clone(),
                });
            }
            result.push((axis, panels, "plot_area", edges));
        }
        Ok(result)
    }

    fn clear_alignments(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::edit_in_place(slf, |canvas| {
            canvas.clear_alignments_in_place();
            Ok(())
        })
    }

    fn clear_alignment(slf: &Bound<'_, Self>, axis: &Bound<'_, PyAny>) -> PyResult<()> {
        let axis = crate::values::numeric::coords::extract_axis_ref(axis)?;
        Self::edit_in_place(slf, |canvas| canvas.clear_alignment_in_place(&axis))
    }

    #[pyo3(signature = (axis, panels, *, mode="domain"))]
    fn range_group(
        slf: &Bound<'_, Self>,
        axis: &Bound<'_, PyAny>,
        panels: Vec<Bound<'_, PyAny>>,
        mode: &str,
    ) -> PyResult<()> {
        let axis = crate::values::numeric::coords::extract_axis_ref(axis)?;
        let share = RangeShare::parse(mode).map_err(|_| {
            PyValueError::new_err(format!(
                "range_group mode must be 'domain' or 'ticks'; got {mode:?}"
            ))
        })?;
        let panels = panels
            .into_iter()
            .map(|panel| values::data::access::panel_selector(&panel))
            .collect::<PyResult<Vec<_>>>()?;
        Self::update(slf, |canvas| canvas.range_group_with(axis, share, panels))
    }

    #[pyo3(signature = (channel, panels, *, mode="full"))]
    fn scale_group_channel(
        slf: &Bound<'_, Self>,
        channel: &Bound<'_, PyAny>,
        panels: Vec<Bound<'_, PyAny>>,
        mode: &str,
    ) -> PyResult<()> {
        let ch = crate::values::numeric::coords::extract_scale_channel(channel)?;
        let share = ScaleShare::parse(mode).map_err(|_| {
            PyValueError::new_err(format!(
                "scale_group mode must be 'full' or 'domain'; got {mode:?}"
            ))
        })?;
        let panels = panels
            .into_iter()
            .map(|panel| values::data::access::panel_selector(&panel))
            .collect::<PyResult<Vec<_>>>()?;
        Self::update(slf, |canvas| {
            canvas.scale_group_channel_with(share, ch, panels)
        })
    }

    #[pyo3(signature = (members, *, mode="full"))]
    fn scale_group_refs(
        slf: &Bound<'_, Self>,
        members: Vec<PyRef<'_, crate::values::numeric::coords::PyScaleRef>>,
        mode: &str,
    ) -> PyResult<()> {
        let share = ScaleShare::parse(mode).map_err(|_| {
            PyValueError::new_err(format!(
                "scale_group mode must be 'full' or 'domain'; got {mode:?}"
            ))
        })?;
        let refs: Vec<_> = members.iter().map(|m| m.native.clone()).collect();
        drop(members);
        Self::update(slf, |canvas| canvas.scale_group_with(share, refs))
    }

    fn get_scale(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<(f64, f64)>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native.get_scale(&reference.native))
    }

    fn scale_groups(
        &self,
    ) -> PyResult<Vec<(String, Vec<crate::values::numeric::coords::PyScaleRef>)>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native
            .scale_groups()
            .iter()
            .map(|g| {
                (
                    g.share.as_str().to_owned(),
                    g.members
                        .iter()
                        .cloned()
                        .map(|m| crate::values::numeric::coords::PyScaleRef { native: m })
                        .collect(),
                )
            })
            .collect())
    }

    #[pyo3(signature = (index=None))]
    fn clear_scale_group(slf: &Bound<'_, Self>, index: Option<usize>) -> PyResult<()> {
        Self::update(slf, |canvas| match index {
            Some(i) => canvas.clear_scale_group(i),
            None => Ok(canvas.clear_scale_groups()),
        })
    }

    #[pyo3(signature = (axis=None))]
    fn clear_range_group(slf: &Bound<'_, Self>, axis: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let parsed = axis
            .map(crate::values::numeric::coords::extract_axis_ref)
            .transpose()?;
        Self::update(slf, |canvas| match parsed {
            Some(ref ax) => Ok(canvas.clear_range_group(ax)),
            None => Ok(canvas.clear_range_groups()),
        })
    }

    fn clear_title_style(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_title_style()))
    }

    fn clear_title_layout(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_title_layout()))
    }

    fn clear_subtitle_style(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_subtitle_style()))
    }

    fn clear_subtitle_layout(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_subtitle_layout()))
    }

    fn clear_caption_style(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_caption_style()))
    }

    fn clear_caption_layout(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_caption_layout()))
    }

    #[pyo3(signature = (*, cancel = None))]
    fn preflight(slf: &Bound<'_, Self>, cancel: Option<PyRef<'_, PyCancelToken>>) -> PyResult<()> {
        Self::with_snapshot(
            slf,
            operation::options(cancel),
            Canvas::preflight_with_operation,
        )
    }

    #[pyo3(signature = (*, cancel = None))]
    fn layout_report(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<values::layout_report::PyLayoutReport> {
        let native = Self::with_snapshot(
            slf,
            operation::options(cancel),
            Canvas::layout_report_with_operation,
        )?;
        Ok(values::layout_report::PyLayoutReport { native })
    }

    #[pyo3(signature = (*, cancel = None))]
    fn render(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        let py = slf.py();
        let out_roots = slf.try_borrow()?.projection_pins(py)?;
        let out = Self::with_snapshot(
            slf,
            operation::options(cancel),
            Canvas::render_with_operation,
        )?;
        let out_roots = callbacks::retain_frozen_projection_roots(py, out_roots, &out)?;
        Ok(PyOutput::with_roots(out, out_roots))
    }

    #[pyo3(signature = (*, cancel=None))]
    fn render_with_results(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<values::results::PyRenderWithResults> {
        let py = slf.py();
        let out_roots = slf.try_borrow()?.projection_pins(py)?;
        let native = Self::with_snapshot(
            slf,
            operation::options(cancel),
            Canvas::render_with_results_with_operation,
        )?;
        let out_roots = callbacks::retain_frozen_projection_roots(py, out_roots, native.output())?;
        Ok(values::results::PyRenderWithResults::with_roots(
            native, out_roots,
        ))
    }

    #[pyo3(signature = (path, *, preserve_text = false, region = None, pad = None, transparent = false, matte = None, cancel = None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit publication keywords are public"
    )]
    fn svg(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        preserve_text: bool,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                lichtung_plot::output::Format::svg().preserve_text(preserve_text),
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }

    #[pyo3(signature = (path, *, dpi = None, width = None, height = None, scale = None, compression = "balanced", region = None, pad = None, transparent = false, matte = None, cancel = None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit device and operation keywords are public"
    )]
    fn png(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] dpi: Option<f64>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] width: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: Option<u32>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] scale: Option<f64>,
        compression: &str,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                crate::output::png_format(dpi, width, height, scale, compression)?,
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }

    #[pyo3(signature = (path, *, region = None, pad = None, transparent = false, matte = None, cancel = None))]
    fn png_preview(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        region: Option<&Bound<'_, PyAny>>,
        pad: Option<&Bound<'_, PyAny>>,
        transparent: bool,
        matte: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        super::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                lichtung_plot::output::Format::png()
                    .sizing(lichtung_plot::output::PngSizing::Source),
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in self
            .roots
            .iter()
            .flat_map(|panel| {
                panel
                    .roots
                    .iter()
                    .chain(panel.projection_roots.iter())
                    .chain(panel.supplier_projection_roots.iter())
            })
            .chain(self.slot_roots.iter())
            .chain(self.recipe_projection_roots.iter())
            .chain(self.legend_content_roots.iter().flatten())
        {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let retired = {
            let mut owner = slf.try_borrow_mut()?;
            (
                owner.native.take(),
                std::mem::take(&mut owner.roots),
                std::mem::take(&mut owner.slot_roots),
                std::mem::take(&mut owner.recipe_projection_roots),
                std::mem::take(&mut owner.legend_content_roots),
            )
        };
        drop(retired);
        Ok(())
    }
}
