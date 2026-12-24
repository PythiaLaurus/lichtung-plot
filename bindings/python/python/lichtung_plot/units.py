"""Scientific measurements, scoped definitions and explicit physical conversions."""

from typing import Literal as _Literal, TypeAlias as _TypeAlias

from ._native import Converter, Equivalency, Measurement, Quantity, Unit, UnitRegistry, UnitTarget

QuantityKind: _TypeAlias = _Literal[
    "ordinary", "temperature", "temperature_difference", "temperature_unspecified", "frequency",
    "activity", "energy", "torque", "absorbed_dose",
    "equivalent_dose", "power", "apparent_power", "action",
    "catalytic_activity", "entropy", "exposure", "heart_rate",
    "linear_mass_density", "luminance", "magnetic_moment", "magnetomotive_force",
    "membrane_flux", "molar_entropy", "permeability", "radiant_exposure",
    "reduced_electric_field", "sedimentation_coefficient", "specific_length", "strain",
    "volume_flow_rate", "wavenumber",
]
LogKind: _TypeAlias = _Literal[
    "power", "amplitude", "ratio", "frequency_ratio",
    "rms_sound_pressure", "rms_voltage", "electric_field_strength",
]

__all__ = [
    "Converter", "Equivalency", "LogKind", "Measurement", "Quantity", "QuantityKind",
    "Unit", "UnitRegistry", "UnitTarget",
]
