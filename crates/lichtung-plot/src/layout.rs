//! Private plot and canvas layout modules.

pub(crate) mod canvas;
mod component;
pub use component::{
    BadgeLayout, ComponentFitMiss, ComponentIntrinsicContext, ComponentLayout,
    ComponentMeasureContext, ComponentOptions, ComponentOutcome, ComponentPlacement, ComponentPlan,
    ComponentSelection, Constraints, Requirements,
};
pub(crate) use component::{
    ChildMeasureResult, ComponentMeasureBackend, ComponentPlanToken, ConstraintKey, GroupChildPlan,
    LeafChildPlan, LeafTextPlan, SharedComponentLayout,
};
mod facet;
mod facet_binding;
pub(crate) mod fit;
pub(crate) mod interior;
pub(crate) mod kernel;
mod layout_rect;
mod length;
mod paint;
mod panel_placement;
mod panel_selection;
pub use crate::canvas::tags::{PanelTagKind, PanelTagSequence, ReadingDirection, TagNesting};
pub use panel_selection::PanelSelection;
pub(crate) mod rail;
pub use layout_rect::{FreePanel, FreePanelTarget, LayoutRect};
pub(crate) use length::TrackSizeKind;
pub use length::{GridGap, Insets, Length, LengthUnit, TrackSize};
pub(crate) use length::{GridGapPixels, ResolvedInsets};
pub(crate) use paint::PaintCut;
pub use paint::{BoundaryRef, PaintBatch, PaintBatchRef, PaintRole};
pub use panel_placement::PanelPlacement;
pub(crate) mod panel;
mod path;
mod place;
mod position;
pub use place::{
    Anchor, BoxTarget, IntoProjectedPosition, PlacePoint, ProjectedPosition, RectAxisPosition,
};
pub(crate) mod recipe;
mod report;
mod report_json;
pub use facet_binding::FacetBinding;
pub use position::PositionComponent;
mod root_geometry;
pub use crate::plots::point_labels::report::{LabelConflict, LabelHideReason, LabelRepelReport};
pub use crate::significance::SignificanceComparison;
pub(crate) use path::PanelStep;
pub use path::{MarginalRegion, PanelOrder, PanelPath};
pub(crate) use report::{
    append_inset_report_children, CapturedCanvasFreeNode, FrozenCanvasLevelInfo,
};
pub use report::{
    GridCellReport, GridCellState, InkExtent, LayoutNode, LayoutReport, LayoutRole, Rect, RectRef,
};
pub(crate) mod text;
mod unicode16;

pub(crate) use canvas::{PixelRect, RootFramePlan};
#[cfg(test)]
pub(crate) use kernel::plan_root;
pub(crate) use kernel::{AddressRole, ComponentAddress};
pub(crate) use kernel::{FrozenRoot, MeasuredLayout, RootRequest};
pub(crate) use panel::category_label_span;
pub(crate) use panel::fixed_interval_is_empty;
pub(crate) use panel::format_guide_label;
pub(crate) use panel::layout_axis_ticks;
pub(crate) use panel::NumericTickPlan;
pub(crate) use panel::TickSource;
pub(crate) use panel::LABEL_CLEARANCE;
pub(crate) use panel::{anchored_auto_range, continuous_auto_range};
pub(crate) use panel::{
    range_policies, AxisSemanticInputs, CoordinateLayoutInputs, RangePolicy, RangeProvenance,
};
pub(crate) use panel::{
    AuthoredAxisSpec, Axis, AxisSide, AxisSystemPlan, FrozenProjectionAxis, Layout, Projection,
    RawWindow,
};
pub(crate) use panel::{AxisTick, DisplayTick};
pub(crate) use root_geometry::{dpi_to_pixels_per_meter, RootSize};
pub use root_geometry::{PhysicalSize, SizeRequest, SizeUnit};
#[allow(unused_imports)]
pub(crate) use text::{
    foundational_plot_requirements, maximum_width_quanta, DeferredAnnotationTextPlan,
    PhysicalTextAlignment, PlannedGlyph, PreparedFontPairRequirement, PreparedTextCensus,
    PreparedTextRequirement, PreparedTextRole, ResolvedTextPlan, ShapedTextRun, TextBlock,
    TextFitMiss, TextLineHeight, TextLinePlan, TextPlanError, TextPlanInput, TextPlanProvenance,
    TextSourceSpan, CSS_PIXEL_QUANTA,
};

#[doc(hidden)]
pub use crate::builder::description::MountedPlotStyle;
pub use crate::builder::{PlotComponent, PlotComponentIter, PlotComponentRef, PlotComponents};
pub use crate::canvas::{
    AxisCollection, AxisCollectionKind, CanvasCategoryLabels, CollectAxes, FacetLayout,
    FacetMapMode, FacetPlotSource, FacetZoom, PanelContent, PanelSlot, ReservedSlot, TextPanel,
    ZoomRegion, ZoomSide,
};
pub use crate::spec::{
    FacetAxes, FacetDimension, FacetEmpty, FacetMarginMode, FacetScales, FacetSpace, FacetSpec,
    FacetVars,
};
pub use crate::theme::spacing::RelativeSpacing;
pub(crate) use facet::FacetOrder;
pub use facet::{FacetCell, FacetKey, FacetKeyKind, FacetMargin};
