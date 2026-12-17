//! Semantic references to automatic native legend groups and discrete members.

use std::sync::Arc;

use crate::data::RawKey;
use crate::layout::{PanelPath, PanelStep};
use crate::scales::{AlphaTarget, AlphaUnitKind, ScaleChannel};
use crate::{Error, Result};

/// Finite kinds of native legend groups addressable by a [`LegendRef`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LegendGroupKind {
    /// A section of discrete entries (categorical, paired, literal or supplemental).
    Entries,
    /// A compact swatch strip section.
    Swatches,
    /// A complete continuous colorbar group; individual ticks are not members.
    Colorbar,
    /// A complete automatic alpha explanation section.
    Alpha,
}

impl LegendGroupKind {
    /// Canonical lowercase spelling used by adapters and diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Entries => "entries",
            Self::Swatches => "swatches",
            Self::Colorbar => "colorbar",
            Self::Alpha => "alpha",
        }
    }

    /// Parse a canonical group-kind spelling.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "entries" => Ok(Self::Entries),
            "swatches" => Ok(Self::Swatches),
            "colorbar" => Ok(Self::Colorbar),
            "alpha" => Ok(Self::Alpha),
            other => Err(Error::Data(
                format!(
                    "unknown legend group kind {other:?}; expected entries, swatches, colorbar or alpha"
                )
                .into(),
            )),
        }
    }
}

pub(crate) fn legend_channel_matches(requested: ScaleChannel, actual: ScaleChannel) -> bool {
    requested == actual
        || (requested == ScaleChannel::Color
            && matches!(
                actual,
                ScaleChannel::PointColor
                    | ScaleChannel::LineColor
                    | ScaleChannel::FillColor
                    | ScaleChannel::EdgeColor
                    | ScaleChannel::TextColor
            ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LegendRefSelector {
    Entry(RawKey),
    EntryPair(Arc<[(RawKey, RawKey)]>),
    AlphaSample(RawKey),
    AlphaInterval {
        lower: Option<u64>,
        upper: Option<u64>,
    },
}

fn bound_bits(value: Option<f64>, lower: bool) -> Option<u64> {
    match value {
        Some(value) if lower && value == f64::NEG_INFINITY => None,
        Some(value) if !lower && value == f64::INFINITY => None,
        Some(value) => Some(value.to_bits()),
        None => None,
    }
}

fn bound_value(bits: Option<u64>) -> Option<f64> {
    bits.map(f64::from_bits)
}

pub(crate) fn canonical_domain_bits(value: f64) -> u64 {
    if value == 0.0 {
        0.0_f64.to_bits()
    } else {
        value.to_bits()
    }
}

fn validate_domain_bounds(kind: LegendGroupKind, min: f64, max: f64) -> Result<[u64; 2]> {
    if !min.is_finite() || !max.is_finite() {
        return Err(Error::Data(
            format!("LegendRef domain bounds must be finite; got [{min}, {max}]").into(),
        ));
    }
    match kind {
        LegendGroupKind::Colorbar => {
            if min > max {
                return Err(Error::Data(
                    format!("LegendRef colorbar domain requires min <= max; got [{min}, {max}]")
                        .into(),
                ));
            }
        }
        LegendGroupKind::Alpha => {
            if min >= max {
                return Err(Error::Data(
                    format!("LegendRef alpha domain requires min < max; got [{min}, {max}]").into(),
                ));
            }
        }
        LegendGroupKind::Entries | LegendGroupKind::Swatches => {
            return Err(Error::Data(
                format!(
                    "LegendRef domain requires group kind colorbar or alpha; got {}",
                    kind.as_str()
                )
                .into(),
            ));
        }
    }
    Ok([canonical_domain_bits(min), canonical_domain_bits(max)])
}

fn validate_raw_key(key: &RawKey, context: &str) -> Result<()> {
    match key {
        RawKey::Float(value) if !value.is_finite() => Err(Error::Data(
            format!("LegendRef {context} key must not contain a non-finite float").into(),
        )),
        RawKey::Unavailable(_) => Err(Error::Data(
            format!("LegendRef {context} key must be transferable, not Unavailable").into(),
        )),
        RawKey::Tuple(keys) => {
            for key in keys {
                validate_raw_key(key, context)?;
            }
            Ok(())
        }
        RawKey::Interval(interval) => {
            validate_raw_key(interval.left(), context)?;
            validate_raw_key(interval.right(), context)
        }
        _ => Ok(()),
    }
}

fn validate_owner_path(path: &PanelPath) -> Result<()> {
    for step in path.steps() {
        match step {
            PanelStep::Named(name) if name.is_empty() => {
                return Err(Error::Data(
                    "LegendRef owner panel name must not be empty".into(),
                ));
            }
            PanelStep::Facet(cell) => {
                if let Some(level) = cell.get_single() {
                    validate_raw_key(level, "owner facet")?;
                } else if let Some((row, column)) = cell.get_grid() {
                    validate_raw_key(row, "owner facet row")?;
                    validate_raw_key(column, "owner facet column")?;
                }
            }
            PanelStep::Matrix(x, y) => {
                validate_raw_key(x, "owner matrix")?;
                validate_raw_key(y, "owner matrix")?;
            }
            PanelStep::Cell(_, _)
            | PanelStep::Free(_)
            | PanelStep::Named(_)
            | PanelStep::Marginal(_)
            | PanelStep::Inset(_)
            | PanelStep::FloatingComponent(_)
            | PanelStep::ComponentRail(_) => {}
        }
    }
    Ok(())
}

/// A semantic reference to an automatic legend group or one of its members.
///
/// References resolve against the final owning Plot or Canvas Shared automatic
/// baseline, never against display labels, private ordinals or another Plot's
/// local guide. Use [`LegendContent::replace`](super::LegendContent::replace)
/// to mix native groups or members with authored content, or [`LegendContent::edit`](super::LegendContent::edit)
/// to address targets, anchors and inserted/replaced items; independent authored
/// legends have no automatic baseline and reject references.
///
/// ```
/// use lichtung_plot::{
///     Canvas, Color, CategoryValues, Plot, NumericValues,
///     guides::{CanvasLegendPolicy, LegendContent, LegendGroupKind, LegendRef},
/// };
/// let plot = Plot::scatter(
///     NumericValues::new("x", [1., 2.]),
///     NumericValues::new("y", [2., 1.]),
/// ).hue(CategoryValues::new("site", ["East", "West"])?);
/// let only_west = LegendRef::group(LegendGroupKind::Entries)
///     .field("site")
///     .entry("West");
/// let page = Canvas::grid(1, 1)?
///     .legend_policy(CanvasLegendPolicy::PerPlot)
///     .panel(0, 0, plot.legend_content(LegendContent::replace([only_west])?))?;
/// let _ = page;
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendRef {
    pub(crate) kind: LegendGroupKind,
    pub(crate) field: Option<RawKey>,
    pub(crate) fields: Option<Arc<[RawKey]>>,
    pub(crate) channel: Option<ScaleChannel>,
    pub(crate) target: Option<AlphaTarget>,
    pub(crate) unit: Option<AlphaUnitKind>,
    pub(crate) domain: Option<[u64; 2]>,
    pub(crate) owner: Option<PanelPath>,
    pub(crate) selector: Option<LegendRefSelector>,
}

impl LegendRef {
    /// Start a reference to automatic groups of `kind`.
    #[must_use]
    pub const fn group(kind: LegendGroupKind) -> Self {
        Self {
            kind,
            field: None,
            fields: None,
            channel: None,
            target: None,
            unit: None,
            domain: None,
            owner: None,
            selector: None,
        }
    }

    /// Referenced native group kind.
    #[must_use]
    pub const fn kind(&self) -> LegendGroupKind {
        self.kind
    }

    /// Restrict to a group with exactly this original raw field.
    ///
    /// Mutually exclusive with [`Self::fields`].
    #[must_use]
    pub fn field(mut self, field: impl Into<RawKey>) -> Self {
        self.field = Some(field.into());
        self
    }

    /// Restrict to a group with this exact ordered sequence of original raw
    /// fields (for example the group and hue fields of a paired group).
    ///
    /// Mutually exclusive with [`Self::field`].
    pub fn fields(mut self, fields: impl IntoIterator<Item = impl Into<RawKey>>) -> Result<Self> {
        let fields =
            crate::data::source::collect_source(fields.into_iter().map(|field| Ok(field.into())))?;
        if fields.is_empty() {
            return Err(Error::Data(
                "LegendRef fields require at least one field".into(),
            ));
        }
        self.fields = Some(crate::decorations::legend::discrete::shared_slice(fields)?);
        Ok(self)
    }

    /// Restrict to a group whose actual mapping channel matches `channel`.
    #[must_use]
    pub const fn channel(mut self, channel: ScaleChannel) -> Self {
        self.channel = Some(channel);
        self
    }

    /// Restrict an automatic alpha group to an exact paint target
    /// (`Point`, `Line` or `Fill`).
    ///
    /// Valid only for [`LegendGroupKind::Alpha`].
    #[must_use]
    pub const fn target(mut self, target: AlphaTarget) -> Self {
        self.target = Some(target);
        self
    }

    /// Restrict an automatic alpha group to an exact scientific unit granularity
    /// (`Observation`, `Series`, `Aggregate`, `Bin` or `Single`).
    ///
    /// Valid only for [`LegendGroupKind::Alpha`].
    #[must_use]
    pub const fn unit(mut self, unit: AlphaUnitKind) -> Self {
        self.unit = Some(unit);
        self
    }

    /// Restrict a native colorbar to its exact final semantic domain or a
    /// continuous alpha section to its exact declared domain.
    ///
    /// Endpoints must be finite and ordered (`min <= max` for colorbars,
    /// including constant single-value domains; `min < max` for continuous
    /// alpha). Zero is canonicalized (`-0.0 == 0.0`) and matching uses exact
    /// binary64 equality with no tolerance.
    pub fn domain(mut self, min: f64, max: f64) -> Result<Self> {
        self.domain = Some(validate_domain_bounds(self.kind, min, max)?);
        Ok(self)
    }

    /// Restrict to a group or member contributed by the scientific panel at `panel`.
    ///
    /// Accepts a native [`PanelPath`], a Canvas `(row, column)` grid cell or a
    /// current-scope Canvas panel name. Ownership resolves against actual
    /// scientific contributing panels (standalone root, PerPlot self, Shared
    /// participating panels and addressable facets), never display titles,
    /// ordinals or routed legend destinations.
    #[must_use]
    pub fn owner(mut self, panel: impl Into<PanelPath>) -> Self {
        self.owner = Some(panel.into());
        self
    }

    /// Select one discrete category entry by its original raw key.
    #[must_use]
    pub fn entry(mut self, value: impl Into<RawKey>) -> Self {
        self.selector = Some(LegendRefSelector::Entry(value.into()));
        self
    }

    /// Select one paired entry by its ordered `(raw field, raw key)` pairs.
    pub fn entry_pair(
        mut self,
        pairs: impl IntoIterator<Item = (impl Into<RawKey>, impl Into<RawKey>)>,
    ) -> Result<Self> {
        let pairs = crate::data::source::collect_source(
            pairs
                .into_iter()
                .map(|(field, value)| Ok((field.into(), value.into()))),
        )?;
        if pairs.is_empty() {
            return Err(Error::Data(
                "LegendRef entry_pair requires ordered field and key pairs".into(),
            ));
        }
        self.selector = Some(LegendRefSelector::EntryPair(
            crate::decorations::legend::discrete::shared_slice(pairs)?,
        ));
        Ok(self)
    }

    /// Select one alpha sample or categorical alpha member by its original raw
    /// key (never its displayed label or output coefficient).
    #[must_use]
    pub fn alpha_sample(mut self, raw: impl Into<RawKey>) -> Self {
        self.selector = Some(LegendRefSelector::AlphaSample(raw.into()));
        self
    }

    /// Select one threshold alpha interval by its original boundary endpoints.
    ///
    /// Pass `None` (or the corresponding infinite bound) for an outer
    /// unbounded interval.
    #[must_use]
    pub fn alpha_interval<L: Into<Option<f64>>, U: Into<Option<f64>>>(
        mut self,
        lower: L,
        upper: U,
    ) -> Self {
        self.selector = Some(LegendRefSelector::AlphaInterval {
            lower: bound_bits(lower.into(), true),
            upper: bound_bits(upper.into(), false),
        });
        self
    }

    /// Restrict to a single raw field, if declared.
    #[must_use]
    pub fn field_key(&self) -> Option<&RawKey> {
        self.field.as_ref()
    }

    /// Ordered raw fields, if declared.
    #[must_use]
    pub fn fields_keys(&self) -> Option<&[RawKey]> {
        self.fields.as_deref()
    }

    /// Actual channel restriction, if declared.
    #[must_use]
    pub const fn channel_value(&self) -> Option<ScaleChannel> {
        self.channel
    }

    /// Alpha paint target restriction, if declared.
    #[must_use]
    pub const fn target_value(&self) -> Option<AlphaTarget> {
        self.target
    }

    /// Scientific alpha unit restriction, if declared.
    #[must_use]
    pub const fn unit_value(&self) -> Option<AlphaUnitKind> {
        self.unit
    }

    /// Semantic domain restriction `(min, max)`, if declared.
    #[must_use]
    pub fn domain_bounds(&self) -> Option<(f64, f64)> {
        self.domain
            .map(|[min, max]| (f64::from_bits(min), f64::from_bits(max)))
    }

    pub(crate) const fn domain_bits(&self) -> Option<[u64; 2]> {
        self.domain
    }

    /// Contributing panel path restriction, if declared.
    #[must_use]
    pub fn owner_path(&self) -> Option<&PanelPath> {
        self.owner.as_ref()
    }

    /// Selected raw category key, if this is an `entry` reference.
    #[must_use]
    pub fn entry_value(&self) -> Option<&RawKey> {
        match &self.selector {
            Some(LegendRefSelector::Entry(value)) => Some(value),
            _ => None,
        }
    }

    /// Selected ordered raw field/key pairs, if this is an `entry_pair` reference.
    #[must_use]
    pub fn entry_pairs(&self) -> Option<&[(RawKey, RawKey)]> {
        match &self.selector {
            Some(LegendRefSelector::EntryPair(pairs)) => Some(pairs),
            _ => None,
        }
    }

    /// Selected raw alpha sample or category key, if declared.
    #[must_use]
    pub fn alpha_sample_value(&self) -> Option<&RawKey> {
        match &self.selector {
            Some(LegendRefSelector::AlphaSample(raw)) => Some(raw),
            _ => None,
        }
    }

    /// Selected threshold interval endpoints in original value space, if declared.
    #[must_use]
    pub fn alpha_interval_bounds(&self) -> Option<(Option<f64>, Option<f64>)> {
        match &self.selector {
            Some(LegendRefSelector::AlphaInterval { lower, upper }) => {
                Some((bound_value(*lower), bound_value(*upper)))
            }
            _ => None,
        }
    }

    pub(crate) const fn selector(&self) -> Option<&LegendRefSelector> {
        self.selector.as_ref()
    }

    /// Validate only the declarative structure; no baseline target is inspected.
    pub(crate) fn validate(&self) -> Result<()> {
        self.validate_limiters()?;
        self.validate_selector()
    }

    fn validate_limiters(&self) -> Result<()> {
        if self.field.is_some() && self.fields.is_some() {
            return Err(Error::Data(
                "LegendRef field and fields are mutually exclusive; use one raw field or an ordered field sequence"
                    .into(),
            ));
        }
        if self.fields.as_deref().is_some_and(<[RawKey]>::is_empty) {
            return Err(Error::Data(
                "LegendRef fields require at least one field".into(),
            ));
        }
        if let Some(field) = &self.field {
            validate_raw_key(field, "field")?;
        }
        if let Some(fields) = &self.fields {
            for field in fields.iter() {
                validate_raw_key(field, "field")?;
            }
        }
        if self.target.is_some() && self.kind != LegendGroupKind::Alpha {
            return Err(Error::Data(
                format!(
                    "LegendRef target requires group kind alpha; got {}",
                    self.kind.as_str()
                )
                .into(),
            ));
        }
        if self.unit.is_some() && self.kind != LegendGroupKind::Alpha {
            return Err(Error::Data(
                format!(
                    "LegendRef unit requires group kind alpha; got {}",
                    self.kind.as_str()
                )
                .into(),
            ));
        }
        if let Some([min, max]) = self.domain {
            validate_domain_bounds(self.kind, f64::from_bits(min), f64::from_bits(max))?;
            if matches!(self.selector, Some(LegendRefSelector::AlphaInterval { .. })) {
                return Err(Error::Data(
                    "LegendRef domain applies only to continuous alpha mappings and cannot be combined with alpha_interval"
                        .into(),
                ));
            }
        }
        if let Some(owner) = &self.owner {
            validate_owner_path(owner)?;
        }
        Ok(())
    }

    fn validate_selector(&self) -> Result<()> {
        let Some(selector) = &self.selector else {
            return Ok(());
        };
        match selector {
            LegendRefSelector::Entry(value) => validate_raw_key(value, "entry")?,
            LegendRefSelector::EntryPair(pairs) => {
                if pairs.len() != 2 {
                    return Err(Error::Data(
                        format!(
                            "LegendRef entry_pair requires exactly two ordered (field, key) pairs; got {}",
                            pairs.len()
                        )
                        .into(),
                    ));
                }
                for (field, value) in pairs.iter() {
                    validate_raw_key(field, "entry_pair field")?;
                    validate_raw_key(value, "entry_pair")?;
                }
            }
            LegendRefSelector::AlphaSample(raw) => validate_raw_key(raw, "alpha_sample")?,
            LegendRefSelector::AlphaInterval { .. } => {}
        }
        match (self.kind, selector) {
            (LegendGroupKind::Colorbar | LegendGroupKind::Swatches, _) => {
                return Err(Error::Data(format!(
                    "LegendRef {} group selects a complete section; ticks and swatches are not selectable members",
                    self.kind.as_str()
                )
                .into()));
            }
            (
                LegendGroupKind::Entries,
                LegendRefSelector::AlphaSample(_) | LegendRefSelector::AlphaInterval { .. },
            ) => {
                return Err(Error::Data(
                    "LegendRef alpha_sample and alpha_interval require group kind alpha".into(),
                ));
            }
            (
                LegendGroupKind::Alpha,
                LegendRefSelector::Entry(_) | LegendRefSelector::EntryPair(_),
            ) => {
                return Err(Error::Data(
                    "LegendRef entry and entry_pair require group kind entries; select an alpha member with alpha_sample or alpha_interval"
                        .into(),
                ));
            }
            _ => {}
        }
        if let LegendRefSelector::AlphaInterval { lower, upper } = selector {
            let lower_value = bound_value(*lower);
            let upper_value = bound_value(*upper);
            if lower_value.is_some_and(|value| !value.is_finite())
                || upper_value.is_some_and(|value| !value.is_finite())
            {
                return Err(Error::Data(
                    "LegendRef alpha_interval bounds must be finite ordered boundaries or open unbounded ends"
                        .into(),
                ));
            }
            if let (Some(lower), Some(upper)) = (lower_value, upper_value) {
                if lower >= upper {
                    return Err(Error::Data(
                        format!(
                            "LegendRef alpha_interval requires lower < upper; got [{lower}, {upper})"
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn validate_entry(&self) -> Result<()> {
        self.validate()?;
        if self.selector.is_none() {
            return Err(Error::Data(
                "native legend group references must select an entry or alpha member before use in LegendGroup::entries"
                    .into(),
            ));
        }
        Ok(())
    }
}
