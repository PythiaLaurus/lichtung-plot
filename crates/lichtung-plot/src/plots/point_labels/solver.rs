//! Place in stable source order. For a fixed label size each obstacle forbids
//! an open rectangle of translations. Start at the nearest in-panel position;
//! a collision branches to the four nearest faces of the forbidden region.
//! Translating farther on either axis cannot improve distance, so a best-first
//! walk needs no random jitter or time limit. Only real faces enter the queue.
use super::report::LabelHideReason;
use crate::elements::ElementRole;
use crate::{
    text::{LabelRepel, RepelDirection},
    Error, Result,
};
use kurbo::{Rect, Vec2};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashSet},
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Obstacle {
    pub slot: usize,
    pub role: ElementRole,
    pub bounds: Rect,
    padded: Rect,
}
#[derive(Debug, Clone)]
pub(super) struct Collision {
    pub obstacle: Obstacle,
    pub overlap: Rect,
}
#[derive(Debug)]
pub(super) struct Miss {
    pub reason: LabelHideReason,
    pub conflicts: Vec<Collision>,
}

pub(super) struct Solver<'a> {
    policy: &'a LabelRepel,
    panel: Rect,
    obstacles: Vec<Obstacle>,
}

fn up(v: f64) -> f64 {
    (v * 1024.).ceil() / 1024.
}
fn down(v: f64) -> f64 {
    (v * 1024.).floor() / 1024.
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

impl<'a> Solver<'a> {
    pub fn new(
        policy: &'a LabelRepel,
        panel: Rect,
        markers: impl Iterator<Item = (usize, Rect)>,
    ) -> Result<Self> {
        let pad = policy.get_point_padding_px();
        let obstacles = crate::data::source::collect_source(markers.map(|(slot, bounds)| {
            Ok(Obstacle {
                slot,
                role: ElementRole::Point,
                bounds,
                padded: bounds.inflate(pad, pad),
            })
        }))?;
        Ok(Self {
            policy,
            panel,
            obstacles,
        })
    }
    fn padded(&self, r: Rect) -> Rect {
        let pad = self.policy.get_box_padding_px();
        r.inflate(pad, pad)
    }
    pub fn accept(&mut self, slot: usize, r: Rect) -> Result<()> {
        let padded = self.padded(r);
        let p = self.panel;
        if padded.x0 < p.x0
            || padded.x1 > p.x1
            || padded.y0 < p.y0
            || padded.y1 > p.y1
            || self.conflicts(padded)?.0 > 0
        {
            return Err(Error::Render(
                "labels_at.repel: selected ink violates panel clearance".into(),
            ));
        }
        crate::render::backend::reserve_text_records(&mut self.obstacles, 1)?;
        self.obstacles.push(Obstacle {
            slot,
            role: ElementRole::DataLabel,
            bounds: r,
            padded,
        });
        Ok(())
    }
    fn conflicts(&self, b: Rect) -> Result<(usize, Option<Rect>)> {
        let mut first = None;
        let mut count = 0;
        for &other in &self.obstacles {
            crate::operation::check()?;
            if intersects(b, other.padded) {
                first.get_or_insert(other.padded);
                count += 1;
            }
        }
        Ok((count, first))
    }
    pub fn place(&self, original: Rect, slot: usize) -> Result<std::result::Result<Vec2, Miss>> {
        let padded = self.padded(original);
        let (initial, _) = self.conflicts(padded)?;
        let miss = |reason, at: Rect| {
            let mut conflicts = Vec::new();
            for &obstacle in &self.obstacles {
                crate::operation::check()?;
                if intersects(at, obstacle.padded) {
                    crate::render::backend::reserve_text_records(&mut conflicts, 1)?;
                    conflicts.push(Collision {
                        obstacle,
                        overlap: at.intersect(obstacle.padded),
                    });
                }
            }
            Ok(Err(Miss { reason, conflicts }))
        };
        if self
            .policy
            .get_max_overlaps()
            .is_some_and(|max| initial > max)
        {
            return miss(LabelHideReason::OverlapLimit, padded);
        }
        let restrict = |lo: f64, hi: f64, fixed: bool| {
            if fixed {
                (lo.max(0.), hi.min(0.))
            } else {
                (up(lo), down(hi))
            }
        };
        let dir = self.policy.get_direction();
        let (left, right) = restrict(
            self.panel.x0 - padded.x0,
            self.panel.x1 - padded.x1,
            dir == RepelDirection::Y,
        );
        let (top, bottom) = restrict(
            self.panel.y0 - padded.y0,
            self.panel.y1 - padded.y1,
            dir == RepelDirection::X,
        );
        if left > right || top > bottom {
            return miss(LabelHideReason::UnresolvedConflict, padded);
        }
        let mut seen = HashSet::new();
        let mut queue = BinaryHeap::new();
        let capacity = |e: std::collections::TryReserveError| {
            Error::Render(format!("label candidate storage: {e}").into())
        };
        // Nonnegative finite distances have the same bit and numeric order.
        // A seeded permutation only ranks ties, never determines eligibility.
        let mut state = self.policy.get_seed().wrapping_add(slot as u64);
        let mut add = |queue: &mut BinaryHeap<_>, dx: f64, dy: f64| -> Result<()> {
            if dx < left || dx > right || dy < top || dy > bottom {
                return Ok(());
            }
            let key = ((dx + 0.).to_bits(), (dy + 0.).to_bits());
            seen.try_reserve(1).map_err(capacity)?;
            if seen.insert(key) {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                queue.try_reserve(1).map_err(capacity)?;
                queue.push(Reverse((dx.hypot(dy).to_bits(), state, key)));
            }
            Ok(())
        };
        add(
            &mut queue,
            0_f64.clamp(left, right),
            0_f64.clamp(top, bottom),
        )?;
        let mut best = (usize::MAX, padded);
        for _ in 0..self.policy.get_max_iterations() {
            crate::operation::check()?;
            let Some(Reverse((_, _, (x, y)))) = queue.pop() else {
                break;
            };
            let delta = Vec2::new(f64::from_bits(x), f64::from_bits(y));
            let (count, conflict) = self.conflicts(self.padded(original + delta))?;
            let Some(block) = conflict else {
                return Ok(Ok(delta));
            };
            if count < best.0 {
                best = (count, self.padded(original + delta));
            }
            if delta.x <= 0. {
                add(&mut queue, down(block.x0 - padded.x1), delta.y)?;
            }
            if delta.x >= 0. {
                add(&mut queue, up(block.x1 - padded.x0), delta.y)?;
            }
            if delta.y <= 0. {
                add(&mut queue, delta.x, down(block.y0 - padded.y1))?;
            }
            if delta.y >= 0. {
                add(&mut queue, delta.x, up(block.y1 - padded.y0))?;
            }
        }
        miss(LabelHideReason::UnresolvedConflict, best.1)
    }
}
