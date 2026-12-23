//! Rectangles retain private axis identities independently of display aliases.

use polars_core::prelude::DataFrame;

use super::PlotAdapter;
use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::{
    binding::{BooleanInput, CategoryInput, ColumnsInput},
    data::{KeyValues, RawKey, RawKeyValues},
    kind, AdapterError, CategoryValues, NumericValues, Plot,
};

#[derive(Clone)]
pub(super) struct Grid {
    x: Vec<String>,
    y: Vec<String>,
    origins: Vec<String>,
}
impl Grid {
    pub(super) fn rows(&self) -> usize {
        self.y.len()
    }

    pub(super) fn columns(&self) -> usize {
        self.x.len()
    }
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    pub(super) fn cell_shape(
        &self,
        input: &impl crate::input::sealed::Sealed,
        role: &'static str,
    ) -> BindingResult<()> {
        if let Some((rows, columns)) = input.cell_shape(self.source)? {
            let expected = self.bindings.cell_shape();
            if expected != Some((rows, columns)) {
                return Err(binding(
                    role,
                    format!("expected cell shape {expected:?}, got ({rows}, {columns}); selected source columns {:?}", self.bindings.grid.as_ref().map(|grid| &grid.origins)),
                ));
            }
        }
        Ok(())
    }
}

fn flatten_fill(columns: &[Vec<Option<f64>>], rows: usize) -> BindingResult<Vec<Option<f64>>> {
    let cells = rows
        .checked_mul(columns.len())
        .ok_or_else(|| binding("heatmap", "cell count exceeds usize"))?;
    let mut values = crate::snapshot::allocate(cells, "heatmap fill")?;
    for row in 0..rows {
        for column in columns {
            values.push(column[row]);
        }
    }
    Ok(values)
}

impl<'source> PlotAdapter<'source, kind::Heatmap> {
    /// Bind a complete numeric DataFrame rectangle or ordered borrowed columns.
    /// This direct form does not install a field-lookup source.
    pub fn new(grid: impl ColumnsInput) -> std::result::Result<Self, AdapterError> {
        Self::grid_input(None, grid)
    }

    /// Bind explicitly selected grid columns, or `..` for every logical column.
    pub fn from_data(
        source: &'source DataFrame,
        columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::grid_input(Some(source), columns)
    }

    fn grid_input(
        source: Option<&'source DataFrame>,
        columns: impl ColumnsInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source);
        let (columns, origin, units) = capture.columns(columns)?;
        let rows = columns[0].len();
        let cells = rows
            .checked_mul(columns.len())
            .ok_or_else(|| binding("heatmap", "cell count exceeds usize"))?;
        let mut numeric = crate::snapshot::allocate(columns.len(), "heatmap columns")?;
        for column in &columns {
            length("heatmap", column.name().as_str(), rows, column.len())?;
            numeric.push(crate::numeric::values(column)?);
        }
        let mut xkeys = crate::snapshot::allocate(columns.len(), "heatmap x identities")?;
        let mut ykeys = crate::snapshot::allocate(rows, "heatmap y identities")?;
        xkeys.extend((0..columns.len()).map(|index| format!("__lichtung_grid_x_{index}")));
        ykeys.extend((0..rows).map(|index| format!("__lichtung_grid_y_{index}")));
        let mut xs = crate::snapshot::allocate(cells, "heatmap x")?;
        let mut ys = crate::snapshot::allocate(cells, "heatmap y")?;
        let fill = flatten_fill(&numeric, rows)?;
        for y in &ykeys {
            for x in &xkeys {
                xs.push(x.as_str());
                ys.push(y.as_str());
            }
        }
        let width = columns.len();
        let x = CategoryValues::new("Column", xs)?
            .with_key_values(KeyValues::Raw(RawKeyValues::new(
                "Column",
                (0..rows).flat_map(|_| (0..width).map(|column| RawKey::Integer(column.into()))),
            )?))?
            .with_cycled_source(origin.clone().generated_grid_axis(1, width))?;
        let y = CategoryValues::new("Row", ys)?
            .with_key_values(KeyValues::Raw(RawKeyValues::new(
                "Row",
                (0..rows).flat_map(|row| std::iter::repeat_n(RawKey::Integer(row.into()), width)),
            )?))?
            .with_repeated_source(origin.clone().generated_grid_axis(0, rows), width)?;
        let xlabels = origin.selected_names().map_or_else(
            || {
                columns
                    .iter()
                    .enumerate()
                    .map(|(index, column)| {
                        if column.name().is_empty() {
                            format!("Column {}", index + 1)
                        } else {
                            column.name().to_string()
                        }
                    })
                    .collect()
            },
            <[String]>::to_vec,
        );
        let plot = Plot::heatmap(
            x,
            y,
            crate::unit_input::wide(
                NumericValues::nullable("Value", fill).with_source(origin)?,
                units,
            )?,
        );
        let reference = capture.reference();
        let mut adapter = Self::bound(plot, source, Some(cells), reference);
        adapter.bindings.grid = Some(Grid {
            x: xkeys,
            y: ykeys,
            origins: columns
                .iter()
                .map(|column| column.name().to_string())
                .collect(),
        });
        let ylabels = (0..rows).map(|index| format!("Row {}", index + 1));
        let grid = adapter.bindings.grid.as_ref().expect("actual grid");
        let mut labels = adapter.bindings.labels.clone();
        for (index, (raw, display)) in grid.x.iter().zip(xlabels).enumerate() {
            labels = labels.capture_grid_label(raw, 1, index, display);
        }
        for (index, (raw, display)) in grid.y.iter().zip(ylabels).enumerate() {
            labels = labels.capture_grid_label(raw, 0, index, display);
        }
        adapter = adapter.labels(labels);
        Ok(adapter)
    }

    fn axis_labels<I, S>(mut self, axis: &'static str, values: I) -> BindingResult<Self>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let grid = self
            .bindings
            .grid
            .as_ref()
            .ok_or_else(|| binding(axis, "axis metadata requires a rectangular heatmap"))?;
        let keys = if axis == "x labels" { &grid.x } else { &grid.y };
        let mut aliases = crate::snapshot::allocate(keys.len(), axis)?;
        for value in values {
            if aliases.len() == keys.len() {
                return Err(binding(axis, "more labels than grid positions"));
            }
            aliases.push(value.into());
        }
        length(axis, axis, keys.len(), aliases.len())?;
        self.bindings.labels = self
            .bindings
            .labels
            .grid_axis_labels(usize::from(axis == "x labels"), aliases);
        self.plot = self.plot.labels(self.bindings.labels.clone());
        Ok(self)
    }

    /// Assign literal display labels to grid columns without changing their identities.
    pub fn x_labels<I, S>(self, labels: I) -> std::result::Result<Self, AdapterError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.axis_labels("x labels", labels)
    }

    /// Assign literal display labels to grid rows without merging positions.
    pub fn y_labels<I, S>(self, labels: I) -> std::result::Result<Self, AdapterError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.axis_labels("y labels", labels)
    }

    /// Bind grid-row display labels without changing positional row identity.
    pub fn row_labels(self, values: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let capture = self.capture();
        let values = capture.bind(values, 1, |input, source| {
            input.bind_category(source, "row labels")
        })?;
        let displays = values
            .iter()
            .enumerate()
            .map(|(slot, value)| {
                value
                    .map(str::to_owned)
                    .ok_or_else(|| binding("row labels", format!("missing label at slot {slot}")))
            })
            .collect::<BindingResult<Vec<_>>>()?;
        self.bound_row_labels(values, displays)
    }

    /// Retain the captured row-label source and its exact host display projection.
    #[doc(hidden)]
    pub fn bound_row_labels(
        mut self,
        values: CategoryValues,
        displays: Vec<String>,
    ) -> BindingResult<Self> {
        let grid =
            self.bindings.grid.as_ref().ok_or_else(|| {
                binding("row labels", "axis metadata requires a rectangular heatmap")
            })?;
        length("row labels", "grid rows", grid.rows(), values.len())?;
        self.bindings.labels = self.bindings.labels.bind_grid_rows(values, displays)?;
        self.plot = self.plot.labels(self.bindings.labels.clone());
        Ok(self)
    }
    /// Bind numbers or text in original order or from a keyed cell table.
    pub fn annotation_values(self, values: impl CellAnnotations) -> BindingResult<Self> {
        values.attach_annotations(self)
    }

    /// Read the captured independent table in its original order.
    pub fn get_annotation_values_table(&self) -> Option<&crate::CellValues> {
        self.plot.get_annotation_values_table()
    }

    /// Restore the fill as the annotation source without changing visibility.
    pub fn clear_annotation_values(mut self) -> BindingResult<Self> {
        self.plot = self.plot.annotation_values(None)?;
        Ok(self)
    }

    /// Inspect the captured independent annotation values.
    pub fn get_annotation_values(&self) -> Option<&crate::AnnotationValues> {
        self.plot.get_annotation_values()
    }

    /// Hide true records or cells from paint and automatic color training.
    pub fn display_mask(self, values: impl CellMask) -> BindingResult<Self> {
        values.attach_mask(self)
    }

    /// Read the captured independent mask table in its original order.
    pub fn get_display_mask_table(&self) -> Option<&crate::CellValues> {
        self.plot.get_display_mask_table()
    }

    /// Restore visibility without changing validity or highlights.
    pub fn clear_display_mask(mut self) -> BindingResult<Self> {
        self.plot = self.plot.display_mask(None)?;
        Ok(self)
    }

    /// Read the original cell mask.
    pub fn get_display_mask(&self) -> Option<&crate::BooleanValues> {
        self.plot.get_display_mask()
    }

    /// Attach an independent numeric or text annotation source, in input order.
    fn positional_annotations(
        mut self,
        values: impl crate::binding::AnnotationInput,
    ) -> BindingResult<Self> {
        self.cell_shape(&values, "annotation_values")?;
        let values =
            self.capture()
                .bind(values, 1, crate::binding::AnnotationInput::bind_annotations)?;
        let source = match values {
            crate::data::AxisValues::Numeric(v) => crate::AnnotationValues::Numeric(v),
            crate::data::AxisValues::Category(v) => {
                crate::AnnotationValues::Text(crate::data::TextValues::try_from(&v)?)
            }
            _ => return Err(binding("annotation_values", "expected numbers or text")),
        };
        self.aligned("annotation_values", source.name(), source.len())?;
        self.plot = self.plot.annotation_values(source)?;
        Ok(self)
    }

    /// Hide true records or cells from paint and automatic color training.
    fn positional_mask(mut self, values: impl BooleanInput) -> BindingResult<Self> {
        self.cell_shape(&values, "display_mask")?;
        let values = self.capture().bind(values, 1, |input, source| {
            input.bind_boolean(source, "display_mask")
        })?;
        self.aligned("display_mask", values.name(), values.len())?;
        self.plot = self.plot.display_mask(values)?;
        Ok(self)
    }

    /// Bind Boolean record highlights; true adds a border, not a validity mask.
    pub fn highlight_cells(
        mut self,
        values: impl BooleanInput,
    ) -> std::result::Result<Self, AdapterError> {
        self.cell_shape(&values, "heatmap highlights")?;
        let capture = self.capture();
        let values = capture.bind(values, 1, |input, source| {
            input.bind_boolean(source, "heatmap highlights")
        })?;
        self.aligned("heatmap highlights", values.name(), values.len())?;
        self.plot = self.plot.highlight_cells(values);
        Ok(self)
    }
}

/// Positional values or an independently keyed annotation table.
pub trait CellAnnotations {
    #[doc(hidden)]
    fn attach_annotations(self, plot: crate::Heatmap<'_>) -> BindingResult<crate::Heatmap<'_>>;
}
impl<I: crate::binding::AnnotationInput> CellAnnotations for I {
    fn attach_annotations(self, plot: crate::Heatmap<'_>) -> BindingResult<crate::Heatmap<'_>> {
        plot.positional_annotations(self)
    }
}
impl CellAnnotations for crate::CellValues {
    fn attach_annotations(self, mut plot: crate::Heatmap<'_>) -> BindingResult<crate::Heatmap<'_>> {
        plot.plot = plot.plot.annotation_values(self)?;
        Ok(plot)
    }
}

/// A Boolean column, rectangle or independently keyed mask table.
pub trait CellMask {
    #[doc(hidden)]
    fn attach_mask(self, plot: crate::Heatmap<'_>) -> BindingResult<crate::Heatmap<'_>>;
}
impl<I: BooleanInput> CellMask for I {
    fn attach_mask(self, plot: crate::Heatmap<'_>) -> BindingResult<crate::Heatmap<'_>> {
        plot.positional_mask(self)
    }
}
impl CellMask for crate::CellValues {
    fn attach_mask(self, mut plot: crate::Heatmap<'_>) -> BindingResult<crate::Heatmap<'_>> {
        plot.plot = plot.plot.display_mask(self)?;
        Ok(plot)
    }
}

/// Snapshot the selected fields of one independent eager table. Each key
/// and value selector is resolved exclusively against this table.
pub fn cell_values(
    data: &DataFrame,
    keys: [&str; 2],
    values: &str,
) -> BindingResult<crate::CellValues> {
    use crate::binding::{AxisInput, ColumnInput};
    use crate::data::{AxisValues, GroupDimensionRef, GroupKeys, TextValues};
    use polars_core::prelude::DataType;
    let capture = Capture::new(Some(data));
    let columns = keys
        .into_iter()
        .map(|name| {
            capture.bind(name, 1, |field, source| {
                let column = field.bind_column(source, "cell keys")?;
                if column.dtype().is_integer() || column.dtype() == &DataType::Boolean {
                    return Ok(AxisValues::Keys(crate::recipe_input::primitive_keys(
                        &column,
                    )?));
                }
                column.bind_axis(source, "cell keys")
            })
        })
        .collect::<BindingResult<Vec<_>>>()?;
    let keys = GroupKeys::new(
        keys.into_iter()
            .map(|name| GroupDimensionRef::Named(name.into()))
            .collect(),
        columns,
    )?;
    let column = values.bind_column(Some(data), "cell values")?;
    let values = if column.dtype() == &DataType::Boolean {
        crate::CellValueData::Boolean(
            capture.bind(values, 1, |v, source| v.bind_boolean(source, "cell values"))?,
        )
    } else {
        match capture.bind(values, 1, |v, source| v.bind_axis(source, "cell values"))? {
            AxisValues::Numeric(v) => crate::CellValueData::Numeric(v),
            AxisValues::Category(v) => crate::CellValueData::Text(TextValues::try_from(&v)?),
            _ => return Err(binding("cell values", "expected numbers, text or booleans")),
        }
    };
    Ok(crate::CellValues::keyed(keys, values)?)
}
