//! Placement coordinates in a frozen scene's CSS-pixel frame.

use super::{Insets, LengthUnit, Rect, RectRef};
use crate::coordinates::{AxisRef, DataPosition, IntoDataCoordinate, IntoDataPosition};
use crate::text::TextPosition;
use crate::{
    units::{Quantity, Unit},
    Error, Result,
};

mod sealed {
    use super::ProjectedPosition;
    use crate::coordinates::{DataPosition, IntoDataCoordinate};
    use crate::text::TextPosition;

    use crate::units::Quantity;
    pub trait Sealed {}
    impl Sealed for (Quantity, Quantity) {}
    impl<Y: IntoDataCoordinate> Sealed for (Quantity, Y) {}
    impl<X: IntoDataCoordinate> Sealed for (X, Quantity) {}
    impl Sealed for ProjectedPosition {}
    impl Sealed for &ProjectedPosition {}
    impl Sealed for DataPosition {}
    impl Sealed for &DataPosition {}
    impl<X: IntoDataCoordinate, Y: IntoDataCoordinate> Sealed for (X, Y) {}
    impl Sealed for TextPosition {}
    impl Sealed for &TextPosition {}
}

/// One inspectable projected placement declaration: either a complete 2D
/// scientific [`DataPosition`] or an independently qualified 04 [`TextPosition`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectedPosition {
    /// Complete 2D scientific coordinates on the target panel's primary axes.
    Data(DataPosition),
    /// Independently qualified x and y coordinates mixing scientific data,
    /// panel-area fraction, or frozen base-viewport fraction.
    Text(TextPosition),
}

impl ProjectedPosition {
    /// Borrow the complete scientific [`DataPosition`], if this target is one.
    #[must_use]
    pub const fn as_data(&self) -> Option<&DataPosition> {
        match self {
            Self::Data(position) => Some(position),
            Self::Text(_) => None,
        }
    }

    /// Borrow the mixed 04 [`TextPosition`], if this target is one.
    #[must_use]
    pub const fn as_text(&self) -> Option<&TextPosition> {
        match self {
            Self::Data(_) => None,
            Self::Text(position) => Some(position),
        }
    }
}

fn validate_text_position(position: &TextPosition) -> Result<()> {
    if position.as_corner().is_some() {
        return Err(Error::Data(
            "PlacePoint::project does not accept TextPosition::corner; pass explicit TextPosition::new(x, y) coordinates or use PlacePoint::on(RectRef::plot_area(...), Anchor::...)"
                .into(),
        ));
    }
    Ok(())
}

/// Values convertible into a projected placement declaration ([`ProjectedPosition`]).
///
/// Accepts complete typed scientific positions ([`DataPosition`], references, and
/// typed `(X, Y)` coordinate tuples), 04 [`TextPosition`] values constructed with
/// [`TextPosition::new`], and [`ProjectedPosition`] directly.
pub trait IntoProjectedPosition: sealed::Sealed {
    /// Physical references of the two coordinates, before selecting a panel.
    fn projected_units(&self) -> [Option<&Unit>; 2] {
        [None; 2]
    }
    /// Convert the raw coordinate values into a validated [`ProjectedPosition`].
    fn into_projected_position(self) -> Result<ProjectedPosition>;
}

impl IntoProjectedPosition for ProjectedPosition {
    fn into_projected_position(self) -> Result<ProjectedPosition> {
        if let Self::Text(ref position) = self {
            validate_text_position(position)?;
        }
        Ok(self)
    }
}

impl IntoProjectedPosition for &ProjectedPosition {
    fn into_projected_position(self) -> Result<ProjectedPosition> {
        if let ProjectedPosition::Text(position) = self {
            validate_text_position(position)?;
        }
        Ok(self.clone())
    }
}

impl IntoProjectedPosition for DataPosition {
    fn into_projected_position(self) -> Result<ProjectedPosition> {
        Ok(ProjectedPosition::Data(self))
    }
}

impl IntoProjectedPosition for &DataPosition {
    fn into_projected_position(self) -> Result<ProjectedPosition> {
        Ok(ProjectedPosition::Data(self.clone()))
    }
}

impl<X: IntoDataCoordinate, Y: IntoDataCoordinate> IntoProjectedPosition for (X, Y) {
    fn into_projected_position(self) -> Result<ProjectedPosition> {
        Ok(ProjectedPosition::Data(self.into_data_position()?))
    }
}

impl IntoProjectedPosition for (Quantity, Quantity) {
    fn projected_units(&self) -> [Option<&Unit>; 2] {
        [Some(self.0.unit()), Some(self.1.unit())]
    }

    fn into_projected_position(self) -> Result<ProjectedPosition> {
        (self.0.value(), self.1.value()).into_projected_position()
    }
}

impl<Y: IntoDataCoordinate> IntoProjectedPosition for (Quantity, Y) {
    fn projected_units(&self) -> [Option<&Unit>; 2] {
        [Some(self.0.unit()), None]
    }

    fn into_projected_position(self) -> Result<ProjectedPosition> {
        (self.0.value(), self.1).into_projected_position()
    }
}

impl<X: IntoDataCoordinate> IntoProjectedPosition for (X, Quantity) {
    fn projected_units(&self) -> [Option<&Unit>; 2] {
        [None, Some(self.1.unit())]
    }

    fn into_projected_position(self) -> Result<ProjectedPosition> {
        (self.0, self.1.value()).into_projected_position()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectedPoint {
    pub(crate) position: ProjectedPosition,
    pub(crate) units: [Option<Unit>; 2],
}
impl IntoProjectedPosition for TextPosition {
    fn into_projected_position(self) -> Result<ProjectedPosition> {
        validate_text_position(&self)?;
        Ok(ProjectedPosition::Text(self))
    }
}

impl IntoProjectedPosition for &TextPosition {
    fn into_projected_position(self) -> Result<ProjectedPosition> {
        validate_text_position(self)?;
        Ok(ProjectedPosition::Text(self.clone()))
    }
}

/// A point of an object viewport, measured downwards from its top-left.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Anchor {
    /// Upper left corner.
    #[default]
    TopLeft,
    /// Center of the upper edge.
    Top,
    /// Upper right corner.
    TopRight,
    /// Center of the left edge.
    Left,
    /// Viewport center.
    Center,
    /// Center of the right edge.
    Right,
    /// Lower left corner.
    BottomLeft,
    /// Center of the lower edge.
    Bottom,
    /// Lower right corner.
    BottomRight,
    /// An actual local CSS-pixel point.
    Local(f64, f64),
}

impl Anchor {
    /// Anchor at a finite point in the object's original local coordinates.
    pub fn local(x: f64, y: f64) -> Result<Self> {
        finite_point((x, y))?;
        Ok(Self::Local(x, y))
    }

    pub(crate) fn point(self, rect: Rect) -> Result<(f64, f64)> {
        let fraction = match self {
            Self::TopLeft => (0., 0.),
            Self::Top => (0.5, 0.),
            Self::TopRight => (1., 0.),
            Self::Left => (0., 0.5),
            Self::Center => (0.5, 0.5),
            Self::Right => (1., 0.5),
            Self::BottomLeft => (0., 1.),
            Self::Bottom => (0.5, 1.),
            Self::BottomRight => (1., 1.),
            Self::Local(x, y) => return finite_point((rect.left() + x, rect.top() + y)),
        };
        finite_point((
            rect.left() + rect.width() * fraction.0,
            rect.top() + rect.height() * fraction.1,
        ))
    }
}

impl std::str::FromStr for Anchor {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self> {
        match value {
            "top_left" => Ok(Self::TopLeft),
            "top" | "top_center" => Ok(Self::Top),
            "top_right" => Ok(Self::TopRight),
            "left" | "center_left" => Ok(Self::Left),
            "center" => Ok(Self::Center),
            "right" | "center_right" => Ok(Self::Right),
            "bottom_left" => Ok(Self::BottomLeft),
            "bottom" | "bottom_center" => Ok(Self::Bottom),
            "bottom_right" => Ok(Self::BottomRight),
            _ => Err(Error::Data(
                format!("unknown placement anchor {value:?}").into(),
            )),
        }
    }
}

fn finite_point(point: (f64, f64)) -> Result<(f64, f64)> {
    if point.0.is_finite() && point.1.is_finite() {
        Ok(point)
    } else {
        Err(Error::Data("placement coordinates must be finite".into()))
    }
}

/// One finite CSS-pixel coordinate or fractional coordinate of an actual layout rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct RectAxisPosition {
    pub(super) source: AxisPosition,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum AxisPosition {
    Fixed(f64),
    Rect {
        reference: RectRef,
        axis: AxisRef,
        fraction: f64,
    },
}

impl RectAxisPosition {
    pub(crate) fn visit_panel_paths(&self, visit: &mut impl FnMut(&super::PanelPath)) {
        if let AxisPosition::Rect { reference, .. } = &self.source {
            reference.visit_panel_paths(visit);
        }
    }
    pub(crate) fn visit_rect_refs(&self, visit: &mut impl FnMut(&super::RectRef)) {
        if let AxisPosition::Rect { reference, .. } = &self.source {
            visit(reference);
        }
    }
    pub(super) fn new(reference: RectRef, axis: AxisRef, fraction: f64) -> Result<Self> {
        finite_point((fraction, 0.))?;
        Ok(Self {
            source: AxisPosition::Rect {
                reference,
                axis,
                fraction,
            },
        })
    }

    fn fixed(value: f64) -> Result<Self> {
        finite_point((value, 0.))?;
        Ok(Self {
            source: AxisPosition::Fixed(value),
        })
    }

    fn resolve(&self, rect: &impl Fn(&RectRef) -> Result<Rect>, fixed_origin: f64) -> Result<f64> {
        match &self.source {
            AxisPosition::Fixed(value) => Ok(*value + fixed_origin),
            AxisPosition::Rect {
                reference,
                axis,
                fraction,
            } => {
                let bounds = rect(reference)?;
                Ok(match axis {
                    AxisRef::X => bounds.left() + bounds.width() * fraction,
                    AxisRef::Y => bounds.top() + bounds.height() * fraction,
                    AxisRef::Secondary { side, .. } if side.is_horizontal() => {
                        bounds.left() + bounds.width() * fraction
                    }
                    AxisRef::Secondary { .. } | AxisRef::Floating(_) => {
                        bounds.top() + bounds.height() * fraction
                    }
                })
            }
        }
    }
}

impl TryFrom<f64> for RectAxisPosition {
    type Error = Error;

    fn try_from(value: f64) -> Result<Self> {
        Self::fixed(value)
    }
}

/// A CSS point or a point resolved from the actual frozen layout.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacePoint {
    pub(super) target: PointTarget,
    pub(super) offset: (f64, f64),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum PointTarget {
    Absolute((f64, f64)),
    On(RectRef, Anchor),
    Axes(RectAxisPosition, RectAxisPosition),
    Project {
        point: ProjectedPoint,
        panel: Option<super::PanelPath>,
        x_axis: Option<AxisRef>,
        y_axis: Option<AxisRef>,
    },
}

fn projected_needs_panel(point: &ProjectedPosition) -> bool {
    match point {
        ProjectedPosition::Data(_) => true,
        ProjectedPosition::Text(position) => {
            let crate::text::position::Position::Coordinates(x, y) = &position.0 else {
                return true;
            };
            !matches!(
                (&x.0, &y.0),
                (
                    crate::text::position::Coordinate::Figure(_),
                    crate::text::position::Coordinate::Figure(_)
                )
            )
        }
    }
}

impl PlacePoint {
    /// Absolute CSS-pixel coordinates in the chain's original frame.
    pub fn xy(x: f64, y: f64) -> Result<Self> {
        Ok(Self {
            target: PointTarget::Absolute(finite_point((x, y))?),
            offset: (0., 0.),
        })
    }

    /// Anchor on an actual layout rectangle.
    pub fn on(reference: RectRef, anchor: Anchor) -> Self {
        Self {
            target: PointTarget::On(reference, anchor),
            offset: (0., 0.),
        }
    }

    /// Combine a horizontal coordinate and a vertical coordinate, each from an
    /// actual layout rectangle or a finite CSS-pixel coordinate.
    pub fn axes(
        x: impl TryInto<RectAxisPosition, Error: Into<Error>>,
        y: impl TryInto<RectAxisPosition, Error: Into<Error>>,
    ) -> Result<Self> {
        let x = x.try_into().map_err(Into::into)?;
        let y = y.try_into().map_err(Into::into)?;
        let x_wrong = matches!(
            &x.source,
            AxisPosition::Rect { axis, .. } if *axis != AxisRef::X
        );
        let y_wrong = matches!(
            &y.source,
            AxisPosition::Rect { axis, .. } if *axis != AxisRef::Y
        );
        if x_wrong || y_wrong {
            return Err(Error::Data(
                "placement axes requires an x and a y coordinate in that order".into(),
            ));
        }
        if let (AxisPosition::Fixed(x), AxisPosition::Fixed(y)) = (&x.source, &y.source) {
            return Self::xy(*x, *y);
        }
        Ok(Self {
            target: PointTarget::Axes(x, y),
            offset: (0., 0.),
        })
    }

    /// Place at a typed scientific data coordinate or independently qualified 04
    /// [`TextPosition`] projected against the target frozen base. Either
    /// member of a coordinate pair may be a [`Quantity`].
    pub fn project(point: impl IntoProjectedPosition) -> Result<Self> {
        Ok(Self {
            target: PointTarget::Project {
                point: ProjectedPoint {
                    units: point.projected_units().map(Option::<&Unit>::cloned),
                    position: point.into_projected_position()?,
                },
                panel: None,
                x_axis: None,
                y_axis: None,
            },
            offset: (0., 0.),
        })
    }

    /// Select the target [`super::PanelPath`] for a [`PlacePoint::project`] anchor.
    pub fn panel(mut self, panel: super::PanelPath) -> Result<Self> {
        match &mut self.target {
            PointTarget::Project { panel: slot, .. } => {
                *slot = Some(panel);
                Ok(self)
            }
            _ => Err(Error::Data(
                "PlacePoint::panel is only valid on PlacePoint::project".into(),
            )),
        }
    }

    /// Select the horizontal scientific axis for a [`PlacePoint::project`] anchor.
    ///
    /// Accepts the primary `x` axis or a horizontal secondary axis (`bottom` or
    /// `top`). Floating and vertical axes are rejected statically.
    pub fn x_axis(self, axis: AxisRef) -> Result<Self> {
        self.select_projected_axis(axis, true)
    }

    /// Select the vertical scientific axis for a [`PlacePoint::project`] anchor.
    ///
    /// Accepts the primary `y` axis or a vertical secondary axis (`left` or
    /// `right`). Floating and horizontal axes are rejected statically.
    pub fn y_axis(self, axis: AxisRef) -> Result<Self> {
        self.select_projected_axis(axis, false)
    }

    fn select_projected_axis(mut self, axis: AxisRef, horizontal: bool) -> Result<Self> {
        let name = if horizontal { "x_axis" } else { "y_axis" };
        let PointTarget::Project {
            point,
            x_axis,
            y_axis,
            ..
        } = &mut self.target
        else {
            return Err(Error::Data(
                format!("PlacePoint::{name} is only valid on PlacePoint::project").into(),
            ));
        };
        if let ProjectedPosition::Text(position) = &point.position {
            let crate::text::position::Position::Coordinates(x, y) = &position.0 else {
                return Err(Error::Data(
                    "PlacePoint::project does not accept TextPosition::corner".into(),
                ));
            };
            let coordinate = if horizontal { x } else { y };
            if !matches!(&coordinate.0, crate::text::position::Coordinate::Data(_)) {
                return Err(Error::Data(
                    format!(
                        "PlacePoint::{name} cannot select a scientific axis for a panel or figure fraction component"
                    )
                    .into(),
                ));
            }
        }
        let slot = if horizontal { x_axis } else { y_axis };
        match &axis {
            AxisRef::Floating(_) => {
                return Err(Error::Data(
                    format!("PlacePoint::{name} requires a scientific axis, not a floating axis")
                        .into(),
                ));
            }
            AxisRef::X if !horizontal => {
                return Err(Error::Data(
                    format!(
                        "PlacePoint::{name} axis has the wrong orientation; expected a vertical scientific axis"
                    )
                    .into(),
                ));
            }
            AxisRef::Y if horizontal => {
                return Err(Error::Data(
                    format!(
                        "PlacePoint::{name} axis has the wrong orientation; expected a horizontal scientific axis"
                    )
                    .into(),
                ));
            }
            AxisRef::Secondary { side, .. } if side.is_horizontal() != horizontal => {
                return Err(Error::Data(
                    format!(
                        "PlacePoint::{name} secondary axis has the wrong orientation; expected a {} secondary axis",
                        if horizontal { "horizontal" } else { "vertical" }
                    )
                    .into(),
                ));
            }
            AxisRef::X | AxisRef::Y | AxisRef::Secondary { .. } => {}
        }
        *slot = Some(axis);
        Ok(self)
    }

    /// Inspect the explicit horizontal scientific axis selection, if any.
    #[must_use]
    pub fn get_x_axis(&self) -> Option<&AxisRef> {
        match &self.target {
            PointTarget::Project { x_axis, .. } => x_axis.as_ref(),
            _ => None,
        }
    }

    /// Inspect the explicit vertical scientific axis selection, if any.
    #[must_use]
    pub fn get_y_axis(&self) -> Option<&AxisRef> {
        match &self.target {
            PointTarget::Project { y_axis, .. } => y_axis.as_ref(),
            _ => None,
        }
    }

    /// Inspect the projected target coordinates and optional panel path, if any.
    #[must_use]
    pub fn projected_target(&self) -> Option<(&ProjectedPosition, Option<&super::PanelPath>)> {
        match &self.target {
            PointTarget::Project { point, panel, .. } => Some((&point.position, panel.as_ref())),
            _ => None,
        }
    }

    /// Physical references of projected x and y. An unqualified coordinate
    /// uses the selected frozen axis's own representation.
    #[must_use]
    pub fn projected_units(&self) -> [Option<&Unit>; 2] {
        match &self.target {
            PointTarget::Project { point, .. } => point.units.each_ref().map(Option::as_ref),
            _ => [None; 2],
        }
    }

    /// Inspect accumulated CSS-pixel offset.
    #[must_use]
    pub const fn get_offset(&self) -> (f64, f64) {
        self.offset
    }

    /// Add an explicit CSS-pixel displacement.
    pub fn offset(mut self, dx: f64, dy: f64) -> Result<Self> {
        self.offset = finite_point((self.offset.0 + dx, self.offset.1 + dy))?;
        Ok(self)
    }

    /// Visit every panel path referenced by this point's explicit layout selectors.
    /// Returns true when the point uses the declaring Canvas's unique scientific projection implicitly.
    pub(crate) fn visit_panel_paths(&self, visit: &mut impl FnMut(&super::PanelPath)) -> bool {
        match &self.target {
            PointTarget::Absolute(_) => false,
            PointTarget::On(reference, _) => {
                reference.visit_panel_paths(visit);
                false
            }
            PointTarget::Axes(x, y) => {
                x.visit_panel_paths(visit);
                y.visit_panel_paths(visit);
                false
            }
            PointTarget::Project { point, panel, .. } => {
                if let Some(path) = panel {
                    visit(path);
                    false
                } else {
                    projected_needs_panel(&point.position)
                }
            }
        }
    }

    pub(crate) fn visit_rect_refs(&self, visit: &mut impl FnMut(&super::RectRef)) {
        match &self.target {
            PointTarget::On(reference, _) => visit(reference),
            PointTarget::Axes(x, y) => {
                x.visit_rect_refs(visit);
                y.visit_rect_refs(visit);
            }
            PointTarget::Absolute(_) | PointTarget::Project { .. } => {}
        }
    }

    pub(crate) fn resolve(
        &self,
        rect: &impl Fn(&RectRef) -> Result<Rect>,
        project: &impl Fn(
            &ProjectedPoint,
            Option<&super::PanelPath>,
            Option<&AxisRef>,
            Option<&AxisRef>,
        ) -> Result<(f64, f64)>,
        fixed_origin: (f64, f64),
    ) -> Result<(f64, f64)> {
        let point = match &self.target {
            PointTarget::Absolute(point) => (point.0 + fixed_origin.0, point.1 + fixed_origin.1),
            PointTarget::On(reference, anchor) => anchor.point(rect(reference)?)?,
            PointTarget::Axes(x, y) => (
                x.resolve(rect, fixed_origin.0)?,
                y.resolve(rect, fixed_origin.1)?,
            ),
            PointTarget::Project {
                point,
                panel,
                x_axis,
                y_axis,
            } => project(point, panel.as_ref(), x_axis.as_ref(), y_axis.as_ref())?,
        };
        finite_point((point.0 + self.offset.0, point.1 + self.offset.1))
    }
}

impl TryFrom<(f64, f64)> for PlacePoint {
    type Error = Error;
    fn try_from((x, y): (f64, f64)) -> Result<Self> {
        Self::xy(x, y)
    }
}

/// A placement frame specified directly or by real layout geometry.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct BoxTarget {
    pub(super) target: RectTarget,
    pub(super) inset: Insets,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum RectTarget {
    Absolute(Rect),
    Reference(RectRef),
    Corners(Box<(PlacePoint, PlacePoint)>),
}

impl BoxTarget {
    pub(crate) fn visit_rect_refs(&self, visit: &mut impl FnMut(&super::RectRef)) {
        match &self.target {
            RectTarget::Reference(reference) => visit(reference),
            RectTarget::Corners(points) => {
                points.0.visit_rect_refs(visit);
                points.1.visit_rect_refs(visit);
            }
            RectTarget::Absolute(_) => {}
        }
    }
    /// Visit every panel path referenced by this box target and its corner points.
    /// Returns true when any corner uses the declaring Canvas's unique scientific projection implicitly.
    pub(crate) fn visit_panel_paths(&self, visit: &mut impl FnMut(&super::PanelPath)) -> bool {
        match &self.target {
            RectTarget::Absolute(_) => false,
            RectTarget::Reference(reference) => {
                reference.visit_panel_paths(visit);
                false
            }
            RectTarget::Corners(points) => {
                let implicit = points.0.visit_panel_paths(visit);
                points.1.visit_panel_paths(visit) || implicit
            }
        }
    }
    /// The positive rectangle between two actual points.
    pub fn corners(top_left: PlacePoint, bottom_right: PlacePoint) -> Self {
        Self {
            target: RectTarget::Corners(Box::new((top_left, bottom_right))),
            inset: Insets::zero(),
        }
    }

    /// Inset the actual target by four absolute CSS-pixel lengths.
    pub fn inset(mut self, insets: Insets) -> Self {
        self.inset = insets;
        self
    }

    pub(crate) fn resolve(
        &self,
        rect: &impl Fn(&RectRef) -> Result<Rect>,
        project: &impl Fn(
            &ProjectedPoint,
            Option<&super::PanelPath>,
            Option<&AxisRef>,
            Option<&AxisRef>,
        ) -> Result<(f64, f64)>,
        fixed_origin: (f64, f64),
    ) -> Result<Rect> {
        let bounds = match &self.target {
            RectTarget::Absolute(rect) => Rect::new(
                rect.left() + fixed_origin.0,
                rect.top() + fixed_origin.1,
                rect.width(),
                rect.height(),
            )?,
            RectTarget::Reference(reference) => rect(reference)?,
            RectTarget::Corners(points) => {
                let (first, second) = points.as_ref();
                let (left, top) = first.resolve(rect, project, fixed_origin)?;
                let (right, bottom) = second.resolve(rect, project, fixed_origin)?;
                Rect::new(left, top, right - left, bottom - top)?
            }
        };
        let px = |length: &super::Length| {
            let value = length.value().as_f64();
            if length.unit() == LengthUnit::Px || value == 0. {
                Ok(value)
            } else {
                Err(Error::Data(
                    "placement box insets require CSS-pixel lengths".into(),
                ))
            }
        };
        let left = px(self.inset.get_left())?;
        let top = px(self.inset.get_top())?;
        let right = px(self.inset.get_right())?;
        let bottom = px(self.inset.get_bottom())?;
        let result = Rect::new(
            bounds.left() + left,
            bounds.top() + top,
            bounds.width() - left - right,
            bounds.height() - top - bottom,
        )?;
        if result.width() == 0. || result.height() == 0. {
            return Err(Error::Data(
                "placement box must have positive width and height".into(),
            ));
        }
        Ok(result)
    }

    pub(crate) fn has_inset(&self) -> bool {
        self.inset != Insets::zero()
    }

    // Insets affect geometry, not the address that must be validated.
    pub(crate) fn reservation_slot(&self) -> Option<(&super::PanelPath, usize, usize)> {
        match &self.target {
            RectTarget::Reference(reference) => reference.reservation_slot(),
            _ => None,
        }
    }

    pub(crate) fn set_slot_owner(&mut self, owner: super::PanelPath) -> Result<()> {
        match &mut self.target {
            RectTarget::Reference(reference) => reference.set_slot_owner(owner),
            _ => Err(Error::Data(
                "Placement::slot_owner is only valid on a reserved-slot placement".into(),
            )),
        }
    }
}

impl From<Rect> for BoxTarget {
    fn from(rect: Rect) -> Self {
        Self {
            target: RectTarget::Absolute(rect),
            inset: Insets::zero(),
        }
    }
}
impl From<RectRef> for BoxTarget {
    fn from(reference: RectRef) -> Self {
        Self {
            target: RectTarget::Reference(reference),
            inset: Insets::zero(),
        }
    }
}
impl TryFrom<(f64, f64, f64, f64)> for BoxTarget {
    type Error = Error;
    fn try_from((left, top, width, height): (f64, f64, f64, f64)) -> Result<Self> {
        Ok(Rect::new(left, top, width, height)?.into())
    }
}
