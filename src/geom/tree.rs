//! Trees: the trunk and branches as tapered 8-sided tubes, and leaves by
//! kind: low-poly blobs at the branch ends (leafy), stacked cones
//! (conifer) or long, thin fronds (palm). Every piece is closed, so each
//! part (bark, leaves) is. Leaf triangles are tagged [`LEAF`], bark
//! [`BARK`].

use std::f32::consts::{PI, TAU};

use glam::Vec3;

use crate::mesh::Mesh;
use crate::scene::{TreeKind, TreeSpec};

use super::rock::icosphere;

/// The tag of bark triangles.
pub const BARK: u8 = 0;
/// The tag of leaf triangles: they take the tree's `leaves` material.
pub const LEAF: u8 = 1;
/// The most triangles a tree has.
pub const MAX_TRIS: usize = 200_000;
/// Sides of a trunk or branch.
const SIDES: usize = 8;
/// Triangles in a leaf cluster (an icosphere subdivided once).
const CLUSTER_TRIS: usize = 80;

/// The tree `spec` describes: standing on y = 0, `spec.height` tall,
/// about the y axis; triangles wind counter-clockwise seen from outside.
/// Out-of-range numbers are held to the pill's ranges.
pub fn tree_mesh(spec: &TreeSpec) -> Mesh {
    let num = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
    let p = Params {
        h: num(spec.height, 0.1, 1000.0, 6.0),
        trunk: num(spec.trunk, 0.01, 100.0, 0.3),
        levels: spec.branches.clamp(1, 4) as usize,
        size: num(spec.leaf_size, 0.1, 5.0, 1.0),
        density: num(spec.leaf_density, 0.0, 1.0, 0.7),
    };
    let mut rng = Rng::new(spec.seed, spec.kind);
    let mut b = Build::default();
    match spec.kind {
        TreeKind::Leafy => leafy(&p, &mut rng, &mut b),
        TreeKind::Conifer => conifer(&p, &mut rng, &mut b),
        TreeKind::Palm => palm(&p, &mut rng, &mut b),
    }
    // Standing on y = 0 (a leaning trunk's foot dips a little) and
    // exactly `h` tall (the crown's top depends on the seed).
    let (lo, hi) =
        b.m.pos
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), q| (l.min(q.y), h.max(q.y)));
    if hi - lo > 1e-6 {
        let k = p.h / (hi - lo);
        for q in &mut b.m.pos {
            q.y -= lo;
            *q *= k;
        }
    }
    b.m
}

/// A spec's numbers, held in range.
struct Params {
    h: f32,
    trunk: f32,
    levels: usize,
    size: f32,
    density: f32,
}

/// A seeded stream of numbers in 0..1.
struct Rng(u32);

impl Rng {
    fn new(seed: u32, kind: TreeKind) -> Rng {
        let k: u32 = match kind {
            TreeKind::Leafy => 1,
            TreeKind::Conifer => 2,
            TreeKind::Palm => 3,
        };
        let s = seed.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B) ^ 0x2545_F491;
        let mut r = Rng(s.max(1));
        // Stir, so near seeds part ways at once.
        for _ in 0..4 {
            r.next();
        }
        r
    }

    fn next(&mut self) -> f32 {
        let s = &mut self.0;
        *s ^= *s << 13;
        *s ^= *s >> 17;
        *s ^= *s << 5;
        (*s >> 8) as f32 / (1u32 << 24) as f32
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }

    /// A point in the unit ball.
    fn ball(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.next(), self.next(), self.next()) * 2.0 - Vec3::ONE;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }
}

/// A mesh under way, a tag per triangle.
#[derive(Default)]
struct Build {
    m: Mesh,
}

impl Build {
    fn vert(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.m.pos.push(p);
        self.m.normal.push(n);
        self.m.pos.len() as u32 - 1
    }

    fn tri(&mut self, t: [u32; 3], tag: u8) {
        self.m.tri.push(t);
        self.m.tag.push(tag);
    }

    /// A triangle with its own corners and flat normal.
    fn flat(&mut self, p: [Vec3; 3], tag: u8) {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        let t = p.map(|q| self.vert(q, n));
        self.tri(t, tag);
    }

    /// A closed tube through centres `c` (at least two), `sides` round,
    /// each ring `r` = (across, up) radii: its across axis starts level,
    /// so a flattened one (a frond) lies flat. Capped at both ends.
    fn tube(&mut self, c: &[Vec3], r: &[(f32, f32)], sides: usize, tag: u8) {
        let n = c.len();
        let tangent = |i: usize| {
            let (a, b) = (c[i.saturating_sub(1)], c[(i + 1).min(n - 1)]);
            (b - a).normalize_or(Vec3::Y)
        };
        let t0 = tangent(0);
        let level = t0.cross(Vec3::Y);
        let mut across = if level.length() > 1e-3 {
            level.normalize()
        } else {
            t0.any_orthonormal_vector()
        };
        let mut rings: Vec<Vec<u32>> = Vec::with_capacity(n);
        for i in 0..n {
            let t = tangent(i);
            // Carried along the bend (parallel transport, by projection).
            across = (across - t * across.dot(t)).normalize_or(t.any_orthonormal_vector());
            let up = t.cross(across);
            let (rx, ry) = (r[i].0.max(1e-3), r[i].1.max(1e-3));
            let ring = (0..sides)
                .map(|j| {
                    let a = TAU * (j as f32 + 0.5) / sides as f32;
                    let (ca, sa) = (a.cos(), a.sin());
                    let p = c[i] + across * (ca * rx) + up * (sa * ry);
                    let nrm = (across * (ca * ry) + up * (sa * rx)).normalize_or(across);
                    self.vert(p, nrm)
                })
                .collect();
            rings.push(ring);
        }
        for i in 0..n - 1 {
            for j in 0..sides {
                let j1 = (j + 1) % sides;
                let (a, b) = (rings[i][j], rings[i][j1]);
                let (cc, d) = (rings[i + 1][j1], rings[i + 1][j]);
                self.tri([a, b, cc], tag);
                self.tri([a, cc, d], tag);
            }
        }
        // Caps: the end rings again, with the cap's own normal.
        for (k, i) in [(0, 0), (1, n - 1)] {
            let nrm = if k == 0 { -tangent(0) } else { tangent(n - 1) };
            let mid = self.vert(c[i], nrm);
            let ring: Vec<u32> = (0..sides)
                .map(|j| self.vert(self.m.pos[rings[i][j] as usize], nrm))
                .collect();
            for j in 0..sides {
                let (a, b) = (ring[j], ring[(j + 1) % sides]);
                self.tri(if k == 0 { [mid, b, a] } else { [mid, a, b] }, tag);
            }
        }
    }

    /// A low-poly leaf cluster: an icosphere subdivided once, `r` across,
    /// a little squat and lumpy.
    fn cluster(&mut self, centre: Vec3, r: f32, rng: &mut Rng, tag: u8) {
        let (pos, tri) = icosphere(1);
        let first = self.m.pos.len() as u32;
        for v in pos {
            let k = r * rng.range(0.82, 1.12);
            let p = centre + Vec3::new(v.x, v.y * 0.8, v.z) * k;
            self.vert(p, Vec3::new(v.x, v.y * 1.25, v.z).normalize());
        }
        for t in tri {
            self.tri(t.map(|i| first + i), tag);
        }
    }

    /// A conifer's tier: a jagged, flat-shaded cone on base centre `b`,
    /// `r` across and `h` tall, its underside drawn up into it.
    fn cone(&mut self, b: Vec3, r: f32, h: f32, rng: &mut Rng, tag: u8) {
        const SEGS: usize = 14;
        let twist = rng.next() * TAU;
        let ring: Vec<Vec3> = (0..SEGS)
            .map(|j| {
                let a = twist + TAU * j as f32 / SEGS as f32;
                let k = r * if j % 2 == 0 { 1.0 } else { 0.8 } * rng.range(0.88, 1.06);
                b + Vec3::new(a.cos() * k, -h * rng.range(0.0, 0.08), a.sin() * k)
            })
            .collect();
        let lean = Vec3::new(rng.range(-1.0, 1.0), 0.0, rng.range(-1.0, 1.0)) * (r * 0.05);
        let apex = b + Vec3::Y * h + lean;
        let under = b + Vec3::Y * (h * 0.15);
        for j in 0..SEGS {
            let (p, q) = (ring[j], ring[(j + 1) % SEGS]);
            // The ring runs x toward z: clockwise seen from above.
            self.flat([p, apex, q], tag);
            self.flat([under, p, q], tag);
        }
    }
}

/// A limb: a tube from `start` along `dir`, bending by `bend` (its tip
/// moves that much), `r` thick at the start and 0.6 of it at the tip.
#[derive(Clone, Copy)]
struct Limb {
    start: Vec3,
    dir: Vec3,
    len: f32,
    r: f32,
    bend: Vec3,
    level: usize,
}

impl Limb {
    fn at(&self, u: f32) -> Vec3 {
        self.start + self.dir * (self.len * u) + self.bend * (u * u)
    }

    fn radius(&self, u: f32) -> f32 {
        self.r * (1.0 - 0.4 * u)
    }

    fn draw(&self, b: &mut Build) {
        let rings = if self.level == 0 { 6 } else { 4 };
        let us: Vec<f32> = (0..rings).map(|i| i as f32 / (rings - 1) as f32).collect();
        let c: Vec<Vec3> = us.iter().map(|&u| self.at(u)).collect();
        let r: Vec<(f32, f32)> = us
            .iter()
            .map(|&u| (self.radius(u), self.radius(u)))
            .collect();
        b.tube(&c, &r, SIDES, BARK);
    }
}

/// A unit direction `angle` radians off `dir`, toward azimuth `az`.
fn tilt(dir: Vec3, az: f32, angle: f32) -> Vec3 {
    let side = Vec3::new(az.cos(), 0.0, az.sin());
    let side = (side - dir * side.dot(dir)).normalize_or(dir.any_orthonormal_vector());
    (dir * angle.cos() + side * angle.sin()).normalize()
}

/// A trunk branching `levels` times, 3 or 4 ways at each, with leaf
/// clusters along the last branches: 1 to 4 a branch by density.
fn leafy(p: &Params, rng: &mut Rng, b: &mut Build) {
    let trunk_len = p.h * 0.45;
    let lean = Vec3::new(rng.range(-0.06, 0.06), 1.0, rng.range(-0.06, 0.06)).normalize();
    let mut todo = vec![Limb {
        start: Vec3::ZERO,
        dir: lean,
        len: trunk_len,
        r: p.trunk,
        bend: Vec3::ZERO,
        level: 0,
    }];
    let mut tips = Vec::new();
    while let Some(l) = todo.pop() {
        l.draw(b);
        if l.level == p.levels {
            tips.push(l);
            continue;
        }
        let n = if rng.next() < 0.35 { 4 } else { 3 };
        let az0 = rng.next() * TAU;
        for j in 0..n {
            let (u, angle) = if l.level == 0 {
                let u = 0.62 + 0.38 * (j as f32 + rng.next()) / n as f32;
                (u, rng.range(40.0, 60.0).to_radians())
            } else {
                let u = 0.45 + 0.55 * (j as f32 + 0.5 + 0.5 * rng.next()) / n as f32;
                (u, rng.range(25.0, 45.0).to_radians())
            };
            let az = az0 + TAU * (j as f32 + rng.range(-0.2, 0.2)) / n as f32;
            let mut dir = (tilt(l.dir, az, angle) + Vec3::Y * 0.25).normalize();
            if dir.y < -0.1 {
                dir = Vec3::new(dir.x, -0.1, dir.z).normalize();
            }
            let len = l.len * if l.level == 0 { 0.62 } else { 0.72 } * rng.range(0.85, 1.1);
            let sag = rng.ball() * 0.12 - Vec3::Y * 0.05;
            todo.push(Limb {
                start: l.at(u),
                dir,
                len,
                r: (l.radius(u) * 0.62).max(p.h * 0.002),
                bend: sag * len,
                level: l.level + 1,
            });
        }
    }
    // As many clusters as asked, as far as the cap allows.
    let room = MAX_TRIS.saturating_sub(b.m.tri.len()) / CLUSTER_TRIS;
    let per = (1 + (p.density * 3.0).round() as usize).min(room / tips.len().max(1));
    for l in &tips {
        let r = p.size * 0.6 * l.len;
        for k in 0..per {
            let u = if k == 0 { 1.0 } else { rng.range(0.4, 1.0) };
            let mut c = l.at(u) + rng.ball() * (r * 0.5);
            c.y = c.y.max(r);
            b.cluster(c, r * rng.range(0.8, 1.15), rng, LEAF);
        }
    }
}

/// A straight, tapering trunk in stacked cones: 4 to 11 tiers by
/// branches and density, narrowing to the top.
fn conifer(p: &Params, rng: &mut Rng, b: &mut Build) {
    let top = p.h * 0.8;
    let c: Vec<Vec3> = (0..5).map(|i| Vec3::Y * (top * i as f32 / 4.0)).collect();
    let r: Vec<(f32, f32)> = (0..5)
        .map(|i| {
            let k = p.trunk * (1.0 - 0.7 * i as f32 / 4.0);
            (k, k)
        })
        .collect();
    b.tube(&c, &r, SIDES, BARK);
    let tiers = 3 + p.levels + (p.density * 4.0).round() as usize;
    let y0 = p.h * 0.18;
    let crown = p.h - y0;
    let r0 = p.h * 0.26 * p.size;
    for k in 0..tiers {
        let f = k as f32 / tiers as f32;
        let base = Vec3::Y * (y0 + crown * 0.78 * f);
        let tall = crown * (0.22 + 0.25 * (1.0 - f));
        let r = r0 * (1.0 - 0.85 * f) * rng.range(0.9, 1.1);
        b.cone(base, r, tall, rng, LEAF);
    }
}

/// A bent trunk with a crown of long, drooping fronds: thin closed
/// slabs, 5 to 12 a ring by density, in 1 to 4 rings by branches.
fn palm(p: &Params, rng: &mut Rng, b: &mut Build) {
    const RINGS: usize = 12;
    const SEGS: usize = 12;
    let tall = p.h * 0.8;
    let az = rng.next() * TAU;
    let side = Vec3::new(az.cos(), 0.0, az.sin()) * (p.h * rng.range(0.08, 0.2));
    let at = |u: f32| Vec3::Y * (tall * u) + side * (u * u);
    let us: Vec<f32> = (0..RINGS).map(|i| i as f32 / (RINGS - 1) as f32).collect();
    let c: Vec<Vec3> = us.iter().map(|&u| at(u)).collect();
    let r: Vec<(f32, f32)> = us
        .iter()
        .map(|&u| {
            // A swollen foot, then slimming.
            let k = p.trunk * (1.0 - 0.3 * u + 0.25 * (1.0 - u).powi(6));
            (k, k)
        })
        .collect();
    b.tube(&c, &r, SIDES, BARK);
    let head = at(1.0);
    let len = p.h * 0.42 * p.size;
    let per = 5 + (p.density * 7.0).round() as usize;
    for ring in 0..p.levels {
        let up = (50.0 - 22.0 * ring as f32).to_radians();
        let az0 = rng.next() * TAU;
        for f in 0..per {
            let a = az0 + TAU * (f as f32 + rng.range(-0.15, 0.15)) / per as f32;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let e = up + rng.range(-8.0, 8.0).to_radians();
            let l = len * rng.range(0.85, 1.1);
            let droop = rng.range(0.45, 0.65);
            let start = head + out * (p.trunk * 0.2);
            let c: Vec<Vec3> = (0..SEGS)
                .map(|s| {
                    let u = s as f32 / (SEGS - 1) as f32;
                    start
                        + out * (e.cos() * l * u)
                        + Vec3::Y * (e.sin() * l * u - droop * l * u * u)
                })
                .collect();
            let r: Vec<(f32, f32)> = (0..SEGS)
                .map(|s| {
                    let u = s as f32 / (SEGS - 1) as f32;
                    let w = l * 0.11 * (PI * (0.08 + 0.92 * u)).sin().max(0.0).powf(0.6);
                    (w + l * 0.01, l * 0.008)
                })
                .collect();
            b.tube(&c, &r, 4, LEAF);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::TreeKind;
    use glam::Vec3;
    use std::collections::HashMap;

    fn spec(kind: TreeKind) -> TreeSpec {
        TreeSpec {
            kind,
            ..TreeSpec::default()
        }
    }

    const KINDS: [TreeKind; 3] = [TreeKind::Leafy, TreeKind::Conifer, TreeKind::Palm];

    /// Every edge, after welding, is used once in each direction.
    fn assert_closed(m: &Mesh, what: &str) {
        let w: Vec<[i64; 3]> = m
            .pos
            .iter()
            .map(|p| [p.x, p.y, p.z].map(|c| (c * 1e5).round() as i64))
            .collect();
        let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
        for t in &m.tri {
            for k in 0..3 {
                let (a, b) = (w[t[k] as usize], w[t[(k + 1) % 3] as usize]);
                assert_ne!(a, b, "{what}: degenerate triangle {t:?}");
                *edges.entry((a, b)).or_default() += 1;
            }
        }
        assert!(!edges.is_empty(), "{what}: empty");
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "{what}: edge {a:?}->{b:?} used {n} times");
            assert_eq!(edges.get(&(b, a)), Some(&1), "{what}: open edge {a:?}");
        }
    }

    fn area(m: &Mesh) -> f32 {
        m.tri
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                (b - a).cross(c - a).length() / 2.0
            })
            .sum()
    }

    fn bounds(m: &Mesh) -> (Vec3, Vec3) {
        m.pos
            .iter()
            .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)))
    }

    /// Signed volume: positive when the faces look out.
    fn volume(m: &Mesh) -> f32 {
        m.tri
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    /// Each kind stands on the ground, as tall as asked, with its own
    /// outline: a leafy crown about as wide as it is tall, a narrow
    /// conifer, a palm's leaves all up top; and its share of leaves.
    #[test]
    fn three_kinds_shape() {
        for kind in KINDS {
            let s = spec(kind);
            let m = tree_mesh(&s);
            let what = format!("{kind:?}");
            assert_eq!(m.tag.len(), m.tri.len(), "{what}: a tag per triangle");
            assert_eq!(m.normal.len(), m.pos.len());
            let (lo, hi) = bounds(&m);
            assert!(lo.y.abs() < 1e-3, "{what}: stands on y = 0: {lo}");
            assert!((hi.y - s.height).abs() < 1e-3, "{what}: {hi} tall");
            let wide = (hi.x - lo.x).max(hi.z - lo.z) / s.height;
            let (bark, leaves) = (m.part(BARK), m.part(LEAF));
            // Each part is closed and looks out.
            assert_closed(&bark, &format!("{what} bark"));
            assert_closed(&leaves, &format!("{what} leaves"));
            assert!(volume(&bark) > 0.0 && volume(&leaves) > 0.0, "{what}");
            let share = area(&leaves) / area(&m);
            let (llo, _) = bounds(&leaves);
            eprintln!(
                "{what}: {} tris, width/height {wide:.2}, leaf share {share:.2}, leaves from {:.2}",
                m.tri.len(),
                llo.y / s.height
            );
            match kind {
                TreeKind::Leafy => {
                    assert!((0.5..1.3).contains(&wide), "{what}: width {wide}");
                    assert!((0.6..0.98).contains(&share), "{what}: share {share}");
                    assert!(llo.y > 0.25 * s.height, "{what}: leaves from {llo}");
                }
                TreeKind::Conifer => {
                    assert!((0.25..0.75).contains(&wide), "{what}: width {wide}");
                    assert!(share > 0.8, "{what}: share {share}");
                    assert!(llo.y > 0.05 * s.height, "{what}: leaves from {llo}");
                    // Narrower going up: the top fifth is slimmer than the
                    // bottom of the crown.
                    let reach = |y0: f32, y1: f32| {
                        leaves
                            .pos
                            .iter()
                            .filter(|p| p.y >= y0 && p.y <= y1)
                            .map(|p| (p.x * p.x + p.z * p.z).sqrt())
                            .fold(0.0, f32::max)
                    };
                    let h = s.height;
                    assert!(reach(0.8 * h, h) < 0.6 * reach(0.0, 0.4 * h));
                }
                TreeKind::Palm => {
                    assert!((0.5..1.6).contains(&wide), "{what}: width {wide}");
                    assert!((0.3..0.95).contains(&share), "{what}: share {share}");
                    assert!(llo.y > 0.4 * s.height, "{what}: leaves from {llo}");
                }
            }
        }
        // Kinds differ.
        let a = tree_mesh(&spec(TreeKind::Leafy));
        let b = tree_mesh(&spec(TreeKind::Conifer));
        assert_ne!(a.tri.len(), b.tri.len());
    }

    fn maxed(kind: TreeKind) -> TreeSpec {
        TreeSpec {
            kind,
            branches: 4,
            leaf_density: 1.0,
            leaf_size: 3.0,
            trunk: 2.0,
            height: 50.0,
            ..TreeSpec::default()
        }
    }

    #[test]
    fn generators_deterministic_and_bounded() {
        for kind in KINDS {
            let s = TreeSpec {
                seed: 42,
                ..spec(kind)
            };
            let (a, b) = (tree_mesh(&s), tree_mesh(&s));
            assert_eq!(a.pos, b.pos, "{kind:?}");
            assert_eq!(a.tri, b.tri);
            assert_eq!(a.tag, b.tag);
            let other = tree_mesh(&TreeSpec { seed: 43, ..s });
            assert_ne!(a.pos, other.pos, "{kind:?}: the seed changes it");
            // At the maxima, under the cap; at the minima, still a tree.
            let small = TreeSpec {
                branches: 1,
                leaf_density: 0.0,
                leaf_size: 0.2,
                trunk: 0.05,
                height: 0.5,
                ..spec(kind)
            };
            for s in [maxed(kind), small, spec(kind)] {
                let m = tree_mesh(&s);
                eprintln!(
                    "{kind:?} branches {} density {}: {} triangles",
                    s.branches,
                    s.leaf_density,
                    m.tri.len()
                );
                assert!(m.tri.len() <= MAX_TRIS, "{kind:?}: {}", m.tri.len());
                assert!(m.pos.iter().all(|p| p.is_finite()));
                assert!(m.normal.iter().all(|n| n.is_finite()));
                assert!(m.tri.iter().flatten().all(|&i| (i as usize) < m.pos.len()));
                let (lo, hi) = bounds(&m);
                assert!(lo.y.abs() < 1e-3 * s.height && (hi.y - s.height).abs() < 1e-3 * s.height);
                assert!(m.tag.contains(&LEAF) && m.tag.contains(&BARK));
                assert_closed(&m.part(BARK), "bark");
                assert_closed(&m.part(LEAF), "leaves");
            }
        }
        // Out-of-range numbers are held in range.
        let wild = TreeSpec {
            branches: 99,
            leaf_density: 7.0,
            leaf_size: -1.0,
            trunk: -3.0,
            height: f32::NAN,
            ..TreeSpec::default()
        };
        let m = tree_mesh(&wild);
        assert!(m.tri.len() <= MAX_TRIS && m.pos.iter().all(|p| p.is_finite()));
    }
}
