use super::{context, Context, PlotAdapter};
use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::{
    binding::{ArraySource, BooleanInput, CategoryInput, ColumnsInput},
    data::{KeyValues, RawKey, RawKeyValues},
    kind, AdapterError, CategoryValues, NumericValues, Plot,
};

#[derive(Clone)]
pub(super) struct Grid {
    x: Vec<String>,
    y: Vec<String>,
    origins: Vec<usize>,
}
impl Grid {
    pub(super) fn restore(
        source: &crate::data::DataSourceInfo,
        x: &CategoryValues,
        y: &CategoryValues,
    ) -> Self {
        Self {
            x: x.levels().to_vec(),
            y: y.levels().to_vec(),
            origins: source
                .selected_indices()
                .map_or_else(|| (0..x.levels().len()).collect(), <[usize]>::to_vec),
        }
    }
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
        let shape = if let Some(indices) = input.selected_columns() {
            let first = *indices
                .first()
                .ok_or_else(|| binding(role, "select at least one column"))?;
            let source = crate::source::lookup(self.source.as_deref(), first, role)?;
            Some((source.shape().0, indices.len()))
        } else {
            input.cell_shape()
        };
        if let Some(shape) = shape {
            let expected = self.bindings.cell_shape();
            if expected != Some(shape) {
                return Err(binding(
                    role,
                    format!("expected cell shape {expected:?}, got {shape:?}; selected source columns {:?}", self.bindings.grid.as_ref().map(|grid| &grid.origins)),
                ));
            }
        }
        Ok(())
    }
}
impl<'source> PlotAdapter<'source, kind::Heatmap> {
    /// Bind a numeric matrix with logical rows top-to-bottom and columns left-to-right.
    pub fn new(grid: impl ColumnsInput) -> std::result::Result<Self, AdapterError> {
        Self::grid_input(None, grid)
    }
    /// Select ordered source columns, or `..` for every column.
    pub fn from_data(
        source: impl ArraySource + 'source,
        columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::grid_input(context(source)?, columns)
    }
    fn grid_input(source: Context<'source>, columns: impl ColumnsInput) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let ((rows, columns), origin, units) = capture.columns(columns)?;
        let cells = rows
            .checked_mul(columns.len())
            .ok_or_else(|| binding("heatmap", "cell count exceeds usize"))?;
        let xkeys = (0..columns.len())
            .map(|index| format!("__lichtung_grid_x_{index}"))
            .collect::<Vec<_>>();
        let ykeys = (0..rows)
            .map(|index| format!("__lichtung_grid_y_{index}"))
            .collect::<Vec<_>>();
        let mut xs = crate::snapshot::allocate(cells, "heatmap x")?;
        let mut ys = crate::snapshot::allocate(cells, "heatmap y")?;
        let mut fill = crate::snapshot::allocate(cells, "heatmap fill")?;
        for (row, y) in ykeys.iter().enumerate() {
            for (column, x) in xkeys.iter().enumerate() {
                xs.push(x.as_str());
                ys.push(y.as_str());
                fill.push(columns[column].1[row]);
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
                    .map(|(index, _)| crate::source::name(*index))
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
            origins: columns.iter().map(|(index, _)| *index).collect(),
        });
        let grid = adapter.bindings.grid.as_ref().expect("actual grid");
        let ylabels = (0..rows).map(|row| format!("Row {}", row + 1));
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
    /// Assign literal column display labels without merging positional identities.
    pub fn x_labels<I, S>(self, labels: I) -> std::result::Result<Self, AdapterError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.axis_labels("x labels", labels)
    }
    /// Assign literal row display labels without changing source membership.
    pub fn y_labels<I, S>(self, labels: I) -> std::result::Result<Self, AdapterError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.axis_labels("y labels", labels)
    }
    /// Bind row display metadata from a categorical source column or direct vector.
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
        let values = self
            .capture()
            .bind(values, 1, |input, source| input.bind_annotations(source))?;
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

    /// Bind Boolean records or a same-shape cell grid; true highlights, not masks.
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

/// Capture an independent table of row keys, column keys and values from
/// logical one-dimensional views. Nullable elements retain their valid slots.
pub fn cell_values<
    R: crate::binding::ArrayElement,
    C: crate::binding::ArrayElement,
    T: crate::binding::ArrayElement,
>(
    rows: ndarray::ArrayView1<'_, R>,
    columns: ndarray::ArrayView1<'_, C>,
    values: ndarray::ArrayView1<'_, T>,
) -> BindingResult<crate::CellValues> {
    use crate::binding::ArrayElement;
    use crate::data::{AxisValues, GroupDimensionRef, GroupKeys, TextValues};
    fn key<T: ArrayElement>(
        name: &'static str,
        v: ndarray::ArrayView1<'_, T>,
    ) -> BindingResult<AxisValues> {
        let keys = crate::snapshot::values(v, None, ArrayElement::recipe_key, name)?;
        if T::CATEGORY {
            let labels = keys.into_iter().map(|key| {
                if let Some(RawKey::String(s)) = key {
                    Some(s)
                } else {
                    None
                }
            });
            Ok(AxisValues::Category(CategoryValues::nullable(
                name, labels,
            )?))
        } else {
            Ok(AxisValues::Keys(RawKeyValues::nullable(name, keys)?))
        }
    }
    let keys = GroupKeys::new(
        vec![
            GroupDimensionRef::Named("row".into()),
            GroupDimensionRef::Named("column".into()),
        ],
        vec![key("row", rows)?, key("column", columns)?],
    )?;
    let values = if T::BOOLEAN {
        crate::CellValueData::Boolean(crate::BooleanValues::nullable(
            "values",
            crate::snapshot::values(values, None, ArrayElement::boolean, "cell flags")?,
        ))
    } else if T::CATEGORY {
        crate::CellValueData::Text(TextValues::nullable(
            "values",
            crate::snapshot::values(
                values,
                None,
                |v| v.category().map(crate::Text::new),
                "cell text",
            )?,
        )?)
    } else if T::NUMERIC {
        crate::CellValueData::Numeric(NumericValues::nullable(
            "values",
            crate::snapshot::values(values, None, ArrayElement::numeric, "cell numbers")?,
        ))
    } else {
        return Err(binding("cell values", "expected numbers, text or booleans"));
    };
    Ok(crate::CellValues::keyed(keys, values)?)
}
