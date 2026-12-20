//! Compact, fallible, lazy-materializing storage for frozen `Output` element and sub-member capture.
//!
//! Replaces eager per-member `Vec<DrawOp>` duplication and fixed row-count cutoffs with:
//! - a shared parent-linked [`ScopeTable`] reconstructing full nested clip and composite stacks on demand;
//! - [`CompactScatterBatch`] retaining already-projected pixel points + compact index arrays (~28 B/pt)
//!   without constructing `Path2D` or `FrozenPath` during ordinary `Output` renders;
//! - [`MemberSpan`] recording one-pass op index ranges into a single shared `Arc<[DrawOp]>`, preserving
//!   exact pass-major `PathEffect` order with zero quadratic re-emission and zero callback re-invocation.

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::data::GroupKey;
use crate::elements::model::{ElementSelection, MemberKey};
use crate::elements::path::canon_bits;
use crate::layout::PixelRect;
use crate::orchestrator::elements_draw::DrawOp;
use crate::render::backend::{Point2D, PointStyle};
use crate::render::vector::{
    CanonicalInlineImage, CanonicalSvgPaint, CanonicalSvgStroke, CanonicalVectorPath,
};
use crate::style::{BlendMode, FillRule, Isolation, LineCap, LineJoin};
use crate::{Error, Result};

/// One enclosing clip or compositing scope stored once in a [`ScopeTable`].
#[derive(Debug, Clone)]
pub(crate) enum ScopeKind {
    RectClip(PixelRect),
    PathClip {
        contour: crate::render::vector::FrozenPath,
        fill_rule: FillRule,
    },
    Group {
        opacity: f64,
        blend: BlendMode,
        isolation: Isolation,
    },
}

/// Parent-linked node in a [`ScopeTable`].
#[derive(Debug, Clone)]
pub(crate) struct ScopeNode {
    pub(crate) parent: Option<u32>,
    pub(crate) kind: ScopeKind,
}

/// Append-only scope tree builder preserving full nested clip and composite stacks without cloning.
#[derive(Debug, Default)]
pub(crate) struct ScopeTable {
    nodes: Vec<ScopeNode>,
    stack: Vec<u32>,
}

impl ScopeTable {
    pub(crate) fn current(&self) -> Option<u32> {
        self.stack.last().copied()
    }

    fn reserve_push(&mut self, owner: &str) -> Result<u32> {
        crate::layout::fit::reserve_growth(&mut self.nodes, 1, owner)?;
        crate::layout::fit::reserve_growth(&mut self.stack, 1, owner)?;
        u32::try_from(self.nodes.len())
            .map_err(|_| Error::Render(format!("{owner}: scope node count overflowed u32").into()))
    }

    fn append(&mut self, id: u32, kind: ScopeKind) {
        let parent = self.current();
        self.nodes.push(ScopeNode { parent, kind });
        self.stack.push(id);
    }

    pub(crate) fn push(&mut self, kind: ScopeKind) -> Result<u32> {
        let id = self.reserve_push("scope table")?;
        self.append(id, kind);
        Ok(id)
    }

    pub(crate) fn push_rect_clip(&mut self, rect: PixelRect) -> Result<u32> {
        self.push(ScopeKind::RectClip(rect))
    }

    pub(crate) fn push_path_clip(
        &mut self,
        contour: &crate::render::vector::FrozenPath,
        fill_rule: FillRule,
    ) -> Result<u32> {
        let id = self.reserve_push("scope table path clip")?;
        self.append(
            id,
            ScopeKind::PathClip {
                contour: contour.clone(),
                fill_rule,
            },
        );
        Ok(id)
    }

    pub(crate) fn push_group(
        &mut self,
        opacity: f64,
        blend: BlendMode,
        isolation: Isolation,
    ) -> Result<u32> {
        self.push(ScopeKind::Group {
            opacity,
            blend,
            isolation,
        })
    }

    pub(crate) fn pop(&mut self) -> Result<()> {
        crate::operation::check()?;
        self.stack
            .pop()
            .map(|_| ())
            .ok_or_else(|| Error::Render("scope table pop without an open scope".into()))
    }

    /// Build a linear scope chain from a slice of balanced opening `DrawOp`s (`Begin*`).
    pub(crate) fn from_open_ops(ops: &[DrawOp]) -> Result<(Arc<[ScopeNode]>, Option<u32>)> {
        if ops.is_empty() {
            return Ok((Arc::from([]), None));
        }
        let mut table = Self::default();
        for (index, op) in ops.iter().enumerate() {
            if index.is_multiple_of(128) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            match op {
                DrawOp::BeginRectClip(r) => {
                    table.push_rect_clip(*r)?;
                }
                DrawOp::BeginPathClip { contour, fill_rule } => {
                    table.push_path_clip(contour, *fill_rule)?;
                }
                DrawOp::BeginGroup {
                    opacity,
                    blend,
                    isolation,
                } => {
                    table.push_group(*opacity, *blend, *isolation)?;
                }
                _ => {}
            }
        }
        let top = table.current();
        Ok((table.into_arc(), top))
    }

    pub(crate) fn into_arc(self) -> Arc<[ScopeNode]> {
        self.nodes.into()
    }
}

/// Compact per-point / per-shape identity metadata shared across `Backend::draw_scatter_tagged`,
/// `ScatterPayload`, `PreparedShape`, and `MemberSpanRecorder`.
#[derive(Debug, Clone, Default)]
pub(crate) struct ScatterPointMeta {
    pub(crate) row_slot: Option<usize>,
    pub(crate) row_id: Option<usize>,
    pub(crate) group_key: Option<GroupKey>,
    pub(crate) member_key: Option<MemberKey>,
    /// Transient original numeric data coordinate for `render_for_picking()`; never stored in `Output`.
    pub(crate) data_pos: Option<(f64, f64)>,
}

impl ScatterPointMeta {
    pub(crate) fn paired(
        source: &crate::builder::PlotDescription,
        x: &crate::NumericValues,
        y: &crate::NumericValues,
        slot: usize,
    ) -> Self {
        let id = source.source_row_map().and_then(|ids| ids.get(slot));
        Self::row(slot, id)
            .with_group(crate::elements::ops::primary_row_group_key(source, slot))
            .with_data_pos(x.get(slot).flatten().zip(y.get(slot).flatten()))
    }

    #[must_use]
    pub(crate) const fn row(row_slot: usize, row_id: Option<usize>) -> Self {
        Self {
            row_slot: Some(row_slot),
            row_id,
            group_key: None,
            member_key: None,
            data_pos: None,
        }
    }

    #[must_use]
    pub(crate) fn group(group_key: GroupKey) -> Self {
        Self {
            row_slot: None,
            row_id: None,
            group_key: Some(group_key),
            member_key: None,
            data_pos: None,
        }
    }

    #[must_use]
    pub(crate) fn with_group(mut self, group_key: Option<GroupKey>) -> Self {
        self.group_key = group_key;
        self
    }

    #[must_use]
    pub(crate) fn with_member(mut self, member_key: Option<MemberKey>) -> Self {
        self.member_key = member_key;
        self
    }

    #[must_use]
    pub(crate) const fn with_data_pos(mut self, data_pos: Option<(f64, f64)>) -> Self {
        self.data_pos = data_pos;
        self
    }

    #[must_use]
    pub(crate) const fn is_empty(&self) -> bool {
        self.row_slot.is_none()
            && self.row_id.is_none()
            && self.group_key.is_none()
            && self.member_key.is_none()
    }
}

/// Interner mapping repeated `GroupKey` / `MemberKey` values to compact `u32` palette indices.
#[derive(Debug, Clone)]
pub(crate) struct PaletteInterner<K: Eq + Hash + Clone> {
    map: HashMap<K, u32>,
    items: Vec<K>,
}

impl<K: Eq + Hash + Clone> Default for PaletteInterner<K> {
    fn default() -> Self {
        Self {
            map: HashMap::new(),
            items: Vec::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> PaletteInterner<K> {
    pub(crate) fn intern(&mut self, key: &K) -> Result<u32> {
        if let Some(&id) = self.map.get(key) {
            return Ok(id);
        }
        let id = u32::try_from(self.items.len())
            .map_err(|_| Error::Render("drawn member key palette exceeded u32 capacity".into()))?;
        if id == u32::MAX {
            return Err(Error::Render(
                "drawn member key palette exceeded sentinel capacity".into(),
            ));
        }
        self.items
            .try_reserve(1)
            .map_err(|_| Error::Render("unable to allocate drawn member key palette".into()))?;
        self.map
            .try_reserve(1)
            .map_err(|_| Error::Render("unable to allocate drawn member key index".into()))?;
        let cloned = key.clone();
        self.items.push(cloned.clone());
        self.map.insert(cloned, id);
        Ok(id)
    }

    pub(crate) fn into_arc(self) -> Arc<[K]> {
        self.items.into()
    }
}

/// One tagged sub-range in a `TaggedDrawOps` buffer (used by styled/edited `Scatter`).
#[derive(Debug, Clone)]
pub(crate) struct TaggedOpSpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) meta: ScatterPointMeta,
}

/// Pass-major vector ops paired with exact one-pass per-member op ranges.
#[derive(Debug, Clone, Default)]
pub(crate) struct TaggedDrawOps {
    pub(crate) ops: Vec<DrawOp>,
    pub(crate) spans: Vec<TaggedOpSpan>,
}

/// One compact member span indexing into an [`IndexedDrawnOps::ops`] arena.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MemberSpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) row_slot: Option<u32>,
    pub(crate) row_id: Option<usize>,
    pub(crate) group_id: Option<u32>,
    pub(crate) member_id: Option<u32>,
}

/// Hidden text may never reach font admission. Keep its effective size and
/// both original keys together so it still counts as exactly one occurrence.
#[derive(Debug, Clone)]
pub(crate) enum HiddenMember {
    Selection(ElementSelection),
    Text {
        group: Option<GroupKey>,
        slot: Option<usize>,
        id: Option<usize>,
        member: Option<MemberKey>,
        size: f64,
    },
}

impl HiddenMember {
    pub(crate) fn matches(&self, selection: &ElementSelection) -> bool {
        match self {
            Self::Selection(key) => key == selection,
            Self::Text {
                slot,
                id,
                member,
                group,
                ..
            } => match selection {
                ElementSelection::RowSlot(n) => slot == &Some(*n),
                ElementSelection::RowId(n) => id == &Some(*n),
                ElementSelection::Member(m) => member.as_ref() == Some(m),
                ElementSelection::Group(g) => group.as_ref() == Some(g),
            },
        }
    }
}

/// One-pass recorder accumulating [`MemberSpan`]s and interned group/member palettes.
#[derive(Debug, Default)]
pub(crate) struct MemberSpanRecorder {
    spans: Vec<MemberSpan>,
    groups: PaletteInterner<GroupKey>,
    members: PaletteInterner<MemberKey>,
    pub(crate) hidden_members: Vec<HiddenMember>,
}

impl MemberSpanRecorder {
    pub(crate) fn push_range(
        &mut self,
        start: usize,
        end: usize,
        meta: &ScatterPointMeta,
    ) -> Result<()> {
        if end <= start || meta.is_empty() {
            return Ok(());
        }
        let s32 = u32::try_from(start)
            .map_err(|_| Error::Render("drawn operation arena exceeded u32 capacity".into()))?;
        let e32 = u32::try_from(end)
            .map_err(|_| Error::Render("drawn operation arena exceeded u32 capacity".into()))?;
        let row_slot = meta
            .row_slot
            .map(|r| {
                u32::try_from(r)
                    .map_err(|_| Error::Render("row slot exceeded u32 index capacity".into()))
            })
            .transpose()?;
        let group_id = meta
            .group_key
            .as_ref()
            .map(|g| self.groups.intern(g))
            .transpose()?;
        let member_id = meta
            .member_key
            .as_ref()
            .map(|m| self.members.intern(m))
            .transpose()?;
        // Coalesce contiguous spans with identical identity metadata to keep memory tight.
        if let Some(last) = self.spans.last_mut() {
            if last.end == s32
                && last.row_slot == row_slot
                && last.row_id == meta.row_id
                && last.group_id == group_id
                && last.member_id == member_id
            {
                last.end = e32;
                return Ok(());
            }
        }
        self.spans
            .try_reserve(1)
            .map_err(|_| Error::Render("unable to allocate drawn member span index".into()))?;
        self.spans.push(MemberSpan {
            start: s32,
            end: e32,
            row_slot,
            row_id: meta.row_id,
            group_id,
            member_id,
        });
        Ok(())
    }

    pub(crate) fn record_hidden_row(&mut self, row_slot: usize, row_id: Option<usize>) {
        self.hidden_members
            .push(HiddenMember::Selection(ElementSelection::RowSlot(row_slot)));
        if let Some(id) = row_id {
            self.hidden_members
                .push(HiddenMember::Selection(ElementSelection::RowId(id)));
        }
    }

    pub(crate) fn spans(&self) -> &[MemberSpan] {
        &self.spans
    }

    pub(crate) fn group_key(&self, id: u32) -> Option<&GroupKey> {
        self.groups.items.get(id as usize)
    }

    pub(crate) fn into_parts(self) -> MemberSpanParts {
        let hidden = (!self.hidden_members.is_empty()).then(|| self.hidden_members.into());
        (
            self.spans.into_boxed_slice(),
            self.groups.into_arc(),
            self.members.into_arc(),
            hidden,
        )
    }
}

pub(crate) type MemberSpanParts = (
    Box<[MemberSpan]>,
    Arc<[GroupKey]>,
    Arc<[MemberKey]>,
    Option<Arc<[HiddenMember]>>,
);

/// Original row identifiers occupy the full usize range. Keep the usual
/// all-present batch at one word per point, including usize::MAX.
#[derive(Debug, Clone)]
pub(crate) enum ScatterRows {
    Dense(Box<[usize]>),
    Mixed(Box<[Option<usize>]>),
}

impl ScatterRows {
    fn capture(meta: &[ScatterPointMeta]) -> Result<Option<Self>> {
        use crate::data::source::collect_source;
        if !meta.iter().any(|m| m.row_id.is_some()) {
            return Ok(None);
        }
        let rows = if meta.iter().all(|m| m.row_id.is_some()) {
            let ids = collect_source(meta.iter().map(|m| Ok(m.row_id.expect("dense row ids"))))?;
            Self::Dense(ids.into_boxed_slice())
        } else {
            let ids = collect_source(meta.iter().map(|m| Ok(m.row_id)))?;
            Self::Mixed(ids.into_boxed_slice())
        };
        Ok(Some(rows))
    }

    fn at(&self, index: usize) -> Option<usize> {
        match self {
            Self::Dense(ids) => Some(ids[index]),
            Self::Mixed(ids) => ids[index],
        }
    }

    fn present(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let n = match self {
            Self::Dense(ids) => ids.len(),
            Self::Mixed(ids) => ids.len(),
        };
        (0..n).filter_map(|i| Some((i, self.at(i)?)))
    }
}

/// Compact already-projected scatter batch retaining pixel centers and compact index arrays
/// without allocating `Path2D` or `FrozenPath` during ordinary `Output` renders.
#[derive(Debug, Clone)]
pub(crate) struct CompactScatterBatch {
    /// Insertion boundary in the shared operation arena. A supplemental
    /// marker batch must replay before its own observation labels.
    pub(crate) before_op: usize,
    pub(crate) scope: Option<u32>,
    pub(crate) style: PointStyle,
    pub(crate) points: Arc<[Point2D]>,
    /// `u32::MAX` denotes absent `row_slot`.
    pub(crate) row_slots: Option<Box<[u32]>>,
    pub(crate) row_ids: Option<ScatterRows>,
    /// `u32::MAX` denotes absent `group_key` (indexes into `group_palette`).
    pub(crate) group_ids: Option<Box<[u32]>>,
    /// `u32::MAX` denotes absent `member_key` (indexes into `member_palette`).
    pub(crate) member_ids: Option<Box<[u32]>>,
}

impl CompactScatterBatch {
    fn member(&self, index: usize) -> Option<MemberSpan> {
        let read = |ids: &Option<Box<[u32]>>| {
            ids.as_ref()
                .map(|ids| ids[index])
                .filter(|&id| id != u32::MAX)
        };
        let row_slot = read(&self.row_slots);
        let row_id = self.row_ids.as_ref().and_then(|ids| ids.at(index));
        let group_id = read(&self.group_ids);
        let member_id = read(&self.member_ids);
        (row_slot.is_some() || row_id.is_some() || group_id.is_some() || member_id.is_some())
            .then_some(MemberSpan {
                start: 0,
                end: 0,
                row_slot,
                row_id,
                group_id,
                member_id,
            })
    }

    pub(crate) fn try_from_tagged(
        scope: Option<u32>,
        style: PointStyle,
        points: &[Point2D],
        meta: &[ScatterPointMeta],
        original_slots: Option<&[usize]>,
        groups: &mut PaletteInterner<GroupKey>,
        members: &mut PaletteInterner<MemberKey>,
    ) -> Result<Self> {
        let n = points.len();
        let mut pts = Vec::new();
        pts.try_reserve_exact(n)
            .map_err(|_| Error::Render("unable to allocate compact scatter point buffer".into()))?;
        pts.extend_from_slice(points);

        let aligned = meta.len() == n;
        let has_slots = aligned && meta.iter().any(|m| m.row_slot.is_some());
        let has_groups = aligned && meta.iter().any(|m| m.group_key.is_some());
        let has_members = aligned && meta.iter().any(|m| m.member_key.is_some());

        let row_slots = if has_slots {
            let mut v = Vec::new();
            v.try_reserve_exact(n)
                .map_err(|_| Error::Render("unable to allocate scatter row_slot index".into()))?;
            for (idx, m) in meta.iter().enumerate() {
                if idx % 4096 == 0 {
                    crate::operation::checkpoint()?;
                }
                let slot = match m.row_slot {
                    Some(s) => {
                        let s = original_slots.map_or(s, |slots| slots[s]);
                        let s32 = u32::try_from(s).map_err(|_| {
                            Error::Render("scatter row_slot exceeded u32 capacity".into())
                        })?;
                        if s32 == u32::MAX {
                            return Err(Error::Render(
                                "scatter row_slot exceeded sentinel capacity".into(),
                            ));
                        }
                        s32
                    }
                    None => u32::MAX,
                };
                v.push(slot);
            }
            Some(v.into_boxed_slice())
        } else {
            None
        };

        let row_ids = if aligned {
            ScatterRows::capture(meta)?
        } else {
            None
        };

        let group_ids = if has_groups {
            let mut v = Vec::new();
            v.try_reserve_exact(n)
                .map_err(|_| Error::Render("unable to allocate scatter group index".into()))?;
            for (idx, m) in meta.iter().enumerate() {
                if idx % 4096 == 0 {
                    crate::operation::checkpoint()?;
                }
                let gid = match &m.group_key {
                    Some(g) => groups.intern(g)?,
                    None => u32::MAX,
                };
                v.push(gid);
            }
            Some(v.into_boxed_slice())
        } else {
            None
        };

        let member_ids = if has_members {
            let mut v = Vec::new();
            v.try_reserve_exact(n)
                .map_err(|_| Error::Render("unable to allocate scatter member index".into()))?;
            for (idx, m) in meta.iter().enumerate() {
                if idx % 4096 == 0 {
                    crate::operation::checkpoint()?;
                }
                let mid = match &m.member_key {
                    Some(k) => members.intern(k)?,
                    None => u32::MAX,
                };
                v.push(mid);
            }
            Some(v.into_boxed_slice())
        } else {
            None
        };

        Ok(Self {
            before_op: usize::MAX,
            scope,
            style,
            points: pts.into(),
            row_slots,
            row_ids,
            group_ids,
            member_ids,
        })
    }

    pub(crate) fn from_untagged(
        scope: Option<u32>,
        style: PointStyle,
        points: &[Point2D],
    ) -> Result<Self> {
        let mut pts = Vec::new();
        pts.try_reserve_exact(points.len())
            .map_err(|_| Error::Render("unable to allocate compact scatter point buffer".into()))?;
        pts.extend_from_slice(points);
        Ok(Self {
            before_op: usize::MAX,
            scope,
            style,
            points: pts.into(),
            row_slots: None,
            row_ids: None,
            group_ids: None,
            member_ids: None,
        })
    }
}

/// Lazily indexed entry in `row_id_index`: `(is_scatter, container_index, point_index)`.
type RowIdHit = (bool, u32, u32);

/// Shared immutable arena backing declaration and sub-member lazy `DrawnElement` extraction.
pub(crate) struct IndexedDrawnOps {
    pub(crate) scopes: Arc<[ScopeNode]>,
    /// Optional single ancestor clip/group scope wrapping all emitted `ops` (authored elements).
    pub(crate) ancestor_scope: Option<u32>,
    pub(crate) ops: Arc<[DrawOp]>,
    /// Parallel per-op scope chain heads when `ops` are flat leaves (`PrimaryOverrideBackend`).
    pub(crate) op_scopes: Arc<[Option<u32>]>,
    /// Sorted op ranges belonging to the full declaration.
    pub(crate) op_ranges: Box<[Range<u32>]>,
    /// Compact scatter batches belonging to the declaration (expanded only on demand).
    pub(crate) scatter_batches: Box<[CompactScatterBatch]>,
    /// Compact one-pass member spans indexing into `ops` (in exact emit / pass-major order).
    pub(crate) member_spans: Box<[MemberSpan]>,
    pub(crate) group_palette: Arc<[GroupKey]>,
    pub(crate) member_palette: Arc<[MemberKey]>,
    pub(crate) root_height: f64,
    /// Built strictly on demand only if `extract_member(RowId(_))` is called on a large dataset.
    row_id_index: OnceLock<HashMap<usize, Box<[RowIdHit]>>>,
}

impl fmt::Debug for IndexedDrawnOps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IndexedDrawnOps")
            .field("op_ranges", &self.op_ranges.len())
            .field("scatter_batches", &self.scatter_batches.len())
            .field("member_spans", &self.member_spans.len())
            .field("root_height", &self.root_height)
            .finish_non_exhaustive()
    }
}

impl IndexedDrawnOps {
    #[expect(
        clippy::too_many_arguments,
        reason = "constructs immutable indexed capture arena from prepared arena slices"
    )]
    pub(crate) fn new(
        scopes: Arc<[ScopeNode]>,
        ancestor_scope: Option<u32>,
        ops: Arc<[DrawOp]>,
        op_scopes: Arc<[Option<u32>]>,
        op_ranges: Box<[Range<u32>]>,
        scatter_batches: Box<[CompactScatterBatch]>,
        member_spans: Box<[MemberSpan]>,
        group_palette: Arc<[GroupKey]>,
        member_palette: Arc<[MemberKey]>,
        root_height: f64,
    ) -> Self {
        Self {
            scopes,
            ancestor_scope,
            ops,
            op_scopes,
            op_ranges,
            scatter_batches,
            member_spans,
            group_palette,
            member_palette,
            root_height,
            row_id_index: OnceLock::new(),
        }
    }

    pub(crate) fn is_unpopulated(&self) -> bool {
        self.op_ranges.iter().all(|r| r.start >= r.end)
            && self.scatter_batches.iter().all(|b| b.points.is_empty())
    }

    fn total_member_items(&self) -> usize {
        let scatter_pts: usize = self.scatter_batches.iter().map(|b| b.points.len()).sum();
        self.member_spans.len().saturating_add(scatter_pts)
    }

    fn get_or_build_row_id_index(&self) -> &HashMap<usize, Box<[RowIdHit]>> {
        self.row_id_index.get_or_init(|| {
            let mut acc: HashMap<usize, Vec<RowIdHit>> = HashMap::new();
            for (s_idx, span) in self.member_spans.iter().enumerate() {
                if let (Some(id), Ok(si)) = (span.row_id, u32::try_from(s_idx)) {
                    acc.entry(id).or_default().push((false, si, 0));
                }
            }
            for (b_idx, batch) in self.scatter_batches.iter().enumerate() {
                if let (Some(ids), Ok(bi)) = (&batch.row_ids, u32::try_from(b_idx)) {
                    for (p_idx, id) in ids.present() {
                        if let Ok(pi) = u32::try_from(p_idx) {
                            acc.entry(id).or_default().push((true, bi, pi));
                        }
                    }
                }
            }
            acc.into_iter()
                .map(|(k, mut v)| {
                    // An indexed lookup must interleave batches and ordinary
                    // operations exactly as a scan of the same row would.
                    if v.len() > 1
                        && !self.scatter_batches.is_empty()
                        && !self.member_spans.is_empty()
                    {
                        v.sort_unstable_by_key(|&(scatter, container, point)| {
                            let i = container as usize;
                            if scatter {
                                (self.scatter_batches[i].before_op, false, i, point)
                            } else {
                                (self.member_spans[i].start as usize, true, i, point)
                            }
                        });
                    }
                    (k, v.into_boxed_slice())
                })
                .collect()
        })
    }

    /// Materialize scopes and member ranges together. Never attribute an
    /// untagged operation using a neighbouring entry's palette or op order.
    pub(crate) fn materialize_all(&self) -> Result<FragmentStream> {
        let mut emitter = ScopedOpEmitter::new(&self.scopes);
        let mut batches = self.scatter_batches.iter().peekable();
        let mut spans = self.member_spans.iter().peekable();
        let push_batch =
            |emitter: &mut ScopedOpEmitter<'_>, batch: &CompactScatterBatch| -> Result<()> {
                let outline = scatter_outline_stroke(&batch.style);
                for (index, &pt) in batch.points.iter().enumerate() {
                    crate::operation::check()?;
                    if let Some(op) = scatter_point_to_draw_op_cached(
                        pt,
                        &batch.style,
                        f64::from(batch.style.radius),
                        outline.as_ref(),
                        self.root_height,
                    ) {
                        emitter.push(batch.scope, op, batch.member(index))?;
                    }
                }
                Ok(())
            };
        for range in &self.op_ranges {
            let end = (range.end as usize).min(self.ops.len());
            for idx in range.start as usize..end {
                crate::operation::check()?;
                while let Some(batch) = batches.next_if(|b| b.before_op <= idx) {
                    push_batch(&mut emitter, batch)?;
                }
                while spans.next_if(|span| span.end as usize <= idx).is_some() {}
                let span = spans
                    .peek()
                    .filter(|s| s.start as usize <= idx)
                    .map(|s| **s);
                let scope = self
                    .op_scopes
                    .get(idx)
                    .copied()
                    .unwrap_or(self.ancestor_scope);
                emitter.push(scope, self.ops[idx].clone(), span)?;
            }
        }
        for batch in batches {
            push_batch(&mut emitter, batch)?;
        }
        Ok(emitter.finish())
    }

    /// True if at least one emitted op or scatter point belongs to `selection`.
    pub(crate) fn has_member(&self, selection: &ElementSelection) -> bool {
        match selection {
            ElementSelection::RowId(target) => {
                if self.total_member_items() > 1024 {
                    return self.get_or_build_row_id_index().contains_key(target);
                }
                if self.member_spans.iter().any(|s| s.row_id == Some(*target)) {
                    return true;
                }
                self.scatter_batches.iter().any(|b| {
                    b.row_ids
                        .as_ref()
                        .is_some_and(|ids| ids.present().any(|(_, id)| id == *target))
                })
            }
            ElementSelection::RowSlot(target) => {
                let Ok(t32) = u32::try_from(*target) else {
                    return false;
                };
                if t32 == u32::MAX {
                    return false;
                }
                if self.member_spans.iter().any(|s| s.row_slot == Some(t32)) {
                    return true;
                }
                self.scatter_batches.iter().any(|b| {
                    b.row_slots
                        .as_ref()
                        .is_some_and(|slots| slots.contains(&t32))
                })
            }
            ElementSelection::Group(target) => {
                let Some(gid) = self
                    .group_palette
                    .iter()
                    .position(|g| g == target)
                    .and_then(|p| u32::try_from(p).ok())
                else {
                    return false;
                };
                if self.member_spans.iter().any(|s| s.group_id == Some(gid)) {
                    return true;
                }
                self.scatter_batches
                    .iter()
                    .any(|b| b.group_ids.as_ref().is_some_and(|ids| ids.contains(&gid)))
            }
            ElementSelection::Member(target) => {
                let Some(mid) = self
                    .member_palette
                    .iter()
                    .position(|m| m == target)
                    .and_then(|p| u32::try_from(p).ok())
                else {
                    return false;
                };
                if self.member_spans.iter().any(|s| s.member_id == Some(mid)) {
                    return true;
                }
                self.scatter_batches
                    .iter()
                    .any(|b| b.member_ids.as_ref().is_some_and(|ids| ids.contains(&mid)))
            }
        }
    }

    /// The same emitter records selected member identities in the final
    /// balanced stream. Preserve indexed row lookup for large captures.
    pub(crate) fn extract_member(&self, selection: &ElementSelection) -> Result<FragmentStream> {
        let mut emitter = ScopedOpEmitter::new(&self.scopes);
        let push_span = |emitter: &mut ScopedOpEmitter<'_>, span: &MemberSpan| -> Result<()> {
            for idx in span.start as usize..(span.end as usize).min(self.ops.len()) {
                crate::operation::check()?;
                let scope = self
                    .op_scopes
                    .get(idx)
                    .copied()
                    .unwrap_or(self.ancestor_scope);
                emitter.push(scope, self.ops[idx].clone(), Some(*span))?;
            }
            Ok(())
        };
        if let ElementSelection::RowId(target) = selection {
            if self.total_member_items() > 1024 {
                if let Some(hits) = self.get_or_build_row_id_index().get(target) {
                    for &(scatter, container, point) in hits {
                        crate::operation::check()?;
                        if scatter {
                            let batch = &self.scatter_batches[container as usize];
                            let i = point as usize;
                            if let Some(op) = scatter_point_to_draw_op(
                                batch.points[i],
                                &batch.style,
                                self.root_height,
                            ) {
                                emitter.push(batch.scope, op, batch.member(i))?;
                            }
                        } else {
                            push_span(&mut emitter, &self.member_spans[container as usize])?;
                        }
                    }
                }
                return Ok(emitter.finish());
            }
        }
        let matches = |span: &MemberSpan| match selection {
            ElementSelection::RowId(id) => span.row_id == Some(*id),
            ElementSelection::RowSlot(slot) => span.row_slot.is_some_and(|i| i as usize == *slot),
            ElementSelection::Member(key) => span
                .member_id
                .is_some_and(|id| self.member_palette.get(id as usize) == Some(key)),
            ElementSelection::Group(key) => span
                .group_id
                .is_some_and(|id| self.group_palette.get(id as usize) == Some(key)),
        };
        let mut spans = self.member_spans.iter().filter(|s| matches(s)).peekable();
        for batch in &self.scatter_batches {
            while let Some(span) = spans.next_if(|s| (s.start as usize) < batch.before_op) {
                push_span(&mut emitter, span)?;
            }
            let mut outline = None;
            for (i, &pt) in batch.points.iter().enumerate() {
                crate::operation::check()?;
                let Some(member) = batch.member(i).filter(matches) else {
                    continue;
                };
                let outline = outline.get_or_insert_with(|| scatter_outline_stroke(&batch.style));
                if let Some(op) = scatter_point_to_draw_op_cached(
                    pt,
                    &batch.style,
                    f64::from(batch.style.radius),
                    outline.as_ref(),
                    self.root_height,
                ) {
                    emitter.push(batch.scope, op, Some(member))?;
                }
            }
        }
        for span in spans {
            push_span(&mut emitter, span)?;
        }
        Ok(emitter.finish())
    }
}

fn scope_chain(scopes: &[ScopeNode], head: Option<u32>, out: &mut Vec<u32>) {
    out.clear();
    let mut cur = head;
    let mut guard = 0_usize;
    while let Some(id) = cur {
        let Some(node) = scopes.get(id as usize) else {
            break;
        };
        out.push(id);
        cur = node.parent;
        guard += 1;
        if guard > scopes.len() {
            break;
        }
    }
    out.reverse();
}

fn push_scope_open(out: &mut Vec<DrawOp>, kind: &ScopeKind) {
    match kind {
        ScopeKind::RectClip(r) => out.push(DrawOp::BeginRectClip(*r)),
        ScopeKind::PathClip { contour, fill_rule } => out.push(DrawOp::BeginPathClip {
            contour: contour.clone(),
            fill_rule: *fill_rule,
        }),
        ScopeKind::Group {
            opacity,
            blend,
            isolation,
        } => out.push(DrawOp::BeginGroup {
            opacity: *opacity,
            blend: *blend,
            isolation: *isolation,
        }),
    }
}

fn push_scope_close(out: &mut Vec<DrawOp>, kind: &ScopeKind) {
    match kind {
        ScopeKind::RectClip(_) | ScopeKind::PathClip { .. } => out.push(DrawOp::EndClip),
        ScopeKind::Group { .. } => out.push(DrawOp::EndGroup),
    }
}

/// Only explicit fragment extraction expands compact scatter batches.
#[derive(Default)]
pub(crate) struct FragmentStream {
    pub(crate) ops: Vec<DrawOp>,
    pub(crate) members: Vec<MemberSpan>,
}

/// Coalescing emitter that keeps adjacent ops sharing an ancestor scope inside a single `Begin*`/`End*`.
struct ScopedOpEmitter<'a> {
    scopes: &'a [ScopeNode],
    active: Vec<u32>,
    scratch: Vec<u32>,
    current_head: Option<u32>,
    out: Vec<DrawOp>,
    members: Vec<MemberSpan>,
}

impl<'a> ScopedOpEmitter<'a> {
    fn new(scopes: &'a [ScopeNode]) -> Self {
        Self {
            scopes,
            active: Vec::new(),
            scratch: Vec::new(),
            current_head: None,
            out: Vec::new(),
            members: Vec::new(),
        }
    }

    fn ensure_scope(&mut self, head: Option<u32>) {
        if head == self.current_head {
            return;
        }
        scope_chain(self.scopes, head, &mut self.scratch);
        let lcp = self
            .active
            .iter()
            .zip(self.scratch.iter())
            .take_while(|(a, b)| a == b)
            .count();
        for &id in self.active[lcp..].iter().rev() {
            push_scope_close(&mut self.out, &self.scopes[id as usize].kind);
        }
        for &id in &self.scratch[lcp..] {
            push_scope_open(&mut self.out, &self.scopes[id as usize].kind);
        }
        self.active.clear();
        self.active.extend_from_slice(&self.scratch);
        self.current_head = head;
    }

    fn push(&mut self, scope: Option<u32>, op: DrawOp, member: Option<MemberSpan>) -> Result<()> {
        self.ensure_scope(scope);
        crate::layout::fit::reserve_growth(&mut self.out, 1, "fragment operations")?;
        self.out.push(op);
        if let Some(mut span) = member {
            span.end = u32::try_from(self.out.len())
                .map_err(|_| Error::Render("fragment member span overflow".into()))?;
            span.start = span.end - 1;
            if let Some(last) = self.members.last_mut() {
                if last.end == span.start
                    && last.row_id == span.row_id
                    && last.row_slot == span.row_slot
                    && last.group_id == span.group_id
                    && last.member_id == span.member_id
                {
                    last.end = span.end;
                    return Ok(());
                }
            }
            crate::layout::fit::reserve_growth(&mut self.members, 1, "fragment members")?;
            self.members.push(span);
        }
        Ok(())
    }

    fn finish(mut self) -> FragmentStream {
        for &id in self.active.iter().rev() {
            push_scope_close(&mut self.out, &self.scopes[id as usize].kind);
        }
        FragmentStream {
            ops: self.out,
            members: self.members,
        }
    }
}

pub(crate) fn scatter_outline_stroke(style: &PointStyle) -> Option<CanonicalSvgStroke> {
    style.outline.as_ref().and_then(|o| {
        let w = o.width_for_radius(style.radius).ok()?.value();
        (w > 0.0).then_some(CanonicalSvgStroke {
            paint: CanonicalSvgPaint::Solid(o.color),
            width: w,
            dasharray: None,
            dashoffset: 0.0,
            gap_paint: None,
            cap: LineCap::Round,
            join: LineJoin::Round,
            miter_limit: 4.0,
        })
    })
}

fn scatter_point_to_draw_op_cached(
    pt: Point2D,
    style: &PointStyle,
    radius_f: f64,
    outline: Option<&CanonicalSvgStroke>,
    root_height: f64,
) -> Option<DrawOp> {
    let cx = pt.x;
    let cy = root_height - pt.y;
    let marker =
        crate::elements::primary_emit::build_marker_css(&style.shape, cx, cy, radius_f, None)
            .ok()?;
    Some(DrawOp::Path(CanonicalVectorPath {
        contour: crate::render::vector::FrozenPath::marker(marker),
        fill: Some(CanonicalSvgPaint::Solid(style.color)),
        fill_rule: FillRule::NonZero,
        stroke: outline.cloned(),
    }))
}

pub(crate) fn scatter_point_to_draw_op(
    pt: Point2D,
    style: &PointStyle,
    root_height: f64,
) -> Option<DrawOp> {
    let outline = scatter_outline_stroke(style);
    scatter_point_to_draw_op_cached(
        pt,
        style,
        f64::from(style.radius),
        outline.as_ref(),
        root_height,
    )
}

/// Structural canonical equality for [`DrawOp`] (replaces `format!("{a:?}") == format!("{b:?}")`).
pub(crate) fn draw_op_eq(a: &DrawOp, b: &DrawOp) -> bool {
    match (a, b) {
        (DrawOp::BeginRectClip(r1), DrawOp::BeginRectClip(r2)) => {
            canon_bits(r1.x0) == canon_bits(r2.x0)
                && canon_bits(r1.x1) == canon_bits(r2.x1)
                && canon_bits(r1.y0) == canon_bits(r2.y0)
                && canon_bits(r1.y1) == canon_bits(r2.y1)
        }
        (
            DrawOp::BeginPathClip {
                contour: d1,
                fill_rule: f1,
            },
            DrawOp::BeginPathClip {
                contour: d2,
                fill_rule: f2,
            },
        ) => d1 == d2 && f1 == f2,
        (DrawOp::EndClip, DrawOp::EndClip)
        | (DrawOp::EndGroup, DrawOp::EndGroup)
        | (DrawOp::EndPickOwner, DrawOp::EndPickOwner) => true,
        (DrawOp::Declaration(a), DrawOp::Declaration(b)) => a == b,
        (DrawOp::BeginPickOwner(a), DrawOp::BeginPickOwner(b)) => a == b,
        (
            DrawOp::BeginGroup {
                opacity: o1,
                blend: b1,
                isolation: i1,
            },
            DrawOp::BeginGroup {
                opacity: o2,
                blend: b2,
                isolation: i2,
            },
        ) => canon_bits(*o1) == canon_bits(*o2) && b1 == b2 && i1 == i2,
        (DrawOp::Path(p1), DrawOp::Path(p2)) => vector_path_eq(p1, p2),
        (DrawOp::Image(i1), DrawOp::Image(i2)) => inline_image_eq(i1, i2),
        (DrawOp::Frozen(a), DrawOp::Frozen(b)) => Arc::ptr_eq(a, b),
        (DrawOp::Text { placed: t1, .. }, DrawOp::Text { placed: t2, .. }) => {
            t1.plan == t2.plan
                && canon_bits(t1.placement.position.x) == canon_bits(t2.placement.position.x)
                && canon_bits(t1.placement.position.y) == canon_bits(t2.placement.position.y)
                && t1.placement.anchor == t2.placement.anchor
                && t1.placement.origin == t2.placement.origin
                && t1.placement.reverse_lines == t2.placement.reverse_lines
                && canon_bits(t1.placement.rotation) == canon_bits(t2.placement.rotation)
        }
        _ => false,
    }
}

fn vector_path_eq(a: &CanonicalVectorPath, b: &CanonicalVectorPath) -> bool {
    a.contour == b.contour
        && a.fill_rule == b.fill_rule
        && match (&a.fill, &b.fill) {
            (None, None) => true,
            (Some(x), Some(y)) => paint_eq(x, y),
            _ => false,
        }
        && match (&a.stroke, &b.stroke) {
            (None, None) => true,
            (Some(x), Some(y)) => stroke_eq(x, y),
            _ => false,
        }
}

fn stroke_eq(a: &CanonicalSvgStroke, b: &CanonicalSvgStroke) -> bool {
    paint_eq(&a.paint, &b.paint)
        && canon_bits(a.width) == canon_bits(b.width)
        && a.dasharray == b.dasharray
        && canon_bits(a.dashoffset) == canon_bits(b.dashoffset)
        && a.cap == b.cap
        && a.join == b.join
        && canon_bits(a.miter_limit) == canon_bits(b.miter_limit)
        && match (&a.gap_paint, &b.gap_paint) {
            (None, None) => true,
            (Some(x), Some(y)) => paint_eq(x, y),
            _ => false,
        }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustively compares all CanonicalSvgPaint variants structurally without Debug formatting"
)]
fn paint_eq(a: &CanonicalSvgPaint, b: &CanonicalSvgPaint) -> bool {
    match (a, b) {
        (CanonicalSvgPaint::Solid(c1), CanonicalSvgPaint::Solid(c2)) => c1 == c2,
        (
            CanonicalSvgPaint::Linear {
                x1: a1,
                y1: a2,
                x2: a3,
                y2: a4,
                user_space: u1,
                spread: s1,
                stops: st1,
                transform: t1,
            },
            CanonicalSvgPaint::Linear {
                x1: b1,
                y1: b2,
                x2: b3,
                y2: b4,
                user_space: u2,
                spread: s2,
                stops: st2,
                transform: t2,
            },
        ) => {
            canon_bits(*a1) == canon_bits(*b1)
                && canon_bits(*a2) == canon_bits(*b2)
                && canon_bits(*a3) == canon_bits(*b3)
                && canon_bits(*a4) == canon_bits(*b4)
                && u1 == u2
                && s1 == s2
                && st1 == st2
                && t1 == t2
        }
        (
            CanonicalSvgPaint::Radial {
                cx: a1,
                cy: a2,
                r: a3,
                fx: a4,
                fy: a5,
                user_space: u1,
                spread: s1,
                stops: st1,
                transform: t1,
            },
            CanonicalSvgPaint::Radial {
                cx: b1,
                cy: b2,
                r: b3,
                fx: b4,
                fy: b5,
                user_space: u2,
                spread: s2,
                stops: st2,
                transform: t2,
            },
        ) => {
            canon_bits(*a1) == canon_bits(*b1)
                && canon_bits(*a2) == canon_bits(*b2)
                && canon_bits(*a3) == canon_bits(*b3)
                && a4.map(canon_bits) == b4.map(canon_bits)
                && a5.map(canon_bits) == b5.map(canon_bits)
                && u1 == u2
                && s1 == s2
                && st1 == st2
                && t1 == t2
        }
        (
            CanonicalSvgPaint::Hatch {
                angle: a1,
                spacing: a2,
                width: a3,
                color: c1,
                background: bg1,
                origin: o1,
                transform: t1,
            },
            CanonicalSvgPaint::Hatch {
                angle: b1,
                spacing: b2,
                width: b3,
                color: c2,
                background: bg2,
                origin: o2,
                transform: t2,
            },
        ) => {
            canon_bits(*a1) == canon_bits(*b1)
                && canon_bits(*a2) == canon_bits(*b2)
                && canon_bits(*a3) == canon_bits(*b3)
                && c1 == c2
                && bg1 == bg2
                && canon_bits(o1.0) == canon_bits(o2.0)
                && canon_bits(o1.1) == canon_bits(o2.1)
                && t1 == t2
        }
        (
            CanonicalSvgPaint::Tile {
                width: w1,
                height: h1,
                origin: o1,
                transform: t1,
                image_resource: u1,
                paths: p1,
            },
            CanonicalSvgPaint::Tile {
                width: w2,
                height: h2,
                origin: o2,
                transform: t2,
                image_resource: u2,
                paths: p2,
            },
        ) => {
            canon_bits(*w1) == canon_bits(*w2)
                && canon_bits(*h1) == canon_bits(*h2)
                && canon_bits(o1.0) == canon_bits(o2.0)
                && canon_bits(o1.1) == canon_bits(o2.1)
                && t1 == t2
                && u1 == u2
                && p1.len() == p2.len()
                && p1.iter().zip(p2).all(|(x, y)| {
                    use crate::render::vector::TileOp;
                    match (x, y) {
                        (TileOp::Begin(a), TileOp::Begin(b)) => canon_bits(*a) == canon_bits(*b),
                        (TileOp::Draw(a), TileOp::Draw(b)) => {
                            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| vector_path_eq(x, y))
                        }
                        (TileOp::End, TileOp::End) => true,
                        _ => false,
                    }
                })
        }
        _ => false,
    }
}

fn inline_image_eq(a: &CanonicalInlineImage, b: &CanonicalInlineImage) -> bool {
    a.resource == b.resource
        && canon_bits(a.x) == canon_bits(b.x)
        && canon_bits(a.y) == canon_bits(b.y)
        && canon_bits(a.width) == canon_bits(b.width)
        && canon_bits(a.height) == canon_bits(b.height)
        && a.pixelated == b.pixelated
        && a.transform == b.transform
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use crate::coordinates::AxisRef;
    use crate::data::{GroupKey, RawKey, SourceRows};
    use crate::elements::{
        CustomElementCallback, CustomElementScope, DrawnSelector, Element, ElementEdit,
        ElementQuery, ElementRole, Layer, LayerSlot,
    };
    use crate::output::Format;
    use crate::style::PathEffect;
    use crate::{CategoryValues, Color, Drawing, NumericValues, Plot};

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "covers both primary Scatter and authored Point capture above 4096/2048 cutoffs"
    )]
    fn scatter_and_authored_point_capture_beyond_former_4096_and_2048_cutoffs() {
        // 1. Primary Scatter with 4097 and 8000 points.
        for n in [4097_usize, 8000_usize] {
            #[expect(clippy::cast_precision_loss, reason = "test size <= 8000")]
            let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
            #[expect(clippy::cast_precision_loss, reason = "small modulo value")]
            let y: Vec<f64> = (0..n).map(|i| (i % 13) as f64).collect();
            let mut rows: Vec<usize> = (10_000..10_000 + n).collect();
            rows[n / 2] = usize::MAX;
            let plot = Plot::scatter(NumericValues::new("x", x), NumericValues::new("y", y))
                .source_rows(SourceRows::new(rows.clone()).expect("sr"))
                .size(1200, 800);
            let root = plot
                .element_ref(
                    ElementQuery::default()
                        .slot(LayerSlot::Primary)
                        .role(ElementRole::Layer),
                )
                .expect("root");
            let pt_ref = plot
                .element_ref(
                    ElementQuery::default()
                        .parent(root.clone())
                        .role(ElementRole::Point),
                )
                .expect("pt");
            let out = plot.render().expect("render");
            let mid_row = rows[n / 2];
            let direct = out.drawn_element(&pt_ref.row_id(mid_row)).expect("direct");
            let selected = out
                .select_drawn(
                    &DrawnSelector::default()
                        .slot(LayerSlot::Primary)
                        .role(ElementRole::Point)
                        .row_id(mid_row),
                )
                .expect("selected");
            let via_layer = out
                .drawn_element(&root.row_id(mid_row))
                .expect("layer-root K-selection");
            assert!(!direct.is_empty());
            assert_eq!(direct.origin(), selected.origin());
            assert_eq!(direct.origin(), via_layer.origin());
            assert!(direct.content_eq(&selected));
            // Unedited Scatter stays on the single-batch SVG fast path (no per-point <g> wrappers).
            if n == 4097 {
                let svg_bytes = out.encode(Format::svg()).expect("svg");
                let svg = std::str::from_utf8(&svg_bytes).expect("utf8");
                assert!(
                    svg.matches("<g ").count() + svg.matches("<g>").count() < 64,
                    "unexpected per-point <g> explosion in unedited scatter SVG"
                );
            }
            // Missing row id returns explicit error, not empty fragment.
            assert!(out.drawn_element(&pt_ref.row_id(999_999)).is_err());
        }

        // 2. Authored Point with 2049 and 5000 points (one-pass O(n), no quadratic blowup).
        for n in [2049_usize, 5000_usize] {
            #[expect(clippy::cast_precision_loss, reason = "test size <= 5000")]
            let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
            #[expect(clippy::cast_precision_loss, reason = "small modulo value")]
            let y: Vec<f64> = (0..n).map(|i| (i % 11) as f64).collect();
            let rows: Vec<usize> = (20_000..20_000 + n).collect();
            let groups: Vec<&str> = (0..n)
                .map(|i| if i % 2 == 0 { "even" } else { "odd" })
                .collect();
            let layer = Layer::new([Element::point().name("dot").expect("name")])
                .x(NumericValues::new("x", x))
                .expect("x")
                .y(NumericValues::new("y", y))
                .expect("y")
                .group(CategoryValues::new("g", groups).expect("cat"))
                .expect("g")
                .source_rows(SourceRows::new(rows.clone()).expect("sr"))
                .expect("sr")
                .name("added")
                .expect("lname");
            let plot = Drawing::new()
                .axes([AxisRef::X, AxisRef::Y])
                .expect("axes")
                .size(1200, 800)
                .add(layer)
                .expect("add");
            let root = plot
                .element_ref(ElementQuery::default().name("added"))
                .expect("added");
            let pt_ref = plot
                .element_ref(
                    ElementQuery::default()
                        .parent(root.clone())
                        .role(ElementRole::Point),
                )
                .expect("pt");
            let out = plot.render().expect("render");
            let mid_row = rows[n / 2];
            let direct = out.drawn_element(&pt_ref.row_id(mid_row)).expect("direct");
            let by_slot = out.drawn_element(&pt_ref.row_slot(n / 2)).expect("slot");
            let selected = out
                .select_drawn(
                    &DrawnSelector::default()
                        .slot(LayerSlot::Added(0))
                        .role(ElementRole::Point)
                        .row_id(mid_row),
                )
                .expect("selected");
            let by_group = out
                .drawn_element(&pt_ref.group(GroupKey::single(RawKey::from("even"))))
                .expect("group");
            assert!(!direct.is_empty());
            assert!(!by_group.is_empty());
            assert_eq!(direct.origin(), by_slot.origin());
            assert_eq!(direct.origin(), selected.origin());
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "verifies styled vector_override, hidden vs clipped, custom zero-replay, whitespace text, and regression row_id"
    )]
    fn styled_scatter_vector_override_custom_callback_zero_replay_and_hidden_vs_clipped() {
        // 1. Primary Scatter with PathEffect::Shadow + Normal (vector_override path) keeps row_id & multi-pass ops.
        let mut sc = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0, 3.0, 50.0]),
            NumericValues::new("y", [1.0, 2.0, 3.0, 50.0]),
        )
        .source_rows(SourceRows::new([101, 102, 103, 104]).expect("sr"))
        .x_limits(0.0, 10.0)
        .y_limits(0.0, 10.0)
        .size(400, 300);
        let sc_root = sc
            .element_ref(
                ElementQuery::default()
                    .slot(LayerSlot::Primary)
                    .role(ElementRole::Layer),
            )
            .expect("sc_root");
        let pt_ref = sc
            .element_ref(
                ElementQuery::default()
                    .parent(sc_root)
                    .role(ElementRole::Point),
            )
            .expect("pt");
        sc = sc
            .edit_elements([pt_ref.row_id(103)], [ElementEdit::visible(false)])
            .expect("hide 103");
        sc = sc
            .edit_elements(
                [pt_ref.clone()],
                [ElementEdit::path_effects([
                    PathEffect::shadow(Color::rgb(0, 0, 0).alpha(0.5).expect("a"), (6.0, 4.0))
                        .expect("sh"),
                    PathEffect::Normal,
                ])],
            )
            .expect("edit");
        let sc_out = sc.render().expect("render");
        let d_in = sc_out.drawn_element(&pt_ref.row_id(102)).expect("row 102");
        assert!(!d_in.is_empty());
        assert!(
            d_in.ops.len() >= 2,
            "expected shadow + normal ops for row 102"
        );
        // Hidden row 103 yields explicit hidden diagnostic, distinct from clipped empty 104.
        let hidden_err = sc_out.drawn_element(&pt_ref.row_id(103)).unwrap_err();
        assert!(
            hidden_err.to_string().contains("hidden"),
            "expected hidden error, got: {hidden_err}"
        );
        // Out-of-window finite point 104 is clipped -> known empty (0x0), not missing error!
        let d_clip = sc_out
            .drawn_element(&pt_ref.row_id(104))
            .expect("clipped row 104");
        assert!(d_clip.is_empty());
        assert!(d_clip.width() == 0.0 && d_clip.height() == 0.0);

        // 2. Authored Custom row callback executes once per row on render, 0 times on extraction & replay.
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_cb = Arc::clone(&calls);
        let custom = Element::custom(
            CustomElementScope::Row,
            CustomElementCallback::new(move |ctx| {
                calls_cb.fetch_add(1, Ordering::SeqCst);
                let xv = ctx.x.first().copied().flatten().unwrap_or(0.0);
                let yv = ctx.y.first().copied().flatten().unwrap_or(0.0);
                Ok(vec![Element::rect(xv, yv, 1.0, 1.0)?])
            }),
        );
        let clayer = Layer::new([custom.name("cmark").expect("name")])
            .x(NumericValues::new("x", [1.0, 3.0, 5.0]))
            .expect("x")
            .y(NumericValues::new("y", [1.0, 2.0, 3.0]))
            .expect("y")
            .source_rows(SourceRows::new([701, 702, 703]).expect("sr"))
            .expect("sr");
        let cplot = Drawing::new()
            .axes([AxisRef::X, AxisRef::Y])
            .expect("axes")
            .x_limits(0.0, 10.0)
            .y_limits(0.0, 10.0)
            .size(300, 200)
            .add(clayer)
            .expect("add");
        let croot = cplot
            .element_ref(ElementQuery::default().slot(LayerSlot::Added(0)))
            .expect("croot");
        let cref = cplot
            .element_ref(ElementQuery::default().parent(croot).name("cmark"))
            .expect("cref");
        let cout = cplot.render().expect("crender");
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        let m702 = cout.drawn_element(&cref.row_id(702)).expect("row 702");
        assert!(!m702.is_empty());
        let _ = cout.encode(Format::svg()).expect("svg");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "extraction and replay must invoke zero new callbacks"
        );

        // 3. Whitespace-only text yields known-empty (no 1x1 placeholder).
        let tplot = Drawing::new()
            .size(200, 120)
            .add(Element::text("   ").name("ws").expect("ws"))
            .expect("add");
        let troot = tplot
            .element_ref(ElementQuery::default().slot(LayerSlot::Added(0)))
            .expect("troot");
        let tref = tplot
            .element_ref(ElementQuery::default().parent(troot).name("ws"))
            .expect("tref");
        let tout = tplot.render().expect("trender");
        let tws = tout.drawn_element(&tref).expect("ws drawn");
        assert!(tws.is_empty());

        // 4. Regression points preserve row_id on ordinary Output without render_for_picking().
        let reg = Plot::regression(
            NumericValues::new("x", [0.0, 1.0, 2.0, 3.0]),
            NumericValues::new("y", [1.0, 2.5, 2.0, 4.5]),
        )
        .source_rows(SourceRows::new([501, 502, 503, 504]).expect("sr"))
        .size(400, 300);
        let reg_root = reg
            .element_ref(
                ElementQuery::default()
                    .slot(LayerSlot::Primary)
                    .role(ElementRole::Layer),
            )
            .expect("reg root");
        let reg_pt = reg
            .element_ref(
                ElementQuery::default()
                    .parent(reg_root)
                    .role(ElementRole::Point),
            )
            .expect("reg pt");
        let reg_out = reg.render().expect("reg render");
        assert!(!reg_out
            .drawn_element(&reg_pt.row_id(503))
            .expect("503")
            .is_empty());
    }
}
