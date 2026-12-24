//! Native mapping operands. A unit belongs to the represented scalar, and
//! conversion is compiled once for the entire expression, before reading rows.
use crate::{
    coordinates::AxisValue,
    data::{DataValueType as Kind, Date, Duration, ExactInteger, Timestamp},
    units::{Converter, Quantity, Unit},
    Error, Result,
};
use num_bigint::{BigInt, Sign};
use num_rational::BigRational;
use num_traits::{FromPrimitive, ToPrimitive, Zero};

/// Arithmetic available to a typed mapping expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MappingOp {
    /// Sum in a common representation.
    Add,
    /// Difference, retaining the interval unit of two readings.
    Subtract,
    /// Product of two linear quantities.
    Multiply,
    /// Ratio with a nonzero denominator.
    Divide,
}

impl MappingOp {
    /// Portable operator name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Multiply => "multiply",
            Self::Divide => "divide",
        }
    }

    /// Read a portable operator name.
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Add, Self::Subtract, Self::Multiply, Self::Divide]
            .into_iter()
            .find(|op| op.as_str() == name)
    }
}

/// An owned, typed scalar in a mapping. Integer and time operands keep their
/// original precision until an operation explicitly requests a ratio.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum MappingValue {
    /// Unmeasured number, date, instant or elapsed duration.
    Axis(AxisValue),
    /// A number with its captured unit definition.
    Quantity(Quantity),
    /// Integer of arbitrary magnitude.
    Integer(ExactInteger),
    /// One logical observation supplied to a mapping function.
    Boolean(bool),
    /// Original categorical key of a mapped result row.
    Key(crate::data::RawKey),
}

impl From<AxisValue> for MappingValue {
    fn from(value: AxisValue) -> Self {
        Self::Axis(value)
    }
}
impl From<Quantity> for MappingValue {
    fn from(value: Quantity) -> Self {
        Self::Quantity(value)
    }
}

macro_rules! operands {
    ($variant:ident; $($ty:ty),+) => {$(
        impl From<$ty> for MappingValue {
            fn from(value:$ty) -> Self { Self::$variant(value.into()) }
        }
    )+};
}
operands!(Axis; f64, Date, Timestamp, Duration);
operands!(Integer; ExactInteger, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueType {
    pub(crate) kind: Kind,
    pub(crate) unit: Option<Unit>,
}

impl ValueType {
    pub(super) fn bare(kind: Kind) -> Self {
        Self { kind, unit: None }
    }

    pub(super) fn numeric(&self) -> bool {
        matches!(self.kind, Kind::Integer | Kind::Numeric)
    }

    pub(super) fn normalized(&self) -> Result<Self> {
        if !self.numeric() && self.kind != Kind::Duration {
            return Err(Error::Data(
                "normalize_max requires numbers or elapsed durations".into(),
            ));
        }
        linear(self.unit.as_ref())?;
        Ok(Self {
            kind: Kind::Numeric,
            unit: Some(Unit::parse("1")?),
        })
    }
}

fn point(unit: &Unit) -> bool {
    unit.may_be_temperature_point() || unit.is_log_position()
}

fn linear(unit: Option<&Unit>) -> Result<()> {
    if unit.is_some_and(point) {
        return Err(Error::Data("a ratio or product requires a linear quantity; take a difference between readings first".into()));
    }
    Ok(())
}

fn finite(value: f64) -> Result<f64> {
    value
        .is_finite()
        .then_some(value)
        .ok_or_else(|| Error::Data("mapping requires finite numbers".into()))
}

impl MappingValue {
    pub(super) fn declaration(&self) -> Result<ValueType> {
        Ok(match self {
            Self::Integer(_) => ValueType::bare(Kind::Integer),
            Self::Boolean(_) => ValueType::bare(Kind::Boolean),
            Self::Key(_) => ValueType::bare(Kind::RawKeys),
            Self::Quantity(q) => ValueType {
                kind: Kind::Numeric,
                unit: Some(q.unit().clone()),
            },
            Self::Axis(AxisValue::Numeric(n)) => {
                finite(*n)?;
                ValueType::bare(Kind::Numeric)
            }
            Self::Axis(AxisValue::Date(_)) => ValueType::bare(Kind::Date),
            Self::Axis(AxisValue::Instant(_)) => ValueType::bare(Kind::Instant),
            Self::Axis(AxisValue::Duration(_)) => ValueType::bare(Kind::Duration),
        })
    }

    pub(super) fn argument(&self, ty: &ValueType) -> Result<Self> {
        if let (Self::Axis(AxisValue::Numeric(value)), Some(unit)) = (self, &ty.unit) {
            return Quantity::new(*value, unit).map(Self::Quantity);
        }
        Ok(self.clone())
    }

    pub(super) fn number(&self) -> Result<f64> {
        match self {
            Self::Axis(AxisValue::Numeric(n)) => finite(*n),
            Self::Quantity(q) => Ok(q.value()),
            Self::Integer(n) => exact_coordinate(n),
            _ => Err(Error::Data("mapping requires a numeric value".into())),
        }
    }

    fn rational(&self) -> Result<BigRational> {
        match self {
            Self::Integer(n) => Ok(BigRational::from_integer(n.to_bigint())),
            Self::Axis(AxisValue::Duration(d)) => {
                Ok(BigRational::from_integer(d.nanoseconds().into()))
            }
            _ => Ok(BigRational::from_float(self.number()?).expect("finite scalar")),
        }
    }

    pub(super) fn greater(&self, other: &Self) -> Result<bool> {
        match (self, other) {
            (Self::Integer(a), Self::Integer(b)) => Ok(a > b),
            (Self::Axis(AxisValue::Duration(a)), Self::Axis(AxisValue::Duration(b))) => {
                Ok(a.nanoseconds() > b.nanoseconds())
            }
            _ => Ok(self.number()? > other.number()?),
        }
    }
}

pub(super) fn exact_coordinate(n: &ExactInteger) -> Result<f64> {
    let value = n.to_bigint();
    value
        .to_f64()
        .filter(|v| BigInt::from_f64(*v).as_ref() == Some(&value))
        .ok_or_else(|| {
            Error::Data(
                "statistical integer coordinate cannot be represented exactly as f64".into(),
            )
        })
}

pub(super) struct Arithmetic {
    op: MappingOp,
    convert: Option<Converter>,
    swap: bool,
    pub(super) output: ValueType,
}

impl Arithmetic {
    pub(super) fn new(op: MappingOp, left: &ValueType, right: &ValueType) -> Result<Self> {
        use MappingOp::{Add, Divide, Multiply, Subtract};
        let mut plan = Self {
            op,
            convert: None,
            swap: false,
            output: ValueType::bare(Kind::Numeric),
        };
        if !left.numeric() || !right.numeric() {
            plan.output.kind = match (op, left.kind, right.kind) {
                (Subtract, Kind::Date, Kind::Date)
                | (Subtract, Kind::Instant, Kind::Instant)
                | (Add | Subtract, Kind::Duration, Kind::Duration) => Kind::Duration,
                (Add | Subtract, k @ (Kind::Instant | Kind::Date), Kind::Duration) => k,
                (Add, Kind::Duration, k @ (Kind::Instant | Kind::Date)) => {
                    plan.swap = true;
                    k
                }
                (Divide, Kind::Duration, Kind::Duration) => {
                    plan.output.unit = Some(Unit::parse("1")?);
                    Kind::Numeric
                }
                _ => {
                    return Err(Error::Data(
                        format!(
                            "cannot {} {} and {} in a mapping",
                            op.as_str(),
                            left.kind.as_str(),
                            right.kind.as_str()
                        )
                        .into(),
                    ))
                }
            };
            return Ok(plan);
        }
        let (left_unit, right_unit) = (left.unit.as_ref(), right.unit.as_ref());
        plan.output.unit = match op {
            Add | Subtract => plan.sum_unit(left_unit, right_unit)?,
            Multiply | Divide => {
                linear(left_unit)?;
                linear(right_unit)?;
                match (left_unit, right_unit) {
                    (Some(x), Some(y)) => Some(if op == Multiply { x.mul(y)? } else { x.div(y)? }),
                    (Some(x), None) => Some(x.clone()),
                    (None, Some(y)) => Some(if op == Multiply {
                        y.clone()
                    } else {
                        y.pow(-1)?
                    }),
                    (None, None) => None,
                }
            }
        };
        if left.kind == Kind::Integer
            && right.kind == Kind::Integer
            && op != Divide
            && plan.convert.is_none()
        {
            plan.output.kind = Kind::Integer;
        }
        Ok(plan)
    }

    fn sum_unit(&mut self, a: Option<&Unit>, b: Option<&Unit>) -> Result<Option<Unit>> {
        let (a, b) = match (a, b) {
            (None, None) => return Ok(None),
            (Some(a), Some(b)) => (a, b),
            _ => {
                return Err(Error::Data(
                    "cannot add or subtract measured and unmeasured values".into(),
                ))
            }
        };
        let (a, b) = if !point(a) && point(b) && self.op == MappingOp::Add {
            self.swap = true;
            (b, a)
        } else {
            (a, b)
        };
        let (target, output) = match (point(a), point(b), self.op) {
            (true, true, MappingOp::Subtract) if a.is_log_position() == b.is_log_position() => {
                (a.clone(), a.difference()?)
            }
            (true, false, _) => (a.difference()?, a.clone()),
            (false, false, _) => (a.clone(), a.clone()),
            _ => {
                return Err(Error::Data(
                    "use the difference of two readings or add an interval to a reading".into(),
                ))
            }
        };
        if !b.same_representation(&target) {
            self.convert = Some(b.converter_to(&target)?);
        }
        Ok(Some(output))
    }

    pub(super) fn apply(&self, left: &MappingValue, right: &MappingValue) -> Result<MappingValue> {
        use MappingOp::{Add, Divide, Multiply, Subtract};
        use MappingValue::{Axis, Integer};
        let (left, right) = if self.swap {
            (right, left)
        } else {
            (left, right)
        };
        if let Some(converter) = &self.convert {
            let result =
                converter.combine(left.rational()?, right.rational()?, self.op == Subtract)?;
            return Ok(result.into());
        }
        if !self.output.numeric() {
            return temporal(self.op, left, right);
        }
        match (left, right) {
            (Integer(a), Integer(b)) if self.op != Divide => {
                let (a, b) = (a.to_bigint(), b.to_bigint());
                let result = match self.op {
                    Add => a + b,
                    Subtract => a - b,
                    Multiply => a * b,
                    Divide => unreachable!(),
                };
                let (sign, bytes) = result.to_bytes_be();
                Ok(Integer(ExactInteger::from_parts(
                    sign == Sign::Minus,
                    &bytes,
                )?))
            }
            (Integer(_) | Axis(AxisValue::Duration(_)), _) | (_, Integer(_)) => {
                let (a, b) = (left.rational()?, right.rational()?);
                let value = match self.op {
                    Add => a + b,
                    Subtract => a - b,
                    Multiply => a * b,
                    Divide if b.is_zero() => return Err(zero()),
                    Divide => a / b,
                };
                let (n, d) = value.into_raw();
                let result = crate::numeric::binary::signed_ratio(n, d.into_parts().1)
                    .map_err(|_| Error::Data("mapping result exceeds binary64 range".into()))?;
                Ok(result.into())
            }
            _ => {
                let (a, b) = (left.number()?, right.number()?);
                Ok(finite(match self.op {
                    Add => a + b,
                    Subtract => a - b,
                    Multiply => a * b,
                    Divide if b == 0. => return Err(zero()),
                    Divide => a / b,
                })?
                .into())
            }
        }
    }
}

fn zero() -> Error {
    Error::Data("mapping division requires a nonzero denominator".into())
}

fn temporal(op: MappingOp, a: &MappingValue, b: &MappingValue) -> Result<MappingValue> {
    use AxisValue::{Date as Day, Duration as Elapsed, Instant};
    const DAY: i128 = 86_400_000_000_000;
    let (MappingValue::Axis(a), MappingValue::Axis(b)) = (a, b) else {
        return Err(Error::Data("expected temporal operands".into()));
    };
    let overflow = || Error::Data("mapped temporal coordinate is out of range".into());
    let shift = |x: i128, y: i128| {
        if op == MappingOp::Add {
            x.checked_add(y)
        } else {
            x.checked_sub(y)
        }
        .ok_or_else(overflow)
    };
    Ok(match (a, b) {
        (Day(x), Day(y)) => {
            Duration::from_nanos(i128::from(x.days_since_epoch() - y.days_since_epoch()) * DAY)
                .into()
        }
        (Instant(x), Instant(y)) => Duration::from_nanos(shift(x.unix_ns(), y.unix_ns())?).into(),
        (Elapsed(x), Elapsed(y)) => {
            Duration::from_nanos(shift(x.nanoseconds(), y.nanoseconds())?).into()
        }
        (Instant(x), Elapsed(y)) => Timestamp::from_unix_ns(shift(x.unix_ns(), y.nanoseconds())?)?
            .with_zone(x.zone().cloned())?
            .into(),
        (Day(x), Elapsed(y)) if y.nanoseconds() % DAY == 0 => {
            let days = shift(i128::from(x.days_since_epoch()), y.nanoseconds() / DAY)?;
            Date::from_days_since_epoch(i64::try_from(days).map_err(|_| overflow())?)?.into()
        }
        _ => {
            return Err(Error::Data(
                "a calendar date can only shift by a whole number of days".into(),
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_cancellation_precedes_coordinate_conversion() -> Result<()> {
        let large = 1_u128 << 100;
        let whole = ValueType::bare(Kind::Integer);
        let product = Arithmetic::new(MappingOp::Multiply, &whole, &whole)?;
        let delta = Arithmetic::new(MappingOp::Subtract, &product.output, &product.output)?;
        let square = product.apply(&large.into(), &large.into())?;
        let neighbors = product.apply(&(large - 1).into(), &(large + 1).into())?;
        assert_eq!(delta.apply(&square, &neighbors)?, 1.into());
        Ok(())
    }

    #[test]
    fn difference_rounds_after_unit_conversion_and_subtraction() -> Result<()> {
        let meters = MappingValue::from(Quantity::new(0.1, "m")?);
        let centimeters = MappingValue::from(Quantity::new(10., "cm")?);
        let difference = Arithmetic::new(
            MappingOp::Subtract,
            &meters.declaration()?,
            &centimeters.declaration()?,
        )?;
        let residual = difference.apply(&meters, &centimeters)?;
        // The nearest binary64 to 0.1 exceeds 1/10 by 1 / (5 * 2^55).
        assert_eq!(
            residual.number()?.to_bits(),
            (0.2_f64 * 2_f64.powi(-55)).to_bits()
        );
        Ok(())
    }
}
