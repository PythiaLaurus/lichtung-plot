//! Joint 2D coordinates, curvilinear grids, triangulated calibration meshes, and floating axes.

use std::fmt;
use std::sync::Arc;

use toml_edit::{InlineTable, Item, Value};

use crate::coordinates::{
    AxisInterval, AxisOptions, AxisRef, AxisTick, MinorTicks, TickGeneration,
};
use crate::numeric::format::NumericFormat;
use crate::recipe::codec::{field, invalid, table, Codec};
use crate::recipe::schema::{self as grammar, Schema};
use crate::{Color, Error, Result, Text};

/// Five-outcome inverse query result for arbitrary joint 2D projections.
#[derive(Debug, Clone, PartialEq)]
pub enum Inverse2D<P = [f64; 2]> {
    /// One unique valid source coordinate inside the declared domain.
    Unique(P),
    /// Multiple distinct valid source coordinates (e.g. folded projection branches).
    Multiple(Vec<P>),
    /// Continuous family of valid source coordinates (e.g. degenerate pole).
    Continuous,
    /// No valid source coordinate maps to the queried plane point.
    None,
    /// Coordinate system supplies only a forward mapping.
    Unsupported,
}

impl<P> Inverse2D<P> {
    /// Construct a unique preimage result.
    #[must_use]
    pub const fn one(point: P) -> Self {
        Self::Unique(point)
    }

    /// Return the resolved candidate points (`0` for `None`/`Unsupported`/`Continuous`).
    #[must_use]
    pub fn points(&self) -> Vec<P>
    where
        P: Clone,
    {
        match self {
            Self::Unique(p) => vec![p.clone()],
            Self::Multiple(pts) => pts.clone(),
            Self::Continuous | Self::None | Self::Unsupported => Vec::new(),
        }
    }
}

impl Inverse2D<[f64; 2]> {
    /// Normalize a list of candidate preimages, deduplicating coincident points (`<= 1e-10`).
    #[must_use]
    pub fn many(points: Vec<[f64; 2]>) -> Self {
        let mut unique: Vec<[f64; 2]> = Vec::new();
        for p in points {
            if !p[0].is_finite() || !p[1].is_finite() {
                continue;
            }
            if !unique
                .iter()
                .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= 1e-10)
            {
                unique.push(p);
            }
        }
        match unique.len() {
            0 => Self::None,
            1 => Self::Unique(unique[0]),
            _ => Self::Multiple(unique),
        }
    }
}

impl Inverse2D<crate::coordinates::DataPosition> {
    /// Normalize typed [`crate::coordinates::DataPosition`] candidate preimages, deduplicating
    /// exact equal non-numeric coordinates and coincident numeric coordinates (`<= 1e-10`).
    #[must_use]
    pub fn many_positions(points: Vec<crate::coordinates::DataPosition>) -> Self {
        fn same_coord(
            a: &crate::coordinates::DataCoordinate,
            b: &crate::coordinates::DataCoordinate,
        ) -> bool {
            match (a.get_numeric_value(), b.get_numeric_value()) {
                (Some(x), Some(y)) => (x - y).abs() <= 1e-10,
                (None, None) => a == b,
                _ => false,
            }
        }
        let mut unique: Vec<crate::coordinates::DataPosition> = Vec::new();
        for p in points {
            if !unique
                .iter()
                .any(|q| same_coord(q.get_x(), p.get_x()) && same_coord(q.get_y(), p.get_y()))
            {
                unique.push(p);
            }
        }
        match unique.len() {
            0 => Self::None,
            1 => Self::Unique(unique.remove(0)),
            _ => Self::Multiple(unique),
        }
    }

    /// Project a pure-numeric inverse result to `Inverse2D<[f64; 2]>`.
    #[must_use]
    pub fn as_numeric(&self) -> Option<Inverse2D<[f64; 2]>> {
        match self {
            Self::Unique(p) => Some(Inverse2D::Unique(p.as_numeric()?)),
            Self::Multiple(pts) => {
                let mut out = Vec::with_capacity(pts.len());
                for p in pts {
                    out.push(p.as_numeric()?);
                }
                Some(Inverse2D::Multiple(out))
            }
            Self::Continuous => Some(Inverse2D::Continuous),
            Self::None => Some(Inverse2D::None),
            Self::Unsupported => Some(Inverse2D::Unsupported),
        }
    }
}

/// How the coordinate frame boundary is formed relative to the rectangular panel box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum CoordinateFrame {
    /// Clip/intersect against the rectangular panel viewport (default).
    #[default]
    Panel,
    /// Use the transformed boundary of the declared source [`Domain2D`] as frame/outline.
    Domain,
}

impl CoordinateFrame {
    /// Canonical lowercase representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Domain => "domain",
        }
    }

    /// Parse `"panel"` or `"domain"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "panel" => Ok(Self::Panel),
            "domain" => Ok(Self::Domain),
            other => Err(Error::Data(
                format!("coordinate frame must be 'panel' or 'domain'; got {other:?}").into(),
            )),
        }
    }
}

/// Valid 2D source domain for a joint coordinate projection.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Domain2D {
    /// Axis-aligned closed rectangle `[u_min, u_max] x [v_min, v_max]`.
    Rect {
        /// First coordinate bounds `(min, max)` with `min < max`.
        u: (f64, f64),
        /// Second coordinate bounds `(min, max)` with `min < max`.
        v: (f64, f64),
    },
    /// Simple closed polygon with zero or more interior holes.
    Polygon {
        /// Outer boundary ring (at least 3 finite vertices).
        outer: Vec<[f64; 2]>,
        /// Optional interior hole rings (each at least 3 finite vertices).
        holes: Vec<Vec<[f64; 2]>>,
    },
    /// Explicit union of separate domain branches (e.g. piecewise / folded charts).
    Branches(Vec<Self>),
}

fn validate_ring(ring: &[[f64; 2]], role: &str) -> Result<()> {
    if ring.len() < 3 {
        return Err(Error::Data(
            format!(
                "{role} ring requires at least 3 vertices; got {}",
                ring.len()
            )
            .into(),
        ));
    }
    for &[x, y] in ring {
        if !x.is_finite() || !y.is_finite() {
            return Err(Error::Data(
                format!("{role} vertex must be finite; got ({x}, {y})").into(),
            ));
        }
    }
    Ok(())
}

fn point_on_ring_boundary(point: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let [px, py] = point;
    let n = ring.len();
    let mut j = n - 1;
    for i in 0..n {
        let [xi, yi] = ring[i];
        let [xj, yj] = ring[j];
        let dx = xj - xi;
        let dy = yj - yi;
        let len_sq = dx * dx + dy * dy;
        if len_sq > 0.0 {
            let t = (((px - xi) * dx + (py - yi) * dy) / len_sq).clamp(0.0, 1.0);
            let cx = xi + t * dx;
            let cy = yi + t * dy;
            if (px - cx).hypot(py - cy) <= 1e-10 {
                return true;
            }
        }
        j = i;
    }
    false
}

fn point_in_ring(point: [f64; 2], ring: &[[f64; 2]], include_boundary: bool) -> bool {
    if point_on_ring_boundary(point, ring) {
        return include_boundary;
    }
    let [px, py] = point;
    let n = ring.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let [xi, yi] = ring[i];
        let [xj, yj] = ring[j];
        if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

impl Domain2D {
    /// Construct a finite axis-aligned closed rectangular domain.
    pub fn rect(u: (f64, f64), v: (f64, f64)) -> Result<Self> {
        if !u.0.is_finite() || !u.1.is_finite() || u.0 >= u.1 {
            return Err(Error::Data(
                format!(
                    "domain u-bounds must be finite with min < max; got ({}, {})",
                    u.0, u.1
                )
                .into(),
            ));
        }
        if !v.0.is_finite() || !v.1.is_finite() || v.0 >= v.1 {
            return Err(Error::Data(
                format!(
                    "domain v-bounds must be finite with min < max; got ({}, {})",
                    v.0, v.1
                )
                .into(),
            ));
        }
        Ok(Self::Rect { u, v })
    }

    /// Construct a polygonal domain with optional interior hole rings.
    pub fn polygon(outer: Vec<[f64; 2]>, holes: Vec<Vec<[f64; 2]>>) -> Result<Self> {
        validate_ring(&outer, "domain outer")?;
        for hole in &holes {
            validate_ring(hole, "domain hole")?;
        }
        Ok(Self::Polygon { outer, holes })
    }

    /// Construct a multi-branch union domain.
    pub fn branches(branches: Vec<Self>) -> Result<Self> {
        if branches.is_empty() {
            return Err(Error::Data(
                "multi-branch Domain2D must contain at least one branch".into(),
            ));
        }
        Ok(Self::Branches(branches))
    }

    /// Test membership (closed boundary with `1e-10` tolerance).
    #[must_use]
    pub fn contains(&self, uv: [f64; 2]) -> bool {
        const EPS: f64 = 1e-10;
        if !uv[0].is_finite() || !uv[1].is_finite() {
            return false;
        }
        match self {
            Self::Rect { u, v } => {
                uv[0] >= u.0 - EPS && uv[0] <= u.1 + EPS && uv[1] >= v.0 - EPS && uv[1] <= v.1 + EPS
            }
            Self::Polygon { outer, holes } => {
                point_in_ring(uv, outer, true) && !holes.iter().any(|h| point_in_ring(uv, h, false))
            }
            Self::Branches(parts) => parts.iter().any(|b| b.contains(uv)),
        }
    }

    /// Axis-aligned bounding box `((u_min, u_max), (v_min, v_max))`.
    #[must_use]
    pub fn bounds(&self) -> ((f64, f64), (f64, f64)) {
        match self {
            Self::Rect { u, v } => (*u, *v),
            Self::Polygon { outer, .. } => {
                let mut u_lo = f64::INFINITY;
                let mut u_hi = f64::NEG_INFINITY;
                let mut v_lo = f64::INFINITY;
                let mut v_hi = f64::NEG_INFINITY;
                for &[u, v] in outer {
                    u_lo = u_lo.min(u);
                    u_hi = u_hi.max(u);
                    v_lo = v_lo.min(v);
                    v_hi = v_hi.max(v);
                }
                ((u_lo, u_hi), (v_lo, v_hi))
            }
            Self::Branches(parts) => {
                let mut u_lo = f64::INFINITY;
                let mut u_hi = f64::NEG_INFINITY;
                let mut v_lo = f64::INFINITY;
                let mut v_hi = f64::NEG_INFINITY;
                for part in parts {
                    let ((a, b), (c, d)) = part.bounds();
                    u_lo = u_lo.min(a);
                    u_hi = u_hi.max(b);
                    v_lo = v_lo.min(c);
                    v_hi = v_hi.max(d);
                }
                ((u_lo, u_hi), (v_lo, v_hi))
            }
        }
    }

    /// Collect dense closed boundary loops in source `(u, v)` space for sampling/framing.
    #[must_use]
    pub fn boundary_loops(&self) -> Vec<Vec<[f64; 2]>> {
        match self {
            Self::Rect { u, v } => vec![vec![
                [u.0, v.0],
                [u.1, v.0],
                [u.1, v.1],
                [u.0, v.1],
                [u.0, v.0],
            ]],
            Self::Polygon { outer, holes } => {
                let mut loops = Vec::with_capacity(1 + holes.len());
                let mut o = outer.clone();
                if let Some(&first) = outer.first() {
                    o.push(first);
                }
                loops.push(o);
                for h in holes {
                    let mut ring = h.clone();
                    if let Some(&first) = h.first() {
                        ring.push(first);
                    }
                    loops.push(ring);
                }
                loops
            }
            Self::Branches(parts) => parts.iter().flat_map(Self::boundary_loops).collect(),
        }
    }

    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        let pair = grammar::pair(ctx.reference::<f64>());
        let leaf_variants = serde_json::json!([
            {
                "type": "object",
                "properties": {
                    "kind": { "const": "rect" },
                    "u": pair,
                    "v": pair
                },
                "required": ["kind", "u", "v"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "kind": { "const": "polygon" },
                    "outer": { "type": "array", "items": pair, "minItems": 3 },
                    "holes": { "type": "array", "items": { "type": "array", "items": pair, "minItems": 3 } }
                },
                "required": ["kind", "outer"],
                "additionalProperties": false
            }
        ]);
        let mut variants = leaf_variants.as_array().cloned().unwrap_or_default();
        variants.push(serde_json::json!({
            "type": "object",
            "properties": {
                "kind": { "const": "branches" },
                "branches": {
                    "type": "array",
                    "minItems": 1,
                    "items": { "type": "object" }
                }
            },
            "required": ["kind", "branches"],
            "additionalProperties": false
        }));
        serde_json::json!({ "oneOf": variants })
    }

    pub(crate) fn recipe_value(&self) -> Result<Value> {
        let mut out = InlineTable::new();
        match self {
            Self::Rect { u, v } => {
                out.insert("kind", "rect".into());
                out.insert("u", vec![u.0, u.1].encode());
                out.insert("v", vec![v.0, v.1].encode());
            }
            Self::Polygon { outer, holes } => {
                out.insert("kind", "polygon".into());
                let mut o_arr = toml_edit::Array::new();
                for p in outer {
                    o_arr.push(vec![p[0], p[1]].encode());
                }
                out.insert("outer", Value::from(o_arr));
                if !holes.is_empty() {
                    let mut h_arr = toml_edit::Array::new();
                    for hole in holes {
                        let mut r = toml_edit::Array::new();
                        for p in hole {
                            r.push(vec![p[0], p[1]].encode());
                        }
                        h_arr.push(Value::from(r));
                    }
                    out.insert("holes", Value::from(h_arr));
                }
            }
            Self::Branches(parts) => {
                out.insert("kind", "branches".into());
                let mut b_arr = toml_edit::Array::new();
                for part in parts {
                    b_arr.push(part.recipe_value()?);
                }
                out.insert("branches", Value::from(b_arr));
            }
        }
        Ok(out.into())
    }

    pub(crate) fn from_recipe_item(item: &Item) -> Result<Self> {
        let raw_tbl = item
            .as_table_like()
            .ok_or_else(|| invalid("domain must be a table"))?;
        let kind: String = field(raw_tbl, "kind", None)?;
        match kind.as_str() {
            "rect" => {
                let tbl = table(item, &["kind", "u", "v"])?;
                let u: Vec<f64> = field(tbl, "u", None)?;
                let v: Vec<f64> = field(tbl, "v", None)?;
                if u.len() != 2 || v.len() != 2 {
                    return Err(invalid("rect domain requires 2-element u and v arrays"));
                }
                Self::rect((u[0], u[1]), (v[0], v[1]))
            }
            "polygon" => {
                let tbl = table(item, &["kind", "outer", "holes"])?;
                let outer_arr = tbl
                    .get("outer")
                    .and_then(Item::as_array)
                    .ok_or_else(|| invalid("polygon domain requires outer ring"))?;
                let mut outer = Vec::new();
                for entry in outer_arr {
                    let pair: Vec<f64> = Codec::decode(&Item::Value(entry.clone()), None)?;
                    if pair.len() != 2 {
                        return Err(invalid("polygon vertex must be [u, v]"));
                    }
                    outer.push([pair[0], pair[1]]);
                }
                let mut holes = Vec::new();
                if let Some(h_item) = tbl.get("holes") {
                    let h_arr = h_item
                        .as_array()
                        .ok_or_else(|| invalid("polygon holes must be an array"))?;
                    for h in h_arr {
                        let r_arr = h
                            .as_array()
                            .ok_or_else(|| invalid("each hole must be an array of vertices"))?;
                        let mut ring = Vec::new();
                        for entry in r_arr {
                            let pair: Vec<f64> = Codec::decode(&Item::Value(entry.clone()), None)?;
                            if pair.len() != 2 {
                                return Err(invalid("polygon hole vertex must be [u, v]"));
                            }
                            ring.push([pair[0], pair[1]]);
                        }
                        holes.push(ring);
                    }
                }
                Self::polygon(outer, holes)
            }
            "branches" => {
                let tbl = table(item, &["kind", "branches"])?;
                let b_arr = tbl
                    .get("branches")
                    .and_then(Item::as_array)
                    .ok_or_else(|| invalid("branches domain requires a `branches` array"))?;
                let mut parts = Vec::with_capacity(b_arr.len());
                for entry in b_arr {
                    parts.push(Self::from_recipe_item(&Item::Value(entry.clone()))?);
                }
                Self::branches(parts)
            }
            other => Err(invalid(format!("unknown domain kind {other:?}"))),
        }
    }
}

/// Extension trait for user-defined 2D coordinate projections (`Coordinates::custom`).
pub trait CustomProjection: Send + Sync + 'static {
    /// Valid source domain for forward and inverse evaluation.
    fn domain(&self) -> &Domain2D;
    /// Map a source `(u, v)` coordinate into projected plane `(x, y)`.
    fn forward(&self, uv: [f64; 2]) -> Result<[f64; 2]>;
    /// Invert a projected plane `(x, y)` coordinate into zero, one, many, or continuous preimages.
    fn inverse(&self, _xy: [f64; 2]) -> Result<Inverse2D> {
        Ok(Inverse2D::Unsupported)
    }
    /// Whether this projection omits an inverse.
    fn is_forward_only(&self) -> bool {
        false
    }
    /// Optional certified/conservative projected plane bounds `((xmin, xmax), (ymin, ymax))`.
    /// When `None`, `Coordinates::projected_bounds` falls back to explicit finite sampling
    /// over the declared domain (without claiming to prove global extrema for arbitrary closures).
    fn projected_bounds(&self) -> Option<((f64, f64), (f64, f64))> {
        None
    }
    /// Optional interior/critical source points that must be included when estimating projected bounds.
    fn must_pass_points(&self) -> Vec<[f64; 2]> {
        Vec::new()
    }
}

type Forward2DFn = dyn Fn([f64; 2]) -> Result<[f64; 2]> + Send + Sync + 'static;
type Inverse2DFn = dyn Fn([f64; 2]) -> Result<Inverse2D> + Send + Sync + 'static;

struct ClosureProjection {
    domain: Domain2D,
    forward: Arc<Forward2DFn>,
    inverse: Option<Arc<Inverse2DFn>>,
}

impl CustomProjection for ClosureProjection {
    fn domain(&self) -> &Domain2D {
        &self.domain
    }

    fn forward(&self, uv: [f64; 2]) -> Result<[f64; 2]> {
        (self.forward)(uv)
    }

    fn inverse(&self, xy: [f64; 2]) -> Result<Inverse2D> {
        match &self.inverse {
            Some(inv) => inv(xy),
            None => Ok(Inverse2D::Unsupported),
        }
    }

    fn is_forward_only(&self) -> bool {
        self.inverse.is_none()
    }
}

/// Piecewise-affine barycentric calibration mesh linking source nodes `(u, v)` to target `(x, y)`.
#[derive(Debug, Clone, PartialEq)]
pub struct TriangulatedMesh {
    /// Source node u coordinates.
    pub u: Vec<f64>,
    /// Source node v coordinates.
    pub v: Vec<f64>,
    /// Triangle node index triples `[i0, i1, i2]`.
    pub triangles: Vec<[usize; 3]>,
    /// Target plane x coordinates per node.
    pub x: Vec<f64>,
    /// Target plane y coordinates per node.
    pub y: Vec<f64>,
    domain: Domain2D,
}

fn barycentric(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<[f64; 3]> {
    const EPS: f64 = 1e-10;
    let v0 = [b[0] - a[0], b[1] - a[1]];
    let v1 = [c[0] - a[0], c[1] - a[1]];
    let v2 = [p[0] - a[0], p[1] - a[1]];
    let det = v0[0] * v1[1] - v1[0] * v0[1];
    if det.abs() <= 1e-15 {
        return None;
    }
    let w1 = (v2[0] * v1[1] - v1[0] * v2[1]) / det;
    let w2 = (v0[0] * v2[1] - v2[0] * v0[1]) / det;
    let w0 = 1.0 - w1 - w2;
    if w0 >= -EPS && w1 >= -EPS && w2 >= -EPS {
        Some([w0, w1, w2])
    } else {
        None
    }
}

impl TriangulatedMesh {
    /// Validate and construct a triangulated calibration mesh.
    pub fn new(
        u: Vec<f64>,
        v: Vec<f64>,
        triangles: Vec<[usize; 3]>,
        x: Vec<f64>,
        y: Vec<f64>,
    ) -> Result<Self> {
        let count = u.len();
        if count < 3 {
            return Err(Error::Data(
                format!("triangulated mesh requires at least 3 nodes; got {count}").into(),
            ));
        }
        if v.len() != count {
            return Err(Error::Data(
                format!(
                    "triangulated mesh role `v` length {} does not match `u` length {count}",
                    v.len()
                )
                .into(),
            ));
        }
        if x.len() != count {
            return Err(Error::Data(
                format!(
                    "triangulated mesh role `x` length {} does not match node count {count}",
                    x.len()
                )
                .into(),
            ));
        }
        if y.len() != count {
            return Err(Error::Data(
                format!(
                    "triangulated mesh role `y` length {} does not match node count {count}",
                    y.len()
                )
                .into(),
            ));
        }
        if triangles.is_empty() {
            return Err(Error::Data(
                "triangulated mesh requires at least one triangle".into(),
            ));
        }
        for (role, vals) in [("u", &u), ("v", &v), ("x", &x), ("y", &y)] {
            for (idx, &val) in vals.iter().enumerate() {
                if !val.is_finite() {
                    return Err(Error::Data(
                        format!("triangulated mesh `{role}`[{idx}] must be finite; got {val}")
                            .into(),
                    ));
                }
            }
        }
        for (t_idx, &[i0, i1, i2]) in triangles.iter().enumerate() {
            if i0 >= count || i1 >= count || i2 >= count || i0 == i1 || i1 == i2 || i0 == i2 {
                return Err(Error::Data(
                    format!(
                        "triangulated mesh triangle {t_idx} indices [{i0}, {i1}, {i2}] invalid for {count} nodes"
                    )
                    .into(),
                ));
            }
            let area = (u[i1] - u[i0]) * (v[i2] - v[i0]) - (u[i2] - u[i0]) * (v[i1] - v[i0]);
            if area.abs() <= 1e-15 {
                return Err(Error::Data(
                    format!("triangulated mesh triangle {t_idx} is degenerate in source space")
                        .into(),
                ));
            }
        }
        let u_lo = u.iter().copied().fold(f64::INFINITY, f64::min);
        let u_hi = u.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let v_lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let v_hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let fallback_rect = Domain2D::rect((u_lo, u_hi), (v_lo, v_hi))?;
        let domain = triangulated_boundary_domain(&u, &v, &triangles).unwrap_or(fallback_rect);
        Ok(Self {
            u,
            v,
            triangles,
            x,
            y,
            domain,
        })
    }

    /// Evaluate piecewise-affine barycentric forward mapping `(u, v) -> (x, y)`.
    pub fn forward(&self, uv: [f64; 2]) -> Result<[f64; 2]> {
        for &[i0, i1, i2] in &self.triangles {
            if let Some([w0, w1, w2]) = barycentric(
                uv,
                [self.u[i0], self.v[i0]],
                [self.u[i1], self.v[i1]],
                [self.u[i2], self.v[i2]],
            ) {
                return Ok([
                    w0 * self.x[i0] + w1 * self.x[i1] + w2 * self.x[i2],
                    w0 * self.y[i0] + w1 * self.y[i1] + w2 * self.y[i2],
                ]);
            }
        }
        Err(Error::Data(
            format!(
                "source point ({}, {}) lies outside triangulated calibration mesh",
                uv[0], uv[1]
            )
            .into(),
        ))
    }

    /// Evaluate piecewise-affine inverse mapping with shared-edge deduplication.
    #[must_use]
    pub fn inverse(&self, xy: [f64; 2]) -> Inverse2D {
        let mut hits = Vec::new();
        for &[i0, i1, i2] in &self.triangles {
            if let Some([w0, w1, w2]) = barycentric(
                xy,
                [self.x[i0], self.y[i0]],
                [self.x[i1], self.y[i1]],
                [self.x[i2], self.y[i2]],
            ) {
                hits.push([
                    w0 * self.u[i0] + w1 * self.u[i1] + w2 * self.u[i2],
                    w0 * self.v[i0] + w1 * self.v[i1] + w2 * self.v[i2],
                ]);
            }
        }
        Inverse2D::many(hits)
    }

    /// Target plane bounding box across all nodes.
    #[must_use]
    pub fn target_bounds(&self) -> ((f64, f64), (f64, f64)) {
        let xmin = self.x.iter().copied().fold(f64::INFINITY, f64::min);
        let xmax = self.x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let ymin = self.y.iter().copied().fold(f64::INFINITY, f64::min);
        let ymax = self.y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        ((xmin, xmax), (ymin, ymax))
    }

    /// Source bounding domain.
    #[must_use]
    pub const fn domain(&self) -> &Domain2D {
        &self.domain
    }
}

#[derive(Clone)]
enum CoordinatesInner {
    Cartesian,
    Affine {
        matrix: [[f64; 2]; 2],
        translation: [f64; 2],
        inverse_matrix: [[f64; 2]; 2],
        domain: Option<Domain2D>,
    },
    Triangulated(Arc<TriangulatedMesh>),
    Custom {
        projection: Arc<dyn CustomProjection>,
        callback_tokens: [u64; 2],
    },
}

impl PartialEq for CoordinatesInner {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Cartesian, Self::Cartesian) => true,
            (
                Self::Affine {
                    matrix: ma,
                    translation: ta,
                    domain: da,
                    ..
                },
                Self::Affine {
                    matrix: mb,
                    translation: tb,
                    domain: db,
                    ..
                },
            ) => {
                ma[0][0].to_bits() == mb[0][0].to_bits()
                    && ma[0][1].to_bits() == mb[0][1].to_bits()
                    && ma[1][0].to_bits() == mb[1][0].to_bits()
                    && ma[1][1].to_bits() == mb[1][1].to_bits()
                    && ta[0].to_bits() == tb[0].to_bits()
                    && ta[1].to_bits() == tb[1].to_bits()
                    && da == db
            }
            (Self::Triangulated(a), Self::Triangulated(b)) => a == b,
            (Self::Custom { projection: a, .. }, Self::Custom { projection: b, .. }) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}

impl fmt::Debug for CoordinatesInner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cartesian => f.write_str("Cartesian"),
            Self::Affine {
                matrix,
                translation,
                domain,
                ..
            } => f
                .debug_struct("Affine")
                .field("matrix", matrix)
                .field("translation", translation)
                .field("domain", domain)
                .finish(),
            Self::Triangulated(mesh) => f.debug_tuple("Triangulated").field(mesh).finish(),
            Self::Custom { .. } => f.write_str("Custom(..)"),
        }
    }
}

/// Joint 2D coordinate system applied after per-axis 1D scales (`u, v -> x, y`).
#[derive(Debug, Clone, PartialEq)]
pub struct Coordinates {
    inner: CoordinatesInner,
    frame: CoordinateFrame,
    projected_window: Option<((f64, f64), (f64, f64))>,
}

impl Default for Coordinates {
    fn default() -> Self {
        Self::cartesian()
    }
}

impl Coordinates {
    /// Standard identity Cartesian coordinates.
    #[must_use]
    pub const fn cartesian() -> Self {
        Self {
            inner: CoordinatesInner::Cartesian,
            frame: CoordinateFrame::Panel,
            projected_window: None,
        }
    }

    /// True if this coordinate system retains user callback closures.
    #[must_use]
    pub(crate) const fn has_callbacks(&self) -> bool {
        matches!(self.inner, CoordinatesInner::Custom { .. })
    }

    /// Attach binding-owned callback identity tokens to a custom coordinate projection.
    #[doc(hidden)]
    #[must_use]
    pub fn with_callback_tokens(mut self, tokens: [u64; 2]) -> Self {
        if let CoordinatesInner::Custom {
            callback_tokens, ..
        } = &mut self.inner
        {
            *callback_tokens = tokens;
        }
        self
    }

    pub(crate) const fn callback_tokens(&self) -> [u64; 2] {
        match &self.inner {
            CoordinatesInner::Custom {
                callback_tokens, ..
            } => *callback_tokens,
            _ => [0, 0],
        }
    }

    /// Invertible 2D affine coordinate system `[x, y] = matrix * [u, v] + translation`.
    pub fn affine(
        matrix: [[f64; 2]; 2],
        translation: [f64; 2],
        domain: Option<Domain2D>,
    ) -> Result<Self> {
        let vals = [
            matrix[0][0],
            matrix[0][1],
            matrix[1][0],
            matrix[1][1],
            translation[0],
            translation[1],
        ];
        if !vals.into_iter().all(f64::is_finite) {
            return Err(Error::Data(
                "affine coordinate matrix and translation must be finite".into(),
            ));
        }
        let det = matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0];
        if !det.is_finite() || det.abs() <= 1e-15 {
            return Err(Error::Data(
                "affine coordinate matrix must be invertible (non-zero determinant)".into(),
            ));
        }
        let inverse_matrix = [
            [matrix[1][1] / det, -matrix[0][1] / det],
            [-matrix[1][0] / det, matrix[0][0] / det],
        ];
        Ok(Self {
            inner: CoordinatesInner::Affine {
                matrix,
                translation,
                inverse_matrix,
                domain,
            },
            frame: CoordinateFrame::Panel,
            projected_window: None,
        })
    }

    /// Curvilinear 2D coordinate system with explicit forward and multi-branch inverse callbacks.
    pub fn curvilinear<F, I>(domain: Domain2D, forward: F, inverse: I) -> Result<Self>
    where
        F: Fn([f64; 2]) -> Result<[f64; 2]> + Send + Sync + 'static,
        I: Fn([f64; 2]) -> Result<Inverse2D> + Send + Sync + 'static,
    {
        Ok(Self {
            inner: CoordinatesInner::Custom {
                projection: Arc::new(ClosureProjection {
                    domain,
                    forward: Arc::new(forward),
                    inverse: Some(Arc::new(inverse)),
                }),
                callback_tokens: [0, 0],
            },
            frame: CoordinateFrame::Panel,
            projected_window: None,
        })
    }

    /// Forward-only curvilinear 2D coordinate system (inverse queries report [`Inverse2D::Unsupported`]).
    pub fn curvilinear_forward_only<F>(domain: Domain2D, forward: F) -> Result<Self>
    where
        F: Fn([f64; 2]) -> Result<[f64; 2]> + Send + Sync + 'static,
    {
        Ok(Self {
            inner: CoordinatesInner::Custom {
                projection: Arc::new(ClosureProjection {
                    domain,
                    forward: Arc::new(forward),
                    inverse: None,
                }),
                callback_tokens: [0, 0],
            },
            frame: CoordinateFrame::Panel,
            projected_window: None,
        })
    }

    /// Custom user projection implementing [`CustomProjection`].
    #[must_use]
    pub fn custom(projection: impl CustomProjection) -> Self {
        Self {
            inner: CoordinatesInner::Custom {
                projection: Arc::new(projection),
                callback_tokens: [0, 0],
            },
            frame: CoordinateFrame::Panel,
            projected_window: None,
        }
    }

    /// Piecewise-affine barycentric calibration coordinates from a triangulated mesh.
    pub fn triangulated(
        u: Vec<f64>,
        v: Vec<f64>,
        triangles: Vec<[usize; 3]>,
        x: Vec<f64>,
        y: Vec<f64>,
    ) -> Result<Self> {
        let mesh = TriangulatedMesh::new(u, v, triangles, x, y)?;
        Ok(Self {
            inner: CoordinatesInner::Triangulated(Arc::new(mesh)),
            frame: CoordinateFrame::Panel,
            projected_window: None,
        })
    }

    /// Select whether the coordinate frame uses the rectangular panel box or transformed domain boundary.
    #[must_use]
    pub const fn frame(mut self, frame: CoordinateFrame) -> Self {
        self.frame = frame;
        self
    }

    /// Override the projected 2D plane viewport window explicitly.
    pub fn projected_window(mut self, x: (f64, f64), y: (f64, f64)) -> Result<Self> {
        if !x.0.is_finite() || !x.1.is_finite() || x.0 >= x.1 {
            return Err(Error::Data(
                "projected x window must be finite with min < max".into(),
            ));
        }
        if !y.0.is_finite() || !y.1.is_finite() || y.0 >= y.1 {
            return Err(Error::Data(
                "projected y window must be finite with min < max".into(),
            ));
        }
        self.projected_window = Some((x, y));
        Ok(self)
    }

    /// Configured coordinate frame policy.
    #[must_use]
    pub const fn get_frame(&self) -> CoordinateFrame {
        self.frame
    }

    /// Explicit projected window if supplied.
    #[must_use]
    pub const fn get_projected_window(&self) -> Option<((f64, f64), (f64, f64))> {
        self.projected_window
    }

    /// Whether this is standard identity Cartesian.
    #[must_use]
    pub const fn is_cartesian(&self) -> bool {
        matches!(self.inner, CoordinatesInner::Cartesian)
            && matches!(self.frame, CoordinateFrame::Panel)
            && self.projected_window.is_none()
    }

    /// Short canonical kind name.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match &self.inner {
            CoordinatesInner::Cartesian => "cartesian",
            CoordinatesInner::Affine { .. } => "affine",
            CoordinatesInner::Triangulated(_) => "triangulated",
            CoordinatesInner::Custom { .. } => "curvilinear",
        }
    }

    /// Declared source domain, if any.
    #[must_use]
    pub fn domain(&self) -> Option<&Domain2D> {
        match &self.inner {
            CoordinatesInner::Cartesian => None,
            CoordinatesInner::Affine { domain, .. } => domain.as_ref(),
            CoordinatesInner::Triangulated(mesh) => Some(mesh.domain()),
            CoordinatesInner::Custom {
                projection: proj, ..
            } => Some(proj.domain()),
        }
    }

    /// Whether this coordinate system omits an inverse.
    #[must_use]
    pub fn is_forward_only(&self) -> bool {
        match &self.inner {
            CoordinatesInner::Custom {
                projection: proj, ..
            } => proj.is_forward_only(),
            _ => false,
        }
    }

    /// Borrow underlying triangulated mesh if present.
    #[must_use]
    pub fn mesh(&self) -> Option<&TriangulatedMesh> {
        match &self.inner {
            CoordinatesInner::Triangulated(mesh) => Some(mesh),
            _ => None,
        }
    }

    /// Evaluate forward projection `(u, v) -> (x, y)`.
    pub fn forward(&self, uv: [f64; 2]) -> Result<[f64; 2]> {
        if !uv[0].is_finite() || !uv[1].is_finite() {
            return Err(Error::Data(
                format!(
                    "coordinate forward requires finite input; got ({}, {})",
                    uv[0], uv[1]
                )
                .into(),
            ));
        }
        let out = match &self.inner {
            CoordinatesInner::Cartesian => uv,
            CoordinatesInner::Affine {
                matrix,
                translation,
                domain,
                ..
            } => {
                if domain.as_ref().is_some_and(|d| !d.contains(uv)) {
                    return Err(Error::Data(
                        format!(
                            "source point ({}, {}) lies outside affine coordinate domain",
                            uv[0], uv[1]
                        )
                        .into(),
                    ));
                }
                [
                    matrix[0][0] * uv[0] + matrix[0][1] * uv[1] + translation[0],
                    matrix[1][0] * uv[0] + matrix[1][1] * uv[1] + translation[1],
                ]
            }
            CoordinatesInner::Triangulated(mesh) => mesh.forward(uv)?,
            CoordinatesInner::Custom {
                projection: proj, ..
            } => {
                if !proj.domain().contains(uv) {
                    return Err(Error::Data(
                        format!(
                            "source point ({}, {}) lies outside custom coordinate domain",
                            uv[0], uv[1]
                        )
                        .into(),
                    ));
                }
                proj.forward(uv)?
            }
        };
        if !out[0].is_finite() || !out[1].is_finite() {
            return Err(Error::Data(
                format!(
                    "coordinate forward({}, {}) produced non-finite ({}, {})",
                    uv[0], uv[1], out[0], out[1]
                )
                .into(),
            ));
        }
        Ok(out)
    }

    /// Evaluate inverse projection `(x, y) -> Inverse2D`, verifying domain containment & forward consistency.
    pub fn inverse(&self, xy: [f64; 2]) -> Result<Inverse2D> {
        if !xy[0].is_finite() || !xy[1].is_finite() {
            return Ok(Inverse2D::None);
        }
        let raw = match &self.inner {
            CoordinatesInner::Cartesian => return Ok(Inverse2D::Unique(xy)),
            CoordinatesInner::Affine {
                inverse_matrix,
                translation,
                domain,
                ..
            } => {
                let dx = xy[0] - translation[0];
                let dy = xy[1] - translation[1];
                let uv = [
                    inverse_matrix[0][0] * dx + inverse_matrix[0][1] * dy,
                    inverse_matrix[1][0] * dx + inverse_matrix[1][1] * dy,
                ];
                if domain.as_ref().is_some_and(|d| !d.contains(uv)) {
                    return Ok(Inverse2D::None);
                }
                return Ok(Inverse2D::Unique(uv));
            }
            CoordinatesInner::Triangulated(mesh) => return Ok(mesh.inverse(xy)),
            CoordinatesInner::Custom {
                projection: proj, ..
            } => {
                if proj.is_forward_only() {
                    return Ok(Inverse2D::Unsupported);
                }
                proj.inverse(xy)?
            }
        };
        let domain = self.domain();
        let filter_pt = |cand: [f64; 2]| -> bool {
            if !cand[0].is_finite() || !cand[1].is_finite() {
                return false;
            }
            if domain.is_some_and(|d| !d.contains(cand)) {
                return false;
            }
            if let Ok(check) = self.forward(cand) {
                let scale = 1.0_f64.max(xy[0].abs()).max(xy[1].abs());
                (check[0] - xy[0]).hypot(check[1] - xy[1]) <= 1e-6 * scale
            } else {
                false
            }
        };
        Ok(match raw {
            Inverse2D::Unique(p) => {
                if filter_pt(p) {
                    Inverse2D::Unique(p)
                } else {
                    Inverse2D::None
                }
            }
            Inverse2D::Multiple(pts) => {
                Inverse2D::many(pts.into_iter().filter(|&p| filter_pt(p)).collect())
            }
            other => other,
        })
    }

    /// Determine projected `(x, y)` bounds over `fallback_source` or the declared domain.
    ///
    /// Exact bounds are returned for explicit `projected_window`, `Cartesian`, `Affine`
    /// (extrema of polygon/rect vertices), `Triangulated` (extrema of mesh nodes), and
    /// `CustomProjection` implementations that supply [`CustomProjection::projected_bounds`].
    /// For black-box custom closures without declared projected bounds, this uses explicit
    /// finite sampling (boundary loops, a 21×21 interior grid, and any
    /// [`CustomProjection::must_pass_points`]); finite sampling cannot prove global extrema
    /// for arbitrary functions — pass `projected_window` or implement `projected_bounds` when
    /// certified bounds are required.
    #[expect(
        clippy::too_many_lines,
        reason = "computes exact vertex/node bounds for analytic/mesh projections and sampled bounds for custom closures"
    )]
    pub fn projected_bounds(
        &self,
        fallback_source: ((f64, f64), (f64, f64)),
    ) -> Result<((f64, f64), (f64, f64))> {
        if let Some(explicit) = self.projected_window {
            return Ok(explicit);
        }
        match &self.inner {
            CoordinatesInner::Cartesian => return Ok(fallback_source),
            CoordinatesInner::Triangulated(mesh) => {
                let (xr, yr) = mesh.target_bounds();
                return Ok(pad_degenerate(xr, yr));
            }
            CoordinatesInner::Affine { domain, .. } => {
                let loops = domain.as_ref().map_or_else(
                    || {
                        let ((u0, u1), (v0, v1)) = fallback_source;
                        vec![vec![[u0, v0], [u1, v0], [u1, v1], [u0, v1]]]
                    },
                    Domain2D::boundary_loops,
                );
                let mut xmin = f64::INFINITY;
                let mut xmax = f64::NEG_INFINITY;
                let mut ymin = f64::INFINITY;
                let mut ymax = f64::NEG_INFINITY;
                for ring in loops {
                    for uv in ring {
                        let [x, y] = self.forward(uv)?;
                        xmin = xmin.min(x);
                        xmax = xmax.max(x);
                        ymin = ymin.min(y);
                        ymax = ymax.max(y);
                    }
                }
                if !xmin.is_finite() || !xmax.is_finite() || !ymin.is_finite() || !ymax.is_finite()
                {
                    return Err(Error::Data(
                        "affine coordinate projection yielded non-finite bounds".into(),
                    ));
                }
                return Ok(pad_degenerate((xmin, xmax), (ymin, ymax)));
            }
            CoordinatesInner::Custom {
                projection: proj, ..
            } => {
                if let Some((xr, yr)) = proj.projected_bounds() {
                    if !xr.0.is_finite()
                        || !xr.1.is_finite()
                        || xr.0 > xr.1
                        || !yr.0.is_finite()
                        || !yr.1.is_finite()
                        || yr.0 > yr.1
                    {
                        return Err(Error::Data(
                            "custom projection returned invalid projected_bounds".into(),
                        ));
                    }
                    return Ok(pad_degenerate(xr, yr));
                }
            }
        }
        let domain_bounds = self.domain().map_or(fallback_source, Domain2D::bounds);
        let ((u0, u1), (v0, v1)) = domain_bounds;
        let mut xmin = f64::INFINITY;
        let mut xmax = f64::NEG_INFINITY;
        let mut ymin = f64::INFINITY;
        let mut ymax = f64::NEG_INFINITY;
        let mut observe = |uv: [f64; 2]| {
            if let Ok([x, y]) = self.forward(uv) {
                xmin = xmin.min(x);
                xmax = xmax.max(x);
                ymin = ymin.min(y);
                ymax = ymax.max(y);
            }
        };
        if let CoordinatesInner::Custom {
            projection: proj, ..
        } = &self.inner
        {
            for uv in proj.must_pass_points() {
                if proj.domain().contains(uv) {
                    observe(uv);
                }
            }
        }
        let steps = 20_usize;
        for iu in 0..=steps {
            #[expect(clippy::cast_precision_loss, reason = "small fixed 20-step grid")]
            let tu = iu as f64 / steps as f64;
            let u = u0 + tu * (u1 - u0);
            for iv in 0..=steps {
                #[expect(clippy::cast_precision_loss, reason = "small fixed 20-step grid")]
                let tv = iv as f64 / steps as f64;
                let v = v0 + tv * (v1 - v0);
                let uv = [u, v];
                if self.domain().is_none_or(|d| d.contains(uv)) {
                    observe(uv);
                }
            }
        }
        if let Some(dom) = self.domain() {
            for ring in dom.boundary_loops() {
                for seg in ring.windows(2) {
                    for s in 0..=16_usize {
                        #[expect(clippy::cast_precision_loss, reason = "small fixed 16-step edge")]
                        let t = s as f64 / 16.0;
                        observe([
                            seg[0][0] + t * (seg[1][0] - seg[0][0]),
                            seg[0][1] + t * (seg[1][1] - seg[0][1]),
                        ]);
                    }
                }
            }
        }
        if !xmin.is_finite() || !xmax.is_finite() || !ymin.is_finite() || !ymax.is_finite() {
            return Err(Error::Data(
                "coordinate projection yielded no finite points across its domain".into(),
            ));
        }
        Ok(pad_degenerate((xmin, xmax), (ymin, ymax)))
    }

    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        let pair = grammar::pair(ctx.reference::<f64>());
        let triple = serde_json::json!({
            "type": "array",
            "prefixItems": [
                { "type": "integer", "minimum": 0 },
                { "type": "integer", "minimum": 0 },
                { "type": "integer", "minimum": 0 }
            ],
            "minItems": 3,
            "maxItems": 3,
            "items": false
        });
        let num_arr = serde_json::json!({ "type": "array", "items": ctx.reference::<f64>() });
        let frame = serde_json::json!({ "type": "string", "enum": ["panel", "domain"] });
        let dom = Domain2D::schema(ctx);
        serde_json::json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {
                        "kind": { "const": "cartesian" },
                        "frame": frame,
                        "projected_window": { "type": "array", "prefixItems": [pair, pair], "minItems": 2, "maxItems": 2, "items": false }
                    },
                    "required": ["kind"],
                    "additionalProperties": false
                },
                {
                    "type": "object",
                    "properties": {
                        "kind": { "const": "affine" },
                        "matrix": { "type": "array", "prefixItems": [pair, pair], "minItems": 2, "maxItems": 2, "items": false },
                        "translation": pair,
                        "domain": dom,
                        "frame": frame,
                        "projected_window": { "type": "array", "prefixItems": [pair, pair], "minItems": 2, "maxItems": 2, "items": false }
                    },
                    "required": ["kind", "matrix"],
                    "additionalProperties": false
                },
                {
                    "type": "object",
                    "properties": {
                        "kind": { "const": "triangulated" },
                        "u": num_arr,
                        "v": num_arr,
                        "triangles": { "type": "array", "items": triple },
                        "x": num_arr,
                        "y": num_arr,
                        "frame": frame,
                        "projected_window": { "type": "array", "prefixItems": [pair, pair], "minItems": 2, "maxItems": 2, "items": false }
                    },
                    "required": ["kind", "u", "v", "triangles", "x", "y"],
                    "additionalProperties": false
                }
            ]
        })
    }

    pub(crate) fn recipe_value(&self) -> Result<Value> {
        let mut out = InlineTable::new();
        match &self.inner {
            CoordinatesInner::Cartesian => {
                out.insert("kind", "cartesian".into());
            }
            CoordinatesInner::Affine {
                matrix,
                translation,
                domain,
                ..
            } => {
                out.insert("kind", "affine".into());
                let mut m_arr = toml_edit::Array::new();
                m_arr.push(vec![matrix[0][0], matrix[0][1]].encode());
                m_arr.push(vec![matrix[1][0], matrix[1][1]].encode());
                out.insert("matrix", Value::from(m_arr));
                out.insert("translation", vec![translation[0], translation[1]].encode());
                if let Some(d) = domain {
                    out.insert("domain", d.recipe_value()?);
                }
            }
            CoordinatesInner::Triangulated(mesh) => {
                out.insert("kind", "triangulated".into());
                out.insert("u", mesh.u.encode());
                out.insert("v", mesh.v.encode());
                let mut t_arr = toml_edit::Array::new();
                for &[a, b, c] in &mesh.triangles {
                    let mut tri = toml_edit::Array::new();
                    tri.push(i64::try_from(a).unwrap_or(0));
                    tri.push(i64::try_from(b).unwrap_or(0));
                    tri.push(i64::try_from(c).unwrap_or(0));
                    t_arr.push(Value::from(tri));
                }
                out.insert("triangles", Value::from(t_arr));
                out.insert("x", mesh.x.encode());
                out.insert("y", mesh.y.encode());
            }
            CoordinatesInner::Custom { .. } => {
                return Err(Error::Data(
                    "custom function Coordinates cannot be exported in a portable recipe".into(),
                ));
            }
        }
        if self.frame != CoordinateFrame::Panel {
            out.insert("frame", self.frame.as_str().into());
        }
        if let Some((xr, yr)) = self.projected_window {
            let mut w = toml_edit::Array::new();
            w.push(vec![xr.0, xr.1].encode());
            w.push(vec![yr.0, yr.1].encode());
            out.insert("projected_window", Value::from(w));
        }
        Ok(out.into())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "decodes cartesian, affine, and triangulated coordinate variants with strict per-variant field checks"
    )]
    pub(crate) fn from_recipe_item(item: &Item) -> Result<Self> {
        let raw_tbl = item
            .as_table_like()
            .ok_or_else(|| invalid("coordinates must be a table"))?;
        let kind: String = field(raw_tbl, "kind", None)?;
        let allowed: &[&str] = match kind.as_str() {
            "cartesian" => &["kind", "frame", "projected_window"],
            "affine" => &[
                "kind",
                "matrix",
                "translation",
                "domain",
                "frame",
                "projected_window",
            ],
            "triangulated" => &[
                "kind",
                "u",
                "v",
                "triangles",
                "x",
                "y",
                "frame",
                "projected_window",
            ],
            other => return Err(invalid(format!("unknown coordinates kind {other:?}"))),
        };
        let tbl = table(item, allowed)?;
        let mut coords = match kind.as_str() {
            "cartesian" => Self::cartesian(),
            "affine" => {
                let m_arr = tbl
                    .get("matrix")
                    .and_then(Item::as_array)
                    .ok_or_else(|| invalid("affine coordinates require 2x2 matrix"))?;
                if m_arr.len() != 2 {
                    return Err(invalid("affine matrix must have 2 rows"));
                }
                let r0: Vec<f64> =
                    Codec::decode(&Item::Value(m_arr.get(0).expect("r0").clone()), None)?;
                let r1: Vec<f64> =
                    Codec::decode(&Item::Value(m_arr.get(1).expect("r1").clone()), None)?;
                if r0.len() != 2 || r1.len() != 2 {
                    return Err(invalid("affine matrix rows must have length 2"));
                }
                let trans: Vec<f64> = field(tbl, "translation", Some(vec![0.0, 0.0]))?;
                if trans.len() != 2 {
                    return Err(invalid("affine translation must have length 2"));
                }
                let domain = tbl
                    .get("domain")
                    .map(Domain2D::from_recipe_item)
                    .transpose()?;
                Self::affine(
                    [[r0[0], r0[1]], [r1[0], r1[1]]],
                    [trans[0], trans[1]],
                    domain,
                )?
            }
            "triangulated" => {
                let u: Vec<f64> = field(tbl, "u", None)?;
                let v: Vec<f64> = field(tbl, "v", None)?;
                let x: Vec<f64> = field(tbl, "x", None)?;
                let y: Vec<f64> = field(tbl, "y", None)?;
                let t_arr = tbl
                    .get("triangles")
                    .and_then(Item::as_array)
                    .ok_or_else(|| invalid("triangulated coordinates require triangles"))?;
                let mut triangles = Vec::new();
                for entry in t_arr {
                    let row = entry
                        .as_array()
                        .ok_or_else(|| invalid("each triangle must be [i0, i1, i2]"))?;
                    if row.len() != 3 {
                        return Err(invalid("each triangle must have 3 vertex indices"));
                    }
                    let mut tri = [0_usize; 3];
                    for (slot, val) in tri.iter_mut().zip(row.iter()) {
                        let idx = val
                            .as_integer()
                            .ok_or_else(|| invalid("triangle index must be integer"))?;
                        *slot = usize::try_from(idx)
                            .map_err(|_| invalid("triangle index must be non-negative"))?;
                    }
                    triangles.push(tri);
                }
                Self::triangulated(u, v, triangles, x, y)?
            }
            other => return Err(invalid(format!("unknown coordinates kind {other:?}"))),
        };
        if let Some(frame_item) = tbl.get("frame") {
            let f_str: String = Codec::decode(frame_item, None)?;
            coords = coords.frame(CoordinateFrame::parse(&f_str)?);
        }
        if let Some(win_item) = tbl.get("projected_window") {
            let arr = win_item
                .as_array()
                .ok_or_else(|| invalid("projected_window must be [[xmin, xmax], [ymin, ymax]]"))?;
            if arr.len() != 2 {
                return Err(invalid("projected_window must have 2 axis pairs"));
            }
            let xp: Vec<f64> = Codec::decode(&Item::Value(arr.get(0).expect("x").clone()), None)?;
            let yp: Vec<f64> = Codec::decode(&Item::Value(arr.get(1).expect("y").clone()), None)?;
            if xp.len() != 2 || yp.len() != 2 {
                return Err(invalid("projected_window pairs must have length 2"));
            }
            coords = coords.projected_window((xp[0], xp[1]), (yp[0], yp[1]))?;
        }
        Ok(coords)
    }
}

fn ring_signed_area(ring: &[[f64; 2]]) -> f64 {
    let n = ring.len();
    let mut sum = 0.0;
    for i in 0..n {
        let [x0, y0] = ring[i];
        let [x1, y1] = ring[(i + 1) % n];
        sum += x0 * y1 - x1 * y0;
    }
    0.5 * sum
}

type PolygonRing = Vec<[f64; 2]>;

fn triangulated_boundary_domain(
    u: &[f64],
    v: &[f64],
    triangles: &[[usize; 3]],
) -> Option<Domain2D> {
    use std::collections::HashMap;
    let mut undirected_counts: HashMap<(usize, usize), usize> = HashMap::new();
    let mut directed_edges: Vec<(usize, usize)> = Vec::new();
    for &[i0, i1, i2] in triangles {
        let area = (u[i1] - u[i0]) * (v[i2] - v[i0]) - (u[i2] - u[i0]) * (v[i1] - v[i0]);
        let tri = if area >= 0.0 {
            [i0, i1, i2]
        } else {
            [i0, i2, i1]
        };
        for &(a, b) in &[(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            *undirected_counts.entry(key).or_insert(0) += 1;
            directed_edges.push((a, b));
        }
    }
    let mut adj: HashMap<usize, Vec<usize>> = HashMap::new();
    for (a, b) in directed_edges {
        let key = if a < b { (a, b) } else { (b, a) };
        if undirected_counts.get(&key).copied() == Some(1) {
            adj.entry(a).or_default().push(b);
        }
    }
    let mut loops: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut keys: Vec<usize> = adj.keys().copied().collect();
    keys.sort_unstable();
    for start in keys {
        while let Some(next_v) = adj.get_mut(&start).and_then(Vec::pop) {
            let mut ring_idx = vec![start];
            let mut curr = next_v;
            let mut closed = false;
            for _ in 0..=u.len() + 1 {
                if curr == start {
                    closed = true;
                    break;
                }
                ring_idx.push(curr);
                let Some(nxt) = adj.get_mut(&curr).and_then(Vec::pop) else {
                    break;
                };
                curr = nxt;
            }
            if closed && ring_idx.len() >= 3 {
                loops.push(ring_idx.into_iter().map(|i| [u[i], v[i]]).collect());
            }
        }
    }
    if loops.is_empty() {
        return None;
    }
    // Sort by descending absolute area so outer shells precede enclosed holes.
    loops.sort_by(|a, b| {
        ring_signed_area(b)
            .abs()
            .total_cmp(&ring_signed_area(a).abs())
    });
    let mut outers: Vec<(PolygonRing, Vec<PolygonRing>)> = Vec::new();
    for ring in loops {
        let area = ring_signed_area(&ring);
        if area < 0.0 {
            let probe = ring[0];
            if let Some(parent) = outers
                .iter_mut()
                .rev()
                .find(|(outer, _)| point_in_ring(probe, outer, false))
            {
                parent.1.push(ring);
                continue;
            }
        }
        outers.push((ring, Vec::new()));
    }
    if outers.len() == 1 {
        let (outer, holes) = outers.pop()?;
        Domain2D::polygon(outer, holes).ok()
    } else {
        let branches: Option<Vec<Domain2D>> = outers
            .into_iter()
            .map(|(outer, holes)| Domain2D::polygon(outer, holes).ok())
            .collect();
        Domain2D::branches(branches?).ok()
    }
}

fn pad_degenerate(x: (f64, f64), y: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    let px = if (x.1 - x.0).abs() == 0.0 {
        (x.0 - 0.5, x.1 + 0.5)
    } else {
        x
    };
    let py = if (y.1 - y.0).abs() == 0.0 {
        (y.0 - 0.5, y.1 + 0.5)
    } else {
        y
    };
    (px, py)
}

/// Readable coordinate grid overlaid in the host scientific plane without moving host data.
#[derive(Debug, Clone, PartialEq)]
pub struct CoordinateGrid {
    /// Coordinate definition whose output lies in the host's scientific plane.
    pub coordinates: Coordinates,
    /// Optional unique grid name used by [`FloatingAxis::grid`].
    pub name: Option<String>,
    /// Clipping/framing policy (`Panel` or `Domain`).
    pub frame: CoordinateFrame,
    /// Number of constant-u grid curves (default `5`).
    pub u_count: usize,
    /// Number of constant-v grid curves (default `5`).
    pub v_count: usize,
    /// Optional explicit grid line stroke color.
    pub color: Option<Color>,
    /// Optional explicit grid line stroke width in CSS px.
    pub width: Option<f32>,
    /// Whether grid curves are drawn.
    pub visible: bool,
}

impl CoordinateGrid {
    /// Create a visible readable coordinate grid with default 5x5 isolines.
    #[must_use]
    pub const fn new(coordinates: Coordinates) -> Self {
        let frame = coordinates.frame;
        Self {
            coordinates,
            name: None,
            frame,
            u_count: 5,
            v_count: 5,
            color: None,
            width: None,
            visible: true,
        }
    }

    /// Assign an original addressing name for floating axes.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Override frame policy (`Panel` or `Domain`).
    #[must_use]
    pub const fn frame(mut self, frame: CoordinateFrame) -> Self {
        self.frame = frame;
        self
    }

    /// Set isoline counts along `u` and `v`.
    #[must_use]
    pub const fn lines(mut self, u_count: usize, v_count: usize) -> Self {
        self.u_count = u_count;
        self.v_count = v_count;
        self
    }

    /// Set grid stroke color.
    #[must_use]
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Set grid stroke width in CSS px.
    pub fn width(mut self, width: f32) -> Result<Self> {
        if !width.is_finite() || width <= 0.0 {
            return Err(Error::Data(
                format!("coordinate grid width must be finite and > 0; got {width}").into(),
            ));
        }
        self.width = Some(width);
        Ok(self)
    }

    /// Toggle visibility.
    #[must_use]
    pub const fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
}

/// Floating curved axis placed along a constant `u` (`fixed = X`) or constant `v` (`fixed = Y`) isoline.
#[derive(Debug, Clone, PartialEq)]
pub struct FloatingAxis {
    /// Held coordinate (`AxisRef::X` fixes `u`, reads `v`; `AxisRef::Y` fixes `v`, reads `u`).
    pub fixed: AxisRef,
    /// Constant value of the held coordinate.
    pub at: f64,
    /// Optional unique addressing name (required when targeted by `AxisRef::floating(name)`).
    pub name: Option<String>,
    /// Optional target [`CoordinateGrid`] name (`None` attaches to the plot's host `Coordinates`).
    pub grid: Option<String>,
    /// Optional restricted `[min, max]` interval along the varying coordinate.
    pub extent: Option<(f64, f64)>,
    /// Tick, label, visibility, minor-tick, and numeric format options.
    pub options: AxisOptions,
    /// Normal sign for tick strokes (`+1` default positive normal, `-1` opposite side).
    pub(crate) tick_side: i8,
    /// Normal sign for tick labels (`+1` default positive normal, `-1` opposite side).
    pub(crate) label_side: i8,
}

impl FloatingAxis {
    /// Construct a floating axis at constant `fixed == value` (`fixed` must be `X` or `Y`).
    pub fn at(fixed: AxisRef, value: f64) -> Result<Self> {
        if !matches!(fixed, AxisRef::X | AxisRef::Y) {
            return Err(Error::Data(
                "floating axis `fixed` component must be AxisRef::X or AxisRef::Y".into(),
            ));
        }
        if !value.is_finite() {
            return Err(Error::Data(
                format!("floating axis coordinate must be finite; got {value}").into(),
            ));
        }
        Ok(Self {
            fixed,
            at: value,
            name: None,
            grid: None,
            extent: None,
            options: AxisOptions::default(),
            tick_side: 1,
            label_side: 1,
        })
    }

    /// Flip or set the tick stroke side relative to the curve normal (`true` = positive, `false` = negative).
    #[must_use]
    pub const fn tick_side_positive(mut self, positive: bool) -> Self {
        self.tick_side = if positive { 1 } else { -1 };
        self
    }

    /// Flip or set the tick label side relative to the curve normal (`true` = positive, `false` = negative).
    #[must_use]
    pub const fn label_side_positive(mut self, positive: bool) -> Self {
        self.label_side = if positive { 1 } else { -1 };
        self
    }

    /// Set continuous axis scale for tick spacing along the varying coordinate.
    pub fn scale(mut self, scale: crate::coordinates::AxisScale) -> Result<Self> {
        scale.validate()?;
        self.options = self.options.scale(scale);
        Ok(self)
    }

    /// Reverse visual tick/direction order option on this floating axis.
    #[must_use]
    pub fn reversed(mut self, reversed: bool) -> Self {
        self.options = self.options.reversed(reversed);
        self
    }

    /// Set disjoint open-interval breaks along the varying coordinate.
    pub fn breaks(mut self, breaks: impl IntoIterator<Item = AxisInterval>) -> Result<Self> {
        self.options = self.options.breaks(breaks)?;
        Ok(self)
    }

    /// Replace full `AxisOptions` on this floating axis.
    #[must_use]
    pub fn options(mut self, options: AxisOptions) -> Self {
        self.options = options;
        self
    }

    /// Assign an addressing name for `NumericTarget::floating_tick(name)`.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Attach to a named [`CoordinateGrid`] overlay rather than the host coordinate system.
    #[must_use]
    pub fn grid(mut self, grid: impl Into<String>) -> Self {
        self.grid = Some(grid.into());
        self
    }

    /// Restrict the varying coordinate to `[min, max]`.
    pub fn extent(mut self, min: f64, max: f64) -> Result<Self> {
        if !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Data(
                format!("floating axis extent must be finite with min < max; got ({min}, {max})")
                    .into(),
            ));
        }
        self.extent = Some((min, max));
        Ok(self)
    }

    /// Set axis title.
    #[must_use]
    pub fn label(mut self, label: impl Into<Text>) -> Self {
        self.options = self.options.label(label);
        self
    }

    /// Set or clear major tick formatter.
    #[must_use]
    pub fn format(mut self, format: Option<NumericFormat>) -> Self {
        self.options = self.options.format(format);
        self
    }

    /// Set explicit ticks along the varying coordinate.
    #[must_use]
    pub fn ticks(mut self, ticks: Vec<AxisTick>) -> Self {
        self.options = self.options.ticks(ticks);
        self
    }

    /// Set tick generation policy.
    #[must_use]
    pub fn generation(mut self, generation: TickGeneration) -> Self {
        self.options = self.options.generation(generation);
        self
    }

    /// Set minor ticks.
    #[must_use]
    pub fn minor_ticks(mut self, minor: MinorTicks) -> Self {
        self.options = self.options.minor_ticks(minor);
        self
    }

    /// Toggle visibility.
    #[must_use]
    pub fn visible(mut self, visible: bool) -> Self {
        self.options = self.options.visible(visible);
        self
    }

    /// Sample visible curve pieces along the varying coordinate, splitting cleanly at open breaks.
    #[must_use]
    pub fn sample_varying_segments(extent: (f64, f64), breaks: &[AxisInterval]) -> Vec<(f64, f64)> {
        let mut active: Vec<(f64, f64)> = breaks
            .iter()
            .filter(|b| b.upper() > extent.0 && b.lower() < extent.1)
            .map(|b| (b.lower().max(extent.0), b.upper().min(extent.1)))
            .collect();
        active.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut pieces = Vec::new();
        let mut cursor = extent.0;
        for (blo, bhi) in active {
            if blo > cursor {
                pieces.push((cursor, blo));
            }
            cursor = cursor.max(bhi);
        }
        if cursor < extent.1 {
            pieces.push((cursor, extent.1));
        }
        pieces
    }
}

#[cfg(test)]
mod tests {
    use super::{Coordinates, Domain2D, FloatingAxis, Inverse2D};
    use crate::coordinates::AxisInterval;

    #[test]
    fn df16_topic07_parabolic_curvilinear_and_break_split() {
        let coords = Coordinates::curvilinear(
            Domain2D::rect((-1.0, 1.0), (0.0, 1.0)).expect("rect"),
            |[u, v]| Ok([u, v + u * u]),
            |[x, y]| Ok(Inverse2D::one([x, y - x * x])),
        )
        .expect("coords");
        let p_lo = coords.forward([-1.0, 0.5]).expect("f");
        assert!((p_lo[0] + 1.0).abs() < 1e-12 && (p_lo[1] - 1.5).abs() < 1e-12);
        let p_mid = coords.forward([0.0, 0.5]).expect("f");
        assert!(p_mid[0].abs() < 1e-12 && (p_mid[1] - 0.5).abs() < 1e-12);
        let p_hi = coords.forward([1.0, 0.5]).expect("f");
        assert!((p_hi[0] - 1.0).abs() < 1e-12 && (p_hi[1] - 1.5).abs() < 1e-12);
        let p = coords.forward([0.5, 0.5]).expect("f");
        assert!((p[0] - 0.5).abs() < 1e-12 && (p[1] - 0.75).abs() < 1e-12);
        assert_eq!(
            coords.inverse(p).expect("inv"),
            Inverse2D::Unique([0.5, 0.5])
        );
        let segs = FloatingAxis::sample_varying_segments(
            (-1.0, 1.0),
            &[AxisInterval::open(-0.25, 0.25).expect("open")],
        );
        assert_eq!(segs, vec![(-1.0, -0.25), (0.25, 1.0)]);
    }

    #[test]
    fn df16_topic07_folded_projection_multiple_and_empty_preimages() {
        let coords = Coordinates::curvilinear(
            Domain2D::rect((-2.0, 2.0), (0.0, 1.0)).expect("rect"),
            |[u, v]| Ok([u * u, v]),
            |[x, y]| {
                if x < 0.0 {
                    Ok(Inverse2D::None)
                } else if x == 0.0 {
                    Ok(Inverse2D::one([0.0, y]))
                } else {
                    let r = x.sqrt();
                    Ok(Inverse2D::many(vec![[-r, y], [r, y]]))
                }
            },
        )
        .expect("coords");
        assert_eq!(
            coords.inverse([1.0, 0.3]).expect("inv"),
            Inverse2D::Multiple(vec![[-1.0, 0.3], [1.0, 0.3]])
        );
        assert_eq!(coords.inverse([-1.0, 0.3]).expect("inv"), Inverse2D::None);
    }

    #[test]
    fn df16_topic07_two_triangle_calibration_and_edge_dedup() {
        // Unit square split along diagonal (0,0)-(1,1), X = u, Y = v + u.
        let coords = Coordinates::triangulated(
            vec![0.0, 1.0, 1.0, 0.0],
            vec![0.0, 0.0, 1.0, 1.0],
            vec![[0, 1, 2], [0, 2, 3]],
            vec![0.0, 1.0, 1.0, 0.0],
            vec![0.0, 1.0, 2.0, 1.0],
        )
        .expect("mesh");
        let mapped = coords.forward([0.25, 0.5]).expect("fwd");
        assert!((mapped[0] - 0.25).abs() < 1e-12 && (mapped[1] - 0.75).abs() < 1e-12);
        // Shared diagonal edge point (0.5, 0.5) -> (0.5, 1.0) MUST deduplicate to Unique!
        let inv_edge = coords.inverse([0.5, 1.0]).expect("inv");
        match inv_edge {
            Inverse2D::Unique([u, v]) => {
                assert!((u - 0.5).abs() < 1e-10 && (v - 0.5).abs() < 1e-10);
            }
            other => panic!("expected deduplicated Unique on shared edge, got {other:?}"),
        }
        // Missing one target node reports the exact role `y`.
        let err = Coordinates::triangulated(
            vec![0.0, 1.0, 1.0, 0.0],
            vec![0.0, 0.0, 1.0, 1.0],
            vec![[0, 1, 2], [0, 2, 3]],
            vec![0.0, 1.0, 1.0, 0.0],
            vec![0.0, 1.0, 2.0],
        )
        .unwrap_err();
        assert!(err.to_string().contains('y'));
    }
}
