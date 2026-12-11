//! Rocks: a displaced, faceted icosphere, closed and outward-facing.

use std::collections::HashMap;

use glam::Vec3;

use crate::mesh::Mesh;
use crate::scene::RockSpec;
use crate::terrain::generate::seed_offset;
use crate::trace::noise::fbm;

/// Times the icosphere is subdivided: 2,562 vertices, 5,120 faces.
const SUBDIVISIONS: u32 = 4;
/// Cutting planes a rock's facets come from.
const CUTS: usize = 12;
/// How far the noise moves a vertex at full roughness.
const DISPLACE: f32 = 0.35;
/// Faces whose normals differ by more than this keep a crease (cosine of 30°).
const CREASE: f32 = 0.866_025_4;

/// The rock `spec` describes, about the origin and about 1 unit across
/// a radius; triangles wind counter-clockwise seen from outside.
pub fn rock_mesh(spec: &RockSpec) -> Mesh {
    let (mut pos, tri) = icosphere(SUBDIVISIONS);
    let rough = spec.roughness.clamp(0.0, 1.0);
    let sharp = spec.sharpness.clamp(0.0, 1.0);
    let off = seed_offset(spec.seed);
    for p in &mut pos {
        let d = fbm(off + *p * 2.0, 4) * DISPLACE * rough;
        *p *= 1.0 + d;
    }
    // Seeded cutting planes: (unit normal, distance).
    let mut s = spec.seed.wrapping_mul(0x9E37_79B9) ^ 0xC2B2_AE35;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s >> 8) as f32 / (1u32 << 24) as f32
    };
    let cuts: Vec<(Vec3, f32)> = (0..CUTS)
        .map(|_| {
            let z = next() * 2.0 - 1.0;
            let a = next() * std::f32::consts::TAU;
            let r = (1.0 - z * z).sqrt();
            (Vec3::new(r * a.cos(), z, r * a.sin()), 0.75 + next() * 0.15)
        })
        .collect();
    // Pulled along its own direction (a radial change keeps every face
    // facing out): to the plane that reaches in closest, by `sharp`.
    if sharp > 0.0 {
        for p in &mut pos {
            let r = p.length();
            let dir = *p / r;
            let cut = cuts
                .iter()
                .filter(|(n, _)| n.dot(dir) > 1e-3)
                .map(|(n, h)| h / n.dot(dir))
                .fold(r, f32::min);
            *p = dir * (r + (cut - r) * sharp);
        }
    }
    split(&pos, &tri)
}

/// A unit icosphere subdivided `n` times, wound counter-clockwise from
/// outside.
pub(crate) fn icosphere(n: u32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let mut pos: Vec<Vec3> = [
        (-1.0, t, 0.0),
        (1.0, t, 0.0),
        (-1.0, -t, 0.0),
        (1.0, -t, 0.0),
        (0.0, -1.0, t),
        (0.0, 1.0, t),
        (0.0, -1.0, -t),
        (0.0, 1.0, -t),
        (t, 0.0, -1.0),
        (t, 0.0, 1.0),
        (-t, 0.0, -1.0),
        (-t, 0.0, 1.0),
    ]
    .iter()
    .map(|&(x, y, z)| Vec3::new(x, y, z).normalize())
    .collect();
    let mut tri: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..n {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut half = |pos: &mut Vec<Vec3>, a: u32, b: u32| {
            *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                pos.push(((pos[a as usize] + pos[b as usize]) / 2.0).normalize());
                pos.len() as u32 - 1
            })
        };
        let mut next = Vec::with_capacity(tri.len() * 4);
        for [a, b, c] in tri {
            let (ab, bc, ca) = (
                half(&mut pos, a, b),
                half(&mut pos, b, c),
                half(&mut pos, c, a),
            );
            next.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        tri = next;
    }
    (pos, tri)
}

/// The mesh of `pos` and `tri` with a vertex per face corner group: the
/// corners at a point whose faces lean within 30° of each other share a
/// vertex (and a smooth normal), so creases stay sharp and the rest soft.
/// Positions are untouched, so the surface stays closed.
fn split(pos: &[Vec3], tri: &[[u32; 3]]) -> Mesh {
    // Face normals scaled by area.
    let face: Vec<Vec3> = tri
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| pos[i as usize]);
            (b - a).cross(c - a)
        })
        .collect();
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); pos.len()];
    for (f, t) in tri.iter().enumerate() {
        for &i in t {
            at[i as usize].push(f);
        }
    }
    let mut m = Mesh::default();
    let mut corner = vec![[0u32; 3]; tri.len()];
    for (v, faces) in at.iter().enumerate() {
        // Clusters: the face that opened it, and its sum of normals.
        let mut groups: Vec<(Vec3, Vec3, u32)> = Vec::new();
        for &f in faces {
            let n = face[f].normalize_or_zero();
            let g = match groups.iter().position(|g| g.0.dot(n) >= CREASE) {
                Some(g) => g,
                None => {
                    groups.push((n, Vec3::ZERO, 0));
                    groups.len() - 1
                }
            };
            groups[g].1 += face[f];
            for (k, &i) in tri[f].iter().enumerate() {
                if i as usize == v {
                    corner[f][k] = g as u32;
                }
            }
        }
        let first = m.pos.len() as u32;
        for g in &mut groups {
            m.pos.push(pos[v]);
            m.normal.push(g.1.normalize_or_zero());
            g.2 = first + (m.pos.len() as u32 - 1 - first);
        }
        for &f in faces {
            for (k, &i) in tri[f].iter().enumerate() {
                if i as usize == v {
                    corner[f][k] = groups[corner[f][k] as usize].2;
                }
            }
        }
    }
    m.tri = corner;
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(seed: u32, roughness: f32, sharpness: f32) -> RockSpec {
        RockSpec {
            seed,
            roughness,
            sharpness,
        }
    }

    fn volume(m: &Mesh) -> f32 {
        m.tri
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    /// Every edge, after welding, is used once in each direction.
    fn assert_closed(m: &Mesh) {
        let w: Vec<[i64; 3]> = m
            .pos
            .iter()
            .map(|p| [p.x, p.y, p.z].map(|c| (c * 1e5).round() as i64))
            .collect();
        let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
        for t in &m.tri {
            for k in 0..3 {
                let (a, b) = (w[t[k] as usize], w[t[(k + 1) % 3] as usize]);
                assert_ne!(a, b, "degenerate triangle {t:?}");
                *edges.entry((a, b)).or_default() += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "edge {a:?}->{b:?} used {n} times");
            assert_eq!(edges.get(&(b, a)), Some(&1), "open edge {a:?}");
        }
    }

    #[test]
    fn rock_closed_and_outward() {
        for (r, s) in [(0.6, 0.4), (0.0, 0.0), (1.0, 1.0), (1.0, 0.0)] {
            let m = rock_mesh(&spec(7, r, s));
            assert_closed(&m);
            assert!(volume(&m) > 0.5, "inside out or tiny: {}", volume(&m));
            // Faces look away from the middle.
            let (mut area, mut folded) = (0.0, 0.0);
            for t in &m.tri {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                let n = (b - a).cross(c - a);
                area += n.length();
                if n.dot(a + b + c) <= 0.0 {
                    folded += n.length();
                }
            }
            assert!(folded == 0.0, "folded {folded} of {area} ({r} {s})");
            // The stored normals agree with their faces.
            for t in &m.tri {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                let n = (b - a).cross(c - a).normalize();
                if n.dot(a + b + c) <= 0.0 {
                    continue;
                }
                for &i in t {
                    assert!(m.normal[i as usize].dot(n) > 0.5);
                }
            }
            assert!(m.tri.iter().flatten().all(|&i| (i as usize) < m.pos.len()));
        }
    }

    #[test]
    fn generators_deterministic_and_bounded() {
        let a = rock_mesh(&spec(42, 0.8, 0.5));
        let b = rock_mesh(&spec(42, 0.8, 0.5));
        assert_eq!(a.pos, b.pos);
        assert_eq!(a.tri, b.tri);
        assert_ne!(a.pos, rock_mesh(&spec(43, 0.8, 0.5)).pos);
        for seed in [0, 1, 9999] {
            let m = rock_mesh(&spec(seed, 1.0, 1.0));
            assert!(m.pos.iter().all(|p| p.is_finite() && p.length() < 1.5));
            assert!(m.normal.iter().all(|n| n.is_finite()));
            // Under the cap (5,120 faces).
            assert!(m.tri.len() <= 5_120 && m.pos.len() < 20_000);
        }
        // A smooth, unrough rock is the unit sphere.
        let m = rock_mesh(&spec(3, 0.0, 0.0));
        assert!(m.pos.iter().all(|p| (p.length() - 1.0).abs() < 1e-4));
    }

    /// The share of neighbouring faces (by shared welded edge) that are
    /// coplanar: flat facets raise it.
    fn flat_share(m: &Mesh) -> f32 {
        let key = |p: Vec3| [p.x, p.y, p.z].map(|c| (c * 1e5).round() as i64);
        let mut by_edge: HashMap<([i64; 3], [i64; 3]), Vec3> = HashMap::new();
        let normals: Vec<Vec3> = m
            .tri
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                (b - a).cross(c - a).normalize_or_zero()
            })
            .collect();
        for (t, n) in m.tri.iter().zip(&normals) {
            for k in 0..3 {
                let (a, b) = (
                    key(m.pos[t[k] as usize]),
                    key(m.pos[t[(k + 1) % 3] as usize]),
                );
                by_edge.insert((a, b), *n);
            }
        }
        let (mut flat, mut all) = (0, 0);
        for (&(a, b), n) in &by_edge {
            if let Some(o) = by_edge.get(&(b, a)) {
                all += 1;
                flat += usize::from(n.dot(*o) > 0.9999);
            }
        }
        flat as f32 / all as f32
    }

    #[test]
    fn sharpness_makes_flat_facets() {
        let soft = flat_share(&rock_mesh(&spec(5, 0.6, 0.0)));
        let mid = flat_share(&rock_mesh(&spec(5, 0.6, 0.5)));
        let hard = flat_share(&rock_mesh(&spec(5, 0.6, 1.0)));
        assert!(soft < 0.05, "{soft}");
        assert!(mid > soft && hard > mid, "{soft} {mid} {hard}");
        assert!(hard > 0.3, "{hard}");
    }
}
