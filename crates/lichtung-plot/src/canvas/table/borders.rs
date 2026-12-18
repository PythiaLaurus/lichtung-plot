//! Collapse each shared boundary before measuring text. Sweep the actual
//! span endpoints, not every track inside an occupied rectangle.
use super::Entry;
use crate::{
    layout::{
        fit,
        kernel::{ceil_spatial_quanta, LayoutScalar},
    },
    plots::{CellSide, CellStyle},
    style::{Stroke, StyleOverride},
    Result,
};
use std::sync::Arc;

struct Claim {
    level: usize,
    order: u64,
    stroke: Option<Arc<Stroke>>,
}

impl Claim {
    fn width(&self) -> f64 {
        self.stroke.as_deref().map_or(0., Stroke::get_width)
    }
}

#[derive(Default)]
pub(super) struct Claims(Option<Box<[Option<Claim>; 4]>>);

impl Claims {
    pub(super) fn new(layers: [Option<&CellStyle>; 4], orders: [u64; 4]) -> Self {
        use CellSide::{Bottom, Left, Right, Top};
        let claims = [Top, Right, Bottom, Left].map(|side| {
            layers.iter().enumerate().find_map(|(level, style)| {
                let stroke = match style.as_ref()?.get_edge(side) {
                    StyleOverride::Inherited => return None,
                    StyleOverride::Disabled => None,
                    StyleOverride::Set(stroke) => Some(Arc::new(stroke.clone())),
                };
                Some(Claim {
                    level,
                    order: orders[level],
                    stroke,
                })
            })
        });
        if claims.iter().any(Option::is_some) {
            Self(Some(Box::new(claims)))
        } else {
            Self::default()
        }
    }
}

/// A surviving run in track coordinates, with the winning cell retained.
pub(super) struct Segment {
    pub owner: usize,
    pub side: CellSide,
    pub shared: bool,
    pub start: usize,
    pub end: usize,
    pub stroke: Arc<Stroke>,
}

#[derive(Clone, Copy)]
struct Face {
    index: usize,
    side: CellSide,
}

impl Face {
    fn claim(self, entries: &[Entry]) -> Option<&Claim> {
        entries[self.index].claims.0.as_ref()?[self.side as usize].as_ref()
    }
}

struct Event {
    line: (bool, usize),
    offset: usize,
    start: bool,
    face: Face,
}

fn events(entries: &[Entry]) -> Result<Vec<Event>> {
    use CellSide::{Bottom, Left, Right, Top};
    let mut events = Vec::new();
    for (index, cell) in entries.iter().enumerate() {
        let (r, c) = (cell.row, cell.column);
        let (bottom, right) = (r + cell.span[0], c + cell.span[1]);
        fit::reserve_growth(&mut events, 8, "table border endpoints")?;
        for (side, line, a, b) in [
            (Top, (true, r), c, right),
            (Bottom, (true, bottom), c, right),
            (Left, (false, c), r, bottom),
            (Right, (false, right), r, bottom),
        ] {
            for (offset, start) in [(a, true), (b, false)] {
                events.push(Event {
                    line,
                    offset,
                    start,
                    face: Face { index, side },
                });
            }
        }
    }
    // Ends retire before starts at the same point on the same side.
    events.sort_unstable_by_key(|e| (e.line, e.offset, e.start));
    Ok(events)
}

pub(super) fn resolve(entries: &mut [Entry]) -> Result<Vec<Segment>> {
    if entries.iter().all(|cell| cell.claims.0.is_none()) {
        return Ok(Vec::new());
    }
    let mut segments = Vec::new();
    let mut reserve = crate::data::source::collect_source(entries.iter().map(|_| Ok([0_i64; 4])))?;
    let mut active: [Option<Face>; 2] = [None, None];
    let mut last = 0;
    for event in events(entries)? {
        crate::operation::check()?;
        if last < event.offset {
            if let Some(segment) = winner(entries, active, last, event.offset) {
                let width = segment.stroke.get_width();
                let inward = ceil_spatial_quanta(if segment.shared { width / 2. } else { width })?;
                for face in active.iter().flatten() {
                    let edge = &mut reserve[face.index][face.side as usize];
                    *edge = (*edge).max(inward);
                }
                fit::reserve_growth(&mut segments, 1, "table border segments")?;
                segments.push(segment);
            }
        }
        last = event.offset;
        let slot = usize::from(matches!(
            event.face.side,
            CellSide::Right | CellSide::Bottom
        ));
        active[slot] = event.start.then_some(event.face);
    }
    for (cell, [top, right, bottom, left]) in entries.iter_mut().zip(reserve) {
        cell.claims = Claims::default();
        let p = &mut cell.padding;
        for (edge, width) in [
            (&mut p.left, left),
            (&mut p.right, right),
            (&mut p.top, top),
            (&mut p.bottom, bottom),
        ] {
            if width > 0 {
                *edge = edge.add_quanta(LayoutScalar::from_quanta(width))?;
            }
        }
    }
    Ok(segments)
}

fn winner(
    entries: &[Entry],
    active: [Option<Face>; 2],
    start: usize,
    end: usize,
) -> Option<Segment> {
    let (face, claim) = active
        .iter()
        .flatten()
        .filter_map(|face| Some((face, face.claim(entries)?)))
        .max_by(|(a, x), (b, y)| {
            y.level
                .cmp(&x.level)
                .then_with(|| x.width().total_cmp(&y.width()))
                .then_with(|| x.order.cmp(&y.order))
                .then_with(|| a.index.cmp(&b.index))
        })?;
    let stroke = claim.stroke.as_ref().filter(|s| !s.is_invisible())?;
    Some(Segment {
        owner: face.index,
        side: face.side,
        shared: active.iter().all(Option::is_some),
        start,
        end,
        stroke: stroke.clone(),
    })
}
