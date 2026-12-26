#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "2D vector coordinate math uses standard tuple/control-point symbols"
)]
//! Authorable 2D vector geometry: `Path2D`, unwrapped directed arcs (`27bk`),
//! polygons with holes, `Geometry2D`, and curvature connectors (`27cb`).

use crate::data::AxisValues;
use std::{fmt::Write as _, sync::Arc};

use kurbo::{BezPath, PathEl, Point};

use crate::data::{NdArray, RawKey, RawKeyValues};
use crate::layers::LineSpace;
use crate::render::ink::geometry;
use crate::style::FillRule;
use crate::units::{IntoUnit, Unit};
use crate::{Error, NumericValues, Result};

/// Canonical `f64` bit key with `-0.0` normalized to `+0.0`.
#[inline]
pub(crate) fn canon_bits(v: f64) -> u64 {
    if v == 0.0 {
        0.0_f64.to_bits()
    } else {
        v.to_bits()
    }
}

#[inline]
pub(crate) fn check_finite_pair(pt: (f64, f64), label: &str) -> Result<(f64, f64)> {
    if pt.0.is_finite() && pt.1.is_finite() {
        Ok(pt)
    } else {
        Err(Error::Data(
            format!(
                "{label} coordinates must be finite; got ({}, {})",
                pt.0, pt.1
            )
            .into(),
        ))
    }
}

/// Angular unit for explicit directed arcs (`27bk`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum AngleUnit {
    /// Degrees (`360°` per full turn).
    #[default]
    Degree,
    /// Radians (`2π` per full turn).
    Radian,
}

impl AngleUnit {
    /// Convert a signed angle value in this unit to radians.
    #[must_use]
    pub fn to_radians(self, value: f64) -> f64 {
        match self {
            Self::Degree => value.to_radians(),
            Self::Radian => value,
        }
    }

    /// Canonical portable string spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Degree => "degree",
            Self::Radian => "radian",
        }
    }

    /// Parse canonical `"degree"` or `"radian"` spelling.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "degree" => Ok(Self::Degree),
            "radian" => Ok(Self::Radian),
            _ => Err(Error::Data(
                format!("unknown angle unit {value:?}; expected \"degree\" or \"radian\"").into(),
            )),
        }
    }
}

/// Terminal specification of a directed, unwrapped circular arc (`27bk`).
///
/// Exactly one of `Stop` or `Sweep` is supplied; neither reduces modulo one turn.
#[derive(Debug, Clone, Copy)]
pub enum ArcEnd {
    /// Explicit unwrapped stop angle in the arc's [`AngleUnit`]; directed sweep is `stop - start`.
    Stop(f64),
    /// Explicit signed sweep angle in the arc's [`AngleUnit`]; stop angle is `start + sweep`.
    Sweep(f64),
}

impl ArcEnd {
    /// End at an explicit unwrapped angle `stop`.
    #[must_use]
    pub const fn stop(value: f64) -> Self {
        Self::Stop(value)
    }

    /// Sweep by a signed unwrapped angle `sweep`.
    #[must_use]
    pub const fn sweep(value: f64) -> Self {
        Self::Sweep(value)
    }
}

impl PartialEq for ArcEnd {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Stop(a), Self::Stop(b)) | (Self::Sweep(a), Self::Sweep(b)) => {
                canon_bits(a) == canon_bits(b)
            }
            _ => false,
        }
    }
}
impl Eq for ArcEnd {}

/// One validated directed circular arc retaining its center, radius, unwrapped
/// angular interval, and unit (`27bk`).
#[derive(Debug, Clone, Copy)]
pub struct ArcSegment {
    center: (f64, f64),
    radius: f64,
    start: f64,
    end: ArcEnd,
    unit: AngleUnit,
}

impl PartialEq for ArcSegment {
    fn eq(&self, other: &Self) -> bool {
        canon_bits(self.center.0) == canon_bits(other.center.0)
            && canon_bits(self.center.1) == canon_bits(other.center.1)
            && canon_bits(self.radius) == canon_bits(other.radius)
            && canon_bits(self.start) == canon_bits(other.start)
            && self.end == other.end
            && self.unit == other.unit
    }
}
impl Eq for ArcSegment {}

impl ArcSegment {
    /// Validate and construct a directed unwrapped circular arc.
    ///
    /// Angles start along local `+x` and sweep positively toward local `+y`
    /// (counterclockwise in mathematical coordinates). Multi-turn, negative,
    /// and zero-sweep arcs are preserved without modulo wrapping.
    pub fn new(
        center: (f64, f64),
        radius: f64,
        start: f64,
        end: ArcEnd,
        unit: AngleUnit,
    ) -> Result<Self> {
        let center = check_finite_pair(center, "arc center")?;
        if !radius.is_finite() || radius < 0.0 {
            return Err(Error::Data(
                format!("arc radius must be finite and non-negative; got {radius}").into(),
            ));
        }
        if !start.is_finite() {
            return Err(Error::Data(
                format!("arc start angle must be finite; got {start}").into(),
            ));
        }
        let end_val = match end {
            ArcEnd::Stop(v) | ArcEnd::Sweep(v) => v,
        };
        if !end_val.is_finite() {
            return Err(Error::Data(
                format!("arc end angle must be finite; got {end_val}").into(),
            ));
        }
        let sweep = match end {
            ArcEnd::Stop(stop) => stop - start,
            ArcEnd::Sweep(sw) => sw,
        };
        if !sweep.is_finite() {
            return Err(Error::Data("arc sweep angle overflowed f64".into()));
        }
        Ok(Self {
            center,
            radius,
            start,
            end,
            unit,
        })
    }

    /// Declared arc center.
    #[must_use]
    pub const fn center(&self) -> (f64, f64) {
        self.center
    }

    /// Declared non-negative radius.
    #[must_use]
    pub const fn radius(&self) -> f64 {
        self.radius
    }

    /// Declared start angle in [`Self::unit`].
    #[must_use]
    pub const fn start(&self) -> f64 {
        self.start
    }

    /// Declared [`ArcEnd`] (`Stop` or `Sweep`).
    #[must_use]
    pub const fn end(&self) -> ArcEnd {
        self.end
    }

    /// Declared angular unit.
    #[must_use]
    pub const fn unit(&self) -> AngleUnit {
        self.unit
    }

    /// Signed, unwrapped sweep angle in [`Self::unit`].
    #[must_use]
    pub fn sweep(&self) -> f64 {
        match self.end {
            ArcEnd::Stop(stop) => stop - self.start,
            ArcEnd::Sweep(sw) => sw,
        }
    }

    /// Unwrapped stop angle in [`Self::unit`].
    #[must_use]
    pub fn stop(&self) -> f64 {
        match self.end {
            ArcEnd::Stop(stop) => stop,
            ArcEnd::Sweep(sw) => self.start + sw,
        }
    }

    /// Start angle in radians.
    #[must_use]
    pub fn start_radians(&self) -> f64 {
        self.unit.to_radians(self.start)
    }

    /// Signed unwrapped sweep angle in radians.
    #[must_use]
    pub fn sweep_radians(&self) -> f64 {
        self.unit.to_radians(self.sweep())
    }

    /// Point on the arc at normalized parameter `t` in `[0, 1]`.
    #[must_use]
    pub fn point_at(&self, t: f64) -> (f64, f64) {
        let theta = self.start_radians() + t * self.sweep_radians();
        (
            self.center.0 + self.radius * theta.cos(),
            self.center.1 + self.radius * theta.sin(),
        )
    }

    /// Exact unwrapped arc length `radius * |sweep_radians|` in the arc's own space.
    #[must_use]
    pub fn arc_length(&self) -> f64 {
        self.radius * self.sweep_radians().abs()
    }

    /// Exact unwrapped arc length after radial offset `(radius + radial_offset) * |sweep_radians|`.
    ///
    /// Positive `radial_offset` expands outward from the arc center; negative values move inward.
    /// Returns an error if the offset is non-finite or collapses the effective radius below zero.
    pub fn offset_arc_length(&self, radial_offset: f64) -> Result<f64> {
        if !radial_offset.is_finite() {
            return Err(Error::Data("arc normal offset must be finite".into()));
        }
        let eff_r = self.radius + radial_offset;
        if eff_r < 0.0 {
            return Err(Error::Data(
                format!(
                    "arc offset {radial_offset} collapses radius {} below zero",
                    self.radius
                )
                .into(),
            ));
        }
        Ok(eff_r * self.sweep_radians().abs())
    }

    /// Expand the exact unwrapped arc into cubic Bézier segments (at most `45°`
    /// per segment, preserving every full turn).
    #[must_use]
    #[allow(
        clippy::type_complexity,
        reason = "explicit 4-point cubic Bezier tuple list"
    )]
    pub fn to_cubics(&self) -> Vec<((f64, f64), (f64, f64), (f64, f64), (f64, f64))> {
        let sweep_rad = self.sweep_radians();
        if sweep_rad == 0.0 || self.radius == 0.0 {
            return Vec::new();
        }
        let max_seg = std::f64::consts::FRAC_PI_4;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped positive finite segment count"
        )]
        let n = (sweep_rad.abs() / max_seg).ceil().clamp(1.0, 4096.0) as usize;
        #[expect(clippy::cast_precision_loss, reason = "n <= 4096")]
        let step = sweep_rad / n as f64;
        let kappa = (4.0 / 3.0) * (step * 0.25).tan();
        let start = self.start_radians();
        let (cx, cy) = self.center;
        let r = self.radius;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            #[expect(clippy::cast_precision_loss, reason = "i < n <= 4096")]
            let a0 = start + i as f64 * step;
            let a1 = a0 + step;
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let p0 = (cx + r * c0, cy + r * s0);
            let p1 = (cx + r * (c0 - kappa * s0), cy + r * (s0 + kappa * c0));
            let p2 = (cx + r * (c1 + kappa * s1), cy + r * (s1 - kappa * c1));
            let p3 = (cx + r * c1, cy + r * s1);
            out.push((p0, p1, p2, p3));
        }
        out
    }

    /// Sample the unwrapped arc into a dense ordered polyline of points.
    #[must_use]
    pub fn sample_points(&self, max_step_rad: f64) -> Vec<(f64, f64)> {
        let sweep_rad = self.sweep_radians();
        let p0 = self.point_at(0.0);
        if sweep_rad == 0.0 || self.radius == 0.0 {
            return vec![p0];
        }
        let step = max_step_rad.clamp(0.005, std::f64::consts::FRAC_PI_8);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "bounded sample count"
        )]
        let n = (sweep_rad.abs() / step).ceil().clamp(4.0, 8192.0) as usize;
        let mut pts = Vec::with_capacity(n + 1);
        for i in 0..=n {
            #[expect(clippy::cast_precision_loss, reason = "i <= n <= 8192")]
            let t = i as f64 / n as f64;
            pts.push(self.point_at(t));
        }
        pts
    }
}

/// One vector command stored in a [`Path2D`].
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum PathCommand {
    /// Start a new contour at `(x, y)`.
    MoveTo(f64, f64),
    /// Straight segment to `(x, y)`.
    LineTo(f64, f64),
    /// Quadratic Bézier curve with control `(cx, cy)` and end `(x, y)`.
    QuadTo(f64, f64, f64, f64),
    /// Cubic Bézier curve with controls `(c1x, c1y)`, `(c2x, c2y)` and end `(x, y)`.
    CubicTo(f64, f64, f64, f64, f64, f64),
    /// Directed, unwrapped circular arc (`27bk`).
    Arc(ArcSegment),
    /// Close the current contour.
    Close,
}

impl PartialEq for PathCommand {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::MoveTo(x0, y0), Self::MoveTo(x1, y1))
            | (Self::LineTo(x0, y0), Self::LineTo(x1, y1)) => {
                canon_bits(x0) == canon_bits(x1) && canon_bits(y0) == canon_bits(y1)
            }
            (Self::QuadTo(a, b, c, d), Self::QuadTo(e, f, g, h)) => {
                canon_bits(a) == canon_bits(e)
                    && canon_bits(b) == canon_bits(f)
                    && canon_bits(c) == canon_bits(g)
                    && canon_bits(d) == canon_bits(h)
            }
            (Self::CubicTo(a, b, c, d, e, f), Self::CubicTo(g, h, i, j, k, l)) => {
                canon_bits(a) == canon_bits(g)
                    && canon_bits(b) == canon_bits(h)
                    && canon_bits(c) == canon_bits(i)
                    && canon_bits(d) == canon_bits(j)
                    && canon_bits(e) == canon_bits(k)
                    && canon_bits(f) == canon_bits(l)
            }
            (Self::Arc(a), Self::Arc(b)) => a == b,
            (Self::Close, Self::Close) => true,
            _ => false,
        }
    }
}
impl Eq for PathCommand {}

/// Immutable, multi-contour 2D vector path supporting lines, quadratic and
/// cubic Béziers, holes, fill rules, and exact directed circular arcs (`27bk`).
#[derive(Debug, Clone, Default)]
pub struct Path2D {
    commands: Vec<PathCommand>,
    fill_rule: FillRule,
    reference_area: Option<f64>,
}

impl PartialEq for Path2D {
    fn eq(&self, other: &Self) -> bool {
        self.commands == other.commands
            && self.fill_rule == other.fill_rule
            && self.reference_area.map(canon_bits) == other.reference_area.map(canon_bits)
    }
}
impl Eq for Path2D {}

impl Path2D {
    /// Borrow this path as the complete geometry of a clip.
    #[must_use]
    pub const fn to_path2d(&self) -> &Self {
        self
    }

    /// Construct an empty path.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Append a finite, already projected command during adaptive subdivision.
    pub(crate) fn push_projected(&mut self, command: PathCommand) -> Result<()> {
        self.commands
            .try_reserve(1)
            .map_err(|_| Error::Render("projected path allocation failed".into()))?;
        self.commands.push(command);
        Ok(())
    }

    pub(crate) fn from_bez_checked(bez: &BezPath, fill_rule: FillRule) -> Result<Self> {
        let mut commands = Vec::new();
        crate::data::source::reserve_source(&mut commands, bez.elements().len())?;
        let norm = |p: Point| -> Result<(f64, f64)> {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(Error::Render(
                    format!(
                        "text outline coordinate must be finite; got ({}, {})",
                        p.x, p.y
                    )
                    .into(),
                ));
            }
            let x = if p.x == 0.0 { 0.0 } else { p.x };
            let y = if p.y == 0.0 { 0.0 } else { p.y };
            Ok((x, y))
        };
        for (idx, el) in bez.elements().iter().enumerate() {
            if idx.is_multiple_of(256) {
                crate::operation::checkpoint()?;
            }
            match *el {
                PathEl::MoveTo(p) => {
                    let (x, y) = norm(p)?;
                    commands.push(PathCommand::MoveTo(x, y));
                }
                PathEl::LineTo(p) => {
                    let (x, y) = norm(p)?;
                    commands.push(PathCommand::LineTo(x, y));
                }
                PathEl::QuadTo(c, p) => {
                    let (cx, cy) = norm(c)?;
                    let (x, y) = norm(p)?;
                    commands.push(PathCommand::QuadTo(cx, cy, x, y));
                }
                PathEl::CurveTo(c1, c2, p) => {
                    let (c1x, c1y) = norm(c1)?;
                    let (c2x, c2y) = norm(c2)?;
                    let (x, y) = norm(p)?;
                    commands.push(PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y));
                }
                PathEl::ClosePath => commands.push(PathCommand::Close),
            }
        }
        Ok(Self {
            commands,
            fill_rule,
            reference_area: None,
        })
    }

    pub(crate) fn extend_bez(&mut self, bez: &BezPath) {
        let commands = &mut self.commands;
        commands.reserve(bez.elements().len());
        for el in bez.elements() {
            match *el {
                kurbo::PathEl::MoveTo(p) => commands.push(PathCommand::MoveTo(p.x, p.y)),
                kurbo::PathEl::LineTo(p) => commands.push(PathCommand::LineTo(p.x, p.y)),
                kurbo::PathEl::QuadTo(c, p) => {
                    commands.push(PathCommand::QuadTo(c.x, c.y, p.x, p.y));
                }
                kurbo::PathEl::CurveTo(c1, c2, p) => {
                    commands.push(PathCommand::CubicTo(c1.x, c1.y, c2.x, c2.y, p.x, p.y));
                }
                kurbo::PathEl::ClosePath => commands.push(PathCommand::Close),
            }
        }
    }

    /// Construct a polyline or closed polygon contour from finite `(x, y)` points.
    pub fn from_points(points: impl IntoIterator<Item = (f64, f64)>, closed: bool) -> Result<Self> {
        let mut path = Self::new();
        let mut first = true;
        for pt in points {
            let (x, y) = check_finite_pair(pt, "path point")?;
            if first {
                path.commands.push(PathCommand::MoveTo(x, y));
                first = false;
            } else {
                path.commands.push(PathCommand::LineTo(x, y));
            }
        }
        if closed && !first {
            path.commands.push(PathCommand::Close);
        }
        Ok(path)
    }

    /// Construct a closed rectangle contour from `(x, y)` with width `w` and height `h`.
    pub fn rect(x: f64, y: f64, width: f64, height: f64) -> Result<Self> {
        let (x, y) = check_finite_pair((x, y), "rectangle origin")?;
        if !width.is_finite() || !height.is_finite() || width < 0.0 || height < 0.0 {
            return Err(Error::Data(
                format!("rectangle size must be finite and non-negative; got {width}x{height}")
                    .into(),
            ));
        }
        Self::from_points(
            [
                (x, y),
                (x + width, y),
                (x + width, y + height),
                (x, y + height),
            ],
            true,
        )
    }

    /// Construct a closed circular contour centered at `(cx, cy)` with non-negative `radius`.
    pub fn circle(cx: f64, cy: f64, radius: f64) -> Result<Self> {
        let seg = ArcSegment::new(
            (cx, cy),
            radius,
            0.0,
            ArcEnd::Sweep(360.0),
            AngleUnit::Degree,
        )?;
        let mut path = Self::new();
        path.commands.push(PathCommand::Arc(seg));
        path.commands.push(PathCommand::Close);
        Ok(path)
    }

    /// Construct a closed axis-aligned ellipse centered at `(cx, cy)`.
    pub fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Result<Self> {
        let (cx, cy) = check_finite_pair((cx, cy), "ellipse center")?;
        if !rx.is_finite() || !ry.is_finite() || rx < 0.0 || ry < 0.0 {
            return Err(Error::Data(
                format!("ellipse radii must be finite and non-negative; got ({rx}, {ry})").into(),
            ));
        }
        let k = 0.552_284_749_830_793_6;
        let kx = k * rx;
        let ky = k * ry;
        let mut p = Self::new();
        p.commands.push(PathCommand::MoveTo(cx + rx, cy));
        p.commands.push(PathCommand::CubicTo(
            cx + rx,
            cy + ky,
            cx + kx,
            cy + ry,
            cx,
            cy + ry,
        ));
        p.commands.push(PathCommand::CubicTo(
            cx - kx,
            cy + ry,
            cx - rx,
            cy + ky,
            cx - rx,
            cy,
        ));
        p.commands.push(PathCommand::CubicTo(
            cx - rx,
            cy - ky,
            cx - kx,
            cy - ry,
            cx,
            cy - ry,
        ));
        p.commands.push(PathCommand::CubicTo(
            cx + kx,
            cy - ry,
            cx + rx,
            cy - ky,
            cx + rx,
            cy,
        ));
        p.commands.push(PathCommand::Close);
        Ok(p)
    }

    /// Construct a directed, unwrapped circular arc path (`27bk`).
    pub fn arc(
        center: (f64, f64),
        radius: f64,
        start: f64,
        end: ArcEnd,
        unit: AngleUnit,
    ) -> Result<Self> {
        let seg = ArcSegment::new(center, radius, start, end, unit)?;
        Ok(Self {
            commands: vec![PathCommand::Arc(seg)],
            fill_rule: FillRule::NonZero,
            reference_area: None,
        })
    }

    /// Append a `MoveTo(x, y)` command starting a new contour.
    pub fn move_to(mut self, x: f64, y: f64) -> Result<Self> {
        let (x, y) = check_finite_pair((x, y), "move_to")?;
        self.commands.push(PathCommand::MoveTo(x, y));
        Ok(self)
    }

    /// Append a `LineTo(x, y)` command.
    pub fn line_to(mut self, x: f64, y: f64) -> Result<Self> {
        let (x, y) = check_finite_pair((x, y), "line_to")?;
        self.commands.push(PathCommand::LineTo(x, y));
        Ok(self)
    }

    /// Append a quadratic Bézier command.
    pub fn quad_to(mut self, cx: f64, cy: f64, x: f64, y: f64) -> Result<Self> {
        let (cx, cy) = check_finite_pair((cx, cy), "quad_to control")?;
        let (x, y) = check_finite_pair((x, y), "quad_to endpoint")?;
        self.commands.push(PathCommand::QuadTo(cx, cy, x, y));
        Ok(self)
    }

    /// Append a cubic Bézier command.
    pub fn cubic_to(
        mut self,
        c1x: f64,
        c1y: f64,
        c2x: f64,
        c2y: f64,
        x: f64,
        y: f64,
    ) -> Result<Self> {
        let (c1x, c1y) = check_finite_pair((c1x, c1y), "cubic_to control 1")?;
        let (c2x, c2y) = check_finite_pair((c2x, c2y), "cubic_to control 2")?;
        let (x, y) = check_finite_pair((x, y), "cubic_to endpoint")?;
        self.commands
            .push(PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y));
        Ok(self)
    }

    /// Append a directed, unwrapped circular arc contour or segment (`27bk`).
    pub fn append_arc(
        mut self,
        center: (f64, f64),
        radius: f64,
        start: f64,
        end: ArcEnd,
        unit: AngleUnit,
    ) -> Result<Self> {
        let seg = ArcSegment::new(center, radius, start, end, unit)?;
        self.commands.push(PathCommand::Arc(seg));
        Ok(self)
    }

    /// Append a `Close` command closing the current contour.
    #[must_use]
    pub fn close(mut self) -> Self {
        self.commands.push(PathCommand::Close);
        self
    }

    /// Append another [`Path2D`]'s commands as additional contours (for example, holes).
    #[must_use]
    pub fn extend_path(mut self, other: &Self) -> Self {
        self.commands.extend_from_slice(&other.commands);
        self
    }

    /// Set the default fill rule for this path.
    #[must_use]
    pub const fn fill_rule(mut self, rule: FillRule) -> Self {
        self.fill_rule = rule;
        self
    }

    /// Declared fill rule.
    #[must_use]
    pub const fn get_fill_rule(&self) -> FillRule {
        self.fill_rule
    }

    /// Optional nominal positive reference area for open zero-area marker shapes
    /// when scaled by `SizeMode::Area`.
    pub fn reference_area(mut self, area: f64) -> Result<Self> {
        if !area.is_finite() || area <= 0.0 {
            return Err(Error::Data(
                format!("path reference_area must be positive and finite; got {area}").into(),
            ));
        }
        self.reference_area = Some(area);
        Ok(self)
    }

    /// Configured nominal reference area, if any.
    #[must_use]
    pub const fn get_reference_area(&self) -> Option<f64> {
        self.reference_area
    }

    /// True if the path contains no commands.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Ordered vector commands.
    #[must_use]
    pub fn commands(&self) -> &[PathCommand] {
        &self.commands
    }

    /// All explicit directed [`ArcSegment`] entries contained in this path.
    #[must_use]
    pub fn arcs(&self) -> Vec<ArcSegment> {
        self.commands
            .iter()
            .filter_map(|cmd| match cmd {
                PathCommand::Arc(seg) => Some(*seg),
                _ => None,
            })
            .collect()
    }

    /// Convert to a `kurbo::BezPath` (unwrapped arcs become multi-turn cubics,
    /// continuing an open contour with `line_to` when a current point already exists).
    #[must_use]
    pub fn to_kurbo(&self) -> BezPath {
        let mut bez = BezPath::new();
        let mut has_current = false;
        for &cmd in &self.commands {
            match cmd {
                PathCommand::MoveTo(x, y) => {
                    bez.move_to(Point::new(x, y));
                    has_current = true;
                }
                PathCommand::LineTo(x, y) => {
                    bez.line_to(Point::new(x, y));
                    has_current = true;
                }
                PathCommand::QuadTo(cx, cy, x, y) => {
                    bez.quad_to(Point::new(cx, cy), Point::new(x, y));
                    has_current = true;
                }
                PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    bez.curve_to(Point::new(c1x, c1y), Point::new(c2x, c2y), Point::new(x, y));
                    has_current = true;
                }
                PathCommand::Arc(seg) => {
                    let start = seg.point_at(0.0);
                    let start_pt = Point::new(start.0, start.1);
                    if has_current {
                        let prev = bez.elements().last().and_then(PathEl::end_point);
                        if prev.is_none_or(|p| p.distance(start_pt) > 1e-12) {
                            bez.line_to(start_pt);
                        }
                    } else {
                        bez.move_to(start_pt);
                        has_current = true;
                    }
                    for (_, p1, p2, p3) in seg.to_cubics() {
                        bez.curve_to(
                            Point::new(p1.0, p1.1),
                            Point::new(p2.0, p2.1),
                            Point::new(p3.0, p3.1),
                        );
                    }
                }
                PathCommand::Close => {
                    bez.close_path();
                    has_current = false;
                }
            }
        }
        bez
    }

    /// Exact arc length (`r * |sweep_rad|` for [`ArcSegment`] commands; `kurbo`
    /// perimeter accuracy `1e-5` for Bézier/line commands).
    #[must_use]
    pub fn arc_length(&self) -> f64 {
        use kurbo::ParamCurveArclen as _;
        let mut total = 0.0_f64;
        let mut cur: Option<Point> = None;
        let mut start: Option<Point> = None;
        for &cmd in &self.commands {
            match cmd {
                PathCommand::MoveTo(x, y) => {
                    let p = Point::new(x, y);
                    cur = Some(p);
                    start = Some(p);
                }
                PathCommand::LineTo(x, y) => {
                    let p = Point::new(x, y);
                    if let Some(c) = cur {
                        total += c.distance(p);
                    }
                    cur = Some(p);
                }
                PathCommand::QuadTo(cx, cy, x, y) => {
                    let p = Point::new(x, y);
                    if let Some(c) = cur {
                        total += kurbo::QuadBez::new(c, Point::new(cx, cy), p).arclen(1e-6);
                    }
                    cur = Some(p);
                }
                PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    let p = Point::new(x, y);
                    if let Some(c) = cur {
                        total +=
                            kurbo::CubicBez::new(c, Point::new(c1x, c1y), Point::new(c2x, c2y), p)
                                .arclen(1e-6);
                    }
                    cur = Some(p);
                }
                PathCommand::Arc(seg) => {
                    let p0 = seg.point_at(0.0);
                    let p0_pt = Point::new(p0.0, p0.1);
                    if let Some(c) = cur {
                        total += c.distance(p0_pt);
                    } else {
                        start = Some(p0_pt);
                    }
                    total += seg.arc_length();
                    let p1 = seg.point_at(1.0);
                    cur = Some(Point::new(p1.0, p1.1));
                }
                PathCommand::Close => {
                    if let (Some(c), Some(s)) = (cur, start) {
                        total += c.distance(s);
                        cur = Some(s);
                    }
                }
            }
        }
        total
    }

    /// Exact tight bounding box `(min_x, min_y, max_x, max_y)` before stroking,
    /// or `None` when empty.
    #[must_use]
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        use kurbo::Shape as _;
        if self.commands.is_empty() {
            return None;
        }
        let bez = self.to_kurbo();
        if bez.elements().is_empty() {
            return None;
        }
        let bb = bez.bounding_box();
        if bb.x0.is_finite() && bb.y0.is_finite() && bb.x1.is_finite() && bb.y1.is_finite() {
            Some((bb.x0, bb.y0, bb.x1, bb.y1))
        } else {
            None
        }
    }

    /// Maximum axial distance from the declared origin `(0, 0)` to the outer
    /// curve bounds (used for `PointShape::Path` radius scaling without recentering).
    #[must_use]
    pub fn max_axial_extent_from_origin(&self) -> f64 {
        let Some((x0, y0, x1, y1)) = self.bounds() else {
            return 0.0;
        };
        x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs())
    }

    /// Fill-rule-aware unsigned area of closed contours (or configured `reference_area` when
    /// the path has zero filled area, e.g. an open stroke-only marker symbol).
    #[must_use]
    pub fn filled_area(&self) -> f64 {
        use kurbo::Shape as _;
        let bez = self.to_kurbo();
        let mut subpaths: Vec<(BezPath, f64)> = Vec::new();
        let mut current = BezPath::new();
        let mut closed = false;
        for el in bez.elements() {
            match *el {
                PathEl::MoveTo(p) => {
                    if closed && !current.elements().is_empty() {
                        let a = current.area();
                        subpaths.push((std::mem::take(&mut current), a));
                    } else {
                        current.truncate(0);
                    }
                    current.move_to(p);
                    closed = false;
                }
                PathEl::ClosePath => {
                    current.close_path();
                    closed = true;
                    let a = current.area();
                    subpaths.push((std::mem::take(&mut current), a));
                }
                other => current.push(other),
            }
        }
        let raw = if subpaths.is_empty() {
            0.0
        } else if subpaths.len() == 1 {
            subpaths[0].1.abs()
        } else {
            // Compute per-contour nesting depth using an interior/boundary representative point.
            let sample_point = |sp: &BezPath| -> Option<Point> {
                let bb = sp.bounding_box();
                let center = bb.center();
                if geometry::winding(sp, center) != 0 {
                    return Some(center);
                }
                sp.elements().iter().find_map(PathEl::end_point)
            };
            match self.fill_rule {
                FillRule::EvenOdd => {
                    let mut total = 0.0;
                    for (i, (sp_i, area_i)) in subpaths.iter().enumerate() {
                        let abs_a = area_i.abs();
                        if abs_a <= 1e-12 {
                            continue;
                        }
                        let depth = sample_point(sp_i).map_or(0_usize, |pt| {
                            subpaths
                                .iter()
                                .enumerate()
                                .filter(|&(j, (sp_j, area_j))| {
                                    j != i
                                        && area_j.abs() > abs_a
                                        && geometry::winding(sp_j, pt) != 0
                                })
                                .count()
                        });
                        if depth.is_multiple_of(2) {
                            total += abs_a;
                        } else {
                            total -= abs_a;
                        }
                    }
                    total.abs()
                }
                FillRule::NonZero => {
                    let mut total = 0.0;
                    for (i, (sp_i, area_i)) in subpaths.iter().enumerate() {
                        let abs_a = area_i.abs();
                        if abs_a <= 1e-12 {
                            continue;
                        }
                        let outer_winding = sample_point(sp_i).map_or(0_i32, |pt| {
                            subpaths
                                .iter()
                                .enumerate()
                                .filter(|&(j, (_, area_j))| j != i && area_j.abs() > abs_a)
                                .map(|(_, (sp_j, _))| geometry::winding(sp_j, pt))
                                .sum()
                        });
                        let self_sign = if *area_i >= 0.0 { 1 } else { -1 };
                        let was_filled = outer_winding != 0;
                        let now_filled = (outer_winding + self_sign) != 0;
                        match (was_filled, now_filled) {
                            (false, true) => total += abs_a,
                            (true, false) => total -= abs_a,
                            _ => {}
                        }
                    }
                    total.abs()
                }
            }
        };
        if raw > 1e-12 {
            raw
        } else {
            self.reference_area.unwrap_or(0.0)
        }
    }

    /// True if the path has at least one `Close` command.
    #[must_use]
    pub fn has_closed_contour(&self) -> bool {
        self.commands
            .iter()
            .any(|cmd| matches!(cmd, PathCommand::Close))
    }

    /// Transform this path using an affine callback (preserving exact `QuadTo`/`CubicTo`).
    #[must_use]
    pub fn map_affine(&self, map: impl Fn((f64, f64)) -> (f64, f64)) -> Self {
        self.try_map_affine(|p| Ok(map(p)), |_| Ok(()))
            .unwrap_or_else(|never: std::convert::Infallible| match never {})
    }

    pub(crate) fn try_map_affine<E>(
        &self,
        map: impl Fn((f64, f64)) -> std::result::Result<(f64, f64), E>,
        mut record: impl FnMut(std::ops::Range<usize>) -> std::result::Result<(), E>,
    ) -> std::result::Result<Self, E> {
        let mut out = Vec::with_capacity(self.commands.len());
        for &cmd in &self.commands {
            let first = out.len();
            match cmd {
                PathCommand::MoveTo(x, y) => {
                    let (nx, ny) = map((x, y))?;
                    out.push(PathCommand::MoveTo(nx, ny));
                }
                PathCommand::LineTo(x, y) => {
                    let (nx, ny) = map((x, y))?;
                    out.push(PathCommand::LineTo(nx, ny));
                }
                PathCommand::QuadTo(cx, cy, x, y) => {
                    let (ncx, ncy) = map((cx, cy))?;
                    let (nx, ny) = map((x, y))?;
                    out.push(PathCommand::QuadTo(ncx, ncy, nx, ny));
                }
                PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    let (nc1x, nc1y) = map((c1x, c1y))?;
                    let (nc2x, nc2y) = map((c2x, c2y))?;
                    let (nx, ny) = map((x, y))?;
                    out.push(PathCommand::CubicTo(nc1x, nc1y, nc2x, nc2y, nx, ny));
                }
                PathCommand::Arc(seg) => {
                    let start = map(seg.point_at(0.0))?;
                    let has_cur = matches!(
                        out.last(),
                        Some(
                            PathCommand::MoveTo(..)
                                | PathCommand::LineTo(..)
                                | PathCommand::QuadTo(..)
                                | PathCommand::CubicTo(..)
                                | PathCommand::Arc(..)
                        )
                    );
                    if has_cur {
                        out.push(PathCommand::LineTo(start.0, start.1));
                    } else {
                        out.push(PathCommand::MoveTo(start.0, start.1));
                    }
                    for (_, p1, p2, p3) in seg.to_cubics() {
                        let (q1, q2, q3) = (map(p1)?, map(p2)?, map(p3)?);
                        out.push(PathCommand::CubicTo(q1.0, q1.1, q2.0, q2.1, q3.0, q3.1));
                    }
                }
                PathCommand::Close => out.push(PathCommand::Close),
            }
            record(first..out.len())?;
        }
        Ok(Self {
            commands: out,
            fill_rule: self.fill_rule,
            reference_area: self.reference_area,
        })
    }

    /// Approximate a point callback by adaptive midpoint sampling. A sampled
    /// `None` breaks the contour. With no interval information, `tol_px` is
    /// a refinement target in CSS pixels, not a guaranteed error bound;
    /// unsampled extrema or gaps may be missed.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "adaptive subdivision across all PathCommand variants"
    )]
    pub fn project_nonlinear(
        &self,
        project: &impl Fn((f64, f64)) -> Option<(f64, f64)>,
        tol_px: f64,
        max_depth: u8,
    ) -> Self {
        let mut out = Vec::new();
        let mut cur: Option<(f64, f64)> = None;
        let mut start: Option<(f64, f64)> = None;
        let mut pen_down = false;

        let push_polyline =
            |pts: &[Option<(f64, f64)>], out: &mut Vec<PathCommand>, pen_down: &mut bool| {
                for pt in pts {
                    match *pt {
                        Some((px, py)) if px.is_finite() && py.is_finite() => {
                            if *pen_down {
                                out.push(PathCommand::LineTo(px, py));
                            } else {
                                out.push(PathCommand::MoveTo(px, py));
                                *pen_down = true;
                            }
                        }
                        _ => {
                            *pen_down = false;
                        }
                    }
                }
            };

        for &cmd in &self.commands {
            match cmd {
                PathCommand::MoveTo(x, y) => {
                    cur = Some((x, y));
                    start = Some((x, y));
                    if let Some((px, py)) = project((x, y)) {
                        out.push(PathCommand::MoveTo(px, py));
                        pen_down = true;
                    } else {
                        pen_down = false;
                    }
                }
                PathCommand::LineTo(x, y) => {
                    let p1 = (x, y);
                    if let Some(p0) = cur {
                        let mut sampled = Vec::new();
                        subdivide_param(
                            &|t| (p0.0 + t * (p1.0 - p0.0), p0.1 + t * (p1.1 - p0.1)),
                            project,
                            0.0,
                            1.0,
                            tol_px,
                            max_depth,
                            &mut sampled,
                        );
                        push_polyline(&sampled, &mut out, &mut pen_down);
                    }
                    cur = Some(p1);
                }
                PathCommand::QuadTo(cx, cy, x, y) => {
                    let p1 = (cx, cy);
                    let p2 = (x, y);
                    if let Some(p0) = cur {
                        let mut sampled = Vec::new();
                        subdivide_param(
                            &|t| {
                                let u = 1.0 - t;
                                (
                                    u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
                                    u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
                                )
                            },
                            project,
                            0.0,
                            1.0,
                            tol_px,
                            max_depth,
                            &mut sampled,
                        );
                        push_polyline(&sampled, &mut out, &mut pen_down);
                    }
                    cur = Some(p2);
                }
                PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    let p1 = (c1x, c1y);
                    let p2 = (c2x, c2y);
                    let p3 = (x, y);
                    if let Some(p0) = cur {
                        let mut sampled = Vec::new();
                        subdivide_param(
                            &|t| {
                                let u = 1.0 - t;
                                let u2 = u * u;
                                let t2 = t * t;
                                (
                                    u2 * u * p0.0
                                        + 3.0 * u2 * t * p1.0
                                        + 3.0 * u * t2 * p2.0
                                        + t2 * t * p3.0,
                                    u2 * u * p0.1
                                        + 3.0 * u2 * t * p1.1
                                        + 3.0 * u * t2 * p2.1
                                        + t2 * t * p3.1,
                                )
                            },
                            project,
                            0.0,
                            1.0,
                            tol_px,
                            max_depth,
                            &mut sampled,
                        );
                        push_polyline(&sampled, &mut out, &mut pen_down);
                    }
                    cur = Some(p3);
                }
                PathCommand::Arc(seg) => {
                    let arc_start = seg.point_at(0.0);
                    if let Some(prev) = cur {
                        if (prev.0 - arc_start.0).hypot(prev.1 - arc_start.1) > 1e-12 {
                            let mut conn = Vec::new();
                            subdivide_param(
                                &|t| {
                                    (
                                        prev.0 + t * (arc_start.0 - prev.0),
                                        prev.1 + t * (arc_start.1 - prev.1),
                                    )
                                },
                                project,
                                0.0,
                                1.0,
                                tol_px,
                                max_depth,
                                &mut conn,
                            );
                            push_polyline(&conn, &mut out, &mut pen_down);
                        }
                    } else {
                        pen_down = false;
                        start = Some(arc_start);
                    }
                    let sweep_abs = seg.sweep_radians().abs();
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "bounded 45-degree arc chunk count"
                    )]
                    let chunks = ((sweep_abs / std::f64::consts::FRAC_PI_4).ceil() as usize).max(1);
                    let mut sampled = Vec::new();
                    for k in 0..chunks {
                        #[expect(clippy::cast_precision_loss, reason = "bounded arc chunk count")]
                        let t0 = k as f64 / chunks as f64;
                        #[expect(clippy::cast_precision_loss, reason = "bounded arc chunk count")]
                        let t1 = (k + 1) as f64 / chunks as f64;
                        sampled.clear();
                        subdivide_param(
                            &|t| seg.point_at(t),
                            project,
                            t0,
                            t1,
                            tol_px,
                            max_depth,
                            &mut sampled,
                        );
                        push_polyline(&sampled, &mut out, &mut pen_down);
                    }
                    cur = Some(seg.point_at(1.0));
                }
                PathCommand::Close => {
                    if let (Some(p0), Some(p1)) = (cur, start) {
                        if (p0.0 - p1.0).hypot(p0.1 - p1.1) > 1e-12 {
                            let mut sampled = Vec::new();
                            subdivide_param(
                                &|t| (p0.0 + t * (p1.0 - p0.0), p0.1 + t * (p1.1 - p0.1)),
                                project,
                                0.0,
                                1.0,
                                tol_px,
                                max_depth,
                                &mut sampled,
                            );
                            push_polyline(&sampled, &mut out, &mut pen_down);
                        }
                        if pen_down {
                            out.push(PathCommand::Close);
                        }
                        cur = Some(p1);
                    }
                    pen_down = false;
                }
            }
        }
        Self {
            commands: out,
            fill_rule: self.fill_rule,
            reference_area: self.reference_area,
        }
    }

    /// Format this path into canonical SVG `d="..."` syntax (already in top-down CSS px).
    #[must_use]
    pub fn to_svg_d(&self) -> String {
        let mut out = String::new();
        let bez = self.to_kurbo();
        for el in bez.elements() {
            if !out.is_empty() {
                out.push(' ');
            }
            match *el {
                PathEl::MoveTo(p) => {
                    let _ = write!(out, "M {} {}", fmt_coord(p.x), fmt_coord(p.y));
                }
                PathEl::LineTo(p) => {
                    let _ = write!(out, "L {} {}", fmt_coord(p.x), fmt_coord(p.y));
                }
                PathEl::QuadTo(c, p) => {
                    let _ = write!(
                        out,
                        "Q {} {} {} {}",
                        fmt_coord(c.x),
                        fmt_coord(c.y),
                        fmt_coord(p.x),
                        fmt_coord(p.y)
                    );
                }
                PathEl::CurveTo(c1, c2, p) => {
                    let _ = write!(
                        out,
                        "C {} {} {} {} {} {}",
                        fmt_coord(c1.x),
                        fmt_coord(c1.y),
                        fmt_coord(c2.x),
                        fmt_coord(c2.y),
                        fmt_coord(p.x),
                        fmt_coord(p.y)
                    );
                }
                PathEl::ClosePath => out.push('Z'),
            }
        }
        out
    }

    /// Test membership in the fill under `rule`, implicitly closing open
    /// contours. A horizontal ray counts the lower y endpoint of each
    /// traversal and excludes the higher one.
    #[must_use]
    pub fn contains_point(&self, pt: (f64, f64), rule: FillRule) -> bool {
        if self.commands.is_empty() || !pt.0.is_finite() || !pt.1.is_finite() {
            return false;
        }
        let closed = geometry::close_for_fill(&self.to_kurbo());
        geometry::contains(&closed, rule, Point::new(pt.0, pt.1))
    }

    /// Minimum Euclidean distance from `pt` to any segment/curve of this path.
    #[must_use]
    pub fn distance_to_stroke(&self, pt: (f64, f64)) -> f64 {
        use kurbo::ParamCurveNearest as _;
        let q = Point::new(pt.0, pt.1);
        let mut best_sq = f64::INFINITY;
        for seg in self.to_kurbo().segments() {
            let near = seg.nearest(q, 1e-4);
            if near.distance_sq < best_sq {
                best_sq = near.distance_sq;
            }
        }
        best_sq.sqrt()
    }
}

pub(crate) fn fmt_coord(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        (v * 1e6).round() / 1e6
    }
}

fn subdivide_param(
    eval: &impl Fn(f64) -> (f64, f64),
    project: &impl Fn((f64, f64)) -> Option<(f64, f64)>,
    t0: f64,
    t1: f64,
    tol_px: f64,
    depth: u8,
    out: &mut Vec<Option<(f64, f64)>>,
) {
    let p0 = project(eval(t0));
    let p1 = project(eval(t1));
    let tm = f64::midpoint(t0, t1);
    let pm = project(eval(tm));
    let need_split = if depth == 0 {
        false
    } else {
        match (p0, pm, p1) {
            (Some(a), Some(m), Some(b)) => {
                let err = point_to_segment_dist(m, a, b);
                // Always subdivide at least once when depth >= 6 to catch inflection/log curves
                err > tol_px || (depth >= 7 && (b.0 - a.0).hypot(b.1 - a.1) > 4.0)
            }
            (None, None, None) => depth >= 6,
            _ => true,
        }
    };
    if need_split {
        subdivide_param(eval, project, t0, tm, tol_px, depth - 1, out);
        subdivide_param(eval, project, tm, t1, tol_px, depth - 1, out);
    } else {
        if out.is_empty() {
            out.push(p0);
        }
        out.push(pm);
        out.push(p1);
    }
}

fn point_to_segment_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-18 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len_sq;
    let t = t.clamp(0.0, 1.0);
    let proj_x = a.0 + t * dx;
    let proj_y = a.1 + t * dy;
    (p.0 - proj_x).hypot(p.1 - proj_y)
}

/// A 2D polygon defined by an exterior linear ring and zero or more interior holes.
#[derive(Debug, Clone)]
pub struct Polygon {
    exterior: Vec<(f64, f64)>,
    holes: Vec<Vec<(f64, f64)>>,
    fill_rule: FillRule,
}

impl PartialEq for Polygon {
    fn eq(&self, other: &Self) -> bool {
        ring_eq(&self.exterior, &other.exterior)
            && self.holes.len() == other.holes.len()
            && self
                .holes
                .iter()
                .zip(&other.holes)
                .all(|(a, b)| ring_eq(a, b))
            && self.fill_rule == other.fill_rule
    }
}
impl Eq for Polygon {}

fn ring_eq(a: &[(f64, f64)], b: &[(f64, f64)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| canon_bits(p.0) == canon_bits(q.0) && canon_bits(p.1) == canon_bits(q.1))
}

fn validate_ring(
    points: impl IntoIterator<Item = (f64, f64)>,
    label: &str,
) -> Result<Vec<(f64, f64)>> {
    let mut ring = Vec::new();
    for pt in points {
        ring.push(check_finite_pair(pt, label)?);
    }
    if ring.len() < 3 {
        return Err(Error::Data(
            format!("{label} requires at least 3 vertices; got {}", ring.len()).into(),
        ));
    }
    Ok(ring)
}

impl Polygon {
    /// Construct a polygon from a finite exterior ring of at least 3 vertices.
    pub fn new(exterior: impl IntoIterator<Item = (f64, f64)>) -> Result<Self> {
        Ok(Self {
            exterior: validate_ring(exterior, "polygon exterior ring")?,
            holes: Vec::new(),
            fill_rule: FillRule::EvenOdd,
        })
    }

    /// Add one interior hole ring (at least 3 finite vertices).
    pub fn hole(mut self, ring: impl IntoIterator<Item = (f64, f64)>) -> Result<Self> {
        self.holes.push(validate_ring(ring, "polygon hole ring")?);
        Ok(self)
    }

    /// Add multiple interior hole rings.
    pub fn holes<R>(mut self, rings: impl IntoIterator<Item = R>) -> Result<Self>
    where
        R: IntoIterator<Item = (f64, f64)>,
    {
        for ring in rings {
            self = self.hole(ring)?;
        }
        Ok(self)
    }

    /// Set the fill rule (`EvenOdd` by default so holes punch out regardless of winding).
    #[must_use]
    pub const fn fill_rule(mut self, rule: FillRule) -> Self {
        self.fill_rule = rule;
        self
    }

    /// Exterior ring vertices.
    #[must_use]
    pub fn exterior(&self) -> &[(f64, f64)] {
        &self.exterior
    }

    /// Interior hole rings.
    #[must_use]
    pub fn hole_rings(&self) -> &[Vec<(f64, f64)>] {
        &self.holes
    }

    /// Declared fill rule.
    #[must_use]
    pub const fn get_fill_rule(&self) -> FillRule {
        self.fill_rule
    }

    /// Convert this polygon and all its holes into a closed multi-contour [`Path2D`].
    #[must_use]
    pub fn to_path2d(&self) -> Path2D {
        let mut path = Path2D::new().fill_rule(self.fill_rule);
        append_closed_ring(&mut path.commands, &self.exterior);
        for hole in &self.holes {
            append_closed_ring(&mut path.commands, hole);
        }
        path
    }
}

fn append_closed_ring(commands: &mut Vec<PathCommand>, ring: &[(f64, f64)]) {
    if let Some((&(x0, y0), rest)) = ring.split_first() {
        commands.push(PathCommand::MoveTo(x0, y0));
        for &(x, y) in rest {
            commands.push(PathCommand::LineTo(x, y));
        }
        commands.push(PathCommand::Close);
    }
}

/// A collection of zero or more 2D [`Polygon`] regions (allowing explicit empty regions).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MultiPolygon {
    polygons: Vec<Polygon>,
    fill_rule: FillRule,
}

impl MultiPolygon {
    /// Construct a multi-polygon region (may be empty for an explicit empty clip/area).
    #[must_use]
    pub fn new(polygons: impl IntoIterator<Item = Polygon>) -> Self {
        Self {
            polygons: polygons.into_iter().collect(),
            fill_rule: FillRule::EvenOdd,
        }
    }

    /// Override the fill rule.
    #[must_use]
    pub const fn fill_rule(mut self, rule: FillRule) -> Self {
        self.fill_rule = rule;
        self
    }

    /// Member polygons.
    #[must_use]
    pub fn polygons(&self) -> &[Polygon] {
        &self.polygons
    }

    /// True when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.polygons.is_empty()
    }

    /// Declared fill rule.
    #[must_use]
    pub const fn get_fill_rule(&self) -> FillRule {
        self.fill_rule
    }

    /// Convert to a multi-contour [`Path2D`].
    #[must_use]
    pub fn to_path2d(&self) -> Path2D {
        let mut path = Path2D::new().fill_rule(self.fill_rule);
        for poly in &self.polygons {
            append_closed_ring(&mut path.commands, &poly.exterior);
            for hole in &poly.holes {
                append_closed_ring(&mut path.commands, hole);
            }
        }
        path
    }
}

impl From<Polygon> for MultiPolygon {
    fn from(polygon: Polygon) -> Self {
        let rule = polygon.fill_rule;
        Self {
            polygons: vec![polygon],
            fill_rule: rule,
        }
    }
}

/// Keyed collection of 2D multi-polygons preserving per-key holes and multi-face identity.
#[derive(Debug, Clone)]
pub struct KeyedPolygons {
    keys: RawKeyValues,
    polygons: Vec<MultiPolygon>,
    unit: Option<Unit>,
}

// The name of a source column is independent of its geometric keys.
impl PartialEq for KeyedPolygons {
    fn eq(&self, other: &Self) -> bool {
        self.keys.iter().eq(other.keys.iter())
            && self.polygons == other.polygons
            && self.unit == other.unit
    }
}
impl Eq for KeyedPolygons {}

fn validate_unique_geometry_keys(keys: &RawKeyValues, label: &str) -> Result<()> {
    if keys.has_nulls() {
        return Err(Error::Data(
            format!("{label} keys must not contain missing values").into(),
        ));
    }
    if keys.levels().len() != keys.len() {
        return Err(Error::Data(
            format!("{label} keys must be unique without duplicates").into(),
        ));
    }
    Ok(())
}

impl KeyedPolygons {
    /// Construct keyed multi-polygons with unique set keys and one [`MultiPolygon`] per key.
    pub fn new<I, P>(keys: RawKeyValues, polygons: I) -> Result<Self>
    where
        I: IntoIterator<Item = P>,
        P: Into<MultiPolygon>,
    {
        validate_unique_geometry_keys(&keys, "keyed_polygons")?;
        let polygons: Vec<MultiPolygon> = polygons
            .into_iter()
            .take(keys.len().saturating_add(1))
            .map(Into::into)
            .collect();
        if keys.len() != polygons.len() {
            return Err(Error::Data(
                format!(
                    "keyed_polygons requires one MultiPolygon per key: got {} keys and {} polygons",
                    keys.len(),
                    polygons.len()
                )
                .into(),
            ));
        }
        Ok(Self {
            keys,
            polygons,
            unit: None,
        })
    }

    /// Attach a common planar coordinate unit to every polygon.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        self.unit = Some(unit.into_unit()?);
        Ok(self)
    }

    /// Original ordered set keys.
    #[must_use]
    pub fn keys(&self) -> &RawKeyValues {
        &self.keys
    }

    /// Per-key multi-polygons aligned with [`Self::keys`].
    #[must_use]
    pub fn polygons(&self) -> &[MultiPolygon] {
        &self.polygons
    }

    /// Common planar unit, if declared.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }

    /// Number of keyed polygon entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.polygons.len()
    }

    /// True when no keyed polygons are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.polygons.is_empty()
    }

    /// Look up the [`MultiPolygon`] bound to `key` by exact key identity.
    #[must_use]
    pub fn get(&self, key: &RawKey) -> Option<&MultiPolygon> {
        (0..self.keys.len())
            .find(|&i| self.keys.get(i).flatten() == Some(key))
            .map(|i| &self.polygons[i])
    }

    /// Convert all keyed polygons into a single multi-contour [`Path2D`].
    #[must_use]
    pub fn to_path2d(&self) -> Path2D {
        let mut path = Path2D::new().fill_rule(FillRule::EvenOdd);
        for mp in &self.polygons {
            for poly in &mp.polygons {
                append_closed_ring(&mut path.commands, &poly.exterior);
                for hole in &poly.holes {
                    append_closed_ring(&mut path.commands, hole);
                }
            }
        }
        path
    }
}

/// Keyed collection of analytic 2D ellipses (circles are ellipses with equal semi-axes).
///
/// Rotation angles are measured in mathematical degrees counter-clockwise from `+x` toward `+y`.
#[derive(Debug, Clone)]
pub struct KeyedEllipses {
    keys: RawKeyValues,
    centers: NdArray<f64, 2>,
    semi_axes: NdArray<f64, 2>,
    rotation_deg: NumericValues,
    unit: Option<Unit>,
}

impl PartialEq for KeyedEllipses {
    fn eq(&self, other: &Self) -> bool {
        if !self.keys.iter().eq(other.keys.iter()) || self.unit != other.unit {
            return false;
        }
        if self.centers.shape() != other.centers.shape()
            || self.semi_axes.shape() != other.semi_axes.shape()
            || self.rotation_deg.len() != other.rotation_deg.len()
        {
            return false;
        }
        let array_eq = |a: &NdArray<f64, 2>, b: &NdArray<f64, 2>| {
            a.iter()
                .zip(b.iter())
                .all(|(x, y)| x.copied().map(canon_bits) == y.copied().map(canon_bits))
        };
        let rot_eq = (0..self.rotation_deg.len()).all(|i| {
            self.rotation_deg.get(i).flatten().map(canon_bits)
                == other.rotation_deg.get(i).flatten().map(canon_bits)
        });
        array_eq(&self.centers, &other.centers)
            && array_eq(&self.semi_axes, &other.semi_axes)
            && rot_eq
    }
}
impl Eq for KeyedEllipses {}

impl KeyedEllipses {
    /// Construct keyed analytic ellipses from unique keys, `[n, 2]` centers,
    /// `[n, 2]` strictly positive semi-axes, and `n` rotation angles in degrees.
    pub fn new(
        keys: RawKeyValues,
        centers: NdArray<f64, 2>,
        semi_axes: NdArray<f64, 2>,
        rotation_deg: NumericValues,
    ) -> Result<Self> {
        validate_unique_geometry_keys(&keys, "keyed_ellipses")?;
        let n = keys.len();
        if centers.shape() != [n, 2] {
            return Err(Error::Data(
                format!(
                    "keyed_ellipses centers must have shape [{n}, 2]; got {:?}",
                    centers.shape()
                )
                .into(),
            ));
        }
        if semi_axes.shape() != [n, 2] {
            return Err(Error::Data(
                format!(
                    "keyed_ellipses semi_axes must have shape [{n}, 2]; got {:?}",
                    semi_axes.shape()
                )
                .into(),
            ));
        }
        if rotation_deg.get_unit().is_some() {
            return Err(Error::Data(
                "rotation_deg requires numeric degrees without an attached unit".into(),
            ));
        }
        if rotation_deg.len() != n {
            return Err(Error::Data(
                format!(
                    "keyed_ellipses rotation_deg must have length {n}; got {}",
                    rotation_deg.len()
                )
                .into(),
            ));
        }
        for i in 0..n {
            crate::operation::checkpoint()?;
            let cx = centers.get([i, 0]).flatten().copied().ok_or_else(|| {
                Error::Data(format!("keyed_ellipses center[{i}, 0] is missing").into())
            })?;
            let cy = centers.get([i, 1]).flatten().copied().ok_or_else(|| {
                Error::Data(format!("keyed_ellipses center[{i}, 1] is missing").into())
            })?;
            if !cx.is_finite() || !cy.is_finite() {
                return Err(Error::Data(
                    format!("keyed_ellipses center[{i}] must be finite; got ({cx}, {cy})").into(),
                ));
            }
            let rx = semi_axes.get([i, 0]).flatten().copied().ok_or_else(|| {
                Error::Data(format!("keyed_ellipses semi_axes[{i}, 0] is missing").into())
            })?;
            let ry = semi_axes.get([i, 1]).flatten().copied().ok_or_else(|| {
                Error::Data(format!("keyed_ellipses semi_axes[{i}, 1] is missing").into())
            })?;
            if !rx.is_finite() || !ry.is_finite() || rx <= 0.0 || ry <= 0.0 {
                return Err(Error::Data(
                    format!(
                        "keyed_ellipses semi_axes[{i}] must be finite and strictly positive; got ({rx}, {ry})"
                    )
                    .into(),
                ));
            }
            let deg = rotation_deg.get(i).flatten().ok_or_else(|| {
                Error::Data(format!("keyed_ellipses rotation_deg[{i}] is missing").into())
            })?;
            if !deg.is_finite() {
                return Err(Error::Data(
                    format!("keyed_ellipses rotation_deg[{i}] must be finite; got {deg}").into(),
                ));
            }
        }
        Ok(Self {
            keys,
            centers,
            semi_axes,
            rotation_deg,
            unit: None,
        })
    }

    /// Attach a common planar coordinate unit to all ellipses.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        self.unit = Some(unit.into_unit()?);
        Ok(self)
    }

    /// Original ordered set keys.
    #[must_use]
    pub fn keys(&self) -> &RawKeyValues {
        &self.keys
    }

    /// `[n, 2]` ellipse centers `(cx, cy)`.
    #[must_use]
    pub fn centers(&self) -> &NdArray<f64, 2> {
        &self.centers
    }

    /// `[n, 2]` positive ellipse semi-axes `(rx, ry)`.
    #[must_use]
    pub fn semi_axes(&self) -> &NdArray<f64, 2> {
        &self.semi_axes
    }

    /// Rotation angles in mathematical degrees (CCW from `+x` toward `+y`).
    #[must_use]
    pub fn rotation_deg(&self) -> &NumericValues {
        &self.rotation_deg
    }

    /// Common planar unit, if declared.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }

    /// Number of keyed ellipses.
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// True when no ellipses are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Read `(cx, cy, rx, ry, rotation_deg)` at index `i`.
    #[must_use]
    pub fn get_params(&self, index: usize) -> Option<(f64, f64, f64, f64, f64)> {
        if index >= self.len() {
            return None;
        }
        Some((
            self.centers.get([index, 0])?.copied()?,
            self.centers.get([index, 1])?.copied()?,
            self.semi_axes.get([index, 0])?.copied()?,
            self.semi_axes.get([index, 1])?.copied()?,
            self.rotation_deg.get(index)??,
        ))
    }

    /// Convert all ellipses into closed smooth 4-cubic-arc contours in [`Path2D`].
    #[must_use]
    pub fn to_path2d(&self) -> Path2D {
        let mut path = Path2D::new().fill_rule(FillRule::NonZero);
        for i in 0..self.len() {
            if let Some((cx, cy, rx, ry, deg)) = self.get_params(i) {
                append_analytic_ellipse(&mut path.commands, cx, cy, rx, ry, deg);
            }
        }
        path
    }
}

/// Append a smooth closed 4-cubic-arc contour for an analytic ellipse.
pub(crate) fn append_analytic_ellipse(
    commands: &mut Vec<PathCommand>,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    rotation_deg: f64,
) {
    // Optimal quarter-circle cubic Bezier handle factor: (4/3) * tan(pi / 8).
    const K: f64 = 0.552_284_749_830_793_6;
    let rad = (rotation_deg % 360.0).to_radians();
    let (sin_t, cos_t) = rad.sin_cos();
    let pt = |lx: f64, ly: f64| -> (f64, f64) {
        (cx + lx * cos_t - ly * sin_t, cy + lx * sin_t + ly * cos_t)
    };
    let p0 = pt(rx, 0.0);
    let c01 = pt(rx, ry * K);
    let c02 = pt(rx * K, ry);
    let p1 = pt(0.0, ry);
    let c11 = pt(-rx * K, ry);
    let c12 = pt(-rx, ry * K);
    let p2 = pt(-rx, 0.0);
    let c21 = pt(-rx, -ry * K);
    let c22 = pt(-rx * K, -ry);
    let p3 = pt(0.0, -ry);
    let c31 = pt(rx * K, -ry);
    let c32 = pt(rx, -ry * K);
    commands.push(PathCommand::MoveTo(p0.0, p0.1));
    commands.push(PathCommand::CubicTo(c01.0, c01.1, c02.0, c02.1, p1.0, p1.1));
    commands.push(PathCommand::CubicTo(c11.0, c11.1, c12.0, c12.1, p2.0, p2.1));
    commands.push(PathCommand::CubicTo(c21.0, c21.1, c22.0, c22.1, p3.0, p3.1));
    commands.push(PathCommand::CubicTo(c31.0, c31.1, c32.0, c32.1, p0.0, p0.1));
    commands.push(PathCommand::Close);
}

/// Unified 2D geometric value accepted by fills, clips (`DataClip::path`),
/// Euler/Venn boundaries, and direct placement.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Geometry2D {
    /// Arbitrary curved/linear multi-contour path.
    Path(Path2D),
    /// Single polygon with optional holes.
    Polygon(Polygon),
    /// Collection of polygons with optional holes (may be empty).
    MultiPolygon(MultiPolygon),
    /// Aligned x and y columns.
    Points(Box<[AxisValues; 2]>),
    /// Aligned x0, y0, x1, y1 columns.
    Segments(Box<[AxisValues; 4]>),
    /// Aligned x0, x1, y0, y1 edges (absolute coordinates).
    Rects(Box<[AxisValues; 4]>),
    /// One independent record per path, including open and mixed contours.
    Paths(Arc<[Path2D]>),
    /// One independent record per supplied polygon, retaining its holes.
    Polygons(Arc<MultiPolygon>),
    /// Keyed collection of multi-polygons preserving per-key holes and multi-face identity.
    KeyedPolygons(Box<KeyedPolygons>),
    /// Keyed collection of analytic ellipses (circles have equal semi-axes).
    KeyedEllipses(Box<KeyedEllipses>),
}

impl Geometry2D {
    /// Construct a keyed multi-polygon geometry.
    pub fn keyed_polygons<I, P>(keys: RawKeyValues, polygons: I) -> Result<Self>
    where
        I: IntoIterator<Item = P>,
        P: Into<MultiPolygon>,
    {
        Ok(Self::KeyedPolygons(Box::new(KeyedPolygons::new(
            keys, polygons,
        )?)))
    }

    /// Construct a keyed analytic ellipse geometry.
    pub fn keyed_ellipses(
        keys: RawKeyValues,
        centers: NdArray<f64, 2>,
        semi_axes: NdArray<f64, 2>,
        rotation_deg: NumericValues,
    ) -> Result<Self> {
        Ok(Self::KeyedEllipses(Box::new(KeyedEllipses::new(
            keys,
            centers,
            semi_axes,
            rotation_deg,
        )?)))
    }

    /// Attach a common planar coordinate unit to a keyed geometry.
    pub fn unit(self, unit: impl IntoUnit) -> Result<Self> {
        match self {
            Self::KeyedPolygons(kp) => Ok(Self::KeyedPolygons(Box::new(kp.unit(unit)?))),
            Self::KeyedEllipses(ke) => Ok(Self::KeyedEllipses(Box::new(ke.unit(unit)?))),
            _ => Err(Error::Data(
                "Geometry2D::unit is only supported for keyed_polygons and keyed_ellipses".into(),
            )),
        }
    }

    /// Borrow keyed polygon data when this geometry is [`Geometry2D::KeyedPolygons`].
    #[must_use]
    pub fn get_keyed_polygons(&self) -> Option<&KeyedPolygons> {
        match self {
            Self::KeyedPolygons(kp) => Some(kp.as_ref()),
            _ => None,
        }
    }

    /// Borrow keyed analytic ellipse data when this geometry is [`Geometry2D::KeyedEllipses`].
    #[must_use]
    pub fn get_keyed_ellipses(&self) -> Option<&KeyedEllipses> {
        match self {
            Self::KeyedEllipses(ke) => Some(ke.as_ref()),
            _ => None,
        }
    }

    /// Borrow the common planar unit if present on a keyed geometry.
    #[must_use]
    pub fn get_unit(&self) -> Option<&Unit> {
        match self {
            Self::KeyedPolygons(kp) => kp.get_unit(),
            Self::KeyedEllipses(ke) => ke.get_unit(),
            _ => None,
        }
    }

    /// Maximum number of independent records in one supplied geometry layer.
    pub const MAX_RECORDS: usize = 1_000_000;

    /// Maximum total path commands or polygon vertices in one record batch.
    pub const MAX_COMPLEXITY: usize = 8_000_000;

    /// Bind a pair of aligned coordinate columns.
    pub fn points(x: impl Into<AxisValues>, y: impl Into<AxisValues>) -> Result<Self> {
        Self::Points(Box::new([x.into(), y.into()])).checked()
    }

    /// Bind independent segment endpoints.
    pub fn segments(
        x0: impl Into<AxisValues>,
        y0: impl Into<AxisValues>,
        x1: impl Into<AxisValues>,
        y1: impl Into<AxisValues>,
    ) -> Result<Self> {
        Self::Segments(Box::new([x0.into(), y0.into(), x1.into(), y1.into()])).checked()
    }

    /// Bind absolute rectangle edges, grouped by axis.
    pub fn rects(
        x0: impl Into<AxisValues>,
        x1: impl Into<AxisValues>,
        y0: impl Into<AxisValues>,
        y1: impl Into<AxisValues>,
    ) -> Result<Self> {
        Self::Rects(Box::new([x0.into(), x1.into(), y0.into(), y1.into()])).checked()
    }

    /// Keep independent pen traversals in their original order.
    #[must_use]
    pub fn paths(paths: Vec<Path2D>) -> Self {
        Self::Paths(paths.into())
    }

    /// Keep faces in source order, without merging or repairing rings.
    #[must_use]
    pub fn polygons(polygons: MultiPolygon) -> Self {
        Self::Polygons(Arc::new(polygons))
    }

    fn checked(self) -> Result<Self> {
        self.validate()?;
        Ok(self)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        crate::operation::check()?;
        if self.len() > Self::MAX_RECORDS {
            return Err(Error::Data("geometry exceeds one million records".into()));
        }
        let mut remaining = Self::MAX_COMPLEXITY;
        let mut charge = |size: usize| -> Result<()> {
            crate::operation::check()?;
            remaining = remaining.checked_sub(size).ok_or_else(|| {
                Error::Data("geometry exceeds eight million commands or vertices".into())
            })?;
            Ok(())
        };
        match self {
            Self::Paths(paths) => {
                for path in paths.iter() {
                    charge(path.commands().len())?;
                }
            }
            Self::Polygons(mp) => {
                for face in mp.polygons() {
                    charge(face.exterior().len())?;
                    for hole in face.hole_rings() {
                        charge(hole.len())?;
                    }
                }
            }
            _ => {}
        }
        for (name, column) in self.columns() {
            if column.len() != self.len() {
                return Err(Error::Data(
                    format!(
                        "geometry.{name} has {} rows; expected {}",
                        column.len(),
                        self.len()
                    )
                    .into(),
                ));
            }
            if let AxisValues::Numeric(values) = column {
                for (slot, v) in values.iter().enumerate() {
                    if slot.is_multiple_of(1024) {
                        crate::operation::checkpoint()?;
                    }
                    if v.is_some_and(|value| !value.is_finite()) {
                        return Err(Error::Data(
                            format!("geometry.{name} row_slot({slot}) must be finite").into(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Named source columns, in constructor order. Inline paths and rings
    /// have no column bindings.
    pub fn columns(&self) -> impl Iterator<Item = (&'static str, &AxisValues)> {
        let (names, cols): (&[&str], &[AxisValues]) = match self {
            Self::Points(v) => (&["x", "y"], v.as_slice()),
            Self::Segments(v) => (&["x0", "y0", "x1", "y1"], v.as_slice()),
            Self::Rects(v) => (&["x0", "x1", "y0", "y1"], v.as_slice()),
            Self::Paths(_)
            | Self::Polygons(_)
            | Self::Path(_)
            | Self::Polygon(_)
            | Self::MultiPolygon(_)
            | Self::KeyedPolygons(_)
            | Self::KeyedEllipses(_) => (&[], &[]),
        };
        names.iter().copied().zip(cols)
    }

    /// Original record count, independent of ink, holes and path command counts.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Points(v) => v[0].len(),
            Self::Segments(v) | Self::Rects(v) => v[0].len(),
            Self::Paths(v) => v.len(),
            Self::Polygons(v) => v.polygons().len(),
            Self::Path(_) | Self::MultiPolygon(_) => usize::from(!self.is_empty()),
            Self::Polygon(_) => 1,
            Self::KeyedPolygons(v) => v.len(),
            Self::KeyedEllipses(v) => v.len(),
        }
    }

    pub(crate) fn inherit_units(&mut self, units: [Option<&crate::units::Unit>; 2]) {
        let (axes, columns): (&[usize], &mut [AxisValues]) = match self {
            Self::Points(v) => (&[0, 1], v.as_mut_slice()),
            Self::Segments(v) => (&[0, 1, 0, 1], v.as_mut_slice()),
            Self::Rects(v) => (&[0, 0, 1, 1], v.as_mut_slice()),
            _ => return,
        };
        for (&side, column) in axes.iter().zip(columns) {
            if let (Some(unit), AxisValues::Numeric(v)) = (units[side], column) {
                if v.get_unit().is_none() || v.unspecified_temperature() {
                    *v = v.with_default_unit(unit);
                }
            }
        }
    }

    pub(crate) const fn independent(&self) -> bool {
        matches!(self, Self::Paths(_) | Self::Polygons(_))
    }

    pub(crate) fn record_path(&self, slot: usize) -> Result<std::borrow::Cow<'_, Path2D>> {
        use std::borrow::Cow;
        match self {
            Self::Paths(paths) => paths.get(slot).map(Cow::Borrowed),
            Self::Polygons(faces) => faces
                .polygons()
                .get(slot)
                .map(|face| Cow::Owned(face.to_path2d().fill_rule(faces.get_fill_rule()))),
            _ => None,
        }
        .ok_or_else(|| Error::Data(format!("no geometry record at row_slot({slot})").into()))
    }

    pub(crate) fn map_faces(
        &mut self,
        map: impl Fn((f64, f64)) -> Result<(f64, f64)>,
    ) -> Result<()> {
        if let Self::Polygons(faces) = self {
            for face in &mut Arc::make_mut(faces).polygons {
                for ring in std::iter::once(&mut face.exterior).chain(&mut face.holes) {
                    for p in ring {
                        crate::operation::check()?;
                        *p = map(*p)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// True if the geometry contains no records or contours.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Path(p) => p.is_empty(),
            Self::Polygon(_) => false,
            Self::MultiPolygon(mp) => mp.is_empty(),
            Self::KeyedPolygons(kp) => kp.is_empty(),
            Self::KeyedEllipses(ke) => ke.is_empty(),
            Self::Points(v) => v[0].is_empty(),
            Self::Segments(v) | Self::Rects(v) => v[0].is_empty(),
            Self::Paths(v) => v.is_empty(),
            Self::Polygons(v) => v.is_empty(),
        }
    }

    /// Declared fill rule.
    #[must_use]
    pub fn fill_rule(&self) -> FillRule {
        match self {
            Self::Path(p) => p.get_fill_rule(),
            Self::Polygon(p) => p.get_fill_rule(),
            Self::MultiPolygon(mp) => mp.get_fill_rule(),
            Self::KeyedPolygons(_) => FillRule::EvenOdd,
            Self::KeyedEllipses(_) => FillRule::NonZero,
            Self::Polygons(mp) => mp.fill_rule,
            Self::Points(_) | Self::Segments(_) | Self::Rects(_) | Self::Paths(_) => {
                FillRule::NonZero
            }
        }
    }

    /// Convert losslessly into a [`Path2D`] (preserving curves and holes).
    /// Columns need their own projection and independent paths have distinct
    /// paint boundaries. Neither can be used as a single clip contour.
    pub fn to_path2d(&self) -> Result<Path2D> {
        match self {
            Self::KeyedPolygons(v) => Ok(v.to_path2d()),
            Self::KeyedEllipses(v) => Ok(v.to_path2d()),
            Self::Path(p) => Ok(p.clone()),
            Self::Polygon(p) => Ok(p.to_path2d()),
            Self::MultiPolygon(mp) => Ok(mp.to_path2d()),
            Self::Polygons(mp) => {
                self.validate()?;
                Ok(mp.to_path2d())
            }
            Self::Paths(paths) if paths.len() == 1 => Ok(paths[0].clone()),
            Self::Points(_) | Self::Segments(_) | Self::Rects(_) | Self::Paths(_) => {
                Err(Error::Data(
                    "expected one path or polygon region; use geometry for columnar shapes or independent paths"
                        .into(),
                ))
            }
        }
    }
}

impl From<Path2D> for Geometry2D {
    fn from(value: Path2D) -> Self {
        Self::Path(value)
    }
}
impl From<Polygon> for Geometry2D {
    fn from(value: Polygon) -> Self {
        Self::Polygon(value)
    }
}
impl From<MultiPolygon> for Geometry2D {
    fn from(value: MultiPolygon) -> Self {
        Self::MultiPolygon(value)
    }
}
impl From<KeyedPolygons> for Geometry2D {
    fn from(value: KeyedPolygons) -> Self {
        Self::KeyedPolygons(Box::new(value))
    }
}
impl From<KeyedEllipses> for Geometry2D {
    fn from(value: KeyedEllipses) -> Self {
        Self::KeyedEllipses(Box::new(value))
    }
}

/// Open curvature connector parameters matching `grid::curveGrob` (`27cb`).
///
/// Defaults match `curvature = 0.5`, `angle = 90.0`, `control_point_count = 5`,
/// `square = false`, `inflect = false`, constructed after projection
/// (`LineSpace::Projected`).
#[derive(Debug, Clone, Copy)]
pub struct CurveShape {
    curvature: f64,
    angle: f64,
    control_point_count: usize,
    square: bool,
    inflect: bool,
    space: LineSpace,
}

impl PartialEq for CurveShape {
    fn eq(&self, other: &Self) -> bool {
        canon_bits(self.curvature) == canon_bits(other.curvature)
            && canon_bits(self.angle) == canon_bits(other.angle)
            && self.control_point_count == other.control_point_count
            && self.square == other.square
            && self.inflect == other.inflect
            && self.space == other.space
    }
}
impl Eq for CurveShape {}

impl Default for CurveShape {
    fn default() -> Self {
        Self {
            curvature: 0.5,
            angle: 90.0,
            control_point_count: 5,
            square: false,
            inflect: false,
            space: LineSpace::Projected,
        }
    }
}

impl CurveShape {
    /// Construct a validated `curveGrob`-compatible curvature specification.
    pub fn new(curvature: f64, angle: f64, control_point_count: usize) -> Result<Self> {
        if !curvature.is_finite() {
            return Err(Error::Data(
                format!("curve curvature must be finite; got {curvature}").into(),
            ));
        }
        if !angle.is_finite() || angle <= 0.0 || angle >= 180.0 {
            return Err(Error::Data(
                format!(
                    "curve angle must be finite and strictly inside (0, 180) degrees; got {angle}"
                )
                .into(),
            ));
        }
        if control_point_count == 0 {
            return Err(Error::Data(
                "curve control_point_count must be positive (>= 1)".into(),
            ));
        }
        Ok(Self {
            curvature,
            angle,
            control_point_count,
            square: false,
            inflect: false,
            space: LineSpace::Projected,
        })
    }

    /// Use a squared-off control corner (`square` in `grid::curveGrob`).
    #[must_use]
    pub const fn square(mut self, square: bool) -> Self {
        self.square = square;
        self
    }

    /// Split into an S-shaped inflected curve (`inflect` in `grid::curveGrob`).
    #[must_use]
    pub const fn inflect(mut self, inflect: bool) -> Self {
        self.inflect = inflect;
        self
    }

    /// Choose whether the curve is built in `Projected` (default) or `Data` space.
    #[must_use]
    pub const fn space(mut self, space: LineSpace) -> Self {
        self.space = space;
        self
    }

    /// Signed curvature.
    #[must_use]
    pub const fn get_curvature(&self) -> f64 {
        self.curvature
    }

    /// Skew angle in degrees `(0, 180)`.
    #[must_use]
    pub const fn get_angle(&self) -> f64 {
        self.angle
    }

    /// Interior control-point count (`>= 1`).
    #[must_use]
    pub const fn get_control_point_count(&self) -> usize {
        self.control_point_count
    }

    /// Construction space.
    #[must_use]
    pub const fn get_space(&self) -> LineSpace {
        self.space
    }

    /// Whether corner control points form a squared elbow (`grid::curveGrob(square=TRUE)`).
    #[must_use]
    pub const fn get_square(&self) -> bool {
        self.square
    }

    /// Whether the connector forms an S-shaped inflection (`grid::curveGrob(inflect=TRUE)`).
    #[must_use]
    pub const fn get_inflect(&self) -> bool {
        self.inflect
    }

    /// Compute the ordered samples (eight steps per quadratic span) from `start` to `end`.
    ///
    /// Rejects non-finite or coincident endpoints (`hypot < 1e-12`).
    /// For `curvature == 0.0`, returns the exact straight chord `[start, end]`.
    /// For `angle == 90°`, `+k` and `-k` mirror strictly across the chord.
    pub fn sample_points(&self, start: (f64, f64), end: (f64, f64)) -> Result<Vec<(f64, f64)>> {
        let path = self.path(start, end)?;
        let mut samples = vec![start];
        let mut a = start;
        for &cmd in path.commands() {
            crate::operation::check()?;
            match cmd {
                PathCommand::MoveTo(..) => (),
                PathCommand::LineTo(x, y) => samples.push((x, y)),
                PathCommand::QuadTo(cx, cy, x, y) => {
                    for step in 1..=8 {
                        let t = f64::from(step) / 8.;
                        let u = 1. - t;
                        samples.push((
                            u * u * a.0 + 2. * u * t * cx + t * t * x,
                            u * u * a.1 + 2. * u * t * cy + t * t * y,
                        ));
                    }
                    a = (x, y);
                }
                _ => unreachable!("open quadratic connector"),
            }
        }
        Ok(samples)
    }

    /// The caller supplies both endpoints in the construction metric.
    pub(crate) fn path(&self, start: (f64, f64), end: (f64, f64)) -> Result<Path2D> {
        let p0 = check_finite_pair(start, "curve start")?;
        let p1 = check_finite_pair(end, "curve end")?;
        let chord = (p1.0 - p0.0).hypot(p1.1 - p0.1);
        if chord < 1e-12 {
            return Err(Error::Data(
                "curve endpoints are coincident and cannot be oriented".into(),
            ));
        }
        let mut path = Path2D::new().move_to(p0.0, p0.1)?;
        if self.curvature == 0.0 {
            return path.line_to(p1.0, p1.1);
        }
        if self.inflect {
            let mid = (p0.0.midpoint(p1.0), p0.1.midpoint(p1.1));
            path = self.append_lobe(path, p0, mid, self.curvature)?;
            self.append_lobe(path, mid, p1, -self.curvature)
        } else {
            self.append_lobe(path, p0, p1, self.curvature)
        }
    }

    /// Projected endpoints are in CSS. Choose the page top as the origin
    /// of a y-up mathematical screen, then reflect every control back.
    pub(crate) fn screen_path(&self, a: (f64, f64), b: (f64, f64)) -> Result<Path2D> {
        Ok(self
            .path((a.0, -a.1), (b.0, -b.1))?
            .map_affine(|(x, y)| (x, -y)))
    }

    fn append_lobe(&self, path: Path2D, p0: (f64, f64), p1: (f64, f64), k: f64) -> Result<Path2D> {
        let dx = p1.0 - p0.0;
        let dy = p1.1 - p0.1;
        let d = dx.hypot(dy);
        let ux = dx / d;
        let uy = dy / d;
        // Left-hand perpendicular unit vector `(-uy, ux)`.
        let nx = -uy;
        let ny = ux;
        let mid_x = f64::midpoint(p0.0, p1.0);
        let mid_y = f64::midpoint(p0.1, p1.1);
        let half = 0.5 * d;
        let h = half * k;
        let alpha = self.angle.to_radians();
        let skew_x = if (self.angle - 90.0).abs() < 1e-12 {
            0.0
        } else {
            -h.abs() * alpha.cos() / alpha.sin()
        };

        let to_world = |lx: f64, ly: f64| -> (f64, f64) {
            (mid_x + lx * ux + ly * nx, mid_y + lx * uy + ly * ny)
        };

        let mut controls = Vec::new();
        controls
            .try_reserve(self.control_point_count.saturating_add(2))
            .map_err(|_| Error::Data("curve control net is too large".into()))?;
        controls.push(p0);
        if self.square {
            let corner = to_world(skew_x, h);
            for i in 1..=self.control_point_count {
                crate::operation::check()?;
                #[expect(clippy::cast_precision_loss, reason = "small control point count")]
                let t = i as f64 / (self.control_point_count + 1) as f64;
                if t <= 0.5 {
                    let s = t * 2.0;
                    controls.push((p0.0 + s * (corner.0 - p0.0), p0.1 + s * (corner.1 - p0.1)));
                } else {
                    let s = (t - 0.5) * 2.0;
                    controls.push((
                        corner.0 + s * (p1.0 - corner.0),
                        corner.1 + s * (p1.1 - corner.1),
                    ));
                }
            }
        } else {
            // The control sites lie on a circular arc through (-half,0),
            // (0,h) and (half,0), sheared along the chord by `angle`.
            let cy = (h * h - half * half) / (2.0 * h);
            let r = (h * h + half * half) / (2.0 * h.abs());
            let a0 = (-cy).atan2(-half);
            let a1 = (-cy).atan2(half);
            let mut sweep = a1 - a0;
            let am = (h - cy).atan2(0.0);
            let between = |ang: f64, start: f64, sw: f64| -> bool {
                let mut rel = (ang - start).rem_euclid(std::f64::consts::TAU);
                if sw < 0.0 {
                    rel -= std::f64::consts::TAU;
                    rel >= sw - 1e-9 && rel <= 1e-9
                } else {
                    rel >= -1e-9 && rel <= sw + 1e-9
                }
            };
            if !between(am, a0, sweep) {
                sweep = if sweep > 0.0 {
                    sweep - std::f64::consts::TAU
                } else {
                    sweep + std::f64::consts::TAU
                };
            }
            let shear = if h.abs() > 1e-12 { skew_x / h } else { 0.0 };
            for i in 1..=self.control_point_count {
                crate::operation::check()?;
                #[expect(clippy::cast_precision_loss, reason = "small control point count")]
                let t = i as f64 / (self.control_point_count + 1) as f64;
                let a = a0 + t * sweep;
                let lx = r * a.cos();
                let ly = cy + r * a.sin();
                controls.push(to_world(lx + ly * shear, ly));
            }
        }
        controls.push(p1);
        append_spline(path, &controls)
    }
}

/// Interpolate the endpoints. Consecutive quadratics meet at their
/// controls' midpoint, so both spans have the same derivative there.
fn append_spline(mut path: Path2D, controls: &[(f64, f64)]) -> Result<Path2D> {
    let last = controls.len() - 1;
    for i in 1..last {
        crate::operation::check()?;
        let (cx, cy) = controls[i];
        let (x, y) = controls[i + 1];
        let end = if i + 1 == last {
            (x, y)
        } else {
            (cx.midpoint(x), cy.midpoint(y))
        };
        path = path.quad_to(cx, cy, end.0, end.1)?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn df16_27bk_directed_unwrapped_arcs_and_offset_lengths() {
        let a_neg = ArcSegment::new(
            (0.0, 0.0),
            10.0,
            350.0,
            ArcEnd::stop(10.0),
            AngleUnit::Degree,
        )
        .unwrap();
        let a_pos = ArcSegment::new(
            (0.0, 0.0),
            10.0,
            350.0,
            ArcEnd::stop(370.0),
            AngleUnit::Degree,
        )
        .unwrap();
        let a_multi = ArcSegment::new(
            (0.0, 0.0),
            10.0,
            350.0,
            ArcEnd::stop(1090.0),
            AngleUnit::Degree,
        )
        .unwrap();
        let a_sweep = ArcSegment::new(
            (0.0, 0.0),
            10.0,
            350.0,
            ArcEnd::sweep(740.0),
            AngleUnit::Degree,
        )
        .unwrap();
        assert!((a_neg.sweep() - (-340.0)).abs() < 1e-12);
        assert!((a_pos.sweep() - 20.0).abs() < 1e-12);
        assert!((a_multi.sweep() - 740.0).abs() < 1e-12);
        assert!((a_multi.sweep() - a_sweep.sweep()).abs() < 1e-12);
        assert_eq!(a_multi.to_cubics().len(), a_sweep.to_cubics().len());

        // 2 full turns, radius 10 -> 40π; inward offset 2 (radial -2) -> 32π.
        let two_turns = ArcSegment::new(
            (0.0, 0.0),
            10.0,
            0.0,
            ArcEnd::sweep(720.0),
            AngleUnit::Degree,
        )
        .unwrap();
        assert!((two_turns.arc_length() - 40.0 * std::f64::consts::PI).abs() < 1e-10);
        assert!(
            (two_turns.offset_arc_length(-2.0).unwrap() - 32.0 * std::f64::consts::PI).abs()
                < 1e-10
        );
        assert!(ArcSegment::new(
            (0.0, 0.0),
            -1.0,
            0.0,
            ArcEnd::sweep(90.0),
            AngleUnit::Degree
        )
        .is_err());
    }

    #[test]
    fn df16_27cb_curve_grob_symmetry_straight_and_validation() {
        let pos = CurveShape::new(0.5, 90.0, 5)
            .unwrap()
            .sample_points((0.0, 0.0), (10.0, 0.0))
            .unwrap();
        let neg = CurveShape::new(-0.5, 90.0, 5)
            .unwrap()
            .sample_points((0.0, 0.0), (10.0, 0.0))
            .unwrap();
        assert_eq!(pos.len(), 41);
        assert_eq!(pos.len(), neg.len());
        let turns = CurveShape::new(1., 90., 1)
            .unwrap()
            .square(true)
            .inflect(true)
            .sample_points((0., 0.), (16., 0.))
            .unwrap();
        assert_eq!(turns.len(), 17);
        assert_eq!(
            [turns[4], turns[8], turns[12]],
            [(4., 2.), (8., 0.), (12., -2.)]
        );
        assert!(pos[1..pos.len() - 1].iter().all(|p| p.1 > 0.0));
        assert!(neg[1..neg.len() - 1].iter().all(|p| p.1 < 0.0));
        for (a, b) in pos.iter().zip(&neg) {
            assert!((a.0 - b.0).abs() < 1e-10);
            assert!((a.1 + b.1).abs() < 1e-10);
        }
        let flat = CurveShape::new(0.0, 90.0, 5)
            .unwrap()
            .sample_points((0.0, 0.0), (10.0, 4.0))
            .unwrap();
        assert_eq!(flat, vec![(0.0, 0.0), (10.0, 4.0)]);
        assert!(CurveShape::new(0.5, 90.0, 0).is_err());
        assert!(CurveShape::new(f64::NAN, 90.0, 5).is_err());
        assert!(CurveShape::new(0.5, 90.0, 5)
            .unwrap()
            .sample_points((3.0, 3.0), (3.0, 3.0))
            .is_err());
    }
}
