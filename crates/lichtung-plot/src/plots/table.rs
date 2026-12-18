//! Native table declarations. Header coordinates never enter the body domain.

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    canvas::TrackDeclarations,
    data::{DataSourceInfo, ExactInteger},
    layout::Insets,
    Error, Result, Text,
};

/// A table scalar. An absent cell is a topology hole, not `Missing`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum CellValue {
    /// Present cell with no valid value.
    Missing,
    /// Literal text, including an empty string.
    Text(String),
    /// A boolean, independent of the numbers zero and one.
    Boolean(bool),
    /// Signed or unsigned integer, without a binary64 conversion.
    Integer(ExactInteger),
    /// Binary floating point, including present NaN and infinities.
    Float(f64),
}

impl CellValue {
    fn default_text(&self) -> String {
        match self {
            Self::Missing => String::new(),
            Self::Text(text) => text.clone(),
            Self::Boolean(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Integer(value) => {
                use num_bigint::{BigInt, Sign};
                let sign = if value.is_negative() {
                    Sign::Minus
                } else {
                    Sign::Plus
                };
                BigInt::from_bytes_be(sign, value.magnitude_be()).to_string()
            }
        }
    }
}

macro_rules! from_scalar {
    ($variant:ident: $($ty:ty),+) => {$(
        impl From<$ty> for CellValue {
            fn from(value: $ty) -> Self { Self::$variant(value.into()) }
        }
    )+};
}
from_scalar!(Integer: ExactInteger, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);
from_scalar!(Boolean: bool);
from_scalar!(Text: &str, String);
from_scalar!(Float: f32, f64);

impl<T: Into<CellValue>> From<Option<T>> for CellValue {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Missing, Into::into)
    }
}

/// An independent snapshot of a table cell. The scalar's source travels
/// with it; a change to its presentation does not create a new observation.
#[derive(Debug, Clone)]
pub struct Cell {
    value: CellValue,
    source: DataSourceInfo,
    display: Option<Text>,
    pub(crate) span: [usize; 2],
    padding: Option<Insets>,
}

impl<T: Into<CellValue>> From<T> for Cell {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl Cell {
    /// Capture a direct scalar.
    pub fn new(value: impl Into<CellValue>) -> Self {
        Self {
            value: value.into(),
            source: DataSourceInfo::direct(vec![]),
            display: None,
            span: [1, 1],
            padding: None,
        }
    }

    /// A real missing observation, blank unless given display text.
    pub fn missing() -> Self {
        Self::new(CellValue::Missing)
    }

    /// The original scalar, independent of its presentation.
    pub fn value(&self) -> &CellValue {
        &self.value
    }

    /// The value's source, independent of the destination cell address.
    pub fn source(&self) -> &DataSourceInfo {
        &self.source
    }

    /// Supply a new scalar while retaining the presentation and footprint.
    #[must_use]
    pub fn with_value(self, value: impl Into<CellValue>) -> Self {
        Self {
            value: value.into(),
            source: DataSourceInfo::direct(vec![]),
            ..self
        }
    }

    /// Override displayed text without changing the underlying value.
    #[must_use]
    pub fn display(mut self, text: impl Into<Text>) -> Self {
        self.display = Some(text.into());
        self
    }

    /// Explicit display override, if any.
    pub fn get_display(&self) -> Option<&Text> {
        self.display.as_ref()
    }

    /// Display text in isolation, before any column-level formatting.
    pub fn display_text(&self) -> Text {
        self.display
            .clone()
            .unwrap_or_else(|| Text::new(self.value.default_text()))
    }

    /// Set the positive row and column spans starting at this anchor.
    pub fn span(mut self, rows: usize, columns: usize) -> Result<Self> {
        if rows == 0 || columns == 0 {
            return Err(Error::Data("table cell spans must be positive".into()));
        }
        self.span = [rows, columns];
        Ok(self)
    }

    /// Row and column extent, including the anchor.
    pub const fn get_span(&self) -> (usize, usize) {
        (self.span[0], self.span[1])
    }

    /// Physical insets in CSS pixels or local font em.
    #[must_use]
    pub fn padding(mut self, padding: Insets) -> Self {
        self.padding = Some(padding);
        self
    }

    /// The explicit insets, if supplied.
    pub fn get_padding(&self) -> Option<&Insets> {
        self.padding.as_ref()
    }
}

type Position = (usize, usize);

/// Storage scales with the anchors, never with the area covered by spans.
/// The span index contains geometry only; there is one owner of each value.
#[derive(Debug, Clone, Default)]
pub(crate) struct Cells {
    pub(crate) anchors: BTreeMap<Position, Cell>,
    spans: BTreeMap<Position, [usize; 2]>,
}

impl Cells {
    fn covering(&self, (row, column): Position) -> Option<Position> {
        self.spans
            .range(..=(row, column))
            .find_map(|(&(r, c), &[h, w])| {
                (row < r + h && c <= column && column < c + w).then_some((r, c))
            })
    }

    pub(crate) fn get(&self, at: Position, owner: &str) -> Result<Cell> {
        if let Some(value) = self.anchors.get(&at) {
            return Ok(value.clone());
        }
        if let Some(anchor) = self.covering(at) {
            return Err(Error::Data(
                format!("{owner} {at:?} is covered by anchor {anchor:?}").into(),
            ));
        }
        Err(Error::Data(format!("{owner} {at:?} has no cell").into()))
    }

    pub(crate) fn set(
        &mut self,
        at: Position,
        cell: Cell,
        shape: Position,
        owner: &str,
    ) -> Result<()> {
        let (row, column) = at;
        let [height, width] = cell.span;
        if height > shape.0.saturating_sub(row) || width > shape.1.saturating_sub(column) {
            return Err(Error::Data(
                format!("{owner} {at:?} span {height}x{width} exceeds shape {shape:?}").into(),
            ));
        }
        if let Some(padding) = cell.get_padding() {
            padding.validate_em_px()?;
        }
        let end = (row + height, column + width);
        let collision = if cell.span == [1, 1] {
            self.covering(at).filter(|&other| other != at)
        } else {
            // A crossing span may start outside the proposed rectangle.
            self.spans
                .iter()
                .find_map(|(&other @ (r, c), &[h, w])| {
                    (at != other && row < r + h && r < end.0 && column < c + w && c < end.1)
                        .then_some(other)
                })
                .or_else(|| {
                    self.anchors.range(at..(end.0, 0)).find_map(|(&other, _)| {
                        (other != at && (column..end.1).contains(&other.1)).then_some(other)
                    })
                })
        };
        if let Some(other) = collision {
            return Err(Error::Data(
                format!("{owner} {at:?} overlaps anchor {other:?}").into(),
            ));
        }
        if cell.span == [1, 1] {
            self.spans.remove(&at);
        } else {
            self.spans.insert(at, cell.span);
        }
        self.anchors.insert(at, cell);
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TableData {
    pub(crate) shape: Position,
    pub(crate) body: Arc<Cells>,
    pub(crate) row_headers: Arc<Cells>,
    pub(crate) column_headers: Arc<Cells>,
    pub(crate) rows: TrackDeclarations,
    pub(crate) columns: TrackDeclarations,
    pub(crate) formats: std::collections::HashMap<crate::data::RawKey, Arc<crate::NumericFormat>>,
}

impl TableData {
    pub(crate) fn column_key(&self, slot: usize) -> crate::data::RawKey {
        debug_assert!(slot < self.shape.1);
        slot.into()
    }

    pub(crate) fn column_slot(&self, key: &crate::data::RawKey) -> Result<usize> {
        if let crate::data::RawKey::Integer(index) = key {
            if let Some(slot) = index.to_usize().filter(|&slot| slot < self.shape.1) {
                return Ok(slot);
            }
        }
        Err(Error::Data(format!("table_value owner {key:?} is not an original column key; use table_value_format with a zero-based integer in 0..{}", self.shape.1).into()))
    }

    pub(crate) fn empty(rows: usize, columns: usize) -> Result<Self> {
        if rows == 0 || columns == 0 {
            return Err(Error::Data(
                "table requires positive row and column counts".into(),
            ));
        }
        Ok(Self {
            shape: (rows, columns),
            body: Arc::default(),
            row_headers: Arc::default(),
            column_headers: Arc::default(),
            rows: TrackDeclarations::default(),
            columns: TrackDeclarations::default(),
            formats: std::collections::HashMap::new(),
        })
    }
}
