//! Typed scientific, panel and owning-output references for authored annotations.

use super::layout::Finite;
use crate::coordinates::DataAreaCorner;
use crate::data::{Date, Duration, RawKey, Timestamp};
use crate::units::{Quantity, Unit};
use crate::Result;

/// Numeric argument for authored geometry. A bare number takes its physical
/// reference from the receiving data axis at installation. A [`Quantity`]
/// retains its own unit; device coordinates accept bare numbers only.
#[derive(Debug, Clone, PartialEq)]
pub struct NumericCoordinate(pub(crate) f64, pub(crate) Option<Unit>);

impl From<f64> for NumericCoordinate {
    fn from(value: f64) -> Self {
        Self(value, None)
    }
}

impl From<Quantity> for NumericCoordinate {
    fn from(value: Quantity) -> Self {
        Self(value.value(), Some(value.unit().clone()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Number {
    pub(crate) value: Finite,
    pub(crate) unit: Option<Unit>,
}

impl Number {
    pub(crate) fn resolve(
        &self,
        target: Option<&Unit>,
        relation: Option<crate::units::Equivalency>,
        axis: &str,
    ) -> Result<f64> {
        let Some(unit) = &self.unit else {
            return Ok(self.get());
        };
        let target = target.ok_or_else(|| {
            crate::Error::Data(format!("{axis}: Quantity requires a measured numeric axis").into())
        })?;
        if unit.same_representation(target) {
            return Ok(self.get());
        }
        unit.converter_in(target, relation)?.convert(self.get())
    }

    pub(crate) const fn get(&self) -> f64 {
        self.value.get()
    }
}
pub(crate) mod resolve;

mod sealed {
    pub trait Sealed {}
    impl Sealed for f64 {}
    impl Sealed for crate::units::Quantity {}
    impl Sealed for crate::data::Date {}
    impl Sealed for crate::data::Timestamp {}
    impl Sealed for &crate::data::Timestamp {}
    impl Sealed for crate::data::Duration {}
    impl Sealed for crate::data::RawKey {}
    impl Sealed for &crate::data::RawKey {}
    impl Sealed for &str {}
    impl Sealed for String {}
    impl Sealed for super::DataCoordinate {}
    impl Sealed for &super::DataCoordinate {}
    impl Sealed for super::DataPosition {}
    impl Sealed for &super::DataPosition {}
    impl<X: super::IntoDataCoordinate, Y: super::IntoDataCoordinate> Sealed for (X, Y) {}
}

/// Values convertible into a typed 2D scientific [`DataCoordinate`].
pub trait IntoDataCoordinate: sealed::Sealed {
    /// Convert into an exact typed [`DataCoordinate`].
    fn into_data_coordinate(self) -> Result<DataCoordinate>;
}

impl IntoDataCoordinate for f64 {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        DataCoordinate::numeric(self)
    }
}

impl IntoDataCoordinate for Quantity {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        DataCoordinate::numeric(self)
    }
}

impl IntoDataCoordinate for Date {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::date(self))
    }
}

impl IntoDataCoordinate for Timestamp {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::instant(self))
    }
}

impl IntoDataCoordinate for &Timestamp {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::instant(self.clone()))
    }
}

impl IntoDataCoordinate for Duration {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::duration(self))
    }
}

impl IntoDataCoordinate for RawKey {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::key(self))
    }
}

impl IntoDataCoordinate for &RawKey {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::key(self.clone()))
    }
}

impl IntoDataCoordinate for &str {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::category(self))
    }
}

impl IntoDataCoordinate for String {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(DataCoordinate::category(self))
    }
}

impl IntoDataCoordinate for DataCoordinate {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(self)
    }
}

impl IntoDataCoordinate for &DataCoordinate {
    fn into_data_coordinate(self) -> Result<DataCoordinate> {
        Ok(self.clone())
    }
}

/// Values convertible into a typed 2D scientific [`DataPosition`].
pub trait IntoDataPosition: sealed::Sealed {
    /// Convert into an exact typed [`DataPosition`].
    fn into_data_position(self) -> Result<DataPosition>;
}

impl IntoDataPosition for DataPosition {
    fn into_data_position(self) -> Result<DataPosition> {
        Ok(self)
    }
}

impl IntoDataPosition for &DataPosition {
    fn into_data_position(self) -> Result<DataPosition> {
        Ok(self.clone())
    }
}

impl<X: IntoDataCoordinate, Y: IntoDataCoordinate> IntoDataPosition for (X, Y) {
    fn into_data_position(self) -> Result<DataPosition> {
        Ok(DataPosition::new(
            self.0.into_data_coordinate()?,
            self.1.into_data_coordinate()?,
        ))
    }
}

/// A typed 2D scientific point, independent of drawing instructions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPosition {
    pub(crate) x: DataCoordinate,
    pub(crate) y: DataCoordinate,
}
impl DataPosition {
    /// Retain independent scientific x and y references.
    pub const fn new(x: DataCoordinate, y: DataCoordinate) -> Self {
        Self { x, y }
    }

    /// Borrow the authored x coordinate.
    #[must_use]
    pub const fn get_x(&self) -> &DataCoordinate {
        &self.x
    }

    /// Borrow the authored y coordinate.
    #[must_use]
    pub const fn get_y(&self) -> &DataCoordinate {
        &self.y
    }

    /// Return `[x, y]` when both coordinates are finite numeric values.
    #[must_use]
    pub const fn as_numeric(&self) -> Option<[f64; 2]> {
        match (self.x.get_numeric_value(), self.y.get_numeric_value()) {
            (Some(x), Some(y)) => Some([x, y]),
            _ => None,
        }
    }
}

/// A raw scientific coordinate. Category, group, and temporal values retain exact original types
/// and are never aliases or relative display floats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataCoordinate(pub(crate) DataValue);
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DataValue {
    Numeric(Number),
    Category(Box<RawKey>),
    Series(Box<(RawKey, RawKey)>),
    Date(Date),
    Instant(Box<Timestamp>),
    Duration(Duration),
}
impl DataCoordinate {
    /// A finite numeric data value, transformed by the actual scientific scale.
    pub fn numeric(value: impl Into<NumericCoordinate>) -> Result<Self> {
        let NumericCoordinate(value, unit) = value.into();
        Ok(Self(DataValue::Numeric(Number {
            value: Finite::new(value)?,
            unit,
        })))
    }
    /// Physical reference captured for a numeric coordinate, if established.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        match &self.0 {
            DataValue::Numeric(n) => n.unit.as_ref(),
            _ => None,
        }
    }
    /// An exact raw string category identity, resolved against the actual local domain.
    pub fn category(raw: impl Into<String>) -> Self {
        Self(DataValue::Category(Box::new(RawKey::String(raw.into()))))
    }
    /// An exact original raw categorical or group key identity.
    #[must_use]
    pub fn key(raw: RawKey) -> Self {
        Self(DataValue::Category(Box::new(raw)))
    }
    /// An exact raw string category and positioned-series identity.
    pub fn category_series(category: impl Into<String>, series: impl Into<String>) -> Self {
        Self(DataValue::Series(Box::new((
            RawKey::String(category.into()),
            RawKey::String(series.into()),
        ))))
    }
    /// An exact original raw category key and positioned-series key identity.
    #[must_use]
    pub fn key_series(category: RawKey, series: RawKey) -> Self {
        Self(DataValue::Series(Box::new((category, series))))
    }
    /// An exact proleptic Gregorian calendar day on a date axis.
    #[must_use]
    pub const fn date(value: Date) -> Self {
        Self(DataValue::Date(value))
    }
    /// An exact UTC instant (retaining original timezone metadata) on an instant axis.
    #[must_use]
    pub fn instant(value: Timestamp) -> Self {
        Self(DataValue::Instant(Box::new(value)))
    }
    /// An exact signed elapsed duration on a duration axis.
    #[must_use]
    pub const fn duration(value: Duration) -> Self {
        Self(DataValue::Duration(value))
    }

    /// Numeric payload, absent for non-numeric references.
    #[must_use]
    pub const fn get_numeric_value(&self) -> Option<f64> {
        match &self.0 {
            DataValue::Numeric(value) => Some(value.get()),
            DataValue::Category(_)
            | DataValue::Series(_)
            | DataValue::Date(_)
            | DataValue::Instant(_)
            | DataValue::Duration(_) => None,
        }
    }

    /// Borrow the raw string category of an unqualified string category reference.
    #[must_use]
    pub fn get_category_value(&self) -> Option<&str> {
        match &self.0 {
            DataValue::Category(value) => match value.as_ref() {
                RawKey::String(s) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    /// Borrow the exact original raw key of an unqualified categorical/group reference.
    #[must_use]
    pub fn get_key_value(&self) -> Option<&RawKey> {
        match &self.0 {
            DataValue::Category(value) => Some(value.as_ref()),
            _ => None,
        }
    }

    /// Borrow the exact raw string category and positioned-series identities.
    #[must_use]
    pub fn get_category_series_value(&self) -> Option<(&str, &str)> {
        match &self.0 {
            DataValue::Series(pair) => match (&pair.0, &pair.1) {
                (RawKey::String(category), RawKey::String(series)) => Some((category, series)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Borrow the exact original raw category and positioned-series keys.
    #[must_use]
    pub fn get_key_series_value(&self) -> Option<(&RawKey, &RawKey)> {
        match &self.0 {
            DataValue::Series(pair) => Some((&pair.0, &pair.1)),
            _ => None,
        }
    }

    /// Exact calendar date payload for date coordinates.
    #[must_use]
    pub const fn get_date_value(&self) -> Option<Date> {
        match &self.0 {
            DataValue::Date(value) => Some(*value),
            _ => None,
        }
    }

    /// Exact UTC instant payload for instant coordinates.
    #[must_use]
    pub fn get_instant_value(&self) -> Option<&Timestamp> {
        match &self.0 {
            DataValue::Instant(value) => Some(value.as_ref()),
            _ => None,
        }
    }

    /// Exact elapsed duration payload for duration coordinates.
    #[must_use]
    pub const fn get_duration_value(&self) -> Option<Duration> {
        match &self.0 {
            DataValue::Duration(value) => Some(*value),
            _ => None,
        }
    }
}
/// One independently qualified coordinate of an authored text reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextCoordinate(pub(crate) Coordinate);
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Coordinate {
    Data(DataCoordinate),
    Panel(Finite),
    Figure(Finite),
}
impl TextCoordinate {
    /// Use a scientific coordinate on this actual axis.
    pub const fn data(value: DataCoordinate) -> Self {
        Self(Coordinate::Data(value))
    }
    /// Use a finite fraction of the actual scientific panel, positive y upward.
    pub fn data_area_fraction(value: f64) -> Result<Self> {
        Ok(Self(Coordinate::Panel(Finite::new(value)?)))
    }
    /// Use a finite fraction of the owning output root, including an embedding Canvas.
    pub fn figure_fraction(value: f64) -> Result<Self> {
        Ok(Self(Coordinate::Figure(Finite::new(value)?)))
    }
}
/// A semantic reference, separate from the selected point of the text block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPosition(pub(crate) Position);
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Position {
    Coordinates(TextCoordinate, TextCoordinate),
    Corner(DataAreaCorner),
}
impl TextPosition {
    /// Retain independently qualified x and y coordinates.
    pub const fn new(x: TextCoordinate, y: TextCoordinate) -> Self {
        Self(Position::Coordinates(x, y))
    }
    /// Place text at finite panel fractions, from the lower left, without a data domain.
    pub fn axes(x: f64, y: f64) -> Result<Self> {
        Ok(Self::new(
            TextCoordinate::data_area_fraction(x)?,
            TextCoordinate::data_area_fraction(y)?,
        ))
    }

    pub(crate) fn panel_fractions(&self) -> Option<[f64; 2]> {
        match &self.0 {
            Position::Coordinates(
                TextCoordinate(Coordinate::Panel(x)),
                TextCoordinate(Coordinate::Panel(y)),
            ) => Some([x.get(), y.get()]),
            _ => None,
        }
    }

    /// Preserve the panel corner's ordinary inset and placement defaults.
    pub const fn corner(value: DataAreaCorner) -> Self {
        Self(Position::Corner(value))
    }
    /// Inspect corner syntax without inventing one for unrelated coordinate frames.
    pub const fn as_corner(&self) -> Option<DataAreaCorner> {
        match self.0 {
            Position::Corner(value) => Some(value),
            Position::Coordinates(..) => None,
        }
    }
}
