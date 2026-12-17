//! Deferred native guide commands. Keep the reserved batch in paint order;
//! only the accepted viewport is needed to translate its local coordinates.
use super::{Backend, PlannedCall, SealedTextVerifier, TextPlanningBackend};
use crate::composition::GuideViewport;
use crate::layout::{PixelRect, Rect};
use crate::{Error, Result};

impl PlannedCall {
    pub(super) fn expanded(&self) -> &[Self] {
        match self {
            Self::Guide(calls) => calls,
            _ => std::slice::from_ref(self),
        }
    }
}

impl TextPlanningBackend<'_, '_, '_, '_> {
    pub(super) fn capture_guide(
        &mut self,
        token: usize,
        view: GuideViewport,
        verifier: &SealedTextVerifier<'_>,
        paint: &mut dyn FnMut(&mut dyn Backend) -> Result<()>,
    ) -> Result<()> {
        self.deferred_call(token)?;
        let batch = self
            .paint_captures
            .partition_point(|batch| batch.end <= token);
        let capture = self
            .paint_captures
            .get(batch)
            .filter(|capture| capture.start <= token)
            .ok_or_else(|| Error::Render("guide placement has no reserved batch".into()))?;
        let owner = capture.reference.owner();
        let mut clip = view.frame.intersection(view.object);
        // The Canvas wrappers open the level and all enclosing mount clips
        // inside this very batch, before the deferred call.
        for call in &self.calls[capture.start..token] {
            if let PlannedCall::BeginClip(bounds) = call {
                let bounds = Rect::from_canonical(*bounds)?;
                clip = clip.and_then(|clip| clip.intersection(bounds));
            }
        }
        let h = view.layout_height;
        let mut local = TextPlanningBackend::new(verifier, self.final_stage, h);
        // Append to the root's text and scope indexes. Only paint calls are
        // local: the slot and panel identities already refer to this mount.
        local.layout_texts = std::mem::take(&mut self.layout_texts);
        local.layout_scopes = std::mem::take(&mut self.layout_scopes);
        local.guide_fonts = Some(verifier.retain_fonts()?);
        local.reserve_call()?;
        local.calls.push(PlannedCall::BeginGuideView(view));
        let (sx, sy) = view.scale();
        let left = (view.frame.left() - view.object.left()) / sx;
        let top = h - (view.frame.top() - view.object.top()) / sy;
        local.begin_clip(PixelRect::new(
            left,
            left + view.frame.width() / sx,
            top - view.frame.height() / sy,
            top,
        ))?;
        local.begin_clip(PixelRect::new(
            0.,
            view.local.width(),
            h - view.local.height(),
            h,
        ))?;
        paint(&mut local)?;
        local.end_clip()?;
        local.end_clip()?;
        local.end_layer()?;
        self.layout_texts = local.layout_texts;
        self.layout_scopes = local.layout_scopes;
        self.layout_texts.place_guide(owner, view, clip)?;
        self.calls[token] = PlannedCall::Guide(local.calls);
        Ok(())
    }
}
