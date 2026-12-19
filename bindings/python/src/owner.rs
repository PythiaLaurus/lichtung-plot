//! Exact native configurations with Python references owned at their real roots.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

use lichtung_plot::{
    coordinates::AxisTickPolicy,
    data::RawKey,
    elements::{LayerSlot, ViewTarget},
    formatting::NumericTarget,
    kind,
    layout::PanelPath,
};
use pyo3::exceptions::{PyMemoryError, PyRuntimeError};
use pyo3::prelude::*;
use pyo3::PyTraverseError;
use pyo3::PyVisit;

use crate::callbacks::{clone_root_groups, clone_roots, CallbackRoots};
use crate::input;
use crate::values::numeric::AxisRoots;

// The single exact-family inventory drives compile-time dispatch. Scientific
// owners never cross an erased Plot<Any> boundary.
macro_rules! ordinary_families {
    ($consumer:ident, $($args:tt)*) => {
        all_families!(@with [] $consumer, $($args)*)
    };
}

macro_rules! non_table_families {
    ($consumer:ident, $($args:tt)*) => {
        all_families!(@with [MappedMarginal, MappedMatrix] $consumer, $($args)*)
    };
}

macro_rules! all_families {
    ($consumer:ident, $($args:tt)*) => {
        all_families! { @with [MappedMarginal, MappedMatrix, Table] $consumer, $($args)* }
    };
    (@with [$($additional:ident),*] $consumer:ident, $($args:tt)*) => {
        $consumer! {
            [Scatter, Histogram, Density, Qq, PointInterval, Line, Trajectory,
             LinePath, Interaction, Coefficient, Forest, Dumbbell, Heatmap, Bar,
             HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Violin,
             Raincloud, Regression, Marginal, Matrix, Beeswarm, Waterfall, Drawing $(,$additional)*]
            $($args)*
        }
    };
}

macro_rules! declare_families {
    ([$($kind:ident),+]) => {
        /// Family erasure is private; each variant preserves its exact native
        /// capability type and matching binding origin in the same Config.
        #[derive(Clone)]
        pub(crate) enum NativePlot {
            $($kind(crate::input::Config<kind::$kind>)),+
        }
    };
}

all_families!(declare_families,);

#[macro_use]
mod dispatch;
#[macro_use]
mod methods;
mod annotations;
mod axis;
mod canvas;
mod components;
pub(crate) mod composition;
mod faceted;
pub(crate) use faceted::DrawnPanel;
mod plot;
mod policy;
pub(crate) mod publication;

use axis::AxisPins;
pub(crate) use canvas::{PyCanvasOwner, RecipePlacementCapture};
pub(crate) use faceted::PyFacetedOwner;
pub(crate) use plot::PyPlotOwner;
pub(crate) use policy::category_labels;

type MountedGuides<'a> = (
    &'a lichtung_plot::guides::LegendContent,
    lichtung_plot::layout::PlotComponents<'a>,
);

impl NativePlot {
    fn numeric_format(
        &self,
        target: &NumericTarget,
    ) -> lichtung_plot::Result<Option<&lichtung_plot::NumericFormat>> {
        all_families!(call_configs, self, config => config.native.get_numeric_format(target))
    }

    fn mounted_guides(&self, path: &PanelPath) -> Option<MountedGuides<'_>> {
        macro_rules! content {
            ([$($kind:ident),+]) => {
                match self {
                    $(NativePlot::$kind(config) => config.native.mounted_guides(path),)+
                    NativePlot::Table(_) => None,
                }
            };
        }
        non_table_families!(content,)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ElementRootSlot {
    Direct,
    Component(usize),
    ComponentProjection(usize),
    ComponentSupplier(usize),
    PointColor(LayerSlot),
    LayerExtra(usize),
    Extra(LayerSlot),
    PrimaryMarks,
    PrimaryProjection,
    PlacementSupplier,
    PanelBinding,
    CanvasLegend,
    PlotRoots,
    Projection,
}

impl ElementRootSlot {
    const PRIMARY: [Self; 4] = [
        Self::PointColor(LayerSlot::Primary),
        Self::Extra(LayerSlot::Primary),
        Self::PrimaryMarks,
        Self::PrimaryProjection,
    ];

    fn is_projection(self) -> bool {
        matches!(
            self,
            Self::PrimaryProjection
                | Self::Projection
                | Self::PlacementSupplier
                | Self::ComponentProjection(_)
                | Self::ComponentSupplier(_)
        )
    }
}

pub(crate) struct RootCapture {
    bindings: Vec<(PanelPath, Box<canvas::PanelBinding>)>,
    /// Callback roots keyed by a panel path relative to the captured content root.
    pub(crate) scoped: Vec<(PanelPath, ElementRootSlot, CallbackRoots)>,
    pub(crate) roots: CallbackRoots,
    pub(crate) projection_roots: CallbackRoots,
}

impl RootCapture {
    pub(crate) fn plain(roots: CallbackRoots, projection_roots: CallbackRoots) -> Self {
        Self {
            bindings: Vec::new(),
            scoped: Vec::new(),
            roots,
            projection_roots,
        }
    }
}

enum CallbackSlot {
    XFormat,
    YFormat,
    ColorFormat,
    HeatmapValues,
    EstimateLabels,
    TotalFormat,
    XTick,
    YTick,
    PointAlphaFormat,
    LineAlphaFormat,
    FillAlphaFormat,
    XMinorFormat,
    YMinorFormat,
    XScale,
    YScale,
    PointSizeFormat,
    LineWidthFormat,
    Coordinates,
    ColorScale,
    PointColor,
    MatrixFormat(RawKey),
    DynamicFormat(lichtung_plot::formatting::NumericTarget),
    LayerPointColor(usize),
    LayerExtra(usize),
    ReplaceLayerExtra(usize),
    AppendExtra,
    AppendProjection,
}

impl CallbackSlot {
    fn index(&self) -> usize {
        match self {
            Self::XFormat => 0,
            Self::YFormat => 1,
            Self::ColorFormat => 2,
            Self::HeatmapValues => 3,
            Self::EstimateLabels => 4,
            Self::TotalFormat => 5,
            Self::XTick => 6,
            Self::YTick => 7,
            Self::PointAlphaFormat => 8,
            Self::LineAlphaFormat => 9,
            Self::FillAlphaFormat => 10,
            Self::XMinorFormat => 11,
            Self::YMinorFormat => 12,
            Self::XScale => 13,
            Self::YScale => 14,
            Self::PointSizeFormat => 15,
            Self::LineWidthFormat => 16,
            Self::Coordinates => 17,
            Self::ColorScale => 18,
            Self::PointColor => 19,
            Self::MatrixFormat(_)
            | Self::DynamicFormat(_)
            | Self::LayerPointColor(_)
            | Self::LayerExtra(_)
            | Self::ReplaceLayerExtra(_)
            | Self::AppendExtra
            | Self::AppendProjection => {
                unreachable!("dynamic callback slots do not use fixed indices")
            }
        }
    }
}

pub(crate) struct PlacementRoots {
    pub(crate) roots: CallbackRoots,
    pub(crate) projection_roots: CallbackRoots,
    pub(crate) supplier_projection_roots: CallbackRoots,
}

impl PlacementRoots {
    pub(crate) fn new(
        roots: CallbackRoots,
        projection_roots: CallbackRoots,
        supplier_projection_roots: CallbackRoots,
    ) -> Self {
        Self {
            roots,
            projection_roots,
            supplier_projection_roots,
        }
    }

    pub(crate) fn clone_refs(&self, py: Python<'_>) -> PyResult<Self> {
        Ok(Self {
            roots: clone_roots(py, &self.roots)?,
            projection_roots: clone_roots(py, &self.projection_roots)?,
            supplier_projection_roots: clone_roots(py, &self.supplier_projection_roots)?,
        })
    }

    pub(crate) fn groups(&self) -> [&CallbackRoots; 3] {
        [
            &self.roots,
            &self.projection_roots,
            &self.supplier_projection_roots,
        ]
    }

    pub(crate) fn projection_groups(&self) -> [&CallbackRoots; 2] {
        [&self.projection_roots, &self.supplier_projection_roots]
    }
}

/// Python callback and source roots owned by one mounted or snapshotted Table.
pub(crate) struct TableRoots {
    roots: PlotRoots,
    inputs: input::InputRoots,
}

impl TableRoots {
    pub(crate) fn empty() -> Self {
        Self {
            roots: PlotRoots::default(),
            inputs: input::InputRoots::default(),
        }
    }

    fn from_owner_parts(
        py: Python<'_>,
        roots: &PlotRoots,
        inputs: &input::InputRoots,
    ) -> PyResult<Self> {
        let mut copied = PlotRoots::default();
        roots.clone_into(py, &mut copied)?;
        Ok(Self {
            roots: copied,
            inputs: inputs.clone_ref(py),
        })
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<Self> {
        Self::from_owner_parts(py, &self.roots, &self.inputs)
    }

    fn into_parts(self) -> (PlotRoots, input::InputRoots) {
        (self.roots, self.inputs)
    }

    pub(crate) fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.roots.traverse(visit)?;
        self.inputs.traverse(visit)
    }

    fn traverse_inputs(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.inputs.traverse(visit)
    }

    fn all_groups(&self) -> std::boxed::Box<dyn Iterator<Item = &CallbackRoots> + '_> {
        Box::new(self.roots.root.all())
    }
}

pub(crate) enum ComponentRoots {
    GridLines(AxisRoots),
    Axis(AxisRoots),
    Ticks(AxisRoots),
    Element(CallbackRoots),
    Placement(PlacementRoots),
    Fixed(CallbackRoots),
    Table(Box<TableRoots>),
    Text,
    TextPanel,
    Legend(Vec<CallbackRoots>),
    LegendGroup(CallbackRoots),
    LegendEntry(CallbackRoots),
    LegendSymbol(CallbackRoots),
}

impl ComponentRoots {
    pub(crate) fn grid_roots(&self) -> Option<&AxisRoots> {
        match self {
            Self::GridLines(roots) => Some(roots),
            _ => None,
        }
    }

    fn root_groups(&self) -> ComponentRootsIter<'_> {
        match self {
            Self::GridLines(roots) | Self::Axis(roots) | Self::Ticks(roots) => {
                ComponentRootsIter::GridLines(roots.groups().into_iter())
            }
            Self::Placement(roots) => ComponentRootsIter::Placement(roots.groups().into_iter()),
            Self::Element(roots)
            | Self::Fixed(roots)
            | Self::LegendGroup(roots)
            | Self::LegendEntry(roots)
            | Self::LegendSymbol(roots) => ComponentRootsIter::One(std::iter::once(roots)),
            Self::Legend(roots) => ComponentRootsIter::Many(roots.iter()),
            Self::Table(roots) => ComponentRootsIter::Table(roots.all_groups()),
            Self::Text | Self::TextPanel => ComponentRootsIter::Empty(std::iter::empty()),
        }
    }

    fn projection_root_groups(&self) -> ComponentRootsIter<'_> {
        match self {
            Self::Placement(roots) => {
                ComponentRootsIter::Projection(roots.projection_groups().into_iter())
            }
            Self::Fixed(roots) => ComponentRootsIter::One(std::iter::once(roots)),
            _ => ComponentRootsIter::Empty(std::iter::empty()),
        }
    }

    fn non_projection_root_groups(&self) -> ComponentRootsIter<'_> {
        match self {
            Self::Placement(roots) => ComponentRootsIter::One(std::iter::once(&roots.roots)),
            Self::Fixed(_) => ComponentRootsIter::Empty(std::iter::empty()),
            _ => self.root_groups(),
        }
    }

    fn clone_refs(&self, py: Python<'_>) -> PyResult<Self> {
        match self {
            Self::GridLines(roots) => Ok(Self::GridLines(roots.clone_refs(py)?)),
            Self::Axis(roots) => Ok(Self::Axis(roots.clone_refs(py)?)),
            Self::Ticks(roots) => Ok(Self::Ticks(roots.clone_refs(py)?)),
            Self::Element(roots) => Ok(Self::Element(clone_roots(py, roots)?)),
            Self::Placement(roots) => Ok(Self::Placement(roots.clone_refs(py)?)),
            Self::Fixed(roots) => Ok(Self::Fixed(clone_roots(py, roots)?)),
            Self::Text => Ok(Self::Text),
            Self::TextPanel => Ok(Self::TextPanel),
            Self::Legend(roots) => Ok(Self::Legend(clone_root_groups(py, roots)?)),
            Self::LegendGroup(roots) => Ok(Self::LegendGroup(clone_roots(py, roots)?)),
            Self::LegendEntry(roots) => Ok(Self::LegendEntry(clone_roots(py, roots)?)),
            Self::LegendSymbol(roots) => Ok(Self::LegendSymbol(clone_roots(py, roots)?)),
            Self::Table(roots) => Ok(Self::Table(Box::new(roots.snapshot(py)?))),
        }
    }

    fn traverse_inputs(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        match self {
            Self::Table(roots) => roots.traverse_inputs(visit),
            _ => Ok(()),
        }
    }
}

enum ComponentRootsIter<'a> {
    GridLines(std::array::IntoIter<&'a CallbackRoots, 4>),
    Placement(std::array::IntoIter<&'a CallbackRoots, 3>),
    Projection(std::array::IntoIter<&'a CallbackRoots, 2>),
    One(std::iter::Once<&'a CallbackRoots>),
    Many(std::slice::Iter<'a, CallbackRoots>),
    Table(std::boxed::Box<dyn Iterator<Item = &'a CallbackRoots> + 'a>),
    Empty(std::iter::Empty<&'a CallbackRoots>),
}

impl<'a> Iterator for ComponentRootsIter<'a> {
    type Item = &'a CallbackRoots;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::GridLines(iter) => iter.next(),
            Self::Placement(iter) => iter.next(),
            Self::Projection(iter) => iter.next(),
            Self::One(iter) => iter.next(),
            Self::Many(iter) => iter.next(),
            Self::Table(iter) => iter.next(),
            Self::Empty(iter) => iter.next(),
        }
    }
}

struct InsetRouteNode {
    slot: usize,
    parent: Option<Arc<PanelPath>>,
    rest: Option<Arc<InsetRouteNode>>,
}

impl Drop for InsetRouteNode {
    fn drop(&mut self) {
        let mut next = self.rest.take();
        while let Some(node) = next {
            match Arc::into_inner(node) {
                Some(mut inner) => next = inner.rest.take(),
                None => break,
            }
        }
    }
}

#[derive(Clone)]
enum InsetRootKey {
    Route(Arc<InsetRouteNode>),
    Path {
        prefix: Option<Arc<InsetRouteNode>>,
        base: Arc<PanelPath>,
    },
}

impl InsetRootKey {
    fn occurrence_parent(panel: &PanelPath) -> Option<Arc<PanelPath>> {
        (!panel.is_root()).then(|| Arc::new(panel.clone()))
    }

    fn materialize_route(route: &InsetRouteNode) -> PanelPath {
        let mut path = PanelPath::root();
        let mut node = route;
        loop {
            if let Some(parent) = &node.parent {
                path = path.prefixed(parent);
            }
            path = path.inset(node.slot);
            match node.rest.as_deref() {
                Some(rest) => node = rest,
                None => break,
            }
        }
        path
    }

    fn materialize(&self) -> PanelPath {
        match self {
            Self::Path { prefix: None, base } => base.as_ref().clone(),
            Self::Path {
                prefix: Some(prefix),
                base,
            } => Self::materialize_route(prefix).prefixed(base.as_ref()),
            Self::Route(route) => Self::materialize_route(route),
        }
    }

    fn from_occurrence(parent: Option<Arc<PanelPath>>, slot: usize) -> Self {
        Self::Route(Arc::new(InsetRouteNode {
            slot,
            parent,
            rest: None,
        }))
    }

    fn prefixed_with_occurrence(&self, parent: Option<Arc<PanelPath>>, slot: usize) -> Self {
        match self {
            Self::Route(route) => Self::Route(Arc::new(InsetRouteNode {
                slot,
                parent,
                rest: Some(Arc::clone(route)),
            })),
            Self::Path { prefix, base } => Self::Path {
                prefix: Some(Arc::new(InsetRouteNode {
                    slot,
                    parent,
                    rest: prefix.clone(),
                })),
                base: Arc::clone(base),
            },
        }
    }

    fn split_root_inset(&self) -> Option<(usize, StrippedInsetKey)> {
        match self {
            Self::Route(node) if node.parent.is_none() => Some((
                node.slot,
                node.rest.as_ref().map_or(StrippedInsetKey::Root, |rest| {
                    StrippedInsetKey::Inset(Self::Route(Arc::clone(rest)))
                }),
            )),
            Self::Path {
                prefix: Some(node),
                base,
            } if node.parent.is_none() => Some((
                node.slot,
                StrippedInsetKey::Inset(Self::Path {
                    prefix: node.rest.clone(),
                    base: Arc::clone(base),
                }),
            )),
            Self::Path { prefix: None, base } => {
                let (slot, rest) = base.split_inset()?;
                let key = if rest.is_root() {
                    StrippedInsetKey::Root
                } else {
                    StrippedInsetKey::Inset(Self::Path {
                        prefix: None,
                        base: Arc::new(rest),
                    })
                };
                Some((slot, key))
            }
            _ => None,
        }
    }
}

enum StrippedInsetKey {
    Root,
    Inset(InsetRootKey),
}

struct PlotInsetRoots {
    key: InsetRootKey,
    roots: PlotScopeRoots,
}

struct PlotInsetDeclaration {
    // Original slots can be sparse, including on detached regional drawings.
    slot: usize,
    target: Option<ViewTarget>,
    template: Option<Box<PlotForest>>,
}

#[derive(Default)]
struct PlotForest {
    root: PlotScopeRoots,
    insets: Vec<PlotInsetRoots>,
}

#[derive(Default)]
struct PlotRoots {
    regions: HashMap<PanelPath, plot::RegionBinding>,
    matrix_draws: plot::MatrixRoots,
    root: PlotScopeRoots,
    insets: Vec<PlotInsetRoots>,
    lookup: OnceLock<HashMap<PanelPath, usize>>,
    declarations: Vec<PlotInsetDeclaration>,
}

#[derive(Default)]
struct PlotScopeRoots {
    // Physical controls installed by the host survive a new child drawing.
    host_axes: Option<Box<AxisPins>>,
    slots: [CallbackRoots; 20],
    matrix: HashMap<RawKey, CallbackRoots>,
    dynamic: HashMap<lichtung_plot::formatting::NumericTarget, CallbackRoots>,
    layer_point_color: HashMap<usize, CallbackRoots>,
    layer_extra: HashMap<usize, CallbackRoots>,
    extra: CallbackRoots,
    projection_extra: CallbackRoots,
    local_axes: AxisPins,
    components: Vec<ComponentRoots>,
    legend_content: crate::values::LegendContentRoots,
}

impl PlotForest {
    fn entry_count(&self) -> PyResult<usize> {
        let mut count = usize::from(!self.root.is_empty());
        for entry in &self.insets {
            if !entry.roots.is_empty() {
                count = count
                    .checked_add(1)
                    .ok_or_else(|| PyMemoryError::new_err("inset root count overflows storage"))?;
            }
        }
        Ok(count)
    }

    fn snapshot_parts(
        py: Python<'_>,
        root: &PlotScopeRoots,
        insets: &[PlotInsetRoots],
    ) -> PyResult<Self> {
        let mut forest = Self::default();
        root.clone_into(py, &mut forest.root)?;
        let count = insets
            .iter()
            .filter(|entry| !entry.roots.is_empty())
            .count();
        forest
            .insets
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for entry in insets {
            if entry.roots.is_empty() {
                continue;
            }
            let mut roots = PlotScopeRoots::default();
            entry.roots.clone_into(py, &mut roots)?;
            forest.insets.push(PlotInsetRoots {
                key: entry.key.clone(),
                roots,
            });
        }
        Ok(forest)
    }

    fn clone_into(&self, py: Python<'_>, target: &mut Self) -> PyResult<()> {
        *target = Self::snapshot_parts(py, &self.root, &self.insets)?;
        Ok(())
    }

    fn from_roots(py: Python<'_>, roots: &PlotRoots) -> PyResult<Self> {
        Self::snapshot_parts(py, &roots.root, &roots.insets)
    }

    fn clone_prefixed_into(
        &self,
        py: Python<'_>,
        parent: &PanelPath,
        slot: usize,
        target: &mut Vec<PlotInsetRoots>,
    ) -> PyResult<()> {
        let count = self.entry_count()?;
        target
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let prefix = InsetRootKey::occurrence_parent(parent);
        if !self.root.is_empty() {
            let mut roots = PlotScopeRoots::default();
            self.root.clone_into(py, &mut roots)?;
            target.push(PlotInsetRoots {
                key: InsetRootKey::from_occurrence(prefix.clone(), slot),
                roots,
            });
        }
        for entry in &self.insets {
            if entry.roots.is_empty() {
                continue;
            }
            let mut roots = PlotScopeRoots::default();
            entry.roots.clone_into(py, &mut roots)?;
            target.push(PlotInsetRoots {
                key: entry.key.prefixed_with_occurrence(prefix.clone(), slot),
                roots,
            });
        }
        Ok(())
    }

    fn into_prefixed(
        self,
        parent: &PanelPath,
        slot: usize,
        target: &mut Vec<PlotInsetRoots>,
    ) -> PyResult<()> {
        let count = self.entry_count()?;
        target
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let prefix = InsetRootKey::occurrence_parent(parent);
        let Self { root, insets } = self;
        if !root.is_empty() {
            target.push(PlotInsetRoots {
                key: InsetRootKey::from_occurrence(prefix.clone(), slot),
                roots: root,
            });
        }
        for entry in insets {
            if entry.roots.is_empty() {
                continue;
            }
            target.push(PlotInsetRoots {
                key: entry.key.prefixed_with_occurrence(prefix.clone(), slot),
                roots: entry.roots,
            });
        }
        Ok(())
    }

    fn into_occurrence_roots(
        self,
        py: Python<'_>,
        parent_panels: &[PanelPath],
        slot: usize,
        retain_template: bool,
    ) -> PyResult<(PlotRoots, Option<Box<Self>>)> {
        let per = self.entry_count()?;
        let mut roots = PlotRoots::default();
        if per == 0 {
            return Ok((roots, None));
        }
        if retain_template {
            let total = per
                .checked_mul(parent_panels.len())
                .ok_or_else(|| PyMemoryError::new_err("inset root count overflows storage"))?;
            roots
                .insets
                .try_reserve(total)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for panel in parent_panels {
                self.clone_prefixed_into(py, panel, slot, &mut roots.insets)?;
            }
            Ok((roots, Some(Box::new(self))))
        } else {
            debug_assert!(parent_panels.len() <= 1);
            if let Some(panel) = parent_panels.first() {
                self.into_prefixed(panel, slot, &mut roots.insets)?;
            }
            Ok((roots, None))
        }
    }

    fn all_count(&self) -> PyResult<usize> {
        let mut count = self.root.all_count()?;
        for entry in &self.insets {
            if !entry.roots.is_empty() {
                count = count.checked_add(entry.roots.all_count()?).ok_or_else(|| {
                    PyMemoryError::new_err("callback root count overflows storage")
                })?;
            }
        }
        Ok(count)
    }

    fn append_all_roots(
        &self,
        py: Python<'_>,
        pins: &mut Vec<Py<crate::callbacks::CallbackHolder>>,
    ) {
        self.root.append_all_roots(py, pins);
        for entry in &self.insets {
            if !entry.roots.is_empty() {
                entry.roots.append_all_roots(py, pins);
            }
        }
    }

    fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.root.traverse(visit)?;
        for entry in &self.insets {
            if !entry.roots.is_empty() {
                entry.roots.traverse(visit)?;
            }
        }
        Ok(())
    }
}

fn clone_inset_declarations(
    py: Python<'_>,
    items: &[PlotInsetDeclaration],
) -> PyResult<Vec<PlotInsetDeclaration>> {
    let mut target = Vec::new();
    target
        .try_reserve(items.len())
        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
    for declaration in items {
        let template = match &declaration.template {
            Some(template) => {
                let mut forest = PlotForest::default();
                template.as_ref().clone_into(py, &mut forest)?;
                Some(Box::new(forest))
            }
            None => None,
        };
        target.push(PlotInsetDeclaration {
            slot: declaration.slot,
            target: declaration.target.clone(),
            template,
        });
    }
    Ok(target)
}

impl PlotRoots {
    /// Write into an outer temporary so a partial failed copy is dropped only
    /// after the caller has released its PyO3 borrow.
    fn clone_into(&self, py: Python<'_>, target: &mut Self) -> PyResult<()> {
        self.clone_scopes_into(py, target, false)
    }

    // A mounted scope with all of its pins in PanelStore still has an
    // address. Keep it until those pins have been rejoined on detach.
    fn clone_scopes_into(
        &self,
        py: Python<'_>,
        target: &mut Self,
        keep_empty: bool,
    ) -> PyResult<()> {
        target.matrix_draws = self.matrix_draws.copy(py)?;
        target
            .regions
            .try_reserve(self.regions.len())
            .map_err(|e| PyMemoryError::new_err(e.to_string()))?;
        for (path, declaration) in &self.regions {
            target.regions.insert(path.clone(), declaration.copy(py)?);
        }
        self.root.clone_into(py, &mut target.root)?;
        let count = self
            .insets
            .iter()
            .filter(|entry| keep_empty || !entry.roots.is_empty())
            .count();
        target
            .insets
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for entry in &self.insets {
            if !keep_empty && entry.roots.is_empty() {
                continue;
            }
            let mut roots = PlotScopeRoots::default();
            entry.roots.clone_into(py, &mut roots)?;
            target.insets.push(PlotInsetRoots {
                key: entry.key.clone(),
                roots,
            });
        }
        target.lookup = OnceLock::new();
        target.declarations = clone_inset_declarations(py, &self.declarations)?;
        Ok(())
    }

    // Resolve each live scope once per snapshot. Keep retired holders alive
    // until the Python owner borrow ends, including on reentrant finalization.
    fn retire_styled_guides<'a>(
        &mut self,
        prefix: &PanelPath,
        views: &impl Fn(&PanelPath) -> Option<(MountedGuides<'a>, MountedGuides<'a>)>,
        legends: &mut Vec<crate::values::LegendContentRoots>,
        callbacks: &mut Vec<CallbackRoots>,
    ) {
        let mut visit = |scope: &mut PlotScopeRoots, path: &dyn Fn() -> PanelPath| {
            let legend = scope.legend_content.iter().any(|pins| !pins.is_empty());
            let rails = scope.has_rail_callbacks();
            if !legend && !rails {
                return;
            }
            let Some(((old_content, old_rails), (new_content, new_rails))) = views(&path()) else {
                return;
            };
            if legend && old_content != new_content {
                legends.push(std::mem::take(&mut scope.legend_content));
            }
            if rails {
                scope.retire_rails(old_rails, new_rails, callbacks);
            }
        };
        visit(&mut self.root, &|| prefix.clone());
        for entry in &mut self.insets {
            visit(&mut entry.roots, &|| {
                prefix.prefixed(&entry.key.materialize())
            });
        }
        // A broadcast declaration owns both its current occurrences and
        // the template used when a future edit creates another occurrence.
        for (parent, declarations) in std::iter::once((None, &mut self.declarations)).chain(
            self.regions
                .iter_mut()
                .map(|(path, region)| (Some(path), &mut region.declarations)),
        ) {
            for declaration in declarations {
                if let Some(template) = &mut declaration.template {
                    let owner = parent
                        .map_or_else(|| prefix.clone(), |p| prefix.prefixed(p))
                        .inset(declaration.slot);
                    visit(&mut template.root, &|| owner.clone());
                    for entry in &mut template.insets {
                        visit(&mut entry.roots, &|| {
                            owner.prefixed(&entry.key.materialize())
                        });
                    }
                }
            }
        }
    }

    fn reconcile_templates(&self, py: Python<'_>) -> PyResult<Vec<PlotForest>> {
        let count = self.declarations.len();
        let mut templates = Vec::new();
        templates
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for declaration in &self.declarations {
            let mut template = PlotForest::default();
            if let Some(source) = &declaration.template {
                source.as_ref().clone_into(py, &mut template)?;
            }
            templates.push(template);
        }
        for entry in &self.insets {
            if entry.roots.is_empty() {
                continue;
            }
            let Some((slot, stripped)) = entry.key.split_root_inset() else {
                continue;
            };
            let Ok(index) = self.declarations.binary_search_by_key(&slot, |d| d.slot) else {
                continue;
            };
            if self.declarations[index].template.is_some() {
                continue;
            }
            let mut roots = PlotScopeRoots::default();
            entry.roots.clone_into(py, &mut roots)?;
            let template = &mut templates[index];
            match stripped {
                StrippedInsetKey::Root => template.root = roots,
                StrippedInsetKey::Inset(key) => {
                    template
                        .insets
                        .try_reserve(1)
                        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                    template.insets.push(PlotInsetRoots { key, roots });
                }
            }
        }
        Ok(templates)
    }

    fn reconcile_facet_roots(
        &self,
        py: Python<'_>,
        mut select: impl FnMut(Option<&ViewTarget>) -> PyResult<Vec<PanelPath>>,
    ) -> PyResult<Self> {
        let count = self.declarations.len();
        let templates = self.reconcile_templates(py)?;
        let mut template_counts = Vec::new();
        template_counts
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for template in &templates {
            template_counts.push(template.entry_count()?);
        }
        let mut selected = Vec::new();
        selected
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (declaration, entries) in self.declarations.iter().zip(&template_counts) {
            if *entries == 0 || declaration.target.is_none() {
                selected.push(Vec::new());
            } else {
                selected.push(select(declaration.target.as_ref())?);
            }
        }
        let mut target = Self::default();
        self.root.clone_into(py, &mut target.root)?;
        target
            .declarations
            .try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let mut total = 0usize;
        for (entries, panels) in template_counts.iter().zip(&selected) {
            let added = entries
                .checked_mul(panels.len())
                .ok_or_else(|| PyMemoryError::new_err("inset root count overflows storage"))?;
            total = total
                .checked_add(added)
                .ok_or_else(|| PyMemoryError::new_err("inset root count overflows storage"))?;
        }
        target
            .insets
            .try_reserve(total)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (((declaration, panels), template), entries) in self
            .declarations
            .iter()
            .zip(&selected)
            .zip(templates)
            .zip(&template_counts)
        {
            let retain = declaration.target.is_some() && *entries > 0;
            if retain {
                for panel in panels {
                    template.clone_prefixed_into(
                        py,
                        panel,
                        declaration.slot,
                        &mut target.insets,
                    )?;
                }
            }
            target.declarations.push(PlotInsetDeclaration {
                slot: declaration.slot,
                target: declaration.target.clone(),
                template: retain.then(|| Box::new(template)),
            });
        }
        Ok(target)
    }

    fn prepare_inset(&mut self, incoming: &PlotRoots) -> PyResult<()> {
        if !incoming.insets.is_empty() {
            self.insets
                .try_reserve(incoming.insets.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        }
        self.declarations
            .len()
            .checked_add(1)
            .ok_or_else(|| PyMemoryError::new_err("inset declaration count overflows storage"))?;
        self.declarations
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        if let Some(lookup) = self.lookup.get_mut() {
            lookup
                .try_reserve(incoming.insets.len())
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            let start = self.insets.len();
            for (offset, entry) in incoming.insets.iter().enumerate() {
                lookup
                    .entry(entry.key.materialize())
                    .or_insert(start + offset);
            }
        }
        Ok(())
    }

    fn push_inset(&mut self, mut incoming: Self, declaration: PlotInsetDeclaration) {
        self.insets.append(&mut incoming.insets);
        self.declarations.push(declaration);
    }

    fn prune_empty_insets(&mut self) {
        let before = self.insets.len();
        self.insets.retain(|entry| !entry.roots.is_empty());
        if self.insets.len() != before {
            self.lookup = OnceLock::new();
        }
    }

    fn capture_for_canvas(&self, py: Python<'_>) -> PyResult<RootCapture> {
        let mut scoped = Vec::new();
        self.root
            .capture_scoped_at(py, &PanelPath::root(), &mut scoped)?;
        for entry in &self.insets {
            if entry.roots.is_empty() {
                continue;
            }
            let panel = entry.key.materialize();
            entry.roots.capture_scoped_at(py, &panel, &mut scoped)?;
        }
        Ok(RootCapture {
            bindings: Vec::new(),
            scoped,
            roots: Vec::new(),
            projection_roots: Vec::new(),
        })
    }

    fn projection_root_count(&self) -> PyResult<usize> {
        let mut count = self.root.projection_count()?;
        for entry in &self.insets {
            count = count
                .checked_add(entry.roots.projection_count()?)
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))?;
        }
        Ok(count)
    }

    fn append_projection_roots(
        &self,
        py: Python<'_>,
        pins: &mut Vec<Py<crate::callbacks::CallbackHolder>>,
    ) {
        self.root.append_projection_roots(py, pins);
        for entry in &self.insets {
            entry.roots.append_projection_roots(py, pins);
        }
    }

    fn projection_pins(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self.projection_root_count()?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        self.append_projection_roots(py, &mut pins);
        Ok(pins)
    }

    fn non_projection_root_count(&self) -> PyResult<usize> {
        let mut count = self.root.non_projection_count()?;
        for entry in &self.insets {
            count = count
                .checked_add(entry.roots.non_projection_count()?)
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))?;
        }
        Ok(count)
    }

    fn append_non_projection_roots(
        &self,
        py: Python<'_>,
        pins: &mut Vec<Py<crate::callbacks::CallbackHolder>>,
    ) {
        self.root.append_non_projection_roots(py, pins);
        for entry in &self.insets {
            entry.roots.append_non_projection_roots(py, pins);
        }
    }

    fn non_projection_pins(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self.non_projection_root_count()?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        self.append_non_projection_roots(py, &mut pins);
        Ok(pins)
    }

    fn all_root_count(&self) -> PyResult<usize> {
        let mut count = self.root.all_count()?;
        for entry in &self.insets {
            count = count
                .checked_add(entry.roots.all_count()?)
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))?;
        }
        for declaration in &self.declarations {
            if let Some(template) = &declaration.template {
                count = count.checked_add(template.all_count()?).ok_or_else(|| {
                    PyMemoryError::new_err("callback root count overflows storage")
                })?;
            }
        }
        Ok(count)
    }

    fn append_all_roots(
        &self,
        py: Python<'_>,
        pins: &mut Vec<Py<crate::callbacks::CallbackHolder>>,
    ) {
        self.root.append_all_roots(py, pins);
        for entry in &self.insets {
            entry.roots.append_all_roots(py, pins);
        }
        for declaration in &self.declarations {
            if let Some(template) = &declaration.template {
                template.append_all_roots(py, pins);
            }
        }
    }

    fn pins(&self, py: Python<'_>) -> PyResult<CallbackRoots> {
        let count = self.all_root_count()?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        self.append_all_roots(py, &mut pins);
        Ok(pins)
    }

    fn has_rebuildable_inset_roots(&self) -> bool {
        !self.insets.is_empty() || self.declarations.iter().any(|d| d.template.is_some())
    }

    fn build_lookup(&self) -> PyResult<HashMap<PanelPath, usize>> {
        let mut lookup = HashMap::new();
        lookup
            .try_reserve(self.insets.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (index, entry) in self.insets.iter().enumerate() {
            lookup.entry(entry.key.materialize()).or_insert(index);
        }
        Ok(lookup)
    }

    fn lookup(&self) -> PyResult<&HashMap<PanelPath, usize>> {
        if let Some(lookup) = self.lookup.get() {
            return Ok(lookup);
        }
        let lookup = self.build_lookup()?;
        Ok(self.lookup.get_or_init(|| lookup))
    }

    fn prepare_lookup(&self) -> PyResult<()> {
        if self.lookup.get().is_some() || self.insets.is_empty() {
            return Ok(());
        }
        let lookup = self.build_lookup()?;
        let _ = self.lookup.get_or_init(|| lookup);
        Ok(())
    }

    fn lookup_index(&self, panel: &PanelPath) -> PyResult<Option<usize>> {
        if self.insets.is_empty() {
            return Ok(None);
        }
        Ok(self.lookup()?.get(panel).copied())
    }

    fn roots_at(&self, panel: &PanelPath) -> PyResult<Option<&PlotScopeRoots>> {
        if panel.is_root() {
            return Ok(Some(&self.root));
        }
        let Some(index) = self.lookup_index(panel)? else {
            return Ok(None);
        };
        Ok(self.insets.get(index).map(|entry| &entry.roots))
    }

    fn roots_at_mut(&mut self, panel: &PanelPath) -> PyResult<Option<&mut PlotScopeRoots>> {
        if panel.is_root() {
            return Ok(Some(&mut self.root));
        }
        let Some(index) = self.lookup_index(panel)? else {
            return Ok(None);
        };
        Ok(self.insets.get_mut(index).map(|entry| &mut entry.roots))
    }

    fn roots_at_mut_or_insert(&mut self, panel: &PanelPath) -> PyResult<&mut PlotScopeRoots> {
        if panel.is_root() {
            return Ok(&mut self.root);
        }
        if let Some(index) = self.lookup_index(panel)? {
            return Ok(&mut self.insets[index].roots);
        }
        self.insets
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        let index = self.insets.len();
        if self.lookup.get().is_none() {
            let mut lookup = HashMap::new();
            lookup
                .try_reserve(self.insets.len() + 1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            for (i, entry) in self.insets.iter().enumerate() {
                lookup.entry(entry.key.materialize()).or_insert(i);
            }
            lookup.insert(panel.clone(), index);
            let _ = self.lookup.set(lookup);
        } else {
            let lookup = self
                .lookup
                .get_mut()
                .expect("lookup was checked initialized");
            lookup
                .try_reserve(1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            lookup.insert(panel.clone(), index);
        }
        self.insets.push(PlotInsetRoots {
            key: InsetRootKey::Path {
                prefix: None,
                base: Arc::new(panel.clone()),
            },
            roots: PlotScopeRoots::default(),
        });
        Ok(&mut self
            .insets
            .last_mut()
            .expect("inserted inset root scope")
            .roots)
    }

    fn take_style_replaced(
        &mut self,
        before: &NativePlot,
        after: &NativePlot,
    ) -> Vec<CallbackRoots> {
        self.root.take_style_replaced(before, after)
    }

    fn retain_layers(&mut self, active: &[usize]) -> Vec<CallbackRoots> {
        self.root.retain_layers(active)
    }

    fn prepare_slot(&mut self, slot: &CallbackSlot, incoming: &CallbackRoots) -> PyResult<()> {
        self.root.prepare_slot(slot, incoming)
    }

    fn for_slot(&self, slot: &CallbackSlot) -> &[Py<crate::callbacks::CallbackHolder>] {
        self.root.for_slot(slot)
    }

    pub(crate) fn component_count(&self) -> usize {
        self.root.component_count()
    }

    pub(crate) fn component_roots(&self, index: usize) -> Option<&ComponentRoots> {
        self.root.component_roots(index)
    }

    fn prepare_component(&mut self) -> PyResult<()> {
        self.root.prepare_component()
    }

    fn push_component(&mut self, roots: ComponentRoots) {
        self.root.push_component(roots);
    }

    fn replace(&mut self, slot: CallbackSlot, incoming: CallbackRoots) -> CallbackRoots {
        self.root.replace(slot, incoming)
    }

    fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.matrix_draws.traverse(visit)?;
        for declaration in self.regions.values() {
            declaration.traverse(visit)?;
        }
        self.root.traverse(visit)?;
        for entry in &self.insets {
            entry.roots.traverse(visit)?;
        }
        for declaration in &self.declarations {
            if let Some(template) = &declaration.template {
                template.traverse(visit)?;
            }
        }
        Ok(())
    }
}

impl PlotScopeRoots {
    fn clone_into(&self, py: Python<'_>, target: &mut Self) -> PyResult<()> {
        target.host_axes = self
            .host_axes
            .as_ref()
            .map(|a| a.clone_refs(py).map(Box::new))
            .transpose()?;
        for (source, target) in self.slots.iter().zip(&mut target.slots) {
            *target = clone_roots(py, source)?;
        }
        target
            .matrix
            .try_reserve(self.matrix.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (key, roots) in &self.matrix {
            target.matrix.insert(key.clone(), clone_roots(py, roots)?);
        }
        target
            .dynamic
            .try_reserve(self.dynamic.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (key, roots) in &self.dynamic {
            target.dynamic.insert(key.clone(), clone_roots(py, roots)?);
        }
        target
            .layer_point_color
            .try_reserve(self.layer_point_color.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (&slot_id, roots) in &self.layer_point_color {
            target
                .layer_point_color
                .insert(slot_id, clone_roots(py, roots)?);
        }
        target
            .layer_extra
            .try_reserve(self.layer_extra.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for (&slot_id, roots) in &self.layer_extra {
            target.layer_extra.insert(slot_id, clone_roots(py, roots)?);
        }
        target.extra = clone_roots(py, &self.extra)?;
        target.projection_extra = clone_roots(py, &self.projection_extra)?;
        target.local_axes = self.local_axes.clone_refs(py)?;
        target
            .components
            .try_reserve(self.components.len())
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        for roots in &self.components {
            target.components.push(roots.clone_refs(py)?);
        }
        target.legend_content = self.legend_content.clone_roots(py)?;
        Ok(())
    }

    fn all(&self) -> impl Iterator<Item = &CallbackRoots> {
        self.slots
            .iter()
            .chain(self.matrix.values())
            .chain(self.dynamic.values())
            .chain(self.layer_point_color.values())
            .chain(self.layer_extra.values())
            .chain(std::iter::once(&self.extra))
            .chain(self.axis_groups(false))
            .chain(self.extra_projection_groups())
            .chain(self.components.iter().flat_map(ComponentRoots::root_groups))
            .chain(self.legend_content.iter())
    }

    fn is_empty(&self) -> bool {
        // Even a callback-free inset needs its slot shape when a later
        // replacement introduces the first Python layout.
        self.components.is_empty() && self.all().flatten().next().is_none()
    }

    // Match PlotDescription::primary_snapshot. A plot and its Canvas capture
    // must agree on ownership even when two slots use the same Python holder.
    fn fixed_groups(&self) -> impl Iterator<Item = (ElementRootSlot, &CallbackRoots)> {
        use CallbackSlot as Slot;
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, roots)| !roots.is_empty())
            .map(|(i, roots)| {
                let key = if i == Slot::PointColor.index() {
                    ElementRootSlot::PointColor(LayerSlot::Primary)
                } else if [Slot::XScale, Slot::YScale, Slot::Coordinates]
                    .iter()
                    .any(|slot| slot.index() == i)
                {
                    ElementRootSlot::PrimaryProjection
                } else if [
                    Slot::ColorScale,
                    Slot::HeatmapValues,
                    Slot::EstimateLabels,
                    Slot::TotalFormat,
                ]
                .iter()
                .any(|slot| slot.index() == i)
                {
                    ElementRootSlot::PrimaryMarks
                } else {
                    ElementRootSlot::PlotRoots
                };
                (key, roots)
            })
    }

    fn axis_groups(&self, projection: bool) -> impl Iterator<Item = &CallbackRoots> {
        self.local_axes.groups(projection).chain(
            self.host_axes
                .iter()
                .flat_map(move |a| a.groups(projection)),
        )
    }

    fn extra_projection_groups(&self) -> impl Iterator<Item = &CallbackRoots> {
        std::iter::once(&self.projection_extra).chain(self.axis_groups(true))
    }

    fn projection_groups(&self) -> impl Iterator<Item = &CallbackRoots> {
        self.fixed_groups()
            .filter_map(|(slot, roots)| slot.is_projection().then_some(roots))
            .chain(self.extra_projection_groups())
            .chain(
                self.components
                    .iter()
                    .flat_map(ComponentRoots::projection_root_groups),
            )
    }

    fn non_projection_iter(&self) -> impl Iterator<Item = &CallbackRoots> {
        self.fixed_groups()
            .filter_map(|(slot, roots)| (!slot.is_projection()).then_some(roots))
            .chain(self.matrix.values())
            .chain(self.dynamic.values())
            .chain(self.layer_point_color.values())
            .chain(self.layer_extra.values())
            .chain(std::iter::once(&self.extra))
            .chain(self.axis_groups(false))
            .chain(
                self.components
                    .iter()
                    .flat_map(ComponentRoots::non_projection_root_groups),
            )
            .chain(self.legend_content.iter())
    }

    fn canvas_unscoped_iter(&self) -> impl Iterator<Item = &CallbackRoots> {
        self.fixed_groups()
            .filter_map(|(slot, roots)| (slot == ElementRootSlot::PlotRoots).then_some(roots))
            .chain(self.matrix.values())
            .chain(self.dynamic.values())
            .chain(std::iter::once(&self.extra))
            .chain(self.axis_groups(false))
            .chain(
                self.components
                    .iter()
                    .filter(|component| component.content().is_none())
                    .flat_map(ComponentRoots::non_projection_root_groups),
            )
            .chain(self.legend_content.iter())
    }

    fn push_capture(
        scoped: &mut Vec<(PanelPath, ElementRootSlot, CallbackRoots)>,
        panel: &PanelPath,
        slot: ElementRootSlot,
        roots: CallbackRoots,
    ) -> PyResult<()> {
        if roots.is_empty() {
            return Ok(());
        }
        scoped
            .try_reserve(1)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        scoped.push((panel.clone(), slot, roots));
        Ok(())
    }

    fn capture_scoped_at(
        &self,
        py: Python<'_>,
        panel: &PanelPath,
        scoped: &mut Vec<(PanelPath, ElementRootSlot, CallbackRoots)>,
    ) -> PyResult<()> {
        // PanelStore indexes one entry per (panel, slot). Multiple axes or
        // formats may contribute distinct edges to the same entry.
        for key in [
            ElementRootSlot::PointColor(LayerSlot::Primary),
            ElementRootSlot::PrimaryMarks,
            ElementRootSlot::PrimaryProjection,
        ] {
            let groups = || {
                self.fixed_groups()
                    .filter_map(|(slot, roots)| (slot == key).then_some(roots))
            };
            Self::push_capture(
                scoped,
                panel,
                key,
                Self::collect_iter(py, groups(), groups())?,
            )?;
        }
        for (&slot_id, roots) in &self.layer_point_color {
            if !roots.is_empty() {
                Self::push_capture(
                    scoped,
                    panel,
                    ElementRootSlot::PointColor(LayerSlot::Added(slot_id)),
                    clone_roots(py, roots)?,
                )?;
            }
        }
        for (&slot_id, roots) in &self.layer_extra {
            if !roots.is_empty() {
                Self::push_capture(
                    scoped,
                    panel,
                    ElementRootSlot::LayerExtra(slot_id),
                    clone_roots(py, roots)?,
                )?;
            }
        }
        for (order, component) in self.components.iter().enumerate() {
            if let Some(pins) = component.content() {
                Self::push_capture(
                    scoped,
                    panel,
                    ElementRootSlot::Component(order),
                    clone_roots(py, pins)?,
                )?;
            }
            // The supplier belongs to the placement, never to a detached
            // declaration, even when it shares a transform with the content.
            let projection = match component {
                ComponentRoots::Placement(pins) => {
                    Self::push_capture(
                        scoped,
                        panel,
                        ElementRootSlot::ComponentSupplier(order),
                        clone_roots(py, &pins.supplier_projection_roots)?,
                    )?;
                    &pins.projection_roots
                }
                ComponentRoots::Fixed(pins) => pins,
                _ => continue,
            };
            Self::push_capture(
                scoped,
                panel,
                ElementRootSlot::ComponentProjection(order),
                clone_roots(py, projection)?,
            )?;
        }
        let roots =
            Self::collect_iter(py, self.canvas_unscoped_iter(), self.canvas_unscoped_iter())?;
        Self::push_capture(scoped, panel, ElementRootSlot::PlotRoots, roots)?;
        let projection_roots = Self::collect_iter(
            py,
            self.extra_projection_groups(),
            self.extra_projection_groups(),
        )?;
        Self::push_capture(scoped, panel, ElementRootSlot::Projection, projection_roots)?;
        Ok(())
    }

    fn collect_iter<'a, I: Iterator<Item = &'a CallbackRoots>>(
        py: Python<'_>,
        mut count_iter: I,
        fill_iter: I,
    ) -> PyResult<CallbackRoots> {
        let count = count_iter.try_fold(0_usize, |count, roots| {
            count
                .checked_add(roots.len())
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
        })?;
        let mut pins = Vec::new();
        pins.try_reserve(count)
            .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        pins.extend(fill_iter.flatten().map(|root| root.clone_ref(py)));
        Ok(pins)
    }

    fn projection_count(&self) -> PyResult<usize> {
        self.projection_groups().try_fold(0_usize, |count, roots| {
            count
                .checked_add(roots.len())
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
        })
    }

    fn append_projection_roots(
        &self,
        py: Python<'_>,
        pins: &mut Vec<Py<crate::callbacks::CallbackHolder>>,
    ) {
        for roots in self.projection_groups() {
            pins.extend(roots.iter().map(|root| root.clone_ref(py)));
        }
    }

    fn non_projection_count(&self) -> PyResult<usize> {
        self.non_projection_iter()
            .try_fold(0_usize, |count, roots| {
                count
                    .checked_add(roots.len())
                    .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
            })
    }

    fn append_non_projection_roots(
        &self,
        py: Python<'_>,
        pins: &mut Vec<Py<crate::callbacks::CallbackHolder>>,
    ) {
        for roots in self.non_projection_iter() {
            pins.extend(roots.iter().map(|root| root.clone_ref(py)));
        }
    }

    fn all_count(&self) -> PyResult<usize> {
        self.all().try_fold(0_usize, |count, roots| {
            count
                .checked_add(roots.len())
                .ok_or_else(|| PyMemoryError::new_err("callback root count overflows storage"))
        })
    }

    fn append_all_roots(
        &self,
        py: Python<'_>,
        pins: &mut Vec<Py<crate::callbacks::CallbackHolder>>,
    ) {
        pins.extend(self.all().flatten().map(|root| root.clone_ref(py)));
    }

    fn declaration_groups(
        &self,
        reference: &lichtung_plot::elements::ElementRef,
        component: Option<usize>,
    ) -> impl Iterator<Item = &CallbackRoots> {
        let slot = reference.layer_slot();
        let primary = slot == Some(LayerSlot::Primary)
            && reference.role() == lichtung_plot::elements::ElementRole::Layer;
        let added = match slot {
            Some(LayerSlot::Added(id)) => Some(id),
            _ => None,
        };
        self.fixed_groups()
            .filter_map(move |(key, roots)| {
                (primary && ElementRootSlot::PRIMARY.contains(&key)).then_some(roots)
            })
            .chain(component.and_then(|order| self.components.get(order)?.content()))
            .chain(added.and_then(|id| self.layer_extra.get(&id)))
            .chain(added.and_then(|id| self.layer_point_color.get(&id)))
            .chain(
                (!primary && slot == Some(LayerSlot::Primary))
                    .then(|| &self.slots[CallbackSlot::PointColor.index()]),
            )
    }

    fn prepare_slot(&mut self, slot: &CallbackSlot, incoming: &CallbackRoots) -> PyResult<()> {
        match slot {
            CallbackSlot::MatrixFormat(key)
                if !incoming.is_empty() && !self.matrix.contains_key(key) =>
            {
                self.matrix
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            CallbackSlot::DynamicFormat(key)
                if !incoming.is_empty() && !self.dynamic.contains_key(key) =>
            {
                self.dynamic
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            CallbackSlot::LayerPointColor(slot_id)
                if !incoming.is_empty() && !self.layer_point_color.contains_key(slot_id) =>
            {
                self.layer_point_color
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            CallbackSlot::ReplaceLayerExtra(slot_id)
                if !incoming.is_empty() && !self.layer_extra.contains_key(slot_id) =>
            {
                self.layer_extra
                    .try_reserve(1)
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            CallbackSlot::LayerExtra(slot_id) if !incoming.is_empty() => {
                if let Some(existing) = self.layer_extra.get_mut(slot_id) {
                    existing
                        .try_reserve(incoming.len())
                        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                } else {
                    let mut roots = Vec::new();
                    roots
                        .try_reserve(incoming.len())
                        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                    self.layer_extra
                        .try_reserve(1)
                        .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
                    self.layer_extra.insert(*slot_id, roots);
                }
            }
            CallbackSlot::AppendExtra if !incoming.is_empty() => {
                self.extra
                    .try_reserve(incoming.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            CallbackSlot::AppendProjection if !incoming.is_empty() => {
                self.projection_extra
                    .try_reserve(incoming.len())
                    .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
            }
            _ => {}
        }
        Ok(())
    }

    fn for_slot(&self, slot: &CallbackSlot) -> &[Py<crate::callbacks::CallbackHolder>] {
        match slot {
            CallbackSlot::MatrixFormat(key) => self.matrix.get(key).map_or(&[], Vec::as_slice),
            CallbackSlot::DynamicFormat(key) => self.dynamic.get(key).map_or(&[], Vec::as_slice),
            CallbackSlot::LayerPointColor(slot_id) => self
                .layer_point_color
                .get(slot_id)
                .map_or(&[], Vec::as_slice),
            CallbackSlot::LayerExtra(slot_id) | CallbackSlot::ReplaceLayerExtra(slot_id) => {
                self.layer_extra.get(slot_id).map_or(&[], Vec::as_slice)
            }
            CallbackSlot::AppendExtra => self.extra.as_slice(),
            CallbackSlot::AppendProjection => self.projection_extra.as_slice(),
            fixed => &self.slots[fixed.index()],
        }
    }

    fn component_count(&self) -> usize {
        self.components.len()
    }

    fn component_roots(&self, index: usize) -> Option<&ComponentRoots> {
        self.components.get(index)
    }

    fn prepare_component(&mut self) -> PyResult<()> {
        if self.components.len() == self.components.capacity() {
            self.components
                .try_reserve(1)
                .map_err(|error| PyMemoryError::new_err(error.to_string()))?;
        }
        Ok(())
    }

    fn push_component(&mut self, roots: ComponentRoots) {
        self.components.push(roots);
    }

    fn replace(&mut self, slot: CallbackSlot, incoming: CallbackRoots) -> CallbackRoots {
        match slot {
            CallbackSlot::MatrixFormat(key) if incoming.is_empty() => {
                self.matrix.remove(&key).unwrap_or_default()
            }
            CallbackSlot::MatrixFormat(key) => {
                self.matrix.insert(key, incoming).unwrap_or_default()
            }
            CallbackSlot::DynamicFormat(key) if incoming.is_empty() => {
                self.dynamic.remove(&key).unwrap_or_default()
            }
            CallbackSlot::DynamicFormat(key) => {
                self.dynamic.insert(key, incoming).unwrap_or_default()
            }
            CallbackSlot::LayerPointColor(slot_id) if incoming.is_empty() => {
                self.layer_point_color.remove(&slot_id).unwrap_or_default()
            }
            CallbackSlot::LayerPointColor(slot_id) => self
                .layer_point_color
                .insert(slot_id, incoming)
                .unwrap_or_default(),
            CallbackSlot::ReplaceLayerExtra(slot_id) if incoming.is_empty() => {
                self.layer_extra.remove(&slot_id).unwrap_or_default()
            }
            CallbackSlot::ReplaceLayerExtra(slot_id) => self
                .layer_extra
                .insert(slot_id, incoming)
                .unwrap_or_default(),
            CallbackSlot::LayerExtra(slot_id) if incoming.is_empty() => {
                self.layer_extra.remove(&slot_id).unwrap_or_default()
            }
            CallbackSlot::LayerExtra(slot_id) => {
                self.layer_extra
                    .entry(slot_id)
                    .or_default()
                    .extend(incoming);
                Vec::new()
            }
            CallbackSlot::AppendExtra => {
                self.extra.extend(incoming);
                Vec::new()
            }
            CallbackSlot::AppendProjection => {
                self.projection_extra.extend(incoming);
                Vec::new()
            }
            fixed => std::mem::replace(&mut self.slots[fixed.index()], incoming),
        }
    }

    /// Clear and return only the callback slots replaced by `apply_style`, preserving
    /// non-style callbacks (`x_scale`, `y_scale`, `coordinates`, `point_size_label_format`,
    /// `line_width_label_format`, secondary/floating/per-scale dynamic formats, and `extra`
    /// roots such as `added_layers`, `secondary_axes`, `floating_axis`,
    /// `axis_in`, and `point_color` component scales).
    fn take_style_replaced(
        &mut self,
        before: &NativePlot,
        after: &NativePlot,
    ) -> Vec<CallbackRoots> {
        let mut retired = Vec::new();
        // Exact label styles can leave the receiver's formatters dormant.
        // NumericFormat equality includes the native callback identity.
        for (slot, target) in [
            (CallbackSlot::XFormat, NumericTarget::X_TICK),
            (CallbackSlot::YFormat, NumericTarget::Y_TICK),
            (CallbackSlot::XMinorFormat, NumericTarget::X_MINOR_TICK),
            (CallbackSlot::YMinorFormat, NumericTarget::Y_MINOR_TICK),
        ] {
            let roots = &mut self.slots[slot.index()];
            if !roots.is_empty()
                && !matches!(
                    (before.numeric_format(&target), after.numeric_format(&target)),
                    (Ok(Some(old)), Ok(Some(new))) if old == new
                )
            {
                retired.push(std::mem::take(roots));
            }
        }
        // Style cannot install a callback. If the resulting locator is still a
        // function, it is the receiver's, even after a time presentation edit.
        let mut retire_locator =
            |slot: CallbackSlot, read: fn(&NativePlot) -> Option<AxisTickPolicy>| {
                let roots = &mut self.slots[slot.index()];
                if !roots.is_empty()
                    && !read(after).is_some_and(|policy| match policy {
                        AxisTickPolicy::Numeric(ticks) => ticks.is_function(),
                        AxisTickPolicy::Time(ticks) => ticks.is_function(),
                    })
                {
                    retired.push(std::mem::take(roots));
                }
            };
        retire_locator(CallbackSlot::XTick, NativePlot::get_x_tick_generation);
        retire_locator(CallbackSlot::YTick, NativePlot::get_y_tick_generation);

        for slot in [
            CallbackSlot::ColorFormat,
            CallbackSlot::HeatmapValues,
            CallbackSlot::EstimateLabels,
            CallbackSlot::TotalFormat,
            CallbackSlot::PointAlphaFormat,
            CallbackSlot::LineAlphaFormat,
            CallbackSlot::FillAlphaFormat,
            CallbackSlot::ColorScale,
        ] {
            let old = std::mem::take(&mut self.slots[slot.index()]);
            if !old.is_empty() {
                retired.push(old);
            }
        }
        for (_, old) in self.matrix.drain() {
            if !old.is_empty() {
                retired.push(old);
            }
        }
        retired
    }

    fn retain_layers_where(&mut self, active: impl Fn(usize) -> bool) -> Vec<CallbackRoots> {
        let mut retired = Vec::new();
        let drop_pc_ids: Vec<usize> = self
            .layer_point_color
            .keys()
            .copied()
            .filter(|id| !active(*id))
            .collect();
        for id in drop_pc_ids {
            if let Some(old) = self.layer_point_color.remove(&id) {
                if !old.is_empty() {
                    retired.push(old);
                }
            }
        }
        let drop_ids: Vec<usize> = self
            .layer_extra
            .keys()
            .copied()
            .filter(|id| !active(*id))
            .collect();
        for id in drop_ids {
            if let Some(old) = self.layer_extra.remove(&id) {
                if !old.is_empty() {
                    retired.push(old);
                }
            }
        }
        let drop_dynamic: Vec<lichtung_plot::formatting::NumericTarget> = self
            .dynamic
            .keys()
            .filter(|target| {
                target.color_label_scale().is_some_and(|sref| {
                    matches!(
                        sref.slot(),
                        lichtung_plot::elements::LayerSlot::Added(id) if !active(id)
                    )
                })
            })
            .cloned()
            .collect();
        for key in drop_dynamic {
            if let Some(old) = self.dynamic.remove(&key) {
                if !old.is_empty() {
                    retired.push(old);
                }
            }
        }
        retired
    }

    fn retain_layers(&mut self, active: &[usize]) -> Vec<CallbackRoots> {
        self.retain_layers_where(|id| active.contains(&id))
    }

    fn remove_layers(&mut self, removed: &[usize]) -> Vec<CallbackRoots> {
        self.retain_layers_where(|id| !removed.contains(&id))
    }

    fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        for root in self.all().flatten() {
            visit.call(root)?;
        }
        for component in &self.components {
            component.traverse_inputs(visit)?;
        }
        Ok(())
    }
}

fn cleared_owner() -> PyErr {
    PyRuntimeError::new_err("this configuration owner has been cleared by garbage collection")
}

fn native_snapshot<T>(native: Option<&Arc<T>>) -> PyResult<Arc<T>> {
    native.map(Arc::clone).ok_or_else(cleared_owner)
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<plot::PyPlotOwner>()?;
    module.add_class::<canvas::PyCanvasOwner>()?;
    module.add_class::<canvas::PyZoomRegion>()?;
    module.add_class::<faceted::PyFacetedOwner>()?;
    composition::register(module)?;
    publication::register(module)
}
