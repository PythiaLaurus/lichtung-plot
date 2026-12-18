//! Assign a measured native source using the same sizing rules as a frozen
//! placement. Unconstrained geometry keeps its real (possibly negative) origin.
use super::{Placement, ResolvedTarget};
use crate::composition::{asset::Intrinsics, fixed::point_frame, ink, ObjectFit};
use crate::layout::{Rect, RectRef, RootRequest};
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NativeViewport {
    pub(crate) local: Rect,
    pub(crate) layout_height: f64,
    pub(crate) object: Rect,
    pub(crate) frame: Rect,
}

impl NativeViewport {
    pub(crate) fn scale(self) -> (f64, f64) {
        (
            self.object.width() / self.local.width(),
            self.object.height() / self.local.height(),
        )
    }

    /// Borrowed panels retain their original figure coordinates. Translate
    /// their actual top-left, not the provider figure origin, into the object.
    pub(crate) fn translation(self) -> (f64, f64) {
        let (sx, sy) = self.scale();
        (
            self.object.left() - sx * self.local.left(),
            self.object.top() - sy * self.local.top(),
        )
    }

    pub(crate) fn page(self, rect: Rect) -> Result<Rect> {
        ink::map_rect(rect, self.local, self.object)
    }

    pub(crate) fn local_clip(self, clip: Rect) -> Result<Option<Rect>> {
        clip.intersection(self.frame)
            .and_then(|clip| clip.intersection(self.object))
            .map(|clip| ink::map_rect(clip, self.object, self.local))
            .transpose()
    }
}

/// The allocation and the actual paint object need not coincide. The
/// inherited clip is only known when the reserved batch is completed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ClippedView {
    pub(crate) view: NativeViewport,
    pub(crate) clip: Option<Rect>,
}

impl ClippedView {
    pub(crate) fn visible(self, page: Rect) -> Result<Option<Rect>> {
        self.clip
            .and_then(|clip| clip.intersection(page))
            .map(|clip| self.view.local_clip(clip))
            .transpose()
            .map(Option::flatten)
    }
}

pub(crate) struct NativeTarget<'a> {
    placement: &'a Placement,
    target: ResolvedTarget,
    reflow: bool,
    fit: ObjectFit,
}

impl Placement {
    pub(crate) fn native_target(
        &self,
        resolve: impl Fn(&RectRef) -> Result<Rect>,
        base: &dyn crate::elements::drawn::PlacementBase,
        origin: (f64, f64),
    ) -> Result<NativeTarget<'_>> {
        let target = self.resolve_target(&resolve, Some(base), origin)?;
        // Routed guides consume the entire assigned size. Local components
        // can finish smaller, so preserve their measured size after reflow.
        let allocated = self.scientific_host().is_some()
            && self.source.takes_allocation(
                self.source
                    .content_projection(self.projection_from.as_ref(), &self.content_axes)?,
                Some(base),
            );
        let default = if self.legend_route().is_some() || allocated {
            Some(ObjectFit::Fill)
        } else if self.source.is_responsive_element() && !self.source.has_explicit_viewport() {
            Some(ObjectFit::None)
        } else {
            None
        };
        let reflow = default.is_some() && self.fit.is_none();
        Ok(NativeTarget {
            placement: self,
            target,
            reflow,
            fit: self.fit.or(default).unwrap_or_default(),
        })
    }
}

impl NativeTarget<'_> {
    pub(crate) fn resolved_connector(&self) -> Option<&crate::Element> {
        match &self.target {
            ResolvedTarget::Connector(element) => Some(element),
            _ => None,
        }
    }

    pub(crate) fn empty_frame(&self) -> Result<Rect> {
        match self.target {
            ResolvedTarget::Connector(_) => Rect::new(0., 0., 0., 0.),
            ResolvedTarget::Box(frame) => Ok(frame),
            ResolvedTarget::At((x, y)) => {
                let [w, h] = self.placement.requested.map(Option::unwrap_or_default);
                let (dx, dy) = self
                    .placement
                    .anchor
                    .unwrap_or_default()
                    .point(Rect::new(0., 0., w, h)?)?;
                Rect::new(x - dx, y - dy, w, h)
            }
        }
    }

    pub(crate) fn request(&self) -> Option<RootRequest> {
        if !self.reflow {
            return None;
        }
        match self.target {
            ResolvedTarget::Connector(_) => None,
            ResolvedTarget::At(_) => self.placement.point_request(),
            ResolvedTarget::Box(frame) => Some(RootRequest::size(frame.width(), frame.height())),
        }
    }

    pub(crate) fn view(&self, bounds: Rect, layout_height: f64) -> Result<NativeViewport> {
        let (w, h) = (bounds.width(), bounds.height());
        let (frame, object) = match self.target {
            ResolvedTarget::Connector(_) => (bounds, bounds),
            ResolvedTarget::At(point) => {
                let requested = if self.reflow {
                    [None, None]
                } else {
                    self.placement.requested
                };
                let rect = point_frame(
                    Intrinsics::sized(w, h),
                    (bounds.left(), bounds.top()),
                    point,
                    requested,
                    self.placement.anchor.unwrap_or_default(),
                )?;
                (rect, rect)
            }
            ResolvedTarget::Box(frame) => {
                let (ow, oh) = crate::composition::fitted_object_size(
                    (w, h),
                    w / h,
                    (frame.width(), frame.height()),
                    self.fit,
                )?;
                let (dx, dy) = self
                    .placement
                    .position
                    .unwrap_or_default()
                    .offset((frame.width() - ow, frame.height() - oh));
                (
                    frame,
                    Rect::new(frame.left() + dx, frame.top() + dy, ow, oh)?,
                )
            }
        };
        Ok(NativeViewport {
            local: Rect::new(0., 0., w, h)?,
            layout_height,
            frame,
            object,
        })
    }
}
