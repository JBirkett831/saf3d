//! A bounding volume hierarchy over a triangle mesh, for ray tracing.
//!
//! Built by binned SAH (12 bins on each axis, at most 4 triangles a leaf),
//! with every node in one `Vec`. Rays are object-space and need not be
//! unit; `t` is in units of the ray's direction, as for the primitives.
//!
//! The BVH keeps only its nodes and the leaf order of the triangles; the
//! mesh it was built from is passed back in to every query.

use glam::Vec3;

use crate::mesh::Mesh;
use crate::trace::{Hit, Ray, Span};

const BINS: usize = 12;
const LEAF_MAX: usize = 4;
/// Below this depth splits are chosen by SAH; deeper ones halve the
/// triangles, so the tree stays shallower than `STACK`.
const SAH_DEPTH: u32 = 64;
const STACK: usize = 128;
/// Node boxes grow by this share of their coordinates' size, so rounding
/// never culls a triangle hit on a box face.
const PAD: f32 = 4e-6;
/// Crossings this close (relative) on the same side count once: a ray
/// through a shared edge hits both triangles.
const SAME_T: f32 = 1e-6;

/// `count == 0`: an inner node with children `first` and `first + 1`.
/// Otherwise a leaf of `count` triangles from `first`.
#[derive(Clone, Copy, Debug)]
struct Node {
    min: Vec3,
    max: Vec3,
    first: u32,
    count: u32,
}

/// Ray queries over one triangle mesh in object space. Every query takes
/// that same mesh.
#[derive(Clone, Debug, Default)]
pub struct Bvh {
    nodes: Vec<Node>,
    /// Indices into the mesh's `tri`, in leaf order.
    order: Vec<u32>,
}

/// A triangle's box, while building.
#[derive(Clone, Copy)]
struct Item {
    min: Vec3,
    max: Vec3,
    tri: u32,
}

impl Item {
    fn centre(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
}

#[derive(Clone, Copy)]
struct Bin {
    min: Vec3,
    max: Vec3,
    n: u32,
}

const EMPTY_BIN: Bin = Bin {
    min: Vec3::INFINITY,
    max: Vec3::NEG_INFINITY,
    n: 0,
};

fn area(min: Vec3, max: Vec3) -> f32 {
    let d = (max - min).max(Vec3::ZERO);
    2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
}

fn bin_of(c: f32, lo: f32, k: f32) -> usize {
    (((c - lo) * k) as usize).min(BINS - 1)
}

/// Splits `s` in place and returns the size of the first part, or `None`
/// to make it a leaf (only when it has at most `LEAF_MAX` triangles).
fn split(
    s: &mut [Item],
    bmin: Vec3,
    bmax: Vec3,
    cmin: Vec3,
    cmax: Vec3,
    depth: u32,
) -> Option<usize> {
    let n = s.len();
    if n <= 1 {
        return None;
    }
    let ext = cmax - cmin;
    if depth < SAH_DEPTH {
        // (cost, axis, first bin of the right side)
        let mut best: Option<(f32, usize, usize)> = None;
        for axis in 0..3 {
            if ext[axis] <= 0.0 || !ext[axis].is_finite() {
                continue;
            }
            let k = BINS as f32 / ext[axis];
            let mut bins = [EMPTY_BIN; BINS];
            for it in s.iter() {
                let b = &mut bins[bin_of(it.centre()[axis], cmin[axis], k)];
                b.min = b.min.min(it.min);
                b.max = b.max.max(it.max);
                b.n += 1;
            }
            // Right-hand sums for splits before bin i.
            let mut right = [(0.0f32, 0u32); BINS];
            let (mut rmin, mut rmax, mut rn) = (Vec3::INFINITY, Vec3::NEG_INFINITY, 0);
            for i in (1..BINS).rev() {
                rmin = rmin.min(bins[i].min);
                rmax = rmax.max(bins[i].max);
                rn += bins[i].n;
                right[i] = (area(rmin, rmax), rn);
            }
            let (mut lmin, mut lmax, mut ln) = (Vec3::INFINITY, Vec3::NEG_INFINITY, 0);
            for i in 1..BINS {
                lmin = lmin.min(bins[i - 1].min);
                lmax = lmax.max(bins[i - 1].max);
                ln += bins[i - 1].n;
                let (ra, rn) = right[i];
                if ln == 0 || rn == 0 {
                    continue;
                }
                let cost = area(lmin, lmax) * ln as f32 + ra * rn as f32;
                if best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, axis, i));
                }
            }
        }
        let a = area(bmin, bmax);
        if let Some((cost, axis, at)) = best {
            // A traversal step is costed as two triangle tests: fuller leaves,
            // a quarter fewer nodes, no slower to trace.
            let split_cost = 2.0 * a + cost;
            if n > LEAF_MAX || split_cost < a * n as f32 {
                let k = BINS as f32 / ext[axis];
                let mid = partition(s, |it| bin_of(it.centre()[axis], cmin[axis], k) < at);
                if mid > 0 && mid < n {
                    return Some(mid);
                }
            }
        }
    }
    if n <= LEAF_MAX {
        return None;
    }
    // Halve by count along the widest spread of centres.
    let axis = if ext.x >= ext.y && ext.x >= ext.z {
        0
    } else if ext.y >= ext.z {
        1
    } else {
        2
    };
    let mid = n / 2;
    s.select_nth_unstable_by(mid, |a, b| a.centre()[axis].total_cmp(&b.centre()[axis]));
    Some(mid)
}

/// Moves the items where `left` holds to the front; returns how many.
fn partition(s: &mut [Item], left: impl Fn(&Item) -> bool) -> usize {
    let mut i = 0;
    for j in 0..s.len() {
        if left(&s[j]) {
            s.swap(i, j);
            i += 1;
        }
    }
    i
}

/// Triangle `t`'s box, or `None` if a corner is missing or not finite
/// (the BVH leaves such triangles out).
fn tri_box(mesh: &Mesh, t: &[u32; 3]) -> Option<(Vec3, Vec3)> {
    let [a, b, c] = t.map(|v| mesh.pos.get(v as usize).copied());
    let (a, b, c) = (a?, b?, c?);
    (a.is_finite() && b.is_finite() && c.is_finite()).then(|| (a.min(b).min(c), a.max(b).max(c)))
}

/// A node box, grown by `PAD`.
fn padded(min: Vec3, max: Vec3) -> (Vec3, Vec3) {
    let pad = min.abs().max(max.abs()).max_element() * PAD + f32::MIN_POSITIVE;
    (min - Vec3::splat(pad), max + Vec3::splat(pad))
}

/// The box `Bvh::new(mesh).bounds()` gives, without building it.
pub fn mesh_bounds(mesh: &Mesh) -> (Vec3, Vec3) {
    mesh.tri
        .iter()
        .filter_map(|t| tri_box(mesh, t))
        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
        .map_or((Vec3::ZERO, Vec3::ZERO), |(a, b)| padded(a, b))
}

impl Bvh {
    pub fn new(mesh: &Mesh) -> Bvh {
        let mut items: Vec<Item> = mesh
            .tri
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let (min, max) = tri_box(mesh, t)?;
                Some(Item {
                    min,
                    max,
                    tri: i as u32,
                })
            })
            .collect();
        if items.is_empty() {
            return Bvh::default();
        }
        let empty = Node {
            min: Vec3::ZERO,
            max: Vec3::ZERO,
            first: 0,
            count: 0,
        };
        let mut nodes = vec![empty];
        // (node, items range, depth)
        let mut todo = vec![(0usize, 0usize, items.len(), 0u32)];
        while let Some((ni, lo, hi, depth)) = todo.pop() {
            let s = &mut items[lo..hi];
            let (mut bmin, mut bmax) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            let (mut cmin, mut cmax) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            for it in s.iter() {
                bmin = bmin.min(it.min);
                bmax = bmax.max(it.max);
                let c = it.centre();
                cmin = cmin.min(c);
                cmax = cmax.max(c);
            }
            (nodes[ni].min, nodes[ni].max) = padded(bmin, bmax);
            match split(s, bmin, bmax, cmin, cmax, depth) {
                None => {
                    nodes[ni].first = lo as u32;
                    nodes[ni].count = (hi - lo) as u32;
                }
                Some(mid) => {
                    let left = nodes.len();
                    nodes.push(empty);
                    nodes.push(empty);
                    nodes[ni].first = left as u32;
                    todo.push((left + 1, lo + mid, hi, depth + 1));
                    todo.push((left, lo, lo + mid, depth + 1));
                }
            }
        }
        nodes.shrink_to_fit();
        let order = items.iter().map(|it| it.tri).collect();
        Bvh { nodes, order }
    }

    /// Every stretch of the ray's whole line inside the mesh, sorted. A
    /// crossing enters where the triangle faces against the ray. Nested
    /// enters (overlapping parts) join one span; an exit with nothing open
    /// is dropped, and an enter left open at the end gets `exit: None`.
    pub fn spans(&self, mesh: &Mesh, ray: &Ray) -> Vec<Span> {
        let mut xs: Vec<(Hit, bool)> = Vec::new();
        self.walk(mesh, ray, f32::NEG_INFINITY, f32::INFINITY, |i, t, u, v| {
            xs.push(hit(mesh, i, ray, t, u, v));
            None
        });
        xs.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
        xs.dedup_by(|b, a| a.1 == b.1 && (b.0.t - a.0.t).abs() <= SAME_T * (1.0 + a.0.t.abs()));
        let mut out = Vec::new();
        let mut depth = 0u32;
        let mut open = None;
        for (h, exit) in xs {
            if !exit {
                if depth == 0 {
                    open = Some(h);
                }
                depth += 1;
            } else if depth > 0 {
                depth -= 1;
                if depth == 0
                    && let Some(enter) = open.take()
                {
                    out.push(Span {
                        enter,
                        exit: Some(h),
                    });
                }
            }
        }
        if let Some(enter) = open {
            out.push(Span { enter, exit: None });
        }
        out
    }

    /// The nearest crossing with `t` in (t_min, t_max), and whether the ray
    /// was leaving the mesh there (`n·d > 0`).
    pub fn first(&self, mesh: &Mesh, ray: &Ray, t_min: f32, t_max: f32) -> Option<(Hit, bool)> {
        let mut best = None;
        self.walk(mesh, ray, t_min, t_max, |i, t, u, v| {
            best = Some((i, t, u, v));
            Some(t)
        });
        best.map(|(i, t, u, v)| hit(mesh, i, ray, t, u, v))
    }

    /// The mesh's box (zero for an empty mesh).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.nodes
            .first()
            .map_or((Vec3::ZERO, Vec3::ZERO), |n| (n.min, n.max))
    }

    /// Visits every triangle crossing with `t` in (t_min, t_max), near boxes
    /// first. `found(tri, t, u, v)` (`tri` indexes `mesh.tri`) may return a
    /// new, smaller `t_max`.
    fn walk(
        &self,
        mesh: &Mesh,
        ray: &Ray,
        t_min: f32,
        mut t_max: f32,
        mut found: impl FnMut(u32, f32, f32, f32) -> Option<f32>,
    ) {
        if self.nodes.is_empty() {
            return;
        }
        let inv = ray.d.recip();
        let slab = |n: &Node, t_max: f32| -> Option<f32> {
            let a = (n.min - ray.o) * inv;
            let b = (n.max - ray.o) * inv;
            let near = a.min(b).max_element().max(t_min);
            let far = a.max(b).min_element().min(t_max);
            (near <= far).then_some(near)
        };
        if slab(&self.nodes[0], t_max).is_none() {
            return;
        }
        let mut stack = [(0u32, 0.0f32); STACK];
        let mut sp = 0;
        let mut node = 0u32;
        loop {
            let n = &self.nodes[node as usize];
            if n.count > 0 {
                for i in n.first..n.first + n.count {
                    let k = self.order[i as usize];
                    let [a, b, c] = mesh.tri[k as usize].map(|v| mesh.pos[v as usize]);
                    if let Some((t, u, v)) = mt(ray.o, ray.d, a, b, c)
                        && t > t_min
                        && t < t_max
                        && let Some(m) = found(k, t, u, v)
                    {
                        t_max = m;
                    }
                }
            } else {
                let (l, r) = (n.first, n.first + 1);
                let tl = slab(&self.nodes[l as usize], t_max);
                let tr = slab(&self.nodes[r as usize], t_max);
                match (tl, tr) {
                    (Some(a), Some(b)) => {
                        let ((near, _), far) = if a <= b {
                            ((l, a), (r, b))
                        } else {
                            ((r, b), (l, a))
                        };
                        stack[sp] = far;
                        sp += 1;
                        node = near;
                        continue;
                    }
                    (Some(_), None) => {
                        node = l;
                        continue;
                    }
                    (None, Some(_)) => {
                        node = r;
                        continue;
                    }
                    (None, None) => {}
                }
            }
            loop {
                if sp == 0 {
                    return;
                }
                sp -= 1;
                let (next, near) = stack[sp];
                if near <= t_max {
                    node = next;
                    break;
                }
            }
        }
    }
}

/// The hit on `mesh` triangle `i`, and whether it is an exit. The normal
/// is interpolated from the vertex normals (when the mesh has one per
/// vertex), but kept on the same side of the ray as the triangle's own.
fn hit(mesh: &Mesh, i: u32, ray: &Ray, t: f32, u: f32, v: f32) -> (Hit, bool) {
    let [a, b, c] = mesh.tri[i as usize];
    let [pa, pb, pc] = [a, b, c].map(|k| mesh.pos[k as usize]);
    let g = (pb - pa).cross(pc - pa).normalize_or(Vec3::Z);
    let gd = g.dot(ray.d);
    let n = if mesh.normal.len() != mesh.pos.len() {
        g
    } else {
        let [na, nb, nc] = [a, b, c].map(|k| mesh.normal[k as usize]);
        let s = (na * (1.0 - u - v) + nb * u + nc * v).normalize_or(g);
        if (s.dot(ray.d) > 0.0) == (gd > 0.0) {
            s
        } else {
            g
        }
    };
    (
        Hit {
            t,
            n,
            local: ray.at(t),
            tag: mesh.tag.get(i as usize).copied().unwrap_or(0),
        },
        gd > 0.0,
    )
}

/// Möller–Trumbore over the whole line: (t, u, v), or `None` if the line
/// misses triangle a b c or runs parallel to it.
fn mt(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, f32, f32)> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    t.is_finite().then_some((t, u, v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::extrude::extrude;
    use crate::geom::outline::text_outline;
    use crate::scene::text::TextSpec;

    fn text_mesh(s: &str) -> Mesh {
        let spec = TextSpec {
            text: s.to_string(),
            ..TextSpec::default()
        };
        extrude(&text_outline(&spec), spec.depth, spec.front, spec.back)
    }

    #[test]
    fn bvh_matches_brute_force() {
        let mesh = text_mesh("Saf3D");
        assert!(mesh.tri.len() > 1000, "{} triangles", mesh.tri.len());
        let bvh = Bvh::new(&mesh);
        let (lo, hi) = bvh.bounds();
        let (c, ext) = ((lo + hi) * 0.5, hi - lo);
        let mut seed = 0x2545_f491_u32;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        let mut hits = 0;
        for i in 0..500 {
            let dir = Vec3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5).normalize_or(Vec3::Z);
            let o = c + dir * ext.length() * 1.5;
            let target = lo + ext * Vec3::new(rnd(), rnd(), rnd());
            // Some rays are not unit, as object-space rays aren't.
            let k = if i % 3 == 0 { 0.37 } else { 1.0 };
            let ray = Ray {
                o,
                d: (target - o).normalize() * k,
            };
            let brute = mesh
                .tri
                .iter()
                .filter_map(|t| {
                    let [a, b, c] = t.map(|v| mesh.pos[v as usize]);
                    mt(ray.o, ray.d, a, b, c).map(|h| h.0)
                })
                .filter(|t| *t > 0.0)
                .min_by(f32::total_cmp);
            let got = bvh.first(&mesh, &ray, 0.0, f32::INFINITY).map(|(h, _)| h.t);
            match (brute, got) {
                (None, None) => {}
                (Some(a), Some(b)) => {
                    assert!((a - b).abs() <= 1e-4, "ray {i}: brute {a}, bvh {b}");
                    hits += 1;
                }
                _ => panic!("ray {i}: brute {brute:?}, bvh {got:?}"),
            }
        }
        assert!(hits > 100, "only {hits} hits");
    }

    #[test]
    fn bvh_first_reports_inside_and_unit_normals() {
        let mesh = text_mesh("O");
        let bvh = Bvh::new(&mesh);
        let (lo, hi) = bvh.bounds();
        // Straight in through the left side of the ring, from the front.
        let x = lo.x + 0.05;
        let ray = Ray {
            o: Vec3::new(x, (lo.y + hi.y) * 0.5, 5.0),
            d: Vec3::NEG_Z,
        };
        let (h, inside) = bvh.first(&mesh, &ray, 0.0, f32::INFINITY).unwrap();
        assert!(!inside);
        assert!((h.t - (5.0 - hi.z)).abs() < 1e-3, "{}", h.t);
        assert!((h.n.length() - 1.0).abs() < 1e-4 && h.n.dot(ray.d) < 0.0);
        assert!((h.local - ray.at(h.t)).length() < 1e-5);
        let (h2, inside) = bvh.first(&mesh, &ray, h.t + 1e-4, f32::INFINITY).unwrap();
        assert!(inside && h2.n.dot(ray.d) > 0.0);
        assert!((h2.t - (5.0 - lo.z)).abs() < 1e-3, "{}", h2.t);
        assert!(bvh.first(&mesh, &ray, 0.0, h.t - 1e-3).is_none());
    }

    #[test]
    fn bvh_spans_pair_for_closed_mesh() {
        let mesh = text_mesh("O");
        let bvh = Bvh::new(&mesh);
        let (lo, hi) = bvh.bounds();
        // From the front left, shallowly across the ring and its hole, staying
        // inside the depth: in and out of the left side, then the right.
        let y = (lo.y + hi.y) * 0.5;
        let ray = Ray {
            o: Vec3::new(lo.x - 1.0, y, 0.1),
            d: Vec3::new(1.0, 0.0, -0.2 / (hi.x - lo.x + 2.0)).normalize(),
        };
        let spans = bvh.spans(&mesh, &ray);
        assert_eq!(spans.len(), 2, "{spans:?}");
        for s in &spans {
            let exit = s.exit.expect("closed mesh: every span exits");
            assert!(s.enter.t < exit.t);
            assert!(s.enter.n.dot(ray.d) < 0.0 && exit.n.dot(ray.d) > 0.0);
        }
        assert!(spans[0].exit.unwrap().t < spans[1].enter.t);
        // Through the hole only, front to back: nothing.
        let hole = Ray {
            o: Vec3::new((lo.x + hi.x) * 0.5, y, 5.0),
            d: Vec3::NEG_Z,
        };
        assert!(bvh.spans(&mesh, &hole).is_empty());
    }

    #[test]
    fn open_mesh_leftover_enter_has_no_exit() {
        // One triangle facing +z: an enter with nothing after it.
        let mesh = Mesh {
            pos: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normal: vec![Vec3::Z; 3],
            tri: vec![[0, 1, 2]],
            uv: Vec::new(),
            tag: Vec::new(),
        };
        let bvh = Bvh::new(&mesh);
        let ray = Ray {
            o: Vec3::new(0.2, 0.2, 1.0),
            d: Vec3::NEG_Z,
        };
        let spans = bvh.spans(&mesh, &ray);
        assert_eq!(spans.len(), 1);
        assert!(spans[0].exit.is_none());
        // Seen from behind: a stray exit, which makes no span.
        let back = Ray {
            o: Vec3::new(0.2, 0.2, -1.0),
            d: Vec3::Z,
        };
        assert!(bvh.spans(&mesh, &back).is_empty());
        let (_, inside) = bvh.first(&mesh, &back, 0.0, f32::INFINITY).unwrap();
        assert!(inside);
    }

    #[test]
    fn bvh_hit_carries_tag() {
        // Two triangles side by side, tagged 0 and 1; and the same mesh untagged.
        let mut mesh = Mesh {
            pos: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(3.0, 0.0, 0.0),
                Vec3::new(4.0, 0.0, 0.0),
                Vec3::new(3.0, 1.0, 0.0),
            ],
            normal: Vec::new(),
            tri: vec![[0, 1, 2], [3, 4, 5]],
            uv: Vec::new(),
            tag: vec![0, 1],
        };
        let at = |x: f32| Ray {
            o: Vec3::new(x, 0.2, 1.0),
            d: Vec3::NEG_Z,
        };
        let bvh = Bvh::new(&mesh);
        let tag = |m: &Mesh, x| bvh.first(m, &at(x), 0.0, f32::INFINITY).unwrap().0.tag;
        assert_eq!(tag(&mesh, 0.2), 0);
        assert_eq!(tag(&mesh, 3.2), 1);
        assert_eq!(bvh.spans(&mesh, &at(3.2))[0].enter.tag, 1);
        mesh.tag.clear();
        assert_eq!(tag(&mesh, 3.2), 0);
    }

    #[test]
    fn bvh_tags_survive_leaf_reordering() {
        // 32 triangles along x, tags 0..4 scrambled; the ray hits each.
        let n = 32usize;
        let mut mesh = Mesh::default();
        for i in 0..n {
            let x = ((i * 7) % 32) as f32 * 2.0;
            let b = mesh.pos.len() as u32;
            mesh.pos.extend([
                Vec3::new(x, 0.0, 0.0),
                Vec3::new(x + 1.0, 0.0, 0.0),
                Vec3::new(x, 1.0, 0.0),
            ]);
            mesh.tri.push([b, b + 1, b + 2]);
            mesh.tag.push(((i * 7) % 5) as u8);
        }
        let bvh = Bvh::new(&mesh);
        let identity: Vec<u32> = (0..n as u32).collect();
        assert_ne!(
            bvh.order, identity,
            "leaf order must differ from triangle order"
        );
        for i in (0..n).rev() {
            let ray = Ray {
                o: Vec3::new(((i * 7) % 32) as f32 * 2.0 + 0.2, 0.2, 1.0),
                d: Vec3::NEG_Z,
            };
            let h = bvh.first(&mesh, &ray, 0.0, f32::INFINITY).unwrap().0;
            assert_eq!(h.tag, ((i * 7) % 5) as u8, "triangle {i}");
        }
    }

    #[test]
    fn empty_mesh_never_hits() {
        let mesh = Mesh::default();
        let bvh = Bvh::new(&mesh);
        let ray = Ray {
            o: Vec3::Z,
            d: Vec3::NEG_Z,
        };
        assert!(bvh.first(&mesh, &ray, 0.0, f32::INFINITY).is_none());
        assert!(bvh.spans(&mesh, &ray).is_empty());
        assert_eq!(bvh.bounds(), (Vec3::ZERO, Vec3::ZERO));
    }
}
