//! Explicit source units, exact selectors and immutable prepared lookup.

use std::sync::Arc;

use super::{collect_input, numeric_key, validated_alpha, AlphaValues};
use crate::data::source::{collect_source, sort_source_by, source_arc};
use crate::{
    data::{Bounds, KeyColumns, KeyValues, NamedKeyValues, RawKey, RawKeyValues},
    CategoryValues, Error, Result,
};

/// One complete explicit alpha-unit binding for a Plot paint target.
///
/// Default is [`Self::theme`]. Observation values align with all original input
/// slots, independently of diagnostic [`crate::data::SourceRows`] IDs. Series/aggregate
/// values are explicitly keyed; they are never reduced from observation alpha.
/// Each actual unit must resolve before fonts, even when its alpha is zero.
///
/// ```
/// use lichtung_plot::{CategoryValues, scales::{AlphaEncoding, AlphaValues}};
/// let strokes = AlphaEncoding::keyed(
///     [CategoryValues::new("series", ["control", "treated"])?],
///     AlphaValues::new("reliability", [0.5, 0.9])?,
/// )?;
/// assert!(!strokes.is_theme());
/// assert_eq!(strokes.values().unwrap().get(1), Some(0.9));
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// ```compile_fail
/// use lichtung_plot::scales::AlphaEncoding;
/// fn private(value: AlphaEncoding) { let _ = value.binding; }
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlphaEncoding {
    binding: Binding,
}

#[derive(Debug, Clone, Default, PartialEq)]
enum Binding {
    #[default]
    Theme,
    Fixed(f64),
    Observations(AlphaValues),
    Single(AlphaValues),
    Keyed(Arc<SelectorTable>, AlphaValues),
    Bins(Arc<BinTable>, AlphaValues),
}

impl Eq for Binding {}

#[derive(Debug)]
struct SelectorTable {
    columns: KeyColumns,
    member_keys: Option<RawKeyValues>,
    fields: Vec<RawKey>,
    rows: Vec<Vec<Vec<u8>>>,
    order: Vec<usize>,
}

#[derive(Debug, PartialEq, Eq)]
struct BinTable {
    facets: SelectorTable,
    original_bounds: Bounds,
    member_keys: RawKeyValues,
    bounds: Vec<[u64; 2]>,
    order: Vec<usize>,
}

impl PartialEq for SelectorTable {
    fn eq(&self, other: &Self) -> bool {
        self.fields == other.fields
            && self.rows == other.rows
            && self.order == other.order
            && self.columns.len() == other.columns.len()
            && self.columns.columns().iter().all(|column| {
                other
                    .columns
                    .get(&column.key)
                    .is_ok_and(|values| *values == column.values)
            })
    }
}

impl Eq for SelectorTable {}

/// Scientific unit granularity explained by an automatic alpha mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AlphaUnitKind {
    /// Individual observations or heatmap cells.
    Observation,
    /// Keyed series or groups.
    Series,
    /// Keyed category or summary aggregates.
    Aggregate,
    /// Histogram bins.
    Bin,
    /// A single aggregate layer or curve.
    Single,
}

impl AlphaUnitKind {
    /// Canonical lowercase spelling used by titles and diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Observation => "observation",
            Self::Series => "series",
            Self::Aggregate => "aggregate",
            Self::Bin => "bin",
            Self::Single => "single",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedAlpha {
    encoding: AlphaEncoding,
    unit: AlphaUnitKind,
    original_len: usize,
    target: Option<super::AlphaTarget>,
}

/// Retain the selected declaration member, if any, independently of its coefficient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResolvedAlpha {
    pub(crate) index: Option<usize>,
    pub(crate) alpha: f64,
}

impl Eq for ResolvedAlpha {}

impl TryFrom<f64> for AlphaEncoding {
    type Error = Error;

    fn try_from(value: f64) -> Result<Self> {
        Self::fixed(value)
    }
}

impl From<AlphaValues> for AlphaEncoding {
    fn from(values: AlphaValues) -> Self {
        Self::observations(values)
    }
}

impl AlphaEncoding {
    /// Reset a target to its independently owned normal role/exact paint alpha.
    #[must_use]
    pub const fn theme() -> Self {
        Self {
            binding: Binding::Theme,
        }
    }

    /// Replace the target's opacity with one fixed, validated coefficient.
    pub fn fixed(alpha: f64) -> Result<Self> {
        Ok(Self {
            binding: Binding::Fixed(validated_alpha(alpha)?),
        })
    }

    /// Inspect a fixed coefficient, independently of any bound data.
    #[must_use]
    pub const fn get_fixed(&self) -> Option<f64> {
        match self.binding {
            Binding::Fixed(alpha) => Some(alpha),
            _ => None,
        }
    }

    /// Bind coefficients to every original observation/record slot, including filtered rows.
    #[must_use]
    pub fn observations(values: AlphaValues) -> Self {
        Self {
            binding: Binding::Observations(values),
        }
    }

    /// Only the observations of this facet enter the numeric conversion.
    /// Selection slots retain the original indexing of the materialized
    /// coefficients.
    pub(crate) fn select_scale_rows(&mut self, slots: &[usize]) -> Result<()> {
        let Binding::Observations(values) = &mut self.binding else {
            return Err(Error::Data(
                "facet-local alpha requires observation values".into(),
            ));
        };
        match &mut Arc::make_mut(&mut values.data).members {
            super::AlphaMembers::Numeric(source) | super::AlphaMembers::Threshold(source, _) => {
                source.select_scale_rows(slots)
            }
            _ => Err(Error::Data("alpha requires a numeric mapping".into())),
        }
    }

    pub(crate) fn convert_measurement(
        &mut self,
        target: &crate::units::Unit,
        relation: Option<crate::units::Equivalency>,
    ) -> Result<()> {
        match &mut self.binding {
            Binding::Theme | Binding::Fixed(_) => {
                Err(Error::Data("alpha has no numeric mapping".into()))
            }
            Binding::Observations(v)
            | Binding::Single(v)
            | Binding::Keyed(_, v)
            | Binding::Bins(_, v) => v.convert_measurement(target, relation),
        }
    }

    /// Borrow underlying mapped [`AlphaValues`], or `None` for theme/fixed alpha.
    #[must_use]
    pub(crate) const fn mapped_values(&self) -> Option<&AlphaValues> {
        match &self.binding {
            Binding::Theme | Binding::Fixed(_) => None,
            Binding::Observations(v)
            | Binding::Single(v)
            | Binding::Keyed(_, v)
            | Binding::Bins(_, v) => Some(v),
        }
    }

    /// Explicitly broadcast exactly one value to every actual target unit.
    pub fn single(values: AlphaValues) -> Result<Self> {
        if values.len() != 1 {
            return Err(Error::Data(
                "single alpha requires exactly one value".into(),
            ));
        }
        Ok(Self {
            binding: Binding::Single(values),
        })
    }

    /// Bind explicit actual series/aggregate tuples to aligned values.
    ///
    /// Require at least one unique named, nonnull selector column and unique
    /// complete tuples. Column order is canonicalized by raw field name. During
    /// attachment, fields must include all actual unit keys and may additionally
    /// select owning facets. Lookup is exact, without partial-key fallback; unused
    /// pooled tuples create no marks, guide text or font requirements.
    pub fn keyed(
        keys: impl IntoIterator<Item = CategoryValues>,
        values: AlphaValues,
    ) -> Result<Self> {
        let mut table = SelectorTable::new(keys, values.len())?;
        if table.fields.is_empty() {
            return Err(Error::Data(
                "keyed alpha requires at least one selector field".into(),
            ));
        }
        if table
            .order
            .windows(2)
            .any(|pair| table.rows[pair[0]] == table.rows[pair[1]])
        {
            return Err(Error::Data(
                "keyed alpha contains duplicate selector tuples".into(),
            ));
        }
        table.member_keys = Some(RawKeyValues::new(
            "alpha keys",
            (0..values.len()).map(|slot| {
                let keys = table
                    .columns
                    .row_keys(slot)
                    .expect("validated actual selector row");
                if let [key] = keys.as_slice() {
                    key.clone()
                } else {
                    RawKey::Tuple(keys)
                }
            }),
        )?);
        Ok(Self {
            binding: Binding::Keyed(source_arc(table)?, values),
        })
    }

    /// Bind exact Histogram intervals and optional owning facet keys to values.
    ///
    /// Each pair must be finite lower < upper; bounds, facets and alpha lengths
    /// must agree. Complete interval/facet keys must be unique. Signed zero has one
    /// identity. Actual prepared edges must match exactly; no sample reduction,
    /// edge adjustment or approximate lookup is performed.
    pub fn bins(
        bounds: Bounds,
        facets: impl IntoIterator<Item = CategoryValues>,
        values: AlphaValues,
    ) -> Result<Self> {
        if bounds.lower().len() != values.len() || bounds.upper().len() != values.len() {
            return Err(Error::Data(
                "alpha bin bounds must align with the alpha values".into(),
            ));
        }
        let facets = SelectorTable::new(facets, values.len())?;
        let original_bounds = bounds;
        let bounds = collect_source((0..values.len()).map(|index| {
            let low = original_bounds.lower().get(index).flatten();
            let high = original_bounds.upper().get(index).flatten();
            match (low, high) {
                (Some(low), Some(high)) if low.is_finite() && high.is_finite() && low < high => {
                    Ok([numeric_key(low), numeric_key(high)])
                }
                _ => Err(Error::Data(
                    format!(
                    "alpha bin at index {index} requires finite nonmissing lower < upper bounds"
                )
                    .into(),
                )),
            }
        }))?;
        let mut order = collect_source((0..values.len()).map(Ok))?;
        sort_source_by(&mut order, |a, b| {
            facets.rows[*a]
                .cmp(&facets.rows[*b])
                .then(bounds[*a].cmp(&bounds[*b]))
        })?;
        if order.windows(2).any(|pair| {
            facets.rows[pair[0]] == facets.rows[pair[1]] && bounds[pair[0]] == bounds[pair[1]]
        }) {
            return Err(Error::Data(
                "alpha bins contain duplicate exact interval/facet keys".into(),
            ));
        }
        let member_keys = RawKeyValues::new(
            "alpha bins",
            (0..values.len()).map(|slot| {
                let mut key = vec![
                    RawKey::Float(
                        original_bounds
                            .lower()
                            .get(slot)
                            .flatten()
                            .expect("validated lower bound"),
                    ),
                    RawKey::Float(
                        original_bounds
                            .upper()
                            .get(slot)
                            .flatten()
                            .expect("validated upper bound"),
                    ),
                ];
                key.extend(
                    facets
                        .columns
                        .row_keys(slot)
                        .expect("validated actual selector row"),
                );
                RawKey::Tuple(key)
            }),
        )?;
        Ok(Self {
            binding: Binding::Bins(
                source_arc(BinTable {
                    facets,
                    original_bounds,
                    member_keys,
                    bounds,
                    order,
                })?,
                values,
            ),
        })
    }

    pub(crate) fn member_keys(&self) -> Option<&RawKeyValues> {
        match &self.binding {
            Binding::Keyed(table, _) => table.member_keys.as_ref(),
            Binding::Bins(table, _) => Some(&table.member_keys),
            _ => None,
        }
    }

    /// Whether this binding uses the normal role/exact alpha without mapped values.
    #[must_use]
    pub const fn is_theme(&self) -> bool {
        matches!(self.binding, Binding::Theme)
    }

    /// A discrete key mirrors a uniform mark. A separate alpha key explains
    /// row-dependent opacity, leaving the category key at full strength.
    pub(crate) fn discrete_key_alpha(&self, role: f64) -> f64 {
        if self.is_theme() {
            role
        } else {
            self.get_fixed().unwrap_or(1.0)
        }
    }

    /// Complete owned values, or None for Theme or Fixed.
    #[must_use]
    pub const fn values(&self) -> Option<&AlphaValues> {
        match &self.binding {
            Binding::Theme | Binding::Fixed(_) => None,
            Binding::Observations(values)
            | Binding::Single(values)
            | Binding::Keyed(_, values)
            | Binding::Bins(_, values) => Some(values),
        }
    }

    /// Inspect an observation-aligned native binding.
    #[must_use]
    pub const fn get_observations(&self) -> Option<&AlphaValues> {
        match &self.binding {
            Binding::Observations(values) => Some(values),
            _ => None,
        }
    }

    /// Inspect the one actual value of an explicitly broadcast binding.
    #[must_use]
    pub const fn get_single(&self) -> Option<&AlphaValues> {
        match &self.binding {
            Binding::Single(values) => Some(values),
            _ => None,
        }
    }

    /// Read the complete supplied key columns in their original field and
    /// member order, along with their materialized coefficients.
    #[must_use]
    pub fn get_keyed(&self) -> Option<(&KeyColumns, &AlphaValues)> {
        match &self.binding {
            Binding::Keyed(table, values) => Some((&table.columns, values)),
            _ => None,
        }
    }

    /// Read the original supplied interval endpoints and facet keys.
    #[must_use]
    pub fn get_bins(&self) -> Option<(&Bounds, &KeyColumns, &AlphaValues)> {
        match &self.binding {
            Binding::Bins(table, values) => {
                Some((&table.original_bounds, &table.facets.columns, values))
            }
            _ => None,
        }
    }

    pub(crate) fn replace_mapped_values(mut self, incoming: AlphaValues) -> Result<Self> {
        let (Binding::Observations(values)
        | Binding::Single(values)
        | Binding::Keyed(_, values)
        | Binding::Bins(_, values)) = &mut self.binding
        else {
            return Err(Error::Data("opacity style requires a bound target".into()));
        };
        if values.len() != incoming.len() {
            return Err(Error::Data(
                "opacity style changed the original value domain".into(),
            ));
        }
        *values = incoming;
        Ok(self)
    }

    /// Validate even absent optional components' binding kind/schema before fonts.
    /// Actual producers resolve every consumed unit through the returned value.
    pub(crate) fn prepare(
        &self,
        unit: AlphaUnitKind,
        original_len: usize,
        required_fields: &[RawKey],
        facet_fields: &[RawKey],
    ) -> Result<PreparedAlpha> {
        match &self.binding {
            Binding::Theme | Binding::Fixed(_) | Binding::Single(_) => {}
            Binding::Observations(values) if unit == AlphaUnitKind::Observation => {
                if values.len() != original_len {
                    use crate::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
                    return Err(Error::Data(Diagnostic::new(DiagnosticKind::ShapeMismatch {
                        expected: vec![original_len], actual: vec![values.len()],
                    }, format!("observation alpha {:?} has length {}, expected all {original_len} original input slots", values.name(), values.len()))
                        .with_context(ErrorContext::new().with_operation(OperationPhase::Prepare))));
                }
            }
            Binding::Keyed(table, _)
                if matches!(unit, AlphaUnitKind::Series | AlphaUnitKind::Aggregate) =>
            {
                table.validate_schema(required_fields, facet_fields)?;
            }
            Binding::Bins(table, _) if unit == AlphaUnitKind::Bin => {
                table.facets.validate_schema(&[], facet_fields)?;
            }
            _ => {
                return Err(Error::Data(
                    format!("alpha binding does not support {unit:?} units").into(),
                ))
            }
        }
        Ok(PreparedAlpha {
            encoding: self.clone(),
            unit,
            original_len,
            target: None,
        })
    }
}

impl SelectorTable {
    fn new(keys: impl IntoIterator<Item = CategoryValues>, len: usize) -> Result<Self> {
        let keys = collect_input(keys)?;
        let columns = collect_source(keys.iter().map(|column| {
            let source = column.get_source();
            let source_field = source
                .selected_keys()
                .filter(|keys| keys.len() == 1 && source.generation().is_none())
                .and_then(|_| source.field(0));
            let values = match column.key_values() {
                KeyValues::Strings(values) => {
                    // The selector's target field is not its supplier's field.
                    // Keep the original supplying column on readback even when
                    // the target has a different name or complete raw identity.
                    KeyValues::Strings(if let Some((key, name)) = source_field {
                        values.with_field_name(&name).with_field_key(key, name)
                    } else {
                        values
                    })
                }
                KeyValues::Raw(values) => KeyValues::Raw(if let Some((_, name)) = source_field {
                    values.with_name(&name)
                } else {
                    values
                }),
            };
            Ok(NamedKeyValues {
                key: column.original_field(),
                values,
            })
        }))?;
        let mut keys = collect_source(keys.into_iter().map(|column| {
            let field = column.original_field();
            Ok((crate::data::key_bytes(&field)?, field, column))
        }))?;
        sort_source_by(&mut keys, |a, b| a.0.cmp(&b.0))?;
        let fields = collect_source(keys.iter().map(|(_, field, column)| {
            if column.len() != len {
                return Err(Error::Data(
                    format!(
                        "alpha selector {:?} has length {}, expected {len}",
                        column.name(),
                        column.len()
                    )
                    .into(),
                ));
            }
            Ok(field.clone())
        }))?;
        if fields.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(Error::Data(
                "alpha selector field names must be unique".into(),
            ));
        }
        let rows = collect_source((0..len).map(|index| {
            collect_source(keys.iter().map(|(_, _, column)| {
                let raw = column.key_at(index).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "alpha selector {:?} is missing at index {index}",
                            column.name()
                        )
                        .into(),
                    )
                })?;
                crate::data::key_bytes(&raw)
            }))
        }))?;
        let mut order = collect_source((0..len).map(Ok))?;
        sort_source_by(&mut order, |a, b| rows[*a].cmp(&rows[*b]))?;
        Ok(Self {
            columns: KeyColumns::new(columns)?,
            member_keys: None,
            fields,
            rows,
            order,
        })
    }

    fn validate_schema(&self, required: &[RawKey], facets: &[RawKey]) -> Result<()> {
        for field in &self.fields {
            if !required.contains(field) && !facets.contains(field) {
                return Err(Error::Data(
                    format!("alpha selector {field:?} is not an actual unit or owning facet field")
                        .into(),
                ));
            }
        }
        for field in required {
            if !self.fields.iter().any(|name| name == field) {
                return Err(Error::Data(
                    format!("alpha binding is missing required unit field {field:?}").into(),
                ));
            }
        }
        Ok(())
    }

    fn tuple(&self, keys: &[(RawKey, RawKey)]) -> Result<Vec<Vec<u8>>> {
        for (index, (field, value)) in keys.iter().enumerate() {
            if keys[..index]
                .iter()
                .any(|(other, raw)| other == field && raw != value)
            {
                return Err(Error::Data(
                    format!("actual alpha unit has conflicting raw values for field {field:?}")
                        .into(),
                ));
            }
        }
        collect_source(self.fields.iter().map(|field| {
            keys.iter()
                .find(|(name, _)| name == field)
                .ok_or_else(|| {
                    Error::Data(
                        format!("actual alpha unit has no value for selector field {field:?}")
                            .into(),
                    )
                })
                .and_then(|(_, raw)| crate::data::key_bytes(raw))
        }))
    }

    fn compare_row(&self, index: usize, tuple: &[Vec<u8>]) -> std::cmp::Ordering {
        self.rows[index].as_slice().cmp(tuple)
    }
}

impl PreparedAlpha {
    pub(crate) fn selector_fields(&self) -> &[RawKey] {
        match &self.encoding.binding {
            Binding::Keyed(table, _) => &table.fields,
            Binding::Bins(table, _) => &table.facets.fields,
            Binding::Theme | Binding::Fixed(_) | Binding::Observations(_) | Binding::Single(_) => {
                &[]
            }
        }
    }

    fn resolved(&self, index: usize) -> Result<Option<ResolvedAlpha>> {
        if let Some(alpha) = self.encoding.get_fixed() {
            return Ok(Some(ResolvedAlpha { index: None, alpha }));
        }
        self.encoding
            .values()
            .map(|values| {
                values
                    .get(index)
                    .map(|alpha| ResolvedAlpha {
                        index: Some(index),
                        alpha,
                    })
                    .ok_or_else(|| {
                        Error::Data(
                            format!(
                                "alpha source {:?} has no original slot {index}",
                                values.name()
                            )
                            .into(),
                        )
                    })
            })
            .transpose()
    }

    fn constant(&self) -> Option<Result<Option<ResolvedAlpha>>> {
        match &self.encoding.binding {
            Binding::Theme => Some(Ok(None)),
            Binding::Fixed(_) | Binding::Single(_) => Some(self.resolved(0)),
            _ => None,
        }
    }

    pub(crate) const fn with_target(mut self, target: super::AlphaTarget) -> Self {
        self.target = Some(target);
        self
    }

    pub(crate) const fn target(&self) -> Option<super::AlphaTarget> {
        self.target
    }

    pub(crate) fn observation_with_domain(
        &self,
        index: usize,
        source_row: usize,
        shared_domain: Option<(f64, f64)>,
    ) -> Result<Option<ResolvedAlpha>> {
        if self.unit != AlphaUnitKind::Observation {
            return Err(Error::Data(
                "alpha source requires an observation unit".into(),
            ));
        }
        if index >= self.original_len {
            return Err(Error::Data(format!(
                "alpha original slot {index} is outside length {} at diagnostic source row {source_row}",
                self.original_len,
            ).into()));
        }
        if let Some(constant) = self.constant() {
            return constant.map_err(|error| {
                Error::Data(format!("{error} at diagnostic source row {source_row}").into())
            });
        }
        if let Some((lo, hi)) = shared_domain {
            if lo.is_finite() && hi.is_finite() && lo <= hi {
                if let Some(values) = self.encoding.values() {
                    if let Some(source) = values.get_numeric_source() {
                        let mapped = match values.get_mapping() {
                            super::AlphaMapping::Linear { range, .. } => Some((range, false)),
                            super::AlphaMapping::Log10 { range, .. } => Some((range, true)),
                            _ => None,
                        };
                        if let Some((range, logarithmic)) = mapped {
                            if let Some(raw) = source.get(index).flatten() {
                                if raw.is_finite() {
                                    let frac = if raw <= lo || (hi - lo).abs() == 0.0 {
                                        0.0
                                    } else if raw >= hi {
                                        1.0
                                    } else if logarithmic {
                                        let c0 = crate::numeric::log10(lo)?;
                                        let c1 = crate::numeric::log10(hi)?;
                                        let cv = crate::numeric::log10(raw)?;
                                        if (c1 - c0).abs() == 0.0 {
                                            0.0
                                        } else {
                                            ((cv - c0) / (c1 - c0)).clamp(0.0, 1.0)
                                        }
                                    } else {
                                        ((raw - lo) / (hi - lo)).clamp(0.0, 1.0)
                                    };
                                    let alpha =
                                        validated_alpha(range[0] + frac * (range[1] - range[0]))?;
                                    return Ok(Some(ResolvedAlpha {
                                        index: Some(index),
                                        alpha,
                                    }));
                                }
                            }
                        }
                    }
                }
            }
        }
        self.resolved(index).map_err(|error| {
            Error::Data(format!("{error} at diagnostic source row {source_row}").into())
        })
    }

    pub(crate) fn observation(
        &self,
        index: usize,
        source_row: usize,
    ) -> Result<Option<ResolvedAlpha>> {
        if self.unit != AlphaUnitKind::Observation {
            return Err(Error::Data(
                "alpha source requires an observation unit".into(),
            ));
        }
        if index >= self.original_len {
            return Err(Error::Data(format!(
                "alpha original slot {index} is outside length {} at diagnostic source row {source_row}",
                self.original_len,
            ).into()));
        }
        self.constant()
            .unwrap_or_else(|| self.resolved(index))
            .map_err(|error| {
                Error::Data(format!("{error} at diagnostic source row {source_row}").into())
            })
    }

    pub(crate) fn single(&self) -> Result<Option<ResolvedAlpha>> {
        if self.unit != AlphaUnitKind::Single {
            return Err(Error::Data("alpha source requires a single unit".into()));
        }
        self.resolved(0)
    }

    pub(crate) fn keyed(&self, keys: &[(RawKey, RawKey)]) -> Result<Option<ResolvedAlpha>> {
        if !matches!(self.unit, AlphaUnitKind::Series | AlphaUnitKind::Aggregate) {
            return Err(Error::Data(
                "alpha source requires a series or aggregate unit".into(),
            ));
        }
        if let Some(value) = self.constant() {
            return value;
        }
        let Binding::Keyed(table, _) = &self.encoding.binding else {
            unreachable!("prepared keyed binding")
        };
        let tuple = table.tuple(keys)?;
        let position = table
            .order
            .binary_search_by(|&index| table.compare_row(index, &tuple))
            .map_err(|_| {
                Error::Data(
                    format!("alpha binding has no value for actual raw unit {keys:?}").into(),
                )
            })?;
        self.resolved(table.order[position])
    }

    pub(crate) fn bin(
        &self,
        bounds: (f64, f64),
        facets: &[(RawKey, RawKey)],
    ) -> Result<Option<ResolvedAlpha>> {
        if self.unit != AlphaUnitKind::Bin {
            return Err(Error::Data("alpha source requires a bin unit".into()));
        }
        if !bounds.0.is_finite() || !bounds.1.is_finite() || bounds.0 >= bounds.1 {
            return Err(Error::Data(
                "actual alpha bin must have finite lower < upper bounds".into(),
            ));
        }
        if let Some(value) = self.constant() {
            return value;
        }
        let Binding::Bins(table, _) = &self.encoding.binding else {
            unreachable!("prepared bin binding")
        };
        let tuple = table.facets.tuple(facets)?;
        let key = [numeric_key(bounds.0), numeric_key(bounds.1)];
        let position = table
            .order
            .binary_search_by(|&index| {
                table
                    .facets
                    .compare_row(index, &tuple)
                    .then(table.bounds[index].cmp(&key))
            })
            .map_err(|_| {
                Error::Data(
                    format!(
                        "alpha binding has no value for exact actual bin {bounds:?} in {facets:?}"
                    )
                    .into(),
                )
            })?;
        self.resolved(table.order[position])
    }
}

#[cfg(test)]
mod tests;
