//! One canonical measurement and finite allocation for all typed guide sections.

mod cache;
mod flow;
pub(super) mod swatches;
pub(crate) use cache::GuideMeasurements;

use std::cmp::Ordering;
use std::sync::Arc;

use super::continuous::ColorContent;
use super::discrete::{GuideSectionBody, PreparedGuide, PreparedGuideSection};
use super::{GuidePlacement, Legend, LegendLayout, LegendMetrics, SectionLayout};
use crate::layout::fit::{self, FitKind, FitOutcome, FitScope, PlanError};
use crate::layout::kernel::{allocate_tracks, LayoutScalar, SpatialRounding, TrackSpec};
use crate::layout::{AddressRole, ResolvedTextPlan, TextBlock};
use crate::theme::spacing::ExactLength;
use crate::Error;

#[expect(
    clippy::cast_precision_loss,
    reason = "assigned plans admit exact pixel projections before retaining canonical quanta"
)]
pub(super) fn pixels(quanta: i64) -> f64 {
    quanta as f64 / 1024.0
}

fn length(quanta: i64) -> Result<ExactLength, Error> {
    ExactLength::quanta(LayoutScalar::from_quanta(quanta))
}

fn hard(value: &ExactLength) -> Result<i64, Error> {
    Ok(value.round(SpatialRounding::Ceil)?.quanta())
}

fn count_gaps(count: usize) -> Result<u32, Error> {
    let count = count
        .checked_sub(1)
        .ok_or_else(|| Error::Render("a measured guide section must be nonempty".into()))?;
    u32::try_from(count).map_err(|_| Error::Render("guide gap count overflow".into()))
}

fn add(left: i64, right: i64) -> Result<i64, Error> {
    left.checked_add(right)
        .ok_or_else(|| Error::Render("guide geometry overflowed layout quanta".into()))
}

struct EntryIntrinsics {
    minimum: ExactLength,
    preferred: i64,
    key: KeyExtent,
}

struct KeyExtent {
    origin: i64,
    chrome: ExactLength,
    ascent: i64,
    descent: i64,
}

#[derive(Clone, Copy)]
struct BareSymbolExtent {
    origin: i64,
    width: i64,
    ascent: i64,
    descent: i64,
}

impl BareSymbolExtent {
    fn new(key: &super::ResolvedGuideKey, metrics: &LegendMetrics) -> Result<Self, Error> {
        let ink = key.bare_symbol_ink(metrics)?;
        let left = LayoutScalar::from_css_pixels(ink.left, SpatialRounding::Floor)?.quanta();
        let right = LayoutScalar::from_css_pixels(ink.right, SpatialRounding::Ceil)?.quanta();
        let width = right
            .checked_sub(left)
            .ok_or_else(|| Error::Render("guide key span overflow".into()))?;
        Ok(Self {
            origin: left
                .checked_neg()
                .ok_or_else(|| Error::Render("guide key origin overflow".into()))?,
            width,
            ascent: crate::layout::kernel::ceil_spatial_quanta(ink.top.max(0.))?,
            descent: crate::layout::kernel::ceil_spatial_quanta((-ink.bottom).max(0.))?,
        })
    }
}

impl KeyExtent {
    fn new(key: &super::ResolvedGuideKey, metrics: &LegendMetrics) -> Result<Self, Error> {
        let ink = key.glyph_ink(metrics)?;
        let left = LayoutScalar::from_css_pixels(ink.left, SpatialRounding::Floor)?.quanta();
        let right = LayoutScalar::from_css_pixels(ink.right, SpatialRounding::Ceil)?.quanta();
        let width = right
            .checked_sub(left)
            .ok_or_else(|| Error::Render("guide key span overflow".into()))?;
        Ok(Self {
            origin: left
                .checked_neg()
                .ok_or_else(|| Error::Render("guide key origin overflow".into()))?,
            chrome: length(width)?.add_length(&metrics.exact.key_label_gap),
            ascent: crate::layout::kernel::ceil_spatial_quanta(ink.top.max(0.))?,
            descent: crate::layout::kernel::ceil_spatial_quanta((-ink.bottom).max(0.))?,
        })
    }

    fn baseline_extents(&self, offset_above_baseline: i64) -> Result<(i64, i64), Error> {
        let top = offset_above_baseline
            .checked_add(self.ascent)
            .ok_or_else(|| Error::Render("guide key ascent overflow".into()))?;
        let bottom = self
            .descent
            .checked_sub(offset_above_baseline)
            .ok_or_else(|| Error::Render("guide key descent overflow".into()))?;
        Ok((top.max(0), bottom.max(0)))
    }
}

struct SectionIntrinsics {
    title_minimum: i64,
    title_preferred: i64,
    entries: Vec<EntryIntrinsics>,
    bare_symbol: Option<BareSymbolExtent>,
    preferred_column: i64,
    strip_widths: Option<(ExactLength, ExactLength)>,
    explanation: Option<(ExactLength, ExactLength)>,
}

fn explanation_widths(
    text: Option<&crate::Text>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<Option<(ExactLength, ExactLength)>, Error> {
    let Some(text) = text else {
        return Ok(None);
    };
    let (minimum, preferred) = fit::authored_widths(
        theme,
        text,
        text.appearance(theme.guide_text_appearance(crate::guides::GuideTextRole::Number)),
        "legend numeric explanation",
    )?;
    Ok(Some((
        ExactLength::pixels(minimum)?,
        ExactLength::pixels(preferred.max(minimum))?,
    )))
}

fn guide_intrinsics(
    descriptor: &PreparedGuide,
    placement: GuidePlacement,
    theme: &crate::text::TextRequestContext<'_, '_>,
    metrics: &LegendMetrics,
) -> Result<Vec<SectionIntrinsics>, Error> {
    let mut sections = Vec::new();
    fit::reserve(
        &mut sections,
        descriptor.sections.len(),
        "guide section intrinsics",
    )?;
    for section in descriptor.sections.iter() {
        crate::operation::check()?;
        let horizontal = section.is_horizontal(placement);
        let (minimum, natural) = if let Some(title) = &section.display_title {
            fit::authored_widths(
                theme,
                title,
                title.appearance(theme.guide_text_appearance(crate::guides::GuideTextRole::Title)),
                "legend title intrinsic",
            )?
        } else {
            (0.0, 0.0)
        };
        let mut entries = Vec::new();
        fit::reserve(
            &mut entries,
            section.entries().len(),
            "guide entry intrinsics",
        )?;
        let mut preferred_column = 0;
        let eligible = crate::data::source::collect_source((0..section.entries().len()).map(Ok))?;
        for (index, entry) in section.entries().iter().enumerate() {
            let appearance = entry
                .display_label
                .appearance(theme.guide_text_appearance(crate::guides::GuideTextRole::Entry));
            let (minimum, preferred) = if appearance.includes(index, &eligible) {
                fit::authored_widths(
                    theme,
                    &entry.display_label,
                    appearance,
                    "legend entry intrinsic",
                )?
            } else {
                (0.0, 0.0)
            };
            let key = KeyExtent::new(&entry.key, metrics)?;
            let preferred = hard(&key.chrome.add_pixels(minimum.max(preferred))?)?;
            preferred_column = preferred_column.max(preferred);
            entries.push(EntryIntrinsics {
                minimum: key.chrome.add_pixels(minimum)?,
                preferred,
                key,
            });
        }
        let (bare_symbol, strip_widths) = match &section.body {
            GuideSectionBody::Swatches(strip) => (
                None,
                Some(swatches::widths(strip, horizontal, theme, metrics)?),
            ),
            GuideSectionBody::Symbol(key) => {
                let extent = BareSymbolExtent::new(key, metrics)?;
                let width = length(extent.width)?;
                (Some(extent), Some((width.times(1), width)))
            }
            GuideSectionBody::ContinuousColor(color) => {
                let width = super::continuous::intrinsic_width(color, theme, metrics)?;
                (None, Some((width.times(1), width)))
            }
            GuideSectionBody::Symbols(_)
            | GuideSectionBody::Alpha(_)
            | GuideSectionBody::AuthoredAlpha(_) => (None, None),
        };
        let explanation = explanation_widths(section.symbol_explanation(), theme)?;
        sections.push(SectionIntrinsics {
            title_minimum: LayoutScalar::from_css_pixels(minimum, SpatialRounding::Ceil)?.quanta(),
            title_preferred: LayoutScalar::from_css_pixels(natural, SpatialRounding::Ceil)?
                .quanta(),
            entries,
            bare_symbol,
            preferred_column,
            strip_widths,
            explanation,
        });
    }
    Ok(sections)
}

/// Advance/leading and actual glyph ink share the first baseline. Ink outside
/// design metrics contributes to occupancy before any row/capacity calculation.
fn text_extents(plan: &ResolvedTextPlan) -> Result<(i64, i64), Error> {
    let (_, anchor) = super::label_anchor(plan)?;
    let placement = crate::layout::text::placement::resolve(
        crate::render::backend::PlannedTextPlacement::baseline(
            crate::render::backend::Point2D::new(0.0, 0.0),
            anchor,
            0.0,
        ),
        plan,
        None,
    )?;
    let bounds = crate::layout::text::placement::footprint(placement, plan)?;
    Ok((
        crate::layout::kernel::ceil_spatial_quanta(bounds.y1.max(0.0))?,
        crate::layout::kernel::ceil_spatial_quanta((-bounds.y0).max(0.0))?,
    ))
}

struct MeasuredEntry {
    width: ExactLength,
    key_origin: i64,
    key_offset: i64,
    chrome: ExactLength,
    ascent: i64,
    descent: i64,
    block: TextBlock,
}

impl MeasuredEntry {
    fn height(&self) -> Result<i64, Error> {
        add(self.ascent, self.descent)
    }
}

struct MeasuredSection {
    horizontal: bool,
    title: Option<TextBlock>,
    title_ascent: i64,
    title_width: ExactLength,
    title_occupancy: ExactLength,
    entries: Vec<MeasuredEntry>,
    bare_symbol: Option<BareSymbolExtent>,
    color: Option<ColorSection>,
    swatches: Option<swatches::MeasuredSwatches>,
    explanation: Option<crate::numeric::slot::ExplanationPlan>,
    explanation_height: ExactLength,
}

struct ColorSection {
    descriptor: Arc<super::descriptor::ContinuousDescriptor>,
    content: ColorContent,
    compact: bool,
}

impl MeasuredSection {
    fn horizontal_offsets(
        &self,
        width: &ExactLength,
        body: &ExactLength,
    ) -> Result<(i64, i64), Error> {
        let Some(block) = &self.title else {
            return Ok((0, 0));
        };
        let extent = hard(width)?;
        let shift = |width| match block.plan().style.alignment {
            crate::layout::PhysicalTextAlignment::Start => 0,
            crate::layout::PhysicalTextAlignment::Center => (extent - width) / 2,
            crate::layout::PhysicalTextAlignment::End => extent - width,
        };
        Ok((shift(hard(&self.title_width)?), shift(hard(body)?)))
    }

    fn place_explanation(
        &mut self,
        top: &ExactLength,
        body: &ExactLength,
        metrics: &LegendMetrics,
    ) -> Result<Option<crate::render::backend::PlacedText>, Error> {
        self.explanation
            .take()
            .map(|plan| {
                let position = top
                    .add_length(&self.title_occupancy)
                    .add_length(body)
                    .add_length(&metrics.exact.row_gap);
                Ok(plan.at(0.0, -pixels(hard(&position)?)))
            })
            .transpose()
    }

    fn assigned_color(
        &mut self,
        assignment: &Assignment,
        capacity: Option<i64>,
        metrics: &LegendMetrics,
        compact_changes: &mut bool,
        scope: &FitScope,
    ) -> Result<Option<super::continuous::MeasuredColorBody>, PlanError> {
        let Some(color) = self.color.take() else {
            return Ok(None);
        };
        let body_capacity = capacity
            .map(|capacity| {
                Ok::<_, Error>(
                    length(capacity)?
                        .subtract(&self.title_occupancy)
                        .unwrap_or(length(0)?),
                )
            })
            .transpose()?;
        color
            .content
            .assign(
                &color.descriptor,
                assignment.inner_width,
                body_capacity.as_ref(),
                color.compact,
                metrics,
                compact_changes,
                scope,
            )
            .map(Some)
    }

    fn assigned_flow(
        &self,
        color: Option<&super::continuous::MeasuredColorBody>,
        assignment: &Assignment,
        capacity: Option<i64>,
        top: &ExactLength,
        metrics: &LegendMetrics,
        scope: &FitScope,
    ) -> Result<flow::SectionFlow, PlanError> {
        if let Some(body) = color {
            Ok(flow::SectionFlow::strip(&body.width, &body.height))
        } else if let Some(body) = &self.swatches {
            Ok(flow::SectionFlow::strip(&body.width, &body.height))
        } else if let Some(symbol) = self.bare_symbol {
            let height = add(symbol.ascent, symbol.descent)?;
            if capacity.is_some_and(|limit| height > limit) || symbol.width > assignment.inner_width
            {
                return Err(scope
                    .failure(
                        FitKind::LegendOrGuide,
                        "bare legend symbol exceeds its assigned allocation",
                    )
                    .into());
            }
            Ok(flow::SectionFlow::strip(
                &length(symbol.width)?,
                &length(height)?,
            ))
        } else {
            flow::assigned_entries(
                self,
                assignment.inner_width,
                capacity,
                top,
                metrics,
                self.horizontal,
                scope,
            )
        }
    }

    fn horizontal_track(
        &self,
        inner_width: i64,
        metrics: &LegendMetrics,
    ) -> Result<TrackSpec, Error> {
        let mut x = length(0)?;
        let mut y = length(0)?;
        let mut row_entries = 0_usize;
        let mut row_ascent = 0_i64;
        let mut row_descent = 0_i64;
        for entry in &self.entries {
            if row_entries > 0 && hard(&x.add_length(&entry.width))? > inner_width {
                y = y
                    .add_length(&length(add(row_ascent, row_descent)?)?)
                    .add_length(&metrics.exact.row_gap);
                row_entries = 0;
                row_ascent = 0;
                row_descent = 0;
                x = length(0)?;
            }
            row_entries += 1;
            row_ascent = row_ascent.max(entry.ascent);
            row_descent = row_descent.max(entry.descent);
            x = x
                .add_length(&entry.width)
                .add_length(&metrics.exact.column_gap);
        }
        let body = y.add_length(&length(add(row_ascent, row_descent)?)?);
        let height = hard(
            &self
                .title_occupancy
                .add_length(&body)
                .add_length(&self.explanation_height),
        )?;
        Ok(TrackSpec {
            min: height,
            preferred: height,
            max: Some(height),
            flexible: false,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        })
    }

    fn track(&self, inner_width: i64, metrics: &LegendMetrics) -> Result<TrackSpec, Error> {
        if let Some(strip) = &self.swatches {
            let height = hard(&self.title_occupancy.add_length(&strip.height))?;
            return Ok(TrackSpec {
                min: height,
                preferred: height,
                max: Some(height),
                flexible: false,
                sizing: crate::layout::kernel::TrackSizing::Legacy,
                weight: 0.0,
            });
        }
        if let Some(color) = &self.color {
            return color.content.track(&self.title_occupancy, metrics);
        }
        if let Some(symbol) = self.bare_symbol {
            let height = add(symbol.ascent, symbol.descent)?;
            return Ok(TrackSpec {
                min: height,
                preferred: height,
                max: Some(height),
                flexible: false,
                sizing: crate::layout::kernel::TrackSizing::Legacy,
                weight: 0.0,
            });
        }
        if self.horizontal {
            return self.horizontal_track(inner_width, metrics);
        }
        let mut maximum = 0;
        let mut preferred = self
            .title_occupancy
            .add_length(&self.explanation_height)
            .add_length(&metrics.exact.row_gap.times(count_gaps(self.entries.len())?));
        for entry in &self.entries {
            let height = entry.height()?;
            maximum = maximum.max(height);
            preferred = preferred.add_length(&length(height)?);
        }
        let preferred = hard(&preferred)?;
        Ok(TrackSpec {
            min: hard(
                &self
                    .title_occupancy
                    .add_length(&length(maximum)?)
                    .add_length(&self.explanation_height),
            )?,
            preferred,
            max: Some(preferred),
            flexible: true,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        })
    }
}

struct Assignment {
    width: i64,
    height: Option<i64>,
    inner_width: i64,
    inner_height: Option<i64>,
}

impl Assignment {
    fn frame_size(
        &self,
        content: [&ExactLength; 2],
        metrics: &LegendMetrics,
        minimum: (f64, f64),
        scope: &FitScope,
    ) -> Result<(i64, i64), PlanError> {
        // Inner capacity is integral quanta. Preserve its complete requirement
        // before adding exact outer edges, including cancelling fractions.
        let width = metrics
            .outer_width(&length(hard(content[0])?)?)?
            .max(minimum.0);
        let height = metrics
            .outer_height(&length(hard(content[1])?)?)?
            .max(minimum.1);
        if width > pixels(self.width) || self.height.is_some_and(|limit| height > pixels(limit)) {
            return Err(scope
                .failure(
                    FitKind::LegendOrGuide,
                    "complete guide frame exceeds its assigned track",
                )
                .into());
        }
        Ok((
            LayoutScalar::from_css_pixels(width, SpatialRounding::Ceil)?.quanta(),
            LayoutScalar::from_css_pixels(height, SpatialRounding::Ceil)?.quanta(),
        ))
    }

    fn new(
        available: (f64, Option<f64>),
        metrics: &LegendMetrics,
        scope: &FitScope,
    ) -> Result<Self, PlanError> {
        let spatial = |value| {
            let value = LayoutScalar::from_css_pixels(value, SpatialRounding::Floor)?.quanta();
            if value.unsigned_abs() > 1_u64 << 53 {
                return Err(Error::Render(
                    "guide assignment cannot retain exact CSS quanta".into(),
                ));
            }
            Ok(value)
        };
        let width = spatial(available.0)?;
        let height = available.1.map(spatial).transpose()?;
        if width <= 0 || height.is_some_and(|height| height <= 0) {
            return Err(scope
                .failure(FitKind::LegendOrGuide, "guide has no positive allocation")
                .into());
        }
        let inner_width = length(width)?
            .subtract(&metrics.horizontal_reserve())
            .map(|value| value.round(SpatialRounding::Floor))
            .transpose()?
            .map_or(0, LayoutScalar::quanta);
        let inner_height = height
            .map(|height| {
                Ok::<_, Error>(
                    length(height)?
                        .subtract(&metrics.vertical_reserve())
                        .map(|value| value.round(SpatialRounding::Floor))
                        .transpose()?
                        .map_or(0, LayoutScalar::quanta),
                )
            })
            .transpose()?;
        if inner_width <= 0 || inner_height.is_some_and(|height| height <= 0) {
            return Err(scope
                .failure(
                    FitKind::LegendOrGuide,
                    "guide has no positive content extent",
                )
                .into());
        }
        Ok(Self {
            width,
            height,
            inner_width,
            inner_height,
        })
    }

    fn compact_cap(&self, metrics: &LegendMetrics) -> Result<i64, Error> {
        let gap = metrics
            .exact
            .column_gap
            .round(SpatialRounding::NearestEven)?
            .quanta();
        Ok(self
            .inner_width
            .checked_sub(gap)
            .filter(|width| *width > 0)
            .map_or(0, |width| width / 2))
    }
}

fn entry_allocation(
    entry: &EntryIntrinsics,
    section: &SectionIntrinsics,
    cap: i64,
    horizontal: bool,
) -> i64 {
    (if horizontal {
        entry.preferred
    } else {
        section.preferred_column
    })
    .min(cap)
}

fn measure_title(
    text: &crate::Text,
    width: i64,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<(ResolvedTextPlan, ExactLength), PlanError> {
    let appearance =
        text.appearance(theme.guide_text_appearance(crate::guides::GuideTextRole::Title));
    let plan = fit::measured(fit::single_authored(
        theme,
        text,
        appearance,
        pixels(width),
        text.resolved_alignment(crate::text::TextAlignment::Center)
            .into(),
        "legend section title",
        &scope.child(AddressRole::LegendTitle, 0)?,
    ))?;
    if plan.lines.is_empty() {
        return Ok((plan, length(0)?));
    }
    let gap = theme
        .legend
        .lengths(
            theme.typography.guides.legend_label.get_font_size(),
            plan.style.font_size,
        )?
        .title_gap;
    Ok((plan, gap))
}

#[expect(
    clippy::too_many_arguments,
    reason = "section text measurement consumes the owner's fixed width variant and resolved role metrics"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one section assigns keys and grouped text before deriving row tracks"
)]
fn measure_section(
    section: &PreparedGuideSection,
    intrinsic: &SectionIntrinsics,
    cap: i64,
    horizontal: bool,
    theme: &crate::text::TextRequestContext<'_, '_>,
    metrics: &LegendMetrics,
    scope: &FitScope,
    inner_width: i64,
    compact: bool,
) -> Result<MeasuredSection, PlanError> {
    if matches!(
        section.body,
        GuideSectionBody::Symbols(_)
            | GuideSectionBody::Alpha(_)
            | GuideSectionBody::AuthoredAlpha(_)
    ) {
        count_gaps(section.entries().len())?;
    }
    if intrinsic.title_minimum > inner_width {
        return Err(scope
            .child(AddressRole::LegendTitle, 0)?
            .failure(
                FitKind::Text,
                "guide title allocation is below its hard unbroken requirement",
            )
            .into());
    }
    // Check every complete hard width before shaping assigned label plans.
    for (index, entry) in intrinsic.entries.iter().enumerate() {
        let allocated = length(entry_allocation(entry, intrinsic, cap, horizontal))?;
        if entry.minimum.compare(&allocated) == Ordering::Greater {
            return Err(scope
                .child(AddressRole::LegendEntry, index)?
                .failure(
                    FitKind::Text,
                    "guide entry allocation is below its hard unbroken requirement",
                )
                .into());
        }
    }
    let (title, title_ascent, title_width, title_occupancy) =
        if let Some(source) = &section.display_title {
            let (plan, gap) = measure_title(source, inner_width, theme, scope)?;
            let (ascent, descent) = text_extents(&plan)?;
            // fit_width is the unrotated baseline advance. The title
            // occupies its projected box when rotated, just as in the
            // intrinsic width calculation and final placement.
            let width = ExactLength::pixels(
                if plan
                    .selected_rotation
                    .is_some_and(|r| r.get_degrees() != 0.)
                {
                    plan.occupied_size().0
                } else {
                    plan.occupied_size().0.max(plan.fit_width())
                },
            )?;
            let occupancy = length(add(ascent, descent)?)?.add_length(&gap);
            (
                Some(TextBlock::from_resolved(plan)),
                ascent,
                width,
                occupancy,
            )
        } else {
            (None, 0, length(0)?, length(0)?)
        };
    let eligible = crate::data::source::collect_source((0..section.entries().len()).map(Ok))?;
    let mut entries = fit::collect(
        "measured guide entries",
        section
            .entries()
            .iter()
            .zip(&intrinsic.entries)
            .enumerate()
            .map(|(index, (entry, width))| {
                let allocated = length(entry_allocation(width, intrinsic, cap, horizontal))?;
                let label_scope = scope
                    .child(AddressRole::LegendEntry, index)?
                    .child(AddressRole::LegendLabel, 0)?;
                let text_capacity = allocated.subtract(&width.key.chrome).ok_or_else(|| {
                    label_scope.failure(
                        FitKind::Text,
                        "guide entry has no text capacity after exact chrome",
                    )
                })?;
                let appearance = entry
                    .display_label
                    .appearance(theme.guide_text_appearance(crate::guides::GuideTextRole::Entry));
                let alignment = entry
                    .display_label
                    .resolved_alignment(crate::text::TextAlignment::Start)
                    .into();
                let plan = if appearance.includes(index, &eligible) {
                    let authored = theme.authored(&entry.display_label, appearance)?;
                    let (request, display) = authored.bind(theme);
                    fit::measured(crate::layout::text::request::measure_quanta(
                        &request,
                        display,
                        appearance,
                        text_capacity.round(SpatialRounding::Floor)?.quanta(),
                        alignment,
                        "legend section entry",
                        &label_scope,
                    ))?
                } else {
                    ResolvedTextPlan::hidden_source(
                        "",
                        appearance,
                        alignment,
                        "legend section entry",
                    )?
                };
                Ok(MeasuredEntry {
                    width: allocated,
                    key_origin: width.key.origin,
                    key_offset: 0,
                    chrome: width.key.chrome.clone(),
                    ascent: width.key.ascent,
                    descent: width.key.descent,
                    block: TextBlock::from_resolved(plan),
                })
            }),
    )?;
    let mut text = crate::data::source::collect_source(
        entries.iter().map(|entry| Ok(entry.block.plan().clone())),
    )?;
    crate::layout::text::font_fit::uniform(theme, &mut text, scope)?;
    for ((entry, text), intrinsic) in entries.iter_mut().zip(text).zip(&intrinsic.entries) {
        let (ascent, descent) = text_extents(&text)?;
        let key_offset = text.first_line_center_above_baseline_quanta().unwrap_or(0);
        let (key_ascent, key_descent) = intrinsic.key.baseline_extents(key_offset)?;
        entry.key_offset = key_offset;
        entry.ascent = ascent.max(key_ascent);
        entry.descent = descent.max(key_descent);
        entry.block = TextBlock::from_resolved(text);
    }
    let explanation = section
        .symbol_explanation()
        .map(|text| {
            crate::numeric::slot::ExplanationPlan::measure(
                text,
                theme.guide_text_appearance(crate::guides::GuideTextRole::Number),
                pixels(inner_width),
                crate::text::TextAlignment::Start,
                theme,
                scope,
            )
        })
        .transpose()?
        .flatten();
    let explanation_height = if let Some(plan) = &explanation {
        metrics.exact.row_gap.add_pixels(plan.height)?
    } else {
        length(0)?
    };
    let bare_symbol = if let Some(symbol) = intrinsic.bare_symbol {
        if symbol.width > inner_width {
            return Err(scope
                .failure(
                    FitKind::LegendOrGuide,
                    "bare legend symbol exceeds its assigned width",
                )
                .into());
        }
        Some(symbol)
    } else {
        None
    };
    Ok(MeasuredSection {
        horizontal,
        title_width,
        title,
        title_ascent,
        title_occupancy,
        entries,
        bare_symbol,
        explanation,
        explanation_height,
        swatches: if let GuideSectionBody::Swatches(strip) = &section.body {
            let (_, preferred) = intrinsic.strip_widths.as_ref().expect("swatch widths");
            Some(swatches::measure(
                strip,
                horizontal,
                inner_width.min(hard(preferred)?),
                theme,
                metrics,
                scope,
            )?)
        } else {
            None
        },
        color: match &section.body {
            GuideSectionBody::Symbols(_)
            | GuideSectionBody::Symbol(_)
            | GuideSectionBody::Alpha(_)
            | GuideSectionBody::AuthoredAlpha(_)
            | GuideSectionBody::Swatches(_) => None,
            GuideSectionBody::ContinuousColor(descriptor) => Some(ColorSection {
                descriptor: Arc::clone(descriptor),
                content: ColorContent::prepare(
                    descriptor,
                    inner_width,
                    horizontal,
                    theme,
                    metrics,
                    scope,
                )?,
                compact,
            }),
        },
    })
}

/// The only finite vertical allocation. Maxima pin excess to unused slack;
/// a failed section never receives another section's unused capacity.
fn section_capacities(
    sections: &[MeasuredSection],
    assignment: &Assignment,
    metrics: &LegendMetrics,
    scope: &FitScope,
) -> Result<Option<Vec<i64>>, PlanError> {
    if sections.iter().all(|section| section.horizontal) {
        return Ok(None);
    }
    let Some(height) = assignment.inner_height else {
        return Ok(None);
    };
    let mut tracks = Vec::new();
    fit::reserve(&mut tracks, sections.len(), "guide section capacities")?;
    let mut minimum = 0_i128;
    for section in sections {
        let track = section.track(assignment.inner_width, metrics)?;
        minimum = minimum
            .checked_add(i128::from(track.min))
            .ok_or_else(|| Error::Render("guide section minima overflow".into()))?;
        tracks.push(track);
    }
    let mut gaps = length(0)?;
    for _ in sections.iter().skip(1) {
        gaps = gaps.add_length(&metrics.exact.section_gap);
    }
    let reserve = hard(&gaps)?;
    let available = height
        .checked_sub(reserve)
        .filter(|value| *value >= 0)
        .ok_or_else(|| {
            scope.failure(
                FitKind::LegendOrGuide,
                "guide section gaps exceed the assigned height",
            )
        })?;
    if i128::from(available) < minimum {
        return Err(scope
            .failure(
                FitKind::LegendOrGuide,
                format!("guide cannot preserve every section's title and body minimum: {available} available quanta, {minimum} required"),
            )
            .into());
    }
    Ok(Some(
        fit::measured(allocate_tracks(&tracks, available, [0, 0], 0, false, scope))?.sizes,
    ))
}

fn stack_sections(
    measured: Vec<MeasuredSection>,
    assignment: &Assignment,
    metrics: &LegendMetrics,
    frame_minimum: (f64, f64),
    scope: &FitScope,
) -> Result<LegendLayout, PlanError> {
    let capacities = section_capacities(&measured, assignment, metrics, scope)?;
    let mut sections = Vec::new();
    fit::reserve(&mut sections, measured.len(), "measured guide sections")?;
    let mut top = length(0)?;
    // Round each section's occupied height separately, with the total section
    // gaps rounded once by `frame_size`. This matches `section_capacities` so
    // a natural frame can be reassigned without losing its section minima to
    // independent ceil boundaries of the summed exact height.
    let mut required_height = length(0)?;
    let mut width = length(0)?;
    let mut compact_changes = false;
    for (ordinal, mut section) in measured.into_iter().enumerate() {
        crate::operation::check()?;
        if ordinal > 0 {
            top = top.add_length(&metrics.exact.section_gap);
            required_height = required_height.add_length(&metrics.exact.section_gap);
        }
        let horizontal = section.horizontal;
        let section_scope = scope.child(AddressRole::LegendSection, ordinal)?;
        let capacity = capacities.as_ref().map(|values| values[ordinal]);
        let color = section.assigned_color(
            assignment,
            capacity,
            metrics,
            &mut compact_changes,
            &section_scope,
        )?;
        let mut flow = section.assigned_flow(
            color.as_ref(),
            assignment,
            capacity,
            &top,
            metrics,
            &section_scope,
        )?;
        let explanation = section.place_explanation(&top, &flow.height, metrics)?;
        let occupied = section
            .title_occupancy
            .add_length(&flow.height)
            .add_length(&section.explanation_height);
        let section_height = hard(&occupied)?;
        let section_width = if explanation.is_some() {
            length(assignment.inner_width)?
        } else if section.title_width.compare(&flow.width) == Ordering::Greater {
            section.title_width.clone()
        } else {
            flow.width.clone()
        };
        let (title_x, body_x) = section.horizontal_offsets(&section_width, &flow.width)?;
        let region = crate::layout::PixelRect::new(
            -pixels(body_x),
            pixels(hard(&section_width)? - body_x),
            -pixels(hard(&top.add_length(&occupied))?),
            -pixels(hard(&top)?),
        );
        select_entry_visibility(&mut flow.slots, region, horizontal, &section_scope)?;
        if width.compare(&section_width) == Ordering::Less {
            width = section_width.clone();
        }
        sections.push(SectionLayout {
            title_x,
            body_x,
            title: section.title,
            title_baseline: top
                .add_length(&length(section.title_ascent)?)
                .before(0.0)?
                .quanta(),
            top: top.round(SpatialRounding::NearestEven)?.quanta(),
            width: hard(&section_width)?,
            height: section_height,
            capacity,
            columns: flow.columns,
            entries: flow.slots,
            symbol: section
                .bare_symbol
                .map(|symbol| {
                    Ok::<_, Error>([
                        symbol.origin,
                        top.add_length(&length(symbol.ascent)?)
                            .before(0.0)?
                            .quanta(),
                    ])
                })
                .transpose()?,
            body_top: top
                .add_length(&section.title_occupancy)
                .round(SpatialRounding::NearestEven)?
                .quanta(),
            color,
            swatches: section.swatches,
            symbol_explanation: explanation,
        });
        top = top.add_length(&occupied);
        required_height = required_height.add_length(&length(section_height)?);
    }
    let (width, height) =
        assignment.frame_size([&width, &required_height], metrics, frame_minimum, scope)?;
    Ok(LegendLayout {
        width,
        height,
        sections,
        compact_changes,
    })
}

fn select_entry_visibility(
    slots: &mut [super::LegendSlot],
    region: crate::layout::PixelRect,
    horizontal: bool,
    scope: &FitScope,
) -> Result<(), PlanError> {
    let mut labels = crate::data::source::collect_source(slots.iter().map(|slot| {
        let plan = slot.block.plan();
        let (offset, anchor) = super::label_anchor(plan)?;
        let x = slot.label[0]
            .checked_add(offset)
            .ok_or_else(|| Error::Render("guide label anchor overflow".into()))?;
        let placement = crate::layout::text::placement::resolve(
            crate::render::backend::PlannedTextPlacement::baseline(
                crate::render::backend::Point2D::new(pixels(x), pixels(slot.label[1])),
                anchor,
                0.0,
            ),
            plan,
            None,
        )?;
        Ok(crate::render::backend::PlacedText {
            placement,
            plan: plan.clone(),
        })
    }))?;
    let indices = crate::data::source::collect_source((0..labels.len()).map(Ok))?;
    crate::layout::text::visibility::apply(&mut labels, &indices, region, !horizontal, scope)?;
    for (slot, label) in slots.iter_mut().zip(labels) {
        slot.block = TextBlock::from_resolved(label.plan);
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "one owner consumes fixed metrics, intrinsics, assignment and the global flow variant"
)]
#[expect(
    clippy::too_many_lines,
    reason = "measures per-section orientations and updates metrics consistently after uniform fit"
)]
fn measure_layout(
    descriptor: &PreparedGuide,
    intrinsic: &[SectionIntrinsics],
    assignment: &Assignment,
    placement: GuidePlacement,
    compact: bool,
    theme: &crate::text::TextRequestContext<'_, '_>,
    metrics: &mut LegendMetrics,
    mut frame_minimum: (f64, f64),
    compact_changes: &mut bool,
    scope: &FitScope,
) -> Result<LegendLayout, PlanError> {
    count_gaps(descriptor.sections.len())?;
    let compact_cap = assignment.compact_cap(metrics)?;
    if !compact {
        *compact_changes = descriptor
            .sections
            .iter()
            .zip(intrinsic)
            .any(|(section, intrinsic)| {
                let horizontal = section.is_horizontal(placement);
                intrinsic.entries.iter().any(|entry| {
                    entry_allocation(entry, intrinsic, assignment.inner_width, horizontal)
                        != entry_allocation(entry, intrinsic, compact_cap, horizontal)
                })
            });
    }
    let cap = if compact {
        compact_cap
    } else {
        assignment.inner_width
    };
    if cap <= 0 && descriptor.has_symbols() {
        return Err(scope
            .failure(
                FitKind::LegendOrGuide,
                "compact guide has no positive column width",
            )
            .into());
    }
    let mut measured = fit::collect(
        "measured guide sections",
        descriptor.sections.iter().zip(intrinsic).enumerate().map(
            |(ordinal, (section, intrinsic))| {
                measure_section(
                    section,
                    intrinsic,
                    cap,
                    section.is_horizontal(placement),
                    theme,
                    metrics,
                    &scope.child(AddressRole::LegendSection, ordinal)?,
                    assignment.inner_width,
                    compact,
                )
            },
        ),
    )?;
    // The parent can tighten the intrinsic trial. Freeze its selected text
    // capacities, then resolve em-relative keys and spacing without another
    // text fit or a second search for a width.
    let selected = measured
        .iter()
        .flat_map(|section| {
            section
                .entries
                .iter()
                .map(|entry| entry.block.plan())
                .chain(
                    section
                        .swatches
                        .iter()
                        .flat_map(swatches::MeasuredSwatches::label_plans),
                )
        })
        .filter(|plan| !plan.lines.is_empty())
        .map(|plan| plan.style.font_size)
        .chain(
            descriptor
                .continuous()
                .map(|_| theme.typography.guides.legend_label.get_font_size()),
        )
        .reduce(f64::max);
    let adjusted;
    let assignment = if let Some(size) = selected.filter(|&size| size < metrics.font_size) {
        (*metrics, frame_minimum) = Legend::metrics_at_size(descriptor, theme, placement, size)?;
        adjusted = Assignment::new(
            (pixels(assignment.width), assignment.height.map(pixels)),
            metrics,
            scope,
        )?;
        for (ordinal, (section, source)) in measured
            .iter_mut()
            .zip(descriptor.sections.iter())
            .enumerate()
        {
            for (entry, source) in section.entries.iter_mut().zip(source.entries()) {
                let key = KeyExtent::new(&source.key, metrics)?;
                let (ascent, descent) = text_extents(entry.block.plan())?;
                let key_offset = entry
                    .block
                    .plan()
                    .first_line_center_above_baseline_quanta()
                    .unwrap_or(0);
                let (key_ascent, key_descent) = key.baseline_extents(key_offset)?;
                entry.key_origin = key.origin;
                entry.chrome = key.chrome;
                entry.key_offset = key_offset;
                entry.ascent = ascent.max(key_ascent);
                entry.descent = descent.max(key_descent);
            }
            if let Some(plan) = &section.explanation {
                section.explanation_height = metrics.exact.row_gap.add_pixels(plan.height)?;
            }
            let section_scope = scope.child(AddressRole::LegendSection, ordinal)?;
            match &source.body {
                GuideSectionBody::Swatches(strip) => {
                    let (_, preferred) =
                        swatches::widths(strip, section.horizontal, theme, metrics)?;
                    section.swatches = Some(swatches::measure(
                        strip,
                        section.horizontal,
                        adjusted.inner_width.min(hard(&preferred)?),
                        theme,
                        metrics,
                        &section_scope,
                    )?);
                }
                GuideSectionBody::ContinuousColor(color) => {
                    section.color = Some(ColorSection {
                        descriptor: Arc::clone(color),
                        content: ColorContent::prepare(
                            color,
                            adjusted.inner_width,
                            section.horizontal,
                            theme,
                            metrics,
                            &section_scope,
                        )?,
                        compact,
                    });
                }
                GuideSectionBody::Symbols(_)
                | GuideSectionBody::Symbol(_)
                | GuideSectionBody::Alpha(_)
                | GuideSectionBody::AuthoredAlpha(_) => {}
            }
        }
        &adjusted
    } else {
        assignment
    };
    let layout = stack_sections(measured, assignment, metrics, frame_minimum, scope)?;
    if !compact {
        *compact_changes |= layout.compact_changes;
    }
    Ok(layout)
}

fn refine_horizontal_color_widths(
    descriptor: &PreparedGuide,
    placement: GuidePlacement,
    theme: &crate::text::TextRequestContext<'_, '_>,
    metrics: &LegendMetrics,
    intrinsics: &mut [SectionIntrinsics],
) -> Result<(), Error> {
    if !descriptor.sections.iter().any(|section| {
        matches!(section.body, GuideSectionBody::ContinuousColor(_))
            && section.is_horizontal(placement)
    }) {
        return Ok(());
    }
    let mut width = preferred_content_width(intrinsics)?;
    let mut explanations = Vec::new();
    fit::reserve(
        &mut explanations,
        descriptor.sections.len(),
        "guide horizontal explanation widths",
    )?;
    for section in descriptor.sections.iter() {
        crate::operation::check()?;
        let explanation = match &section.body {
            GuideSectionBody::ContinuousColor(color) if section.is_horizontal(placement) => {
                explanation_widths(color.ticks.numeric.explanation.as_ref(), theme)?
            }
            _ => None,
        };
        if let Some((_, preferred)) = &explanation {
            if width.compare(preferred).is_lt() {
                width = preferred.times(1);
            }
        }
        explanations.push(explanation);
    }
    let probe = add(hard(&width)?, 1)?;
    let root = FitScope::root();
    for (ordinal, section) in descriptor.sections.iter().enumerate() {
        crate::operation::check()?;
        let GuideSectionBody::ContinuousColor(color) = &section.body else {
            continue;
        };
        if !section.is_horizontal(placement) {
            continue;
        }
        let scope = root.child(AddressRole::LegendSection, ordinal)?;
        let body = ColorContent::prepare(color, probe, true, theme, metrics, &scope)
            .map_err(PlanError::into_error)?;
        let target = &mut intrinsics[ordinal];
        target.strip_widths = Some(body.horizontal_widths(metrics)?);
        target.explanation = explanations[ordinal].take();
    }
    Ok(())
}

pub(super) fn natural_preference(
    descriptor: &PreparedGuide,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let placement = GuidePlacement::Outside { horizontal: false };
    let (mut metrics, frame_minimum) = Legend::allocation_metrics(descriptor, theme, placement)?;
    let mut intrinsic = guide_intrinsics(descriptor, placement, theme, &metrics)?;
    refine_horizontal_color_widths(descriptor, placement, theme, &metrics, &mut intrinsic)?;
    // The text planner's conservative advance guard is a quantum, not a new
    // layout alternative. Include it once in the complete natural requirement.
    let width = metrics
        .outer_width(&length(hard(&preferred_content_width(&intrinsic)?)?)?)?
        .max(frame_minimum.0);
    let scope = FitScope::root();
    let assignment =
        Assignment::new((width, None), &metrics, &scope).map_err(PlanError::into_error)?;
    let layout = measure_layout(
        descriptor,
        &intrinsic,
        &assignment,
        placement,
        false,
        theme,
        &mut metrics,
        frame_minimum,
        &mut false,
        &scope,
    )
    .map_err(PlanError::into_error)?;
    Ok((pixels(layout.width), pixels(layout.height)))
}

pub(super) fn width_requirements(
    descriptor: &PreparedGuide,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<super::GuideWidths, Error> {
    let placement = GuidePlacement::Outside { horizontal: false };
    let (metrics, frame_minimum) = Legend::allocation_metrics(descriptor, theme, placement)?;
    let mut intrinsics = guide_intrinsics(descriptor, placement, theme, &metrics)?;
    refine_horizontal_color_widths(descriptor, placement, theme, &metrics, &mut intrinsics)?;
    section_widths(intrinsics, &metrics, frame_minimum.0)
}

/// Panel legends may stack several sections with independent orientations.
/// Project endpoint overhang and adjacent clearance at each section's real address.
pub(super) fn panel_intrinsics(
    slot: &super::discrete::GuideSlot,
    placement: GuidePlacement,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<((f64, f64), f64), Error> {
    let descriptor = &slot.descriptor;
    let (metrics, frame_minimum) = Legend::allocation_metrics(descriptor, theme, placement)?;
    let mut intrinsics = guide_intrinsics(descriptor, placement, theme, &metrics)?;
    // Share one initial probe width across all continuous sections so
    // section-local updates neither depend on declaration order nor rescan O(N²).
    // Include unwrapped explanation widths so minimum_height never over-reserves
    // wrapped lines that unwrap at a wider assigned width.
    let mut explanations = Vec::new();
    let color_width = if descriptor.continuous().is_some() {
        fit::reserve(
            &mut explanations,
            descriptor.sections.len(),
            "guide explanation widths",
        )?;
        let mut width = preferred_content_width(&intrinsics)?;
        for section in descriptor.sections.iter() {
            crate::operation::check()?;
            let explanation = match &section.body {
                GuideSectionBody::ContinuousColor(color) => {
                    explanation_widths(color.ticks.numeric.explanation.as_ref(), theme)?
                }
                _ => None,
            };
            if let Some((_, preferred)) = &explanation {
                if width.compare(preferred).is_lt() {
                    width = preferred.times(1);
                }
            }
            explanations.push(explanation);
        }
        Some(add(hard(&width)?, 1)?)
    } else {
        None
    };
    let mut min_height = length(0)?;
    for (ordinal, section) in descriptor.sections.iter().enumerate() {
        crate::operation::check()?;
        if ordinal > 0 {
            min_height = min_height.add_length(&metrics.exact.section_gap);
        }
        let horizontal = section.is_horizontal(placement);
        let section_height = match &section.body {
            GuideSectionBody::Symbols(_)
            | GuideSectionBody::Alpha(_)
            | GuideSectionBody::AuthoredAlpha(_) => {
                let mut height = 0;
                for entry in &intrinsics[ordinal].entries {
                    height = height.max(add(entry.key.ascent, entry.key.descent)?);
                }
                height
            }
            GuideSectionBody::Symbol(_) => {
                let symbol = intrinsics[ordinal]
                    .bare_symbol
                    .expect("bare symbol intrinsics");
                add(symbol.ascent, symbol.descent)?
            }
            GuideSectionBody::Swatches(strip) => {
                swatches::minimum_height(strip, horizontal, &metrics)?
            }
            GuideSectionBody::ContinuousColor(color) => {
                let scope =
                    FitScope::new(&slot.owner, 0).child(AddressRole::LegendSection, ordinal)?;
                let width = color_width.expect("continuous guide probe width");
                let body = ColorContent::prepare(color, width, horizontal, theme, &metrics, &scope)
                    .map_err(PlanError::into_error)?;
                if horizontal {
                    let section = &mut intrinsics[ordinal];
                    section.strip_widths = Some(body.horizontal_widths(&metrics)?);
                    section.explanation = explanations[ordinal].take();
                }
                body.track(&length(0)?, &metrics)?.min
            }
        };
        min_height = min_height.add_length(&length(section_height)?);
    }
    let minimum_height = metrics
        .outer_height(&length(hard(&min_height)?)?)?
        .max(frame_minimum.1);
    let widths = section_widths(intrinsics, &metrics, frame_minimum.0)?;
    Ok(((widths.minimum, minimum_height), widths.preferred))
}

fn section_widths(
    intrinsics: Vec<SectionIntrinsics>,
    metrics: &LegendMetrics,
    frame_minimum: f64,
) -> Result<super::GuideWidths, Error> {
    let mut title = 0;
    let mut minimum = length(0)?;
    let preferred = preferred_content_width(&intrinsics)?;
    for section in intrinsics {
        crate::operation::check()?;
        title = title.max(section.title_minimum);
        for candidate in std::iter::once(length(section.title_minimum)?)
            .chain(section.strip_widths.map(|(minimum, _)| minimum))
            .chain(section.explanation.map(|(minimum, _)| minimum))
            .chain(section.entries.into_iter().map(|entry| entry.minimum))
        {
            if minimum.compare(&candidate).is_lt() {
                minimum = candidate;
            }
        }
    }
    Ok(super::GuideWidths {
        title_minimum: metrics.outer_width(&length(title)?)?.max(frame_minimum),
        minimum: metrics
            .outer_width(&length(hard(&minimum)?)?)?
            .max(frame_minimum),
        preferred: metrics
            .outer_width(&length(hard(&preferred)?)?)?
            .max(frame_minimum),
        outside_gap: metrics.outside_gap,
    })
}

fn preferred_content_width(intrinsics: &[SectionIntrinsics]) -> Result<ExactLength, Error> {
    let mut preferred = length(0)?;
    for section in intrinsics {
        crate::operation::check()?;
        let title = length(add(section.title_preferred, 1)?)?;
        let symbols = (!section.entries.is_empty())
            .then(|| length(add(section.preferred_column, 1)?))
            .transpose()?;
        for candidate in std::iter::once(&title)
            .chain(symbols.as_ref())
            .chain(
                section
                    .strip_widths
                    .as_ref()
                    .map(|(_, preferred)| preferred),
            )
            .chain(section.explanation.as_ref().map(|(_, preferred)| preferred))
        {
            if preferred.compare(candidate).is_lt() {
                preferred = candidate.times(1);
            }
        }
    }
    Ok(preferred)
}

pub(super) fn measure_assigned(
    descriptor: Arc<PreparedGuide>,
    available: (f64, Option<f64>),
    placement: GuidePlacement,
    compact: bool,
    theme: &crate::text::TextRequestContext<'_, '_>,
    compact_changes: &mut bool,
    scope: &FitScope,
) -> Result<FitOutcome<Legend>, Error> {
    cache::measure_assigned(
        descriptor,
        available,
        placement,
        compact,
        theme,
        compact_changes,
        scope,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "native heatmaps supply a cell-aligned length after the common section measurement"
)]
pub(super) fn measure_uncached(
    descriptor: Arc<PreparedGuide>,
    available: (f64, Option<f64>),
    placement: GuidePlacement,
    compact: bool,
    theme: &crate::text::TextRequestContext<'_, '_>,
    compact_changes: &mut bool,
    scope: &FitScope,
    ramp_length: Option<f64>,
) -> Result<FitOutcome<Legend>, Error> {
    if !compact {
        *compact_changes = false;
    }
    let (mut metrics, frame_minimum) = Legend::allocation_metrics(&descriptor, theme, placement)?;
    if let Some(length) = ramp_length {
        metrics.preferred = length;
    }
    let available = match (placement, available.1) {
        (GuidePlacement::Inside, Some(height)) if available.0 > 0.0 && height > 0.0 => {
            let region = metrics.inside_region(crate::layout::PixelRect::new(
                0.0,
                available.0,
                0.0,
                height,
            ))?;
            (region.width(), Some(region.height()))
        }
        _ => available,
    };
    let assignment = match Assignment::new(available, &metrics, scope) {
        Ok(value) => value,
        Err(PlanError::Fit(failure)) => return Ok(FitOutcome::Miss(failure)),
        Err(PlanError::Fatal(error)) => return Err(error),
    };
    let intrinsic = guide_intrinsics(&descriptor, placement, theme, &metrics)?;
    let layout = match measure_layout(
        &descriptor,
        &intrinsic,
        &assignment,
        placement,
        compact,
        theme,
        &mut metrics,
        frame_minimum,
        compact_changes,
        scope,
    ) {
        Ok(value) => value,
        Err(PlanError::Fit(failure)) => return Ok(FitOutcome::Miss(failure)),
        Err(PlanError::Fatal(error)) => return Err(error),
    };
    let legend = Legend {
        number_font_size: theme
            .guide_text_appearance(crate::guides::GuideTextRole::Number)
            .theme
            .get_font_size(),
        descriptor,
        placement,
        metrics: Arc::new(metrics),
        available_width: assignment.width,
        available_height: assignment.height,
        layout: Arc::new(layout),
    };
    let bounds = legend.box_at(0.0, 0.0)?;
    let mut ink = crate::render::geometry::GeometrySnapshot::new();
    legend.visit_calls(bounds, |call| call.geometry(&mut ink))?;
    if ink.bounds().iter().any(|ink| {
        ink.left < bounds.left
            || ink.right > bounds.right
            || ink.bottom < bounds.bottom
            || ink.top > bounds.top
    }) {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::LegendOrGuide,
            "complete discrete guide ink exceeds its assigned allocation",
        )));
    }
    Ok(FitOutcome::Measured(legend))
}
