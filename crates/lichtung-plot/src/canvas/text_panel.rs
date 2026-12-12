//! Canvas-owned TextPanel content uses the active quantized sequence producer.

use super::{TextPanel, TextPanelPlan};
use crate::layout::fit::{self, FitOutcome, FitScope};
use crate::layout::kernel::{
    allocate_grid_axis, nearest_spatial_quanta, FitKind, GridRequirement, TrackSpec,
};
use crate::layout::text::placement;
use crate::layout::{AddressRole, PhysicalTextAlignment, PixelRect, ResolvedTextPlan, TextBlock};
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

impl TextPanel {
    fn appearances<'a>(
        &'a self,
        theme: &'a crate::theme::ResolvedTheme,
    ) -> [TextAppearance<'a>; 2] {
        [
            self.title
                .appearance(theme.typography.get_composition().get_text_panel_title()),
            self.body
                .appearance(theme.typography.get_composition().get_body()),
        ]
    }

    fn rows<'a, 'src>(
        &'a self,
        theme: &'a TextRequestContext<'_, 'src>,
    ) -> Result<[PanelRow<'a, 'src>; 2], Error> {
        let [title, body] = self.appearances(theme);
        let row = |text: &'a crate::Text, style: TextAppearance<'a>, owner| -> Result<_, Error> {
            let source = theme.authored(text, style)?;
            Ok(PanelRow {
                request: *theme,
                source,
                style: style.require_single()?,
                alignment: text.resolved_alignment(TextAlignment::Start),
                owner,
            })
        };
        Ok([
            row(&self.title, title, "text panel title")?,
            row(&self.body, body, "text panel body")?,
        ])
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
}

impl PanelRow<'_, '_> {
    fn measure(&self, width: f64, scope: &FitScope) -> Result<ResolvedTextPlan, fit::PlanError> {
        let (request, display) = self.source.bind(&self.request);
        let plan = fit::measured(fit::text(
            &request,
            display,
            self.style,
            width,
            self.alignment.into(),
            self.owner,
            scope,
        ))?;
        Ok(placement::reserve_rotation(plan)?)
    }

    fn minimum_height(&self, width: f64, preferred: i64, scope: &FitScope) -> Result<i64, Error> {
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
            ..*self
        };
        match fit::outcome(trial.measure(width, scope))? {
            FitOutcome::Measured(plan) => Ok(plan.occupied_height_quanta()),
            FitOutcome::Miss(_) => Ok(0),
        }
    }

    fn assign_height(
        &self,
        plan: ResolvedTextPlan,
        width: f64,
        height: i64,
        scope: &FitScope,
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
                scope,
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
        scope: &FitScope,
    ) -> Result<(TextBlock, PlannedTextPlacement), fit::PlanError> {
        let baseline = region.y1 - pixels(plan.first_baseline_quanta.unwrap_or(0));
        let (placement, _) = placement::place_block(&plan, region, self.alignment, Some(baseline))?;
        let plan = placement::contain(plan, placement, region, scope)?;
        Ok((TextBlock::from_resolved(plan), placement))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TextPanelIntrinsics {
    title: (f64, f64),
    body: (f64, f64),
    pub(super) minimum: (f64, f64),
    pub(super) preferred_width: f64,
}

impl TextPanelIntrinsics {
    pub(super) fn prepare(
        source: &TextPanel,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<Self, Error> {
        let [title_style, body_style] = source.appearances(theme);
        let title = fit::authored_widths(
            theme,
            source.get_title(),
            title_style,
            "text panel title intrinsics",
        )?;
        let body = fit::authored_widths(
            theme,
            source.get_body(),
            body_style,
            "text panel body intrinsics",
        )?;
        let lengths = theme.text_panel_lengths(
            title_style.theme.get_font_size(),
            body_style.theme.get_font_size(),
        )?;

        let horizontal = lengths.padding.horizontal();
        let title_floor = super::minimum_text_size(title_style)?;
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
        let title_ch = if title.1 <= title.0 {
            0.0
        } else {
            theme
                .measure_text(
                    "0",
                    title_style.theme,
                    PhysicalTextAlignment::Start,
                    "TextPanel title 66ch",
                    title_style.exact_override,
                )?
                .width()
        };
        let body_ch = if body.1 <= body.0 {
            0.0
        } else {
            theme
                .measure_text(
                    "0",
                    body_style.theme,
                    PhysicalTextAlignment::Start,
                    "TextPanel body 66ch",
                    body_style.exact_override,
                )?
                .width()
        };
        Ok(Self {
            title,
            body,
            minimum: (
                crate::theme::composition::hard(&horizontal.add_pixels(title.0.max(body.0))?)?,
                crate::theme::composition::hard(
                    &minimum
                        .padding
                        .vertical()
                        .add_length(&minimum.gap)
                        .add_length(&floor_pitch(title_style, title_floor)?)
                        .add_length(&floor_pitch(body_style, body_floor)?),
                )?,
            ),
            preferred_width: crate::theme::composition::hard(
                &horizontal.add_pixels(
                    title
                        .0
                        .max(title.1.min(66.0 * title_ch))
                        .max(body.0.max(body.1.min(66.0 * body_ch))),
                )?,
            )?,
        })
    }
}

pub(super) fn natural_height(
    source: &TextPanel,
    width: f64,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    let [title, body] = source.rows(theme)?;
    let lengths = theme.text_panel_lengths(
        title.style.theme.get_font_size(),
        body.style.theme.get_font_size(),
    )?;
    let available = crate::theme::composition::capacity(width, &lengths.padding.horizontal())?;
    let title = title
        .measure(available, &FitScope::root())
        .map_err(fit::PlanError::into_error)?;
    let body = body
        .measure(available, &FitScope::root())
        .map_err(fit::PlanError::into_error)?;
    let lengths = theme.text_panel_lengths(title.style.font_size, body.style.font_size)?;
    crate::theme::composition::hard(
        &lengths
            .padding
            .vertical()
            .add_length(&lengths.gap)
            .add_pixels(title.occupied_size().1)?
            .add_pixels(body.occupied_size().1)?,
    )
}

impl TextPanelPlan {
    #[expect(
        clippy::too_many_lines,
        reason = "the active TextPanel owns intrinsic text, assigned sequence tracks, and frozen placement"
    )]
    pub(super) fn measure(
        source: &TextPanel,
        index: usize,
        cell: PixelRect,
        theme: &crate::text::TextRequestContext<'_, '_>,
        intrinsics: TextPanelIntrinsics,
        scope: &FitScope,
    ) -> Result<Self, fit::PlanError> {
        let owner = scope.child(AddressRole::TextPanelContent, index)?;
        let title_scope = owner.child(AddressRole::TextPanelTitle, 0)?;
        let body_scope = owner.child(AddressRole::TextPanelBody, 0)?;
        let [title_row, body_row] = source.rows(theme)?;
        let [title_style, body_style] = [title_row.style, body_row.style];
        let (title_hard, title_preferred) = intrinsics.title;
        let (body_hard, body_preferred) = intrinsics.body;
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

        let lengths = theme.text_panel_lengths(
            title_style.theme.get_font_size(),
            body_style.theme.get_font_size(),
        )?;
        let horizontal = lengths.padding.horizontal();
        let content_width = nearest_spatial_quanta(
            crate::theme::composition::capacity(pixels(width), &horizontal)?.max(0.0),
        )?;
        let hard = nearest_spatial_quanta(crate::layout::kernel::required_length(
            title_hard.max(body_hard),
        )?)?;
        let column = TrackSpec {
            min: 0,
            preferred: 0,
            max: None,
            flexible: true,
        };
        let widths = [
            GridRequirement {
                start: 0,
                span: 1,
                hard: nearest_spatial_quanta(crate::layout::kernel::required_length(title_hard)?)?,
                preferred: nearest_spatial_quanta(crate::layout::kernel::required_length(
                    title_preferred.max(title_hard),
                )?)?,
                fill: false,
                address: &title_scope.address,
            },
            GridRequirement {
                start: 0,
                span: 1,
                hard: nearest_spatial_quanta(crate::layout::kernel::required_length(body_hard)?)?,
                preferred: nearest_spatial_quanta(crate::layout::kernel::required_length(
                    body_preferred.max(body_hard),
                )?)?,
                fill: false,
                address: &body_scope.address,
            },
        ];
        let assigned = match allocate_grid_axis(
            &[column],
            &widths,
            content_width,
            [0, 0],
            0,
            None,
            true,
            &owner,
        )? {
            FitOutcome::Measured(assigned) => assigned.sizes[0],
            FitOutcome::Miss(_) if content_width < hard => {
                let child = if title_hard >= body_hard {
                    &title_scope
                } else {
                    &body_scope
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
        let maximum_width = pixels(assigned);
        let title = title_row.measure(maximum_width, &title_scope)?;
        let body = body_row.measure(maximum_width, &body_scope)?;
        let title_height = title.occupied_height_quanta();
        let body_height = body.occupied_height_quanta();
        let title_minimum = title_row.minimum_height(maximum_width, title_height, &title_scope)?;
        let body_minimum = body_row.minimum_height(maximum_width, body_height, &body_scope)?;
        let rows = [(title_style, title_height), (body_style, body_height)].map(
            |(appearance, preferred)| {
                let fits = appearance
                    .layout
                    .is_some_and(|request| request.instructions().fit.is_some());
                TrackSpec {
                    min: 0,
                    preferred: 0,
                    max: fits.then_some(preferred),
                    flexible: fits,
                }
            },
        );
        let row_children = [
            GridRequirement {
                start: 0,
                span: 1,
                hard: title_minimum.min(title_height),
                preferred: title_height,
                fill: false,
                address: &title_scope.address,
            },
            GridRequirement {
                start: 1,
                span: 1,
                hard: body_minimum.min(body_height),
                preferred: body_height,
                fill: false,
                address: &body_scope.address,
            },
        ];
        let lengths = theme.text_panel_lengths(title.style.font_size, body.style.font_size)?;
        let vertical_reserve = lengths.padding.vertical().add_length(&lengths.gap);
        let content_height = nearest_spatial_quanta(
            crate::theme::composition::capacity(pixels(height), &vertical_reserve)?.max(0.0),
        )?;
        let allocation = fit::measured(allocate_grid_axis(
            &rows,
            &row_children,
            content_height,
            [0, 0],
            0,
            None,
            false,
            &owner,
        ))?;
        let title =
            title_row.assign_height(title, maximum_width, allocation.sizes[0], &title_scope)?;
        let body = body_row.assign_height(body, maximum_width, allocation.sizes[1], &body_scope)?;
        let lengths = theme.text_panel_lengths(title.style.font_size, body.style.font_size)?;
        let x = lengths.padding.left.after_pixels(pixels(x0))?;
        let right = lengths.padding.right.before_pixels(pixels(x1))?;
        if i128::from(allocation.sizes[0])
            + i128::from(allocation.sizes[1])
            + i128::from(allocation.trailing_slack)
            != i128::from(content_height)
        {
            return Err(
                Error::Render("TextPanel sequence left inconsistent content slack".into()).into(),
            );
        }
        let body_offset = lengths
            .padding
            .top
            .add_pixels(pixels(allocation.sizes[0]))?
            .add_length(&lengths.gap);
        let title_top = lengths.padding.top.before_pixels(pixels(y1))?;
        let body_top = body_offset.before_pixels(pixels(y1))?;
        let bottom = lengths.padding.bottom.after_pixels(pixels(y0))?;
        let (title, title_placement) = title_row.place(
            title,
            PixelRect::new(x, right, title_top - pixels(allocation.sizes[0]), title_top),
            &title_scope,
        )?;
        let (body, body_placement) = body_row.place(
            body,
            PixelRect::new(x, right, bottom, body_top),
            &body_scope,
        )?;
        Ok(Self {
            anchor: index,
            layer: format!("canvas-text-panel-{index}"),
            cell,
            title_placement,
            body_placement,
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
        let source = TextPanel::new(
            crate::Text::new("A")
                .style(style.clone())
                .layout(request.clone()),
            crate::Text::new("A\nA").style(style).layout(request),
        )
        .unwrap();
        let intrinsics = TextPanelIntrinsics::prepare(&source, &theme).unwrap();
        let lengths = theme.text_panel_lengths(10.0, 10.0).unwrap();
        let reserve =
            crate::theme::composition::hard(&lengths.padding.vertical().add_length(&lengths.gap))
                .unwrap();
        let plan = TextPanelPlan::measure(
            &source,
            0,
            PixelRect::new(0.0, 160.0, 0.0, reserve + 20.0),
            &theme,
            intrinsics,
            &FitScope::root(),
        )
        .expect("both assigned rows have feasible fractional sizes");
        assert!(plan.title.height() > 0.0 && plan.body.height() > 0.0);
        assert!(plan.title.height() + plan.body.height() <= 20.0);
        assert!(plan.body.plan().style.font_size < 10.0);
        environment.operation().unwrap().seal_fonts().unwrap();
        let mut backend = crate::render::svg_backend::SvgBackend::in_memory_with_fonts(
            160.0,
            120.0,
            &environment,
        );
        backend.begin(160.0, 120.0).unwrap();
        backend
            .draw_planned_text(plan.title_placement, plan.title.plan())
            .unwrap();
        backend
            .draw_planned_text(plan.body_placement, plan.body.plan())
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
