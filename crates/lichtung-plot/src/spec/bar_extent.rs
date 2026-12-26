//! Bar entity width, baseline and alignment declarations.

use crate::coordinates::AxisValue;
use crate::data::{ArrayValues, AxisValues, CellValueData, QuantityValues};
use crate::{Error, Result};

/// Unit of one declared full entity width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WidthUnit {
    /// Fraction of the assigned category/series slot in scale space.
    Slot,
    /// Difference in the original category-axis measurement unit.
    Data,
    /// Exact elapsed duration on a temporal category axis.
    Duration,
    /// Constant width in CSS pixels after projection.
    Px,
}

impl WidthUnit {
    /// Canonical serialized spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Slot => "slot",
            Self::Data => "data",
            Self::Duration => "duration",
            Self::Px => "px",
        }
    }
}

/// Unit of one declared net gap between entities inside a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GapUnit {
    /// Fraction of the assigned series sub-slot.
    Fraction,
    /// Difference in the original category-axis measurement unit.
    Data,
    /// Exact elapsed duration on a temporal category axis.
    Duration,
    /// Constant net gap in CSS pixels after projection.
    Px,
}

impl GapUnit {
    /// Canonical serialized spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fraction => "fraction",
            Self::Data => "data",
            Self::Duration => "duration",
            Self::Px => "px",
        }
    }
}

/// One complete bar/body entity width, including its scalar or bound values.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkWidth {
    unit: WidthUnit,
    value: QuantityValues,
    physical_unit: Option<crate::units::Unit>,
}

impl MarkWidth {
    fn new(unit: WidthUnit, value: impl Into<QuantityValues>) -> Result<Self> {
        let value = value.into();
        validate_width_values(unit, &value)?;
        Ok(Self {
            unit,
            value,
            physical_unit: None,
        })
    }

    /// Declare a full width as a fraction of the assigned slot.
    pub fn slot(value: impl Into<QuantityValues>) -> Result<Self> {
        Self::new(WidthUnit::Slot, value)
    }

    /// Declare a full width as an original-axis data difference.
    pub fn data(value: impl Into<QuantityValues>) -> Result<Self> {
        Self::new(WidthUnit::Data, value)
    }

    /// Declare a full width as an exact elapsed duration.
    pub fn duration(value: impl Into<QuantityValues>) -> Result<Self> {
        Self::new(WidthUnit::Duration, value)
    }

    /// Declare a full width as a constant CSS pixel width.
    pub fn px(value: impl Into<QuantityValues>) -> Result<Self> {
        Self::new(WidthUnit::Px, value)
    }

    /// Declared width unit.
    #[must_use]
    pub const fn get_unit(&self) -> WidthUnit {
        self.unit
    }

    /// Original scalar, vector, matrix or keyed width values.
    #[must_use]
    pub const fn get_value(&self) -> &QuantityValues {
        &self.value
    }

    pub(crate) const fn get_physical_unit(&self) -> Option<&crate::units::Unit> {
        self.physical_unit.as_ref()
    }

    pub(crate) fn with_physical_unit(mut self, unit: Option<crate::units::Unit>) -> Self {
        self.physical_unit = unit;
        self
    }
}

/// A constant or bound signed baseline on the bar value axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Baseline {
    constant: Option<AxisValue>,
    values: Option<QuantityValues>,
    unit: Option<crate::units::Unit>,
}

impl Baseline {
    /// Use one constant scalar baseline for every entity.
    #[must_use]
    pub fn constant(value: impl Into<AxisValue>) -> Self {
        Self {
            constant: Some(value.into()),
            values: None,
            unit: None,
        }
    }

    /// Use one constant scalar baseline carrying an explicit physical unit reference.
    #[must_use]
    pub fn quantity(value: &crate::units::Quantity) -> Self {
        Self {
            constant: Some(AxisValue::Numeric(value.value())),
            values: None,
            unit: Some(value.unit().clone()),
        }
    }

    /// Bind per-entity baseline values, retaining the actual quantity branch.
    pub fn values(value: impl Into<QuantityValues>) -> Self {
        Self {
            constant: None,
            values: Some(value.into()),
            unit: None,
        }
    }

    /// Borrow the constant branch.
    #[must_use]
    pub const fn get_constant(&self) -> Option<&AxisValue> {
        self.constant.as_ref()
    }

    /// Borrow the bound value branch.
    #[must_use]
    pub const fn get_values(&self) -> Option<&QuantityValues> {
        self.values.as_ref()
    }

    /// Borrow the explicit or captured physical unit reference of a numeric scalar baseline.
    #[must_use]
    pub const fn get_unit(&self) -> Option<&crate::units::Unit> {
        self.unit.as_ref()
    }

    pub(crate) const fn is_numeric_scalar(&self) -> bool {
        matches!(self.constant, Some(AxisValue::Numeric(_)))
            || matches!(
                self.values,
                Some(QuantityValues::Scalar(AxisValue::Numeric(_)))
            )
    }

    pub(crate) fn with_unit(mut self, unit: Option<crate::units::Unit>) -> Self {
        self.unit = unit;
        self
    }

    pub(crate) fn capture_unit(&mut self, unit: &crate::units::Unit) {
        if self.is_numeric_scalar() && self.unit.is_none() {
            self.unit = Some(unit.clone());
        }
    }
}

/// Horizontal alignment of a bar body around its category/series anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarAlign {
    /// Center the body on the anchor.
    #[default]
    Center,
    /// Place the increasing-coordinate edge at the anchor.
    Start,
    /// Place the decreasing-coordinate edge at the anchor.
    End,
}

impl BarAlign {
    /// Canonical serialized spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Start => "start",
            Self::End => "end",
        }
    }
}

fn width_error(message: impl Into<String>) -> Error {
    Error::Data(message.into().into())
}

fn check_positive_width(value: f64, unit: WidthUnit) -> Result<()> {
    if !value.is_finite() || value <= 0.0 {
        return Err(width_error(format!(
            "{} mark width must be finite and greater than zero, got {value}",
            unit.name()
        )));
    }
    Ok(())
}

fn check_positive_duration(value: &crate::data::Duration, unit: WidthUnit) -> Result<()> {
    if value.nanoseconds() <= 0 {
        return Err(width_error(format!(
            "{} mark width duration must be greater than zero, got {} ns",
            unit.name(),
            value.nanoseconds()
        )));
    }
    Ok(())
}

fn validate_width_numeric(unit: WidthUnit, value: Option<f64>) -> Result<()> {
    match value {
        Some(value) => check_positive_width(value, unit),
        None => Err(width_error(format!(
            "{} mark width contains a null value",
            unit.name()
        ))),
    }
}

fn validate_width_values(unit: WidthUnit, values: &QuantityValues) -> Result<()> {
    match values {
        QuantityValues::Scalar(value) => validate_scalar(unit, value),
        QuantityValues::Vector(values) => validate_vector(unit, values),
        QuantityValues::Matrix(values) => validate_matrix(unit, values),
        QuantityValues::Keyed(cells) => validate_cells(unit, cells.values()),
    }
}

fn validate_scalar(unit: WidthUnit, value: &AxisValue) -> Result<()> {
    match (unit, value) {
        (WidthUnit::Duration, AxisValue::Duration(value)) => check_positive_duration(value, unit),
        (WidthUnit::Slot | WidthUnit::Data | WidthUnit::Px, AxisValue::Numeric(value)) => {
            check_positive_width(*value, unit)
        }
        (WidthUnit::Data, AxisValue::Duration(_)) => Err(width_error(
            "data mark width requires a numeric category axis difference; use duration for exact temporal widths",
        )),
        (WidthUnit::Duration, AxisValue::Numeric(value)) => Err(width_error(format!(
            "duration mark width requires an exact duration, got numeric {value}"
        ))),
        (_, value) => Err(width_error(format!(
            "{} mark width cannot use {} values",
            unit.name(),
            value.type_name()
        ))),
    }
}

fn validate_vector(unit: WidthUnit, values: &AxisValues) -> Result<()> {
    match (unit, values) {
        (WidthUnit::Duration, AxisValues::Duration(values)) => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                match value {
                    Some(value) => check_positive_duration(&value, unit)?,
                    None => {
                        return Err(width_error(format!(
                            "duration mark width contains a null value at slot {index}"
                        )))
                    }
                }
            }
            Ok(())
        }
        (
            WidthUnit::Slot | WidthUnit::Data | WidthUnit::Px,
            AxisValues::Numeric(values),
        ) => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                validate_width_numeric(unit, value).map_err(|error| {
                    let Error::Data(reason) = error else {
                        return error;
                    };
                    Error::Data(format!("{reason} at slot {index}").into())
                })?;
            }
            Ok(())
        }
        (WidthUnit::Data, AxisValues::Duration(_)) => Err(width_error(
            "data mark width requires a numeric category axis difference; use duration for exact temporal widths",
        )),
        (_, values) => Err(width_error(format!(
            "{} mark width cannot use {} values",
            unit.name(),
            values.name()
        ))),
    }
}

fn validate_matrix(unit: WidthUnit, values: &ArrayValues) -> Result<()> {
    match (unit, values) {
        (WidthUnit::Duration, ArrayValues::DurationD2(values)) => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                match value {
                    Some(value) => check_positive_duration(value, unit)?,
                    None => {
                        return Err(width_error(format!(
                            "duration mark width contains a null value at slot {index}"
                        )))
                    }
                }
            }
            Ok(())
        }
        (WidthUnit::Slot | WidthUnit::Data | WidthUnit::Px, ArrayValues::F64D2(values)) => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                validate_width_numeric(unit, value.copied()).map_err(|error| {
                    let Error::Data(reason) = error else {
                        return error;
                    };
                    Error::Data(format!("{reason} at slot {index}").into())
                })?;
            }
            Ok(())
        }
        _ => Err(width_error(format!(
            "{} mark width requires a rank-two numeric or duration array",
            unit.name()
        ))),
    }
}

fn validate_cells(unit: WidthUnit, values: &CellValueData) -> Result<()> {
    match (unit, values) {
        (
            WidthUnit::Duration,
            CellValueData::Axis(AxisValues::Duration(values)) | CellValueData::Duration(values),
        ) => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                match value {
                    Some(value) => check_positive_duration(&value, unit)?,
                    None => {
                        return Err(width_error(format!(
                            "duration mark width contains a null value at keyed row {index}"
                        )))
                    }
                }
            }
            Ok(())
        }
        (WidthUnit::Slot | WidthUnit::Data | WidthUnit::Px, CellValueData::Numeric(values)) => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                validate_width_numeric(unit, value).map_err(|error| {
                    let Error::Data(reason) = error else {
                        return error;
                    };
                    Error::Data(format!("{reason} at keyed row {index}").into())
                })?;
            }
            Ok(())
        }
        (
            WidthUnit::Slot | WidthUnit::Data | WidthUnit::Px,
            CellValueData::Axis(AxisValues::Numeric(values)),
        ) => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                validate_width_numeric(unit, value).map_err(|error| {
                    let Error::Data(reason) = error else {
                        return error;
                    };
                    Error::Data(format!("{reason} at keyed row {index}").into())
                })?;
            }
            Ok(())
        }
        _ => Err(width_error(format!(
            "{} mark width cannot use this keyed cell value type",
            unit.name()
        ))),
    }
}

/// Validate one scalar gap declaration for the selected gap unit.
pub(crate) fn validate_gap_scalar(unit: GapUnit, value: &AxisValue) -> Result<()> {
    match (unit, value) {
        (GapUnit::Fraction, AxisValue::Numeric(value)) => {
            if !value.is_finite() || !(0.0..1.0).contains(value) {
                return Err(width_error(format!(
                    "fraction gap must be finite and in [0, 1), got {value}"
                )));
            }
            Ok(())
        }
        (GapUnit::Data | GapUnit::Px, AxisValue::Numeric(value)) => {
            if !value.is_finite() || *value < 0.0 {
                return Err(width_error(format!(
                    "{} gap must be finite and nonnegative, got {value}",
                    unit.name()
                )));
            }
            Ok(())
        }
        (GapUnit::Duration, AxisValue::Duration(value)) => {
            if value.nanoseconds() < 0 {
                return Err(width_error(format!(
                    "duration gap must be nonnegative, got {} ns",
                    value.nanoseconds()
                )));
            }
            Ok(())
        }
        (GapUnit::Duration, AxisValue::Numeric(value)) => Err(width_error(format!(
            "duration gap requires an exact duration, got numeric {value}"
        ))),
        (_, value) => Err(width_error(format!(
            "{} gap cannot use {} values",
            unit.name(),
            value.type_name()
        ))),
    }
}

/// Validate one gap declaration's scalar value, vector length 1 or keyed/matrix values.
pub(crate) fn validate_gap_values(unit: GapUnit, values: &QuantityValues) -> Result<()> {
    match values {
        QuantityValues::Scalar(value) => validate_gap_scalar(unit, value),
        QuantityValues::Vector(AxisValues::Numeric(values)) if unit != GapUnit::Duration => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                let Some(value) = value else {
                    return Err(width_error(format!(
                        "{} gap contains a null value at slot {index}",
                        unit.name()
                    )));
                };
                validate_gap_scalar(unit, &AxisValue::Numeric(value))?;
            }
            Ok(())
        }
        QuantityValues::Vector(AxisValues::Duration(values)) if unit == GapUnit::Duration => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                let Some(value) = value else {
                    return Err(width_error(format!(
                        "duration gap contains a null value at slot {index}"
                    )));
                };
                validate_gap_scalar(unit, &AxisValue::Duration(value))?;
            }
            Ok(())
        }
        QuantityValues::Matrix(ArrayValues::F64D2(values)) if unit != GapUnit::Duration => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                let Some(value) = value else {
                    return Err(width_error(format!(
                        "{} gap contains a null value at slot {index}",
                        unit.name()
                    )));
                };
                validate_gap_scalar(unit, &AxisValue::Numeric(*value))?;
            }
            Ok(())
        }
        QuantityValues::Matrix(ArrayValues::DurationD2(values)) if unit == GapUnit::Duration => {
            for (index, value) in values.iter().enumerate() {
                crate::operation::check()?;
                let Some(value) = value else {
                    return Err(width_error(format!(
                        "duration gap contains a null value at slot {index}"
                    )));
                };
                validate_gap_scalar(unit, &AxisValue::Duration(*value))?;
            }
            Ok(())
        }
        QuantityValues::Keyed(cells) => match (unit, cells.values()) {
            (
                GapUnit::Duration,
                CellValueData::Duration(values) | CellValueData::Axis(AxisValues::Duration(values)),
            ) => {
                for (index, value) in values.iter().enumerate() {
                    crate::operation::check()?;
                    let Some(value) = value else {
                        return Err(width_error(format!(
                            "duration gap contains a null value at keyed row {index}"
                        )));
                    };
                    validate_gap_scalar(unit, &AxisValue::Duration(value))?;
                }
                Ok(())
            }
            (
                _,
                CellValueData::Numeric(values) | CellValueData::Axis(AxisValues::Numeric(values)),
            ) => {
                for (index, value) in values.iter().enumerate() {
                    crate::operation::check()?;
                    let Some(value) = value else {
                        return Err(width_error(format!(
                            "{} gap contains a null value at keyed row {index}",
                            unit.name()
                        )));
                    };
                    validate_gap_scalar(unit, &AxisValue::Numeric(value))?;
                }
                Ok(())
            }
            _ => Err(width_error(format!(
                "{} gap cannot use this keyed cell value type",
                unit.name()
            ))),
        },
        QuantityValues::Vector(_) | _ => Err(width_error(format!(
            "{} gap requires values compatible with its declared unit",
            unit.name()
        ))),
    }
}
