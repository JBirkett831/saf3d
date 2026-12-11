//! A terrain as a closed slab: the height grid on top, skirt walls down to
//! y = 0 on all four sides, and a flat bottom at y = 0.

use glam::Vec3;

use crate::mesh::Mesh;
use crate::terrain::Heights;

/// The closed slab over `h`, in object space (x, z in [-1, 1], y = height),
/// winding counter-clockwise seen from outside.
///
/// The top has two triangles a cell and smooth normals from the heights at
/// size (2, 1, 2) (R36). The skirts have flat normals; where an edge height
/// is 0 the skirt narrows to a triangle or vanishes. The bottom is one fan
/// from the centre to the edge points, so it costs a few thousand
/// triangles even at 1024.
pub fn terrain_mesh(h: &Heights) -> Mesh {
    slab(h, true)
}

/// The symmetric lattice over `h`: the top and skirt of [`terrain_mesh`]
/// and the same mirrored in y = 0, with no bottom. Where the rim is above
/// 0 the two skirts meet at y = 0 as a vertical wall; where it's 0 the top
/// and its mirror meet. Closed, outward-facing; the lower normals are the
/// upper ones mirrored.
pub fn lattice_mesh(h: &Heights) -> Mesh {
    let mut m = slab(h, false);
    let n = m.pos.len() as u32;
    for k in 0..n as usize {
        let (p, q) = (m.pos[k], m.normal[k]);
        m.pos.push(Vec3::new(p.x, -p.y, p.z));
        m.normal.push(Vec3::new(q.x, -q.y, q.z));
    }
    for k in 0..m.tri.len() {
        let [a, b, c] = m.tri[k];
        m.tri.push([a + n, c + n, b + n]);
    }
    m
}

/// `terrain_mesh`'s body: with or without the flat bottom.
pub fn slab(h: &Heights, bottom: bool) -> Mesh {
    let res = h.res.max(2);
    let n = (res - 1) as f32;
    let coord = |k: u32| -1.0 + 2.0 * k as f32 / n;
    let size = Vec3::new(2.0, 1.0, 2.0);
    let mut m = Mesh::default();
    let cells = (res as usize - 1).pow(2);
    m.pos.reserve(res as usize * res as usize);
    m.normal.reserve(res as usize * res as usize);
    m.tri.reserve(2 * cells + 16 * res as usize);

    // Top: vertex (i, j) is index j * res + i.
    for j in 0..res {
        let z = coord(j);
        for i in 0..res {
            let x = coord(i);
            m.pos.push(Vec3::new(x, h.at(i, j).max(0.0), z));
            m.normal.push(h.normal(x, z, size));
        }
    }
    let at = |i: u32, j: u32| j * res + i;
    for j in 0..res - 1 {
        for i in 0..res - 1 {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
            // x runs along i and z along j, so a, c, b faces +y.
            m.tri.push([a, c, b]);
            m.tri.push([b, c, d]);
        }
    }

    // The edge, once round: the four sides, each from corner to corner.
    let last = res - 1;
    let sides: [(Vec3, Vec<u32>); 4] = [
        (Vec3::NEG_Z, (0..res).map(|i| at(i, 0)).collect()),
        (Vec3::X, (0..res).map(|j| at(last, j)).collect()),
        (Vec3::Z, (0..res).rev().map(|i| at(i, last)).collect()),
        (Vec3::NEG_X, (0..res).rev().map(|j| at(0, j)).collect()),
    ];

    // Skirts: top edge points with the side's normal, over points at y = 0.
    for (out, edge) in &sides {
        let tops: Vec<Vec3> = edge.iter().map(|&v| m.pos[v as usize]).collect();
        let top: Vec<u32> = tops.iter().map(|&p| vert(&mut m, p, *out)).collect();
        let bot: Vec<u32> = tops
            .iter()
            .map(|p| vert(&mut m, Vec3::new(p.x, 0.0, p.z), *out))
            .collect();
        for k in 0..edge.len() - 1 {
            let (p0, p1, q0, q1) = (top[k], top[k + 1], bot[k], bot[k + 1]);
            // Split on p0–q1: a zero height at either end makes just one of
            // the two degenerate.
            face(&mut m, [p0, q0, q1], *out);
            face(&mut m, [p0, q1, p1], *out);
        }
    }

    if !bottom {
        return m;
    }
    // Bottom: a fan round the edge at y = 0, facing -y.
    let centre = vert(&mut m, Vec3::ZERO, Vec3::NEG_Y);
    let ring: Vec<u32> = sides
        .iter()
        .flat_map(|(_, e)| e[..e.len() - 1].to_vec())
        .map(|v| {
            let p = m.pos[v as usize];
            vert(&mut m, Vec3::new(p.x, 0.0, p.z), Vec3::NEG_Y)
        })
        .collect();
    for k in 0..ring.len() {
        face(
            &mut m,
            [centre, ring[k], ring[(k + 1) % ring.len()]],
            Vec3::NEG_Y,
        );
    }
    m
}

fn vert(m: &mut Mesh, p: Vec3, n: Vec3) -> u32 {
    m.pos.push(p);
    m.normal.push(n);
    (m.pos.len() - 1) as u32
}

/// Adds triangle `t` facing `out`, unless two of its corners coincide.
fn face(m: &mut Mesh, t: [u32; 3], out: Vec3) {
    let [a, b, c] = t.map(|k| m.pos[k as usize]);
    if a == b || b == c || c == a {
        return;
    }
    let f = (b - a).cross(c - a);
    m.tri.push(if f.dot(out) >= 0.0 {
        t
    } else {
        [t[0], t[2], t[1]]
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Every edge, after welding, is used once in each direction (as in
    /// stage 2's extrude test).
    fn assert_closed(m: &Mesh, what: &str) {
        assert!(!m.tri.is_empty(), "{what}: no triangles");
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
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "{what}: edge {a:?}->{b:?} used {n} times");
            assert_eq!(edges.get(&(b, a)), Some(&1), "{what}: open edge {a:?}");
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

    /// A bumpy 32 grid whose edges touch zero in places.
    fn bumpy(res: u32) -> Heights {
        let mut h = Heights::flat(res, 0.0);
        for j in 0..res {
            for i in 0..res {
                let (x, z) = (i as f32 * 0.37, j as f32 * 0.23);
                let v = 0.5 + 0.45 * (x.sin() * z.cos());
                // Zero runs along part of two edges, and one corner.
                let zero = (j == 0 && i < res / 3) || (i == res - 1 && j > res / 2);
                h.h[(j * res + i) as usize] = if zero { 0.0 } else { v };
            }
        }
        h
    }

    #[test]
    fn terrain_mesh_closed() {
        let h = bumpy(32);
        let m = terrain_mesh(&h);
        assert_closed(&m, "bumpy 32");
        assert_eq!(m.normal.len(), m.pos.len(), "a normal per vertex");
        // Outward: a positive volume, about the mean height times 4.
        let mean = h.h.iter().sum::<f32>() / h.h.len() as f32;
        let v = volume(&m);
        assert!((v - 4.0 * mean).abs() < 0.1, "volume {v}, mean {mean}");
        // Top normals come from the heights at size (2, 1, 2) (R36); every
        // normal is unit.
        for (p, n) in m.pos.iter().zip(&m.normal) {
            assert!((n.length() - 1.0).abs() < 1e-4);
            if n.y > 0.0 && n.y < 1.0 {
                let want = h.normal(p.x, p.z, Vec3::new(2.0, 1.0, 2.0));
                assert!(n.distance(want) < 1e-5, "{p} {n} {want}");
            }
        }
        // Top grid plus cheap sides and bottom.
        let top = 2 * 31 * 31;
        assert!(m.tri.len() >= top && m.tri.len() < top + 16 * 31);
        // A flat terrain at zero still closes (no skirt at all).
        assert_closed(&terrain_mesh(&Heights::flat(8, 0.0)), "flat 0");
        assert_closed(&terrain_mesh(&Heights::flat(2, 0.5)), "res 2");
    }

    #[test]
    fn lattice_closed_and_mirrored() {
        let h = bumpy(32);
        let m = lattice_mesh(&h);
        assert_closed(&m, "lattice 32");
        assert_eq!(m.normal.len(), m.pos.len());
        // Outward: the volume is twice the slab's top half.
        let mean = h.h.iter().sum::<f32>() / h.h.len() as f32;
        let v = volume(&m);
        assert!((v - 8.0 * mean).abs() < 0.2, "volume {v}, mean {mean}");
        // Every point has its mirror, with the normal mirrored.
        let half = m.pos.len() / 2;
        for k in 0..half {
            let (p, q) = (m.pos[k], m.pos[k + half]);
            assert_eq!(q, Vec3::new(p.x, -p.y, p.z));
            let (a, b) = (m.normal[k], m.normal[k + half]);
            assert_eq!(b, Vec3::new(a.x, -a.y, a.z));
        }
        assert!(m.pos.iter().any(|p| p.y < 0.0));
        assert_closed(&lattice_mesh(&Heights::flat(2, 0.5)), "res 2");
    }
}
