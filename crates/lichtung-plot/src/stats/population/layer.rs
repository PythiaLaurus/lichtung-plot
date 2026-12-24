//! One original row space for a distribution layer, independent of the host's
//! measurement columns. A facet target can retain only part of that space.
use super::{DistributionSource, PopulationKeys};
use crate::{
    data::{
        group_key::StatisticalGroups, source::collect_source, AxisValues, GroupDimension, RawKey,
        SourceRows,
    },
    elements::AuthoredLayer,
    layout::{FacetCell, FacetSpec},
    CategoryValues, Error, NumericValues, Result,
};

pub(crate) struct LayerSample {
    pub(crate) values: Vec<f64>,
    pub(crate) name: String,
    pub(crate) unit: Option<crate::units::Unit>,
    original: Option<Vec<usize>>,
    ids: Option<SourceRows>,
    weights: Option<NumericValues>,
    fixed: Vec<(GroupDimension, RawKey, RawKey)>,
    row: Option<CategoryValues>,
    column: Option<CategoryValues>,
    group: Option<CategoryValues>,
    hue: Option<CategoryValues>,
}

pub(crate) fn fixed_facets(
    facet: Option<(&FacetSpec, &FacetCell)>,
) -> Result<Vec<(GroupDimension, RawKey, RawKey)>> {
    let mut fixed = Vec::new();
    if let Some((spec, panel)) = facet {
        let mut keys = panel.raw_keys();
        for (role, column) in [
            (GroupDimension::FacetRow, spec.row_values()),
            (
                GroupDimension::FacetColumn,
                spec.column_values().or_else(|| spec.wrap_values()),
            ),
        ] {
            if let Some(column) = column {
                let key = keys.next().ok_or_else(|| {
                    Error::Data("distribution needs the original facet key".into())
                })?;
                fixed.push((role, column.original_field(), key.clone()));
            }
        }
    }
    Ok(fixed)
}

impl<'a> PopulationKeys<'a> {
    /// Resolve original dimensions for a statistical projection. Explicitly
    /// targeted and broadcast layers have no split columns of their own.
    pub(crate) fn mapped(
        layer: &'a AuthoredLayer,
        fixed: &'a [(GroupDimension, RawKey, RawKey)],
    ) -> Self {
        let (row, column) = if fixed
            .iter()
            .any(|(role, _, _)| *role == GroupDimension::FacetRow)
        {
            (layer.split.as_ref(), layer.split_col.as_ref())
        } else {
            (None, layer.split.as_ref())
        };
        let keys = Self::from_columns(row, column, layer.group.as_ref(), layer.hue.as_ref());
        if layer.split.is_some() {
            keys
        } else {
            keys.fixed_facets(fixed)
        }
    }
}

impl LayerSample {
    pub(crate) fn new(
        layer: &AuthoredLayer,
        facet: Option<&FacetSpec>,
        cell: Option<&FacetCell>,
        mask: Option<&[bool]>,
    ) -> Result<Self> {
        layer.validate_alignment()?;
        let x = layer
            .x
            .as_ref()
            .and_then(AxisValues::as_numeric)
            .ok_or_else(|| {
                Error::Data("distribution statistic requires numeric x observations".into())
            })?;
        if layer.compare_key.is_some() {
            return Err(Error::Data("compare_key requires unique_rows".into()));
        }
        let groups = StatisticalGroups::new(layer.group.as_ref(), layer.hue.as_ref());
        groups.validate_alias(mask, layer.source_rows.as_ref())?;
        let original = mask
            .filter(|m| !m.iter().all(|&v| v))
            .map(|m| collect_source((0..x.len()).filter(|&i| m.get(i) == Some(&true)).map(Ok)))
            .transpose()?;
        let take = |values: Option<&CategoryValues>| -> Result<Option<CategoryValues>> {
            values
                .map(|v| match original.as_deref() {
                    Some(slots) => v.select(slots),
                    None => Ok(v.clone()),
                })
                .transpose()
        };
        let (row, column) = if facet.is_some_and(|f| f.row_values().is_some()) {
            (take(layer.split.as_ref())?, take(layer.split_col.as_ref())?)
        } else {
            (None, take(layer.split.as_ref())?)
        };
        let fixed = fixed_facets(facet.zip(cell).filter(|_| layer.split.is_none()))?;
        let group = take(layer.group.as_ref())?;
        let hue = take(layer.hue.as_ref())?;
        let mut weights = layer.mass_weights("a distribution statistic")?.cloned();
        let mut ids = layer.source_rows.clone();
        if let Some(indices) = original.as_deref() {
            weights = weights.map(|v| v.select(indices)).transpose()?;
            ids = ids.map(|v| v.select(indices)).transpose()?;
        }
        let values = collect_source((0..original.as_ref().map_or(x.len(), Vec::len)).map(|i| {
            let slot = original.as_ref().map_or(i, |v| v[i]);
            let location =
                || crate::data::ObservationLocation::new(slot, ids.as_ref().and_then(|v| v.get(i)));
            if let Some(weights) = &weights {
                if !weights
                    .get(i)
                    .flatten()
                    .is_some_and(|w| w.is_finite() && w >= 0.)
                {
                    return Err(Error::Data(
                        format!(
                            "distribution weights: expected a finite nonnegative mass at {}",
                            location()
                        )
                        .into(),
                    ));
                }
            }
            x.get(slot)
                .flatten()
                .filter(|v| v.is_finite())
                .ok_or_else(|| {
                    Error::Data(
                        format!(
                            "distribution x: expected a finite observation at {}",
                            location()
                        )
                        .into(),
                    )
                })
        }))?;
        Ok(Self {
            name: crate::data::source::copy_source_string(x.name())?,
            unit: x.get_unit().cloned(),
            values,
            fixed,
            original,
            weights,
            ids,
            group,
            hue,
            row,
            column,
        })
    }

    pub(crate) fn index(&self, slot: usize) -> Result<usize> {
        self.original.as_ref().map_or(Ok(slot), |indices| {
            indices.binary_search(&slot).map_err(|_| {
                Error::Render(
                    "distribution group contains a row outside its training population".into(),
                )
            })
        })
    }
}

impl DistributionSource for LayerSample {
    fn keys(&self) -> PopulationKeys<'_> {
        PopulationKeys::from_columns(
            self.row.as_ref(),
            self.column.as_ref(),
            self.group.as_ref(),
            self.hue.as_ref(),
        )
        .fixed_facets(&self.fixed)
    }
    fn weights(&self) -> Option<&NumericValues> {
        self.weights.as_ref()
    }
    fn row_ids(&self) -> Result<Option<&SourceRows>> {
        Ok(self.ids.as_ref())
    }
    fn original_slot(&self, slot: usize) -> usize {
        self.original.as_ref().map_or(slot, |indices| indices[slot])
    }
}
