//! Closed semantic inputs and configuration types for integer-grid Waffle plots.

use crate::{
    data::{ExactInteger, IntegerValues, RawKey},
    CategoryValues, Error, NumericValues, Result,
};

/// Upper bound on total cells in one waffle grid to prevent unbounded allocation.
pub(crate) const MAX_WAFFLE_CELLS: usize = 1_000_000;

/// Rounding policy for allocating continuous mass to integer waffle cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum WaffleRounding {
    /// Hamilton / largest-remainder allocation using exact remainders and original
    /// category order for ties (default).
    #[default]
    LargestRemainder,
    /// Independent per-category round-half-to-even (requires explicit `unit_value`).
    Nearest,
    /// Independent per-category floor toward zero (requires explicit `unit_value`).
    Floor,
    /// Independent per-category ceiling away from zero (requires explicit `unit_value`).
    Ceil,
}

impl WaffleRounding {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LargestRemainder => "largest_remainder",
            Self::Nearest => "nearest",
            Self::Floor => "floor",
            Self::Ceil => "ceil",
        }
    }

    /// Resolve a canonical spelling for recipes and language bindings.
    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "largest_remainder" => Some(Self::LargestRemainder),
            "nearest" => Some(Self::Nearest),
            "floor" => Some(Self::Floor),
            "ceil" => Some(Self::Ceil),
            _ => None,
        }
    }
}

/// Traversal order used to place allocated cells onto the waffle grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum WaffleOrder {
    /// Fill across each row before advancing to the next row (default).
    #[default]
    RowMajor,
    /// Fill down/up each column before advancing to the next column.
    ColumnMajor,
}

impl WaffleOrder {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RowMajor => "row_major",
            Self::ColumnMajor => "column_major",
        }
    }

    /// Resolve a canonical spelling for recipes and language bindings.
    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "row_major" => Some(Self::RowMajor),
            "column_major" => Some(Self::ColumnMajor),
            _ => None,
        }
    }
}

/// Starting corner from which waffle cells are placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum WaffleStart {
    /// Start at the top-left corner of the grid (default).
    #[default]
    TopLeft,
    /// Start at the top-right corner of the grid.
    TopRight,
    /// Start at the bottom-left corner of the grid.
    BottomLeft,
    /// Start at the bottom-right corner of the grid.
    BottomRight,
}

impl WaffleStart {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopRight => "top_right",
            Self::BottomLeft => "bottom_left",
            Self::BottomRight => "bottom_right",
        }
    }

    /// Resolve a canonical spelling for recipes and language bindings.
    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "top_left" => Some(Self::TopLeft),
            "top_right" => Some(Self::TopRight),
            "bottom_left" => Some(Self::BottomLeft),
            "bottom_right" => Some(Self::BottomRight),
            _ => None,
        }
    }
}

/// Closed semantic input for a standalone waffle plot.
///
/// Choose either exact integer counts ([`WaffleInput::counts`]) or continuous
/// nonnegative mass ([`WaffleInput::mass`]); categories are never expanded into
/// synthetic observation rows.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum WaffleInput {
    /// Direct exact nonnegative integer cell counts per category.
    Counts {
        /// Ordered unique category keys.
        categories: CategoryValues,
        /// Exact nonnegative integer count for each category.
        counts: IntegerValues,
    },
    /// Finite nonnegative continuous mass per category allocated to integer cells.
    Mass {
        /// Ordered unique category keys.
        categories: CategoryValues,
        /// Finite nonnegative mass for each category (may carry an additive physical unit).
        mass: NumericValues,
    },
}

impl WaffleInput {
    /// Construct a waffle input from ordered categories and exact integer counts.
    #[must_use]
    pub fn counts(categories: CategoryValues, counts: IntegerValues) -> Self {
        Self::Counts { categories, counts }
    }

    /// Construct a waffle input from ordered categories and continuous nonnegative mass.
    #[must_use]
    pub fn mass(categories: CategoryValues, mass: NumericValues) -> Self {
        Self::Mass { categories, mass }
    }

    /// Ordered category column.
    #[must_use]
    pub const fn categories(&self) -> &CategoryValues {
        match self {
            Self::Counts { categories, .. } | Self::Mass { categories, .. } => categories,
        }
    }

    /// Exact count column, if constructed in exact-counts mode.
    #[must_use]
    pub const fn exact_counts(&self) -> Option<&IntegerValues> {
        match self {
            Self::Counts { counts, .. } => Some(counts),
            Self::Mass { .. } => None,
        }
    }

    /// Continuous mass column, if constructed in mass mode.
    #[must_use]
    pub const fn mass_values(&self) -> Option<&NumericValues> {
        match self {
            Self::Mass { mass, .. } => Some(mass),
            Self::Counts { .. } => None,
        }
    }

    /// Whether this input uses exact integer counts rather than mass quota allocation.
    #[must_use]
    pub const fn is_exact_counts(&self) -> bool {
        matches!(self, Self::Counts { .. })
    }

    /// Number of supplied category entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.categories().len()
    }

    /// Whether no category entries were supplied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.categories().is_empty()
    }

    /// Find the exact supplied count for a category key (exact-counts mode only).
    pub(crate) fn exact_count_for_key(&self, key: &RawKey) -> Option<Result<usize>> {
        let Self::Counts { categories, counts } = self else {
            return None;
        };
        let slot = (0..categories.len()).find(|&i| {
            categories
                .key_at(i)
                .is_some_and(|candidate| &candidate == key)
        })?;
        let raw = counts.get(slot).flatten()?;
        Some(checked_waffle_exact_count(raw, "waffle exact count"))
    }
}

pub(crate) fn check_dimension(n: usize) -> Result<()> {
    if !(1..=MAX_WAFFLE_CELLS).contains(&n) {
        return Err(Error::Data(
            format!("waffle: grid dimension {n} outside 1..={MAX_WAFFLE_CELLS}").into(),
        ));
    }
    Ok(())
}
pub(crate) fn capacity(r: usize, c: usize) -> Result<usize> {
    check_dimension(r)?;
    check_dimension(c)?;
    r.checked_mul(c)
        .filter(|&n| n <= MAX_WAFFLE_CELLS)
        .ok_or_else(|| {
            Error::Data(
                format!("waffle: {r} x {c} exceeds grid limit of {MAX_WAFFLE_CELLS}").into(),
            )
        })
}
/// Configuration for a standalone waffle plot.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WaffleSpec {
    pub(crate) rows: Option<usize>,
    pub(crate) columns: Option<usize>,
    pub(crate) unit: Option<crate::units::Unit>,
    pub(crate) unit_value: Option<f64>,
    pub(crate) rounding: WaffleRounding,
    pub(crate) explicit_rounding: bool,
    pub(crate) order: WaffleOrder,
    pub(crate) start: WaffleStart,
    pub(crate) gap: f64,
}

impl Default for WaffleSpec {
    fn default() -> Self {
        Self {
            rows: None,
            columns: None,
            unit: None,
            unit_value: None,
            rounding: WaffleRounding::LargestRemainder,
            explicit_rounding: false,
            order: WaffleOrder::RowMajor,
            start: WaffleStart::TopLeft,
            gap: 0.12,
        }
    }
}

impl WaffleSpec {
    fn validate_grid(&self) -> Result<()> {
        if !self.gap.is_finite() || !(0.0..1.0).contains(&self.gap) {
            return Err(Error::Data(
                format!("waffle: gap must be finite and in [0, 1); got {}", self.gap).into(),
            ));
        }
        for dimension in [self.rows, self.columns].into_iter().flatten() {
            check_dimension(dimension)?;
        }
        if self.rows.is_none() && self.columns.is_none() {
            return Err(Error::Data(
                "waffle: at least one of rows or columns must be specified".into(),
            ));
        }
        if let (Some(r), Some(c)) = (self.rows, self.columns) {
            capacity(r, c)?;
        }
        Ok(())
    }

    /// Validate configuration invariants against the supplied waffle input.
    pub(crate) fn validate(&self, input: &WaffleInput) -> Result<()> {
        input
            .categories()
            .validate_discrete_keys("waffle category")?;
        self.validate_grid()?;
        if let Some(uv) = self.unit_value.filter(|v| !v.is_finite() || *v <= 0.0) {
            return Err(Error::Data(
                format!("waffle: unit_value must be finite and positive; got {uv}").into(),
            ));
        }

        match input {
            WaffleInput::Counts { categories, counts } => {
                if categories.len() != counts.len() {
                    return Err(Error::Data(
                        format!(
                            "waffle: category length ({}) does not match count length ({})",
                            categories.len(),
                            counts.len()
                        )
                        .into(),
                    ));
                }
                if categories.is_empty() {
                    return Err(Error::Data("waffle: requires at least one category".into()));
                }
                if self.unit_value.is_some() {
                    return Err(Error::Data(
                        "waffle: unit_value applies only to mass mode, not exact counts".into(),
                    ));
                }
                if self.explicit_rounding {
                    return Err(Error::Data(
                        format!(
                            "waffle: rounding {:?} applies only to mass mode with unit_value",
                            self.rounding.as_str()
                        )
                        .into(),
                    ));
                }
            }
            WaffleInput::Mass { categories, mass } => {
                if categories.len() != mass.len() {
                    return Err(Error::Data(
                        format!(
                            "waffle: category length ({}) does not match mass length ({})",
                            categories.len(),
                            mass.len()
                        )
                        .into(),
                    ));
                }
                if categories.is_empty() {
                    return Err(Error::Data("waffle: requires at least one category".into()));
                }
                if mass.variable_units().is_some() {
                    return Err(Error::Data(
                        "waffle mass requires one common additive unit".into(),
                    ));
                }
                if let Some(unit) = mass.get_unit().filter(|u| !u.is_additive()) {
                    return Err(Error::Data(
                            format!(
                                "waffle: mass unit {:?} is not additive and cannot be summed for proportions",
                                unit.expression()
                            )
                            .into(),
                        ));
                }
                if self.unit_value.is_none() {
                    if self.rows.is_none() || self.columns.is_none() {
                        return Err(Error::Data(
                            "waffle: mass mode without unit_value requires both rows and columns"
                                .into(),
                        ));
                    }
                    if self.rounding != WaffleRounding::LargestRemainder {
                        return Err(Error::Data(
                            format!(
                                "waffle: rounding {:?} requires an explicit unit_value",
                                self.rounding.as_str()
                            )
                            .into(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Convert an `ExactInteger` count to a checked nonnegative `usize` bounded by `MAX_WAFFLE_CELLS`.
pub(crate) fn checked_waffle_exact_count(value: &ExactInteger, context: &str) -> Result<usize> {
    if value.is_negative() {
        return Err(Error::Data(
            format!("{context}: negative count is not allowed").into(),
        ));
    }
    let Some(n) = value.to_usize() else {
        return Err(Error::Data(
            format!(
                "{context}: count exceeds maximum supported waffle cell limit ({MAX_WAFFLE_CELLS})"
            )
            .into(),
        ));
    };
    if n > MAX_WAFFLE_CELLS {
        return Err(Error::Data(
            format!("{context}: count {n} exceeds maximum waffle cell limit ({MAX_WAFFLE_CELLS})")
                .into(),
        ));
    }
    Ok(n)
}
