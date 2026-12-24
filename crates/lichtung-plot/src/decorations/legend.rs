//! `lichtung-plot::decorations::legend` — plot legend rendering.
//!
//! Coordinates use the **math coordinate system** (y increases upward).
//! The SVG backend flips y internally via `y_mark()`. Therefore, to lay
//! out elements "top-to-bottom" visually, we *decrement* y_offset.
//!
//! ## Sizing philosophy
//!
//! Resolved legend text and chrome come from the owning theme. Measurement
//! responds to the assigned guide width and height, never a root-size font scale.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss
)]

use crate::guides::{GuideHit, GuideTextRole};
use crate::layout::{PixelRect, ResolvedInsets, TextBlock};
use crate::render::backend::{
    Backend, FillStyle, LineStyle, PlannedTextPlacement, Point2D, PointStyle, TextAnchor,
};
use crate::text::target::{GuideText, LayoutTextSlot};
use crate::theme::spacing::{ExactLength, LocalMetric};
use crate::Error;

pub(crate) mod alpha;
pub(crate) mod build;
mod continuous;
pub(crate) use continuous::ColorbarStyle;
pub(crate) mod discrete;
mod glyph;
use glyph::{BuildCall, Glyph, KeyAddress};
mod identity;
mod measurement;
pub(crate) mod source;
pub(crate) use identity::GuideEntryIdentity;
pub(crate) use source::GuideSourceKey;
pub(crate) mod captured;
pub(crate) mod descriptor;
pub(crate) use captured::{CapturedLegends, FrozenLegend};
use discrete::PreparedGuide;
pub(crate) use measurement::GuideMeasurements;

#[derive(Debug)]
pub(crate) enum LegendCall {
    Background([f64; 5], FillStyle),
    Gradient(
        crate::layout::PixelRect,
        Point2D,
        Point2D,
        std::sync::Arc<Vec<crate::render::backend::GradientStop>>,
    ),
    Fill([Point2D; 4], FillStyle, Option<KeyAddress>),
    Sample {
        section: usize,
        index: usize,
        points: [Point2D; 4],
        style: FillStyle,
    },
    Line([Point2D; 2], LineStyle, Option<KeyAddress>),
    Point([Point2D; 1], PointStyle, Option<KeyAddress>),
    Image(crate::composition::PlacedContent, Option<KeyAddress>),
    Build(BuildCall, Option<KeyAddress>),
    Text(usize, GuideText, crate::render::backend::PlacedText),
    Hidden(usize, GuideText, f64),
}

impl LegendCall {
    fn text(section: usize, role: GuideText, text: crate::render::backend::PlacedText) -> Self {
        if text.plan.lines.is_empty() {
            Self::Hidden(section, role, text.plan.style.font_size)
        } else {
            Self::Text(section, role, text)
        }
    }

    /// Bind only commands which actually survived measurement. The source set
    /// belongs to this same assignment, never to a re-resolved Plot or formatter.
    fn guide_hit(&self, guide: &PreparedGuide) -> Result<Option<GuideHit>, Error> {
        use discrete::GuideSectionBody;
        match *self {
            Self::Text(section, GuideText::Label(GuideTextRole::Number, index), _) => {
                let GuideSectionBody::ContinuousColor(source) = &guide.sections[section].body
                else {
                    return Ok(None);
                };
                let value = source.ticks.numeric.members[index].binary64()?;
                Ok(Some(GuideHit::ColorbarTick {
                    section,
                    index,
                    value,
                }))
            }
            Self::Point(_, ref style, Some(key)) => Ok(Some(key.hit(
                style.color,
                style.outline.as_ref().map(|stroke| stroke.color),
            ))),
            Self::Line(_, ref style, Some(key)) => Ok(Some(key.hit(style.color, None))),
            Self::Fill(_, ref style, Some(key)) => Ok(Some(key.hit(
                style.color,
                (style.stroke_width > 0.).then_some(style.stroke),
            ))),
            Self::Image(_, Some(key)) => Ok(Some(key.image_hit())),
            Self::Build(_, Some(key)) => Ok(Some(key.custom_hit())),
            Self::Sample {
                section,
                index,
                ref style,
                ..
            } => {
                let color = style.color;
                let GuideSectionBody::ContinuousColor(source) = &guide.sections[section].body
                else {
                    return Ok(Some(GuideHit::Swatch {
                        section,
                        index,
                        color,
                    }));
                };
                let (lower, upper, closed) =
                    source.selection.get_normalization().bin_interval(index)?;
                Ok(Some(GuideHit::ColorbarBin {
                    section,
                    index,
                    lower,
                    upper,
                    closed,
                    color,
                }))
            }
            _ => Ok(None),
        }
    }

    fn geometry(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> Result<(), Error> {
        match self {
            Self::Background(rect, style) => geometry.rounded_rect(*rect, style, None),
            Self::Gradient(bounds, start, end, stops) => {
                geometry.linear_gradient(*bounds, *start, *end, stops, None)
            }
            Self::Fill(points, style, _) | Self::Sample { points, style, .. } => {
                geometry.polygon(points, style, None)
            }
            Self::Line(points, style, _) => geometry.line(points, style, None),
            Self::Point(points, style, _) => geometry.scatter_with_clip(points, style, None),
            Self::Image(content, _) => {
                let frame = content.frame;
                geometry.record(
                    Some(crate::render::geometry::GeometryBox {
                        left: frame.left(),
                        right: frame.left() + frame.width(),
                        bottom: -(frame.top() + frame.height()),
                        top: -frame.top(),
                        weight: 1.,
                    }),
                    None,
                )
            }
            Self::Build(call, _) => {
                let frame = call.frame();
                geometry.record(
                    Some(crate::render::geometry::GeometryBox {
                        left: frame.left(),
                        right: frame.left() + frame.width(),
                        bottom: -(frame.top() + frame.height()),
                        top: -frame.top(),
                        weight: 1.,
                    }),
                    None,
                )
            }
            Self::Hidden(..) => Ok(()),
            Self::Text(_, _, text) => geometry.text(text.placement, &text.plan, None),
        }
    }

    fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        match self {
            Self::Background([x, y, width, height, radius], style) => {
                backend.draw_rounded_rect(*x, *y, *width, *height, *radius, style)
            }
            Self::Gradient(bounds, start, end, stops) => {
                backend.draw_linear_gradient(*bounds, *start, *end, stops)
            }
            Self::Fill(points, style, _) | Self::Sample { points, style, .. } => {
                backend.draw_polygon(points, style)
            }
            Self::Line(points, style, _) => backend.draw_line(points, style),
            Self::Point(points, style, _) => backend.draw_scatter(points, style),
            Self::Image(content, _) => backend.draw_fixed_content_math(content),
            Self::Build(call, _) => call.draw(backend),
            Self::Text(section, role, text) => backend.draw_layout_text(
                LayoutTextSlot::Guide(*section, *role),
                text.placement,
                &text.plan,
            ),
            Self::Hidden(section, role, size) => {
                backend.hidden_layout_text(LayoutTextSlot::Guide(*section, *role), *size)
            }
        }
    }
}

/// Assigned legend operands, including glyph and text placement.
#[derive(Debug)]
pub(crate) struct LegendDrawPlan {
    pub(crate) calls: Vec<LegendCall>,
    bounds: LegendBox,
    allocation_top: f64,
}

impl LegendDrawPlan {
    pub(crate) const fn allocation_top(&self) -> f64 {
        self.allocation_top
    }

    pub(crate) fn report_node(
        &self,
        owner: &crate::layout::PanelPath,
        root_height: f64,
        shared: bool,
    ) -> Result<crate::layout::LayoutNode, Error> {
        use crate::layout::{LayoutNode, LayoutRole, Rect, RectRef};
        let role = if shared {
            LayoutRole::SharedLegend
        } else {
            LayoutRole::Legend
        };
        Ok(LayoutNode::new(
            owner.clone(),
            role,
            Rect::from_panel(
                PixelRect::new(
                    self.bounds.left,
                    self.bounds.right,
                    self.bounds.bottom,
                    self.bounds.top,
                ),
                root_height,
            )?,
            Some(RectRef::decoration(owner, role, 0)),
        ))
    }
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        for call in &self.calls {
            crate::operation::check()?;
            call.draw(backend)?;
        }
        Ok(())
    }

    /// Emit pick owners at the accepted panel or standalone assignment.
    pub(crate) fn draw_panel(
        &self,
        backend: &mut dyn Backend,
        panel: &crate::layout::PanelPath,
        guide: &PreparedGuide,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<(), Error> {
        let Some(picking) = picking else {
            return self.draw(backend);
        };
        for call in &self.calls {
            crate::operation::check()?;
            if let Some(hit) = call.guide_hit(guide)? {
                let id = picking
                    .lock()
                    .map_err(|_| {
                        Error::Render("guide pick collector synchronization failed".into())
                    })?
                    .register_guide_owner(panel, hit)?;
                backend.begin_pick_owner(id);
                let result = call.draw(backend);
                backend.end_pick_owner();
                result?;
            } else {
                call.draw(backend)?;
            }
        }
        Ok(())
    }

    pub(crate) fn geometry(
        &self,
        geometry: &mut crate::render::geometry::GeometrySnapshot,
    ) -> Result<(), Error> {
        for call in &self.calls {
            crate::operation::check()?;
            call.geometry(geometry)?;
        }
        Ok(())
    }
}

pub(crate) fn address_role(position: crate::guides::LegendPosition) -> crate::layout::AddressRole {
    use crate::guides::LegendPosition::{
        Auto, OutsideBottom, OutsideBottomLeft, OutsideBottomRight, OutsideLeft, OutsideLeftBottom,
        OutsideLeftTop, OutsideRight, OutsideRightBottom, OutsideRightTop, OutsideTop,
        OutsideTopLeft, OutsideTopRight,
    };
    use crate::layout::AddressRole;
    match position {
        Auto => AddressRole::OutsideGuideAuto,
        OutsideTopLeft | OutsideTop | OutsideTopRight => AddressRole::OutsideGuideTop,
        OutsideRightTop | OutsideRight | OutsideRightBottom => AddressRole::OutsideGuideRight,
        OutsideBottomLeft | OutsideBottom | OutsideBottomRight => AddressRole::OutsideGuideBottom,
        OutsideLeftTop | OutsideLeft | OutsideLeftBottom => AddressRole::OutsideGuideLeft,
        _ => AddressRole::InsideGuide,
    }
}

/// Exact visible components of one legend glyph.
#[derive(Debug, Clone, Default)]
pub(crate) struct ResolvedGuideKey {
    /// Literal overlays have no mapped slots or explanation mask.
    ordered: std::sync::Arc<[Glyph]>,
    point: Option<PointStyle>,
    line: Option<LineStyle>,
    fill: Option<FillStyle>,
    explanation: source::GuideExplanation,
}

impl PartialEq for ResolvedGuideKey {
    fn eq(&self, other: &Self) -> bool {
        self.ordered == other.ordered
            && optional_point_style_eq(self.point.as_ref(), other.point.as_ref())
            && optional_line_style_eq(self.line.as_ref(), other.line.as_ref())
            && optional_fill_style_eq(self.fill.as_ref(), other.fill.as_ref())
            && self.explanation == other.explanation
    }
}
impl Eq for ResolvedGuideKey {}

impl ResolvedGuideKey {
    pub(crate) fn detached(&self) -> crate::Result<Self> {
        let ordered = crate::data::source::collect_source(
            self.ordered.iter().map(|glyph| Ok(glyph.detached())),
        )?;
        Ok(Self {
            ordered: crate::decorations::legend::discrete::shared_slice(ordered)?,
            point: self.point.clone(),
            line: self.line.clone(),
            fill: self.fill.clone(),
            explanation: self.explanation.clone(),
        })
    }

    fn mismatched_component(&self, other: &Self) -> &'static str {
        if !optional_point_style_eq(self.point.as_ref(), other.point.as_ref()) {
            "point component"
        } else if !optional_line_style_eq(self.line.as_ref(), other.line.as_ref()) {
            "line component"
        } else if !optional_fill_style_eq(self.fill.as_ref(), other.fill.as_ref()) {
            "fill component"
        } else {
            "explanation mask"
        }
    }
}

pub(crate) fn legend_text_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    if std::ptr::eq(left, right) {
        return true;
    }
    for index in 0..left.len() {
        if left.as_bytes()[index] != right.as_bytes()[index] {
            return false;
        }
    }
    true
}

fn optional_point_style_eq(left: Option<&PointStyle>, right: Option<&PointStyle>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => {
            left.color == right.color
                && left.radius == right.radius
                && left.shape == right.shape
                && match (&left.outline, &right.outline) {
                    (Some(left), Some(right)) => {
                        left.color == right.color && left.width_ratio == right.width_ratio
                    }
                    (None, None) => true,
                    _ => false,
                }
        }
        (None, None) => true,
        _ => false,
    }
}

fn optional_line_style_eq(left: Option<&LineStyle>, right: Option<&LineStyle>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => {
            left.color == right.color
                && left.width.to_bits() == right.width.to_bits()
                && left.pattern == right.pattern
        }
        (None, None) => true,
        _ => false,
    }
}

fn optional_fill_style_eq(left: Option<&FillStyle>, right: Option<&FillStyle>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => {
            left.color == right.color
                && left.hatch == right.hatch
                && left.stroke == right.stroke
                && left.stroke_width.to_bits() == right.stroke_width.to_bits()
                && left.stroke_inside == right.stroke_inside
        }
        (None, None) => true,
        _ => false,
    }
}

// ─── Local glyph metrics ──────────────────────────────────────────────────────

/// The allocation to which a guide belongs. Outside guides reserve their
/// authored exterior insets; inside guides use the actual data rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuidePlacement {
    Inside,
    Outside { horizontal: bool },
}

impl GuidePlacement {
    const fn horizontal(self) -> bool {
        matches!(self, Self::Outside { horizontal: true })
    }
}

/// Resolved role-local metrics for legend layout and frozen drawing.
#[derive(Debug, Clone)]
pub(crate) struct LegendMetrics {
    /// Effective font size (px).
    pub font_size: f64,
    /// Handle (marker/fill/image) width (px).
    pub handle_w: f64,
    /// Line-segment handle width (px), twice the general key width.
    pub line_handle_w: f64,
    /// Handle-to-text gap (px).
    pub handle_text: f64,
    pub outside_gap: f64,
    pub shared_gap: f64,
    pub column_gap: f64,
    pub row_gap: f64,
    pub section_gap: f64,
    colorbar: ColorbarStyle,
    pub minimum: f64,
    pub preferred: f64,
    pub frame: Option<LegendFrameMetrics>,
    exact: crate::theme::guide::LegendLengths,
    source: crate::theme::LegendTheme,
}

#[derive(Debug, Clone)]
pub(crate) struct LegendFrameMetrics {
    fill: crate::theme::Color,
    outline: Option<(crate::theme::Color, f32)>,
    radius: f64,
    inset: f64,
}

impl LegendFrameMetrics {
    fn style(&self) -> FillStyle {
        let (paint, width) = self
            .outline
            .unwrap_or((crate::theme::Color::TRANSPARENT, 0.0));
        FillStyle::new(self.fill, paint, width)
    }
}

impl LegendMetrics {
    pub(crate) fn heatmap_fraction(&self) -> Option<f64> {
        self.source.get_gradient_lengths().get_heatmap_fraction()
    }
    /// Complete role-local metrics do not depend on the outer root dimensions.
    pub(crate) fn from_theme(
        theme: &crate::theme::ResolvedTheme,
        label_size: f64,
        placement: GuidePlacement,
    ) -> Result<Self, Error> {
        use crate::layout::kernel::SpatialRounding::{Ceil, NearestEven};

        let mut exact = theme.legend.lengths(
            label_size,
            theme.typography.guides.legend_title.get_font_size(),
        )?;
        if placement == GuidePlacement::Inside {
            exact.outside_inset = ResolvedInsets::zero()?;
        }
        let s = |value: &ExactLength| value.pixels_rounded(NearestEven);
        let font_size = label_size;
        let handle_w = s(&exact.key_width)?;
        let line_handle_w = s(&exact.key_width.times(2))?;
        if handle_w <= 0.0 || line_handle_w <= 0.0 {
            return Err(Error::Render(
                "guide key width collapses in CSS quanta".into(),
            ));
        }
        let handle_text = s(&exact.key_label_gap)?;
        let frame = theme
            .legend
            .get_frame()
            .map(|frame| {
                let outline = frame
                    .get_outline()
                    .map(|value| (value.get_color(), value.get_width()));
                if let Some((_, width)) = outline {
                    let canonical = crate::layout::kernel::LayoutScalar::from_css_pixels(
                        f64::from(width),
                        NearestEven,
                    )?;
                    if canonical.quanta() == 0 {
                        return Err(Error::Render(
                            "guide frame outline collapses in CSS quanta".into(),
                        ));
                    }
                }
                Ok::<_, Error>(LegendFrameMetrics {
                    fill: frame.get_fill(),
                    outline,
                    radius: s(exact.radius.as_ref().expect("present frame radius"))?,
                    inset: crate::layout::kernel::required_length(
                        outline.map_or(0.0, |(_, width)| f64::from(width) / 2.0),
                    )?
                    .max(0.5),
                })
            })
            .transpose()?;
        Ok(Self {
            font_size,
            handle_w,
            line_handle_w,
            handle_text,
            outside_gap: s(&exact.outside_gap)?,
            shared_gap: s(&exact.shared_gap)?,
            column_gap: s(&exact.column_gap)?,
            row_gap: s(&exact.row_gap)?,
            section_gap: s(&exact.section_gap)?,
            colorbar: ColorbarStyle::new(theme, label_size)?,
            minimum: exact.minimum.pixels_rounded(Ceil)?,
            preferred: s(&exact.preferred)?,
            frame,
            exact,
            source: theme.legend.clone(),
        })
    }

    fn for_bare_symbol(
        theme: &crate::theme::ResolvedTheme,
        label_size: f64,
    ) -> Result<Self, Error> {
        use crate::layout::kernel::SpatialRounding::NearestEven;

        let mut exact = theme.legend.lengths(
            label_size,
            theme.typography.guides.legend_title.get_font_size(),
        )?;
        exact.padding = ResolvedInsets::zero()?;
        exact.outside_inset = ResolvedInsets::zero()?;
        exact.glyph_edge_padding = ExactLength::pixels(0.0)?;
        exact.key_label_gap = ExactLength::pixels(0.0)?;
        exact.radius = None;
        let handle_w = exact.key_width.pixels_rounded(NearestEven)?;
        let line_handle_w = exact.key_width.times(2).pixels_rounded(NearestEven)?;
        if handle_w <= 0.0 || line_handle_w <= 0.0 {
            return Err(Error::Render(
                "guide key width collapses in CSS quanta".into(),
            ));
        }
        Ok(Self {
            font_size: label_size,
            handle_w,
            line_handle_w,
            handle_text: 0.0,
            outside_gap: 0.0,
            shared_gap: 0.0,
            column_gap: 0.0,
            row_gap: 0.0,
            section_gap: 0.0,
            colorbar: ColorbarStyle::new(theme, label_size)?,
            minimum: 0.0,
            preferred: 0.0,
            frame: None,
            exact,
            source: theme.legend.clone(),
        })
    }

    fn hard(value: &crate::theme::spacing::ExactLength) -> Result<f64, Error> {
        value.pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)
    }
    fn position(value: &crate::theme::spacing::ExactLength) -> Result<f64, Error> {
        value.pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)
    }
    fn allocation_insets(&mut self, minimum: f64) -> Result<(f64, f64), Error> {
        let frame_inset = self.frame.as_ref().map_or(0.0, |frame| frame.inset);
        let inset = ExactLength::pixels(minimum.max(frame_inset))?;
        let padding = &mut self.exact.padding;
        for edge in [
            &mut padding.left,
            &mut padding.right,
            &mut padding.bottom,
            &mut padding.top,
        ] {
            if edge.compare(&inset).is_lt() {
                *edge = inset.clone();
            }
        }
        let minimum = if let Some(radius) = &self.exact.radius {
            radius.add_pixels(frame_inset)?.times(2)
        } else {
            ExactLength::pixels(0.0)?
        };
        Ok((
            Self::hard(&minimum.add_length(&self.exact.outside_inset.horizontal()))?,
            Self::hard(&minimum.add_length(&self.exact.outside_inset.vertical()))?,
        ))
    }

    fn inside_region(&self, panel: PixelRect) -> Result<PixelRect, Error> {
        let short_side = panel.width().min(panel.height());
        if short_side <= 0.0 {
            return Ok(panel);
        }
        self.source
            .get_spacing()
            .get_inside_inset()
            .resolve(
                LocalMetric::css_pixels(self.font_size)?,
                Some(LocalMetric::css_pixels(short_side)?),
            )?
            .inset(panel)
    }

    fn ensure_key_gap(&mut self, minimum: f64) -> Result<(), Error> {
        let required = crate::theme::spacing::ExactLength::pixels(minimum)?;
        if self.exact.key_label_gap.compare(&required) == std::cmp::Ordering::Less {
            self.exact.key_label_gap = required;
        }
        self.handle_text = Self::position(&self.exact.key_label_gap)?;
        Ok(())
    }
    fn outer_width(&self, content: &ExactLength) -> Result<f64, Error> {
        Self::hard(&self.horizontal_reserve().add_length(content))
    }

    fn outer_height(&self, content: &ExactLength) -> Result<f64, Error> {
        Self::hard(&self.vertical_reserve().add_length(content))
    }

    fn horizontal_reserve(&self) -> ExactLength {
        self.exact
            .padding
            .horizontal()
            .add_length(&self.exact.outside_inset.horizontal())
    }

    fn vertical_reserve(&self) -> ExactLength {
        self.exact
            .padding
            .vertical()
            .add_length(&self.exact.glyph_edge_padding.times(2))
            .add_length(&self.exact.outside_inset.vertical())
    }

    fn background(
        &self,
        left: f64,
        bottom: f64,
        width: f64,
        height: f64,
    ) -> Option<([f64; 5], FillStyle)> {
        self.frame.as_ref().map(|frame| {
            (
                [
                    left + frame.inset,
                    bottom + frame.inset,
                    width - 2.0 * frame.inset,
                    height - 2.0 * frame.inset,
                    frame.radius,
                ],
                frame.style(),
            )
        })
    }
}

/// A plot legend.
#[derive(Debug, Clone)]
pub(crate) struct Legend {
    /// The sole prepared semantic guide retained by the measured plan.
    descriptor: std::sync::Arc<PreparedGuide>,
    /// The placement for which this measured guide was resolved.
    placement: GuidePlacement,
    /// Resolved theme-owned metrics retained for selection and frozen drawing.
    pub(crate) metrics: std::sync::Arc<LegendMetrics>,
    // Unfitted role size for suppressed explanations without a text plan.
    number_font_size: f64,
    available_width: i64,
    available_height: Option<i64>,
    layout: std::sync::Arc<LegendLayout>,
}

#[derive(Debug)]
struct LegendLayout {
    width: i64,
    height: i64,
    sections: Vec<SectionLayout>,
    compact_changes: bool,
}

#[derive(Debug)]
struct SectionLayout {
    title: Option<TextBlock>,
    title_baseline: i64,
    title_x: i64,
    body_x: i64,
    top: i64,
    width: i64,
    height: i64,
    capacity: Option<i64>,
    columns: usize,
    entries: Vec<LegendSlot>,
    symbol: Option<[i64; 2]>,
    body_top: i64,
    color: Option<continuous::MeasuredColorBody>,
    swatches: Option<measurement::swatches::MeasuredSwatches>,
    symbol_explanation: Option<crate::render::backend::PlacedText>,
}

impl SectionLayout {
    fn hidden_explanation<'a>(
        &self,
        section: &'a discrete::PreparedGuideSection,
    ) -> Option<&'a crate::Text> {
        match &section.body {
            discrete::GuideSectionBody::ContinuousColor(color) => {
                color.ticks.numeric.explanation.as_ref().filter(|_| {
                    self.color
                        .as_ref()
                        .is_some_and(|body| body.explanation.is_none())
                })
            }
            _ => section
                .symbol_explanation()
                .filter(|_| self.symbol_explanation.is_none()),
        }
    }
}

pub(crate) struct GuideWidths {
    pub(crate) title_minimum: f64,
    pub(crate) minimum: f64,
    pub(crate) preferred: f64,
    pub(crate) outside_gap: f64,
}

#[derive(Debug)]
struct LegendSlot {
    key: [i64; 2],
    key_offset: i64,
    label: [i64; 2],
    block: TextBlock,
    width: i64,
    height: i64,
}

/// A resolved legend rectangle in math-style pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LegendBox {
    /// Left edge.
    pub left: f64,
    /// Right edge.
    pub right: f64,
    /// Bottom edge.
    pub bottom: f64,
    /// Top edge.
    pub top: f64,
    anchor_x: f64,
    anchor_y: f64,
}

impl LegendBox {
    /// Return the anchor used to select immutable legend draw operands.
    #[must_use]
    pub fn anchor(self) -> (f64, f64) {
        (self.anchor_x, self.anchor_y)
    }

    pub(crate) fn translated(self, x: f64, y: f64) -> Self {
        Self {
            left: self.left + x,
            right: self.right + x,
            bottom: self.bottom + y,
            top: self.top + y,
            anchor_x: self.anchor_x + x,
            anchor_y: self.anchor_y + y,
        }
    }
}

impl Legend {
    pub(crate) fn descriptor(&self) -> &std::sync::Arc<PreparedGuide> {
        &self.descriptor
    }

    pub(crate) const fn placement(&self) -> GuidePlacement {
        self.placement
    }

    /// Local fit can select a different em even before the parent assigns
    /// a width. Use only eligible members and the same prepared paragraphs.
    fn label_size(
        descriptor: &PreparedGuide,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<f64, Error> {
        use crate::layout::fit;
        let default = theme.typography.guides.legend_label.get_font_size();
        let mut size = if descriptor.continuous().is_some() {
            default
        } else {
            0.
        };
        for section in descriptor.sections.iter() {
            let eligible =
                crate::data::source::collect_source((0..section.labels().count()).map(Ok))?;
            let mut fitted = Vec::new();
            for (index, text) in section.labels().enumerate() {
                let appearance = text.appearance(theme.guide_text_appearance(GuideTextRole::Entry));
                if !appearance.includes(index, &eligible) {
                    continue;
                }
                if appearance
                    .layout
                    .is_some_and(|layout| layout.instructions().fit.is_some())
                {
                    let authored = theme.authored(text, appearance)?;
                    let (context, display) = authored.bind(theme);
                    let plan = fit::measured(crate::layout::text::request::measure_quanta(
                        &context,
                        display,
                        appearance,
                        i64::MAX,
                        crate::layout::PhysicalTextAlignment::Start,
                        "legend entry intrinsic",
                        &fit::ROOT_SCOPE,
                    ))
                    .map_err(fit::PlanError::into_error)?;
                    crate::data::source::reserve_source(&mut fitted, 1)?;
                    fitted.push(plan);
                } else {
                    size = size.max(appearance.theme.get_font_size());
                }
            }
            crate::layout::text::font_fit::uniform(theme, &mut fitted, &fit::ROOT_SCOPE)
                .map_err(fit::PlanError::into_error)?;
            for plan in fitted {
                if !plan.lines.is_empty() {
                    size = size.max(plan.style.font_size);
                }
            }
        }
        Ok(if size > 0. { size } else { default })
    }

    pub(crate) fn outside_gap(
        descriptor: &PreparedGuide,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<f64, Error> {
        theme
            .legend
            .outside_gap_pixels(Self::label_size(descriptor, theme)?)
    }

    pub(crate) fn shared_gap(
        descriptor: &PreparedGuide,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<f64, Error> {
        theme
            .legend
            .shared_gap_pixels(Self::label_size(descriptor, theme)?)
    }

    fn allocation_metrics(
        descriptor: &PreparedGuide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        placement: GuidePlacement,
    ) -> Result<(LegendMetrics, (f64, f64)), Error> {
        Self::metrics_at_size(
            descriptor,
            theme,
            placement,
            Self::label_size(descriptor, theme)?,
        )
    }

    fn metrics_at_size(
        descriptor: &PreparedGuide,
        theme: &crate::text::TextRequestContext<'_, '_>,
        placement: GuidePlacement,
        label_size: f64,
    ) -> Result<(LegendMetrics, (f64, f64)), Error> {
        if descriptor.is_bare_symbol() {
            return Ok((
                LegendMetrics::for_bare_symbol(theme, label_size)?,
                (0.0, 0.0),
            ));
        }
        let mut metrics = LegendMetrics::from_theme(theme, label_size, placement)?;
        let inset = descriptor
            .sections
            .iter()
            .filter_map(|section| match &section.body {
                discrete::GuideSectionBody::ContinuousColor(color) => color.missing.as_ref(),
                _ => None,
            })
            .filter_map(|key| key.outline.as_ref())
            .map(|outline| f64::from(outline.get_width()) / 2.0)
            .fold(0.0_f64, f64::max);
        let minimum = metrics.allocation_insets(inset)?;
        metrics.ensure_key_gap(inset)?;
        Ok((metrics, minimum))
    }

    pub(crate) fn natural_preference(
        descriptor: &PreparedGuide,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64), Error> {
        measurement::natural_preference(descriptor, theme)
    }

    pub(crate) fn panel_intrinsics(
        slot: &discrete::GuideSlot,
        placement: GuidePlacement,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<((f64, f64), f64), Error> {
        measurement::panel_intrinsics(slot, placement, theme)
    }

    pub(crate) fn vertical_widths(
        descriptor: &PreparedGuide,
        theme: &crate::text::TextRequestContext<'_, '_>,
    ) -> Result<GuideWidths, Error> {
        measurement::width_requirements(descriptor, theme)
    }

    pub(crate) fn measure_assigned(
        descriptor: std::sync::Arc<PreparedGuide>,
        available: (f64, impl Into<Option<f64>>),
        placement: GuidePlacement,
        compact: bool,
        theme: &crate::text::TextRequestContext<'_, '_>,
        compact_changes: &mut bool,
        scope: &crate::layout::fit::FitScope,
    ) -> Result<crate::layout::fit::FitOutcome<Self>, Error> {
        measurement::measure_assigned(
            descriptor,
            (available.0, available.1.into()),
            placement,
            compact,
            theme,
            compact_changes,
            scope,
        )
    }

    /// Only a single vertical colorbar can be aligned to a native cell array.
    pub(crate) fn heatmap_ramp(&self) -> crate::Result<Option<PixelRect>> {
        let [section] = self.layout.sections.as_slice() else {
            return Ok(None);
        };
        let Some(color) = section.color.as_ref().filter(|c| !c.horizontal) else {
            return Ok(None);
        };
        let (_, top) = self.box_at(0., 0.)?.anchor();
        let y = top - measurement::pixels(section.body_top);
        let bar = color.gradient;
        Ok(Some(PixelRect::new(bar.x0, bar.x1, y + bar.y0, y + bar.y1)))
    }

    /// Natural cell tracks coexist with the ramp, while its end labels,
    /// title and missing key need space outside those tracks.
    pub(crate) fn height_for_body(
        &self,
        kind: crate::plots::PlotKind,
        natural: f64,
    ) -> crate::Result<f64> {
        let height = self.allocation_height();
        if kind == crate::plots::PlotKind::Heatmap && self.metrics.heatmap_fraction().is_some() {
            if let Some(ramp) = self.heatmap_ramp()? {
                return Ok(height + (natural - ramp.height()).max(0.));
            }
        }
        Ok(height.max(natural))
    }

    pub(crate) fn with_ramp_length(
        &self,
        height: f64,
        length: f64,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &crate::layout::fit::FitScope,
    ) -> Result<Self, crate::layout::fit::PlanError> {
        crate::layout::fit::measured(measurement::measure_uncached(
            self.descriptor.clone(),
            (measurement::pixels(self.available_width), Some(height)),
            self.placement,
            false,
            theme,
            &mut false,
            scope,
            Some(length),
        ))
    }

    /// Original outer-width measurement capacity, in 1/1024 CSS pixels.
    pub(crate) const fn available_width(&self) -> i64 {
        self.available_width
    }

    pub(crate) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
        available_width: i64,
    ) -> Result<(), Error> {
        round.observe_guide(&self.descriptor)?;
        self.metrics.source.observe_feedback(round)?;
        round.observe_number(self.allocation_width())?;
        round.observe_number(self.allocation_height())?;
        round.observe_count(self.layout.sections.len())?;
        round.observe_count(usize::from(self.available_height.is_some()))?;
        round.observe_number(measurement::pixels(available_width))?;
        if let Some(height) = self.available_height {
            round.observe_number(measurement::pixels(height))?;
        }
        self.observe_chrome(round)?;
        for (section, layout) in self.descriptor.sections.iter().zip(&self.layout.sections) {
            crate::operation::check()?;
            round.observe_count(layout.columns)?;
            round.observe_count(layout.entries.len())?;
            round.observe_count(usize::from(layout.capacity.is_some()))?;
            for value in [
                layout.top,
                layout.width,
                layout.height,
                layout.title_baseline,
                layout.title_x,
                layout.body_x,
            ]
            .into_iter()
            .chain(layout.capacity)
            {
                round.observe_number(measurement::pixels(value))?;
            }
            if let Some(title) = &layout.title {
                round.observe_text_block(title)?;
            }
            for (entry, slot) in section.entries().iter().zip(&layout.entries) {
                entry.key.observe(round)?;
                round.observe_text_block(&slot.block)?;
                for value in slot
                    .key
                    .into_iter()
                    .chain(slot.label)
                    .chain([slot.width, slot.height])
                {
                    round.observe_number(measurement::pixels(value))?;
                }
            }
            if let (discrete::GuideSectionBody::Symbol(key), Some(position)) =
                (&section.body, layout.symbol)
            {
                key.observe(round)?;
                for value in position {
                    round.observe_number(measurement::pixels(value))?;
                }
            }
            if let Some(strip) = &layout.swatches {
                round.observe_number(measurement::pixels(layout.body_top))?;
                strip.observe_feedback(round)?;
            }
            if let Some(color) = &layout.color {
                round.observe_number(measurement::pixels(layout.body_top))?;
                color.observe_feedback(round)?;
            }
            round.observe_count(usize::from(layout.symbol_explanation.is_some()))?;
            if let Some(explanation) = &layout.symbol_explanation {
                round.observe_text(&explanation.plan)?;
                round.observe_placement(explanation.placement)?;
            }
        }
        Ok(())
    }
    fn observe_chrome(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        for metric in [
            self.metrics.font_size,
            self.metrics.handle_w,
            self.metrics.line_handle_w,
            self.metrics.handle_text,
            self.metrics.outside_gap,
            self.metrics.shared_gap,
            self.metrics.column_gap,
            self.metrics.row_gap,
            self.metrics.section_gap,
        ] {
            round.observe_number(metric)?;
        }

        for inset in [
            &self.metrics.exact.padding,
            &self.metrics.exact.outside_inset,
        ] {
            for edge in [&inset.left, &inset.right, &inset.bottom, &inset.top] {
                round.observe_number(LegendMetrics::position(edge)?)?;
            }
        }
        round.observe_count(usize::from(self.metrics.frame.is_some()))?;
        if let Some(frame) = &self.metrics.frame {
            round.observe_number(frame.radius)?;
            for paint in [Some(frame.fill), frame.outline.map(|(paint, _)| paint)]
                .into_iter()
                .flatten()
            {
                for channel in [paint.red(), paint.green(), paint.blue()] {
                    round.observe_count(usize::from(channel))?;
                }
                round.observe_number(paint.get_alpha())?;
            }
            round.observe_count(usize::from(frame.outline.is_some()))?;
            if let Some((_, width)) = frame.outline {
                round.observe_number(f64::from(width))?;
            }
        }
        Ok(())
    }

    /// Width of the entire assigned guide including placement margins.
    pub(crate) fn allocation_width(&self) -> f64 {
        measurement::pixels(self.layout.width)
    }

    /// Height of the entire assigned guide including placement margins.
    pub(crate) fn allocation_height(&self) -> f64 {
        measurement::pixels(self.layout.height)
    }

    fn aligned_box(&self, region: PixelRect, x: f64, y: f64) -> Result<LegendBox, Error> {
        let width = self.allocation_width();
        let height = self.allocation_height();
        self.box_at(
            region.x0 + (region.width() - width).max(0.0) * x,
            region.y0 + (region.height() - height).max(0.0) * y,
        )
    }

    /// Both authored and automatic inside alignment use the same local frame.
    pub(crate) fn aligned_inside_box(
        &self,
        panel: PixelRect,
        x: f64,
        y: f64,
    ) -> Result<LegendBox, Error> {
        self.aligned_box(self.metrics.inside_region(panel)?, x, y)
    }

    pub(crate) fn fits_inside(&self, bounds: LegendBox, panel: PixelRect) -> Result<bool, Error> {
        const EPSILON: f64 = 1e-6;
        let region = self.metrics.inside_region(panel)?;
        Ok(bounds.left >= region.x0 - EPSILON
            && bounds.right <= region.x1 + EPSILON
            && bounds.bottom >= region.y0 - EPSILON
            && bounds.top <= region.y1 + EPSILON)
    }

    /// Place the guide within its already reserved rectangular allocation.
    pub(crate) fn box_at(&self, left: f64, bottom: f64) -> Result<LegendBox, Error> {
        self.box_from_rect(PixelRect::new(
            left,
            left + self.allocation_width(),
            bottom,
            bottom + self.allocation_height(),
        ))
    }

    pub(crate) fn inside_candidates(&self, panel: PixelRect) -> Result<[LegendBox; 4], Error> {
        let region = self.metrics.inside_region(panel)?;
        // Tie-breaker order favors top placements when overlap scores are equal.
        Ok([
            self.aligned_box(region, 1.0, 1.0)?,
            self.aligned_box(region, 0.0, 1.0)?,
            self.aligned_box(region, 1.0, 0.0)?,
            self.aligned_box(region, 0.0, 0.0)?,
        ])
    }

    fn box_from_rect(&self, allocation: PixelRect) -> Result<LegendBox, Error> {
        let exact = &self.metrics.exact;
        let frame = exact.outside_inset.inset(allocation)?;
        Ok(LegendBox {
            left: frame.x0,
            right: frame.x1,
            bottom: frame.y0,
            top: frame.y1,
            anchor_x: exact
                .outside_inset
                .left
                .add_length(&exact.padding.left)
                .after_pixels(allocation.x0)?,
            anchor_y: exact
                .outside_inset
                .top
                .add_length(&exact.padding.top)
                .add_length(&exact.glyph_edge_padding)
                .before_pixels(allocation.y1)?,
        })
    }

    pub(crate) fn select(&self, bounds: LegendBox) -> Result<LegendDrawPlan, Error> {
        // Each prepared key primitive, swatch and entry label emits once.
        // The remaining operands belong to the selected section layouts.
        let keys = self.descriptor.counts;
        let fixed = [
            keys.entries,
            keys.points,
            keys.lines,
            keys.fills,
            keys.images,
            keys.builds,
        ]
        .into_iter()
        .map(u64::from)
        .sum::<u64>()
            + u64::from(self.metrics.frame.is_some());
        let overflow = || Error::Render("legend call count overflow".into());
        let mut count = usize::try_from(fixed).map_err(|_| overflow())?;
        for (section, layout) in self.descriptor.sections.iter().zip(&self.layout.sections) {
            crate::operation::check()?;
            // Empty-sample frames are legend decorations, independent of
            // the original mapped glyph and its source counts.
            if let discrete::GuideSectionIdentity::Alpha(id) = &section.identity {
                for entry in section.entries() {
                    crate::operation::check()?;
                    if entry.key.transparent_sample(id.target).is_some() {
                        count = count.checked_add(1).ok_or_else(overflow)?;
                    }
                }
            }
            let explanation =
                layout.symbol_explanation.is_some() || layout.hidden_explanation(section).is_some();
            let color = layout
                .color
                .as_ref()
                .map_or(Some(0), continuous::MeasuredColorBody::call_count);
            count = count
                .checked_add(usize::from(layout.title.is_some()) + usize::from(explanation))
                .and_then(|n| n.checked_add(color?))
                .ok_or_else(overflow)?;
        }
        let mut calls = Vec::new();
        crate::data::source::reserve_source(&mut calls, count)?;
        self.visit_calls(bounds, |call| {
            crate::operation::check()?;
            debug_assert!(calls.len() < count);
            calls.push(call);
            Ok(())
        })?;
        debug_assert_eq!(calls.len(), count);
        let allocation_top = self
            .metrics
            .exact
            .outside_inset
            .top
            .after_pixels(bounds.top)?;
        Ok(LegendDrawPlan {
            calls,
            bounds,
            allocation_top,
        })
    }

    fn visit_calls(
        &self,
        bounds: LegendBox,
        mut emit: impl FnMut(LegendCall) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let m = &self.metrics;
        let (x, y) = bounds.anchor();
        if let Some((frame, style)) = m.background(
            bounds.left,
            bounds.bottom,
            bounds.right - bounds.left,
            bounds.top - bounds.bottom,
        ) {
            emit(LegendCall::Background(frame, style))?;
        }

        let translate = |position: [i64; 2]| Point2D {
            x: x + measurement::pixels(position[0]),
            y: y + measurement::pixels(position[1]),
        };
        for (ordinal, (section, layout)) in self
            .descriptor
            .sections
            .iter()
            .zip(&self.layout.sections)
            .enumerate()
        {
            if let Some(block) = &layout.title {
                let title = block.plan();
                let (title_offset, title_anchor) = label_anchor(title)?;
                let title_placement = crate::layout::text::placement::resolve(
                    PlannedTextPlacement::baseline(
                        translate([layout.title_x + title_offset, layout.title_baseline]),
                        title_anchor,
                        0.0,
                    ),
                    title,
                    None,
                )?;
                emit(LegendCall::text(
                    ordinal,
                    GuideText::Label(GuideTextRole::Title, 0),
                    crate::render::backend::PlacedText {
                        placement: title_placement,
                        plan: title.clone(),
                    },
                ))?;
            }
            let body_x = x + measurement::pixels(layout.body_x);
            self.visit_section_entries(ordinal, section, layout, (body_x, y), &mut emit)?;
            if let (discrete::GuideSectionBody::Symbol(key), Some(position)) =
                (&section.body, layout.symbol)
            {
                let mut center = translate(position);
                center.x += measurement::pixels(layout.body_x);
                key.visit_calls(m, center, Some((ordinal, 0)), &mut emit)?;
            }
            let body_y = y - measurement::pixels(layout.body_top);
            if let Some(strip) = &layout.swatches {
                strip.visit_calls(ordinal, body_x, body_y, &mut emit)?;
            }
            if let Some(color) = &layout.color {
                color.visit_calls(ordinal, body_x, body_y, &mut emit)?;
            }
            if let Some(explanation) = &layout.symbol_explanation {
                let mut text = explanation.clone();
                text.placement.position.x += x;
                text.placement.position.y += y;
                text.plan = text.plan.translate_paint_region(x, y);
                emit(LegendCall::text(ordinal, GuideText::Explanation, text))?;
            } else if let Some(text) = layout.hidden_explanation(section) {
                let size = text.get_style().map_or(
                    self.number_font_size,
                    crate::theme::TextTheme::get_font_size,
                );
                emit(LegendCall::Hidden(ordinal, GuideText::Explanation, size))?;
            }
        }

        Ok(())
    }

    fn visit_section_entries(
        &self,
        ordinal: usize,
        section: &discrete::PreparedGuideSection,
        layout: &SectionLayout,
        (x, y): (f64, f64),
        emit: &mut impl FnMut(LegendCall) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let translate = |position: [i64; 2]| Point2D {
            x: x + measurement::pixels(position[0]),
            y: y + measurement::pixels(position[1]),
        };
        for (index, (entry, slot)) in section.entries().iter().zip(&layout.entries).enumerate() {
            let authored = match (&section.body, &entry.identity) {
                (_, GuideEntryIdentity::Authored(id)) => Some((ordinal, *id as usize)),
                (
                    discrete::GuideSectionBody::AuthoredAlpha(_),
                    GuideEntryIdentity::AlphaMember(member),
                ) => Some((ordinal, member.ordinal as usize)),
                _ => None,
            };
            let center = translate(slot.key);
            entry
                .key
                .visit_calls(&self.metrics, center, authored, &mut *emit)?;
            if let discrete::GuideSectionIdentity::Alpha(id) = &section.identity {
                if let Some(color) = entry.key.transparent_sample(id.target) {
                    emit(ResolvedGuideKey::sample_frame(color, &self.metrics, center))?;
                }
            }
            let label = slot.block.plan();
            let (offset, anchor) = label_anchor(label)?;
            let anchor_x = slot.label[0]
                .checked_add(offset)
                .ok_or_else(|| Error::Render("legend label anchor overflow".into()))?;
            let placement = crate::layout::text::placement::resolve(
                PlannedTextPlacement::baseline(translate([anchor_x, slot.label[1]]), anchor, 0.0),
                label,
                None,
            )?;
            emit(LegendCall::text(
                ordinal,
                GuideText::Label(GuideTextRole::Entry, index),
                crate::render::backend::PlacedText {
                    placement,
                    plan: label.clone().translate_paint_region(x, y),
                },
            ))?;
        }
        Ok(())
    }
}

fn label_anchor(plan: &crate::layout::ResolvedTextPlan) -> Result<(i64, TextAnchor), Error> {
    let (offset, anchor) = match plan.style.alignment {
        crate::layout::PhysicalTextAlignment::Start => (0, TextAnchor::Start),
        crate::layout::PhysicalTextAlignment::Center => (
            crate::render::backend::nearest_even_text_half(plan.width_quanta)
                .ok_or_else(|| Error::Render("legend text half extent overflow".into()))?,
            TextAnchor::Middle,
        ),
        crate::layout::PhysicalTextAlignment::End => (plan.width_quanta, TextAnchor::End),
    };
    // Keep the rotated box, rather than its original baseline, on the
    // left edge of the allocated column. Offsets still apply at placement.
    let offset = if let Some(bounds) = crate::layout::text::placement::rotation_origin(plan)? {
        crate::layout::kernel::ceil_spatial_quanta(-bounds.x0)?
    } else {
        offset
    };
    Ok((offset, anchor))
}
