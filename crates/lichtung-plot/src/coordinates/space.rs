//! Mixed coordinate transforms (`Transform2D`, `Affine2D`) and visual path
//! clipping (`DataClip`) for native elements and layers (`04` / `B04`).

pub(crate) mod curve;
pub(crate) mod secondary;
use crate::coordinates::AxisRef;
use crate::elements::path::{canon_bits, check_finite_pair, Geometry2D};
use crate::layout::Projection;
use crate::{Error, Result};

/// A finite 2D affine matrix `[a, b, c, d, tx, ty]` mapping
/// `(x, y) -> (a*x + c*y + tx, b*x + d*y + ty)`.
#[derive(Debug, Clone, Copy)]
pub struct Affine2D {
    coeffs: [f64; 6],
}

impl Default for Affine2D {
    fn default() -> Self {
        Self::identity()
    }
}

impl PartialEq for Affine2D {
    fn eq(&self, other: &Self) -> bool {
        self.coeffs
            .iter()
            .zip(&other.coeffs)
            .all(|(a, b)| canon_bits(*a) == canon_bits(*b))
    }
}
impl Eq for Affine2D {}

impl Affine2D {
    /// Identity transform.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            coeffs: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }
    }

    /// Construct from explicit finite matrix coefficients `[a, b, c, d, tx, ty]`.
    pub fn matrix(a: f64, b: f64, c: f64, d: f64, tx: f64, ty: f64) -> Result<Self> {
        let coeffs = [a, b, c, d, tx, ty];
        if coeffs.iter().all(|v| v.is_finite()) {
            Ok(Self { coeffs })
        } else {
            Err(Error::Data(
                "Affine2D matrix coefficients must all be finite".into(),
            ))
        }
    }

    /// Pure translation `(dx, dy)`.
    pub fn translate(dx: f64, dy: f64) -> Result<Self> {
        let (dx, dy) = check_finite_pair((dx, dy), "Affine2D translate")?;
        Ok(Self {
            coeffs: [1.0, 0.0, 0.0, 1.0, dx, dy],
        })
    }

    /// Scale `(sx, sy)` about the origin.
    pub fn scale(sx: f64, sy: f64) -> Result<Self> {
        let (sx, sy) = check_finite_pair((sx, sy), "Affine2D scale")?;
        Ok(Self {
            coeffs: [sx, 0.0, 0.0, sy, 0.0, 0.0],
        })
    }

    /// Rotation in degrees.
    pub fn rotate_degrees(degrees: f64) -> Result<Self> {
        if !degrees.is_finite() {
            return Err(Error::Data("Affine2D rotation angle must be finite".into()));
        }
        Self::rotate_radians(degrees.to_radians())
    }

    /// Rotation in radians.
    pub fn rotate_radians(radians: f64) -> Result<Self> {
        if !radians.is_finite() {
            return Err(Error::Data("Affine2D rotation angle must be finite".into()));
        }
        let (s, c) = radians.sin_cos();
        Ok(Self {
            coeffs: [c, s, -s, c, 0.0, 0.0],
        })
    }

    /// Shear/skew by `(x_deg, y_deg)` (in degrees converted via `tan`).
    pub fn skew_degrees(x_deg: f64, y_deg: f64) -> Result<Self> {
        let (ax, ay) = check_finite_pair((x_deg, y_deg), "Affine2D skew")?;
        let shear_x = ax.to_radians().tan();
        let shear_y = ay.to_radians().tan();
        Self::matrix(1.0, shear_y, shear_x, 1.0, 0.0, 0.0)
    }

    /// Compose `self` followed by `next` (`next(self(p))`).
    pub fn then(self, next: Self) -> Result<Self> {
        let [a1, b1, c1, d1, tx1, ty1] = self.coeffs;
        let [a2, b2, c2, d2, tx2, ty2] = next.coeffs;
        Self::matrix(
            a2 * a1 + c2 * b1,
            b2 * a1 + d2 * b1,
            a2 * c1 + c2 * d1,
            b2 * c1 + d2 * d1,
            a2 * tx1 + c2 * ty1 + tx2,
            b2 * tx1 + d2 * ty1 + ty2,
        )
    }

    /// Apply this transform to a point `(x, y)`.
    #[must_use]
    pub fn apply(self, pt: (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, tx, ty] = self.coeffs;
        (a * pt.0 + c * pt.1 + tx, b * pt.0 + d * pt.1 + ty)
    }

    /// Inverse matrix, or `None` if singular.
    #[must_use]
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, tx, ty] = self.coeffs;
        let det = a * d - b * c;
        if !det.is_finite() || det.abs() <= 1e-18 {
            return None;
        }
        let inv = 1.0 / det;
        let out = [
            d * inv,
            -b * inv,
            -c * inv,
            a * inv,
            (c * ty - d * tx) * inv,
            (b * tx - a * ty) * inv,
        ];
        out.iter()
            .all(|v| v.is_finite())
            .then_some(Self { coeffs: out })
    }

    /// Matrix coefficients `[a, b, c, d, tx, ty]`.
    #[must_use]
    pub const fn coeffs(self) -> [f64; 6] {
        self.coeffs
    }

    /// True if exactly the identity matrix.
    #[must_use]
    pub fn is_identity(self) -> bool {
        self == Self::identity()
    }

    /// True if `self` mixes x and y (`b != 0` or `c != 0`).
    #[must_use]
    pub fn mixes_axes(self) -> bool {
        self.coeffs[1] != 0.0 || self.coeffs[2] != 0.0
    }
}

/// Base 2D coordinate space for [`Transform2D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CoordSpace {
    /// Scientific data coordinates of the owning panel (or targeted axes).
    #[default]
    Data,
    /// Panel-area fractions: `(0, 0)` bottom-left, `(1, 1)` top-right, y upward.
    Panel,
    /// Root figure fractions: `(0, 0)` bottom-left, `(1, 1)` top-right, y upward.
    Figure,
    /// Panel CSS pixels: `(0, 0)` panel top-left, x right, y downward.
    PanelPx,
    /// Root figure CSS pixels: `(0, 0)` figure top-left, x right, y downward.
    FigurePx,
    /// Component/marker local CSS pixels: `(0, 0)` local origin, x right, y downward.
    Local,
}

impl CoordSpace {
    /// Canonical string identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Panel => "panel",
            Self::Figure => "figure",
            Self::PanelPx => "panel_px",
            Self::FigurePx => "figure_px",
            Self::Local => "local",
        }
    }

    /// Parse a short named coordinate space (`"data"`, `"panel"`, `"figure"`,
    /// `"panel_px"`, `"figure_px"`, `"local"`).
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "data" => Ok(Self::Data),
            "panel" => Ok(Self::Panel),
            "figure" => Ok(Self::Figure),
            "panel_px" => Ok(Self::PanelPx),
            "figure_px" => Ok(Self::FigurePx),
            "local" => Ok(Self::Local),
            _ => Err(Error::Data(
                format!("unknown coordinate space {value:?}").into(),
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TransformKind {
    Space(CoordSpace),
    Blend {
        x: Box<Transform2D>,
        y: Box<Transform2D>,
    },
}

/// Declared 2D coordinate mapping with optional separable axis blending and
/// ordered pre-projection (`before`) / post-projection (`after`) affines (`04`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transform2D {
    kind: TransformKind,
    pub(crate) before_units: [Option<crate::units::Unit>; 2],
    before: Vec<Affine2D>,
    after: Vec<Affine2D>,
    x_axis: Option<AxisRef>,
    y_axis: Option<AxisRef>,
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::data()
    }
}

impl Transform2D {
    fn from_space(space: CoordSpace) -> Self {
        Self {
            kind: TransformKind::Space(space),
            before_units: [None, None],
            before: Vec::new(),
            after: Vec::new(),
            x_axis: None,
            y_axis: None,
        }
    }

    /// Scientific data coordinates.
    #[must_use]
    pub fn data() -> Self {
        Self::from_space(CoordSpace::Data)
    }

    /// Panel-area fractions (bottom-left origin, y upward).
    #[must_use]
    pub fn panel() -> Self {
        Self::from_space(CoordSpace::Panel)
    }

    /// Root figure fractions (bottom-left origin, y upward).
    #[must_use]
    pub fn figure() -> Self {
        Self::from_space(CoordSpace::Figure)
    }

    /// Panel CSS pixels (top-left origin, y downward).
    #[must_use]
    pub fn panel_px() -> Self {
        Self::from_space(CoordSpace::PanelPx)
    }

    /// Root figure CSS pixels (top-left origin, y downward).
    #[must_use]
    pub fn figure_px() -> Self {
        Self::from_space(CoordSpace::FigurePx)
    }

    /// Local CSS pixels (top-left origin, y downward).
    #[must_use]
    pub fn local() -> Self {
        Self::from_space(CoordSpace::Local)
    }

    /// Blend independent separable horizontal (`x`) and vertical (`y`) transforms.
    pub fn blend(x: Self, y: Self) -> Result<Self> {
        if x.before.iter().any(|a| a.mixes_axes())
            || x.after.iter().any(|a| a.mixes_axes())
            || y.before.iter().any(|a| a.mixes_axes())
            || y.after.iter().any(|a| a.mixes_axes())
        {
            return Err(Error::Data(
                "Transform2D::blend requires separable x and y transforms without axis-mixing affines"
                    .into(),
            ));
        }
        Ok(Self {
            kind: TransformKind::Blend {
                x: Box::new(x),
                y: Box::new(y),
            },
            before_units: [None, None],
            before: Vec::new(),
            after: Vec::new(),
            x_axis: None,
            y_axis: None,
        })
    }

    pub(crate) fn has_before(&self) -> bool {
        !self.before.is_empty()
            || self
                .blended_parts()
                .is_some_and(|(x, y)| x.has_before() || y.has_before())
    }

    pub(crate) fn map_before(&mut self, map: &impl Fn(Affine2D) -> Result<Affine2D>) -> Result<()> {
        for matrix in &mut self.before {
            crate::operation::check()?;
            *matrix = map(*matrix)?;
        }
        if let TransformKind::Blend { x, y } = &mut self.kind {
            x.map_before(map)?;
            y.map_before(map)?;
        }
        Ok(())
    }

    /// Apply `affine` in source space **before** coordinate projection.
    #[must_use]
    pub fn before(mut self, affine: Affine2D) -> Self {
        self.before.push(affine);
        self
    }

    /// Apply `affine` in final CSS-pixel space (top-left, y-down) **after** projection.
    #[must_use]
    pub fn after(mut self, affine: Affine2D) -> Self {
        self.after.push(affine);
        self
    }

    /// Bind horizontal data lookup to an explicit [`AxisRef`] (e.g. a secondary axis).
    #[must_use]
    pub fn x_axis(mut self, axis: AxisRef) -> Self {
        self.x_axis = Some(axis);
        self
    }

    /// Bind vertical data lookup to an explicit [`AxisRef`] (e.g. a secondary axis).
    #[must_use]
    pub fn y_axis(mut self, axis: AxisRef) -> Self {
        self.y_axis = Some(axis);
        self
    }

    /// Parse a simple named space (`"data"`, `"panel"`, `"figure"`, `"panel_px"`,
    /// `"figure_px"`, `"local"`).
    pub fn from_name(name: &str) -> Result<Self> {
        Ok(Self::from_space(CoordSpace::parse_str(name)?))
    }

    /// Base space when unblended.
    #[must_use]
    pub fn base_space(&self) -> Option<CoordSpace> {
        match &self.kind {
            TransformKind::Space(s) => Some(*s),
            TransformKind::Blend { .. } => None,
        }
    }

    /// True if this is a blended `(x, y)` transform.
    #[must_use]
    pub const fn is_blended(&self) -> bool {
        matches!(self.kind, TransformKind::Blend { .. })
    }

    /// Blended `(x, y)` components, if any.
    #[must_use]
    pub fn blended_parts(&self) -> Option<(&Self, &Self)> {
        match &self.kind {
            TransformKind::Blend { x, y } => Some((x, y)),
            TransformKind::Space(_) => None,
        }
    }

    /// Pre-projection affines in application order.
    #[must_use]
    pub fn before_affines(&self) -> &[Affine2D] {
        &self.before
    }

    /// Post-projection CSS-pixel affines in application order.
    #[must_use]
    pub fn after_affines(&self) -> &[Affine2D] {
        &self.after
    }

    /// Explicit horizontal data axis target, if set.
    #[must_use]
    pub const fn get_x_axis(&self) -> Option<&AxisRef> {
        self.x_axis.as_ref()
    }

    /// Explicit vertical data axis target, if set.
    #[must_use]
    pub const fn get_y_axis(&self) -> Option<&AxisRef> {
        self.y_axis.as_ref()
    }

    /// True if the horizontal coordinate reads from scientific `Data` space.
    #[must_use]
    pub fn uses_data_x(&self) -> bool {
        match &self.kind {
            TransformKind::Space(CoordSpace::Data) => true,
            TransformKind::Space(_) => false,
            TransformKind::Blend { x, .. } => x.uses_data_x(),
        }
    }

    /// True if the vertical coordinate reads from scientific `Data` space.
    #[must_use]
    pub fn uses_data_y(&self) -> bool {
        match &self.kind {
            TransformKind::Space(CoordSpace::Data) => true,
            TransformKind::Space(_) => false,
            TransformKind::Blend { y, .. } => y.uses_data_y(),
        }
    }

    /// True if every base coordinate space in this transform is `CoordSpace::Local`.
    #[must_use]
    pub(crate) fn is_local_only(&self) -> bool {
        match &self.kind {
            TransformKind::Space(CoordSpace::Local) => true,
            TransformKind::Space(_) => false,
            TransformKind::Blend { x, y } => x.is_local_only() && y.is_local_only(),
        }
    }

    /// True if transforming a path requires nonlinear curve subdivision under `frame`.
    #[must_use]
    pub(crate) fn is_nonlinear_in(&self, frame: &FrameContext<'_>) -> bool {
        let uses_x = self.uses_data_x();
        let uses_y = self.uses_data_y();
        if !uses_x && !uses_y {
            return false;
        }
        let Some(proj) = frame.projection else {
            return false;
        };
        if proj.has_custom_coordinates() {
            return true;
        }
        if (uses_x
            && (!matches!(proj.x_scale(), crate::coordinates::AxisScale::Linear)
                || !proj.x_breaks().is_empty()))
            || (uses_y
                && (!matches!(proj.y_scale(), crate::coordinates::AxisScale::Linear)
                    || !proj.y_breaks().is_empty()))
        {
            return true;
        }
        let mut nonlinear_secondary = false;
        for side in 0..2 {
            if ![uses_x, uses_y][side] {
                continue;
            }
            let selected = if side == 0 {
                self.get_x_axis().or(frame.default_x_axis)
            } else {
                self.get_y_axis().or(frame.default_y_axis)
            };
            let Some(axis @ AxisRef::Secondary { .. }) = selected else {
                continue;
            };
            let Some(resolve) = frame.secondary else {
                continue;
            };
            let Ok(binding) = resolve(axis, side == 0) else {
                continue;
            };
            match binding.as_ref() {
                secondary::SecondaryProjection::Independent {
                    scale, breaks, map, ..
                } => {
                    nonlinear_secondary |= !matches!(scale, crate::coordinates::AxisScale::Linear)
                        || !breaks.is_empty()
                        || map.is_some();
                }
                secondary::SecondaryProjection::Converted { transform } => {
                    nonlinear_secondary |=
                        !matches!(transform, crate::coordinates::UnitTransform::Affine { .. });
                }
            }
        }
        nonlinear_secondary
    }

    /// Composed pre-projection affine transform (`None` when empty/identity or overflow).
    #[must_use]
    pub(crate) fn composed_before(&self) -> Option<Affine2D> {
        if self.before.is_empty() {
            return None;
        }
        let mut acc = Affine2D::identity();
        for &a in &self.before {
            acc = acc.then(a).ok()?;
        }
        (!acc.is_identity()).then_some(acc)
    }

    /// Composed post-projection affine transform (`None` when empty/identity or overflow).
    #[must_use]
    pub(crate) fn composed_after(&self) -> Option<Affine2D> {
        if self.after.is_empty() {
            return None;
        }
        let mut acc = Affine2D::identity();
        for &a in &self.after {
            acc = acc.then(a).ok()?;
        }
        (!acc.is_identity()).then_some(acc)
    }

    /// True if the base coordinate space is plain `CoordSpace::Data` (not `Blend`).
    #[must_use]
    pub(crate) const fn is_pure_data_space(&self) -> bool {
        matches!(self.kind, TransformKind::Space(CoordSpace::Data))
    }

    /// Project a source point into top-down root CSS-pixel coordinates `(css_x, css_y)`.
    #[must_use]
    pub(crate) fn resolve_css(
        &self,
        pt: (f64, f64),
        frame: &FrameContext<'_>,
    ) -> Option<(f64, f64)> {
        if !pt.0.is_finite() || !pt.1.is_finite() {
            return None;
        }
        let mut p = pt;
        for a in &self.before {
            p = a.apply(p);
            if !p.0.is_finite() || !p.1.is_finite() {
                return None;
            }
        }
        let css = match &self.kind {
            TransformKind::Space(CoordSpace::Data) => {
                frame.project_data_css(p, self.x_axis.as_ref(), self.y_axis.as_ref())?
            }
            TransformKind::Space(CoordSpace::Panel) => {
                // Bottom-left origin, y upward within panel top-down rect.
                let x = frame.panel_left + p.0 * frame.panel_width;
                let y = (frame.panel_top + frame.panel_height) - p.1 * frame.panel_height;
                (x, y)
            }
            TransformKind::Space(CoordSpace::Figure) => {
                let x = p.0 * frame.figure_width;
                let y = frame.figure_height - p.1 * frame.figure_height;
                (x, y)
            }
            TransformKind::Space(CoordSpace::PanelPx) => {
                (frame.panel_left + p.0, frame.panel_top + p.1)
            }
            TransformKind::Space(CoordSpace::FigurePx) => p,
            TransformKind::Space(CoordSpace::Local) => {
                (frame.local_origin.0 + p.0, frame.local_origin.1 + p.1)
            }
            TransformKind::Blend { x, y } => {
                // Reject separable extraction from a non-separable custom 2D coordinate system
                // (including `Blend(Data, Data)` which resolves x and y independently).
                if (x.uses_data_x() || y.uses_data_y())
                    && frame
                        .projection
                        .is_some_and(Projection::has_custom_coordinates)
                {
                    return None;
                }
                let rx = x.resolve_css_x(p.0, frame, self.x_axis.as_ref())?;
                let ry = y.resolve_css_y(p.1, frame, self.y_axis.as_ref())?;
                (rx, ry)
            }
        };
        self.finish_css(css, frame)
    }

    pub(crate) fn finish_css(
        &self,
        mut css: (f64, f64),
        frame: &FrameContext<'_>,
    ) -> Option<(f64, f64)> {
        for a in &self.after {
            css = a.apply(css);
        }
        css.0 += frame.local_shift.0;
        css.1 += frame.local_shift.1;
        if let Some(affine) = frame.post_affine {
            css = affine.apply(css);
        }
        (css.0.is_finite() && css.1.is_finite()).then_some(css)
    }

    fn resolve_css_x(
        &self,
        x: f64,
        frame: &FrameContext<'_>,
        override_axis: Option<&AxisRef>,
    ) -> Option<f64> {
        let mut p = (x, 0.0);
        for a in &self.before {
            p = a.apply(p);
        }
        let eff_x_axis = self.x_axis.as_ref().or(override_axis);
        let mut out_x = match &self.kind {
            TransformKind::Space(CoordSpace::Data) => {
                frame.project_data_axis_css(0, p.0, eff_x_axis)?
            }
            TransformKind::Space(CoordSpace::Panel) => frame.panel_left + p.0 * frame.panel_width,
            TransformKind::Space(CoordSpace::Figure) => p.0 * frame.figure_width,
            TransformKind::Space(CoordSpace::PanelPx) => frame.panel_left + p.0,
            TransformKind::Space(CoordSpace::FigurePx) => p.0,
            TransformKind::Space(CoordSpace::Local) => frame.local_origin.0 + p.0,
            TransformKind::Blend { x: bx, .. } => bx.resolve_css_x(p.0, frame, eff_x_axis)?,
        };
        for a in &self.after {
            out_x = a.apply((out_x, 0.0)).0;
        }
        out_x.is_finite().then_some(out_x)
    }

    fn resolve_css_y(
        &self,
        y: f64,
        frame: &FrameContext<'_>,
        override_axis: Option<&AxisRef>,
    ) -> Option<f64> {
        let mut p = (0.0, y);
        for a in &self.before {
            p = a.apply(p);
        }
        let eff_y_axis = self.y_axis.as_ref().or(override_axis);
        let mut out_y = match &self.kind {
            TransformKind::Space(CoordSpace::Data) => {
                frame.project_data_axis_css(1, p.1, eff_y_axis)?
            }
            TransformKind::Space(CoordSpace::Panel) => {
                (frame.panel_top + frame.panel_height) - p.1 * frame.panel_height
            }
            TransformKind::Space(CoordSpace::Figure) => {
                frame.figure_height - p.1 * frame.figure_height
            }
            TransformKind::Space(CoordSpace::PanelPx) => frame.panel_top + p.1,
            TransformKind::Space(CoordSpace::FigurePx) => p.1,
            TransformKind::Space(CoordSpace::Local) => frame.local_origin.1 + p.1,
            TransformKind::Blend { y: by, .. } => by.resolve_css_y(p.1, frame, eff_y_axis)?,
        };
        for a in &self.after {
            out_y = a.apply((0.0, out_y)).1;
        }
        out_y.is_finite().then_some(out_y)
    }
    /// Whether the underlying vertical coordinate space increases upward before affine transforms.
    #[must_use]
    pub(crate) fn y_increases_upward(&self) -> bool {
        match &self.kind {
            TransformKind::Space(CoordSpace::Data | CoordSpace::Panel | CoordSpace::Figure) => true,
            TransformKind::Space(
                CoordSpace::PanelPx | CoordSpace::FigurePx | CoordSpace::Local,
            ) => false,
            TransformKind::Blend { y, .. } => y.y_increases_upward(),
        }
    }
}

/// Host category key-to-axis-coordinate entry (`original key -> host tick/cell center`).
pub(crate) type HostCategoryMap = [(crate::data::RawKey, f64)];

/// Fixed drawings keep the selected plans by leaf, independent of which
/// children the parent actually places. Path glyphs and stations are relative
/// to one pivot, so retain that command (including a suppressed result).
pub(crate) enum FixedText {
    Label(crate::layout::ResolvedTextPlan),
    Path {
        placed: Option<Box<crate::render::backend::PlacedText>>,
        height: f64,
        size: f64,
    },
}

pub(crate) type FixedGroupText = std::collections::HashMap<crate::data::InstanceId, FixedText>;

#[derive(Clone, Copy)]
pub(crate) enum ComponentText<'a> {
    Panel(&'a crate::decorations::panel_text::PlotTextAnnotationPlan),
    Leaf(&'a crate::layout::ResolvedTextPlan),
    Measure(&'a std::cell::RefCell<FixedGroupText>),
    Replay(&'a FixedGroupText),
}

/// Resolved top-down CSS-pixel frame context for projecting [`Transform2D`] values.
#[derive(Clone, Copy)]
pub(crate) struct FrameContext<'a> {
    pub(crate) projection: Option<&'a Projection>,
    pub(crate) panel_left: f64,
    pub(crate) panel_top: f64,
    pub(crate) panel_width: f64,
    pub(crate) panel_height: f64,
    pub(crate) figure_width: f64,
    pub(crate) figure_height: f64,
    pub(crate) local_origin: (f64, f64),
    pub(crate) local_shift: (f64, f64),
    /// Outer final-CSS affine used for key framing of standalone local content.
    pub(crate) post_affine: Option<Affine2D>,
    pub(crate) secondary: Option<secondary::Resolver<'a>>,
    pub(crate) host_categories: [Option<&'a HostCategoryMap>; 2],
    pub(crate) host_temporal: [Option<&'a crate::coordinates::time::PreparedTemporalAxis>; 2],
    pub(crate) secondary_temporal: Option<
        &'a std::collections::HashMap<AxisRef, crate::coordinates::time::PreparedTemporalAxis>,
    >,
    /// When true, `secondary_temporal` authors every provider temporal axis;
    /// an axis absent from that map has no temporal metadata instead of
    /// retaining an unrelated host default.
    pub(crate) authoritative_temporal_axes: bool,
    /// Frozen supplier, when this frame borrows its scientific window.
    pub(crate) frozen_panel: Option<&'a crate::elements::drawn::CapturedPanelProjection>,
    pub(crate) default_x_axis: Option<&'a AxisRef>,
    pub(crate) default_y_axis: Option<&'a AxisRef>,
    pub(crate) component_plan: Option<&'a crate::layout::ComponentPlan>,
    pub(crate) component_text: Option<ComponentText<'a>>,
}

impl<'a> FrameContext<'a> {
    /// Build from a bottom-up [`Projection`] and root figure `(width, height)`.
    #[must_use]
    pub(crate) fn from_projection(
        projection: &'a Projection,
        figure_width: f64,
        figure_height: f64,
    ) -> Self {
        let (x0, x1, y0, y1) = projection.pixel_box();
        let panel_top = figure_height - y1;
        Self {
            projection: Some(projection),
            panel_left: x0,
            panel_top,
            panel_width: (x1 - x0).max(0.0),
            panel_height: (y1 - y0).max(0.0),
            figure_width,
            figure_height,
            local_origin: (x0, panel_top),
            local_shift: (0.0, 0.0),
            post_affine: None,
            secondary: None,
            host_categories: [None, None],
            host_temporal: [None, None],
            secondary_temporal: None,
            authoritative_temporal_axes: false,
            default_x_axis: None,
            default_y_axis: None,
            frozen_panel: None,
            component_plan: None,
            component_text: None,
        }
    }

    /// Standalone local CSS frame with no scientific projection.
    #[must_use]
    pub(crate) fn local_only(width: f64, height: f64) -> Self {
        Self {
            projection: None,
            panel_left: 0.0,
            panel_top: 0.0,
            panel_width: width,
            panel_height: height,
            figure_width: width,
            figure_height: height,
            local_origin: (0.0, 0.0),
            local_shift: (0.0, 0.0),
            post_affine: None,
            secondary: None,
            host_categories: [None, None],
            host_temporal: [None, None],
            secondary_temporal: None,
            authoritative_temporal_axes: false,
            default_x_axis: None,
            default_y_axis: None,
            frozen_panel: None,
            component_plan: None,
            component_text: None,
        }
    }

    #[must_use]
    pub(crate) fn with_local_origin(mut self, origin: (f64, f64)) -> Self {
        self.local_origin = origin;
        self
    }

    #[must_use]
    pub(crate) fn with_local_shift(mut self, shift: (f64, f64)) -> Self {
        self.local_shift = shift;
        self
    }

    /// A layout places an already measured drawing. Its offset is a vector
    /// in the parent's frame, not an input to the child's local transform.
    pub(crate) fn shift_component(
        &mut self,
        mut shift: (f64, f64),
        parent: &Transform2D,
        local: bool,
    ) -> Result<()> {
        if !local && (parent.is_blended() || !parent.before.is_empty() || !parent.after.is_empty())
        {
            let frame = Self::local_only(self.figure_width, self.figure_height);
            let project = |pt| {
                parent
                    .resolve_css(pt, &frame)
                    .ok_or_else(|| Error::Render("non-finite local component transform".into()))
            };
            let (x, y) = project((0., 0.))?;
            let (u, v) = project(shift)?;
            shift = (u - x, v - y);
        }
        self.local_shift.0 += shift.0;
        self.local_shift.1 += shift.1;
        if !self.local_shift.0.is_finite() || !self.local_shift.1.is_finite() {
            return Err(Error::Render(
                "local component displacement overflow".into(),
            ));
        }
        Ok(())
    }

    #[must_use]
    pub(crate) fn without_local_shift(mut self) -> Self {
        self.local_shift = (0.0, 0.0);
        self
    }

    #[must_use]
    pub(crate) fn with_post_affine(mut self, affine: Affine2D) -> Self {
        self.post_affine = Some(affine);
        self
    }

    #[must_use]
    pub(crate) fn without_post_affine(mut self) -> Self {
        self.post_affine = None;
        self
    }

    #[must_use]
    pub(crate) fn with_component_plan(
        mut self,
        plan: Option<&'a crate::layout::ComponentPlan>,
    ) -> Self {
        self.component_plan = plan;
        self
    }

    #[must_use]
    pub(crate) fn with_component_text(
        mut self,
        plan: Option<&'a crate::layout::ResolvedTextPlan>,
    ) -> Self {
        self.component_text = plan.map(ComponentText::Leaf);
        self
    }

    #[must_use]
    pub(crate) fn with_secondary(mut self, secondary: secondary::Resolver<'a>) -> Self {
        self.secondary = Some(secondary);
        self
    }

    #[must_use]
    pub(crate) fn with_host_axes(
        mut self,
        host_categories: [Option<&'a HostCategoryMap>; 2],
        host_temporal: [Option<&'a crate::coordinates::time::PreparedTemporalAxis>; 2],
    ) -> Self {
        self.host_categories = host_categories;
        self.host_temporal = host_temporal;
        self
    }

    #[must_use]
    pub(crate) fn with_secondary_temporal(
        mut self,
        secondary_temporal: Option<
            &'a std::collections::HashMap<AxisRef, crate::coordinates::time::PreparedTemporalAxis>,
        >,
    ) -> Self {
        self.secondary_temporal = secondary_temporal;
        self
    }

    #[must_use]
    pub(crate) fn with_default_axes(
        mut self,
        x_axis: Option<&'a AxisRef>,
        y_axis: Option<&'a AxisRef>,
    ) -> Self {
        self.default_x_axis = x_axis;
        self.default_y_axis = y_axis;
        self
    }

    #[must_use]
    pub(crate) fn with_authoritative_temporal_axes(mut self, authoritative: bool) -> Self {
        self.authoritative_temporal_axes = authoritative;
        self
    }

    fn project_data_axis_math(
        &self,
        side: usize,
        value: f64,
        axis: Option<&AxisRef>,
    ) -> Option<f64> {
        let proj = self.projection?;
        let fallback = if side == 0 {
            self.default_x_axis
        } else {
            self.default_y_axis
        };
        let effective = axis.or(fallback);
        let primary = if side == 0 { AxisRef::X } else { AxisRef::Y };
        let custom = effective.filter(|selected| **selected != primary);
        if let Some(selected) = custom {
            if proj.has_custom_coordinates() {
                return None;
            }
            return self.secondary?(selected, side == 0)
                .ok()?
                .project_axis(proj, value, side == 0);
        }
        if proj.has_custom_coordinates() {
            return None;
        }
        let axis_side = if side == 0 {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        };
        proj.try_project_axis(axis_side, value).ok()
    }

    fn project_data_axis_css(
        &self,
        side: usize,
        value: f64,
        axis: Option<&AxisRef>,
    ) -> Option<f64> {
        let math = self.project_data_axis_math(side, value, axis)?;
        Some(if side == 0 {
            math
        } else {
            self.figure_height - math
        })
    }

    fn project_data_css(
        &self,
        pt: (f64, f64),
        x_axis: Option<&AxisRef>,
        y_axis: Option<&AxisRef>,
    ) -> Option<(f64, f64)> {
        let proj = self.projection?;
        let effective_x = x_axis.or(self.default_x_axis);
        let effective_y = y_axis.or(self.default_y_axis);
        let custom_x = effective_x.filter(|a| **a != AxisRef::X);
        let custom_y = effective_y.filter(|a| **a != AxisRef::Y);
        if custom_x.is_none() && custom_y.is_none() {
            let (px, py_up) = proj.project(pt.0, pt.1);
            if px.is_finite() && py_up.is_finite() {
                return Some((px, self.figure_height - py_up));
            }
            return None;
        }
        if proj.has_custom_coordinates() {
            return None;
        }
        let css_x = self.project_data_axis_css(0, pt.0, effective_x)?;
        let css_y = self.project_data_axis_css(1, pt.1, effective_y)?;
        (css_x.is_finite() && css_y.is_finite()).then_some((css_x, css_y))
    }
}

/// Visual clipping region for an attached layer, element, or group (`04` / `B04`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataClip {
    /// Clip to the owning panel rectangle.
    #[default]
    Panel,
    /// Do not apply an extra panel clip (ancestor clips still apply).
    Visible,
    /// Clip to an arbitrary curved or polygonal region (preserving holes and fill rule).
    Path {
        /// Clipping shape geometry (may be explicitly empty).
        shape: crate::elements::Path2D,
        /// Optional coordinate space override for the clip shape.
        transform: Option<Transform2D>,
    },
}

impl DataClip {
    /// Construct a path/polygon clip region (`Path2D`, `Polygon`, `MultiPolygon`, or `Geometry2D`).
    pub fn path(shape: impl Into<Geometry2D>) -> Result<Self> {
        Ok(Self::Path {
            shape: shape.into().to_path2d()?,
            transform: None,
        })
    }

    /// Attach an explicit [`Transform2D`] to a [`DataClip::Path`] clip region.
    pub fn transform(self, transform: Transform2D) -> Result<Self> {
        match self {
            Self::Path { shape, .. } => Ok(Self::Path {
                shape,
                transform: Some(transform),
            }),
            _ => Err(Error::Data(
                "DataClip::transform is only valid on DataClip::Path".into(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinates::AxisScale;
    use crate::elements::path::Path2D;

    #[test]
    fn df16_topic04_mixed_coordinates_and_before_after_counterexamples() {
        // Root figure 300x200; panel top-left CSS (10, 20), size 200x100.
        // Bottom-up y bounds: y_top_css = 20 -> y1 = 180; y_bot_css = 120 -> y0 = 80.
        let proj = Projection::new((20.0, 80.0), (0.0, 1.0), (10.0, 210.0, 80.0, 180.0))
            .with_axis_transforms(
                AxisScale::Log10,
                AxisScale::Linear,
                false,
                false,
                Vec::new(),
                Vec::new(),
                crate::coordinates::Aspect::Auto,
            )
            .unwrap();
        let frame = FrameContext::from_projection(&proj, 300.0, 200.0);

        // Counterexample 1: x=40 on log [20, 80], panel fraction y=0.25 -> (110, 95).
        let blended = Transform2D::blend(Transform2D::data(), Transform2D::panel()).unwrap();
        let p = blended.resolve_css((40.0, 0.25), &frame).unwrap();
        assert!((p.0 - 110.0).abs() < 1e-9, "got x={}", p.0);
        assert!((p.1 - 95.0).abs() < 1e-9, "got y={}", p.1);

        // With CSS screen offset (8, -4) -> (118, 91).
        let shifted = blended.after(Affine2D::translate(8.0, -4.0).unwrap());
        let p2 = shifted.resolve_css((40.0, 0.25), &frame).unwrap();
        assert!((p2.0 - 118.0).abs() < 1e-9);
        assert!((p2.1 - 91.0).abs() < 1e-9);

        // Counterexample 2: x=20 before +20 -> 110; after +20 -> 30.
        let before = Transform2D::data().before(Affine2D::translate(20.0, 0.0).unwrap());
        let after = Transform2D::data().after(Affine2D::translate(20.0, 0.0).unwrap());
        assert!((before.resolve_css((20.0, 0.0), &frame).unwrap().0 - 110.0).abs() < 1e-9);
        assert!((after.resolve_css((20.0, 0.0), &frame).unwrap().0 - 30.0).abs() < 1e-9);

        // Counterexample 3: data segment (20, 0) -> (80, 1) on log x has y = 1/3 at x = 40 (css_x = 110).
        let seg = Path2D::from_points([(20.0, 0.0), (80.0, 1.0)], false).unwrap();
        let data_tf = Transform2D::data();
        let sub = seg.project_nonlinear(&|pt| data_tf.resolve_css(pt, &frame), 0.1, 8);
        let pts: Vec<(f64, f64)> = sub
            .commands()
            .iter()
            .filter_map(|c| match *c {
                crate::elements::path::PathCommand::MoveTo(x, y)
                | crate::elements::path::PathCommand::LineTo(x, y) => Some((x, y)),
                _ => None,
            })
            .collect();
        // Interpolate subdivided polyline at css_x = 110.0.
        let mut found_y = None;
        for w in pts.windows(2) {
            if (w[0].0 <= 110.0 && w[1].0 >= 110.0) || (w[1].0 <= 110.0 && w[0].0 >= 110.0) {
                let frac = (110.0 - w[0].0) / (w[1].0 - w[0].0);
                found_y = Some(w[0].1 + frac * (w[1].1 - w[0].1));
                break;
            }
        }
        let expected_y = 120.0 - (1.0 / 3.0) * 100.0;
        let actual_y = found_y.expect("crossing at css_x=110");
        assert!(
            (actual_y - expected_y).abs() < 0.25,
            "expected y≈{expected_y} (data y=1/3), got {actual_y}"
        );
    }
}
