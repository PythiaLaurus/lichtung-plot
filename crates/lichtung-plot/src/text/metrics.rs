//! Local selected text metrics and optional frozen page geometry.

mod placed;

use super::{TextBounds, TextFitGrouping, TextLayout, TextRequestContext, TextService};
use crate::errors::OperationPhase;
use crate::font::canonical::PreparedFontEnvironment;
use crate::layout::{
    fit, kernel,
    text::{inline::Prose, PhysicalTextAlignment, ResolvedTextContent, ResolvedTextPlan},
    Rect,
};
use crate::operation::{self, OperationOptions};
use crate::theme::TextTheme;
use crate::{Error, Result, Text, Theme};

/// One selected line, in the same local CSS coordinates as [`TextMetrics`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextLineMetrics {
    logical: Rect,
    ink: Option<Rect>,
    baseline: f64,
    page_baseline: Option<[(f64, f64); 2]>,
    path: Option<Box<PathTextMetrics>>,
}

impl TextLineMetrics {
    /// Independent guide stations and page frames for this placed path line.
    pub fn path(&self) -> Option<&PathTextMetrics> {
        self.path.as_deref()
    }

    /// Horizontal pen advance including whitespace, independent of ink overhangs.
    pub const fn advance(&self) -> f64 {
        self.logical.width()
    }
    /// Pen origin through final advance, with the block's common ascent/descent.
    pub const fn logical_bounds(&self) -> Rect {
        self.logical
    }
    /// Outward glyph, graphic and decoration bounds, absent when there is no ink.
    pub const fn ink_bounds(&self) -> Option<Rect> {
        self.ink
    }
    /// Physical pen origin and end of the advance in page CSS pixels,
    /// before clipping. Absent for standalone measurements and bent lines;
    /// see [`PathTextMetrics::units`] for their individual pen segments.
    pub const fn page_baseline(&self) -> Option<[(f64, f64); 2]> {
        self.page_baseline
    }
    /// Distance down from the top of the measured block to this baseline.
    pub const fn baseline(&self) -> f64 {
        self.baseline
    }
}

/// A cluster, connected group or inline object in visual pen order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathTextUnit {
    pub(crate) pen: (f64, f64),
    pub(crate) interval: (f64, f64),
    pub(crate) middle: (f64, f64),
    pub(crate) direction: (f64, f64),
    pub(crate) bent_endpoints: Option<[(f64, f64); 2]>,
}

impl PathTextUnit {
    /// Advance in CSS pixels, including whitespace and shaping adjustments.
    pub const fn advance(&self) -> f64 {
        self.pen.1 - self.pen.0
    }

    /// Increasing, unwrapped travel stations occupied by this unit.
    /// Terminal clipping limits these stations to the selected travel, possibly
    /// collapsing them to one endpoint. The advance and pen remain complete.
    pub const fn interval(&self) -> (f64, f64) {
        self.interval
    }

    /// Direction of the placed pen, including the label's upright choice.
    pub const fn tangent(&self) -> (f64, f64) {
        self.direction
    }

    /// Actual pen endpoints in page CSS pixels, from leading to trailing edge.
    /// For continuously bent text the baseline between them follows the guide.
    /// Its midpoint follows the full advance, even beyond a clipped guide
    /// end, where the pen frame continues along the endpoint tangent.
    pub fn page_baseline(&self) -> [(f64, f64); 2] {
        if let Some(endpoints) = self.bent_endpoints {
            return endpoints;
        }
        let (x, y) = self.middle;
        let (tx, ty) = self.direction;
        [-0.5, 0.5].map(|f| (x + f * self.advance() * tx, y + f * self.advance() * ty))
    }

    // Map a top-down point in the original line to the placed pen frame.
    pub(crate) fn transform(&self) -> kurbo::Affine {
        let (c, s) = self.direction;
        let (x, y) = self.middle;
        let mid = self.pen.0.midpoint(self.pen.1);
        kurbo::Affine::new([c, s, -s, c, x - c * mid, y - s * mid])
    }
}

/// Frozen position of one line on its directed offset baseline.
/// Stations increase in the chosen travel direction even when upright
/// reading flips the text. All distances are CSS pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct PathTextMetrics {
    pub(crate) units: Vec<PathTextUnit>,
    pub(crate) part: usize,
    pub(crate) source_contour: usize,
    pub(crate) length: f64,
    pub(crate) closed: bool,
    pub(crate) interval: (f64, f64),
    pub(crate) samples: [(f64, f64); 3],
    pub(crate) tangent: (f64, f64),
    pub(crate) start_origin: (f64, f64),
    pub(crate) start_tangent: (f64, f64),
    pub(crate) flipped: bool,
}

// Only finite measurements from validated page geometry enter a plan.
impl Eq for PathTextMetrics {}

impl PathTextMetrics {
    pub(crate) fn frame(&self, index: usize) -> kurbo::Affine {
        if !self.units.is_empty() {
            return self.units[index].transform();
        }
        // An assigned blank line has a baseline and logical height but
        // no visual unit. Use the station itself as its zero-width pen.
        let (x, y) = self.samples[1];
        let (c, s) = self.tangent;
        let (c, s) = if self.flipped { (-c, -s) } else { (c, s) };
        kurbo::Affine::new([c, s, -s, c, x, y])
    }

    // Guide samples share the command pivot so that nested translations
    // and composition move the guide and the paint together.
    fn translated(mut self, dx: f64, dy: f64) -> Self {
        for unit in &mut self.units {
            unit.middle.0 += dx;
            unit.middle.1 += dy;
            if let Some(endpoints) = &mut unit.bent_endpoints {
                for (x, y) in endpoints {
                    *x += dx;
                    *y += dy;
                }
            }
        }
        for (x, y) in &mut self.samples {
            *x += dx;
            *y += dy;
        }
        self.start_origin.0 += dx;
        self.start_origin.1 += dy;
        self
    }

    /// Shaped units in visual pen order, including whitespace. Their station
    /// intervals run from last to first when upright reading flips the label.
    /// A mapped empty line has no units and occupies just its anchor station.
    pub fn units(&self) -> &[PathTextUnit] {
        &self.units
    }

    /// Selected zero-based continuous part in declaration order, before reversal.
    pub const fn part(&self) -> usize {
        self.part
    }

    /// Original zero-based contour, before projection and splitting.
    pub const fn source_contour(&self) -> usize {
        self.source_contour
    }

    /// Length of this continuous offset part.
    pub const fn length(&self) -> f64 {
        self.length
    }

    /// Whether the part has a closing edge or seam.
    pub const fn is_closed(&self) -> bool {
        self.closed
    }

    /// Occupied station interval, unwrapped across a closed seam. For
    /// terminal clipping this is the part of the advance on the guide;
    /// a clipped loop reports one full turn around the alignment anchor.
    /// The units' page baselines still describe the complete pen.
    pub const fn interval(&self) -> (f64, f64) {
        self.interval
    }

    /// Page points on the guide at the start, middle and end stations.
    /// These are samples, not a polyline. See [`Self::units`] for pen geometry.
    pub const fn page_samples(&self) -> [(f64, f64); 3] {
        self.samples
    }

    /// Unit direction of travel at the occupied middle, before upright reading.
    /// At a clipped loop's opposite corner this is the outgoing direction.
    /// With terminal clipping, the full pen midpoint used to choose upright
    /// reading may be at a different station.
    pub const fn tangent(&self) -> (f64, f64) {
        self.tangent
    }

    /// Whether upright reading reversed the whole label.
    pub const fn is_flipped(&self) -> bool {
        self.flipped
    }
}

/// Local geometry of the selected display, after wrapping, fit and abbreviation.
/// CSS pixels, x right and y down, relative to the top left of the aligned block
/// before anchoring, rotation, placement offsets or clipping. Alignment uses
/// ink, so a line's pen origin can be negative. Hidden text has no lines;
/// a present empty string has one line.
///
/// [`crate::Output::text_metrics`] additionally supplies page geometry in
/// CSS pixels from the top left, x right and y down. Standalone measurements
/// have no page coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMetrics {
    lines: Vec<TextLineMetrics>,
    logical: Rect,
    ink: Option<Rect>,
    text_ink: Option<Rect>,
    width: f64,
    height: f64,
    frame: Option<Rect>,
    page_text_ink: Option<Rect>,
    font_size: f64,
    page_logical: Option<Rect>,
    page_ink: Option<Rect>,
    visible: Option<Rect>,
}

impl TextMetrics {
    /// Shorthand for [`TextLineMetrics::path`] when exactly one line is placed.
    pub fn path(&self) -> Option<&PathTextMetrics> {
        let [line] = self.lines.as_slice() else {
            return None;
        };
        line.path()
    }

    /// Selected lines in logical block order, even when
    /// [explicit path parts](crate::elements::PathText::line_parts) are out of order.
    pub fn lines(&self) -> &[TextLineMetrics] {
        &self.lines
    }
    /// Number of selected lines, counting empty lines.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
    /// Whether eligibility or overflow handling hid this block.
    pub fn is_hidden(&self) -> bool {
        self.lines.is_empty()
    }
    /// Union of all line logical bounds; empty at the origin if hidden.
    pub const fn logical_bounds(&self) -> Rect {
        self.logical
    }
    /// Outward bounds of the selected text alone, including rules and images.
    pub const fn text_ink_bounds(&self) -> Option<Rect> {
        self.text_ink
    }

    /// The local background path box, before stroke expansion or rotation.
    pub const fn frame_bounds(&self) -> Option<Rect> {
        self.frame
    }

    /// Union of text, decoration and painted frame bounds before clipping.
    pub const fn ink_bounds(&self) -> Option<Rect> {
        self.ink
    }
    /// Union of the transformed logical line boxes before clipping.
    /// Absent for standalone measurements and hidden roles.
    pub const fn page_logical_bounds(&self) -> Option<Rect> {
        self.page_logical
    }
    /// Page envelope of nontransparent glyph ink, graphics and rules before clipping.
    pub const fn page_text_ink_bounds(&self) -> Option<Rect> {
        self.page_text_ink
    }
    /// Page envelope including the painted frame, before clipping.
    pub const fn page_ink_bounds(&self) -> Option<Rect> {
        self.page_ink
    }
    /// Page ink after the text clip and native viewport, before occlusion
    /// by other objects. Absent when no ink survives or no page is assigned.
    pub const fn visible_bounds(&self) -> Option<Rect> {
        self.visible
    }
    /// Selected alignment width including any frame padding and stroke outsets.
    pub const fn width(&self) -> f64 {
        self.width
    }
    /// Full block height including leading and any frame padding and stroke outsets.
    pub const fn height(&self) -> f64 {
        self.height
    }
    /// First local baseline, absent for hidden text.
    pub fn first_baseline(&self) -> Option<f64> {
        self.lines.first().map(TextLineMetrics::baseline)
    }
    /// Last local baseline, absent for hidden text.
    pub fn last_baseline(&self) -> Option<f64> {
        self.lines.last().map(TextLineMetrics::baseline)
    }
    /// Selected block size in CSS pixels, before run-local size overrides.
    pub const fn font_size(&self) -> f64 {
        self.font_size
    }

    /// Visibility may exclude an occurrence before shaping or font admission.
    pub(crate) fn hidden(font_size: f64) -> Result<Self> {
        Ok(Self {
            lines: Vec::new(),
            logical: Edges::default().rect()?,
            ink: None,
            text_ink: None,
            width: 0.,
            height: 0.,
            frame: None,
            page_text_ink: None,
            font_size,
            page_logical: None,
            page_ink: None,
            visible: None,
        })
    }

    /// Both a selected plan and a frozen text command dereference to this
    /// same immutable geometry. No font service is needed for readback.
    pub(crate) fn from_content(content: &ResolvedTextContent) -> Result<Self> {
        Self::from_lines(content, &[])
    }

    fn from_lines(
        content: &ResolvedTextContent,
        paths: &[crate::layout::text::path::PathPlan],
    ) -> Result<Self> {
        let mut lines = Vec::new();
        crate::data::source::reserve_source(&mut lines, content.lines.len())?;
        let mut ink = None;
        let mut logical = None;
        let edges = content
            .frame
            .as_ref()
            .map(|frame| frame.edges)
            .unwrap_or_default();
        let ascent = difference(content.first_baseline_quanta.unwrap_or(0), edges.top)?;
        let descent = difference(
            difference(content.height_quanta, edges.bottom)?,
            content.last_baseline_quanta.unwrap_or(0),
        )?;
        for (index, line) in content.lines.iter().enumerate() {
            operation::check()?;
            let local_ink = if line
                .objects
                .iter()
                .flat_map(|o| &o.images)
                .any(|image| image.graphic.unknown)
            {
                let path = paths
                    .get(index)
                    .filter(|p| p.bent_logical.is_some())
                    .ok_or_else(|| {
                        Error::Render(
                            "cannot establish actual FormulaBox ink for this image".into(),
                        )
                    })?;
                path.bent_pen_ink
            } else {
                line.ink_quanta
            };
            let x = line.translation_x_quanta;
            let y = line.translation_y_quanta;
            let line_box = Edges {
                left: x,
                right: sum(x, line.logical_advance_quanta)?,
                top: difference(y, ascent)?,
                bottom: sum(y, descent)?,
            };
            line_box.include_in(&mut logical);
            let line_ink = if let Some(edges) = local_ink {
                let bounds = Edges {
                    left: sum(x, edges.left)?,
                    right: sum(x, edges.right)?,
                    top: difference(y, edges.top)?,
                    bottom: difference(y, edges.bottom)?,
                };
                bounds.include_in(&mut ink);
                Some(bounds.rect()?)
            } else {
                None
            };
            lines.push(TextLineMetrics {
                logical: line_box.rect()?,
                ink: line_ink,
                baseline: px(y),
                page_baseline: None,
                path: None,
            });
        }
        let text_ink = ink.map(Edges::rect).transpose()?;
        let mut block_ink = text_ink;
        if let Some(frame) = &content.frame {
            match frame.ink()? {
                crate::layout::InkExtent::Empty => {}
                crate::layout::InkExtent::Bounds(bounds) => {
                    block_ink = Some(text_ink.map_or(bounds, |body| body.union(bounds)));
                }
                crate::layout::InkExtent::Unknown => {
                    return Err(Error::Render("cannot establish text frame ink".into()))
                }
            }
        }
        Ok(Self {
            lines,
            text_ink,
            logical: logical.unwrap_or_default().rect()?,
            ink: block_ink,
            width: px(content.width_quanta),
            height: px(content.height_quanta),
            frame: content.frame.as_ref().map(|frame| frame.bounds),
            page_text_ink: None,
            font_size: content.style.font_size,
            page_logical: None,
            page_ink: None,
            visible: None,
        })
    }
}

// Union in signed quanta before converting even very distant pen origins
// to the public floating-point coordinates.
#[derive(Default, Clone, Copy)]
struct Edges {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}
impl Edges {
    fn include_in(self, bounds: &mut Option<Self>) {
        *bounds = Some(bounds.map_or(self, |other| Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }));
    }
    fn rect(self) -> Result<Rect> {
        Rect::new(
            px(self.left),
            px(self.top),
            px(difference(self.right, self.left)?),
            px(difference(self.bottom, self.top)?),
        )
    }
}
fn sum(a: i64, b: i64) -> Result<i64> {
    a.checked_add(b)
        .ok_or_else(|| Error::Render("local text extent overflow".into()))
}
fn difference(a: i64, b: i64) -> Result<i64> {
    a.checked_sub(b)
        .ok_or_else(|| Error::Render("local text extent overflow".into()))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "public CSS readback of selected signed layout quanta"
)]
fn px(value: i64) -> f64 {
    value as f64 / 1024.0
}

impl Text {
    /// Measure using Publication's TextPanel body role and local instructions.
    /// Without a width limit, only mandatory breaks start a new line.
    pub fn measure(&self) -> Result<TextMetrics> {
        self.measure_with_operation(&OperationOptions::default())
    }

    /// Measure with cancellation and the default standalone role.
    pub fn measure_with_operation(&self, options: &OperationOptions) -> Result<TextMetrics> {
        self.measure_local(None, None, options)
    }

    /// Measure with a base role and optional additional local maxima. A block
    /// style replaces the role; each supplied maximum intersects the authored
    /// maximum. Use `None` for no additional constraints.
    pub fn measure_with(
        &self,
        role: &TextTheme,
        bounds: impl Into<Option<TextBounds>>,
    ) -> Result<TextMetrics> {
        self.measure_with_options_with_operation(role, bounds, &OperationOptions::default())
    }

    /// Like [`Self::measure_with`], with cancellation for this operation.
    pub fn measure_with_options_with_operation(
        &self,
        role: &TextTheme,
        bounds: impl Into<Option<TextBounds>>,
        options: &OperationOptions,
    ) -> Result<TextMetrics> {
        self.measure_local(Some(role), bounds.into(), options)
    }

    fn measure_local(
        &self,
        role: Option<&TextTheme>,
        bounds: Option<TextBounds>,
        options: &OperationOptions,
    ) -> Result<TextMetrics> {
        self.with_local_plan(role, bounds, options, |plan, _| {
            TextMetrics::from_content(plan)
        })
    }

    pub(super) fn with_local_plan<T>(
        &self,
        role: Option<&TextTheme>,
        bounds: Option<TextBounds>,
        options: &OperationOptions,
        read: impl FnOnce(&ResolvedTextPlan, &TextService) -> Result<T>,
    ) -> Result<T> {
        operation::run(options, || {
            let theme = Theme::publication().resolve()?;
            let role = role.unwrap_or_else(|| theme.typography.get_composition().get_body());
            let mut appearance = self.appearance(role);
            let prose = Prose::new(self, appearance.theme)?;
            appearance.require_single()?;
            let layout = local_layout(appearance.layout, bounds)?;
            appearance.layout = Some(&layout);
            let service = TextService::default();
            if !appearance.hidden() {
                kernel::prepare_only(|stage| {
                    let environment = PreparedFontEnvironment::discover_for_operation(
                        stage.reserve_scalar_presence_map()?,
                        stage,
                    )?;
                    prose.admit(&environment, Some(stage))?;
                    service
                        .fonts
                        .set(environment)
                        .map_err(|_| Error::Render("font environment already prepared".into()))
                })?;
            }
            operation::phase(OperationPhase::Layout)?;
            let context = TextRequestContext::new(&theme, &service);
            let plan = fit::measured(prose.measure(
                &context,
                appearance,
                i64::MAX,
                PhysicalTextAlignment::Start,
                "standalone text",
                &fit::ROOT_SCOPE,
            ))
            .map_err(fit::PlanError::into_error)?;
            let result = read(&plan, &service)?;
            operation::checkpoint()?;
            Ok(result)
        })
    }
}

fn local_layout(layout: Option<&TextLayout>, bounds: Option<TextBounds>) -> Result<TextLayout> {
    let mut layout = layout.cloned().unwrap_or_default();
    if layout
        .get_fit()
        .is_some_and(|fit| fit.get_grouping() == TextFitGrouping::Uniform)
    {
        return Err(Error::Data(
            "uniform font fit requires an actual text group".into(),
        ));
    }
    if layout
        .get_overflow()
        .and_then(super::TextOverflow::get_ellipsis)
        .and_then(super::TextEllipsis::get_distinct)
        == Some(true)
    {
        return Err(Error::Data(
            "distinct abbreviated views require an actual label group".into(),
        ));
    }
    if let Some(orientation) = layout.get_orientation() {
        if orientation.get_data_direction().is_some() {
            return Err(Error::Data(
                "data text direction requires actual scientific axes".into(),
            ));
        }
        if orientation.get_automatic_angles().is_some() {
            return Err(Error::Data(
                "automatic orientation requires an actual tick group".into(),
            ));
        }
    }
    if let Some(other) = bounds {
        let local = layout
            .get_bounds()
            .unwrap_or(TextBounds::new(None, None, None)?);
        let intersect = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(x), Some(y)) => Some(x.min(y)),
            _ => a.or(b),
        };
        layout = layout.bounds(TextBounds::new(
            intersect(local.get_max_width(), other.get_max_width()),
            intersect(local.get_max_height(), other.get_max_height()),
            local.lines.into_iter().chain(other.lines).min(),
        )?);
    }
    Ok(layout)
}
