//! Legend routes, authored guide declarations and their native picking results.

use lichtung_plot::composition::ObjectFit;
use lichtung_plot::coordinates::Orientation;
use lichtung_plot::data::RawKey;
use lichtung_plot::guides::{
    GuideHit, KeySize, Legend, LegendAnchor, LegendContent, LegendEdit, LegendEditItem,
    LegendEntry, LegendGroup, LegendGroupKind, LegendRef, LegendSource, LegendSymbol,
};
use lichtung_plot::layout::PanelContent;
use lichtung_plot::scales::{AlphaTarget, AlphaUnitKind};
use lichtung_plot::style::StyleOverride;
use pyo3::exceptions::{PyMemoryError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyByteArray, PyBytes, PyFloat, PyString, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

use super::composition::PyImageAsset;
use super::{
    color_scales::extract_color_any,
    data::{capture_key, enum_member, key_object},
    elements::{extract_line_pattern, extract_point_shape},
    is_omitted, map_ordered_sequence,
    numeric::coords::{extract_scale_channel, PyAxisRef},
    omitted, ordered_sequence, text_value,
    theme::{PyOutlineTheme, PyPointOutlineTheme, PyQualitativePalette},
    PyAlphaMapping, PyColor, PyContinuousColorScale, PyText,
};
use crate::callbacks::{self, CallbackRoots, PyNumericOperand};
use crate::{input::numeric_argument, native_error};

fn guide_orientation(value: &str) -> PyResult<Orientation> {
    match value {
        "vertical" => Ok(Orientation::Vertical),
        "horizontal" => Ok(Orientation::Horizontal),
        _ => Err(PyValueError::new_err(
            "orientation must be 'vertical' or 'horizontal'",
        )),
    }
}

fn guide_key_size(value: &Bound<'_, PyAny>) -> PyResult<KeySize> {
    if let Ok(text) = value.cast::<PyString>() {
        return match text.to_str()? {
            "native" => Ok(KeySize::Native),
            "intrinsic" => Ok(KeySize::Intrinsic),
            other => Err(native_error(lichtung_plot::Error::Data(
                format!(
                    "key_size must be 'native', 'intrinsic' or a (width, height) pair; got {other:?}"
                )
                .into(),
            ))),
        };
    }
    let tuple = value.cast::<PyTuple>()?;
    if tuple.len() != 2 {
        return Err(PyTypeError::new_err(format!(
            "key_size requires a (width, height) pair; got {} elements",
            tuple.len()
        )));
    }
    let width = numeric_argument::<f64>(&tuple.get_item(0)?)?;
    let height = numeric_argument::<f64>(&tuple.get_item(1)?)?;
    KeySize::explicit(width, height).map_err(native_error)
}

fn legend_ref_fields(value: &Bound<'_, PyAny>) -> PyResult<Vec<RawKey>> {
    let py = value.py();
    let items = callbacks::sequence_with_messages::<Py<PyAny>>(
        value,
        "LegendRef fields must not be str",
        "LegendRef fields must be an indexable sequence of raw keys, not a mapping or iterator-only input",
    )?;
    let mut fields = Vec::new();
    fields
        .try_reserve(items.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for item in items {
        fields.push(capture_key(item.bind(py))?);
    }
    Ok(fields)
}

fn legend_ref_pairs(value: &Bound<'_, PyAny>) -> PyResult<Vec<(RawKey, RawKey)>> {
    let py = value.py();
    let items = callbacks::sequence_with_messages::<Py<PyAny>>(
        value,
        "LegendRef entry_pair must not be str",
        "LegendRef entry_pair must be an indexable sequence of (field, key) pairs, not a mapping or iterator-only input",
    )?;
    let mut pairs = Vec::new();
    pairs
        .try_reserve(items.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for item in items {
        let [field, key] = crate::input::alpha::pair(item.bind(py), "LegendRef entry_pair")?;
        pairs.push((capture_key(&field)?, capture_key(&key)?));
    }
    Ok(pairs)
}

fn parse_alpha_target(name: &str) -> PyResult<AlphaTarget> {
    match name {
        "point" => Ok(AlphaTarget::Point),
        "line" => Ok(AlphaTarget::Line),
        "fill" => Ok(AlphaTarget::Fill),
        other => Err(native_error(lichtung_plot::Error::Data(
            format!("unknown legend alpha target {other:?}; expected point, line or fill").into(),
        ))),
    }
}

fn parse_alpha_unit(name: &str) -> PyResult<AlphaUnitKind> {
    match name {
        "observation" => Ok(AlphaUnitKind::Observation),
        "series" => Ok(AlphaUnitKind::Series),
        "aggregate" => Ok(AlphaUnitKind::Aggregate),
        "bin" => Ok(AlphaUnitKind::Bin),
        "single" => Ok(AlphaUnitKind::Single),
        other => Err(native_error(lichtung_plot::Error::Data(
            format!(
                "unknown legend alpha unit {other:?}; expected observation, series, aggregate, bin or single"
            )
            .into(),
        ))),
    }
}

fn legend_ref_domain(value: &Bound<'_, PyTuple>) -> PyResult<(f64, f64)> {
    if value.len() != 2 {
        return Err(PyTypeError::new_err(format!(
            "LegendRef domain requires a (min, max) 2-tuple; got {} elements",
            value.len()
        )));
    }
    Ok((
        numeric_argument::<f64>(&value.get_item(0)?)?,
        numeric_argument::<f64>(&value.get_item(1)?)?,
    ))
}

/// A semantic reference to automatic native legend groups or their members.
#[pyclass(
    name = "LegendRef",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq, Eq)]
pub(crate) struct PyLegendRef {
    pub(crate) native: LegendRef,
}

impl PyLegendRef {
    fn validated(native: LegendRef) -> PyResult<Self> {
        LegendContent::replace([LegendGroup::from(native.clone())]).map_err(native_error)?;
        Ok(Self { native })
    }
}

#[pymethods]
impl PyLegendRef {
    /// Start a reference to automatic groups of one canonical lowercase kind.
    #[staticmethod]
    #[allow(
        clippy::too_many_arguments,
        reason = "complete LegendRef.group limiters"
    )]
    #[pyo3(signature = (kind, *, field=None, fields=None, channel=None, target=None, unit=None, domain=None, owner=None))]
    fn group(
        kind: &str,
        field: Option<&Bound<'_, PyAny>>,
        fields: Option<&Bound<'_, PyAny>>,
        channel: Option<&Bound<'_, PyAny>>,
        target: Option<&str>,
        unit: Option<&str>,
        domain: Option<&Bound<'_, PyTuple>>,
        owner: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let kind = LegendGroupKind::parse(kind).map_err(native_error)?;
        let mut native = LegendRef::group(kind);
        if let Some(field) = field {
            native = native.field(capture_key(field)?);
        }
        if let Some(fields) = fields {
            native = native
                .fields(legend_ref_fields(fields)?)
                .map_err(native_error)?;
        }
        if let Some(channel) = channel {
            native = native.channel(extract_scale_channel(channel)?);
        }
        if let Some(target) = target {
            native = native.target(parse_alpha_target(target)?);
        }
        if let Some(unit) = unit {
            native = native.unit(parse_alpha_unit(unit)?);
        }
        if let Some(domain) = domain {
            let (min, max) = legend_ref_domain(domain)?;
            native = native.domain(min, max).map_err(native_error)?;
        }
        if let Some(owner) = owner {
            native = native.owner(super::data::access::panel_selector(owner)?);
        }
        Self::validated(native)
    }

    /// Select one discrete category entry by its original raw key.
    fn entry(&self, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::validated(self.native.clone().entry(capture_key(value)?))
    }

    /// Select one paired entry by its ordered raw field/key pairs.
    fn entry_pair(&self, pairs: &Bound<'_, PyAny>) -> PyResult<Self> {
        let native = self
            .native
            .clone()
            .entry_pair(legend_ref_pairs(pairs)?)
            .map_err(native_error)?;
        Self::validated(native)
    }

    /// Select one alpha sample or categorical member by original raw key.
    fn alpha_sample(&self, raw: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::validated(self.native.clone().alpha_sample(capture_key(raw)?))
    }

    /// Select one threshold alpha interval by original boundary endpoints.
    #[pyo3(signature = (lo, hi))]
    fn alpha_interval(&self, lo: &Bound<'_, PyAny>, hi: &Bound<'_, PyAny>) -> PyResult<Self> {
        let lower = if lo.is_none() {
            None
        } else {
            Some(numeric_argument::<f64>(lo)?)
        };
        let upper = if hi.is_none() {
            None
        } else {
            Some(numeric_argument::<f64>(hi)?)
        };
        Self::validated(self.native.clone().alpha_interval(lower, upper))
    }

    #[getter]
    fn kind(&self) -> &'static str {
        self.native.kind().as_str()
    }

    #[getter]
    fn field_key(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .field_key()
            .map(|key| key_object(py, key))
            .transpose()
    }

    #[getter]
    fn fields_keys(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.native.fields_keys() {
            None => Ok(None),
            Some(keys) => {
                let mut items = Vec::new();
                items
                    .try_reserve(keys.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for key in keys {
                    items.push(key_object(py, key)?);
                }
                Ok(Some(PyTuple::new(py, items)?.into_any().unbind()))
            }
        }
    }

    #[getter]
    fn channel_value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .channel_value()
            .map(|channel| {
                enum_member(py, "lichtung_plot.scales", "ScaleChannel", channel.as_str())
            })
            .transpose()
    }

    #[getter]
    fn target_value(&self) -> Option<&'static str> {
        self.native.target_value().map(AlphaTarget::as_str)
    }

    #[getter]
    fn unit_value(&self) -> Option<&'static str> {
        self.native.unit_value().map(AlphaUnitKind::as_str)
    }

    #[getter]
    fn domain_bounds(&self) -> Option<(f64, f64)> {
        self.native.domain_bounds()
    }

    #[getter]
    fn owner_path(&self) -> Option<super::data::access::PyPanelPath> {
        self.native
            .owner_path()
            .map(|path| super::data::access::PyPanelPath {
                native: path.clone(),
            })
    }

    #[getter]
    fn entry_value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .entry_value()
            .map(|key| key_object(py, key))
            .transpose()
    }

    #[getter]
    fn entry_pairs(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.native.entry_pairs() {
            None => Ok(None),
            Some(pairs) => {
                let mut items = Vec::new();
                items
                    .try_reserve(pairs.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for (field, value) in pairs {
                    let field = key_object(py, field)?;
                    let value = key_object(py, value)?;
                    items.push(PyTuple::new(py, [field, value])?.into_any().unbind());
                }
                Ok(Some(PyTuple::new(py, items)?.into_any().unbind()))
            }
        }
    }

    #[getter]
    fn alpha_sample_value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.native
            .alpha_sample_value()
            .map(|key| key_object(py, key))
            .transpose()
    }

    #[getter]
    fn alpha_interval_bounds(&self) -> Option<(Option<f64>, Option<f64>)> {
        self.native.alpha_interval_bounds()
    }
}

/// Original-baseline gap immediately before or after a native reference.
#[pyclass(
    name = "LegendAnchor",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq, Eq)]
pub(crate) struct PyLegendAnchor {
    pub(crate) native: LegendAnchor,
}

#[pymethods]
impl PyLegendAnchor {
    /// Place an inserted or moved item immediately before a native reference.
    #[staticmethod]
    fn before(reference: &PyLegendRef) -> Self {
        Self {
            native: LegendAnchor::before(reference.native.clone()),
        }
    }

    /// Place an inserted or moved item immediately after a native reference.
    #[staticmethod]
    fn after(reference: &PyLegendRef) -> Self {
        Self {
            native: LegendAnchor::after(reference.native.clone()),
        }
    }

    #[getter]
    fn reference(&self) -> PyLegendRef {
        PyLegendRef {
            native: self.native.reference().clone(),
        }
    }

    #[getter]
    fn is_before(&self) -> bool {
        self.native.is_before()
    }

    #[getter]
    fn is_after(&self) -> bool {
        self.native.is_after()
    }
}

/// Callback roots belonging to one declared incremental legend edit.
#[derive(Default)]
pub(crate) enum LegendEditRoots {
    #[default]
    None,
    Single(CallbackRoots),
    Items(Vec<CallbackRoots>),
}

impl LegendEditRoots {
    fn as_slices(&self) -> &[CallbackRoots] {
        match self {
            Self::None => &[],
            Self::Single(roots) => std::slice::from_ref(roots),
            Self::Items(items) => items.as_slice(),
        }
    }

    fn single_roots(&self) -> &[Py<callbacks::CallbackHolder>] {
        match self {
            Self::Single(roots) => roots.as_slice(),
            Self::None => &[],
            Self::Items(_) => {
                debug_assert!(false, "expected single callback root set for edit");
                &[]
            }
        }
    }

    fn item_roots(&self) -> &[CallbackRoots] {
        match self {
            Self::Items(items) => items.as_slice(),
            Self::None => &[],
            Self::Single(_) => {
                debug_assert!(
                    false,
                    "expected per-item callback root sets for insert edit"
                );
                &[]
            }
        }
    }

    fn ensure_live(&self, py: Python<'_>) -> PyResult<()> {
        for roots in self.as_slices() {
            callbacks::ensure_live(py, roots)?;
        }
        Ok(())
    }

    fn clone_roots(&self, py: Python<'_>) -> PyResult<Self> {
        match self {
            Self::None => Ok(Self::None),
            Self::Single(roots) => Ok(Self::Single(callbacks::clone_roots(py, roots)?)),
            Self::Items(items) => {
                let mut copied = Vec::new();
                copied
                    .try_reserve(items.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for roots in items {
                    copied.push(callbacks::clone_roots(py, roots)?);
                }
                Ok(Self::Items(copied))
            }
        }
    }

    fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for roots in self.as_slices() {
            for root in roots {
                visit.call(root)?;
            }
        }
        Ok(())
    }
}

fn extract_legend_edit_item(
    py: Python<'_>,
    item: &Bound<'_, PyAny>,
) -> PyResult<(LegendEditItem, CallbackRoots)> {
    if let Ok(group) = item.cast::<PyLegendGroup>() {
        let group = group.get();
        callbacks::ensure_live(py, &group.roots)?;
        Ok((
            LegendEditItem::Group(group.native.clone()),
            callbacks::clone_roots(py, &group.roots)?,
        ))
    } else if let Ok(entry) = item.cast::<PyLegendEntry>() {
        let (native, roots) = entry.get().snapshot(py)?;
        Ok((LegendEditItem::Entry(native), roots))
    } else if let Ok(reference) = item.cast::<PyLegendRef>() {
        Ok((
            LegendEditItem::from(reference.get().native.clone()),
            Vec::new(),
        ))
    } else {
        Err(PyTypeError::new_err(
            "legend edit items must be LegendGroup, LegendEntry or LegendRef values",
        ))
    }
}

fn legend_edit_item_object(
    py: Python<'_>,
    item: &LegendEditItem,
    roots: &[Py<callbacks::CallbackHolder>],
) -> PyResult<Py<PyAny>> {
    match item {
        LegendEditItem::Group(group) => {
            if let Some(reference) = group.native_ref() {
                debug_assert!(roots.is_empty());
                return Ok(Py::new(
                    py,
                    PyLegendRef {
                        native: reference.clone(),
                    },
                )?
                .into_any());
            }
            callbacks::ensure_live(py, roots)?;
            let group = PyLegendGroup {
                native: group.clone(),
                roots: callbacks::clone_roots(py, roots)?,
            };
            Ok(Py::new(py, group)?.into_any())
        }
        LegendEditItem::Entry(entry) => {
            if let Some(reference) = entry.native_ref() {
                debug_assert!(roots.is_empty());
                return Ok(Py::new(
                    py,
                    PyLegendRef {
                        native: reference.clone(),
                    },
                )?
                .into_any());
            }
            callbacks::ensure_live(py, roots)?;
            let entry = PyLegendEntry {
                native: entry.clone(),
                roots: callbacks::clone_roots(py, roots)?,
            };
            Ok(Py::new(py, entry)?.into_any())
        }
    }
}

/// One incremental native legend edit declared against the unedited baseline.
#[pyclass(
    name = "LegendEdit",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
pub(crate) struct PyLegendEdit {
    pub(crate) native: LegendEdit,
    roots: LegendEditRoots,
}

impl PartialEq for PyLegendEdit {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl Eq for PyLegendEdit {}

impl PyLegendEdit {
    fn validated(native: LegendEdit, roots: LegendEditRoots) -> PyResult<Self> {
        LegendContent::edit([native.clone()]).map_err(native_error)?;
        Ok(Self { native, roots })
    }
}

#[pymethods]
impl PyLegendEdit {
    /// Insert one or more legend groups, entries or native references at an original gap.
    #[staticmethod]
    #[pyo3(signature = (anchor, items))]
    fn insert(py: Python<'_>, anchor: &PyLegendAnchor, items: &Bound<'_, PyAny>) -> PyResult<Self> {
        if items.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "legend edit items must not be a Boolean value",
            ));
        }
        if items.is_instance_of::<PyBytes>() || items.is_instance_of::<PyByteArray>() {
            return Err(PyTypeError::new_err("legend edit items must not be bytes"));
        }
        let raw_items = callbacks::sequence_with_messages::<Py<PyAny>>(
            items,
            "legend edit items must not be str",
            "legend edit items must be an indexable sequence of LegendGroup, LegendEntry or LegendRef, not a mapping or iterator-only input",
        )?;
        let mut natives = Vec::new();
        let mut item_roots = Vec::new();
        natives
            .try_reserve(raw_items.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        item_roots
            .try_reserve(raw_items.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for item in raw_items {
            let (native, roots) = extract_legend_edit_item(py, item.bind(py))?;
            natives.push(native);
            item_roots.push(roots);
        }
        let native = LegendEdit::insert(anchor.native.clone(), natives).map_err(native_error)?;
        Self::validated(native, LegendEditRoots::Items(item_roots))
    }

    /// Remove one native group or discrete entry.
    #[staticmethod]
    fn remove(target: &PyLegendRef) -> PyResult<Self> {
        Self::validated(
            LegendEdit::remove(target.native.clone()),
            LegendEditRoots::None,
        )
    }

    /// Move one native group or discrete entry to an original-baseline anchor gap.
    #[staticmethod]
    fn move_to(target: &PyLegendRef, anchor: &PyLegendAnchor) -> PyResult<Self> {
        Self::validated(
            LegendEdit::move_to(target.native.clone(), anchor.native.clone()),
            LegendEditRoots::None,
        )
    }

    /// Update a native group title or a native discrete entry's label and/or symbol.
    #[staticmethod]
    #[pyo3(signature = (target, *, label=None, symbol=None))]
    fn update(
        py: Python<'_>,
        target: &PyLegendRef,
        label: Option<&Bound<'_, PyAny>>,
        symbol: Option<&PyLegendSymbol>,
    ) -> PyResult<Self> {
        let mut native = LegendEdit::update(target.native.clone());
        if let Some(label) = label {
            native = native.label(text_value(label)?);
        }
        let roots = if let Some(symbol) = symbol {
            let (symbol_native, symbol_roots) = symbol.snapshot(py)?;
            native = native.symbol(symbol_native);
            LegendEditRoots::Single(symbol_roots)
        } else {
            LegendEditRoots::None
        };
        Self::validated(native.into(), roots)
    }

    /// Replace one native group or discrete entry in place with one matching item.
    #[staticmethod]
    fn replace(py: Python<'_>, target: &PyLegendRef, item: &Bound<'_, PyAny>) -> PyResult<Self> {
        let (native_item, item_roots) = extract_legend_edit_item(py, item)?;
        Self::validated(
            LegendEdit::replace(target.native.clone(), native_item),
            LegendEditRoots::Single(item_roots),
        )
    }

    #[getter]
    fn kind(&self) -> PyResult<&'static str> {
        if self.native.insert_spec().is_some() {
            Ok("insert")
        } else if self.native.remove_target().is_some() {
            Ok("remove")
        } else if self.native.move_spec().is_some() {
            Ok("move_to")
        } else if self.native.update_spec().is_some() {
            Ok("update")
        } else if self.native.replace_spec().is_some() {
            Ok("replace")
        } else {
            Err(PyTypeError::new_err("unsupported native legend edit"))
        }
    }

    #[getter]
    fn target(&self) -> Option<PyLegendRef> {
        let reference = self
            .native
            .remove_target()
            .or_else(|| self.native.move_spec().map(|(target, _)| target))
            .or_else(|| self.native.update_spec().map(|(target, _, _)| target))
            .or_else(|| self.native.replace_spec().map(|(target, _)| target))?;
        Some(PyLegendRef {
            native: reference.clone(),
        })
    }

    #[getter]
    fn anchor(&self) -> Option<PyLegendAnchor> {
        let anchor = self
            .native
            .insert_spec()
            .map(|(anchor, _)| anchor)
            .or_else(|| self.native.move_spec().map(|(_, anchor)| anchor))?;
        Some(PyLegendAnchor {
            native: anchor.clone(),
        })
    }

    #[getter]
    fn items(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let Some((_, items)) = self.native.insert_spec() else {
            return Ok(None);
        };
        let item_roots = self.roots.item_roots();
        debug_assert!(item_roots.is_empty() || items.len() == item_roots.len());
        let mut out = Vec::new();
        out.try_reserve(items.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (i, item) in items.iter().enumerate() {
            let roots = item_roots.get(i).map_or(&[][..], Vec::as_slice);
            out.push(legend_edit_item_object(py, item, roots)?);
        }
        Ok(Some(PyTuple::new(py, out)?.into_any().unbind()))
    }

    #[getter]
    fn item(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let Some((_, item)) = self.native.replace_spec() else {
            return Ok(None);
        };
        legend_edit_item_object(py, item, self.roots.single_roots()).map(Some)
    }

    #[getter]
    fn label(&self) -> Option<PyText> {
        let (_, label, _) = self.native.update_spec()?;
        label.map(|text| PyText {
            native: text.clone(),
        })
    }

    #[getter]
    fn symbol(&self, py: Python<'_>) -> PyResult<Option<PyLegendSymbol>> {
        let Some((_, _, Some(symbol))) = self.native.update_spec() else {
            return Ok(None);
        };
        let roots = self.roots.single_roots();
        callbacks::ensure_live(py, roots)?;
        Ok(Some(PyLegendSymbol {
            native: symbol.clone(),
            roots: callbacks::clone_roots(py, roots)?,
        }))
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.roots.traverse(&visit)
    }
}

/// Move or combine complete scientific legends at a Canvas panel.
#[pyclass(
    name = "Legend",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
pub(crate) struct PyLegend {
    pub(crate) native: Legend,
    roots: Vec<CallbackRoots>,
}

impl PartialEq for PyLegend {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl Eq for PyLegend {}

impl PyLegend {
    fn plain(native: Legend) -> Self {
        Self {
            native,
            roots: Vec::new(),
        }
    }

    fn callback_roots(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self.roots.iter().try_fold(0_usize, |count, roots| {
            count
                .checked_add(roots.len())
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
        })?;
        for roots in &self.roots {
            callbacks::ensure_live(py, roots)?;
        }
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for roots in &self.roots {
            pins.extend(roots.iter().map(|root| root.clone_ref(py)));
        }
        Ok(pins)
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(Legend, CallbackRoots)> {
        Ok((self.native.clone(), self.callback_roots(py)?))
    }

    pub(crate) fn component_snapshot(
        &self,
        py: Python<'_>,
    ) -> PyResult<(Legend, Vec<CallbackRoots>)> {
        Ok((
            self.native.clone(),
            callbacks::snapshot_root_groups(py, &self.roots)?,
        ))
    }

    pub(crate) fn from_parts(native: Legend, roots: Vec<CallbackRoots>) -> Self {
        Self { native, roots }
    }

    pub(crate) fn panel_content(&self, py: Python<'_>) -> PyResult<(PanelContent, CallbackRoots)> {
        let content = PanelContent::from(&self.native);
        let roots = self.callback_roots(py)?;
        Ok((content, roots))
    }
}

#[pymethods]
impl PyLegend {
    /// Move the Canvas legend when the policy is "shared".
    #[staticmethod]
    fn shared() -> Self {
        Self::plain(Legend::shared())
    }

    /// Select a Plot by name, (row, column) or PanelPath under "per_plot".
    #[staticmethod]
    fn from_panel(path: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self::plain(Legend::from_panel(
            super::data::access::panel_selector(path)?,
        )))
    }

    /// Stack one or more independent authored groups in declaration order.
    #[staticmethod]
    fn groups(py: Python<'_>, groups: &Bound<'_, PyAny>) -> PyResult<Self> {
        let groups = callbacks::sequence_with_messages::<Py<PyLegendGroup>>(
            groups,
            "legend groups must not be str",
            "legend groups must be an indexable sequence, not a mapping or iterator-only input",
        )?;
        let native = Legend::groups(
            groups
                .iter()
                .map(|group| group.bind(py).get().native.clone()),
        )
        .map_err(crate::native_error)?;
        let mut roots = Vec::new();
        roots
            .try_reserve(groups.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for group in groups {
            let group = group.bind(py).get();
            roots.push(callbacks::clone_live_roots(py, &group.roots)?);
        }
        Ok(Self { native, roots })
    }

    /// Read the declared route or authored groups without preparation.
    #[getter]
    fn source(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        match self.native.source() {
            LegendSource::Shared => Ok(PyString::new(py, "shared").into_any().unbind()),
            LegendSource::Panel(path) => Ok(Py::new(
                py,
                super::data::access::PyPanelPath {
                    native: path.clone(),
                },
            )?
            .into_any()),
            LegendSource::Groups(groups) => {
                debug_assert_eq!(groups.len(), self.roots.len());
                let mut items = Vec::new();
                items
                    .try_reserve(groups.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for (group, roots) in groups.iter().zip(&self.roots) {
                    let group = PyLegendGroup {
                        native: group.clone(),
                        roots: callbacks::clone_live_roots(py, roots)?,
                    };
                    items.push(Py::new(py, group)?);
                }
                Ok(PyTuple::new(py, items)?.into_any().unbind())
            }
            _ => Err(PyTypeError::new_err("unsupported native legend source")),
        }
    }

    #[expect(clippy::needless_pass_by_value, reason = "PyO3 traversal signature")]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in self.roots.iter().flatten() {
            visit.call(root)?;
        }
        Ok(())
    }
}

/// Callback roots for a declared legend content plan, partitioned by plan side.
#[derive(Default)]
pub(crate) struct LegendContentRoots {
    prepend: Vec<CallbackRoots>,
    append: Vec<CallbackRoots>,
    edits: Vec<LegendEditRoots>,
    replace: Option<Vec<CallbackRoots>>,
}

impl LegendContentRoots {
    // A successful content style matches every authored group and update.
    // All programmable formatters and scales in those roles are replaced;
    // callback-built symbols cannot match a declarative symbol style.
    pub(crate) fn retire_styled(
        &mut self,
        before: Option<&LegendContent>,
        after: Option<&LegendContent>,
    ) -> Option<Self> {
        (self.iter().any(|roots| !roots.is_empty()) && before != after)
            .then(|| std::mem::take(self))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &CallbackRoots> {
        self.prepend
            .iter()
            .chain(self.append.iter())
            .chain(self.edits.iter().flat_map(LegendEditRoots::as_slices))
            .chain(self.replace.iter().flatten())
    }

    pub(crate) fn checked_len(&self) -> PyResult<usize> {
        self.iter().try_fold(0_usize, |count, roots| {
            count
                .checked_add(roots.len())
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
        })
    }

    pub(crate) fn clone_roots(&self, py: Python<'_>) -> PyResult<Self> {
        let mut prepend = Vec::new();
        prepend
            .try_reserve(self.prepend.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for roots in &self.prepend {
            prepend.push(callbacks::clone_roots(py, roots)?);
        }
        let mut append = Vec::new();
        append
            .try_reserve(self.append.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for roots in &self.append {
            append.push(callbacks::clone_roots(py, roots)?);
        }
        let mut edits = Vec::new();
        edits
            .try_reserve(self.edits.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for roots in &self.edits {
            edits.push(roots.clone_roots(py)?);
        }
        let replace = match &self.replace {
            Some(groups) => {
                let mut copied = Vec::new();
                copied
                    .try_reserve(groups.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                for roots in groups {
                    copied.push(callbacks::clone_roots(py, roots)?);
                }
                Some(copied)
            }
            None => None,
        };
        Ok(Self {
            prepend,
            append,
            edits,
            replace,
        })
    }

    fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for roots in self.iter() {
            for root in roots {
                visit.call(root)?;
            }
        }
        Ok(())
    }

    fn clone_groups(py: Python<'_>, groups: &[Py<PyLegendGroup>]) -> PyResult<Vec<CallbackRoots>> {
        let mut roots = Vec::new();
        roots
            .try_reserve(groups.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for group in groups {
            let group = group.bind(py).get();
            roots.push(callbacks::clone_live_roots(py, &group.roots)?);
        }
        Ok(roots)
    }

    fn clone_edits(py: Python<'_>, edits: &[Py<PyLegendEdit>]) -> PyResult<Vec<LegendEditRoots>> {
        let mut roots = Vec::new();
        roots
            .try_reserve(edits.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for edit in edits {
            let edit = edit.bind(py).get();
            edit.roots.ensure_live(py)?;
            roots.push(edit.roots.clone_roots(py)?);
        }
        Ok(roots)
    }
}

fn optional_legend_groups(
    value: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<Py<PyLegendGroup>>>> {
    if value.is(unset) {
        return Ok(None);
    }
    if value.is_instance_of::<PyLegendGroup>() {
        let mut groups = Vec::new();
        groups
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        groups.push(value.extract::<Py<PyLegendGroup>>()?);
        return Ok(Some(groups));
    }
    if value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(
            "legend content groups must not be a Boolean value",
        ));
    }
    if value.is_instance_of::<PyBytes>() || value.is_instance_of::<PyByteArray>() {
        return Err(PyTypeError::new_err(
            "legend content groups must not be bytes",
        ));
    }
    callbacks::sequence_with_messages::<Py<PyLegendGroup>>(
        value,
        "legend content groups must not be str",
        "legend content groups must be an indexable sequence of LegendGroup, not a mapping or iterator-only input",
    )
    .map(Some)
}

fn optional_legend_edits(
    value: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<Py<PyLegendEdit>>>> {
    if value.is(unset) {
        return Ok(None);
    }
    if value.is_instance_of::<PyLegendEdit>() {
        let mut edits = Vec::new();
        edits
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        edits.push(value.extract::<Py<PyLegendEdit>>()?);
        return Ok(Some(edits));
    }
    if value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(
            "legend edits must not be a Boolean value",
        ));
    }
    if value.is_instance_of::<PyBytes>() || value.is_instance_of::<PyByteArray>() {
        return Err(PyTypeError::new_err("legend edits must not be bytes"));
    }
    callbacks::sequence_with_messages::<Py<PyLegendEdit>>(
        value,
        "legend edits must not be str",
        "legend edits must be an indexable sequence of LegendEdit, not a mapping or iterator-only input",
    )
    .map(Some)
}

enum LegendReplacementItem {
    Group(Py<PyLegendGroup>),
    Reference(Py<PyLegendRef>),
}

fn optional_legend_replacement(
    value: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<Option<Vec<LegendReplacementItem>>> {
    if value.is(unset) {
        return Ok(None);
    }
    if value.is_instance_of::<PyLegendGroup>() {
        let mut items = Vec::new();
        items
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        items.push(LegendReplacementItem::Group(
            value.extract::<Py<PyLegendGroup>>()?,
        ));
        return Ok(Some(items));
    }
    if value.is_instance_of::<PyLegendRef>() {
        let mut items = Vec::new();
        items
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        items.push(LegendReplacementItem::Reference(
            value.extract::<Py<PyLegendRef>>()?,
        ));
        return Ok(Some(items));
    }
    if value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(
            "legend replacement groups must not be a Boolean value",
        ));
    }
    if value.is_instance_of::<PyBytes>() || value.is_instance_of::<PyByteArray>() {
        return Err(PyTypeError::new_err(
            "legend replacement groups must not be bytes",
        ));
    }
    let py = value.py();
    let items = callbacks::sequence_with_messages::<Py<PyAny>>(
        value,
        "legend replacement groups must not be str",
        "legend replacement must be an indexable sequence of LegendGroup or LegendRef, not a mapping or iterator-only input",
    )?;
    let mut parsed = Vec::new();
    parsed
        .try_reserve(items.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for item in items {
        let item = item.bind(py);
        if item.is_instance_of::<PyLegendGroup>() {
            parsed.push(LegendReplacementItem::Group(
                item.extract::<Py<PyLegendGroup>>()?,
            ));
        } else if item.is_instance_of::<PyLegendRef>() {
            parsed.push(LegendReplacementItem::Reference(
                item.extract::<Py<PyLegendRef>>()?,
            ));
        } else {
            return Err(PyTypeError::new_err(
                "legend replacement items must be LegendGroup or LegendRef values",
            ));
        }
    }
    Ok(Some(parsed))
}

fn native_groups(py: Python<'_>, groups: &[Py<PyLegendGroup>]) -> PyResult<Vec<LegendGroup>> {
    let mut native = Vec::new();
    native
        .try_reserve(groups.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for group in groups {
        native.push(group.bind(py).get().native.clone());
    }
    Ok(native)
}

fn native_edits(py: Python<'_>, edits: &[Py<PyLegendEdit>]) -> PyResult<Vec<LegendEdit>> {
    let mut native = Vec::new();
    native
        .try_reserve(edits.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for edit in edits {
        native.push(edit.bind(py).get().native.clone());
    }
    Ok(native)
}

pub(crate) fn parse_legend_content(
    py: Python<'_>,
    prepend: &Bound<'_, PyAny>,
    append: &Bound<'_, PyAny>,
    edit: &Bound<'_, PyAny>,
    replace: &Bound<'_, PyAny>,
    unset: &Bound<'_, PyAny>,
) -> PyResult<(LegendContent, LegendContentRoots)> {
    let has_prepend = !prepend.is(unset);
    let has_append = !append.is(unset);
    let has_edit = !edit.is(unset);
    let has_replace = !replace.is(unset);
    if has_replace && (has_prepend || has_append || has_edit) {
        return Err(PyTypeError::new_err(
            "legend_content replace= is mutually exclusive with prepend=, append= and edit=",
        ));
    }
    let prepend_groups = optional_legend_groups(prepend, unset)?;
    let append_groups = optional_legend_groups(append, unset)?;
    let edit_items = optional_legend_edits(edit, unset)?;
    let replace_items = optional_legend_replacement(replace, unset)?;
    if let Some(replace_items) = replace_items {
        let mut groups = Vec::new();
        let mut roots = Vec::new();
        groups
            .try_reserve(replace_items.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        roots
            .try_reserve(replace_items.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for item in replace_items {
            match item {
                LegendReplacementItem::Group(group) => {
                    let group = group.bind(py).get();
                    callbacks::ensure_live(py, &group.roots)?;
                    groups.push(group.native.clone());
                    roots.push(callbacks::clone_roots(py, &group.roots)?);
                }
                LegendReplacementItem::Reference(reference) => {
                    let reference = reference.bind(py).get();
                    groups.push(LegendGroup::from(reference.native.clone()));
                    roots.push(Vec::new());
                }
            }
        }
        let content = LegendContent::replace(groups).map_err(crate::native_error)?;
        return Ok((
            content,
            LegendContentRoots {
                prepend: Vec::new(),
                append: Vec::new(),
                edits: Vec::new(),
                replace: Some(roots),
            },
        ));
    }
    let prepend_groups = prepend_groups.unwrap_or_default();
    let append_groups = append_groups.unwrap_or_default();
    let edit_items = edit_items.unwrap_or_default();
    let content = LegendContent::extend_with_edits(
        native_groups(py, &prepend_groups)?,
        native_groups(py, &append_groups)?,
        native_edits(py, &edit_items)?,
    )
    .map_err(crate::native_error)?;
    let prepend_roots = LegendContentRoots::clone_groups(py, &prepend_groups)?;
    let append_roots = LegendContentRoots::clone_groups(py, &append_groups)?;
    let edit_roots = LegendContentRoots::clone_edits(py, &edit_items)?;
    Ok((
        content,
        LegendContentRoots {
            prepend: prepend_roots,
            append: append_roots,
            edits: edit_roots,
            replace: None,
        },
    ))
}

/// Read-only declaration of a Plot or Canvas legend content plan.
#[pyclass(
    name = "LegendContent",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
pub(crate) struct PyLegendContent {
    native: LegendContent,
    roots: LegendContentRoots,
}

impl PartialEq for PyLegendContent {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl Eq for PyLegendContent {}

impl PyLegendContent {
    pub(crate) fn new(native: LegendContent, roots: LegendContentRoots) -> Self {
        Self { native, roots }
    }

    fn groups_tuple(
        py: Python<'_>,
        groups: &[LegendGroup],
        roots: &[CallbackRoots],
    ) -> PyResult<Py<PyAny>> {
        // A portable recipe has native declarations without Python callback slots.
        debug_assert!(roots.is_empty() || groups.len() == roots.len());
        let mut items: Vec<Py<PyAny>> = Vec::new();
        items
            .try_reserve(groups.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (i, group) in groups.iter().enumerate() {
            let roots = roots.get(i).map_or(&[][..], Vec::as_slice);
            if let Some(reference) = group.native_ref() {
                debug_assert!(roots.is_empty());
                items.push(
                    Py::new(
                        py,
                        PyLegendRef {
                            native: reference.clone(),
                        },
                    )?
                    .into_any(),
                );
                continue;
            }
            callbacks::ensure_live(py, roots)?;
            let group = PyLegendGroup {
                native: group.clone(),
                roots: callbacks::clone_roots(py, roots)?,
            };
            items.push(Py::new(py, group)?.into_any());
        }
        Ok(PyTuple::new(py, items)?.into_any().unbind())
    }
}

#[pymethods]
impl PyLegendContent {
    #[getter]
    fn is_auto(&self) -> bool {
        self.native.is_auto()
    }

    #[getter]
    fn is_replace(&self) -> bool {
        self.native.is_replace()
    }

    #[getter]
    fn prepend_groups(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Self::groups_tuple(py, self.native.prepend_groups(), &self.roots.prepend)
    }

    #[getter]
    fn append_groups(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Self::groups_tuple(py, self.native.append_groups(), &self.roots.append)
    }

    #[getter]
    fn edits(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let edits = self.native.edits();
        debug_assert!(self.roots.edits.is_empty() || edits.len() == self.roots.edits.len());
        let mut items = Vec::new();
        items
            .try_reserve(edits.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (i, edit) in edits.iter().enumerate() {
            let roots = self.roots.edits.get(i).unwrap_or(&LegendEditRoots::None);
            roots.ensure_live(py)?;
            let edit = PyLegendEdit {
                native: edit.clone(),
                roots: roots.clone_roots(py)?,
            };
            items.push(Py::new(py, edit)?);
        }
        Ok(PyTuple::new(py, items)?.into_any().unbind())
    }

    #[getter]
    fn replace_groups(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.native.replace_groups() {
            None => Ok(None),
            Some(groups) => {
                let roots = self.roots.replace.as_deref().unwrap_or(&[]);
                Self::groups_tuple(py, groups, roots).map(Some)
            }
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.roots.traverse(&visit)
    }
}

/// Visible guide ink or independent axis tick. Read kind, section and index first.
///
/// Legend hits have an integer section; independent axis tick hits have
/// section=None and expose axis, is_minor, value, numeric_operand and
/// category_key. Colorbar ticks have a float value, bins have lower, upper and
/// closed, and symbols, image keys and custom callback keys have a part.
/// Symbols have an optional outline. Swatches, symbols and bins have a color;
/// image and custom keys have none. Inapplicable attributes return None.
#[pyclass(
    name = "GuideHit",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(PartialEq)]
pub(super) struct PyGuideHit(pub(super) GuideHit);

impl PyGuideHit {
    fn identity(&self) -> PyResult<(&'static str, Option<usize>, usize)> {
        match &self.0 {
            GuideHit::Swatch { section, index, .. } => Ok(("swatch", Some(*section), *index)),
            GuideHit::Symbol { section, index, .. } => Ok(("symbol", Some(*section), *index)),
            GuideHit::Image { section, index, .. } => Ok(("image", Some(*section), *index)),
            GuideHit::Custom { section, index, .. } => Ok(("custom", Some(*section), *index)),
            GuideHit::ColorbarTick { section, index, .. } => {
                Ok(("colorbar_tick", Some(*section), *index))
            }
            GuideHit::ColorbarBin { section, index, .. } => {
                Ok(("colorbar_bin", Some(*section), *index))
            }
            GuideHit::AxisTick(tick) => Ok(("axis_tick", None, tick.source_index())),
            _ => Err(pyo3::exceptions::PyTypeError::new_err(
                "unsupported native guide hit",
            )),
        }
    }
}

#[pymethods]
impl PyGuideHit {
    #[getter]
    fn kind(&self) -> PyResult<&'static str> {
        Ok(self.identity()?.0)
    }

    #[getter]
    fn section(&self) -> PyResult<Option<usize>> {
        Ok(self.identity()?.1)
    }

    #[getter]
    fn index(&self) -> PyResult<usize> {
        Ok(self.identity()?.2)
    }

    /// Coordinate axis owning an independent axis tick, or None for legend hits.
    #[getter]
    fn axis(&self) -> Option<PyAxisRef> {
        match &self.0 {
            GuideHit::AxisTick(tick) => Some(PyAxisRef {
                native: tick.axis().clone(),
            }),
            _ => None,
        }
    }

    /// Whether an independent axis tick hit belongs to a minor tick, or None.
    #[getter]
    fn is_minor(&self) -> Option<bool> {
        match &self.0 {
            GuideHit::AxisTick(tick) => Some(tick.is_minor()),
            _ => None,
        }
    }

    /// Zero-based position in the flattened key, counted back to front.
    #[getter]
    fn part(&self) -> Option<usize> {
        match &self.0 {
            GuideHit::Symbol { part, .. }
            | GuideHit::Image { part, .. }
            | GuideHit::Custom { part, .. } => Some(*part),
            _ => None,
        }
    }

    /// Original outline RGBA, including a declared transparent outline.
    #[getter]
    fn outline(&self) -> Option<PyColor> {
        match &self.0 {
            GuideHit::Symbol { outline, .. } => outline.map(|native| PyColor { native }),
            _ => None,
        }
    }

    /// Original tick value before formatting, or None when mathematical, categorical or inapplicable.
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match &self.0 {
            GuideHit::ColorbarTick { value, .. } => {
                Ok(Some(PyFloat::new(py, *value).into_any().unbind()))
            }
            GuideHit::AxisTick(tick) => tick
                .value()
                .map(|value| super::data::axis_value_object(py, value))
                .transpose(),
            _ => Ok(None),
        }
    }

    /// Lossless numeric operand for a numeric independent axis tick, detached from callbacks and frames.
    #[getter]
    fn numeric_operand(&self) -> PyResult<Option<PyNumericOperand>> {
        match &self.0 {
            GuideHit::AxisTick(tick) => tick
                .numeric_operand()
                .map(PyNumericOperand::from_native)
                .transpose(),
            _ => Ok(None),
        }
    }

    /// Original category key before display aliasing for a categorical independent axis tick.
    #[getter]
    fn category_key(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match &self.0 {
            GuideHit::AxisTick(tick) => tick
                .category_key()
                .map(|key| super::data::key_object(py, key))
                .transpose(),
            _ => Ok(None),
        }
    }

    #[getter]
    fn lower(&self) -> Option<f64> {
        match &self.0 {
            GuideHit::ColorbarBin { lower, .. } => Some(*lower),
            _ => None,
        }
    }

    #[getter]
    fn upper(&self) -> Option<f64> {
        match &self.0 {
            GuideHit::ColorbarBin { upper, .. } => Some(*upper),
            _ => None,
        }
    }

    /// Included bin endpoints, using the spelling of IntervalKey.closed.
    #[getter]
    fn closed(&self) -> Option<&'static str> {
        match &self.0 {
            GuideHit::ColorbarBin { closed, .. } => {
                Some(super::data::interval_closed_name(*closed))
            }
            _ => None,
        }
    }

    /// Original RGBA paint before compositing.
    #[getter]
    fn color(&self) -> Option<PyColor> {
        match &self.0 {
            GuideHit::Swatch { color, .. }
            | GuideHit::Symbol { color, .. }
            | GuideHit::ColorbarBin { color, .. } => Some(PyColor { native: *color }),
            _ => None,
        }
    }
}

/// An authored key. Omit color or pass None to use the Canvas theme.
#[pyclass(
    name = "LegendSymbol",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
pub(crate) struct PyLegendSymbol {
    native: LegendSymbol,
    roots: CallbackRoots,
}

impl PartialEq for PyLegendSymbol {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl Eq for PyLegendSymbol {}

impl PyLegendSymbol {
    fn plain(native: LegendSymbol) -> Self {
        Self {
            native,
            roots: Vec::new(),
        }
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(LegendSymbol, CallbackRoots)> {
        Ok((
            self.native.clone(),
            callbacks::clone_live_roots(py, &self.roots)?,
        ))
    }

    pub(crate) fn from_parts(native: LegendSymbol, roots: CallbackRoots) -> Self {
        Self { native, roots }
    }

    pub(crate) fn panel_content(&self, py: Python<'_>) -> PyResult<(PanelContent, CallbackRoots)> {
        let (native, roots) = self.snapshot(py)?;
        let content = PanelContent::try_from(&native).map_err(crate::native_error)?;
        Ok((content, roots))
    }
}

#[pymethods]
impl PyLegendSymbol {
    /// A marker with an integral CSS-pixel radius. Pass outline=None to disable the theme outline.
    /// `color` accepts `Color`, `OpaqueColor`, hex `#RRGGBB[AA]`, or namespaced color string (`css:`, `xkcd:`, `crayon:`).
    #[staticmethod]
    #[pyo3(signature = (color=None, *, shape=None, radius=None, outline=omitted()),
        text_signature = "(color=None, *, shape=None, radius=None, outline=...)")]
    fn point(
        py: Python<'_>,
        color: Option<&Bound<'_, PyAny>>,
        shape: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = numeric_argument)] radius: Option<u32>,
        outline: Py<PyAny>,
    ) -> PyResult<Self> {
        let mut native = LegendSymbol::point(color.map(extract_color_any).transpose()?);
        if let Some(shape) = shape {
            native = native
                .shape(extract_point_shape(shape)?)
                .map_err(native_error)?;
        }
        if let Some(radius) = radius {
            native = native.radius(radius).map_err(native_error)?;
        }
        let outline = &outline.into_bound(py);
        if !is_omitted(outline) {
            let style = outline
                .extract::<Option<PyRef<'_, PyPointOutlineTheme>>>()?
                .map_or(StyleOverride::Disabled, |o| {
                    StyleOverride::Set(o.native.clone())
                });
            native = native.point_outline(style).map_err(native_error)?;
        }
        Ok(Self::plain(native))
    }

    /// A series stroke with optional CSS-pixel width and native dash pattern.
    /// `color` accepts `Color`, `OpaqueColor`, hex `#RRGGBB[AA]`, or namespaced color string (`css:`, `xkcd:`, `crayon:`).
    #[staticmethod]
    #[pyo3(signature = (color=None, *, width=None, pattern=None))]
    fn line(
        color: Option<&Bound<'_, PyAny>>,
        #[pyo3(from_py_with = numeric_argument)] width: Option<f32>,
        pattern: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut native = LegendSymbol::line(color.map(extract_color_any).transpose()?);
        if let Some(width) = width {
            native = native.width(width).map_err(native_error)?;
        }
        if let Some(pattern) = pattern {
            native = native
                .pattern(extract_line_pattern(pattern)?)
                .map_err(native_error)?;
        }
        Ok(Self::plain(native))
    }

    /// A literal swatch or the theme's bar body. Pass outline=None to disable its outline.
    /// `color` accepts `Color`, `OpaqueColor`, hex `#RRGGBB[AA]`, or namespaced color string (`css:`, `xkcd:`, `crayon:`).
    #[staticmethod]
    #[pyo3(signature = (color=None, *, outline=omitted()),
        text_signature = "(color=None, *, outline=...)")]
    fn fill(
        py: Python<'_>,
        color: Option<&Bound<'_, PyAny>>,
        outline: Py<PyAny>,
    ) -> PyResult<Self> {
        let mut native = LegendSymbol::fill(color.map(extract_color_any).transpose()?);
        let outline = &outline.into_bound(py);
        if !is_omitted(outline) {
            let style = outline
                .extract::<Option<PyRef<'_, PyOutlineTheme>>>()?
                .map_or(StyleOverride::Disabled, |o| {
                    StyleOverride::Set(o.native.clone())
                });
            native = native.fill_outline(style).map_err(native_error)?;
        }
        Ok(Self::plain(native))
    }

    /// One image key from composition.ImageAsset with CSS fit, position and key_size.
    #[staticmethod]
    #[pyo3(signature = (asset, *, fit="contain", position=omitted(), key_size=omitted()),
        text_signature = "(asset, *, fit='contain', position='center', key_size='native')")]
    fn image(
        py: Python<'_>,
        asset: &PyImageAsset,
        fit: &str,
        position: Py<PyAny>,
        key_size: Py<PyAny>,
    ) -> PyResult<Self> {
        let fit: ObjectFit = fit.parse().map_err(native_error)?;
        let position = position.into_bound(py);
        let position = if is_omitted(&position) {
            lichtung_plot::composition::ObjectPosition::center()
        } else {
            super::composition::position(&position)?
        };
        let key_size = key_size.into_bound(py);
        let key_size = if is_omitted(&key_size) {
            KeySize::Native
        } else {
            guide_key_size(&key_size)?
        };
        let native = LegendSymbol::image(&asset.native)
            .fit(fit)
            .map_err(native_error)?
            .position(position)
            .map_err(native_error)?
            .key_size(key_size)
            .map_err(native_error)?;
        Ok(Self::plain(native))
    }

    /// One callback-built local key, evaluated once per declaration identity.
    #[staticmethod]
    #[pyo3(signature = (callback, *, fit="contain", position=omitted(), key_size=omitted()),
        text_signature = "(callback, *, fit='contain', position='center', key_size='native')")]
    fn build(
        py: Python<'_>,
        callback: &Bound<'_, PyAny>,
        fit: &str,
        position: Py<PyAny>,
        key_size: Py<PyAny>,
    ) -> PyResult<Self> {
        let fit: ObjectFit = fit.parse().map_err(native_error)?;
        let position = position.into_bound(py);
        let position = if is_omitted(&position) {
            lichtung_plot::composition::ObjectPosition::center()
        } else {
            super::composition::position(&position)?
        };
        let key_size = key_size.into_bound(py);
        let key_size = if is_omitted(&key_size) {
            KeySize::Native
        } else {
            guide_key_size(&key_size)?
        };
        let (native, roots) = callbacks::legend_build_function(py, callback)?;
        let native = native
            .fit(fit)
            .map_err(native_error)?
            .position(position)
            .map_err(native_error)?
            .key_size(key_size)
            .map_err(native_error)?;
        Ok(Self { native, roots })
    }

    /// Overlay a nonempty sequence of symbols, back to front.
    #[staticmethod]
    fn combine(py: Python<'_>, parts: &Bound<'_, PyAny>) -> PyResult<Self> {
        let ordered = ordered_sequence(parts)?;
        let parts = callbacks::sequence_with_messages::<Py<Self>>(
            ordered.as_any(),
            "legend symbols must not be str",
            "legend symbols must be an indexable sequence, not a mapping or iterator-only input",
        )?;
        let (natives, roots) =
            callbacks::snapshot_many(py, &parts, |part, py| part.bind(py).get().snapshot(py))?;
        let native = LegendSymbol::combine(natives).map_err(native_error)?;
        Ok(Self { native, roots })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
}

/// Pair a string or native Text label with a legend symbol.
#[pyclass(
    name = "LegendEntry",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
pub(crate) struct PyLegendEntry {
    native: LegendEntry,
    roots: CallbackRoots,
}

impl PartialEq for PyLegendEntry {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl Eq for PyLegendEntry {}

impl PyLegendEntry {
    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(LegendEntry, CallbackRoots)> {
        Ok((
            self.native.clone(),
            callbacks::clone_live_roots(py, &self.roots)?,
        ))
    }

    pub(crate) fn from_parts(native: LegendEntry, roots: CallbackRoots) -> Self {
        Self { native, roots }
    }

    pub(crate) fn panel_content(&self, py: Python<'_>) -> PyResult<(PanelContent, CallbackRoots)> {
        let (native, roots) = self.snapshot(py)?;
        let content = PanelContent::try_from(&native).map_err(crate::native_error)?;
        Ok((content, roots))
    }
}

#[pymethods]
impl PyLegendEntry {
    #[new]
    fn new(py: Python<'_>, label: &Bound<'_, PyAny>, symbol: &PyLegendSymbol) -> PyResult<Self> {
        let (native, roots) = symbol.snapshot(py)?;
        Ok(Self {
            native: LegendEntry::new(text_value(label)?, native),
            roots,
        })
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
}

/// An independent explanation placed as one Canvas panel.
#[pyclass(
    name = "LegendGroup",
    module = "lichtung_plot.guides",
    frozen,
    eq,
    skip_from_py_object
)]
pub(crate) struct PyLegendGroup {
    native: LegendGroup,
    roots: CallbackRoots,
}

impl PartialEq for PyLegendGroup {
    fn eq(&self, other: &Self) -> bool {
        self.native == other.native
    }
}

impl PyLegendGroup {
    fn new(
        mut native: LegendGroup,
        title: Option<&Bound<'_, PyAny>>,
        roots: CallbackRoots,
    ) -> PyResult<Self> {
        if let Some(title) = title {
            native = native.title(text_value(title)?);
        }
        Ok(Self { native, roots })
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<(LegendGroup, CallbackRoots)> {
        Ok((
            self.native.clone(),
            callbacks::clone_live_roots(py, &self.roots)?,
        ))
    }

    pub(crate) fn from_parts(native: LegendGroup, roots: CallbackRoots) -> Self {
        Self { native, roots }
    }

    pub(crate) fn panel_content(&self, py: Python<'_>) -> PyResult<(PanelContent, CallbackRoots)> {
        let content = PanelContent::try_from(&self.native).map_err(crate::native_error)?;
        Ok((content, callbacks::clone_live_roots(py, &self.roots)?))
    }
}

#[pymethods]
impl PyLegendGroup {
    /// Capture a nonempty sequence in order, including repeated labels and colors.
    #[staticmethod]
    #[pyo3(signature = (entries, *, title=None))]
    fn entries(
        py: Python<'_>,
        entries: &Bound<'_, PyAny>,
        title: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let items = callbacks::sequence_with_messages::<Py<PyAny>>(
            entries,
            "legend entries must not be str",
            "legend entries must be an indexable sequence of LegendEntry or LegendRef, not a mapping or iterator-only input",
        )?;
        let (natives, roots) = callbacks::snapshot_many(py, &items, |item, py| {
            let item = item.bind(py);
            if let Ok(entry) = item.cast::<PyLegendEntry>() {
                entry.get().snapshot(py)
            } else if let Ok(reference) = item.cast::<PyLegendRef>() {
                Ok((
                    LegendEntry::from(reference.get().native.clone()),
                    Vec::new(),
                ))
            } else {
                Err(PyTypeError::new_err(
                    "legend entries must be LegendEntry or LegendRef values",
                ))
            }
        })?;
        let native = LegendGroup::entries(natives).map_err(crate::native_error)?;
        Self::new(native, title, roots)
    }

    /// Display an ordered palette as adjacent cells, optionally labeled with str or Text.
    #[staticmethod]
    #[pyo3(signature = (palette, *, labels=None, title=None, orientation="horizontal", cell_size=None))]
    fn swatches(
        palette: &Bound<'_, PyAny>,
        labels: Option<&Bound<'_, PyAny>>,
        title: Option<&Bound<'_, PyAny>>,
        orientation: &str,
        #[pyo3(from_py_with = crate::input::numeric_argument)] cell_size: Option<f64>,
    ) -> PyResult<Self> {
        let orientation = guide_orientation(orientation)?;
        let mut native = if let Ok(palette) = palette.cast::<PyQualitativePalette>() {
            LegendGroup::swatches(&palette.get().native)
        } else {
            let colors = map_ordered_sequence(palette, extract_color_any)?;
            LegendGroup::swatches(colors)
        }
        .map_err(crate::native_error)?
        .orientation(orientation);
        if let Some(labels) = labels {
            let labels = map_ordered_sequence(labels, text_value)?;
            native = native.labels(labels).map_err(crate::native_error)?;
        }
        if let Some(side) = cell_size {
            native = native.cell_size(side).map_err(crate::native_error)?;
        }
        Self::new(native, title, Vec::new())
    }

    /// Explain a continuous scale, optionally supplying its exact domain and numeric format.
    ///
    /// `domain` accepts `ColorDomain`, a `(minimum, maximum)` 2-tuple of `float | Quantity`, or `None`.
    /// `format` accepts `NumericFormat`, a format specifier `str` (parsed via `NumericFormat.from_specifier(...)`), or `None`.
    #[staticmethod]
    #[pyo3(signature = (scale, *, domain=None, title=None, format=None, orientation="vertical"))]
    fn colorbar(
        py: Python<'_>,
        scale: &PyContinuousColorScale,
        domain: Option<&Bound<'_, PyAny>>,
        title: Option<&Bound<'_, PyAny>>,
        format: Option<&Bound<'_, PyAny>>,
        orientation: &str,
    ) -> PyResult<Self> {
        let orientation = guide_orientation(orientation)?;
        let requested = domain
            .map(super::policy::extract_color_domain)
            .transpose()?;
        let (scale, mut roots) = scale.snapshot(py)?;
        let scale = if let Some(domain) = requested {
            if let Some(existing) = scale.get_domain() {
                if existing != &domain {
                    return Err(crate::data_error(format!(
                        "colorbar domain [{}, {}] conflicts with the scale's existing domain [{}, {}]",
                        domain.minimum(),
                        domain.maximum(),
                        existing.minimum(),
                        existing.maximum(),
                    )));
                }
                scale
            } else {
                let pins = callbacks::clone_roots(py, &roots)?;
                callbacks::with_operation(
                    py,
                    pins,
                    None,
                    lichtung_plot::operation::OperationOptions::default(),
                    move |_| scale.domain(Some(domain)),
                )?
            }
        } else {
            scale
        };
        let mut native = LegendGroup::colorbar(scale)
            .map_err(crate::native_error)?
            .orientation(orientation);
        if let Some(format) = format {
            let (policy, callbacks) = super::numeric::extract_numeric_format(py, format)?;
            native = native.format(policy);
            roots
                .try_reserve(callbacks.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            roots.extend(callbacks);
        }
        Self::new(native, title, roots)
    }

    /// Explain an explicit alpha mapping using a native legend symbol.
    ///
    /// `format` accepts `NumericFormat`, a format specifier `str` (parsed via `NumericFormat.from_specifier(...)`), or `None`.
    #[staticmethod]
    #[pyo3(signature = (mapping, symbol, *, component=None, title=None, examples=None, format=None))]
    fn alpha(
        py: Python<'_>,
        mapping: &PyAlphaMapping,
        symbol: &PyLegendSymbol,
        component: Option<&Bound<'_, PyAny>>,
        title: Option<&Bound<'_, PyAny>>,
        examples: Option<&Bound<'_, PyAny>>,
        format: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (symbol, mut roots) = symbol.snapshot(py)?;
        let mut native =
            LegendGroup::alpha(mapping.native.clone(), symbol).map_err(crate::native_error)?;
        if let Some(component) = component {
            let part = crate::input::numeric_argument::<usize>(component)?;
            native = native.component(part).map_err(crate::native_error)?;
        }
        if let Some(examples) = examples {
            let samples = map_ordered_sequence(examples, |value| {
                crate::input::alpha::alpha_literal(value, "alpha legend example")
            })?;
            native = native.examples(samples).map_err(crate::native_error)?;
        }
        if let Some(format) = format {
            let (policy, callbacks) = super::numeric::extract_numeric_format(py, format)?;
            native = native.format(policy);
            roots
                .try_reserve(callbacks.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            roots.extend(callbacks);
        }
        let group = Self::new(native, title, roots)?;
        Legend::groups([group.native.clone()]).map_err(crate::native_error)?;
        Ok(group)
    }

    #[expect(clippy::needless_pass_by_value, reason = "PyO3 traversal signature")]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in &self.roots {
            visit.call(root)?;
        }
        Ok(())
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyLegendRef>()?;
    module.add_class::<PyLegendAnchor>()?;
    module.add_class::<PyLegendEdit>()?;
    module.add_class::<PyLegend>()?;
    module.add_class::<PyGuideHit>()?;
    module.add_class::<PyLegendSymbol>()?;
    module.add_class::<PyLegendEntry>()?;
    module.add_class::<PyLegendGroup>()?;
    module.add_class::<PyLegendContent>()
}
