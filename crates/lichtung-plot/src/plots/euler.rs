//! Euler and Venn semantics. The common set algebra is evaluated once;
//! quantities, member identities and diagnostics share its region order.
use crate::{
    builder::PlotDescription,
    data::{
        set_membership::{format_raw_key, EvaluatedSetMembership, SetQuantity},
        IntersectionMode, IntersectionSort, NdArray, RawKey, RawKeyValues, SetMembership,
        SetMissingPolicy,
    },
    elements::{ElementRef, Geometry2D},
    input::PlotInput,
    render::region::{
        decompose_disjoint_regions,
        ellipses::{Ellipse, Face, Integral},
        RegionComponent,
    },
    Error, NumericValues, Result,
};
use kurbo::{BezPath, Shape};
use std::{collections::BTreeMap, sync::Arc};
mod fit;
mod paint;
pub(crate) use paint::{measure, EulerPayload};

/// Interpretation of the relationship between areas and quantities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EulerMode {
    /// Fit normalized exclusive quantities.
    #[default]
    Euler,
    /// Require every nonempty subset as a separate schematic region.
    Venn,
}
/// Boundary family used when generating a diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EulerShape {
    /// Equal semi-axes.
    #[default]
    Circle,
    /// Two positive semi-axes and a mathematical rotation.
    Ellipse,
}
/// Why diagram construction stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EulerStatus {
    /// Authored boundaries measured without optimization.
    Supplied,
    /// Fixed, complete schematic Venn layout.
    Schematic,
    /// Actual share residual plus geometry error met tolerance.
    Tolerance,
    /// Optimization reached the requested evaluation budget.
    IterationLimit,
    /// No decrease at the minimum pattern-search step.
    Stalled,
    /// Required regions exceed the arrangement's face-count bound.
    Infeasible,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EulerSpec {
    pub(crate) mode: EulerMode,
    pub(crate) shape: EulerShape,
    pub(crate) seed: u64,
    pub(crate) max_iterations: usize,
    pub(crate) area_tolerance: f64,
    pub(crate) allow_approximate: bool,
    pub(crate) region_labels: bool,
    pub(crate) missing: SetMissingPolicy,
    pub(crate) boundaries: Option<Geometry2D>,
}

impl Default for EulerSpec {
    fn default() -> Self {
        Self {
            mode: EulerMode::Euler,
            shape: EulerShape::Circle,
            seed: 0,
            max_iterations: 2000,
            area_tolerance: 0.01,
            allow_approximate: false,
            region_labels: true,
            missing: SetMissingPolicy::Reject,
            boundaries: None,
        }
    }
}

/// Measurements and exclusive region provenance for one diagram.
#[derive(Debug, Clone)]
pub struct EulerResult(Arc<Outcome>);
#[derive(Debug)]
struct Outcome {
    membership: super::UpsetResult,
    boundaries: Geometry2D,
    mode: EulerMode,
    status: EulerStatus,
    iterations: usize,
    areas: Vec<f64>,
    region_error: Option<Vec<f64>>,
    stress: Option<f64>,
    diag_error: Option<f64>,
    geometry_error: f64,
    approximate: bool,
}
impl EulerResult {
    /// Original set keys in membership order.
    #[must_use]
    pub fn set_keys(&self) -> &RawKeyValues {
        self.0.membership.set_keys()
    }
    /// Every nonempty subset, each in canonical set order.
    #[must_use]
    pub fn region_keys(&self) -> &[Arc<[RawKey]>] {
        self.0.membership.intersection_keys()
    }
    /// Exact exclusive targets for unweighted observations and counts.
    #[must_use]
    pub fn region_counts(&self) -> Option<&crate::data::IntegerValues> {
        self.0.membership.intersection_counts()
    }
    /// Exclusive targets for weighted observations and supplied mass.
    #[must_use]
    pub fn region_mass(&self) -> Option<&NumericValues> {
        self.0.membership.intersection_mass()
    }
    /// Original unit of the target mass.
    #[must_use]
    pub fn mass_unit(&self) -> Option<&crate::units::Unit> {
        self.0.membership.mass_unit()
    }
    /// Original members of each exclusive region.
    #[must_use]
    pub fn members(&self) -> &[Option<crate::data::SourceMembers>] {
        self.0.membership.members()
    }
    /// Original members of one keyed exclusive region.
    pub fn members_for(&self, keys: &[RawKey]) -> Result<Option<&crate::data::SourceMembers>> {
        self.0.membership.members_for(keys)
    }
    /// Original observation members per set.
    #[must_use]
    pub fn set_members(&self) -> &[Option<crate::data::SourceMembers>] {
        self.0.membership.set_members()
    }
    /// Omitted observation members, if applicable.
    #[must_use]
    pub fn omitted_members(&self) -> Option<&crate::data::SourceMembers> {
        self.0.membership.omitted_members()
    }
    /// Number of incomplete observations omitted by policy.
    #[must_use]
    pub fn omitted_count(&self) -> usize {
        self.0.membership.omitted_count()
    }
    /// Authored or generated geometry in original planar coordinates.
    #[must_use]
    pub fn boundaries(&self) -> &Geometry2D {
        &self.0.boundaries
    }
    /// Actual exclusive areas in squared planar units.
    #[must_use]
    pub fn areas(&self) -> &[f64] {
        &self.0.areas
    }
    /// Absolute area-share differences for proportional Euler diagrams only.
    #[must_use]
    pub fn region_error(&self) -> Option<&[f64]> {
        self.0.region_error.as_deref()
    }
    /// Relative squared residual after least-squares scaling, absent for Venn.
    #[must_use]
    pub fn stress(&self) -> Option<f64> {
        self.0.stress
    }
    /// Maximum absolute region-share residual, absent for Venn.
    #[must_use]
    pub fn diag_error(&self) -> Option<f64> {
        self.0.diag_error
    }
    /// Numerical area-share uncertainty, independent of fit residual.
    #[must_use]
    pub fn geometry_error(&self) -> f64 {
        self.0.geometry_error
    }
    /// Whether the Euler tolerance was not attained.
    #[must_use]
    pub fn approximate(&self) -> bool {
        self.0.approximate
    }
    /// Authored mode.
    #[must_use]
    pub fn mode(&self) -> EulerMode {
        self.0.mode
    }
    /// Stop reason.
    #[must_use]
    pub fn status(&self) -> EulerStatus {
        self.0.status
    }
    /// Number of search candidates evaluated (including initialization).
    #[must_use]
    pub fn iterations(&self) -> usize {
        self.0.iterations
    }
}

pub(crate) fn keys(g: &Geometry2D) -> Result<&RawKeyValues> {
    g.get_keyed_ellipses()
        .map(crate::elements::KeyedEllipses::keys)
        .or_else(|| {
            g.get_keyed_polygons()
                .map(crate::elements::KeyedPolygons::keys)
        })
        .ok_or_else(|| Error::Data("Euler requires keyed ellipses or keyed polygons".into()))
}

pub(crate) fn validate_keys(m: &SetMembership, g: &Geometry2D) -> Result<Vec<usize>> {
    if m.set_count() > 10 || keys(g)?.len() > m.set_count() {
        return Err(Error::Data(
            "Euler boundary or membership key count exceeds available sets".into(),
        ));
    }
    keys(g)?
        .iter()
        .map(|key| {
            m.set_keys()
                .iter()
                .position(|k| k == key)
                .ok_or_else(|| Error::Data(format!("unknown Euler boundary key {key:?}").into()))
        })
        .collect()
}

fn geometry(m: &SetMembership, shapes: &[(usize, Ellipse)]) -> Result<Geometry2D> {
    Geometry2D::keyed_ellipses(
        RawKeyValues::new(
            "keys",
            shapes
                .iter()
                .map(|(i, _)| m.set_keys().get(*i).flatten().expect("key").clone()),
        )?,
        NdArray::new(
            [shapes.len(), 2],
            shapes.iter().flat_map(|(_, e)| [e.x, e.y]).collect(),
        )?,
        NdArray::new(
            [shapes.len(), 2],
            shapes.iter().flat_map(|(_, e)| [e.a, e.b]).collect(),
        )?,
        NumericValues::new("rotation_deg", shapes.iter().map(|(_, e)| e.degrees)),
    )
}

fn polygons(g: &crate::elements::KeyedPolygons, indices: &[usize]) -> Result<Integral> {
    let mut budget = 1024usize;
    for p in g
        .polygons()
        .iter()
        .flat_map(crate::elements::MultiPolygon::polygons)
    {
        for ring in std::iter::once(p.exterior()).chain(p.hole_rings().iter().map(Vec::as_slice)) {
            budget = budget
                .checked_sub(ring.len())
                .ok_or_else(|| Error::Data("Euler polygon vertex budget exceeded".into()))?;
        }
    }
    for mp in g.polygons() {
        crate::render::region::validate_polygon_set(mp)?;
    }
    let paths: Vec<_> = g
        .polygons()
        .iter()
        .map(|p| p.to_path2d().to_kurbo())
        .collect();
    let comps: Vec<_> = paths
        .iter()
        .zip(g.polygons())
        .map(|(path, p)| RegionComponent {
            path,
            fill_rule: p.get_fill_rule(),
        })
        .collect();
    let mut faces = BTreeMap::new();
    for region in decompose_disjoint_regions(&comps)? {
        let mask = region
            .members
            .iter()
            .fold(0, |mask, &i| mask | (1 << indices[i]));
        let face = Face::polygon(region.area, region.path);
        faces.insert(mask, face);
    }
    Ok(Integral {
        faces,
        share_error: 8. * f64::EPSILON,
    })
}

fn supplied(
    geometry: &Geometry2D,
    membership: &SetMembership,
    spec: &EulerSpec,
) -> Result<Integral> {
    let indices = validate_keys(membership, geometry)?;
    if let Some(ellipses) = geometry.get_keyed_ellipses() {
        let shapes: Vec<_> = indices
            .iter()
            .enumerate()
            .map(|(slot, &index)| {
                let (x, y, a, b, degrees) = ellipses.get_params(slot).expect("validated ellipse");
                (
                    index,
                    Ellipse {
                        x,
                        y,
                        a,
                        b,
                        degrees,
                    },
                )
            })
            .collect();
        fit::evaluate(&shapes, spec, true)
    } else {
        polygons(
            geometry.get_keyed_polygons().expect("validated polygons"),
            &indices,
        )
    }
}

#[derive(Debug)]
pub(crate) struct PreparedEuler {
    result: EulerResult,
    region_rows: Vec<Option<Arc<crate::data::SourceRows>>>,
    set_rows: Vec<Option<Arc<crate::data::SourceRows>>>,
    boundary_members: Vec<Option<crate::data::SourceMembers>>,
    paths: Vec<(usize, BezPath, String)>,
    outlines: Vec<(usize, BezPath, String)>,
    note: String,
    pub(crate) ranges: [(f64, f64); 2],
}
impl PreparedEuler {
    pub(crate) fn scientific_result(&self) -> EulerResult {
        self.result.clone()
    }
    pub(crate) fn labels(&self) -> impl Iterator<Item = &str> {
        self.paths
            .iter()
            .chain(&self.outlines)
            .map(|p| p.2.as_str())
            .chain([self.note.as_str()])
            .filter(|s| !s.is_empty())
    }
}

fn mask(subset: &[usize]) -> usize {
    subset.iter().fold(0, |m, &i| m | (1 << i))
}
fn targets(e: &EvaluatedSetMembership) -> Result<Vec<f64>> {
    if !e.algebra.union.is_positive() {
        return Err(Error::Data(
            "Euler proportions require positive union mass".into(),
        ));
    }
    let mut w = vec![0.; e.intersections.len() + 1];
    for item in &e.intersections {
        let v = item.quantity.ratio_to_max(&e.algebra.union)?;
        if v == 0. && item.quantity.is_positive() {
            return Err(Error::Data("Euler target share underflow".into()));
        }
        w[mask(&item.subset)] = v;
    }
    Ok(w)
}

// Compensate sums over the full region domain, including very small faces.
fn area_sum(areas: &[f64]) -> f64 {
    let (mut sum, mut correction) = (0., 0.);
    for &value in areas {
        let inc = value - correction;
        let next = sum + inc;
        correction = (next - sum) - inc;
        sum = next;
    }
    sum
}

fn diagnostics(o: &mut Outcome, w: &[f64]) -> Result<()> {
    let total = area_sum(&o.areas);
    if !total.is_normal() {
        return Err(Error::Data(
            "Euler requires a finite positive boundary union".into(),
        ));
    }
    if o.mode == EulerMode::Venn {
        return Ok(());
    }
    let ww = w.iter().map(|v| v * v).sum::<f64>();
    let a: Vec<_> = o.areas.iter().map(|v| v / total).collect();
    let beta = a.iter().zip(w).map(|(v, t)| v * t).sum::<f64>() / ww;
    o.stress = Some(
        a.iter()
            .zip(w)
            .map(|(v, t)| (v - beta * t).powi(2))
            .sum::<f64>()
            / a.iter().map(|v| v * v).sum::<f64>(),
    );
    let errors: Vec<_> = a.iter().zip(w).map(|(v, t)| (v - t).abs()).collect();
    o.diag_error = Some(errors.iter().copied().fold(0., f64::max));
    o.region_error = Some(errors);
    Ok(())
}

fn outlines(
    geometry: &Geometry2D,
    membership: &SetMembership,
) -> Result<Vec<(usize, BezPath, String)>> {
    let mut paths = Vec::new();
    for (slot, index) in validate_keys(membership, geometry)?.into_iter().enumerate() {
        let path = if let Some(ellipses) = geometry.get_keyed_ellipses() {
            let (x, y, a, b, degrees) = ellipses.get_params(slot).expect("ellipse");
            let ellipse = kurbo::Ellipse::new((x, y), (a, b), (degrees % 360.).to_radians());
            ellipse.to_path(a.max(b) * 1e-7)
        } else {
            geometry.get_keyed_polygons().expect("polygons").polygons()[slot]
                .to_path2d()
                .to_kurbo()
        };
        if !path.elements().is_empty() {
            paths.push((
                index,
                path,
                format_raw_key(membership.set_keys().get(index).flatten().expect("key")),
            ));
        }
    }
    Ok(paths)
}

fn measure_boundaries(
    m: &SetMembership,
    spec: &EulerSpec,
    e: &EvaluatedSetMembership,
    w: Option<&[f64]>,
) -> Result<(Geometry2D, Integral, EulerStatus, usize)> {
    let (boundaries, integral, status, iterations) = if let Some(g) = &spec.boundaries {
        (g.clone(), supplied(g, m, spec)?, EulerStatus::Supplied, 0)
    } else {
        let sol = fit::solve(w, m.set_count(), spec)?;
        (
            geometry(m, &sol.shapes)?,
            sol.integral,
            sol.status,
            sol.iterations,
        )
    };
    if integral.share_error >= spec.area_tolerance {
        return Err(Error::Data(
            format!(
                "Euler geometry share error {} exceeds numerical tolerance {}",
                integral.share_error, spec.area_tolerance
            )
            .into(),
        ));
    }
    for (i, q) in e.algebra.set_totals.iter().enumerate() {
        if q.is_positive() && !integral.faces.keys().any(|k| k & (1 << i) != 0) {
            return Err(Error::Data(
                format!(
                    "missing positive-area boundary for {:?}",
                    m.set_keys().get(i)
                )
                .into(),
            ));
        }
    }
    Ok((boundaries, integral, status, iterations))
}

fn annotation(o: &mut Outcome, spec: &EulerSpec) -> Result<String> {
    let status = o.status;
    Ok(if spec.mode == EulerMode::Venn {
        let sum = area_sum(&o.areas);
        if o.areas.iter().any(|a| a / sum <= o.geometry_error) {
            return Err(Error::Data(
                "Venn requires a distinguishable region for every nonempty subset".into(),
            ));
        }
        "Venn (areas not proportional)".to_owned()
    } else {
        let diag = o.diag_error.expect("positive target");
        o.approximate = diag + o.geometry_error > spec.area_tolerance;
        if o.approximate && !spec.allow_approximate {
            return Err(Error::Data(format!("Euler {status:?}: diag_error={diag}, geometry_error={}, tolerance={}; allow_approximate required",o.geometry_error,spec.area_tolerance).into()));
        }
        if o.approximate {
            if diag < 1e-5 {
                format!("Approximate: diag_error = {diag:.3e}")
            } else {
                format!("Approximate: diag_error = {diag:.6}")
            }
        } else {
            String::new()
        }
    })
}

pub(crate) fn prepare(chart: &PlotDescription, owner: &ElementRef) -> Result<PreparedEuler> {
    let PlotInput::Euler {
        membership: input,
        weights,
        spec,
    } = chart.payload.input.as_ref()
    else {
        return Err(Error::Render("expected Euler input".into()));
    };
    let set_count = input.set_count();
    if !(1..=10).contains(&set_count) {
        return Err(Error::Data(
            "Euler supports 1 to 10 sets within the exclusive region budget".into(),
        ));
    }
    if chart
        .payload
        .source_rows
        .as_ref()
        .is_some_and(|s| s.len() != chart.payload.input.len())
    {
        return Err(Error::Data(
            "Euler source rows must match observations or supplied entries".into(),
        ));
    }
    let evaluated = input.evaluate(
        weights.as_ref(),
        spec.missing,
        IntersectionMode::Exclusive,
        IntersectionSort::Input,
        None,
        None,
        false,
        true,
    )?;
    // Schematic regions depend on the set keys, even when a positive
    // count's fraction of the union cannot be represented in binary64.
    let weights_by_mask = match spec.mode {
        EulerMode::Euler => Some(targets(&evaluated)?),
        EulerMode::Venn => None,
    };
    let (boundaries, mut integral, status, iterations) =
        measure_boundaries(input, spec, &evaluated, weights_by_mask.as_deref())?;
    let mut outcome = Outcome {
        membership: super::UpsetResult::build(chart, owner, input, &evaluated)?,
        mode: spec.mode,
        boundaries,
        status,
        iterations,
        areas: Vec::new(),
        region_error: None,
        stress: None,
        diag_error: None,
        approximate: false,
        geometry_error: integral.share_error,
    };
    let mut paths = Vec::new();
    let mut ordered = Vec::new();
    for (i, item) in evaluated.intersections.iter().enumerate() {
        let key = mask(&item.subset);
        if let Some(weights) = &weights_by_mask {
            ordered.push(weights[key]);
        }
        if let Some(face) = integral.faces.remove(&key) {
            outcome.areas.push(face.area);
            let label = if spec.region_labels {
                match &item.quantity {
                    SetQuantity::Count(c) => c.to_string(),
                    SetQuantity::Mass(v) => v.to_string(),
                }
            } else {
                String::new()
            };
            paths.push((i, face.path, label));
        } else {
            outcome.areas.push(0.);
        }
    }
    diagnostics(&mut outcome, &ordered)?;
    let note = annotation(&mut outcome, spec)?;
    assemble(chart, owner, input, spec, &evaluated, outcome, paths, note)
}

#[expect(
    clippy::too_many_arguments,
    reason = "join measured paths to original membership and boundary domains"
)]
fn assemble(
    chart: &PlotDescription,
    owner: &ElementRef,
    input: &SetMembership,
    spec: &EulerSpec,
    evaluated: &EvaluatedSetMembership,
    outcome: Outcome,
    paths: Vec<(usize, BezPath, String)>,
    note: String,
) -> Result<PreparedEuler> {
    let set_count = input.set_count();
    let outlines = outlines(&outcome.boundaries, input)?;
    let bounds = outlines
        .iter()
        .map(|(_, p, _)| p.bounding_box())
        .reduce(|a, b| a.union(b))
        .ok_or_else(|| Error::Data("empty Euler bounds".into()))?;
    let ranges = [(bounds.x0, bounds.x1), (bounds.y0, bounds.y1)];
    if ranges.iter().any(|&(a, b)| !(b - a).is_normal()) {
        return Err(Error::Data(
            "Euler planar extent cannot be represented".into(),
        ));
    }
    let select = |rows: Option<&[usize]>| -> Result<_> {
        rows.zip(chart.payload.source_rows.as_ref())
            .map(|(r, ids)| ids.select(r).map(Arc::new))
            .transpose()
    };
    let region_rows = evaluated
        .intersections
        .iter()
        .map(|item| select(item.member_rows.as_deref()))
        .collect::<Result<Vec<_>>>()?;
    let set_rows = (0..set_count)
        .map(|i| {
            select(
                evaluated
                    .algebra
                    .set_member_rows
                    .as_ref()
                    .map(|sets| sets[i].as_slice()),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut boundary_members = outcome.membership.set_members().to_vec();
    if let Some(g) = &spec.boundaries {
        let originals = chart.primary_layer_data(&owner.declaration());
        let value = crate::data::select_value(&originals, crate::data::DataRole::Geometry.into())?;
        for (slot, j) in validate_keys(input, g)?.into_iter().enumerate() {
            let supplied = value.members(crate::data::MemberAddress::Slot(slot))?;
            boundary_members[j] = match (boundary_members[j].take(), supplied) {
                (Some(a), Some(b)) => crate::data::SourceMembers::concatenate(&[Some(a), Some(b)])?,
                (a, b) => a.or(b),
            };
        }
    }
    Ok(PreparedEuler {
        result: EulerResult(Arc::new(outcome)),
        paths,
        outlines,
        note,
        ranges,
        region_rows,
        set_rows,
        boundary_members,
    })
}
