//! Read-only native layout reports and semantic rectangle/paint references.

use super::data::{
    access::{layer_slot_object, panel_selector, PyElementRef, PyPanelPath, PyPanelSlot},
    enum_member,
};
use super::elements::PyPath2D;
use super::numeric::coords::PyAxisRef;
use lichtung_plot::layout::PanelPath;
use lichtung_plot::{
    coordinates::AxisRef,
    elements::SignificancePlacement,
    layout::{
        AxisCollection, AxisCollectionKind, BoundaryRef, FreePanel, GridCellReport, GridCellState,
        InkExtent, LabelConflict, LabelHideReason, LabelRepelReport, LayoutNode, LayoutRect,
        LayoutReport, LayoutRole, PaintBatch, PaintBatchRef, PaintRole, Rect, RectRef,
        SignificanceComparison,
    },
};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyTuple};

macro_rules! record {
    ($class:ident, $name:literal, $native:ty) => {
        #[pyclass(frozen, name=$name, module="lichtung_plot.layout", skip_from_py_object)]
        #[derive(Clone)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}

macro_rules! reference {
    ($class:ident, $name:literal, $native:ty) => {
        #[pyclass(frozen, eq, hash, name=$name, module="lichtung_plot.layout", skip_from_py_object)]
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}

#[pyclass(
    frozen,
    eq,
    name = "LayoutRect",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyLayoutRect {
    pub(crate) native: LayoutRect,
}

#[pyclass(
    frozen,
    eq,
    name = "FreePanel",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyFreePanel {
    pub(crate) native: FreePanel,
}

#[pymethods]
impl PyLayoutRect {
    #[staticmethod]
    fn fraction(
        #[pyo3(from_py_with=crate::input::numeric_argument)] left: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] top: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] width: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] height: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: LayoutRect::fraction(left, top, width, height).map_err(crate::native_error)?,
        })
    }

    #[staticmethod]
    fn pixels(
        #[pyo3(from_py_with=crate::input::numeric_argument)] left: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] top: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] width: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] height: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: LayoutRect::pixels(left, top, width, height).map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn left(&self) -> f64 {
        self.native.left()
    }
    #[getter]
    fn top(&self) -> f64 {
        self.native.top()
    }
    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
    }
    #[getter]
    fn height(&self) -> f64 {
        self.native.height()
    }
    #[getter]
    fn is_fraction(&self) -> bool {
        self.native.is_fraction()
    }
    #[getter]
    fn is_pixels(&self) -> bool {
        self.native.is_pixels()
    }
}

fn parse_layout_rect_field(value: &Bound<'_, PyAny>, field: &str) -> PyResult<LayoutRect> {
    if let Ok(rect) = value.extract::<PyRef<'_, PyLayoutRect>>() {
        return Ok(rect.native);
    }
    let tuple = value.cast::<PyTuple>().map_err(|_| {
        PyTypeError::new_err(format!(
            "{field} requires a LayoutRect or a (left, top, width, height) tuple"
        ))
    })?;
    if tuple.len() != 4 {
        return Err(PyTypeError::new_err(format!(
            "{field} requires (left, top, width, height)"
        )));
    }
    LayoutRect::fraction(
        crate::input::numeric_argument(&tuple.get_item(0)?)?,
        crate::input::numeric_argument(&tuple.get_item(1)?)?,
        crate::input::numeric_argument(&tuple.get_item(2)?)?,
        crate::input::numeric_argument(&tuple.get_item(3)?)?,
    )
    .map_err(crate::native_error)
}

pub(crate) fn parse_layout_rect(value: &Bound<'_, PyAny>) -> PyResult<LayoutRect> {
    parse_layout_rect_field(value, "free panel rect")
}

pub(crate) fn parse_inset_rect(value: &Bound<'_, PyAny>) -> PyResult<LayoutRect> {
    parse_layout_rect_field(value, "inset rect")
}

#[pymethods]
impl PyFreePanel {
    #[getter]
    fn path(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.path().clone(),
        }
    }
    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name()
    }
    #[getter]
    fn rect(&self) -> Option<PyLayoutRect> {
        self.native.rect().map(|native| PyLayoutRect { native })
    }
}

#[pyclass(
    frozen,
    eq,
    name = "Rect",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyRect {
    pub(crate) native: Rect,
}

reference!(PyRectRef, "RectRef", RectRef);
reference!(PyPaintBatchRef, "PaintBatchRef", PaintBatchRef);
reference!(PyBoundaryRef, "BoundaryRef", BoundaryRef);
record!(PyInkExtent, "InkExtent", InkExtent);
record!(PyLayoutNode, "LayoutNode", LayoutNode);

#[pyclass(
    frozen,
    eq,
    name = "AxisCollection",
    module = "lichtung_plot.layout",
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyAxisCollection {
    axis: AxisRef,
    kind: AxisCollectionKind,
    owner: PyPanelPath,
    members: Vec<PanelPath>,
}

impl PyAxisCollection {
    fn from_native(native: &AxisCollection) -> Self {
        Self {
            axis: native.axis().clone(),
            kind: native.kind(),
            owner: PyPanelPath {
                native: native.owner().clone(),
            },
            members: native.members().to_vec(),
        }
    }
}
record!(
    PySignificanceComparison,
    "SignificanceComparison",
    SignificanceComparison
);
record!(PyLabelConflict, "LabelConflict", LabelConflict);
record!(PyLabelRepelReport, "LabelRepelReport", LabelRepelReport);
record!(PyLayoutReport, "LayoutReport", LayoutReport);
record!(PyGridCellReport, "GridCellReport", GridCellReport);
record!(PyPaintBatch, "PaintBatch", PaintBatch);

#[pymethods]
impl PyRect {
    #[new]
    fn new(
        #[pyo3(from_py_with=crate::input::numeric_argument)] left: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] top: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] width: f64,
        #[pyo3(from_py_with=crate::input::numeric_argument)] height: f64,
    ) -> PyResult<Self> {
        Ok(Self {
            native: Rect::new(left, top, width, height).map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn left(&self) -> f64 {
        self.native.left()
    }
    #[getter]
    fn top(&self) -> f64 {
        self.native.top()
    }
    #[getter]
    fn width(&self) -> f64 {
        self.native.width()
    }
    #[getter]
    fn height(&self) -> f64 {
        self.native.height()
    }
}

#[pymethods]
impl PyRectRef {
    fn x(
        &self,
        #[pyo3(from_py_with=crate::input::numeric_argument)] fraction: f64,
    ) -> PyResult<super::placement::PyRectAxisPosition> {
        Ok(super::placement::PyRectAxisPosition {
            native: self.native.x(fraction).map_err(crate::native_error)?,
        })
    }

    fn y(
        &self,
        #[pyo3(from_py_with=crate::input::numeric_argument)] fraction: f64,
    ) -> PyResult<super::placement::PyRectAxisPosition> {
        Ok(super::placement::PyRectAxisPosition {
            native: self.native.y(fraction).map_err(crate::native_error)?,
        })
    }
    #[staticmethod]
    fn viewport() -> Self {
        Self {
            native: RectRef::viewport(),
        }
    }

    #[staticmethod]
    #[pyo3(signature=(row, column, *, owner=None))]
    fn slot(
        #[pyo3(from_py_with=crate::input::numeric_argument)] row: usize,
        #[pyo3(from_py_with=crate::input::numeric_argument)] column: usize,
        owner: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let native = match owner {
            Some(owner) => RectRef::slot(row, column)
                .slot_owner(panel_selector(owner)?)
                .map_err(crate::native_error)?,
            None => RectRef::slot(row, column),
        };
        Ok(Self { native })
    }

    #[staticmethod]
    fn panel(path: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: RectRef::panel(panel_selector(path)?),
        })
    }

    #[staticmethod]
    fn plot_area(path: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: RectRef::plot_area(panel_selector(path)?),
        })
    }
}

#[pymethods]
impl PyInkExtent {
    #[getter]
    fn kind(&self) -> PyResult<&'static str> {
        Ok(match self.native {
            InkExtent::Empty => "empty",
            InkExtent::Bounds(_) => "bounds",
            InkExtent::Unknown => "unknown",
            _ => return Err(PyTypeError::new_err("unsupported painted extent")),
        })
    }

    #[getter]
    fn bounds(&self) -> Option<PyRect> {
        match self.native {
            InkExtent::Bounds(native) => Some(PyRect { native }),
            _ => None,
        }
    }
}

fn layout_role(py: Python<'_>, role: LayoutRole) -> PyResult<Py<PyAny>> {
    let value = match role {
        LayoutRole::Viewport => "viewport",
        LayoutRole::Grid => "grid",
        LayoutRole::Panel => "panel",
        LayoutRole::PlotArea => "plot_area",
        LayoutRole::AxisPanel => "axis_panel",
        LayoutRole::AxisSpine => "axis_spine",
        LayoutRole::TextPanel => "text_panel",
        LayoutRole::ImagePanel => "image_panel",
        LayoutRole::FrozenPanel => "frozen_panel",
        LayoutRole::ObjectFrame => "object_frame",
        LayoutRole::ReservedSlot => "reserved_slot",
        LayoutRole::VacantSlot => "vacant_slot",
        LayoutRole::Title => "title",
        LayoutRole::Subtitle => "subtitle",
        LayoutRole::Caption => "caption",
        LayoutRole::Legend => "legend",
        LayoutRole::SharedLegend => "shared_legend",
        LayoutRole::ColumnHeader => "column_header",
        LayoutRole::RowHeader => "row_header",
        LayoutRole::PanelTag => "panel_tag",
        LayoutRole::XLabel => "x_label",
        LayoutRole::YLabel => "y_label",
        LayoutRole::RowTitle => "row_title",
        LayoutRole::FacetStrip => "facet_strip",
        LayoutRole::ComponentRail => "component_rail",
        _ => return Err(PyTypeError::new_err("unsupported native layout role")),
    };
    enum_member(py, "lichtung_plot.layout", "LayoutRole", value)
}

fn paint_role(py: Python<'_>, role: PaintRole) -> PyResult<Py<PyAny>> {
    let value = match role {
        PaintRole::RootSurface => "root_surface",
        PaintRole::PanelSurface => "panel_surface",
        PaintRole::Grid => "grid",
        PaintRole::Body => "body",
        PaintRole::Primary => "primary",
        PaintRole::Overlay => "overlay",
        PaintRole::Annotation => "annotation",
        PaintRole::Significance => "significance",
        PaintRole::Axes => "axes",
        PaintRole::Legend => "legend",
        PaintRole::Prose => "prose",
        PaintRole::TextPanel => "text_panel",
        PaintRole::ImagePanel => "image_panel",
        PaintRole::FrozenPanel => "frozen_panel",
        PaintRole::Headers => "headers",
        PaintRole::RowTitles => "row_titles",
        PaintRole::FacetStrip => "facet_strip",
        PaintRole::SharedAxes => "shared_axes",
        PaintRole::SharedLegend => "shared_legend",
        PaintRole::RootProse => "root_prose",
        _ => return Err(PyTypeError::new_err("unsupported native paint role")),
    };
    enum_member(py, "lichtung_plot.layout", "PaintRole", value)
}

#[pymethods]
impl PyLayoutNode {
    #[getter]
    fn x_unit(&self) -> Option<super::units::PyUnit> {
        self.native.x_unit().map(Into::into)
    }
    #[getter]
    fn y_unit(&self) -> Option<super::units::PyUnit> {
        self.native.y_unit().map(Into::into)
    }
    #[getter]
    fn x_physical_limits(&self) -> Option<(f64, f64)> {
        self.native.x_physical_limits()
    }
    #[getter]
    fn y_physical_limits(&self) -> Option<(f64, f64)> {
        self.native.y_physical_limits()
    }
    #[getter]
    fn owner(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.owner().clone(),
        }
    }
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        layout_role(py, self.native.role())
    }
    #[getter]
    fn measured(&self) -> Option<(f64, f64)> {
        self.native.measured()
    }
    #[getter]
    fn allocated(&self) -> PyRect {
        PyRect {
            native: self.native.allocated(),
        }
    }
    #[getter]
    fn ink(&self) -> PyInkExtent {
        PyInkExtent {
            native: self.native.ink(),
        }
    }
    #[getter]
    fn rect_ref(&self) -> Option<PyRectRef> {
        self.native
            .rect_ref()
            .cloned()
            .map(|native| PyRectRef { native })
    }
    #[getter]
    fn panel_tag(&self) -> Option<super::PyText> {
        self.native.panel_tag().map(super::PyText::from)
    }
    #[getter]
    fn significance<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .significance()
                .iter()
                .copied()
                .map(|native| PySignificanceComparison { native }),
        )
    }
    #[getter]
    fn clips<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .clips()
                .iter()
                .copied()
                .map(|native| PyRect { native }),
        )
    }
    #[getter]
    fn children<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .children()
                .iter()
                .cloned()
                .map(|native| Self { native }),
        )
    }
}

#[pymethods]
impl PyAxisCollection {
    #[getter]
    fn axis(&self) -> PyAxisRef {
        PyAxisRef {
            native: self.axis.clone(),
        }
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        super::layout_values::axis_collection_kind_member(py, self.kind)
    }

    #[getter]
    fn owner(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.owner.native.clone(),
        }
    }

    #[getter]
    fn members<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.members
                .iter()
                .cloned()
                .map(|native| PyPanelPath { native }),
        )
    }
}

#[pymethods]
impl PySignificanceComparison {
    #[getter]
    fn source_index(&self) -> usize {
        self.native.source_index()
    }
    #[getter]
    fn placement(&self) -> &'static str {
        match self.native.placement() {
            SignificancePlacement::Inside => "inside",
            SignificancePlacement::Outside => "outside",
        }
    }
    #[getter]
    fn is_hidden(&self) -> bool {
        self.native.is_hidden()
    }
    #[getter]
    fn level(&self) -> Option<usize> {
        self.native.level()
    }
    #[getter]
    fn line(&self) -> Option<((f64, f64), (f64, f64))> {
        self.native.line().map(|points| (points[0], points[1]))
    }
    #[getter]
    fn tips(&self) -> Option<((f64, f64), (f64, f64))> {
        self.native.tips().map(|points| (points[0], points[1]))
    }
}

#[pymethods]
impl PyGridCellReport {
    #[getter]
    fn row(&self) -> usize {
        self.native.row()
    }
    #[getter]
    fn column(&self) -> usize {
        self.native.column()
    }
    #[getter]
    fn anchor(&self) -> Option<(usize, usize)> {
        self.native.anchor()
    }
    #[getter]
    fn allocated(&self) -> PyRect {
        PyRect {
            native: self.native.allocated(),
        }
    }
    #[getter]
    fn slot(&self) -> Option<PyPanelSlot> {
        self.native
            .slot()
            .cloned()
            .map(|native| PyPanelSlot { native })
    }
    #[getter]
    fn state(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let value = match self.native.state() {
            GridCellState::Empty => "empty",
            GridCellState::Filled => "filled",
            GridCellState::Reserved => "reserved",
            GridCellState::Vacant => "vacant",
            GridCellState::Covered => "covered",
            _ => return Err(PyTypeError::new_err("unsupported native grid cell state")),
        };
        enum_member(py, "lichtung_plot.layout", "GridCellState", value)
    }
}

#[pymethods]
impl PyPaintBatchRef {
    #[getter]
    fn owner(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.owner().clone(),
        }
    }
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        paint_role(py, self.native.role())
    }
    #[getter]
    fn layer(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .layer()
            .map(|slot| layer_slot_object(py, slot))
            .transpose()
    }
}

#[pymethods]
impl PyPaintBatch {
    #[getter]
    fn reference(&self) -> PyPaintBatchRef {
        PyPaintBatchRef {
            native: self.native.reference().clone(),
        }
    }
    #[getter]
    fn owner(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.owner().clone(),
        }
    }
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        paint_role(py, self.native.role())
    }
    #[getter]
    fn clips<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .clips()
                .iter()
                .copied()
                .map(|native| PyRect { native }),
        )
    }
    #[getter]
    fn ink(&self) -> PyInkExtent {
        PyInkExtent {
            native: self.native.ink(),
        }
    }
}

#[pymethods]
impl PyBoundaryRef {
    #[getter]
    fn owner(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.owner().clone(),
        }
    }
    #[getter]
    fn behind(&self) -> Option<PyPaintBatchRef> {
        self.native
            .behind()
            .cloned()
            .map(|native| PyPaintBatchRef { native })
    }
    #[getter]
    fn ahead(&self) -> Option<PyPaintBatchRef> {
        self.native
            .ahead()
            .cloned()
            .map(|native| PyPaintBatchRef { native })
    }
}

#[pymethods]
impl PyLayoutReport {
    fn to_json(&self) -> PyResult<String> {
        self.native.to_json().map_err(crate::native_error)
    }
    #[getter]
    fn viewport(&self) -> PyRect {
        PyRect {
            native: self.native.viewport(),
        }
    }
    #[getter]
    fn nodes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .nodes()
                .iter()
                .cloned()
                .map(|native| PyLayoutNode { native }),
        )
    }
    #[getter]
    fn label_repels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .label_repels()
                .iter()
                .cloned()
                .map(|native| PyLabelRepelReport { native }),
        )
    }
    #[getter]
    fn axis_collections<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .axis_collections()
                .iter()
                .map(PyAxisCollection::from_native),
        )
    }
    #[getter]
    fn grid_cells<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .grid_cells()
                .iter()
                .cloned()
                .map(|native| PyGridCellReport { native }),
        )
    }
    #[getter]
    fn paint_order<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .paint_order()
                .iter()
                .cloned()
                .map(|native| PyPaintBatch { native }),
        )
    }
    #[getter]
    fn boundaries<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .boundaries()
                .iter()
                .cloned()
                .map(|native| PyBoundaryRef { native }),
        )
    }
    fn rect(&self, reference: &PyRectRef) -> PyResult<PyRect> {
        Ok(PyRect {
            native: self
                .native
                .rect(&reference.native)
                .map_err(crate::native_error)?,
        })
    }
}

fn hide_reason_object(
    py: Python<'_>,
    reason: Option<LabelHideReason>,
) -> PyResult<Option<Py<PyAny>>> {
    let Some(reason) = reason else {
        return Ok(None);
    };
    let value = match reason {
        LabelHideReason::Visibility => "visibility",
        LabelHideReason::OverlapLimit => "overlap_limit",
        LabelHideReason::UnresolvedConflict => "unresolved_conflict",
        _ => return Err(PyTypeError::new_err("unsupported native label hide reason")),
    };
    Ok(Some(enum_member(
        py,
        "lichtung_plot.layout",
        "LabelHideReason",
        value,
    )?))
}

#[pymethods]
impl PyLabelConflict {
    #[getter]
    fn reference(&self) -> Option<PyElementRef> {
        self.native
            .reference()
            .cloned()
            .map(|native| PyElementRef { native })
    }
    #[getter]
    fn obstacle_rect(&self) -> PyRect {
        PyRect {
            native: self.native.obstacle_rect(),
        }
    }
    #[getter]
    fn overlap(&self) -> PyRect {
        PyRect {
            native: self.native.overlap(),
        }
    }
}

#[pymethods]
impl PyLabelRepelReport {
    #[getter]
    fn reference(&self) -> PyElementRef {
        PyElementRef {
            native: self.native.reference().clone(),
        }
    }
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }
    #[getter]
    fn row_slot(&self) -> usize {
        self.native.row_slot()
    }
    #[getter]
    fn row_id(&self) -> Option<usize> {
        self.native.row_id()
    }
    #[getter]
    fn anchor(&self) -> (f64, f64) {
        let [x, y] = self.native.anchor();
        (x, y)
    }
    #[getter]
    fn box_rect(&self) -> Option<PyRect> {
        self.native.box_rect().map(|native| PyRect { native })
    }
    #[getter]
    fn offset(&self) -> Option<(f64, f64)> {
        self.native.offset().map(|[x, y]| (x, y))
    }
    #[getter]
    fn leader(&self) -> Option<PyPath2D> {
        self.native
            .leader()
            .cloned()
            .map(|native| PyPath2D { native })
    }
    #[getter]
    fn hidden(&self) -> bool {
        self.native.hidden()
    }
    #[getter]
    fn hide_reason(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        hide_reason_object(py, self.native.hide_reason())
    }
    #[getter]
    fn conflicts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .conflicts()
                .iter()
                .cloned()
                .map(|native| PyLabelConflict { native }),
        )
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyLayoutRect>()?;
    module.add_class::<PyFreePanel>()?;
    module.add_class::<PyRect>()?;
    module.add_class::<PyRectRef>()?;
    module.add_class::<PyInkExtent>()?;
    module.add_class::<PyLayoutNode>()?;
    module.add_class::<PyAxisCollection>()?;
    module.add_class::<PySignificanceComparison>()?;
    module.add_class::<PyLabelConflict>()?;
    module.add_class::<PyLabelRepelReport>()?;
    module.add_class::<PyLayoutReport>()?;
    module.add_class::<PyGridCellReport>()?;
    module.add_class::<PyPaintBatch>()?;
    module.add_class::<PyPaintBatchRef>()?;
    module.add_class::<PyBoundaryRef>()?;
    Ok(())
}
