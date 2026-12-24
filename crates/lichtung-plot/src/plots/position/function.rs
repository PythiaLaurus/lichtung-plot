//! One invocation sees the actual retained observations of one layer and panel.
use std::{collections::HashMap, sync::Arc};

use crate::{
    builder::PlotDescription,
    coordinates::AxisValue,
    data::{
        group_key::StatisticalGroups, source::collect_source, DataColumn, GroupKey, InstanceId,
    },
    layout::{PanelPath, Projection},
    units::Unit,
    Error, Result,
};

use super::{Position, PositionKind, PositionOffset};

/// Stage at which a position callback observes and changes anchors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionSpace {
    /// Before range training, in the original logical axis units.
    Data,
    /// On the current projection, in CSS pixels from the panel's upper left.
    CssPx,
}

/// A retained observation at the current step of a position declaration.
#[derive(Debug, Clone)]
pub struct PositionItem {
    invocation: InstanceId,
    slot: usize,
    row_id: Option<usize>,
    group: Option<GroupKey>,
    original: [AxisValue; 2],
    pub(super) anchor: (f64, f64),
    ink_radius: Option<f64>,
}

impl PositionItem {
    /// Original input slot, including when the panel is a subset.
    #[must_use]
    pub const fn slot(&self) -> usize {
        self.slot
    }

    /// Explicit source IDs. Empty for observations addressed by slot.
    #[must_use]
    pub const fn source_rows(&self) -> &[usize] {
        self.row_id.as_slice()
    }

    /// Complete original group identity, with any shared roles collapsed.
    #[must_use]
    pub const fn group_key(&self) -> Option<&GroupKey> {
        self.group.as_ref()
    }

    /// Exact original logical coordinates, before unit changes and placement.
    #[must_use]
    pub const fn original(&self) -> &[AxisValue; 2] {
        &self.original
    }

    /// Current anchor. In data space a temporal component is the elapsed
    /// nanoseconds since its exact original coordinate, not a floating epoch.
    #[must_use]
    pub const fn anchor(&self) -> (f64, f64) {
        self.anchor
    }

    /// Conservative radius of the projected glyph in CSS pixels, if projected.
    #[must_use]
    pub const fn ink_radius(&self) -> Option<f64> {
        self.ink_radius
    }

    /// A displacement addressed to this item. Both components must belong to
    /// the callback's space. Use a duration for movement on a time axis.
    #[must_use]
    pub fn shift(&self, x: PositionOffset, y: PositionOffset) -> PositionPlacement {
        PositionPlacement {
            invocation: self.invocation.clone(),
            slot: self.slot,
            offsets: [x, y],
        }
    }
}

/// A typed displacement for one original input slot.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionPlacement {
    invocation: InstanceId,
    slot: usize,
    offsets: [PositionOffset; 2],
}

impl PositionPlacement {
    /// Slot of the observation to move.
    #[must_use]
    pub const fn slot(&self) -> usize {
        self.slot
    }

    /// Displacements in the declared order.
    #[must_use]
    pub const fn offsets(&self) -> [PositionOffset; 2] {
        self.offsets
    }
}

/// Results accepted by [`Position::function`].
#[derive(Debug)]
pub enum PositionDeltas {
    /// One pair per item, in input order and in the declared space.
    Ordered(Vec<(f64, f64)>),
    /// One typed displacement for each original slot, in any order.
    Keyed(Vec<PositionPlacement>),
}

impl From<Vec<(f64, f64)>> for PositionDeltas {
    fn from(pairs: Vec<(f64, f64)>) -> Self {
        Self::Ordered(pairs)
    }
}

impl From<Vec<PositionPlacement>> for PositionDeltas {
    fn from(values: Vec<PositionPlacement>) -> Self {
        Self::Keyed(values)
    }
}

/// The screen step's current projection in panel-local CSS pixels.
#[derive(Debug, Clone)]
pub struct PositionProjection(Projection);

impl PositionProjection {
    /// Width and height of the plotting area.
    #[must_use]
    pub fn panel_size(&self) -> (f64, f64) {
        let panel = self.0.panel_box();
        (panel.x1 - panel.x0, panel.y1 - panel.y0)
    }

    /// Map display-axis coordinates to the anchor frame, right and down
    /// from the upper left. Undefined projections return `None`.
    #[must_use]
    pub fn project(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let panel = self.0.panel_box();
        let (u, v) = self.0.project(x, y);
        let anchor = (u - panel.x0, panel.y1 - v);
        (anchor.0.is_finite() && anchor.1.is_finite()).then_some(anchor)
    }
}

/// Read-only inputs of one position callback. The panel projection is
/// available only at a screen step, and may differ between layout trials.
pub struct PositionContext<'a> {
    items: &'a [PositionItem],
    space: PositionSpace,
    panel: &'a PanelPath,
    units: [Option<&'a Unit>; 2],
    projection: Option<PositionProjection>,
}

impl PositionContext<'_> {
    /// Retained units in their original order.
    #[must_use]
    pub const fn items(&self) -> &[PositionItem] {
        self.items
    }

    /// Space shared by the returned displacements.
    #[must_use]
    pub const fn space(&self) -> PositionSpace {
        self.space
    }

    /// Current panel.
    #[must_use]
    pub const fn panel(&self) -> &PanelPath {
        self.panel
    }

    /// Original x and y units, independent of display conversion.
    #[must_use]
    pub const fn units(&self) -> [Option<&Unit>; 2] {
        self.units
    }

    /// Smallest and largest anchor on each axis in this step's space.
    #[must_use]
    pub fn ranges(&self) -> [(f64, f64); 2] {
        let (x, y) = self.items[0].anchor;
        self.items
            .iter()
            .skip(1)
            .fold([(x, x), (y, y)], |[(lo, hi), (a, b)], item| {
                let (x, y) = item.anchor;
                [(lo.min(x), hi.max(x)), (a.min(y), b.max(y))]
            })
    }

    /// Current panel projection in display units.
    #[must_use]
    pub const fn projection(&self) -> Option<&PositionProjection> {
        self.projection.as_ref()
    }
}

type Compute = dyn Fn(&PositionContext<'_>) -> Result<PositionDeltas>
    + Send
    + Sync
    + std::panic::RefUnwindSafe;

#[derive(Clone)]
pub(super) struct Function {
    pub(super) space: PositionSpace,
    compute: Arc<Compute>,
}

impl std::fmt::Debug for Function {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("PositionFunction")
            .field("space", &self.space)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Function {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.compute, &other.compute)
    }
}

impl Position {
    /// Compute a displacement for each retained mark of a scatter layer.
    /// An ordered vector of `(dx, dy)` uses the callback's declared space.
    /// Alternatively return a vector of [`PositionItem::shift`] results.
    /// An executable callback cannot be saved to a full recipe.
    #[must_use]
    pub fn function<T: Into<PositionDeltas>>(
        space: PositionSpace,
        compute: impl Fn(&PositionContext<'_>) -> Result<T>
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + 'static,
    ) -> Self {
        Self {
            kind: PositionKind::Function,
            function: Some(Function {
                space,
                compute: Arc::new(move |ctx| compute(ctx).map(Into::into)),
            }),
            ..Self::identity()
        }
    }

    /// Space selected by a function step.
    #[must_use]
    pub fn get_space(&self) -> Option<PositionSpace> {
        self.function.as_ref().map(|f| f.space)
    }
}

pub(crate) struct Observations<'a> {
    invocation: InstanceId,
    chart: &'a PlotDescription,
    columns: [DataColumn<'a>; 2],
    groups: StatisticalGroups<'a>,
}

impl<'a> Observations<'a> {
    pub(crate) fn new(chart: &'a PlotDescription) -> Result<Self> {
        Ok(Self {
            invocation: InstanceId::new(),
            chart,
            columns: super::prepare::source_columns(chart)?,
            groups: StatisticalGroups::new(chart.legend_group_values(), chart.legend_hue_values()),
        })
    }

    pub(crate) fn item(
        &self,
        row: usize,
        anchor: (f64, f64),
        ink_radius: Option<f64>,
    ) -> Result<PositionItem> {
        let slot = self.chart.observation_slot(row);
        let original = |column| {
            match column {
                DataColumn::Numeric(v) => v.get(row).flatten().map(AxisValue::Numeric),
                DataColumn::Date(v) => v.get(row).flatten().map(AxisValue::Date),
                DataColumn::Instant(v) => v.get(row).flatten().cloned().map(AxisValue::Instant),
                DataColumn::Duration(v) => v.get(row).flatten().map(AxisValue::Duration),
                _ => None,
            }
            .ok_or_else(|| {
                Error::Data(
                    format!("scatter position has no original coordinate at slot {slot}").into(),
                )
            })
        };
        Ok(PositionItem {
            invocation: self.invocation.clone(),
            slot,
            row_id: self.chart.source_row_map().and_then(|ids| ids.get(row)),
            group: self.groups.key_at(row),
            original: [original(self.columns[0])?, original(self.columns[1])?],
            anchor,
            ink_radius,
        })
    }

    pub(crate) fn run(
        &self,
        step: &Position,
        items: &[PositionItem],
        panel: &PanelPath,
        projection: Option<&Projection>,
    ) -> Result<Vec<[PositionOffset; 2]>> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let function = step
            .function
            .as_ref()
            .ok_or_else(|| Error::Render("missing position function".into()))?;
        let units = self
            .chart
            .payload
            .axis_order
            .pair([0, 1])
            .map(|side| self.chart.source_unit(side));
        let ctx = PositionContext {
            items,
            space: function.space,
            panel,
            projection: projection.cloned().map(PositionProjection),
            units,
        };
        crate::operation::checkpoint()?;
        let result = crate::operation::external(|| (function.compute)(&ctx))
            .and_then(|values| ctx.validate(&values))
            .map_err(|e| e.with_prefix(&format!("scatter primary position in panel {panel:?}")))?;
        crate::operation::checkpoint()?;
        Ok(result)
    }
}

impl PositionContext<'_> {
    fn validate(&self, values: &PositionDeltas) -> Result<Vec<[PositionOffset; 2]>> {
        let length = match values {
            PositionDeltas::Ordered(v) => v.len(),
            PositionDeltas::Keyed(v) => v.len(),
        };
        if length != self.items.len() {
            return Err(Error::Data(
                format!(
                    "expected {} position displacements, got {length}",
                    self.items.len()
                )
                .into(),
            ));
        }
        let component = match self.space {
            PositionSpace::Data => PositionOffset::Data,
            PositionSpace::CssPx => PositionOffset::Px,
        };
        let mut keyed = HashMap::new();
        if let PositionDeltas::Keyed(v) = values {
            keyed
                .try_reserve(v.len())
                .map_err(|e| Error::Data(format!("position key allocation: {e}").into()))?;
            for p in v {
                crate::operation::check()?;
                if p.invocation != self.items[0].invocation {
                    return Err(Error::Data(
                        format!("position for slot {} belongs to another invocation", p.slot)
                            .into(),
                    ));
                }
                if keyed.insert(p.slot, p.offsets).is_some() {
                    return Err(Error::Data(
                        format!("duplicate position for slot {}", p.slot).into(),
                    ));
                }
            }
        }
        collect_source(self.items.iter().enumerate().map(|(i, item)| {
            let slot = item.slot;
            let offsets = match values {
                PositionDeltas::Ordered(v) => [component(v[i].0), component(v[i].1)],
                PositionDeltas::Keyed(_) => keyed.remove(&slot).ok_or_else(|| {
                    Error::Data(format!("missing position for slot {slot}").into())
                })?,
            };
            for (axis, offset) in offsets.iter().enumerate() {
                let numeric = matches!(item.original[axis], AxisValue::Numeric(_));
                let valid = match (self.space, offset) {
                    (PositionSpace::CssPx, PositionOffset::Px(v)) => v.is_finite(),
                    (PositionSpace::Data, PositionOffset::Data(v)) => {
                        v.is_finite() && (numeric || *v == 0.)
                    }
                    (PositionSpace::Data, PositionOffset::Duration(_)) => !numeric,
                    _ => false,
                };
                if !valid {
                    let name = ["x", "y"][axis];
                    let rows = item.source_rows();
                    return Err(Error::Data(format!(
                        "invalid {:?} position offset {offset:?} on {name} at slot {slot}, source rows {rows:?}",
                        self.space
                    ).into()));
                }
            }
            Ok(offsets)
        }))
    }
}
