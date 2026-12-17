//! Original caller-supplied significance batches.

use std::sync::Arc;

use super::{Attached, Pairwise, Significance, SignificanceMark, SignificanceTarget};
use crate::layout::FacetCell;
use crate::{
    data::{KeyValues, RawKey},
    layout::FacetBinding,
    CategoryValues, Error, NumericValues, Result,
};

/// Original target declaration, before scalar broadcast or paired-target construction.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SignificanceTargetInput {
    /// A category variable.
    Column(KeyValues),
    /// Aligned categories and positioned series.
    CategorySeries(KeyValues, KeyValues),
    /// One explicitly broadcast target.
    Fixed(SignificanceTarget),
    /// Explicit native targets in supplied order.
    Values(Arc<[SignificanceTarget]>),
}

/// Original supplied result marks and any explicit category mapping.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SignificanceMarkInput {
    /// A supplied display p-value variable.
    PValues(NumericValues),
    /// Original categories and the complete ordered authored mapping.
    Categories {
        /// Original category variable.
        values: CategoryValues,
        /// Complete original mapping, including unused declarations.
        mapping: Arc<[(String, SignificanceMark)]>,
    },
    /// One explicitly broadcast mark.
    Fixed(SignificanceMark),
    /// Explicit native marks in supplied order.
    Values(Arc<[SignificanceMark]>),
}

/// The actual facet selection and its original relation to result rows.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SignificanceFacetInput {
    /// No facet restriction.
    Unfaceted,
    /// One explicitly broadcast facet address.
    Fixed(FacetCell),
    /// A native sequence of facet addresses.
    Values(Arc<[FacetCell]>),
    /// Actual per-result source variables selecting the facets.
    Split(FacetBinding),
}

/// An owning batch declaration, shared by its actual generated annotations.
#[derive(Debug, Clone)]
pub struct SignificanceBinding {
    targets: Targets,
    marks: SignificanceMarkInput,
    facets: SignificanceFacetInput,
    count: usize,
    pub(crate) direct_sources: [Option<crate::data::DataSourceInfo>; 4],
}

impl PartialEq for SignificanceBinding {
    fn eq(&self, other: &Self) -> bool {
        self.targets == other.targets && self.marks == other.marks && self.facets == other.facets
    }
}

#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "one owning batch has one or two original endpoint declarations"
)]
enum Targets {
    Attached(SignificanceTargetInput),
    Pairwise(SignificanceTargetInput, SignificanceTargetInput),
}

impl SignificanceBinding {
    fn new(
        targets: Targets,
        marks: SignificanceMarkInput,
        facets: SignificanceFacetInput,
        count: usize,
    ) -> Self {
        let direct_target = |target: &SignificanceTargetInput| match target {
            SignificanceTargetInput::Values(values) => {
                Some(crate::data::DataSourceInfo::direct(vec![values.len()]))
            }
            _ => None,
        };
        let (left, right) = match &targets {
            Targets::Attached(target) => (direct_target(target), None),
            Targets::Pairwise(left, right) => (direct_target(left), direct_target(right)),
        };
        let marks_source = if let SignificanceMarkInput::Values(values) = &marks {
            Some(crate::data::DataSourceInfo::direct(vec![values.len()]))
        } else {
            None
        };
        let facet_source = if let SignificanceFacetInput::Values(values) = &facets {
            Some(crate::data::DataSourceInfo::direct(vec![values.len()]))
        } else {
            None
        };
        Self {
            targets,
            marks,
            facets,
            count,
            direct_sources: [left, right, marks_source, facet_source],
        }
    }

    pub(crate) fn row_count(&self) -> usize {
        self.count
    }

    /// Original target input of an attached result batch.
    pub fn get_attached(&self) -> Option<&SignificanceTargetInput> {
        match &self.targets {
            Targets::Attached(target) => Some(target),
            Targets::Pairwise(..) => None,
        }
    }

    /// Original endpoints of a pairwise result batch.
    pub fn get_pairwise(&self) -> Option<(&SignificanceTargetInput, &SignificanceTargetInput)> {
        match &self.targets {
            Targets::Pairwise(left, right) => Some((left, right)),
            Targets::Attached(_) => None,
        }
    }

    /// Complete original mark declaration.
    pub fn marks(&self) -> &SignificanceMarkInput {
        &self.marks
    }

    /// Complete original result scope.
    pub fn facets(&self) -> &SignificanceFacetInput {
        &self.facets
    }
}

#[derive(Debug, Clone, PartialEq)]
/// Opaque original row relationship of a supplied result annotation.
#[doc(hidden)]
pub struct SignificanceOrigin {
    pub(crate) binding: Arc<SignificanceBinding>,
    pub(crate) row: usize,
    pub(crate) facet_overridden: bool,
}

struct Sequence<T> {
    values: Vec<T>,
    scalar: bool,
}

impl<T: Clone> Sequence<T> {
    fn fixed(value: &T) -> Self {
        Self {
            values: vec![value.clone()],
            scalar: true,
        }
    }
    fn many(values: Vec<T>) -> Self {
        Self {
            values,
            scalar: false,
        }
    }
    fn shape(&self) -> (usize, bool) {
        (self.values.len(), self.scalar)
    }
    fn at(&self, row: usize) -> T {
        self.values[if self.scalar { 0 } else { row }].clone()
    }
}

fn length(role: &str, expected: usize, actual: usize) -> Result<()> {
    if expected == actual {
        Ok(())
    } else {
        Err(Error::Data(
            format!("{role}: expected {expected} result slots, got {actual}").into(),
        ))
    }
}

fn categories(values: &CategoryValues, role: &str) -> Result<Vec<String>> {
    crate::data::source::collect_source(values.iter().enumerate().map(|(slot, value)| {
        let value = value.ok_or_else(|| {
            Error::Data(format!("{role}: missing category at slot {slot}").into())
        })?;
        crate::data::source::copy_source_string(value)
    }))
}

impl SignificanceTargetInput {
    fn decode(&self) -> Result<Sequence<SignificanceTarget>> {
        Ok(match self {
            Self::Column(values) => Sequence::many(
                raw_keys(values, "significance target")?
                    .into_iter()
                    .map(SignificanceTarget::category)
                    .collect(),
            ),
            Self::CategorySeries(category, series) => {
                let category = raw_keys(category, "significance category")?;
                let series = raw_keys(series, "significance series")?;
                length("significance series", category.len(), series.len())?;
                Sequence::many(
                    category
                        .into_iter()
                        .zip(series)
                        .map(|(category, series)| {
                            SignificanceTarget::category_series(category, series)
                        })
                        .collect(),
                )
            }
            Self::Fixed(target) => Sequence::fixed(target),
            Self::Values(values) => Sequence::many(values.to_vec()),
        })
    }
}

impl SignificanceMarkInput {
    fn original(self) -> Result<Self> {
        match self {
            Self::Categories { values, mapping } => {
                let KeyValues::Strings(values) = values.key_values() else {
                    return Err(Error::Data(
                        "significance mark mapping requires string category keys".into(),
                    ));
                };
                Ok(Self::Categories { values, mapping })
            }
            input => Ok(input),
        }
    }

    fn decode(&self) -> Result<Sequence<SignificanceMark>> {
        Ok(match self {
            Self::PValues(values) => Sequence::many(crate::data::source::collect_source(
                values.iter().enumerate().map(|(slot, value)| {
                    value.map(SignificanceMark::PValue).ok_or_else(|| {
                        Error::Data(
                            format!("significance p-values: missing value at slot {slot}").into(),
                        )
                    })
                }),
            )?),
            Self::Categories { values, mapping } => {
                let values = categories(values, "significance marks")?;
                Sequence::many(crate::data::source::collect_source(values.iter().map(
                    |value| {
                        let mut matches = mapping.iter().filter(|(key, _)| key == value);
                        let mark = matches
                            .next()
                            .ok_or_else(|| {
                                Error::Data(
                                    format!("significance marks: unmapped key {value:?}").into(),
                                )
                            })?
                            .1;
                        if matches.next().is_some() {
                            return Err(Error::Data(
                                format!("significance marks: duplicate map key {value:?}").into(),
                            ));
                        }
                        Ok(mark)
                    },
                ))?)
            }
            Self::Fixed(mark) => Sequence::fixed(mark),
            Self::Values(values) => Sequence::many(values.to_vec()),
        })
    }
}

fn raw_keys(values: &KeyValues, role: &str) -> Result<Vec<RawKey>> {
    crate::data::source::collect_source((0..values.len()).map(|slot| {
        let key = match values {
            KeyValues::Strings(values) => values.get(slot).flatten().map(RawKey::from),
            KeyValues::Raw(values) => values.get(slot).flatten().cloned(),
        };
        key.ok_or_else(|| Error::Data(format!("{role}: missing category at slot {slot}").into()))
    }))
}

impl SignificanceFacetInput {
    fn decode(&self) -> Result<Option<Sequence<FacetCell>>> {
        Ok(Some(match self {
            Self::Unfaceted => return Ok(None),
            Self::Fixed(facet) => Sequence::fixed(facet),
            Self::Values(facets) => Sequence::many(facets.to_vec()),
            Self::Split(FacetBinding::Wrap(values)) => Sequence::many(
                raw_keys(values, "significance facet")?
                    .into_iter()
                    .map(FacetCell::single)
                    .collect(),
            ),
            Self::Split(FacetBinding::Grid { row, column }) => {
                let row = raw_keys(row, "significance facet row")?;
                let column = raw_keys(column, "significance facet column")?;
                length("significance facet column", row.len(), column.len())?;
                Sequence::many(
                    row.into_iter()
                        .zip(column)
                        .map(|(row, column)| FacetCell::grid(row, column))
                        .collect(),
                )
            }
        }))
    }
}

fn count(parts: &[(usize, bool)], facets: Option<&Sequence<FacetCell>>) -> Result<usize> {
    let mut shapes = parts.to_vec();
    shapes.extend(facets.map(Sequence::shape));
    let count = shapes
        .iter()
        .find(|(_, scalar)| !scalar)
        .map_or(1, |(length, _)| *length);
    for (length_value, scalar) in shapes {
        if !scalar {
            length("significance", count, length_value)?;
        }
    }
    Ok(count)
}

/// Bind one actual attached result batch, retaining its original declaration.
pub fn significance_attached(
    target: SignificanceTargetInput,
    marks: SignificanceMarkInput,
    facets: SignificanceFacetInput,
) -> Result<Vec<Significance<Attached>>> {
    // Facet inputs are admitted before endpoint and mark values, as in the original producers.
    let decoded_facets = facets.decode()?;
    let decoded_target = target.decode()?;
    let marks = marks.original()?;
    let decoded_marks = marks.decode()?;
    let count = count(
        &[decoded_target.shape(), decoded_marks.shape()],
        decoded_facets.as_ref(),
    )?;
    let binding = Arc::new(SignificanceBinding::new(
        Targets::Attached(target),
        marks,
        facets,
        count,
    ));
    crate::data::source::collect_source((0..count).map(|row| {
        let mut value = Significance::at(decoded_target.at(row), decoded_marks.at(row));
        if let Some(facets) = &decoded_facets {
            value = value.facet(facets.at(row));
        }
        Ok(value.with_origin(binding.clone(), row))
    }))
}

/// Bind one actual pairwise result batch, retaining its original declaration.
pub fn significance_pairwise(
    left: SignificanceTargetInput,
    right: SignificanceTargetInput,
    marks: SignificanceMarkInput,
    facets: SignificanceFacetInput,
) -> Result<Vec<Significance<Pairwise>>> {
    let decoded_facets = facets.decode()?;
    let decoded_left = left.decode()?;
    let decoded_right = right.decode()?;
    let marks = marks.original()?;
    let decoded_marks = marks.decode()?;
    let count = count(
        &[
            decoded_left.shape(),
            decoded_right.shape(),
            decoded_marks.shape(),
        ],
        decoded_facets.as_ref(),
    )?;
    let binding = Arc::new(SignificanceBinding::new(
        Targets::Pairwise(left, right),
        marks,
        facets,
        count,
    ));
    crate::data::source::collect_source((0..count).map(|row| {
        let mut value = Significance::between(
            decoded_left.at(row),
            decoded_right.at(row),
            decoded_marks.at(row),
        );
        if let Some(facets) = &decoded_facets {
            value = value.facet(facets.at(row));
        }
        Ok(value.with_origin(binding.clone(), row))
    }))
}
