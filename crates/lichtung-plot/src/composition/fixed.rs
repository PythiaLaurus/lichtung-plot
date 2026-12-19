//! One fixed-source sizing and placement program shared by grid panels and
//! frozen composition. Coordinates here are always CSS pixels, top-down.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use super::asset::{AssetView, Intrinsics};
use super::ImageAsset;
use crate::layout::{Anchor, InkExtent, PositionComponent, Rect};
use crate::{Error, Output, Result};

/// CSS object-fit sizing for a fixed source viewport.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ObjectFit {
    /// Preserve the aspect ratio and fit entirely inside the frame.
    #[default]
    Contain,
    /// Preserve the aspect ratio and cover the frame, clipping the excess.
    Cover,
    /// Fill both frame dimensions independently.
    Fill,
    /// Keep the natural size, clipping against the frame.
    None,
    /// Like contain, without enlarging the natural object.
    ScaleDown,
}

/// CSS object-position: align the rendered object's size within its frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectPosition {
    pub(super) x: PositionComponent,
    pub(super) y: PositionComponent,
}

impl ObjectPosition {
    /// Independent horizontal and vertical positions.
    pub const fn new(x: PositionComponent, y: PositionComponent) -> Self {
        Self { x, y }
    }

    const fn aligned(x: f64, y: f64) -> Self {
        Self::new(PositionComponent::aligned(x), PositionComponent::aligned(y))
    }

    /// Center on both axes.
    pub const fn center() -> Self {
        Self::aligned(0.5, 0.5)
    }
    /// Align the left edge, vertically centered.
    pub const fn left() -> Self {
        Self::aligned(0., 0.5)
    }
    /// Align the right edge, vertically centered.
    pub const fn right() -> Self {
        Self::aligned(1., 0.5)
    }
    /// Align the top edge, horizontally centered.
    pub const fn top() -> Self {
        Self::aligned(0.5, 0.)
    }
    /// Align the bottom edge, horizontally centered.
    pub const fn bottom() -> Self {
        Self::aligned(0.5, 1.)
    }
    /// Align the upper left corner.
    pub const fn top_left() -> Self {
        Self::aligned(0., 0.)
    }
    /// Align the upper right corner.
    pub const fn top_right() -> Self {
        Self::aligned(1., 0.)
    }
    /// Align the lower left corner.
    pub const fn bottom_left() -> Self {
        Self::aligned(0., 1.)
    }
    /// Align the lower right corner.
    pub const fn bottom_right() -> Self {
        Self::aligned(1., 1.)
    }

    pub(crate) fn offset(self, spare: (f64, f64)) -> (f64, f64) {
        (self.x.resolve(spare.0), self.y.resolve(spare.1))
    }
}

impl Default for ObjectPosition {
    fn default() -> Self {
        Self::center()
    }
}

/// Sampling policy for image resources. It never changes layout dimensions.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageRendering {
    /// Ordinary smooth image sampling.
    #[default]
    Auto,
    /// Preserve hard pixel edges using nearest-neighbor PNG sampling.
    CrispEdges,
}

impl ImageRendering {
    pub(crate) const fn svg(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::CrispEdges => "crisp-edges",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum FixedSource {
    Image(ImageAsset),
    Frozen {
        output: Output,
        // Preserve the type of the caller's frozen binding on Plot readback.
        composite: bool,
        /// Original local CSS point displayed at the frozen viewport's top-left.
        local_origin: (f64, f64),
    },
    /// Known-empty native content (zero ink, zero canvas expansion, no `1×1` placeholder).
    Empty,
}

/// Exact owned fixed declaration stored by a Plot component rail.
///
/// Keeps the original source type for borrowed readback and reattachment while
/// preparation reuses the existing FixedPanel admission path.
#[derive(Clone)]
pub(crate) enum PlotFixedSource {
    Image(ImageAsset),
    Output(Output),
    Composite(super::Composite),
    Drawn(crate::elements::DrawnElement),
}

impl PlotFixedSource {
    pub(crate) fn prepare_panel(&self) -> Result<FixedPanel> {
        match self {
            Self::Image(asset) => PanelImage::from(asset).admit(),
            Self::Output(output) => PanelImage::from(output).admit(),
            Self::Composite(composite) => PanelImage::from(composite).admit(),
            Self::Drawn(piece) => PanelImage::try_from_drawn(piece)?.admit(),
        }
    }
}

impl FixedSource {
    pub(crate) fn native_output(&self) -> Option<&Output> {
        match self {
            FixedSource::Frozen { output, .. } => Some(output),
            FixedSource::Image(_) | FixedSource::Empty => None,
        }
    }

    pub(crate) fn from_drawn(piece: &crate::elements::DrawnElement) -> Result<Self> {
        Ok(piece.to_output()?.map_or(Self::Empty, Self::frozen))
    }

    pub(crate) fn frozen(output: Output) -> Self {
        Self::Frozen {
            output,
            composite: false,
            local_origin: (0.0, 0.0),
        }
    }

    pub(crate) fn frozen_with_local_origin(output: Output, local_origin: (f64, f64)) -> Self {
        Self::Frozen {
            output,
            composite: false,
            local_origin,
        }
    }

    pub(super) fn intrinsics(&self) -> Intrinsics {
        match self {
            Self::Image(asset) => asset.intrinsics(),
            Self::Frozen { output, .. } => Intrinsics::sized(output.width(), output.height()),
            Self::Empty => Intrinsics {
                size: [None, None],
                ratio: None,
            },
        }
    }

    pub(super) fn is_frozen(&self) -> bool {
        matches!(self, Self::Frozen { .. } | Self::Empty)
    }

    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    pub(crate) fn local_origin(&self) -> (f64, f64) {
        match self {
            Self::Frozen { local_origin, .. } => *local_origin,
            Self::Image(_) | Self::Empty => (0.0, 0.0),
        }
    }
}

#[derive(Debug, Clone)]
enum PanelSource {
    Path(PathBuf),
    Drawn(Box<crate::elements::DrawnElement>),
    Ready(FixedSource),
}

/// Placement options for an image or an already frozen native output.
/// Paths are read and captured fragments materialized when the content is
/// admitted to a Canvas, so either operation can report its original error.
#[derive(Debug, Clone)]
#[must_use]
pub struct PanelImage {
    source: PanelSource,
    requested: [Option<f64>; 2],
    fit: ObjectFit,
    position: ObjectPosition,
    rendering: ImageRendering,
}

impl PanelImage {
    /// Describe this placement of a local path, image asset or frozen Output.
    pub fn new(source: impl Into<Self>) -> Self {
        source.into()
    }

    pub(super) fn from_fixed(source: FixedSource) -> Self {
        Self::from_source(PanelSource::Ready(source))
    }

    pub(crate) fn try_from_drawn(piece: &crate::elements::DrawnElement) -> Result<Self> {
        Ok(Self::from_fixed(FixedSource::from_drawn(piece)?))
    }

    fn from_source(source: PanelSource) -> Self {
        Self {
            source,
            requested: [None; 2],
            fit: ObjectFit::Contain,
            position: ObjectPosition::default(),
            rendering: ImageRendering::Auto,
        }
    }

    /// Specify an exact frame width; infer height from the source ratio.
    pub fn width(mut self, width: f64) -> Self {
        self.requested[0] = Some(width);
        self
    }

    /// Specify an exact frame height; infer width from the source ratio.
    pub fn height(mut self, height: f64) -> Self {
        self.requested[1] = Some(height);
        self
    }

    /// Specify an exact frame in CSS pixels.
    pub fn size(mut self, width: f64, height: f64) -> Self {
        self.requested = [Some(width), Some(height)];
        self
    }

    /// Set the fixed-source fitting policy.
    pub fn fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }

    /// Set alignment within the frame.
    pub fn position(mut self, position: ObjectPosition) -> Self {
        self.position = position;
        self
    }

    /// Set image sampling independently of geometry.
    pub fn image_rendering(mut self, rendering: ImageRendering) -> Self {
        self.rendering = rendering;
        self
    }

    // For source-only edits the destination placement owns sizing and fit.
    pub(crate) fn into_placement_source(self) -> Result<super::CompositionSource> {
        Ok(super::CompositionSource::unbound(
            super::DeclaredContent::Fixed(self.admit()?.source),
        ))
    }

    pub(crate) fn admit(self) -> Result<FixedPanel> {
        let source = match self.source {
            PanelSource::Path(path) => FixedSource::Image(ImageAsset::read_path(&path)?),
            PanelSource::Drawn(piece) => FixedSource::from_drawn(&piece)?,
            PanelSource::Ready(source) => source,
        };
        let intrinsic = source.intrinsics();
        let frame = match self.requested {
            [None, None] => None,
            [Some(w), Some(h)] => Some((w, h)),
            [Some(w), None] => Some((w, w / required_ratio(intrinsic)?)),
            [None, Some(h)] => Some((h * required_ratio(intrinsic)?, h)),
        };
        if let Some((w, h)) = frame {
            positive_size((w, h))?;
        }
        Ok(FixedPanel {
            source,
            frame,
            requested: self.requested,
            fit: self.fit,
            position: self.position,
            rendering: self.rendering,
        })
    }
}

impl From<ImageAsset> for PanelImage {
    fn from(asset: ImageAsset) -> Self {
        Self::from_fixed(FixedSource::Image(asset))
    }
}

impl From<&ImageAsset> for PanelImage {
    fn from(asset: &ImageAsset) -> Self {
        Self::from(asset.clone())
    }
}

impl From<Output> for PanelImage {
    fn from(output: Output) -> Self {
        Self::from_fixed(FixedSource::frozen(output))
    }
}

impl From<&Output> for PanelImage {
    fn from(output: &Output) -> Self {
        Self::from(output.clone())
    }
}

impl From<crate::elements::DrawnElement> for PanelImage {
    fn from(piece: crate::elements::DrawnElement) -> Self {
        Self::from_source(PanelSource::Drawn(Box::new(piece)))
    }
}

impl From<&crate::elements::DrawnElement> for PanelImage {
    fn from(piece: &crate::elements::DrawnElement) -> Self {
        Self::from(piece.clone())
    }
}

impl From<super::Composite> for PanelImage {
    fn from(value: super::Composite) -> Self {
        Self::from(value.output())
    }
}
impl From<&super::Composite> for PanelImage {
    fn from(value: &super::Composite) -> Self {
        Self::from(value.output())
    }
}

impl From<PathBuf> for PanelImage {
    fn from(path: PathBuf) -> Self {
        Self::from_source(PanelSource::Path(path))
    }
}

impl From<&Path> for PanelImage {
    fn from(path: &Path) -> Self {
        Self::from(path.to_path_buf())
    }
}

impl From<&PathBuf> for PanelImage {
    fn from(path: &PathBuf) -> Self {
        Self::from(path.as_path())
    }
}

impl From<String> for PanelImage {
    fn from(path: String) -> Self {
        Self::from(PathBuf::from(path))
    }
}

impl From<&str> for PanelImage {
    fn from(path: &str) -> Self {
        Self::from(PathBuf::from(path))
    }
}

impl std::str::FromStr for ObjectFit {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self> {
        match value {
            "contain" => Ok(Self::Contain),
            "cover" => Ok(Self::Cover),
            "fill" => Ok(Self::Fill),
            "none" => Ok(Self::None),
            "scale-down" => Ok(Self::ScaleDown),
            _ => Err(Error::Data(format!("unknown object-fit {value:?}").into())),
        }
    }
}

impl std::str::FromStr for ImageRendering {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self> {
        match value {
            "auto" => Ok(Self::Auto),
            "crisp-edges" => Ok(Self::CrispEdges),
            _ => Err(Error::Data(
                format!("unknown image-rendering {value:?}").into(),
            )),
        }
    }
}

impl std::str::FromStr for ObjectPosition {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self> {
        let keyword = value.replace('_', " ");
        let parts: Vec<_> = keyword.split_whitespace().collect();
        let center = PositionComponent::aligned(0.5);
        let horizontal = |value: &str| -> Result<PositionComponent> {
            match value {
                "left" => Ok(PositionComponent::aligned(0.)),
                "right" => Ok(PositionComponent::aligned(1.)),
                "center" => Ok(center),
                _ => parse_position_component(value),
            }
        };
        let vertical = |value: &str| -> Result<PositionComponent> {
            match value {
                "top" => Ok(PositionComponent::aligned(0.)),
                "bottom" => Ok(PositionComponent::aligned(1.)),
                "center" => Ok(center),
                _ => parse_position_component(value),
            }
        };
        match parts.as_slice() {
            ["top" | "bottom"] => Ok(Self::new(center, vertical(parts[0])?)),
            [x] => Ok(Self::new(horizontal(x)?, center)),
            [y @ ("top" | "bottom"), x] | [y @ "center", x @ ("left" | "right")] | [x, y] => {
                Ok(Self::new(horizontal(x)?, vertical(y)?))
            }
            _ => Err(Error::Data(
                format!("unsupported object position {value:?}").into(),
            )),
        }
    }
}

fn parse_position_component(value: &str) -> Result<PositionComponent> {
    let (number, percent) = if let Some(number) = value.strip_suffix('%') {
        (number, true)
    } else if let Some(number) = value.strip_suffix("px") {
        (number, false)
    } else if value == "0" {
        (value, false)
    } else {
        return Err(Error::Data(
            format!("object position needs a keyword, percentage or CSS-pixel value: {value:?}")
                .into(),
        ));
    };
    let number = number
        .parse::<f64>()
        .map_err(|_| Error::Data(format!("invalid object position {value:?}").into()))?;
    if percent {
        PositionComponent::percent(number)
    } else {
        PositionComponent::px(number)
    }
}
fn required_ratio(intrinsic: Intrinsics) -> Result<f64> {
    intrinsic.ratio.ok_or_else(|| {
        Error::Data("image has no intrinsic aspect ratio; specify both dimensions".into())
    })
}

fn positive_size(size: (f64, f64)) -> Result<()> {
    if ![size.0, size.1]
        .into_iter()
        .all(|value| value > 0. && value.is_finite())
    {
        return Err(Error::Data(
            "image frame dimensions must be finite and positive".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub(crate) struct FixedPanel {
    pub(super) source: FixedSource,
    frame: Option<(f64, f64)>,
    pub(super) requested: [Option<f64>; 2],
    pub(super) fit: ObjectFit,
    pub(super) position: ObjectPosition,
    pub(super) rendering: ImageRendering,
}

impl FixedPanel {
    pub(crate) fn native_output(&self) -> Option<&Output> {
        self.source.native_output()
    }

    pub(crate) fn is_frozen(&self) -> bool {
        self.source.is_frozen()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.source.is_empty()
    }

    pub(crate) fn minimum(&self) -> (f64, f64) {
        self.frame.unwrap_or((1. / 1024., 1. / 1024.))
    }

    pub(crate) fn preferred_width(&self, natural: bool) -> Result<f64> {
        if let Some(frame) = self.frame {
            return Ok(frame.0);
        }
        if self.source.is_empty() {
            return Ok(self.minimum().0);
        }
        let intrinsic = self.source.intrinsics();
        if let Some(width) = intrinsic
            .complete()
            .map(|size| size.0)
            .or(intrinsic.size[0])
        {
            return Ok(width);
        }
        if natural {
            return Err(Error::Data(
                "image has no intrinsic CSS width; specify a panel dimension or canvas width"
                    .into(),
            ));
        }
        Ok(self.minimum().0)
    }

    pub(crate) fn preferred_height(&self, width: f64) -> Result<f64> {
        if let Some(frame) = self.frame {
            return Ok(frame.1);
        }
        if self.source.is_empty() {
            return Ok(self.minimum().1);
        }
        let intrinsic = self.source.intrinsics();
        intrinsic
            .ratio
            .map(|ratio| width / ratio)
            .or(intrinsic.size[1])
            .ok_or_else(|| {
                Error::Data(
                    "image has no intrinsic height; specify a panel dimension or canvas height"
                        .into(),
                )
            })
    }

    pub(crate) fn place(&self, allocation: Rect) -> Result<PlacedContent> {
        let frame = if let Some((w, h)) = self.frame {
            if w > allocation.width() || h > allocation.height() {
                return Err(Error::Render(
                    "explicit image frame does not fit its allocated panel".into(),
                ));
            }
            Rect::new(
                allocation.left() + (allocation.width() - w) / 2.,
                allocation.top() + (allocation.height() - h) / 2.,
                w,
                h,
            )?
        } else {
            allocation
        };
        PlacedContent::boxed(
            self.source.clone(),
            frame,
            self.fit,
            self.position,
            self.rendering,
        )
    }
}

// CSS Images' default sizing for an object that has a ratio but no absolute
// intrinsic size uses the containing box rather than inventing a natural size.
fn contain(frame: (f64, f64), ratio: f64) -> (f64, f64) {
    let width = frame.0.min(frame.1 * ratio);
    (width, width / ratio)
}

fn object_sizes(
    intrinsic: Intrinsics,
    frame: (f64, f64),
    fit: ObjectFit,
) -> Result<((f64, f64), (f64, f64))> {
    let natural = intrinsic.complete().unwrap_or_else(|| {
        intrinsic.ratio.map_or(
            (
                intrinsic.size[0].unwrap_or(frame.0),
                intrinsic.size[1].unwrap_or(frame.1),
            ),
            |ratio| contain(frame, ratio),
        )
    });
    positive_size(natural)?;
    let ratio = intrinsic.ratio.unwrap_or(natural.0 / natural.1);
    let fit_size = fitted_object_size(natural, ratio, frame, fit)?;
    Ok((natural, fit_size))
}

/// Fit an already measured natural object size into a target frame.
pub(crate) fn fitted_object_size(
    natural: (f64, f64),
    ratio: f64,
    frame: (f64, f64),
    fit: ObjectFit,
) -> Result<(f64, f64)> {
    positive_size(natural)?;
    let fit_size = match fit {
        ObjectFit::Contain => contain(frame, ratio),
        ObjectFit::Cover => {
            let width = frame.0.max(frame.1 * ratio);
            (width, width / ratio)
        }
        ObjectFit::Fill => frame,
        ObjectFit::None => natural,
        ObjectFit::ScaleDown => contain((frame.0.min(natural.0), frame.1.min(natural.1)), ratio),
    };
    positive_size(fit_size)?;
    Ok(fit_size)
}

/// The actual measured placement and sealed source view. Native frozen output
/// remains an Output, so it never re-enters scientific layout or font shaping.
#[derive(Debug, Clone)]
pub(crate) struct PlacedContent {
    source: FixedSource,
    pub(crate) frame: Rect,
    pub(crate) object: Rect,
    viewport: (f64, f64),
    pub(crate) rendering: ImageRendering,
    view: Arc<OnceLock<AssetView>>,
}

pub(super) fn point_frame(
    intrinsic: Intrinsics,
    origin: (f64, f64),
    point: (f64, f64),
    requested: [Option<f64>; 2],
    anchor: Anchor,
) -> Result<Rect> {
    let missing = || {
        Error::Data("fixed content needs enough dimensions to determine its source viewport; specify a size or use a box".into())
    };
    let size = match requested {
        [Some(w), Some(h)] => (w, h),
        [Some(w), None] => (
            w,
            intrinsic
                .ratio
                .map(|ratio| w / ratio)
                .or(intrinsic.size[1])
                .ok_or_else(missing)?,
        ),
        [None, Some(h)] => (
            intrinsic
                .ratio
                .map(|ratio| h * ratio)
                .or(intrinsic.size[0])
                .ok_or_else(missing)?,
            h,
        ),
        [None, None] => intrinsic.complete().ok_or_else(missing)?,
    };
    positive_size(size)?;
    let (viewport, _) = object_sizes(intrinsic, size, ObjectFit::Fill)?;
    let (x, y) = if let Anchor::Local(x, y) = anchor {
        let (ox, oy) = origin;
        (
            (x - ox) * size.0 / viewport.0,
            (y - oy) * size.1 / viewport.1,
        )
    } else {
        anchor.point(Rect::new(0., 0., size.0, size.1)?)?
    };
    Rect::new(point.0 - x, point.1 - y, size.0, size.1)
}

impl PlacedContent {
    pub(crate) fn empty_at(point: (f64, f64)) -> Result<Self> {
        let zero = Rect::new(point.0, point.1, 0.0, 0.0)?;
        Ok(Self {
            source: FixedSource::Empty,
            frame: zero,
            object: zero,
            viewport: (0.0, 0.0),
            rendering: ImageRendering::Auto,
            view: Arc::new(OnceLock::new()),
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.source.is_empty()
    }

    pub(crate) fn at(
        source: FixedSource,
        point: (f64, f64),
        requested: [Option<f64>; 2],
        anchor: Anchor,
        rendering: ImageRendering,
    ) -> Result<Self> {
        if source.is_empty() {
            return Self::empty_at(point);
        }
        let frame = point_frame(
            source.intrinsics(),
            source.local_origin(),
            point,
            requested,
            anchor,
        )?;
        Self::boxed(
            source,
            frame,
            ObjectFit::Fill,
            ObjectPosition::top_left(),
            rendering,
        )
    }

    pub(crate) fn exact_ink(&self, clip: Rect) -> Result<InkExtent> {
        if self.source.is_empty() {
            return Ok(InkExtent::Empty);
        }
        let Some(clip) = self
            .frame
            .intersection(clip)
            .and_then(|clip| self.object.intersection(clip))
        else {
            return Ok(InkExtent::Empty);
        };
        match &self.source {
            FixedSource::Empty => Ok(InkExtent::Empty),
            FixedSource::Image(asset) => asset.exact_ink(
                self.viewport,
                self.object,
                clip,
                self.rendering,
                self.view.get(),
            ),
            FixedSource::Frozen { output, .. } => {
                let source = Rect::new(0., 0., output.width(), output.height())?;
                let local_clip = super::ink::map_rect(clip, self.object, source)?;
                super::ink::map_ink(output.scene().exact_ink(local_clip)?, source, self.object)
            }
        }
    }
    pub(crate) fn boxed(
        source: FixedSource,
        frame: Rect,
        fit: ObjectFit,
        position: ObjectPosition,
        rendering: ImageRendering,
    ) -> Result<Self> {
        if source.is_empty() {
            let zero = Rect::new(frame.left(), frame.top(), 0.0, 0.0)?;
            return Ok(Self {
                source: FixedSource::Empty,
                frame,
                object: zero,
                viewport: (0.0, 0.0),
                rendering,
                view: Arc::new(OnceLock::new()),
            });
        }
        let frame_size = (frame.width(), frame.height());
        positive_size(frame_size)?;
        let (viewport, size) = object_sizes(source.intrinsics(), frame_size, fit)?;
        let (dx, dy) = position.offset((frame_size.0 - size.0, frame_size.1 - size.1));
        let object = Rect::new(frame.left() + dx, frame.top() + dy, size.0, size.1)?;
        Ok(Self {
            source,
            frame,
            object,
            viewport,
            rendering,
            view: Arc::new(OnceLock::new()),
        })
    }

    pub(crate) fn shifted_y(&self, dy: f64) -> Result<Self> {
        self.shifted(0., dy)
    }

    pub(crate) fn shifted(&self, dx: f64, dy: f64) -> Result<Self> {
        let frame = Rect::new(
            self.frame.left() + dx,
            self.frame.top() + dy,
            self.frame.width(),
            self.frame.height(),
        )?;
        let object = Rect::new(
            self.object.left() + dx,
            self.object.top() + dy,
            self.object.width(),
            self.object.height(),
        )?;
        Ok(Self {
            source: self.source.clone(),
            frame,
            object,
            viewport: self.viewport,
            rendering: self.rendering,
            view: Arc::clone(&self.view),
        })
    }

    pub(crate) fn is_frozen(&self) -> bool {
        self.source.is_frozen()
    }

    pub(crate) fn native_output(&self) -> Option<&Output> {
        self.source.native_output()
    }

    pub(crate) fn prepare(&self) -> Result<()> {
        if self.view.get().is_some() {
            return Ok(());
        }
        let FixedSource::Image(asset) = &self.source else {
            return Ok(());
        };
        let view = asset.prepare(self.viewport)?;
        crate::operation::checkpoint()?;
        let _ = self.view.set(view);
        Ok(())
    }

    pub(crate) fn asset_view(&self) -> Result<&AssetView> {
        self.view
            .get()
            .ok_or_else(|| Error::Render("fixed image was not prepared by capture".into()))
    }

    pub(crate) fn href(&self, outline: bool) -> Result<&str> {
        self.asset_view()?.href(outline)
    }

    pub(crate) fn validate_preserve_text(&self) -> Result<()> {
        if let Some(native) = self.native_output() {
            return native.scene().validate_preserve_text();
        }
        if let Some(error) = self
            .view
            .get()
            .and_then(|view| view.preserve_error.as_ref())
        {
            return Err(Error::Render(error.clone()));
        }
        Ok(())
    }

    pub(crate) fn font_substitutions(&self, output: &mut Vec<super::ImageFontSubstitution>) {
        if let Some(native) = self.native_output() {
            native.scene().collect_image_font_substitutions(output);
        } else if let Some(view) = self.view.get() {
            output.extend_from_slice(&view.substitutions);
        }
    }

    pub(crate) fn ink(&self) -> InkExtent {
        if self.source.is_empty() {
            return InkExtent::Empty;
        }
        if let FixedSource::Image(asset) = &self.source {
            if asset.known_empty() {
                return InkExtent::Empty;
            }
        }
        if let FixedSource::Frozen { output, .. } = &self.source {
            if output.scene().composition().is_none() {
                if let Ok(report) = output.layout_report() {
                    if report.nodes()[0].ink() == InkExtent::Empty {
                        return InkExtent::Empty;
                    }
                }
            }
        }
        self.object
            .intersection(self.frame)
            .map_or(InkExtent::Empty, InkExtent::Bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::ElementQuery;
    use crate::operation::{self, CancelToken, OperationOptions};
    use crate::{Canvas, Element};

    #[test]
    fn cancelled_fragment_admission_does_not_turn_a_panel_image_blank() -> Result<()> {
        let page = Canvas::grid(1, 1)?.panel(0, 0, Element::rect(0., 0., 12., 8.)?)?;
        let root = page.element_ref(ElementQuery::root().panel((0, 0).into()))?;
        let piece = page.render()?.drawn_element(&root)?;
        let image = PanelImage::new(piece).size(36., 24.);
        let token = CancelToken::new();
        let options = OperationOptions::default().cancellation(token.clone());
        let result = operation::run(&options, || {
            token.cancel();
            image.clone().admit()
        });
        assert!(matches!(result, Err(Error::Cancelled)));
        assert!(!image.admit()?.source.is_empty());
        Ok(())
    }
}
