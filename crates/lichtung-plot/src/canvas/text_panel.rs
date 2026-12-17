//! Canvas-owned TextPanel content uses the active quantized sequence producer.

use super::{PanelProseRef, TextPanelPlan};
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{
    allocate_grid_axis, nearest_spatial_quanta, FitKind, GridRequirement, TrackSpec,
};
use crate::layout::text::placement;
use crate::layout::{
    AddressRole, ComponentAddress, PhysicalTextAlignment, PixelRect, PreparedTextRequirement,
    PreparedTextRole, ResolvedTextPlan, TextBlock,
};
use crate::render::backend::PlannedTextPlacement;
use crate::text::{TextAppearance, TextRequestContext};
use crate::{text::TextAlignment, Error};

#[expect(
    clippy::cast_precision_loss,
    reason = "the assigned cell is bounded by exact u32 root dimensions"
)]
fn pixels(quanta: i64) -> f64 {
    quanta as f64 / 1024.0
}

impl<'prose> PanelProseRef<'prose> {
    pub(crate) fn append_census_requirements(
        &self,
        request: &crate::text::TextRequestContext<'_, '_>,
        owner: &ComponentAddress,
        index: usize,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<(), Error> {
        let address = owner.child(
            AddressRole::TextPanelContent,
            u32::try_from(index)
                .map_err(|_| Error::Render("text-panel census index overflowed".into()))?,
        )?;
        let typography = request.typography.get_composition();
        for (slot, role, source, appearance) in [
            (
                AddressRole::TextPanelTitle,
                PreparedTextRole::Header,
                self.title,
                typography.get_text_panel_title(),
            ),
            (
                AddressRole::TextPanelBody,
                PreparedTextRole::Body,
                Some(self.body),
                typography.get_body(),
            ),
        ] {
            let Some(source) = source else { continue };
            PreparedTextRequirement::push_authored(
                requirements,
                address.child(slot, 0)?,
                role,
                Some(source),
                appearance,
                true,
                Some(stage),
            )?;
        }
        Ok(())
    }

    fn appearances<'a>(
        &'a self,
        theme: &'a crate::theme::ResolvedTheme,
    ) -> (Option<TextAppearance<'a>>, TextAppearance<'a>)
    where
        'prose: 'a,
    {
        let roles = theme.typography.get_composition();
        (
            self.title
                .map(|text| text.appearance(roles.get_text_panel_title())),
            self.body.appearance(roles.get_body()),
        )
    }

    fn rows<'a, 'src>(
        &'a self,
        theme: &'a TextRequestContext<'_, 'src>,
        panel: Option<&FitScope>,
    ) -> Result<(Option<PanelRow<'a, 'src>>, PanelRow<'a, 'src>), Error>
    where
        'prose: 'a,
    {
        let (title, body) = self.appearances(theme);
        let row =
            |text: &'a crate::Text, style: TextAppearance<'a>, owner, role| -> Result<_, Error> {
                let source = theme.authored(text, style)?;
                Ok(PanelRow {
                    request: *theme,
                    source,
                    style: style.require_single()?,
                    alignment: text.resolved_alignment(TextAlignment::Start),
                    owner,
                    scope: match panel {
                        Some(panel) => panel.child(role, 0)?,
                        None => FitScope::root(),
                    },
                })
            };
        Ok((
            self.title
                .zip(title)
                .map(|(text, style)| {
                    row(text, style, "text panel title", AddressRole::TextPanelTitle)
                })
                .transpose()?,
            row(
                self.body,
                body,
                "text panel body",
                AddressRole::TextPanelBody,
            )?,
        ))
    }
}

// The same prepared display and range map must reach the width pass, the
// sequence's floor and the final height-constrained fit.
struct PanelRow<'a, 'src> {
    request: TextRequestContext<'a, 'src>,
    source: crate::theme::AuthoredSource<'a>,
    style: TextAppearance<'a>,
    alignment: TextAlignment,
    owner: &'static str,
    scope: FitScope,
}

impl PanelRow<'_, '_> {
    fn measure(&self, width: f64) -> Result<ResolvedTextPlan, fit::PlanError> {
        let (request, display) = self.source.bind(&self.request);
        let plan = fit::measured(fit::text(
            &request,
            display,
            self.style,
            width,
            self.alignment.into(),
            self.owner,
            &self.scope,
        ))?;
        Ok(placement::reserve_rotation(plan)?)
    }

    fn minimum_height(&self, width: f64, preferred: i64) -> Result<i64, Error> {
        let Some(layout) = self.style.layout.filter(|l| l.get_fit().is_some()) else {
            return Ok(preferred);
        };
        let (request, display) = self.source.bind(&self.request);
        if request.trial.styles.is_none() {
            return Ok(crate::layout::text::font_fit::minimum_height(
                &request, display, self.style,
            )?
            .unwrap_or(preferred));
        }
        // Nominal metrics for a single font cannot bound a formula or a
        // fixed-size run. Measure the real inline content at its allowed floor.
        if layout
            .get_overflow()
            .is_some_and(|overflow| *overflow != crate::text::TextOverflow::complete())
        {
            return Ok(0);
        }
        let style = self
            .style
            .theme
            .clone()
            .font_size(super::minimum_text_size(self.style)?)?;
        let mut floor = layout.clone();
        floor.edit_instructions().fit = None;
        let trial = PanelRow {
            style: TextAppearance {
                theme: &style,
                layout: Some(&floor),
                ..self.style
            },
            source: self.source.clone(),
            scope: self.scope.clone(),
            ..*self
        };
        match fit::outcome(trial.measure(width))? {
            FitOutcome::Measured(plan) => Ok(plan.occupied_height_quanta()),
            FitOutcome::Miss(_) => Ok(0),
        }
    }

    fn width_requirement(
        &self,
        (hard, preferred): (f64, f64),
    ) -> Result<GridRequirement<'_>, Error> {
        let required =
            |value| nearest_spatial_quanta(crate::layout::kernel::required_length(value)?);
        Ok(GridRequirement {
            start: 0,
            span: 1,
            hard: required(hard)?,
            preferred: required(preferred.max(hard))?,
            fill: false,
            address: &self.scope.address,
        })
    }

    fn track(
        &self,
        plan: &ResolvedTextPlan,
        width: f64,
        start: usize,
    ) -> Result<(TrackSpec, GridRequirement<'_>), Error> {
        let preferred = plan.occupied_height_quanta();
        let minimum = self.minimum_height(width, preferred)?;
        let fits = self
            .style
            .layout
            .is_some_and(|request| request.instructions().fit.is_some());
        Ok((
            TrackSpec {
                min: 0,
                preferred: 0,
                max: fits.then_some(preferred),
                flexible: fits,
                sizing: crate::layout::kernel::TrackSizing::Legacy,
                weight: 0.0,
            },
            GridRequirement {
                start,
                span: 1,
                hard: minimum.min(preferred),
                preferred,
                fill: false,
                address: &self.scope.address,
            },
        ))
    }

    fn assign_height(
        &self,
        plan: ResolvedTextPlan,
        width: f64,
        height: i64,
    ) -> Result<ResolvedTextPlan, fit::PlanError> {
        if plan.fit_input.is_some() {
            let (request, display) = self.source.bind(&self.request);
            let assigned = fit::measured(crate::layout::text::request::measure_height(
                &request,
                display,
                self.style,
                width,
                pixels(height),
                self.alignment.into(),
                self.owner,
                &self.scope,
            ))?;
            Ok(placement::reserve_rotation(assigned)?)
        } else {
            Ok(plan)
        }
    }

    fn place(
        &self,
        plan: ResolvedTextPlan,
        region: PixelRect,
    ) -> Result<(TextBlock, PlannedTextPlacement), fit::PlanError> {
        let baseline = region.y1 - pixels(plan.first_baseline_quanta.unwrap_or(0));
        let (placement, _) = placement::place_block(&plan, region, self.alignment, Some(baseline))?;
        let plan = placement::contain(plan, placement, region, &self.scope)?;
        Ok((TextBlock::from_resolved(plan), placement))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TextPanelIntrinsics {
    title: Option<(f64, f64)>,
    body: (f64, f64),
    pub(crate) minimum: (f64, f64),
    pub(crate) preferred_width: f64,
}

impl TextPanelIntrinsics {
    pub(crate) fn prepare(
        source: PanelProseRef<'_>,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<Self, Error> {
        let (title_style, body_style) = source.appearances(theme);
        let title = source
            .title
            .zip(title_style)
            .map(|(text, style)| {
                fit::authored_widths(theme, text, style, "text panel title intrinsics")
            })
            .transpose()?;
        let body =
            fit::authored_widths(theme, source.body, body_style, "text panel body intrinsics")?;
        let lengths = theme.text_panel_lengths(
            title_style.map(|style| style.theme.get_font_size()),
            body_style.theme.get_font_size(),
        )?;
        let horizontal = lengths.padding.horizontal();
        let title_floor = title_style.map(super::minimum_text_size).transpose()?;
        let body_floor = super::minimum_text_size(body_style)?;
        let minimum = theme.text_panel_lengths(title_floor, body_floor)?;
        let floor_pitch = |appearance: TextAppearance<'_>, size| -> Result<_, Error> {
            Ok(appearance
                .theme
                .clone()
                .font_size(size)?
                .line_pitch_exact()?
                .times(u32::from(!appearance.hidden())))
        };
        let preferred =
            |(hard, full): (f64, f64), style: TextAppearance<'_>, owner| -> Result<f64, Error> {
                if full <= hard {
                    return Ok(hard);
                }
                let ch = theme
                    .measure_text(
                        "0",
                        style.theme,
                        PhysicalTextAlignment::Start,
                        owner,
                        style.exact_override,
                    )?
                    .width();
                Ok(hard.max(full.min(66.0 * ch)))
            };
        let mut height = minimum.padding.vertical().add_length(&minimum.gap);
        let mut hard = body.0;
        let mut width = preferred(body, body_style, "TextPanel body 66ch")?;
        if let Some(((widths, style), floor)) = title.zip(title_style).zip(title_floor) {
            hard = hard.max(widths.0);
            width = width.max(preferred(widths, style, "TextPanel title 66ch")?);
            height = height.add_length(&floor_pitch(style, floor)?);
        }
        height = height.add_length(&floor_pitch(body_style, body_floor)?);
        Ok(Self {
            title,
            body,
            minimum: (
                crate::theme::composition::hard(&horizontal.add_pixels(hard)?)?,
                crate::theme::composition::hard(&height)?,
            ),
            preferred_width: crate::theme::composition::hard(&horizontal.add_pixels(width)?)?,
        })
    }
    fn assigned_width(
        &self,
        title_row: Option<&PanelRow<'_, '_>>,
        body_row: &PanelRow<'_, '_>,
        width: i64,
        theme: &crate::theme::ResolvedTheme,
        owner: &FitScope,
    ) -> Result<f64, fit::PlanError> {
        let lengths = theme.text_panel_lengths(
            title_row.map(|row| row.style.theme.get_font_size()),
            body_row.style.theme.get_font_size(),
        )?;
        let content_width = nearest_spatial_quanta(
            crate::theme::composition::capacity(pixels(width), &lengths.padding.horizontal())?
                .max(0.0),
        )?;
        let column = TrackSpec {
            min: 0,
            preferred: 0,
            max: None,
            flexible: true,
            sizing: crate::layout::kernel::TrackSizing::Legacy,
            weight: 0.0,
        };
        let body_width = body_row.width_requirement(self.body)?;
        let widths: &[GridRequirement<'_>] = if let Some((row, widths)) = title_row.zip(self.title)
        {
            &[row.width_requirement(widths)?, body_width]
        } else {
            &[body_width]
        };
        let assigned = match allocate_grid_axis(
            &[column],
            widths,
            content_width,
            [0, 0],
            0,
            None,
            &[],
            true,
            owner,
        )? {
            FitOutcome::Measured(assigned) => assigned.sizes[0],
            FitOutcome::Miss(_) if widths.iter().any(|row| row.hard > content_width) => {
                let child = match (title_row, widths) {
                    (Some(row), [title, body]) if title.hard >= body.hard => &row.scope,
                    _ => &body_row.scope,
                };
                return Err(child
                    .failure(
                        FitKind::Text,
                        "TextPanel hard unbroken text exceeds its assigned content width",
                    )
                    .into());
            }
            FitOutcome::Miss(reason) => return Err(reason.into()),
        };
        Ok(pixels(assigned))
    }
}

pub(crate) fn natural_height(
    source: PanelProseRef<'_>,
    width: f64,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    measured_height(source, width, theme, false)
}

pub(super) fn hard_height(
    source: PanelProseRef<'_>,
    width: f64,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    measured_height(source, width, theme, true)
}

fn measured_height(
    source: PanelProseRef<'_>,
    width: f64,
    theme: &crate::text::TextRequestContext<'_, '_>,
    hard: bool,
) -> Result<f64, Error> {
    let (title, body) = source.rows(theme, None)?;
    let lengths = theme.text_panel_lengths(
        title.as_ref().map(|row| row.style.theme.get_font_size()),
        body.style.theme.get_font_size(),
    )?;
    let available = crate::theme::composition::capacity(width, &lengths.padding.horizontal())?;
    let title_plan = title
        .as_ref()
        .map(|row| row.measure(available))
        .transpose()
        .map_err(fit::PlanError::into_error)?;
    let body_plan = body
        .measure(available)
        .map_err(fit::PlanError::into_error)?;
    let lengths = theme.text_panel_lengths(
        title_plan.as_ref().map(|plan| plan.style.font_size),
        body_plan.style.font_size,
    )?;
    let mut height = lengths.padding.vertical().add_length(&lengths.gap);
    let row_height = |row: &PanelRow<'_, '_>, plan: &ResolvedTextPlan| -> Result<f64, Error> {
        if hard {
            Ok(pixels(row.track(plan, available, 0)?.1.hard))
        } else {
            Ok(plan.occupied_size().1)
        }
    };
    if let Some((row, plan)) = title.as_ref().zip(title_plan.as_ref()) {
        height = height.add_pixels(row_height(row, plan)?)?;
    }
    crate::theme::composition::hard(&height.add_pixels(row_height(&body, &body_plan)?)?)
}

pub(crate) fn standalone_measure(
    source: PanelProseRef<'_>,
    cell: PixelRect,
    theme: &crate::text::TextRequestContext<'_, '_>,
    intrinsics: TextPanelIntrinsics,
    scope: &FitScope,
) -> Result<TextPanelPlan, fit::PlanError> {
    let mut plan = TextPanelPlan::measure(source, 0, cell, theme, intrinsics, scope)?;
    "composition-text-panel".clone_into(&mut plan.layer);
    Ok(plan)
}

impl TextPanelPlan {
    pub(super) fn baseline(&self) -> Result<Option<(f64, f64)>, Error> {
        let (block, placement) = self
            .title
            .as_ref()
            .filter(|(block, _)| !block.plan().lines.is_empty())
            .unwrap_or(&self.body);
        let Some(y) = placement.horizontal_baseline(block.plan())? else {
            return Ok(None);
        };
        let mut height = self.used_height;
        // An explicit anchor or screen offset can place a row below its
        // nominal band. Preserve the actual selected, clipped footprint.
        for (block, placement) in self.title.iter().chain([&self.body]) {
            if !block.plan().lines.is_empty() {
                let bounds = placement::footprint(*placement, block.plan())?;
                height = height.max(self.cell.y1 - bounds.y0);
            }
        }
        Ok(Some((self.cell.y1 - y, height)))
    }

    pub(super) fn move_into(mut self, cell: PixelRect) -> Self {
        let dy = cell.y1 - self.cell.y1;
        for (block, placement) in self.title.iter_mut().chain([&mut self.body]) {
            placement.position.y += dy;
            *block = TextBlock::from_resolved(block.plan().with_shifted_paint_region(0., dy));
        }
        self.cell = cell;
        self
    }

    pub(super) fn measure(
        source: PanelProseRef<'_>,
        index: usize,
        cell: PixelRect,
        theme: &crate::text::TextRequestContext<'_, '_>,
        intrinsics: TextPanelIntrinsics,
        scope: &FitScope,
    ) -> Result<Self, fit::PlanError> {
        let owner = scope.child(AddressRole::TextPanelContent, index)?;
        let (title_row, body_row) = source.rows(theme, Some(&owner))?;
        let x0 = nearest_spatial_quanta(cell.x0)?;
        let x1 = nearest_spatial_quanta(cell.x1)?;
        let y0 = nearest_spatial_quanta(cell.y0)?;
        let y1 = nearest_spatial_quanta(cell.y1)?;
        let width = x1
            .checked_sub(x0)
            .ok_or_else(|| Error::Render("TextPanel width overflowed".into()))?;
        let height = y1
            .checked_sub(y0)
            .ok_or_else(|| Error::Render("TextPanel height overflowed".into()))?;

        let maximum_width =
            intrinsics.assigned_width(title_row.as_ref(), &body_row, width, theme, &owner)?;
        let title = title_row
            .as_ref()
            .map(|row| row.measure(maximum_width))
            .transpose()?;
        let body = body_row.measure(maximum_width)?;
        let lengths = theme.text_panel_lengths(
            title.as_ref().map(|plan| plan.style.font_size),
            body.style.font_size,
        )?;
        let vertical_reserve = lengths.padding.vertical().add_length(&lengths.gap);
        let content_height = nearest_spatial_quanta(
            crate::theme::composition::capacity(pixels(height), &vertical_reserve)?.max(0.0),
        )?;
        let body_index = usize::from(title.is_some());
        let (track, child) = body_row.track(&body, maximum_width, body_index)?;
        let allocate = |rows: &[TrackSpec], children: &[GridRequirement<'_>]| {
            allocate_grid_axis(
                rows,
                children,
                content_height,
                [0, 0],
                0,
                None,
                &[],
                false,
                &owner,
            )
        };
        let allocation = fit::measured(
            if let Some((row, plan)) = title_row.as_ref().zip(title.as_ref()) {
                let (title_track, title_child) = row.track(plan, maximum_width, 0)?;
                allocate(&[title_track, track], &[title_child, child])
            } else {
                allocate(&[track], &[child])
            },
        )?;
        if allocation
            .sizes
            .iter()
            .copied()
            .map(i128::from)
            .sum::<i128>()
            + i128::from(allocation.trailing_slack)
            != i128::from(content_height)
        {
            return Err(
                Error::Render("TextPanel sequence left inconsistent content slack".into()).into(),
            );
        }
        let title = title_row
            .as_ref()
            .zip(title)
            .map(|(row, plan)| row.assign_height(plan, maximum_width, allocation.sizes[0]))
            .transpose()?;
        let body = body_row.assign_height(body, maximum_width, allocation.sizes[body_index])?;
        let lengths = theme.text_panel_lengths(
            title.as_ref().map(|plan| plan.style.font_size),
            body.style.font_size,
        )?;
        let x = lengths.padding.left.after_pixels(pixels(x0))?;
        let right = lengths.padding.right.before_pixels(pixels(x1))?;
        let mut offset = lengths.padding.top;
        let title = if let Some((row, plan)) = title_row.zip(title) {
            let top = offset.before_pixels(pixels(y1))?;
            let height = pixels(allocation.sizes[0]);
            offset = offset.add_pixels(height)?.add_length(&lengths.gap);
            Some(row.place(plan, PixelRect::new(x, right, top - height, top))?)
        } else {
            None
        };
        let body_top = offset.before_pixels(pixels(y1))?;
        let bottom = lengths.padding.bottom.after_pixels(pixels(y0))?;
        let body = body_row.place(body, PixelRect::new(x, right, bottom, body_top))?;
        Ok(Self {
            anchor: index,
            layer: format!("canvas-text-panel-{index}"),
            used_height: pixels(height - allocation.trailing_slack),
            cell,
            title,
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::canonical::{named_stack, PreparedFontEnvironment};
    use crate::layout::text::metric_tests::font;
    use crate::render::backend::Backend;

    #[test]
    fn ink_only_fit_floors_still_allocate_and_remeasure_real_text_panel_rows() {
        let resolved = crate::Theme::publication().resolve().unwrap();
        let text = crate::text::TextService::default();
        let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![
            font("Ink", &['0', 'A'], Some((0, 0)), (0, 0)),
            font("Unused", &['B'], Some((0, 0)), (0, 0)),
        ]);
        text.fonts.set(environment.clone()).unwrap();
        let theme = crate::text::TextRequestContext::new(&resolved, &text);
        let style = theme
            .typography
            .composition
            .body
            .clone()
            .stack(named_stack(&["Ink", "Unused"]))
            .unwrap()
            .font_size(10.0)
            .unwrap();
        let request =
            crate::text::TextLayout::default().fit(crate::text::TextFit::shrink_to(2.0).unwrap());
        let source: crate::canvas::PanelProse = crate::layout::TextPanel::new(
            crate::Text::new("A")
                .style(style.clone())
                .layout(request.clone()),
            crate::Text::new("A\nA").style(style).layout(request),
        )
        .unwrap()
        .into();
        let intrinsics = TextPanelIntrinsics::prepare(source.as_ref(), &theme).unwrap();
        let lengths = theme.text_panel_lengths(Some(10.0), 10.0).unwrap();
        let reserve =
            crate::theme::composition::hard(&lengths.padding.vertical().add_length(&lengths.gap))
                .unwrap();
        let plan = TextPanelPlan::measure(
            source.as_ref(),
            0,
            PixelRect::new(0.0, 160.0, 0.0, reserve + 20.0),
            &theme,
            intrinsics,
            &FitScope::root(),
        )
        .expect("both assigned rows have feasible fractional sizes");
        let (title, title_placement) = plan.title.unwrap();
        let (body, body_placement) = plan.body;
        assert!(title.height() > 0.0 && body.height() > 0.0);
        assert!(title.height() + body.height() <= 20.0);
        assert!(body.plan().style.font_size < 10.0);
        environment.operation().unwrap().seal_fonts().unwrap();
        let mut backend = crate::render::svg_backend::SvgBackend::in_memory_with_fonts(
            160.0,
            120.0,
            &environment,
        );
        backend.begin(160.0, 120.0).unwrap();
        backend
            .draw_planned_text(title_placement, title.plan())
            .unwrap();
        backend
            .draw_planned_text(body_placement, body.plan())
            .unwrap();
        backend.end().unwrap();
        let scene = crate::scene::RenderedScene::new(
            crate::layout::RootSize::new(160, 120),
            backend.into_output(),
        )
        .unwrap();
        assert!(scene
            .svg_with_text_as_paths()
            .unwrap()
            .windows(5)
            .any(|bytes| bytes == b"<path"));
        assert!(!scene
            .png_bytes(&crate::output::PngOptions {
                sizing: crate::output::PngSizing::Source,
                ..crate::output::PngOptions::default()
            })
            .unwrap()
            .is_empty());
    }
}
