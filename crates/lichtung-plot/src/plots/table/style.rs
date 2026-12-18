//! Style declarations are independent of values. A row or column declaration
//! retains its original address even when the header is later replaced.

use super::{Cell, TableData};
use crate::{
    data::{MemberAddress, SourceRows},
    layout::Insets,
    style::{Paint, Stroke, StyleOverride},
    text::TextAlignment,
    theme::TextTheme,
    Error, Result,
};
use std::{collections::BTreeMap, sync::Arc};

/// One physical edge of a table cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellSide {
    /// Upper edge.
    Top,
    /// Right edge.
    Right,
    /// Lower edge.
    Bottom,
    /// Left edge.
    Left,
}

/// Partial cell appearance, shared by table, column, row and cell declarations.
/// Omitted properties inherit independently. An explicit style or alignment
/// on the displayed `Text` belongs to the text itself and takes precedence.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellStyle {
    text: Option<TextTheme>,
    alignment: Option<TextAlignment>,
    padding: Option<Insets>,
    fill: StyleOverride<Paint>,
    edges: Option<Arc<[StyleOverride<Stroke>; 4]>>,
}

impl CellStyle {
    /// Inherit every property.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the complete local typography, also used to resolve em padding.
    #[must_use]
    pub fn text_style(mut self, style: TextTheme) -> Self {
        self.text = Some(style);
        self
    }

    /// Explicit typography, before inheritance.
    pub fn get_text_style(&self) -> Option<&TextTheme> {
        self.text.as_ref()
    }

    /// Physical horizontal alignment in the cell's content box.
    #[must_use]
    pub fn alignment(mut self, alignment: TextAlignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// Explicit horizontal alignment, before inheritance.
    pub const fn get_alignment(&self) -> Option<TextAlignment> {
        self.alignment
    }

    /// Four physical distances in em or CSS pixels.
    #[must_use]
    pub fn padding(mut self, padding: Insets) -> Self {
        self.padding = Some(padding);
        self
    }

    /// Explicit padding, before inheritance.
    pub fn get_padding(&self) -> Option<&Insets> {
        self.padding.as_ref()
    }

    /// Replace, disable or inherit the fill of the entire occupied cell.
    #[must_use]
    pub fn fill(mut self, paint: impl Into<StyleOverride<Paint>>) -> Self {
        self.fill = paint.into();
        self
    }

    /// Local fill, including explicit disablement.
    pub fn get_fill(&self) -> &StyleOverride<Paint> {
        &self.fill
    }

    /// Declare all four edge strokes at once.
    #[must_use]
    pub fn border(mut self, stroke: impl Into<StyleOverride<Stroke>>) -> Self {
        let stroke = stroke.into();
        self.edges = Some(Arc::new(std::array::from_fn(|_| stroke.clone())));
        self
    }

    /// Replace, disable or inherit just one physical edge.
    #[must_use]
    pub fn edge(mut self, side: CellSide, stroke: impl Into<StyleOverride<Stroke>>) -> Self {
        Arc::make_mut(self.edges.get_or_insert_with(Arc::default))[side as usize] = stroke.into();
        self
    }

    /// Local edge stroke, before inheritance or shared-edge selection.
    pub fn get_edge(&self, side: CellSide) -> &StyleOverride<Stroke> {
        self.edges
            .as_ref()
            .map_or(&StyleOverride::Inherited, |edges| &edges[side as usize])
    }

    pub(crate) fn validate(&self) -> Result<()> {
        use crate::orchestrator::elements_draw::{paint_is_local_only, stroke_is_local_only};
        if matches!(&self.fill,StyleOverride::Set(p) if p.has_custom_callback()||!paint_is_local_only(p))
          || self.edges.as_deref().is_some_and(|edges|edges.iter().any(|s|matches!(s,StyleOverride::Set(s) if s.has_custom_callback()||!stroke_is_local_only(s)))) {
            return Err(Error::Data("table paints require callback-free local coordinates or an object bounding box".into()));
        }
        if let Some(padding) = &self.padding {
            padding.validate_em_px()?;
        }
        Ok(())
    }
}

impl Cell {
    /// Replace the cell's complete local style, preserving data and display.
    #[must_use]
    pub fn style(mut self, style: CellStyle) -> Self {
        self.style = Some(Arc::new(style));
        self
    }

    /// Remove the cell's local style declaration while retaining the value,
    /// value source, display, span and edit identity.
    #[must_use]
    pub fn clear_style(mut self) -> Self {
        self.style = None;
        self
    }

    /// Local declaration, before inheritance from the receiving table.
    pub fn get_style(&self) -> Option<&CellStyle> {
        self.style.as_deref()
    }

    /// Set only the padding of this cell's local style.
    #[must_use]
    pub fn padding(mut self, padding: Insets) -> Self {
        Arc::make_mut(self.style.get_or_insert_with(Arc::default)).padding = Some(padding);
        self
    }

    // Value, fill and text edits must not reorder existing border declarations.
    pub(super) fn same_edges(&self, other: &Self) -> bool {
        let edges = |cell: &Self| cell.get_style().and_then(|style| style.edges.clone());
        edges(self) == edges(other)
    }

    /// Explicit cell padding.
    pub fn get_padding(&self) -> Option<&Insets> {
        self.get_style()?.get_padding()
    }
}

#[derive(Debug, Clone)]
struct Rule {
    order: u64,
    address: MemberAddress,
    style: Arc<CellStyle>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Styles {
    clock: u64,
    table: Option<Arc<CellStyle>>,
    rows: Arc<BTreeMap<usize, Rule>>,
    columns: Arc<BTreeMap<usize, Rule>>,
}

impl Styles {
    fn next_order(&mut self) -> Result<u64> {
        self.clock = self
            .clock
            .checked_add(1)
            .ok_or_else(|| Error::Data("table declaration order overflow".into()))?;
        Ok(self.clock)
    }

    pub(crate) fn stamp(&mut self, cell: Cell) -> Result<Cell> {
        self.stamp_at(cell, None)
    }

    // Headers and body anchors share the cell priority level but are
    // reconstructed from separate lists. Keep their relative edge order.
    pub(crate) fn stamp_at(&mut self, mut cell: Cell, order: Option<u64>) -> Result<Cell> {
        if let Some(order) = order {
            self.clock = self.clock.max(order);
            cell.style_order = order;
            return Ok(cell);
        }
        if cell.get_style().is_some_and(|s| s.edges.is_some()) {
            cell.style_order = self.next_order()?;
        }
        Ok(cell)
    }

    pub(crate) fn orders(
        &self,
        cell: Option<&Cell>,
        row: Option<usize>,
        column: Option<usize>,
    ) -> [u64; 4] {
        [
            cell.map_or(0, |c| c.style_order),
            row.and_then(|r| self.rows.get(&r)).map_or(0, |r| r.order),
            column
                .and_then(|c| self.columns.get(&c))
                .map_or(0, |c| c.order),
            0,
        ]
    }

    pub(crate) fn ordered(&self, rows: bool) -> Vec<(&MemberAddress, &CellStyle)> {
        let mut rules = if rows { &self.rows } else { &self.columns }
            .values()
            .collect::<Vec<_>>();
        rules.sort_by_key(|r| r.order);
        rules
            .into_iter()
            .map(|r| (&r.address, r.style.as_ref()))
            .collect()
    }

    pub(crate) fn table(&self) -> Option<&CellStyle> {
        self.table.as_deref()
    }
    pub(crate) fn row(&self, slot: usize) -> Option<&CellStyle> {
        self.rows.get(&slot).map(|r| r.style.as_ref())
    }
    pub(crate) fn column(&self, slot: usize) -> Option<&CellStyle> {
        self.columns.get(&slot).map(|r| r.style.as_ref())
    }

    pub(crate) fn set_table(&mut self, style: CellStyle) -> Result<()> {
        style.validate()?;
        self.table = Some(Arc::new(style));
        Ok(())
    }

    pub(crate) fn set_row(
        &mut self,
        slot: usize,
        id: Option<usize>,
        style: CellStyle,
    ) -> Result<()> {
        let address = id.map_or(MemberAddress::Slot(slot), MemberAddress::RowId);
        self.set_axis(true, slot, address, style)
    }

    pub(crate) fn set_axis(
        &mut self,
        row: bool,
        slot: usize,
        address: MemberAddress,
        style: CellStyle,
    ) -> Result<()> {
        style.validate()?;
        let order = self.next_order()?;
        Arc::make_mut(if row {
            &mut self.rows
        } else {
            &mut self.columns
        })
        .insert(
            slot,
            Rule {
                order,
                address,
                style: Arc::new(style),
            },
        );
        Ok(())
    }

    pub(crate) fn cascade<'a>(
        &'a self,
        cell: Option<&'a Cell>,
        row: Option<usize>,
        column: Option<usize>,
    ) -> [Option<&'a CellStyle>; 4] {
        [
            cell.and_then(Cell::get_style),
            row.and_then(|r| self.row(r)),
            column.and_then(|c| self.column(c)),
            self.table(),
        ]
    }
}

impl TableData {
    pub(crate) fn set_column_style(&mut self, slot: usize, style: CellStyle) -> Result<()> {
        self.styles
            .set_axis(false, slot, self.column_address(slot), style)
    }

    pub(super) fn apply_styles(
        &mut self,
        previous: &Styles,
        rows: Option<&SourceRows>,
    ) -> Result<()> {
        self.styles.clock = self.styles.clock.max(previous.clock);
        if previous.table.is_some() {
            self.styles.table.clone_from(&previous.table);
        }
        for (rules, is_row) in [(&previous.rows, true), (&previous.columns, false)] {
            let mut seen = std::collections::BTreeSet::new();
            for rule in rules.values() {
                crate::operation::check()?;
                let slot = if is_row {
                    self.resolve_row(&rule.address, rows)?
                } else {
                    self.resolve_column(&rule.address)?
                };
                if !seen.insert(slot) {
                    return Err(Error::Data(
                        format!("multiple table styles resolve to slot {slot}").into(),
                    ));
                }
                let target = if is_row {
                    &mut self.styles.rows
                } else {
                    &mut self.styles.columns
                };
                Arc::make_mut(target).insert(slot, rule.clone());
            }
        }
        Ok(())
    }
}
