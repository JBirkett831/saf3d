//! The mesh of a fused set of blobs, for the preview and export: marching
//! cubes over a 48³ grid of the blobs' box (each cube cut into six
//! tetrahedra the same way, so neighbours agree and the mesh is closed),
//! with normals from the field's gradient.

use crate::mesh::Mesh;
use crate::trace::blob::{Blobs, LEVEL};
use glam::Vec3;

/// Cubes along each side of the grid.
pub const CELLS: usize = 48;

/// The six tetrahedra of a cube, by corner (bit 1 is +x, 2 is +y, 4 is
/// +z): each runs from corner 0 to corner 7 along the cube's edges.
const TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 1, 5, 7],
    [0, 2, 3, 7],
    [0, 2, 6, 7],
    [0, 4, 5, 7],
    [0, 4, 6, 7],
];

/// The surface of `b`'s field, in its parent's space; triangles wind
/// counter-clockwise seen from outside. Empty when the field never
/// reaches the surface.
pub fn blob_mesh(b: &Blobs) -> Mesh {
    let mut m = Mesh::default();
    let (lo, hi) = b.bounds();
    if b.is_empty() || (hi - lo).min_element() <= 0.0 {
        return m;
    }
    // A cube of room each side: the grid's rim is outside.
    let cell = (hi - lo) / (CELLS - 2) as f32;
    let origin = lo - cell;
    let n = CELLS + 1;
    let at = |i: usize, j: usize, k: usize| (k * n + j) * n + i;
    let point =
        |i: usize, j: usize, k: usize| origin + cell * Vec3::new(i as f32, j as f32, k as f32);
    // The field less the level at each grid point, each blob added over
    // its own box only.
    let mut v = vec![-LEVEL; n * n * n];
    for (inv, s, plo, phi) in b.parts() {
        let first = ((plo - origin) / cell).floor().max(Vec3::ZERO);
        let last = ((phi - origin) / cell)
            .ceil()
            .min(Vec3::splat(CELLS as f32));
        let (i0, j0, k0) = (first.x as usize, first.y as usize, first.z as usize);
        let (i1, j1, k1) = (last.x as usize, last.y as usize, last.z as usize);
        for k in k0..=k1 {
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let u = 1.0 - inv.transform_point3(point(i, j, k)).length_squared();
                    if u > 0.0 {
                        v[at(i, j, k)] += s * u * u;
                    }
                }
            }
        }
    }
    // A vertex per grid edge the surface crosses, shared by every
    // triangle on it: by the edge's lower grid point and its way (the
    // corner bits it adds, 1..7).
    let mut verts = vec![u32::MAX; n * n * n * 7];
    let table = table();
    for k in 0..CELLS {
        for j in 0..CELLS {
            for i in 0..CELLS {
                let corner: [usize; 8] =
                    std::array::from_fn(|c| at(i + (c & 1), j + ((c >> 1) & 1), k + (c >> 2)));
                let inside = corner.map(|g| v[g] > 0.0);
                if inside.iter().all(|x| *x) || !inside.iter().any(|x| *x) {
                    continue;
                }
                for (t, tet) in TETS.iter().enumerate() {
                    let mask = (0..4).fold(0, |m, c| m | (usize::from(inside[tet[c]]) << c));
                    let (tris, count) = &table[t][mask];
                    for tri in &tris[..*count] {
                        let t = tri.map(|(a, c)| {
                            let (lo, hi) = (a.min(c), a.max(c));
                            let (g0, g1) = (corner[lo as usize], corner[hi as usize]);
                            let slot = &mut verts[g0 * 7 + (hi ^ lo) as usize - 1];
                            if *slot == u32::MAX {
                                let (v0, v1) = (v[g0], v[g1]);
                                // Kept off the ends, so no two edges give
                                // one point.
                                let f = (v0 / (v0 - v1)).clamp(0.01, 0.99);
                                let way = Vec3::new(
                                    f32::from((hi ^ lo) & 1),
                                    f32::from(((hi ^ lo) >> 1) & 1),
                                    f32::from((hi ^ lo) >> 2),
                                );
                                let bit = |c: u8, s: u8| usize::from((c >> s) & 1);
                                let p = point(i + bit(lo, 0), j + bit(lo, 1), k + bit(lo, 2))
                                    + cell * way * f;
                                m.pos.push(p);
                                m.normal.push(b.normal(p));
                                *slot = (m.pos.len() - 1) as u32;
                            }
                            *slot
                        });
                        m.tri.push(t);
                    }
                }
            }
        }
    }
    m
}

/// A triangle as three edges, each two corners of the cube.
type Tri = [(u8, u8); 3];

/// For each tetrahedron and each set of its corners inside (bit c for
/// its corner c), the triangles where the surface cuts it.
fn table() -> [[([Tri; 2], usize); 16]; 6] {
    std::array::from_fn(|t| std::array::from_fn(|mask| cut(TETS[t], mask)))
}

/// The triangles where the surface cuts tetrahedron `tet` (cube corners)
/// with corners `mask` inside, each wound to face out (toward its
/// corners outside).
fn cut(tet: [usize; 4], mask: usize) -> ([Tri; 2], usize) {
    let corner = |c: usize| c as u8;
    let ins: Vec<u8> = (0..4)
        .filter(|c| mask >> c & 1 == 1)
        .map(|c| corner(tet[c]))
        .collect();
    let outs: Vec<u8> = (0..4)
        .filter(|c| mask >> c & 1 == 0)
        .map(|c| corner(tet[c]))
        .collect();
    let none = [[(0, 0); 3]; 2];
    let (mut tris, count) = match (ins.as_slice(), outs.as_slice()) {
        ([i], [a, b, c]) => ([[(*i, *a), (*i, *b), (*i, *c)], none[0]], 1),
        ([a, b, c], [o]) => ([[(*o, *a), (*o, *b), (*o, *c)], none[0]], 1),
        ([i0, i1], [o0, o1]) => {
            let q = [(*i0, *o0), (*i0, *o1), (*i1, *o1), (*i1, *o0)];
            ([[q[0], q[1], q[2]], [q[0], q[2], q[3]]], 2)
        }
        _ => return (none, 0),
    };
    // Which way each faces, worked out exactly on the cube's corners with
    // every vertex at its edge's middle (the winding doesn't change as
    // the vertices slide along their edges).
    let at = |c: u8| [i64::from(c & 1), i64::from((c >> 1) & 1), i64::from(c >> 2)];
    let sum = |cs: &[u8]| {
        cs.iter().fold([0i64; 3], |s, c| {
            let a = at(*c);
            [s[0] + a[0], s[1] + a[1], s[2] + a[2]]
        })
    };
    let (si, so) = (sum(&ins), sum(&outs));
    let (ni, no) = (ins.len() as i64, outs.len() as i64);
    let out_dir: [i64; 3] = std::array::from_fn(|c| so[c] * ni - si[c] * no);
    for t in &mut tris[..count] {
        let mid = |(a, c): (u8, u8)| {
            let (a, c) = (at(a), at(c));
            [a[0] + c[0], a[1] + c[1], a[2] + c[2]]
        };
        let [p0, p1, p2] = t.map(mid);
        let e1: [i64; 3] = std::array::from_fn(|c| p1[c] - p0[c]);
        let e2: [i64; 3] = std::array::from_fn(|c| p2[c] - p0[c]);
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        if n[0] * out_dir[0] + n[1] * out_dir[1] + n[2] * out_dir[2] < 0 {
            t.swap(1, 2);
        }
    }
    (tris, count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Quat};
    use std::collections::HashMap;

    /// Every edge used once each way, by vertex and by welded position
    /// (as the extruder's test welds them), and no triangle degenerate.
    pub(crate) fn assert_closed(m: &Mesh, what: &str) {
        assert!(!m.tri.is_empty(), "{what}: no triangles");
        let w: Vec<[i64; 3]> = m
            .pos
            .iter()
            .map(|p| [p.x, p.y, p.z].map(|c| (c * 1e5).round() as i64))
            .collect();
        let mut by_index: HashMap<(u32, u32), u32> = HashMap::new();
        let mut by_pos: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
        for t in &m.tri {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                assert_ne!(w[a as usize], w[b as usize], "{what}: degenerate {t:?}");
                *by_index.entry((a, b)).or_default() += 1;
                *by_pos.entry((w[a as usize], w[b as usize])).or_default() += 1;
            }
        }
        for (&(a, b), &n) in &by_index {
            assert_eq!(n, 1, "{what}: edge {a}->{b} used {n} times");
            assert_eq!(by_index.get(&(b, a)), Some(&1), "{what}: open edge {a}");
        }
        for (&(a, b), &n) in &by_pos {
            assert_eq!(n, 1, "{what}: edge {a:?}->{b:?} used {n} times");
            assert_eq!(by_pos.get(&(b, a)), Some(&1), "{what}: open edge {a:?}");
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

    #[test]
    fn blob_mesh_closed() {
        let place = |x: f32, y: f32, z: f32, turn: f32, size: Vec3| {
            Mat4::from_scale_rotation_translation(
                size,
                Quat::from_rotation_y(turn.to_radians()),
                Vec3::new(x, y, z),
            )
        };
        let sets = [
            ("one", vec![(1, Mat4::IDENTITY, 1.0)]),
            (
                "fused",
                vec![
                    (1, place(0.0, 0.0, 0.0, 0.0, Vec3::ONE), 1.0),
                    (2, place(1.3, 0.2, 0.0, 30.0, Vec3::new(1.2, 0.7, 0.9)), 1.5),
                    (3, place(0.4, 1.1, 0.5, 70.0, Vec3::splat(0.8)), 0.6),
                ],
            ),
            (
                "apart",
                vec![
                    (1, place(0.0, 0.0, 0.0, 0.0, Vec3::ONE), 1.0),
                    (2, place(3.0, 0.0, 0.0, 0.0, Vec3::ONE), 2.0),
                ],
            ),
        ];
        for (what, blobs) in sets {
            let b = Blobs::new(blobs);
            let m = blob_mesh(&b);
            assert_closed(&m, what);
            assert_eq!(m.normal.len(), m.pos.len());
            assert!(m.uv.is_empty() && m.tag.is_empty());
            // Outward: a positive volume.
            assert!(volume(&m) > 0.0, "{what}: inside out");
            // Every vertex on the surface, near enough for a 48³ grid.
            let (lo, hi) = b.bounds();
            let cell = ((hi - lo) / (CELLS - 2) as f32).max_element();
            for p in &m.pos {
                let f = b.field(*p) - LEVEL;
                let g = b.gradient(*p).length().max(0.1);
                assert!(f.abs() / g < cell, "{what}: {p} is {f} off");
            }
            // Normals point out: down the field.
            for (p, n) in m.pos.iter().zip(&m.normal) {
                assert!(b.field(*p + *n * 0.02) < b.field(*p - *n * 0.02) + 1e-6);
            }
        }
        // One sphere of radius √½: its volume, to the grid's error.
        let m = blob_mesh(&Blobs::new([(1, Mat4::IDENTITY, 1.0)]));
        let want = 4.0 / 3.0 * std::f32::consts::PI * 0.5f32.powf(1.5);
        assert!(
            (volume(&m) - want).abs() < 0.02 * want,
            "{} vs {want}",
            volume(&m)
        );
        // Too weak to show: nothing.
        assert!(
            blob_mesh(&Blobs::new([(1, Mat4::IDENTITY, 0.2)]))
                .tri
                .is_empty()
        );
        assert!(blob_mesh(&Blobs::new([])).tri.is_empty());
    }
}
