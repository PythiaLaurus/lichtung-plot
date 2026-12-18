//! Context/detail handles and per-plot state needed to detach a live Canvas panel.
use super::{
    clone_roots, panel_selector, Canvas, ElementRootKey, ElementRootSlot as Slot, LayerSlot,
    NativePlot, PanelAnchor, PanelPath, PanelRoots, PanelStore, PyCanvasOwner, PyPanelPath,
    PyPlotOwner, PyTheme, RootCapture,
};
use crate::{
    input::{numeric_argument, InputRoots},
    native_error,
    owner::{faceted::restore_panel, CallbackSlot, ComponentRoots, PlotRoots, PlotScopeRoots},
    values::{
        data::capture_axis_window,
        numeric::coords::{extract_axis_ref, PyAxisRef, PyAxisWindow2D},
    },
};
use lichtung_plot::{
    coordinates::AxisWindow,
    elements::ElementQuery,
    layout::{FacetZoom, ZoomRegion, ZoomSide},
};
use pyo3::{
    exceptions::{PyMemoryError, PyTypeError, PyValueError},
    prelude::*,
    types::PyTuple,
};
use std::sync::Arc;

#[pyclass(
    name = "ZoomRegion",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyZoomRegion {
    pub(super) native: ZoomRegion,
}

#[pymethods]
impl PyZoomRegion {
    #[new]
    #[pyo3(signature = (
        context, zoom, *, inherit_axes=None, source_window=None, show_region=true, connectors=true
    ))]
    fn new(
        context: &Bound<'_, PyAny>,
        zoom: &Bound<'_, PyAny>,
        inherit_axes: Option<&Bound<'_, PyAny>>,
        source_window: Option<&PyAxisWindow2D>,
        show_region: bool,
        connectors: bool,
    ) -> PyResult<Self> {
        let mut native = ZoomRegion::new(panel_selector(context)?, panel_selector(zoom)?);
        if let Some(axes) = inherit_axes {
            // A third primary axis is necessarily invalid. Let the native
            // builder diagnose it without consuming an unbounded iterator.
            let refs = axes
                .try_iter()?
                .take(3)
                .map(|item| extract_axis_ref(&item?))
                .collect::<PyResult<Vec<_>>>()?;
            native = native.inherit_axes(refs).map_err(native_error)?;
        }
        Ok(Self {
            native: native
                .source_window(source_window.map(|w| w.native.clone()))
                .show_region(show_region)
                .connectors(connectors),
        })
    }
    #[getter]
    fn context(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.get_context().clone(),
        }
    }
    #[getter]
    fn zoom(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.get_zoom().clone(),
        }
    }
    #[getter]
    fn inherit_axes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .get_inherit_axes()
                .iter()
                .cloned()
                .map(|native| PyAxisRef { native }),
        )
    }
    #[getter]
    fn source_window(&self) -> Option<PyAxisWindow2D> {
        self.native
            .get_source_window()
            .cloned()
            .map(|native| PyAxisWindow2D { native })
    }
    #[getter]
    fn show_region(&self) -> bool {
        self.native.get_show_region()
    }
    #[getter]
    fn connectors(&self) -> bool {
        self.native.get_connectors()
    }
}

// No table or Python Plot is held here. The editable declaration pins stay
// indexed in PanelStore, so an element replacement can retire them immediately.
#[derive(Default)]
pub(crate) struct PanelBinding {
    pub(super) roots: PlotRoots,
    pub(super) inputs: InputRoots,
}

impl PanelBinding {
    pub(super) fn copy(&self, py: Python<'_>) -> PyResult<Box<Self>> {
        let mut roots = PlotRoots::default();
        self.roots.clone_scopes_into(py, &mut roots, true)?;
        Ok(Box::new(Self {
            roots,
            inputs: self.inputs.clone_ref(py),
        }))
    }

    pub(in crate::owner) fn capture(
        py: Python<'_>,
        mut roots: PlotRoots,
        inputs: InputRoots,
    ) -> PyResult<RootCapture> {
        let mut capture = roots.capture_for_canvas(py)?;
        capture
            .scoped
            .retain(|(_, slot, _)| !matches!(slot, Slot::PlotRoots | Slot::Projection));
        let strip = |scope: &mut PlotScopeRoots| {
            scope.slots[CallbackSlot::PointColor.index()].clear();
            scope.layer_point_color.clear();
            scope.layer_extra.clear();
            for component in &mut scope.components {
                match component {
                    ComponentRoots::Element(pins) | ComponentRoots::Fixed(pins) => pins.clear(),
                    ComponentRoots::Placement(pins) => {
                        pins.roots.clear();
                        pins.projection_roots.clear();
                        pins.supplier_projection_roots.clear();
                    }
                    _ => {}
                }
            }
        };
        strip(&mut roots.root);
        for child in &mut roots.insets {
            strip(&mut child.roots);
        }
        capture
            .bindings
            .push((PanelPath::root(), Box::new(Self { roots, inputs })));
        Ok(capture)
    }
}

impl PanelRoots {
    pub(super) fn binding(
        anchor: PanelAnchor,
        panel: PanelPath,
        binding: Box<PanelBinding>,
    ) -> Self {
        Self {
            anchor,
            key: Some(ElementRootKey {
                panel,
                slot: Slot::PanelBinding,
            }),
            binding: Some(binding),
            roots: Vec::new(),
            projection_roots: Vec::new(),
        }
    }
}

impl PanelStore {
    pub(super) fn binding(&self, py: Python<'_>, panel: &PanelPath) -> PyResult<Box<PanelBinding>> {
        self.by_panel
            .get(panel)
            .and_then(|slots| slots.get(&Slot::PanelBinding))
            .and_then(|&index| self[index].binding.as_ref())
            .map(|binding| binding.copy(py))
            .transpose()
            .map(Option::unwrap_or_default)
    }

    fn detached_binding(&self, py: Python<'_>, path: &PanelPath) -> PyResult<Box<PanelBinding>> {
        let mut binding = self.binding(py, path)?;
        self.restore_scope(py, path, &mut binding.roots.root)?;
        for inset in &mut binding.roots.insets {
            self.restore_scope(
                py,
                &path.prefixed(&inset.key.materialize()),
                &mut inset.roots,
            )?;
        }
        Ok(binding)
    }

    fn restore_scope(
        &self,
        py: Python<'_>,
        panel: &PanelPath,
        scope: &mut PlotScopeRoots,
    ) -> PyResult<()> {
        let Some(slots) = self.by_panel.get(panel) else {
            return Ok(());
        };
        for (&slot, &index) in slots {
            let pins = || clone_roots(py, &self[index].roots);
            match slot {
                Slot::PointColor(LayerSlot::Primary) => {
                    scope.slots[CallbackSlot::PointColor.index()] = pins()?;
                }
                Slot::PointColor(LayerSlot::Added(id)) => {
                    scope.layer_point_color.insert(id, pins()?);
                }
                Slot::LayerExtra(id) | Slot::Extra(LayerSlot::Added(id)) => {
                    scope.layer_extra.entry(id).or_default().extend(pins()?);
                }
                Slot::Extra(LayerSlot::Primary) => scope.extra.extend(pins()?),
                Slot::Component(order)
                | Slot::ComponentSupplier(order)
                | Slot::ComponentProjection(order) => match scope.components.get_mut(order) {
                    Some(ComponentRoots::Placement(p)) => match slot {
                        Slot::ComponentSupplier(_) => p.supplier_projection_roots = pins()?,
                        Slot::ComponentProjection(_) => p.projection_roots = pins()?,
                        _ => p.roots = pins()?,
                    },
                    Some(ComponentRoots::Fixed(p) | ComponentRoots::Element(p)) => *p = pins()?,
                    _ if slot.is_projection() => scope.projection_extra.extend(pins()?),
                    _ => scope.extra.extend(pins()?),
                },
                _ => {}
            }
        }
        Ok(())
    }
}

// A name, cell and nested selector can all address the same declaration.
// Ask the native occurrence for its canonical mount, never compare names.
pub(super) fn canonical(canvas: &Canvas, path: &PanelPath) -> PyResult<PanelPath> {
    if let Some(anchor) = canvas.plot_anchor(path) {
        return Ok(anchor.into());
    }
    Ok(canvas
        .elements(ElementQuery::root().panel(path.clone()))
        .map_err(native_error)?
        .first()
        .map_or_else(|| path.clone(), |element| element.panel().clone()))
}

fn window(value: Option<&Bound<'_, PyAny>>) -> PyResult<Option<AxisWindow>> {
    value
        .map(|v| {
            let (lo, hi) = capture_axis_window(v.cast::<PyTuple>()?)?;
            AxisWindow::from_bounds(lo.into(), hi.into()).map_err(native_error)
        })
        .transpose()
}

impl PyCanvasOwner {
    pub(super) fn detach_panel(
        slf: &Bound<'_, Self>,
        panel: &Bound<'_, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        let py = slf.py();
        // Only cell selectors can run Python (__index__). Freeze the store
        // before resolving those; names and native paths need just one plot.
        let canvas = Self::current_native(slf)?;
        let snapshot = panel
            .is_instance_of::<PyTuple>()
            .then(|| Self::copy(slf))
            .transpose()?;
        let path = panel_selector(panel)?;
        let plot = canvas.get_panel(&path).map_err(native_error)?;
        let path = canonical(&canvas, &path)?;
        let binding = if let Some(snapshot) = snapshot {
            snapshot.roots.detached_binding(py, &path)?
        } else {
            let owner = slf.try_borrow()?;
            owner.check_structure_version(&canvas)?;
            owner.roots.detached_binding(py, &path)?
        };
        restore_panel(py, plot, binding.roots, binding.inputs)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "typed arguments from the public factory"
    )]
    pub(super) fn build_zoom(
        py: Python<'_>,
        p: &Bound<'_, PyAny>,
        x_limits: Option<&Bound<'_, PyAny>>,
        y_limits: Option<&Bound<'_, PyAny>>,
        side: &Bound<'_, PyAny>,
        zoom_ratio: &Bound<'_, PyAny>,
        show_region: &Bound<'_, PyAny>,
        connectors: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let default_theme = PyTheme::capture_default(py)?;
        let class = py.import("lichtung_plot._owners")?.getattr("Plot")?;
        if !p.is_instance(&class)? {
            return Err(PyTypeError::new_err("facet_zoom expects a Plot"));
        }
        let owner = p.getattr("_owner")?.cast_into::<PyPlotOwner>()?;
        let (source, roots, inputs) = owner.try_borrow()?.faceted_snapshot(py)?;
        let side = match side.extract::<&str>()? {
            "left" => ZoomSide::Left,
            "right" => ZoomSide::Right,
            "top" => ZoomSide::Top,
            "bottom" => ZoomSide::Bottom,
            _ => {
                return Err(PyValueError::new_err(
                    "side must be 'left', 'right', 'top' or 'bottom'",
                ))
            }
        };
        let options = FacetZoom::from_windows(window(x_limits)?, window(y_limits)?)
            .map_err(native_error)?
            .side(side)
            .zoom_ratio(numeric_argument(zoom_ratio)?)
            .map_err(native_error)?
            .show_region(show_region.extract()?)
            .connectors(connectors.extract()?);
        let plot =
            all_families!(call_configs, source.as_ref(), config => config.native.clone().erase());
        let canvas = Canvas::facet_zoom(plot, options)
            .map_err(native_error)?
            .default_theme(default_theme);
        let mut store = PanelStore::default();
        let mut other = PlotRoots::default();
        roots.clone_into(py, &mut other)?;
        for (name, roots, inputs) in [
            ("context", roots, inputs.clone_ref(py)),
            ("zoom", other, inputs),
        ] {
            let mut capture = PanelBinding::capture(py, roots, inputs)?;
            let anchor =
                Self::panel_anchor(&canvas, &name.into()).expect("native facet_zoom names");
            store
                .try_reserve(capture.scoped.len() + 1)
                .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
            store.install(&anchor, &mut capture);
        }
        Ok(Self {
            native: Some(Arc::new(canvas)),
            roots: store,
            slot_roots: Vec::new(),
            recipe_projection_roots: Vec::new(),
            legend_content_roots: crate::values::LegendContentRoots::default(),
        })
    }
}
