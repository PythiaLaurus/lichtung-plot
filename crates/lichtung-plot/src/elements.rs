//! Additional plot layers, annotations, vector geometry, native elements, and significance declarations.

pub use crate::layers::{
    BarPointLayer, GuideGeometry, GuideRangeEffect, GuideSpec, GuideStyle, InfiniteLineSpec,
    LineSpace, PointLayer,
};
pub use crate::significance::{
    significance_attached, significance_pairwise, Attached, Pairwise, Significance,
    SignificanceAnnotation, SignificanceBinding, SignificanceFacetInput, SignificanceMark,
    SignificanceMarkInput, SignificanceTarget, SignificanceTargetInput,
};
pub use crate::spec::{PlotTextAnnotation, SignificanceMarkStyle};

pub(crate) mod path;
mod reference;
pub(crate) mod scene;

pub use path::{
    AngleUnit, ArcEnd, ArcSegment, CurveShape, Geometry2D, MultiPolygon, Path2D, PathCommand,
    Polygon,
};
pub(crate) use reference::LayerDeclaration;
pub use reference::{ElementQuery, ElementRef, ElementSnapshot, Layer, LayerSlot};
pub(crate) use scene::AuthoredLayer;
pub use scene::{
    CustomElementCallback, CustomElementContext, CustomElementScope, Element, ElementKind,
    ImageOrigin, ImageSampling, InterpolationStage, PixelData,
};
