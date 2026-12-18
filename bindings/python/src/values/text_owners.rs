//! Reusable native declarations also accepted by the corresponding owners.

use lichtung_plot::{
    elements::{PlotTextAnnotation, ViewTarget},
    layout::{PanelSelection, TextPanel},
    plots::{HeatmapNullRowAnnotation, WaterfallLabels},
};
use pyo3::prelude::*;

use super::{text::text_value, PyText, PyTextPosition};
use crate::native_error;

macro_rules! declaration {
    ($class:ident, $name:literal, $module:literal, $native:ty) => {
        #[pyclass(name=$name, module=$module, frozen, eq, skip_from_py_object)]
        #[derive(Clone, PartialEq, Eq)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}

declaration!(PyTextPanel, "TextPanel", "lichtung_plot.layout", TextPanel);
#[derive(Clone, PartialEq, Eq)]
enum PyTextAnnotationTarget {
    Fixed(ViewTarget),
    Selection(PanelSelection),
}

#[pyclass(
    name = "PlotTextAnnotation",
    module = "lichtung_plot.elements",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPlotTextAnnotation {
    pub(crate) native: PlotTextAnnotation,
    target: Option<PyTextAnnotationTarget>,
}

declaration!(
    PyHeatmapNullRowAnnotation,
    "HeatmapNullRowAnnotation",
    "lichtung_plot.plots",
    HeatmapNullRowAnnotation
);
declaration!(
    PyWaterfallLabels,
    "WaterfallLabels",
    "lichtung_plot.plots",
    WaterfallLabels
);

#[pymethods]
impl PyTextPanel {
    #[new]
    fn new(title: &Bound<'_, PyAny>, body: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: TextPanel::new(text_value(title)?, text_value(body)?).map_err(native_error)?,
        })
    }

    fn get_title(&self) -> PyText {
        self.native.get_title().into()
    }
    fn get_body(&self) -> PyText {
        self.native.get_body().into()
    }
}

#[pymethods]
impl PyPlotTextAnnotation {
    #[new]
    #[pyo3(signature = (position, text, *, facet=None, target=None))]
    fn new(
        position: &PyTextPosition,
        text: &Bound<'_, PyAny>,
        facet: Option<&Bound<'_, PyAny>>,
        target: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let native = PlotTextAnnotation::at(position.native.clone(), text_value(text)?)
            .map_err(native_error)?;
        let mut annotation = Self {
            native,
            target: None,
        };
        if let Some(target) = target {
            if let Ok(selected) =
                target.extract::<PyRef<'_, crate::values::data::access::PyPanelSelection>>()
            {
                if facet.is_some() {
                    return Err(pyo3::exceptions::PyValueError::new_err(
                        "specify at most one of facet= or target=",
                    ));
                }
                annotation.target =
                    Some(PyTextAnnotationTarget::Selection(selected.native.clone()));
                return Ok(annotation);
            }
        }
        if let Some(destination) = crate::values::object_model::extract_view_target(facet, target)?
        {
            annotation.target = Some(PyTextAnnotationTarget::Fixed(destination));
        }
        Ok(annotation)
    }

    fn _as_panel_tag(&self) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().into_panel_tag().map_err(native_error)?,
            target: self.target.clone(),
        })
    }

    #[getter]
    fn position(&self) -> PyTextPosition {
        PyTextPosition {
            native: self.native.position().clone(),
        }
    }
    fn get_text(&self) -> PyText {
        self.native.get_text().into()
    }
    fn get_target(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match &self.target {
            Some(PyTextAnnotationTarget::Selection(selection)) => Ok(Some(
                Py::new(
                    py,
                    crate::values::data::access::PyPanelSelection {
                        native: selection.clone(),
                    },
                )?
                .into_any(),
            )),
            Some(PyTextAnnotationTarget::Fixed(target)) => {
                crate::values::object_model::optional_view_target_object(
                    py,
                    Some(target),
                    "annotation",
                )
            }
            None => Ok(None),
        }
    }
    fn facet(&self, cell: &Bound<'_, PyAny>) -> PyResult<Self> {
        let destination = crate::values::object_model::extract_view_target(Some(cell), None)?
            .expect("facet supplies a destination");
        Ok(Self {
            native: self.native.clone(),
            target: Some(PyTextAnnotationTarget::Fixed(destination)),
        })
    }
    fn target(&self, target: &Bound<'_, PyAny>) -> PyResult<Self> {
        if let Ok(selection) =
            target.extract::<PyRef<'_, crate::values::data::access::PyPanelSelection>>()
        {
            return Ok(Self {
                native: self.native.clone(),
                target: Some(PyTextAnnotationTarget::Selection(selection.native.clone())),
            });
        }
        let destination = crate::values::object_model::extract_view_target(None, Some(target))?
            .expect("target supplies a destination");
        Ok(Self {
            native: self.native.clone(),
            target: Some(PyTextAnnotationTarget::Fixed(destination)),
        })
    }
}

impl PyPlotTextAnnotation {
    pub(crate) fn resolve_native<F>(&self, resolve: F) -> PyResult<PlotTextAnnotation>
    where
        F: FnOnce(&PanelSelection) -> PyResult<ViewTarget>,
    {
        match &self.target {
            Some(PyTextAnnotationTarget::Fixed(target)) => {
                Ok(self.native.clone().target(target.clone()))
            }
            Some(PyTextAnnotationTarget::Selection(selection)) => {
                Ok(self.native.clone().target(resolve(selection)?))
            }
            None => Ok(self.native.clone()),
        }
    }
}

#[pymethods]
impl PyHeatmapNullRowAnnotation {
    #[new]
    fn new(row_label: String, text: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: HeatmapNullRowAnnotation::new(row_label, text_value(text)?)
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn row_label(&self) -> &str {
        self.native.row_label()
    }
    fn get_text(&self) -> PyText {
        self.native.get_text().into()
    }
}

#[pymethods]
impl PyWaterfallLabels {
    #[new]
    fn new(base: &Bound<'_, PyAny>, terminal: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: WaterfallLabels::new(text_value(base)?, text_value(terminal)?)
                .map_err(native_error)?,
        })
    }

    fn get_base(&self) -> PyText {
        self.native.get_base().into()
    }
    fn get_terminal(&self) -> PyText {
        self.native.get_terminal().into()
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyTextPanel>()?;
    module.add_class::<PyPlotTextAnnotation>()?;
    module.add_class::<PyHeatmapNullRowAnnotation>()?;
    module.add_class::<PyWaterfallLabels>()
}
