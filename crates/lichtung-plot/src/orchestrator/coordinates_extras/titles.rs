//! Secondary and floating titles belong to their effective panel axis. The
//! numeric explanation and temporal context are independent measured siblings.
use super::{
    AxisRef, AxisSide, AxisText, PixelRect, PlacedText, Point2D, ResolvedTheme, TextAnchor,
    TextRequestContext,
};
use crate::layout::{fit, text::placement, AddressRole, Axis, PreparedTextRequirement};
use crate::orchestrator::registration::PlotRegistration;
use crate::theme::TextTheme;
use crate::{Error, Text};

pub(super) fn side_slot(side: AxisSide) -> (usize, AddressRole) {
    match side {
        AxisSide::Top => (0, AddressRole::AxisTop),
        AxisSide::Right => (1, AddressRole::AxisRight),
        AxisSide::Bottom => (2, AddressRole::AxisBottom),
        AxisSide::Left => (3, AddressRole::AxisLeft),
    }
}

pub(super) fn visible(text: Option<&Text>) -> Option<&Text> {
    text.filter(|text| {
        !text
            .get_layout()
            .is_some_and(crate::text::TextLayout::hidden)
    })
}

impl super::CoordinateExtrasSnapshot {
    pub(super) fn retain_hidden_title(
        &mut self,
        axis: &AxisRef,
        options: &crate::coordinates::AxisOptions,
        theme: &ResolvedTheme,
        time: bool,
    ) -> crate::Result<()> {
        if let Some(text) = options
            .label
            .as_ref()
            .filter(|text| !options.visible || visible(Some(text)).is_none())
        {
            let size = text.appearance(&role(theme, time)?).theme.get_font_size();
            self.hide_axis_text(axis, AxisText::Title, size)?;
        }
        Ok(())
    }

    pub(super) fn push_axis_text(
        &mut self,
        axis: Option<&AxisRef>,
        role: AxisText,
        text: &Text,
        style: &TextTheme,
        placed: Option<PlacedText>,
    ) -> crate::Result<()> {
        if let Some(axis) = axis {
            if placed.is_some() {
                self.bind_axis_text(axis, role)?;
            } else {
                self.hide_axis_text(axis, role, text.appearance(style).theme.get_font_size())?;
            }
        }
        if let Some(placed) = placed {
            crate::render::backend::reserve_text_records(&mut self.texts, 1)?;
            self.texts.push(placed);
        }
        Ok(())
    }
}

pub(super) fn generated_time(
    registered: &PlotRegistration<'_>,
    axis: &crate::coordinates::SecondaryAxis,
    index: usize,
) -> bool {
    let opts = axis.get_options();
    let reference = AxisRef::secondary(axis.side(), index);
    let ticks = registered.secondary_ticks(&reference, opts);
    opts.visible
        && !ticks.has_display_ticks()
        && ticks.exact_ticks.is_none()
        && registered.secondary_temporal.contains_key(&reference)
}

// Preserve the two existing title roles, including the exact-tick branch.
pub(super) fn role(theme: &ResolvedTheme, generated_time: bool) -> crate::Result<TextTheme> {
    if generated_time {
        return theme.typography.axes.axis_title.try_copy();
    }
    let mut style = theme.typography.axes.tick_label.try_copy()?;
    style.font_size = (style.font_size * 0.95).max(6.);
    Ok(style)
}

pub(crate) fn append_requirements(
    registered: &PlotRegistration<'_>,
    requirements: &mut Vec<PreparedTextRequirement>,
    stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> crate::Result<()> {
    visit(registered, |options, ticks, style, owner, slot| {
        let address = registered.scope.address.child(
            owner,
            u32::try_from(slot)
                .map_err(|_| Error::Render("extra axis title index overflow".into()))?,
        )?;
        if ticks.has_display_ticks() {
            let tick = super::label_style(&registered.appearance, super::SECONDARY_MAJOR_SCALE)?;
            crate::layout::text::push_tick_labels(
                requirements,
                &address,
                crate::layout::DisplayTick::visible_labels(ticks.display_labels(), (&tick).into())?,
                (&tick).into(),
                Some(stage),
            )?;
        }
        PreparedTextRequirement::push_authored(
            requirements,
            address,
            crate::layout::PreparedTextRole::AxisTitle,
            visible(options.label.as_ref()),
            style,
            false,
            Some(stage),
        )
    })
}

/// Only the panel-parallel hard span is known before measuring the actual
/// tick set. Never invoke an axis formatter to estimate the perpendicular band.
pub(crate) fn minimum(
    registered: &PlotRegistration<'_>,
    request: &TextRequestContext<'_, '_>,
    mut spans: [f64; 2],
) -> crate::Result<[f64; 2]> {
    visit(registered, |options, ticks, style, owner, _| {
        let vertical = matches!(owner, AddressRole::AxisLeft | AddressRole::AxisRight);
        let side = usize::from(vertical);
        if ticks.has_display_ticks() {
            let tick = super::label_style(&registered.appearance, super::SECONDARY_MAJOR_SCALE)?;
            spans[side] = spans[side].max(Axis::exact_minimum(
                request,
                ticks.display_labels(),
                (&tick).into(),
                side,
            )?);
        }
        let Some(text) = visible(options.label.as_ref()) else {
            return Ok(());
        };
        if !default_literal(Some(text)) {
            let hard = Axis::title_span(request, text, text.appearance(style), vertical)?;
            let span = &mut spans[usize::from(vertical)];
            *span = span.max(hard);
        }
        Ok(())
    })?;
    let kind = registered.source.kind();
    let inset = crate::layout::interior::InteriorRoute::classify(kind).is_coordinate()
        || kind == crate::plots::PlotKind::Drawing;
    if inset && spans.iter().any(|&span| span > 0.) {
        let (left, right, bottom, top) = super::extra_gutters_for_panel(
            registered,
            !super::channel_blocks(registered).is_empty(),
        );
        // Invert the cap in inset_panel_box_for_panel. The assigned body
        // includes the extra bands, but the actual title span excludes them.
        let body =
            |span: f64, gutters: f64| (span + gutters).min(span / (1. - super::MAX_INSET_FRACTION));
        spans = [body(spans[0], left + right), body(spans[1], bottom + top)];
    }
    Ok(spans)
}

fn visit(
    registered: &PlotRegistration<'_>,
    mut visitor: impl FnMut(
        &crate::coordinates::AxisOptions,
        &crate::coordinates::AxisOptions,
        &TextTheme,
        AddressRole,
        usize,
    ) -> crate::Result<()>,
) -> crate::Result<()> {
    let source = registered.source;
    if source.secondary_axes_spec().is_empty() && source.floating_axes_spec().is_empty() {
        return Ok(());
    }
    let path = registered.scope.local_panel_path();
    let facet = registered.scope.numeric_owner.original_facet.as_ref();
    let mut push = |options: &crate::coordinates::AxisOptions,
                    ticks: &crate::coordinates::AxisOptions,
                    owner,
                    slot,
                    time| {
        if options.visible {
            visitor(
                options,
                ticks,
                &role(&registered.appearance, time)?,
                owner,
                slot,
            )?;
        }
        Ok::<_, Error>(())
    };
    for (index, floating) in source.floating_axes_spec().iter().enumerate() {
        crate::operation::check()?;
        let axis = source.effective_floating_axis(floating, facet, &path);
        push(
            &axis.options,
            &axis.options,
            AddressRole::OtherOverlay,
            index,
            false,
        )?;
    }
    let mut counts = [0_usize; 4];
    for secondary in source.secondary_axes_spec() {
        crate::operation::check()?;
        let (slot, owner) = side_slot(secondary.side());
        let index = counts[slot];
        counts[slot] += 1;
        let axis = source.effective_secondary_axis_cow(secondary, index, facet, &path)?;
        // Slot zero is the primary spine; hidden declarations keep their index.
        push(
            axis.get_options(),
            registered.secondary_ticks(
                &AxisRef::secondary(secondary.side(), index),
                axis.get_options(),
            ),
            owner,
            counts[slot],
            generated_time(registered, axis.as_ref(), index),
        )?;
    }
    Ok(())
}

pub(crate) fn default_literal(title: Option<&Text>) -> bool {
    title.is_some_and(|text| {
        !text.needs_prose() && text.get_style().is_none() && text.get_layout().is_none()
    })
}

/// Project actual painted/logical bounds on the outward normal, relative
/// to a point on the spine (including a curved floating spine's local normal).
pub(super) struct Stack {
    /// A lone default literal retains the original fixed box and center.
    pub fixed: bool,
    pub origin: Point2D,
    pub normal: (f64, f64),
    pub rotation: f64,
    pub span: f64,
    pub edge: f64,
    pub minimum_center: f64,
}

impl Stack {
    fn interval(bounds: PixelRect, (nx, ny): (f64, f64)) -> (f64, f64) {
        let (a, b) = (nx * bounds.x0, nx * bounds.x1);
        let (c, d) = (ny * bounds.y0, ny * bounds.y1);
        (a.min(b) + c.min(d), a.max(b) + c.max(d))
    }

    fn position(&self, offset: f64) -> Point2D {
        Point2D::new(
            self.origin.x + offset * self.normal.0,
            self.origin.y + offset * self.normal.1,
        )
    }

    fn outer(&self, bounds: PixelRect) -> f64 {
        Self::interval(bounds, self.normal).1
            - self.origin.x * self.normal.0
            - self.origin.y * self.normal.1
    }

    pub fn include_ticks(
        &mut self,
        ticks: &[PlacedText],
        local: Option<PixelRect>,
    ) -> crate::Result<()> {
        // A curved spine has no global outward direction. Only ticks in
        // the title's tangential span can obstruct its local normal.
        let tangent = (-self.normal.1, self.normal.0);
        let span = local.map(|bounds| {
            let (start, end) = Self::interval(bounds, tangent);
            let offset = self.origin.x * tangent.0 + self.origin.y * tangent.1;
            (start + offset, end + offset)
        });
        for tick in ticks {
            crate::operation::check()?;
            let bounds = placement::footprint(tick.placement, &tick.plan)?;
            if let Some((start, end)) = span {
                let (lo, hi) = Self::interval(bounds, tangent);
                if lo > end || hi < start {
                    continue;
                }
            }
            self.edge = self.edge.max(self.outer(bounds));
        }
        Ok(())
    }

    pub fn place(
        &mut self,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
        text: &Text,
        style: &TextTheme,
        owner: &str,
        local_ticks: &[PlacedText],
    ) -> Result<Option<PlacedText>, fit::PlanError> {
        let vertical = self.rotation != 0.;
        let Some(plan) = Axis::measure_title(
            request,
            text,
            text.appearance(style),
            if self.fixed { 240. } else { self.span },
            vertical,
            owner,
            scope,
        )?
        else {
            return Ok(None);
        };
        if self.fixed {
            return Ok(Some(PlacedText::middle(
                plan,
                self.position(self.minimum_center),
                TextAnchor::Middle,
                self.rotation,
            )?));
        }
        let lengths = request.axes.get_spacing().lengths(
            request.typography.axes.tick_label.get_font_size(),
            plan.style.font_size,
        )?;
        let gap = crate::theme::AxisLengths::hard(if vertical {
            &lengths.y_title_tick_label_gap
        } else {
            &lengths.x_title_tick_label_gap
        })?;
        let local = PlacedText::middle(
            plan,
            Point2D::new(0., 0.),
            TextAnchor::Middle,
            self.rotation,
        )?;
        let bounds = placement::footprint(local.placement, &local.plan)?;
        self.include_ticks(local_ticks, Some(bounds))?;
        let (near, _) = Self::interval(bounds, self.normal);
        let center = self.minimum_center.max(self.edge + gap - near);
        let position = self.position(center);
        let mut placed = local.shifted(position.x, position.y);
        let bounds = placement::footprint(placed.placement, &placed.plan)?;
        let half = self.span / 2.;
        let region = if vertical {
            PixelRect::new(
                bounds.x0,
                bounds.x1,
                self.origin.y - half,
                self.origin.y + half,
            )
        } else {
            PixelRect::new(position.x - half, position.x + half, bounds.y0, bounds.y1)
        };
        placed.plan = placement::contain(placed.plan, placed.placement, region, scope)?;
        if placed.plan.lines.is_empty() {
            return Ok(None);
        }
        let bounds = placement::footprint(placed.placement, &placed.plan)?;
        self.edge = self.outer(bounds);
        self.minimum_center = 0.;
        Ok(Some(placed))
    }
}
