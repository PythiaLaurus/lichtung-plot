//! Typed supplemental geometry for numeric charts.

use crate::coordinates::NumericCoordinate;
mod points;
mod scale_bar;
pub(crate) use points::{PointRoute, SupplementalLayer};
pub use scale_bar::ScaleBarOptions;

use crate::{elements::ViewTarget, Error};

use crate::style::LinePattern;
use crate::{CategoryValues, Color, NumericValues};

/// Closed visual style for a numeric guide line.
///
/// The pattern is selected through [`LinePattern`]; arbitrary backend dash
/// strings are not accepted.
///
/// ```
/// use lichtung_plot::{Color, elements::GuideStyle, style::LinePattern};
/// let guide = GuideStyle::new(Color::rgba(20, 80, 140, 128.0 / 255.0)?, 1.5, LinePattern::Solid)?
///     .pattern(LinePattern::Dashed)?;
/// assert_eq!(guide.get_color().get_alpha(), 128.0 / 255.0);
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// Exact paint is typed; RGB tuples are not style inputs:
/// ```compile_fail
/// use lichtung_plot::{elements::GuideStyle, style::LinePattern};
/// let _ = GuideStyle::new((20, 80, 140), 1.5, LinePattern::Solid);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct GuideStyle {
    color: Color,
    width: f32,
    pattern: LinePattern,
}

impl GuideStyle {
    /// Construct a guide style with a complete RGBA paint, positive width, and
    /// closed line pattern.
    ///
    /// # Errors
    ///
    /// Returns an error when `width` is not finite and strictly positive.
    pub fn new(color: Color, width: f32, pattern: LinePattern) -> Result<Self, Error> {
        validate_guide_width(width)?;
        Ok(Self {
            color,
            width,
            pattern,
        })
    }

    /// Inspect the complete exact guide paint.
    pub const fn get_color(&self) -> Color {
        self.color
    }

    /// Inspect the positive guide width in CSS pixels.
    pub const fn get_width(&self) -> f32 {
        self.width
    }

    /// Inspect the line pattern.
    pub fn get_pattern(&self) -> LinePattern {
        self.pattern.clone()
    }

    /// Replace the complete exact guide paint.
    pub fn color(self, color: Color) -> Result<Self, Error> {
        Self::new(color, self.width, self.pattern)
    }

    /// Replace the positive guide width in CSS pixels.
    pub fn width(self, width: f32) -> Result<Self, Error> {
        Self::new(self.color, width, self.pattern)
    }

    /// Replace the closed guide pattern.
    pub fn pattern(self, pattern: LinePattern) -> Result<Self, Error> {
        Self::new(self.color, self.width, pattern)
    }
}

pub(crate) fn validate_guide_width(width: f32) -> Result<(), Error> {
    if !width.is_finite() || width <= 0.0 {
        return Err(Error::Data(
            format!("guide width must be finite and strictly positive; got {width}").into(),
        ));
    }
    Ok(())
}

/// Coordinate space in which an infinite reference line extends straight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineSpace {
    /// Straight in raw scientific units `P + t * D`, then projected (may curve on nonlinear scales).
    Data,
    /// Straight in transformed scale / projected plane coordinates (default for two-point lines).
    Projected,
}

/// Second operand defining an infinite reference line through an anchor point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InfiniteLineSpec {
    /// Passes through a second distinct finite point `(x2, y2)`.
    Through((f64, f64)),
    /// Passes through the anchor with finite slope `dy / dx`.
    Slope(f64),
    /// Passes through the anchor along non-zero finite direction vector `(dx, dy)`.
    Direction((f64, f64)),
}

impl From<(f64, f64)> for InfiniteLineSpec {
    fn from(point: (f64, f64)) -> Self {
        Self::Through(point)
    }
}

impl From<f64> for InfiniteLineSpec {
    fn from(slope: f64) -> Self {
        Self::Slope(slope)
    }
}

/// Whether finite guide anchor coordinates participate in automatic axis range calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum GuideRangeEffect {
    /// Never expand the automatic scientific window (default).
    #[default]
    Exclude,
    /// Include explicitly authored finite anchors (never infinity or clipped intersections).
    Include,
}

/// The scientific geometry of a supplemental reference line or shaded band.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum GuideGeometry {
    /// A physical x difference at a panel corner. See [`GuideSpec::get_scale_bar_unit`].
    ScaleBar {
        /// Original positive length in the captured reference.
        length: f64,
        /// Corner at which to evaluate the local scale.
        anchor: crate::coordinates::DataAreaCorner,
    },
    /// A horizontal line across the resolved panel range.
    Horizontal {
        /// Authored numeric y coordinate.
        y: f64,
    },
    /// A vertical line across the resolved panel range.
    Vertical {
        /// Authored numeric x coordinate.
        x: f64,
    },
    /// A finite segment in scientific coordinates.
    Segment {
        /// First endpoint.
        start: (f64, f64),
        /// Second endpoint.
        end: (f64, f64),
    },
    /// An unbounded reference line clipped dynamically against the resolved window and breaks.
    Infinite {
        /// Finite anchor point `(x, y)`.
        anchor: (f64, f64),
        /// Second point, slope, or direction vector.
        definition: InfiniteLineSpec,
        /// Explicit extension space; `None` selects `Projected` for two-point lines and
        /// linear axes, and errors on ambiguous bare slope under nonlinear scales.
        space: Option<LineSpace>,
    },
    /// Shaded vertical band spanning `[lower, upper]` in x across the full y window.
    XBand {
        /// Lower x coordinate (`lower < upper`).
        lower: f64,
        /// Upper x coordinate.
        upper: f64,
    },
    /// Shaded horizontal band spanning `[lower, upper]` in y across the full x window.
    YBand {
        /// Lower y coordinate (`lower < upper`).
        lower: f64,
        /// Upper y coordinate.
        upper: f64,
    },
}

/// An authored numeric guide, independent of its owner's effective theme.
///
/// Bare data coordinates take the fixed target of each axis at installation,
/// or the unique source unit when no fixed target exists. A
/// [`crate::units::Quantity`] supplies its own reference. Changing the target
/// later converts the guide without moving the original physical position.
///
/// By default (`GuideRangeEffect::Exclude`), geometry never expands the scientific
/// window. Finite off-window portions are clipped without error; omitted visual fields
/// resolve at preparation against the effective theme's estimate-reference stroke.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideSpec {
    pub(crate) geometry: GuideGeometry,
    pub(crate) references: crate::elements::measurements::Coordinates,
    pub(crate) scale_bar_unit: Option<crate::units::Unit>,
    color: Option<Color>,
    width: Option<f32>,
    pattern: Option<LinePattern>,
    fill: Option<Color>,
    alpha: Option<f64>,
    range_effect: GuideRangeEffect,
    target: Option<ViewTarget>,
}

impl GuideSpec {
    pub(crate) fn default_transform(&self) -> crate::coordinates::Transform2D {
        use crate::coordinates::Transform2D;
        match self.geometry {
            GuideGeometry::Horizontal { .. } | GuideGeometry::YBand { .. } => {
                Transform2D::blend(Transform2D::panel(), Transform2D::data())
            }
            GuideGeometry::Vertical { .. }
            | GuideGeometry::XBand { .. }
            | GuideGeometry::ScaleBar { .. } => {
                Transform2D::blend(Transform2D::data(), Transform2D::panel())
            }
            _ => Ok(Transform2D::data()),
        }
        .expect("data and panel axes are separable")
    }

    pub(crate) fn transpose_axes(&mut self) -> crate::Result<()> {
        use GuideGeometry as G;
        self.references.transpose();
        let swap = |(x, y)| (y, x);
        self.geometry = match self.geometry {
            G::ScaleBar { .. } => {
                return Err(Error::Data(
                    "scale_bar measures x; transpose the axes before adding it".into(),
                ))
            }
            G::Horizontal { y } => G::Vertical { x: y },
            G::Vertical { x } => G::Horizontal { y: x },
            G::XBand { lower, upper } => G::YBand { lower, upper },
            G::YBand { lower, upper } => G::XBand { lower, upper },
            G::Segment { start, end } => G::Segment {
                start: swap(start),
                end: swap(end),
            },
            G::Infinite {
                anchor,
                definition,
                space,
            } => G::Infinite {
                anchor: swap(anchor),
                definition: match definition {
                    InfiniteLineSpec::Through(point) => InfiniteLineSpec::Through(swap(point)),
                    InfiniteLineSpec::Direction(vector) => {
                        InfiniteLineSpec::Direction(swap(vector))
                    }
                    InfiniteLineSpec::Slope(slope) => InfiniteLineSpec::Direction((slope, 1.)),
                },
                space,
            },
        };
        Ok(())
    }

    /// A bar needs a scientific x domain but supplies no training coordinates.
    pub(crate) fn uses_axis(&self, horizontal: bool) -> bool {
        self.anchors(horizontal).is_some() || horizontal && self.is_scale_bar()
    }

    pub(crate) fn is_band(&self) -> bool {
        matches!(
            self.geometry,
            GuideGeometry::XBand { .. } | GuideGeometry::YBand { .. }
        )
    }

    /// Only authored finite coordinates can train a domain. The perpendicular
    /// span of a rule or band comes from the panel, never synthetic observations.
    pub(crate) fn anchors(&self, horizontal: bool) -> Option<(f64, f64)> {
        let coord = |point: (f64, f64)| if horizontal { point.0 } else { point.1 };
        match self.geometry {
            GuideGeometry::Horizontal { y } if !horizontal => Some((y, y)),
            GuideGeometry::Vertical { x } if horizontal => Some((x, x)),
            GuideGeometry::XBand { lower, upper } if horizontal => Some((lower, upper)),
            GuideGeometry::YBand { lower, upper } if !horizontal => Some((lower, upper)),
            GuideGeometry::Segment { start, end } => Some((coord(start), coord(end))),
            GuideGeometry::Infinite {
                anchor, definition, ..
            } => {
                let other = match definition {
                    InfiniteLineSpec::Through(other) => other,
                    InfiniteLineSpec::Slope(_) | InfiniteLineSpec::Direction(_) => anchor,
                };
                Some((coord(anchor), coord(other)))
            }
            _ => None,
        }
    }

    fn new(geometry: GuideGeometry) -> Self {
        Self {
            references: crate::elements::measurements::Coordinates::default(),
            geometry,
            scale_bar_unit: None,
            color: None,
            width: None,
            pattern: None,
            fill: None,
            alpha: None,
            range_effect: GuideRangeEffect::Exclude,
            target: None,
        }
    }

    /// Construct a horizontal guide with theme styling.
    #[must_use]
    pub fn horizontal(y: impl Into<NumericCoordinate>) -> Self {
        let NumericCoordinate(y, unit) = y.into();
        let mut spec = Self::new(GuideGeometry::Horizontal { y });
        spec.references.start[1] = unit;
        spec
    }

    /// Construct a vertical guide with theme styling.
    #[must_use]
    pub fn vertical(x: impl Into<NumericCoordinate>) -> Self {
        let NumericCoordinate(x, unit) = x.into();
        let mut spec = Self::new(GuideGeometry::Vertical { x });
        spec.references.start[0] = unit;
        spec
    }

    /// Construct a finite scientific segment with theme styling.
    #[must_use]
    pub fn segment(
        x_start: impl Into<NumericCoordinate>,
        y_start: impl Into<NumericCoordinate>,
        x_end: impl Into<NumericCoordinate>,
        y_end: impl Into<NumericCoordinate>,
    ) -> Self {
        let NumericCoordinate(x_start, xu) = x_start.into();
        let NumericCoordinate(y_start, yu) = y_start.into();
        let NumericCoordinate(x_end, xv) = x_end.into();
        let NumericCoordinate(y_end, yv) = y_end.into();
        let mut spec = Self::new(GuideGeometry::Segment {
            start: (x_start, y_start),
            end: (x_end, y_end),
        });
        spec.references.start = [xu, yu];
        spec.references.end = [xv, yv];
        spec
    }

    /// Construct an infinite reference line through `anchor`, passing through a second point
    /// `(x2, y2)`, with slope `m: f64`, or along [`InfiniteLineSpec::Direction`].
    pub fn line(
        anchor: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
        definition: impl Into<InfiniteLineSpec>,
    ) -> Result<Self, Error> {
        Self::line_with_units(
            (anchor.0.into(), anchor.1.into()),
            definition.into(),
            [None, None],
        )
    }

    /// Construct a reference line through two independently measured positions.
    pub fn line_through(
        anchor: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
        other: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
    ) -> Result<Self, Error> {
        let (NumericCoordinate(x, xu), NumericCoordinate(y, yu)) = (other.0.into(), other.1.into());
        Self::line_with_units(
            (anchor.0.into(), anchor.1.into()),
            InfiniteLineSpec::Through((x, y)),
            [xu, yu],
        )
    }

    fn line_with_units(
        anchor: (NumericCoordinate, NumericCoordinate),
        definition: InfiniteLineSpec,
        end: crate::elements::measurements::Pair,
    ) -> Result<Self, Error> {
        let NumericCoordinate(x, xu) = anchor.0;
        let NumericCoordinate(y, yu) = anchor.1;
        let anchor = (x, y);
        if !anchor.0.is_finite() || !anchor.1.is_finite() {
            return Err(Error::Data(
                format!(
                    "guide line anchor must be finite; got ({}, {})",
                    anchor.0, anchor.1
                )
                .into(),
            ));
        }
        match definition {
            InfiniteLineSpec::Through(other) => {
                if !other.0.is_finite() || !other.1.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "guide line second point must be finite; got ({}, {})",
                            other.0, other.1
                        )
                        .into(),
                    ));
                }
                if xu.is_none() && yu.is_none() && end == [None, None] && other == anchor {
                    return Err(Error::Data("guide line endpoints must be distinct".into()));
                }
            }
            InfiniteLineSpec::Slope(slope) => {
                if !slope.is_finite() {
                    return Err(Error::Data(
                        format!("guide line slope must be finite; got {slope}").into(),
                    ));
                }
            }
            InfiniteLineSpec::Direction((dx, dy)) => {
                if !dx.is_finite() || !dy.is_finite() {
                    return Err(Error::Data(
                        format!("guide line direction must be finite; got ({dx}, {dy})").into(),
                    ));
                }
                if dx == 0.0 && dy == 0.0 {
                    return Err(Error::Data(
                        "guide line direction vector must be non-zero".into(),
                    ));
                }
            }
        }
        let mut spec = Self::new(GuideGeometry::Infinite {
            anchor,
            definition,
            space: None,
        });
        spec.references.start = [xu, yu];
        spec.references.end = end;
        Ok(spec)
    }

    /// Construct an infinite reference line with an explicit non-zero direction vector `(dx, dy)`.
    pub fn line_direction(
        anchor: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
        direction: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
    ) -> Result<Self, Error> {
        let NumericCoordinate(dx, x_unit) = direction.0.into();
        let NumericCoordinate(dy, y_unit) = direction.1.into();
        let mut guide = Self::line(anchor, InfiniteLineSpec::Direction((dx, dy)))?;
        guide.references.end = [x_unit, y_unit];
        Ok(guide)
    }

    /// Construct a shaded vertical band spanning `[lower, upper]` in x.
    pub fn x_band(
        lower: impl Into<NumericCoordinate>,
        upper: impl Into<NumericCoordinate>,
    ) -> Result<Self, Error> {
        let NumericCoordinate(lower, lo) = lower.into();
        let NumericCoordinate(upper, hi) = upper.into();
        if !crate::elements::measurements::ordered(lower, upper, lo.as_ref(), hi.as_ref())? {
            return Err(Error::Data(
                format!("guide x_band requires finite lower < upper; got ({lower}, {upper})")
                    .into(),
            ));
        }
        let mut spec = Self::new(GuideGeometry::XBand { lower, upper });
        spec.references.start[0] = lo;
        spec.references.end[0] = hi;
        Ok(spec)
    }

    /// Construct a shaded horizontal band spanning `[lower, upper]` in y.
    pub fn y_band(
        lower: impl Into<NumericCoordinate>,
        upper: impl Into<NumericCoordinate>,
    ) -> Result<Self, Error> {
        let NumericCoordinate(lower, lo) = lower.into();
        let NumericCoordinate(upper, hi) = upper.into();
        if !crate::elements::measurements::ordered(lower, upper, lo.as_ref(), hi.as_ref())? {
            return Err(Error::Data(
                format!("guide y_band requires finite lower < upper; got ({lower}, {upper})")
                    .into(),
            ));
        }
        let mut spec = Self::new(GuideGeometry::YBand { lower, upper });
        spec.references.start[1] = lo;
        spec.references.end[1] = hi;
        Ok(spec)
    }

    /// Borrow the original scientific geometry.
    pub const fn geometry(&self) -> &GuideGeometry {
        &self.geometry
    }

    /// Set the explicit extension space (`Data` vs `Projected`) for an infinite reference line.
    #[must_use]
    pub fn space(mut self, space: LineSpace) -> Self {
        if let GuideGeometry::Infinite {
            space: ref mut slot,
            ..
        } = self.geometry
        {
            *slot = Some(space);
        }
        self
    }

    /// Control whether finite guide anchors expand automatic axis ranges.
    #[must_use]
    pub const fn range_effect(mut self, effect: GuideRangeEffect) -> Self {
        self.range_effect = effect;
        self
    }

    /// Return the configured range effect.
    #[must_use]
    pub const fn get_range_effect(&self) -> GuideRangeEffect {
        self.range_effect
    }

    /// Override fill paint for a shaded `x_band` or `y_band`.
    #[must_use]
    pub const fn fill(mut self, color: Color) -> Self {
        self.fill = Some(color);
        self
    }

    /// Override opacity (`0.0..=1.0`) for a shaded band or guide stroke.
    pub fn alpha(mut self, alpha: f64) -> Result<Self, Error> {
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            return Err(Error::Data(
                format!("guide alpha must be in 0.0..=1.0; got {alpha}").into(),
            ));
        }
        self.alpha = Some(alpha);
        Ok(self)
    }

    /// Address one facet; use an explicit single cell for a tuple-valued key.
    #[must_use]
    pub fn facet(self, cell: impl Into<crate::layout::FacetCell>) -> Self {
        self.target(ViewTarget::facet(cell))
    }

    /// Address one or more plot panels, or broadcast with [`ViewTarget::each`].
    #[must_use]
    pub fn target(mut self, target: impl Into<ViewTarget>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// The explicit destination, if any.
    #[must_use]
    pub const fn get_target(&self) -> Option<&ViewTarget> {
        self.target.as_ref()
    }

    /// The original key when the guide was addressed with [`Self::facet`].
    #[must_use]
    pub const fn get_facet(&self) -> Option<&crate::layout::FacetCell> {
        match self.get_target() {
            Some(ViewTarget::Facet(cell)) => Some(cell),
            _ => None,
        }
    }

    pub(crate) fn take_target(&mut self) -> Option<ViewTarget> {
        self.target.take()
    }

    pub(crate) fn matches_destination(
        &self,
        source: &crate::builder::PlotDescription,
        facet: Option<&crate::layout::FacetCell>,
    ) -> bool {
        self.get_target()
            .is_none_or(|target| target.matches_annotation(source, facet))
    }

    /// Validate the destination against the current declaration without rendering.
    pub fn validate_target<K: crate::kind::Marker>(
        &self,
        host: &crate::Plot<K>,
    ) -> crate::Result<()> {
        crate::elements::overlay::validate_annotation_target(
            host.description(),
            self.get_target(),
            None,
            "guide",
        )
    }

    /// The explicitly supplied band fill color, if any.
    #[must_use]
    pub const fn get_fill(&self) -> Option<Color> {
        self.fill
    }

    /// The explicitly supplied opacity multiplier, if any.
    #[must_use]
    pub const fn get_alpha(&self) -> Option<f64> {
        self.alpha
    }

    /// Supply all three exact visual overrides.
    #[must_use]
    pub fn style(mut self, style: GuideStyle) -> Self {
        self.color = Some(style.color);
        self.width = Some(style.width);
        self.pattern = Some(style.pattern);
        self
    }

    /// Override only the complete reference paint.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Override only the positive finite CSS stroke width.
    pub fn width(mut self, width: f32) -> Result<Self, Error> {
        validate_guide_width(width)?;
        self.width = Some(width);
        Ok(self)
    }

    /// Override only the line pattern.
    #[must_use]
    pub fn pattern(mut self, pattern: LinePattern) -> Self {
        self.pattern = Some(pattern);
        self
    }

    /// The explicitly supplied paint, if any.
    pub const fn get_color(&self) -> Option<Color> {
        self.color
    }

    /// The explicitly supplied width, if any.
    pub const fn get_width(&self) -> Option<f32> {
        self.width
    }

    /// The explicitly supplied pattern, if any.
    pub fn get_pattern(&self) -> Option<LinePattern> {
        self.pattern.clone()
    }

    pub(crate) fn replace_visual(
        &mut self,
        color: Option<Color>,
        width: Option<f32>,
        pattern: Option<LinePattern>,
        fill: Option<Color>,
        alpha: Option<f64>,
    ) {
        self.color = color;
        self.width = width;
        self.pattern = pattern;
        self.fill = fill;
        self.alpha = alpha;
    }

    pub(crate) fn line_style(&self, theme: &crate::Theme) -> crate::render::backend::LineStyle {
        let defaults = theme
            .marks
            .get_strokes()
            .get_references()
            .get_estimate_reference();
        crate::render::backend::LineStyle {
            color: self.color.unwrap_or(defaults.get_color()),
            width: self.width.unwrap_or(defaults.get_width()),
            pattern: self.pattern.clone().unwrap_or_else(|| {
                if self.is_scale_bar() {
                    LinePattern::Solid
                } else {
                    defaults.get_pattern()
                }
            }),
        }
    }
}

/// A strict supplemental point layer owned independently from the primary line.
///
/// The aligned x/y values are arbitrary caller-selected coordinates. Optional
/// labels annotate individual points, while an optional legend label identifies
/// the complete layer once.
///
/// ```
/// use lichtung_plot::{Color, NumericValues, Text, Theme, elements::PointLayer, text::TextAlignment};
/// let label = Text::new("Selected coordinates").style(
///     Theme::publication().typography().get_guides().get_legend_label().clone()
/// ).alignment(TextAlignment::End);
/// let layer = PointLayer::new(
///     NumericValues::new("x", [1.0]), NumericValues::new("y", [2.0]),
/// ).alpha(0.5)?.color(Color::rgb(20, 80, 140)).radius(5)?.legend_label(label);
/// assert_eq!(layer.get_alpha(), Some(0.5));
/// assert_eq!(layer.get_color(), Some(Color::rgb(20, 80, 140)));
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
///
/// There is one explicit alpha setter; no second opacity alias:
/// ```compile_fail
/// use lichtung_plot::{NumericValues, elements::PointLayer};
/// let _ = PointLayer::new(
///     NumericValues::new("x", [1.0]), NumericValues::new("y", [2.0]),
/// ).opacity(0.5);
/// ```
#[derive(Debug, Clone)]
pub struct PointLayer {
    pub(crate) route: PointRoute,
    pub(crate) identity: crate::data::InstanceId,
    pub(crate) label_layout: Option<crate::text::TextLayout>,
    pub(crate) x: NumericValues,
    pub(crate) y: NumericValues,
    labels: Option<LayerLabels>,
    pub(crate) legend_label: crate::Text,
    pub(crate) color: Option<Color>,
    pub(crate) radius: Option<u32>,
    pub(crate) alpha: Option<f64>,
}

// Both setters replace this one source. The published literal setter
// defers its strict null/length checks to Line preparation.
#[derive(Debug, Clone)]
enum LayerLabels {
    Literal(CategoryValues),
    Bound(std::sync::Arc<crate::elements::point_labels::BoundLabels>),
}

/// A complete strict point layer positioned at prepared ordinary-bar centers.
///
/// Category and optional series values resolve against the bar cells. Every row
/// creates exactly one point and the layer creates no legend.
///
/// Each explicit Color owns its complete paint, including zero opacity:
/// ```
/// use lichtung_plot::{CategoryValues, Color, NumericValues, elements::BarPointLayer};
/// let layer = BarPointLayer::new(
///     CategoryValues::new("category", ["A"])?,
///     NumericValues::new("value", [2.0]),
/// ).color(Color::rgba(20, 80, 140, 0.0)?).radius(4)?;
/// assert_eq!(layer.get_color().unwrap().get_alpha(), 0.0);
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct BarPointLayer {
    pub(crate) route: PointRoute,
    pub(crate) identity: crate::data::InstanceId,
    category: CategoryValues,
    series: Option<CategoryValues>,
    pub(crate) value: NumericValues,
    pub(crate) color: Option<Color>,
    pub(crate) radius: Option<u32>,
}

impl BarPointLayer {
    /// Construct independent observations at their native category slots.
    /// Omitted paint and radius are resolved from the effective plot theme.
    #[must_use]
    pub fn new(category: CategoryValues, value: NumericValues) -> Self {
        Self {
            route: PointRoute::Local,
            identity: crate::data::InstanceId::new(),
            category,
            series: None,
            value,
            color: None,
            radius: None,
        }
    }

    /// Bind positioned series independently of the main plot's source.
    #[must_use]
    pub fn series(mut self, series: CategoryValues) -> Self {
        self.series = Some(series);
        self
    }

    /// Supply a complete fixed point paint, with its original opacity.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Supply a fixed positive CSS point radius.
    pub fn radius(mut self, radius: u32) -> Result<Self, Error> {
        validate_point_radius("bar-point-layer", radius)?;
        self.radius = Some(radius);
        Ok(self)
    }

    /// Categories resolved against prepared bar categories.
    #[must_use]
    pub const fn category_values(&self) -> &CategoryValues {
        &self.category
    }

    /// Optional series values resolved against prepared bar series.
    #[must_use]
    pub const fn series_values(&self) -> Option<&CategoryValues> {
        self.series.as_ref()
    }

    /// Strict finite numeric point values.
    #[must_use]
    pub const fn values(&self) -> &NumericValues {
        &self.value
    }

    /// The explicit complete paint, or None for theme paint.
    #[must_use]
    pub const fn get_color(&self) -> Option<Color> {
        self.color
    }

    /// The explicit radius, or None for the theme radius.
    #[must_use]
    pub const fn get_radius(&self) -> Option<u32> {
        self.radius
    }

    pub(crate) fn replace_visual(&mut self, color: Option<Color>, radius: Option<u32>) {
        self.color = color;
        self.radius = radius;
    }

    pub(crate) fn point_style(&self, theme: &crate::Theme) -> crate::render::backend::PointStyle {
        let defaults = theme.marks.get_points().get_supplemental();
        let color = self.color.unwrap_or_else(|| {
            crate::theme::color_from_rgb(theme.marks.get_neutral_paints().get_path().as_rgb())
                .with_alpha(defaults.get_fill_alpha())
        });
        crate::render::backend::PointStyle {
            color,
            radius: self.radius.unwrap_or(defaults.get_radius()),
            outline: None,
            shape: crate::style::PointShape::Circle,
        }
    }
}

impl PointLayer {
    /// Replace the complete layout default for this layer's column-backed labels.
    #[must_use]
    pub fn label_text_layout(mut self, layout: crate::text::TextLayout) -> Self {
        self.label_layout = Some(layout);
        self
    }
    /// Construct an owned point layer with owner-theme styling.
    ///
    /// The x/y values may describe raw observations or any other supplemental
    /// coordinates and need not align with the primary line input. They default
    /// to the next theme-coordinated color and the theme's supplemental radius
    /// and alpha (built-ins use radius 4 and alpha 0.8). Nonempty,
    /// aligned, finite values are validated during chart preflight.
    #[must_use]
    pub fn new(x: NumericValues, y: NumericValues) -> Self {
        Self {
            route: PointRoute::Local,
            identity: crate::data::InstanceId::new(),
            x,
            label_layout: None,
            y,
            labels: None,
            legend_label: crate::Text::UNSET,
            color: None,
            radius: None,
            alpha: None,
        }
    }

    /// Replace the automatic mark paint and label paint with complete RGBA.
    /// An independent explicit alpha instruction takes precedence over this alpha.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Override the default point radius.
    ///
    /// # Errors
    ///
    /// Returns an error when `radius` is zero.
    pub fn radius(mut self, radius: u32) -> Result<Self, Error> {
        validate_point_radius("point-layer", radius)?;
        self.radius = Some(radius);
        Ok(self)
    }

    /// Replace mark and label alpha, including transparent and opaque endpoints.
    ///
    /// This replaces alpha after resolving color, regardless of edit order.
    /// Without an exact color, label RGB stays owned by its theme text role.
    pub fn alpha(mut self, alpha: f64) -> Result<Self, Error> {
        self.alpha = Some(crate::alpha::validated_alpha(alpha)?);
        Ok(self)
    }

    /// Inspect the optional caller paint instruction, before theme resolution.
    pub const fn get_color(&self) -> Option<Color> {
        self.color
    }

    /// Inspect the optional caller alpha instruction, before theme resolution.
    pub const fn get_alpha(&self) -> Option<f64> {
        self.alpha
    }

    /// Inspect the optional caller radius instruction, before theme resolution.
    pub const fn get_radius(&self) -> Option<u32> {
        self.radius
    }

    /// Attach one caller-owned annotation label to every point.
    ///
    /// Point labels do not create legend entries. They must align one-to-one
    /// with the layer's x/y coordinates.
    #[must_use]
    pub fn labels(mut self, labels: CategoryValues) -> Self {
        self.labels = Some(LayerLabels::Literal(labels));
        self
    }

    /// Bind optional strings or typed text to this layer's original coordinates.
    /// A missing label leaves its marker intact. This replaces any previous
    /// `labels` or `labels_at` binding without changing the layer legend.
    pub fn labels_at(
        mut self,
        values: impl crate::data::IntoLabelValues,
        options: crate::elements::PointLabels,
    ) -> crate::Result<Self> {
        let labels =
            crate::elements::point_labels::BoundLabels::bind(values, options, self.x.len(), None)?;
        if self.x.len() != self.y.len() {
            return Err(crate::elements::point_labels::label_error(
                Error::Data("line point layer: labels must align one-to-one with x and y".into()),
                None,
                None,
            ));
        }
        self.labels = Some(LayerLabels::Bound(crate::data::source::source_arc(labels)?));
        Ok(self)
    }

    /// Original display options supplied to `labels_at`, if present.
    pub fn get_point_labels(&self) -> Option<&crate::elements::PointLabels> {
        self.bound_labels().map(|labels| &labels.options)
    }

    pub(crate) fn bound_labels(&self) -> Option<&crate::elements::point_labels::BoundLabels> {
        match &self.labels {
            Some(LayerLabels::Bound(labels)) => Some(labels),
            _ => None,
        }
    }

    pub(crate) fn bound_labels_mut(
        &mut self,
    ) -> Option<&mut crate::elements::point_labels::BoundLabels> {
        match &mut self.labels {
            Some(LayerLabels::Bound(labels)) => Some(std::sync::Arc::make_mut(labels)),
            _ => None,
        }
    }

    /// Give the complete layer one legend identity.
    ///
    /// This creates at most one legend entry and does not label individual
    /// points. Identity uses the retained source; style and layout remain display
    /// instructions. Plain replacement retains prior Text instructions. Duplicate
    /// identities require equal complete displayed Text and mark keys.
    #[must_use]
    pub fn legend_label(mut self, label: impl Into<crate::Text>) -> Self {
        self.legend_label
            .replace_from(label.into())
            .expect("public Text always has a source");
        self
    }

    /// Remove only the local legend-label appearance, retaining its identity/layout.
    #[must_use]
    pub fn clear_legend_label_style(mut self) -> Self {
        self.legend_label.edit_clear_style();
        self
    }

    /// Remove only the local legend-label layout, retaining its identity/appearance.
    #[must_use]
    pub fn clear_legend_label_layout(mut self) -> Self {
        self.legend_label.edit_clear_layout();
        self
    }

    pub(crate) const fn x_values(&self) -> &NumericValues {
        &self.x
    }

    pub(crate) const fn y_values(&self) -> &NumericValues {
        &self.y
    }

    pub(crate) const fn literal_labels(&self) -> Option<&CategoryValues> {
        match &self.labels {
            Some(LayerLabels::Literal(values)) => Some(values),
            _ => None,
        }
    }

    pub(crate) const fn legend_content(&self) -> Option<&crate::Text> {
        self.legend_label.provided()
    }

    pub(crate) fn point_style(
        &self,
        automatic_color: (u8, u8, u8),
        defaults: &crate::theme::mark::SupplementalPointTheme,
    ) -> crate::render::backend::PointStyle {
        let color = self.color.unwrap_or_else(|| {
            crate::theme::color_from_rgb(automatic_color).with_alpha(defaults.get_fill_alpha())
        });
        crate::render::backend::PointStyle {
            color: self.alpha.map_or(color, |alpha| color.with_alpha(alpha)),
            radius: self.radius.unwrap_or(defaults.get_radius()),
            outline: None,
            shape: crate::style::PointShape::Circle,
        }
    }

    pub(crate) fn legend_point_style(
        &self,
        automatic_color: (u8, u8, u8),
        defaults: &crate::theme::mark::SupplementalPointTheme,
    ) -> crate::render::backend::PointStyle {
        let automatic = crate::theme::color_from_rgb(automatic_color);
        let color = match (self.color, self.alpha) {
            (Some(color), Some(alpha)) => color.with_alpha(alpha),
            (Some(color), None) => color,
            (None, Some(alpha)) => automatic.with_alpha(alpha),
            (None, None) => automatic,
        };
        crate::render::backend::PointStyle {
            color,
            radius: self.radius.unwrap_or(defaults.get_radius()),
            outline: None,
            shape: crate::style::PointShape::Circle,
        }
    }

    pub(crate) fn label_appearance(
        &self,
        role: &crate::theme::TextTheme,
    ) -> Result<crate::theme::TextTheme, Error> {
        let paint = self.color.unwrap_or(role.get_color());
        role.try_copy()?
            .color(self.alpha.map_or(paint, |alpha| paint.with_alpha(alpha)))
    }
}

pub(crate) fn validate_point_radius(role: &str, radius: u32) -> Result<(), Error> {
    if radius == 0 {
        return Err(Error::Data(
            format!("{role} radius must be greater than zero").into(),
        ));
    }
    Ok(())
}
