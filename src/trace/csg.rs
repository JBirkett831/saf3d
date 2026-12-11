//! Booleans: within a group, the members marked Joins, KeepsOverlap and
//! Cuts form one solid. The base is the union of the Joins members (or,
//! with none, the first KeepsOverlap member); it is intersected with every
//! KeepsOverlap member, then every Cuts member is taken away.
//!
//! Exact along each ray: every member's world spans are combined with
//! interval set operations, so glass and volumes work. The nearest
//! boundary is the hit; the member whose boundary it is gives the material
//! and normal (a cutter's normal flipped, on a cut).
//!
//! Only closed bodies (and slabs) take part ([`ObjectKind::can_combine`]); a sub-group
//! with booleans of its own takes part as one solid. Everything else in
//! the group renders as itself.

use super::ray::{Hit, Ray};
use super::shapes::{Prepared, spans};
use super::volume::CAP;
use crate::geom::Geom;
use crate::scene::{Combine, ObjectKind, Scene, Shape};
use glam::Vec3;
use std::collections::HashMap;

/// How a scene's objects take part in solids: pure, from the scene alone
/// (visibility aside: a hidden member is simply absent when traced).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Per object (indexed like `Scene::objects`): its part in its group's
    /// solid; `Normal` when it takes none.
    pub role: Vec<Combine>,
    /// Per object: a group whose direct members include a non-Normal one
    /// that can take part.
    pub solid: Vec<bool>,
    /// Each object's direct children, in scene order.
    kids: Vec<Vec<usize>>,
    /// Each object's parent.
    up: Vec<Option<usize>>,
}

impl Plan {
    pub fn new(scene: &Scene) -> Plan {
        let n = scene.objects.len();
        let mut index = HashMap::with_capacity(n);
        for (i, o) in scene.objects.iter().enumerate() {
            index.entry(o.id).or_insert(i);
        }
        let mut kids = vec![Vec::new(); n];
        let mut up = vec![None; n];
        for (i, o) in scene.objects.iter().enumerate() {
            if let Some(&p) = o.parent.filter(|p| *p != o.id).and_then(|p| index.get(&p)) {
                kids[p].push(i);
                up[i] = Some(p);
            }
        }
        // 0 not yet, 1 being worked out (a loop: not a solid), 2 done.
        let mut state = vec![0u8; n];
        let mut solid = vec![false; n];
        for g in 0..n {
            is_solid(scene, &kids, g, &mut state, &mut solid);
        }
        let role = (0..n)
            .map(|i| {
                let o = &scene.objects[i];
                match up[i] {
                    Some(p)
                        if solid[p]
                            && o.combine != Combine::Normal
                            && eligible(scene, &solid, i) =>
                    {
                        o.combine
                    }
                    _ => Combine::Normal,
                }
            })
            .collect();
        Plan {
            role,
            solid,
            kids,
            up,
        }
    }

    /// No solid anywhere: tracing is as without booleans.
    pub fn is_empty(&self) -> bool {
        !self.solid.contains(&true)
    }

    /// The solids that aren't a member of another: each traced as one.
    pub fn tops(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.solid.len()).filter(|&g| self.solid[g] && self.role[g] == Combine::Normal)
    }

    /// Object `i` is part of a solid (a member, or a member's member).
    pub fn member(&self, i: usize) -> bool {
        self.role[i] != Combine::Normal
    }

    /// Whether object `i` is drawn as a cutter (`Cuts`) or an overlap
    /// (`KeepsOverlap`) in the preview: its own part, or the nearest such
    /// up through the solids it is in (a joined part of a cutting
    /// sub-group cuts too).
    pub fn tint(&self, i: usize) -> Option<Combine> {
        let mut at = Some(i);
        for _ in 0..self.role.len() {
            let j = at?;
            match self.role[j] {
                Combine::Normal => return None,
                Combine::Joins => at = self.up[j],
                c => return Some(c),
            }
        }
        None
    }
}

/// Object `i` could take part in its group's solid: a closed body, or a
/// group with booleans of its own.
fn eligible(scene: &Scene, solid: &[bool], i: usize) -> bool {
    let k = &scene.objects[i].kind;
    k.can_combine() || (*k == ObjectKind::Group && solid[i])
}

fn is_solid(scene: &Scene, kids: &[Vec<usize>], g: usize, state: &mut [u8], out: &mut [bool]) {
    if state[g] != 0 {
        return;
    }
    state[g] = 1;
    if scene.objects[g].kind == ObjectKind::Group {
        for &c in &kids[g] {
            is_solid(scene, kids, c, state, out);
        }
        out[g] = kids[g]
            .iter()
            .any(|&c| scene.objects[c].combine != Combine::Normal && eligible(scene, out, c));
    }
    state[g] = 2;
}

/// Object `id` can be given a Combine: it is in a group, and is a closed
/// body or a group with booleans of its own.
pub fn combinable(scene: &Scene, id: u64) -> bool {
    let Some(i) = scene.objects.iter().position(|o| o.id == id) else {
        return false;
    };
    if scene.parent_of(id).is_none() {
        return false;
    }
    let k = &scene.objects[i].kind;
    k.can_combine() || (*k == ObjectKind::Group && Plan::new(scene).solid[i])
}

/// The traced bodies a solid is made of, by leaf index.
pub trait Leaves {
    fn leaf(&self, i: usize) -> (&Prepared, &Geom);
}

impl Leaves for [(Prepared, Geom)] {
    fn leaf(&self, i: usize) -> (&Prepared, &Geom) {
        let (p, g) = &self[i];
        (p, g)
    }
}

/// One end of a stretch inside a solid: the hit (world normal, outward
/// from the solid) and the leaf whose surface it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bound {
    pub hit: Hit,
    pub leaf: usize,
}

/// A stretch of the ray inside a solid. An endless one exits at
/// `t = ∞`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub enter: Bound,
    pub exit: Bound,
}

enum Node {
    Leaf(usize),
    Solid(Solid),
}

/// One group's boolean, ready to trace.
pub struct Solid {
    /// The group's id.
    pub id: u64,
    joins: Vec<Node>,
    keeps: Vec<Node>,
    cuts: Vec<Node>,
    /// A world sphere round the base (cuts only take away).
    bound: Option<(Vec3, f32)>,
    /// The base's first leaf: its volume, if it has one, fills the solid.
    pub first: usize,
    /// Set by the tracer: the solid is a volume (`first`'s), no surface.
    pub filled: bool,
}

/// The smallest sphere round spheres `a` and `b`.
fn enclose(a: (Vec3, f32), b: (Vec3, f32)) -> (Vec3, f32) {
    let d = b.0 - a.0;
    let l = d.length();
    if l + b.1 <= a.1 {
        return a;
    }
    if l + a.1 <= b.1 {
        return b;
    }
    let r = 0.5 * (l + a.1 + b.1);
    (a.0 + d * ((r - a.1) / l), r)
}

impl Node {
    fn bound<L: Leaves + ?Sized>(&self, leaves: &L) -> Option<(Vec3, f32)> {
        match self {
            Node::Leaf(i) => leaves.leaf(*i).0.world_bound,
            Node::Solid(s) => s.bound,
        }
    }

    fn first(&self) -> usize {
        match self {
            Node::Leaf(i) => *i,
            Node::Solid(s) => s.first,
        }
    }

    fn pieces<L: Leaves + ?Sized>(&self, leaves: &L, ray: &Ray) -> Vec<Piece> {
        match self {
            Node::Leaf(i) => leaf_pieces(leaves, *i, ray),
            Node::Solid(s) => s.spans(leaves, ray),
        }
    }
}

impl Solid {
    /// Group `g`'s solid (an index into `scene.objects`, a solid in
    /// `plan`). `leaf` maps a member object's index to its leaf, `None`
    /// when it isn't traced (hidden, or its asset missing). `None` when
    /// nothing is left of the base: a group of cuts alone shows nothing.
    pub fn build<L: Leaves + ?Sized>(
        plan: &Plan,
        scene: &Scene,
        g: usize,
        leaf: &dyn Fn(usize) -> Option<usize>,
        leaves: &L,
    ) -> Option<Solid> {
        let (mut joins, mut keeps, mut cuts) = (Vec::new(), Vec::new(), Vec::new());
        for &c in &plan.kids[g] {
            let role = plan.role[c];
            if role == Combine::Normal {
                continue;
            }
            // A member that is a solid is a sub-group with booleans.
            let node = if plan.solid[c] {
                Solid::build(plan, scene, c, leaf, leaves).map(Node::Solid)
            } else {
                leaf(c).map(Node::Leaf)
            };
            let Some(node) = node else { continue };
            match role {
                Combine::Joins => joins.push(node),
                Combine::KeepsOverlap => keeps.push(node),
                Combine::Cuts => cuts.push(node),
                Combine::Normal => {}
            }
        }
        let base: &[Node] = if joins.is_empty() {
            keeps.get(..1)?
        } else {
            &joins
        };
        let first = base[0].first();
        let bound = base
            .iter()
            .map(|n| n.bound(leaves))
            .try_fold(None, |acc: Option<(Vec3, f32)>, b| {
                let b = b?;
                Some(Some(acc.map_or(b, |a| enclose(a, b))))
            })
            .flatten();
        Some(Solid {
            id: scene.objects[g].id,
            joins,
            keeps,
            cuts,
            bound,
            first,
            filled: false,
        })
    }

    /// Every stretch of world `ray`'s whole line inside the solid, sorted.
    pub fn spans<L: Leaves + ?Sized>(&self, leaves: &L, ray: &Ray) -> Vec<Piece> {
        if let Some((c, r)) = self.bound {
            let oc = ray.o - c;
            let b = oc.dot(ray.d);
            let disc = b * b - ray.d.dot(ray.d) * (oc.dot(oc) - r * r * (1.0 + 2e-4));
            if disc < 0.0 {
                return Vec::new();
            }
        }
        let scale = ray.o.abs().max_element();
        let mut keeps = self.keeps.iter();
        let mut out = if self.joins.is_empty() {
            match keeps.next() {
                Some(k) => k.pieces(leaves, ray),
                None => return Vec::new(),
            }
        } else {
            let mut u: Vec<Piece> = Vec::new();
            for j in &self.joins {
                let p = j.pieces(leaves, ray);
                u = if u.is_empty() {
                    p
                } else {
                    combine(&u, &p, Op::Union, scale)
                };
            }
            u
        };
        for k in keeps {
            if out.is_empty() {
                return out;
            }
            out = combine(&out, &k.pieces(leaves, ray), Op::Inter, scale);
        }
        for c in &self.cuts {
            if out.is_empty() {
                return out;
            }
            let p = c.pieces(leaves, ray);
            if !p.is_empty() {
                out = combine(&out, &p, Op::Sub, scale);
            }
        }
        out
    }

    /// The nearest boundary with `t` in (`t_min`, `t_max`): its leaf, the
    /// hit, and whether the ray was inside the solid there (an exit).
    pub fn first_hit<L: Leaves + ?Sized>(
        &self,
        leaves: &L,
        ray: &Ray,
        t_min: f32,
        t_max: f32,
    ) -> Option<(usize, Hit, bool)> {
        for p in self.spans(leaves, ray) {
            let (b, inside) = if p.enter.hit.t > t_min {
                (p.enter, false)
            } else if p.exit.hit.t > t_min {
                (p.exit, true)
            } else {
                continue;
            };
            if b.hit.t >= t_max {
                return None;
            }
            return Some((b.leaf, b.hit, inside));
        }
        None
    }

    /// Where `ray` is inside the solid, clipped to `t_lo..t_hi` (an
    /// endless stretch ends at [`CAP`]), as a volume object's spans are.
    pub fn volume_spans<L: Leaves + ?Sized>(
        &self,
        leaves: &L,
        ray: &Ray,
        t_lo: f32,
        t_hi: f32,
    ) -> Vec<(f32, f32)> {
        self.spans(leaves, ray)
            .into_iter()
            .filter_map(|p| {
                let a = p.enter.hit.t.max(t_lo);
                let b = p.exit.hit.t.min(CAP).min(t_hi);
                (b > a).then_some((a, b))
            })
            .collect()
    }
}

/// Leaf `i`'s spans along world `ray`, with world normals; overlapping
/// ones fused, empty ones dropped.
fn leaf_pieces<L: Leaves + ?Sized>(leaves: &L, i: usize, ray: &Ray) -> Vec<Piece> {
    let (p, g) = leaves.leaf(i);
    // As `shapes::first_hit`: a slab's (and the planes') normals are the
    // world's already, its turn and size ignored.
    let plane = matches!(
        g,
        Geom::Prim(Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane)
    );
    let world = |h: Hit| Bound {
        hit: Hit {
            n: if plane {
                h.n
            } else {
                (p.normal_m * h.n).normalize_or(h.n)
            },
            ..h
        },
        leaf: i,
    };
    let mut out: Vec<Piece> = Vec::new();
    for s in spans(p, g, ray) {
        let enter = world(s.enter);
        let exit = match s.exit {
            Some(e) => world(e),
            None => Bound {
                hit: Hit {
                    t: f32::INFINITY,
                    n: ray.d,
                    ..s.enter
                },
                leaf: i,
            },
        };
        if exit.hit.t.partial_cmp(&enter.hit.t) != Some(std::cmp::Ordering::Greater) {
            continue;
        }
        match out.last_mut() {
            Some(last) if enter.hit.t <= last.exit.hit.t => {
                if exit.hit.t > last.exit.hit.t {
                    last.exit = exit;
                }
            }
            _ => out.push(Piece { enter, exit }),
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Union,
    Inter,
    /// The first less the second.
    Sub,
}

/// How far a cutter is grown, for ordering only, at `t` along a ray whose
/// origin is `scale` out (its largest coordinate): where a cut face lies
/// on a base face, the cut wins (no sliver of the base is left). Far from
/// the world's origin coordinates round coarser, so it grows with both.
fn cut_eps(t: f32, scale: f32) -> f32 {
    if t.is_finite() {
        1e-4 * t.abs().max(scale).max(1.0)
    } else {
        0.0
    }
}

/// A boundary event of the sweep.
#[derive(Clone, Copy)]
struct Ev {
    key: f32,
    b: bool,
    enter: bool,
    at: Bound,
    /// For a stretch of `a`, the stretch.
    of: Option<Piece>,
}

/// `a` op `b`, both sorted and disjoint; the result is too. A boundary
/// that comes from `b` in a subtraction faces the other way. `scale` is
/// the ray origin's largest coordinate (see [`cut_eps`]).
fn combine(a: &[Piece], b: &[Piece], op: Op, scale: f32) -> Vec<Piece> {
    let eps = |t: f32| cut_eps(t, scale);
    let mut evs: Vec<Ev> = Vec::with_capacity(2 * (a.len() + b.len()));
    for p in a {
        evs.push(Ev {
            key: p.enter.hit.t,
            b: false,
            enter: true,
            at: p.enter,
            of: Some(*p),
        });
        evs.push(Ev {
            key: p.exit.hit.t,
            b: false,
            enter: false,
            at: p.exit,
            of: Some(*p),
        });
    }
    // A cutter, grown a little (for ordering): stretches that then touch
    // become one.
    let grow = op == Op::Sub;
    let mut bs: Vec<(f32, f32, Bound, Bound)> = Vec::with_capacity(b.len());
    for p in b {
        let (mut k0, mut k1) = (p.enter.hit.t, p.exit.hit.t);
        if grow {
            k0 -= eps(k0);
            k1 += eps(k1);
        }
        match bs.last_mut() {
            Some(last) if k0 <= last.1 => {
                if k1 > last.1 {
                    last.1 = k1;
                    last.3 = p.exit;
                }
            }
            _ => bs.push((k0, k1, p.enter, p.exit)),
        }
    }
    for (k0, k1, e0, e1) in bs {
        evs.push(Ev {
            key: k0,
            b: true,
            enter: true,
            at: e0,
            of: None,
        });
        evs.push(Ev {
            key: k1,
            b: true,
            enter: false,
            at: e1,
            of: None,
        });
    }
    // Enters first on a tie: touching stretches join, with no gap.
    evs.sort_by(|x, y| x.key.total_cmp(&y.key).then(y.enter.cmp(&x.enter)));
    let (mut in_a, mut in_b) = (false, false);
    // The stretch of `a` the sweep is in.
    let mut a_now: Option<Piece> = None;
    let mut open: Option<Bound> = None;
    let mut out = Vec::new();
    for ev in evs {
        if ev.b {
            in_b = ev.enter;
        } else {
            in_a = ev.enter;
            a_now = ev.of.filter(|_| ev.enter);
        }
        let inside = match op {
            Op::Union => in_a || in_b,
            Op::Inter => in_a && in_b,
            Op::Sub => in_a && !in_b,
        };
        let mut at = ev.at;
        if op == Op::Sub && ev.b {
            at.hit.n = -at.hit.n;
            // A cutter flush against the base from outside (its face on
            // the base's, within the allowance) leaves the base's own
            // face there, not its own turned round.
            if let Some(ap) = a_now {
                let (e, x) = (ap.enter.hit.t, ap.exit.hit.t);
                if !ev.enter && at.hit.t <= e + eps(e) {
                    at = ap.enter;
                } else if ev.enter && at.hit.t >= x - eps(x) {
                    at = ap.exit;
                }
            }
        }
        if inside {
            if open.is_none() {
                open = Some(at);
            }
        } else if let Some(enter) = open.take()
            && at.hit.t > enter.hit.t
        {
            out.push(Piece { enter, exit: at });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(t0: f32, t1: f32, leaf: usize) -> Piece {
        let b = |t: f32, n: Vec3| Bound {
            hit: Hit {
                t,
                n,
                local: Vec3::ZERO,
                tag: 0,
            },
            leaf,
        };
        Piece {
            enter: b(t0, Vec3::NEG_X),
            exit: b(t1, Vec3::X),
        }
    }

    fn ts(ps: &[Piece]) -> Vec<(f32, f32, usize, usize)> {
        ps.iter()
            .map(|p| (p.enter.hit.t, p.exit.hit.t, p.enter.leaf, p.exit.leaf))
            .collect()
    }

    #[test]
    fn interval_set_operations() {
        let a = [piece(0.0, 4.0, 0), piece(6.0, 8.0, 0)];
        let b = [piece(2.0, 7.0, 1)];
        assert_eq!(ts(&combine(&a, &b, Op::Union, 0.0)), vec![(0.0, 8.0, 0, 0)]);
        assert_eq!(
            ts(&combine(&a, &b, Op::Inter, 0.0)),
            vec![(2.0, 4.0, 1, 0), (6.0, 7.0, 0, 1)]
        );
        let sub = combine(&a, &b, Op::Sub, 0.0);
        assert_eq!(ts(&sub), vec![(0.0, 2.0, 0, 1), (7.0, 8.0, 1, 0)]);
        // The cutter's faces turn round.
        assert_eq!(sub[0].exit.hit.n, Vec3::X);
        assert_eq!(sub[1].enter.hit.n, Vec3::NEG_X);
        // Endless stretches.
        let inf = [piece(1.0, f32::INFINITY, 2)];
        assert_eq!(ts(&combine(&a, &inf, Op::Sub, 0.0)), vec![(0.0, 1.0, 0, 2)]);
        assert_eq!(
            ts(&combine(&inf, &b, Op::Sub, 0.0)),
            vec![(1.0, 2.0, 2, 1), (7.0, f32::INFINITY, 1, 2)]
        );
    }

    /// A base stretch 4..8, leaf 0.
    fn a8() -> [Piece; 1] {
        [piece(4.0, 8.0, 0)]
    }

    #[test]
    fn coincident_cut_faces_leave_nothing() {
        let a = [piece(1.0, 3.0, 0)];
        // A cutter on the same faces, a rounding off either way.
        for (t0, t1) in [
            (1.0, 3.0),
            (1.0 + 1e-6, 3.0 - 1e-6),
            (1.0 - 1e-6, 3.0 + 1e-6),
        ] {
            let b = [piece(t0, t1, 1)];
            assert!(combine(&a, &b, Op::Sub, 0.0).is_empty(), "{t0} {t1}");
        }
        // A cutter flush against the base from outside leaves the base's
        // own faces at both ends (a glass base refracts in and out of
        // itself), a rounding off either way.
        for d in [0.0, 1e-6, -1e-6] {
            let before = [piece(1.0, 4.0 + d, 1)];
            assert_eq!(
                ts(&combine(&a8(), &before, Op::Sub, 0.0)),
                vec![(4.0, 8.0, 0, 0)],
                "{d}"
            );
            let sub = combine(&a8(), &before, Op::Sub, 0.0);
            assert_eq!(sub[0].enter.hit.n, Vec3::NEG_X, "the base's own, unturned");
            let after = [piece(8.0 + d, 10.0, 1)];
            assert_eq!(
                ts(&combine(&a8(), &after, Op::Sub, 0.0)),
                vec![(4.0, 8.0, 0, 0)],
                "{d}"
            );
            assert_eq!(combine(&a8(), &after, Op::Sub, 0.0)[0].exit.hit.n, Vec3::X);
        }
        // A cutter clearly into the base still makes the cut face.
        let into = [piece(1.0, 5.0, 1)];
        assert_eq!(
            ts(&combine(&a8(), &into, Op::Sub, 0.0)),
            vec![(5.0, 8.0, 1, 0)]
        );
        // From a ray origin far out, coordinates round coarsely: the tie
        // allowance grows with the origin, not only with t.
        let b = [piece(1.0 + 0.01, 3.0 - 0.01, 1)];
        assert_eq!(
            combine(&a, &b, Op::Sub, 0.0).len(),
            2,
            "slivers near the origin"
        );
        assert!(combine(&a, &b, Op::Sub, 1000.0).is_empty(), "none far out");
        // Touching joins leave no gap; touching overlaps, nothing.
        let b = [piece(3.0, 5.0, 1)];
        assert_eq!(ts(&combine(&a, &b, Op::Union, 0.0)), vec![(1.0, 5.0, 0, 1)]);
        assert!(combine(&a, &b, Op::Inter, 0.0).is_empty());
    }
}
