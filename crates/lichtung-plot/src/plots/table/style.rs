//! Style declarations are independent of values. A row or column declaration
//! retains its original address even when the header is later replaced.

use super::{Cell, TableData};
use crate::{
    data::{MemberAddress, SourceRows},
    layout::Insets,
    text::TextAlignment,
    theme::TextTheme,
    Error, Result,
};
use std::{collections::BTreeMap, sync::Arc};

/// Partial cell appearance, shared by table, column, row and cell declarations.
/// Omitted properties inherit independently. An explicit style or alignment
/// on the displayed `Text` belongs to the text itself and takes precedence.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellStyle {
    text: Option<TextTheme>,
    alignment: Option<TextAlignment>,
    padding: Option<Insets>,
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

    pub(crate) fn validate(&self) -> Result<()> {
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

    /// Explicit cell padding.
    pub fn get_padding(&self) -> Option<&Insets> {
        self.get_style()?.get_padding()
    }
}

#[derive(Debug, Clone)]
struct Rule {
    address: MemberAddress,
    style: Arc<CellStyle>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Styles {
    table: Option<Arc<CellStyle>>,
    rows: Arc<BTreeMap<usize, Rule>>,
    columns: Arc<BTreeMap<usize, Rule>>,
}

impl Styles {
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
        style.validate()?;
        let address = id.map_or(MemberAddress::Slot(slot), MemberAddress::RowId);
        Arc::make_mut(&mut self.rows).insert(
            slot,
            Rule {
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
        style.validate()?;
        let address = self.column_address(slot);
        Arc::make_mut(&mut self.styles.columns).insert(
            slot,
            Rule {
                address,
                style: Arc::new(style),
            },
        );
        Ok(())
    }

    pub(super) fn apply_styles(
        &mut self,
        previous: &Styles,
        rows: Option<&SourceRows>,
    ) -> Result<()> {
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
