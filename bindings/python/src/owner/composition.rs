//! Composition captures the same native owner snapshots and callback roots as
//! ordinary Canvas panels. Frozen composites retain only the base figure's
//! projection callback roots.

use std::path::PathBuf;

use lichtung_plot::{
    composition::{ComposeOptions, Composite, CompositionPlan, CompositionSource, Placement},
    elements::PickFrame,
    errors::ErrorContext,
    layout::{PanelPath, RectRef},
    operation::OperationOptions,
    output::{Format, PngSizing},
};
use pyo3::{
    exceptions::{PyMemoryError, PyTypeError},
    prelude::*,
    types::{PyDict, PyTuple},
    PyTraverseError, PyVisit,
};

use super::{canvas::PyCanvasOwner, cleared_owner, NativePlot, PyFacetedOwner, PyPlotOwner};
use crate::{
    callbacks::{self, clone_roots, CallbackRoots},
    operation::{self, PyCancelToken},
    output::{png_format, PyOutput},
    values::{
        composition::{load_image_asset, position as parse_position, PyImageAsset},
        layout_report::{PyBoundaryRef, PyLayoutReport, PyRectRef},
        object_model::PyPickFrame,
        placement::{box_target, parse_anchor, point},
    },
};

enum Input {
    Native(CompositionSource),
    Path(PathBuf),
}

struct Captured {
    input: Input,
    roots: CallbackRoots,
    projection_roots: CallbackRoots,
    owner: Option<(usize, ErrorContext)>,
}

impl Captured {
    fn native(source: impl Into<CompositionSource>) -> Self {
        Self {
            input: Input::Native(source.into()),
            roots: Vec::new(),
            projection_roots: Vec::new(),
            owner: None,
        }
    }
}

fn native_content(
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<(CompositionSource, CallbackRoots)>> {
    let py = value.py();
    macro_rules! snapshot_guide {
        ($ty:ty) => {
            if let Ok(item) = value.extract::<PyRef<'_, $ty>>() {
                let (native, roots) = item.snapshot(py)?;
                return Ok(Some((
                    CompositionSource::try_from(native).map_err(crate::native_error)?,
                    roots,
                )));
            }
        };
    }
    snapshot_guide!(crate::values::PyLegend);
    snapshot_guide!(crate::values::PyLegendGroup);
    snapshot_guide!(crate::values::PyLegendEntry);
    snapshot_guide!(crate::values::PyLegendSymbol);
    if let Ok(cell) = value.cast::<crate::values::table::PyCell>() {
        let source =
            CompositionSource::try_from(&cell.get().native).map_err(crate::native_error)?;
        return Ok(Some((source, Vec::new())));
    }
    if let Ok(text) = value.extract::<PyRef<'_, crate::values::PyText>>() {
        let source =
            CompositionSource::try_from(text.native.clone()).map_err(crate::native_error)?;
        return Ok(Some((source, Vec::new())));
    }
    if let Ok(panel) = value.extract::<PyRef<'_, crate::values::text_owners::PyTextPanel>>() {
        return Ok(Some((CompositionSource::from(&panel.native), Vec::new())));
    }
    if let Ok(axis) = value.cast::<crate::values::numeric::PyAxis>() {
        let (native, roots) = axis.get().composition_snapshot(py)?;
        let source = CompositionSource::try_from(native).map_err(crate::native_error)?;
        return Ok(Some((source, roots)));
    }
    if let Ok(ticks) = value.cast::<crate::values::numeric::PyTicks>() {
        let (native, roots) = ticks.try_borrow()?.composition_snapshot(py)?;
        let source = CompositionSource::try_from(native).map_err(crate::native_error)?;
        return Ok(Some((source, roots)));
    }
    if value.is_instance_of::<crate::values::numeric::PyGridLines>() {
        return Err(crate::data_error(
            "GridLines placement is not yet supported; attach it to a Plot with Plot.component",
        ));
    }
    Ok(None)
}

fn capture_faceted(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
    owners: &Bound<'_, pyo3::types::PyModule>,
) -> PyResult<Option<Captured>> {
    if !value.is_instance(&owners.getattr("Faceted")?)? {
        return Ok(None);
    }
    let owner = value.getattr("_owner")?.cast_into::<PyFacetedOwner>()?;
    let (native, roots, projection_roots) = owner.try_borrow()?.snapshot_split(py)?;
    Ok(Some(Captured {
        input: Input::Native(CompositionSource::from(native.as_ref())),
        roots,
        projection_roots,
        owner: Some((
            owner.as_ptr() as usize,
            ErrorContext::new().with_panel(PanelPath::root()),
        )),
    }))
}

fn capture_canvas(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
    owners: &Bound<'_, pyo3::types::PyModule>,
) -> PyResult<Option<Captured>> {
    if !value.is_instance(&owners.getattr("Canvas")?)? {
        return Ok(None);
    }
    let owner = value.getattr("_owner")?.cast_into::<PyCanvasOwner>()?;
    let (native, roots, projection_roots) = owner.try_borrow()?.snapshot_split(py)?;
    Ok(Some(Captured {
        input: Input::Native(native.as_ref().into()),
        roots,
        projection_roots,
        owner: Some((
            owner.as_ptr() as usize,
            ErrorContext::new().with_panel(PanelPath::root()),
        )),
    }))
}

fn capture(value: &Bound<'_, PyAny>) -> PyResult<Captured> {
    if let Some((source, roots)) = native_content(value)? {
        return Ok(Captured {
            input: Input::Native(source),
            roots,
            projection_roots: Vec::new(),
            owner: None,
        });
    }
    if let Ok(asset) = value.extract::<PyRef<'_, PyImageAsset>>() {
        return Ok(Captured::native(&asset.native));
    }
    if let Ok(output) = value.extract::<PyRef<'_, PyOutput>>() {
        let projection_roots = callbacks::clone_roots(value.py(), &output.roots)?;
        return Ok(Captured {
            input: Input::Native((&output.native).into()),
            roots: Vec::new(),
            projection_roots,
            owner: None,
        });
    }
    if let Ok(composite) = value.extract::<PyRef<'_, PyComposite>>() {
        let projection_roots = callbacks::clone_roots(value.py(), &composite.roots)?;
        return Ok(Captured {
            input: Input::Native((&composite.native).into()),
            roots: Vec::new(),
            projection_roots,
            owner: None,
        });
    }
    if let Ok(drawn) = value.extract::<PyRef<'_, crate::values::object_model::PyDrawnElement>>() {
        return Ok(Captured::native(&drawn.native));
    }
    if let Ok(reference) = value.extract::<PyRef<'_, crate::values::data::access::PyElementRef>>() {
        return Ok(Captured::native(&reference.native));
    }
    let py = value.py();
    if let Ok(layer) = value.extract::<PyRef<'_, crate::values::data::access::PyLayer>>() {
        let (native, roots) = layer.snapshot_parts(py)?;
        return Ok(Captured {
            input: Input::Native(CompositionSource::from(native)),
            roots,
            projection_roots: Vec::new(),
            owner: None,
        });
    }
    if let Ok(el) = value.extract::<PyRef<'_, crate::values::elements::PyElement>>() {
        let (native, roots) = el.snapshot(py)?;
        return Ok(Captured {
            input: Input::Native(CompositionSource::from(native)),
            roots,
            projection_roots: Vec::new(),
            owner: None,
        });
    }
    if let Ok(geom) = crate::values::elements::extract_geometry(value) {
        return Ok(Captured::native(geom));
    }
    let owners = py.import("lichtung_plot._owners")?;
    if let Some(captured) = capture_faceted(py, value, &owners)? {
        return Ok(captured);
    }
    if value.is_instance(&owners.getattr("Plot")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyPlotOwner>()?;
        let (native, roots, projection_roots) = owner.try_borrow()?.snapshot_split(py)?;
        let mut context = ErrorContext::new().with_panel(PanelPath::root());
        if let Ok(primary) = all_families!(call_configs,native.as_ref(),config => config.native.element_ref(lichtung_plot::elements::LayerSlot::Primary))
        {
            context = context.with_element(primary);
        }
        let source = all_families!(call_configs,native.as_ref(),config => CompositionSource::from(&config.native));
        return Ok(Captured {
            input: Input::Native(source),
            roots,
            projection_roots,
            owner: Some((owner.as_ptr() as usize, context)),
        });
    }
    if let Some(captured) = capture_canvas(py, value, &owners)? {
        return Ok(captured);
    }
    if value.is_instance_of::<pyo3::types::PyBytes>() {
        return Err(PyTypeError::new_err(
            "encoded image bytes require ImageAsset.from_svg_bytes or from_png_bytes",
        ));
    }
    Ok(Captured {
        input: Input::Path(value.extract::<PathBuf>()?),
        roots: Vec::new(),
        projection_roots: Vec::new(),
        owner: None,
    })
}

/// Snapshot one native Python content value directly as its composition source
/// and callback roots, without hosting it as canvas panel content.
pub(super) fn capture_source(
    value: &Bound<'_, PyAny>,
) -> PyResult<(CompositionSource, CallbackRoots, CallbackRoots)> {
    let py = value.py();
    let captured = capture(value)?;
    let source = match captured.input {
        Input::Native(source) => source,
        Input::Path(path) => load_image_asset(
            py,
            path,
            lichtung_plot::operation::OperationOptions::default(),
        )?
        .into(),
    };
    Ok((source, captured.roots, captured.projection_roots))
}

pub(crate) fn recipe_binding_split_pins(
    value: &Bound<'_, PyAny>,
) -> PyResult<(CallbackRoots, CallbackRoots)> {
    if let Some((_, roots)) = native_content(value)? {
        return Ok((roots, Vec::new()));
    }
    let py = value.py();
    if let Ok(output) = value.extract::<PyRef<'_, PyOutput>>() {
        return Ok((Vec::new(), callbacks::clone_roots(py, &output.roots)?));
    }
    if let Ok(composite) = value.extract::<PyRef<'_, PyComposite>>() {
        return Ok((Vec::new(), callbacks::clone_roots(py, &composite.roots)?));
    }
    if let Ok(layer) = value.extract::<PyRef<'_, crate::values::data::access::PyLayer>>() {
        return layer.snapshot_parts(py).map(|(_, pins)| (pins, Vec::new()));
    }
    if let Ok(el) = value.extract::<PyRef<'_, crate::values::elements::PyElement>>() {
        return el.snapshot(py).map(|(_, pins)| (pins, Vec::new()));
    }
    let owners = py.import("lichtung_plot._owners")?;
    if value.is_instance(&owners.getattr("Faceted")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyFacetedOwner>()?;
        let (_, non_proj, proj) = owner.try_borrow()?.snapshot_split(py)?;
        return Ok((non_proj, proj));
    }
    if value.is_instance(&owners.getattr("Plot")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyPlotOwner>()?;
        let (_, non_proj, proj) = owner.try_borrow()?.snapshot_split(py)?;
        return Ok((non_proj, proj));
    }
    if value.is_instance(&owners.getattr("Canvas")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyCanvasOwner>()?;
        let (_, non_proj, proj) = owner.try_borrow()?.snapshot_split(py)?;
        return Ok((non_proj, proj));
    }
    Ok((Vec::new(), Vec::new()))
}

pub(crate) fn recipe_binding_content(
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<CompositionSource>> {
    if let Some((source, _)) = native_content(value)? {
        return Ok(Some(source));
    }
    let py = value.py();
    if let Ok(asset) = value.extract::<PyRef<'_, PyImageAsset>>() {
        return Ok(Some((&asset.native).into()));
    }
    if let Ok(output) = value.extract::<PyRef<'_, PyOutput>>() {
        return Ok(Some((&output.native).into()));
    }
    if let Ok(composite) = value.extract::<PyRef<'_, PyComposite>>() {
        return Ok(Some((&composite.native).into()));
    }
    if let Ok(drawn) = value.extract::<PyRef<'_, crate::values::object_model::PyDrawnElement>>() {
        return Ok(Some((&drawn.native).into()));
    }
    if let Ok(layer) = value.extract::<PyRef<'_, crate::values::data::access::PyLayer>>() {
        let (native, _pins) = layer.snapshot_parts(py)?;
        return Ok(Some(CompositionSource::from(native)));
    }
    if let Ok(el) = value.extract::<PyRef<'_, crate::values::elements::PyElement>>() {
        let (native, _pins) = el.snapshot(py)?;
        return Ok(Some(CompositionSource::from(native)));
    }
    if let Ok(geom) = crate::values::elements::extract_geometry(value) {
        return Ok(Some(CompositionSource::from(geom)));
    }
    let owners = py.import("lichtung_plot._owners")?;
    if value.is_instance(&owners.getattr("Faceted")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyFacetedOwner>()?;
        let native = owner.try_borrow()?.current_native()?;
        return Ok(Some(native.as_ref().into()));
    }
    if value.is_instance(&owners.getattr("Plot")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyPlotOwner>()?;
        let (native, _pins) = owner.try_borrow()?.snapshot(py)?;
        return Ok(Some(
            all_families!(call_configs,native.as_ref(),config=>CompositionSource::from(&config.native)),
        ));
    }
    if value.is_instance(&owners.getattr("Canvas")?)? {
        let owner = value.getattr("_owner")?.cast_into::<PyCanvasOwner>()?;
        let (native, _pins) = owner.try_borrow()?.snapshot(py)?;
        return Ok(Some(native.as_ref().into()));
    }
    Ok(None)
}

#[pyclass(
    name = "Placement",
    module = "lichtung_plot.composition",
    skip_from_py_object
)]
pub(crate) struct PyPlacement {
    native: Option<Placement>,
    roots: CallbackRoots,
    projection_roots: CallbackRoots,
    supplier_projection_roots: CallbackRoots,
}

impl PyPlacement {
    pub(crate) fn from_recipe(
        native: Placement,
        roots: CallbackRoots,
        projection_roots: CallbackRoots,
        supplier_projection_roots: CallbackRoots,
    ) -> Self {
        Self::from_parts(native, roots, projection_roots, supplier_projection_roots)
    }

    pub(crate) fn from_parts(
        native: Placement,
        roots: CallbackRoots,
        projection_roots: CallbackRoots,
        supplier_projection_roots: CallbackRoots,
    ) -> Self {
        Self {
            native: Some(native),
            roots,
            projection_roots,
            supplier_projection_roots,
        }
    }
    pub(super) fn snapshot(&self, py: Python<'_>) -> PyResult<(Placement, CallbackRoots)> {
        let (native, mut roots, proj) = self.snapshot_split(py)?;
        append_roots(&mut roots, proj)?;
        Ok((native, roots))
    }
    pub(super) fn snapshot_split(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Placement, CallbackRoots, CallbackRoots)> {
        let native = self.native.as_ref().ok_or_else(cleared_owner)?.clone();
        let mut projection_roots = clone_roots(py, &self.projection_roots)?;
        let supplier_projection_roots = clone_roots(py, &self.supplier_projection_roots)?;
        append_roots(&mut projection_roots, supplier_projection_roots)?;
        Ok((native, clone_roots(py, &self.roots)?, projection_roots))
    }
    pub(super) fn snapshot_canvas(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Placement, CallbackRoots, CallbackRoots, CallbackRoots)> {
        let native = self.native.as_ref().ok_or_else(cleared_owner)?.clone();
        Ok((
            native,
            clone_roots(py, &self.roots)?,
            clone_roots(py, &self.projection_roots)?,
            clone_roots(py, &self.supplier_projection_roots)?,
        ))
    }
}

fn parse_projection_from(
    value: &Bound<'_, PyAny>,
) -> PyResult<(
    lichtung_plot::composition::ProjectionFrom,
    Option<Py<PyOutput>>,
)> {
    if let Ok(panel) = value.extract::<PyRef<'_, crate::values::data::access::PyPanelPath>>() {
        return Ok((panel.native.clone().into(), None));
    }
    let pair = value.cast::<PyTuple>().map_err(|_| {
        PyTypeError::new_err("projection_from requires a PanelPath or a (Output, PanelPath) tuple")
    })?;
    if pair.len() != 2 {
        return Err(PyTypeError::new_err(
            "projection_from requires a PanelPath or a (Output, PanelPath) tuple",
        ));
    }
    let output_item = pair.get_item(0)?;
    let output = output_item.extract::<PyRef<'_, PyOutput>>().map_err(|_| {
        PyTypeError::new_err("external projection_from requires an Output supplier")
    })?;
    let output_handle = output_item.extract::<Py<PyOutput>>().map_err(|_| {
        PyTypeError::new_err("external projection_from requires an Output supplier")
    })?;
    let panel = pair
        .get_item(1)?
        .extract::<PyRef<'_, crate::values::data::access::PyPanelPath>>()
        .map_err(|_| PyTypeError::new_err("external projection_from requires a PanelPath"))?;
    Ok((
        (&output.native, panel.native.clone()).into(),
        Some(output_handle),
    ))
}

fn reserved_reference(value: &Bound<'_, PyAny>) -> PyResult<RectRef> {
    if let Ok(reference) = value.extract::<PyRef<'_, PyRectRef>>() {
        if reference.native.reservation_anchor().is_none() {
            return Err(crate::data_error("slot requires a reserved-grid RectRef"));
        }
        return Ok(reference.native.clone());
    }
    let pair = value.cast::<PyTuple>()?;
    if pair.len() != 2 {
        return Err(PyTypeError::new_err("slot requires row and column"));
    }
    Ok(RectRef::slot(
        crate::input::numeric_argument(&pair.get_item(0)?)?,
        crate::input::numeric_argument(&pair.get_item(1)?)?,
    ))
}

#[pymethods]
impl PyPlacement {
    #[new]
    #[pyo3(signature=(asset, *, slot=None, r#box=None, at=None, fit=None, position=None, anchor=None, width=None, height=None, boundary=None, projection_from=None, x_axis=None, y_axis=None, image_rendering=None, cancel=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "independent placement options are public"
    )]
    fn new(
        asset: &Bound<'_, PyAny>,
        slot: Option<&Bound<'_, PyAny>>,
        r#box: Option<&Bound<'_, PyAny>>,
        at: Option<&Bound<'_, PyAny>>,
        fit: Option<&str>,
        position: Option<&Bound<'_, PyAny>>,
        anchor: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] width: Option<f64>,
        #[pyo3(from_py_with=crate::input::numeric_argument)] height: Option<f64>,
        boundary: Option<PyRef<'_, PyBoundaryRef>>,
        projection_from: Option<&Bound<'_, PyAny>>,
        x_axis: Option<&Bound<'_, PyAny>>,
        y_axis: Option<&Bound<'_, PyAny>>,
        image_rendering: Option<&str>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let x_axis = x_axis
            .map(crate::values::numeric::coords::extract_axis_ref)
            .transpose()?;
        let y_axis = y_axis
            .map(crate::values::numeric::coords::extract_axis_ref)
            .transpose()?;
        if [slot.is_some(), r#box.is_some(), at.is_some()]
            .into_iter()
            .filter(|value| *value)
            .count()
            != 1
        {
            return Err(PyTypeError::new_err(
                "placement requires exactly one of slot, box or at",
            ));
        }
        let captured = capture(asset)?;
        let source = match captured.input {
            Input::Native(source) => source,
            Input::Path(path) => {
                load_image_asset(asset.py(), path, operation::options(cancel))?.into()
            }
        };
        let mut native = if let Some(slot) = slot {
            Placement::boxed(source, reserved_reference(slot)?)
        } else if let Some(frame) = r#box {
            Placement::boxed(source, box_target(frame)?)
        } else {
            Placement::at(source, point(at.expect("one target"))?)
        }
        .map_err(crate::native_error)?;
        if let Some(fit) = fit {
            native = native.fit(fit.parse().map_err(crate::native_error)?);
        }
        if let Some(value) = position {
            native = native.position(parse_position(value)?);
        }
        if let Some(value) = anchor {
            native = native.anchor(parse_anchor(value)?);
        }
        if let Some(width) = width {
            native = native.width(width);
        }
        if let Some(height) = height {
            native = native.height(height);
        }
        if let Some(boundary) = boundary {
            native = native.at_boundary(boundary.native.clone());
        }
        if let Some(axis) = x_axis.clone() {
            native = native.x_axis(axis).map_err(crate::native_error)?;
        }
        if let Some(axis) = y_axis.clone() {
            native = native.y_axis(axis).map_err(crate::native_error)?;
        }
        let mut supplier_output = None;
        if let Some(value) = projection_from {
            let (projection, output) = parse_projection_from(value)?;
            native = native.projection_from(projection);
            supplier_output = output;
        }
        if let Some(rendering) = image_rendering {
            native = native.image_rendering(rendering.parse().map_err(crate::native_error)?);
        }
        native.validate().map_err(crate::native_error)?;
        let mut supplier_projection_roots = Vec::new();
        if let Some(output) = supplier_output {
            let identities = native
                .external_projection_transform_ids()
                .map_err(crate::native_error)?;
            let py = asset.py();
            supplier_projection_roots =
                output.borrow(py).projection_roots(py, identities.iter())?;
        }
        Ok(Self {
            native: Some(native),
            roots: captured.roots,
            projection_roots: captured.projection_roots,
            supplier_projection_roots,
        })
    }

    #[staticmethod]
    #[pyo3(signature=(link, *, boundary=None))]
    fn connector(
        py: Python<'_>,
        link: &Bound<'_, PyAny>,
        boundary: Option<PyRef<'_, PyBoundaryRef>>,
    ) -> PyResult<Self> {
        let element = link
            .extract::<PyRef<'_, crate::values::elements::PyElement>>()
            .map_err(|_| PyTypeError::new_err("Placement.connector() expects an Element"))?;
        let (native, roots) = element.snapshot(py)?;
        drop(element);
        let mut native = Placement::connector(native).map_err(crate::native_error)?;
        if let Some(boundary) = boundary {
            native = native.at_boundary(boundary.native.clone());
        }
        native.validate().map_err(crate::native_error)?;
        Ok(Self {
            native: Some(native),
            roots,
            projection_roots: Vec::new(),
            supplier_projection_roots: Vec::new(),
        })
    }

    fn get_connector(
        &self,
        py: Python<'_>,
    ) -> PyResult<Option<crate::values::elements::PyElement>> {
        let native = self.native.as_ref().ok_or_else(cleared_owner)?;
        let Some(link) = native.get_connector() else {
            return Ok(None);
        };
        let roots = clone_roots(py, &self.roots)?;
        Ok(Some(crate::values::elements::PyElement::from_parts(
            link.clone(),
            roots,
        )))
    }

    #[pyo3(signature=(*,cancel=None))]
    fn get_recipe(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let declaration = callbacks::with_operation(
            slf.py(),
            pins,
            None,
            operation::options(cancel),
            move |options| native.get_recipe_with_operation(options),
        )?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[pyo3(signature=(path,*,cancel=None))]
    fn recipe(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let path = path.extract::<PathBuf>()?;
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let declaration = callbacks::with_operation(
            slf.py(),
            pins,
            None,
            operation::options(cancel),
            move |options| native.recipe_with_operation(path, options),
        )?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal needs its owned visit"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in self
            .roots
            .iter()
            .chain(self.projection_roots.iter())
            .chain(self.supplier_projection_roots.iter())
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
                std::mem::take(&mut owner.projection_roots),
                std::mem::take(&mut owner.supplier_projection_roots),
            )
        };
        drop(retired);
        Ok(())
    }
}

fn capture_items(
    items: &Bound<'_, PyAny>,
) -> PyResult<(Vec<Placement>, CallbackRoots, CallbackRoots)> {
    let objects: Vec<Py<PyPlacement>> = callbacks::sequence_with_messages(
        items,
        "composition items require Placement values",
        "composition items require an ordered sequence of Placement values",
    )?;
    let mut placements = Vec::new();
    let mut pins = Vec::new();
    let mut proj_pins = Vec::new();
    placements
        .try_reserve(objects.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for object in objects {
        let (native, roots, proj) = object.try_borrow(items.py())?.snapshot_split(items.py())?;
        append_roots(&mut pins, roots)?;
        append_roots(&mut proj_pins, proj)?;
        placements.push(native);
    }
    Ok((placements, pins, proj_pins))
}

fn append_roots(target: &mut CallbackRoots, mut incoming: CallbackRoots) -> PyResult<()> {
    target
        .try_reserve(incoming.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    target.append(&mut incoming);
    Ok(())
}

#[pyclass(
    name = "CompositionPlan",
    module = "lichtung_plot.composition",
    skip_from_py_object
)]
pub(crate) struct PyCompositionPlan {
    native: Option<CompositionPlan>,
    roots: CallbackRoots,
    projection_roots: CallbackRoots,
}
impl PyCompositionPlan {
    // All sources stay alive for preparation. Only transformations used by the
    // winning base projection may outlive it, with or without a pick index.
    fn prepare<T: Send>(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
        run: fn(&CompositionPlan, &OperationOptions) -> lichtung_plot::Result<T>,
        output: fn(&T) -> &lichtung_plot::Output,
    ) -> PyResult<(T, CallbackRoots)> {
        let py = slf.py();
        let (native, mut pins, proj) = slf.try_borrow()?.snapshot_split(py)?;
        append_roots(&mut pins, clone_roots(py, &proj)?)?;
        let context = ErrorContext::new().with_panel(PanelPath::root());
        let result = callbacks::with_operation(
            py,
            pins,
            Some((slf.as_ptr() as usize, context)),
            operation::options(cancel),
            move |operation| run(&native, operation),
        )?;
        let roots = callbacks::retain_frozen_projection_roots(py, proj, output(&result))?;
        Ok((result, roots))
    }

    pub(crate) fn from_recipe(
        native: CompositionPlan,
        roots: CallbackRoots,
        projection_roots: CallbackRoots,
    ) -> Self {
        Self {
            native: Some(native),
            roots,
            projection_roots,
        }
    }

    fn snapshot(&self, py: Python<'_>) -> PyResult<(CompositionPlan, CallbackRoots)> {
        let (native, mut roots, proj) = self.snapshot_split(py)?;
        append_roots(&mut roots, proj)?;
        Ok((native, roots))
    }

    fn snapshot_split(
        &self,
        py: Python<'_>,
    ) -> PyResult<(CompositionPlan, CallbackRoots, CallbackRoots)> {
        let native = self.native.as_ref().ok_or_else(cleared_owner)?.clone();
        Ok((
            native,
            clone_roots(py, &self.roots)?,
            clone_roots(py, &self.projection_roots)?,
        ))
    }
}

#[pymethods]
impl PyCompositionPlan {
    #[new]
    #[pyo3(signature=(base,items,*,expand_canvas=false,cancel=None))]
    fn new(
        base: &Bound<'_, PyAny>,
        items: &Bound<'_, PyAny>,
        expand_canvas: bool,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let (placements, roots, item_proj) = capture_items(items)?;
        let captured = capture(base)?;
        let mut non_proj = captured.roots;
        append_roots(&mut non_proj, roots)?;
        append_roots(&mut non_proj, item_proj)?;
        let proj = captured.projection_roots;
        let mut op_pins = clone_roots(base.py(), &non_proj)?;
        append_roots(&mut op_pins, clone_roots(base.py(), &proj)?)?;
        let options = ComposeOptions { expand_canvas };
        let native = callbacks::with_operation(
            base.py(),
            op_pins,
            None,
            operation::options(cancel),
            move |operation| match captured.input {
                Input::Native(source) => {
                    CompositionPlan::with_operation(source, placements, options, operation)
                }
                Input::Path(path) => {
                    CompositionPlan::with_operation(path, placements, options, operation)
                }
            },
        )?;
        Ok(Self {
            native: Some(native),
            roots: non_proj,
            projection_roots: proj,
        })
    }

    #[pyo3(signature=(items,*,expand_canvas=false,cancel=None))]
    fn then(
        slf: &Bound<'_, Self>,
        items: &Bound<'_, PyAny>,
        expand_canvas: bool,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let (placements, roots, item_proj) = capture_items(items)?;
        let (native, mut non_proj, proj) = slf.try_borrow()?.snapshot_split(slf.py())?;
        append_roots(&mut non_proj, roots)?;
        append_roots(&mut non_proj, item_proj)?;
        let mut op_pins = clone_roots(slf.py(), &non_proj)?;
        append_roots(&mut op_pins, clone_roots(slf.py(), &proj)?)?;
        let native = callbacks::with_operation(
            slf.py(),
            op_pins,
            None,
            operation::options(cancel),
            move |operation| {
                native.then_with_operation(placements, ComposeOptions { expand_canvas }, operation)
            },
        )?;
        Ok(Self {
            native: Some(native),
            roots: non_proj,
            projection_roots: proj,
        })
    }

    #[pyo3(signature=(*,cancel=None))]
    fn compose(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyComposite> {
        let (composite, roots) = Self::prepare(
            slf,
            cancel,
            CompositionPlan::compose_with_operation,
            Composite::output,
        )?;
        Ok(PyComposite::with_roots(composite, roots))
    }

    #[pyo3(signature=(*,cancel=None))]
    fn render_for_picking(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<PyPickFrame> {
        let (frame, roots) = Self::prepare(
            slf,
            cancel,
            CompositionPlan::render_for_picking_with_operation,
            PickFrame::output,
        )?;
        Ok(PyPickFrame::with_roots(frame, roots))
    }

    #[pyo3(signature=(*,cancel=None))]
    fn get_recipe(
        slf: &Bound<'_, Self>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let declaration = callbacks::with_operation(
            slf.py(),
            pins,
            None,
            operation::options(cancel),
            move |operation| native.get_recipe_with_operation(operation),
        )?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[pyo3(signature=(path,*,cancel=None))]
    fn recipe(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::recipe::PyRecipe> {
        let path = path.extract::<PathBuf>()?;
        let (native, pins) = slf.try_borrow()?.snapshot(slf.py())?;
        let declaration = callbacks::with_operation(
            slf.py(),
            pins,
            None,
            operation::options(cancel),
            move |operation| native.recipe_with_operation(path, operation),
        )?;
        crate::recipe::PyRecipe::extracted(slf.py(), declaration)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal needs its owned visit"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in self.roots.iter().chain(self.projection_roots.iter()) {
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
                std::mem::take(&mut owner.projection_roots),
            )
        };
        drop(retired);
        Ok(())
    }
}
#[pyfunction(name="_compose", signature=(base,items,*,expand_canvas=false,cancel=None))]
fn compose_native(
    base: &Bound<'_, PyAny>,
    items: &Bound<'_, PyAny>,
    expand_canvas: bool,
    cancel: Option<PyRef<'_, PyCancelToken>>,
) -> PyResult<PyComposite> {
    let py = base.py();
    let (placements, roots, item_proj) = capture_items(items)?;
    let captured = capture(base)?;
    let mut pins = captured.roots;
    append_roots(&mut pins, roots)?;
    append_roots(&mut pins, item_proj)?;
    let out_roots = captured.projection_roots;
    append_roots(&mut pins, callbacks::clone_roots(py, &out_roots)?)?;
    let options = ComposeOptions { expand_canvas };
    let native = callbacks::with_operation(
        py,
        pins,
        captured.owner,
        operation::options(cancel),
        move |operation| match captured.input {
            Input::Native(source) => {
                Composite::with_operation(source, placements, options, operation)
            }
            Input::Path(path) => Composite::with_operation(path, placements, options, operation),
        },
    )?;
    let out_roots = callbacks::retain_frozen_projection_roots(py, out_roots, native.output())?;
    Ok(PyComposite::with_roots(native, out_roots))
}

// All receiver forms use the same public argument normalization as compose().
pub(crate) fn compose_receiver(
    base: &Bound<'_, PyAny>,
    asset: &Bound<'_, PyAny>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<Py<PyComposite>> {
    Ok(base
        .py()
        .import("lichtung_plot.composition")?
        .getattr("compose")?
        .call((base, asset), kwargs)?
        .cast_into::<PyComposite>()?
        .unbind())
}

#[pyclass(name = "Composite", module = "lichtung_plot.composition", weakref)]
pub(crate) struct PyComposite {
    pub(crate) native: Composite,
    pub(crate) roots: CallbackRoots,
}

impl PyComposite {
    pub(crate) fn with_roots(native: Composite, roots: CallbackRoots) -> Self {
        Self { native, roots }
    }

    pub(crate) fn component_snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Composite, CallbackRoots)> {
        Ok((
            self.native.clone(),
            callbacks::clone_live_roots(py, &self.roots)?,
        ))
    }
}

#[pymethods]
impl PyComposite {
    #[pyo3(signature = (reference, *, panel = None))]
    fn drawn_element(
        &self,
        reference: &crate::values::data::access::PyElementRef,
        panel: Option<&crate::values::data::access::PyPanelPath>,
    ) -> PyResult<crate::values::object_model::PyDrawnElement> {
        let piece = match panel {
            Some(p) => self.native.drawn_element_in(&p.native, &reference.native),
            None => self.native.drawn_element(&reference.native),
        }
        .map_err(crate::native_error)?;
        Ok(crate::values::object_model::PyDrawnElement { native: piece })
    }

    fn select_drawn(
        &self,
        selector: &crate::values::object_model::PyDrawnSelector,
    ) -> PyResult<crate::values::object_model::PyDrawnElement> {
        let piece = self
            .native
            .select_drawn(&selector.native)
            .map_err(crate::native_error)?;
        Ok(crate::values::object_model::PyDrawnElement { native: piece })
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some(std::mem::take(&mut inner.roots))
        } else {
            None
        };
        drop(dropped);
    }

    /// Save a single PGF picture.
    #[pyo3(signature=(path, **kwargs))]
    fn pgf(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "pgf");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    /// Save a PGF picture and its resources in one ZIP.
    #[pyo3(signature=(path, **kwargs))]
    fn pgf_bundle(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "pgf_bundle");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn ps(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "ps");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn eps(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "eps");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn avif(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "avif");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn pdf(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "pdf");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn gif(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "gif");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn jpeg(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "jpeg");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn webp(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "webp");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn tiff(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "tiff");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, format, **kwargs))]
    fn save_with(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        crate::owner::publication::save_with(slf.as_any(), path, format, kwargs)
    }

    /// Return the static image selected by the notebook's MIME filters.
    #[pyo3(signature=(include=None,exclude=None))]
    fn _repr_mimebundle_<'py>(
        slf: &Bound<'py, Self>,
        include: Option<&Bound<'py, PyAny>>,
        exclude: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        slf.py()
            .import("lichtung_plot._display")?
            .call_method1("mime_bundle", (slf, include, exclude))
    }

    #[pyo3(signature=(format, **kwargs))]
    fn encode<'py>(
        slf: &Bound<'py, Self>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<Bound<'py, pyo3::types::PyBytes>> {
        crate::owner::publication::encode(slf.as_any(), format, kwargs)
    }

    #[pyo3(signature=(writer, format, **kwargs))]
    fn write_to(
        slf: &Bound<'_, Self>,
        writer: &Bound<'_, PyAny>,
        format: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        crate::owner::publication::write_to(slf.as_any(), writer, format, kwargs)
    }

    #[pyo3(signature=(device,*,cancel=None))]
    fn draw_to(
        slf: &Bound<'_, Self>,
        device: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, crate::operation::PyCancelToken>>,
    ) -> PyResult<PyOutput> {
        crate::owner::publication::draw_to(slf.as_any(), device, cancel)
    }

    #[pyo3(signature=(**kwargs))]
    fn pixels(
        slf: &Bound<'_, Self>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<crate::output::pixels::PyPixelBuffer> {
        crate::owner::publication::pixels(slf.as_any(), kwargs)
    }

    #[pyo3(signature=(dst, **kwargs))]
    fn pixels_into(
        slf: &Bound<'_, Self>,
        dst: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<()> {
        crate::owner::publication::pixels_into(slf.as_any(), dst, kwargs)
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
    fn base_origin_in_output(&self) -> (f64, f64) {
        self.native.base_origin_in_output()
    }
    #[getter]
    fn output(&self, py: Python<'_>) -> PyResult<PyOutput> {
        let roots = callbacks::clone_roots(py, &self.roots)?;
        Ok(PyOutput::with_roots(self.native.output().clone(), roots))
    }

    fn layout_report(&self) -> PyResult<PyLayoutReport> {
        Ok(PyLayoutReport {
            native: self
                .native
                .layout_report()
                .map_err(crate::native_error)?
                .clone(),
        })
    }

    #[pyo3(signature=(asset, **kwargs))]
    fn compose(
        slf: &Bound<'_, Self>,
        asset: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<Self>> {
        compose_receiver(slf.as_any(), asset, kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn svg(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "svg");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
    }

    #[pyo3(signature=(path, **kwargs))]
    fn svgz(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyOutput> {
        let format = pyo3::types::PyString::new(slf.py(), "svgz");
        crate::owner::publication::save_with(slf.as_any(), path, format.as_any(), kwargs)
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
        crate::owner::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                png_format(dpi, width, height, scale, compression)?,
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
        crate::owner::publication::save_format(
            slf.as_any(),
            path,
            crate::output::region::format_frame(
                Format::png().sizing(PngSizing::Source),
                region,
                pad,
                transparent,
                matte,
            )?,
            operation::options(cancel),
        )
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPlacement>()?;
    module.add_class::<PyCompositionPlan>()?;
    module.add_class::<PyComposite>()?;
    module.add_function(wrap_pyfunction!(compose_native, module)?)
}
