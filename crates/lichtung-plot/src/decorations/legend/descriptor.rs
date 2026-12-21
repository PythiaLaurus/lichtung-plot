//! Font-independent continuous guide semantics. The containing frame
//! measures one assigned guide only after semantic compatibility is established.

use crate::data::category::RawField;
use crate::numeric::{format::NumericFormat, set::FormattedSet};
use crate::theme::{Color, ColorbarPaint, ContinuousColorScale};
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

pub(crate) struct ContinuousContributor<'v> {
    field: RawField,
    title: crate::Text,
    semantics: ContinuousSemantics,
    numeric: crate::numeric::source::NumericBinding<'v>,
    samples: ContinuousSamples<'v>,
}

enum ContinuousSamples<'v> {
    Heatmap(&'v crate::plots::heatmap::HeatmapData),
    Beeswarm(&'v crate::plots::beeswarm::PreparedBeeswarm),
}

impl ContinuousSamples<'_> {
    fn values(&self) -> impl Iterator<Item = f64> + '_ {
        let (area, point) = match self {
            Self::Heatmap(marks) => (Some(*marks), None),
            Self::Beeswarm(marks) => (None, Some(*marks)),
        };
        area.into_iter()
            .flat_map(crate::plots::heatmap::HeatmapData::guide_samples)
            .chain(
                point
                    .into_iter()
                    .flat_map(crate::plots::beeswarm::PreparedBeeswarm::guide_samples),
            )
    }
}

/// Keep the complete numeric set and its matching normalized positions together.
/// Finite layout may change the ramp length, never the scientific projection.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct ContinuousTicks {
    pub numeric: FormattedSet,
    pub fractions: Vec<f64>,
    /// Empty for fixed sets. Otherwise identifies the mandatory endpoints and center.
    pub mandatory: Vec<usize>,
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
            mandatory: self.mandatory.clone(),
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
        let selection = scale.resolved_area_in(theme.color_scales())?;
        let domain = selection
            .prepared_domain(&[], "standalone colorbar")?
            .as_pair();
        let center = selection.get_center();
        let paint = crate::theme::ContinuousColors::selected(domain, &selection)?.guide_paint([])?;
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
        use crate::orchestrator::registration::PreparedFamily;
        let plot = input.source;
        let Some(field) = plot.color_guide_field() else {
            return Ok(None);
        };
        let (title, semantics, samples) = match &input.family {
            Some(PreparedFamily::Heatmap(marks)) => (
                marks.color_label.try_copy()?,
                marks.guide_semantics(&input.appearance)?,
                ContinuousSamples::Heatmap(marks),
            ),
            Some(PreparedFamily::Beeswarm(marks)) => (
                marks.color_label()?.try_copy()?,
                marks.continuous_semantics()?,
                ContinuousSamples::Beeswarm(marks),
            ),
            _ => return Ok(None),
        };
        Ok(Some(Self {
            field,
            title,
            semantics,
            numeric,
            samples,
        }))
    }
}

/// Materialize one shared guide from the already installed mapping. Its
/// original scientific source owners are bound when the guide enters a panel.
pub(crate) fn prepare_shared_continuous(
    root: &crate::orchestrator::registration::RootIdentity,
    operation: &crate::font::canonical::OperationContext,
    contributors: &[ContinuousContributor<'_>],
    ticks_mode: SharedTicksMaterialization,
    canvas_occurrence: Option<usize>,
) -> Result<Option<ContinuousDescriptor>, Error> {
    let Some(first) = contributors.first() else {
        return Ok(None);
    };
    let mut owner = first.numeric.owner.try_copy()?;
    let mut exact = None;
    let selection = first.semantics.selection.without_domain();
    for contribution in contributors {
        let semantics = &contribution.semantics;
        if first.field != contribution.field
            || first.title != contribution.title
            || first.semantics.missing != semantics.missing
            || first.semantics.format != semantics.format
        {
            return Err(incompatible_continuous_guide());
        }
        if selection != semantics.selection.without_domain()
            || first.semantics.domain != semantics.domain
        {
            return Err(Error::Render(
                "shared continuous guide members did not receive their common mapping".into(),
            ));
        }
        if semantics.selection.get_domain().is_some() {
            exact = Some(&semantics.selection);
        }
        if owner.kind != contribution.numeric.owner.kind {
            owner.kind = None;
        }
    }
    let selection = exact.cloned().unwrap_or(selection);
    let domain = first.semantics.domain;
    let paint = crate::theme::ContinuousColors::selected(domain, &selection)?
        .guide_paint(contributors.iter().flat_map(|c| c.samples.values()))?;
    let mut descriptor = ContinuousDescriptor {
        mapping: Some((
            first.field.clone(),
            crate::data::source::source_arc(first.title.try_copy()?)?,
        )),
        center: selection.get_center(),
        selection,
        paint,
        missing: first.semantics.missing.clone(),
        domain,
        exact: exact.is_some(),
        format: first.semantics.format.clone(),
        ticks: Arc::default(),
        channel: None,
        sources: Arc::default(),
        pending: None,
    };
    finish_shared(
        root,
        operation,
        &mut descriptor,
        &mut owner,
        ticks_mode,
        canvas_occurrence,
    )?;
    Ok(Some(descriptor))
}

pub(crate) fn incompatible_continuous_guide() -> Error {
    Error::Data(
        "shared continuous guide contributors have incompatible identity, title, scale, numeric format, or missing block".into(),
    )
}

fn finish_shared(
    root: &crate::orchestrator::registration::RootIdentity,
    operation: &crate::font::canonical::OperationContext,
    existing: &mut ContinuousDescriptor,
    owner: &mut crate::numeric::context::OwnerInfo,
    ticks_mode: SharedTicksMaterialization,
    canvas_occurrence: Option<usize>,
) -> crate::Result<()> {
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

pub(crate) fn same_value(left: f64, right: f64) -> bool {
    left.total_cmp(&right).is_eq() || (left.abs().to_bits() == 0 && right.abs().to_bits() == 0)
}

mod ticks;
pub(crate) use ticks::{domain_presentation_for_selection, domain_tick_values_and_fractions};
