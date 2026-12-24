//! Exact, owned integers and nullable integer columns.

use std::{cmp::Ordering, sync::Arc};

use crate::{Error, Result};

/// An arbitrary-precision integer with canonical sign and big-endian magnitude.
/// Scientific counts and externally supplied integer keys never pass through f64.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExactInteger {
    negative: bool,
    magnitude: Arc<[u8]>,
}

impl ExactInteger {
    /// Construct from a sign and unsigned big-endian magnitude. Leading zeros
    /// are removed and zero always has a nonnegative sign.
    pub fn from_parts(negative: bool, magnitude_be: &[u8]) -> Result<Self> {
        let first = magnitude_be
            .iter()
            .position(|&byte| byte != 0)
            .unwrap_or(magnitude_be.len());
        let bytes = &magnitude_be[first..];
        let mut magnitude = Vec::new();
        magnitude
            .try_reserve_exact(bytes.len())
            .map_err(|error| Error::Data(format!("integer magnitude storage: {error}").into()))?;
        magnitude.extend_from_slice(bytes);
        Ok(Self {
            negative: negative && !magnitude.is_empty(),
            magnitude: magnitude.into(),
        })
    }

    /// Whether the represented integer is negative.
    pub const fn is_negative(&self) -> bool {
        self.negative
    }

    /// The canonical unsigned magnitude. Zero is the empty magnitude.
    pub fn magnitude_be(&self) -> &[u8] {
        &self.magnitude
    }

    pub(crate) fn to_bigint(&self) -> num_bigint::BigInt {
        use num_bigint::{BigInt, Sign};
        let sign = if self.negative {
            Sign::Minus
        } else {
            Sign::Plus
        };
        BigInt::from_bytes_be(sign, self.magnitude_be())
    }

    fn magnitude_u128(&self) -> Option<u128> {
        let mut bytes = [0; 16];
        let offset = bytes.len().checked_sub(self.magnitude.len())?;
        bytes[offset..].copy_from_slice(&self.magnitude);
        Some(u128::from_be_bytes(bytes))
    }

    /// Read the exact unsigned value when it fits.
    pub fn to_u128(&self) -> Option<u128> {
        if self.negative {
            None
        } else {
            self.magnitude_u128()
        }
    }

    /// Read the exact signed value when it fits.
    pub fn to_i128(&self) -> Option<i128> {
        let magnitude = self.magnitude_u128()?;
        if self.negative {
            if magnitude == i128::MIN.unsigned_abs() {
                Some(i128::MIN)
            } else {
                i128::try_from(magnitude).ok().map(|value| -value)
            }
        } else {
            i128::try_from(magnitude).ok()
        }
    }

    /// Read the exact nonnegative index when it fits the host index type.
    pub fn to_usize(&self) -> Option<usize> {
        usize::try_from(self.to_u128()?).ok()
    }

    fn bounded(negative: bool, bytes: [u8; 16]) -> Self {
        let first = bytes
            .iter()
            .position(|&byte| byte != 0)
            .unwrap_or(bytes.len());
        Self {
            negative: negative && first != bytes.len(),
            magnitude: Arc::from(&bytes[first..]),
        }
    }
}

impl From<u128> for ExactInteger {
    fn from(value: u128) -> Self {
        Self::bounded(false, value.to_be_bytes())
    }
}

impl From<i128> for ExactInteger {
    fn from(value: i128) -> Self {
        Self::bounded(value < 0, value.unsigned_abs().to_be_bytes())
    }
}

macro_rules! integer_from {
    ($large:ty; $($ty:ty),+) => {$(
        impl From<$ty> for ExactInteger {
            fn from(value: $ty) -> Self { Self::from(<$large>::from(value)) }
        }
    )+};
}
integer_from!(i128; i8, i16, i32, i64);
integer_from!(u128; u8, u16, u32, u64);
impl From<usize> for ExactInteger {
    fn from(value: usize) -> Self {
        Self::from(value as u128)
    }
}
impl From<isize> for ExactInteger {
    fn from(value: isize) -> Self {
        Self::from(value as i128)
    }
}

impl Ord for ExactInteger {
    fn cmp(&self, other: &Self) -> Ordering {
        let magnitude = || {
            self.magnitude
                .len()
                .cmp(&other.magnitude.len())
                .then_with(|| self.magnitude.cmp(&other.magnitude))
        };
        match (self.negative, other.negative) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (true, true) => magnitude().reverse(),
            (false, false) => magnitude(),
        }
    }
}
impl PartialOrd for ExactInteger {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// An owned named nullable column of exact integers.
#[derive(Debug, Clone)]
pub struct IntegerValues {
    name: Arc<str>,
    field: Option<Arc<super::RawKey>>,
    values: Arc<[Option<ExactInteger>]>,
    source: super::binding::VectorSource,
}

impl IntegerValues {
    /// Capture a complete integer column.
    pub fn new(
        name: impl Into<String>,
        values: impl IntoIterator<Item = ExactInteger>,
    ) -> Result<Self> {
        Self::nullable(name, values.into_iter().map(Some))
    }

    /// Capture an integer column with missing entries independent of value.
    pub fn nullable(
        name: impl Into<String>,
        values: impl IntoIterator<Item = Option<ExactInteger>>,
    ) -> Result<Self> {
        let values = super::source::collect_source(values.into_iter().map(Ok))?;
        Ok(Self {
            name: Arc::from(name.into()),
            field: None,
            source: super::binding::VectorSource::direct_nullable(
                values.len(),
                values.iter().any(Option::is_none),
            ),
            values: values.into(),
        })
    }

    pub(crate) fn select(&self, indices: &[usize]) -> Result<Self> {
        let values = super::source::collect_source(indices.iter().map(|&i| {
            self.values.get(i).cloned().ok_or_else(|| {
                crate::Error::Data(format!("integer selection index {i} out of bounds").into())
            })
        }))?;
        Ok(Self {
            values: values.into(),
            source: self.source.select(indices)?,
            ..self.clone()
        })
    }

    pub(super) fn project(&self, indices: &[usize], panel: &Arc<super::PanelRows>) -> Result<Self> {
        let mut result = self.select(indices)?;
        result.source.bind_panel(panel);
        Ok(result)
    }

    pub(crate) fn with_source(self, source: super::DataSourceInfo) -> Result<Self> {
        self.with_repeated_source(source, 1)
    }

    fn with_repeated_source(
        mut self,
        source: super::DataSourceInfo,
        copies: usize,
    ) -> Result<Self> {
        self.source = super::VectorSource::repeated(source, copies, self.len())?
            .with_original_validity(self.len(), self.values.iter().any(Option::is_none), |i| {
                self.values[i].is_some()
            })?;
        Ok(self)
    }

    pub(crate) fn with_field_key(mut self, key: super::RawKey) -> Self {
        self.field = Some(Arc::new(key));
        self
    }

    pub(crate) fn field_key(&self) -> Option<&super::RawKey> {
        self.field.as_deref()
    }

    /// Original captured source.
    #[doc(hidden)]
    pub fn get_source(&self) -> &super::DataSourceInfo {
        self.source.info()
    }

    pub(crate) fn vector_source(&self) -> &super::binding::VectorSource {
        &self.source
    }

    /// The semantic column name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The number of original slots.
    pub fn len(&self) -> usize {
        self.values.len()
    }
    /// Whether the column has no slots.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    /// Read one slot, retaining the distinction between missing and out of bounds.
    pub fn get(&self, index: usize) -> Option<Option<&ExactInteger>> {
        self.values.get(index).map(Option::as_ref)
    }
    /// Iterate the original integer slots.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<&ExactInteger>> + '_ {
        self.values.iter().map(Option::as_ref)
    }
    /// Query the actual validity of one slot.
    pub fn is_valid(&self, index: usize) -> Option<bool> {
        self.values.get(index).map(Option::is_some)
    }
    /// Original aligned observation slot, independent of column expansion.
    /// Returns None for an unprojected column or out-of-bounds index.
    #[must_use]
    pub fn row_slot(&self, index: usize) -> Option<usize> {
        self.source.panel()?.slots.get(index).copied()
    }
    /// Original source-row relation for an actual logical slot.
    #[doc(hidden)]
    pub fn source_slot(&self, index: usize) -> Option<usize> {
        (index < self.len()).then(|| self.source.slot(index))
    }
}

impl PartialEq for IntegerValues {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.values == other.values
    }
}
impl Eq for IntegerValues {}

impl crate::values::ProjectedValue for IntegerValues {
    fn gather(&self, rows: &Arc<super::PanelRows>) -> Result<Self> {
        self.project(&rows.slots, rows)
    }

    fn projected(
        mut self,
        source: &super::VectorSource,
        (key, name): (super::RawKey, String),
    ) -> Result<Self> {
        self.source = source.clone();
        self.name = name.into();
        Ok(self.with_field_key(key))
    }
}

impl super::CapturedValue for IntegerValues {
    fn len(&self) -> usize {
        self.len()
    }

    fn row_scoped(mut self) -> Self {
        self.source.mark_rows();
        self
    }

    fn retain(
        self,
        source: super::DataSourceInfo,
        copies: usize,
        field: Option<(super::RawKey, String)>,
    ) -> Result<Self> {
        let value = self.with_repeated_source(source, copies)?;
        Ok(if let Some((key, _)) = field {
            value.with_field_key(key)
        } else {
            value
        })
    }

    fn repeat_rows(mut self, copies: usize) -> Result<Self> {
        if copies == 1 {
            return Ok(self.row_scoped());
        }
        let source = self.source.info().clone();
        self.values = super::binding::repeat_source_values(&self.values, copies)?;
        self.with_repeated_source(source, copies)
    }
}
