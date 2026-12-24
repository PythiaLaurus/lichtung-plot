//! Scale-time preparation and exact row resolution for data-driven paint mappings.

use std::collections::HashMap;
use std::sync::Arc;

use crate::data::{AxisValues, RawKey};
use crate::elements::AestheticProperty;
use crate::orchestrator::registration::PreparedCategoryChannel;
use crate::scales::ScaleChannel;
use crate::theme::{CategoryColors, ContinuousColorScale, ContinuousColors};
use crate::units::Unit;
use crate::Text;
use crate::{Color, Error, Result};

#[derive(Debug, Clone)]
pub(crate) enum PreparedPaintLeaf {
    Categorical {
        field: Arc<str>,
        keys: Vec<RawKey>,
        colors: Arc<CategoryColors>,
    },
    Numeric {
        field: Arc<str>,
        colors: Option<Box<ContinuousColors>>,
        missing: Option<Color>,
        selection: Box<ContinuousColorScale>,
        domain: Option<(f64, f64)>,
        unit: Option<Unit>,
    },
}

impl PreparedPaintLeaf {
    pub(crate) fn field(&self) -> &str {
        match self {
            Self::Categorical { field, .. } | Self::Numeric { field, .. } => field,
        }
    }

    pub(crate) fn resolve_axis(&self, axis: &AxisValues, row: usize) -> Result<Color> {
        match self {
            Self::Categorical { field, colors, .. } => {
                let key = axis_raw_key(axis, row, field)?;
                resolve_categorical(colors, &key, row, field)
            }
            Self::Numeric {
                field,
                colors,
                missing,
                ..
            } => {
                let value = axis_number(axis, row, field)?;
                resolve_numeric(colors.as_deref(), *missing, value, row, field)
            }
        }
    }
}

fn resolve_categorical(
    colors: &CategoryColors,
    key: &RawKey,
    row: usize,
    field: &str,
) -> Result<Color> {
    let (r, g, b) = colors
        .color_key(key)
        .map_err(|error| error.with_prefix(&format!("mapping field {field} at row {row}")))?;
    Ok(Color::rgb(r, g, b))
}

fn resolve_numeric(
    colors: Option<&ContinuousColors>,
    missing: Option<Color>,
    value: Option<f64>,
    row: usize,
    field: &str,
) -> Result<Color> {
    match (value, colors) {
        (Some(value), Some(colors)) => colors
            .color_rgba(Some(value))
            .map_err(|error| error.with_prefix(&format!("mapping field {field} at row {row}"))),
        (None, _) => missing.ok_or_else(|| {
            Error::Data(format!("mapping field {field} has no defined color at row {row}").into())
        }),
        (Some(_), None) => Err(Error::Data(
            format!("mapping field {field} has no prepared continuous color scale").into(),
        )),
    }
}

fn field_error(field: &str, row: usize, expected: &str) -> Error {
    Error::Data(format!("mapping field {field} at row {row} is not {expected} color data").into())
}

fn category_key_at(values: &crate::CategoryValues, row: usize, field: &str) -> Result<RawKey> {
    if row >= values.len() {
        return Err(Error::Data(
            format!("mapping field {field} row {row} is out of bounds").into(),
        ));
    }
    values
        .key_at(row)
        .ok_or_else(|| Error::Data(format!("mapping field {field} has no key at row {row}").into()))
}

fn raw_key_at(values: &crate::data::RawKeyValues, row: usize, field: &str) -> Result<RawKey> {
    let Some(key) = values.get(row) else {
        return Err(Error::Data(
            format!("mapping field {field} row {row} is out of bounds").into(),
        ));
    };
    key.cloned()
        .ok_or_else(|| Error::Data(format!("mapping field {field} has no key at row {row}").into()))
}

fn axis_raw_key(axis: &AxisValues, row: usize, field: &str) -> Result<RawKey> {
    match axis {
        AxisValues::Category(values) => category_key_at(values, row, field),
        AxisValues::Keys(values) => raw_key_at(values, row, field),
        _ => Err(field_error(field, row, "categorical-key")),
    }
}

pub(super) fn numeric_at(
    values: &crate::NumericValues,
    row: usize,
    field: &str,
) -> Result<Option<f64>> {
    let Some(value) = values.get(row) else {
        return Err(Error::Data(
            format!("mapping field {field} row {row} is out of bounds").into(),
        ));
    };
    Ok(value)
}

fn axis_number(axis: &AxisValues, row: usize, field: &str) -> Result<Option<f64>> {
    match axis {
        AxisValues::Numeric(values) => numeric_at(values, row, field),
        _ => Err(field_error(field, row, "numeric")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaintGuideMaterial {
    Fill,
    Line,
    PointOutline,
}

#[derive(Debug, Clone)]
pub(crate) struct ContinuousPaintGuide {
    pub(crate) selection: ContinuousColorScale,
    pub(crate) domain: (f64, f64),
    pub(crate) alpha: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct PreparedPaintGuide {
    pub(crate) property: AestheticProperty,
    pub(crate) title: Text,
    pub(crate) material: PaintGuideMaterial,
    pub(crate) channel: ScaleChannel,
    pub(crate) component: usize,
    pub(crate) categorical: Option<Arc<PreparedCategoryChannel>>,
    pub(crate) continuous: Option<ContinuousPaintGuide>,
}

#[derive(Debug, Clone)]
pub(crate) struct PreparedPaintMapping {
    leaves: Vec<Arc<PreparedPaintLeaf>>,
    inputs: Vec<Option<AxisValues>>,
    guide: Option<PreparedPaintGuide>,
}

impl PreparedPaintMapping {
    pub(crate) fn from_parts(
        leaves: Vec<Arc<PreparedPaintLeaf>>,
        inputs: Vec<Option<AxisValues>>,
        guide: Option<PreparedPaintGuide>,
    ) -> Self {
        Self {
            leaves,
            inputs,
            guide,
        }
    }

    pub(crate) fn input(&self, index: usize) -> Option<&AxisValues> {
        self.inputs.get(index)?.as_ref()
    }

    pub(crate) fn leaf(&self, index: usize) -> Option<&PreparedPaintLeaf> {
        self.leaves.get(index).map(Arc::as_ref)
    }

    pub(crate) fn guide(&self) -> Option<&PreparedPaintGuide> {
        self.guide.as_ref()
    }
}

#[derive(Debug, Default, Clone)]
pub(crate) struct PaintMappingPreparations {
    mappings: HashMap<(crate::data::InstanceId, AestheticProperty), Arc<PreparedPaintMapping>>,
    ordered: Vec<(
        (crate::data::InstanceId, AestheticProperty),
        Arc<PreparedPaintMapping>,
    )>,
}

impl PaintMappingPreparations {
    pub(crate) fn from_entries(
        entries: Vec<(
            (crate::data::InstanceId, AestheticProperty),
            Arc<PreparedPaintMapping>,
        )>,
    ) -> Self {
        let mut mappings = HashMap::new();
        let mut ordered = Vec::new();
        for (key, value) in entries {
            mappings.insert(key.clone(), Arc::clone(&value));
            ordered.push((key, value));
        }
        Self { mappings, ordered }
    }

    pub(crate) fn mapping(
        &self,
        element: &crate::data::InstanceId,
        target: AestheticProperty,
    ) -> Option<&PreparedPaintMapping> {
        self.mappings
            .get(&(element.clone(), target))
            .map(Arc::as_ref)
    }

    pub(crate) fn ordered(
        &self,
    ) -> &[(
        (crate::data::InstanceId, AestheticProperty),
        Arc<PreparedPaintMapping>,
    )] {
        &self.ordered
    }
}

mod prepare;
pub(crate) use prepare::prepare_panel_paint_mappings;
