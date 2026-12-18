//! Source declarations for path labels.

use super::{Element, ElementKind, ElementRef, ElementSnapshot, GuideRangeEffect, Path2D};
use crate::coordinates::Transform2D;
use crate::text::{PathAlign, PathStation};
use crate::{Error, Result, Text};

/// The original geometry or a live dependency on another declaration.
#[derive(Debug, Clone, PartialEq)]
pub enum PathTextCarrier {
    /// Explicit guide. The label neither paints it nor trains axes from it.
    Path(Path2D),
    /// Follow the owning native [layer](super::Layer)'s own
    /// [x](super::Layer::x) and [y](super::Layer::y) columns, in retained
    /// row order. A missing or non-finite pair breaks the source polyline.
    /// Both columns are required at attachment. This guide paints no line,
    /// contributes no axis bounds or legend, and does not accept group or
    /// hue bindings, [repetition](PathText::repeat_groups) or [gaps](PathText::gap).
    /// Read the original columns with [`super::ElementSnapshot::values`]
    /// on the layer or label returned by [`crate::Plot::read_element`].
    ///
    /// ```
    /// use lichtung_plot::{Element, NumericValues, Plot, elements::{Layer, PathTextCarrier}};
    ///
    /// let label = Element::pathtext(PathTextCarrier::LayerXY, "North");
    /// let track = Layer::new([label.into()])
    ///     .x(NumericValues::new("east", [1., 9.]))?
    ///     .y(NumericValues::new("north", [4., 6.]))?;
    /// let plot = Plot::drawing().x_limits(0., 10.).y_limits(0., 10.)
    ///     .add_named(track, "river_name")?;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    LayerXY,
    /// A native path, segment, directed arc, curve or polyline, or a primary or installed
    /// scientific line on this plot. Native [inline](Element::line_xy) and
    /// [layer-bound](Element::line) polylines connect in source coordinates.
    /// Query added layers on the host plot. Layer shorthand binds to the
    /// actual leaf at attachment. Select a route per panel with
    /// [`ElementRef::group`] in the declared group dimension order. Native
    /// polylines connect by group if bound, otherwise hue.
    /// An unqualified line must have exactly one route in each target panel
    /// unless [`PathText::repeat_groups`] is enabled.
    ///
    /// For [independent segments](Element::segments),
    /// [bound endpoints](Element::segment_template),
    /// [directed arcs](Element::arc) and [curves](Element::curves), select a record with
    /// [`ElementRef::row_slot`] (original zero-based position) or
    /// [`ElementRef::row_id`] (bound source identity). A single record
    /// needs no selection. Parts are internal to that record. An arc
    /// follows its signed, unwrapped sweep, including every full turn.
    /// A [curve](Element::curve) follows its open quadratic spline,
    /// constructed after projecting the endpoints by default. This also
    /// applies to [bound curves](Element::curve_template).
    Element(ElementRef),
}

impl From<Path2D> for PathTextCarrier {
    fn from(path: Path2D) -> Self {
        Self::Path(path)
    }
}

impl From<ElementRef> for PathTextCarrier {
    fn from(reference: ElementRef) -> Self {
        Self::Element(reference)
    }
}

impl From<&ElementRef> for PathTextCarrier {
    fn from(reference: &ElementRef) -> Self {
        Self::Element(reference.clone())
    }
}

impl Default for PathTextCarrier {
    fn default() -> Self {
        Self::Path(Path2D::default())
    }
}

pub(crate) fn conflicting_layout(layout: &crate::text::TextLayout) -> bool {
    let r = layout.instructions();
    layout.get_frame().is_some()
        || r.anchor.is_some()
        || r.offset.is_some()
        || r.orientation.is_some()
        || r.rotation_mode.is_some()
        || r.bounds
            .is_some_and(|b| b.width.is_some() || b.height.is_some())
        || r.wrapping.is_some()
        || r.overflow.as_ref().is_some_and(|overflow| {
            !matches!(
                overflow.get_failure(),
                crate::text::TextFailure::Error
                    | crate::text::TextFailure::Hide
                    | crate::text::TextFailure::Clip
            )
        })
        || r.overlap.is_some()
        || layout.get_alignment().is_some()
}

/// Original carrier and placement instructions, before page projection.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent author choices for repetition, clipping, travel and reading direction"
)]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PathTextGuide {
    /// The supplied declaration, independent of any particular render.
    pub carrier: PathTextCarrier,
    /// Place once per actual connection group in each target panel.
    pub repeat_groups: bool,
    /// Extra CSS pixels along each line's baseline at both ends of its
    /// advance. `None` leaves the referenced stroke intact.
    pub gap: Option<f64>,
    /// Anchor on the advance.
    pub align: PathAlign,
    /// Explicit anchor station, if supplied.
    pub at: Option<PathStation>,
    /// Zero-based continuous part in source order.
    pub part: usize,
    /// Continue at legal soft breaks on successive parts in source order.
    pub continue_parts: bool,
    /// One zero-based continuous part per mandatory line, in logical order.
    pub line_parts: Option<Vec<usize>>,
    /// Restrict the projected centerline to the panel before selecting a part.
    pub visible_only: bool,
    /// Travel from the original end.
    pub reverse: bool,
    /// Signed CSS pixels to the left of travel.
    pub normal_offset: f64,
    /// Read rightwards when the middle tangent points left.
    pub upright: bool,
    /// Continuously bend outlines and rules instead of rotating rigid units.
    pub bend: bool,
}

impl PathTextGuide {
    pub(crate) fn validate_station(station: PathStation) -> Result<()> {
        match station {
            PathStation::Px(s) if s.is_finite() && s >= 0. => (),
            PathStation::Fraction(f) if (0. ..=1.).contains(&f) => (),
            _ => {
                return Err(Error::Data(
                    "pathtext at requires finite nonnegative pixels or a fraction in [0, 1]".into(),
                ))
            }
        }
        Ok(())
    }

    pub(crate) fn validate_parts(&self) -> Result<()> {
        Self::validate_line_parts(self.part, self.continue_parts, self.line_parts.as_deref())
    }

    pub(crate) fn validate_line_parts(
        part: usize,
        continue_parts: bool,
        lines: Option<&[usize]>,
    ) -> Result<()> {
        if let Some(parts) = lines {
            if parts.is_empty() {
                return Err(Error::Data(
                    "pathtext line_parts requires at least one part".into(),
                ));
            }
            if part != 0 || continue_parts {
                return Err(Error::Data(
                    "pathtext line_parts conflicts with a nonzero part or continue_parts(true)"
                        .into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn part_description(&self) -> String {
        if self.line_parts.is_some() {
            "line_parts".into()
        } else if self.continue_parts {
            format!("from part {}", self.part)
        } else {
            format!("part {}", self.part)
        }
    }

    /// Express left of travel in the original traversal's normal frame.
    pub(crate) fn source_offset(&self) -> f64 {
        if self.reverse {
            -self.normal_offset
        } else {
            self.normal_offset
        }
    }
}

/// Typed builder for [`Element::pathtext`]. Pass directly to [`crate::Plot::add`]
/// or convert to [`Element`] to use general element operations.
#[derive(Debug, Clone)]
#[must_use]
pub struct PathText {
    guide: PathTextGuide,
    text: Text,
    transform: Option<Transform2D>,
}

impl Element {
    /// Place shaped clusters and inline boxes on a projected path.
    /// The guide is measured in page CSS pixels, including on smooth portions
    /// of built-in primary scales. Axis breaks and invalid scale inputs
    /// split the guide. Selecting an unbounded part fails placement.
    /// The default is start alignment on the first continuous part.
    ///
    /// Supply [`Text::layout`] with [`TextFit`](crate::text::TextFit)
    /// to fit the complete line, including whitespace, at the chosen station.
    /// Try the preferred permitted size first. A closed guide allows one
    /// turn; open ends constrain both sides of the anchor. The default
    /// keeps the preferred size and reports insufficient travel, as does
    /// [`TextOverflow::complete`](crate::text::TextOverflow::complete) after fitting.
    /// [`TextOverflow::hide`](crate::text::TextOverflow::hide) hides only a
    /// spatial miss, retaining hidden metrics and releasing the stroke gap.
    /// [Uniform](crate::text::TextFitGrouping::Uniform) fits a single occurrence
    /// locally or selects a common size for [repeated labels](PathText::repeat_groups).
    ///
    /// With [ellipsis](crate::text::TextOverflow::ellipsis), try the complete
    /// line at permitted sizes before shortening it. Select
    /// [PreferredSizeFirst](crate::text::TextFitPriority::PreferredSizeFirst)
    /// to try shortening at the preferred permitted size before shrinking.
    /// Measure the resulting line including spaces and the marker. An empty
    /// marker may retain a nonempty view. A zero line cap admits no view.
    /// [`TextOverflow::clip`](crate::text::TextOverflow::clip)
    /// or a terminal [`Clip`](crate::text::TextFailure::Clip) keeps the full pen
    /// at the minimum permitted size. On a closed guide, clip to one
    /// turn starting at the anchor for start alignment, centered on it
    /// for center alignment or ending there for end alignment. Each endpoint
    /// cuts only its own passage. A unit centered beyond the end uses
    /// the one-sided tangent there, retaining its full advance and any
    /// ink reaching back inside.
    /// For soft breaks on successive parts of one route, see
    /// [`PathText::continue_parts`]. For mandatory lines, supply
    /// [`PathText::line_parts`]. Visible overflow is unsupported.
    pub fn pathtext(carrier: impl Into<PathTextCarrier>, text: impl Into<Text>) -> PathText {
        PathText {
            guide: PathTextGuide {
                carrier: carrier.into(),
                ..Default::default()
            },
            text: text.into(),
            transform: None,
        }
    }
}

impl PathText {
    /// Set the frame for an explicit path or layer coordinates.
    /// A reference owns its own transform.
    pub fn transform(mut self, transform: Transform2D) -> Self {
        self.transform = Some(transform);
        self
    }

    /// Repeat in paint order along the original keyed routes of an unselected
    /// native polyline, scientific Line or LinePath in each target panel.
    /// Select the label's original group key to retrieve one placement.
    /// With [explicit lines](Self::line_parts), apply the same part numbers
    /// within each group. Each eligible group's edited text must have exactly
    /// as many mandatory lines as there are assignments. Fit the whole
    /// member before applying its overflow action.
    /// With [continuation](Self::continue_parts), each eligible group
    /// starts its own paragraph at [`Self::part`] on its own route.
    /// Its edited text and available travel determine its line breaks.
    /// A common size does not require a common line count.
    ///
    /// Uniform fitting groups eligible members of this label in this panel
    /// with matching block font stack, weight, color and line height. Their
    /// text and preferred sizes may differ. Their permitted sizes must
    /// intersect, even with hide overflow. If no common size fits, apply
    /// each member's overflow action at the shared minimum.
    /// At the shared size each member selects its own view on its own route.
    /// [Distinctness](crate::text::TextEllipsis::distinct) compares final
    /// displays in route order before [`Self::gap`] reserves their advances.
    /// Different soft breaks and bidi controls do not distinguish displays.
    /// Disabled by default.
    pub fn repeat_groups(mut self, repeat: bool) -> Self {
        self.guide.repeat_groups = repeat;
        self
    }

    /// Interrupt the referenced stroke over the placed advance (including
    /// whitespace), with `padding` extra CSS pixels at both ends. Zero
    /// clears exactly the advance. The default leaves the stroke intact.
    /// Terminal overflow clipping limits this interval to actual guide
    /// travel. Visual clips on the label or its ancestors affect only ink;
    /// even a fully obscured placement retains its reservation.
    /// With [continuation](Self::continue_parts) or [explicit lines](Self::line_parts),
    /// reserve each painted line's own advance and padding on its part. A fully transparent
    /// line leaves the stroke intact without changing the next line's part.
    ///
    /// For native ink, reference a path, polyline, segment, arc or curve
    /// with a base or effect stroke. Keep original caps, joins and miter
    /// limit, with flat ends at cuts. Translucent dashes apply stroke
    /// alpha once across all contours. With round or square dash caps,
    /// a partially cut contour must use only straight drawing commands
    /// after projection. Other contours may retain curves or be fully
    /// covered. Each move restarts the original dash phase. For batches and
    /// bound templates, select the original record as for ordinary labels.
    /// Labels selecting the same record share gaps, including selections
    /// by row ID and by slot. Fills and original arrows stay intact.
    ///
    /// Primary and installed scientific Line and LinePath support solid
    /// and dashed strokes with the effective caps and joins. Each operation
    /// keeps its own dash phase. Ends touching a cut are flat. Markers, bands
    /// and observation labels keep their own ink.
    ///
    /// With [path effects](crate::style::PathEffect), interrupt each
    /// stroke at the same stations on the original carrier. Each pass
    /// keeps its screen offset, width, dash phase and paints. Effects
    /// do not move the label. A replacement list without `Normal` does
    /// not add the base stroke. Fills and arrowheads are never cut.
    /// Each reserved member or connector needs at least one effective
    /// stroke across its passes. A fill alone cannot supply it. A stroke
    /// still counts if the gap covers its entire length.
    ///
    /// Native and scientific strokes and [dash gap paints](crate::style::LinePattern::gap_paint)
    /// support solid colors, linear and radial gradients, hatches and tiles.
    /// Paint the original spaces with flat caps before the main dashes.
    /// Both passes omit the same label interval and keep their own opacity.
    /// Scientific lines retain the theme's gap paint when other stroke
    /// properties are edited. Relative dashes use the effective line width.
    ///
    /// Object gradients use the tight box of the original unstroked path,
    /// before clipping. A flat box contributes no gradient ink. A single
    /// stop on a flat box is rejected because raster and picking disagree.
    /// Coordinate gradients and patterns retain their resolved positions.
    /// If curved dashes require several drawing operations for one paint,
    /// that paint must be a solid color or a gradient with constant alpha.
    ///
    /// For scientific lines, [`Element::line_xy`] and bound [`Element::line`], select a
    /// single route or use [`Self::repeat_groups`] to reserve each keyed
    /// group's own edited advance. Explicit and repeated labels on the
    /// same route share gaps. Hidden or fully transparent labels cut nothing.
    ///
    /// Supports lines, Béziers and directed arcs on the same
    /// bounded projections as ordinary path labels, including nonlinear
    /// scales and axis breaks. By default an infinite run keeps its
    /// [`Self::part`] number but cannot be measured. [`Self::visible_only`]
    /// first clips the centerline to the panel, so a finite portion of
    /// such a run can be selected. Padding stops at the selected run's
    /// ends. The stroke keeps its own clipping and dash origin.
    ///
    /// Only an uninterrupted `Close` loop wraps the advance and padding.
    /// Coincident open endpoints do not wrap. Full coverage suppresses
    /// only the selected run's stroke.
    ///
    /// With [`Self::normal_offset`], measure both advance and padding on
    /// the offset baseline, then cut the original stroke at the matching
    /// curve parameters. Nonzero offsets require smooth joins and a
    /// regular offset throughout the selected run.
    ///
    /// Butt dashes on Béziers and expanded arcs use the original path
    /// and CSS dash stations. Devices may locate those stations
    /// differently along a curve. Rendering fails if the dash plan exceeds
    /// native capacity or cannot preserve the original phase. Outlined
    /// dashes also reject oblique zero-length square dots where raster
    /// and pick orientations disagree.
    pub fn gap(mut self, padding: f64) -> Result<Self> {
        if !padding.is_finite() || padding < 0. {
            return Err(Error::Data(
                "pathtext gap requires finite nonnegative padding in CSS px".into(),
            ));
        }
        if !matches!(self.guide.carrier, PathTextCarrier::Element(_)) {
            return Err(Error::Data(
                "pathtext gap requires a referenced carrier".into(),
            ));
        }
        self.guide.gap = Some(padding);
        Ok(self)
    }

    /// Select the point of the advance to align.
    pub fn align(mut self, align: PathAlign) -> Self {
        self.guide.align = align;
        self
    }

    /// Anchor at a CSS pixel distance or [`PathStation::Fraction`].
    pub fn at(mut self, station: impl Into<PathStation>) -> Result<Self> {
        let station = station.into();
        PathTextGuide::validate_station(station)?;
        self.guide.at = Some(station);
        Ok(self)
    }

    /// Select a continuous part after domain, break and optional viewport cuts.
    /// Counting starts at zero and includes parts with unbounded ends.
    pub fn part(mut self, part: usize) -> Self {
        self.guide.part = part;
        self
    }

    /// Assign one continuous part of the same carrier to each mandatory
    /// line, in logical text order. Count parts from zero after projection,
    /// breaks and optional [viewport cuts](Self::visible_only). For example,
    /// `line_parts([2, 0])` puts the first line on part 2 and the next on 0.
    /// Parts may repeat. Empty lines also require a valid assignment but
    /// paint nothing and reserve no gap. CRLF is one break. Rows inside
    /// a math object do not start new text lines.
    ///
    /// Place each line without soft wrapping on its own offset baseline.
    /// Apply station, alignment, reversal and upright separately to each line.
    /// Use an explicit guide, layer coordinates, a referenced route or record, or
    /// [repeat](Self::repeat_groups) on each original connection group.
    /// A missing part cannot be supplied by another group.
    /// Leave [`Self::part`] at zero and [`Self::continue_parts`] disabled.
    ///
    /// [Fitting](crate::text::TextFit) chooses one size for all lines.
    /// At each size, every advance including whitespace must fit its own
    /// available travel. [Uniform](crate::text::TextFitGrouping::Uniform)
    /// can share that size across repeated members. Insufficient travel
    /// after fitting is an error by default. [Hide](crate::text::TextOverflow::hide)
    /// hides the entire member and releases all its gaps.
    ///
    /// With [ellipsis](crate::text::TextOverflow::ellipsis), try complete
    /// text at permitted sizes first. [PreferredSizeFirst](crate::text::TextFitPriority::PreferredSizeFirst)
    /// tries shortening at the preferred permitted size before shrinking.
    /// At each size only overlong lines may shorten, each in its own
    /// direction and on its assigned part. Every shortened line must keep
    /// a nonempty display, even with an empty marker. The marker cannot
    /// add a break. Keep all mandatory breaks and the original label reading.
    ///
    /// Both line caps count empty lines and apply before shortening.
    /// [Ellipsis](crate::text::TextEllipsis::max_lines) defaults to one
    /// line; use `max_lines(None)` to remove that extra cap. For repeated
    /// members, [distinctness](crate::text::TextEllipsis::distinct) compares
    /// final lines in logical order, regardless of separator spelling.
    ///
    /// If no permitted display fits, [Clip](crate::text::TextOverflow::clip)
    /// keeps every original line on its part at the minimum permitted size.
    /// A locally clipped
    /// member still participates in Uniform, which uses the common minimum.
    /// Only overlong lines are clipped to their own travel windows. Fitting
    /// lines retain overhanging ink. Exceeding the line cap (including empty
    /// lines) is an error with Clip. Invalid assignments, fonts and geometry
    /// remain errors.
    pub fn line_parts(mut self, parts: impl IntoIterator<Item = usize>) -> Result<Self> {
        self.guide.line_parts = Some(crate::data::source::collect_source(
            parts.into_iter().map(Ok),
        )?);
        self.guide.validate_parts()?;
        Ok(self)
    }

    /// Continue one paragraph across successive continuous parts, starting
    /// at [`Self::part`]. Disabled by default. Use an explicit [`Path2D`],
    /// [layer coordinates](PathTextCarrier::LayerXY) or
    /// a referenced carrier. Stay within the selected connection group or
    /// original record. With [`Self::repeat_groups`], continue independently
    /// for each group, including when reserving a [stroke gap](Self::gap).
    ///
    /// Use legal soft breaks and each part's available advance, including
    /// whitespace. No part is skipped to make a word fit. Stop as soon as
    /// all text is placed. With [fitting](crate::text::TextFit),
    /// choose one size for the whole paragraph, reselecting breaks at each
    /// trial size. [Uniform](crate::text::TextFitGrouping::Uniform) fits a
    /// single occurrence locally. For [repeated groups](Self::repeat_groups),
    /// reflow each eligible paragraph on its own parts at the common size.
    ///
    /// With [ellipsis](crate::text::TextOverflow::ellipsis),
    /// try complete text at permitted sizes before reflowing shortened
    /// views from the starting part. [PreferredSizeFirst](crate::text::TextFitPriority::PreferredSizeFirst)
    /// tries shortening at the preferred permitted size before shrinking.
    /// With Uniform fitting, this exception applies at the member's
    /// preference clamped to the common interval. Reflow from the original
    /// text at each common size, even after a local abbreviation.
    /// A view can use fewer or more parts. An empty marker must leave
    /// nonempty text. Both line caps apply to complete and shortened text:
    /// [ellipsis](crate::text::TextEllipsis::max_lines) defaults to one
    /// line; set `max_lines(None)` to remove that cap. Zero admits no line.
    ///
    /// If all permitted displays fail, [Hide](crate::text::TextOverflow::hide)
    /// omits the entire paragraph and its gaps.
    /// [Clip](crate::text::TextOverflow::clip) starts again with the original
    /// text at the minimum permitted size. A locally clipped member still
    /// participates in Uniform fitting and uses the common minimum.
    /// A part too short for the first legal
    /// span takes that span; the last part allowed by the route or line
    /// caps takes all remaining text. Only overlong lines are clipped,
    /// each to its own travel window. Advances stay complete.
    /// A missing first part or an invalid guide still fails.
    ///
    /// Apply alignment, station, offset and upright separately per line.
    /// [`Self::reverse`] reverses travel within each part, never part order.
    /// Mandatory breaks and separate wrapping instructions are unsupported.
    pub fn continue_parts(mut self, enabled: bool) -> Self {
        self.guide.continue_parts = enabled;
        self
    }

    /// Measure only continuous portions of the centerline inside the panel.
    /// This precedes part selection, reversal and normal offset. By default
    /// measure the full projectable part and clip ink only after placement.
    pub fn visible_only(mut self, visible: bool) -> Self {
        self.guide.visible_only = visible;
        self
    }

    /// Reverse travel before applying the offset, preserving source order.
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.guide.reverse = reverse;
        self
    }

    /// Shift the baseline towards the left of travel in CSS pixels.
    pub fn normal_offset(mut self, distance: f64) -> Result<Self> {
        if !distance.is_finite() {
            return Err(Error::Data("pathtext normal_offset must be finite".into()));
        }
        self.guide.normal_offset = distance;
        Ok(self)
    }

    /// Flip reading direction for a leftward tangent without changing sides.
    pub fn upright(mut self, upright: bool) -> Self {
        self.guide.upright = upright;
        self
    }

    /// Continuously map the selected glyph outlines and rules along the
    /// offset baseline. Disabled by default. Supports lines, quadratic
    /// and cubic Béziers, and arcs under regular projections, including
    /// nonlinear scales and nonuniform affine transforms. Ink overhanging
    /// an open end continues along its tangent. Terminal overflow clipping
    /// keeps the complete pen and cuts each fill to the line's travel
    /// window before bending. Vector FormulaBox graphics support solid
    /// SVG fills and strokes, clips and opacity groups. For bitmaps,
    /// gradients or other unsupported effects, use rigid placement.
    /// A straight guide retains the original image. Undefined or folded
    /// normals are unsupported.
    /// For curved outlines use outlined SVG or PNG rather than selectable SVG.
    pub fn bend(mut self, bend: bool) -> Self {
        self.guide.bend = bend;
        self
    }
}

impl From<PathText> for Element {
    fn from(value: PathText) -> Self {
        let mut element = Self::new(ElementKind::PathText {
            text: value.text,
            guide: Box::new(value.guide),
        })
        .range_effect(GuideRangeEffect::Exclude);
        element.transform = value.transform;
        element
    }
}

impl From<PathText> for ElementSnapshot {
    fn from(value: PathText) -> Self {
        Element::from(value).into()
    }
}
