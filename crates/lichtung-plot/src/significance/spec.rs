//! Public significance display values.

use std::marker::PhantomData;

use crate::{data::RawKey, Error};

/// Exact significance text or the p-value used to derive it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SignificanceMark {
    /// Derive `ns` or one through four stars from this exact display p-value.
    PValue(f64),
    /// Render `ns`.
    NotSignificant,
    /// Render `*`.
    OneStar,
    /// Render `**`.
    TwoStars,
    /// Render `***`.
    ThreeStars,
    /// Render `****`.
    FourStars,
}

impl SignificanceMark {
    pub(crate) fn glyph(self) -> Result<&'static str, Error> {
        match self {
            Self::PValue(value) if !value.is_finite() || !(0.0..=1.0).contains(&value) => {
                Err(Error::Data(format!(
                    "significance p-value must be finite and in [0, 1]; got {value}"
                )))
            }
            Self::PValue(value) if value >= 0.05 => Ok("ns"),
            Self::PValue(value) if value < 0.0001 => Ok("****"),
            Self::PValue(value) if value < 0.001 => Ok("***"),
            Self::PValue(value) if value < 0.01 => Ok("**"),
            Self::PValue(_) | Self::OneStar => Ok("*"),
            Self::NotSignificant => Ok("ns"),
            Self::TwoStars => Ok("**"),
            Self::ThreeStars => Ok("***"),
            Self::FourStars => Ok("****"),
        }
    }
}

/// One rendered categorical target for a significance annotation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SignificanceTarget {
    /// A complete categorical axis level or category cluster.
    Category(String),
    /// One positioned series inside a category.
    CategorySeries {
        /// Categorical axis level.
        category: String,
        /// Constructor-owned or configured plot-series level.
        series: String,
    },
}

impl SignificanceTarget {
    /// Target a complete categorical axis level or category cluster.
    #[must_use]
    pub fn category(value: impl Into<String>) -> Self {
        Self::Category(value.into())
    }

    /// Target one positioned series inside a category.
    #[must_use]
    pub fn category_series(category: impl Into<String>, series: impl Into<String>) -> Self {
        Self::CategorySeries {
            category: category.into(),
            series: series.into(),
        }
    }

    pub(crate) fn category_name(&self) -> &str {
        match self {
            Self::Category(category) | Self::CategorySeries { category, .. } => category,
        }
    }

    pub(crate) fn series_name(&self) -> Option<&str> {
        match self {
            Self::Category(_) => None,
            Self::CategorySeries { series, .. } => Some(series),
        }
    }
}

impl From<String> for SignificanceTarget {
    fn from(value: String) -> Self {
        Self::Category(value)
    }
}

impl From<&str> for SignificanceTarget {
    fn from(value: &str) -> Self {
        Self::Category(value.to_owned())
    }
}

/// One exact panel owned by a faceted significance annotation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FacetCell {
    layout: FacetCellLayout,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum FacetCellLayout {
    Single(RawKey),
    Grid { row: RawKey, column: RawKey },
}

impl FacetCell {
    pub(crate) fn try_copy(&self) -> crate::Result<Self> {
        let copy = |key: &RawKey| match key {
            RawKey::String(level) => {
                crate::data::source::copy_source_string(level).map(RawKey::String)
            }
            _ => Ok(key.clone()),
        };
        match &self.layout {
            FacetCellLayout::Single(level) => Ok(Self::single(copy(level)?)),
            FacetCellLayout::Grid { row, column } => Ok(Self::grid(copy(row)?, copy(column)?)),
        }
    }

    /// Actual original key of a single-dimensional address.
    pub fn get_single(&self) -> Option<&RawKey> {
        match &self.layout {
            FacetCellLayout::Single(level) => Some(level),
            FacetCellLayout::Grid { .. } => None,
        }
    }

    /// Actual original keys of a crossed facet address.
    pub fn get_grid(&self) -> Option<(&RawKey, &RawKey)> {
        match &self.layout {
            FacetCellLayout::Grid { row, column } => Some((row, column)),
            FacetCellLayout::Single(_) => None,
        }
    }

    /// String level of a single-dimensional facet address.
    pub fn single_level(&self) -> Option<&str> {
        match self.get_single()? {
            RawKey::String(level) => Some(level),
            _ => None,
        }
    }
    /// String row and column levels of a crossed facet address.
    pub fn grid_levels(&self) -> Option<(&str, &str)> {
        match self.get_grid()? {
            (RawKey::String(row), RawKey::String(column)) => Some((row, column)),
            _ => None,
        }
    }
    /// Select one actual level of a row, column, or wrapped facet.
    #[must_use]
    pub fn single(level: impl Into<RawKey>) -> Self {
        Self {
            layout: FacetCellLayout::Single(level.into()),
        }
    }

    /// Select one actual row-by-column facet cell.
    #[must_use]
    pub fn grid(row: impl Into<RawKey>, column: impl Into<RawKey>) -> Self {
        Self {
            layout: FacetCellLayout::Grid {
                row: row.into(),
                column: column.into(),
            },
        }
    }

    pub(crate) const fn dimensions(&self) -> usize {
        match self.layout {
            FacetCellLayout::Single(_) => 1,
            FacetCellLayout::Grid { .. } => 2,
        }
    }

    fn validate(&self) -> Result<(), Error> {
        let key = |role, key: &RawKey| match key {
            RawKey::String(value) => validate_text(role, value),
            _ => Ok(()),
        };
        match &self.layout {
            FacetCellLayout::Single(level) => key("facet level", level),
            FacetCellLayout::Grid { row, column } => {
                key("facet row level", row)?;
                key("facet column level", column)
            }
        }
    }
}

impl From<&str> for FacetCell {
    fn from(level: &str) -> Self {
        Self::single(level)
    }
}
impl From<String> for FacetCell {
    fn from(level: String) -> Self {
        Self::single(level)
    }
}
impl From<RawKey> for FacetCell {
    fn from(level: RawKey) -> Self {
        Self::single(level)
    }
}
impl<R: Into<RawKey>, C: Into<RawKey>> From<(R, C)> for FacetCell {
    fn from((row, column): (R, C)) -> Self {
        Self::grid(row, column)
    }
}

/// Marker for a significance mark attached to one rendered target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Attached;

/// Marker for a pairwise significance bracket between two rendered targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pairwise;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SignificanceAnnotation {
    Attached {
        target: SignificanceTarget,
        mark: SignificanceMark,
        facet: Option<FacetCell>,
    },
    Pairwise {
        endpoint_a: SignificanceTarget,
        endpoint_b: SignificanceTarget,
        mark: SignificanceMark,
        facet: Option<FacetCell>,
    },
}

/// One caller-owned significance annotation with a compile-time placement.
#[derive(Debug, Clone, PartialEq)]
pub struct Significance<P> {
    annotation: SignificanceAnnotation,
    placement: PhantomData<P>,
}

impl Significance<Attached> {
    /// Place one significance mark at a categorical target.
    #[must_use]
    pub fn at(target: impl Into<SignificanceTarget>, mark: SignificanceMark) -> Self {
        Self {
            annotation: SignificanceAnnotation::Attached {
                target: target.into(),
                mark,
                facet: None,
            },
            placement: PhantomData,
        }
    }
}

impl Significance<Pairwise> {
    /// Draw one pairwise bracket between two categorical targets.
    #[must_use]
    pub fn between(
        endpoint_a: impl Into<SignificanceTarget>,
        endpoint_b: impl Into<SignificanceTarget>,
        mark: SignificanceMark,
    ) -> Self {
        Self {
            annotation: SignificanceAnnotation::Pairwise {
                endpoint_a: endpoint_a.into(),
                endpoint_b: endpoint_b.into(),
                mark,
                facet: None,
            },
            placement: PhantomData,
        }
    }
}

impl<P> Significance<P> {
    /// Restrict this annotation to one exact configured facet cell.
    #[must_use]
    pub fn facet(mut self, cell: FacetCell) -> Self {
        *self.annotation.facet_mut() = Some(cell);
        self
    }

    pub(crate) fn into_annotation(self) -> SignificanceAnnotation {
        self.annotation
    }
}

impl SignificanceAnnotation {
    pub(crate) const fn mark(&self) -> SignificanceMark {
        match self {
            Self::Attached { mark, .. } | Self::Pairwise { mark, .. } => *mark,
        }
    }

    pub(crate) fn at_target(&self) -> Option<&SignificanceTarget> {
        match self {
            Self::Attached { target, .. } => Some(target),
            Self::Pairwise { .. } => None,
        }
    }

    pub(crate) fn endpoints(&self) -> Option<(&SignificanceTarget, &SignificanceTarget)> {
        match self {
            Self::Attached { .. } => None,
            Self::Pairwise {
                endpoint_a,
                endpoint_b,
                ..
            } => Some((endpoint_a, endpoint_b)),
        }
    }

    pub(crate) const fn facet_cell(&self) -> Option<&FacetCell> {
        match self {
            Self::Attached { facet, .. } | Self::Pairwise { facet, .. } => facet.as_ref(),
        }
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        self.mark().glyph()?;
        match self {
            Self::Attached { target, .. } => validate_target(target)?,
            Self::Pairwise {
                endpoint_a,
                endpoint_b,
                ..
            } => {
                validate_target(endpoint_a)?;
                validate_target(endpoint_b)?;
                if endpoint_a == endpoint_b {
                    return Err(Error::Data(
                        "significance comparison endpoints must be different".into(),
                    ));
                }
            }
        }
        if let Some(cell) = self.facet_cell() {
            cell.validate()?;
        }
        Ok(())
    }

    fn facet_mut(&mut self) -> &mut Option<FacetCell> {
        match self {
            Self::Attached { facet, .. } | Self::Pairwise { facet, .. } => facet,
        }
    }
}

fn validate_target(target: &SignificanceTarget) -> Result<(), Error> {
    validate_text("target category", target.category_name())?;
    if let Some(series) = target.series_name() {
        validate_text("target series", series)?;
    }
    Ok(())
}

fn validate_text(role: &str, value: &str) -> Result<(), Error> {
    if value.trim().is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        return Err(Error::Data(format!(
            "significance {role} must be nonempty, trimmed, and free of control characters"
        )));
    }
    Ok(())
}
