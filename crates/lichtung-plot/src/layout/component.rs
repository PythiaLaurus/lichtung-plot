//! Public protocol for responsive user-defined element group layouts.
//!
//! A component layout receives measured child requirements during intrinsic
//! preparation and immutable child plans under constraints during native layout.
//! It never receives the device, output, or a scientific preparation context.

use std::{borrow::Borrow, fmt, sync::Arc};

use crate::data::InstanceId;
use crate::layout::fit::{self, FitFailure, FitKind, FitScope};
use crate::layout::{ComponentAddress, InkExtent, Rect};
use crate::{Error, Result};

/// Placement options for one Plot component outside rail.
///
/// The side selects one of the four physical plot edges and `gap` is an exact
/// CSS-pixel clearance between the rail track and the remaining plot body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComponentOptions {
    side: crate::coordinates::AxisSide,
    gap: f64,
}

impl ComponentOptions {
    /// Place a component rail on the selected physical plot side.
    #[must_use]
    pub const fn side(side: crate::coordinates::AxisSide) -> Self {
        Self { side, gap: 0.0 }
    }

    /// Set the exact finite nonnegative CSS-pixel clearance to the plot body.
    pub fn gap(mut self, gap: f64) -> Result<Self> {
        if !gap.is_finite() || gap < 0.0 {
            return Err(Error::Data(
                "component rail gap must be finite and nonnegative CSS pixels".into(),
            ));
        }
        self.gap = if gap == 0.0 { 0.0 } else { gap };
        Ok(self)
    }

    /// Limit this rail to the addressed Plot panels, using original facet keys.
    #[must_use]
    pub fn target(self, target: impl Into<crate::elements::ViewTarget>) -> ComponentSelection {
        ComponentSelection {
            rail: Some(self),
            target: Some(target.into()),
        }
    }

    /// Selected physical side.
    #[must_use]
    pub const fn get_side(&self) -> crate::coordinates::AxisSide {
        self.side
    }

    /// Exact CSS-pixel clearance to the plot body.
    #[must_use]
    pub const fn get_gap(&self) -> f64 {
        self.gap
    }
}

/// Placement accepted by [`crate::Plot::component_with`]. Use
/// [`ComponentOptions::target`] for a rail, or pass a [`crate::elements::ViewTarget`]
/// or [`crate::layout::PanelPath`] directly for gridlines, floating placements or a component with an intrinsic side.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentSelection {
    pub(crate) rail: Option<ComponentOptions>,
    pub(crate) target: Option<crate::elements::ViewTarget>,
}

impl From<ComponentOptions> for ComponentSelection {
    fn from(rail: ComponentOptions) -> Self {
        Self {
            rail: Some(rail),
            target: None,
        }
    }
}

impl From<crate::elements::ViewTarget> for ComponentSelection {
    fn from(target: crate::elements::ViewTarget) -> Self {
        Self {
            rail: None,
            target: Some(target),
        }
    }
}

impl From<crate::layout::PanelPath> for ComponentSelection {
    fn from(path: crate::layout::PanelPath) -> Self {
        crate::elements::ViewTarget::panel(path).into()
    }
}

/// Hard minimum and natural preferred dimensions of a component declaration.
///
/// All values are CSS pixels and must be finite and nonnegative. Preferred
/// dimensions must not be smaller than the corresponding hard minima.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Requirements {
    /// Required minimum width and height in CSS pixels.
    pub hard: (f64, f64),
    /// Natural preferred width and height in CSS pixels.
    pub preferred: (f64, f64),
    /// Whether the preferred height depends on the assigned width.
    pub width_dependent: bool,
}

impl Requirements {
    /// Construct validated component requirements.
    pub fn new(hard: (f64, f64), preferred: (f64, f64), width_dependent: bool) -> Result<Self> {
        let requirements = Self {
            hard,
            preferred,
            width_dependent,
        };
        requirements.validate()?;
        Ok(requirements)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let valid = [self.hard.0, self.hard.1, self.preferred.0, self.preferred.1]
            .into_iter()
            .all(|value| value.is_finite() && value >= 0.0)
            && self.preferred.0 >= self.hard.0
            && self.preferred.1 >= self.hard.1;
        if valid {
            Ok(())
        } else {
            Err(Error::Data(
                "component requirements must be finite nonnegative values with preferred dimensions at least as large as hard minima"
                    .into(),
            ))
        }
    }
}

/// Width and height constraints offered to a responsive component measurement.
///
/// Missing maxima are unbounded. A maximum, when present, is finite and at
/// least the corresponding minimum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Constraints {
    /// Minimum required width in CSS pixels.
    pub min_width: f64,
    /// Maximum available width, or unbounded when None.
    pub max_width: Option<f64>,
    /// Minimum required height in CSS pixels.
    pub min_height: f64,
    /// Maximum available height, or unbounded when None.
    pub max_height: Option<f64>,
}

impl Constraints {
    /// Construct validated measurement constraints.
    pub fn new(
        min_width: f64,
        max_width: Option<f64>,
        min_height: f64,
        max_height: Option<f64>,
    ) -> Result<Self> {
        let constraints = Self {
            min_width,
            max_width,
            min_height,
            max_height,
        };
        constraints.validate()?;
        Ok(constraints)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let values = [self.min_width, self.min_height];
        let maximized = [self.max_width, self.max_height];
        let valid = values
            .into_iter()
            .all(|value| value.is_finite() && value >= 0.0)
            && maximized
                .into_iter()
                .all(|value| value.is_none_or(|bound| bound.is_finite() && bound >= 0.0))
            && self.max_width.is_none_or(|bound| self.min_width <= bound)
            && self.max_height.is_none_or(|bound| self.min_height <= bound);
        if valid {
            Ok(())
        } else {
            Err(Error::Data(
                "component constraints must be finite nonnegative values with minima not exceeding maxima"
                    .into(),
            ))
        }
    }

    pub(crate) fn key(&self) -> ConstraintKey {
        fn bits(value: f64) -> u64 {
            if value == 0.0 {
                0
            } else {
                value.to_bits()
            }
        }
        let option_bits = |value: Option<f64>| value.map(bits);
        ConstraintKey {
            min_width: bits(self.min_width),
            max_width: option_bits(self.max_width),
            min_height: bits(self.min_height),
            max_height: option_bits(self.max_height),
        }
    }
}

/// Identity of one component layout host occurrence in one Canvas operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ComponentPlanToken {
    pub(crate) host: InstanceId,
    pub(crate) constraints: ConstraintKey,
    pub(crate) context: InstanceId,
}

/// Canonical bits of one component measurement constraint tuple.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConstraintKey {
    min_width: u64,
    max_width: Option<u64>,
    min_height: u64,
    max_height: Option<u64>,
}

/// Frozen resolved text carried by a leaf child plan for native replay.
#[derive(Clone)]
pub(crate) struct LeafTextPlan {
    pub(crate) plan: crate::layout::ResolvedTextPlan,
}

/// Native child data behind an immutable leaf component plan.
pub(crate) struct LeafChildPlan {
    pub(crate) size: (f64, f64),
    pub(crate) origin: (f64, f64),
    pub(crate) ink: InkExtent,
    pub(crate) baseline: Option<f64>,
    pub(crate) clips: Vec<Rect>,
    pub(crate) text: Option<LeafTextPlan>,
}

/// Native child data behind an immutable nested component group plan.
pub(crate) struct GroupChildPlan {
    pub(crate) size: (f64, f64),
    pub(crate) origin: (f64, f64),
    pub(crate) ink: InkExtent,
    pub(crate) baseline: Option<f64>,
    pub(crate) clips: Vec<Rect>,
    pub(crate) plan: ComponentPlan,
}

/// Result of measuring one native child under constraints.
pub(crate) enum ChildMeasureResult {
    Measured(LeafChildPlan),
    MeasuredGroup(GroupChildPlan),
    Miss(FitFailure),
}

/// Native host backend used by a component measure context.
pub(crate) trait ComponentMeasureBackend {
    fn child_count(&self) -> usize;
    fn child_requirements(&self, index: usize) -> Result<Requirements>;
    fn measure_child(
        &mut self,
        index: usize,
        constraints: Constraints,
        parent_scope: &FitScope,
    ) -> Result<ChildMeasureResult>;
}

#[derive(Clone)]
enum PlanKind {
    Leaf {
        origin: (f64, f64),
    },
    ChildGroup {
        origin: (f64, f64),
        inner: ComponentPlan,
    },
    Finished,
}

#[derive(Clone)]
pub(crate) struct PlacedPlan {
    pub(crate) index: usize,
    pub(crate) shift: (f64, f64),
    pub(crate) plan: ComponentPlan,
}

struct ComponentPlanData {
    token: ComponentPlanToken,
    kind: PlanKind,
    size: (f64, f64),
    baseline: Option<f64>,
    ink: InkExtent,
    clips: Vec<Rect>,
    placements: Vec<PlacedPlan>,
    leaf_text: Option<LeafTextPlan>,
}

impl Drop for ComponentPlanData {
    fn drop(&mut self) {
        let mut work = Vec::new();
        if let PlanKind::ChildGroup { inner, .. } =
            std::mem::replace(&mut self.kind, PlanKind::Finished)
        {
            work.push(inner);
        }
        for placed in std::mem::take(&mut self.placements) {
            work.push(placed.plan);
        }
        while let Some(plan) = work.pop() {
            if let Ok(mut data) = Arc::try_unwrap(plan.inner) {
                if let PlanKind::ChildGroup { inner, .. } =
                    std::mem::replace(&mut data.kind, PlanKind::Finished)
                {
                    work.push(inner);
                }
                for placed in std::mem::take(&mut data.placements) {
                    work.push(placed.plan);
                }
            }
        }
    }
}

/// Immutable measured plan of one responsive component.
///
/// Plans are produced only by a native component measurement context. They
/// carry their host and constraint identity and cannot be transferred to
/// another host or incompatible constraints.
#[derive(Clone)]
pub struct ComponentPlan {
    inner: Arc<ComponentPlanData>,
}

impl fmt::Debug for ComponentPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ComponentPlan")
            .field("size", &self.inner.size)
            .field("baseline", &self.inner.baseline)
            .field("ink", &self.inner.ink)
            .field("placements", &self.inner.placements.len())
            .finish_non_exhaustive()
    }
}

impl ComponentPlan {
    pub(crate) fn leaf(token: ComponentPlanToken, child: LeafChildPlan) -> Self {
        Self {
            inner: Arc::new(ComponentPlanData {
                token,
                kind: PlanKind::Leaf {
                    origin: child.origin,
                },
                size: child.size,
                baseline: child.baseline,
                ink: child.ink,
                clips: child.clips,
                placements: Vec::new(),
                leaf_text: child.text,
            }),
        }
    }

    pub(crate) fn child_group(token: ComponentPlanToken, child: GroupChildPlan) -> Self {
        Self {
            inner: Arc::new(ComponentPlanData {
                token,
                kind: PlanKind::ChildGroup {
                    origin: child.origin,
                    inner: child.plan,
                },
                size: child.size,
                baseline: child.baseline,
                ink: child.ink,
                clips: child.clips,
                placements: Vec::new(),
                leaf_text: None,
            }),
        }
    }

    /// Final measured width and height in CSS pixels.
    pub fn size(&self) -> (f64, f64) {
        self.inner.size
    }

    /// Preferred baseline in CSS pixels from the component top, when present.
    pub fn baseline(&self) -> Option<f64> {
        self.inner.baseline
    }

    /// Actual local painted extent represented by this plan.
    pub fn ink(&self) -> InkExtent {
        self.inner.ink
    }

    /// Active rectangular clip scopes in component-local CSS pixels.
    pub fn clips(&self) -> &[Rect] {
        &self.inner.clips
    }

    pub(crate) fn token(&self) -> &ComponentPlanToken {
        &self.inner.token
    }

    pub(crate) fn is_finished_group(&self) -> bool {
        matches!(self.inner.kind, PlanKind::Finished)
    }

    pub(crate) fn origin(&self) -> Option<(f64, f64)> {
        match &self.inner.kind {
            PlanKind::Leaf { origin } | PlanKind::ChildGroup { origin, .. } => Some(*origin),
            PlanKind::Finished => None,
        }
    }

    pub(crate) fn nested_group_plan(&self) -> Option<&Self> {
        match &self.inner.kind {
            PlanKind::ChildGroup { inner, .. } => Some(inner),
            PlanKind::Leaf { .. } | PlanKind::Finished => None,
        }
    }

    pub(crate) fn text_plan(&self) -> Option<&crate::layout::ResolvedTextPlan> {
        self.inner.leaf_text.as_ref().map(|text| &text.plan)
    }

    pub(crate) fn baseline_child(&self) -> Result<Option<&PlacedPlan>> {
        for placed in &self.inner.placements {
            crate::operation::check()?;
            if placed.plan.baseline().is_some() {
                return Ok(Some(placed));
            }
        }
        Ok(None)
    }

    pub(crate) fn placement_for_child(&self, index: usize) -> Option<((f64, f64), &Self)> {
        self.inner
            .placements
            .binary_search_by_key(&index, |placed| placed.index)
            .ok()
            .map(|slot| {
                let placed = &self.inner.placements[slot];
                (placed.shift, &placed.plan)
            })
    }
}

/// Opaque placement handle returned by ComponentMeasureContext::place.
#[derive(Debug, Clone)]
pub struct ComponentPlacement {
    context: InstanceId,
    index: usize,
    position: (f64, f64),
    plan: ComponentPlan,
}

/// A fit miss carrying its actual native component address.
#[derive(Debug, Clone)]
pub struct ComponentFitMiss {
    token: ComponentPlanToken,
    failure: FitFailure,
}

impl ComponentFitMiss {
    /// Constraint kind for this miss.
    pub fn kind(&self) -> FitKind {
        self.failure.reason.kind
    }

    /// Actual structured component address of the failed component.
    pub fn address(&self) -> &ComponentAddress {
        &self.failure.reason.address
    }

    /// Human-readable cause at the native component.
    pub fn message(&self) -> &str {
        &self.failure.message
    }

    pub(crate) fn token(&self) -> &ComponentPlanToken {
        &self.token
    }

    pub(crate) fn into_failure(self) -> FitFailure {
        self.failure
    }
}

/// Result of one component measurement or layout attempt.
#[derive(Debug, Clone)]
pub enum ComponentOutcome {
    /// A complete immutable component plan.
    Measured(ComponentPlan),
    /// A real fit miss at an actual component address.
    Miss(ComponentFitMiss),
}

/// Context available while computing intrinsic child requirements.
pub struct ComponentIntrinsicContext<'a> {
    children: &'a [Requirements],
}

impl<'a> ComponentIntrinsicContext<'a> {
    pub(crate) fn new(children: &'a [Requirements]) -> Self {
        Self { children }
    }

    /// Number of direct children in declaration order.
    pub fn len(&self) -> usize {
        self.children.len()
    }

    /// Whether the group declares no children.
    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }

    /// Actual measured requirements of direct child index.
    pub fn child(&self, index: usize) -> Result<Requirements> {
        self.children
            .get(index)
            .copied()
            .ok_or_else(|| child_index_error(index, self.children.len()))
    }
}

/// Context available while measuring native child plans under constraints.
pub struct ComponentMeasureContext<'a> {
    token: ComponentPlanToken,
    constraints: Constraints,
    scope: FitScope,
    backend: &'a mut dyn ComponentMeasureBackend,
    measured: Vec<Option<ComponentPlan>>,
}

impl<'a> ComponentMeasureContext<'a> {
    pub(crate) fn new(
        host: InstanceId,
        constraints: Constraints,
        scope: FitScope,
        backend: &'a mut dyn ComponentMeasureBackend,
    ) -> Result<Self> {
        constraints.validate()?;
        let token = ComponentPlanToken {
            host,
            constraints: constraints.key(),
            context: InstanceId::new(),
        };
        let count = backend.child_count();
        let mut measured = Vec::new();
        fit::reserve(&mut measured, count, "component child plan slots")?;
        measured.resize_with(count, || None);
        Ok(Self {
            token,
            constraints,
            scope,
            backend,
            measured,
        })
    }

    pub(crate) fn token(&self) -> &ComponentPlanToken {
        &self.token
    }

    /// Number of direct children in declaration order.
    pub fn len(&self) -> usize {
        self.backend.child_count()
    }

    /// Whether the group declares no children.
    pub fn is_empty(&self) -> bool {
        self.backend.child_count() == 0
    }

    /// Actual measured requirements of direct child index.
    pub fn child(&self, index: usize) -> Result<Requirements> {
        self.backend.child_requirements(index)
    }

    fn check_child_index(&self, index: usize) -> Result<()> {
        let count = self.backend.child_count();
        if index >= count {
            return Err(child_index_error(index, count));
        }
        Ok(())
    }

    fn child_scope(&self, index: usize) -> Result<FitScope> {
        self.check_child_index(index)?;
        self.scope
            .child(crate::layout::AddressRole::ComponentChild, index)
    }

    /// Measure direct child under constraints, returning immutable child plan or miss.
    pub fn measure_child(
        &mut self,
        index: usize,
        constraints: Constraints,
    ) -> Result<ComponentOutcome> {
        self.check_child_index(index)?;
        constraints.validate()?;
        let measured = match self
            .backend
            .measure_child(index, constraints, &self.scope)?
        {
            ChildMeasureResult::Measured(child) => ComponentPlan::leaf(self.token.clone(), child),
            ChildMeasureResult::MeasuredGroup(child) => {
                ComponentPlan::child_group(self.token.clone(), child)
            }
            ChildMeasureResult::Miss(failure) => {
                return Ok(ComponentOutcome::Miss(ComponentFitMiss {
                    token: self.token.clone(),
                    failure,
                }));
            }
        };
        crate::operation::check()?;
        self.measured[index] = Some(measured.clone());
        Ok(ComponentOutcome::Measured(measured))
    }

    /// Record one measured child at component-local box position.
    pub fn place(&mut self, index: usize, position: (f64, f64)) -> Result<ComponentPlacement> {
        self.check_child_index(index)?;
        let plan = self
            .measured
            .get(index)
            .and_then(Option::as_ref)
            .ok_or_else(|| {
                Error::Render(
                    "component placement requires a measured child plan from this context".into(),
                )
            })?;
        if !position.0.is_finite() || !position.1.is_finite() {
            return Err(Error::Data(
                "component placement coordinates must be finite CSS pixels".into(),
            ));
        }
        crate::operation::check()?;
        Ok(ComponentPlacement {
            context: self.token.context.clone(),
            index,
            position,
            plan: plan.clone(),
        })
    }

    fn fit_miss(&self, kind: FitKind, message: impl Into<String>) -> ComponentFitMiss {
        ComponentFitMiss {
            token: self.token.clone(),
            failure: self.scope.failure(kind, message),
        }
    }

    /// Create a fit miss at this component actual native address.
    pub fn miss(&self, kind: FitKind, message: impl Into<String>) -> ComponentOutcome {
        ComponentOutcome::Miss(self.fit_miss(kind, message))
    }

    /// Create a fit miss at direct child actual native address.
    pub fn miss_child(
        &self,
        index: usize,
        kind: FitKind,
        message: impl Into<String>,
    ) -> Result<ComponentOutcome> {
        let scope = self.child_scope(index)?;
        Ok(ComponentOutcome::Miss(ComponentFitMiss {
            token: self.token.clone(),
            failure: scope.failure(kind, message),
        }))
    }

    /// Pre-check a candidate component size against assigned constraints.
    ///
    /// Returns `Ok(None)` when the size is valid and satisfies constraints,
    /// `Ok(Some(miss))` when it violates constraints, or a data/cancellation
    /// error without building a plan or consuming placements.
    pub fn check_size(&self, size: (f64, f64)) -> Result<Option<ComponentFitMiss>> {
        crate::operation::check()?;
        if !size.0.is_finite() || !size.1.is_finite() || size.0 < 0.0 || size.1 < 0.0 {
            return Err(Error::Data(
                "component plan size must be finite nonnegative CSS pixels".into(),
            ));
        }
        self.constraints.validate()?;
        if self.constraints_violated(size) {
            return Ok(Some(self.fit_miss(
                FitKind::Constraint,
                format!(
                    "component size {}x{} violates assigned constraints",
                    size.0, size.1
                ),
            )));
        }
        Ok(None)
    }

    /// Finish this component plan from its measured size and placed children.
    pub fn finish<I, P>(&mut self, size: (f64, f64), placements: I) -> Result<ComponentOutcome>
    where
        I: IntoIterator<Item = P>,
        P: Borrow<ComponentPlacement>,
    {
        if let Some(miss) = self.check_size(size)? {
            return Ok(ComponentOutcome::Miss(miss));
        }
        let count = self.backend.child_count();
        let mut seen = Vec::new();
        fit::reserve(&mut seen, count, "component placed identity slots")?;
        seen.resize(count, false);
        let mut placed = Vec::new();
        fit::reserve(&mut placed, count, "component placed children")?;
        let mut ink = InkExtent::Empty;
        let mut clip_count = 0_usize;
        let mut baseline: Option<(usize, f64)> = None;
        for placement in placements {
            crate::operation::check()?;
            let placement = placement.borrow();
            if placed.len() >= count {
                return Err(Error::Render(
                    format!(
                        "component plan places more children than the declared capacity of {count}"
                    )
                    .into(),
                ));
            }
            if placement.context != self.token.context {
                return Err(Error::Render(
                    "component placement belongs to another measurement context".into(),
                ));
            }
            let index = placement.index;
            if index >= count {
                return Err(Error::Render(
                    "component placement references a missing child".into(),
                ));
            }
            if std::mem::replace(&mut seen[index], true) {
                return Err(Error::Render(
                    "component placement repeats one child".into(),
                ));
            }
            let child = placement.plan.clone();
            if child.token() != &self.token {
                return Err(Error::Render(
                    "component placement carries a child plan from another host, constraints, or context"
                        .into(),
                ));
            }
            let position = placement.position;
            let origin = child.origin().unwrap_or((0.0, 0.0));
            let shift = (position.0 - origin.0, position.1 - origin.1);
            let shifted_ink = shift_ink(child.ink(), position)?;
            ink = ink.union(shifted_ink);
            clip_count = clip_count
                .checked_add(child.clips().len())
                .ok_or_else(|| Error::Render("component placed clip count overflowed".into()))?;
            let child_baseline = child.baseline().map(|value| value + position.1);
            if let Some(value) = child_baseline {
                if baseline.is_none_or(|(prior, _)| index < prior) {
                    baseline = Some((index, value));
                }
            }
            placed.push(PlacedPlan {
                index,
                shift,
                plan: child,
            });
        }
        if let Some(missing) = seen.iter().position(|placed| !*placed) {
            return Err(Error::Render(
                format!("component plan omits declared child {missing}").into(),
            ));
        }
        let mut clips = Vec::new();
        fit::reserve(&mut clips, clip_count, "component placed clips")?;
        for placed in &placed {
            crate::operation::check()?;
            let origin = placed.plan.origin().unwrap_or((0.0, 0.0));
            let position = (placed.shift.0 + origin.0, placed.shift.1 + origin.1);
            for clip in placed.plan.clips() {
                clips.push(shift_rect(*clip, position)?);
            }
        }
        placed.sort_unstable_by_key(|placed| placed.index);
        Ok(ComponentOutcome::Measured(ComponentPlan {
            inner: Arc::new(ComponentPlanData {
                token: self.token.clone(),
                kind: PlanKind::Finished,
                size,
                baseline: baseline.map(|(_, value)| value),
                ink,
                clips,
                placements: placed,
                leaf_text: None,
            }),
        }))
    }

    fn constraints_violated(&self, size: (f64, f64)) -> bool {
        size.0 < self.constraints.min_width
            || size.1 < self.constraints.min_height
            || self
                .constraints
                .max_width
                .is_some_and(|bound| size.0 > bound)
            || self
                .constraints
                .max_height
                .is_some_and(|bound| size.1 > bound)
    }
}

fn child_index_error(index: usize, count: usize) -> Error {
    Error::Data(
        format!("component child index {index} is outside {count} declared children").into(),
    )
}

fn shift_rect(rect: Rect, offset: (f64, f64)) -> Result<Rect> {
    Rect::new(
        rect.left() + offset.0,
        rect.top() + offset.1,
        rect.width(),
        rect.height(),
    )
}

fn shift_ink(ink: InkExtent, offset: (f64, f64)) -> Result<InkExtent> {
    Ok(match ink {
        InkExtent::Empty => InkExtent::Empty,
        InkExtent::Unknown => InkExtent::Unknown,
        InkExtent::Bounds(rect) => InkExtent::Bounds(shift_rect(rect, offset)?),
    })
}

/// Trait implemented by responsive local element group layouts.
///
/// Implementations are shared immutable declarations. They must be
/// deterministic and must not perform device publication or scientific
/// preparation.
pub trait ComponentLayout: Send + Sync + std::any::Any {
    /// Report hard minima, natural preferences and width dependence.
    fn intrinsic(&self, ctx: &mut ComponentIntrinsicContext<'_>) -> Result<Requirements>;

    /// Measure direct children and finish an immutable plan under constraints.
    fn measure(
        &self,
        ctx: &mut ComponentMeasureContext<'_>,
        constraints: Constraints,
    ) -> Result<ComponentOutcome>;
}

/// Built-in responsive badge-like row/flow layout with a 4 CSS-pixel gap.
///
/// Children keep declaration order, flow left to right in rows of the assigned
/// width, and wrap to a new row when the next child box does not fit. The
/// preferred width is one row containing all children; hard height minima are
/// preserved when a height constraint is supplied.
#[derive(Debug, Clone, Copy, Default)]
pub struct BadgeLayout;

impl BadgeLayout {
    const GAP: f64 = 4.0;
}

impl ComponentLayout for BadgeLayout {
    fn intrinsic(&self, ctx: &mut ComponentIntrinsicContext<'_>) -> Result<Requirements> {
        let mut hard = (0.0_f64, 0.0_f64);
        let mut preferred = (0.0_f64, 0.0_f64);
        let mut preferred_row = 0.0_f64;
        let mut width_dependent = false;
        for index in 0..ctx.len() {
            crate::operation::check()?;
            let child = ctx.child(index)?;
            hard.0 = hard.0.max(child.hard.0);
            hard.1 = hard.1.max(child.hard.1);
            preferred.0 = preferred.0.max(child.preferred.0);
            preferred.1 = preferred.1.max(child.preferred.1);
            if index > 0 {
                preferred_row += Self::GAP;
            }
            preferred_row += child.preferred.0.max(child.hard.0);
            width_dependent |= child.width_dependent;
        }
        if ctx.len() > 1 {
            width_dependent = true;
        }
        preferred.0 = preferred_row.max(preferred.0).max(hard.0);
        preferred.1 = preferred.1.max(hard.1);
        Requirements::new(hard, preferred, width_dependent)
    }

    fn measure(
        &self,
        ctx: &mut ComponentMeasureContext<'_>,
        constraints: Constraints,
    ) -> Result<ComponentOutcome> {
        constraints.validate()?;
        let max_width = constraints.max_width.unwrap_or(f64::INFINITY);
        let mut placements = Vec::new();
        fit::reserve(
            &mut placements,
            ctx.len(),
            "BadgeLayout component placements",
        )?;
        let mut x = 0.0_f64;
        let mut y = 0.0_f64;
        let mut row_height = 0.0_f64;
        let mut used_width = 0.0_f64;
        for index in 0..ctx.len() {
            crate::operation::check()?;
            let child_constraints = Constraints {
                min_width: 0.0,
                max_width: constraints.max_width,
                min_height: 0.0,
                max_height: constraints.max_height,
            };
            let child = match ctx.measure_child(index, child_constraints)? {
                ComponentOutcome::Measured(plan) => plan,
                ComponentOutcome::Miss(miss) => return Ok(ComponentOutcome::Miss(miss)),
            };
            let (width, height) = child.size();
            if width > max_width {
                return ctx.miss_child(
                    index,
                    FitKind::Constraint,
                    format!(
                        "BadgeLayout child {index} width {width} exceeds available width {max_width}"
                    ),
                );
            }
            if x > 0.0 && x + width > max_width {
                x = 0.0;
                y += row_height + Self::GAP;
                row_height = 0.0;
            }
            if constraints
                .max_height
                .is_some_and(|bound| y + height > bound)
            {
                return ctx.miss_child(
                    index,
                    FitKind::Constraint,
                    format!(
                        "BadgeLayout child {index} requires height {} exceeding available height {}",
                        y + height,
                        constraints.max_height.unwrap_or_default()
                    ),
                );
            }
            placements.push(ctx.place(index, (x, y))?);
            used_width = used_width.max(x + width);
            row_height = row_height.max(height);
            x += width + Self::GAP;
        }
        let height = if ctx.is_empty() {
            constraints.min_height
        } else {
            (y + row_height).max(constraints.min_height)
        };
        let width = used_width.max(constraints.min_width);
        ctx.finish((width, height), &placements)
    }
}

#[derive(Clone)]
pub(crate) struct SharedComponentLayout(Arc<dyn ComponentLayout>);

impl SharedComponentLayout {
    pub(crate) fn new(layout: impl ComponentLayout) -> Self {
        Self(Arc::new(layout))
    }

    pub(crate) fn is_native_flow(&self) -> bool {
        (self.0.as_ref() as &dyn std::any::Any).is::<BadgeLayout>()
    }

    pub(crate) fn layout(&self) -> &dyn ComponentLayout {
        self.0.as_ref()
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for SharedComponentLayout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ComponentLayout(..)")
    }
}

impl std::panic::UnwindSafe for SharedComponentLayout {}
impl std::panic::RefUnwindSafe for SharedComponentLayout {}
