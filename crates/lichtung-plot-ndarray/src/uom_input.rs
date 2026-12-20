//! The default SI system stores canonical magnitudes. No per-row converter is needed.
use crate::{
    units::{QuantityKind, Unit},
    NumericValues,
};
use uom::si;

mod sealed {
    pub trait Sealed {}
}

/// Floating-point SI values, optionally nullable or borrowed.
/// See [`uom_values`] for the supported quantities and their stored units.
pub trait UomValue: sealed::Sealed {
    #[doc(hidden)]
    fn storage_unit() -> crate::Result<Unit>;
    #[doc(hidden)]
    fn magnitude(&self) -> Option<f64>;
}

// Only the default SI base units are accepted. Even for equal powers of
// the seven SI dimensions, uom's Kind distinguishes e.g. torque and energy.
trait Storage: si::Dimension {
    fn unit() -> crate::Result<Unit>;
}

macro_rules! quantities {
    ($($module:ident => $symbol:literal $(: $kind:ident)?),+ $(,)?) => {$(
        impl Storage for si::$module::Dimension {
            fn unit() -> crate::Result<Unit> {
                let unit = Unit::parse($symbol)?;
                $(let unit = unit.with_kind(QuantityKind::$kind)?;)?
                Ok(unit)
            }
        }
    )+};
}

quantities! {
    absement => "m*s",
    acceleration => "m/s^2",
    action => "kg*m^2/s": Action,
    amount_of_substance => "mol",
    angle => "rad",
    angular_absement => "rad*s",
    angular_acceleration => "rad/s^2",
    angular_jerk => "rad/s^3",
    angular_momentum => "kg*m^2/s": Action,
    angular_velocity => "rad/s",
    area => "m^2",
    areal_density_of_states => "count/(m^2*J)",
    areal_heat_capacity => "J/(m^2*K)",
    areal_mass_density => "kg/m^2",
    areal_number_density => "count/m^2",
    areal_number_rate => "count/(m^2*s)",
    available_energy => "J/kg",
    capacitance => "F",
    catalytic_activity => "kat",
    catalytic_activity_concentration => "kat/m^3",
    compressibility_coefficient => "1/Pa",
    curvature => "rad/m",
    diffusion_coefficient => "m^2/s",
    dynamic_viscosity => "Pa*s",
    electric_charge => "C",
    electric_charge_areal_density => "C/m^2",
    electric_charge_linear_density => "C/m",
    electric_charge_volumetric_density => "C/m^3",
    electric_current => "A",
    electric_current_density => "A/m^2",
    electric_dipole_moment => "C*m",
    electric_displacement_field => "C/m^2",
    electric_field => "V/m",
    electric_flux => "V*m",
    electric_permittivity => "F/m",
    electric_potential => "V",
    electric_quadrupole_moment => "C*m^2",
    electrical_conductance => "S",
    electrical_conductivity => "S/m",
    electrical_mobility => "m^2/(V*s)",
    electrical_resistance => "Ω",
    electrical_resistivity => "Ω*m",
    energy => "J",
    force => "N",
    frequency => "Hz",
    frequency_drift => "Hz/s",
    heat_capacity => "J/K",
    heat_flux_density => "W/m^2",
    heat_transfer => "W/(m^2*K)",
    illuminance => "lx",
    inductance => "H",
    information => "B",
    information_rate => "B/s",
    inverse_velocity => "s/m",
    jerk => "m/s^3",
    kinematic_viscosity => "m^2/s",
    length => "m",
    linear_density_of_states => "count/(m*J)",
    linear_mass_density => "kg/m": LinearMassDensity,
    linear_number_density => "count/m",
    linear_number_rate => "count/(m*s)",
    linear_power_density => "W/m",
    luminance => "cd/m^2": Luminance,
    luminous_intensity => "cd",
    magnetic_field_strength => "A/m",
    magnetic_flux => "Wb",
    magnetic_flux_density => "T",
    magnetic_moment => "A*m^2": MagneticMoment,
    magnetic_permeability => "H/m",
    mass => "kg",
    mass_concentration => "kg/m^3",
    mass_density => "kg/m^3",
    mass_flux => "kg/(m^2*s)",
    mass_per_energy => "kg/J",
    mass_rate => "kg/s",
    molality => "mol/kg",
    molar_concentration => "mol/m^3",
    molar_energy => "J/mol",
    molar_flux => "mol/(m^2*s)",
    molar_heat_capacity => "J/(K*mol)",
    molar_mass => "kg/mol",
    molar_radioactivity => "Bq/mol",
    molar_volume => "m^3/mol",
    moment_of_inertia => "kg*m^2",
    momentum => "kg*m/s",
    power => "W",
    power_rate => "W/s",
    pressure => "Pa",
    radiant_exposure => "kg/s^2": RadiantExposure,
    radioactivity => "Bq",
    ratio => "1",
    reciprocal_length => "1/m",
    solid_angle => "sr",
    specific_area => "m^2/kg",
    specific_heat_capacity => "J/(kg*K)",
    specific_power => "W/kg",
    specific_radioactivity => "Bq/kg",
    specific_volume => "m^3/kg",
    surface_electric_current_density => "A/m",
    surface_tension => "N/m",
    temperature_coefficient => "1/K",
    temperature_gradient => "K/m",
    temperature_interval => "ΔK",
    thermal_conductance => "W/K",
    thermal_conductivity => "W/(m*K)",
    thermal_resistance => "K/W",
    thermodynamic_temperature => "K",
    time => "s",
    torque => "N*m": Torque,
    velocity => "m/s",
    volume => "m^3",
    volume_rate => "m^3/s": VolumeFlowRate,
    volumetric_density_of_states => "count/(m^3*J)",
    volumetric_heat_capacity => "J/(m^3*K)",
    volumetric_number_density => "count/m^3",
    volumetric_number_rate => "count/(m^3*s)",
    volumetric_power_density => "W/m^3",
}

impl<D: Storage + ?Sized> sealed::Sealed for si::Quantity<D, si::SI<f32>, f32> {}
impl<D: Storage + ?Sized> UomValue for si::Quantity<D, si::SI<f32>, f32> {
    fn storage_unit() -> crate::Result<Unit> {
        D::unit()
    }
    fn magnitude(&self) -> Option<f64> {
        Some(f64::from(self.value))
    }
}

impl<D: Storage + ?Sized> sealed::Sealed for si::Quantity<D, si::SI<f64>, f64> {}
impl<D: Storage + ?Sized> UomValue for si::Quantity<D, si::SI<f64>, f64> {
    fn storage_unit() -> crate::Result<Unit> {
        D::unit()
    }
    fn magnitude(&self) -> Option<f64> {
        Some(self.value)
    }
}

impl<T: UomValue> sealed::Sealed for &T {}
impl<T: UomValue> UomValue for &T {
    fn storage_unit() -> crate::Result<Unit> {
        T::storage_unit()
    }
    fn magnitude(&self) -> Option<f64> {
        T::magnitude(*self)
    }
}

impl<T: UomValue> sealed::Sealed for Option<T> {}
impl<T: UomValue> UomValue for Option<T> {
    fn storage_unit() -> crate::Result<Unit> {
        T::storage_unit()
    }
    fn magnitude(&self) -> Option<f64> {
        self.as_ref().and_then(UomValue::magnitude)
    }
}

/// Snapshot a homogeneous iterator of typed SI values in its actual storage unit.
///
/// All 117 named quantities in `uom` 0.38.0's `si::f32` and `si::f64` are
/// accepted. The snapshot widens finite `f32` magnitudes exactly and preserves
/// nulls. The native unit records distinctions such as temperature points and
/// intervals, frequency and activity, counts, bytes and angles. A value constructed
/// with `millimeter` is already stored in metres; its constructor spelling is lost.
///
/// ```
/// use lichtung_plot_ndarray::binding::uom_values;
/// use uom::si::{f64::Length, length::millimeter};
/// let lengths = [Length::new::<millimeter>(10.)];
/// let values = uom_values("distance", &lengths)?;
/// assert_eq!(values.get_unit().unwrap().expression(), "m");
/// assert_eq!(values.get(0), Some(Some(0.01)));
/// # Ok::<(), lichtung_plot_ndarray::Error>(())
/// ```
pub fn uom_values<Q: UomValue>(
    name: impl Into<String>,
    values: impl IntoIterator<Item = Q>,
) -> crate::Result<NumericValues> {
    let unit = Q::storage_unit()?;
    NumericValues::nullable(name, values.into_iter().map(|value| value.magnitude())).unit(unit)
}
