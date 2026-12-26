//! Additional plot layers, annotations, vector geometry, native elements, and significance declarations.

pub use crate::layers::{
    BarPointLayer, GuideGeometry, GuideRangeEffect, GuideSpec, GuideStyle, InfiniteLineSpec,
    LineSpace, PointLayer, ScaleBarOptions,
};
pub use crate::significance::{
    significance_attached, significance_pairwise, Attached, Pairwise, Significance,
    SignificanceAnnotation, SignificanceBinding, SignificanceFacetInput, SignificanceLayout,
    SignificanceMark, SignificanceMarkInput, SignificanceOrder, SignificancePlacement,
    SignificanceTarget, SignificanceTargetInput,
};
pub use crate::spec::{PanelTagOptions, PlotTextAnnotation, SignificanceMarkStyle};

mod interval;
pub use interval::{
    IntervalDomain, IntervalRule, IntervalSelection, IntervalStride, MarkerSelection,
};
mod bracket;
mod crossbar;
pub(crate) mod mapping;
pub use mapping::{
    after_scale, after_stat, stage, AestheticProperty, ElementMapping, IntoElementFill,
    IntoElementPaintColor, LineGrouping, MappingExpression, MappingExpressionKind, MappingFunction,
    MappingInput, MappingOp, MappingTarget, MappingValue,
};
pub(crate) use mapping::{project_mappings, Computed, MappingTable};
pub(crate) mod measurements;
pub use bracket::{BracketShape, BracketSide, BracketSpec};
pub use crossbar::{CrossbarSpec, DEFAULT_NOTCH_WIDTH_RATIO};
mod connector;
pub use connector::ConnectorSpec;
pub(crate) mod drawn;
pub(crate) mod drawn_store;
pub(crate) mod model;
pub(crate) mod ops;
pub(crate) mod overlay;
pub(crate) mod path;
pub(crate) mod path_text;
pub use path_text::{PathText, PathTextCarrier, PathTextGuide};
pub(crate) mod picking;
pub(crate) mod picking_scene;
pub(crate) mod point_labels;
pub(crate) mod projection;
pub use point_labels::PointLabels;
pub(crate) mod primary_emit;
mod reference;
pub(crate) mod scene;

pub use drawn::{DrawnElement, DrawnSelector};
pub use model::{
    ElementAttachment, ElementEdit, ElementEditField, ElementInfo, ElementProperties, ElementRole,
    ElementSelection, ElementSide, GeometryKind, LayerAnchor, LayerOrder, MemberKey,
    MemberKeyValue, MemberKind, RepeatBase,
};
pub use overlay::{DomainUse, LayerKey, Overlay, OverlayAxisTarget, ViewTarget};
pub use path::{
    AngleUnit, ArcEnd, ArcSegment, CurveShape, Geometry2D, KeyedEllipses, KeyedPolygons,
    MultiPolygon, Path2D, PathCommand, Polygon,
};
pub use picking::{
    CellHit, CellRole, FrameId, Hit, PickAxisKind, PickFrame, PickedElement, PickedPart,
};
pub(crate) use reference::{
    AncestorChain, ElementMount, ElementScope, LayerDeclaration, OccurrenceIdentity, PanelRoot,
};
pub use reference::{ElementQuery, ElementRef, ElementSnapshot, Layer, LayerSlot};
pub(crate) use scene::AuthoredLayer;
pub use scene::{
    CustomElementCallback, CustomElementContext, CustomElementScope, Element, ElementKind,
    ImageOrigin, ImageSampling, InterpolationStage, PixelData,
};
