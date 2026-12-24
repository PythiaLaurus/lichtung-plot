//! Owned measurement snapshots. Only the core resolves names and converts values.
use crate::native_error;
use lichtung_plot::coordinates::NumericCoordinate;
use lichtung_plot::units::{
    Converter, Equivalency, LogKind, Measurement, Quantity, QuantityKind, Unit, UnitFormat,
    UnitRegistry, UnitSyntax, UnitTarget, UnitTargetDomain,
};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::{PyBool, PyInt, PyString, PyTuple},
};
use std::collections::BTreeMap;

#[pyclass(name = "Unit", module = "lichtung_plot.units", frozen, eq)]
#[derive(PartialEq)]
pub(crate) struct PyUnit(pub(crate) Unit);

pub(crate) type PyPhysicalDomain = ((f64, f64), Option<PyUnit>);

#[pyclass(name = "Quantity", module = "lichtung_plot.units", frozen, eq)]
#[derive(PartialEq)]
pub(crate) struct PyQuantity(pub(crate) Quantity);

#[pyclass(name = "UnitRegistry", module = "lichtung_plot.units", frozen)]
pub(crate) struct PyUnitRegistry(pub(crate) UnitRegistry);

#[pyclass(name = "UnitTarget", module = "lichtung_plot.units", frozen, eq)]
#[derive(PartialEq)]
pub(crate) struct PyUnitTarget(pub(crate) UnitTarget);

#[pyclass(name = "Equivalency", module = "lichtung_plot.units", frozen, eq)]
#[derive(PartialEq)]
pub(crate) struct PyEquivalency(pub(crate) Equivalency);

#[pyclass(name = "Converter", module = "lichtung_plot.units", frozen)]
pub(crate) struct PyConverter(pub(crate) Converter);

/// Published CODATA coefficient and its exact power in a resolved unit.
#[pyclass(name = "Measurement", module = "lichtung_plot.units", frozen, eq)]
#[derive(PartialEq)]
struct PyMeasurement {
    record: Measurement,
    #[pyo3(get)]
    exponent: (i64, i64),
}

#[pymethods]
impl PyMeasurement {
    #[getter]
    fn unit(&self) -> &str {
        self.record.unit()
    }
    #[getter]
    fn nominal(&self) -> &str {
        self.record.nominal()
    }
    #[getter]
    fn standard_uncertainty(&self) -> &str {
        self.record.standard_uncertainty()
    }
}

impl From<&Unit> for PyUnit {
    fn from(value: &Unit) -> Self {
        Self(value.clone())
    }
}
impl From<&UnitTarget> for PyUnitTarget {
    fn from(value: &UnitTarget) -> Self {
        Self(value.clone())
    }
}

pub(crate) fn extract_unit(value: &Bound<'_, PyAny>) -> PyResult<Unit> {
    if let Ok(unit) = value.cast::<PyUnit>() {
        return Ok(unit.get().0.clone());
    }
    if let Ok(text) = value.cast::<PyString>() {
        return Unit::parse(&text.extract::<String>()?).map_err(native_error);
    }
    Err(PyTypeError::new_err("expected a Unit or a unit expression"))
}
pub(crate) fn component_units(
    values: Option<Vec<Option<Bound<'_, PyAny>>>>,
) -> PyResult<Option<Vec<Option<Unit>>>> {
    values
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_ref().map(extract_unit).transpose())
                .collect()
        })
        .transpose()
}

pub(crate) fn extract_target(value: &Bound<'_, PyAny>) -> PyResult<UnitTarget> {
    if let Ok(target) = value.cast::<PyUnitTarget>() {
        return Ok(target.get().0.clone());
    }
    UnitTarget::fixed(extract_unit(value)?).map_err(native_error)
}
fn parse_syntax(name: &str) -> PyResult<UnitSyntax> {
    match name {
        "scientific" => Ok(UnitSyntax::Scientific),
        "ucum" => Ok(UnitSyntax::Ucum),
        _ => Err(PyValueError::new_err(
            "syntax must be 'scientific' or 'ucum'",
        )),
    }
}
const KINDS: &[(QuantityKind, &str)] = &[
    (QuantityKind::Ordinary, "ordinary"),
    (QuantityKind::Temperature, "temperature"),
    (
        QuantityKind::TemperatureUnspecified,
        "temperature_unspecified",
    ),
    (
        QuantityKind::TemperatureDifference,
        "temperature_difference",
    ),
    (QuantityKind::Frequency, "frequency"),
    (QuantityKind::Activity, "activity"),
    (QuantityKind::Energy, "energy"),
    (QuantityKind::Torque, "torque"),
    (QuantityKind::AbsorbedDose, "absorbed_dose"),
    (QuantityKind::EquivalentDose, "equivalent_dose"),
    (QuantityKind::Power, "power"),
    (QuantityKind::ApparentPower, "apparent_power"),
    (QuantityKind::Action, "action"),
    (QuantityKind::CatalyticActivity, "catalytic_activity"),
    (QuantityKind::Entropy, "entropy"),
    (QuantityKind::Exposure, "exposure"),
    (QuantityKind::HeartRate, "heart_rate"),
    (QuantityKind::LinearMassDensity, "linear_mass_density"),
    (QuantityKind::Luminance, "luminance"),
    (QuantityKind::MagneticMoment, "magnetic_moment"),
    (QuantityKind::MagnetomotiveForce, "magnetomotive_force"),
    (QuantityKind::MembraneFlux, "membrane_flux"),
    (QuantityKind::MolarEntropy, "molar_entropy"),
    (QuantityKind::Permeability, "permeability"),
    (QuantityKind::RadiantExposure, "radiant_exposure"),
    (QuantityKind::ReducedElectricField, "reduced_electric_field"),
    (
        QuantityKind::SedimentationCoefficient,
        "sedimentation_coefficient",
    ),
    (QuantityKind::SpecificLength, "specific_length"),
    (QuantityKind::Strain, "strain"),
    (QuantityKind::VolumeFlowRate, "volume_flow_rate"),
    (QuantityKind::Wavenumber, "wavenumber"),
];

fn parse_log_kind(kind: &str) -> PyResult<LogKind> {
    match kind {
        "power" => Ok(LogKind::Power),
        "amplitude" => Ok(LogKind::Amplitude),
        "ratio" => Ok(LogKind::Ratio),
        "frequency_ratio" => Ok(LogKind::FrequencyRatio),
        "rms_sound_pressure" => Ok(LogKind::RmsSoundPressure),
        "rms_voltage" => Ok(LogKind::RmsVoltage),
        "electric_field_strength" => Ok(LogKind::ElectricFieldStrength),
        _ => Err(PyValueError::new_err(format!(
            "unknown logarithmic convention: {kind}"
        ))),
    }
}

#[pymethods]
impl PyUnit {
    #[new]
    #[pyo3(signature=(expression,*,syntax="scientific"))]
    fn new(expression: &str, syntax: &str) -> PyResult<Self> {
        Unit::parse_with(expression, parse_syntax(syntax)?)
            .map(Self)
            .map_err(native_error)
    }
    /// Encode the value for the Arrow field key org.lichtung.plot.unit.
    fn to_arrow_metadata(&self) -> PyResult<String> {
        self.0.to_arrow_metadata().map_err(native_error)
    }
    /// Reconstruct a standard or self-contained Arrow field unit.
    #[staticmethod]
    fn from_arrow_metadata(value: &str) -> PyResult<Self> {
        Unit::from_arrow_metadata(value)
            .map(Self)
            .map_err(native_error)
    }
    /// Select the physical convention of a logarithmic ratio.
    #[staticmethod]
    fn log_ratio(expression: &str, kind: &str) -> PyResult<Self> {
        Unit::log_ratio(expression, parse_log_kind(kind)?)
            .map(Self)
            .map_err(native_error)
    }

    /// Capture a positive, dimensioned linear reference for a decibel level.
    #[staticmethod]
    fn log_level(expression: &str, reference: &PyQuantity, kind: &str) -> PyResult<Self> {
        Unit::log_level(expression, reference.0.clone(), parse_log_kind(kind)?)
            .map(Self)
            .map_err(native_error)
    }

    #[getter]
    fn log_kind(&self) -> Option<&'static str> {
        self.0.log_kind().map(|kind| match kind {
            LogKind::Power => "power",
            LogKind::Amplitude => "amplitude",
            LogKind::Ratio => "ratio",
            LogKind::FrequencyRatio => "frequency_ratio",
            LogKind::RmsSoundPressure => "rms_sound_pressure",
            LogKind::RmsVoltage => "rms_voltage",
            LogKind::ElectricFieldStrength => "electric_field_strength",
        })
    }

    #[getter]
    fn reference(&self) -> Option<PyQuantity> {
        self.0.reference().map(PyQuantity)
    }

    #[getter]
    fn family(&self) -> Option<&str> {
        self.0.family()
    }

    /// Uncancelled identities with their rational powers.
    #[getter]
    fn symbolic_factors(&self) -> BTreeMap<&str, (i64, i64)> {
        self.0.symbolic_factors().collect()
    }

    #[getter]
    fn contexts(&self) -> BTreeMap<&str, &str> {
        self.0.contexts().collect()
    }

    /// Remaining measured coefficients keyed by versioned CODATA identity.
    #[getter]
    fn measurements(&self) -> BTreeMap<&str, PyMeasurement> {
        self.0
            .measurements()
            .map(|(id, record, exponent)| {
                (
                    id,
                    PyMeasurement {
                        record: record.clone(),
                        exponent,
                    },
                )
            })
            .collect()
    }

    #[getter]
    fn expression(&self) -> &str {
        self.0.expression()
    }
    #[getter]
    fn canonical_expression(&self) -> &str {
        self.0.canonical_expression()
    }
    #[getter]
    fn definition_identity(&self) -> String {
        self.0.definition_identity()
    }
    #[getter]
    fn syntax(&self) -> &'static str {
        match self.0.syntax() {
            UnitSyntax::Scientific => "scientific",
            UnitSyntax::Ucum => "ucum",
        }
    }
    /// A fresh mapping of dimension symbols to reduced (numerator, denominator) pairs.
    #[getter]
    fn dimension(&self) -> BTreeMap<&str, (i64, i64)> {
        self.0.dimension().iter().collect()
    }
    #[getter]
    fn kind(&self) -> PyResult<&'static str> {
        let kind = self.0.kind();
        KINDS
            .iter()
            .find_map(|&(k, name)| (k == kind).then_some(name))
            .ok_or_else(|| crate::data_error("unsupported quantity kind"))
    }
    fn with_kind(&self, kind: &str) -> PyResult<Self> {
        let kind = KINDS
            .iter()
            .find_map(|&(k, name)| (name == kind).then_some(k))
            .ok_or_else(|| PyValueError::new_err(format!("unknown quantity kind: {kind}")))?;
        self.0
            .clone()
            .with_kind(kind)
            .map(Self)
            .map_err(native_error)
    }
    fn format(&self, format: &str) -> PyResult<String> {
        let format = match format {
            "unicode" => UnitFormat::Unicode,
            "ascii" => UnitFormat::Ascii,
            "ucum" => UnitFormat::Ucum,
            "latex" => UnitFormat::Latex,
            _ => {
                return Err(PyValueError::new_err(format!(
                    "unknown unit format: {format}"
                )))
            }
        };
        self.0.format(format).map_err(native_error)
    }
    fn is_compatible(&self, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        Ok(self.0.is_compatible(&extract_unit(other)?))
    }
    fn same_representation(&self, other: &Bound<'_, PyAny>) -> PyResult<bool> {
        Ok(self.0.same_representation(&extract_unit(other)?))
    }
    /// Return the unit of the difference between two readings.
    fn delta(&self) -> PyResult<Self> {
        self.0.difference().map(Self).map_err(native_error)
    }
    fn mul(&self, other: &Bound<'_, PyAny>) -> PyResult<Self> {
        self.0
            .mul(&extract_unit(other)?)
            .map(Self)
            .map_err(native_error)
    }
    fn div(&self, other: &Bound<'_, PyAny>) -> PyResult<Self> {
        self.0
            .div(&extract_unit(other)?)
            .map(Self)
            .map_err(native_error)
    }
    fn pow(&self, power: &Bound<'_, PyAny>) -> PyResult<Self> {
        fn integer(value: &Bound<'_, PyAny>) -> PyResult<i32> {
            if value.is_instance_of::<PyBool>() {
                return Err(PyTypeError::new_err("unit powers require integers"));
            }
            value.extract()
        }
        let exponent = if power.is_instance_of::<PyTuple>() {
            let (n, d) = power.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            (integer(&n)?, integer(&d)?)
        } else {
            (integer(power)?, 1)
        };
        self.0.pow(exponent).map(Self).map_err(native_error)
    }
    #[pyo3(signature=(target,*,equivalency=None))]
    fn converter_to(
        &self,
        target: &Bound<'_, PyAny>,
        equivalency: Option<&PyEquivalency>,
    ) -> PyResult<PyConverter> {
        let target = extract_unit(target)?;
        match equivalency {
            Some(eq) => self.0.converter_to_with(&target, eq.0),
            None => self.0.converter_to(&target),
        }
        .map(PyConverter)
        .map_err(native_error)
    }
}

#[pymethods]
impl PyQuantity {
    #[new]
    fn new(value: &Bound<'_, PyAny>, unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        if value.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err("expected a numeric measurement"));
        }
        Quantity::new(value.extract()?, extract_unit(unit)?)
            .map(Self)
            .map_err(native_error)
    }
    #[getter]
    fn value(&self) -> f64 {
        self.0.value()
    }
    #[getter]
    fn unit(&self) -> PyUnit {
        self.0.unit().into()
    }
    fn to_duration(&self) -> PyResult<super::data::PyDuration> {
        self.0
            .to_duration()
            .map(|native| super::data::PyDuration { native })
            .map_err(native_error)
    }
    #[pyo3(signature=(target,*,equivalency=None))]
    fn to(&self, target: &Bound<'_, PyAny>, equivalency: Option<&PyEquivalency>) -> PyResult<Self> {
        let target = extract_unit(target)?;
        match equivalency {
            Some(eq) => self.0.to_with(target, eq.0),
            None => self.0.to(target),
        }
        .map(Self)
        .map_err(native_error)
    }
}

#[pymethods]
impl PyUnitRegistry {
    #[staticmethod]
    fn standard() -> Self {
        Self(UnitRegistry::standard())
    }
    #[pyo3(signature=(expression,*,syntax="scientific"))]
    fn parse(&self, expression: &str, syntax: &str) -> PyResult<PyUnit> {
        self.0
            .parse_with(expression, parse_syntax(syntax)?)
            .map(PyUnit)
            .map_err(native_error)
    }
    /// Return a new scope; existing units retain their definitions.
    #[pyo3(signature=(name,quantity,*,aliases=None,prefixes=false))]
    fn define(
        &self,
        name: &str,
        quantity: &PyQuantity,
        aliases: Option<&Bound<'_, PyAny>>,
        prefixes: bool,
    ) -> PyResult<Self> {
        let aliases = aliases
            .map(|items| super::map_ordered_sequence(items, |item| item.extract::<String>()))
            .transpose()?
            .unwrap_or_default();
        let aliases = aliases.iter().map(String::as_str).collect::<Vec<_>>();
        self.0
            .define_with(name, quantity.0.clone(), &aliases, prefixes)
            .map(Self)
            .map_err(native_error)
    }
}

#[pymethods]
impl PyUnitTarget {
    #[staticmethod]
    fn fixed(unit: &Bound<'_, PyAny>) -> PyResult<Self> {
        UnitTarget::fixed(extract_unit(unit)?)
            .map(Self)
            .map_err(native_error)
    }
    #[staticmethod]
    #[pyo3(signature=(*,domain="training"))]
    fn automatic(domain: &str) -> PyResult<Self> {
        let domain = match domain {
            "training" => UnitTargetDomain::Training,
            "visible" => UnitTargetDomain::Visible,
            _ => {
                return Err(PyValueError::new_err(
                    "domain must be 'training' or 'visible'",
                ))
            }
        };
        Ok(Self(UnitTarget::automatic().domain(domain)))
    }
    #[getter]
    fn domain(&self) -> Option<&'static str> {
        self.0.target_domain().map(|domain| match domain {
            UnitTargetDomain::Training => "training",
            UnitTargetDomain::Visible => "visible",
        })
    }
    #[getter]
    fn fixed_unit(&self) -> Option<PyUnit> {
        self.0.fixed_unit().map(Into::into)
    }
    fn resolve(&self, source: &Bound<'_, PyAny>, domain: (f64, f64)) -> PyResult<PyUnit> {
        self.0
            .resolve(&extract_unit(source)?, domain)
            .map(PyUnit)
            .map_err(native_error)
    }
}

#[pymethods]
impl PyEquivalency {
    #[staticmethod]
    fn spectral() -> Self {
        Self(Equivalency::spectral())
    }
    #[staticmethod]
    fn frequency_angular_frequency() -> Self {
        Self(Equivalency::frequency_angular_frequency())
    }
    #[staticmethod]
    fn period_frequency() -> Self {
        Self(Equivalency::period_frequency())
    }
    #[staticmethod]
    fn mass_energy() -> Self {
        Self(Equivalency::mass_energy())
    }
}

#[pymethods]
impl PyConverter {
    #[getter]
    fn source(&self) -> PyUnit {
        self.0.source().into()
    }
    #[getter]
    fn target(&self) -> PyUnit {
        self.0.target().into()
    }
    #[getter]
    fn is_decreasing(&self) -> bool {
        self.0.is_decreasing()
    }
    #[getter]
    fn is_affine(&self) -> bool {
        self.0.is_affine()
    }
    fn inverse(&self) -> PyResult<Self> {
        self.0.inverse().map(Self).map_err(native_error)
    }
    fn convert(&self, value: &Bound<'_, PyAny>) -> PyResult<f64> {
        if value.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err("expected a numeric measurement"));
        }
        if value.is_instance_of::<PyInt>() {
            self.0.convert_integer(&super::data::exact_integer(value)?)
        } else {
            self.0.convert(value.extract()?)
        }
        .map_err(native_error)
    }
    /// Signed derivative at a source position.
    fn derivative(&self, at: f64) -> PyResult<f64> {
        self.0.derivative(at).map_err(native_error)
    }

    /// Propagate standard uncertainty to first order at a source position.
    fn propagate_uncertainty(&self, at: f64, uncertainty: f64) -> PyResult<f64> {
        self.0
            .propagate_uncertainty(at, uncertainty)
            .map_err(native_error)
    }

    /// Transform a continuous density per source unit to one per target unit.
    fn convert_density(&self, at: f64, density: f64) -> PyResult<f64> {
        self.0.convert_density(at, density).map_err(native_error)
    }

    /// Preserve bin mass using the transformed width of a finite source interval.
    fn convert_bin_density(&self, interval: (f64, f64), density: f64) -> PyResult<f64> {
        self.0
            .convert_bin_density(interval, density)
            .map_err(native_error)
    }

    fn convert_interval(&self, interval: (f64, f64)) -> PyResult<(f64, f64)> {
        self.0.convert_interval(interval).map_err(native_error)
    }
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyMeasurement>()?;
    module.add_class::<PyUnit>()?;
    module.add_class::<PyQuantity>()?;
    module.add_class::<PyUnitRegistry>()?;
    module.add_class::<PyUnitTarget>()?;
    module.add_class::<PyEquivalency>()?;
    module.add_class::<PyConverter>()?;
    Ok(())
}

/// Read one physical author coordinate without broadening device-number inputs.
pub(crate) fn coordinate(value: &Bound<'_, PyAny>) -> PyResult<NumericCoordinate> {
    if let Ok(q) = value.cast::<PyQuantity>() {
        return Ok(q.get().0.clone().into());
    }
    crate::input::numeric_argument::<f64>(value).map(Into::into)
}

pub(crate) fn coordinate_pair(
    value: &Bound<'_, PyAny>,
) -> PyResult<(NumericCoordinate, NumericCoordinate)> {
    let [x, y] = coordinate_items(value, "point")?;
    Ok((coordinate(&x)?, coordinate(&y)?))
}

/// A third item decides arity. Stop there, propagating any iterator error.
pub(super) fn coordinate_items<'py>(
    value: &Bound<'py, PyAny>,
    label: &str,
) -> PyResult<[Bound<'py, PyAny>; 2]> {
    let wrong_length =
        || PyValueError::new_err(format!("{label} requires exactly two coordinates"));
    let mut it = value.try_iter()?;
    let x = it.next().transpose()?.ok_or_else(wrong_length)?;
    let y = it.next().transpose()?.ok_or_else(wrong_length)?;
    if it.next().transpose()?.is_some() {
        return Err(wrong_length());
    }
    Ok([x, y])
}
