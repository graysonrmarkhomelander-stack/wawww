//! The level, as `faith_move` sees it.
//!
//! Phase 1 uses a flat floor so Faith's physics can be felt without any collision data.
//! Phase 2 implements [`Tracer`] on top of the game's own box/extent trace function and
//! `TraceWorld` hands it to the controller, which only ever asks two questions: sweep a box,
//! and is this region free.

use faith_move::{Aabb, BoxWorld, SweepHit, World};
use glam::Vec3;

/// What the game's collision has to answer, already in Faith space (metres, Y up).
pub trait Tracer {
    /// First solid hit moving a box of half-size `half` from `start` along `delta`.
    fn sweep(&self, half: Vec3, start: Vec3, delta: Vec3) -> Option<SweepHit>;
    /// Whether anything solid is inside `region`.
    fn overlaps(&self, region: &Aabb) -> bool;
}

pub struct TraceWorld<'a>(pub &'a dyn Tracer);

impl World for TraceWorld<'_> {
    fn sweep(&self, half: Vec3, start: Vec3, delta: Vec3) -> Option<SweepHit> {
        self.0.sweep(half, start, delta)
    }

    fn overlaps(&self, region: &Aabb) -> bool {
        self.0.overlaps(region)
    }
}

/// A huge slab whose top is at `floor_y`.
pub fn flat_floor(floor_y: f32) -> BoxWorld {
    let mut w = BoxWorld::default();
    w.boxes.push(Aabb::new(Vec3::new(-5000.0, floor_y - 50.0, -5000.0), Vec3::new(5000.0, floor_y, 5000.0)));
    w
}
