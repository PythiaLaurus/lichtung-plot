use crate::{
    data::{AxisValues, NdArray, RawKey, RawKeyValues},
    units::Unit,
    CategoryValues, Error, NumericValues, Result,
};

#[derive(Clone, Debug)]
pub(crate) enum Origin {
    Long,
    Series(Vec<(RawKey, AxisValues, NumericValues)>),
    Matrix(AxisValues, RawKeyValues, NdArray<f64, 2>, Box<[Unit]>),
}

/// The aligned view is used by the ordinary panel selector. Keep the actual
/// independent operands for readback and portable source replacement.
#[derive(Clone, Debug)]
pub(crate) struct StackInput {
    pub(crate) x: AxisValues,
    pub(crate) value: NumericValues,
    pub(crate) series: CategoryValues,
    pub(crate) origin: Origin,
    pub(crate) offsets: Vec<usize>,
}

pub(super) fn require_additive(unit: &Unit) -> Result<()> {
    if !unit.is_additive() {
        let reason = if unit.is_log_position() {
            "convert logarithmic positions to linear quantities before stacking"
        } else {
            "use explicit temperature differences instead of temperature points or unresolved temperatures"
        };
        return Err(Error::Data(
            format!(
                "stackplot requires additive contributions ({}): {reason}",
                unit.expression()
            )
            .into(),
        ));
    }
    Ok(())
}

fn concatenate(parts: &[&NumericValues], thickness: bool) -> Result<NumericValues> {
    // An unresolved temperature must remain unresolved until an explicit
    // declaration supplies its role, regardless of series order.
    let first = parts
        .iter()
        .copied()
        .find(|p| thickness && p.unspecified_temperature())
        .unwrap_or(parts[0]);
    let mut values = Vec::new();
    for part in parts {
        let converted;
        let actual = match (first.get_unit(), part.get_unit()) {
            (Some(unit), Some(from))
                if unit.same_representation(from)
                    || (thickness && unit.completes_temperature_with(from)) =>
            {
                part
            }
            (Some(unit), Some(from)) => {
                if thickness {
                    require_additive(from)?;
                    require_additive(unit)?;
                }
                let transform = from.converter_to(unit)?;
                if !transform.is_affine() || (thickness && transform.convert(0.)? != 0.) {
                    return Err(Error::Data("stackplot: independent coordinates must be affine and thickness conversion must preserve zero".into()));
                }
                converted = part.converted(unit.clone())?;
                &converted
            }
            (None, None) => part,
            _ => {
                return Err(Error::Data(
                    "stackplot series must agree on measured roles".into(),
                ))
            }
        };
        crate::data::source::reserve_source(&mut values, actual.len())?;
        values.extend(actual.iter());
    }
    let column = NumericValues::nullable(parts[0].name(), values);
    first
        .get_unit()
        .map_or_else(|| Ok(column.clone()), |u| column.clone().unit(u.clone()))
}

impl StackInput {
    pub(crate) fn validate_addends(&self, source: Option<&Unit>) -> Result<()> {
        if let Some(unit) = source {
            require_additive(unit)?;
        }
        if let Origin::Series(parts) = &self.origin {
            for (_, _, value) in parts {
                if let Some(unit) = value.declared_source(source) {
                    require_additive(unit)?;
                }
            }
        }
        Ok(())
    }

    /// Check each original operand before concatenation can hide a conflicting
    /// declaration behind a compatible conversion to the first series' unit.
    pub(crate) fn validate_declaration(
        &self,
        logical: usize,
        declared: &crate::units::Unit,
    ) -> Result<()> {
        if let (1, Origin::Matrix(_, _, _, units)) = (logical, &self.origin) {
            if let Some(unit) = units
                .iter()
                .find(|unit| !unit.accepts_declaration(declared))
            {
                return Err(Error::Data(
                    format!(
                        "stackplot matrix source unit {} conflicts with thickness unit {}",
                        declared.expression(),
                        unit.expression()
                    )
                    .into(),
                ));
            }
            return Ok(());
        }
        let Origin::Series(parts) = &self.origin else {
            return Ok(());
        };
        for (key, x, value) in parts {
            let column = if logical == 0 {
                x.get_numeric()
            } else {
                Some(value)
            };
            let Some(unit) = column.and_then(NumericValues::get_unit) else {
                continue;
            };
            if !unit.accepts_declaration(declared) {
                let role = ["x", "value"][logical];
                let message = format!(
                    "stackplot series {key:?} {role} source unit {} conflicts with column {}",
                    declared.expression(),
                    unit.expression()
                );
                return Err(Error::Data(message.into()));
            }
        }
        Ok(())
    }

    pub(super) fn observation_identity(
        &self,
        chart: &crate::builder::PlotDescription,
        level: usize,
        row: usize,
    ) -> (usize, Option<usize>) {
        let id = chart.source_row_map().and_then(|ids| ids.get(row));
        if let Origin::Series(parts) = &self.origin {
            let local = row - self.offsets[level];
            let values = &parts[level].2;
            let original = values.vector_source().panel().and_then(|p| p.ids.as_ref());
            return (
                values.row_slot(local).unwrap_or(local),
                id.or_else(|| original?.get(local)),
            );
        }
        (
            self.offsets
                .get(level)
                .map_or_else(|| chart.observation_slot(row), |offset| row - offset),
            id,
        )
    }

    pub(crate) fn long(x: AxisValues, value: NumericValues, series: CategoryValues) -> Self {
        Self {
            x,
            value,
            series,
            origin: Origin::Long,
            offsets: Vec::new(),
        }
    }
    /// A rectangular binding may supply one unit per column. Resolve those
    /// before flattening, including when each column is a whole series.
    pub(crate) fn captured_matrix(
        x: AxisValues,
        keys: Vec<RawKey>,
        values: NumericValues,
        series_columns: bool,
    ) -> Result<Self> {
        let [rows, cols] = *values.get_source().selected_shape() else {
            return Err(Error::Data("stackplot expected thickness[series,x]".into()));
        };
        // Mixed fields use the same role checks and scale conversion as
        // independent series. Keep their units for later source declarations.
        let mixed = values.variable_units().is_some();
        let (values, units) = if let Some(fields) = values.variable_units() {
            let columns = fields.columns().collect::<Vec<_>>();
            if columns.len() != cols || cols == 0 {
                return Err(Error::Data(
                    "stackplot requires one field per thickness column".into(),
                ));
            }
            let combined = concatenate(&columns, true)?;
            let units = columns
                .iter()
                .filter_map(|v| v.get_unit().cloned())
                .collect();
            (combined, units)
        } else {
            (values, Box::default())
        };
        let shape = if series_columns {
            [cols, rows]
        } else {
            [rows, cols]
        };
        // Concatenating mixed columns has already transposed the rectangle.
        let cells = if series_columns == mixed {
            values.iter().collect()
        } else {
            let [height, width] = shape;
            (0..values.len())
                .map(|i| values.get((i % width) * height + i / width).flatten())
                .collect()
        };
        let array = NdArray::nullable(shape, cells)?;
        let mut input = Self::matrix(x, keys, array, units)?;
        if !series_columns && !mixed {
            input.value = values;
        } else if let Some(unit) = values.get_unit() {
            input.value = input.value.unit(unit.clone())?;
        }
        Ok(input)
    }

    pub(crate) fn matrix(
        x: AxisValues,
        keys: Vec<RawKey>,
        thickness: NdArray<f64, 2>,
        units: Box<[Unit]>,
    ) -> Result<Self> {
        if thickness.shape() != [keys.len(), x.len()] {
            return Err(Error::Data(
                format!(
                    "stackplot thickness expected [series={}, x={}], got {:?}",
                    keys.len(),
                    x.len(),
                    thickness.shape()
                )
                .into(),
            ));
        }
        let mut input = Self::independent(keys.iter().enumerate().map(|(i, k)| {
            (
                k.clone(),
                x.clone(),
                NumericValues::nullable(
                    "thickness",
                    (0..x.len()).map(|j| thickness.get([i, j]).flatten().copied()),
                ),
            )
        }))?;
        input.value = input.value.with_source(thickness.get_source().clone())?;
        input.origin = Origin::Matrix(x, RawKeyValues::new("series", keys)?, thickness, units);
        Ok(input)
    }
    pub(crate) fn independent(
        parts: impl Iterator<Item = (RawKey, AxisValues, NumericValues)>,
    ) -> Result<Self> {
        let parts = crate::data::source::collect_source(parts.map(Ok))?;
        let Some((_, first, _)) = parts.first() else {
            return Err(Error::Data("stackplot needs at least one series".into()));
        };
        let mut seen = std::collections::HashSet::new();
        let mut offsets = Vec::new();
        let mut keys = Vec::new();
        for (key, x, v) in &parts {
            if !seen.insert(key) {
                return Err(Error::Data(
                    format!("stackplot duplicate series {key:?}").into(),
                ));
            }
            if x.len() != v.len() || x.is_empty() {
                return Err(Error::Data(format!("stackplot series {key:?}: x length {}, value length {}; expected matching nonempty vectors",x.len(),v.len()).into()));
            }
            if x.temporal_kind() != first.temporal_kind()
                || matches!(x, AxisValues::Keys(_) | AxisValues::Category(_))
            {
                return Err(Error::Data(
                    format!("stackplot series {key:?}: incompatible x kind").into(),
                ));
            }
            offsets.push(keys.len());
            crate::data::source::reserve_source(&mut keys, x.len())?;
            keys.extend(std::iter::repeat_n(key.clone(), x.len()));
        }
        let name = first.name();
        let x = match first {
            AxisValues::Numeric(_) => concatenate(
                &parts
                    .iter()
                    .filter_map(|(_, x, _)| x.get_numeric())
                    .collect::<Vec<_>>(),
                false,
            )?
            .into(),
            AxisValues::Date(_) => crate::data::DateValues::nullable(
                name,
                parts
                    .iter()
                    .flat_map(|(_, x, _)| x.get_date().unwrap().iter()),
            )?
            .into(),
            AxisValues::Instant(_) => crate::data::TimeValues::nullable(
                name,
                parts.iter().flat_map(|(_, x, _)| {
                    x.get_instant()
                        .unwrap()
                        .iter()
                        .map(Option::<&crate::data::Timestamp>::cloned)
                }),
            )?
            .into(),
            AxisValues::Duration(d) => crate::data::DurationValues::nullable(
                name,
                d.unit(),
                parts
                    .iter()
                    .flat_map(|(_, x, _)| x.get_duration().unwrap().iter()),
            )?
            .into(),
            _ => unreachable!(),
        };
        let value = concatenate(&parts.iter().map(|(_, _, v)| v).collect::<Vec<_>>(), true)?;
        Ok(Self {
            x,
            value,
            series: RawKeyValues::new("series", keys)?.to_categories()?,
            origin: Origin::Series(parts),
            offsets,
        })
    }
}
