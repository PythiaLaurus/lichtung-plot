//! Capture actual logical selectors at the owning adapter operation.
use crate::{
    binding::{ArraySource, ColumnsInput, NumericSeriesInput},
    data::{
        BindingGeneration, BindingSelector, CapturedValue, DataSourceInfo, DataSourceRef, RawKey,
    },
    error::{binding, BindingResult},
    input::{sealed, Columns, ResolvedColumns, SeriesBinding},
};

pub(crate) struct Capture<'source> {
    source: Option<&'source dyn ArraySource>,
    reference: Option<DataSourceRef>,
}

enum Selection {
    Direct(Option<(usize, usize)>),
    Captured(DataSourceInfo),
    Field(usize),
    Columns(Option<Vec<usize>>),
    NumericOnly,
}

impl Selection {
    fn from_input(input: &impl sealed::Sealed) -> Self {
        if let Some(origin) = input.binding_origin() {
            Self::Captured(origin.clone())
        } else if let Some(index) = input.selected_index() {
            Self::Field(index)
        } else if let Some(indices) = input.selected_columns() {
            Self::Columns(Some(indices.to_vec()))
        } else if input.numeric_only() {
            Self::NumericOnly
        } else if input.all_columns() {
            Self::Columns(None)
        } else {
            Self::Direct(input.cell_shape())
        }
    }
}

impl<'source> Capture<'source> {
    pub(crate) fn new(source: Option<&'source dyn ArraySource>) -> Self {
        Self::recapture(source, None)
    }

    pub(crate) fn recapture(
        source: Option<&'source dyn ArraySource>,
        previous: Option<&DataSourceRef>,
    ) -> Self {
        Self {
            source,
            reference: source
                .map(|_| previous.map_or_else(DataSourceRef::capture, DataSourceRef::recapture)),
        }
    }

    pub(crate) fn existing(
        source: Option<&'source dyn ArraySource>,
        reference: Option<&DataSourceRef>,
    ) -> Self {
        Self {
            source,
            reference: source.map(|_| reference.cloned().unwrap_or_else(DataSourceRef::capture)),
        }
    }

    pub(crate) fn labels(
        &self,
        input: impl crate::binding::LabelInput,
        expected: Option<usize>,
    ) -> BindingResult<crate::data::LabelValues> {
        use crate::data::LabelValues;
        let values = input.bind_labels(self.source, self.reference.as_ref())?;
        if let Some(expected) = expected {
            let (name, actual) = match &values {
                LabelValues::Strings(v) => (v.name(), v.len()),
                LabelValues::Text(v) => (v.name(), v.len()),
            };
            crate::error::length("labels_at", name, expected, actual)?;
        }
        Ok(values)
    }

    pub(super) fn alpha_values(
        &self,
        input: impl crate::binding::AlphaValuesInput,
    ) -> BindingResult<crate::scales::AlphaValues> {
        input.bind_alpha_values(self.source, self.reference.as_ref())
    }

    pub(super) fn alpha(
        &self,
        input: impl crate::binding::AlphaInput,
        expected: Option<usize>,
        copies: usize,
        rows: bool,
    ) -> BindingResult<crate::scales::AlphaEncoding> {
        input.bind_alpha(self.source, expected, copies, rows, self.reference.as_ref())
    }

    pub(crate) fn reference(&self) -> Option<DataSourceRef> {
        self.reference.clone()
    }

    pub(crate) fn table_origin(
        &self,
        selector: BindingSelector,
        indices: Vec<usize>,
    ) -> BindingResult<DataSourceInfo> {
        self.selected(selector, indices, false)
    }

    fn selected(
        &self,
        selector: BindingSelector,
        indices: Vec<usize>,
        scalar: bool,
    ) -> BindingResult<DataSourceInfo> {
        // The underlying binder has already validated these logical positions.
        let source = self
            .source
            .ok_or_else(|| binding("source capture", "missing source"))?;
        let (rows, width) = source.shape();
        if let Some(origin) = source.binding_origin() {
            let shape = if scalar {
                vec![rows]
            } else {
                vec![rows, indices.len()]
            };
            if origin.selected_shape() != shape
                || origin.selected_indices() != Some(indices.as_slice())
            {
                return Err(binding(
                    "source capture",
                    "actual binding differs from its captured selection",
                ));
            }
            return Ok(origin.clone());
        }
        let keys = sealed::Sealed::column_identities(source)
            .map(|fields| {
                indices
                    .iter()
                    .map(|index| {
                        fields
                            .iter()
                            .find(|(at, _)| at == index)
                            .map(|(_, name)| RawKey::from(*name))
                            .ok_or_else(|| {
                                binding("source capture", "missing selected column identity")
                            })
                    })
                    .collect::<BindingResult<Vec<_>>>()
            })
            .transpose()?;
        let shape = if scalar {
            vec![rows]
        } else {
            vec![rows, indices.len()]
        };
        Ok(DataSourceInfo::selected(
            self.reference
                .as_ref()
                .expect("capture of actual source")
                .clone(),
            selector,
            keys,
            indices,
            vec![rows, width],
            shape,
        ))
    }

    fn position(index: usize) -> BindingResult<isize> {
        isize::try_from(index)
            .map_err(|_| binding("source capture", "column index exceeds signed index range"))
    }

    fn describe(&self, selection: Selection, rows: usize) -> BindingResult<DataSourceInfo> {
        match selection {
            Selection::Captured(info) => Ok(info),
            Selection::Field(index) => self.selected(
                BindingSelector::Index(Self::position(index)?),
                vec![index],
                true,
            ),
            Selection::Columns(Some(indices)) => {
                let positions = indices
                    .iter()
                    .copied()
                    .map(Self::position)
                    .collect::<BindingResult<Vec<_>>>()?;
                self.selected(BindingSelector::Indices(positions), indices, false)
            }
            Selection::Columns(None) | Selection::NumericOnly => {
                let source = self
                    .source
                    .ok_or_else(|| binding("source capture", "missing source"))?;
                let selector = if matches!(selection, Selection::NumericOnly) {
                    BindingSelector::NumericOnly
                } else {
                    BindingSelector::All
                };
                self.selected(selector, (0..source.shape().1).collect(), false)
            }
            Selection::Direct(rectangle) => Ok(DataSourceInfo::direct(
                rectangle.map_or_else(|| vec![rows], |(rows, columns)| vec![rows, columns]),
            )),
        }
    }

    pub(crate) fn bind<I: sealed::Sealed, V: CapturedValue>(
        &self,
        input: I,
        copies: usize,
        bind: impl FnOnce(I, Option<&dyn ArraySource>) -> BindingResult<V>,
    ) -> BindingResult<V> {
        let selection = Selection::from_input(&input);
        let field_index = input.selected_index();
        let native = input.native_slots();
        let value = bind(input, self.source)?;
        if native {
            return Ok(value);
        }
        let rows = value.len().checked_div(copies).ok_or_else(|| {
            binding(
                "source capture",
                "row repetition requires a positive column count",
            )
        })?;
        let info = self.describe(selection, rows)?;
        let field = if field_index.is_some() {
            info.field(0)
        } else {
            None
        };
        Ok(value.retain(info, copies, field)?)
    }

    pub(crate) fn bind_scoped<I: sealed::Sealed, V: CapturedValue>(
        &self,
        input: I,
        copies: usize,
        rows: bool,
        bind: impl FnOnce(I, Option<&dyn ArraySource>) -> BindingResult<V>,
    ) -> BindingResult<V> {
        let rows = rows && !input.native_slots();
        let value = self.bind(input, copies, bind)?;
        Ok(if rows { value.row_scoped() } else { value })
    }

    fn column_selection(input: &impl sealed::Sealed) -> BindingResult<Selection> {
        if input.binding_origin().is_none() {
            if let Some((source, indices)) = input.projected_source() {
                let origin =
                    Capture::new(Some(source)).describe(Selection::Columns(Some(indices)), 0)?;
                return Ok(Selection::Captured(origin));
            }
        }
        Ok(Selection::from_input(input))
    }

    fn column_units(
        &self,
        input: &impl sealed::Sealed,
    ) -> BindingResult<crate::unit_input::ColumnUnits> {
        let Some(source) = self.source else {
            return Ok(input.projected_units());
        };
        let Some(map) = source.unit_map() else {
            return Ok(input.projected_units());
        };
        if let Some(indices) = input.selected_columns() {
            return Ok(indices
                .iter()
                .map(|index| map.get(index).cloned())
                .collect());
        }
        if input.all_columns() || input.numeric_only() {
            let width = source.shape().1;
            let mut units = crate::snapshot::allocate(width, "column units")?;
            units.extend((0..width).map(|index| map.get(&index).cloned()));
            return Ok(units);
        }
        Ok(input.projected_units())
    }

    pub(super) fn axis_series(
        &self,
        input: impl crate::binding::AxisSeriesInput,
        role: &'static str,
    ) -> BindingResult<crate::input::AxisSeriesBinding> {
        let native = input.native_slots();
        let units = self.column_units(&input)?;
        let selection = Self::column_selection(&input)?;
        let (mut values, shape) = input.bind_axis_series(self.source, role)?;
        if !native {
            let mut info = self.describe(selection, values.len())?;
            if shape.is_some() {
                let shape = info.selected_shape().to_vec();
                info = info.generated(BindingGeneration::WideExpansion, shape);
            }
            let field = if shape.is_none() { info.field(0) } else { None };
            values = values.retain(info, 1, field)?;
        }
        let values = match values {
            crate::data::AxisValues::Numeric(num) => {
                crate::data::AxisValues::Numeric(crate::unit_input::wide(num, units)?)
            }
            other => other,
        };
        Ok((values, shape))
    }

    pub(super) fn series(
        &self,
        input: impl NumericSeriesInput,
        role: &'static str,
    ) -> BindingResult<SeriesBinding> {
        let native = input.native_slots();
        let units = self.column_units(&input)?;
        let selection = Self::column_selection(&input)?;
        let (mut values, shape) = input.bind_series(self.source, role)?;
        if !native {
            let mut info = self.describe(selection, values.len())?;
            if shape.is_some() {
                let shape = info.selected_shape().to_vec();
                info = info.generated(BindingGeneration::WideExpansion, shape);
            }
            let field = if shape.is_none() { info.field(0) } else { None };
            values = values.retain(info, 1, field)?;
        }
        Ok((crate::unit_input::wide(values, units)?, shape))
    }

    pub(super) fn columns(
        &self,
        input: impl ColumnsInput,
    ) -> BindingResult<(Columns, DataSourceInfo, crate::unit_input::ColumnUnits)> {
        let units = self.column_units(&input)?;
        let selection = Self::column_selection(&input)?;
        let columns = input.bind_columns(self.source)?;
        let info = self.describe(selection, columns.0)?;
        Ok((columns, info, units))
    }

    pub(crate) fn matrix_columns(
        &self,
        input: impl ColumnsInput,
    ) -> BindingResult<(
        ResolvedColumns,
        DataSourceInfo,
        crate::unit_input::ColumnUnits,
    )> {
        let units = self.column_units(&input)?;
        let selection = Self::column_selection(&input)?;
        let resolved = input.resolve_columns(self.source)?;
        let info = self.describe(selection, resolved.0)?;
        Ok((resolved, info, units))
    }
}
