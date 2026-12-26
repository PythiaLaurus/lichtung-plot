//! Capture actual logical selectors at the owning adapter operation.
use polars_core::prelude::{Column, DataFrame};

use crate::{
    binding::{ColumnsInput, NumericSeriesInput},
    data::{
        BindingGeneration, BindingSelector, CapturedValue, DataSourceInfo, DataSourceRef, RawKey,
    },
    error::{binding, BindingResult},
    input::{sealed, ResolvedColumns, SeriesBinding},
};

pub(crate) struct Capture<'source> {
    source: Option<&'source DataFrame>,
    reference: Option<DataSourceRef>,
}

struct Origin {
    selector: Option<BindingSelector>,
    projected: Option<DataSourceInfo>,
    direct_fields: Option<Vec<RawKey>>,
}

impl Origin {
    fn from_input(input: &impl sealed::Sealed) -> Self {
        Self {
            selector: input.binding_selector(),
            projected: input.projected_origin(),
            direct_fields: input
                .direct_field()
                .map(|name| vec![RawKey::from(name)])
                .or_else(|| input.direct_fields()),
        }
    }
}

impl<'source> Capture<'source> {
    pub(crate) fn new(source: Option<&'source DataFrame>) -> Self {
        Self::recapture(source, None)
    }

    pub(crate) fn recapture(
        source: Option<&'source DataFrame>,
        previous: Option<&DataSourceRef>,
    ) -> Self {
        Self {
            source,
            reference: source
                .map(|_| previous.map_or_else(DataSourceRef::capture, DataSourceRef::recapture)),
        }
    }

    pub(crate) fn existing(
        source: Option<&'source DataFrame>,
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

    fn describe(&self, origin: Origin, shape: Vec<usize>) -> BindingResult<DataSourceInfo> {
        if let Some(info) = origin.projected {
            return Ok(info);
        }
        let Some(selector) = origin.selector else {
            return Ok(DataSourceInfo::direct_fields(shape, origin.direct_fields));
        };
        // The underlying binder has admitted the actual source and fields.
        let source = self
            .source
            .ok_or_else(|| binding("source capture", "missing DataFrame"))?;
        let keys = match &selector {
            BindingSelector::Key(key) => vec![key.clone()],
            BindingSelector::Keys(keys) => keys.clone(),
            BindingSelector::All => source
                .columns()
                .iter()
                .map(|column| RawKey::from(column.name().as_str()))
                .collect(),
            BindingSelector::NumericOnly => crate::frontend::numeric_names(source)
                .into_iter()
                .map(RawKey::from)
                .collect(),
            _ => return Err(binding("source capture", "unsupported DataFrame selector")),
        };
        let indices = keys
            .iter()
            .map(|key| match key {
                RawKey::String(name) => source
                    .get_column_index(name)
                    .ok_or_else(|| binding("source capture", "missing selected field")),
                _ => Err(binding("source capture", "expected a DataFrame field name")),
            })
            .collect::<BindingResult<Vec<_>>>()?;
        let rows = source.height();
        let shape = if matches!(selector, BindingSelector::Key(_)) {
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
            Some(keys),
            indices,
            vec![rows, source.width()],
            shape,
        ))
    }

    fn field(info: &DataSourceInfo) -> Option<(RawKey, String)> {
        if info.selected_shape().len() == 1 {
            info.field(0)
        } else {
            None
        }
    }

    pub(crate) fn bind<I: sealed::Sealed, V: CapturedValue>(
        &self,
        input: I,
        copies: usize,
        bind: impl FnOnce(I, Option<&DataFrame>) -> BindingResult<V>,
    ) -> BindingResult<V> {
        let origin = Origin::from_input(&input);
        let native = input.native_slots();
        let rectangle = if origin.selector.is_none() && origin.projected.is_none() {
            input.cell_shape(self.source)?
        } else {
            None
        };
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
        let info = self.describe(
            origin,
            rectangle.map_or_else(|| vec![rows], |(rows, columns)| vec![rows, columns]),
        )?;
        let field = Self::field(&info);
        Ok(value.retain(info, copies, field)?)
    }

    pub(crate) fn bind_scoped<I: sealed::Sealed, V: CapturedValue>(
        &self,
        input: I,
        copies: usize,
        rows: bool,
        bind: impl FnOnce(I, Option<&DataFrame>) -> BindingResult<V>,
    ) -> BindingResult<V> {
        let rows = rows && !input.native_slots();
        let value = self.bind(input, copies, bind)?;
        Ok(if rows { value.row_scoped() } else { value })
    }

    pub(super) fn axis_series(
        &self,
        input: impl crate::binding::AxisSeriesInput,
        role: &'static str,
    ) -> BindingResult<crate::input::AxisSeriesBinding> {
        let native = input.native_slots();
        let units = input.projected_units();
        let origin = Origin::from_input(&input);
        let (mut values, shape) = input.bind_axis_series(self.source, role)?;
        if !native {
            let dimensions = shape.as_ref().map_or_else(
                || vec![values.len()],
                |(rows, columns, _)| vec![*rows, columns.len()],
            );
            let mut info = self.describe(origin, dimensions)?;
            if shape.is_some() {
                let shape = info.selected_shape().to_vec();
                info = info.generated(BindingGeneration::WideExpansion, shape);
            }
            let field = Self::field(&info);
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
        let units = input.projected_units();
        let origin = Origin::from_input(&input);
        let (mut values, shape) = input.bind_series(self.source, role)?;
        if !native {
            let dimensions = shape.as_ref().map_or_else(
                || vec![values.len()],
                |(rows, columns, _)| vec![*rows, columns.len()],
            );
            let mut info = self.describe(origin, dimensions)?;
            if shape.is_some() {
                let shape = info.selected_shape().to_vec();
                info = info.generated(BindingGeneration::WideExpansion, shape);
            }
            let field = Self::field(&info);
            values = values.retain(info, 1, field)?;
        }
        Ok((crate::unit_input::wide(values, units)?, shape))
    }

    pub(super) fn columns(
        &self,
        input: impl ColumnsInput,
    ) -> BindingResult<(Vec<Column>, DataSourceInfo, crate::unit_input::ColumnUnits)> {
        let units = input.projected_units();
        let origin = Origin::from_input(&input);
        let columns = input.bind_columns(self.source)?;
        let info = self.describe(origin, vec![columns[0].len(), columns.len()])?;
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
        let units = input.projected_units();
        let origin = Origin::from_input(&input);
        let resolved = input.resolve_columns(self.source)?;
        let width = match &resolved.2 {
            Some(columns) => columns.len(),
            None => resolved.1.len(),
        };
        let info = self.describe(origin, vec![resolved.0, width])?;
        Ok((resolved, info, units))
    }
}
