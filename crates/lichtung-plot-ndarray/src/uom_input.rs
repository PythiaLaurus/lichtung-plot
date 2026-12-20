//! The default SI system stores canonical magnitudes. No per-row converter is needed.
use crate::NumericValues;

mod sealed {
    pub trait Sealed {}
}

/// Supported `uom::si::f64` values, optionally nullable or borrowed.
/// See [`uom_values`] for the supported quantities and their stored units.
pub trait UomValue: sealed::Sealed {
    #[doc(hidden)]
    const UNIT: &'static str;
    #[doc(hidden)]
    fn magnitude(&self) -> Option<f64>;
}

macro_rules! quantities {
    ($($quantity:ident => $symbol:literal),+ $(,)?) => {$(
        impl sealed::Sealed for uom::si::f64::$quantity {}
        impl UomValue for uom::si::f64::$quantity {
            const UNIT: &'static str = $symbol;
            fn magnitude(&self) -> Option<f64> { Some(self.value) }
        }
    )+};
}

quantities! {
    Length => "m", Time => "s", Mass => "kg", ElectricCurrent => "A",
    AmountOfSubstance => "mol", LuminousIntensity => "cd",
    ThermodynamicTemperature => "K", TemperatureInterval => "ΔK",
    Area => "m^2", Volume => "m^3", Velocity => "m/s", Acceleration => "m/s^2",
    Angle => "rad", AngularVelocity => "rad/s", Frequency => "Hz",
    Force => "N", Pressure => "Pa", Energy => "J", Power => "W",
}

impl<T: UomValue> sealed::Sealed for &T {}
impl<T: UomValue> UomValue for &T {
    const UNIT: &'static str = T::UNIT;
    fn magnitude(&self) -> Option<f64> {
        T::magnitude(*self)
    }
}

impl<T: UomValue> sealed::Sealed for Option<T> {}
impl<T: UomValue> UomValue for Option<T> {
    const UNIT: &'static str = T::UNIT;
    fn magnitude(&self) -> Option<f64> {
        self.as_ref().and_then(UomValue::magnitude)
    }
}

/// Snapshot a homogeneous iterator of typed SI values in its actual storage unit.
///
/// Supports the seven base quantities, temperature intervals, area, volume, velocity,
/// acceleration, angle, angular velocity, frequency, force, pressure, energy and power
/// in `uom::si::f64` 0.38.0. Nullable entries retain validity. A value constructed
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
    NumericValues::nullable(name, values.into_iter().map(|value| value.magnitude())).unit(Q::UNIT)
}
