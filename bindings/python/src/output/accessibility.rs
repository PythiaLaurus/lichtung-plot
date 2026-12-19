//! Immutable views into the native report, independent of the Python output.
use crate::values::{
    data::access::{layer_slot_object, PyGroupKey, PyPanelPath},
    layout_report::PyPaintBatchRef,
    numeric::coords::{PyAxisRef, PyScaleRef},
};
use lichtung_plot::output::{
    self as native, AccessibilityIssue as Issue, AccessibilityRole as Role,
    AccessibilityStatistic as Statistic,
};
use pyo3::{prelude::*, types::PyTuple};

#[pyclass(module = "lichtung_plot.output", frozen)]
pub(super) struct AccessibilityReport(pub(super) native::AccessibilityReport);

#[pymethods]
impl AccessibilityReport {
    #[getter]
    fn root(&self) -> AccessibilityNode {
        AccessibilityNode::new(&self.0, self.0.root())
    }

    #[getter]
    fn nodes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.0
                .nodes()
                .iter()
                .map(|node| AccessibilityNode::new(&self.0, node)),
        )
    }

    fn node(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Option<AccessibilityNode> {
        self.0
            .node(index)
            .map(|node| AccessibilityNode::new(&self.0, node))
    }

    fn cell_headers<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.0.cell_headers(index).collect::<Vec<_>>())
    }

    #[getter]
    fn has_text(&self) -> bool {
        self.0.has_text()
    }
}

#[pyclass(module = "lichtung_plot.output", frozen)]
struct AccessibilityNode {
    report: native::AccessibilityReport,
    index: usize,
}

impl AccessibilityNode {
    fn new(report: &native::AccessibilityReport, node: &native::AccessibilityNode) -> Self {
        Self {
            report: report.clone(),
            index: node.index(),
        }
    }

    fn native(&self) -> &native::AccessibilityNode {
        &self.report.nodes()[self.index]
    }
}

#[pymethods]
impl AccessibilityNode {
    #[getter]
    fn index(&self) -> usize {
        self.index
    }

    #[getter]
    fn children<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native().children())
    }

    #[getter]
    fn role(&self) -> &'static str {
        match self.native().role() {
            Role::Figure => "figure",
            Role::Panel => "panel",
            Role::Heading => "heading",
            Role::Subtitle => "subtitle",
            Role::Caption => "caption",
            Role::Header => "header",
            Role::Axis => "axis",
            Role::AxisTitle => "axis_title",
            Role::Tick => "tick",
            Role::Guide => "guide",
            Role::GuideTitle => "guide_title",
            Role::GuideEntry => "guide_entry",
            Role::Explanation => "explanation",
            Role::Series => "series",
            Role::Overlay => "overlay",
            Role::Annotation => "annotation",
            Role::Text => "text",
            Role::Image => "image",
            Role::Table => "table",
            Role::ColumnHeader => "column_header",
            Role::RowHeader => "row_header",
            Role::Cell => "cell",
            _ => "unknown",
        }
    }

    #[getter]
    fn issue(&self) -> Option<&'static str> {
        self.native().issue().map(|issue| match issue {
            Issue::UnlabelledImage => "unlabelled_image",
            Issue::UnlabelledFormula => "unlabelled_formula",
            Issue::EmptyDescription => "empty_description",
            _ => "unknown",
        })
    }

    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native().panel().clone(),
        }
    }

    #[getter]
    fn layer(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native()
            .layer()
            .map(|slot| layer_slot_object(py, slot))
            .transpose()
    }

    #[getter]
    fn parent(&self) -> Option<usize> {
        self.native().parent()
    }

    #[getter]
    fn batch(&self) -> Option<PyPaintBatchRef> {
        self.native()
            .batch()
            .cloned()
            .map(|native| PyPaintBatchRef { native })
    }

    #[getter]
    fn axis(&self) -> Option<PyAxisRef> {
        self.native()
            .axis()
            .cloned()
            .map(|native| PyAxisRef { native })
    }

    #[getter]
    fn guide_section(&self) -> Option<usize> {
        self.native().guide_section()
    }

    #[getter]
    fn scale(&self) -> Option<PyScaleRef> {
        self.native()
            .scale()
            .cloned()
            .map(|native| PyScaleRef { native })
    }

    #[getter]
    fn label(&self) -> Option<&str> {
        self.native().label()
    }

    #[getter]
    fn alt_text(&self) -> Option<&str> {
        self.native().alt_text()
    }

    #[getter]
    fn placement(&self) -> Option<usize> {
        self.native().placement()
    }

    #[getter]
    fn omitted_markers(&self) -> usize {
        self.native().omitted_markers()
    }

    #[getter]
    fn row(&self) -> Option<usize> {
        self.native().row()
    }

    #[getter]
    fn column(&self) -> Option<usize> {
        self.native().column()
    }

    #[getter]
    fn summaries<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native()
                .summaries()
                .iter()
                .cloned()
                .map(AccessibilitySummary),
        )
    }

    #[getter]
    fn span(&self) -> (usize, usize) {
        self.native().span().into()
    }
}

#[pyclass(module = "lichtung_plot.output", frozen)]
struct AccessibilitySummary(native::AccessibilitySummary);

#[pymethods]
impl AccessibilitySummary {
    #[getter]
    fn statistic(&self) -> &'static str {
        match self.0.statistic() {
            Statistic::Histogram(_) => "histogram",
            Statistic::Density => "density",
            Statistic::ProbabilityPlot => "probability_plot",
            Statistic::Fit => "fit",
            Statistic::Stat => "stat",
            Statistic::Box => "box",
            Statistic::Profiles => "profiles",
            Statistic::Raincloud => "raincloud",
            _ => "unknown",
        }
    }

    #[getter]
    fn bin_stat(&self) -> Option<&'static str> {
        match self.0.statistic() {
            Statistic::Histogram(stat) => Some(stat.name()),
            _ => None,
        }
    }

    #[getter]
    fn result(&self) -> usize {
        self.0.result()
    }

    #[getter]
    fn domain(&self) -> usize {
        self.0.domain()
    }

    #[getter]
    fn shape<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.0.shape())
    }

    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.0.group().cloned().map(|native| PyGroupKey { native })
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<AccessibilityReport>()?;
    module.add_class::<AccessibilityNode>()?;
    module.add_class::<AccessibilitySummary>()
}
