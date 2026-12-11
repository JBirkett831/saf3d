//! The scene tools that act on the selection: group and ungroup,
//! replicate, align and randomize. Each is one undo step.

use super::{Control, Editor, world_bounds_in};
use crate::scene::{Combine, Layout, Material, ObjectKind, Scene, Transform};
use glam::{EulerRot, Mat3, Mat4, Vec3};

/// The pill a scene tool opens (in place of the tool's pill).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneTool {
    Replicate,
    Randomize,
}

/// Which side of the primary's bounds Align lines things up with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Min,
    Center,
    Max,
}

/// The most copies one Make copies makes.
pub const MAX_COPIES: u32 = 100;

/// The Replicate pill's settings: copy k gets `pos + k·move`,
/// `turn + k·turn` and `size × mul^k` (`step.size` is the multiplier).
#[derive(Clone, Debug, PartialEq)]
pub struct Replicate {
    pub copies: u32,
    pub step: Transform,
}

impl Default for Replicate {
    fn default() -> Self {
        Replicate {
            copies: 3,
            step: Transform {
                pos: Vec3::new(2.5, 0.0, 0.0),
                ..Transform::default()
            },
        }
    }
}

/// The Randomize pill's settings: how far to move (world units), turn
/// (× 180°) and size (× 50%), at most, and the seed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scatter {
    pub amounts: [f32; 3],
    pub seed: u32,
}

impl Default for Scatter {
    fn default() -> Self {
        Scatter {
            amounts: [1.0, 0.1, 0.2],
            seed: 1,
        }
    }
}

/// `m` as a Transform: position, turn (degrees, Y then X then Z, as
/// [`Transform::matrix`] applies it) and size. A skew (a turned thing in a
/// group sized unevenly) can't be kept and is lost.
pub fn decompose(m: Mat4) -> Transform {
    let (size, rot, pos) = m.to_scale_rotation_translation();
    // Rz · Rx · Ry, as `Transform::matrix` builds it.
    let (z, x, y) = rot.to_euler(EulerRot::ZXY);
    let mut t = Transform {
        pos,
        turn: Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees()),
        size: Vec3::ONE,
    };
    t.set_size(size);
    t
}

/// Said when grouping would skew something.
pub const CANT_GROUP: &str = "Those can't be grouped without changing their shape.";
/// Said when ungrouping would skew something.
pub const CANT_UNGROUP: &str = "That group can't be ungrouped without changing its parts' shapes.";

/// What `frame × t` is, as a Transform; `None` if no Transform is (a
/// turned thing in a frame sized unevenly is skewed). A frame that only
/// moves keeps `t`'s turn and size exactly.
fn in_frame(frame: Mat4, t: &Transform) -> Option<Transform> {
    if Mat3::from_mat4(frame) == Mat3::IDENTITY {
        return Some(Transform {
            pos: frame.w_axis.truncate() + t.pos,
            ..t.clone()
        });
    }
    let m = frame * t.matrix();
    let d = decompose(m);
    d.matrix().abs_diff_eq(m, 1e-4).then_some(d)
}

/// Object `id`'s world box, or its world position for something with none
/// (a light, an endless plane, an empty group).
fn bounds_or_point(s: &Scene, lay: &Layout, id: u64) -> Option<(Vec3, Vec3)> {
    world_bounds_in(s, lay, id).or_else(|| {
        let p = lay.world[lay.index(id)?].w_axis.truncate();
        Some((p, p))
    })
}

/// A number in -1..1 from the seed, an object and a channel.
fn unit(seed: u32, id: u64, ch: u64) -> f32 {
    // splitmix64's mix, chained.
    let mix = |x: u64| {
        let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    };
    let h = mix(mix(mix(u64::from(seed)) ^ id) ^ ch);
    (h >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Removes each of `ids` that is a group with nothing in it, and then
/// each group above it left empty by that (R62, M6).
pub(super) fn drop_empty_groups(s: &mut Scene, mut ids: Vec<u64>) {
    while let Some(id) = ids.pop() {
        let Some(o) = s.get(id) else { continue };
        if o.kind == ObjectKind::Group && s.children(id).is_empty() {
            ids.extend(s.parent_of(id));
            s.objects.retain(|o| o.id != id);
        }
    }
}

/// Takes group `id` apart: its things keep their place, now in its
/// parent; then it goes. Returns its things, or `None` (and changes
/// nothing) if one of them can't keep its shape.
fn ungroup_in(s: &mut Scene, id: u64) -> Option<Vec<u64>> {
    let Some(g) = s.get(id).filter(|o| o.kind == ObjectKind::Group) else {
        return Some(Vec::new());
    };
    let (frame, up, shown) = (g.at.matrix(), g.parent, g.visible);
    let kids = s.children(id);
    let new = kids
        .iter()
        .map(|k| in_frame(frame, &s.get(*k)?.at))
        .collect::<Option<Vec<_>>>()?;
    for (k, t) in kids.iter().zip(new) {
        if let Some(o) = s.get_mut(*k) {
            o.at = t;
            o.parent = up;
            o.visible &= shown;
            // Its boolean was with the group it left.
            o.combine = Combine::Normal;
        }
    }
    s.objects.retain(|o| o.id != id);
    drop_empty_groups(s, up.into_iter().collect());
    Some(kids)
}

/// `copies` deep copies of `id`, copy k stepped k times.
fn replicate_in(s: &mut Scene, id: u64, copies: u32, step: &Transform) {
    let Some(start) = s.get(id).map(|o| o.at.clone()) else {
        return;
    };
    for k in 1..=copies.min(MAX_COPIES) {
        let Some(c) = s.duplicate(id) else { return };
        let kf = k as f32;
        if let Some(o) = s.get_mut(c) {
            o.at.pos = start.pos + kf * step.pos;
            o.at.turn = start.turn + kf * step.turn;
            // Lights have no size (M4).
            if !matches!(o.kind, ObjectKind::Light(_)) {
                o.at.set_size(start.size * step.size.powf(kf));
            }
        }
    }
}

impl Editor {
    /// Put the selection in a new group, where the first of them was in
    /// the scene; its origin is the middle of their bounds. If they are all
    /// in one group, the new one goes in it (R62); otherwise at the top. A
    /// group they leave empty goes, in the same step. Each keeps its place
    /// in the world. Needs two or more; refused with a note if one would
    /// change shape.
    pub fn group_selection(&mut self) {
        let roots = self.roots();
        let Some(s) = &self.scene else { return };
        if roots.len() < 2 {
            return;
        }
        let lay = s.layout();
        let Some((lo, hi)) = roots
            .iter()
            .filter_map(|id| bounds_or_point(s, &lay, *id))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        else {
            return;
        };
        // One shared parent: the new group goes in it, and its things are
        // already in its frame (so they only move, exactly).
        let ups: Vec<Option<u64>> = roots.iter().map(|id| s.parent_of(*id)).collect();
        let up = ups[0].filter(|_| ups.iter().all(|p| *p == ups[0]));
        let mid = (lo + hi) / 2.0;
        let at = Transform {
            pos: up.map_or(mid, |p| s.world_matrix(p).inverse().transform_point3(mid)),
            ..Transform::default()
        };
        let back = Mat4::from_translation(-at.pos);
        let kids: Option<Vec<(u64, Transform)>> = roots
            .iter()
            .filter_map(|id| {
                let at = &s.get(*id)?.at;
                let frame = if up.is_some() {
                    back
                } else {
                    back * s.parent_matrix(*id)
                };
                Some(in_frame(frame, at).map(|t| (*id, t)))
            })
            .collect();
        let Some(kids) = kids else {
            return self.say(CANT_GROUP);
        };
        let first = roots.iter().filter_map(|id| lay.index(*id)).min();
        let mut group = None;
        self.edit(|s| {
            let g = s.add(ObjectKind::Group, at, Material::default());
            if let Some(i) = first {
                let o = s.objects.pop().expect("just added");
                s.objects.insert(i, o);
            }
            // Their booleans (R80): in one group, sharing one, the new
            // group takes it and keeps the solid's shape (cutters or
            // joined parts join in it; overlaps stay overlaps). Pulled out
            // of different groups, they're Normal, as ungrouping leaves
            // them.
            let parts: Vec<Combine> = kids
                .iter()
                .filter_map(|(id, _)| s.get(*id).map(|o| o.combine))
                .collect();
            let shared = parts.first().copied().unwrap_or_default();
            let one =
                up.is_some() && shared != Combine::Normal && parts.iter().all(|c| *c == shared);
            if let Some(o) = s.get_mut(g) {
                o.parent = up;
                if one {
                    o.combine = shared;
                }
            }
            let mut left = Vec::new();
            for (id, t) in kids {
                if let Some(o) = s.get_mut(id) {
                    left.extend(o.parent);
                    o.at = t;
                    o.parent = Some(g);
                    if up.is_none() {
                        o.combine = Combine::Normal;
                    } else if one && shared != Combine::KeepsOverlap {
                        o.combine = Combine::Joins;
                    }
                }
            }
            drop_empty_groups(s, left);
            group = Some(g);
        });
        self.select(group);
    }

    /// Take group `id` apart, as one step (see [`Editor::ungroup_all`]).
    pub fn ungroup(&mut self, id: u64) {
        self.ungroup_all(&[id]);
    }

    /// Take apart each of `ids` that is a group, as one step: each thing
    /// in it gets the group's transform baked in and moves to the group's
    /// parent. The things freed are selected. Refused with a note (and
    /// nothing changes) if one would change shape.
    pub(super) fn ungroup_all(&mut self, ids: &[u64]) {
        let Some(s) = &self.scene else { return };
        let groups: Vec<u64> = ids
            .iter()
            .copied()
            .filter(|id| s.get(*id).is_some_and(|o| o.kind == ObjectKind::Group))
            .collect();
        if groups.is_empty() {
            return;
        }
        let mut next = s.clone();
        let mut freed = Vec::new();
        for g in &groups {
            let Some(kids) = ungroup_in(&mut next, *g) else {
                return self.say(CANT_UNGROUP);
            };
            freed.extend(kids);
        }
        self.edit(|s| *s = next);
        self.select_all(&freed);
    }

    /// `copies` copies of `id` (deep, for a group), copy k with `pos +
    /// k·step.pos`, `turn + k·step.turn` and `size × step.size^k`. One step.
    pub fn replicate(&mut self, id: u64, copies: u32, step: Transform) {
        self.edit(|s| replicate_in(s, id, copies, &step));
    }

    /// The Replicate pill's Make copies: its settings, on each selected
    /// thing, as one step.
    fn replicate_selection(&mut self) {
        let (ids, r) = (self.roots(), self.replicate.clone());
        self.edit(|s| {
            for id in ids {
                replicate_in(s, id, r.copies, &r.step);
            }
        });
    }

    /// Line the rest of the selection up with the primary's world bounds
    /// along `axis` (0 x, 1 y, 2 z), by moving each. One step.
    pub fn align(&mut self, axis: usize, which: Edge) {
        let (Some(first), roots) = (self.selected, self.roots()) else {
            return;
        };
        let Some(s) = &self.scene else { return };
        if axis > 2 {
            return;
        }
        let lay = s.layout();
        let edge = |b: (Vec3, Vec3)| match which {
            Edge::Min => b.0[axis],
            Edge::Center => (b.0[axis] + b.1[axis]) / 2.0,
            Edge::Max => b.1[axis],
        };
        let Some(target) = bounds_or_point(s, &lay, first).map(edge) else {
            return;
        };
        let moves: Vec<(u64, Vec3)> = roots
            .iter()
            .filter(|id| **id != first)
            .filter_map(|id| {
                let mut d = Vec3::ZERO;
                d[axis] = target - edge(bounds_or_point(s, &lay, *id)?);
                Some((*id, s.parent_matrix(*id).inverse().transform_vector3(d)))
            })
            .collect();
        self.edit(|s| {
            for (id, d) in moves {
                if let Some(o) = s.get_mut(id) {
                    o.at.pos += d;
                }
            }
        });
    }

    /// Scatter each selected thing, the same for the same seed: moved up
    /// to ±`amounts[0]` world units, turned up to ±`amounts[1]`·180° and
    /// sized by up to ±`amounts[2]`·50%. One step.
    pub fn randomize(&mut self, amounts: [f32; 3], seed: u32) {
        let roots = self.roots();
        let Some(s) = &self.scene else { return };
        let [moves, turns, sizes] = amounts;
        let new: Vec<(u64, Transform)> = roots
            .iter()
            .filter_map(|id| {
                let r = |ch: u64| unit(seed, *id, ch);
                let o = s.get(*id)?;
                let mut t = o.at.clone();
                let d = Vec3::new(r(0), r(1), r(2)) * moves;
                t.pos += s.parent_matrix(*id).inverse().transform_vector3(d);
                t.turn += Vec3::new(r(3), r(4), r(5)) * turns * 180.0;
                // Lights have no size (M4).
                if !matches!(o.kind, ObjectKind::Light(_)) {
                    t.set_size(t.size * (1.0 + r(6) * sizes * 0.5));
                }
                Some((*id, t))
            })
            .collect();
        self.edit(|s| {
            for (id, t) in new {
                if let Some(o) = s.get_mut(id) {
                    o.at = t;
                }
            }
        });
    }

    /// The scene tools' buttons and chips.
    pub(super) fn scene_tool_control(&mut self, c: Control) {
        match c {
            Control::MakeCopies => self.replicate_selection(),
            Control::Scatter => self.randomize(self.scatter.amounts, self.scatter.seed),
            Control::AlignTo(axis, which) => self.align(axis, which),
            _ => {}
        }
    }

    /// A Replicate or Randomize setting, if `c` is one (they are the
    /// editor's, not the scene's).
    pub(super) fn setting(&self, c: Control) -> Option<f32> {
        let (r, sc) = (&self.replicate, &self.scatter);
        let axis = |v: Vec3, i: usize| v.to_array().get(i).copied();
        Some(match c {
            Control::Copies => r.copies as f32,
            Control::RepMove(i) => axis(r.step.pos, i)?,
            Control::RepTurn(i) => axis(r.step.turn, i)?,
            Control::RepSize(i) => axis(r.step.size, i)?,
            Control::ScatterMove => sc.amounts[0],
            Control::ScatterTurn => sc.amounts[1],
            Control::ScatterSize => sc.amounts[2],
            Control::ScatterSeed => sc.seed as f32,
            _ => return None,
        })
    }

    /// Set a Replicate or Randomize setting to `v` (already held to its
    /// range). False if `c` isn't one.
    pub(super) fn put_setting(&mut self, c: Control, v: f32) -> bool {
        let (r, sc) = (&mut self.replicate, &mut self.scatter);
        let slot = match c {
            Control::Copies => {
                r.copies = v.round() as u32;
                return true;
            }
            Control::ScatterSeed => {
                sc.seed = v.round() as u32;
                return true;
            }
            Control::RepMove(i) => r.step.pos.as_mut().get_mut(i),
            Control::RepTurn(i) => r.step.turn.as_mut().get_mut(i),
            Control::RepSize(i) => r.step.size.as_mut().get_mut(i),
            Control::ScatterMove => sc.amounts.get_mut(0),
            Control::ScatterTurn => sc.amounts.get_mut(1),
            Control::ScatterSize => sc.amounts.get_mut(2),
            _ => return false,
        };
        if let Some(slot) = slot {
            *slot = v;
        }
        true
    }
}
