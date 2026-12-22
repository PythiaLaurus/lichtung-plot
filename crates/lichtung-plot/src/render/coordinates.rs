//! Checked fixed-precision geometry shared by validating and drawing backends.

use std::fmt::{self, Write as _};

use crate::layout::PixelRect;
use crate::render::backend::{BracketOrientation, GradientStop, Point2D, SignificanceBracket};
use crate::Error;

const MAX_EXACT_UNITS: i64 = (1_i64 << 53) - 1;

#[cfg(test)]
thread_local! {
    pub(crate) static SPATIAL_CONVERSIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct CoordinateSpelling {
    bytes: [u8; 328],
    len: usize,
}

impl fmt::Write for CoordinateSpelling {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoordinatePrecision {
    CssQuantum,
    Integer,
    Millionths,
}

impl CoordinatePrecision {
    const fn decimals(self) -> usize {
        match self {
            Self::CssQuantum => 10,
            Self::Integer => 0,
            Self::Millionths => 6,
        }
    }

    const fn scale(self) -> i64 {
        match self {
            Self::CssQuantum => 1024,
            Self::Integer => 1,
            Self::Millionths => 1_000_000,
        }
    }

    const fn unsigned_scale(self) -> u64 {
        match self {
            Self::CssQuantum => 1024,
            Self::Integer => 1,
            Self::Millionths => 1_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalCoordinate {
    units: i64,
    precision: CoordinatePrecision,
    negative_zero: bool,
}

impl CanonicalCoordinate {
    pub(crate) const fn from_quanta(units: i64) -> Self {
        Self {
            units,
            precision: CoordinatePrecision::CssQuantum,
            negative_zero: false,
        }
    }
    pub(crate) fn nonnegative_length(value: f64, context: &str) -> Result<Self, Error> {
        let length = Self::from_f64(value, CoordinatePrecision::CssQuantum, context)?;
        if value < 0.0 || (value > 0.0 && length.units() == 0) {
            return Err(Error::Render(format!("{context} must be nonnegative and its positive extent must not collapse at 1/1024 CSS-pixel coordinate precision").into()));
        }
        Ok(length)
    }

    pub(crate) fn from_f64(
        value: f64,
        precision: CoordinatePrecision,
        context: impl fmt::Display,
    ) -> Result<Self, Error> {
        if precision == CoordinatePrecision::CssQuantum {
            #[cfg(test)]
            SPATIAL_CONVERSIONS.with(|count| count.set(count.get() + 1));
            return Ok(Self {
                units: crate::layout::kernel::nearest_spatial_quanta(value)
                    .map_err(|error| Error::Render(format!("{context}: {error}").into()))?,
                precision,
                negative_zero: false,
            });
        }
        if !value.is_finite() {
            return Err(Error::Render(
                format!("{context} must be finite; got {value}").into(),
            ));
        }

        let decimals = precision.decimals();
        // Even f64::MAX in fixed notation fits this bounded scalar scratch.
        let mut scratch = CoordinateSpelling {
            bytes: [0; 328],
            len: 0,
        };
        write!(scratch, "{value:.decimals$}")
            .map_err(|_| Error::Render(format!("{context} coordinate spelling overflow").into()))?;
        let spelling = std::str::from_utf8(&scratch.bytes[..scratch.len]).map_err(|_| {
            Error::Render(format!("{context} coordinate spelling is not UTF-8").into())
        })?;
        let negative = spelling.starts_with('-');
        let unsigned = spelling.strip_prefix('-').unwrap_or(spelling);
        let (whole, fraction) = if decimals == 0 {
            (unsigned, "")
        } else {
            unsigned.split_once('.').ok_or_else(|| {
                Error::Render(
                    format!(
                    "{context} is not representable at {decimals}-decimal precision; got {value}"
                )
                    .into(),
                )
            })?
        };
        if fraction.len() != decimals {
            return Err(Error::Render(
                format!(
                    "{context} is not representable at {decimals}-decimal precision; got {value}"
                )
                .into(),
            ));
        }

        let whole = whole.parse::<i128>().map_err(|_| {
            Error::Render(
                format!("{context} exceeds the signed coordinate range; got {value}").into(),
            )
        })?;
        let fraction = if fraction.is_empty() {
            0
        } else {
            fraction.parse::<i128>().map_err(|_| {
                Error::Render(
                    format!(
                    "{context} is not representable at {decimals}-decimal precision; got {value}"
                )
                    .into(),
                )
            })?
        };
        let magnitude = whole
            .checked_mul(i128::from(precision.scale()))
            .and_then(|units| units.checked_add(fraction))
            .ok_or_else(|| {
                Error::Render(
                    format!("{context} exceeds the signed coordinate range; got {value}").into(),
                )
            })?;
        let signed = if negative { -magnitude } else { magnitude };
        let units = i64::try_from(signed).map_err(|_| {
            Error::Render(
                format!("{context} exceeds the signed coordinate range; got {value}").into(),
            )
        })?;

        Self::from_units(units, precision, units == 0 && negative, context)
    }

    fn from_units(
        units: i64,
        precision: CoordinatePrecision,
        negative_zero: bool,
        context: impl fmt::Display,
    ) -> Result<Self, Error> {
        let canvas_reserve = i64::from(u32::MAX)
            .checked_mul(precision.scale())
            .ok_or_else(|| {
                Error::Render(format!("{context} exceeds the signed coordinate range").into())
            })?;
        let limit = MAX_EXACT_UNITS - canvas_reserve;
        Self::from_units_with_limit(units, precision, negative_zero, context, limit)
    }

    fn from_derived_units(
        units: i64,
        precision: CoordinatePrecision,
        context: impl fmt::Display,
    ) -> Result<Self, Error> {
        if precision == CoordinatePrecision::CssQuantum {
            return Ok(Self {
                units,
                precision,
                negative_zero: false,
            });
        }
        Self::from_units_with_limit(units, precision, false, context, MAX_EXACT_UNITS)
    }

    fn from_units_with_limit(
        units: i64,
        precision: CoordinatePrecision,
        negative_zero: bool,
        context: impl fmt::Display,
        limit: i64,
    ) -> Result<Self, Error> {
        if units.unsigned_abs() > limit.unsigned_abs() {
            return Err(Error::Render(
                format!("{context} exceeds the exactly representable signed coordinate range")
                    .into(),
            ));
        }
        Ok(Self {
            units,
            precision,
            negative_zero,
        })
    }

    pub(crate) fn units(self) -> i64 {
        self.units
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "geometry measurement may approximate signed quanta; final serialization uses integer units"
    )]
    pub(crate) fn value(self) -> f64 {
        let value = self.units as f64 / self.precision.scale() as f64;
        if self.negative_zero {
            -0.0
        } else {
            value
        }
    }

    pub(crate) fn inverted(self, canvas_height: f64) -> Result<Self, Error> {
        let height_units = if self.precision == CoordinatePrecision::CssQuantum {
            crate::layout::kernel::nearest_spatial_quanta(canvas_height)?
        } else {
            Self::from_f64(canvas_height, self.precision, "inversion height")?.units
        };
        let height_units = i128::from(height_units);
        let units = i64::try_from(height_units - i128::from(self.units))
            .map_err(|_| Error::Render("inverted coordinate exceeds signed range".into()))?;
        Self::from_derived_units(units, self.precision, "inverted coordinate")
    }

    fn checked_add(self, other: Self, context: impl fmt::Display) -> Result<Self, Error> {
        self.checked_binary(other, context, i128::checked_add)
    }

    fn checked_sub(self, other: Self, context: impl fmt::Display) -> Result<Self, Error> {
        self.checked_binary(other, context, i128::checked_sub)
    }

    fn checked_binary(
        self,
        other: Self,
        context: impl fmt::Display,
        operation: fn(i128, i128) -> Option<i128>,
    ) -> Result<Self, Error> {
        if self.precision != other.precision {
            return Err(Error::Render(
                format!("{context} mixes incompatible coordinate precision").into(),
            ));
        }
        let units = operation(i128::from(self.units), i128::from(other.units))
            .and_then(|units| i64::try_from(units).ok())
            .ok_or_else(|| {
                Error::Render(format!("{context} exceeds signed coordinate range").into())
            })?;
        Self::from_derived_units(units, self.precision, context)
    }
}

pub(crate) const MAX_QUANTUM_BYTES: usize = 28;

#[derive(Clone, Copy)]
struct QuantumFraction {
    bytes: [u8; 11],
    len: u8,
}

const QUANTUM_FRACTIONS: [QuantumFraction; 1024] = build_quantum_fractions();

#[expect(
    clippy::cast_possible_truncation,
    reason = "fraction digits and lengths are bounded by 11 ASCII bytes"
)]
const fn build_quantum_fractions() -> [QuantumFraction; 1024] {
    let mut table = [QuantumFraction {
        bytes: [0; 11],
        len: 0,
    }; 1024];
    let mut frac = 1_usize;
    while frac < 1024 {
        let mut decimal = (frac as u64) * 9_765_625;
        let mut width = 10_usize;
        while decimal.is_multiple_of(10) {
            decimal /= 10;
            width -= 1;
        }
        let mut bytes = [0_u8; 11];
        bytes[0] = b'.';
        let mut i = width;
        while i > 0 {
            bytes[i] = b'0' + (decimal % 10) as u8;
            decimal /= 10;
            i -= 1;
        }
        table[frac] = QuantumFraction {
            bytes,
            len: (width + 1) as u8,
        };
        frac += 1;
    }
    table
}

#[cold]
fn decimal_digits_u64(mut value: u64) -> usize {
    let mut digits = 1;
    while value >= 10 {
        value /= 10;
        digits += 1;
    }
    digits
}

/// Exact ASCII byte length of one `CssQuantum` signed integer coordinate.
#[inline]
pub(crate) fn quantum_byte_len(units: i64) -> usize {
    let sign = usize::from(units < 0);
    let mag = units.unsigned_abs();
    let whole = mag >> 10;
    let whole_len = if whole < 10 {
        1
    } else if whole < 100 {
        2
    } else if whole < 1_000 {
        3
    } else if whole < 10_000 {
        4
    } else {
        decimal_digits_u64(whole)
    };
    let frac = (mag & 1023) as u32;
    let frac_len = if frac == 0 {
        0
    } else {
        (11 - frac.trailing_zeros()) as usize
    };
    sign + whole_len + frac_len
}

/// Write one `CssQuantum` signed integer coordinate directly into an ASCII byte buffer.
/// Caller guarantees `out.len() - *pos >= MAX_QUANTUM_BYTES`.
#[inline]
pub(crate) fn write_quantum(units: i64, ibuf: &mut itoa::Buffer, out: &mut [u8], pos: &mut usize) {
    let mut i = *pos;
    if units < 0 {
        out[i] = b'-';
        i += 1;
    }
    let mag = units.unsigned_abs();
    let whole_bytes = ibuf.format(mag >> 10).as_bytes();
    out[i..i + whole_bytes.len()].copy_from_slice(whole_bytes);
    i += whole_bytes.len();
    let frac = &QUANTUM_FRACTIONS[(mag & 1023) as usize];
    let flen = usize::from(frac.len);
    if flen != 0 {
        out[i..i + flen].copy_from_slice(&frac.bytes[..flen]);
        i += flen;
    }
    *pos = i;
}

impl fmt::Display for CanonicalCoordinate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.precision == CoordinatePrecision::CssQuantum {
            let mut buf = [0_u8; MAX_QUANTUM_BYTES];
            let mut pos = 0;
            let mut ibuf = itoa::Buffer::new();
            if self.units == 0 && self.negative_zero {
                buf[0] = b'-';
                buf[1] = b'0';
                pos = 2;
            } else {
                write_quantum(self.units, &mut ibuf, &mut buf, &mut pos);
            }
            let text = std::str::from_utf8(&buf[..pos]).expect("ASCII canonical coordinate");
            return formatter.write_str(text);
        }
        let negative = self.units < 0 || self.negative_zero;
        let magnitude = self.units.unsigned_abs();
        if negative {
            formatter.write_str("-")?;
        }
        if self.precision == CoordinatePrecision::Integer {
            return write!(formatter, "{magnitude}");
        }
        let scale = self.precision.unsigned_scale();
        let whole = magnitude / scale;
        let fraction = magnitude % scale;
        write!(
            formatter,
            "{whole}.{fraction:0width$}",
            width = self.precision.decimals()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalPoint {
    pub(crate) x: CanonicalCoordinate,
    pub(crate) y: CanonicalCoordinate,
}

impl CanonicalPoint {
    pub(crate) fn inverted(self, height: f64) -> Result<Self, Error> {
        Ok(Self {
            x: self.x,
            y: self.y.inverted(height)?,
        })
    }
    fn from_raw(
        point: Point2D,
        precision: CoordinatePrecision,
        context: impl fmt::Display,
    ) -> Result<Self, Error> {
        Ok(Self {
            x: CanonicalCoordinate::from_f64(point.x, precision, format_args!("{context} x"))?,
            y: CanonicalCoordinate::from_f64(point.y, precision, format_args!("{context} y"))?,
        })
    }

    pub(crate) fn value(self) -> Point2D {
        Point2D::new(self.x.value(), self.y.value())
    }

    pub(crate) fn same_position(self, other: Self) -> bool {
        self.x.units() == other.x.units() && self.y.units() == other.y.units()
    }
}

pub(crate) fn canonical_points(
    points: &[Point2D],
    context: &str,
) -> Result<Vec<CanonicalPoint>, Error> {
    let mut converted = Vec::new();
    crate::operation::check()?;
    converted
        .try_reserve_exact(points.len())
        .map_err(|error| Error::Render(format!("{context} point reservation: {error}").into()))?;
    for point in canonical_points_iter(points, context) {
        converted.push(point?);
    }
    Ok(converted)
}

pub(crate) fn canonical_points_iter<'a>(
    points: &'a [Point2D],
    context: &'a str,
) -> impl Iterator<Item = Result<CanonicalPoint, Error>> + 'a {
    points
        .iter()
        .copied()
        .enumerate()
        .map(move |(index, point)| {
            crate::operation::check()?;
            if !point.x.is_finite() || !point.y.is_finite() {
                return Err(Error::Render(
                    format!(
                        "{context} point {index} must contain finite coordinates; got ({}, {})",
                        point.x, point.y
                    )
                    .into(),
                ));
            }
            CanonicalPoint::from_raw(
                point,
                CoordinatePrecision::CssQuantum,
                format_args!("{context} point {index}"),
            )
        })
}

pub(crate) fn canonical_line_points(points: &[Point2D]) -> Result<Vec<CanonicalPoint>, Error> {
    let converted = canonical_points(points, "line")?;
    let mut indices = Vec::new();
    crate::operation::check()?;
    indices
        .try_reserve_exact(points.len())
        .map_err(|error| Error::Render(format!("line validation reservation: {error}").into()))?;
    indices.extend(0..points.len());
    validate_line_geometry(points, &converted, &mut indices)?;
    Ok(converted)
}

pub(crate) fn validate_line_geometry(
    points: &[Point2D],
    converted: &[CanonicalPoint],
    indices: &mut [usize],
) -> Result<(), Error> {
    indices.sort_unstable_by_key(|&index| {
        (
            converted[index].x.units(),
            converted[index].y.units(),
            index,
        )
    });
    let conflict = indices
        .windows(2)
        .filter(|pair| {
            converted[pair[0]].same_position(converted[pair[1]])
                && !same_finite_point(points[pair[0]], points[pair[1]])
        })
        .min_by_key(|pair| pair[1]);
    if let Some(pair) = conflict {
        let (first_index, second_index) = (pair[0], pair[1]);
        let (first, second) = (points[first_index], points[second_index]);
        return Err(Error::Render(format!("line distinct points {first_index} ({}, {}) and {second_index} ({}, {}) collapse at 1/1024 CSS-pixel coordinate precision", first.x, first.y, second.x, second.y).into()));
    }
    Ok(())
}

pub(crate) fn canonical_polygon_points(points: &[Point2D]) -> Result<Vec<CanonicalPoint>, Error> {
    let converted = canonical_points(points, "polygon")?;
    validate_polygon_geometry(points, &converted)?;
    Ok(converted)
}

pub(crate) fn validate_polygon_geometry(
    points: &[Point2D],
    converted: &[CanonicalPoint],
) -> Result<(), Error> {
    for index in 0..points.len() {
        let next = (index + 1) % points.len();
        let raw = (
            normalized_bits(points[index].x),
            normalized_bits(points[index].y),
        );
        let next_raw = (
            normalized_bits(points[next].x),
            normalized_bits(points[next].y),
        );
        if raw != next_raw && converted[index].same_position(converted[next]) {
            return Err(Error::Render(format!(
                "polygon distinct adjacent points {index} ({}, {}) and {next} ({}, {}) collapse at 1/1024 CSS-pixel coordinate precision",
                points[index].x, points[index].y, points[next].x, points[next].y
            ).into()));
        }
    }
    let raw_distinct = distinct_up_to_three(
        points
            .iter()
            .map(|point| (normalized_bits(point.x), normalized_bits(point.y))),
    );
    let converted_distinct = distinct_up_to_three(
        converted
            .iter()
            .map(|point| (point.x.units(), point.y.units())),
    );
    if raw_distinct >= 3 && converted_distinct < 3 {
        return Err(Error::Render(
            "polygon required distinct points collapse at 1/1024 CSS-pixel coordinate precision"
                .into(),
        ));
    }
    Ok(())
}

fn distinct_up_to_three<T: Copy + PartialEq>(values: impl Iterator<Item = T>) -> usize {
    let mut distinct = [None; 3];
    let mut count = 0;
    for value in values {
        if !distinct[..count].contains(&Some(value)) {
            distinct[count] = Some(value);
            count += 1;
            if count == 3 {
                break;
            }
        }
    }
    count
}

/// Compact 16-byte canonical `CssQuantum` point used by center-indexed marker batches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct QuantumPoint {
    pub(crate) x: i64,
    pub(crate) y: i64,
}

impl QuantumPoint {
    #[cfg(test)]
    pub(crate) const fn canonical(self) -> CanonicalPoint {
        CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(self.x),
            y: CanonicalCoordinate::from_quanta(self.y),
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "geometry queries approximate signed quanta in binary64 CSS pixels"
    )]
    pub(crate) fn value(self) -> Point2D {
        Point2D::new(self.x as f64 / 1024.0, self.y as f64 / 1024.0)
    }
}

/// Translation-invariant canonical vertex offsets (in `CssQuantum` units) for a built-in
/// polygonal marker shape at a fixed integer radius.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BuiltinPolygonOffsets {
    offsets: [(i64, i64); 4],
    len: u8,
    min_x: i64,
    max_x: i64,
    min_y: i64,
    max_y: i64,
}

impl BuiltinPolygonOffsets {
    const HALF_SQRT_3: f64 = 0.866_025_403_784_438_6;

    /// Exact vertex offsets in math-style bottom-up canvas coordinates (+Y up).
    pub(crate) fn bottom_up(shape: crate::style::BuiltinPolygonShape, radius: u32) -> Self {
        let r = i64::from(radius) * 1024;
        let rf = f64::from(radius);
        match shape {
            crate::style::BuiltinPolygonShape::Square => Self {
                offsets: [(-r, -r), (r, -r), (r, r), (-r, r)],
                len: 4,
                min_x: -r,
                max_x: r,
                min_y: -r,
                max_y: r,
            },
            crate::style::BuiltinPolygonShape::Diamond => Self {
                offsets: [(0, r), (r, 0), (0, -r), (-r, 0)],
                len: 4,
                min_x: -r,
                max_x: r,
                min_y: -r,
                max_y: r,
            },
            crate::style::BuiltinPolygonShape::TriangleUp => {
                let half_r = i64::from(radius) * 512;
                let dx = crate::layout::kernel::nearest_spatial_quanta(Self::HALF_SQRT_3 * rf)
                    .expect("u32 radius fits spatial quanta");
                Self {
                    offsets: [(0, r), (-dx, -half_r), (dx, -half_r), (0, 0)],
                    len: 3,
                    min_x: -dx,
                    max_x: dx,
                    min_y: -half_r,
                    max_y: r,
                }
            }
            crate::style::BuiltinPolygonShape::TriangleDown => {
                let half_r = i64::from(radius) * 512;
                let dx = crate::layout::kernel::nearest_spatial_quanta(Self::HALF_SQRT_3 * rf)
                    .expect("u32 radius fits spatial quanta");
                Self {
                    offsets: [(0, -r), (-dx, half_r), (dx, half_r), (0, 0)],
                    len: 3,
                    min_x: -dx,
                    max_x: dx,
                    min_y: -r,
                    max_y: half_r,
                }
            }
            crate::style::BuiltinPolygonShape::HollowSquare => {
                let h = crate::layout::kernel::nearest_spatial_quanta(
                    crate::style::PointShape::hollow_square_half_side(rf),
                )
                .expect("u32 radius fits spatial quanta");
                Self {
                    offsets: [(-h, -h), (h, -h), (h, h), (-h, h)],
                    len: 4,
                    min_x: -h,
                    max_x: h,
                    min_y: -h,
                    max_y: h,
                }
            }
            crate::style::BuiltinPolygonShape::HollowDiamond => {
                let a = crate::layout::kernel::nearest_spatial_quanta(
                    crate::style::PointShape::hollow_diamond_axial(rf),
                )
                .expect("u32 radius fits spatial quanta");
                Self {
                    offsets: [(0, a), (a, 0), (0, -a), (-a, 0)],
                    len: 4,
                    min_x: -a,
                    max_x: a,
                    min_y: -a,
                    max_y: a,
                }
            }
            crate::style::BuiltinPolygonShape::HollowTriangleUp => {
                let rc = crate::style::PointShape::hollow_triangle_up_circumradius(rf);
                let ry = crate::layout::kernel::nearest_spatial_quanta(rc)
                    .expect("u32 radius fits spatial quanta");
                let half_ry = crate::layout::kernel::nearest_spatial_quanta(0.5 * rc)
                    .expect("u32 radius fits spatial quanta");
                let dx = crate::layout::kernel::nearest_spatial_quanta(Self::HALF_SQRT_3 * rc)
                    .expect("u32 radius fits spatial quanta");
                Self {
                    offsets: [(0, ry), (-dx, -half_ry), (dx, -half_ry), (0, 0)],
                    len: 3,
                    min_x: -dx,
                    max_x: dx,
                    min_y: -half_ry,
                    max_y: ry,
                }
            }
        }
    }

    /// Exact vertex offsets in top-down SVG/page coordinates (+Y down).
    pub(crate) fn top_down(shape: crate::style::BuiltinPolygonShape, radius: u32) -> Self {
        Self::bottom_up(shape, radius).inverted_y()
    }

    pub(crate) const fn inverted_y(self) -> Self {
        let [a, b, c, d] = self.offsets;
        Self {
            offsets: [(a.0, -a.1), (b.0, -b.1), (c.0, -c.1), (d.0, -d.1)],
            len: self.len,
            min_x: self.min_x,
            max_x: self.max_x,
            min_y: -self.max_y,
            max_y: -self.min_y,
        }
    }

    pub(crate) fn as_slice(&self) -> &[(i64, i64)] {
        &self.offsets[..usize::from(self.len)]
    }

    pub(crate) const fn min_x(&self) -> i64 {
        self.min_x
    }

    pub(crate) const fn max_x(&self) -> i64 {
        self.max_x
    }

    pub(crate) const fn min_y(&self) -> i64 {
        self.min_y
    }

    pub(crate) const fn max_y(&self) -> i64 {
        self.max_y
    }

    pub(crate) fn check_center(
        &self,
        x: i64,
        y: i64,
        name: &str,
        index: usize,
    ) -> Result<(), Error> {
        if x.checked_add(self.min_x).is_none()
            || x.checked_add(self.max_x).is_none()
            || y.checked_add(self.min_y).is_none()
            || y.checked_add(self.max_y).is_none()
        {
            return Err(Error::Render(
                format!("{name} {index} exceeds the signed coordinate range").into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn origin_points(&self) -> ([CanonicalPoint; 4], usize) {
        self.materialize(QuantumPoint { x: 0, y: 0 })
    }

    pub(crate) fn materialize(&self, center: QuantumPoint) -> ([CanonicalPoint; 4], usize) {
        let placeholder = CanonicalPoint {
            x: CanonicalCoordinate::from_quanta(0),
            y: CanonicalCoordinate::from_quanta(0),
        };
        let mut out = [placeholder; 4];
        let len = usize::from(self.len);
        for (dst, &(ox, oy)) in out[..len].iter_mut().zip(&self.offsets[..len]) {
            *dst = CanonicalPoint {
                x: CanonicalCoordinate::from_quanta(center.x + ox),
                y: CanonicalCoordinate::from_quanta(center.y + oy),
            };
        }
        (out, len)
    }
}

/// Origin-relative endpoints of one canonical line segment in `CssQuantum` units.
pub(crate) type QuantumSegment = ((i64, i64), (i64, i64));

/// Translation-invariant canonical line-segment offsets (in `CssQuantum` units)
/// for a built-in open-stroke marker shape at a fixed integer radius.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BuiltinOpenStrokeOffsets {
    segments: [QuantumSegment; 3],
    len: u8,
    min_x: i64,
    max_x: i64,
    min_y: i64,
    max_y: i64,
}

impl BuiltinOpenStrokeOffsets {
    const HALF_SQRT_3: f64 = 0.866_025_403_784_438_6;

    /// Exact segment endpoints in math-style bottom-up canvas coordinates (+Y up).
    pub(crate) fn bottom_up(shape: crate::style::BuiltinOpenStrokeShape, radius: u32) -> Self {
        let r = i64::from(radius) * 1024;
        let rf = f64::from(radius);
        match shape {
            crate::style::BuiltinOpenStrokeShape::Plus => Self {
                segments: [((-r, 0), (r, 0)), ((0, -r), (0, r)), ((0, 0), (0, 0))],
                len: 2,
                min_x: -r,
                max_x: r,
                min_y: -r,
                max_y: r,
            },
            crate::style::BuiltinOpenStrokeShape::Cross => {
                let d = crate::layout::kernel::nearest_spatial_quanta(
                    rf * std::f64::consts::FRAC_1_SQRT_2,
                )
                .expect("u32 radius fits spatial quanta");
                Self {
                    segments: [((-d, -d), (d, d)), ((-d, d), (d, -d)), ((0, 0), (0, 0))],
                    len: 2,
                    min_x: -d,
                    max_x: d,
                    min_y: -d,
                    max_y: d,
                }
            }
            crate::style::BuiltinOpenStrokeShape::Asterisk => {
                let half_r = i64::from(radius) * 512;
                let dx = crate::layout::kernel::nearest_spatial_quanta(Self::HALF_SQRT_3 * rf)
                    .expect("u32 radius fits spatial quanta");
                Self {
                    segments: [
                        ((0, -r), (0, r)),
                        ((-dx, -half_r), (dx, half_r)),
                        ((-dx, half_r), (dx, -half_r)),
                    ],
                    len: 3,
                    min_x: -dx,
                    max_x: dx,
                    min_y: -r,
                    max_y: r,
                }
            }
        }
    }

    /// Exact segment endpoints in top-down SVG/page coordinates (+Y down).
    pub(crate) fn top_down(shape: crate::style::BuiltinOpenStrokeShape, radius: u32) -> Self {
        Self::bottom_up(shape, radius).inverted_y()
    }

    pub(crate) const fn inverted_y(self) -> Self {
        let [s0, s1, s2] = self.segments;
        Self {
            segments: [
                ((s0.0 .0, -s0.0 .1), (s0.1 .0, -s0.1 .1)),
                ((s1.0 .0, -s1.0 .1), (s1.1 .0, -s1.1 .1)),
                ((s2.0 .0, -s2.0 .1), (s2.1 .0, -s2.1 .1)),
            ],
            len: self.len,
            min_x: self.min_x,
            max_x: self.max_x,
            min_y: -self.max_y,
            max_y: -self.min_y,
        }
    }

    pub(crate) fn as_slice(&self) -> &[QuantumSegment] {
        &self.segments[..usize::from(self.len)]
    }

    pub(crate) const fn min_x(&self) -> i64 {
        self.min_x
    }

    pub(crate) const fn max_x(&self) -> i64 {
        self.max_x
    }

    pub(crate) const fn min_y(&self) -> i64 {
        self.min_y
    }

    pub(crate) const fn max_y(&self) -> i64 {
        self.max_y
    }

    pub(crate) fn check_center(
        &self,
        x: i64,
        y: i64,
        name: &str,
        index: usize,
    ) -> Result<(), Error> {
        if x.checked_add(self.min_x).is_none()
            || x.checked_add(self.max_x).is_none()
            || y.checked_add(self.min_y).is_none()
            || y.checked_add(self.max_y).is_none()
        {
            return Err(Error::Render(
                format!("{name} {index} exceeds the signed coordinate range").into(),
            ));
        }
        Ok(())
    }
}

fn normalized_bits(value: f64) -> u64 {
    if value == 0.0 {
        0
    } else {
        value.to_bits()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalRect {
    pub(crate) left: CanonicalCoordinate,
    pub(crate) right: CanonicalCoordinate,
    pub(crate) bottom: CanonicalCoordinate,
    pub(crate) top: CanonicalCoordinate,
    pub(crate) width: CanonicalCoordinate,
    pub(crate) height: CanonicalCoordinate,
}

impl CanonicalRect {
    pub(crate) fn panel(self) -> PixelRect {
        PixelRect::new(
            self.left.value(),
            self.right.value(),
            self.bottom.value(),
            self.top.value(),
        )
    }
}

/// Final top-down rectangle; canvas conversion precedes counting and replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalBox {
    pub(crate) x: CanonicalCoordinate,
    pub(crate) y: CanonicalCoordinate,
    pub(crate) width: CanonicalCoordinate,
    pub(crate) height: CanonicalCoordinate,
}

impl CanonicalBox {
    pub(crate) fn from_bottom_up(rect: CanonicalRect, height: f64) -> Result<Self, Error> {
        rect.bottom.inverted(height)?;
        Ok(Self {
            x: rect.left,
            y: rect.top.inverted(height)?,
            width: rect.width,
            height: rect.height,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CanonicalRoundedBox {
    pub(crate) bounds: CanonicalBox,
    pub(crate) radius: CanonicalCoordinate,
    pub(crate) stroke_width: CanonicalCoordinate,
    pub(crate) color: crate::theme::Color,
    pub(crate) stroke: crate::theme::Color,
}

impl CanonicalRoundedBox {
    pub(crate) fn from_bottom_up(
        rounded: CanonicalRoundedRect,
        style: &crate::render::backend::FillStyle,
        height: f64,
    ) -> Result<Self, Error> {
        Ok(Self {
            bounds: CanonicalBox::from_bottom_up(rounded.rect, height)?,
            radius: rounded.radius,
            stroke_width: CanonicalCoordinate::nonnegative_length(
                f64::from(style.stroke_width),
                "rectangle stroke width",
            )?,
            color: style.color,
            stroke: style.stroke,
        })
    }
}

pub(crate) fn canonical_clip(region: PixelRect) -> Result<CanonicalRect, Error> {
    canonical_panel_rect(region, CoordinatePrecision::CssQuantum, "clip region")
}

fn canonical_panel_rect(
    region: PixelRect,
    precision: CoordinatePrecision,
    context: &str,
) -> Result<CanonicalRect, Error> {
    let values = [region.x0, region.x1, region.y0, region.y1];
    let width = region.width();
    let height = region.height();
    if values.iter().any(|value| !value.is_finite())
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
    {
        return Err(Error::Render(format!(
            "{context} must have finite coordinates and finite positive width and height; got {region:?}"
        ).into()));
    }
    canonical_rect(
        region.x0, region.y1, width, height, precision, context, true,
    )
}

fn canonical_rect(
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    precision: CoordinatePrecision,
    context: &str,
    require_positive: bool,
) -> Result<CanonicalRect, Error> {
    let positive_width = width > 0.0;
    let positive_height = height > 0.0;
    let left = CanonicalCoordinate::from_f64(left, precision, format_args!("{context} left"))?;
    let top = CanonicalCoordinate::from_f64(top, precision, format_args!("{context} top"))?;
    let width = CanonicalCoordinate::from_f64(width, precision, format_args!("{context} width"))?;
    let height =
        CanonicalCoordinate::from_f64(height, precision, format_args!("{context} height"))?;
    if (positive_width && width.units() <= 0)
        || (positive_height && height.units() <= 0)
        || (require_positive && (width.units() <= 0 || height.units() <= 0))
        || (!require_positive && (width.units() < 0 || height.units() < 0))
    {
        return Err(Error::Render(
            format!(
                "{context} positive extent collapses at {} coordinate precision",
                if precision == CoordinatePrecision::CssQuantum {
                    "1/1024 CSS-pixel".into()
                } else {
                    format!("{}-decimal", precision.decimals())
                }
            )
            .into(),
        ));
    }
    let right = left.checked_add(width, format_args!("{context} right edge"))?;
    let bottom = top.checked_sub(height, format_args!("{context} bottom edge"))?;
    Ok(CanonicalRect {
        left,
        right,
        bottom,
        top,
        width,
        height,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalGradientStop {
    pub(crate) offset: CanonicalCoordinate,
    pub(crate) color: crate::Color,
}

pub(crate) fn gradient_has_ink(stops: &[CanonicalGradientStop]) -> bool {
    stops.iter().any(|stop| stop.color.get_alpha() > 0.0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanonicalGradient {
    pub(crate) bounds: CanonicalRect,
    pub(crate) start: CanonicalPoint,
    pub(crate) end: CanonicalPoint,
    pub(crate) stops: Vec<CanonicalGradientStop>,
}

pub(crate) fn canonical_gradient(
    bounds: PixelRect,
    start: Point2D,
    end: Point2D,
    stops: &[GradientStop],
) -> Result<CanonicalGradient, Error> {
    let mut converted_stops = Vec::new();
    crate::operation::check()?;
    converted_stops
        .try_reserve_exact(stops.len())
        .map_err(|error| Error::Render(format!("gradient stop reservation: {error}").into()))?;
    let (bounds, start, end) = visit_canonical_gradient(bounds, start, end, stops, |stop| {
        converted_stops.push(stop);
    })?;
    Ok(CanonicalGradient {
        bounds,
        start,
        end,
        stops: converted_stops,
    })
}

pub(crate) fn visit_canonical_gradient(
    bounds: PixelRect,
    start: Point2D,
    end: Point2D,
    stops: &[GradientStop],
    mut emit: impl FnMut(CanonicalGradientStop),
) -> Result<(CanonicalRect, CanonicalPoint, CanonicalPoint), Error> {
    let bounds = canonical_panel_rect(
        bounds,
        CoordinatePrecision::CssQuantum,
        "linear gradient bounds",
    )?;
    let mut endpoints = [CanonicalPoint::from_raw(
        start,
        CoordinatePrecision::CssQuantum,
        "linear gradient vector point 0",
    )?; 2];
    endpoints[1] = CanonicalPoint::from_raw(
        end,
        CoordinatePrecision::CssQuantum,
        "linear gradient vector point 1",
    )?;
    if same_finite_point(start, end) {
        return Err(Error::Render(
            "linear gradient vector endpoints must be distinct".into(),
        ));
    }
    if endpoints[0] == endpoints[1] {
        return Err(Error::Render(
            "linear gradient vector endpoints collapse at 1/1024 CSS-pixel coordinate precision"
                .into(),
        ));
    }
    if stops.len() < 2 {
        return Err(Error::Render(
            format!(
                "linear gradient requires at least two stops; got {}",
                stops.len()
            )
            .into(),
        ));
    }
    if stops[0].offset().to_bits() != 0.0_f64.to_bits()
        || stops[stops.len() - 1].offset().to_bits() != 1.0_f64.to_bits()
    {
        return Err(Error::Render(
            format!(
                "linear gradient stops must begin at 0 and end at 1; got {}..{}",
                stops[0].offset(),
                stops[stops.len() - 1].offset()
            )
            .into(),
        ));
    }
    for (index, pair) in stops.windows(2).enumerate() {
        if pair[0].offset() >= pair[1].offset() {
            return Err(Error::Render(format!(
                "linear gradient stop offsets must be strictly increasing; stops {index} and {} are {} and {}",
                index + 1,
                pair[0].offset(),
                pair[1].offset()
            ).into()));
        }
    }

    let mut previous = None;
    for (index, stop) in stops.iter().enumerate() {
        let converted = CanonicalGradientStop {
            offset: CanonicalCoordinate::from_f64(
                stop.offset(),
                CoordinatePrecision::Millionths,
                format_args!("linear gradient stop {index} offset"),
            )?,
            color: stop.color(),
        };
        if previous.is_some_and(|offset| offset >= converted.offset.units()) {
            return Err(Error::Render(
                "linear gradient stop offsets collapse at 6-decimal coordinate precision".into(),
            ));
        }
        previous = Some(converted.offset.units());
        emit(converted);
    }
    Ok((bounds, endpoints[0], endpoints[1]))
}

fn same_finite_point(left: Point2D, right: Point2D) -> bool {
    same_finite_coordinate(left.x, right.x) && same_finite_coordinate(left.y, right.y)
}

fn same_finite_coordinate(left: f64, right: f64) -> bool {
    normalized_bits(left) == normalized_bits(right)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalAngle(crate::text::TextRotation);

impl CanonicalAngle {
    pub(crate) const ZERO: Self = Self(crate::text::TextRotation::horizontal());
    pub(crate) fn is_rotated(self) -> bool {
        self.0 != crate::text::TextRotation::horizontal()
    }

    pub(crate) fn value(self) -> f64 {
        self.0 .0.get()
    }
}

impl fmt::Display for CanonicalAngle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value().fmt(formatter)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalText {
    pub(crate) position: CanonicalPoint,
    pub(crate) rotation: CanonicalAngle,
}

pub(crate) fn canonical_text(
    position: Point2D,
    rotation: f64,
    precision: CoordinatePrecision,
) -> Result<CanonicalText, Error> {
    let angle = crate::text::TextRotation::degrees(rotation)?;
    Ok(CanonicalText {
        position: CanonicalPoint::from_raw(position, precision, "text position")?,
        rotation: CanonicalAngle(angle),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalRoundedRect {
    pub(crate) rect: CanonicalRect,
    pub(crate) radius: CanonicalCoordinate,
}

pub(crate) fn canonical_rounded_rect(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
) -> Result<CanonicalRoundedRect, Error> {
    if [x, y, width, height, radius]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err(Error::Render(format!(
            "rounded rectangle must contain finite geometry; got ({x}, {y}, {width}, {height}, {radius})"
        ).into()));
    }
    if width < 0.0 || height < 0.0 || radius < 0.0 {
        return Err(Error::Render(format!(
            "rounded rectangle dimensions and radius must be non-negative; got ({width}, {height}, {radius})"
        ).into()));
    }
    let top = y + height;
    if !(x + width).is_finite() || !top.is_finite() {
        return Err(Error::Render(
            format!(
                "rounded rectangle far edges must be finite; got ({x}, {y}, {width}, {height})"
            )
            .into(),
        ));
    }
    if radius > width / 2.0 || radius > height / 2.0 {
        return Err(Error::Render(format!(
            "rounded rectangle radius must not exceed half either extent; got radius {radius} for {width}x{height}"
        ).into()));
    }

    let rect = canonical_rect(
        x,
        top,
        width,
        height,
        CoordinatePrecision::CssQuantum,
        "rounded rectangle",
        false,
    )?;
    let radius = CanonicalCoordinate::nonnegative_length(radius, "rounded rectangle radius")?;
    if i128::from(radius.units()) * 2 > i128::from(rect.width.units())
        || i128::from(radius.units()) * 2 > i128::from(rect.height.units())
    {
        return Err(Error::Render(
            "rounded rectangle radius exceeds a post-conversion half extent".into(),
        ));
    }
    Ok(CanonicalRoundedRect { rect, radius })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanonicalBracket {
    pub(crate) orientation: BracketOrientation,
    pub(crate) line_start: CanonicalPoint,
    pub(crate) line_end: CanonicalPoint,
    pub(crate) first_tick_end: CanonicalPoint,
    pub(crate) second_tick_end: CanonicalPoint,
    pub(crate) label_position: CanonicalPoint,
}

pub(crate) fn canonical_bracket(
    bracket: &SignificanceBracket,
    tick_height: f64,
    label_gap: f64,
) -> Result<CanonicalBracket, Error> {
    if [
        bracket.x_left,
        bracket.x_right,
        bracket.y,
        tick_height,
        label_gap,
    ]
    .iter()
    .any(|value| !value.is_finite())
    {
        return Err(Error::Render(
            format!(
                "significance bracket must contain finite coordinates; got ({}, {}, {})",
                bracket.x_left, bracket.x_right, bracket.y
            )
            .into(),
        ));
    }
    if same_finite_coordinate(bracket.x_left, bracket.x_right) {
        return Err(Error::Render(
            "significance bracket must span two distinct rendered anchors".into(),
        ));
    }

    let point = |x, y, context| {
        CanonicalPoint::from_raw(Point2D::new(x, y), CoordinatePrecision::CssQuantum, context)
    };
    let (line_start, line_end, first_tick_end, second_tick_end, label_position) =
        match bracket.orientation {
            BracketOrientation::Vertical => (
                point(bracket.x_left, bracket.y, "vertical bracket first anchor")?,
                point(bracket.x_right, bracket.y, "vertical bracket second anchor")?,
                point(
                    bracket.x_left,
                    bracket.y - tick_height,
                    "vertical bracket first tick",
                )?,
                point(
                    bracket.x_right,
                    bracket.y - tick_height,
                    "vertical bracket second tick",
                )?,
                point(
                    f64::midpoint(bracket.x_left, bracket.x_right),
                    bracket.y + label_gap,
                    "vertical bracket label",
                )?,
            ),
            BracketOrientation::Horizontal => (
                point(bracket.y, bracket.x_left, "horizontal bracket first anchor")?,
                point(
                    bracket.y,
                    bracket.x_right,
                    "horizontal bracket second anchor",
                )?,
                point(
                    bracket.y - tick_height,
                    bracket.x_left,
                    "horizontal bracket first tick",
                )?,
                point(
                    bracket.y - tick_height,
                    bracket.x_right,
                    "horizontal bracket second tick",
                )?,
                point(
                    bracket.y + label_gap,
                    f64::midpoint(bracket.x_left, bracket.x_right),
                    "horizontal bracket label",
                )?,
            ),
        };
    if line_start == line_end {
        return Err(Error::Render(
            "significance bracket anchors collapse at 3-decimal coordinate precision".into(),
        ));
    }
    Ok(CanonicalBracket {
        orientation: bracket.orientation,
        line_start,
        line_end,
        first_tick_end,
        second_tick_end,
        label_position,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spatial_quantum_ties_zero_and_spelling_are_exact() {
        for (value, units, spelling) in [
            (-0.0, 0, "0"),
            (-0.5 / 1024.0, 0, "0"),
            (0.5 / 1024.0, 0, "0"),
            (1.5 / 1024.0, 2, "0.001953125"),
            (2.5 / 1024.0, 2, "0.001953125"),
            (-1.5 / 1024.0, -2, "-0.001953125"),
            (-1.0 / 1024.0, -1, "-0.0009765625"),
            (1.25, 1280, "1.25"),
        ] {
            let coordinate =
                CanonicalCoordinate::from_f64(value, CoordinatePrecision::CssQuantum, "test")
                    .unwrap();
            assert_eq!(coordinate.units(), units);
            assert_eq!(coordinate.to_string(), spelling);
        }
        for value in [f64::NAN, f64::INFINITY, f64::MAX] {
            assert!(
                CanonicalCoordinate::from_f64(value, CoordinatePrecision::CssQuantum, "test")
                    .is_err()
            );
        }
        // Exhaustively verify fast quantum length & writer across all 1024 fractions and extremes.
        let mut ibuf = itoa::Buffer::new();
        let mut buf = [0_u8; MAX_QUANTUM_BYTES];
        for units in (-1024_i64..=1024).chain([i64::MIN, i64::MAX, -10_240_001, 10_240_001]) {
            let mut pos = 0;
            write_quantum(units, &mut ibuf, &mut buf, &mut pos);
            let formatted = std::str::from_utf8(&buf[..pos]).unwrap();
            assert_eq!(pos, quantum_byte_len(units), "units={units} ({formatted})");
            assert_eq!(
                formatted,
                CanonicalCoordinate::from_quanta(units).to_string()
            );
        }
    }

    #[test]
    fn spatial_signed_range_and_bottom_up_overflow_are_checked() {
        let minimum = CanonicalCoordinate::from_f64(
            -9_007_199_254_740_992.0,
            CoordinatePrecision::CssQuantum,
            "test",
        )
        .unwrap();
        assert_eq!(minimum.units(), i64::MIN);
        assert!(minimum.inverted(1.0).is_err());
        assert!(CanonicalCoordinate::from_f64(
            9_007_199_254_740_992.0,
            CoordinatePrecision::CssQuantum,
            "test"
        )
        .is_err());
        let rect = canonical_clip(PixelRect::new(-0.25, 1.25, -2.5, 3.125)).unwrap();
        let native = CanonicalBox::from_bottom_up(rect, 100.0).unwrap();
        assert_eq!(native.x.to_string(), "-0.25");
        assert_eq!(native.y.to_string(), "96.875");
        assert_eq!(native.width.to_string(), "1.5");
        assert_eq!(native.height.to_string(), "5.625");
    }
}
