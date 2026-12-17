//! Font-independent continuous guide semantics. The containing frame
//! measures one assigned guide only after semantic compatibility is established.

use crate::data::category::RawField;
use crate::numeric::{format::NumericFormat, set::FormattedSet};
use crate::theme::{Color, ColorStop, ColorbarPaint, ContinuousColorScale};
use crate::Error;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MissingKey {
    pub fill: Color,
    pub outline: Option<crate::theme::OutlineTheme>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContinuousSemantics {
    pub domain: (f64, f64),
    pub selection: ContinuousColorScale,
    pub missing: Option<MissingKey>,
    pub format: Option<Arc<NumericFormat>>,
}

#[derive(Debug, Clone)]
pub(crate) struct ContinuousContributor<'v> {
    pub field: RawField,
    pub title: crate::Text,
    pub selection: ContinuousColorScale,
    pub samples: Vec<f64>,
    pub missing: Option<MissingKey>,
    pub domain: (f64, f64),
    pub exact: bool,
    pub format: Option<Arc<NumericFormat>>,
    pub channel: Option<crate::scales::ScaleChannel>,
    pub numeric: crate::numeric::source::NumericBinding<'v>,
    pub raw_windows: [Option<&'v crate::layout::RawWindow>; 2],
}

impl PartialEq for ContinuousContributor<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field
            && self.title == other.title
            && self.selection == other.selection
            && self.samples == other.samples
            && self.missing == other.missing
            && self.domain == other.domain
            && self.exact == other.exact
            && self.format == other.format
            && self
                .numeric
                .operation
                .same_operation(other.numeric.operation)
            && self.numeric.owner == other.numeric.owner
            && self
                .raw_windows
                .map(|window| window.map(|window| (window.lower.to_bits(), window.upper.to_bits())))
                == other.raw_windows.map(|window| {
                    window.map(|window| (window.lower.to_bits(), window.upper.to_bits()))
                })
    }
}

/// Keep the complete numeric set and its matching normalized positions together.
/// Finite layout may change the ramp length, never the scientific projection.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct ContinuousTicks {
    pub numeric: FormattedSet,
    pub fractions: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingContinuous {
    owner: crate::numeric::context::OwnerInfo,
    plot_id: Option<crate::orchestrator::registration::PlotOccurrenceId>,
    origin: crate::formatting::NumericRangeOrigin,
    shared: bool,
}

impl PendingContinuous {
    pub(crate) fn local(
        binding: crate::numeric::source::NumericBinding<'_>,
        origin: crate::formatting::NumericRangeOrigin,
    ) -> crate::Result<Self> {
        Ok(Self {
            owner: binding.owner.try_copy()?,
            plot_id: binding.plot_id.cloned(),
            origin,
            shared: false,
        })
    }

    pub(crate) fn shared(owner: &crate::numeric::context::OwnerInfo) -> crate::Result<Self> {
        Ok(Self {
            owner: owner.try_copy()?,
            plot_id: None,
            origin: crate::formatting::NumericRangeOrigin::ParentResolved,
            shared: true,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SharedTicksMaterialization {
    Immediate,
    Deferred,
    Suppressed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContinuousGuideSource {
    pub(crate) owner: crate::layout::ComponentAddress,
    pub(crate) channel: crate::scales::ScaleChannel,
}

#[derive(Debug, Clone)]
pub(crate) struct ContinuousDescriptor {
    /// Only scientific contributors have a raw field and producer-owned title.
    pub mapping: Option<(RawField, Arc<crate::Text>)>,
    /// Complete final-domain paint, retained before guide measurement.
    pub paint: ColorbarPaint,
    pub selection: ContinuousColorScale,
    pub center: Option<f64>,
    pub missing: Option<MissingKey>,
    pub domain: (f64, f64),
    pub exact: bool,
    pub format: Option<Arc<NumericFormat>>,
    pub ticks: Arc<ContinuousTicks>,
    /// Actual aesthetic channel for semantic references; absent for authored
    /// colorbars and ambiguous cross-channel merged guides.
    pub channel: Option<crate::scales::ScaleChannel>,
    /// Actual scientific contributors and their per-panel aesthetic channels;
    /// omitted from scientific merge equality.
    pub(crate) sources: Arc<[ContinuousGuideSource]>,
    pub(crate) pending: Option<Arc<PendingContinuous>>,
}

// Prepared coordinates, stops and formats are finite, validated immutable values.
// Equality therefore has the same reflexive contract as resolved symbol glyphs.
impl PartialEq for ContinuousDescriptor {
    fn eq(&self, other: &Self) -> bool {
        self.mapping == other.mapping
            && self.paint == other.paint
            && self.selection == other.selection
            && self.center.map(f64::to_bits) == other.center.map(f64::to_bits)
            && self.missing == other.missing
            && self.domain.0.to_bits() == other.domain.0.to_bits()
            && self.domain.1.to_bits() == other.domain.1.to_bits()
            && self.exact == other.exact
            && self.format == other.format
            && self.ticks == other.ticks
    }
}

impl Eq for ContinuousDescriptor {}

impl ContinuousTicks {
    pub(crate) fn detached(&self) -> crate::Result<Self> {
        crate::operation::check()?;
        Ok(Self {
            numeric: self.numeric.try_copy_detached()?,
            fractions: crate::data::source::collect_source(self.fractions.iter().copied().map(Ok))?,
        })
    }
}

impl ContinuousDescriptor {
    /// Copy the final resolved continuous guide without retaining callbacks.
    pub(crate) fn detached(&self) -> crate::Result<Self> {
        crate::operation::checkpoint()?;
        if self.pending.is_some() {
            return Err(Error::Render(
                "cannot copy a continuous legend before its numeric presentation is materialized"
                    .into(),
            ));
        }
        Ok(Self {
            mapping: self.mapping.clone(),
            paint: self.paint.clone(),
            selection: self.selection.without_callbacks(),
            center: self.center,
            missing: self.missing.clone(),
            domain: self.domain,
            exact: self.exact,
            format: None,
            ticks: crate::data::source::source_arc(self.ticks.detached()?)?,
            channel: self.channel,
            sources: std::sync::Arc::clone(&self.sources),
            pending: None,
        })
    }

    pub(crate) fn materialize_pending_ticks(
        &mut self,
        operation: &crate::font::canonical::OperationContext,
    ) -> crate::Result<()> {
        let Some(pending) = self.pending.clone() else {
            return Ok(());
        };
        let numeric = if pending.shared {
            crate::numeric::source::NumericBinding::shared(
                &operation.root_identity(),
                operation,
                &pending.owner,
            )?
        } else {
            crate::numeric::source::NumericBinding {
                operation,
                owner: &pending.owner,
                plot_id: pending.plot_id.as_ref(),
            }
        };
        let ticks = domain_presentation_for_selection(
            self.domain,
            self.center,
            Some(&self.selection),
            self.format
                .as_deref()
                .map(|format| (format, numeric, pending.origin)),
        )?;
        self.ticks = ticks;
        self.pending = None;
        Ok(())
    }

    pub(super) fn mapping(&self) -> crate::Result<&(RawField, Arc<crate::Text>)> {
        self.mapping.as_ref().ok_or_else(|| {
            Error::Render("a standalone colorbar cannot contribute a scientific mapping".into())
        })
    }

    pub(super) fn authored(
        scale: &ContinuousColorScale,
        format: Option<Arc<NumericFormat>>,
        owner_spec: super::discrete::AuthoredGuideOwner<'_>,
        section: usize,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> crate::Result<Self> {
        let selection = scale.resolved_in(theme.color_scales())?;
        let domain = selection
            .prepared_domain(&[], "standalone colorbar")?
            .as_pair();
        let center = selection.get_center();
        let paint =
            crate::theme::ContinuousColors::selected(domain, &selection)?.guide_paint(&[])?;
        let owner = owner_spec.numeric_owner("colorbar", section)?;
        let binding = owner_spec.numeric_binding(operation, &owner);
        let ticks = domain_presentation_for_selection(
            domain,
            center,
            Some(&selection),
            format.as_deref().map(|format| {
                (
                    format,
                    binding,
                    crate::formatting::NumericRangeOrigin::Explicit,
                )
            }),
        )?;
        Ok(Self {
            mapping: None,
            paint,
            selection,
            center,
            missing: None,
            domain,
            exact: true,
            format,
            ticks,
            channel: None,
            sources: Arc::default(),
            pending: None,
        })
    }
}

impl<'v> ContinuousContributor<'v> {
    pub(crate) fn for_plot(
        input: &'v crate::orchestrator::registration::PlotRegistrationBuild<'_>,
        numeric: crate::numeric::source::NumericBinding<'v>,
    ) -> Result<Option<Self>, Error> {
        let plot = input.source;
        let Some(field) = plot.color_guide_field() else {
            return Ok(None);
        };
        let (title, semantics, samples) = match plot.kind() {
            crate::plots::PlotKind::Heatmap => {
                let marks = input
                    .family
                    .as_ref()
                    .and_then(|family| match family {
                        crate::orchestrator::registration::PreparedFamily::Heatmap(marks) => {
                            Some(marks)
                        }
                        _ => None,
                    })
                    .ok_or_else(|| {
                        Error::Render("shared Heatmap guide has no prepared input".into())
                    })?;
                let semantics = marks.guide_semantics(&input.appearance)?;
                (
                    marks.color_label.try_copy()?,
                    semantics,
                    marks.guide_samples()?,
                )
            }
            crate::plots::PlotKind::Beeswarm => {
                let marks = input
                    .family
                    .as_ref()
                    .and_then(|family| match family {
                        crate::orchestrator::registration::PreparedFamily::Beeswarm(marks) => {
                            Some(marks)
                        }
                        _ => None,
                    })
                    .ok_or_else(|| {
                        Error::Render("shared Beeswarm guide has no prepared input".into())
                    })?;
                let semantics = marks.continuous_semantics()?;
                (
                    marks.color_label()?.try_copy()?,
                    semantics,
                    marks.guide_samples()?,
                )
            }
            _ => return Ok(None),
        };
        if ![semantics.domain.0, semantics.domain.1]
            .into_iter()
            .all(f64::is_finite)
            || semantics.domain.0 > semantics.domain.1
        {
            return Err(Error::Data(
                "continuous guide domain is not finite and ordered".into(),
            ));
        }
        let exact = semantics.selection.get_domain().is_some();
        let channel = match plot.kind() {
            crate::plots::PlotKind::Heatmap => Some(crate::scales::ScaleChannel::FillColor),
            crate::plots::PlotKind::Beeswarm => Some(crate::scales::ScaleChannel::PointColor),
            _ => None,
        };
        Ok(Some(Self {
            field,
            title,
            selection: semantics.selection,
            samples,
            missing: semantics.missing,
            domain: semantics.domain,
            exact,
            format: semantics.format,
            channel,
            numeric,
            raw_windows: [0, 1].map(|side| {
                input
                    .axes
                    .as_ref()
                    .expect("prepared continuous axes")
                    .axis(input.source, side)
                    .raw_window()
            }),
        }))
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one pass merges and validates continuous guide contributors before final shared formatting"
)]
pub(crate) fn merge_continuous<'v>(
    root: &crate::orchestrator::registration::RootIdentity,
    operation: &crate::font::canonical::OperationContext,
    contributors: impl IntoIterator<Item = ContinuousContributor<'v>>,
    ticks_mode: SharedTicksMaterialization,
    canvas_occurrence: Option<usize>,
) -> Result<Option<ContinuousDescriptor>, Error> {
    let mut combined: Option<ContinuousDescriptor> = None;
    let mut automatic = None;
    let mut samples = Vec::new();
    let mut numeric_owner: Option<crate::numeric::context::OwnerInfo> = None;
    for contributor in contributors {
        if let Some(owner) = &mut numeric_owner {
            if owner.kind != contributor.numeric.owner.kind {
                owner.kind = None;
            }
        } else {
            numeric_owner = Some(contributor.numeric.owner.try_copy()?);
        }
        if let Some(existing) = &mut combined {
            let same_center = match (existing.center, contributor.selection.get_center()) {
                (None, None) => true,
                (Some(a), Some(b)) => a.to_bits() == b.to_bits(),
                _ => false,
            };
            let (field, title) = existing.mapping()?;
            if field != &contributor.field
                || title.as_ref() != &contributor.title
                || existing.selection.without_domain() != contributor.selection.without_domain()
                || !same_stops(existing.selection.stops()?, contributor.selection.stops()?)
                || !same_center
                || existing.missing != contributor.missing
                || existing.format != contributor.format
            {
                return Err(Error::Data(
                    "shared continuous guide contributors have incompatible identity, title, scale, numeric format, or missing block".into(),
                ));
            }
            if existing.channel != contributor.channel {
                existing.channel = None;
            }
            if contributor.exact {
                if existing.exact && existing.domain != contributor.domain {
                    return Err(Error::Data(
                        "shared continuous guide exact domains disagree".into(),
                    ));
                }
                existing.domain = contributor.domain;
                existing.exact = true;
            } else {
                automatic = Some(automatic.map_or(
                    contributor.domain,
                    |(low, high): (f64, f64)| {
                        (
                            low.min(contributor.domain.0),
                            high.max(contributor.domain.1),
                        )
                    },
                ));
                if !existing.exact {
                    existing.domain = (
                        existing.domain.0.min(contributor.domain.0),
                        existing.domain.1.max(contributor.domain.1),
                    );
                }
            }
        } else {
            if !contributor.exact {
                automatic = Some(contributor.domain);
            }
            combined = Some(ContinuousDescriptor {
                mapping: Some((
                    contributor.field,
                    crate::data::source::source_arc(contributor.title)?,
                )),
                center: contributor.selection.get_center(),
                selection: contributor.selection,
                paint: ColorbarPaint::Gradient(Arc::default()),
                missing: contributor.missing,
                domain: contributor.domain,
                exact: contributor.exact,
                format: contributor.format,
                ticks: Arc::default(),
                channel: contributor.channel,
                sources: Arc::default(),
                pending: None,
            });
        }
        crate::data::source::reserve_source(&mut samples, contributor.samples.len())?;
        samples.extend_from_slice(&contributor.samples);
    }
    if let (Some(existing), Some((low, high))) = (&combined, automatic) {
        if existing.exact && (low < existing.domain.0 || high > existing.domain.1) {
            return Err(Error::Data(
                "shared continuous guide exact domain excludes an automatic contributor".into(),
            ));
        }
    }
    if let Some(existing) = &mut combined {
        let owner = numeric_owner
            .as_mut()
            .ok_or_else(|| Error::Render("shared guide source identity missing".into()))?;
        finish_shared(
            root,
            operation,
            existing,
            &samples,
            owner,
            ticks_mode,
            canvas_occurrence,
        )?;
    }
    Ok(combined)
}

fn finish_shared(
    root: &crate::orchestrator::registration::RootIdentity,
    operation: &crate::font::canonical::OperationContext,
    existing: &mut ContinuousDescriptor,
    samples: &[f64],
    owner: &mut crate::numeric::context::OwnerInfo,
    ticks_mode: SharedTicksMaterialization,
    canvas_occurrence: Option<usize>,
) -> crate::Result<()> {
    existing.selection = existing.selection.clone().domain(
        existing
            .exact
            .then(|| crate::theme::ColorDomain::exact(existing.domain.0, existing.domain.1))
            .transpose()?,
    )?;
    existing.paint =
        crate::theme::ContinuousColors::selected(existing.domain, &existing.selection)?
            .guide_paint(samples)?;
    if ticks_mode == SharedTicksMaterialization::Suppressed {
        return Ok(());
    }
    owner.shared = true;
    owner.canvas = None;
    owner.free_panel = None;
    owner.facet = None;
    owner.original_facet = None;
    owner.canvas_occurrence = canvas_occurrence;
    let mut scope = String::new();
    let field = existing.mapping()?.0.as_str();
    let prefix = "shared continuous ";
    let level_digits = canvas_occurrence.map(|level| {
        level
            .checked_ilog10()
            .map_or(1, |digits| digits as usize + 1)
    });
    let length = prefix
        .len()
        .checked_add(field.len())
        .and_then(|length| {
            level_digits.map_or(Some(length), |digits| {
                length.checked_add(" canvas level ".len() + digits)
            })
        })
        .ok_or_else(|| Error::Render("shared numeric owner length overflow".into()))?;
    crate::data::source::reserve_source_string(&mut scope, length)?;
    scope.push_str(prefix);
    scope.push_str(field);
    if let Some(level) = canvas_occurrence {
        use std::fmt::Write as _;
        write!(scope, " canvas level {level}").expect("admitted shared numeric owner scope");
    }
    owner.scope = Some(scope);
    let numeric = crate::numeric::source::NumericBinding::shared(root, operation, owner)?;
    if ticks_mode == SharedTicksMaterialization::Deferred {
        existing.pending = Some(Arc::new(PendingContinuous::shared(owner)?));
        existing.ticks = Arc::default();
        return Ok(());
    }
    existing.ticks = domain_presentation_for_selection(
        existing.domain,
        existing.center,
        Some(&existing.selection),
        existing.format.as_deref().map(|format| {
            (
                format,
                numeric,
                crate::formatting::NumericRangeOrigin::ParentResolved,
            )
        }),
    )?;
    existing.pending = None;
    Ok(())
}

fn same_stops(left: &[ColorStop], right: &[ColorStop]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    for (left, right) in left.iter().zip(right) {
        if left.offset().to_bits() != right.offset().to_bits() || left.color() != right.color() {
            return false;
        }
    }
    true
}

pub(crate) fn same_value(left: f64, right: f64) -> bool {
    left.total_cmp(&right).is_eq() || (left.abs().to_bits() == 0 && right.abs().to_bits() == 0)
}

pub(crate) fn domain_tick_values_and_fractions(
    domain: (f64, f64),
    center: Option<f64>,
    selection: Option<&crate::theme::ContinuousColorScale>,
) -> Result<(Vec<f64>, Vec<f64>), Error> {
    if let Some(sel) = selection {
        if let crate::theme::Normalization::Binned { boundaries, .. } = sel.get_normalization() {
            if boundaries.len() >= 2 {
                let bounds = (boundaries[0], boundaries[boundaries.len() - 1]);
                let fracs = crate::data::source::collect_source(
                    boundaries
                        .iter()
                        .map(|&b| crate::numeric::mapping::normalized_fraction(bounds, b)),
                )?;
                return Ok((boundaries.to_vec(), fracs));
            }
        }
    }
    if same_value(domain.0, domain.1) {
        return Ok((vec![domain.0], vec![0.5]));
    }
    let effective_mid = center.or_else(|| {
        selection.and_then(|sel| match sel.get_normalization() {
            crate::theme::Normalization::TwoSlope { vcenter } => Some(*vcenter),
            _ => None,
        })
    });
    let mut vals = Vec::with_capacity(3);
    let mut fracs = Vec::with_capacity(3);
    vals.push(domain.0);
    fracs.push(0.0);
    if let Some(mid) = effective_mid.filter(|m| *m > domain.0 && *m < domain.1) {
        let f = if let Some(sel) = selection {
            let norm = sel.get_normalization();
            if norm.is_linear() {
                crate::numeric::mapping::normalized_fraction(domain, mid)?
            } else {
                let span = norm.guide_span(domain)?;
                let position = norm.normalize_unclamped(domain, mid)?;
                crate::numeric::mapping::normalized_fraction(span, position)?
            }
        } else {
            crate::numeric::mapping::normalized_fraction(domain, mid)?
        };
        if !(f > 0.0 && f < 1.0) {
            return Err(Error::Data(
                "continuous guide center has no distinct position".into(),
            ));
        }
        vals.push(mid);
        fracs.push(f);
    }
    vals.push(domain.1);
    fracs.push(1.0);
    Ok((vals, fracs))
}

pub(crate) fn domain_presentation_for_selection(
    domain: (f64, f64),
    center: Option<f64>,
    selection: Option<&crate::theme::ContinuousColorScale>,
    format: Option<(
        &NumericFormat,
        crate::numeric::source::NumericBinding<'_>,
        crate::formatting::NumericRangeOrigin,
    )>,
) -> Result<Arc<ContinuousTicks>, Error> {
    let (values, fractions) = domain_tick_values_and_fractions(domain, center, selection)?;
    let numeric = crate::numeric::set::guide_presentation(
        &values,
        format.map(|(format, binding, origin)| {
            (
                format,
                binding,
                origin,
                crate::formatting::NumericRole::ContinuousColor,
            )
        }),
    )?;
    crate::data::source::source_arc(ContinuousTicks { numeric, fractions })
}
