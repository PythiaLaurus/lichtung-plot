//! Named rectangular grids lowered onto ordinary named vacant slots.

use std::collections::HashMap;
use std::sync::Arc;

use super::{placement, Canvas};
use crate::data::source::copy_source_string;
use crate::layout::fit::reserve_growth;
use crate::Error;

const EMPTY: usize = usize::MAX;

struct Region {
    name: Arc<str>,
    min_row: usize,
    max_row: usize,
    min_column: usize,
    max_column: usize,
    count: usize,
}

struct ParsedMosaic {
    rows: usize,
    columns: usize,
    cells: Vec<usize>,
    regions: Vec<Region>,
}

fn read_mosaic<R, S>(rows: impl IntoIterator<Item = R>, key: &str) -> Result<ParsedMosaic, Error>
where
    R: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut cells = Vec::new();
    let mut regions: Vec<Region> = Vec::new();
    let mut names: HashMap<Arc<str>, usize> = HashMap::new();
    let mut columns = None;
    let mut row_count = 0usize;

    for (row_index, row) in rows.into_iter().enumerate() {
        crate::operation::check()?;
        let mut row_length = 0usize;
        let row = row.into_iter();
        let (minimum, _) = row.size_hint();
        if minimum > 0 {
            reserve_growth(&mut cells, minimum, "Canvas mosaic cells")?;
        }
        for (column_index, cell) in row.enumerate() {
            crate::operation::check()?;
            row_length = row_length
                .checked_add(1)
                .ok_or_else(|| Error::Render("Canvas mosaic column count overflowed".into()))?;
            let name = cell.as_ref();
            let region = if name == key {
                EMPTY
            } else {
                if name.is_empty() {
                    return Err(Error::Data(
                        format!(
                            "Canvas mosaic cell ({row_index}, {column_index}) has an empty name; use empty marker {key:?} for an empty cell"
                        )
                        .into(),
                    ));
                }
                if let Some(&id) = names.get(name) {
                    let entry = &mut regions[id];
                    entry.count = entry.count.checked_add(1).ok_or_else(|| {
                        Error::Render("Canvas mosaic cell count overflowed".into())
                    })?;
                    entry.min_row = entry.min_row.min(row_index);
                    entry.max_row = entry.max_row.max(row_index);
                    entry.min_column = entry.min_column.min(column_index);
                    entry.max_column = entry.max_column.max(column_index);
                    id
                } else {
                    let stored = Arc::<str>::from(copy_source_string(name)?);
                    let id = regions.len();
                    names.try_reserve(1).map_err(|error| {
                        Error::Render(
                            format!("Canvas mosaic name index reservation: {error}").into(),
                        )
                    })?;
                    regions.try_reserve(1).map_err(|error| {
                        Error::Render(
                            format!("Canvas mosaic region storage reservation: {error}").into(),
                        )
                    })?;
                    names.insert(Arc::clone(&stored), id);
                    regions.push(Region {
                        name: stored,
                        min_row: row_index,
                        max_row: row_index,
                        min_column: column_index,
                        max_column: column_index,
                        count: 1,
                    });
                    id
                }
            };
            reserve_growth(&mut cells, 1, "Canvas mosaic cells")?;
            cells.push(region);
        }
        if row_length == 0 {
            return Err(Error::Data(
                format!("Canvas mosaic row {row_index} must not be empty").into(),
            ));
        }
        if let Some(width) = columns {
            if row_length != width {
                return Err(Error::Data(
                    format!(
                        "Canvas mosaic is ragged: row {row_index} has {row_length} cell(s); expected {width}"
                    )
                    .into(),
                ));
            }
        } else {
            columns = Some(row_length);
        }
        row_count = row_index
            .checked_add(1)
            .ok_or_else(|| Error::Render("Canvas mosaic row count overflowed".into()))?;
    }

    let Some(columns) = columns else {
        return Err(Error::Data(
            "Canvas mosaic requires at least one row".into(),
        ));
    };
    Ok(ParsedMosaic {
        rows: row_count,
        columns,
        cells,
        regions,
    })
}

fn validate_regions(parsed: &ParsedMosaic, key: &str) -> Result<(), Error> {
    for (id, region) in parsed.regions.iter().enumerate() {
        crate::operation::check()?;
        let height = region.max_row - region.min_row + 1;
        let width = region.max_column - region.min_column + 1;
        let area = height
            .checked_mul(width)
            .ok_or_else(|| Error::Render("Canvas mosaic region area overflowed".into()))?;
        if region.count == area {
            continue;
        }
        let mut conflict = None;
        'bbox: for row in region.min_row..=region.max_row {
            for column in region.min_column..=region.max_column {
                crate::operation::check()?;
                let index = row
                    .checked_mul(parsed.columns)
                    .and_then(|offset| offset.checked_add(column))
                    .ok_or_else(|| Error::Render("Canvas mosaic cell index overflowed".into()))?;
                let occupant = parsed.cells[index];
                if occupant != id {
                    conflict = Some((row, column, occupant));
                    break 'bbox;
                }
            }
        }
        let (row, column, occupant) = conflict.ok_or_else(|| {
            Error::Render("Canvas mosaic invalid region has no conflicting cell".into())
        })?;
        let actual = if occupant == EMPTY {
            format!("empty ({key:?})")
        } else {
            format!("{:?}", parsed.regions[occupant].name.as_ref())
        };
        return Err(Error::Data(
            format!(
                "Canvas mosaic name {:?} does not fill its rectangle: cell ({row}, {column}) contains {actual}",
                region.name.as_ref()
            )
            .into(),
        ));
    }
    Ok(())
}

impl Canvas {
    /// Construct a rectangular grid of named fillable slots.
    ///
    /// `rows` is a non-empty two-dimensional grid of opaque name strings.
    /// Each distinct non-empty name must occupy one completely filled
    /// rectangle; its top-left cell becomes the slot anchor and the rectangle
    /// becomes its span. The default empty marker is `"."`, which creates no
    /// slot and leaves an ordinary empty cell. Multi-character and non-ASCII
    /// names are compared as whole strings, never split into characters.
    ///
    /// The result is an ordinary editable Canvas grid: fill slots with
    /// [`Self::panel_named`] or Python `Canvas.panel(name, item)`, inspect
    /// them with [`Self::slots`], and export them with the normal Canvas recipe
    /// grammar. Until filled, each named slot is a vacant fillable anchor.
    pub fn mosaic<R, S>(rows: impl IntoIterator<Item = R>) -> Result<Self, Error>
    where
        R: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self::mosaic_with_empty(rows, ".")
    }

    /// Construct a named mosaic with an explicit whole-cell empty marker.
    ///
    /// See [`Self::mosaic`] for the shape and rectangle contract. Cells whose
    /// complete string equals `key` are empty and declare no slot. An empty
    /// marker or empty name is rejected, and malformed names report both the
    /// original name and the actual conflicting cell.
    pub fn mosaic_with_empty<R, S>(
        rows: impl IntoIterator<Item = R>,
        key: impl AsRef<str>,
    ) -> Result<Self, Error>
    where
        R: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let key = key.as_ref();
        if key.is_empty() {
            return Err(Error::Data(
                "Canvas mosaic empty marker must not be empty".into(),
            ));
        }
        let parsed = read_mosaic(rows, key)?;
        validate_regions(&parsed, key)?;
        let mut canvas = Self::grid(parsed.rows, parsed.columns)?;
        let placements = Arc::make_mut(&mut canvas.placements);
        for region in &parsed.regions {
            crate::operation::check()?;
            placements.insert_named_vacant(
                placement::Footprint {
                    row: region.min_row,
                    column: region.min_column,
                    row_span: region.max_row - region.min_row + 1,
                    column_span: region.max_column - region.min_column + 1,
                },
                Arc::clone(&region.name),
            )?;
        }
        placements.ensure_name_index()?;
        Ok(canvas)
    }
}
