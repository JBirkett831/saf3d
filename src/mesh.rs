//! Preview meshes: the tracer's shapes, tessellated in object space for the
//! GL edit view. Triangles wind counter-clockwise seen from outside.

use crate::scene::Shape;
use glam::Vec3;
use std::f32::consts::TAU;

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub pos: Vec<Vec3>,
    pub normal: Vec<Vec3>,
    pub tri: Vec<[u32; 3]>,
    /// Texture coordinates, one per vertex, or empty when the mesh has none.
    pub uv: Vec<[f32; 2]>,
    /// A tag per triangle (a tree's leaves are 1), or empty: all 0.
    pub tag: Vec<u8>,
}

const SEG: u32 = 48;
const RINGS: u32 = 24;

impl Mesh {
    /// The triangles tagged `tag` (an untagged mesh's are all 0), as a mesh
    /// of their own with just the vertices they use.
    pub fn part(&self, tag: u8) -> Mesh {
        let normals = self.normal.len() == self.pos.len();
        let uvs = self.uv.len() == self.pos.len();
        let mut at = vec![u32::MAX; self.pos.len()];
        let mut out = Mesh::default();
        for (i, t) in self.tri.iter().enumerate() {
            if self.tag.get(i).copied().unwrap_or(0) != tag {
                continue;
            }
            let mut nt = [0; 3];
            for (k, &v) in t.iter().enumerate() {
                let v = v as usize;
                if at[v] == u32::MAX {
                    at[v] = out.pos.len() as u32;
                    out.pos.push(self.pos[v]);
                    if normals {
                        out.normal.push(self.normal[v]);
                    }
                    if uvs {
                        out.uv.push(self.uv[v]);
                    }
                }
                nt[k] = at[v];
            }
            out.tri.push(nt);
        }
        out
    }

    fn vert(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.pos.push(p);
        self.normal.push(n);
        (self.pos.len() - 1) as u32
    }

    /// A flat quad a, b, c, d (counter-clockwise seen from outside).
    fn quad(&mut self, p: [Vec3; 4]) {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        let v = p.map(|q| self.vert(q, n));
        self.tri.push([v[0], v[1], v[2]]);
        self.tri.push([v[0], v[2], v[3]]);
    }

    /// A flat disc of radius `r` at height `y`, facing up or down.
    fn cap(&mut self, y: f32, r: f32, up: bool) {
        let n = if up { Vec3::Y } else { Vec3::NEG_Y };
        let c = self.vert(Vec3::new(0.0, y, 0.0), n);
        let ring: Vec<u32> = (0..SEG)
            .map(|i| {
                let a = TAU * i as f32 / SEG as f32;
                self.vert(Vec3::new(r * a.cos(), y, r * a.sin()), n)
            })
            .collect();
        for i in 0..SEG as usize {
            let (a, b) = (ring[i], ring[(i + 1) % SEG as usize]);
            // Increasing angle runs x toward z, which is clockwise seen from +y.
            self.tri.push(if up { [c, b, a] } else { [c, a, b] });
        }
    }
}

pub fn mesh_for(shape: &Shape) -> Mesh {
    let mut m = Mesh::default();
    match shape {
        Shape::Sphere => sphere(&mut m),
        // A blob has no mesh of its own: its fused set has (`geom::blob_mesh`).
        Shape::Blob { .. } => {}
        // A slab and cloud plane draw as a (stretched) box.
        Shape::Cube | Shape::Slab | Shape::CloudPlane => cube(&mut m),
        Shape::Cylinder => {
            // Side: two smooth rings, wrapped.
            for i in 0..SEG {
                let a = TAU * i as f32 / SEG as f32;
                let n = Vec3::new(a.cos(), 0.0, a.sin());
                m.vert(n + Vec3::Y, n);
                m.vert(n - Vec3::Y, n);
            }
            for i in 0..SEG {
                let (t0, b0) = (2 * i, 2 * i + 1);
                let (t1, b1) = (2 * ((i + 1) % SEG), 2 * ((i + 1) % SEG) + 1);
                m.tri.push([t0, b1, b0]);
                m.tri.push([t0, t1, b1]);
            }
            m.cap(1.0, 1.0, true);
            m.cap(-1.0, 1.0, false);
        }
        Shape::Cone => {
            for i in 0..SEG {
                let a = TAU * i as f32 / SEG as f32;
                let am = a + TAU / SEG as f32 / 2.0;
                let side = |a: f32| Vec3::new(2.0 * a.cos(), 1.0, 2.0 * a.sin()).normalize();
                let tip = m.vert(Vec3::Y, side(am));
                let b = m.vert(Vec3::new(a.cos(), -1.0, a.sin()), side(a));
                let b2 = m.vert(
                    Vec3::new(
                        (a + TAU / SEG as f32).cos(),
                        -1.0,
                        (a + TAU / SEG as f32).sin(),
                    ),
                    side(a + TAU / SEG as f32),
                );
                m.tri.push([tip, b2, b]);
            }
            m.cap(-1.0, 1.0, false);
        }
        Shape::Torus { minor } => torus(&mut m, *minor),
        Shape::Pyramid => {
            let ap = Vec3::Y;
            let c = |x: f32, z: f32| Vec3::new(x, -1.0, z);
            m.quad([c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)]);
            // Sides, each a triangle from the apex over a base edge.
            for (a, b) in [
                (c(1.0, -1.0), c(-1.0, -1.0)),
                (c(1.0, 1.0), c(1.0, -1.0)),
                (c(-1.0, 1.0), c(1.0, 1.0)),
                (c(-1.0, -1.0), c(-1.0, 1.0)),
            ] {
                let n = (b - a).cross(ap - a).normalize();
                let v = [a, b, ap].map(|p| m.vert(p, n));
                m.tri.push(v);
            }
        }
        Shape::Disc => m.cap(0.0, 1.0, true),
        Shape::Square | Shape::Ground | Shape::Water => m.quad([
            Vec3::new(-1.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, -1.0),
            Vec3::new(-1.0, 0.0, -1.0),
        ]),
    }
    m
}

fn sphere(m: &mut Mesh) {
    // Pole fans use one pole vertex per column (welded by position).
    let pt = |i: u32, j: u32| {
        let th = std::f32::consts::PI * i as f32 / RINGS as f32;
        let ph = TAU * (j % SEG) as f32 / SEG as f32;
        Vec3::new(th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin())
    };
    for j in 0..SEG {
        let top = m.vert(Vec3::Y, Vec3::Y);
        let (a, b) = (pt(1, j), pt(1, j + 1));
        let (va, vb) = (m.vert(a, a), m.vert(b, b));
        m.tri.push([top, vb, va]);
        let bot = m.vert(Vec3::NEG_Y, Vec3::NEG_Y);
        let (a, b) = (pt(RINGS - 1, j), pt(RINGS - 1, j + 1));
        let (va, vb) = (m.vert(a, a), m.vert(b, b));
        m.tri.push([bot, va, vb]);
    }
    let base = m.pos.len() as u32;
    for i in 1..RINGS {
        for j in 0..SEG {
            let p = pt(i, j);
            m.vert(p, p);
        }
    }
    let at = |i: u32, j: u32| base + (i - 1) * SEG + j % SEG;
    for i in 1..RINGS - 1 {
        for j in 0..SEG {
            let (a, b, c, d) = (at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j));
            m.tri.push([a, b, c]);
            m.tri.push([a, c, d]);
        }
    }
}

fn cube(m: &mut Mesh) {
    for (n, u, v) in [
        (Vec3::X, Vec3::NEG_Z, Vec3::Y),
        (Vec3::NEG_X, Vec3::Z, Vec3::Y),
        (Vec3::Y, Vec3::X, Vec3::NEG_Z),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z),
        (Vec3::Z, Vec3::X, Vec3::Y),
        (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
    ] {
        m.quad([n - u - v, n + u - v, n + u + v, n - u + v]);
    }
}

fn torus(m: &mut Mesh, minor: f32) {
    let (maj_n, min_n) = (SEG, 20u32);
    for i in 0..maj_n {
        let a = TAU * i as f32 / maj_n as f32;
        let (r, y) = (Vec3::new(a.cos(), 0.0, a.sin()), Vec3::Y);
        for j in 0..min_n {
            let b = TAU * j as f32 / min_n as f32;
            let n = r * b.cos() + y * b.sin();
            m.vert(r + n * minor, n);
        }
    }
    let at = |i: u32, j: u32| (i % maj_n) * min_n + j % min_n;
    for i in 0..maj_n {
        for j in 0..min_n {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            m.tri.push([a, c, b]);
            m.tri.push([a, d, c]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn weld(m: &Mesh) -> Vec<[i64; 3]> {
        m.pos
            .iter()
            .map(|p| [p.x, p.y, p.z].map(|c| (c * 1e4).round() as i64))
            .collect()
    }

    #[test]
    fn meshes_closed_and_normals_unit() {
        let closed = [
            Shape::Sphere,
            Shape::Cube,
            Shape::Cylinder,
            Shape::Cone,
            Shape::Torus { minor: 0.25 },
            Shape::Pyramid,
        ];
        for s in closed {
            let m = mesh_for(&s);
            let w = weld(&m);
            let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
            let mut vol = 0.0;
            for t in &m.tri {
                for k in 0..3 {
                    let (a, b) = (w[t[k] as usize], w[t[(k + 1) % 3] as usize]);
                    *edges.entry((a, b)).or_default() += 1;
                }
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                vol += a.dot(b.cross(c)) / 6.0;
            }
            // Closed and consistently wound: each directed edge once, with its reverse.
            for (&(a, b), &n) in &edges {
                assert_eq!(n, 1, "{s:?} edge repeated");
                assert_eq!(edges.get(&(b, a)), Some(&1), "{s:?} open edge");
            }
            assert!(vol > 0.0, "{s:?} inside out ({vol})");
        }
        for s in [
            Shape::Sphere,
            Shape::Cube,
            Shape::Cylinder,
            Shape::Cone,
            Shape::Torus { minor: 0.25 },
            Shape::Pyramid,
            Shape::Disc,
            Shape::Square,
            Shape::Ground,
            Shape::Water,
        ] {
            let m = mesh_for(&s);
            assert_eq!(m.pos.len(), m.normal.len());
            assert!(m.normal.iter().all(|n| (n.length() - 1.0).abs() < 1e-4));
            assert!(m.tri.iter().flatten().all(|&i| (i as usize) < m.pos.len()));
            // Faces agree with their vertex normals.
            for t in &m.tri {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                let n = (b - a).cross(c - a);
                if n.length() > 1e-6 {
                    assert!(
                        n.dot(m.normal[t[0] as usize]) > 0.0,
                        "{s:?} winding vs normal"
                    );
                }
            }
        }
    }

    #[test]
    fn sphere_mesh_points_on_unit_sphere() {
        let m = mesh_for(&Shape::Sphere);
        assert!(m.pos.iter().all(|p| (p.length() - 1.0).abs() < 1e-5));
        assert!(
            m.pos
                .iter()
                .zip(&m.normal)
                .all(|(p, n)| (*p - *n).length() < 1e-5)
        );
    }

    /// A part keeps just its tag's triangles and the vertices they use;
    /// an untagged mesh is all tag 0.
    #[test]
    fn part_splits_by_tag() {
        let mut m = mesh_for(&Shape::Cube);
        let whole = m.part(0);
        assert_eq!((whole.pos.len(), whole.tri), (m.pos.len(), m.tri.clone()));
        assert!(m.part(1).tri.is_empty());
        // The first face (2 triangles, 4 corners) is tagged 1.
        m.tag = (0..m.tri.len()).map(|i| u8::from(i < 2)).collect();
        let one = m.part(1);
        assert_eq!((one.tri.len(), one.pos.len(), one.normal.len()), (2, 4, 4));
        for (t, o) in one.tri.iter().zip(&m.tri) {
            for k in 0..3 {
                assert_eq!(one.pos[t[k] as usize], m.pos[o[k] as usize]);
            }
        }
        assert_eq!(m.part(0).tri.len(), m.tri.len() - 2);
    }
}
