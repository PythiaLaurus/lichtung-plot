//! Semantic paint batches captured before serialization.

use super::{InkExtent, PanelPath, Rect};
use crate::data::source::reserve_source;
use crate::elements::LayerSlot;
use crate::{Error, Result};
use std::collections::HashMap;

/// Semantic role of an actual closed drawing batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PaintRole {
    /// Root paper surface.
    RootSurface,
    /// Local plot paper surface.
    PanelSurface,
    /// Actual grid stroke batch.
    Grid,
    /// One closed scientific body containing combined dependent parts.
    Body,
    /// Scientific primary layer.
    Primary,
    /// Independently attached scientific layers.
    Overlay,
    /// Reference marks or panel annotations.
    Annotation,
    /// Significance marks.
    Significance,
    /// Scientific axes and frame.
    Axes,
    /// A local legend.
    Legend,
    /// Plot-owned prose.
    Prose,
    /// Independent text panel.
    TextPanel,
    /// One fixed local image and its independent clipping scope.
    ImagePanel,
    /// One fixed native output and its independent clipping scope.
    FrozenPanel,
    /// Canvas column and row headers.
    Headers,
    /// Canvas row titles.
    RowTitles,
    /// Facet strip.
    FacetStrip,
    /// Shared axis labels.
    SharedAxes,
    /// Shared legend.
    SharedLegend,
    /// Root title, subtitle and caption.
    RootProse,
}

/// Semantic identity of a closed paint batch, independent of serializer offsets.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PaintBatchRef {
    owner: PanelPath,
    role: PaintRole,
    layer: Option<LayerSlot>,
}

impl PaintBatchRef {
    pub(crate) fn new(owner: &PanelPath, role: PaintRole, layer: Option<LayerSlot>) -> Self {
        Self {
            owner: owner.clone(),
            role,
            layer,
        }
    }

    /// Actual native panel or shared root owner.
    pub fn owner(&self) -> &PanelPath {
        &self.owner
    }

    /// Actual painting role.
    pub const fn role(&self) -> PaintRole {
        self.role
    }

    /// An actual declaration slot when this closed batch has a single such owner.
    pub const fn layer(&self) -> Option<LayerSlot> {
        self.layer
    }
}

/// A closed batch in physical paint order, with its actual rectangular clips.
#[derive(Clone, PartialEq)]
pub struct PaintBatch {
    pub(crate) reference: PaintBatchRef,
    pub(crate) clips: Vec<Rect>,
    pub(crate) ink: InkExtent,
    // The four actual native emission buffers. The offsets identify the closed
    // insertion gap in the retained native representation, never a public ID.
    pub(crate) buffer: usize,
    pub(crate) range: std::ops::Range<usize>,
}

impl std::fmt::Debug for PaintBatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PaintBatch")
            .field("reference", &self.reference)
            .field("clips", &self.clips)
            .field("ink", &self.ink)
            .finish_non_exhaustive()
    }
}

impl PaintBatch {
    /// Semantic reference to the batch.
    pub fn reference(&self) -> &PaintBatchRef {
        &self.reference
    }

    /// Actual owner.
    pub fn owner(&self) -> &PanelPath {
        self.reference.owner()
    }

    /// Painting role.
    pub const fn role(&self) -> PaintRole {
        self.reference.role()
    }

    /// Actual rectangular clip scopes reached by this batch.
    pub fn clips(&self) -> &[Rect] {
        &self.clips
    }

    /// Reliable painted bounds, empty or unknown.
    pub const fn ink(&self) -> InkExtent {
        self.ink
    }
}

/// Reference to one actual gap between adjacent closed native batches.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BoundaryRef {
    pub(super) owner: PanelPath,
    pub(super) behind: Option<PaintBatchRef>,
    pub(super) ahead: Option<PaintBatchRef>,
}

impl BoundaryRef {
    fn between(behind: Option<&PaintBatch>, ahead: Option<&PaintBatch>) -> Result<Self> {
        let owner = match (behind, ahead) {
            (Some(left), Some(right)) => left.owner().common_ancestor(right.owner())?,
            _ => PanelPath::root(),
        };
        Ok(Self {
            owner,
            behind: behind.map(|batch| batch.reference.clone()),
            ahead: ahead.map(|batch| batch.reference.clone()),
        })
    }

    /// Deepest common panel path, or the root at either end of the program.
    pub fn owner(&self) -> &PanelPath {
        &self.owner
    }

    /// Actual immediately preceding batch, absent at the root's first gap.
    pub fn behind(&self) -> Option<&PaintBatchRef> {
        self.behind.as_ref()
    }

    /// Actual immediately following batch, absent at the root's final gap.
    pub fn ahead(&self) -> Option<&PaintBatchRef> {
        self.ahead.as_ref()
    }
}

/// Physical cut and effective non-root clip, resolved only on the receiving
/// scene. Neither offsets nor geometry are part of the portable reference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PaintCut {
    pub(crate) buffer: usize,
    pub(crate) offset: usize,
    pub(crate) clip: Option<Rect>,
}

#[derive(Default, PartialEq)]
pub(super) struct PaintBoundaries {
    pub(super) references: Vec<BoundaryRef>,
    cuts: Vec<PaintCut>,
}

impl PaintBoundaries {
    pub(super) fn capture(
        batches: &[PaintBatch],
        mounts: &HashMap<PanelPath, Rect>,
    ) -> Result<Self> {
        let mut counts = HashMap::new();
        counts.try_reserve(batches.len()).map_err(|error| {
            Error::Render(format!("paint identity reservation: {error}").into())
        })?;
        for batch in batches {
            *counts.entry(batch.reference()).or_insert(0usize) += 1;
        }
        let mut gaps = Self::default();
        if batches.is_empty() {
            return Ok(gaps);
        }
        let capacity = batches
            .len()
            .checked_add(1)
            .ok_or_else(|| Error::Render("paint boundary count overflow".into()))?;
        reserve_source(&mut gaps.references, capacity)?;
        reserve_source(&mut gaps.cuts, capacity)?;
        for index in 0..=batches.len() {
            crate::operation::check()?;
            let (before, after) = batches.split_at(index);
            let behind = before.last();
            let ahead = after.first();
            if [behind, ahead]
                .into_iter()
                .flatten()
                .any(|batch| counts.get(batch.reference()) != Some(&1))
            {
                continue;
            }

            let reference = BoundaryRef::between(behind, ahead)?;
            let clip = mount_clip(reference.owner(), mounts)?;
            let (buffer, offset) = if let Some(batch) = ahead {
                (batch.buffer, batch.range.start)
            } else {
                let batch = behind.expect("nonempty paint program");
                (batch.buffer, batch.range.end)
            };
            gaps.references.push(reference);
            gaps.cuts.push(PaintCut {
                buffer,
                offset,
                clip,
            });
        }
        Ok(gaps)
    }

    pub(super) fn resolve(&self, boundary: &BoundaryRef) -> Result<PaintCut> {
        self.references
            .iter()
            .zip(&self.cuts)
            .find_map(|(reference, cut)| (reference == boundary).then_some(*cut))
            .ok_or_else(|| {
                Error::Data(
                    format!(
                    "paint boundary at {:?} does not identify a unique adjacent pair in the base",
                    boundary.owner()
                )
                    .into(),
                )
            })
    }
}

// The serializer closes every batch. Restore only the enclosing mounts,
// never either batch's scientific or local clips.
fn mount_clip(owner: &PanelPath, mounts: &HashMap<PanelPath, Rect>) -> Result<Option<Rect>> {
    let steps = owner.steps();
    let mut clips = (1..=steps.len()).filter_map(|depth| mounts.get(&steps[..depth]).copied());
    let Some(first) = clips.next() else {
        return Ok(None);
    };
    clips
        .try_fold(first, |outer, rect| {
            outer
                .intersection(rect)
                .ok_or_else(|| Error::Render("painted batch has disjoint ancestor clips".into()))
        })
        .map(Some)
}
