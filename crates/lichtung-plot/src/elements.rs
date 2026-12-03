//! Additional plot layers, annotations and significance declarations.

pub use crate::layers::{BarPointLayer, GuideGeometry, GuideSpec, GuideStyle, PointLayer};
pub use crate::significance::{
    Attached, Pairwise, Significance, SignificanceMark, SignificanceTarget,
};
pub use crate::spec::{PlotTextAnnotation, SignificanceMarkStyle};

mod reference;
pub(crate) use reference::LayerDeclaration;
pub use reference::{ElementQuery, ElementRef, ElementSnapshot, Layer, LayerSlot};
