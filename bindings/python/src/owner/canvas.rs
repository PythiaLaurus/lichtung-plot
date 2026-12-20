//! Canvas captures native configurations, never external Python Plot or Canvas objects.

use crate::values::units::{extract_target, PyEquivalency, PyUnit, PyUnitTarget};
use std::sync::Arc;

use crate::operation::{self, PyCancelToken};
use lichtung_plot::operation::OperationOptions;
use lichtung_plot::{
    composition::CompositionSource,
    elements::{ElementRef, ElementRole, ElementSnapshot, LayerSlot},
    layout::{
        FreePanelTarget, LayoutRect, PanelContent, PanelOrder, PanelPath, PanelPlacement,
        PositionComponent, ReservedSlot,
    },
    scales::{RangeShare, ScaleShare},
    AlignmentBox, AlignmentEdges, AlignmentOptions, Canvas, Text,
};
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyList, PyString, PyTuple, PyType};
use pyo3::{PyTraverseError, PyVisit};

use super::{
    cleared_owner, components::Owner as _, native_snapshot, policy, ElementRootSlot, NativePlot,
    PyFacetedOwner, PyPlotOwner, RootCapture,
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

mod roots;
mod zoom;
use roots::{Changes, PanelStore};
pub(crate) use zoom::{PanelBinding, PyZoomRegion};

struct PanelRoots {
    binding: Option<Box<PanelBinding>>,
    anchor: PanelAnchor,
    key: Option<ElementRootKey>,
    roots: CallbackRoots,
    projection_roots: CallbackRoots,
}

/// A placement owns the mounted content and borrows any external projections
/// independently. Neither a detached snapshot nor a sibling placement owns
/// these external supplier callbacks.
fn placement_capture(
    roots: CallbackRoots,
    projection_roots: CallbackRoots,
    supplier: CallbackRoots,
) -> RootCapture {
    let mut capture = RootCapture::plain(Vec::new(), projection_roots);
    if !roots.is_empty() {
        capture
            .scoped
            .push((PanelPath::root(), ElementRootSlot::Direct, roots));
    }
    if !supplier.is_empty() {
        capture.scoped.push((
            PanelPath::root(),
            ElementRootSlot::PlacementSupplier,
            supplier,
        ));
    }
    capture
}

impl PanelStore {
    fn install(&mut self, placed: &PanelAnchor, incoming: &mut RootCapture) {
        if !incoming.roots.is_empty() || !incoming.projection_roots.is_empty() {
            self.push(PanelRoots {
                binding: None,
                anchor: placed.clone(),
                key: None,
                roots: std::mem::take(&mut incoming.roots),
                projection_roots: std::mem::take(&mut incoming.projection_roots),
            });
        }
        for (relative, binding) in incoming.bindings.drain(..) {
            let panel = anchor_panel(placed).prefixed(&relative);
            self.push(PanelRoots::binding(placed.clone(), panel, binding));
        }
        if !incoming.scoped.is_empty() {
            let prefix = anchor_panel(placed);
            for (relative, slot, group_roots) in incoming.scoped.drain(..) {
                self.push(PanelRoots {
                    binding: None,
                    anchor: placed.clone(),
                    key: Some(ElementRootKey {
                        panel: prefix.prefixed(&relative),
                        slot,
                    }),
                    roots: group_roots,
                    projection_roots: Vec::new(),
                });
            }
        }
    }
}

fn panel_roots_are_projection(panel: &PanelRoots) -> bool {
    panel
        .key
        .as_ref()
        .is_some_and(|key| key.slot.is_projection())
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
        name: Option<String>,
        row: usize,
        column: usize,
        row_span: usize,
        column_span: usize,
    },
    Named(String),
    Slot(PanelPath),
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
        if let Ok(path) = target.extract::<PyRef<'_, PyPanelPath>>() {
            if (row_span, column_span) != (1, 1) {
                return Err(PyTypeError::new_err(
                    "a slot path uses its declared footprint",
                ));
            }
            return Ok(Self::Slot(path.native.clone()));
        }
        let grid = target.cast::<PyTuple>()?;
        if grid.len() != 3 {
            return Err(PyTypeError::new_err("expected (row, column, name)"));
        }
        Ok(Self::Grid {
            row: crate::input::numeric_argument(&grid.get_item(0)?)?,
            column: crate::input::numeric_argument(&grid.get_item(1)?)?,
            name: parse_panel_name(Some(&grid.get_item(2)?))?,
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
        incoming: &mut RootCapture,
    ) -> lichtung_plot::Result<PanelAnchor> {
        match self {
            Self::Grid {
                name,
                row,
                column,
                row_span,
                column_span,
            } => {
                if let Some(name) = name {
                    // Naming can fail after an overwrite. Commit both edits before
                    // retiring any callback roots from the previous occupants.
                    let mut candidate = canvas.clone();
                    candidate.place_panel(
                        row,
                        column,
                        row_span,
                        column_span,
                        content,
                        overwrite,
                    )?;
                    *canvas = candidate.name_panel(row, column, &name)?;
                } else {
                    canvas.place_panel(row, column, row_span, column_span, content, overwrite)?;
                }
                Ok(PanelAnchor::Grid(row, column))
            }
            Self::Named(name) => {
                let (row, column) = canvas.place_panel_named(&name, content, overwrite)?;
                Ok(PanelAnchor::Grid(row, column))
            }
            Self::Slot(path) => {
                if overwrite {
                    return Err(lichtung_plot::Error::Data(
                        "a slot path only fills an empty grid anchor".into(),
                    ));
                }
                let ((row, column), suffix) = canvas.place_panel_path(&path, content)?;
                for (relative, _) in &mut incoming.bindings {
                    *relative = suffix.prefixed(relative);
                }
                for (relative, _, _) in &mut incoming.scoped {
                    *relative = suffix.prefixed(relative);
                }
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
) -> PyResult<(PanelContent, RootCapture)> {
    if content.is_instance_of::<values::data::access::PyLayer>()
        || content.is_instance_of::<values::elements::PyElement>()
    {
        let (snapshot, sources) = values::object_model::extract_replacement_snapshot(py, content)?;
        let capture = roots::direct_capture(py, &snapshot, sources.iter())?;
        return Ok((
            PanelContent::try_from(snapshot).map_err(crate::native_error)?,
            capture,
        ));
    }
    let (panel, roots) = plain_panel_content(py, content)?;
    Ok((panel, RootCapture::plain(roots, Vec::new())))
}

fn plain_panel_content(
    py: Python<'_>,
    content: &Bound<'_, PyAny>,
) -> PyResult<(PanelContent, CallbackRoots)> {
    if let Ok(drawn) = content.extract::<PyRef<'_, values::object_model::PyDrawnElement>>() {
        Ok((
            PanelContent::try_from(&drawn.native).map_err(crate::native_error)?,
            Vec::new(),
        ))
    } else if let Ok(cell) = content.cast::<values::table::PyCell>() {
        Ok((
            PanelContent::try_from(&cell.get().native).map_err(crate::native_error)?,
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

fn alignment_box(value: &str) -> PyResult<AlignmentBox> {
    match value {
        "plot_area" => Ok(AlignmentBox::PlotArea),
        "allocated" => Ok(AlignmentBox::Allocated),
        other => Err(PyValueError::new_err(format!(
            "align box must be 'plot_area' or 'allocated'; got {other:?}"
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
        "baseline" => Ok(AlignmentEdges::Baseline),
        other => Err(PyValueError::new_err(format!(
            "align edges must be 'both', 'start', 'end', 'center' or 'baseline'; got {other:?}"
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
    roots: &mut PanelStore,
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

fn parse_mosaic_rows(rows: &Bound<'_, PyAny>) -> PyResult<Vec<Vec<String>>> {
    let rows = values::ordered_sequence(rows)?;
    let length = rows.len()?;
    let mut parsed: Vec<Vec<String>> = Vec::new();
    parsed
        .try_reserve(length)
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for (row_index, row) in rows.try_iter()?.enumerate() {
        let row = row?;
        let row = values::ordered_sequence(&row)?;
        let length = row.len()?;
        let mut names: Vec<String> = Vec::new();
        names
            .try_reserve(length)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (column_index, cell) in row.try_iter()?.enumerate() {
            let cell = cell?;
            let Ok(name) = cell.cast::<PyString>() else {
                return Err(PyTypeError::new_err(format!(
                    "mosaic row {row_index} cell {column_index} must be a string name"
                )));
            };
            names
                .try_reserve(1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            names.push(name.to_str()?.to_owned());
        }
        parsed
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        parsed.push(names);
    }
    Ok(parsed)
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
    roots: PanelStore,
    slot_roots: CallbackRoots,
    recipe_projection_roots: CallbackRoots,
    legend_content_roots: values::LegendContentRoots,
}

#[derive(Clone, Copy)]
enum TextSlot {
    Title,
    Subtitle,
    Caption,
    XLabel,
    YLabel,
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
        retained: &crate::recipe::RetainedRoots,
    ) -> PyResult<Py<PyAny>> {
        use lichtung_plot::CanvasPlacementDeclaration;
        let mut roots = PanelStore::default();
        if retained.has_component_roots() {
            for declaration in canvas
                .placement_declarations()
                .map_err(crate::native_error)?
            {
                let (anchor, relative, mut incoming) = match declaration {
                    CanvasPlacementDeclaration::Frozen {
                        output,
                        anchor,
                        relative,
                    } => {
                        let mut capture = RootCapture::plain(Vec::new(), Vec::new());
                        let pins = retained.fixed(py, output)?;
                        if !pins.is_empty() {
                            capture.scoped.push((
                                PanelPath::root(),
                                ElementRootSlot::Projection,
                                pins,
                            ));
                        }
                        (anchor, relative, capture)
                    }
                    CanvasPlacementDeclaration::Free {
                        placement,
                        anchor,
                        relative,
                    } => {
                        let pins = retained.placement(py, placement)?;
                        (
                            anchor,
                            relative,
                            placement_capture(
                                pins.roots,
                                pins.projection_roots,
                                pins.supplier_projection_roots,
                            ),
                        )
                    }
                    CanvasPlacementDeclaration::Plot {
                        scopes,
                        anchor,
                        relative,
                    } => {
                        let mut plot = super::PlotRoots::default();
                        plot.restore_projections(py, scopes, retained)?;
                        (
                            anchor,
                            relative,
                            PanelBinding::capture(plot, crate::input::InputRoots::default())?,
                        )
                    }
                };
                let anchor = match anchor {
                    lichtung_plot::CanvasPlacementAnchor::Grid(row, column) => {
                        PanelAnchor::Grid(row, column)
                    }
                    lichtung_plot::CanvasPlacementAnchor::Free(path) => PanelAnchor::Free(path),
                };
                for (path, _, _) in &mut incoming.scoped {
                    *path = relative.prefixed(path);
                }
                for (path, _) in &mut incoming.bindings {
                    *path = relative.prefixed(path);
                }
                roots
                    .try_reserve(incoming.scoped.len() + incoming.bindings.len() + 1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                roots.install(&anchor, &mut incoming);
            }
        }
        let owner = Self {
            native: Some(Arc::new(canvas)),
            roots,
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

    fn check_structure_version(&self, expected: &Arc<Canvas>) -> PyResult<()> {
        if !Arc::ptr_eq(self.native.as_ref().ok_or_else(cleared_owner)?, expected) {
            return Err(PyRuntimeError::new_err(
                "canvas changed during configuration preparation; the stale edit was not committed",
            ));
        }
        Ok(())
    }

    fn commit_declarations(
        slf: &Bound<'_, Self>,
        expected: &Arc<Canvas>,
        candidate: Canvas,
        mut changes: Changes,
    ) -> PyResult<()> {
        let mut retired = Vec::new();
        let candidate = Arc::new(candidate);
        {
            let mut owner = slf.try_borrow_mut()?;
            owner.check_structure_version(expected)?;
            changes.apply(&mut owner.roots, &mut retired)?;
            owner.native.replace(candidate);
        }
        // Finalizers may reenter only after the native commit and mutable borrow.
        drop(retired);
        Ok(())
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
                .checked_add(incoming.bindings.len())
                .and_then(|n| n.checked_add(usize::from(unscoped)))
                .ok_or_else(|| PyMemoryError::new_err("callback root entry count overflow"))?;
            roots
                .try_reserve(entries)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            let preserve_roots = matches!(target, PanelTarget::Free { .. } | PanelTarget::Slot(_));
            if !preserve_roots {
                retired
                    .try_reserve(roots.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            let canvas = Arc::make_mut(native);
            let replaces_region = overwrite && matches!(target, PanelTarget::Grid { .. });
            let placed = target
                .place(canvas, content, overwrite, &mut incoming)
                .map_err(crate::native_error)?;
            if !preserve_roots {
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
            roots.install(&placed, &mut incoming);
            Ok(())
        })();
        // Callable finalizers must run after the mutable owner borrow ends.
        drop(retired);
        drop(incoming);
        result
    }

    fn commit_panel_placement(
        slf: &Bound<'_, Self>,
        expected: Arc<Canvas>,
        placement: PanelPlacement,
        mut incoming: RootCapture,
    ) -> PyResult<()> {
        let mut placement = Some(placement);
        let result = (|| {
            let mut owner = slf.try_borrow_mut()?;
            owner.check_structure_version(&expected)?;
            drop(expected);
            let has_projection = !incoming.projection_roots.is_empty();
            let count = incoming.scoped.len() + usize::from(has_projection);
            owner
                .roots
                .try_reserve(count)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            let canvas = owner.native.as_mut().ok_or_else(cleared_owner)?;
            let placement = placement
                .take()
                .expect("prepared placement is committed once");
            let path = Arc::make_mut(canvas)
                .place_panel_placement(placement)
                .map_err(crate::native_error)?;
            owner.roots.install(&PanelAnchor::Free(path), &mut incoming);
            Ok(())
        })();
        drop(placement);
        drop(incoming);
        result
    }

    fn commit_free_replacement(
        slf: &Bound<'_, Self>,
        expected: Arc<Canvas>,
        canonical: &PanelPath,
        candidate: Arc<Canvas>,
        mut incoming: RootCapture,
    ) -> PyResult<()> {
        incoming.scoped.retain(|(_, _, roots)| !roots.is_empty());
        let unscoped = !incoming.roots.is_empty() || !incoming.projection_roots.is_empty();
        let new_entries = incoming
            .scoped
            .len()
            .checked_add(incoming.bindings.len())
            .and_then(|n| n.checked_add(usize::from(unscoped)))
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
            retired
                .try_reserve(owner.roots.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            owner
                .roots
                .try_reserve(new_entries)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            retired_native = owner.native.replace(candidate);
            let mut index = 0;
            while index < owner.roots.len() {
                if matches!(&owner.roots[index].anchor, PanelAnchor::Free(existing) if existing == canonical)
                {
                    retired.push(owner.roots.swap_remove(index));
                } else {
                    index += 1;
                }
            }
            owner
                .roots
                .install(&PanelAnchor::Free(canonical.clone()), &mut incoming);
            Ok(())
        })();
        drop(expected);
        drop((retired, incoming, retired_native));
        result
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
        let supplier_projection_roots = slf
            .try_borrow()?
            .roots
            .supplier_pins(py, &canonical, placement)?;
        Self::commit_free_replacement(
            slf,
            expected,
            &canonical,
            candidate,
            placement_capture(roots, projection_roots, supplier_projection_roots),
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
        Self::commit_free_replacement(slf, expected, &canonical, candidate, incoming)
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
            let apply = |mut canvas: Canvas,
                         clear_style: fn(Canvas) -> Canvas,
                         clear_layout: fn(Canvas) -> Canvas| {
                if intent.clear_style {
                    canvas = clear_style(canvas);
                }
                if intent.clear_layout {
                    canvas = clear_layout(canvas);
                }
                canvas
            };
            Ok(match slot {
                TextSlot::Title => apply(
                    canvas.title(intent.native),
                    Canvas::clear_title_style,
                    Canvas::clear_title_layout,
                ),
                TextSlot::Subtitle => apply(
                    canvas.subtitle(intent.native),
                    Canvas::clear_subtitle_style,
                    Canvas::clear_subtitle_layout,
                ),
                TextSlot::Caption => apply(
                    canvas.caption(intent.native),
                    Canvas::clear_caption_style,
                    Canvas::clear_caption_layout,
                ),
                TextSlot::XLabel => apply(
                    canvas.x_label(intent.native),
                    Canvas::clear_x_label_style,
                    Canvas::clear_x_label_layout,
                ),
                TextSlot::YLabel => apply(
                    canvas.y_label(intent.native),
                    Canvas::clear_y_label_style,
                    Canvas::clear_y_label_layout,
                ),
            })
        })
    }

    pub(super) fn with_snapshot<T: Send>(
        slf: &Bound<'_, Self>,
        options: OperationOptions,
        operation: impl FnOnce(&Canvas, &OperationOptions) -> lichtung_plot::Result<T> + Send,
    ) -> PyResult<T> {
        let snapshot = slf.try_borrow()?.snapshot(slf.py())?;
        Self::with_captured(slf, snapshot, options, operation)
    }

    fn with_captured<T: Send>(
        slf: &Bound<'_, Self>,
        (native, pins): (Arc<Canvas>, CallbackRoots),
        options: OperationOptions,
        operation: impl FnOnce(&Canvas, &OperationOptions) -> lichtung_plot::Result<T> + Send,
    ) -> PyResult<T> {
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
                if let Some(binding) = &panel.binding {
                    count
                        .checked_add(binding.roots.non_projection_root_count()?)
                        .ok_or_else(|| PyMemoryError::new_err("callback root count overflow"))
                } else if panel_roots_are_projection(panel) {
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
        for panel in self.roots.iter() {
            if let Some(binding) = &panel.binding {
                binding.roots.append_non_projection_roots(py, &mut pins);
            } else if !panel_roots_are_projection(panel) {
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
                let count = if let Some(binding) = &panel.binding {
                    count
                        .checked_add(binding.roots.projection_root_count()?)
                        .ok_or_else(|| PyMemoryError::new_err("callback root count overflow"))?
                } else if panel_roots_are_projection(panel) {
                    count.checked_add(panel.roots.len()).ok_or_else(|| {
                        PyMemoryError::new_err("callback root count overflows storage")
                    })?
                } else {
                    count
                };
                count
                    .checked_add(panel.projection_roots.len())
                    .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
            })
    }

    fn pin_projection_roots(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self.count_projection_roots()?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for panel in self.roots.iter() {
            if let Some(binding) = &panel.binding {
                binding.roots.append_projection_roots(py, &mut pins);
            } else if panel_roots_are_projection(panel) {
                pins.extend(panel.roots.iter().map(|root| root.clone_ref(py)));
            }
            pins.extend(panel.projection_roots.iter().map(|root| root.clone_ref(py)));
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
        for panel in self.roots.iter() {
            if let Some(binding) = &panel.binding {
                binding.roots.append_non_projection_roots(py, &mut pins);
                binding.roots.append_projection_roots(py, &mut pins);
            }
            pins.extend(panel.roots.iter().map(|root| root.clone_ref(py)));
            pins.extend(panel.projection_roots.iter().map(|root| root.clone_ref(py)));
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
        let mut bindings = Vec::new();
        let mut scoped = Vec::new();
        scoped
            .try_reserve(scoped_count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for panel in self.roots.iter() {
            if let Some(key) = &panel.key {
                if let Some(binding) = &panel.binding {
                    bindings
                        .try_reserve(1)
                        .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
                    bindings.push((key.panel.clone(), binding.copy(py)?));
                }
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
            })?;
        let legend_count = self.legend_content_roots.checked_len()?;
        if legend_count != 0 {
            scoped
                .try_reserve(1)
                .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
            let mut pins = Vec::new();
            pins.try_reserve(legend_count)
                .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
            pins.extend(
                self.legend_content_roots
                    .iter()
                    .flatten()
                    .map(|root| root.clone_ref(py)),
            );
            scoped.push((PanelPath::root(), ElementRootSlot::CanvasLegend, pins));
        }
        roots
            .try_reserve(root_count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        roots.extend(
            self.roots
                .iter()
                .filter(|panel| panel.key.is_none())
                .flat_map(|panel| panel.roots.iter())
                .chain(self.slot_roots.iter())
                .map(|root| root.clone_ref(py)),
        );
        let projection_count =
            self.roots
                .iter()
                .try_fold(self.recipe_projection_roots.len(), |count, panel| {
                    count
                        .checked_add(panel.projection_roots.len())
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
                .flat_map(|panel| panel.projection_roots.iter())
                .chain(self.recipe_projection_roots.iter())
                .map(|root| root.clone_ref(py)),
        );
        Ok((
            native,
            RootCapture {
                bindings,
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
    #[pyo3(signature = (
        panel,
        axis,
        *,
        window=None,
        scale=None,
        reversed=None,
        major=None,
        ticks=None,
        minor=None,
        minor_ticks=None,
        breaks=None,
        format=None,
        clear_format=false,
        minor_format=None,
        clear_minor_format=false,
        title=None,
        visible=None,
        unit=None, target_unit=None, equivalency=None,
        clear_units=(false, false),
        result_unit=None,
        clear_result_unit=false,
    ))]
    #[expect(
        clippy::too_many_arguments,
        reason = "DF16 shared Plot.axis_in local axis override keywords"
    )]
    fn axis_in(
        slf: &Bound<'_, Self>,
        panel: &Bound<'_, PyAny>,
        axis: &Bound<'_, PyAny>,
        window: Option<&Bound<'_, PyAny>>,
        scale: Option<&Bound<'_, PyAny>>,
        reversed: Option<&Bound<'_, PyAny>>,
        major: Option<&Bound<'_, PyAny>>,
        ticks: Option<&Bound<'_, PyAny>>,
        minor: Option<&Bound<'_, PyAny>>,
        minor_ticks: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        format: Option<&Bound<'_, PyAny>>,
        clear_format: bool,
        minor_format: Option<&Bound<'_, PyAny>>,
        clear_minor_format: bool,
        title: Option<&Bound<'_, PyAny>>,
        visible: Option<&Bound<'_, PyAny>>,
        unit: Option<&Bound<'_, PyAny>>,
        target_unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&crate::values::units::PyEquivalency>,
        clear_units: (bool, bool),
        result_unit: Option<&Bound<'_, PyAny>>,
        clear_result_unit: bool,
    ) -> PyResult<()> {
        let py = slf.py();
        let (expected, _pins) = slf.try_borrow()?.snapshot(py)?;
        let path = panel_selector(panel)?;
        let axis_ref = values::object_model::extract_overlay_axis_ref(axis)?;
        if let Some(side) = axis
            .extract::<&str>()
            .ok()
            .and_then(|s| lichtung_plot::coordinates::AxisSide::parse(s).ok())
        {
            let plot = expected.get_panel(&path).map_err(crate::native_error)?;
            if plot
                .secondary_axes()
                .iter()
                .filter(|(_, s)| s.side() == side)
                .count()
                > 1
            {
                return Err(PyValueError::new_err(
                    "ambiguous bare axis side in axis_in; specify AxisRef.secondary(side, index)",
                ));
            }
        }
        let (edit, roots) = values::object_model::extract_axis_options(
            window,
            scale,
            reversed.map(PyAnyMethods::extract).transpose()?,
            major,
            ticks,
            minor,
            minor_ticks,
            breaks,
            format,
            clear_format,
            minor_format,
            clear_minor_format,
            title,
            visible.map(PyAnyMethods::extract).transpose()?,
            unit,
            target_unit,
            equivalency,
            clear_units,
            result_unit,
            clear_result_unit,
        )?;
        let changes = roots.changes(
            &edit,
            scale.is_some(),
            major.or(ticks),
            clear_format,
            clear_minor_format,
        );
        let candidate = expected
            .as_ref()
            .clone()
            .axis_in(&path, axis_ref.clone(), edit)
            .map_err(crate::native_error)?;
        let mut staged = Changes::default();
        if changes.iter().any(|(_, pins)| pins.is_some()) {
            let panel = expected
                .canonical_plot_path(&path)
                .map_err(crate::native_error)?;
            let mut binding = {
                let owner = slf.try_borrow()?;
                owner.check_structure_version(&expected)?;
                owner.roots.binding(py, &panel)?
            };
            binding.roots.root.local_axes.apply(
                py,
                &axis_ref,
                &lichtung_plot::elements::ViewTarget::Each,
                &changes,
            )?;
            staged = Changes::binding(&candidate, panel, binding)?;
        }
        Self::commit_declarations(slf, &expected, candidate, staged)
    }

    #[staticmethod]
    #[pyo3(signature = (p, *, x_limits=None, y_limits=None, side, zoom_ratio, show_region, connectors))]
    #[expect(clippy::too_many_arguments, reason = "Canvas.facet_zoom keywords")]
    fn facet_zoom(
        py: Python<'_>,
        p: &Bound<'_, PyAny>,
        x_limits: Option<&Bound<'_, PyAny>>,
        y_limits: Option<&Bound<'_, PyAny>>,
        side: &Bound<'_, PyAny>,
        zoom_ratio: &Bound<'_, PyAny>,
        show_region: &Bound<'_, PyAny>,
        connectors: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        Self::build_zoom(
            py,
            p,
            x_limits,
            y_limits,
            side,
            zoom_ratio,
            show_region,
            connectors,
        )
    }

    fn get_panel(slf: &Bound<'_, Self>, panel: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        Self::detach_panel(slf, panel)
    }

    fn get_zoom_regions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let canvas = native_snapshot(self.native.as_ref())?;
        PyTuple::new(
            py,
            canvas
                .get_zoom_regions()
                .iter()
                .cloned()
                .map(|native| PyZoomRegion { native }),
        )
    }

    fn set_zoom_region(slf: &Bound<'_, Self>, region: &PyZoomRegion) -> PyResult<()> {
        Self::update(slf, |canvas| canvas.set_zoom_region(region.native.clone()))
    }

    fn remove_zoom_region(
        slf: &Bound<'_, Self>,
        context: &Bound<'_, PyAny>,
        zoom: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let (expected, _pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let candidate = expected
            .as_ref()
            .clone()
            .remove_zoom_region(panel_selector(context)?, panel_selector(zoom)?)
            .map_err(crate::native_error)?;
        Self::commit_declarations(slf, &expected, candidate, Changes::default())
    }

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
            roots: PanelStore::default(),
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
            roots: PanelStore::default(),
            slot_roots: Vec::new(),
            recipe_projection_roots: Vec::new(),
            legend_content_roots: values::LegendContentRoots::default(),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (rows, *, empty = "."))]
    fn mosaic(py: Python<'_>, rows: &Bound<'_, PyAny>, empty: &str) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let rows = parse_mosaic_rows(rows)?;
        let canvas = Canvas::mosaic_with_empty(rows, empty).map_err(crate::native_error)?;
        Ok(Self {
            native: Some(Arc::new(canvas.default_theme(default_theme))),
            roots: PanelStore::default(),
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
            roots: PanelStore::default(),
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
        let snapshot = slf.try_borrow()?.snapshot(slf.py())?;
        let path = path.extract::<std::path::PathBuf>()?;
        let declaration = Self::with_captured(
            slf,
            snapshot,
            operation::options(cancel),
            move |canvas, options| canvas.recipe_with_scope_and_operation(path, scope, options),
        )?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[pyo3(signature=(source,*,cancel=None))]
    fn apply_style(
        slf: &Bound<'_, Self>,
        source: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        let (expected, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let source = crate::recipe::StyleArgument::parse(source)?;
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
            let legend = owner.legend_content_roots.retire_styled(
                Some(expected.get_legend_content()),
                Some(prepared.get_legend_content()),
            );
            let mut plots = Vec::new();
            let callbacks = owner
                .roots
                .retire_styled_guides(&expected, &prepared, &mut plots);
            (
                owner.native.replace(Arc::new(prepared)),
                legend,
                plots,
                callbacks,
            )
        };
        drop(retired);
        Ok(())
    }

    fn copy(slf: &Bound<'_, Self>) -> PyResult<Self> {
        let mut roots = PanelStore::default();
        let (native, slot_roots, recipe_projection_roots, legend_content_roots) = {
            let owner = slf.try_borrow()?;
            let native = native_snapshot(owner.native.as_ref())?;
            roots
                .try_reserve(owner.roots.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for panel in owner.roots.iter() {
                roots.push(PanelRoots {
                    binding: panel
                        .binding
                        .as_ref()
                        .map(|b| b.copy(slf.py()))
                        .transpose()?,
                    anchor: panel.anchor.clone(),
                    key: panel.key.clone(),
                    roots: clone_roots(slf.py(), &panel.roots)?,
                    projection_roots: clone_roots(slf.py(), &panel.projection_roots)?,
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

    #[pyo3(signature = (target, plot, *, row_span, column_span, overwrite=false))]
    fn panel(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        plot: &Bound<'_, PyPlotOwner>,
        row_span: &Bound<'_, PyAny>,
        column_span: &Bound<'_, PyAny>,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let row_span = crate::input::numeric_argument::<usize>(row_span)?;
        let column_span = crate::input::numeric_argument::<usize>(column_span)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let (plot, roots) = plot.try_borrow()?.snapshot_embed(slf.py())?;
        let content = all_families!(call_configs, plot.as_ref(), config => PanelContent::from(&config.native));
        Self::place_content(slf, expected, target, content, roots, overwrite)
    }

    #[pyo3(signature = (link, *, name=None))]
    fn add_connector(
        slf: &Bound<'_, Self>,
        link: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let name = match name {
            None => None,
            Some(value) if value.is_none() => None,
            Some(value) => {
                let Some(text) = value.cast::<PyString>().ok() else {
                    return Err(PyTypeError::new_err(
                        "connector name must be a string or None",
                    ));
                };
                Some(text.to_str()?.to_owned())
            }
        };
        let element = link
            .extract::<PyRef<'_, values::elements::PyElement>>()
            .map_err(|_| PyTypeError::new_err("add_connector() expects an Element"))?;
        let (mut native, _roots) = element.snapshot(py)?;
        drop(element);
        if let Some(name) = name {
            native = native.name(name).map_err(crate::native_error)?;
        }
        let candidate = expected
            .as_ref()
            .clone()
            .add_connector(native)
            .map_err(crate::native_error)?;
        Self::commit_declarations(slf, &expected, candidate, Changes::default())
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

    #[pyo3(signature = (target, faceted, *, row_span, column_span, overwrite=false))]
    fn panel_faceted(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        faceted: &Bound<'_, PyFacetedOwner>,
        row_span: &Bound<'_, PyAny>,
        column_span: &Bound<'_, PyAny>,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let row_span = crate::input::numeric_argument::<usize>(row_span)?;
        let column_span = crate::input::numeric_argument::<usize>(column_span)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let (native, roots) = {
            let owner = faceted.try_borrow()?;
            owner.snapshot_embed(slf.py())?
        };
        let content = PanelContent::try_from(native.as_ref()).map_err(crate::native_error)?;
        Self::place_content(slf, expected, target, content, roots, overwrite)
    }

    #[pyo3(signature = (target, title, body, unset, *, row_span, column_span, overwrite=false))]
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
        row_span: &Bound<'_, PyAny>,
        column_span: &Bound<'_, PyAny>,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let row_span = crate::input::numeric_argument::<usize>(row_span)?;
        let column_span = crate::input::numeric_argument::<usize>(column_span)?;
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

    #[pyo3(signature = (target, content, *, row_span, column_span, overwrite=false))]
    fn panel_native_content(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        content: &Bound<'_, PyAny>,
        row_span: &Bound<'_, PyAny>,
        column_span: &Bound<'_, PyAny>,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let row_span = crate::input::numeric_argument::<usize>(row_span)?;
        let column_span = crate::input::numeric_argument::<usize>(column_span)?;
        let target = PanelTarget::parse(target, row_span, column_span)?;
        let (panel_content, roots) = native_panel_content(slf.py(), content)?;
        Self::place_content(slf, expected, target, panel_content, roots, overwrite)
    }

    #[pyo3(signature=(target, source, *, width=None, height=None, fit, position, image_rendering, row_span, column_span, overwrite=false))]
    #[expect(
        clippy::too_many_arguments,
        reason = "fixed content and its independent sizing and grid placement options"
    )]
    fn panel_fixed(
        slf: &Bound<'_, Self>,
        target: &Bound<'_, PyAny>,
        source: &Bound<'_, PyAny>,
        width: Option<&Bound<'_, PyAny>>,
        height: Option<&Bound<'_, PyAny>>,
        fit: &str,
        position: &Bound<'_, PyAny>,
        image_rendering: &str,
        row_span: &Bound<'_, PyAny>,
        column_span: &Bound<'_, PyAny>,
        overwrite: bool,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let width = width
            .map(crate::input::numeric_argument::<f64>)
            .transpose()?;
        let height = height
            .map(crate::input::numeric_argument::<f64>)
            .transpose()?;
        let row_span = crate::input::numeric_argument::<usize>(row_span)?;
        let column_span = crate::input::numeric_argument::<usize>(column_span)?;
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

    #[pyo3(signature=(faceted, rect, name=None))]
    fn panel_free_faceted(
        slf: &Bound<'_, Self>,
        faceted: &Bound<'_, PyFacetedOwner>,
        rect: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let target = PanelTarget::free(rect, name)?;
        let (native, roots) = {
            let owner = faceted.try_borrow()?;
            owner.snapshot_embed(slf.py())?
        };
        let content = PanelContent::try_from(native.as_ref()).map_err(crate::native_error)?;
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
        Self::place_content(slf, expected, target, panel_content, roots, false)
    }

    #[pyo3(signature=(source, *, width=None, height=None, fit, position, image_rendering, rect, name=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "fixed content and its independent sizing and free-panel options"
    )]
    fn panel_free_fixed(
        slf: &Bound<'_, Self>,
        source: &Bound<'_, PyAny>,
        width: Option<&Bound<'_, PyAny>>,
        height: Option<&Bound<'_, PyAny>>,
        fit: &str,
        position: &Bound<'_, PyAny>,
        image_rendering: &str,
        rect: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let width = width
            .map(crate::input::numeric_argument::<f64>)
            .transpose()?;
        let height = height
            .map(crate::input::numeric_argument::<f64>)
            .transpose()?;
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
        let expected = Self::current_native(slf)?;
        let name = parse_panel_name(name)?;
        let (native, roots, projection_roots, supplier_projection_roots) =
            placement.try_borrow()?.snapshot_canvas(slf.py())?;
        let placement = match name {
            Some(name) => PanelPlacement::named(name, native).map_err(crate::native_error)?,
            None => PanelPlacement::new(native),
        };
        let incoming = placement_capture(roots, projection_roots, supplier_projection_roots);
        Self::commit_panel_placement(slf, expected, placement, incoming)
    }

    #[pyo3(signature = (prepare, name=None))]
    fn panel_placement_prepare(
        slf: &Bound<'_, Self>,
        prepare: &Bound<'_, PyAny>,
        name: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let placement = prepare.call0()?;
        let name = parse_panel_name(name)?;
        let (native, roots, projection_roots, supplier_projection_roots) = placement
            .extract::<PyRef<'_, super::composition::PyPlacement>>()?
            .snapshot_canvas(py)?;
        let placement = match name {
            Some(name) => PanelPlacement::named(name, native).map_err(crate::native_error)?,
            None => PanelPlacement::new(native),
        };
        let incoming = placement_capture(roots, projection_roots, supplier_projection_roots);
        Self::commit_panel_placement(slf, expected, placement, incoming)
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

    #[pyo3(signature=(path, faceted, /))]
    fn replace_free_panel_faceted(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        faceted: &Bound<'_, PyFacetedOwner>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let path = free_panel_path_selector(path)?;
        if expected.free_panel_placement(path.clone()).is_some() {
            let (native, roots, projection_roots) = {
                let owner = faceted.try_borrow()?;
                owner.snapshot_split(py)?
            };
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
        let (native, roots) = {
            let owner = faceted.try_borrow()?;
            owner.snapshot_embed(py)?
        };
        let content = PanelContent::try_from(native.as_ref()).map_err(crate::native_error)?;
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
        Self::replace_free_content(slf, expected, &path, content, roots)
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
            placement_capture(roots, projection_roots, supplier_projection_roots),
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

    #[pyo3(signature = (row, column, *, min_width, min_height, name=None, row_span=1, column_span=1))]
    #[expect(clippy::too_many_arguments, reason = "Canvas.reserve keywords")]
    fn reserve(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] min_width: f64,
        #[pyo3(from_py_with = crate::input::numeric_argument)] min_height: f64,
        name: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] row_span: usize,
        #[pyo3(from_py_with = crate::input::numeric_argument)] column_span: usize,
    ) -> PyResult<()> {
        let reservation = ReservedSlot::at_least(min_width, min_height)
            .and_then(|slot| slot.span(row_span, column_span))
            .map_err(crate::native_error)?;
        let name = parse_panel_name(name)?;
        Self::update(slf, |canvas| {
            let canvas = canvas.reserve(row, column, reservation)?;
            match name {
                Some(name) => canvas.name_panel(row, column, &name),
                None => Ok(canvas),
            }
        })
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

    fn get_alt_text(&self) -> PyResult<Option<values::PyText>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native.get_alt_text().map(Into::into))
    }

    fn alt_text(slf: &Bound<'_, Self>, text: &Bound<'_, PyAny>) -> PyResult<()> {
        let text = values::text_value(text)?;
        Self::update(slf, |canvas| Ok(canvas.alt_text(text)))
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

    fn get_x_label(&self) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_x_label()
            .map(Into::into))
    }

    fn get_y_label(&self) -> PyResult<Option<values::PyText>> {
        Ok(native_snapshot(self.native.as_ref())?
            .get_y_label()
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

    fn x_label(
        slf: &Bound<'_, Self>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::edit_text(slf, TextSlot::XLabel, text, style, layout, unset)
    }

    fn y_label(
        slf: &Bound<'_, Self>,
        text: &Bound<'_, PyAny>,
        style: &Bound<'_, PyAny>,
        layout: &Bound<'_, PyAny>,
        unset: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        Self::edit_text(slf, TextSlot::YLabel, text, style, layout, unset)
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
        let kept = callbacks::ElementCallbacks::properties(py, &props, || {
            let component = native.component_order(&reference.native)?;
            Ok(self.roots.declaration(&reference.native, component))
        })?;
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
        native.read_declaration(py, &reference.native, |component| {
            Ok(self.roots.declaration(&reference.native, component))
        })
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
        let (edit_list, pc_roots) = values::object_model::extract_edits_dict(edits)?;
        let fields = super::components::Edit::fields(&edit_list, &pc_roots);
        let candidate = expected
            .as_ref()
            .clone()
            .edit_elements(refs.iter().cloned(), edit_list)
            .map_err(crate::native_error)?;
        let changes = {
            let owner = slf.try_borrow()?;
            owner.check_structure_version(&expected)?;
            Changes::fields(slf.py(), &expected, &candidate, &owner.roots, &refs, fields)?
        };
        Self::commit_declarations(slf, &expected, candidate, changes)
    }

    fn replace_element(
        slf: &Bound<'_, Self>,
        reference: &values::data::access::PyElementRef,
        replacement: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = slf.py();
        let expected = Self::current_native(slf)?;
        let target = &reference.native;
        let (snap, roots) = values::object_model::extract_replacement_snapshot(py, replacement)?;
        let candidate = expected
            .as_ref()
            .clone()
            .replace_element(target, snap)
            .map_err(crate::native_error)?;
        let changes = {
            let owner = slf.try_borrow()?;
            owner.check_structure_version(&expected)?;
            Changes::replace(py, &expected, &candidate, &owner.roots, target, roots)?
        };
        Self::commit_declarations(slf, &expected, candidate, changes)
    }

    #[pyo3(signature=(targets, *, before=None, after=None, to=None))]
    fn move_elements(
        slf: &Bound<'_, Self>,
        targets: &Bound<'_, PyAny>,
        before: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        to: Option<&str>,
    ) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let refs = values::object_model::extract_target_refs(targets)?;
        let order = values::object_model::extract_layer_order(before, after, to)?;
        slf.try_borrow()?.check_structure_version(&expected)?;
        let first = refs.first().cloned();
        let candidate = expected
            .as_ref()
            .clone()
            .move_elements(refs, order)
            .map_err(crate::native_error)?;
        let changes = {
            let owner = slf.try_borrow()?;
            owner.check_structure_version(&expected)?;
            Changes::movement(
                slf.py(),
                &expected,
                &candidate,
                &owner.roots,
                first.as_ref(),
            )?
        };
        Self::commit_declarations(slf, &expected, candidate, changes)
    }

    fn remove_elements(slf: &Bound<'_, Self>, targets: &Bound<'_, PyAny>) -> PyResult<()> {
        let expected = Self::current_native(slf)?;
        let refs = values::object_model::extract_target_refs(targets)?;
        slf.try_borrow()?.check_structure_version(&expected)?;
        let candidate = expected
            .as_ref()
            .clone()
            .remove_elements(refs.iter().cloned())
            .map_err(crate::native_error)?;
        let changes = {
            let owner = slf.try_borrow()?;
            owner.check_structure_version(&expected)?;
            Changes::remove(slf.py(), &expected, &candidate, &owner.roots, &refs)?
        };
        Self::commit_declarations(slf, &expected, candidate, changes)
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
        let selector = values::data::access::selector(value)?;
        let native = native_snapshot(self.native.as_ref())?;
        native
            .data(selector)
            .map(|native| values::data::access::PyDataValue { native })
            .map_err(crate::native_error)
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

    fn height(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] height: u32,
    ) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.height(height)))
    }

    fn clear_size(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_size()))
    }

    fn get_size(&self, py: Python<'_>) -> PyResult<Option<Py<pyo3::types::PyDict>>> {
        let request = native_snapshot(self.native.as_ref())?.get_size();
        super::policy::size_request(py, request)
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

    fn auto_panel_tags(slf: &Bound<'_, Self>, sequence: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let sequence = match sequence {
            None => None,
            Some(value) if value.is_none() => None,
            Some(value) => Some(
                value
                    .extract::<PyRef<'_, values::PyPanelTagSequence>>()
                    .map_err(|_| {
                        PyTypeError::new_err("auto_panel_tags() expects a PanelTagSequence or None")
                    })?
                    .native
                    .clone(),
            ),
        };
        Self::update(slf, |canvas| Ok(canvas.auto_panel_tags(sequence)))
    }

    fn get_auto_panel_tags(&self) -> PyResult<Option<values::PyPanelTagSequence>> {
        let native = native_snapshot(self.native.as_ref())?;
        Ok(native
            .get_auto_panel_tags()
            .cloned()
            .map(|native| values::PyPanelTagSequence { native }))
    }

    fn collect_axes(slf: &Bound<'_, Self>, axes: &Bound<'_, PyAny>) -> PyResult<()> {
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        let axes = values::layout_values::parse_collect_axes(axes)?;
        let candidate = expected
            .as_ref()
            .clone()
            .collect_axes(axes)
            .map_err(crate::native_error)?;
        Self::commit_declarations(slf, &expected, candidate, Changes::default())
    }

    fn get_collect_axes(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        values::layout_values::collect_axes_member(py, native.get_collect_axes())
    }

    fn collect_axis_titles(slf: &Bound<'_, Self>, axes: &Bound<'_, PyAny>) -> PyResult<()> {
        let expected = native_snapshot(slf.try_borrow()?.native.as_ref())?;
        let axes = values::layout_values::parse_collect_axes(axes)?;
        let candidate = expected
            .as_ref()
            .clone()
            .collect_axis_titles(axes)
            .map_err(crate::native_error)?;
        Self::commit_declarations(slf, &expected, candidate, Changes::default())
    }

    fn get_collect_axis_titles(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let native = native_snapshot(self.native.as_ref())?;
        values::layout_values::collect_axes_member(py, native.get_collect_axis_titles())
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
        let target = alignment_box(r#box)?;
        let edges = alignment_edges(edges)?;
        let options = match target {
            AlignmentBox::PlotArea => AlignmentOptions::edges(edges),
            AlignmentBox::Allocated => AlignmentOptions::allocated(edges),
        };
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
            let r#box = match group.get_box() {
                AlignmentBox::PlotArea => "plot_area",
                AlignmentBox::Allocated => "allocated",
            };
            let edges = match group.edges() {
                AlignmentEdges::Both => "both",
                AlignmentEdges::Start => "start",
                AlignmentEdges::End => "end",
                AlignmentEdges::Center => "center",
                AlignmentEdges::Baseline => "baseline",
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
            result.push((axis, panels, r#box, edges));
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
        panels: &Bound<'_, PyAny>,
        mode: &str,
    ) -> PyResult<()> {
        let axis = crate::values::numeric::coords::extract_axis_ref(axis)?;
        let share = RangeShare::parse(mode).map_err(|_| {
            PyValueError::new_err(format!(
                "range_group mode must be 'domain' or 'ticks'; got {mode:?}"
            ))
        })?;
        if panels.is_instance_of::<PyString>()
            || panels.is_instance_of::<PyBytes>()
            || panels.is_instance_of::<PyByteArray>()
        {
            return Err(PyTypeError::new_err(
                "range_group panels must be an iterable of panel selectors, not a string or bytes",
            ));
        }
        let panels = panel_batch(panels, values::data::access::panel_selector)?;
        Self::edit_in_place(slf, |canvas| {
            canvas.declare_range_group(axis, share, panels)
        })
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

    #[pyo3(signature=(reference,unit,*,equivalency=None))]
    fn scale_target_unit(
        slf: &Bound<'_, Self>,
        reference: &crate::values::numeric::coords::PyScaleRef,
        unit: Option<&Bound<'_, PyAny>>,
        equivalency: Option<&PyEquivalency>,
    ) -> PyResult<()> {
        let target = unit.map(extract_target).transpose()?;
        if equivalency.is_some()
            && target
                .as_ref()
                .and_then(lichtung_plot::units::UnitTarget::fixed_unit)
                .is_none()
        {
            return Err(PyValueError::new_err(
                "equivalency requires a fixed scale target",
            ));
        }
        let key = &reference.native;
        Self::update(slf, |canvas| match (target, equivalency) {
            (Some(lichtung_plot::units::UnitTarget::Fixed(unit)), Some(eq)) => {
                canvas.scale_target_unit_with(key, unit, eq.0)
            }
            (Some(target), _) => canvas.scale_target_unit(key, target),
            (None, _) => canvas.clear_scale_target_unit(key),
        })
    }

    fn get_scale_unit(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyUnit>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = native
            .get_scale_unit(&reference.native)
            .map_err(crate::native_error)?;
        Ok(value.map(PyUnit::from))
    }

    fn get_scale_target_unit(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyUnitTarget>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = native
            .get_scale_target_unit(&reference.native)
            .map_err(crate::native_error)?;
        Ok(value.map(PyUnitTarget::from))
    }

    fn get_scale_equivalency(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyEquivalency>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = native
            .get_scale_equivalency(&reference.native)
            .map_err(crate::native_error)?;
        Ok(value.map(PyEquivalency))
    }

    fn get_scale_physical_domain(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<crate::values::units::PyPhysicalDomain>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = native
            .get_scale_physical_domain(&reference.native)
            .map_err(crate::native_error)?;
        Ok(value.map(|(domain, unit)| (domain, unit.map(PyUnit::from))))
    }

    fn get_effective_scale_unit(
        &self,
        reference: &crate::values::numeric::coords::PyScaleRef,
    ) -> PyResult<Option<PyUnit>> {
        let native = native_snapshot(self.native.as_ref())?;
        let value = native
            .get_effective_scale_unit(&reference.native)
            .map_err(crate::native_error)?;
        Ok(value.map(PyUnit))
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
        Self::edit_in_place(slf, |canvas| {
            if let Some(ref ax) = parsed {
                canvas.clear_range_group_in_place(ax)
            } else {
                canvas.clear_range_groups_in_place();
                Ok(())
            }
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
    fn clear_x_label_style(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_x_label_style()))
    }

    fn clear_x_label_layout(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_x_label_layout()))
    }
    fn clear_y_label_style(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_y_label_style()))
    }

    fn clear_y_label_layout(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::update(slf, |canvas| Ok(canvas.clear_y_label_layout()))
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
        for binding in self.roots.iter().filter_map(|entry| entry.binding.as_ref()) {
            binding.inputs.traverse(&visit)?;
            binding.roots.traverse(&visit)?;
        }
        for root in self
            .roots
            .iter()
            .flat_map(|panel| panel.roots.iter().chain(panel.projection_roots.iter()))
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
