//! Metaballs. Each blob adds `s·(1 − r²)²` where r < 1, r the distance in
//! its own object space (so its turn and size make an ellipsoid); the
//! surface is where the sum is [`LEVEL`]. Blobs that share a parent (or
//! are all top-level) fuse into one field, up to [`MAX_FUSED`] a field.
//!
//! A fused set is traced in its parent's space: the ray is clipped to the
//! blobs' ellipsoids, then sphere-traced through each stretch with a step
//! the field's slope can't beat, at most [`MAX_STEPS`] steps a stretch,
//! and each crossing is bisected to [`ROOT_TOL`]. The surface is closed,
//! so a set has spans like any solid (glass, volumes and booleans work).

use super::ray::{Hit, Ray, Span};
use crate::io::assets::fnv1a;
use crate::scene::{Layout, ObjectKind, Scene, Shape};
use glam::{Mat3, Mat4, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

/// The surface: where the field is this.
pub const LEVEL: f32 = 0.25;
/// The most blobs in one field; more sharing a parent make more fields.
pub const MAX_FUSED: usize = 64;
/// Sphere-tracing steps per stretch of the ray (between ellipsoid ends).
pub const MAX_STEPS: u32 = 256;
/// Crossings are bisected to this along the ray.
pub const ROOT_TOL: f32 = 1e-5;
/// The steepest slope of `(1 − r²)²` over r (at r = 1/√3): 8/(3√3),
/// rounded up.
const SLOPE: f32 = 1.54;
/// The shortest step, as a share of its stretch: a crossing pair closer
/// than this (a graze a hair deep) may be stepped over.
const MIN_STEP: f32 = 1e-3;

/// One blob of a field, in the field's (its parent's) space.
#[derive(Clone, Debug)]
struct Part {
    id: u64,
    /// The field's space to the blob's own.
    inv: Mat4,
    /// Its strength, 0.1..2.
    s: f32,
    /// Its ellipsoid's box.
    lo: Vec3,
    hi: Vec3,
}

/// A fused set of blobs: their field, in their parent's space.
#[derive(Clone, Debug)]
pub struct Blobs {
    parts: Vec<Part>,
    lo: Vec3,
    hi: Vec3,
    /// What the set's mesh is cached by: every blob's placement and
    /// strength.
    pub key: u64,
}

/// A blob's stake in a ray: its ellipsoid's stretch and, along it, the
/// blob's own point `qo + t·qd`.
struct Lane {
    qo: Vec3,
    qd: Vec3,
    s: f32,
    /// How fast its share can change per unit of t.
    slope: f32,
}

impl Lane {
    fn share(&self, t: f32) -> f32 {
        let q = self.qo + self.qd * t;
        let u = 1.0 - q.length_squared();
        if u > 0.0 { self.s * u * u } else { 0.0 }
    }
}

impl Blobs {
    /// The field of `blobs`: (id, placement in the parent's space,
    /// strength), in order.
    pub fn new(blobs: impl IntoIterator<Item = (u64, Mat4, f32)>) -> Blobs {
        let mut bytes = b"blobs\0".to_vec();
        let mut parts = Vec::new();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for (id, m, s) in blobs {
            let s = s.clamp(0.1, 2.0);
            for c in m.to_cols_array().into_iter().chain([s]) {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
            // An ellipsoid's box: each axis as long as that row of the 3×3.
            let (x, y, z) = (
                m.x_axis.truncate(),
                m.y_axis.truncate(),
                m.z_axis.truncate(),
            );
            let half = (x * x + y * y + z * z).powf(0.5);
            let c = m.w_axis.truncate();
            let p = Part {
                id,
                inv: m.inverse(),
                s,
                lo: c - half,
                hi: c + half,
            };
            lo = lo.min(p.lo);
            hi = hi.max(p.hi);
            parts.push(p);
        }
        if parts.is_empty() {
            (lo, hi) = (Vec3::ZERO, Vec3::ZERO);
        }
        Blobs {
            parts,
            lo,
            hi,
            key: fnv1a(&bytes),
        }
    }

    /// How many blobs it fuses.
    pub fn len(&self) -> usize {
        self.parts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// The box round every blob, lowest corner first: the field is 0 on
    /// and outside it.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (self.lo, self.hi)
    }

    /// Each blob's space and strength, with its box: for building the
    /// mesh's grid.
    pub fn parts(&self) -> impl Iterator<Item = (Mat4, f32, Vec3, Vec3)> + '_ {
        self.parts.iter().map(|p| (p.inv, p.s, p.lo, p.hi))
    }

    /// The field at `p` (the parent's space).
    pub fn field(&self, p: Vec3) -> f32 {
        self.parts
            .iter()
            .map(|b| {
                let u = 1.0 - b.inv.transform_point3(p).length_squared();
                if u > 0.0 { b.s * u * u } else { 0.0 }
            })
            .sum()
    }

    /// The field's gradient at `p`.
    pub fn gradient(&self, p: Vec3) -> Vec3 {
        let mut g = Vec3::ZERO;
        for b in &self.parts {
            let q = b.inv.transform_point3(p);
            let u = 1.0 - q.length_squared();
            if u > 0.0 {
                g += Mat3::from_mat4(b.inv).transpose() * (q * (-4.0 * b.s * u));
            }
        }
        g
    }

    /// The outward normal at `p`, unit: down the field's gradient.
    pub fn normal(&self, p: Vec3) -> Vec3 {
        (-self.gradient(p)).normalize_or(Vec3::Y)
    }

    /// The blob that counts most at `p` (the nearest, where none
    /// reaches): what picking the surface there picks.
    pub fn dominant(&self, p: Vec3) -> Option<u64> {
        let r2 = |b: &Part| b.inv.transform_point3(p).length_squared();
        let share = |b: &Part| {
            let u = 1.0 - r2(b);
            if u > 0.0 { b.s * u * u } else { 0.0 }
        };
        let best = self
            .parts
            .iter()
            .max_by(|a, b| share(a).total_cmp(&share(b)))?;
        if share(best) > 0.0 {
            return Some(best.id);
        }
        self.parts
            .iter()
            .min_by(|a, b| r2(a).total_cmp(&r2(b)))
            .map(|b| b.id)
    }

    /// The hit at `t` along `r` (the parent's space).
    fn hit(&self, r: &Ray, t: f32) -> Hit {
        let p = r.at(t);
        Hit {
            t,
            n: self.normal(p),
            local: p,
            tag: 0,
        }
    }

    /// Every stretch of the whole line of `r` (the parent's space) inside
    /// the surface, sorted; normals and `local` in that space.
    pub fn spans(&self, r: &Ray) -> Vec<Span> {
        let (_, xs) = self.crossings(r, f32::NEG_INFINITY, f32::INFINITY, false);
        let mut out = Vec::new();
        let mut enter = None;
        for (t, entering) in xs {
            if entering {
                enter = Some(t);
            } else if let Some(t0) = enter.take() {
                out.push(Span {
                    enter: self.hit(r, t0),
                    exit: Some(self.hit(r, t)),
                });
            }
        }
        out
    }

    /// The nearest crossing of the surface with `t` in (`t_min`,
    /// `t_max`), and whether `r` was inside there (an exit).
    pub fn first(&self, r: &Ray, t_min: f32, t_max: f32) -> Option<(Hit, bool)> {
        let (_, xs) = self.crossings(r, t_min, t_max, true);
        xs.into_iter()
            .find(|(t, _)| *t > t_min && *t < t_max)
            .map(|(t, entering)| (self.hit(r, t), !entering))
    }

    /// Where `r` crosses the surface within `t_lo..t_hi`, in order (t,
    /// going in), and whether it starts inside. With `first`, it stops at
    /// the first crossing past `t_lo`.
    fn crossings(&self, r: &Ray, t_lo: f32, t_hi: f32, first: bool) -> (bool, Vec<(f32, bool)>) {
        let mut lanes = Vec::with_capacity(self.parts.len());
        // Each ellipsoid's ends: (t, starts, lane).
        let mut ends: Vec<(f32, bool, usize)> = Vec::with_capacity(2 * self.parts.len());
        for b in &self.parts {
            let qo = b.inv.transform_point3(r.o);
            let qd = b.inv.transform_vector3(r.d);
            let a = qd.length_squared();
            let h = qo.dot(qd);
            let c = qo.length_squared() - 1.0;
            let disc = h * h - a * c;
            if !(a > 0.0 && disc > 0.0) {
                continue;
            }
            let sq = disc.sqrt();
            let t0 = ((-h - sq) / a).max(t_lo);
            let t1 = ((-h + sq) / a).min(t_hi);
            if t1.partial_cmp(&t0) != Some(Ordering::Greater) {
                continue;
            }
            ends.push((t0, true, lanes.len()));
            ends.push((t1, false, lanes.len()));
            lanes.push(Lane {
                qo,
                qd,
                s: b.s,
                slope: SLOPE * b.s * a.sqrt(),
            });
        }
        let mut inside =
            t_lo.is_finite() && lanes.iter().map(|l| l.share(t_lo)).sum::<f32>() > LEVEL;
        let start = inside;
        let mut out = Vec::new();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        let mut active: Vec<usize> = Vec::new();
        for (k, &(t, starts, lane)) in ends.iter().enumerate() {
            if starts {
                active.push(lane);
            } else {
                active.retain(|l| *l != lane);
            }
            let Some(&(next, ..)) = ends.get(k + 1) else {
                break;
            };
            if active.is_empty() || next.partial_cmp(&t) != Some(Ordering::Greater) {
                continue;
            }
            let mine: Vec<&Lane> = active.iter().map(|l| &lanes[*l]).collect();
            march(&mine, t, next, t_lo, &mut inside, &mut out, first);
            if first && out.iter().any(|(x, _)| *x > t_lo) {
                break;
            }
        }
        (start, out)
    }
}

/// Sphere-traces `a..b`, where only `lanes` reach, from state `inside`,
/// adding each crossing to `out`. With `first`, it stops at one past
/// `t_lo`.
fn march(
    lanes: &[&Lane],
    a: f32,
    b: f32,
    t_lo: f32,
    inside: &mut bool,
    out: &mut Vec<(f32, bool)>,
    first: bool,
) {
    let f = |t: f32| lanes.iter().map(|l| l.share(t)).sum::<f32>() - LEVEL;
    let slope: f32 = lanes.iter().map(|l| l.slope).sum();
    let min_step = (b - a) * MIN_STEP;
    let (mut t, mut ft) = (a, f(a));
    // The field is continuous: this only catches rounding at an end.
    if (ft > 0.0) != *inside {
        *inside = ft > 0.0;
        out.push((a, *inside));
        if first && a > t_lo {
            return;
        }
    }
    let mut cross = |lo: f32, hi: f32, f_lo: f32, inside: &mut bool| -> bool {
        let t = bisect(&f, lo, hi, f_lo);
        *inside = !*inside;
        out.push((t, *inside));
        first && t > t_lo
    };
    for _ in 0..MAX_STEPS {
        if t >= b {
            return;
        }
        let t2 = (t + (ft.abs() / slope).max(min_step)).min(b);
        let f2 = f(t2);
        if (f2 > 0.0) != *inside && cross(t, t2, ft, inside) {
            return;
        }
        (t, ft) = (t2, f2);
    }
    // Out of steps: the rest is one leap.
    if t < b {
        let f2 = f(b);
        if (f2 > 0.0) != *inside {
            cross(t, b, ft, inside);
        }
    }
}

/// The crossing of `f` between `lo` and `hi` (where it changes sign; `f_lo`
/// is f(lo)), to [`ROOT_TOL`].
fn bisect(f: &impl Fn(f32) -> f32, mut lo: f32, mut hi: f32, f_lo: f32) -> f32 {
    let side = f_lo > 0.0;
    for _ in 0..40 {
        if hi - lo <= ROOT_TOL {
            break;
        }
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if (f(mid) > 0.0) == side {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// One fused set of blobs.
pub struct Set {
    /// Its blobs, as indices into `Scene::objects`, in order: the first's
    /// material and Combine are the set's.
    pub members: Vec<usize>,
    /// The field's space (the parent's) to the world.
    pub world: Mat4,
    pub blobs: Arc<Blobs>,
}

/// The fused sets of the blobs in `scene` that `keep` says: those sharing
/// a parent (or all top-level) fuse, up to [`MAX_FUSED`] a set in object
/// order. Sets come in the order of their first blobs.
pub fn sets(scene: &Scene, lay: &Layout, keep: impl Fn(usize) -> bool) -> Vec<Set> {
    let mut groups: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
    // Each parent's set being filled.
    let mut open: HashMap<Option<usize>, usize> = HashMap::new();
    for (i, o) in scene.objects.iter().enumerate() {
        if !matches!(o.kind, ObjectKind::Shape(Shape::Blob { .. })) || !keep(i) {
            continue;
        }
        let parent = o.parent.filter(|p| *p != o.id).and_then(|p| lay.index(p));
        match open.get(&parent) {
            Some(&g) if groups[g].1.len() < MAX_FUSED => groups[g].1.push(i),
            _ => {
                open.insert(parent, groups.len());
                groups.push((parent, vec![i]));
            }
        }
    }
    groups
        .into_iter()
        .map(|(parent, members)| {
            let blobs = Blobs::new(members.iter().map(|&i| {
                let o = &scene.objects[i];
                let s = match o.kind {
                    ObjectKind::Shape(Shape::Blob { strength }) => strength,
                    _ => 1.0,
                };
                (o.id, o.at.matrix(), s)
            }));
            Set {
                members,
                world: parent.map_or(Mat4::IDENTITY, |p| lay.world[p]),
                blobs: Arc::new(blobs),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> Mat4 {
        Mat4::from_translation(Vec3::new(x, 0.0, 0.0))
    }

    fn along_x() -> Ray {
        Ray {
            o: Vec3::new(-5.0, 0.0, 0.0),
            d: Vec3::X,
        }
    }

    #[test]
    fn one_blob_is_a_sphere_of_its_level() {
        // s(1 − r²)² = 0.25 at r² = 1 − √(0.25/s).
        let b = Blobs::new([(1, Mat4::IDENTITY, 1.0)]);
        let r = (1.0f32 - 0.5).sqrt();
        let sp = b.spans(&along_x());
        assert_eq!(sp.len(), 1);
        assert!(
            (sp[0].enter.t - (5.0 - r)).abs() < 1e-4,
            "{}",
            sp[0].enter.t
        );
        assert!((sp[0].exit.unwrap().t - (5.0 + r)).abs() < 1e-4);
        assert!(sp[0].enter.n.distance(Vec3::NEG_X) < 1e-4);
        // From inside: an exit.
        let (h, inside) = b
            .first(
                &Ray {
                    o: Vec3::ZERO,
                    d: Vec3::Y,
                },
                1e-4,
                f32::INFINITY,
            )
            .unwrap();
        assert!(inside && (h.t - r).abs() < 1e-4);
        assert!(h.n.distance(Vec3::Y) < 1e-4);
        // Too weak alone: nothing.
        assert!(
            Blobs::new([(1, Mat4::IDENTITY, 0.2)])
                .spans(&along_x())
                .is_empty()
        );
        assert_eq!(b.dominant(Vec3::new(0.2, 0.0, 0.0)), Some(1));
    }

    #[test]
    fn crossings_alternate_and_stop_at_the_ends() {
        let b = Blobs::new([(1, at(0.0), 1.0), (2, at(1.6), 1.0), (3, at(4.0), 1.5)]);
        let sp = b.spans(&along_x());
        assert_eq!(sp.len(), 2, "{sp:?}");
        for w in sp.windows(2) {
            assert!(w[0].exit.unwrap().t < w[1].enter.t);
        }
        // Shortened at either end, the first hit is the same.
        let (h, inside) = b.first(&along_x(), 0.0, 100.0).unwrap();
        assert!(!inside && (h.t - sp[0].enter.t).abs() < 1e-4);
        assert!(b.first(&along_x(), 0.0, sp[0].enter.t - 0.01).is_none());
        assert_eq!(b.dominant(Vec3::new(1.5, 0.0, 0.0)), Some(2));
        assert_eq!(b.dominant(Vec3::new(9.0, 0.0, 0.0)), Some(3));
    }
}
