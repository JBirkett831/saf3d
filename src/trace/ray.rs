//! Rays, hits and spans.

use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub o: Vec3,
    /// Unit in world space; not unit after the inverse transform into object space.
    pub d: Vec3,
}

impl Ray {
    pub fn at(&self, t: f32) -> Vec3 {
        self.o + self.d * t
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f32,
    /// Outward, unit.
    pub n: Vec3,
    /// Object-space point, for patterns.
    pub local: Vec3,
    /// The hit triangle's mesh tag; 0 for anything but a mesh.
    pub tag: u8,
}

/// A stretch of the ray inside a solid. Flat shapes give `enter == exit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub enter: Hit,
    /// `None`: the span extends to infinity.
    pub exit: Option<Hit>,
}
