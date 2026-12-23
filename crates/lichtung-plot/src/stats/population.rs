//! Independent population choices for binning, evaluation and probability mass.

use crate::{
    data::{GroupDimension, GroupDimensionRef, RawKey},
    Error, Result,
};
use std::{collections::HashMap, sync::Arc};

/// Group dimensions whose original keys must agree within one population.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistributionDimensions(Arc<[GroupDimensionRef]>);

impl DistributionDimensions {
    fn new(by: impl IntoIterator<Item = impl Into<GroupDimensionRef>>) -> Result<Self> {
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

/// One dimension per distinct scientific variable. A second role for the same
/// collective can address it, but cannot make a second copy of the mass.
struct Dimension<'a> {
    role: GroupDimension,
    alias: Option<GroupDimension>,
    name: RawKey,
    values: &'a crate::CategoryValues,
}

pub(crate) struct PopulationKeys<'a> {
    fields: Vec<Dimension<'a>>,
}

impl<'a> PopulationKeys<'a> {
    pub(crate) fn new(chart: &'a crate::builder::PlotDescription) -> Self {
        use GroupDimension::{FacetColumn, FacetRow, Group, Hue};
        let facet = chart.facet_spec();
        let mut fields = Vec::new();
        let mut add = |role, alias, values: Option<&'a crate::CategoryValues>| {
            if let Some(values) = values {
                fields.push(Dimension {
                    role,
                    alias,
                    name: values.original_field(),
                    values,
                });
            }
        };
        add(FacetRow, None, facet.and_then(|f| f.row_values()));
        add(
            FacetColumn,
            None,
            facet.and_then(|f| f.column_values().or_else(|| f.wrap_values())),
        );
        let collapsed = chart.same_group_hue_field();
        add(Group, collapsed.then_some(Hue), chart.legend_group_values());
        if !collapsed {
            add(Hue, None, chart.legend_hue_values());
        }
        Self { fields }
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
                        matches!(
                            d.role,
                            GroupDimension::FacetRow | GroupDimension::FacetColumn
                        )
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
                    GroupDimensionRef::Role(role) => d.role == *role || d.alias == Some(*role),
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

    pub(crate) fn matches(&self, slot: usize, group: &crate::data::GroupKey) -> bool {
        self.fields
            .iter()
            .filter(|d| matches!(d.role, GroupDimension::Group | GroupDimension::Hue))
            .filter_map(|d| d.values.key_at(slot))
            .eq(group.keys().iter().cloned())
    }

    pub(crate) fn roles(&self, slot: usize) -> Result<Vec<(GroupDimension, RawKey)>> {
        let mut keys = Vec::new();
        for (d, key) in self.fields.iter().zip(self.row(slot)?) {
            if let Some(alias) = d.alias {
                keys.push((alias, key.clone()));
            }
            keys.push((d.role, key));
        }
        Ok(keys)
    }

    pub(crate) fn row(&self, slot: usize) -> Result<Vec<RawKey>> {
        self.fields
            .iter()
            .map(|d| {
                d.values.key_at(slot).ok_or_else(|| {
                    Error::Data(
                        format!("missing distribution dimension {:?} at slot {slot}", d.role)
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

    pub(crate) fn index(&mut self, row: &[RawKey]) -> Result<usize> {
        reserve_key(&mut self.classes)?;
        let key = self.dimensions.iter().map(|&i| row[i].clone()).collect();
        let next = self.classes.len();
        Ok(*self.classes.entry(key).or_insert(next))
    }
}
