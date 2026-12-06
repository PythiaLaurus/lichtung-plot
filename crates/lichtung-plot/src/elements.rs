//! Additional plot layers, annotations and significance declarations.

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

mod reference;
pub(crate) use reference::LayerDeclaration;
pub use reference::{ElementQuery, ElementRef, ElementSnapshot, Layer, LayerSlot};
