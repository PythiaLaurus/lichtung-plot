//! Typed owning scientific results; all field values are the actual native payloads.

use lichtung_plot::{
    plots::{
        CalendarMonthBorder, CalendarResult, CalendarYearBounds, DensityResult, DotplotResult,
        EcdfResult, HistogramResult, ProbabilityPlotResult, QuantileDotResult,
    },
    stats::{
        BinField, CountPointsField, DensityField, EcdfField, Fit, FitCoefficients, FitDiagnostics,
        FitField, FitGroupResult, FitObservationRows, FitParameters, FitPredictionRows,
        FitResponse, FitResult, IntervalField, PercentileField, RankField, RenderWithResults,
        ScientificResult, ScientificResultEntry, StatField, StatFieldInfo, StatResult,
        SummaryField, WaterfallField,
    },
};
use pyo3::{exceptions::PyTypeError, prelude::*, types::PyTuple};

use super::data::{
    access::PyAxisValues, access::PyLabeledMatrix, date_object, key_object, PyBooleanValues,
    PyBounds, PyIntegerValues, PyNumericValues, PyRawKeyValues, PyTimeZone,
};
use super::{
    data::{
        access::{
            member_address, payload_object, PyDataDomainInfo, PyDataDomainRef, PyElementRef,
            PyGroupKey, PyPanelPath, PySourceMembers,
        },
        enum_member, enum_value, integer_object,
    },
    units::PyUnit,
    PyHistogramGeometry, PyRaincloudGeometry,
};
use crate::{native_error, output::PyOutput};

pub(crate) mod function;
pub(crate) mod interval;

const STATS: &str = "lichtung_plot.stats";

macro_rules! record {
    ($class:ident, $name:literal, $module:literal, $native:ty) => {
        #[pyclass(name = $name, module = $module, frozen, skip_from_py_object)]
        #[derive(Clone)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}

#[pyclass(name = "RenderWithResults", module = "lichtung_plot.stats", weakref)]
pub(crate) struct PyRenderWithResults {
    pub(crate) native: RenderWithResults,
    pub(crate) roots: crate::callbacks::CallbackRoots,
}

impl PyRenderWithResults {
    pub(crate) fn with_roots(
        native: RenderWithResults,
        roots: crate::callbacks::CallbackRoots,
    ) -> Self {
        Self { native, roots }
    }
}
record!(
    PyScientificResultEntry,
    "ScientificResultEntry",
    "lichtung_plot.stats",
    ScientificResultEntry
);
record!(
    PyStatResult,
    "StatResult",
    "lichtung_plot.stats",
    StatResult
);
#[pyclass(name = "StatFieldInfo", module = "lichtung_plot.stats", frozen)]
struct PyStatFieldInfo {
    key_fields: Vec<StatField>,
    nullable: Option<bool>,
    field: StatField,
    unit: Option<lichtung_plot::units::Unit>,
    value_type: lichtung_plot::data::DataValueType,
    domain: Option<lichtung_plot::data::DataDomainRef>,
}

impl PyStatFieldInfo {
    fn declared<D>(native: &StatFieldInfo<D>) -> Self {
        Self {
            key_fields: native.key_fields().to_vec(),
            nullable: native.nullable(),
            field: native.field(),
            unit: native.get_unit().cloned(),
            value_type: native.value_type(),
            domain: None,
        }
    }
    fn actual(native: &StatFieldInfo) -> Self {
        Self {
            domain: Some(native.domain().clone()),
            ..Self::declared(native)
        }
    }
}
record!(
    PyHistogramResult,
    "HistogramResult",
    "lichtung_plot.plots",
    HistogramResult
);
record!(
    PyIndicatorResult,
    "IndicatorResult",
    "lichtung_plot.plots",
    lichtung_plot::IndicatorResult
);

fn indicator_reduction(
    py: Python<'_>,
    reduction: Option<&lichtung_plot::IndicatorReduction>,
) -> Py<PyAny> {
    use lichtung_plot::{stats::Summary, IndicatorReduction as R};
    let name = match reduction {
        None => return py.None(),
        Some(R::LastValid) => "last_valid",
        Some(R::Summary(Summary::Sum)) => "sum",
        Some(R::Summary(Summary::Mean)) => "mean",
        Some(R::Summary(Summary::Median)) => "median",
        Some(R::Summary(Summary::Function(_))) => "function",
        Some(R::Summary(Summary::Quantile(q))) => {
            return pyo3::types::PyFloat::new(py, *q).into_any().unbind()
        }
    };
    pyo3::types::PyString::new(py, name).into_any().unbind()
}

#[pymethods]
impl PyIndicatorResult {
    #[getter]
    fn value(&self) -> Option<f64> {
        self.native.value()
    }
    #[getter]
    fn exact_value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .exact_value()
            .map(|i| integer_object(py, i))
            .transpose()
    }
    #[getter]
    fn value_unit(&self) -> Option<PyUnit> {
        self.native.value_unit().map(Into::into)
    }
    #[getter]
    fn reference(&self) -> Option<f64> {
        self.native.reference()
    }
    #[getter]
    fn exact_reference(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .exact_reference()
            .map(|i| integer_object(py, i))
            .transpose()
    }
    #[getter]
    fn reference_unit(&self) -> Option<PyUnit> {
        self.native.reference_unit().map(Into::into)
    }
    #[getter]
    fn delta(&self) -> Option<f64> {
        self.native.delta()
    }
    #[getter]
    fn exact_delta(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .exact_delta()
            .map(|i| integer_object(py, i))
            .transpose()
    }
    #[getter]
    fn delta_unit(&self) -> Option<PyUnit> {
        self.native.delta_unit().map(Into::into)
    }
    #[getter]
    fn source_value(&self) -> Option<f64> {
        self.native.source_value()
    }
    #[getter]
    fn source_exact_value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .source_exact_value()
            .map(|i| integer_object(py, i))
            .transpose()
    }
    #[getter]
    fn source_value_unit(&self) -> Option<PyUnit> {
        self.native.source_value_unit().map(Into::into)
    }
    #[getter]
    fn source_reference(&self) -> Option<f64> {
        self.native.source_reference()
    }
    #[getter]
    fn source_exact_reference(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .source_exact_reference()
            .map(|i| integer_object(py, i))
            .transpose()
    }
    #[getter]
    fn source_reference_unit(&self) -> Option<PyUnit> {
        self.native.source_reference_unit().map(Into::into)
    }
    #[getter]
    fn value_members(&self) -> Option<PySourceMembers> {
        self.native
            .value_members()
            .cloned()
            .map(|native| PySourceMembers { native })
    }
    #[getter]
    fn reference_members(&self) -> Option<PySourceMembers> {
        self.native
            .reference_members()
            .cloned()
            .map(|native| PySourceMembers { native })
    }
    #[getter]
    fn delta_members(&self) -> Option<PySourceMembers> {
        self.native
            .delta_members()
            .cloned()
            .map(|native| PySourceMembers { native })
    }
    #[getter]
    fn value_reduction(&self, py: Python<'_>) -> Py<PyAny> {
        indicator_reduction(py, self.native.value_reduction())
    }
    #[getter]
    fn reference_reduction(&self, py: Python<'_>) -> Py<PyAny> {
        indicator_reduction(py, self.native.reference_reduction())
    }
    #[getter]
    fn value_label(&self) -> Option<&str> {
        self.native.value_label()
    }
    #[getter]
    fn delta_label(&self) -> Option<&str> {
        self.native.delta_label()
    }
    #[getter]
    fn unavailable_reason(&self) -> Option<&str> {
        self.native.unavailable_reason()
    }
    #[getter]
    fn reference_was_omitted(&self) -> bool {
        self.native.reference_was_omitted()
    }
    #[getter]
    fn supplied_delta(&self) -> bool {
        self.native.supplied_delta()
    }
    #[getter]
    fn delta_kind(&self) -> Option<&'static str> {
        self.native.delta_kind().map(lichtung_plot::Delta::as_str)
    }
    #[getter]
    fn delta_status(&self) -> &'static str {
        self.native.delta_status().as_str()
    }
}
record!(
    PyWaffleResult,
    "WaffleResult",
    "lichtung_plot.plots",
    lichtung_plot::plots::WaffleResult
);
record!(
    PyWaffleCell,
    "WaffleCell",
    "lichtung_plot.plots",
    lichtung_plot::plots::WaffleCell
);
record!(
    PyDotplotResult,
    "DotplotResult",
    "lichtung_plot.plots",
    DotplotResult
);
record!(
    PyQuantileDotResult,
    "QuantileDotResult",
    "lichtung_plot.plots",
    QuantileDotResult
);

record!(
    PyBoxSummary,
    "BoxSummary",
    "lichtung_plot.plots",
    lichtung_plot::plots::BoxSummary
);
record!(
    PyLetterLevel,
    "LetterLevel",
    "lichtung_plot.plots",
    lichtung_plot::plots::LetterLevel
);
record!(
    PyLetterValueCenters,
    "LetterValueCenters",
    "lichtung_plot.plots",
    lichtung_plot::plots::LetterValueCenters
);
record!(
    PyLetterValueLayers,
    "LetterValueLayers",
    "lichtung_plot.plots",
    lichtung_plot::plots::LetterValueLayers
);
record!(
    PyLetterValues,
    "LetterValues",
    "lichtung_plot.plots",
    lichtung_plot::plots::LetterValues
);
record!(
    PyDensityProfiles,
    "DensityProfiles",
    "lichtung_plot.plots",
    lichtung_plot::plots::DensityProfiles
);
record!(
    PyProfileCounts,
    "ProfileCounts",
    "lichtung_plot.plots",
    lichtung_plot::plots::ProfileCounts
);
record!(
    PyProfileMeans,
    "ProfileMeans",
    "lichtung_plot.plots",
    lichtung_plot::plots::ProfileMeans
);
record!(
    PyProfileExtrema,
    "ProfileExtrema",
    "lichtung_plot.plots",
    lichtung_plot::plots::ProfileExtrema
);
record!(
    PyProfileQuantiles,
    "ProfileQuantiles",
    "lichtung_plot.plots",
    lichtung_plot::plots::ProfileQuantiles
);
record!(
    PyGroupedObservations,
    "GroupedObservations",
    "lichtung_plot.data",
    lichtung_plot::data::GroupedObservations
);

macro_rules! grouped_result {
    ($class:ident, $($method:ident => $type:ident),*; $($other:item)*) => {
        #[pymethods]
        impl $class {
            #[getter]
            fn groups(&self) -> super::data::access::PyGroupKeys {
                super::data::access::PyGroupKeys { native: self.native.groups().clone() }
            }
            $(
                #[getter]
                fn $method(&self) -> $type {
                    $type { native: self.native.$method().clone() }
                }
            )*
            $($other)*

            fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
                domains_object(py, self.native.domains())
            }

            #[pyo3(signature = (at, *, domain=None))]
            fn members(&self, at: &Bound<'_, PyAny>, domain: Option<&PyDataDomainRef>) -> PyResult<Option<PySourceMembers>> {
                let address = member_address(at, self.native.domains(), domain)?;
                let members = match domain {
                    Some(domain) => self.native.members_in(&domain.native, address),
                    None => self.native.members(address),
                };
                Ok(members.map_err(native_error)?.map(|native| PySourceMembers { native }))
            }
        }
    };
}

fn py_box_group_keys(
    category: &Bound<'_, PyAny>,
    series: Option<&Bound<'_, PyAny>>,
    facet_row: Option<&Bound<'_, PyAny>>,
    facet_column: Option<&Bound<'_, PyAny>>,
) -> PyResult<lichtung_plot::data::GroupKeys> {
    let has_extra = series.is_some() || facet_row.is_some() || facet_column.is_some();
    if let Ok(keys) = category.cast::<super::data::access::PyGroupKeys>() {
        if has_extra {
            return Err(PyTypeError::new_err(
                "pass either GroupKeys or (category, series, facet_row, facet_column), not both",
            ));
        }
        return Ok(keys.get().native.clone());
    }
    let cat = crate::input::direct_profile_axis(category, "category")?;
    let cat_dim = lichtung_plot::data::GroupDimensionRef::Named(lichtung_plot::data::RawKey::from(
        cat.name(),
    ));
    let mut dims = vec![cat_dim];
    let mut cols = vec![cat];
    for (opt, role, label) in [
        (
            series,
            lichtung_plot::data::GroupDimension::Series,
            "series",
        ),
        (
            facet_row,
            lichtung_plot::data::GroupDimension::FacetRow,
            "facet_row",
        ),
        (
            facet_column,
            lichtung_plot::data::GroupDimension::FacetColumn,
            "facet_column",
        ),
    ] {
        if let Some(arg) = opt.filter(|a| !a.is_none()) {
            let col = crate::input::direct_group_axis(arg, label)?;
            dims.push(role.into());
            cols.push(col);
        }
    }
    lichtung_plot::data::GroupKeys::new(dims, cols).map_err(native_error)
}

fn py_profile_group_keys(
    category: &Bound<'_, PyAny>,
    series: Option<&Bound<'_, PyAny>>,
) -> PyResult<lichtung_plot::data::GroupKeys> {
    if let Ok(keys) = category.cast::<super::data::access::PyGroupKeys>() {
        if series.is_some() {
            return Err(PyTypeError::new_err(
                "pass either GroupKeys or (category, series), not both",
            ));
        }
        return Ok(keys.get().native.clone());
    }
    let cat = crate::input::direct_profile_axis(category, "category")?;
    let cat_dim = lichtung_plot::data::GroupDimensionRef::Named(lichtung_plot::data::RawKey::from(
        cat.name(),
    ));
    let mut dims = vec![cat_dim];
    let mut cols = vec![cat];
    if let Some(s) = series.filter(|s| !s.is_none()) {
        let ser = crate::input::direct_group_axis(s, "series")?;
        dims.push(lichtung_plot::data::GroupDimension::Series.into());
        cols.push(ser);
    }
    lichtung_plot::data::GroupKeys::new(dims, cols).map_err(native_error)
}

fn py_profile_numeric(
    value: &Bound<'_, PyAny>,
    role: &'static str,
) -> PyResult<lichtung_plot::NumericValues> {
    crate::input::direct_profile_numeric(value, role)
}

fn py_extract_integers(
    value: &Bound<'_, PyAny>,
    role: &str,
) -> PyResult<lichtung_plot::data::IntegerValues> {
    if let Ok(iv) = value.cast::<PyIntegerValues>() {
        return Ok(iv.get().native.clone());
    }
    let mut items = Vec::new();
    for entry in value.try_iter()? {
        let entry = entry?;
        if entry.is_none() {
            items.push(None);
        } else {
            let n: i64 = entry.extract()?;
            items.push(Some(lichtung_plot::data::ExactInteger::from(n)));
        }
    }
    lichtung_plot::data::IntegerValues::nullable(role, items).map_err(native_error)
}

grouped_result!(PyBoxSummary,
    category => PyAxisValues,
    q1 => PyNumericValues, median => PyNumericValues, q3 => PyNumericValues,
    low => PyNumericValues, high => PyNumericValues;
    #[new]
    #[expect(clippy::too_many_arguments, reason = "mirrors BoxSummary required columns and optional grouping dimensions")]
    #[pyo3(signature = (category, q1, median, q3, low, high, *, series=None, facet_row=None, facet_column=None))]
    fn py_new(
        category: &Bound<'_, PyAny>,
        q1: &Bound<'_, PyAny>,
        median: &Bound<'_, PyAny>,
        q3: &Bound<'_, PyAny>,
        low: &Bound<'_, PyAny>,
        high: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
        facet_row: Option<&Bound<'_, PyAny>>,
        facet_column: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let groups = py_box_group_keys(category, series, facet_row, facet_column)?;
        let q1 = py_profile_numeric(q1, "q1")?;
        let median = py_profile_numeric(median, "median")?;
        let q3 = py_profile_numeric(q3, "q3")?;
        let low = py_profile_numeric(low, "low")?;
        let high = py_profile_numeric(high, "high")?;
        let native =
            lichtung_plot::plots::BoxSummary::from_groups(groups, q1, median, q3, low, high)
                .map_err(native_error)?;
        Ok(Self { native })
    }

    #[staticmethod]
    #[expect(clippy::too_many_arguments, reason = "mirrors BoxSummary required columns and optional grouping dimensions")]
    #[pyo3(signature = (category, q1, median, q3, low, high, *, series=None, facet_row=None, facet_column=None))]
    fn new(
        category: &Bound<'_, PyAny>,
        q1: &Bound<'_, PyAny>,
        median: &Bound<'_, PyAny>,
        q3: &Bound<'_, PyAny>,
        low: &Bound<'_, PyAny>,
        high: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
        facet_row: Option<&Bound<'_, PyAny>>,
        facet_column: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        Self::py_new(
            category,
            q1,
            median,
            q3,
            low,
            high,
            series,
            facet_row,
            facet_column,
        )
    }

    fn means(&self, means: &Bound<'_, PyAny>) -> PyResult<Self> {
        let m = py_profile_numeric(means, "means")?;
        let native = self.native.means(m).map_err(native_error)?;
        Ok(Self { native })
    }

    fn notches(&self, lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>) -> PyResult<Self> {
        let lo = py_profile_numeric(lower, "lower")?;
        let hi = py_profile_numeric(upper, "upper")?;
        let native = self.native.notches(lo, hi).map_err(native_error)?;
        Ok(Self { native })
    }

    fn fences(&self, lower: &Bound<'_, PyAny>, upper: &Bound<'_, PyAny>) -> PyResult<Self> {
        let lo = py_profile_numeric(lower, "lower")?;
        let hi = py_profile_numeric(upper, "upper")?;
        let native = self.native.fences(lo, hi).map_err(native_error)?;
        Ok(Self { native })
    }

    #[pyo3(signature = (category, values, *, series=None, facet_row=None, facet_column=None, source_rows=None))]
    fn outliers(
        &self,
        category: &Bound<'_, PyAny>,
        values: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
        facet_row: Option<&Bound<'_, PyAny>>,
        facet_column: Option<&Bound<'_, PyAny>>,
        source_rows: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let keys = py_box_group_keys(category, series, facet_row, facet_column)?;
        let vals = py_profile_numeric(values, "values")?;
        let ids = source_rows.map(crate::input::independent_rows).transpose()?;
        let native = self.native.outliers_with_source_rows(keys, vals, ids).map_err(native_error)?;
        Ok(Self { native })
    }

    fn get_means(&self) -> Option<PyNumericValues> {
        self.native
            .get_means()
            .cloned()
            .map(|native| PyNumericValues { native })
    }

    fn get_notches(&self) -> Option<PyBounds> {
        self.native
            .get_notches()
            .cloned()
            .map(|native| PyBounds { native })
    }

    fn get_fences(&self) -> Option<PyBounds> {
        self.native
            .get_fences()
            .cloned()
            .map(|native| PyBounds { native })
    }

    fn get_outliers(&self) -> Option<PyGroupedObservations> {
        self.native
            .get_outliers()
            .cloned()
            .map(|native| PyGroupedObservations { native })
    }

    fn get_far_outliers(&self) -> Option<PyGroupedObservations> {
        self.native
            .get_far_outliers()
            .cloned()
            .map(|native| PyGroupedObservations { native })
    }
);

pub(crate) fn py_extract_letter_levels(
    levels: &Bound<'_, PyAny>,
) -> PyResult<Vec<lichtung_plot::plots::LetterLevel>> {
    let mut out = Vec::new();
    for item in levels.try_iter()? {
        let item = item?;
        if let Ok(lv) = item.cast::<PyLetterLevel>() {
            out.push(lv.get().native.clone());
        } else {
            let pair: (f64, f64) = item.extract().map_err(|_| {
                PyTypeError::new_err(
                    "letter levels must be LetterLevel instances or (lower, upper) probability pairs",
                )
            })?;
            out.push(
                lichtung_plot::plots::LetterLevel::probabilities(pair.0, pair.1)
                    .map_err(native_error)?,
            );
        }
    }
    Ok(out)
}

#[pymethods]
impl PyLetterLevel {
    #[new]
    #[pyo3(signature = (lower, upper, *, key=None))]
    fn py_new(lower: f64, upper: f64, key: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let native = if let Some(k) = key.filter(|k| !k.is_none()) {
            let raw = super::data::capture_key(k)?;
            lichtung_plot::plots::LetterLevel::keyed(raw, lower, upper).map_err(native_error)?
        } else {
            lichtung_plot::plots::LetterLevel::probabilities(lower, upper).map_err(native_error)?
        };
        Ok(Self { native })
    }

    #[staticmethod]
    fn probabilities(lower: f64, upper: f64) -> PyResult<Self> {
        let native =
            lichtung_plot::plots::LetterLevel::probabilities(lower, upper).map_err(native_error)?;
        Ok(Self { native })
    }

    #[staticmethod]
    fn keyed(key: &Bound<'_, PyAny>, lower: f64, upper: f64) -> PyResult<Self> {
        let raw = super::data::capture_key(key)?;
        let native =
            lichtung_plot::plots::LetterLevel::keyed(raw, lower, upper).map_err(native_error)?;
        Ok(Self { native })
    }

    #[getter]
    fn key(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        super::data::key_object(py, self.native.key())
    }

    #[getter]
    fn lower_probability(&self) -> f64 {
        self.native.lower_probability()
    }

    #[getter]
    fn upper_probability(&self) -> f64 {
        self.native.upper_probability()
    }
}

#[pymethods]
impl PyLetterValueCenters {
    #[getter]
    fn groups(&self) -> super::data::access::PyGroupKeys {
        super::data::access::PyGroupKeys {
            native: self.native.groups().clone(),
        }
    }

    #[getter]
    fn median(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.median().clone(),
        }
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }
}

#[pymethods]
impl PyLetterValueLayers {
    #[getter]
    fn groups(&self) -> super::data::access::PyGroupKeys {
        super::data::access::PyGroupKeys {
            native: self.native.groups().clone(),
        }
    }

    #[getter]
    fn levels(&self) -> Vec<PyLetterLevel> {
        self.native
            .levels()
            .iter()
            .cloned()
            .map(|native| PyLetterLevel { native })
            .collect()
    }

    #[getter]
    fn lower(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.lower().clone(),
        }
    }

    #[getter]
    fn upper(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.upper().clone(),
        }
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }
}

#[pymethods]
impl PyLetterValues {
    #[new]
    #[pyo3(signature = (category, level, lower, upper, median))]
    fn py_new(
        category: &Bound<'_, PyAny>,
        level: &Bound<'_, PyAny>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        median: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let cat = crate::input::direct_profile_axis(category, "category")?;
        let levels = py_extract_letter_levels(level)?;
        let lo = py_profile_numeric(lower, "lower")?;
        let hi = py_profile_numeric(upper, "upper")?;
        let med = py_profile_numeric(median, "median")?;
        let native = lichtung_plot::plots::LetterValues::new(cat, levels, lo, hi, med)
            .map_err(native_error)?;
        Ok(Self { native })
    }

    #[staticmethod]
    #[pyo3(signature = (category, level, lower, upper, median))]
    fn new(
        category: &Bound<'_, PyAny>,
        level: &Bound<'_, PyAny>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        median: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        Self::py_new(category, level, lower, upper, median)
    }

    #[staticmethod]
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors LetterValues::from_layers center and layer domains with optional grouping dimensions"
    )]
    #[pyo3(signature = (
        center_keys, median, layer_keys, levels, lower, upper, *,
        center_series=None, center_facet_row=None, center_facet_column=None,
        layer_series=None, layer_facet_row=None, layer_facet_column=None
    ))]
    fn from_layers(
        center_keys: &Bound<'_, PyAny>,
        median: &Bound<'_, PyAny>,
        layer_keys: &Bound<'_, PyAny>,
        levels: &Bound<'_, PyAny>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        center_series: Option<&Bound<'_, PyAny>>,
        center_facet_row: Option<&Bound<'_, PyAny>>,
        center_facet_column: Option<&Bound<'_, PyAny>>,
        layer_series: Option<&Bound<'_, PyAny>>,
        layer_facet_row: Option<&Bound<'_, PyAny>>,
        layer_facet_column: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let c_keys = py_box_group_keys(
            center_keys,
            center_series,
            center_facet_row,
            center_facet_column,
        )?;
        let med = py_profile_numeric(median, "median")?;
        let l_keys = py_box_group_keys(
            layer_keys,
            layer_series,
            layer_facet_row,
            layer_facet_column,
        )?;
        let lvs = py_extract_letter_levels(levels)?;
        let lo = py_profile_numeric(lower, "lower")?;
        let hi = py_profile_numeric(upper, "upper")?;
        let native =
            lichtung_plot::plots::LetterValues::from_layers(c_keys, med, l_keys, lvs, lo, hi)
                .map_err(native_error)?;
        Ok(Self { native })
    }

    #[pyo3(signature = (category, value, *, series=None, facet_row=None, facet_column=None, source_rows=None))]
    fn outliers(
        &self,
        category: &Bound<'_, PyAny>,
        value: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
        facet_row: Option<&Bound<'_, PyAny>>,
        facet_column: Option<&Bound<'_, PyAny>>,
        source_rows: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let groups = py_box_group_keys(category, series, facet_row, facet_column)?;
        let values = py_profile_numeric(value, "value")?;
        let rows = source_rows
            .filter(|r| !r.is_none())
            .map(|r| -> PyResult<lichtung_plot::data::SourceRows> {
                let ids: Vec<usize> = r.extract()?;
                lichtung_plot::data::SourceRows::new(ids).map_err(native_error)
            })
            .transpose()?;
        let native = self
            .native
            .outliers_with_source_rows(groups, values, rows)
            .map_err(native_error)?;
        Ok(Self { native })
    }

    fn get_centers(&self) -> PyLetterValueCenters {
        PyLetterValueCenters {
            native: self.native.get_centers().clone(),
        }
    }

    fn get_layers(&self) -> PyLetterValueLayers {
        PyLetterValueLayers {
            native: self.native.get_layers().clone(),
        }
    }

    fn get_outliers(&self) -> Option<PyGroupedObservations> {
        self.native
            .get_outliers()
            .cloned()
            .map(|native| PyGroupedObservations { native })
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let found = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(found
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

grouped_result!(PyDensityProfiles,
    coordinate => PyNumericValues, density => PyNumericValues,
    normalized_width => PyNumericValues, bandwidth => PyNumericValues, display_maximum => PyNumericValues;
    #[new]
    #[pyo3(signature = (category, coordinate, density, *, series=None))]
    fn py_new(
        category: &Bound<'_, PyAny>,
        coordinate: &Bound<'_, PyAny>,
        density: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let groups = py_profile_group_keys(category, series)?;
        let coord = py_profile_numeric(coordinate, "coordinate")?;
        let dens = py_profile_numeric(density, "density")?;
        let native = lichtung_plot::plots::DensityProfiles::new(groups, coord, dens)
            .map_err(native_error)?;
        Ok(Self { native })
    }

    fn summaries(&self, summary: &PyBoxSummary) -> PyResult<Self> {
        let native = self
            .native
            .summaries(summary.native.clone())
            .map_err(native_error)?;
        Ok(Self { native })
    }

    #[pyo3(signature = (category, values, *, series=None, source_rows=None))]
    fn observations(
        &self,
        category: &Bound<'_, PyAny>,
        values: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
        source_rows: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let keys = py_profile_group_keys(category, series)?;
        let vals = py_profile_numeric(values, "values")?;
        let native = match source_rows {
            Some(rows) => self.native.observations_with_rows(keys, vals, crate::input::independent_rows(rows)?),
            None => self.native.observations(keys, vals),
        }.map_err(native_error)?;
        Ok(Self { native })
    }

    #[pyo3(signature = (category, counts, *, series=None))]
    fn counts(
        &self,
        category: &Bound<'_, PyAny>,
        counts: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let keys = py_profile_group_keys(category, series)?;
        let cnts = py_extract_integers(counts, "counts")?;
        let native = self.native.counts(keys, cnts).map_err(native_error)?;
        Ok(Self { native })
    }

    #[pyo3(signature = (category, means, *, series=None))]
    fn means(
        &self,
        category: &Bound<'_, PyAny>,
        means: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let keys = py_profile_group_keys(category, series)?;
        let vals = py_profile_numeric(means, "means")?;
        let native = self.native.means(keys, vals).map_err(native_error)?;
        Ok(Self { native })
    }

    #[pyo3(signature = (category, low, high, *, series=None))]
    fn extrema(
        &self,
        category: &Bound<'_, PyAny>,
        low: &Bound<'_, PyAny>,
        high: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let keys = py_profile_group_keys(category, series)?;
        let lo = py_profile_numeric(low, "low")?;
        let hi = py_profile_numeric(high, "high")?;
        let native = self.native.extrema(keys, lo, hi).map_err(native_error)?;
        Ok(Self { native })
    }

    #[pyo3(signature = (category, probabilities, values, *, series=None))]
    fn quantiles(
        &self,
        category: &Bound<'_, PyAny>,
        probabilities: &Bound<'_, PyAny>,
        values: &Bound<'_, PyAny>,
        series: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let keys = py_profile_group_keys(category, series)?;
        let probs = py_profile_numeric(probabilities, "probabilities")?;
        let vals = py_profile_numeric(values, "values")?;
        let native = self
            .native
            .quantiles(keys, probs, vals)
            .map_err(native_error)?;
        Ok(Self { native })
    }

    #[getter]
    fn has_bandwidth(&self) -> bool {
        self.native.get_bandwidth().is_some()
    }

    fn get_summaries(&self) -> Option<PyBoxSummary> {
        self.native
            .get_summaries()
            .cloned()
            .map(|native| PyBoxSummary { native })
    }

    fn get_observations(&self) -> Option<PyGroupedObservations> {
        self.native
            .get_observations()
            .cloned()
            .map(|native| PyGroupedObservations { native })
    }

    fn get_counts(&self) -> Option<PyProfileCounts> {
        self.native
            .get_counts()
            .cloned()
            .map(|native| PyProfileCounts { native })
    }

    fn get_means(&self) -> Option<PyProfileMeans> {
        self.native
            .get_means()
            .cloned()
            .map(|native| PyProfileMeans { native })
    }

    fn get_extrema(&self) -> Option<PyProfileExtrema> {
        self.native
            .get_extrema()
            .cloned()
            .map(|native| PyProfileExtrema { native })
    }

    fn get_quantiles(&self) -> Option<PyProfileQuantiles> {
        self.native
            .get_quantiles()
            .cloned()
            .map(|native| PyProfileQuantiles { native })
    }
);

grouped_result!(PyProfileCounts, counts => PyIntegerValues;
);

grouped_result!(PyProfileMeans, means => PyNumericValues;
);

grouped_result!(PyProfileExtrema, low => PyNumericValues, high => PyNumericValues;
);

grouped_result!(PyProfileQuantiles, probabilities => PyNumericValues, values => PyNumericValues;
);

grouped_result!(PyGroupedObservations, values => PyNumericValues;
    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .source_rows()
            .map(|rows| PyTuple::new(py, rows.iter()))
            .transpose()
    }
);

pub(crate) fn field_input(value: &Bound<'_, PyAny>) -> PyResult<StatField> {
    type FieldParser = fn(&str) -> Option<StatField>;
    if let Ok(field) = value.cast::<function::PyStatField>() {
        return Ok(field.get().native.clone());
    }
    let module = PyModule::import(value.py(), STATS)?;
    let parsers: [(&str, FieldParser); 10] = [
        ("CountPointsField", |name| {
            CountPointsField::from_name(name).map(Into::into)
        }),
        ("BinField", |name| BinField::from_name(name).map(Into::into)),
        ("DensityField", |name| {
            DensityField::from_name(name).map(Into::into)
        }),
        ("EcdfField", |name| {
            EcdfField::from_name(name).map(Into::into)
        }),
        ("RankField", |name| {
            RankField::from_name(name).map(Into::into)
        }),
        ("FitField", |name| FitField::from_name(name).map(Into::into)),
        ("IntervalField", |name| {
            IntervalField::from_name(name).map(Into::into)
        }),
        ("PercentileField", |name| {
            PercentileField::from_name(name).map(Into::into)
        }),
        ("SummaryField", |name| {
            SummaryField::from_name(name).map(Into::into)
        }),
        ("WaterfallField", |name| {
            WaterfallField::from_name(name).map(Into::into)
        }),
    ];
    for (class, parse) in parsers {
        if value.is_instance(&module.getattr(class)?)? {
            return parse(&enum_value(value, STATS, class)?)
                .ok_or_else(|| PyTypeError::new_err("unknown scientific field"));
        }
    }
    if value
        .is_instance(&PyModule::import(value.py(), "lichtung_plot.data")?.getattr("DataRole")?)?
    {
        return lichtung_plot::data::DataRole::from_name(&enum_value(
            value,
            "lichtung_plot.data",
            "DataRole",
        )?)
        .map(Into::into)
        .ok_or_else(|| PyTypeError::new_err("unknown original scientific field"));
    }
    Err(PyTypeError::new_err("expected a typed scientific field"))
}

pub(crate) fn field_object(py: Python<'_>, field: &StatField) -> PyResult<Py<PyAny>> {
    match field {
        StatField::Custom(_) => Ok(Py::new(
            py,
            function::PyStatField {
                native: field.clone(),
            },
        )?
        .into_any()),
        StatField::CountPoints(field) => enum_member(py, STATS, "CountPointsField", field.name()),
        StatField::Bin(field) => enum_member(py, STATS, "BinField", field.name()),
        StatField::Density(field) => enum_member(py, STATS, "DensityField", field.name()),
        StatField::Ecdf(field) => enum_member(py, STATS, "EcdfField", field.name()),
        StatField::Rank(field) => enum_member(py, STATS, "RankField", field.name()),
        StatField::Fit(field) => enum_member(py, STATS, "FitField", field.name()),
        StatField::Interval(field) => enum_member(py, STATS, "IntervalField", field.name()),
        StatField::Percentile(field) => enum_member(py, STATS, "PercentileField", field.name()),
        StatField::Summary(field) => enum_member(py, STATS, "SummaryField", field.name()),
        StatField::Waterfall(field) => enum_member(py, STATS, "WaterfallField", field.name()),
        StatField::Original(role) => {
            enum_member(py, "lichtung_plot.data", "DataRole", role.as_str())
        }
        _ => Err(PyTypeError::new_err("unsupported scientific field")),
    }
}

pub(crate) fn result_object(py: Python<'_>, value: &ScientificResult) -> PyResult<Py<PyAny>> {
    macro_rules! wrap {
        ($class:ident, $native:expr) => {
            Py::new(
                py,
                $class {
                    native: $native.clone(),
                },
            )
            .map(Py::into_any)
        };
    }
    use super::curve::PySampleResult;
    match value {
        ScientificResult::Histogram(native) => wrap!(PyHistogramResult, native),
        ScientificResult::Indicator(native) => wrap!(PyIndicatorResult, native),
        ScientificResult::Waffle(native) => wrap!(PyWaffleResult, native),
        ScientificResult::Dotplot(native) => wrap!(PyDotplotResult, native),
        ScientificResult::QuantileDots(native) => wrap!(PyQuantileDotResult, native),
        ScientificResult::Density(native) => wrap!(PyDensityResult, native),
        ScientificResult::Ecdf(native) => wrap!(PyEcdfResult, native),
        ScientificResult::Horizon(native) => wrap!(PyHorizonResult, native),
        ScientificResult::PartialDependence(native) => wrap!(PyDependenceResult, native),
        ScientificResult::Stackplot(native) => wrap!(PyStackplotResult, native),
        ScientificResult::Euler(native) => wrap!(PyEulerResult, native),
        ScientificResult::Upset(native) => wrap!(PyUpsetResult, native),
        ScientificResult::StageFunnel(native) => wrap!(PyStageFunnelResult, native),
        ScientificResult::ProbabilityPlot(native) => wrap!(PyProbabilityPlotResult, native),
        ScientificResult::DataEllipse(native) => wrap!(PyDataEllipseResult, native),
        ScientificResult::CovarianceEllipse(native) => wrap!(PyCovarianceEllipseResult, native),
        ScientificResult::Fit(native) => wrap!(PyFitResult, native),
        ScientificResult::Stat(native) => wrap!(PyStatResult, native),
        ScientificResult::Box(native) => wrap!(PyBoxSummary, native),
        ScientificResult::LetterValues(native) => wrap!(PyLetterValues, native),
        ScientificResult::Profiles(native) => wrap!(PyDensityProfiles, native),
        ScientificResult::Raincloud(native) => wrap!(PyRaincloudGeometry, native),
        ScientificResult::Sample(native) => wrap!(PySampleResult, native),
        ScientificResult::Calendar(native) => wrap!(PyCalendarResult, native),
        _ => Err(PyTypeError::new_err("unsupported scientific result")),
    }
}

pub(super) fn domains_object<'py>(
    py: Python<'py>,
    domains: &[lichtung_plot::data::DataDomainInfo],
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        domains
            .iter()
            .cloned()
            .map(|native| PyDataDomainInfo { native }),
    )
}

#[pymethods]
impl PyRenderWithResults {
    #[getter]
    fn output(&self, py: Python<'_>) -> PyResult<PyOutput> {
        let roots = crate::callbacks::clone_roots(py, &self.roots)?;
        Ok(PyOutput::with_roots(self.native.output().clone(), roots))
    }

    #[getter]
    fn results<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .results()
                .iter()
                .cloned()
                .map(|native| PyScientificResultEntry { native }),
        )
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
}

#[pymethods]
impl PyScientificResultEntry {
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }

    #[getter]
    fn layers<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .layers()
                .iter()
                .cloned()
                .map(|native| PyElementRef { native }),
        )
    }

    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.native
            .group()
            .cloned()
            .map(|native| PyGroupKey { native })
    }

    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        result_object(py, self.native.value())
    }
}

#[pymethods]
impl PyStatFieldInfo {
    #[getter]
    fn key_fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.key_fields
                .iter()
                .map(|f| field_object(py, f))
                .collect::<PyResult<Vec<_>>>()?,
        )
    }
    #[getter]
    fn nullable(&self) -> Option<bool> {
        self.nullable
    }
    /// Physical unit of the actual result field, including exact counts when measured.
    fn get_unit(&self) -> Option<PyUnit> {
        self.unit.as_ref().map(Into::into)
    }

    #[getter]
    fn field(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        field_object(py, &self.field)
    }

    #[getter]
    fn name(&self) -> &str {
        self.field.name()
    }

    #[getter]
    fn domain(&self) -> Option<PyDataDomainRef> {
        self.domain.clone().map(|native| PyDataDomainRef { native })
    }

    #[getter]
    fn value_type(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.data",
            "DataValueType",
            self.value_type.as_str(),
        )
    }
}

#[pymethods]
impl PyStatResult {
    #[getter]
    fn interval_method(&self) -> Option<&'static str> {
        self.native.interval_method().map(interval::method_name)
    }
    #[getter]
    fn intervals_nested(&self) -> Option<bool> {
        self.native.intervals_nested()
    }
    #[getter]
    fn representative_slots<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .representative_slots()
            .map(|slots| PyTuple::new(py, slots.iter().copied()))
            .transpose()
    }
    fn fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.fields().iter().map(PyStatFieldInfo::actual))
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    fn values(&self, field: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        payload_object(
            field.py(),
            self.native
                .values(field_input(field)?)
                .map_err(native_error)?,
        )
    }

    fn members<'py>(&self, field: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyTuple>> {
        let members = self
            .native
            .get_members(field_input(field)?)
            .map_err(native_error)?;
        PyTuple::new(
            field.py(),
            members
                .iter()
                .cloned()
                .map(|relation| relation.map(|native| PySourceMembers { native })),
        )
    }
}

fn distribution_mass(
    value: Option<&lichtung_plot::stats::DistributionMass>,
    py: Python<'_>,
) -> PyResult<Option<Py<PyAny>>> {
    use lichtung_plot::stats::DistributionMass;
    match value {
        None => Ok(None),
        Some(DistributionMass::Count(n)) => integer_object(py, n).map(Some),
        Some(DistributionMass::Weight(w)) => Ok(Some(w.into_pyobject(py)?.into_any().unbind())),
        _ => Err(PyTypeError::new_err("unsupported distribution mass")),
    }
}

#[pymethods]
impl PyHistogramResult {
    #[getter]
    fn geometry(&self) -> PyHistogramGeometry {
        PyHistogramGeometry {
            native: self.native.geometry().clone(),
        }
    }

    #[getter]
    fn bins(&self) -> PyStatResult {
        PyStatResult {
            native: self.native.bins().clone(),
        }
    }

    #[getter]
    fn bin_space(&self) -> (&'static str, Option<f64>) {
        use lichtung_plot::stats::BinSpace;
        match self.native.bin_space() {
            BinSpace::Data => ("data", None),
            BinSpace::Log10 { reference } => ("log10", Some(reference)),
        }
    }

    #[getter]
    fn bin_measure(&self) -> &'static str {
        use lichtung_plot::stats::BinMeasure;
        match self.native.bin_measure() {
            BinMeasure::Data => "data",
            BinMeasure::Transformed => "transformed",
        }
    }

    #[getter]
    fn bin_closure(&self) -> Option<&'static str> {
        self.native.bin_closure().map(|closure| match closure {
            lichtung_plot::stats::BinClosure::Left => "left",
            lichtung_plot::stats::BinClosure::Right => "right",
        })
    }
    #[getter]
    fn cumulative(&self) -> &'static str {
        self.native.cumulative().name()
    }
    #[getter]
    fn bin_stat(&self) -> &'static str {
        self.native.bin_stat().name()
    }

    #[getter]
    fn denominator(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        distribution_mass(self.native.denominator(), py)
    }

    #[getter]
    fn kde_bandwidth(&self) -> Option<f64> {
        self.native.kde_bandwidth()
    }

    /// Difference unit of the fitted kernel. Nonlinear targets retain the analysis unit.
    #[getter]
    fn kde_bandwidth_unit(&self) -> Option<PyUnit> {
        self.native.kde_bandwidth_unit().map(Into::into)
    }

    #[getter]
    fn kde_overlay(&self) -> Option<&'static str> {
        self.native
            .kde_overlay()
            .map(lichtung_plot::plots::KdeOverlay::name)
    }

    #[getter]
    fn kde_scale(&self) -> Option<f64> {
        self.native.kde_scale()
    }

    #[getter]
    fn kde_raw(&self) -> Option<(PyNumericValues, PyNumericValues)> {
        self.native.kde_raw().map(|(x, y)| {
            (
                PyNumericValues { native: x.clone() },
                PyNumericValues { native: y.clone() },
            )
        })
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

#[pymethods]
impl PyWaffleCell {
    #[getter]
    fn category(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, self.native.category())
    }
    #[getter]
    fn ordinal(&self) -> usize {
        self.native.ordinal()
    }
    #[getter]
    fn row(&self) -> usize {
        self.native.row()
    }
    #[getter]
    fn column(&self) -> usize {
        self.native.column()
    }
}
#[pymethods]
impl PyWaffleResult {
    #[getter]
    fn category_keys(&self) -> super::data::PyRawKeyValues {
        super::data::PyRawKeyValues {
            native: self.native.category_keys().clone(),
        }
    }
    #[getter]
    fn counts(&self) -> Option<PyIntegerValues> {
        self.native
            .counts()
            .cloned()
            .map(|native| PyIntegerValues { native })
    }
    #[getter]
    fn mass(&self) -> Option<PyNumericValues> {
        self.native
            .mass()
            .cloned()
            .map(|native| PyNumericValues { native })
    }
    #[getter]
    fn blocks(&self) -> PyIntegerValues {
        PyIntegerValues {
            native: self.native.blocks().clone(),
        }
    }
    #[getter]
    fn total_count(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .total_count()
            .map(|v| integer_object(py, v))
            .transpose()
    }
    #[getter]
    fn unit(&self) -> Option<PyUnit> {
        self.native.unit().map(Into::into)
    }
    #[getter]
    fn cells<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .cells()
                .iter()
                .cloned()
                .map(|native| PyWaffleCell { native }),
        )
    }
    #[getter]
    fn rows(&self) -> usize {
        self.native.rows()
    }
    #[getter]
    fn columns(&self) -> usize {
        self.native.columns()
    }
    #[getter]
    fn capacity(&self) -> usize {
        self.native.capacity()
    }
    #[getter]
    fn used_blocks(&self) -> usize {
        self.native.used_blocks()
    }
    #[getter]
    fn total_mass(&self) -> Option<f64> {
        self.native.total_mass()
    }
    #[getter]
    fn declared_unit_value(&self) -> Option<f64> {
        self.native.declared_unit_value()
    }
    #[getter]
    fn value_per_block(&self) -> Option<f64> {
        self.native.value_per_block()
    }
    #[getter]
    fn is_exact_counts(&self) -> bool {
        self.native.is_exact_counts()
    }
    #[getter]
    fn proportions(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.proportions().clone(),
        }
    }
    #[getter]
    fn quotas(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.quotas().clone(),
        }
    }
    #[getter]
    fn rounding_errors(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.rounding_errors().clone(),
        }
    }
    #[getter]
    fn order(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "WaffleOrder",
            self.native.order().as_str(),
        )
    }
    #[getter]
    fn start(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "WaffleStart",
            self.native.start().as_str(),
        )
    }
    #[getter]
    fn rounding(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "WaffleRounding",
            self.native.rounding().as_str(),
        )
    }
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

#[pymethods]
impl PyDotplotResult {
    #[getter]
    fn centers(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.centers().clone(),
        }
    }

    #[getter]
    fn lower(&self) -> Option<PyNumericValues> {
        self.native
            .lower()
            .cloned()
            .map(|native| PyNumericValues { native })
    }

    #[getter]
    fn upper(&self) -> Option<PyNumericValues> {
        self.native
            .upper()
            .cloned()
            .map(|native| PyNumericValues { native })
    }

    #[getter]
    fn counts(&self) -> PyIntegerValues {
        PyIntegerValues {
            native: self.native.counts().clone(),
        }
    }

    #[getter]
    fn bin_width(&self) -> Option<f64> {
        self.native.bin_width()
    }

    #[getter]
    fn bin_closure(&self) -> Option<&'static str> {
        self.native.bin_closure().map(|closure| match closure {
            lichtung_plot::stats::BinClosure::Left => "left",
            lichtung_plot::stats::BinClosure::Right => "right",
        })
    }

    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.native
            .group()
            .cloned()
            .map(|native| PyGroupKey { native })
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

#[pymethods]
impl PyQuantileDotResult {
    #[getter]
    fn probabilities(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.probabilities().clone(),
        }
    }

    #[getter]
    fn values(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.values().clone(),
        }
    }

    #[getter]
    fn probability_mass(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.probability_mass().clone(),
        }
    }

    #[getter]
    fn sample_count(&self) -> Option<usize> {
        self.native.sample_count()
    }

    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.native
            .group()
            .cloned()
            .map(|native| PyGroupKey { native })
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

record!(
    PyDensityResult,
    "DensityResult",
    "lichtung_plot.plots",
    DensityResult
);
record!(
    PyEcdfResult,
    "EcdfResult",
    "lichtung_plot.plots",
    EcdfResult
);
record!(
    PyProbabilityPlotResult,
    "ProbabilityPlotResult",
    "lichtung_plot.plots",
    ProbabilityPlotResult
);
record!(PyFit, "Fit", "lichtung_plot.stats", Fit);
record!(PyFitResult, "FitResult", "lichtung_plot.stats", FitResult);
record!(
    PyFitGroupResult,
    "FitGroupResult",
    "lichtung_plot.stats",
    FitGroupResult
);
record!(
    PyFitObservationRows,
    "FitObservationRows",
    "lichtung_plot.stats",
    FitObservationRows
);
record!(
    PyFitPredictionRows,
    "FitPredictionRows",
    "lichtung_plot.stats",
    FitPredictionRows
);
record!(
    PyFitParameters,
    "FitParameters",
    "lichtung_plot.stats",
    FitParameters
);
record!(
    PyFitCoefficients,
    "FitCoefficients",
    "lichtung_plot.stats",
    FitCoefficients
);
record!(
    PyFitDiagnostics,
    "FitDiagnostics",
    "lichtung_plot.stats",
    FitDiagnostics
);

fn relation_tuple<'py>(
    py: Python<'py>,
    members: &[Option<lichtung_plot::data::SourceMembers>],
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        members
            .iter()
            .cloned()
            .map(|relation| relation.map(|native| PySourceMembers { native })),
    )
}

#[pymethods]
impl PyDensityResult {
    #[getter]
    fn fields(&self) -> PyStatResult {
        PyStatResult {
            native: self.native.fields().clone(),
        }
    }

    fn get_display_density(&self) -> Option<PyNumericValues> {
        self.native
            .get_display_density()
            .cloned()
            .map(|native| PyNumericValues { native })
    }

    #[getter]
    fn display_divisor(&self) -> Option<f64> {
        self.native.display_divisor()
    }

    #[getter]
    fn group_weight(&self) -> Option<f64> {
        self.native.group_weight()
    }

    #[getter]
    fn common_norm_count(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .common_norm_count()
            .map(|value| integer_object(py, value))
            .transpose()
    }

    #[getter]
    fn bandwidth(&self) -> Option<f64> {
        self.native.bandwidth()
    }

    /// Difference unit of the fitted kernel. Nonlinear targets retain the analysis unit.
    #[getter]
    fn bandwidth_unit(&self) -> Option<PyUnit> {
        self.native.bandwidth_unit().map(Into::into)
    }

    #[getter]
    fn bandwidth_reference(&self) -> Option<PyUnit> {
        self.native.bandwidth_reference().map(Into::into)
    }

    #[getter]
    fn display_bandwidth(&self) -> Option<f64> {
        self.native.display_bandwidth()
    }

    #[getter]
    fn denominator(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        distribution_mass(self.native.denominator(), py)
    }

    #[getter]
    fn kernel(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .kernel()
            .map(|kernel| super::kernel_object(py, kernel))
            .transpose()
    }

    #[getter]
    fn support(&self) -> (f64, f64) {
        self.native.support()
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

#[pymethods]
impl PyProbabilityPlotResult {
    #[getter]
    fn plotting_positions(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.plotting_positions().clone(),
        }
    }
    #[getter]
    fn theoretical(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.theoretical().clone(),
        }
    }
    #[getter]
    fn observed(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.observed().clone(),
        }
    }
    #[getter]
    fn reference_line(&self) -> Option<(f64, f64)> {
        self.native.reference_line()
    }
    #[getter]
    fn reference_mode(&self) -> &'static str {
        match self.native.reference_mode() {
            lichtung_plot::plots::QqLine::Quartiles => "quartiles",
            lichtung_plot::plots::QqLine::Identity => "identity",
            lichtung_plot::plots::QqLine::Hidden => "hidden",
        }
    }
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

#[pymethods]
impl PyFit {
    #[staticmethod]
    fn ols() -> Self {
        Self { native: Fit::ols() }
    }
    #[getter]
    fn name(&self) -> PyResult<&'static str> {
        match self.native {
            Fit::Ols => Ok("ols"),
            _ => Err(PyTypeError::new_err("unsupported native fit")),
        }
    }
}

#[pymethods]
impl PyFitResult {
    fn get_model(&self) -> PyFit {
        PyFit {
            native: self.native.get_model(),
        }
    }
    fn groups<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .groups()
                .iter()
                .cloned()
                .map(|native| PyFitGroupResult { native }),
        )
    }
    fn stat_fields(&self) -> PyStatResult {
        PyStatResult {
            native: self.native.stat_fields().clone(),
        }
    }
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

#[pymethods]
impl PyFitGroupResult {
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }
    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        super::data::access::layer_slot_object(py, self.native.layer_slot())
    }
    #[getter]
    fn group_key(&self) -> Option<PyGroupKey> {
        self.native
            .group_key()
            .cloned()
            .map(|native| PyGroupKey { native })
    }
    #[getter]
    fn observations(&self) -> PyFitObservationRows {
        PyFitObservationRows {
            native: self.native.observations().clone(),
        }
    }
    #[getter]
    fn predictions(&self) -> PyFitPredictionRows {
        PyFitPredictionRows {
            native: self.native.predictions().clone(),
        }
    }
    #[getter]
    fn parameters(&self) -> PyFitParameters {
        PyFitParameters {
            native: self.native.parameters().clone(),
        }
    }
    #[getter]
    fn diagnostics(&self) -> PyFitDiagnostics {
        PyFitDiagnostics {
            native: self.native.diagnostics().clone(),
        }
    }
}

#[pymethods]
impl PyFitObservationRows {
    #[getter]
    fn original_x(&self) -> PyAxisValues {
        PyAxisValues {
            native: self.native.original_x().clone(),
        }
    }
    #[getter]
    fn original_y(&self) -> PyResult<PyNumericValues> {
        match self.native.original_y() {
            FitResponse::Numeric(native) => Ok(PyNumericValues {
                native: native.clone(),
            }),
            _ => Err(PyTypeError::new_err("unsupported native fit response")),
        }
    }
    #[getter]
    fn used(&self) -> PyBooleanValues {
        PyBooleanValues {
            native: self.native.used().clone(),
        }
    }
    #[getter]
    fn fitted(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.fitted().clone(),
        }
    }
    #[getter]
    fn residual(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.residual().clone(),
        }
    }
    #[getter]
    fn original_slots<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.original_slots())
    }
    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .source_rows()
            .map(|rows| PyTuple::new(py, rows.iter()))
            .transpose()
    }
    #[getter]
    fn members<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        relation_tuple(py, self.native.members())
    }
}

#[pymethods]
impl PyFitPredictionRows {
    #[getter]
    fn x(&self) -> PyAxisValues {
        PyAxisValues {
            native: self.native.x().clone(),
        }
    }
    #[getter]
    fn fitted(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.fitted().clone(),
        }
    }
    #[getter]
    fn bounds(&self) -> Option<PyBounds> {
        self.native
            .bounds()
            .cloned()
            .map(|native| PyBounds { native })
    }
    #[getter]
    fn members<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        relation_tuple(py, self.native.members())
    }
}

#[pymethods]
impl PyFitParameters {
    fn get_coefficients(&self) -> Option<PyFitCoefficients> {
        self.native
            .get_coefficients()
            .cloned()
            .map(|native| PyFitCoefficients { native })
    }
}

#[pymethods]
impl PyFitCoefficients {
    #[getter]
    fn keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .keys()
                .iter()
                .map(|key| key_object(py, key))
                .collect::<PyResult<Vec<_>>>()?,
        )
    }
    #[getter]
    fn values(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.values().clone(),
        }
    }
}

#[pymethods]
impl PyFitDiagnostics {
    #[getter]
    fn rank(&self) -> Option<usize> {
        self.native.rank()
    }
    #[getter]
    fn df(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .df()
            .map(|value| integer_object(py, value))
            .transpose()
    }
    #[getter]
    fn r_squared(&self) -> Option<f64> {
        self.native.r_squared()
    }
    #[getter]
    fn residual_sum_squares(&self) -> Option<f64> {
        self.native.residual_sum_squares()
    }
    fn get_leverage(&self) -> Option<PyNumericValues> {
        self.native
            .get_leverage()
            .cloned()
            .map(|native| PyNumericValues { native })
    }
}

#[pymethods]
impl PyEcdfResult {
    #[getter]
    fn fields(&self) -> PyStatResult {
        PyStatResult {
            native: self.native.fields().clone(),
        }
    }

    #[getter]
    fn x(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.x().clone(),
        }
    }

    #[getter]
    fn mass(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        payload_object(py, self.native.mass())
    }

    #[getter]
    fn values(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        payload_object(py, self.native.values())
    }

    #[getter]
    fn tail(&self) -> &'static str {
        self.native.tail().name()
    }

    #[getter]
    fn stat(&self) -> &'static str {
        self.native.stat().name()
    }

    #[getter]
    fn denominator(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        distribution_mass(self.native.denominator(), py)
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyRenderWithResults>()?;
    module.add_class::<PyScientificResultEntry>()?;
    function::register(module)?;
    module.add_class::<PyStatResult>()?;
    module.add_class::<PyBoxSummary>()?;
    module.add_class::<PyLetterLevel>()?;
    module.add_class::<PyLetterValueCenters>()?;
    module.add_class::<PyLetterValueLayers>()?;
    module.add_class::<PyLetterValues>()?;
    module.add_class::<PyDensityProfiles>()?;
    module.add_class::<PyProfileCounts>()?;
    module.add_class::<PyProfileMeans>()?;
    module.add_class::<PyProfileExtrema>()?;
    module.add_class::<PyProfileQuantiles>()?;
    module.add_class::<PyGroupedObservations>()?;
    module.add_class::<PyStatFieldInfo>()?;
    module.add_class::<PyConfusionResult>()?;
    module.add_class::<PyHistogramResult>()?;
    module.add_class::<PyIndicatorResult>()?;
    module.add_class::<PyWaffleCell>()?;
    module.add_class::<PyWaffleResult>()?;
    module.add_class::<PyDotplotResult>()?;
    module.add_class::<PyQuantileDotResult>()?;
    module.add_class::<PyDensityResult>()?;
    module.add_class::<PyEcdfResult>()?;
    module.add_class::<PyHorizonResult>()?;
    module.add_class::<PyHorizonObservation>()?;
    module.add_class::<PyDependenceResult>()?;
    module.add_class::<PyStackplotResult>()?;
    module.add_class::<PyEulerResult>()?;
    module.add_class::<PyUpsetResult>()?;
    module.add_class::<PyStageFunnelResult>()?;
    module.add_class::<PyStackObservation>()?;
    module.add_class::<PyStackNode>()?;
    module.add_class::<PyStackSpan>()?;
    module.add_class::<PyCalendarResult>()?;
    module.add_class::<PyCalendarMonthBorder>()?;
    module.add_class::<PyCalendarYearBounds>()?;
    module.add_class::<PyProbabilityPlotResult>()?;
    module.add_class::<PyDataEllipseResult>()?;
    module.add_class::<PyCovarianceEllipseResult>()?;
    module.add_class::<PyFit>()?;
    module.add_class::<PyFitResult>()?;
    module.add_class::<PyFitGroupResult>()?;
    module.add_class::<PyFitObservationRows>()?;
    module.add_class::<PyFitPredictionRows>()?;
    module.add_class::<PyFitParameters>()?;
    module.add_class::<PyFitCoefficients>()?;
    module.add_class::<PyFitDiagnostics>()
}

record!(
    PyHorizonResult,
    "HorizonResult",
    "lichtung_plot.plots",
    lichtung_plot::plots::HorizonResult
);
record!(
    PyHorizonObservation,
    "HorizonObservation",
    "lichtung_plot.plots",
    lichtung_plot::plots::HorizonObservation
);
#[pymethods]
impl PyHorizonObservation {
    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.native
            .group
            .clone()
            .map(|native| PyGroupKey { native })
    }
    #[getter]
    fn slot(&self) -> usize {
        self.native.slot
    }
    #[getter]
    fn row_id(&self) -> Option<usize> {
        self.native.row_id
    }
    #[getter]
    fn value(&self) -> f64 {
        self.native.value
    }
    #[getter]
    fn baseline(&self) -> f64 {
        self.native.baseline
    }
    #[getter]
    fn deviation(&self) -> f64 {
        self.native.deviation
    }
    #[getter]
    fn saturated(&self) -> bool {
        self.native.saturated
    }
    #[getter]
    fn thickness<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.thickness.iter().copied())
    }
}
#[pymethods]
impl PyHorizonResult {
    #[getter]
    fn band_width(&self) -> f64 {
        self.native.band_width
    }
    #[getter]
    fn automatic(&self) -> bool {
        self.native.automatic
    }
    #[getter]
    fn unit(&self) -> Option<PyUnit> {
        self.native.unit.as_ref().map(PyUnit::from)
    }
    #[getter]
    fn difference_unit(&self) -> Option<PyUnit> {
        self.native.difference_unit.as_ref().map(PyUnit::from)
    }
    #[getter]
    fn original_x(&self) -> PyAxisValues {
        PyAxisValues {
            native: self.native.original_x.as_ref().clone(),
        }
    }
    #[getter]
    fn observations<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .observations()
                .iter()
                .cloned()
                .map(|native| PyHorizonObservation { native }),
        )
    }
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}
record!(
    PyStageFunnelResult,
    "StageFunnelResult",
    "lichtung_plot.plots",
    lichtung_plot::plots::StageFunnelResult
);
#[pymethods]
impl PyStageFunnelResult {
    #[getter]
    fn encoding(&self) -> &'static str {
        self.native.encoding().as_str()
    }

    #[getter]
    fn stages(&self) -> PyRawKeyValues {
        PyRawKeyValues {
            native: self.native.stages().clone(),
        }
    }

    #[getter]
    fn series(&self) -> Option<PyRawKeyValues> {
        self.native
            .series()
            .cloned()
            .map(|native| PyRawKeyValues { native })
    }

    #[getter]
    fn values(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.values().clone(),
        }
    }

    #[getter]
    fn ratio_to_initial(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.ratio_to_initial().clone(),
        }
    }

    #[getter]
    fn ratio_to_previous(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.ratio_to_previous().clone(),
        }
    }

    #[getter]
    fn ratio_to_total(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.ratio_to_total().clone(),
        }
    }

    #[getter]
    fn top_widths(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.top_widths().clone(),
        }
    }

    #[getter]
    fn bottom_widths(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.bottom_widths().clone(),
        }
    }

    #[getter]
    fn heights(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.heights().clone(),
        }
    }

    #[getter]
    fn area_shares(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.area_shares().clone(),
        }
    }

    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

record!(
    PyDependenceResult,
    "DependenceResult",
    "lichtung_plot.plots",
    lichtung_plot::plots::DependenceResult
);
#[pymethods]
impl PyDependenceResult {
    #[getter]
    fn grid(&self) -> PyAxisValues {
        PyAxisValues {
            native: self.native.grid().clone(),
        }
    }
    #[getter]
    fn average_from_individual(&self) -> bool {
        self.native.average_from_individual()
    }
    #[getter]
    fn members<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .members()
            .map(|groups| {
                PyTuple::new(
                    py,
                    groups
                        .iter()
                        .map(|rows| PyTuple::new(py, rows.iter()))
                        .collect::<PyResult<Vec<_>>>()?,
                )
            })
            .transpose()
    }
    #[getter]
    fn individual(&self) -> Option<PyLabeledMatrix> {
        self.native
            .individual()
            .cloned()
            .map(|native| PyLabeledMatrix { native })
    }
    #[getter]
    fn average(&self) -> Option<PyNumericValues> {
        self.native
            .average()
            .cloned()
            .map(|native| PyNumericValues { native })
    }
    #[getter]
    fn display_individual(&self) -> Option<PyLabeledMatrix> {
        self.native
            .display_individual()
            .cloned()
            .map(|native| PyLabeledMatrix { native })
    }
    #[getter]
    fn display_average(&self) -> Option<PyNumericValues> {
        self.native
            .display_average()
            .cloned()
            .map(|native| PyNumericValues { native })
    }
    #[getter]
    fn counts(&self) -> Option<PyIntegerValues> {
        self.native
            .counts()
            .cloned()
            .map(|native| PyIntegerValues { native })
    }
    #[getter]
    fn weight_sums(&self) -> Option<PyNumericValues> {
        self.native
            .weight_sums()
            .cloned()
            .map(|native| PyNumericValues { native })
    }
    #[getter]
    fn rug_values(&self) -> Option<PyAxisValues> {
        self.native
            .rug_values()
            .cloned()
            .map(|native| PyAxisValues { native })
    }
    #[getter]
    fn rug_positions(&self) -> Option<PyAxisValues> {
        self.native
            .rug_positions()
            .cloned()
            .map(|native| PyAxisValues { native })
    }
}
record!(
    PyStackplotResult,
    "StackplotResult",
    "lichtung_plot.plots",
    lichtung_plot::plots::StackplotResult
);

record!(
    PyEulerResult,
    "EulerResult",
    "lichtung_plot.plots",
    lichtung_plot::plots::EulerResult
);

#[pymethods]
impl PyEulerResult {
    #[getter]
    fn set_keys(&self) -> super::data::PyRawKeyValues {
        super::data::PyRawKeyValues {
            native: self.native.set_keys().clone(),
        }
    }

    #[getter]
    fn region_keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let mut tuples = Vec::with_capacity(self.native.region_keys().len());
        for subset in self.native.region_keys() {
            let items: Vec<Py<PyAny>> = subset
                .iter()
                .map(|k| key_object(py, k))
                .collect::<PyResult<_>>()?;
            tuples.push(PyTuple::new(py, items)?);
        }
        PyTuple::new(py, tuples)
    }

    #[getter]
    fn region_counts(&self) -> Option<PyIntegerValues> {
        self.native
            .region_counts()
            .map(|v| PyIntegerValues { native: v.clone() })
    }

    #[getter]
    fn region_mass(&self) -> Option<PyNumericValues> {
        self.native
            .region_mass()
            .map(|v| PyNumericValues { native: v.clone() })
    }

    #[getter]
    fn members<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .members()
                .iter()
                .map(|m| m.clone().map(|native| PySourceMembers { native })),
        )
    }

    fn members_for(&self, keys: &Bound<'_, PyAny>) -> PyResult<Option<PySourceMembers>> {
        let parsed = super::data::access::parse_subset_key(keys)?;
        Ok(self
            .native
            .members_for(&parsed)
            .map_err(native_error)?
            .cloned()
            .map(|native| PySourceMembers { native }))
    }

    #[getter]
    fn set_members<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .set_members()
                .iter()
                .map(|m| m.clone().map(|native| PySourceMembers { native })),
        )
    }

    #[getter]
    fn omitted_members(&self) -> Option<PySourceMembers> {
        self.native
            .omitted_members()
            .cloned()
            .map(|native| PySourceMembers { native })
    }

    #[getter]
    fn omitted_count(&self) -> usize {
        self.native.omitted_count()
    }

    #[getter]
    fn mass_unit(&self) -> Option<PyUnit> {
        self.native.mass_unit().cloned().map(PyUnit)
    }
    #[getter]
    fn boundaries(&self) -> super::elements::PyGeometry2D {
        super::elements::PyGeometry2D::owned(self.native.boundaries().clone())
    }
    #[getter]
    fn areas<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.areas())
    }
    #[getter]
    fn region_error<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .region_error()
            .map(|v| PyTuple::new(py, v))
            .transpose()
    }
    #[getter]
    fn mode(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "EulerMode",
            if self.native.mode() == lichtung_plot::plots::EulerMode::Euler {
                "euler"
            } else {
                "venn"
            },
        )
    }
    #[getter]
    fn status(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        use lichtung_plot::plots::EulerStatus as S;
        enum_member(
            py,
            "lichtung_plot.plots",
            "EulerStatus",
            match self.native.status() {
                S::Supplied => "supplied",
                S::Schematic => "schematic",
                S::Tolerance => "tolerance",
                S::IterationLimit => "iteration_limit",
                S::Stalled => "stalled",
                S::Infeasible => "infeasible",
            },
        )
    }
    #[getter]
    fn iterations(&self) -> usize {
        self.native.iterations()
    }
    #[getter]
    fn approximate(&self) -> bool {
        self.native.approximate()
    }
    #[getter]
    fn geometry_error(&self) -> f64 {
        self.native.geometry_error()
    }
    #[getter]
    fn stress(&self) -> Option<f64> {
        self.native.stress()
    }
    #[getter]
    fn diag_error(&self) -> Option<f64> {
        self.native.diag_error()
    }
}

record!(
    PyUpsetResult,
    "UpsetResult",
    "lichtung_plot.plots",
    lichtung_plot::plots::UpsetResult
);

#[pymethods]
impl PyUpsetResult {
    #[getter]
    fn set_keys(&self) -> super::data::PyRawKeyValues {
        super::data::PyRawKeyValues {
            native: self.native.set_keys().clone(),
        }
    }

    #[getter]
    fn intersection_keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let mut tuples = Vec::with_capacity(self.native.intersection_keys().len());
        for subset in self.native.intersection_keys() {
            let items: Vec<Py<PyAny>> = subset
                .iter()
                .map(|k| key_object(py, k))
                .collect::<PyResult<_>>()?;
            tuples.push(PyTuple::new(py, items)?);
        }
        PyTuple::new(py, tuples)
    }

    #[getter]
    fn intersection_counts(&self) -> Option<PyIntegerValues> {
        self.native
            .intersection_counts()
            .map(|v| PyIntegerValues { native: v.clone() })
    }

    #[getter]
    fn intersection_mass(&self) -> Option<PyNumericValues> {
        self.native
            .intersection_mass()
            .map(|v| PyNumericValues { native: v.clone() })
    }

    #[getter]
    fn set_counts(&self) -> Option<PyIntegerValues> {
        self.native
            .set_counts()
            .map(|v| PyIntegerValues { native: v.clone() })
    }

    #[getter]
    fn set_mass(&self) -> Option<PyNumericValues> {
        self.native
            .set_mass()
            .map(|v| PyNumericValues { native: v.clone() })
    }

    #[getter]
    fn population_count(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .population_count()
            .map(|v| integer_object(py, v))
            .transpose()
    }

    #[getter]
    fn population_mass(&self) -> Option<f64> {
        self.native.population_mass()
    }

    #[getter]
    fn union_count(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .union_count()
            .map(|v| integer_object(py, v))
            .transpose()
    }

    #[getter]
    fn union_mass(&self) -> Option<f64> {
        self.native.union_mass()
    }

    #[getter]
    fn outside_count(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .outside_count()
            .map(|v| integer_object(py, v))
            .transpose()
    }

    #[getter]
    fn outside_mass(&self) -> Option<f64> {
        self.native.outside_mass()
    }

    #[getter]
    fn member_counts(&self) -> Option<PyIntegerValues> {
        self.native
            .member_counts()
            .map(|v| PyIntegerValues { native: v.clone() })
    }

    #[getter]
    fn displayed(&self) -> PyBooleanValues {
        PyBooleanValues {
            native: self.native.displayed().clone(),
        }
    }

    #[getter]
    fn members<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .members()
                .iter()
                .map(|m| m.clone().map(|native| PySourceMembers { native })),
        )
    }

    fn members_for(&self, keys: &Bound<'_, PyAny>) -> PyResult<Option<PySourceMembers>> {
        let parsed = super::data::access::parse_subset_key(keys)?;
        Ok(self
            .native
            .members_for(&parsed)
            .map_err(native_error)?
            .cloned()
            .map(|native| PySourceMembers { native }))
    }

    #[getter]
    fn set_members<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .set_members()
                .iter()
                .map(|m| m.clone().map(|native| PySourceMembers { native })),
        )
    }

    #[getter]
    fn omitted_members(&self) -> Option<PySourceMembers> {
        self.native
            .omitted_members()
            .cloned()
            .map(|native| PySourceMembers { native })
    }

    #[getter]
    fn omitted_count(&self) -> usize {
        self.native.omitted_count()
    }

    #[getter]
    fn intersection_mode(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "IntersectionMode",
            self.native.intersection_mode().as_str(),
        )
    }

    #[getter]
    fn sort_by(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            "lichtung_plot.plots",
            "IntersectionSort",
            self.native.sort_by().as_str(),
        )
    }

    #[getter]
    fn mass_unit(&self) -> Option<PyUnit> {
        self.native.mass_unit().cloned().map(PyUnit)
    }
}
#[pymethods]
impl PyStackplotResult {
    #[getter]
    fn observations<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .observations()
                .iter()
                .cloned()
                .map(|native| PyStackObservation { native }),
        )
    }

    #[getter]
    fn spans<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .spans()
                .iter()
                .cloned()
                .map(|native| PyStackSpan { native }),
        )
    }
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }

    #[pyo3(signature = (at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

record!(
    PyStackObservation,
    "StackObservation",
    "lichtung_plot.plots",
    lichtung_plot::plots::StackObservation
);
#[pymethods]
impl PyStackObservation {
    #[getter]
    fn group(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .group
            .as_ref()
            .map(|k| key_object(py, k))
            .transpose()
    }

    #[getter]
    fn series(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, &self.native.series)
    }

    #[getter]
    fn x(&self) -> f64 {
        self.native.x
    }

    #[getter]
    fn temporal(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .temporal
            .as_ref()
            .map(|k| key_object(py, k))
            .transpose()
    }

    #[getter]
    fn value(&self) -> Option<f64> {
        self.native.value
    }

    #[getter]
    fn slot(&self) -> usize {
        self.native.slot
    }

    #[getter]
    fn id(&self) -> Option<usize> {
        self.native.id
    }
}

record!(
    PyStackNode,
    "StackNode",
    "lichtung_plot.plots",
    lichtung_plot::plots::StackNode
);
#[pymethods]
impl PyStackNode {
    #[getter]
    fn x(&self) -> f64 {
        self.native.x
    }

    #[getter]
    fn value(&self) -> f64 {
        self.native.value
    }

    #[getter]
    fn thickness(&self) -> f64 {
        self.native.thickness
    }

    #[getter]
    fn baseline(&self) -> f64 {
        self.native.baseline
    }

    #[getter]
    fn start(&self) -> f64 {
        self.native.start
    }

    #[getter]
    fn end(&self) -> f64 {
        self.native.end
    }

    #[getter]
    fn fraction(&self) -> f64 {
        self.native.fraction
    }

    #[getter]
    fn observation(&self) -> Option<usize> {
        self.native.observation
    }

    #[getter]
    fn crossing(&self) -> bool {
        self.native.crossing
    }
}

record!(
    PyStackSpan,
    "StackSpan",
    "lichtung_plot.plots",
    lichtung_plot::plots::StackSpan
);
#[pymethods]
impl PyStackSpan {
    #[getter]
    fn series(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, &self.native.series)
    }

    #[getter]
    fn members(&self) -> (usize, usize) {
        self.native.members.into()
    }

    #[getter]
    fn left(&self) -> PyStackNode {
        PyStackNode {
            native: self.native.left.clone(),
        }
    }

    #[getter]
    fn right(&self) -> PyStackNode {
        PyStackNode {
            native: self.native.right.clone(),
        }
    }
}

record!(
    PyCalendarMonthBorder,
    "CalendarMonthBorder",
    "lichtung_plot.plots",
    CalendarMonthBorder
);
#[pymethods]
impl PyCalendarMonthBorder {
    #[getter]
    fn year(&self) -> i32 {
        self.native.year()
    }

    #[getter]
    fn month(&self) -> u8 {
        self.native.month()
    }

    #[getter]
    fn points<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.points().iter().copied())
    }
}

record!(
    PyCalendarYearBounds,
    "CalendarYearBounds",
    "lichtung_plot.plots",
    CalendarYearBounds
);
#[pymethods]
impl PyCalendarYearBounds {
    #[getter]
    fn year(&self) -> i32 {
        self.native.year()
    }

    #[getter]
    fn weeks(&self) -> u8 {
        self.native.weeks()
    }

    #[getter]
    fn first_date(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        date_object(py, self.native.first_date())
    }

    #[getter]
    fn last_date(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        date_object(py, self.native.last_date())
    }

    #[getter]
    fn observed_days(&self) -> usize {
        self.native.observed_days()
    }

    #[getter]
    fn missing_days(&self) -> usize {
        self.native.missing_days()
    }
}

record!(
    PyCalendarResult,
    "CalendarResult",
    "lichtung_plot.plots",
    CalendarResult
);
#[pymethods]
impl PyCalendarResult {
    #[getter]
    fn dates<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let items = self
            .native
            .dates()
            .iter()
            .map(|&d| date_object(py, d))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, items)
    }

    #[getter]
    fn year<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.year().iter().copied())
    }

    #[getter]
    fn week<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.week().iter().copied())
    }

    #[getter]
    fn weekday<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.weekday().iter().copied())
    }

    #[getter]
    fn values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.values().iter().copied())
    }

    #[getter]
    fn valid_counts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.valid_counts().iter().copied())
    }

    #[getter]
    fn states<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.states().iter().map(|s| s.as_str()))
    }

    #[getter]
    fn years<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.years().iter().copied())
    }

    #[getter]
    fn empty_years<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.empty_years().iter().copied())
    }

    #[getter]
    fn year_bounds<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .year_bounds()
                .iter()
                .copied()
                .map(|native| PyCalendarYearBounds { native }),
        )
    }

    #[getter]
    fn month_borders<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .month_borders()
                .iter()
                .cloned()
                .map(|native| PyCalendarMonthBorder { native }),
        )
    }

    #[getter]
    fn week_start(&self) -> &'static str {
        self.native.week_start().as_str()
    }

    #[getter]
    fn aggregate(&self) -> Option<&'static str> {
        self.native
            .aggregate()
            .map(lichtung_plot::plots::CalendarAggregate::as_str)
    }

    #[getter]
    fn timezone(&self) -> Option<PyTimeZone> {
        self.native
            .timezone()
            .cloned()
            .map(|native| PyTimeZone { native })
    }

    #[getter]
    fn unit(&self) -> Option<PyUnit> {
        self.native.unit().cloned().map(PyUnit)
    }

    fn members(&self, index: usize) -> Option<PySourceMembers> {
        self.native
            .members(index)
            .cloned()
            .map(|native| PySourceMembers { native })
    }
}

record!(
    PyCovarianceEllipseResult,
    "CovarianceEllipseResult",
    "lichtung_plot.stats",
    std::sync::Arc<lichtung_plot::stats::CovarianceEllipseResult>
);
#[pymethods]
impl PyCovarianceEllipseResult {
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }
    fn members(&self) -> Option<PySourceMembers> {
        self.native
            .members()
            .cloned()
            .map(|native| PySourceMembers { native })
    }

    #[getter]
    fn method(&self) -> &'static str {
        self.native.method().name()
    }
    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.native
            .group
            .clone()
            .map(|native| PyGroupKey { native })
    }
    #[getter]
    fn center(&self) -> (f64, f64) {
        self.native.center.into()
    }
    #[getter]
    fn covariance(&self) -> [(f64, f64); 2] {
        self.native.covariance.map(Into::into)
    }
    #[getter]
    fn semi_axes(&self) -> (f64, f64) {
        self.native.semi_axes.into()
    }
    #[getter]
    fn direction(&self) -> (f64, f64) {
        self.native.direction.into()
    }
    #[getter]
    fn n_std(&self) -> f64 {
        self.native.n_std
    }
    #[getter]
    fn n(&self) -> Option<usize> {
        self.native.n
    }
    #[getter]
    fn slots(&self) -> Vec<usize> {
        self.native.slots.clone()
    }
    #[getter]
    fn rows(&self) -> Vec<usize> {
        self.native.rows.clone()
    }
    #[getter]
    fn pairs(&self) -> Vec<(f64, f64)> {
        self.native.pairs.iter().copied().map(Into::into).collect()
    }
    #[getter]
    fn weights(&self) -> Option<Vec<f64>> {
        self.native.weights.clone()
    }
    #[getter]
    fn units(&self) -> Vec<Option<PyUnit>> {
        self.native
            .units
            .iter()
            .map(|u| u.as_ref().map(Into::into))
            .collect()
    }
    #[getter]
    fn covariance_units(&self) -> Vec<Option<PyUnit>> {
        self.native
            .covariance_units
            .iter()
            .map(|u| u.as_ref().map(Into::into))
            .collect()
    }
}
record!(
    PyConfusionResult,
    "ConfusionResult",
    "lichtung_plot.plots",
    lichtung_plot::ConfusionResult
);
#[pymethods]
impl PyConfusionResult {
    #[getter]
    fn labels<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        super::data::key_tuple(py, self.native.labels())
    }
    #[getter]
    fn counts(&self) -> Option<super::data::PyNdArray> {
        self.native.counts().map(|v| super::data::PyNdArray {
            native: lichtung_plot::data::ArrayValues::IntegerD2(v.clone()),
        })
    }
    #[getter]
    fn mass(&self) -> Option<super::data::PyNdArray> {
        self.native.mass().map(|v| super::data::PyNdArray {
            native: lichtung_plot::data::ArrayValues::F64D2(v.clone()),
        })
    }
    #[getter]
    fn mass_unit(&self) -> Option<PyUnit> {
        self.native.mass_unit().cloned().map(PyUnit)
    }
    #[getter]
    fn proportions(&self) -> Option<super::data::PyNdArray> {
        self.native.proportions().map(|v| super::data::PyNdArray {
            native: lichtung_plot::data::ArrayValues::F64D2(v.clone()),
        })
    }
    #[getter]
    fn normalized_by(&self) -> Option<&'static str> {
        use lichtung_plot::ConfusionNormalization as N;
        match self.native.normalized_by() {
            N::None => None,
            N::True => Some("true"),
            N::Pred => Some("pred"),
            N::All => Some("all"),
        }
    }
    #[getter]
    fn denominators<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        use lichtung_plot::ConfusionDenominator as D;
        let values = self
            .native
            .denominators()
            .iter()
            .map(|d| match d {
                None => Ok(py.None()),
                Some(D::Count(n)) => integer_object(py, n),
                Some(D::Mass(m)) => Ok(m.into_pyobject(py)?.into_any().unbind()),
                Some(D::ScaledMass { scale, multiple }) => {
                    Ok((scale, multiple).into_pyobject(py)?.into_any().unbind())
                }
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }
    fn is_valid(&self, row: usize, column: usize) -> Option<bool> {
        self.native.is_valid([row, column])
    }
    fn members<'py>(
        &self,
        py: Python<'py>,
        row: usize,
        column: usize,
    ) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .members([row, column])
            .map(|v| PyTuple::new(py, v.iter().copied()))
            .transpose()
    }
}

record!(
    PyDataEllipseResult,
    "DataEllipseResult",
    "lichtung_plot.stats",
    std::sync::Arc<lichtung_plot::stats::DataEllipseResult>
);
#[pymethods]
impl PyDataEllipseResult {
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        domains_object(py, self.native.domains())
    }
    fn members(&self) -> Option<PySourceMembers> {
        self.native
            .members()
            .cloned()
            .map(|native| PySourceMembers { native })
    }

    #[getter]
    fn method(&self) -> &'static str {
        self.native.method().name()
    }
    #[getter]
    fn group(&self) -> Option<PyGroupKey> {
        self.native
            .group
            .clone()
            .map(|native| PyGroupKey { native })
    }
    #[getter]
    fn center(&self) -> (f64, f64) {
        self.native.center.into()
    }
    #[getter]
    fn shape(&self) -> Option<[(f64, f64); 2]> {
        self.native.shape.map(|matrix| matrix.map(Into::into))
    }
    #[getter]
    fn semi_axes(&self) -> (f64, f64) {
        self.native.semi_axes.into()
    }
    #[getter]
    fn direction(&self) -> (f64, f64) {
        self.native.direction.into()
    }
    #[getter]
    fn level(&self) -> Option<f64> {
        self.native.spec.level()
    }
    #[getter]
    fn n(&self) -> Option<usize> {
        self.native.n
    }
    #[getter]
    fn slots(&self) -> Vec<usize> {
        self.native.slots.clone()
    }
    #[getter]
    fn rows(&self) -> Vec<usize> {
        self.native.rows.clone()
    }
    #[getter]
    fn pairs(&self) -> Vec<(f64, f64)> {
        self.native.pairs.iter().copied().map(Into::into).collect()
    }
    #[getter]
    fn weights(&self) -> Option<Vec<f64>> {
        self.native.weights.clone()
    }
    #[getter]
    fn units(&self) -> Vec<Option<PyUnit>> {
        self.native
            .units
            .iter()
            .map(|u| u.as_ref().map(Into::into))
            .collect()
    }
    #[getter]
    fn shape_units(&self) -> Option<Vec<Option<PyUnit>>> {
        self.native
            .shape_units
            .as_ref()
            .map(|u| u.iter().map(|v| v.as_ref().map(Into::into)).collect())
    }
    #[getter]
    fn radius_unit(&self) -> Option<PyUnit> {
        self.native.radius_unit.as_ref().map(Into::into)
    }
    #[getter]
    fn radius(&self) -> Option<f64> {
        self.native.spec.radius()
    }
    #[getter]
    fn nu(&self) -> Option<f64> {
        self.native.spec.solver().map(|s| s.0)
    }
    #[getter]
    fn tolerance(&self) -> Option<f64> {
        self.native.spec.solver().map(|s| s.1)
    }
    #[getter]
    fn max_iterations(&self) -> Option<usize> {
        self.native.spec.solver().map(|s| s.2)
    }
    #[getter]
    fn df(&self) -> Option<(usize, usize)> {
        self.native.df
    }
    #[getter]
    fn factor(&self) -> Option<f64> {
        self.native.factor
    }
    #[getter]
    fn iterations(&self) -> Option<usize> {
        self.native.iterations
    }
    #[getter]
    fn converged(&self) -> Option<bool> {
        self.native.converged
    }
}
