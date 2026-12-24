//! Independent cell inputs retain their own key domain and a separate
//! projection onto the original observations of the consuming plot.
use super::{
    AxisValues, DataComponentInfo, DataPayload, DurationValues, GroupKeys, RawKeyValues, TextValues,
};
use crate::{AnnotationValues, BooleanValues, CategoryValues, Error, NumericValues, Result};
use std::{collections::HashMap, sync::Arc};

/// Original value column of an independently keyed cell table.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CellValueData {
    /// Nullable measurements, including the original physical unit.
    Numeric(NumericValues),
    /// Literal text with independent validity.
    Text(TextValues),
    /// Boolean flags.
    Boolean(BooleanValues),
    /// Original coordinates.
    Axis(AxisValues),
    /// Exact elapsed durations.
    Duration(DurationValues),
}

macro_rules! cell_column {
    ($($type:ty => $kind:ident),+) => {$(
        impl From<$type> for CellValueData {
            fn from(values: $type) -> Self { Self::$kind(values) }
        }
    )+};
}
cell_column!(NumericValues => Numeric, TextValues => Text, BooleanValues => Boolean, AxisValues => Axis, DurationValues => Duration);

impl PartialEq for CellValueData {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a == b,
            (Self::Text(a), Self::Text(b)) => {
                a.name() == b.name() && a.len() == b.len() && a.get_source() == b.get_source()
            }
            (Self::Boolean(a), Self::Boolean(b)) => a == b,
            (Self::Axis(a), Self::Axis(b)) => a == b,
            (Self::Duration(a), Self::Duration(b)) => a == b,
            _ => false,
        }
    }
}

impl CellValueData {
    pub(crate) fn payload(&self) -> DataPayload {
        match self {
            Self::Numeric(v) => DataPayload::Numeric(v.clone()),
            Self::Text(v) => DataPayload::TextValues(v.clone()),
            Self::Boolean(v) => DataPayload::Boolean(v.clone()),
            Self::Axis(v) => DataPayload::Axis(v.clone()),
            Self::Duration(v) => DataPayload::Duration(v.clone()),
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Numeric(v) => v.name(),
            Self::Text(v) => v.name(),
            Self::Boolean(v) => v.name(),
            Self::Axis(v) => v.name(),
            Self::Duration(v) => v.name(),
        }
    }
}

/// An immutable auxiliary table. Key order follows its authored dimensions.
#[derive(Debug, Clone)]
pub struct CellValues(Arc<Keyed>);

impl PartialEq for CellValues {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || self.0.keys == other.0.keys && self.0.values == other.0.values
    }
}

#[derive(Debug)]
struct Keyed {
    keys: GroupKeys,
    values: CellValueData,
    members: RawKeyValues,
    components: Vec<DataComponentInfo>,
}

impl CellValues {
    /// Capture one value per distinct complete key. Matching against a plot
    /// uses the native keys, before display names and category order.
    pub fn keyed(keys: GroupKeys, values: impl Into<CellValueData>) -> Result<Self> {
        let values = values.into();
        let length = match &values {
            CellValueData::Numeric(v) => v.len(),
            CellValueData::Text(v) => v.len(),
            CellValueData::Boolean(v) => v.len(),
            CellValueData::Axis(v) => v.len(),
            CellValueData::Duration(v) => v.len(),
        };
        if length != keys.len() {
            return Err(Error::Data(
                format!("cell table has {} keys but {length} values", keys.len()).into(),
            ));
        }
        let members = keys.member_keys()?;
        let mut seen = std::collections::HashSet::new();
        seen.try_reserve(length)
            .map_err(|_| Error::Data("cell key allocation failed".into()))?;
        for (row, key) in keys.keys().iter().enumerate() {
            crate::operation::check()?;
            if !seen.insert(key) {
                return Err(Error::Data(
                    format!("duplicate cell key {:?} at auxiliary row {row}", key.keys()).into(),
                ));
            }
        }
        let mut components = keys.components()?;
        components.push(match &values {
            CellValueData::Text(text) => DataComponentInfo::text_values(text),
            _ => DataComponentInfo::captured("values", &values.payload())?,
        });
        Ok(Self(super::source::source_arc(Keyed {
            keys,
            values,
            members,
            components,
        })?))
    }

    /// The ordered native key columns in the auxiliary table.
    pub fn keys(&self) -> &GroupKeys {
        &self.0.keys
    }

    /// The captured values in auxiliary source order.
    pub fn values(&self) -> &CellValueData {
        &self.0.values
    }

    pub(crate) fn members(&self) -> &RawKeyValues {
        &self.0.members
    }

    /// Actual independent value table branch.
    pub fn get_keyed(&self) -> Option<(&GroupKeys, &CellValueData)> {
        Some((&self.0.keys, &self.0.values))
    }
    pub(crate) fn components(&self) -> &[DataComponentInfo] {
        &self.0.components
    }

    fn projection(&self, x: &CategoryValues, y: &CategoryValues, role: &str) -> Result<Vec<usize>> {
        if self.keys().columns().len() != 2 || x.len() != y.len() {
            return Err(Error::Data(
                format!("heatmap: {role} requires two ordered keys (row, column) and aligned axes")
                    .into(),
            ));
        }
        let mut lookup = HashMap::new();
        lookup
            .try_reserve(self.keys().len())
            .map_err(|_| Error::Data("cell lookup allocation failed".into()))?;
        for (row, key) in self.keys().keys().iter().enumerate() {
            crate::operation::check()?;
            lookup.insert(key.keys(), row);
        }
        let slots = super::source::collect_source((0..x.len()).map(|slot| {
            let (row, column) = y.key_at(slot).zip(x.key_at(slot)).ok_or_else(|| {
                Error::Data(format!("heatmap: missing {role} key at original slot {slot}").into())
            })?;
            let key = [row, column];
            lookup.remove(key.as_slice()).ok_or_else(|| {
                Error::Data(
                    format!(
                        "heatmap: {role} missing or repeated key {key:?} at original slot {slot}"
                    )
                    .into(),
                )
            })
        }))?;
        if let Some((key, row)) = lookup.into_iter().min_by_key(|(_, row)| *row) {
            return Err(Error::Data(
                format!("heatmap: {role} extra key {key:?} at auxiliary row {row}").into(),
            ));
        }
        Ok(slots)
    }
}

/// Input to a heatmap channel: an aligned vector, an independent keyed table,
/// or `None` to remove the binding.
#[derive(Debug, Clone)]
pub enum CellInput<T> {
    /// Original observation order.
    Aligned(Option<T>),
    /// Independent domain, matched by key.
    Keyed(CellValues),
}

impl<T> From<Option<T>> for CellInput<T> {
    fn from(values: Option<T>) -> Self {
        Self::Aligned(values)
    }
}

impl<T> From<CellValues> for CellInput<T> {
    fn from(values: CellValues) -> Self {
        Self::Keyed(values)
    }
}

impl From<BooleanValues> for CellInput<BooleanValues> {
    fn from(values: BooleanValues) -> Self {
        Self::Aligned(Some(values))
    }
}

impl From<AnnotationValues> for CellInput<AnnotationValues> {
    fn from(values: AnnotationValues) -> Self {
        Self::Aligned(Some(values))
    }
}

impl From<NumericValues> for CellInput<AnnotationValues> {
    fn from(values: NumericValues) -> Self {
        Self::from(AnnotationValues::Numeric(values))
    }
}

impl From<TextValues> for CellInput<AnnotationValues> {
    fn from(values: TextValues) -> Self {
        Self::from(AnnotationValues::Text(values))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CellBinding<T> {
    pub(crate) aligned: T,
    pub(crate) source: Option<CellValues>,
}

impl<T> CellInput<T> {
    pub(crate) fn bind(
        self,
        input: &crate::input::PlotInput,
        role: &str,
        select: impl FnOnce(&CellValueData, &[usize]) -> Result<T>,
    ) -> Result<Option<CellBinding<T>>> {
        match self {
            Self::Aligned(values) => Ok(values.map(|aligned| CellBinding {
                aligned,
                source: None,
            })),
            Self::Keyed(source) => {
                let crate::input::PlotInput::Heatmap { x, y, .. } = input else {
                    return Err(Error::Data(format!("{role} requires a heatmap").into()));
                };
                let slots = source.projection(x, y, role)?;
                let aligned = select(source.values(), &slots)?;
                Ok(Some(CellBinding {
                    aligned,
                    source: Some(source),
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{GroupDimensionRef, RawKey};

    #[test]
    fn cell_projection_preserves_key_types_and_requires_one_value_per_pair() {
        let integer = (1_u64 << 53) + 1;
        let row = RawKey::from(integer);
        let other = RawKey::from(integer + 1);
        let columns = |values: Vec<RawKey>| RawKeyValues::new("column", values).unwrap();
        let x = columns(vec![row.clone(), other.clone()])
            .to_categories()
            .unwrap();
        let y = CategoryValues::new("row", ["a", "a"]).unwrap();
        let table = |keys: Vec<RawKey>| {
            let len = keys.len();
            let keys = GroupKeys::new(
                vec![
                    GroupDimensionRef::Named("row".into()),
                    GroupDimensionRef::Named("column".into()),
                ],
                vec![
                    AxisValues::Category(CategoryValues::new(
                        "row",
                        std::iter::repeat_n("a", len),
                    )?),
                    AxisValues::Keys(columns(keys)),
                ],
            )?;
            CellValues::keyed(
                keys,
                BooleanValues::new("hide", std::iter::repeat_n(false, len)),
            )
        };
        let original = table(vec![other.clone(), row.clone()]).unwrap();
        assert_eq!(original.projection(&x, &y, "mask").unwrap(), [1, 0]);
        assert!(table(vec![row.clone(), row.clone()]).is_err());
        let as_text = table(vec![RawKey::from(integer.to_string()), other.clone()]).unwrap();
        assert!(as_text.projection(&x, &y, "mask").is_err());
        let extra = table(vec![row, other, RawKey::from("absent")]).unwrap();
        assert!(extra.projection(&x, &y, "mask").is_err());
    }
}
