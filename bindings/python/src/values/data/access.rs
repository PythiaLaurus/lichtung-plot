//! Python readback of actual native declarations and source relations.

use lichtung_plot::{
    data::{
        self, AxisValues, ComponentPathPart, DataComponentInfo, DataDomainInfo, DataDomainRef,
        DataPayload, DataRole, DataRoleInfo, DataRoleRef, DataSelector, DataValue, GroupKey,
        MemberAddress, NamedNumericValues, SourceMember, SourceMembers, SourceMembersEntry,
        VariableValues,
    },
    elements::{ElementRef, Layer, LayerSlot},
    layout::{
        FacetCell, FacetKey, FacetKeyKind, FacetLayout, FacetMargin, MarginalRegion, PanelPath,
        PanelSelection, PanelSlot,
    },
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyInt, PyString, PyTuple},
};

use super::{
    capture_key, enum_member, enum_value, index, key_object,
    source::{PyBindingSelector, PyDataSourceInfo, PyDataSourceRef},
    status_name, PyArrayValueType, PyBooleanValues, PyCategoryValues, PyDateValues,
    PyDurationValues, PyIntegerValues, PyKeyColumns, PyNdArray, PyNumericValues, PyRawKeyValues,
    PyTextValues, PyTimeValues,
};
use crate::values::{is_omitted, omitted};

use crate::values::results::{function::PyStat, PyStatResult};
const DATA: &str = "lichtung_plot.data";
const ELEMENTS: &str = "lichtung_plot.elements";
const LAYOUT: &str = "lichtung_plot.layout";

macro_rules! record {
    ($class:ident, $name:literal, $module:literal, $native:ty) => {
        #[pyclass(name = $name, module = $module, frozen, skip_from_py_object)]
        #[derive(Clone)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}
macro_rules! reference {
    ($class:ident, $name:literal, $module:literal, $native:ty) => {
        #[pyclass(name = $name, module = $module, frozen, eq, hash, skip_from_py_object)]
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub(crate) struct $class {
            pub(crate) native: $native,
        }
    };
}

reference!(PyGroupKey, "GroupKey", "lichtung_plot.data", GroupKey);
reference!(PyFacetKey, "FacetKey", "lichtung_plot.layout", FacetKey);
#[pyclass(
    name = "FacetLayout",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyFacetLayout {
    pub(crate) native: FacetLayout,
}
reference!(PyFacetCell, "FacetCell", "lichtung_plot.layout", FacetCell);
reference!(PyPanelPath, "PanelPath", "lichtung_plot.layout", PanelPath);
#[pyclass(
    name = "PanelSelection",
    module = "lichtung_plot.layout",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PyPanelSelection {
    pub(crate) native: PanelSelection,
}
record!(PyPanelSlot, "PanelSlot", "lichtung_plot.layout", PanelSlot);
reference!(
    PyElementRef,
    "ElementRef",
    "lichtung_plot.elements",
    ElementRef
);
reference!(
    PyDataRoleRef,
    "DataRoleRef",
    "lichtung_plot.data",
    DataRoleRef
);
reference!(
    PyDataDomainRef,
    "DataDomainRef",
    "lichtung_plot.data",
    DataDomainRef
);
reference!(
    PyMemberAddress,
    "MemberAddress",
    "lichtung_plot.data",
    MemberAddress
);
reference!(
    PyComponentPathPart,
    "ComponentPathPart",
    "lichtung_plot.data",
    ComponentPathPart
);
#[pyclass(name = "Layer", module = "lichtung_plot", weakref)]
pub(crate) struct PyLayer {
    native: Option<Layer>,
    roots: crate::callbacks::CallbackRoots,
    inputs: crate::input::InputRoots,
}
record!(
    PyDataRoleInfo,
    "DataRoleInfo",
    "lichtung_plot.data",
    DataRoleInfo
);
record!(
    PyDataDomainInfo,
    "DataDomainInfo",
    "lichtung_plot.data",
    DataDomainInfo
);
record!(
    PyDataComponentInfo,
    "DataComponentInfo",
    "lichtung_plot.data",
    DataComponentInfo
);
record!(PyDataValue, "DataValue", "lichtung_plot.data", DataValue);
record!(
    PySourceMembers,
    "SourceMembers",
    "lichtung_plot.data",
    SourceMembers
);
record!(
    PySourceMembersEntry,
    "SourceMembersEntry",
    "lichtung_plot.data",
    SourceMembersEntry
);
record!(
    PySourceMember,
    "SourceMember",
    "lichtung_plot.data",
    SourceMember
);
record!(
    PyLabeledMatrix,
    "LabeledMatrix",
    "lichtung_plot.data",
    data::LabeledMatrix
);
#[pymethods]
impl PyLabeledMatrix {
    #[getter]
    fn row_ids(&self) -> PyAxisValues {
        PyAxisValues {
            native: self.native.row_ids().clone(),
        }
    }
    #[getter]
    fn column_ids(&self) -> PyAxisValues {
        PyAxisValues {
            native: self.native.column_ids().clone(),
        }
    }
    #[getter]
    fn shape(&self) -> (usize, usize) {
        self.native.shape().into()
    }
    #[getter]
    fn columns<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .columns()
                .iter()
                .cloned()
                .map(|native| PyNumericValues { native }),
        )
    }
    #[getter]
    fn values(&self) -> PyResult<PyNdArray> {
        Ok(PyNdArray {
            native: data::ArrayValues::F64D2(self.native.values().map_err(crate::native_error)?),
        })
    }
}
record!(PyAxisValues, "AxisValues", "lichtung_plot.data", AxisValues);
record!(
    PyEvaluationGrid,
    "EvaluationGrid",
    "lichtung_plot.data",
    data::EvaluationGrid
);
record!(
    PyVariableValues,
    "VariableValues",
    "lichtung_plot.data",
    VariableValues
);
record!(
    PyNamedNumericValues,
    "NamedNumericValues",
    "lichtung_plot.data",
    NamedNumericValues
);

record!(
    PyGroupKeys,
    "GroupKeys",
    "lichtung_plot.data",
    data::GroupKeys
);

pub(crate) fn group_dimension(value: &Bound<'_, PyAny>) -> PyResult<data::GroupDimension> {
    Ok(match enum_value(value, DATA, "GroupDimension")?.as_str() {
        "facet_row" => data::GroupDimension::FacetRow,
        "facet_column" => data::GroupDimension::FacetColumn,
        "group" => data::GroupDimension::Group,
        "hue" => data::GroupDimension::Hue,
        "series" => data::GroupDimension::Series,
        _ => return Err(PyTypeError::new_err("unknown group dimension")),
    })
}

pub(crate) fn group_dimensions(
    dimensions: &Bound<'_, PyAny>,
) -> PyResult<Vec<data::GroupDimensionRef>> {
    if dimensions.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(
            "expected a sequence of group dimensions",
        ));
    }
    let role_class = PyModule::import(dimensions.py(), DATA)?.getattr("GroupDimension")?;
    dimensions
        .try_iter()?
        .map(|value| {
            let value = value?;
            if value.is_instance(&role_class)? {
                let role = group_dimension(&value)?;
                Ok(data::GroupDimensionRef::Role(role))
            } else {
                Ok(data::GroupDimensionRef::Named(capture_key(&value)?))
            }
        })
        .collect()
}

pub(crate) fn dimension_tuple<'py>(
    py: Python<'py>,
    dimensions: &[data::GroupDimensionRef],
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        dimensions
            .iter()
            .map(|dimension| match dimension {
                data::GroupDimensionRef::Role(role) => {
                    enum_member(py, DATA, "GroupDimension", role.name())
                }
                data::GroupDimensionRef::Named(key) => key_object(py, key),
            })
            .collect::<PyResult<Vec<_>>>()?,
    )
}

#[pymethods]
impl PyGroupKeys {
    #[new]
    fn new(dimensions: &Bound<'_, PyAny>, columns: &Bound<'_, PyAny>) -> PyResult<Self> {
        let dimensions = group_dimensions(dimensions)?;
        let columns = columns
            .try_iter()?
            .map(|value| {
                let value = value?;
                if let Ok(values) = value.extract::<PyRef<'_, PyAxisValues>>() {
                    Ok(values.native.clone())
                } else if let Ok(values) = value.extract::<PyRef<'_, PyNumericValues>>() {
                    Ok(AxisValues::Numeric(values.native.clone()))
                } else if let Ok(values) = value.extract::<PyRef<'_, PyCategoryValues>>() {
                    Ok(AxisValues::Category(values.native.clone()))
                } else if let Ok(values) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
                    Ok(AxisValues::Keys(values.native.clone()))
                } else if let Ok(values) = value.extract::<PyRef<'_, super::PyDateValues>>() {
                    Ok(AxisValues::Date(values.native.clone()))
                } else if let Ok(values) = value.extract::<PyRef<'_, super::PyTimeValues>>() {
                    Ok(AxisValues::Instant(values.native.clone()))
                } else if let Ok(values) = value.extract::<PyRef<'_, super::PyDurationValues>>() {
                    Ok(AxisValues::Duration(values.native.clone()))
                } else {
                    Err(PyTypeError::new_err(
                        "expected an owned native axis or key column",
                    ))
                }
            })
            .collect::<PyResult<Vec<_>>>()?;
        Ok(Self {
            native: data::GroupKeys::new(dimensions, columns).map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn dimensions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        dimension_tuple(py, self.native.dimensions())
    }

    #[getter]
    fn columns<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .columns()
                .iter()
                .cloned()
                .map(|native| PyAxisValues { native }),
        )
    }

    #[getter]
    fn keys<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .keys()
                .iter()
                .cloned()
                .map(|native| PyGroupKey { native }),
        )
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    fn __getitem__(&self, at: &Bound<'_, PyAny>) -> PyResult<PyGroupKey> {
        Ok(PyGroupKey {
            native: self
                .native
                .get(index(at, self.native.len())?)
                .expect("validated slot")
                .clone(),
        })
    }
}

#[pymethods]
impl PyGroupKey {
    #[staticmethod]
    fn single(key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: GroupKey::single(capture_key(key)?),
        })
    }

    #[staticmethod]
    fn tuple(keys: &Bound<'_, PyAny>) -> PyResult<Self> {
        let keys = keys
            .try_iter()?
            .map(|key| capture_key(&key?))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(Self {
            native: GroupKey::tuple(keys),
        })
    }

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

    fn get_single(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.get_single() {
            Some(k) => key_object(py, k),
            None => Ok(py.None()),
        }
    }

    fn get_tuple<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        match self.native.get_tuple() {
            Some(keys) => Ok(Some(PyTuple::new(
                py,
                keys.iter()
                    .map(|k| key_object(py, k))
                    .collect::<PyResult<Vec<_>>>()?,
            )?)),
            None => Ok(None),
        }
    }
}

pub(in crate::values) fn member_address(
    at: &Bound<'_, PyAny>,
    domains: &[DataDomainInfo],
    selected: Option<&PyDataDomainRef>,
) -> PyResult<MemberAddress> {
    if let Ok(address) = at.extract::<PyRef<'_, PyMemberAddress>>() {
        return Ok(address.native.clone());
    }
    let domain = if let Some(selected) = selected {
        domains
            .iter()
            .find(|domain| domain.reference() == &selected.native)
    } else if let [domain] = domains {
        Some(domain)
    } else {
        None
    };
    let shape = domain.map(DataDomainInfo::shape);
    if let Ok(tuple) = at.cast::<PyTuple>() {
        Ok(MemberAddress::Index(logical_positions(
            tuple.iter(),
            shape,
        )?))
    } else {
        Ok(MemberAddress::Slot(
            logical_positions(std::iter::once(at.clone()), shape)?[0],
        ))
    }
}

fn logical_positions<'py>(
    values: impl Iterator<Item = Bound<'py, PyAny>>,
    shape: Option<&[usize]>,
) -> PyResult<Vec<usize>> {
    let original = values
        .map(|value| {
            if value.is_instance_of::<PyBool>() {
                return Err(PyTypeError::new_err(
                    "a logical address requires an integer",
                ));
            }
            let indexed = if value.is_exact_instance_of::<PyInt>() {
                value
            } else {
                if crate::input::instance(&value, "numpy", "bool_")? {
                    return Err(PyTypeError::new_err(
                        "a logical address requires an integer",
                    ));
                }
                let operator = value.py().import("operator")?;
                operator.getattr("index")?.call1((value,))?
            };
            super::exact_integer(&indexed)
        })
        .collect::<PyResult<Vec<_>>>()?;
    original
        .iter()
        .map(|value| {
            value.to_usize().ok_or_else(|| {
                crate::errors::index_failure(
                    original.clone(),
                    shape.map(<[usize]>::to_vec),
                    lichtung_plot::errors::OperationPhase::Check,
                    "logical address must be nonnegative and fit usize",
                )
            })
        })
        .collect()
}

/// Decode a direct grid selector or an explicitly structured panel path.
pub(crate) fn panel_selector(value: &Bound<'_, PyAny>) -> PyResult<PanelPath> {
    if let Ok(path) = value.extract::<PyRef<'_, PyPanelPath>>() {
        return Ok(path.native.clone());
    }
    if let Ok(name) = value.cast::<PyString>() {
        return Ok(PanelPath::from(name.to_str()?));
    }
    let pair = value.cast::<PyTuple>().map_err(|_| {
        PyTypeError::new_err("panel selector must be a name, a (row, column) pair or PanelPath")
    })?;
    if pair.len() != 2 {
        return Err(PyTypeError::new_err("a grid panel requires row and column"));
    }
    Ok(PanelPath::from((
        nonnegative_index(&pair.get_item(0)?)?,
        nonnegative_index(&pair.get_item(1)?)?,
    )))
}

fn nonnegative_index(value: &Bound<'_, PyAny>) -> PyResult<usize> {
    Ok(logical_positions(std::iter::once(value.clone()), None)?[0])
}

fn index_tuple(value: &Bound<'_, PyAny>) -> PyResult<Vec<usize>> {
    let tuple = value
        .cast::<PyTuple>()
        .map_err(|_| PyTypeError::new_err("logical index requires an integer tuple"))?;
    logical_positions(tuple.iter(), None)
}

#[pyclass(
    name = "FacetMargin",
    module = "lichtung_plot.layout",
    frozen,
    skip_from_py_object
)]
pub(crate) struct PyFacetMargin;

#[pymethods]
impl PyFacetMargin {
    #[staticmethod]
    fn total() -> PyFacetKey {
        PyFacetKey {
            native: FacetMargin::total(),
        }
    }
}

fn facet_key(value: &Bound<'_, PyAny>) -> PyResult<FacetKey> {
    if let Ok(key) = value.extract::<PyRef<'_, PyFacetKey>>() {
        Ok(key.native.clone())
    } else {
        Ok(FacetKey::raw(capture_key(value)?))
    }
}

pub(crate) fn parse_facet_key(value: &Bound<'_, PyAny>) -> PyResult<FacetKey> {
    facet_key(value)
}

#[pymethods]
impl PyFacetKey {
    #[staticmethod]
    fn raw(key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: FacetKey::raw(capture_key(key)?),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (*levels))]
    fn nested(levels: &Bound<'_, PyTuple>) -> PyResult<Self> {
        let levels = levels
            .iter()
            .map(|level| facet_key(&level))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(Self {
            native: FacetKey::nested(levels).map_err(crate::native_error)?,
        })
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.native.kind() {
            FacetKeyKind::Raw => "raw",
            FacetKeyKind::Total => "total",
            FacetKeyKind::Nested => "nested",
        }
    }

    fn get_raw(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_raw()
            .map(|key| key_object(py, key))
            .transpose()
    }

    fn get_nested(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.native.get_nested() {
            None => Ok(None),
            Some(levels) => Ok(Some(
                PyTuple::new(
                    py,
                    levels.iter().cloned().map(|native| PyFacetKey { native }),
                )?
                .into_any()
                .unbind(),
            )),
        }
    }

    fn is_total(&self) -> bool {
        self.native.is_total()
    }
}

#[pymethods]
impl PyFacetLayout {
    #[staticmethod]
    fn row() -> Self {
        Self {
            native: FacetLayout::row(),
        }
    }

    #[staticmethod]
    fn column() -> Self {
        Self {
            native: FacetLayout::column(),
        }
    }

    #[staticmethod]
    fn grid() -> Self {
        Self {
            native: FacetLayout::grid(),
        }
    }

    #[staticmethod]
    #[pyo3(signature = (columns))]
    fn wrap(columns: &Bound<'_, PyAny>) -> PyResult<Self> {
        let columns = crate::input::numeric_argument::<usize>(columns)?;
        Ok(Self {
            native: FacetLayout::wrap(columns).map_err(crate::native_error)?,
        })
    }
}

#[pymethods]
impl PyFacetCell {
    #[staticmethod]
    fn single(level: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: FacetCell::single(facet_key(level)?),
        })
    }

    #[staticmethod]
    fn grid(row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: parse_facet_grid(row, column)?,
        })
    }

    #[getter]
    fn single_level(&self) -> Option<PyFacetKey> {
        self.native
            .single_level()
            .cloned()
            .map(|native| PyFacetKey { native })
    }

    #[getter]
    fn grid_levels(&self) -> Option<(PyFacetKey, PyFacetKey)> {
        self.native.grid_levels().map(|(row, column)| {
            (
                PyFacetKey {
                    native: row.clone(),
                },
                PyFacetKey {
                    native: column.clone(),
                },
            )
        })
    }
}

#[pymethods]
impl PyPanelPath {
    #[staticmethod]
    fn root() -> Self {
        Self {
            native: PanelPath::root(),
        }
    }
    fn is_root(&self) -> bool {
        self.native.is_root()
    }
    #[pyo3(signature = (row, column=None))]
    fn panel(&self, row: &Bound<'_, PyAny>, column: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let native = if let Ok(name) = row.cast::<PyString>() {
            if column.is_some() {
                return Err(PyTypeError::new_err("a named panel takes no column"));
            }
            self.native.clone().panel_named(name.to_str()?)
        } else {
            let column = column
                .ok_or_else(|| PyTypeError::new_err("a grid panel requires row and column"))?;
            self.native
                .clone()
                .panel(nonnegative_index(row)?, nonnegative_index(column)?)
        };
        Ok(Self { native })
    }
    #[pyo3(
        signature = (level = omitted(), column = omitted(), *, row = omitted()),
        text_signature = "($self, level=..., column=..., *, row=...)"
    )]
    fn facet(
        &self,
        py: Python<'_>,
        level: Py<PyAny>,
        column: Py<PyAny>,
        row: Py<PyAny>,
    ) -> PyResult<Self> {
        let level = level.into_bound(py);
        let column = column.into_bound(py);
        let row = row.into_bound(py);
        let level_given = !is_omitted(&level);
        let column_given = !is_omitted(&column);
        let row_given = !is_omitted(&row);
        let cell = if level_given {
            if row_given {
                return Err(PyTypeError::new_err(
                    "facet accepts either one address or row and column, not both",
                ));
            }
            if column_given {
                parse_facet_grid(&level, &column)?
            } else {
                parse_facet_cell(&level)?
            }
        } else if row_given || column_given {
            if !(row_given && column_given) {
                return Err(PyTypeError::new_err(
                    "facet row and column must be supplied together",
                ));
            }
            parse_facet_grid(&row, &column)?
        } else {
            return Err(PyTypeError::new_err(
                "facet requires an address or row and column",
            ));
        };
        Ok(Self {
            native: self.native.clone().facet(cell),
        })
    }
    fn matrix(&self, x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().matrix(capture_key(x)?, capture_key(y)?),
        })
    }
    fn marginal(&self, region: &Bound<'_, PyAny>) -> PyResult<Self> {
        let region = match enum_value(region, LAYOUT, "MarginalRegion")?.as_str() {
            "joint" => MarginalRegion::Joint,
            "top" => MarginalRegion::Top,
            "right" => MarginalRegion::Right,
            _ => return Err(PyTypeError::new_err("unsupported marginal region")),
        };
        Ok(Self {
            native: self.native.clone().marginal(region),
        })
    }
    fn inset(&self, index: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().inset(nonnegative_index(index)?),
        })
    }
    fn upset_attribute(&self, index: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self
                .native
                .clone()
                .upset_attribute(nonnegative_index(index)?),
        })
    }
}

#[pymethods]
impl PyPanelSlot {
    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name()
    }
    #[getter]
    fn row(&self) -> usize {
        self.native.row()
    }
    #[getter]
    fn column(&self) -> usize {
        self.native.column()
    }
    #[getter]
    fn row_span(&self) -> usize {
        self.native.row_span()
    }
    #[getter]
    fn column_span(&self) -> usize {
        self.native.column_span()
    }
    #[getter]
    fn is_filled(&self) -> bool {
        self.native.is_filled()
    }
    #[getter]
    fn reservation(&self) -> Option<(f64, f64)> {
        self.native.reservation()
    }
}

pub(crate) fn parse_facet_cell(key: &Bound<'_, PyAny>) -> PyResult<FacetCell> {
    if let Ok(cell) = key.extract::<PyRef<'_, PyFacetCell>>() {
        return Ok(cell.native.clone());
    }
    if let Ok(level) = key.extract::<PyRef<'_, PyFacetKey>>() {
        return Ok(FacetCell::single(level.native.clone()));
    }
    if let Ok(tuple) = key.cast::<PyTuple>() {
        return match tuple.len() {
            1 => Ok(FacetCell::single(facet_key(&tuple.get_item(0)?)?)),
            2 => parse_facet_grid(&tuple.get_item(0)?, &tuple.get_item(1)?),
            _ => Err(PyTypeError::new_err(
                "facet address tuple requires one level or a (row, column) pair; use FacetKey.raw(tuple) or FacetCell.single(tuple) for one tuple-valued key",
            )),
        };
    }
    Ok(FacetCell::single(facet_key(key)?))
}

pub(crate) fn parse_facet_grid(
    row: &Bound<'_, PyAny>,
    column: &Bound<'_, PyAny>,
) -> PyResult<FacetCell> {
    Ok(FacetCell::grid(facet_key(row)?, facet_key(column)?))
}

pub(crate) fn parse_panel_selection(
    row: Option<&Bound<'_, PyAny>>,
    column: Option<&Bound<'_, PyAny>>,
    margins: bool,
) -> PyResult<PanelSelection> {
    let mut selection = PanelSelection::new().margins(margins);
    if let Some(row) = row.filter(|value| !value.is_none()) {
        selection = selection.row(facet_key(row)?);
    }
    if let Some(column) = column.filter(|value| !value.is_none()) {
        selection = selection.column(facet_key(column)?);
    }
    Ok(selection)
}

pub(crate) fn layer_slot_from_py(value: &Bound<'_, PyAny>) -> PyResult<LayerSlot> {
    layer_slot(value)
}

fn layer_slot(value: &Bound<'_, PyAny>) -> PyResult<LayerSlot> {
    if value.is_instance_of::<PyInt>() {
        Ok(LayerSlot::Added(nonnegative_index(value)?))
    } else {
        match enum_value(value, ELEMENTS, "LayerSlot")?.as_str() {
            "primary" => Ok(LayerSlot::Primary),
            _ => Err(PyTypeError::new_err("unsupported layer slot")),
        }
    }
}

pub(crate) fn layer_slot_object(py: Python<'_>, slot: LayerSlot) -> PyResult<Py<PyAny>> {
    match slot {
        LayerSlot::Primary => enum_member(py, ELEMENTS, "LayerSlot", "primary"),
        LayerSlot::Added(index) => Ok(index.into_pyobject(py)?.into_any().unbind()),
        _ => Err(PyTypeError::new_err("unsupported native layer slot")),
    }
}

#[pymethods]
impl PyElementRef {
    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.layer_slot() {
            Some(slot) => layer_slot_object(py, slot),
            None => Ok(py.None()),
        }
    }
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        crate::values::object_model::role_enum_object(py, self.native.role())
    }
    #[getter]
    fn side(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        crate::values::object_model::side_enum_object(py, self.native.side())
    }
    #[getter]
    fn axis(&self) -> Option<crate::values::numeric::coords::PyAxisRef> {
        self.native
            .axis()
            .cloned()
            .map(|native| crate::values::numeric::coords::PyAxisRef { native })
    }
    #[getter]
    fn selection(&self) -> Option<crate::values::object_model::PyElementSelection> {
        self.native
            .selection()
            .cloned()
            .map(|native| crate::values::object_model::PyElementSelection { native })
    }
    fn row_id(&self, id: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.row_id(nonnegative_index(id)?),
        })
    }
    fn row_slot(&self, slot: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.row_slot(nonnegative_index(slot)?),
        })
    }
    fn group(&self, key: &Bound<'_, PyAny>) -> PyResult<Self> {
        let gk = crate::values::object_model::extract_group_key(key)?;
        Ok(Self {
            native: self.native.group(gk),
        })
    }
    fn member(&self, key: &crate::values::object_model::PyMemberKey) -> Self {
        Self {
            native: self.native.member(key.native.clone()),
        }
    }
    fn declaration(&self) -> Self {
        Self {
            native: self.native.declaration(),
        }
    }
}

pub(crate) fn role(value: &Bound<'_, PyAny>) -> PyResult<DataRole> {
    DataRole::from_name(&enum_value(value, DATA, "DataRole")?)
        .ok_or_else(|| PyTypeError::new_err("unsupported native role"))
}

pub(crate) fn selector(value: &Bound<'_, PyAny>) -> PyResult<DataSelector> {
    if let Ok(reference) = value.extract::<PyRef<'_, PyDataRoleRef>>() {
        return Ok(reference.native.clone().into());
    }
    if value.is_instance_of::<PyString>() {
        return Ok(DataSelector::Named(value.extract()?));
    }
    Ok(DataSelector::Role(role(value)?))
}

fn role_object(py: Python<'_>, role: Option<DataRole>) -> PyResult<Py<PyAny>> {
    role.map_or_else(
        || Ok(py.None()),
        |role| enum_member(py, DATA, "DataRole", role.as_str()),
    )
}

pub(crate) fn roles_tuple<'py>(
    py: Python<'py>,
    roles: Vec<DataRoleInfo>,
    filter: Option<&Bound<'_, PyAny>>,
) -> PyResult<Bound<'py, PyTuple>> {
    let filter = filter.map(role).transpose()?;
    PyTuple::new(
        py,
        roles
            .into_iter()
            .filter(|info| filter.is_none() || info.role() == filter)
            .map(|native| PyDataRoleInfo { native })
            .collect::<Vec<_>>(),
    )
}

impl PyLayer {
    fn cleared() -> PyErr {
        pyo3::exceptions::PyRuntimeError::new_err(
            "this Layer has been cleared by garbage collection",
        )
    }

    pub(crate) fn snapshot_parts(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Layer, crate::callbacks::CallbackRoots)> {
        let native = self.native.as_ref().ok_or_else(Self::cleared)?;
        crate::callbacks::ensure_live(py, &self.roots)?;
        Ok((
            native.clone(),
            crate::callbacks::clone_roots(py, &self.roots)?,
        ))
    }

    pub(crate) fn snapshot_parts_with_inputs(
        &self,
        py: Python<'_>,
    ) -> PyResult<(
        Layer,
        crate::callbacks::CallbackRoots,
        crate::input::InputRoots,
    )> {
        let (native, roots) = self.snapshot_parts(py)?;
        Ok((native, roots, self.inputs.clone_ref(py)))
    }

    pub(crate) fn from_native_with_roots(
        native: Layer,
        roots: crate::callbacks::CallbackRoots,
    ) -> Self {
        Self {
            native: Some(native),
            roots,
            inputs: crate::input::InputRoots::default(),
        }
    }

    fn read(&self, selector: DataSelector) -> PyResult<PyDataValue> {
        self.native
            .as_ref()
            .ok_or_else(Self::cleared)?
            .values(selector)
            .map(|native| PyDataValue { native })
            .map_err(crate::native_error)
    }
}

fn py_opt_eq(py: Python<'_>, a: Option<&Py<PyAny>>, b: Option<&Py<PyAny>>) -> PyResult<bool> {
    match (a, b) {
        (None, None) => Ok(true),
        (Some(x), Some(y)) => x.bind(py).eq(y.bind(py)),
        _ => Ok(false),
    }
}

fn crossbar_specs_equal(
    py: Python<'_>,
    a: &crate::values::elements::CrossbarColumnSpecs,
    b: &crate::values::elements::CrossbarColumnSpecs,
) -> PyResult<bool> {
    Ok(py_opt_eq(py, a.x.as_ref(), b.x.as_ref())?
        && py_opt_eq(py, a.lower.as_ref(), b.lower.as_ref())?
        && py_opt_eq(py, a.middle.as_ref(), b.middle.as_ref())?
        && py_opt_eq(py, a.upper.as_ref(), b.upper.as_ref())?
        && py_opt_eq(py, a.notch_lower.as_ref(), b.notch_lower.as_ref())?
        && py_opt_eq(py, a.notch_upper.as_ref(), b.notch_upper.as_ref())?
        && py_opt_eq(py, a.body_width.as_ref(), b.body_width.as_ref())?)
}

fn check_layer_kwarg_conflict(
    py: Python<'_>,
    role: &str,
    layer_kwarg: Option<&Bound<'_, PyAny>>,
    elem_spec: Option<&Py<PyAny>>,
) -> PyResult<()> {
    if let (Some(lk), Some(es)) = (layer_kwarg, elem_spec) {
        if !lk.eq(es.bind(py))? {
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "conflicting crossbar binding for role `{role}` between Layer keyword and Element.crossbar; bind on one place or use separate Layer() calls"
            )));
        }
    }
    Ok(())
}

type CollectedElements = (
    Vec<lichtung_plot::Element>,
    crate::callbacks::CallbackRoots,
    Vec<(usize, crate::values::elements::CrossbarColumnSpecs)>,
);

fn collect_elements(py: Python<'_>, elements: &Bound<'_, PyAny>) -> PyResult<CollectedElements> {
    use crate::values::elements::PyElement;
    if let Ok(single) = elements.extract::<PyRef<'_, PyElement>>() {
        let (native, roots) = single.snapshot(py)?;
        let cols = single
            .crossbar_columns(py)
            .into_iter()
            .map(|c| (0, c))
            .collect();
        return Ok((vec![native], roots, cols));
    }
    let mut out = Vec::new();
    let mut roots = Vec::new();
    let mut cols = Vec::new();
    for item in elements.try_iter()? {
        let el = item?.extract::<PyRef<'_, PyElement>>()?;
        let (native, child_roots) = el.snapshot(py)?;
        if let Some(c) = el.crossbar_columns(py) {
            cols.push((out.len(), c));
        }
        out.push(native);
        roots.extend(child_roots);
    }
    Ok((out, roots, cols))
}

#[pymethods]
impl PyLayer {
    #[staticmethod]
    #[pyo3(signature=(shapes,*,source_rows=None))]
    fn geometry(
        py: Python<'_>,
        shapes: &crate::values::elements::PyGeometry2D,
        source_rows: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut layer = Layer::geometry(shapes.native.clone()).map_err(crate::native_error)?;
        if let Some(rows) = source_rows {
            let ids =
                crate::values::elements::bind_layer_source_rows(None, None, rows, "source_rows")?;
            layer = layer.source_rows(ids).map_err(crate::native_error)?;
        }
        Ok(Self {
            native: Some(layer),
            roots: Vec::new(),
            inputs: shapes.inputs.clone_ref(py),
        })
    }

    #[new]
    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        clippy::similar_names,
        reason = "public Layer keywords include stat and the arc start"
    )]
    #[pyo3(signature = (
        elements,
        *,
        stat=None,
        weights=None,
        weight_kind="case",
        sampling_units=None,
        compare_key=None,
        data=None,
        x=None,
        y=None,
        hue=None,
        group=None,
        source_rows=None,
        x0=None,
        y0=None,
        x1=None,
        y1=None,
        lower=None,
        middle=None,
        upper=None,
        notch_lower=None,
        notch_upper=None,
        body_width=None,
        position=None,
        text=None,
        cx=None,
        cy=None,
        radius=None,
        start=None,
        stop=None,
        sweep=None,
        angle_unit="degree",
        name=None,
        clip=None,
        transform=None,
        x_axis=None,
        y_axis=None,
        point_color=None,
        point_size=None,
        line_width=None,
        include_in_domain=true,
        visible=true,
    ))]
    fn new(
        py: Python<'_>,
        elements: &Bound<'_, PyAny>,
        stat: Option<&Bound<'_, PyStat>>,
        weights: Option<&Bound<'_, PyAny>>,
        weight_kind: &str,
        sampling_units: Option<&Bound<'_, PyAny>>,
        compare_key: Option<&Bound<'_, PyAny>>,
        data: Option<&Bound<'_, PyAny>>,
        x: Option<&Bound<'_, PyAny>>,
        y: Option<&Bound<'_, PyAny>>,
        hue: Option<&Bound<'_, PyAny>>,
        group: Option<&Bound<'_, PyAny>>,
        source_rows: Option<&Bound<'_, PyAny>>,
        x0: Option<&Bound<'_, PyAny>>,
        y0: Option<&Bound<'_, PyAny>>,
        x1: Option<&Bound<'_, PyAny>>,
        y1: Option<&Bound<'_, PyAny>>,
        lower: Option<&Bound<'_, PyAny>>,
        middle: Option<&Bound<'_, PyAny>>,
        upper: Option<&Bound<'_, PyAny>>,
        notch_lower: Option<&Bound<'_, PyAny>>,
        notch_upper: Option<&Bound<'_, PyAny>>,
        body_width: Option<&Bound<'_, PyAny>>,
        position: Option<&Bound<'_, PyAny>>,
        text: Option<&Bound<'_, PyAny>>,
        cx: Option<&Bound<'_, PyAny>>,
        cy: Option<&Bound<'_, PyAny>>,
        radius: Option<&Bound<'_, PyAny>>,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
        sweep: Option<&Bound<'_, PyAny>>,
        angle_unit: &str,
        name: Option<String>,
        clip: Option<&Bound<'_, PyAny>>,
        transform: Option<&Bound<'_, PyAny>>,
        x_axis: Option<&Bound<'_, PyAny>>,
        y_axis: Option<&Bound<'_, PyAny>>,
        point_color: Option<&Bound<'_, PyAny>>,
        point_size: Option<&Bound<'_, PyAny>>,
        line_width: Option<&Bound<'_, PyAny>>,
        include_in_domain: bool,
        visible: bool,
    ) -> PyResult<Self> {
        use crate::values::elements::{
            bind_layer_axis, bind_layer_category, bind_layer_frequency, bind_layer_numeric,
            bind_layer_source_rows, extract_clip, extract_transform,
        };
        use crate::values::numeric::coords::extract_axis_ref;

        let frequency = match weight_kind {
            "case" => false,
            "frequency" => true,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "layer weight_kind must be 'case' or 'frequency'",
                ))
            }
        };
        if frequency && weights.is_none() {
            return Err(PyTypeError::new_err(
                "frequency weights require exact integer values",
            ));
        }
        let (mut els, mut roots, crossbar_cols) = collect_elements(py, elements)?;
        let mut table_binder = data
            .map(crate::input::LayerBinder::try_new)
            .transpose()?
            .flatten();
        let mapping_ref = if table_binder.is_none() {
            data.map(crate::input::mapping_source_ref)
                .transpose()?
                .flatten()
        } else {
            None
        };
        macro_rules! l_axis {
            ($spec:expr, $role:expr) => {
                match &mut table_binder {
                    Some(binder) => binder.axis($spec, $role)?,
                    None => bind_layer_axis(data, mapping_ref.as_ref(), $spec, $role)?,
                }
            };
        }
        macro_rules! l_num {
            ($spec:expr, $role:expr) => {
                match &mut table_binder {
                    Some(binder) => binder.numeric($spec, $role)?,
                    None => bind_layer_numeric(data, mapping_ref.as_ref(), $spec, $role)?,
                }
            };
        }
        macro_rules! l_cat {
            ($spec:expr, $role:expr) => {
                match &mut table_binder {
                    Some(binder) => binder.category($spec, $role)?,
                    None => bind_layer_category(data, mapping_ref.as_ref(), $spec, $role)?,
                }
            };
        }
        macro_rules! l_key {
            ($spec:expr, $role:expr) => {
                match &mut table_binder {
                    Some(binder) => binder.discrete_key($spec, $role)?,
                    None => bind_layer_category(data, mapping_ref.as_ref(), $spec, $role)?,
                }
            };
        }
        let mut shared_crossbar_cols: Option<crate::values::elements::CrossbarColumnSpecs> = None;
        if !crossbar_cols.is_empty() {
            if data.is_none() {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "Element.crossbar column bindings require data= on Layer or area.add(..., data=d)",
                ));
            }
            for (_, cols) in &crossbar_cols {
                check_layer_kwarg_conflict(py, "x", x, cols.x.as_ref())?;
                check_layer_kwarg_conflict(py, "lower", lower, cols.lower.as_ref())?;
                check_layer_kwarg_conflict(py, "middle", middle, cols.middle.as_ref())?;
                check_layer_kwarg_conflict(py, "upper", upper, cols.upper.as_ref())?;
                check_layer_kwarg_conflict(
                    py,
                    "notch_lower",
                    notch_lower,
                    cols.notch_lower.as_ref(),
                )?;
                check_layer_kwarg_conflict(
                    py,
                    "notch_upper",
                    notch_upper,
                    cols.notch_upper.as_ref(),
                )?;
                check_layer_kwarg_conflict(py, "body_width", body_width, cols.body_width.as_ref())?;
            }
            let all_identical = crossbar_cols.iter().skip(1).try_fold(true, |acc, (_, c)| {
                Ok::<bool, PyErr>(acc && crossbar_specs_equal(py, &crossbar_cols[0].1, c)?)
            })?;
            if all_identical {
                shared_crossbar_cols = crossbar_cols.into_iter().next().map(|(_, c)| c);
            } else {
                for (idx, cols) in crossbar_cols {
                    let xv = cols.x.as_ref().ok_or_else(|| {
                        pyo3::exceptions::PyValueError::new_err(
                            "Element.crossbar column bindings require x, lower, middle, and upper",
                        )
                    })?;
                    let lov = cols.lower.as_ref().ok_or_else(|| {
                        pyo3::exceptions::PyValueError::new_err(
                            "Element.crossbar column bindings require x, lower, middle, and upper",
                        )
                    })?;
                    let midv = cols.middle.as_ref().ok_or_else(|| {
                        pyo3::exceptions::PyValueError::new_err(
                            "Element.crossbar column bindings require x, lower, middle, and upper",
                        )
                    })?;
                    let hiv = cols.upper.as_ref().ok_or_else(|| {
                        pyo3::exceptions::PyValueError::new_err(
                            "Element.crossbar column bindings require x, lower, middle, and upper",
                        )
                    })?;
                    let bound_x = l_axis!(xv.bind(py), "x");
                    let bound_lo = l_num!(lov.bind(py), "lower");
                    let bound_mid = l_num!(midv.bind(py), "middle");
                    let bound_hi = l_num!(hiv.bind(py), "upper");
                    let bound_notches = match (&cols.notch_lower, &cols.notch_upper) {
                        (Some(nlo), Some(nhi)) => Some((
                            l_num!(nlo.bind(py), "notch_lower"),
                            l_num!(nhi.bind(py), "notch_upper"),
                        )),
                        (None, None) => None,
                        _ => {
                            return Err(pyo3::exceptions::PyValueError::new_err(
                                "crossbar notches require both notch_lower and notch_upper",
                            ));
                        }
                    };
                    let bound_bw = cols
                        .body_width
                        .as_ref()
                        .map(|bw| {
                            let vals = l_num!(bw.bind(py), "body_width");
                            lichtung_plot::plots::MarkWidth::data(vals).map_err(crate::native_error)
                        })
                        .transpose()?;
                    let slot = std::mem::replace(&mut els[idx], lichtung_plot::Element::point());
                    els[idx] = slot
                        .bind_crossbar_data(
                            bound_x,
                            bound_lo,
                            bound_mid,
                            bound_hi,
                            bound_notches,
                            bound_bw,
                        )
                        .map_err(crate::native_error)?;
                }
            }
        }
        let mut layer = Layer::new(els);
        if let Some(stat) = stat {
            let value = stat.try_borrow()?;
            layer = layer
                .stat(value.native.clone())
                .map_err(crate::native_error)?;
            roots.extend(crate::callbacks::clone_live_roots(py, &value.roots)?);
        }
        if let Some(n) = name {
            layer = layer.name(n).map_err(crate::native_error)?;
        }
        if let Some(v) = x {
            layer = layer.x(l_axis!(v, "x")).map_err(crate::native_error)?;
        }
        if let Some(v) = y {
            layer = layer.y(l_axis!(v, "y")).map_err(crate::native_error)?;
        }
        if let Some(w) = weights {
            let values = if frequency {
                lichtung_plot::stats::FitWeights::Frequency(match &mut table_binder {
                    Some(binder) => binder.frequency(w, "weights")?,
                    None => bind_layer_frequency(data, mapping_ref.as_ref(), w, "weights")?,
                })
            } else {
                if w.is_instance_of::<crate::values::data::PyIntegerValues>() {
                    return Err(PyTypeError::new_err(
                        "weights: case weights require NumericValues; use weight_kind='frequency' for IntegerValues",
                    ));
                }
                lichtung_plot::stats::FitWeights::Numeric(l_num!(w, "weights"))
            };
            layer = layer.weights(values).map_err(crate::native_error)?;
        }
        if let Some(u) = sampling_units {
            let values = match &mut table_binder {
                Some(binder) => binder.sampling_units(u, "sampling_units")?,
                None => bind_layer_category(data, mapping_ref.as_ref(), u, "sampling_units")?,
            };
            layer = layer.sampling_units(values).map_err(crate::native_error)?;
        }
        if let Some(k) = compare_key {
            layer = layer
                .compare_key(l_axis!(k, "compare_key"))
                .map_err(crate::native_error)?;
        }
        if let Some(v) = hue {
            layer = layer.hue(l_key!(v, "hue")).map_err(crate::native_error)?;
        }
        if let Some(v) = group {
            layer = layer
                .group(l_key!(v, "group"))
                .map_err(crate::native_error)?;
        }
        if let Some(v) = source_rows {
            let sr = match &mut table_binder {
                Some(binder) => binder.source_rows(v)?,
                None => bind_layer_source_rows(data, mapping_ref.as_ref(), v, "source_rows")?,
            };
            layer = layer.source_rows(sr).map_err(crate::native_error)?;
        }
        if x0.is_some() || y0.is_some() || x1.is_some() || y1.is_some() {
            let (Some(sx0), Some(sy0), Some(sx1), Some(sy1)) = (x0, y0, x1, y1) else {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "Layer endpoints require all four of x0, y0, x1, y1",
                ));
            };
            layer = layer
                .endpoints(
                    l_axis!(sx0, "x0"),
                    l_axis!(sy0, "y0"),
                    l_axis!(sx1, "x1"),
                    l_axis!(sy1, "y1"),
                )
                .map_err(crate::native_error)?;
        }
        if let Some(v) = lower {
            layer = layer
                .lower(l_num!(v, "lower"))
                .map_err(crate::native_error)?;
        }
        if let Some(v) = middle {
            layer = layer
                .middle(l_num!(v, "middle"))
                .map_err(crate::native_error)?;
        }
        if let Some(v) = upper {
            layer = layer
                .upper(l_num!(v, "upper"))
                .map_err(crate::native_error)?;
        }
        if notch_lower.is_some() != notch_upper.is_some() {
            let missing = if notch_lower.is_none() {
                "notch_lower"
            } else {
                "notch_upper"
            };
            return Err(pyo3::exceptions::PyValueError::new_err(format!(
                "Layer notches require both notch_lower and notch_upper (missing role `{missing}`)"
            )));
        }
        if let (Some(nlo), Some(nhi)) = (notch_lower, notch_upper) {
            layer = layer
                .notches(l_num!(nlo, "notch_lower"), l_num!(nhi, "notch_upper"))
                .map_err(crate::native_error)?;
        }
        if let Some(bw) = body_width {
            let mw = crate::values::elements::extract_crossbar_body_width(bw)?;
            layer = layer.body_width(mw).map_err(crate::native_error)?;
        }
        if let Some(pos) = position {
            let pos_ref = pos.extract::<PyRef<'_, crate::values::moves::PyPosition>>()?;
            layer = layer
                .position(pos_ref.0.clone())
                .map_err(crate::native_error)?;
        }
        if let Some(cols) = shared_crossbar_cols {
            if x.is_none() {
                if let Some(v) = cols.x {
                    let b = v.bind(py);
                    layer = layer.x(l_axis!(b, "x")).map_err(crate::native_error)?;
                }
            }
            if lower.is_none() {
                if let Some(v) = cols.lower {
                    let b = v.bind(py);
                    layer = layer
                        .lower(l_num!(b, "lower"))
                        .map_err(crate::native_error)?;
                }
            }
            if middle.is_none() {
                if let Some(v) = cols.middle {
                    let b = v.bind(py);
                    layer = layer
                        .middle(l_num!(b, "middle"))
                        .map_err(crate::native_error)?;
                }
            }
            if upper.is_none() {
                if let Some(v) = cols.upper {
                    let b = v.bind(py);
                    layer = layer
                        .upper(l_num!(b, "upper"))
                        .map_err(crate::native_error)?;
                }
            }
            if notch_lower.is_none() && notch_upper.is_none() {
                if let (Some(nlo), Some(nhi)) = (cols.notch_lower, cols.notch_upper) {
                    let b_lo = nlo.bind(py);
                    let b_hi = nhi.bind(py);
                    layer = layer
                        .notches(l_num!(b_lo, "notch_lower"), l_num!(b_hi, "notch_upper"))
                        .map_err(crate::native_error)?;
                }
            }
            if body_width.is_none() {
                if let Some(bw) = cols.body_width {
                    let b = bw.bind(py);
                    let vals = l_num!(b, "body_width");
                    let mw =
                        lichtung_plot::plots::MarkWidth::data(vals).map_err(crate::native_error)?;
                    layer = layer.body_width(mw).map_err(crate::native_error)?;
                }
            }
        }
        if let Some(v) = text {
            layer = layer.text(l_cat!(v, "text")).map_err(crate::native_error)?;
        }
        if cx.is_some()
            || cy.is_some()
            || radius.is_some()
            || start.is_some()
            || stop.is_some()
            || sweep.is_some()
        {
            let (Some(acx), Some(acy), Some(ar), Some(ast)) = (cx, cy, radius, start) else {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "Layer arc columns require cx, cy, radius, start, and exactly one of stop or sweep",
                ));
            };
            let unit = lichtung_plot::elements::AngleUnit::parse_str(angle_unit)
                .map_err(crate::native_error)?;
            match (stop, sweep) {
                (Some(aen), None) => {
                    layer = layer
                        .arc_stop(
                            l_axis!(acx, "cx"),
                            l_axis!(acy, "cy"),
                            l_num!(ar, "radius"),
                            l_num!(ast, "start"),
                            l_num!(aen, "stop"),
                            unit,
                        )
                        .map_err(crate::native_error)?;
                }
                (None, Some(asw)) => {
                    layer = layer
                        .arc_sweep(
                            l_axis!(acx, "cx"),
                            l_axis!(acy, "cy"),
                            l_num!(ar, "radius"),
                            l_num!(ast, "start"),
                            l_num!(asw, "sweep"),
                            unit,
                        )
                        .map_err(crate::native_error)?;
                }
                _ => {
                    return Err(pyo3::exceptions::PyValueError::new_err(
                        "Layer arc columns require exactly one of stop= or sweep=",
                    ));
                }
            }
        }
        if let Some(c) = clip {
            layer = layer.clip(extract_clip(c)?).map_err(crate::native_error)?;
        }
        if let Some(t) = transform {
            layer = layer
                .transform(extract_transform(t)?)
                .map_err(crate::native_error)?;
        }
        if let Some(ax) = x_axis {
            layer = layer
                .x_axis(extract_axis_ref(ax)?)
                .map_err(crate::native_error)?;
        }
        if let Some(ay) = y_axis {
            layer = layer
                .y_axis(extract_axis_ref(ay)?)
                .map_err(crate::native_error)?;
        }
        if let Some(pc) = point_color {
            let (ch, ch_roots) =
                crate::values::object_model::extract_color_channel_with_roots(py, pc)?;
            roots.extend(ch_roots);
            layer = layer.point_color(ch).map_err(crate::native_error)?;
        }
        if let Some(ps) = point_size {
            let pair = ps.cast::<PyTuple>().map_err(|_| {
                PyTypeError::new_err("Layer point_size must be a (values, SizeScale) tuple")
            })?;
            if pair.len() != 2 {
                return Err(PyTypeError::new_err(
                    "Layer point_size must be a (values, SizeScale) tuple",
                ));
            }
            let vals = l_num!(&pair.get_item(0)?, "point_size");
            let scale = pair
                .get_item(1)?
                .extract::<PyRef<'_, crate::values::numeric::coords::PySizeScale>>()?;
            layer = layer
                .point_size(vals, scale.native.clone())
                .map_err(crate::native_error)?;
        }
        if let Some(lw) = line_width {
            let pair = lw.cast::<PyTuple>().map_err(|_| {
                PyTypeError::new_err("Layer line_width must be a (values, WidthScale) tuple")
            })?;
            if pair.len() != 2 {
                return Err(PyTypeError::new_err(
                    "Layer line_width must be a (values, WidthScale) tuple",
                ));
            }
            let vals = l_num!(&pair.get_item(0)?, "line_width");
            let scale = pair
                .get_item(1)?
                .extract::<PyRef<'_, crate::values::numeric::coords::PyWidthScale>>()?;
            layer = layer
                .line_width(vals, scale.native.clone())
                .map_err(crate::native_error)?;
        }
        if !include_in_domain {
            layer = layer
                .include_in_domain(false)
                .map_err(crate::native_error)?;
        }
        if !visible {
            layer = layer.visible(false).map_err(crate::native_error)?;
        }
        let inputs = match table_binder {
            Some(binder) => binder.finish()?,
            None => crate::input::InputRoots::from_source_with_ref(data, mapping_ref),
        };
        Ok(Self {
            native: Some(layer),
            roots,
            inputs,
        })
    }

    fn copy(&self, py: Python<'_>) -> PyResult<Self> {
        let (native, roots, inputs) = self.snapshot_parts_with_inputs(py)?;
        Ok(Self {
            native: Some(native),
            roots,
            inputs,
        })
    }

    fn get_stat(&self, py: Python<'_>) -> PyResult<Option<PyStat>> {
        let layer = self.native.as_ref().ok_or_else(Self::cleared)?;
        layer
            .get_stat()
            .map(|stat| {
                let roots =
                    crate::callbacks::ElementCallbacks::index(py, &self.roots)?.stat(py, stat)?;
                Ok(PyStat {
                    native: stat.clone(),
                    roots,
                })
            })
            .transpose()
    }

    fn stat<'py>(slf: &Bound<'py, Self>, stat: &PyStat) -> PyResult<Bound<'py, Self>> {
        let py = slf.py();
        let (native, mut roots) = slf.try_borrow()?.snapshot_parts(py)?;
        let updated = native
            .stat(stat.native.clone())
            .map_err(crate::native_error)?;
        roots.extend(crate::callbacks::clone_live_roots(py, &stat.roots)?);
        let kept = crate::callbacks::ElementCallbacks::index(py, &roots)?.layer(py, &updated)?;
        let retired = {
            let mut inner = slf.try_borrow_mut()?;
            (
                inner.native.replace(updated),
                std::mem::replace(&mut inner.roots, kept),
            )
        };
        drop(retired);
        Ok(slf.clone())
    }

    #[pyo3(signature=(*,group=None,cancel=None))]
    fn stat_result<'py>(
        slf: &Bound<'py, Self>,
        group: Option<&Bound<'py, PyAny>>,
        cancel: Option<PyRef<'_, crate::operation::PyCancelToken>>,
    ) -> PyResult<PyStatResult> {
        let py = slf.py();
        let group = group
            .map(crate::values::object_model::extract_group_key)
            .transpose()?;
        let (layer, roots) = slf.try_borrow()?.snapshot_parts(py)?;
        let native = crate::callbacks::with_operation(
            py,
            roots,
            None,
            crate::operation::options(cancel),
            move |options| match group {
                Some(group) => layer.stat_result_group_with_operation(&group, options),
                None => layer.stat_result_with_operation(options),
            },
        )?;
        Ok(PyStatResult { native })
    }

    fn set_elements<'py>(
        slf: &Bound<'py, Self>,
        elements: &Bound<'_, PyAny>,
    ) -> PyResult<Bound<'py, Self>> {
        let py = slf.py();
        let (native, existing_roots) = slf.try_borrow()?.snapshot_parts(py)?;
        let (els, mut new_roots, crossbar_cols) = collect_elements(py, elements)?;
        if !crossbar_cols.is_empty() {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "set_elements() cannot attach unbound Element.crossbar column selectors; construct a Layer with data= instead",
            ));
        }
        let updated = native.set_elements(els).map_err(crate::native_error)?;
        new_roots.extend(existing_roots);
        let new_roots =
            crate::callbacks::ElementCallbacks::index(py, &new_roots)?.layer(py, &updated)?;
        let retired = {
            let mut inner = slf.try_borrow_mut()?;
            (
                inner.native.replace(updated),
                std::mem::replace(&mut inner.roots, new_roots),
            )
        };
        drop(retired);
        Ok(slf.clone())
    }

    #[getter(get_name)]
    fn get_name(&self) -> PyResult<Option<String>> {
        Ok(self
            .native
            .as_ref()
            .ok_or_else(Self::cleared)?
            .get_name()
            .map(str::to_owned))
    }

    fn get_elements<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let native = self.native.as_ref().ok_or_else(Self::cleared)?;
        crate::values::elements::PyElement::selected_children(
            py,
            native.get_elements().as_deref(),
            &self.roots,
        )
    }

    fn properties(
        &self,
        py: Python<'_>,
    ) -> PyResult<crate::values::object_model::PyElementProperties> {
        let native = self.native.as_ref().ok_or_else(Self::cleared)?;
        let props = native.properties();
        let kept = crate::callbacks::ElementCallbacks::properties(py, &props, || Ok(&self.roots))?;
        Ok(crate::values::object_model::PyElementProperties::from_parts(props, kept))
    }

    #[getter]
    fn reference(&self) -> PyResult<PyElementRef> {
        Ok(PyElementRef {
            native: self
                .native
                .as_ref()
                .ok_or_else(Self::cleared)?
                .reference()
                .clone(),
        })
    }

    fn get_point_labels(&self) -> PyResult<Option<super::super::elements::PyPointLabels>> {
        let layer = self.native.as_ref().ok_or_else(Self::cleared)?;
        Ok(layer
            .get_point_labels()
            .cloned()
            .map(super::super::elements::PyPointLabels))
    }

    fn get_point_target(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let layer = self.native.as_ref().ok_or_else(Self::cleared)?;
        crate::values::object_model::optional_view_target_object(
            py,
            layer.get_point_target(),
            "point",
        )
    }

    fn get_annotation_target(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let layer = self.native.as_ref().ok_or_else(Self::cleared)?;
        crate::values::object_model::optional_view_target_object(
            py,
            layer.get_annotation_target(),
            "annotation",
        )
    }

    fn get_point_split(&self) -> PyResult<Option<crate::values::significance::PyFacetBinding>> {
        let layer = self.native.as_ref().ok_or_else(Self::cleared)?;
        Ok(layer
            .get_point_split()
            .cloned()
            .map(|native| crate::values::significance::PyFacetBinding { native }))
    }

    fn get_significance<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .as_ref()
            .ok_or_else(Self::cleared)?
            .get_significance()
            .map(|annotations| {
                PyTuple::new(
                    py,
                    annotations.iter().cloned().map(|native| {
                        crate::values::significance::PySignificanceAnnotation { native }
                    }),
                )
            })
            .transpose()
    }

    fn get_significance_layout(
        &self,
    ) -> PyResult<Option<crate::values::significance::PySignificanceLayout>> {
        Ok(self
            .native
            .as_ref()
            .ok_or_else(Self::cleared)?
            .get_significance_layout()
            .map(|native| crate::values::significance::PySignificanceLayout { native }))
    }

    #[pyo3(signature=(*, role=None))]
    fn data_roles<'py>(
        &self,
        py: Python<'py>,
        role: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        roles_tuple(
            py,
            self.native.as_ref().ok_or_else(Self::cleared)?.data_roles(),
            role,
        )
    }

    fn values(&self, value: &Bound<'_, PyAny>) -> PyResult<PyDataValue> {
        self.read(selector(value)?)
    }
    fn numeric(&self, value: &Bound<'_, PyAny>) -> PyResult<PyNumericValues> {
        self.values(value)?.numeric()
    }
    fn integer(&self, value: &Bound<'_, PyAny>) -> PyResult<PyIntegerValues> {
        self.values(value)?.integer()
    }
    fn category(&self, value: &Bound<'_, PyAny>) -> PyResult<PyCategoryValues> {
        self.values(value)?.category()
    }
    fn boolean(&self, value: &Bound<'_, PyAny>) -> PyResult<PyBooleanValues> {
        self.values(value)?.boolean()
    }
    fn axis(&self, value: &Bound<'_, PyAny>) -> PyResult<PyAxisValues> {
        self.values(value)?.axis()
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: pyo3::PyVisit<'_>) -> Result<(), pyo3::PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        self.inputs.traverse(&visit)?;
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) {
        let dropped = if let Ok(mut inner) = slf.try_borrow_mut() {
            Some((
                inner.native.take(),
                std::mem::take(&mut inner.roots),
                std::mem::take(&mut inner.inputs),
            ))
        } else {
            None
        };
        drop(dropped);
    }
}

#[pymethods]
impl PyDataRoleRef {
    #[getter]
    fn group_key(&self) -> Option<PyGroupKey> {
        self.native
            .group_key()
            .cloned()
            .map(|native| PyGroupKey { native })
    }
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        role_object(py, self.native.role())
    }
    #[getter]
    fn owner(&self) -> Option<PyElementRef> {
        self.native
            .owner()
            .cloned()
            .map(|native| PyElementRef { native })
    }
    #[getter]
    fn domain(&self) -> Option<PyDataDomainRef> {
        self.native
            .domain()
            .cloned()
            .map(|native| PyDataDomainRef { native })
    }
}
#[pymethods]
impl PyDataDomainRef {
    #[getter]
    fn owner(&self) -> Option<PyElementRef> {
        self.native
            .owner()
            .cloned()
            .map(|native| PyElementRef { native })
    }
    #[getter]
    fn group_key(&self) -> Option<PyGroupKey> {
        self.native
            .group_key()
            .cloned()
            .map(|native| PyGroupKey { native })
    }
}

pub(crate) fn axis_type(
    py: Python<'_>,
    kind: Option<data::AxisValueType>,
) -> PyResult<Option<Py<PyAny>>> {
    kind.map(|kind| {
        let name = match kind {
            data::AxisValueType::Numeric => "numeric",
            data::AxisValueType::Category => "category",
            data::AxisValueType::Keys => "keys",
            data::AxisValueType::Date => "date",
            data::AxisValueType::Instant => "instant",
            data::AxisValueType::Duration => "duration",
            _ => return Err(PyTypeError::new_err("unsupported native axis type")),
        };
        enum_member(py, DATA, "AxisValueType", name)
    })
    .transpose()
}

fn shape_tuple<'py>(
    py: Python<'py>,
    shape: Option<&[usize]>,
) -> PyResult<Option<Bound<'py, PyTuple>>> {
    shape.map(|shape| PyTuple::new(py, shape)).transpose()
}

#[pymethods]
impl PyDataRoleInfo {
    #[getter]
    fn cf_reference(&self) -> Option<super::PyCfTimeReference> {
        self.native
            .cf_reference()
            .cloned()
            .map(super::PyCfTimeReference)
    }
    #[getter]
    fn unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native.unit().map(Into::into)
    }

    #[getter]
    fn unit_declaration(&self) -> Option<&str> {
        self.native
            .unit()
            .map(lichtung_plot::units::Unit::expression)
    }

    #[getter]
    fn reference(&self) -> PyDataRoleRef {
        PyDataRoleRef {
            native: self.native.reference().clone(),
        }
    }
    #[getter]
    fn role(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        role_object(py, self.native.role())
    }
    #[getter]
    fn plot_kind(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .plot_kind()
            .map(|kind| enum_member(py, "lichtung_plot.plots", "PlotKind", kind.name()))
            .transpose()
    }
    #[getter]
    fn value_type(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(py, DATA, "DataValueType", self.native.value_type().as_str())
    }
    #[getter]
    fn array_type(&self) -> Option<PyArrayValueType> {
        self.native
            .array_type()
            .map(|native| PyArrayValueType { native })
    }
    #[getter]
    fn axis_type(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        axis_type(py, self.native.axis_type())
    }
    #[getter]
    fn shape<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        shape_tuple(py, self.native.shape())
    }
    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name()
    }
    #[getter]
    fn domain(&self) -> Option<PyDataDomainRef> {
        self.native
            .domain()
            .cloned()
            .map(|native| PyDataDomainRef { native })
    }
    #[getter]
    fn domains<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .domains()
                .iter()
                .cloned()
                .map(|native| PyDataDomainInfo { native }),
        )
    }
    #[getter]
    fn source(&self) -> Option<PyDataSourceRef> {
        self.native
            .source()
            .cloned()
            .map(|native| PyDataSourceRef { native })
    }
    #[getter]
    fn selector(&self) -> Option<PyBindingSelector> {
        self.native
            .selector()
            .cloned()
            .map(|native| PyBindingSelector { native })
    }
}

pub(crate) fn rows_tuple<'py>(
    py: Python<'py>,
    rows: Option<&data::SourceRows>,
) -> PyResult<Option<Bound<'py, PyTuple>>> {
    rows.map(|rows| PyTuple::new(py, rows.iter())).transpose()
}

#[pymethods]
impl PyDataDomainInfo {
    #[getter]
    fn reference(&self) -> PyDataDomainRef {
        PyDataDomainRef {
            native: self.native.reference().clone(),
        }
    }
    #[getter]
    fn shape<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.native.shape())
    }
    #[getter]
    fn keys(&self) -> Option<PyRawKeyValues> {
        self.native
            .keys()
            .cloned()
            .map(|native| PyRawKeyValues { native })
    }
    #[getter]
    fn axis_keys<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .axis_keys()
            .map(|keys| {
                PyTuple::new(
                    py,
                    keys.iter().cloned().map(|native| PyRawKeyValues { native }),
                )
            })
            .transpose()
    }
    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        rows_tuple(py, self.native.source_rows())
    }
    #[getter]
    fn components<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .components()
                .iter()
                .cloned()
                .map(|native| PyDataComponentInfo { native }),
        )
    }
}

#[pymethods]
impl PyDataComponentInfo {
    #[getter]
    fn cf_reference(&self) -> Option<super::PyCfTimeReference> {
        self.native
            .cf_reference()
            .cloned()
            .map(super::PyCfTimeReference)
    }
    #[getter]
    fn unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native.unit().map(Into::into)
    }

    #[getter]
    fn unit_declaration(&self) -> Option<&str> {
        self.native
            .unit()
            .map(lichtung_plot::units::Unit::expression)
    }

    #[getter]
    fn path<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .path()
                .iter()
                .cloned()
                .map(|native| PyComponentPathPart { native }),
        )
    }
    #[getter]
    fn name(&self) -> Option<&str> {
        self.native.name()
    }
    #[getter]
    fn value_type(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .value_type()
            .map(|kind| enum_member(py, DATA, "DataValueType", kind.as_str()))
            .transpose()
    }
    #[getter]
    fn array_type(&self) -> Option<PyArrayValueType> {
        self.native
            .array_type()
            .map(|native| PyArrayValueType { native })
    }
    #[getter]
    fn axis_type(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        axis_type(py, self.native.axis_type())
    }
    #[getter]
    fn shape<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        shape_tuple(py, self.native.shape())
    }
    #[getter]
    fn nullable(&self) -> bool {
        self.native.nullable()
    }
    #[getter]
    fn has_nulls(&self) -> bool {
        self.native.has_nulls()
    }
    #[getter]
    fn sources<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .sources()
                .iter()
                .cloned()
                .map(|native| PyDataSourceInfo { native }),
        )
    }
}

#[pymethods]
impl PyComponentPathPart {
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            DATA,
            "ComponentPathKind",
            match self.native {
                ComponentPathPart::Field(_) => "field",
                ComponentPathPart::Index(_) => "index",
                ComponentPathPart::Key(_) => "key",
            },
        )
    }
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match &self.native {
            ComponentPathPart::Field(value) => Ok(PyString::new(py, value).into_any().unbind()),
            ComponentPathPart::Index(value) => Ok(value.into_pyobject(py)?.into_any().unbind()),
            ComponentPathPart::Key(value) => key_object(py, value),
        }
    }
}

#[pymethods]
impl PyMemberAddress {
    #[staticmethod]
    fn slot(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberAddress::Slot(nonnegative_index(value)?),
        })
    }
    #[staticmethod]
    fn index(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberAddress::Index(index_tuple(value)?),
        })
    }
    #[staticmethod]
    fn row_id(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberAddress::RowId(nonnegative_index(value)?),
        })
    }
    #[staticmethod]
    fn key(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: MemberAddress::Key(capture_key(value)?),
        })
    }
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(
            py,
            DATA,
            "MemberAddressKind",
            match self.native {
                MemberAddress::Slot(_) => "slot",
                MemberAddress::Index(_) => "index",
                MemberAddress::RowId(_) => "row_id",
                MemberAddress::Key(_) => "key",
            },
        )
    }
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match &self.native {
            MemberAddress::Slot(value) | MemberAddress::RowId(value) => {
                Ok(value.into_pyobject(py)?.into_any().unbind())
            }
            MemberAddress::Index(value) => Ok(PyTuple::new(py, value)?.into_any().unbind()),
            MemberAddress::Key(value) => key_object(py, value),
        }
    }
}

#[pymethods]
impl PySourceMembers {
    #[getter]
    fn entries<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .entries()
                .iter()
                .cloned()
                .map(|native| PySourceMembersEntry { native }),
        )
    }
}
#[pymethods]
impl PySourceMembersEntry {
    #[getter]
    fn source(&self) -> PyDataSourceInfo {
        PyDataSourceInfo {
            native: self.native.source().clone(),
        }
    }
    #[getter]
    fn domain(&self) -> PyDataDomainInfo {
        PyDataDomainInfo {
            native: self.native.domain().clone(),
        }
    }
    #[getter]
    fn field_key(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .field_key()
            .map(|key| key_object(py, key))
            .transpose()
    }
    #[getter]
    fn members<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
            .members()
            .map(|members| {
                PyTuple::new(
                    py,
                    members
                        .iter()
                        .cloned()
                        .map(|native| PySourceMember { native }),
                )
            })
            .transpose()
    }
}
#[pymethods]
impl PySourceMember {
    #[getter]
    fn address(&self) -> PyMemberAddress {
        PyMemberAddress {
            native: self.native.address().clone(),
        }
    }
    #[getter]
    fn key(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native.key().map(|key| key_object(py, key)).transpose()
    }
    #[getter]
    fn row_id(&self) -> Option<usize> {
        self.native.row_id()
    }
}

#[pymethods]
impl PyEvaluationGrid {
    #[staticmethod]
    fn points(x: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: data::EvaluationGrid::points(crate::input::direct_axis(x)?),
        })
    }
    #[staticmethod]
    fn rect(x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: data::EvaluationGrid::rect(
                crate::input::direct_axis(x)?,
                crate::input::direct_axis(y)?,
            ),
        })
    }
    #[staticmethod]
    fn paired(x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: data::EvaluationGrid::paired(
                crate::input::direct_axis(x)?,
                crate::input::direct_axis(y)?,
            )
            .map_err(crate::native_error)?,
        })
    }
    fn get_points(&self) -> Option<PyAxisValues> {
        self.native
            .get_points()
            .cloned()
            .map(|native| PyAxisValues { native })
    }
    fn get_rect(&self) -> Option<(PyAxisValues, PyAxisValues)> {
        self.native.get_rect().map(|(x, y)| {
            (
                PyAxisValues { native: x.clone() },
                PyAxisValues { native: y.clone() },
            )
        })
    }
    fn get_paired(&self) -> Option<(PyAxisValues, PyAxisValues)> {
        self.native.get_paired().map(|(x, y)| {
            (
                PyAxisValues { native: x.clone() },
                PyAxisValues { native: y.clone() },
            )
        })
    }
}

#[pymethods]
impl PyAxisValues {
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        axis_object(py, &self.native)
    }
    fn get_numeric(&self) -> Option<PyNumericValues> {
        self.native
            .get_numeric()
            .cloned()
            .map(|native| PyNumericValues { native })
    }
    fn get_category(&self) -> Option<PyCategoryValues> {
        self.native
            .get_category()
            .cloned()
            .map(|native| PyCategoryValues { native })
    }
    fn get_keys(&self) -> Option<PyRawKeyValues> {
        self.native
            .get_keys()
            .cloned()
            .map(|native| PyRawKeyValues { native })
    }
    fn get_date(&self) -> Option<super::PyDateValues> {
        self.native
            .get_date()
            .cloned()
            .map(|native| super::PyDateValues { native })
    }
    fn get_instant(&self) -> Option<super::PyTimeValues> {
        self.native
            .get_instant()
            .cloned()
            .map(|native| super::PyTimeValues { native })
    }
    fn get_duration(&self) -> Option<super::PyDurationValues> {
        self.native
            .get_duration()
            .cloned()
            .map(|native| super::PyDurationValues { native })
    }
    fn __len__(&self) -> usize {
        self.native.len()
    }
    fn __getitem__(&self, at: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        Ok(axis_object(at.py(), &self.native)?
            .bind(at.py())
            .get_item(at)?
            .unbind())
    }
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(axis_object(py, &self.native)?
            .bind(py)
            .try_iter()?
            .into_any()
            .unbind())
    }
    fn is_valid(&self, at: &Bound<'_, PyAny>) -> PyResult<bool> {
        Ok(self
            .native
            .is_valid(index(at, self.native.len())?)
            .expect("checked axis slot"))
    }
}

pub(crate) fn axis_object(py: Python<'_>, value: &AxisValues) -> PyResult<Py<PyAny>> {
    match value {
        AxisValues::Numeric(native) => Ok(Py::new(
            py,
            PyNumericValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        AxisValues::Category(native) => Ok(Py::new(
            py,
            PyCategoryValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        AxisValues::Keys(native) => Ok(Py::new(
            py,
            PyRawKeyValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        AxisValues::Date(native) => Ok(Py::new(
            py,
            super::PyDateValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        AxisValues::Instant(native) => Ok(Py::new(
            py,
            super::PyTimeValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        AxisValues::Duration(native) => Ok(Py::new(
            py,
            super::PyDurationValues {
                native: native.clone(),
            },
        )?
        .into_any()),
        _ => Err(PyTypeError::new_err("unsupported native axis type")),
    }
}

#[pymethods]
impl PyNamedNumericValues {
    #[getter]
    fn unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native.get_unit().map(Into::into)
    }

    #[getter]
    fn unit_declaration(&self) -> Option<&str> {
        self.native
            .get_unit()
            .map(lichtung_plot::units::Unit::expression)
    }

    #[getter]
    fn key(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        key_object(py, &self.native.key)
    }
    #[getter]
    fn values(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.values.clone(),
        }
    }
}
fn named_variables<'py, 'a>(
    py: Python<'py>,
    values: impl ExactSizeIterator<Item = &'a lichtung_plot::data::NamedNumericValues>,
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(
        py,
        values
            .cloned()
            .map(|native| PyNamedNumericValues { native }),
    )
}

#[pymethods]
impl PyVariableValues {
    #[getter]
    fn variables<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        named_variables(py, self.native.variables().iter())
    }
    #[getter]
    fn x_variables<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        named_variables(py, self.native.x_variables().iter())
    }
    #[getter]
    fn y_variables<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        named_variables(py, self.native.y_variables())
    }
    #[getter]
    fn is_corner(&self) -> bool {
        self.native.is_corner()
    }
    fn __len__(&self) -> usize {
        self.native.len()
    }
    fn get(&self, key: &Bound<'_, PyAny>) -> PyResult<PyNumericValues> {
        let raw = capture_key(key)?;
        Ok(PyNumericValues {
            native: self.native.get(&raw).map_err(crate::native_error)?.clone(),
        })
    }
    fn get_at(&self, at: &Bound<'_, PyAny>) -> PyResult<PyNamedNumericValues> {
        let at = index(at, self.native.len())?;
        Ok(PyNamedNumericValues {
            native: self
                .native
                .get_at(at)
                .expect("checked variable index")
                .clone(),
        })
    }
}

pub(in crate::values) fn payload_object(
    py: Python<'_>,
    value: &DataPayload,
) -> PyResult<Py<PyAny>> {
    use crate::values::{
        bar::{PyBarSpacing, PyBaseline, PyMarkWidth},
        elements::{PyGeometry2D, PyMultiPolygon, PyPath2D},
        histogram::{PyHistogramKde, PyRaincloudGeometry},
        results::{PyBoxSummary, PyDensityProfiles, PyLetterValues},
        PyAlphaEncoding, PyHistogramGeometry,
    };
    macro_rules! wrap {
        ($class:ident, $native:expr) => {
            Ok(Py::new(
                py,
                $class {
                    native: $native.clone(),
                },
            )?
            .into_any())
        };
    }
    match value {
        DataPayload::Colors(values) => Ok(PyTuple::new(
            py,
            values
                .iter()
                .map(|&native| crate::values::PyColor { native }),
        )?
        .into_any()
        .unbind()),
        DataPayload::TextValues(native) => wrap!(PyTextValues, native),
        DataPayload::NumericScalar(v) => Ok(pyo3::types::PyFloat::new(py, *v).into_any().unbind()),
        DataPayload::IntegerScalar(v) => super::integer_object(py, v),
        DataPayload::Numeric(native) => wrap!(PyNumericValues, native),
        DataPayload::Category(native) => wrap!(PyCategoryValues, native),
        DataPayload::RawKeys(native) => wrap!(PyRawKeyValues, native),
        DataPayload::Boolean(native) => wrap!(PyBooleanValues, native),
        DataPayload::Integer(native) => wrap!(PyIntegerValues, native),
        DataPayload::Date(native) => wrap!(PyDateValues, native),
        DataPayload::Instant(native) => wrap!(PyTimeValues, native),
        DataPayload::Duration(native) => wrap!(PyDurationValues, native),
        DataPayload::LabeledMatrix(native) => wrap!(PyLabeledMatrix, native),
        DataPayload::Axis(native) => wrap!(PyAxisValues, native),
        DataPayload::Array(native) => wrap!(PyNdArray, native),
        DataPayload::EstimateStatuses(values) => {
            Ok(PyTuple::new(py, values.iter().copied().map(status_name))?
                .into_any()
                .unbind())
        }
        DataPayload::Measures(values) => Ok(PyTuple::new(
            py,
            values
                .iter()
                .copied()
                .map(lichtung_plot::plots::WaterfallMeasure::as_str),
        )?
        .into_any()
        .unbind()),
        DataPayload::HistogramGeometry(native) => wrap!(PyHistogramGeometry, native),
        DataPayload::EvaluationGrid(native) => wrap!(PyEvaluationGrid, native),
        DataPayload::HistogramKde(native) => wrap!(PyHistogramKde, native),
        DataPayload::Geometry2D(native) => {
            Ok(Py::new(py, PyGeometry2D::owned(native.clone()))?.into_any())
        }
        DataPayload::Path2D(native) => wrap!(PyPath2D, native),
        DataPayload::MultiPolygon(native) => wrap!(PyMultiPolygon, native),
        DataPayload::RaincloudGeometry(native) => wrap!(PyRaincloudGeometry, native),
        DataPayload::BoxSummary(native) => wrap!(PyBoxSummary, native),
        DataPayload::LetterValues(native) => wrap!(PyLetterValues, native),
        DataPayload::DensityProfiles(native) => wrap!(PyDensityProfiles, native),
        DataPayload::Variables(native) => wrap!(PyVariableValues, native),
        DataPayload::KeyColumns(native) => wrap!(PyKeyColumns, native),
        DataPayload::AlphaEncoding(native) => {
            let encoding = Py::new(
                py,
                PyAlphaEncoding {
                    native: native.clone(),
                },
            )?;
            Ok(PyModule::import(py, "lichtung_plot.scales")?
                .getattr("Alpha")?
                .call1((encoding,))?
                .unbind())
        }
        DataPayload::MarkWidth(native) => wrap!(PyMarkWidth, native),
        DataPayload::Baseline(native) => wrap!(PyBaseline, native),
        DataPayload::BarSpacing(native) => wrap!(PyBarSpacing, native),
        DataPayload::IntervalBands(native) => wrap!(PyIntervalBands, native),
        DataPayload::SetMembership(native) => wrap!(PySetMembership, native),
        DataPayload::ErrorArms(native) => Ok(Py::new(
            py,
            crate::values::error_arms::PyErrorArms {
                native: native.clone(),
            },
        )?
        .into_any()),
        _ => Err(PyTypeError::new_err("unsupported native data payload")),
    }
}

impl PyDataValue {
    fn vector(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.value() {
            DataPayload::Numeric(_)
            | DataPayload::TextValues(_)
            | DataPayload::Category(_)
            | DataPayload::RawKeys(_)
            | DataPayload::Boolean(_)
            | DataPayload::Integer(_)
            | DataPayload::Date(_)
            | DataPayload::Instant(_)
            | DataPayload::Duration(_)
            | DataPayload::EstimateStatuses(_)
            | DataPayload::Measures(_) => self.value(py),
            DataPayload::Axis(axis) => axis_object(py, axis),
            DataPayload::AlphaEncoding(encoding)
                if encoding.get_keyed().is_none() && encoding.get_bins().is_none() =>
            {
                if let Ok(values) = self.native.numeric() {
                    Ok(Py::new(py, PyNumericValues { native: values })?.into_any())
                } else if let Ok(values) = self.native.category() {
                    Ok(Py::new(py, PyCategoryValues { native: values })?.into_any())
                } else if let Some(data::KeyValues::Raw(values)) = encoding
                    .values()
                    .and_then(lichtung_plot::scales::AlphaValues::get_category_source)
                {
                    Ok(Py::new(
                        py,
                        PyRawKeyValues {
                            native: values.clone(),
                        },
                    )?
                    .into_any())
                } else {
                    Err(PyTypeError::new_err("alpha has no unique original vector"))
                }
            }
            _ => Err(PyTypeError::new_err(
                "this native payload has no unique original vector",
            )),
        }
    }
}

#[pymethods]
impl PyDataValue {
    #[getter]
    fn info(&self) -> PyDataRoleInfo {
        PyDataRoleInfo {
            native: self.native.info().clone(),
        }
    }
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        payload_object(py, self.native.value())
    }
    #[getter]
    fn source_rows<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        rows_tuple(py, self.native.source_rows())
    }
    fn numeric_scalar(&self) -> PyResult<f64> {
        self.native.numeric_scalar().map_err(crate::native_error)
    }
    fn integer_scalar(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        super::integer_object(
            py,
            &self.native.integer_scalar().map_err(crate::native_error)?,
        )
    }
    fn numeric(&self) -> PyResult<PyNumericValues> {
        Ok(PyNumericValues {
            native: self.native.numeric().map_err(crate::native_error)?,
        })
    }
    fn integer(&self) -> PyResult<PyIntegerValues> {
        Ok(PyIntegerValues {
            native: self.native.integer().map_err(crate::native_error)?,
        })
    }
    fn category(&self) -> PyResult<PyCategoryValues> {
        Ok(PyCategoryValues {
            native: self.native.category().map_err(crate::native_error)?,
        })
    }
    fn boolean(&self) -> PyResult<PyBooleanValues> {
        Ok(PyBooleanValues {
            native: self.native.boolean().map_err(crate::native_error)?,
        })
    }
    fn axis(&self) -> PyResult<PyAxisValues> {
        Ok(PyAxisValues {
            native: self.native.axis().map_err(crate::native_error)?,
        })
    }
    fn error_arms(&self) -> PyResult<crate::values::error_arms::PyErrorArms> {
        match self.native.value() {
            DataPayload::ErrorArms(arms) => Ok(crate::values::error_arms::PyErrorArms {
                native: arms.clone(),
            }),
            _ => Err(PyTypeError::new_err(
                "this data role does not hold an ErrorArms value",
            )),
        }
    }
    fn measures(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let values = self.native.measures().map_err(crate::native_error)?;
        Ok(PyTuple::new(
            py,
            values
                .iter()
                .copied()
                .map(lichtung_plot::plots::WaterfallMeasure::as_str),
        )?
        .into_any()
        .unbind())
    }
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        self.vector(py)?.bind(py).len()
    }
    fn __getitem__(&self, at: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        if let DataPayload::EstimateStatuses(values) = self.native.value() {
            let at_index = index(at, values.len())?;
            return Ok(PyString::new(at.py(), status_name(values[at_index]))
                .into_any()
                .unbind());
        }
        if let DataPayload::Measures(values) = self.native.value() {
            let at_index = index(at, values.len())?;
            return Ok(PyString::new(at.py(), values[at_index].as_str())
                .into_any()
                .unbind());
        }
        if let DataPayload::IntervalBands(bands) = self.native.value() {
            let (li, obs) = interval_bands_index(at, bands)?;
            return match bands.bounds_at(li, obs).flatten() {
                Some((lo, hi)) => Ok((lo, hi).into_pyobject(at.py())?.into_any().unbind()),
                None => Ok(at.py().None()),
            };
        }
        let object = if matches!(self.native.value(), DataPayload::Array(_)) {
            self.value(at.py())?
        } else {
            self.vector(at.py())?
        };
        Ok(object.bind(at.py()).get_item(at)?.unbind())
    }
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(self.vector(py)?.bind(py).try_iter()?.into_any().unbind())
    }
    fn is_valid(&self, at: &Bound<'_, PyAny>) -> PyResult<bool> {
        if let DataPayload::EstimateStatuses(values) = self.native.value() {
            index(at, values.len())?;
            return Ok(true);
        }
        if let DataPayload::Measures(values) = self.native.value() {
            index(at, values.len())?;
            return Ok(true);
        }
        if let DataPayload::IntervalBands(bands) = self.native.value() {
            let (li, obs) = interval_bands_index(at, bands)?;
            return Ok(bands.is_valid(li, obs).unwrap_or(false));
        }
        let object = if matches!(self.native.value(), DataPayload::Array(_)) {
            self.value(at.py())?
        } else {
            self.vector(at.py())?
        };
        object
            .bind(at.py())
            .call_method1("is_valid", (at,))?
            .extract()
    }
    #[pyo3(signature=(at, *, domain=None))]
    fn members(
        &self,
        at: &Bound<'_, PyAny>,
        domain: Option<&PyDataDomainRef>,
    ) -> PyResult<Option<PySourceMembers>> {
        let address = member_address(at, self.native.info().domains(), domain)?;
        let members = match domain {
            Some(domain) => self.native.members_in(&domain.native, address),
            None => self.native.members(address),
        };
        Ok(members
            .map_err(crate::native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyGroupKey>()?;
    module.add_class::<PyGroupKeys>()?;
    module.add_class::<crate::input::PyCellValues>()?;
    module.add_class::<PyFacetKey>()?;
    module.add_class::<PyFacetLayout>()?;
    module.add_class::<PyFacetMargin>()?;
    module.add_class::<PyFacetCell>()?;
    module.add_class::<PyPanelPath>()?;
    module.add_class::<PyPanelSelection>()?;
    module.add_class::<PyPanelSlot>()?;
    module.add_class::<PyElementRef>()?;
    module.add_class::<PyDataRoleRef>()?;
    module.add_class::<PyDataDomainRef>()?;
    module.add_class::<PyMemberAddress>()?;
    module.add_class::<PyComponentPathPart>()?;
    module.add_class::<PyLayer>()?;
    module.add_class::<PyDataRoleInfo>()?;
    module.add_class::<PyDataDomainInfo>()?;
    module.add_class::<PyDataComponentInfo>()?;
    module.add_class::<PyDataValue>()?;
    module.add_class::<PySourceMembers>()?;
    module.add_class::<PySourceMembersEntry>()?;
    module.add_class::<PySourceMember>()?;
    module.add_class::<PyLabeledMatrix>()?;
    module.add_class::<PyAxisValues>()?;
    module.add_class::<PyEvaluationGrid>()?;
    module.add_class::<PyVariableValues>()?;
    module.add_class::<PyNamedNumericValues>()?;
    module.add_class::<PyIntervalBands>()?;
    module.add_class::<PySetMembership>()
}

fn interval_bands_index(
    at: &Bound<'_, PyAny>,
    bands: &data::IntervalBands,
) -> PyResult<(usize, usize)> {
    let shape = [bands.level_count(), bands.len()];
    let mut coords = Vec::with_capacity(2);
    if let Ok(tuple) = at.cast::<PyTuple>() {
        for item in tuple.iter() {
            coords.push(item);
        }
    } else if let Ok(iter) = at.try_iter() {
        for item in iter {
            coords.push(item?);
        }
    } else {
        return Err(pyo3::exceptions::PyIndexError::new_err(
            "IntervalBands indexing requires a (level_index, observation) pair",
        ));
    }
    if coords.len() != 2 {
        return Err(pyo3::exceptions::PyIndexError::new_err(format!(
            "IntervalBands requires 2 indices, got {}",
            coords.len()
        )));
    }
    let li = index(&coords[0], shape[0])?;
    let obs = index(&coords[1], shape[1])?;
    Ok((li, obs))
}

#[pyclass(name = "IntervalBands", module = "lichtung_plot._native", frozen)]
pub(crate) struct PyIntervalBands {
    pub(crate) native: data::IntervalBands,
}

#[pymethods]
impl PyIntervalBands {
    #[new]
    #[pyo3(signature = (levels, lower, upper, *, unit=None))]
    fn new(
        levels: &Bound<'_, PyAny>,
        lower: &Bound<'_, PyAny>,
        upper: &Bound<'_, PyAny>,
        unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let levels = crate::input::interval_levels(levels)?;
        let lower = crate::input::interval_matrix(lower, "lower")?;
        let upper = crate::input::interval_matrix(upper, "upper")?;
        let mut bands =
            data::IntervalBands::new(levels, lower, upper).map_err(crate::native_error)?;
        if let Some(u) = unit.filter(|u| !u.is_none()) {
            let parsed = crate::values::units::extract_unit(u)?;
            bands = bands.unit(parsed).map_err(crate::native_error)?;
        }
        Ok(Self { native: bands })
    }

    #[getter]
    fn levels(&self) -> PyNumericValues {
        PyNumericValues {
            native: self.native.levels().clone(),
        }
    }

    #[getter]
    fn lower(&self) -> PyNdArray {
        PyNdArray {
            native: data::ArrayValues::F64D2(self.native.lower().clone()),
        }
    }

    #[getter]
    fn upper(&self) -> PyNdArray {
        PyNdArray {
            native: data::ArrayValues::F64D2(self.native.upper().clone()),
        }
    }

    #[getter]
    fn unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native
            .get_unit()
            .cloned()
            .map(crate::values::units::PyUnit)
    }

    #[getter]
    fn level_count(&self) -> usize {
        self.native.level_count()
    }

    fn __len__(&self) -> usize {
        self.native.len()
    }

    fn is_valid(&self, level_index: usize, observation: usize) -> Option<bool> {
        self.native.is_valid(level_index, observation)
    }

    fn bounds_at(&self, level_index: usize, observation: usize) -> Option<(f64, f64)> {
        self.native.bounds_at(level_index, observation).flatten()
    }

    fn with_unit(&self, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        let parsed = crate::values::units::extract_unit(unit)?;
        let native = self
            .native
            .clone()
            .unit(parsed)
            .map_err(crate::native_error)?;
        Ok(Self { native })
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .extract::<PyRef<'_, Self>>()
            .is_ok_and(|rhs| self.native == rhs.native)
    }

    fn __repr__(&self) -> String {
        format!(
            "IntervalBands(level_count={}, len={}, unit={:?})",
            self.native.level_count(),
            self.native.len(),
            self.native
                .get_unit()
                .map(lichtung_plot::units::Unit::expression),
        )
    }
}

pub(crate) fn parse_count_mode(value: &Bound<'_, PyAny>) -> PyResult<data::CountMode> {
    let raw = if let Ok(s) = value.extract::<String>() {
        s
    } else {
        enum_value(value, DATA, "CountMode")?
    };
    data::CountMode::parse(&raw)
        .map_err(|err| pyo3::exceptions::PyValueError::new_err(err.to_string()))
}

pub(crate) fn parse_set_keys(value: &Bound<'_, PyAny>) -> PyResult<data::RawKeyValues> {
    if let Ok(keys) = value.extract::<PyRef<'_, PyRawKeyValues>>() {
        return Ok(keys.native.clone());
    }
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<pyo3::types::PyBytes>()
        || value.is_instance_of::<pyo3::types::PyByteArray>()
    {
        return Err(PyTypeError::new_err(
            "set_keys must be an ordered sequence of keys, not a string or bytes",
        ));
    }
    let mut keys = Vec::new();
    for item in value.try_iter()? {
        let item = item?;
        keys.push(capture_key(&item)?);
    }
    data::RawKeyValues::new("set_keys", keys).map_err(crate::native_error)
}

pub(crate) fn parse_subset_key(value: &Bound<'_, PyAny>) -> PyResult<Vec<data::RawKey>> {
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<pyo3::types::PyBytes>()
        || value.is_instance_of::<pyo3::types::PyByteArray>()
    {
        return Err(PyTypeError::new_err(
            "each intersection key must be a tuple or sequence of set keys, not a string",
        ));
    }
    let mut out = Vec::new();
    for item in value.try_iter()? {
        let item = item?;
        out.push(capture_key(&item)?);
    }
    Ok(out)
}

fn intersection_entries<'py>(
    value: &Bound<'py, PyAny>,
) -> PyResult<Vec<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    if let Ok(dict) = value.cast::<pyo3::types::PyDict>() {
        return Ok(dict.iter().collect());
    }
    let abc = PyModule::import(value.py(), "collections.abc")?;
    if value.is_instance(&abc.getattr("Mapping")?)? {
        let mut out = Vec::new();
        for item in value.call_method0("items")?.try_iter()? {
            let item = item?;
            let (k, v): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item.extract()?;
            out.push((k, v));
        }
        return Ok(out);
    }
    if value.is_instance_of::<PyString>()
        || value.is_instance_of::<pyo3::types::PyBytes>()
        || value.is_instance_of::<pyo3::types::PyByteArray>()
    {
        return Err(PyTypeError::new_err(
            "intersections must be a mapping or ordered sequence of (subset_keys, value) pairs",
        ));
    }
    let mut out = Vec::new();
    for item in value.try_iter()? {
        let item = item?;
        let (k, v): (Bound<'py, PyAny>, Bound<'py, PyAny>) = item.extract()?;
        out.push((k, v));
    }
    Ok(out)
}

pub(crate) fn parse_counts_membership(
    set_keys: &Bound<'_, PyAny>,
    intersections: &Bound<'_, PyAny>,
    count_mode: &Bound<'_, PyAny>,
) -> PyResult<data::SetMembership> {
    let set_keys = parse_set_keys(set_keys)?;
    let mode = parse_count_mode(count_mode)?;
    let raw_entries = intersection_entries(intersections)?;
    let mut keys = Vec::with_capacity(raw_entries.len());
    let mut counts = Vec::with_capacity(raw_entries.len());
    for (k, v) in raw_entries {
        if !v.is_instance_of::<PyInt>() || v.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "SetMembership counts require exact integers, not booleans or floats",
            ));
        }
        keys.push(parse_subset_key(&k)?);
        counts.push(Some(super::exact_integer(&v)?));
    }
    let count_values =
        data::IntegerValues::nullable("counts", counts).map_err(crate::native_error)?;
    data::SetMembership::counts_from_values(set_keys, keys, count_values, mode)
        .map_err(crate::native_error)
}

pub(crate) fn parse_mass_membership(
    set_keys: &Bound<'_, PyAny>,
    intersections: &Bound<'_, PyAny>,
    count_mode: &Bound<'_, PyAny>,
    unit: Option<&Bound<'_, PyAny>>,
) -> PyResult<data::SetMembership> {
    let set_keys = parse_set_keys(set_keys)?;
    let mode = parse_count_mode(count_mode)?;
    let raw_entries = intersection_entries(intersections)?;
    let mut keys = Vec::with_capacity(raw_entries.len());
    let mut values = Vec::with_capacity(raw_entries.len());
    for (k, v) in raw_entries {
        if v.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "SetMembership mass requires finite numeric values, not booleans",
            ));
        }
        let val = v
            .extract::<f64>()
            .map_err(|_| PyTypeError::new_err("SetMembership mass requires numeric values"))?;
        keys.push(parse_subset_key(&k)?);
        values.push(val);
    }
    let mut mass_values = lichtung_plot::NumericValues::new("mass", values);
    if let Some(u) = unit.filter(|u| !u.is_none()) {
        let parsed = crate::values::units::extract_unit(u)?;
        mass_values = mass_values.unit(parsed).map_err(crate::native_error)?;
    }
    data::SetMembership::mass_from_values(set_keys, keys, mass_values, mode)
        .map_err(crate::native_error)
}

pub(crate) fn parse_indicators_membership(
    set_keys: &Bound<'_, PyAny>,
    flags: &Bound<'_, PyAny>,
) -> PyResult<data::SetMembership> {
    let set_keys = parse_set_keys(set_keys)?;
    if let Ok(arr) = flags.extract::<PyRef<'_, PyNdArray>>() {
        if let data::ArrayValues::BoolD2(matrix) = &arr.native {
            return data::SetMembership::indicators(set_keys, matrix.clone())
                .map_err(crate::native_error);
        }
        return Err(PyTypeError::new_err(
            "SetMembership indicators require a 2D boolean NdArray",
        ));
    }
    let mut roots = crate::input::InputRoots::default();
    let mut aliases = Vec::new();
    let booleans = crate::input::Booleans::prepare_matrix(&mut roots, flags, &mut aliases)?;
    let (nrows, ncols) = booleans.matrix().dim();
    let flat: Vec<Option<bool>> = booleans.matrix().iter().copied().collect();
    let matrix = data::NdArray::nullable([nrows, ncols], flat).map_err(crate::native_error)?;
    data::SetMembership::indicators(set_keys, matrix).map_err(crate::native_error)
}

#[pyclass(
    name = "SetMembership",
    module = "lichtung_plot.data",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
pub(crate) struct PySetMembership {
    pub(crate) native: data::SetMembership,
}

#[pymethods]
impl PySetMembership {
    #[staticmethod]
    fn indicators(set_keys: &Bound<'_, PyAny>, flags: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: parse_indicators_membership(set_keys, flags)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (set_keys, intersections, count_mode=None))]
    fn counts(
        set_keys: &Bound<'_, PyAny>,
        intersections: &Bound<'_, PyAny>,
        count_mode: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mode_default = PyString::new(set_keys.py(), "exclusive");
        let mode = count_mode.unwrap_or(mode_default.as_any());
        Ok(Self {
            native: parse_counts_membership(set_keys, intersections, mode)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (set_keys, intersections, count_mode=None, *, unit=None))]
    fn mass(
        set_keys: &Bound<'_, PyAny>,
        intersections: &Bound<'_, PyAny>,
        count_mode: Option<&Bound<'_, PyAny>>,
        unit: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mode_default = PyString::new(set_keys.py(), "exclusive");
        let mode = count_mode.unwrap_or(mode_default.as_any());
        Ok(Self {
            native: parse_mass_membership(set_keys, intersections, mode, unit)?,
        })
    }

    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        enum_member(py, DATA, "SetMembershipKind", self.native.kind().as_str())
    }

    #[getter]
    fn set_keys(&self) -> PyRawKeyValues {
        PyRawKeyValues {
            native: self.native.set_keys().clone(),
        }
    }

    #[getter]
    fn intersection_keys<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let Some(keys) = self.native.intersection_keys() else {
            return Ok(None);
        };
        let tuples = keys
            .iter()
            .map(|key| key_object(py, key.expect("complete combination")))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(Some(PyTuple::new(py, tuples)?))
    }

    #[getter]
    fn count_mode(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .count_mode()
            .map(|mode| enum_member(py, DATA, "CountMode", mode.as_str()))
            .transpose()
    }

    #[getter]
    fn unit(&self) -> Option<crate::values::units::PyUnit> {
        self.native
            .get_unit()
            .cloned()
            .map(crate::values::units::PyUnit)
    }

    fn with_unit(&self, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        let parsed = crate::values::units::extract_unit(unit)?;
        let native = self
            .native
            .clone()
            .unit(parsed)
            .map_err(crate::native_error)?;
        Ok(Self { native })
    }

    fn get_indicators(&self) -> Option<PyNdArray> {
        self.native.get_indicators().map(|m| PyNdArray {
            native: data::ArrayValues::BoolD2(m.clone()),
        })
    }

    fn get_counts(&self) -> Option<PyIntegerValues> {
        self.native
            .get_counts()
            .map(|v| PyIntegerValues { native: v.clone() })
    }

    fn get_mass(&self) -> Option<PyNumericValues> {
        self.native
            .get_mass()
            .map(|v| PyNumericValues { native: v.clone() })
    }

    #[getter]
    fn observation_count(&self) -> Option<usize> {
        self.native.observation_count()
    }

    #[getter]
    fn entry_count(&self) -> Option<usize> {
        self.native.entry_count()
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other
            .extract::<PyRef<'_, Self>>()
            .is_ok_and(|rhs| self.native == rhs.native)
    }

    fn __repr__(&self) -> String {
        format!(
            "SetMembership(kind={:?}, sets={}, observations={:?}, entries={:?})",
            self.native.kind().as_str(),
            self.native.set_count(),
            self.native.observation_count(),
            self.native.entry_count(),
        )
    }
}
