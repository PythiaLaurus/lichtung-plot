//! Scientific result readback types for integer-grid Waffle plots.

use std::sync::Arc;

use crate::{
    data::{
        DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload, ExactInteger, IntegerValues,
        MemberAddress, RawKey, RawKeyValues, SourceMembers,
    },
    elements::ElementRef,
    plots::{WaffleOrder, WaffleRounding, WaffleStart},
    stats::results::{numeric_column, ResultDomains},
    units::Unit,
    NumericValues, Result,
};

/// One placed cell from a single waffle preparation.
///
/// In exact-counts mode, `(category, ordinal)` corresponds to a durable
/// `MemberKey::repeat(MemberKey::aggregate(category), ordinal)` identity.
/// In mass mode, this record is valid only for the same preparation and cannot
/// be used as a durable configuration address across data rebinds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaffleCell {
    category: RawKey,
    ordinal: usize,
    row: usize,
    column: usize,
}

impl WaffleCell {
    pub(crate) const fn new(category: RawKey, ordinal: usize, row: usize, column: usize) -> Self {
        Self {
            category,
            ordinal,
            row,
            column,
        }
    }

    /// Original category key owning this cell.
    #[must_use]
    pub const fn category(&self) -> &RawKey {
        &self.category
    }

    /// Zero-based repeat ordinal of this cell within its category.
    #[must_use]
    pub const fn ordinal(&self) -> usize {
        self.ordinal
    }

    /// Zero-based grid row index from top to bottom.
    #[must_use]
    pub const fn row(&self) -> usize {
        self.row
    }

    /// Zero-based grid column index from left to right.
    #[must_use]
    pub const fn column(&self) -> usize {
        self.column
    }
}

/// Prepared scientific quotas, integer cell allocations, and residuals of one waffle panel.
#[derive(Debug, Clone)]
pub struct WaffleResult(Arc<WaffleResultData>);

#[derive(Debug)]
struct WaffleResultData {
    categories: RawKeyValues,
    counts: Option<IntegerValues>,
    mass: Option<NumericValues>,
    shares: NumericValues,
    quotas: NumericValues,
    blocks: IntegerValues,
    residuals: NumericValues,
    unit: Option<Unit>,
    declared_unit_value: Option<f64>,
    value_per_block: Option<f64>,
    total_mass: Option<f64>,
    total_count: Option<ExactInteger>,
    rows: usize,
    columns: usize,
    capacity: usize,
    used_blocks: usize,
    rounding: WaffleRounding,
    order: WaffleOrder,
    start: WaffleStart,
    is_exact_counts: bool,
    cells: Arc<[WaffleCell]>,
    domains: ResultDomains,
}

impl WaffleResult {
    /// Original category keys in supplied order.
    #[must_use]
    pub fn category_keys(&self) -> &RawKeyValues {
        &self.0.categories
    }

    /// Exact supplied integer counts per category (`Some` in exact-counts mode, `None` in mass mode).
    #[must_use]
    pub fn counts(&self) -> Option<&IntegerValues> {
        self.0.counts.as_ref()
    }

    /// Supplied mass values per category in the effective display unit (`Some` in mass mode, `None` in exact-counts mode).
    #[must_use]
    pub fn mass(&self) -> Option<&NumericValues> {
        self.0.mass.as_ref()
    }

    /// Scientific proportion of each category (`v_i / sum(v)` or `n_i / sum(n)`).
    /// Entries are missing (`None`) when total exact count is zero.
    #[must_use]
    pub fn proportions(&self) -> &NumericValues {
        &self.0.shares
    }

    /// Real-valued cell quota `q_i` before integer rounding (equals exact count in exact-counts mode).
    #[must_use]
    pub fn quotas(&self) -> &NumericValues {
        &self.0.quotas
    }

    /// Allocated integer cell count per category.
    #[must_use]
    pub fn blocks(&self) -> &IntegerValues {
        &self.0.blocks
    }

    /// Rounding residual `blocks_i - q_i` per category (zero in exact-counts mode).
    #[must_use]
    pub fn rounding_errors(&self) -> &NumericValues {
        &self.0.residuals
    }

    /// Effective physical unit of the mass quantity, if declared.
    #[must_use]
    pub fn unit(&self) -> Option<&Unit> {
        self.0.unit.as_ref()
    }

    /// Explicitly declared mass per cell (`unit_value`) in the effective display unit, if set.
    #[must_use]
    pub fn declared_unit_value(&self) -> Option<f64> {
        self.0.declared_unit_value
    }

    /// Effective mass represented by one cell in the display unit (`declared_unit_value` when
    /// set, or total mass divided by capacity). Absent for counts or an unrepresentable value.
    #[must_use]
    pub fn value_per_block(&self) -> Option<f64> {
        self.0.value_per_block
    }

    /// Total mass if representable as a finite binary64 number. All original values remain available.
    #[must_use]
    pub fn total_mass(&self) -> Option<f64> {
        self.0.total_mass
    }

    /// Exact total integer count across all categories (`Some` in exact-counts mode).
    #[must_use]
    pub fn total_count(&self) -> Option<&ExactInteger> {
        self.0.total_count.as_ref()
    }

    /// Resolved number of grid rows.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.0.rows
    }

    /// Resolved number of grid columns.
    #[must_use]
    pub fn columns(&self) -> usize {
        self.0.columns
    }

    /// Total grid cell capacity (`rows * columns`).
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.0.capacity
    }

    /// Number of occupied cells (`sum(blocks)`).
    #[must_use]
    pub fn used_blocks(&self) -> usize {
        self.0.used_blocks
    }

    /// Effective rounding rule.
    #[must_use]
    pub fn rounding(&self) -> WaffleRounding {
        self.0.rounding
    }

    /// Grid placement traversal order.
    #[must_use]
    pub fn order(&self) -> WaffleOrder {
        self.0.order
    }

    /// Grid placement starting corner.
    #[must_use]
    pub fn start(&self) -> WaffleStart {
        self.0.start
    }

    /// Whether this result came from exact integer counts rather than mass quota allocation.
    #[must_use]
    pub fn is_exact_counts(&self) -> bool {
        self.0.is_exact_counts
    }

    /// Placed cells from this preparation in placement order.
    #[must_use]
    pub fn cells(&self) -> &[WaffleCell] {
        &self.0.cells
    }

    /// Actual scientific result domains.
    #[must_use]
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.0.domains.infos()
    }

    /// Original source members of one category entry in the unique domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.0.domains.members(&address.into())
    }

    /// Original source members of one category entry in the selected domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.0.domains.members_in(domain, &address.into())
    }

    pub(super) fn build(
        owner: &ElementRef,
        prepared: &super::PreparedWaffle,
        sources: &crate::input::samples::SampleSources,
    ) -> Result<Self> {
        let entries = &prepared.categories;
        let categories = prepared.category_keys.clone();
        let counts = prepared.counts.clone();
        let mass = prepared.mass.clone();
        let members = crate::data::source::collect_source(
            (0..entries.len()).map(|i| sources.members([i]).map(Some)),
        )?;
        let shares =
            crate::stats::results::nullable_column("share", entries.iter().map(|c| c.share))?;
        let quotas = numeric_column("quota", entries.iter().map(|c| c.quota))?;
        let blocks = IntegerValues::new(
            "blocks",
            entries.iter().map(|c| ExactInteger::from(c.blocks)),
        )?;
        let residuals = numeric_column("residual", entries.iter().map(|c| c.residual))?;
        let mut components = vec![
            DataComponentInfo::scientific_with_members(
                "category",
                &DataPayload::RawKeys(categories.clone()),
                &members,
            )?,
            DataComponentInfo::scientific_with_members(
                "share",
                &DataPayload::Numeric(shares.clone()),
                &members,
            )?,
            DataComponentInfo::scientific_with_members(
                "quota",
                &DataPayload::Numeric(quotas.clone()),
                &members,
            )?,
            DataComponentInfo::scientific_with_members(
                "blocks",
                &DataPayload::Integer(blocks.clone()),
                &members,
            )?,
            DataComponentInfo::scientific_with_members(
                "residual",
                &DataPayload::Numeric(residuals.clone()),
                &members,
            )?,
        ];
        if let Some(ref c) = counts {
            components.push(DataComponentInfo::scientific_with_members(
                "count",
                &DataPayload::Integer(c.clone()),
                &members,
            )?);
        }
        if let Some(ref m) = mass {
            components.push(DataComponentInfo::scientific_with_members(
                "mass",
                &DataPayload::Numeric(m.clone()),
                &members,
            )?);
        }

        let mut domains = ResultDomains::default();
        domains.push(owner, None, components, members)?;

        let cells_arc: Arc<[WaffleCell]> = crate::data::source::collect_source(
            prepared.cells.iter().map(|(_, cell)| Ok(cell.clone())),
        )?
        .into();
        Ok(Self(crate::data::source::source_arc(WaffleResultData {
            categories,
            counts,
            mass,
            shares,
            quotas,
            blocks,
            residuals,
            unit: prepared.unit.clone(),
            declared_unit_value: prepared.declared_unit_value,
            value_per_block: prepared.value_per_block,
            total_mass: prepared.total_mass,
            total_count: prepared.total_count.clone(),
            rows: prepared.rows,
            columns: prepared.columns,
            capacity: prepared.capacity,
            used_blocks: prepared.used_blocks,
            rounding: prepared.rounding,
            order: prepared.order,
            start: prepared.start,
            is_exact_counts: prepared.is_exact_counts,
            cells: cells_arc,
            domains,
        })?))
    }
}
