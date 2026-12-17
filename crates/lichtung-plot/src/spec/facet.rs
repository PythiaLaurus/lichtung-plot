//! Closed generic-facet layouts.

use std::sync::Arc;

mod members;
pub use members::FacetMarginMode;
pub(crate) use members::{Dimensions, Members};
mod variables;
pub use variables::{FacetDimension, FacetVars};

use crate::{
    data::{KeyValues, RawKey},
    layout::{FacetCell, FacetKey, FacetOrder},
    CategoryValues, Error,
};

/// Numeric-axis sharing policy for generic facet panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FacetScales {
    /// Share both numeric axes where applicable.
    #[default]
    Fixed,
    /// Resolve the x axis independently per panel.
    FreeX,
    /// Resolve the y axis independently per panel.
    FreeY,
    /// Resolve both axes independently per panel.
    Free,
}

impl FacetScales {
    pub(crate) const fn shared(self) -> [bool; 2] {
        [
            matches!(self, Self::Fixed | Self::FreeY),
            matches!(self, Self::Fixed | Self::FreeX),
        ]
    }
}

/// Primary tick display on a facet grid, independent of scientific sharing.
/// Outer means the bottommost occupied panel in a column for x, and the
/// leftmost occupied panel in a row for y.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FacetAxes {
    /// Draw ticks and labels on every panel.
    #[default]
    All,
    /// Draw ticks everywhere, but label only outer axes.
    OuterLabels,
    /// Draw both ticks and labels only on outer axes.
    Outer,
}

/// Layout policy for unobserved intersections of observed grid levels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FacetEmpty {
    /// Leave unobserved intersections vacant.
    #[default]
    Drop,
    /// Retain a panel and strip without observations, axes or a projection.
    Keep,
}

/// Track sizing for a row-partitioned plot, independent of axis sharing.
///
/// Span modes divide the available data tracks proportionally, subject to
/// measured minima. Each track uses its largest occupied window in scaled
/// coordinates. A dimension must have comparable axes across the partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FacetSpace {
    /// Preserve the standard content preferences and equal surplus allocation.
    #[default]
    Equal,
    /// Size columns by the visible x spans.
    ByXSpan,
    /// Size rows by the visible y spans.
    ByYSpan,
    /// Size columns by x spans and rows by y spans, independently.
    ByBoth,
}

impl FacetSpace {
    pub(crate) const fn columns(self) -> bool {
        matches!(self, Self::ByXSpan | Self::ByBoth)
    }

    pub(crate) const fn rows(self) -> bool {
        matches!(self, Self::ByYSpan | Self::ByBoth)
    }
}

/// One complete generic-facet layout and numeric-axis sharing policy.
///
/// A facet is either a row, a column, a row-by-column grid, or one wrapped
/// categorical dimension. Mixed grid and wrap layouts are not representable,
/// and numeric axes are fixed unless [`Self::scales`] selects otherwise.
#[derive(Debug, Clone)]
pub struct FacetSpec<R = CategoryValues, C = CategoryValues> {
    layout: Arc<FacetLayout<R, C>>,
    row_order: Option<Arc<FacetOrder>>,
    column_order: Option<Arc<FacetOrder>>,
    scales: FacetScales,
    space: FacetSpace,
    axes: FacetAxes,
    empty: FacetEmpty,
}

#[derive(Debug, Clone)]
enum FacetLayout<R, C> {
    Row(R),
    Column(C),
    Grid { row: R, column: C },
    Wrap { values: C, columns: usize },
}

fn has_facet_key(values: &CategoryValues, key: &RawKey) -> bool {
    match values.key_values() {
        KeyValues::Strings(values) => match key {
            RawKey::String(key) => values.levels().contains(key),
            _ => false,
        },
        KeyValues::Raw(values) => values.levels().contains(key),
    }
}

impl<R: FacetDimension, C: FacetDimension> FacetSpec<R, C> {
    fn new(layout: FacetLayout<R, C>) -> Self {
        Self {
            layout: Arc::new(layout),
            row_order: None,
            column_order: None,
            scales: FacetScales::Fixed,
            space: FacetSpace::Equal,
            axes: FacetAxes::All,
            empty: FacetEmpty::Drop,
        }
    }

    /// Display every original row key exactly once, in the requested order.
    pub fn row_order(
        mut self,
        keys: impl IntoIterator<Item = impl Into<FacetKey>>,
    ) -> crate::Result<Self> {
        self.row_order = Some(resolve_order("row_order", self.row_values(), keys)?);
        Ok(self)
    }

    /// Order all column keys, or all single keys before folding a wrapped grid.
    pub fn column_order(
        mut self,
        keys: impl IntoIterator<Item = impl Into<FacetKey>>,
    ) -> crate::Result<Self> {
        self.column_order = Some(resolve_order(
            "column_order",
            self.column_values().or_else(|| self.wrap_values()),
            keys,
        )?);
        Ok(self)
    }

    /// Explicit row order. None uses first occurrence.
    pub fn get_row_order(&self) -> Option<&[FacetKey]> {
        self.row_order.as_ref().map(|order| order.keys.as_slice())
    }

    /// Explicit column or wrap order. None uses first occurrence.
    pub fn get_column_order(&self) -> Option<&[FacetKey]> {
        self.column_order
            .as_ref()
            .map(|order| order.keys.as_slice())
    }

    pub(crate) fn into_orders(self) -> [Option<FacetOrder>; 2] {
        [self.row_order, self.column_order].map(|order| order.map(Arc::unwrap_or_clone))
    }

    /// Map first-observation dictionary codes to display ranks, without
    /// moving input rows or inventing unobserved intersections.
    pub(crate) fn display_ranks(&self) -> [Option<&[usize]>; 2] {
        [&self.row_order, &self.column_order]
            .map(|order| order.as_ref().map(|order| order.ranks.as_slice()))
    }

    /// Split the plot into a row-by-column grid.
    pub fn grid(row: R, column: C) -> Result<Self, Error> {
        variables::distinct_fields(row.fields().iter().chain(column.fields()))?;
        Ok(Self::new(FacetLayout::Grid { row, column }))
    }

    /// Retain or omit empty grid intersections. Wrap padding is never a panel.
    #[must_use]
    pub const fn empty(mut self, empty: FacetEmpty) -> Self {
        self.empty = empty;
        self
    }

    /// Policy for empty grid intersections, initially [`FacetEmpty::Drop`].
    pub const fn get_empty(&self) -> FacetEmpty {
        self.empty
    }

    /// Set track sizing without changing which axes share a domain.
    #[must_use]
    pub const fn space(mut self, space: FacetSpace) -> Self {
        self.space = space;
        self
    }

    /// Current track sizing policy, initially [`FacetSpace::Equal`].
    pub const fn get_space(&self) -> FacetSpace {
        self.space
    }

    /// Choose which primary tick marks and labels appear on inner panels.
    #[must_use]
    pub const fn axes(mut self, axes: FacetAxes) -> Self {
        self.axes = axes;
        self
    }

    /// Current primary tick display policy.
    pub const fn get_axes(&self) -> FacetAxes {
        self.axes
    }

    /// Configure whether facet panels share numeric axes.
    #[must_use]
    pub const fn scales(mut self, scales: FacetScales) -> Self {
        self.scales = scales;
        self
    }

    pub(crate) const fn scale_policy(&self) -> FacetScales {
        self.scales
    }

    pub(crate) fn row_values(&self) -> Option<&R> {
        match self.layout.as_ref() {
            FacetLayout::Row(values) | FacetLayout::Grid { row: values, .. } => Some(values),
            FacetLayout::Column(_) | FacetLayout::Wrap { .. } => None,
        }
    }

    pub(crate) fn column_values(&self) -> Option<&C> {
        match self.layout.as_ref() {
            FacetLayout::Column(values) | FacetLayout::Grid { column: values, .. } => Some(values),
            FacetLayout::Row(_) | FacetLayout::Wrap { .. } => None,
        }
    }

    pub(crate) fn wrap_values(&self) -> Option<&C> {
        match self.layout.as_ref() {
            FacetLayout::Wrap { values, .. } => Some(values),
            FacetLayout::Row(_) | FacetLayout::Column(_) | FacetLayout::Grid { .. } => None,
        }
    }

    pub(crate) fn wrap_columns(&self) -> Option<usize> {
        match self.layout.as_ref() {
            FacetLayout::Wrap { columns, .. } => Some(*columns),
            FacetLayout::Row(_) | FacetLayout::Column(_) | FacetLayout::Grid { .. } => None,
        }
    }
}

impl<R: FacetDimension> FacetSpec<R, CategoryValues> {
    /// Split the plot into rows by one side of categorical fields.
    #[must_use]
    pub fn row(values: R) -> Self {
        Self::new(FacetLayout::Row(values))
    }
}

impl<C: FacetDimension> FacetSpec<CategoryValues, C> {
    /// Split the plot into columns by one side of categorical fields.
    #[must_use]
    pub fn column(values: C) -> Self {
        Self::new(FacetLayout::Column(values))
    }

    /// Wrap one side of categorical fields into a positive number of columns.
    pub fn wrap(values: C, columns: usize) -> Result<Self, Error> {
        if columns == 0 {
            return Err(Error::Data(
                "facet wrap columns must be greater than zero".into(),
            ));
        }
        Ok(Self::new(FacetLayout::Wrap { values, columns }))
    }
}

impl FacetSpec {
    pub(crate) fn same_binding(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.layout, &other.layout)
    }

    /// A layout destination can exist without being a scientific source.
    pub(crate) fn contains_panel(&self, cell: &FacetCell) -> bool {
        match (&*self.layout, self.empty) {
            (FacetLayout::Grid { row, column }, FacetEmpty::Keep) => cell
                .raw_grid()
                .is_some_and(|(r, c)| has_facet_key(row, r) && has_facet_key(column, c)),
            _ => self.contains_cell(cell),
        }
    }

    /// Independent observations of a row and a column do not imply a populated cell.
    pub(crate) fn contains_cell(&self, cell: &FacetCell) -> bool {
        match self.layout.as_ref() {
            FacetLayout::Grid { row, column } => cell.raw_grid().is_some_and(|(r, c)| {
                (0..row.len().min(column.len())).any(|slot| {
                    row.key_at(slot).as_ref() == Some(r) && column.key_at(slot).as_ref() == Some(c)
                })
            }),
            FacetLayout::Column(values)
            | FacetLayout::Row(values)
            | FacetLayout::Wrap { values, .. } => cell
                .raw_single()
                .is_some_and(|key| has_facet_key(values, key)),
        }
    }

    /// Each occupied cell has an input slot carrying all its original keys.
    pub(crate) fn original_cell_at(&self, slot: usize) -> Option<FacetCell> {
        Some(match self.layout.as_ref() {
            FacetLayout::Grid { row, column } => {
                FacetCell::grid(row.key_at(slot)?, column.key_at(slot)?)
            }
            FacetLayout::Column(values)
            | FacetLayout::Row(values)
            | FacetLayout::Wrap { values, .. } => FacetCell::single(values.key_at(slot)?),
        })
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &CategoryValues> {
        [self.row_values(), self.column_values(), self.wrap_values()]
            .into_iter()
            .flatten()
    }
}

fn resolve_order(
    name: &str,
    values: Option<&impl FacetDimension>,
    keys: impl IntoIterator<Item = impl Into<FacetKey>>,
) -> crate::Result<Arc<FacetOrder>> {
    use crate::data::source::source_arc;
    let values = values.ok_or_else(|| {
        Error::Data(format!("{name} is not available for this facet layout").into())
    })?;
    let levels = match values.fields() {
        [values] => single_levels(values)?,
        fields => variables::nested_levels(fields)?,
    };
    if levels.is_empty() {
        return Err(Error::Data(
            format!("{name} requires observed facet keys").into(),
        ));
    }
    source_arc(FacetOrder::resolve(
        name,
        levels.iter(),
        keys.into_iter().map(|key| Ok(key.into())),
    )?)
}

fn single_levels(values: &CategoryValues) -> crate::Result<Vec<FacetKey>> {
    use crate::data::source::{collect_source, copy_source_string};
    // with_key_values checks a bijection. Both dictionaries therefore have
    // the same first-observation ordinals, even for a non-string projection.
    let levels = match values.key_values() {
        KeyValues::Strings(v) => collect_source(
            v.levels()
                .iter()
                .map(|s| copy_source_string(s).map(FacetKey::raw)),
        )?,
        KeyValues::Raw(v) => {
            collect_source(v.levels().iter().map(|key| Ok(FacetKey::raw(key.clone()))))?
        }
    };
    Ok(levels)
}
