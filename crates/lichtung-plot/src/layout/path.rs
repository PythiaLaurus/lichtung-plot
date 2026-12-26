//! Typed addresses of actual configured plotting regions.

use crate::{data::RawKey, layout::FacetCell};

/// One scientific region of a marginal plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MarginalRegion {
    /// Joint observations in the central region.
    Joint,
    /// Upper marginal distribution.
    Top,
    /// Right-hand marginal distribution.
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum PanelStep {
    Cell(usize, usize),
    Free(usize),
    Named(String),
    Facet(FacetCell),
    Matrix(RawKey, RawKey),
    Marginal(MarginalRegion),
    UpsetAttribute(usize),
    Inset(usize),
    ComponentRail(usize),
    FloatingComponent(usize),
}

impl PanelStep {
    pub(crate) fn try_clone(&self) -> crate::Result<Self> {
        crate::operation::checkpoint()?;
        Ok(match self {
            Self::Cell(row, column) => Self::Cell(*row, *column),
            Self::Free(id) => Self::Free(*id),
            Self::Named(name) => Self::Named(crate::data::source::copy_source_string(name)?),
            Self::Facet(cell) => Self::Facet(cell.try_copy()?),
            Self::Matrix(x, y) => Self::Matrix(x.clone(), y.clone()),
            Self::Marginal(region) => Self::Marginal(*region),
            Self::UpsetAttribute(index) => Self::UpsetAttribute(*index),
            Self::Inset(slot) => Self::Inset(*slot),
            Self::FloatingComponent(index) => Self::FloatingComponent(*index),
            Self::ComponentRail(rail) => Self::ComponentRail(*rail),
        })
    }
}

/// A typed path through the actual plotting and composition regions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct PanelPath(Vec<PanelStep>);

impl std::borrow::Borrow<[PanelStep]> for PanelPath {
    fn borrow(&self) -> &[PanelStep] {
        self.steps()
    }
}

impl PanelPath {
    /// The root of this configuration.
    pub const fn root() -> Self {
        Self(Vec::new())
    }

    /// Whether this path names the root itself.
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// Select a zero-based Canvas anchor in the current grid.
    #[must_use]
    pub fn panel(mut self, row: usize, column: usize) -> Self {
        self.0.push(PanelStep::Cell(row, column));
        self
    }

    /// Select the uniquely named anchor of the current Canvas grid.
    #[must_use]
    pub fn panel_named(mut self, name: impl Into<String>) -> Self {
        self.0.push(PanelStep::Named(name.into()));
        self
    }

    /// Select an actual facet's original level or level pair.
    #[must_use]
    pub fn facet(mut self, key: impl Into<FacetCell>) -> Self {
        self.0.push(PanelStep::Facet(key.into()));
        self
    }

    /// Select a matrix region by its two original variable identities.
    #[must_use]
    pub fn matrix(mut self, x: impl Into<RawKey>, y: impl Into<RawKey>) -> Self {
        self.0.push(PanelStep::Matrix(x.into(), y.into()));
        self
    }

    /// Select an actual marginal region.
    #[must_use]
    pub fn marginal(mut self, region: MarginalRegion) -> Self {
        self.0.push(PanelStep::Marginal(region));
        self
    }

    /// Select an actual UpSet attribute sub-panel by zero-based declaration index.
    #[must_use]
    pub fn upset_attribute(mut self, index: usize) -> Self {
        self.0.push(PanelStep::UpsetAttribute(index));
        self
    }

    /// Select one original inset child by its zero-based declaration slot.
    #[must_use]
    pub fn inset(mut self, index: usize) -> Self {
        self.0.push(PanelStep::Inset(index));
        self
    }

    pub(crate) fn free_panel(mut self, id: usize) -> Self {
        self.0.push(PanelStep::Free(id));
        self
    }

    pub(crate) fn floating_component(mut self, index: usize) -> Self {
        self.0.push(PanelStep::FloatingComponent(index));
        self
    }

    pub(crate) fn component_rail(mut self, index: usize) -> Self {
        self.0.push(PanelStep::ComponentRail(index));
        self
    }

    /// A mounted declaration keeps its overrides relative to its own root.
    /// Only a row partition adds a facet step below the declaring panel.
    pub(crate) fn local_to(&self, declaration: &Self) -> Self {
        Self::from_steps(
            self.steps()
                .strip_prefix(declaration.steps())
                .unwrap_or(self.steps()),
        )
    }

    pub(crate) fn steps(&self) -> &[PanelStep] {
        &self.0
    }

    pub(crate) fn common_ancestor(&self, other: &Self) -> crate::Result<Self> {
        let shared = self.0.iter().zip(&other.0).take_while(|(a, b)| a == b);
        crate::data::source::collect_source(shared.map(|(step, _)| step.try_clone())).map(Self)
    }

    pub(crate) fn from_steps(steps: &[PanelStep]) -> Self {
        Self(steps.to_vec())
    }

    pub(crate) fn from_steps_owned(steps: Vec<PanelStep>) -> Self {
        Self(steps)
    }

    pub(crate) fn try_clone(&self) -> crate::Result<Self> {
        let mut steps = Vec::new();
        crate::data::source::reserve_source(&mut steps, self.0.len())?;
        for step in &self.0 {
            steps.push(step.try_clone()?);
        }
        Ok(Self(steps))
    }

    /// Separate an independent panel's mount from its local child path.
    #[doc(hidden)]
    #[must_use]
    pub fn split_facet(&self) -> Option<(Self, Self)> {
        let [PanelStep::Facet(cell), rest @ ..] = self.steps() else {
            return None;
        };
        Some((Self::root().facet(cell.clone()), Self::from_steps(rest)))
    }

    /// Split one leading regional mount from its local child path.
    #[doc(hidden)]
    #[must_use]
    pub fn split_region(&self) -> Option<(Self, Self)> {
        let [region
        @ (PanelStep::Marginal(_) | PanelStep::Matrix(..) | PanelStep::UpsetAttribute(_)), rest @ ..] =
            self.steps()
        else {
            return None;
        };
        Some((
            Self::from_steps(std::slice::from_ref(region)),
            Self::from_steps(rest),
        ))
    }

    /// Split one leading original inset slot and the remaining suffix.
    #[doc(hidden)]
    #[must_use]
    pub fn split_inset(&self) -> Option<(usize, Self)> {
        let [PanelStep::Inset(slot), rest @ ..] = self.steps() else {
            return None;
        };
        Some((*slot, Self::from_steps(rest)))
    }

    /// Concatenate this path with a suffix.
    #[doc(hidden)]
    #[must_use]
    pub fn prefixed(&self, suffix: &Self) -> Self {
        if self.0.is_empty() {
            return suffix.clone();
        }
        let mut steps = Vec::with_capacity(self.0.len() + suffix.0.len());
        steps.extend_from_slice(&self.0);
        steps.extend_from_slice(&suffix.0);
        Self(steps)
    }
}

impl From<(usize, usize)> for PanelPath {
    fn from((row, column): (usize, usize)) -> Self {
        Self::root().panel(row, column)
    }
}

impl From<&str> for PanelPath {
    fn from(name: &str) -> Self {
        Self::root().panel_named(name)
    }
}

impl From<String> for PanelPath {
    fn from(name: String) -> Self {
        Self::root().panel_named(name)
    }
}

impl From<&PanelPath> for PanelPath {
    fn from(path: &PanelPath) -> Self {
        path.clone()
    }
}

/// Relative paint-order target for same-level free Canvas panels.
///
/// The first painted panel is at the bottom; the last painted panel is on top.
/// Anchors address current-level free panels by canonical path or unique name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PanelOrder {
    /// Place at the top (last painted) of the free-panel order.
    #[default]
    Above,
    /// Place at the bottom (first painted) of the free-panel order.
    Below,
    /// Place immediately behind (before) the anchored free panel.
    Before(PanelPath),
    /// Place immediately in front of (after) the anchored free panel.
    After(PanelPath),
}

impl PanelOrder {
    /// Place immediately behind `anchor` in paint order.
    #[must_use]
    pub fn before(anchor: impl Into<PanelPath>) -> Self {
        Self::Before(anchor.into())
    }

    /// Place immediately in front of `anchor` in paint order.
    #[must_use]
    pub fn after(anchor: impl Into<PanelPath>) -> Self {
        Self::After(anchor.into())
    }
}
