//! Independent population choices for binning, evaluation and probability mass.

mod layer;
pub(crate) use layer::{fixed_facets, LayerSample};

use super::{FitWeights, SampleRows};
use crate::{
    data::source::collect_source,
    data::{GroupDimension, GroupDimensionRef, RawKey},
    Error, Result,
};
use std::{collections::HashMap, sync::Arc};

/// Group dimensions whose original keys must agree within one population.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistributionDimensions(Arc<[GroupDimensionRef]>);

impl DistributionDimensions {
    pub(crate) fn new(by: impl IntoIterator<Item = impl Into<GroupDimensionRef>>) -> Result<Self> {
        let mut fields = Vec::new();
        for field in by {
            crate::operation::check()?;
            let field = field.into();
            if let GroupDimensionRef::Named(name) = &field {
                if !matches!(name, RawKey::String(_)) {
                    return Err(Error::Data(
                        "distribution by expects a variable name or GroupDimension role".into(),
                    ));
                }
            }
            if fields.contains(&field) {
                return Err(Error::Data(
                    format!("duplicate distribution dimension {field:?}").into(),
                ));
            }
            fields.push(field);
        }
        if fields.is_empty() {
            return Err(Error::Data("distribution by requires at least one dimension; use plot or pooled for the entire input".into()));
        }
        Ok(Self(fields.into()))
    }

    /// Original ordered variable names and grouping roles.
    #[must_use]
    pub fn dimensions(&self) -> &[GroupDimensionRef] {
        &self.0
    }
}

/// Which observed groups train a common set of bins or evaluation coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DistributionScope {
    /// Independent coordinates for every actual group.
    Group,
    /// Shared coordinates within each actual panel.
    Panel,
    /// Shared coordinates across the sample declaration.
    Plot,
    /// Shared coordinates where the chosen original keys agree.
    By(DistributionDimensions),
}

impl DistributionScope {
    /// Share coordinates across groups that agree on all selected dimensions.
    pub fn by(by: impl IntoIterator<Item = impl Into<GroupDimensionRef>>) -> Result<Self> {
        DistributionDimensions::new(by).map(Self::By)
    }
}

/// Population used as the denominator of a probability statistic.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DistributionNormalization {
    /// Normalize each group independently.
    #[default]
    WithinGroup,
    /// Divide by the mass of the current panel.
    WithinPanel,
    /// Divide by the mass across the whole sample declaration.
    Pooled,
    /// Divide by the mass of groups agreeing on all selected dimensions.
    By(DistributionDimensions),
}

impl DistributionNormalization {
    /// Normalize together the groups that agree on every selected dimension.
    pub fn by(by: impl IntoIterator<Item = impl Into<GroupDimensionRef>>) -> Result<Self> {
        DistributionDimensions::new(by).map(Self::By)
    }

    pub(crate) fn axis_title(
        &self,
        statistic: &str,
        labels: &crate::formatting::Labels,
    ) -> Result<String> {
        let scope = match self {
            Self::WithinGroup => return crate::data::source::copy_source_string(statistic),
            Self::WithinPanel => "within panel".into(),
            Self::Pooled => "pooled".into(),
            Self::By(by) => {
                let names = by
                    .dimensions()
                    .iter()
                    .map(|d| match d {
                        GroupDimensionRef::Role(role) => Ok(role.name().replace('_', " ")),
                        GroupDimensionRef::Named(RawKey::String(name)) => labels.resolve(name),
                        GroupDimensionRef::Named(_) => unreachable!("validated variable name"),
                    })
                    .collect::<Result<Vec<_>>>()?;
                format!("by {}", names.join(", "))
            }
        };
        let title = format!("{statistic} ({scope})");
        crate::text::validate_for(&title, "axis title")?;
        Ok(title)
    }

    pub(crate) fn scope(&self) -> DistributionScope {
        match self {
            Self::WithinGroup => DistributionScope::Group,
            Self::WithinPanel => DistributionScope::Panel,
            Self::Pooled => DistributionScope::Plot,
            Self::By(by) => DistributionScope::By(by.clone()),
        }
    }
}

/// Aligned observation metadata for one distribution declaration. Keep
/// the estimator independent of the display owner and of its data columns.
pub(crate) trait DistributionSource {
    fn keys(&self) -> PopulationKeys<'_>;
    fn weights(&self) -> Option<&crate::NumericValues>;
    fn row_ids(&self) -> Result<Option<&crate::data::SourceRows>>;
    fn original_slot(&self, slot: usize) -> usize;

    fn weight(&self, slot: usize) -> Result<Option<f64>> {
        self.weights()
            .map(|column| {
                column.get(slot).flatten().ok_or_else(|| {
                    Error::Data(format!("distribution weights: missing mass at slot {slot}").into())
                })
            })
            .transpose()
    }

    /// The callback can receive a subset of the observations (for example,
    /// a single bin population or just the positive-mass rows of a fit).
    fn sample_rows(&self, slots: &[usize]) -> Result<SampleRows> {
        Ok(SampleRows {
            slots: collect_source(slots.iter().map(|&s| Ok(self.original_slot(s))))?,
            ids: self
                .row_ids()?
                .map(|ids| collect_source(slots.iter().map(|&i| Ok(ids.as_slice()[i]))))
                .transpose()?,
            units: None,
            weights: self
                .weights()
                .map(|w| w.select(slots).map(FitWeights::Numeric))
                .transpose()?,
        })
    }
}

impl DistributionSource for crate::builder::PlotDescription {
    fn keys(&self) -> PopulationKeys<'_> {
        let facet = self.facet_spec();
        PopulationKeys::from_columns(
            facet.and_then(|f| f.row_values()),
            facet.and_then(|f| f.column_values().or_else(|| f.wrap_values())),
            self.legend_group_values(),
            self.legend_hue_values(),
        )
    }

    fn weights(&self) -> Option<&crate::NumericValues> {
        self.payload.input.distribution_weights()
    }

    fn row_ids(&self) -> Result<Option<&crate::data::SourceRows>> {
        self.configured_source_rows()
    }

    fn original_slot(&self, slot: usize) -> usize {
        self.observation_slot(slot)
    }
}

/// One dimension per distinct scientific variable. A second role for the same
/// collective can address it, but cannot make a second copy of the mass.
enum DimensionValues<'a> {
    Column(&'a crate::CategoryValues),
    Axis(&'a crate::data::AxisValues),
    Fixed(&'a RawKey),
}

impl DimensionValues<'_> {
    fn key_at(&self, slot: usize) -> Option<RawKey> {
        match self {
            Self::Column(c) => c.key_at(slot),
            Self::Axis(a) => a.position_key(slot),
            Self::Fixed(k) => Some((*k).clone()),
        }
    }

    fn len(&self) -> Option<usize> {
        match self {
            Self::Column(c) => Some(c.len()),
            Self::Axis(a) => Some(a.len()),
            Self::Fixed(_) => None,
        }
    }

    fn same_keys(&self, other: &Self) -> bool {
        let (Some(a), Some(b)) = (self.len(), other.len()) else {
            return false;
        };
        a == b && (0..a).all(|i| self.key_at(i) == other.key_at(i))
    }
}

struct Dimension<'a> {
    role: Option<GroupDimension>,
    alias: Option<GroupDimension>,
    name: RawKey,
    values: DimensionValues<'a>,
}

pub(crate) struct PopulationKeys<'a> {
    fields: Vec<Dimension<'a>>,
}

impl<'a> PopulationKeys<'a> {
    pub(crate) fn from_columns(
        row: Option<&'a crate::CategoryValues>,
        column: Option<&'a crate::CategoryValues>,
        group: Option<&'a crate::CategoryValues>,
        hue: Option<&'a crate::CategoryValues>,
    ) -> Self {
        use GroupDimension::{FacetColumn, FacetRow, Group, Hue};
        let mut fields = Vec::new();
        let mut add = |role, alias, values: Option<&'a crate::CategoryValues>| {
            if let Some(values) = values {
                fields.push(Dimension {
                    role: Some(role),
                    alias,
                    name: values.original_field(),
                    values: DimensionValues::Column(values),
                });
            }
        };
        add(FacetRow, None, row);
        add(FacetColumn, None, column);
        let collapsed = crate::data::group_key::StatisticalGroups::new(group, hue).collapsed();
        add(Group, collapsed.then_some(Hue), group);
        if !collapsed {
            add(Hue, None, hue);
        }
        Self { fields }
    }

    /// Real grouping dimensions for categorical distributions (Violin):
    /// optional facet row/column, optional positioned `Series` (never `Group`/`Hue`),
    /// and the primary category/position axis. Identical same-source roles fold cleanly;
    /// same-name different-source roles stay distinct so ambiguous `by` is diagnosed.
    pub(crate) fn for_categorical(
        row: Option<&'a crate::CategoryValues>,
        column: Option<&'a crate::CategoryValues>,
        series: Option<&'a crate::CategoryValues>,
        category: Option<(RawKey, &'a crate::data::AxisValues)>,
    ) -> Self {
        use GroupDimension::{FacetColumn, FacetRow, Series};
        let mut fields: Vec<Dimension<'a>> = Vec::new();
        let mut push_dim =
            |role: Option<GroupDimension>, name: RawKey, values: DimensionValues<'a>| {
                if let Some(existing) = fields
                    .iter_mut()
                    .find(|d| d.name == name && d.values.same_keys(&values))
                {
                    if existing.alias.is_none() && role.is_some() && existing.role != role {
                        existing.alias = role;
                    }
                    return;
                }
                fields.push(Dimension {
                    role,
                    alias: None,
                    name,
                    values,
                });
            };
        if let Some(r) = row {
            push_dim(
                Some(FacetRow),
                r.original_field(),
                DimensionValues::Column(r),
            );
        }
        if let Some(c) = column {
            push_dim(
                Some(FacetColumn),
                c.original_field(),
                DimensionValues::Column(c),
            );
        }
        if let Some(s) = series {
            push_dim(Some(Series), s.original_field(), DimensionValues::Column(s));
        }
        if let Some((name, axis)) = category {
            push_dim(None, name, DimensionValues::Axis(axis));
        }
        Self { fields }
    }

    /// Real grouping dimensions for supplied `DensityProfiles::groups()`,
    /// optionally accompanied by plot-level facet row/column bindings,
    /// preserving original `RawKey` values and dimension roles/names.
    pub(crate) fn for_group_keys_with_facets(
        row: Option<&'a crate::CategoryValues>,
        column: Option<&'a crate::CategoryValues>,
        groups: &'a crate::data::GroupKeys,
    ) -> Self {
        use GroupDimension::{FacetColumn, FacetRow};
        let mut fields: Vec<Dimension<'a>> = Vec::new();
        let mut push_dim =
            |role: Option<GroupDimension>, name: RawKey, values: DimensionValues<'a>| {
                if let Some(existing) = fields
                    .iter_mut()
                    .find(|d| d.name == name && d.values.same_keys(&values))
                {
                    if existing.alias.is_none() && role.is_some() && existing.role != role {
                        existing.alias = role;
                    }
                    return;
                }
                fields.push(Dimension {
                    role,
                    alias: None,
                    name,
                    values,
                });
            };
        if let Some(r) = row {
            push_dim(
                Some(FacetRow),
                r.original_field(),
                DimensionValues::Column(r),
            );
        }
        if let Some(c) = column {
            push_dim(
                Some(FacetColumn),
                c.original_field(),
                DimensionValues::Column(c),
            );
        }
        for (dim, col) in groups.dimensions().iter().zip(groups.columns()) {
            let (role, name) = match dim {
                GroupDimensionRef::Role(r) => (Some(*r), RawKey::from(col.name())),
                GroupDimensionRef::Named(n) => (None, n.clone()),
            };
            push_dim(role, name, DimensionValues::Axis(col));
        }
        Self { fields }
    }

    /// A broadcast or explicitly targeted layer has one real panel key
    /// for its entire sample, independently of the host's row count.
    fn fixed_facets(mut self, facets: &'a [(GroupDimension, RawKey, RawKey)]) -> Self {
        for (role, name, key) in facets.iter().rev() {
            self.fields.insert(
                0,
                Dimension {
                    role: Some(*role),
                    alias: None,
                    name: name.clone(),
                    values: DimensionValues::Fixed(key),
                },
            );
        }
        self
    }

    pub(crate) fn resolve(&self, scope: &DistributionScope) -> Result<Vec<usize>> {
        use DistributionScope::{By, Group, Panel, Plot};
        let dims = match scope {
            Group => return Ok((0..self.fields.len()).collect()),
            Panel => {
                return Ok(self
                    .fields
                    .iter()
                    .enumerate()
                    .filter_map(|(index, d)| {
                        (matches!(
                            d.role,
                            Some(GroupDimension::FacetRow | GroupDimension::FacetColumn)
                        ) || matches!(
                            d.alias,
                            Some(GroupDimension::FacetRow | GroupDimension::FacetColumn)
                        ))
                        .then_some(index)
                    })
                    .collect())
            }
            Plot => return Ok(Vec::new()),
            By(by) => by.dimensions(),
        };
        let mut selected = Vec::new();
        for dimension in dims {
            let mut matches = self.fields.iter().enumerate().filter_map(|(index, d)| {
                match dimension {
                    GroupDimensionRef::Role(role) => {
                        d.role == Some(*role) || d.alias == Some(*role)
                    }
                    GroupDimensionRef::Named(name) => d.name == *name,
                }
                .then_some(index)
            });
            let index = match (matches.next(), matches.next()) {
                (Some(i), None) if !selected.contains(&i) => i,
                _ => {
                    let available = self
                        .fields
                        .iter()
                        .map(|d| (d.role, &d.name))
                        .collect::<Vec<_>>();
                    return Err(Error::Data(format!("unknown, ambiguous or repeated distribution dimension {dimension:?}; available: {available:?}").into()));
                }
            };
            selected.push(index);
        }
        Ok(selected)
    }

    pub(crate) fn roles(&self, slot: usize) -> Result<Vec<(GroupDimension, RawKey)>> {
        Ok(self.partition_roles(0..self.fields.len(), &self.row(slot)?))
    }

    pub(crate) fn partition_roles(
        &self,
        dimensions: impl IntoIterator<Item = usize>,
        row: &[RawKey],
    ) -> Vec<(GroupDimension, RawKey)> {
        let mut keys = Vec::new();
        for index in dimensions {
            // Both the row and the partition were resolved against these fields.
            let dimension = &self.fields[index];
            let key = &row[index];
            if let Some(alias) = dimension.alias {
                keys.push((alias, key.clone()));
            }
            if let Some(role) = dimension.role {
                keys.push((role, key.clone()));
            }
        }
        keys
    }

    pub(crate) fn row(&self, slot: usize) -> Result<Vec<RawKey>> {
        self.fields
            .iter()
            .map(|d| {
                d.values.key_at(slot).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "missing distribution dimension {:?} ({:?}) at slot {slot}",
                            d.role, d.name
                        )
                        .into(),
                    )
                })
            })
            .collect()
    }
}

#[derive(Default)]
pub(crate) struct Partition {
    classes: HashMap<Vec<RawKey>, usize>,
    dimensions: Vec<usize>,
}

pub(crate) fn reserve_key<V>(map: &mut HashMap<Vec<RawKey>, V>) -> Result<()> {
    map.try_reserve(1)
        .map_err(|err| Error::Render(format!("distribution group storage: {err}").into()))
}

impl Partition {
    pub(crate) fn new(keys: &PopulationKeys<'_>, scope: &DistributionScope) -> Result<Self> {
        Ok(Self {
            dimensions: keys.resolve(scope)?,
            ..Self::default()
        })
    }

    pub(crate) fn key(&self, row: &[RawKey]) -> Vec<RawKey> {
        self.dimensions.iter().map(|&i| row[i].clone()).collect()
    }

    pub(crate) fn index(&mut self, row: &[RawKey]) -> Result<usize> {
        reserve_key(&mut self.classes)?;
        let key = self.key(row);
        let next = self.classes.len();
        Ok(*self.classes.entry(key).or_insert(next))
    }

    pub(crate) fn dimensions(&self) -> &[usize] {
        &self.dimensions
    }
}
