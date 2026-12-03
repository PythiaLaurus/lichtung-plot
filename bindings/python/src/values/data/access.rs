//! Python readback of actual native declarations and source relations.

use lichtung_plot::{
    data::{
        self, AxisValues, ComponentPathPart, DataComponentInfo, DataDomainInfo, DataDomainRef,
        DataPayload, DataRole, DataRoleInfo, DataRoleRef, DataSelector, DataValue, MemberAddress,
        NamedNumericValues, SourceMember, SourceMembers, SourceMembersEntry, VariableValues,
    },
    elements::{ElementQuery, ElementRef, ElementSnapshot, Layer, LayerSlot},
    layout::{FacetCell, MarginalRegion, PanelPath},
};
use pyo3::{
    exceptions::{PyIndexError, PyKeyError, PyTypeError},
    prelude::*,
    types::{PyBool, PyInt, PyString, PyTuple},
};

use super::{
    capture_key, enum_member, enum_value, index, key_object,
    source::{PyBindingSelector, PyDataSourceInfo, PyDataSourceRef},
    status_name, PyArrayValueType, PyBooleanValues, PyCategoryValues, PyDateValues,
    PyDurationValues, PyIntegerValues, PyKeyColumns, PyNdArray, PyNumericValues, PyRawKeyValues,
    PyTimeValues,
};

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

reference!(PyFacetCell, "FacetCell", "lichtung_plot.layout", FacetCell);
reference!(PyPanelPath, "PanelPath", "lichtung_plot.layout", PanelPath);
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
record!(PyLayer, "Layer", "lichtung_plot", Layer);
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
record!(PyAxisValues, "AxisValues", "lichtung_plot.data", AxisValues);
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

fn nonnegative_index(value: &Bound<'_, PyAny>) -> PyResult<usize> {
    if value.is_instance_of::<PyBool>() || !value.is_instance_of::<PyInt>() {
        return Err(PyTypeError::new_err(
            "a logical address requires an integer",
        ));
    }
    value
        .extract()
        .map_err(|_| PyIndexError::new_err("logical address must be nonnegative and fit usize"))
}

fn index_tuple(value: &Bound<'_, PyAny>) -> PyResult<Vec<usize>> {
    value
        .cast::<PyTuple>()
        .map_err(|_| PyTypeError::new_err("logical index requires an integer tuple"))?
        .iter()
        .map(|value| nonnegative_index(&value))
        .collect()
}

#[pymethods]
impl PyFacetCell {
    #[staticmethod]
    fn single(key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: FacetCell::single(capture_key(key)?),
        })
    }

    #[staticmethod]
    fn grid(row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: FacetCell::grid(capture_key(row)?, capture_key(column)?),
        })
    }

    fn get_single(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .get_single()
            .map(|key| key_object(py, key))
            .transpose()
    }

    fn get_grid(&self, py: Python<'_>) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
        self.native
            .get_grid()
            .map(|(row, column)| Ok((key_object(py, row)?, key_object(py, column)?)))
            .transpose()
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
    fn panel(&self, row: &Bound<'_, PyAny>, column: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self
                .native
                .clone()
                .panel(nonnegative_index(row)?, nonnegative_index(column)?),
        })
    }
    fn facet(&self, key: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: self.native.clone().facet(parse_facet_cell(key)?),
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
}

pub(crate) fn parse_facet_cell(key: &Bound<'_, PyAny>) -> PyResult<FacetCell> {
    let cell = if let Ok(cell) = key.extract::<PyRef<'_, PyFacetCell>>() {
        cell.native.clone()
    } else if let Ok(pair) = key.cast::<PyTuple>() {
        if pair.len() != 2 {
            return Err(PyTypeError::new_err(
                "grid facet requires a pair; use FacetCell.single for a tuple key",
            ));
        }
        FacetCell::grid(
            capture_key(&pair.get_item(0)?)?,
            capture_key(&pair.get_item(1)?)?,
        )
    } else {
        FacetCell::single(capture_key(key)?)
    };
    Ok(cell)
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

pub(crate) fn query(
    slot: Option<&Bound<'_, PyAny>>,
    panel: Option<&PyPanelPath>,
) -> PyResult<ElementQuery> {
    let mut query = ElementQuery::root();
    if let Some(slot) = slot {
        query = query.slot(layer_slot(slot)?);
    }
    if let Some(panel) = panel {
        query = query.panel(panel.native.clone());
    }
    Ok(query)
}

#[pymethods]
impl PyElementRef {
    #[getter]
    fn layer_slot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.layer_slot() {
            LayerSlot::Primary => enum_member(py, ELEMENTS, "LayerSlot", "primary"),
            LayerSlot::Added(index) => Ok(index.into_pyobject(py)?.into_any().unbind()),
            _ => Err(PyTypeError::new_err("unsupported native layer slot")),
        }
    }
    #[getter]
    fn panel(&self) -> PyPanelPath {
        PyPanelPath {
            native: self.native.panel().clone(),
        }
    }
    fn declaration(&self) -> Self {
        Self {
            native: self.native.declaration(),
        }
    }
}

fn role(value: &Bound<'_, PyAny>) -> PyResult<DataRole> {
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
    pub(crate) fn snapshot(snapshot: ElementSnapshot) -> PyResult<Self> {
        match snapshot {
            ElementSnapshot::Layer(native) => Ok(Self { native }),
            _ => Err(PyTypeError::new_err(
                "unsupported native declaration snapshot",
            )),
        }
    }

    pub(crate) fn read(&self, selector: DataSelector) -> PyResult<PyDataValue> {
        let result = self.native.values(selector.clone());
        match result {
            Ok(native) => Ok(PyDataValue { native }),
            Err(error) => match selector {
                DataSelector::Named(name) => Err(PyKeyError::new_err(name)),
                DataSelector::Role(role)
                    if !self
                        .native
                        .data_roles()
                        .iter()
                        .any(|info| info.role() == Some(role)) =>
                {
                    Err(PyKeyError::new_err(role.as_str()))
                }
                _ => Err(crate::native_error(error)),
            },
        }
    }
}

#[pymethods]
impl PyLayer {
    #[getter]
    fn reference(&self) -> PyElementRef {
        PyElementRef {
            native: self.native.reference().clone(),
        }
    }

    fn get_significance<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        self.native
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

    #[pyo3(signature=(*, role=None))]
    fn data_roles<'py>(
        &self,
        py: Python<'py>,
        role: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        roles_tuple(py, self.native.data_roles(), role)
    }

    fn values(&self, value: &Bound<'_, PyAny>) -> PyResult<PyDataValue> {
        self.read(selector(value)?)
    }
    fn numeric(&self, value: &Bound<'_, PyAny>) -> PyResult<PyNumericValues> {
        self.values(value)?.numeric()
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
}

#[pymethods]
impl PyDataRoleRef {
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
}

fn axis_type(py: Python<'_>, kind: Option<data::AxisValueType>) -> PyResult<Option<Py<PyAny>>> {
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

fn rows_tuple<'py>(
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

fn axis_object(py: Python<'_>, value: &AxisValues) -> PyResult<Py<PyAny>> {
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
        _ => Err(PyTypeError::new_err("unsupported native axis type")),
    }
}

#[pymethods]
impl PyNamedNumericValues {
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
#[pymethods]
impl PyVariableValues {
    #[getter]
    fn variables<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.native
                .variables()
                .iter()
                .cloned()
                .map(|native| PyNamedNumericValues { native }),
        )
    }
    fn __len__(&self) -> usize {
        self.native.len()
    }
    fn get(&self, key: &Bound<'_, PyAny>) -> PyResult<PyNumericValues> {
        let raw = capture_key(key)?;
        if !self
            .native
            .variables()
            .iter()
            .any(|variable| variable.key == raw)
        {
            return Err(PyKeyError::new_err(key.clone().unbind()));
        }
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

fn payload_object(py: Python<'_>, value: &DataPayload) -> PyResult<Py<PyAny>> {
    use crate::values::{
        histogram::{PyHistogramKde, PyRaincloudGeometry},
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
        DataPayload::Numeric(native) => wrap!(PyNumericValues, native),
        DataPayload::Category(native) => wrap!(PyCategoryValues, native),
        DataPayload::RawKeys(native) => wrap!(PyRawKeyValues, native),
        DataPayload::Boolean(native) => wrap!(PyBooleanValues, native),
        DataPayload::Integer(native) => wrap!(PyIntegerValues, native),
        DataPayload::Date(native) => wrap!(PyDateValues, native),
        DataPayload::Instant(native) => wrap!(PyTimeValues, native),
        DataPayload::Duration(native) => wrap!(PyDurationValues, native),
        DataPayload::Axis(native) => wrap!(PyAxisValues, native),
        DataPayload::Array(native) => wrap!(PyNdArray, native),
        DataPayload::EstimateStatuses(values) => {
            Ok(PyTuple::new(py, values.iter().copied().map(status_name))?
                .into_any()
                .unbind())
        }
        DataPayload::HistogramGeometry(native) => wrap!(PyHistogramGeometry, native),
        DataPayload::HistogramKde(native) => wrap!(PyHistogramKde, native),
        DataPayload::RaincloudGeometry(native) => wrap!(PyRaincloudGeometry, native),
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
        _ => Err(PyTypeError::new_err("unsupported native data payload")),
    }
}

impl PyDataValue {
    fn vector(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.value() {
            DataPayload::Numeric(_)
            | DataPayload::Category(_)
            | DataPayload::RawKeys(_)
            | DataPayload::Boolean(_)
            | DataPayload::Integer(_)
            | DataPayload::Date(_)
            | DataPayload::Instant(_)
            | DataPayload::Duration(_)
            | DataPayload::EstimateStatuses(_) => self.value(py),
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
    fn numeric(&self) -> PyResult<PyNumericValues> {
        Ok(PyNumericValues {
            native: self
                .native
                .numeric()
                .map_err(|error| PyTypeError::new_err(error.to_string()))?,
        })
    }
    fn category(&self) -> PyResult<PyCategoryValues> {
        Ok(PyCategoryValues {
            native: self
                .native
                .category()
                .map_err(|error| PyTypeError::new_err(error.to_string()))?,
        })
    }
    fn boolean(&self) -> PyResult<PyBooleanValues> {
        Ok(PyBooleanValues {
            native: self
                .native
                .boolean()
                .map_err(|error| PyTypeError::new_err(error.to_string()))?,
        })
    }
    fn axis(&self) -> PyResult<PyAxisValues> {
        Ok(PyAxisValues {
            native: self
                .native
                .axis()
                .map_err(|error| PyTypeError::new_err(error.to_string()))?,
        })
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
        let reference = domain
            .as_ref()
            .map(|domain| &domain.native)
            .or_else(|| self.native.info().domain())
            .ok_or_else(|| crate::DataError::new_err("select one actual original domain"))?;
        let domain = self
            .native
            .info()
            .domains()
            .iter()
            .find(|domain| domain.reference() == reference)
            .ok_or_else(|| crate::DataError::new_err("foreign or no longer bound member domain"))?;
        let address = if let Ok(address) = at.extract::<PyRef<'_, PyMemberAddress>>() {
            address.native.clone()
        } else if at.is_instance_of::<PyTuple>() {
            MemberAddress::Index(index_tuple(at)?)
        } else {
            MemberAddress::Slot(nonnegative_index(at)?)
        };
        check_address(domain, &address)?;
        Ok(self
            .native
            .members_in(reference, address)
            .map_err(crate::native_error)?
            .map(|native| PySourceMembers { native }))
    }
}

fn check_address(domain: &DataDomainInfo, address: &MemberAddress) -> PyResult<()> {
    match address {
        MemberAddress::Slot(slot) if domain.shape().len() != 1 || *slot >= domain.shape()[0] => {
            Err(PyIndexError::new_err(
                "slot is outside the actual member domain",
            ))
        }
        MemberAddress::Index(indices)
            if indices.len() != domain.shape().len()
                || indices
                    .iter()
                    .zip(domain.shape())
                    .any(|(index, extent)| index >= extent) =>
        {
            Err(PyIndexError::new_err(
                "index is outside the actual member domain",
            ))
        }
        MemberAddress::RowId(id) => {
            let rows = domain.source_rows().ok_or_else(|| {
                crate::DataError::new_err("member domain has no explicit row IDs")
            })?;
            if rows.iter().any(|row| row == *id) {
                Ok(())
            } else {
                Err(PyKeyError::new_err(*id))
            }
        }
        MemberAddress::Key(key) => {
            let keys = domain.keys().ok_or_else(|| {
                crate::DataError::new_err("member domain has no explicit member keys")
            })?;
            match keys.iter().filter(|value| *value == Some(key)).count() {
                0 => Err(PyKeyError::new_err(format!("{key:?}"))),
                1 => Ok(()),
                _ => Err(crate::DataError::new_err("ambiguous original member key")),
            }
        }
        _ => Ok(()),
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyFacetCell>()?;
    module.add_class::<PyPanelPath>()?;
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
    module.add_class::<PyAxisValues>()?;
    module.add_class::<PyVariableValues>()?;
    module.add_class::<PyNamedNumericValues>()
}
