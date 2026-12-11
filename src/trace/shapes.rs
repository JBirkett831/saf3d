//! Ray–shape intersection in object space, and prepared world-space objects.
//!
//! Object-space shapes (see the plan's shape conventions):
//! - Sphere: radius 1 at the origin. Cube: −1..1.
//! - Cylinder and Cone: radius 1, y −1..1; the cone's tip is at y = 1.
//! - Torus: major radius 1 in the XZ plane, tube radius `minor`.
//! - Pyramid: square base −1..1 at y = −1, apex (0, 1, 0).
//! - Disc (radius 1) and Square (−1..1): in the XZ plane at y = 0, thin.
//! - Ground and Water: the half-space y ≤ 0 (world y ≤ `pos.y`).
//! - Slab: the layer −1 ≤ y ≤ 0; Cloud plane: 0 ≤ y ≤ 1. Placed (see
//!   [`Prepared::new`]) at `pos.y`, `size.y` thick, endless in x and z.
//!
//! Texts and logos are triangle meshes (see `geom::Bvh`); a picture is a
//! quad in the XY plane at z = 0, seen from both sides.

use super::ray::{Hit, Ray, Span};
use crate::geom::Geom;
use crate::scene::Shape;
use glam::{DVec3, Mat3, Mat4, Vec3};

/// Every span of the object-space ray inside the shape, sorted by `t`.
///
/// The ray direction need not be unit: `t` is in units of `ray.d`, so a ray
/// taken into object space by the inverse transform keeps world `t`.
pub fn intersect(shape: &Shape, ray: &Ray) -> Vec<Span> {
    let r = ray;
    let slab = |iv: Iv| {
        iv.clip(r, Vec3::Y, 1.0)
            .and_then(|iv| iv.clip(r, Vec3::NEG_Y, 1.0))
    };
    let (o, d) = (r.o, r.d);
    let mut out: Vec<Span> = match shape {
        // A blob alone has no shape: its fused set is traced (`blob.rs`).
        Shape::Blob { .. } => Vec::new(),
        Shape::Slab => planes(r, &[(Vec3::Y, 0.0), (Vec3::NEG_Y, 1.0)]),
        Shape::CloudPlane => planes(r, &[(Vec3::Y, 1.0), (Vec3::NEG_Y, 0.0)]),
        Shape::Sphere => quadric(r, d.dot(d), o.dot(d), o.dot(o) - 1.0, |p| p)
            .into_iter()
            .flatten()
            .map(|iv| iv.span(r))
            .collect(),
        Shape::Cylinder => quadric(
            r,
            d.x * d.x + d.z * d.z,
            o.x * d.x + o.z * d.z,
            o.x * o.x + o.z * o.z - 1.0,
            |p| Vec3::new(p.x, 0.0, p.z),
        )
        .into_iter()
        .flatten()
        .filter_map(slab)
        .map(|iv| iv.span(r))
        .collect(),
        Shape::Cone => {
            // x² + z² <= ((1 - y) / 2)²: a double cone; the slab keeps the lower nappe.
            let u = 1.0 - o.y;
            quadric(
                r,
                d.x * d.x + d.z * d.z - d.y * d.y / 4.0,
                o.x * d.x + o.z * d.z + u * d.y / 4.0,
                o.x * o.x + o.z * o.z - u * u / 4.0,
                |p| Vec3::new(p.x, (1.0 - p.y) / 4.0, p.z),
            )
            .into_iter()
            .flatten()
            .filter_map(slab)
            .map(|iv| iv.span(r))
            .collect()
        }
        Shape::Cube => planes(
            r,
            &[
                (Vec3::X, 1.0),
                (Vec3::NEG_X, 1.0),
                (Vec3::Y, 1.0),
                (Vec3::NEG_Y, 1.0),
                (Vec3::Z, 1.0),
                (Vec3::NEG_Z, 1.0),
            ],
        ),
        Shape::Pyramid => planes(
            r,
            &[
                (Vec3::NEG_Y, 1.0),
                (Vec3::new(2.0, 1.0, 0.0), 1.0),
                (Vec3::new(-2.0, 1.0, 0.0), 1.0),
                (Vec3::new(0.0, 1.0, 2.0), 1.0),
                (Vec3::new(0.0, 1.0, -2.0), 1.0),
            ],
        ),
        Shape::Ground | Shape::Water => planes(r, &[(Vec3::Y, 0.0)]),
        Shape::Disc => flat(r, |p| p.x * p.x + p.z * p.z <= 1.0),
        Shape::Square => flat(r, |p| p.x.abs() <= 1.0 && p.z.abs() <= 1.0),
        Shape::Torus { minor } => torus(r, *minor),
    };
    out.sort_by(|a, b| a.enter.t.total_cmp(&b.enter.t));
    out
}

/// Object-space bounding sphere; `None` for the endless Ground, Water,
/// slab and cloud plane.
pub fn bound(shape: &Shape) -> Option<(Vec3, f32)> {
    let s2 = std::f32::consts::SQRT_2;
    Some(match shape {
        Shape::Sphere | Shape::Disc | Shape::Blob { .. } => (Vec3::ZERO, 1.0),
        Shape::Cube => (Vec3::ZERO, 3f32.sqrt()),
        Shape::Cylinder | Shape::Square => (Vec3::ZERO, s2),
        // Smallest spheres through the tip and the base rim / corners.
        Shape::Cone => (Vec3::new(0.0, -0.25, 0.0), 1.25),
        Shape::Pyramid => (Vec3::new(0.0, -0.5, 0.0), 1.5),
        Shape::Torus { minor } => (Vec3::ZERO, 1.0 + minor.abs()),
        Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane => return None,
    })
}

/// One shape placed in the world, ready for tracing.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub id: u64,
    /// World to object.
    pub inv: Mat4,
    /// Object to world.
    pub m: Mat4,
    /// Object normals to world: the inverse transpose of `m`'s 3×3 part.
    pub normal_m: Mat3,
    /// Conservative world-space bounding sphere.
    pub world_bound: Option<(Vec3, f32)>,
    /// Disc, Square or picture.
    pub flat: bool,
}

/// An upper bound on how much `m` stretches any direction: the square root
/// of MᵀM's largest Gershgorin row sum. A turn times a size gives the
/// largest |size| (to rounding).
pub fn stretch(m: &Mat4) -> f32 {
    let c = [
        m.x_axis.truncate(),
        m.y_axis.truncate(),
        m.z_axis.truncate(),
    ];
    c.iter()
        .map(|a| c.iter().map(|b| a.dot(*b).abs()).sum::<f32>())
        .fold(0.0, f32::max)
        .sqrt()
}

/// A slab's or cloud plane's thickness under world matrix `m`: its y
/// column's length (a group may stretch it), at least 0.001.
pub fn layer_thickness(m: &Mat4) -> f32 {
    m.y_axis.truncate().length().max(1e-3)
}

impl Prepared {
    /// Shape `g` placed by object-to-world matrix `m` (a world matrix).
    ///
    /// A slab or cloud plane ignores turn and the other sizes: it is placed
    /// by its height and thickness alone, so its unit layer stretches to
    /// [`layer_thickness`] and its x and z are the world's.
    pub fn new(id: u64, g: &Geom, m: Mat4) -> Prepared {
        let m = match g {
            Geom::Prim(Shape::Slab | Shape::CloudPlane) => {
                Mat4::from_translation(Vec3::new(0.0, m.w_axis.y, 0.0))
                    * Mat4::from_scale(Vec3::new(1.0, layer_thickness(&m), 1.0))
            }
            _ => m,
        };
        let inv = m.inverse();
        let local = match g {
            Geom::Prim(shape) => bound(shape),
            Geom::Mesh(mg) => {
                let (lo, hi) = mg.bounds();
                Some(((lo + hi) * 0.5, (hi - lo).length() * 0.5))
            }
            Geom::Picture(pg) => Some((Vec3::ZERO, pg.half.length())),
            Geom::Blobs(b) => {
                let (lo, hi) = b.bounds();
                Some(((lo + hi) * 0.5, (hi - lo).length() * 0.5))
            }
        };
        let world_bound = local.map(|(c, r)| (m.transform_point3(c), r * stretch(&m)));
        Prepared {
            id,
            inv,
            m,
            normal_m: Mat3::from_mat4(inv).transpose(),
            world_bound,
            flat: matches!(
                g,
                Geom::Prim(Shape::Disc | Shape::Square) | Geom::Picture(_)
            ),
        }
    }
}

/// The nearest surface crossing with `t` in (t_min, t_max), in world space,
/// and whether the ray was inside the solid there (an exit). Normals are
/// outward and unit; flat shapes keep their +y normal and are never "inside".
///
/// Ground and Water ignore turn and size: they are the world half-space
/// y ≤ `pos.y`, and their `local` is the world point minus (0, pos.y, 0).
/// A slab and a cloud plane are the same but for their thickness; their
/// normals are ±y in the world too.
///
/// A mesh reports its nearest triangle crossing. A picture is flat like a
/// Disc, and where its texel is less than half opaque it isn't there: the
/// ray passes on to whatever is behind.
pub fn first_hit(p: &Prepared, g: &Geom, ray: &Ray, t_min: f32, t_max: f32) -> Option<(Hit, bool)> {
    if let Some((c, r)) = p.world_bound {
        let r = r * (1.0 + 1e-4);
        let oc = ray.o - c;
        let a = ray.d.dot(ray.d);
        let b = oc.dot(ray.d);
        let disc = b * b - a * (oc.dot(oc) - r * r);
        if disc < 0.0 {
            return None;
        }
        let sq = disc.sqrt();
        if (-b + sq) / a <= t_min || (-b - sq) / a >= t_max {
            return None;
        }
    }
    let object_ray = || Ray {
        o: p.inv.transform_point3(ray.o),
        d: p.inv.transform_vector3(ray.d),
    };
    let to_world = |n: Vec3| (p.normal_m * n).normalize_or(n);
    let shape = match g {
        Geom::Prim(shape) => shape,
        Geom::Mesh(mg) => {
            return mg
                .bvh()
                .first(&mg.mesh, &object_ray(), t_min, t_max)
                .map(|(h, inside)| {
                    (
                        Hit {
                            n: to_world(h.n),
                            ..h
                        },
                        inside,
                    )
                });
        }
        Geom::Blobs(b) => {
            return b.first(&object_ray(), t_min, t_max).map(|(h, inside)| {
                (
                    Hit {
                        n: to_world(h.n),
                        ..h
                    },
                    inside,
                )
            });
        }
        Geom::Picture(pg) => {
            let r = object_ray();
            let t = -r.o.z / r.d.z;
            if !(t > t_min && t < t_max) {
                return None;
            }
            let q = r.at(t);
            let local = Vec3::new(q.x, q.y, 0.0);
            if q.x.abs() > pg.half.x || q.y.abs() > pg.half.y || pg.texel_at(local)[3] < 0.5 {
                return None;
            }
            let h = Hit {
                t,
                n: to_world(Vec3::Z),
                local,
                tag: 0,
            };
            return Some((h, false));
        }
    };
    let plane = matches!(
        shape,
        Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane
    );
    for s in prim_spans(p, shape, ray) {
        let (h, inside) = if s.enter.t > t_min {
            (s.enter, false)
        } else {
            match s.exit {
                Some(e) if e.t > t_min => (e, true),
                _ => continue,
            }
        };
        if h.t >= t_max {
            return None;
        }
        let n = if plane { h.n } else { to_world(h.n) };
        return Some((Hit { n, ..h }, inside));
    }
    None
}

/// [`intersect`] for a placed primitive, `ray` in world space. A slab's or
/// cloud plane's `local` is the world point less its height (as Ground's
/// is), not its unit layer's.
fn prim_spans(p: &Prepared, shape: &Shape, ray: &Ray) -> Vec<Span> {
    let mut out = intersect(shape, &local_ray(p, shape, ray));
    if matches!(shape, Shape::Slab | Shape::CloudPlane) {
        let th = p.m.y_axis.y;
        for s in &mut out {
            s.enter.local.y *= th;
            if let Some(e) = &mut s.exit {
                e.local.y *= th;
            }
        }
    }
    out
}

/// World point `x` in object `g`'s own space: through the inverse
/// placement, or for the endless Ground, Water, slab and cloud plane, less
/// their height.
pub fn local_point(p: &Prepared, g: &Geom, x: Vec3) -> Vec3 {
    match g {
        Geom::Prim(Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane) => {
            x - Vec3::new(0.0, p.m.w_axis.y, 0.0)
        }
        _ => p.inv.transform_point3(x),
    }
}

/// `ray` in `shape`'s own space, keeping world `t`: through the inverse
/// placement, or for Ground and Water (which ignore turn and size) just
/// shifted down by their height.
fn local_ray(p: &Prepared, shape: &Shape, ray: &Ray) -> Ray {
    match shape {
        Shape::Ground | Shape::Water => Ray {
            o: ray.o - Vec3::new(0.0, p.m.w_axis.y, 0.0),
            d: ray.d,
        },
        _ => Ray {
            o: p.inv.transform_point3(ray.o),
            d: p.inv.transform_vector3(ray.d),
        },
    }
}

/// Every stretch of world `ray` inside the placed solid, sorted by `t`
/// (world, may start behind the ray's origin); `local` and normals stay
/// in object space. Empty for a picture, and when the ray misses the
/// bounding sphere. An open mesh can leave its last span without an exit.
pub fn spans(p: &Prepared, g: &Geom, ray: &Ray) -> Vec<Span> {
    if let Some((c, r)) = p.world_bound {
        let oc = ray.o - c;
        let b = oc.dot(ray.d);
        let disc = b * b - ray.d.dot(ray.d) * (oc.dot(oc) - r * r * (1.0 + 2e-4));
        if disc < 0.0 {
            return Vec::new();
        }
    }
    match g {
        Geom::Prim(shape) => prim_spans(p, shape, ray),
        Geom::Mesh(mg) => {
            let r = Ray {
                o: p.inv.transform_point3(ray.o),
                d: p.inv.transform_vector3(ray.d),
            };
            mg.bvh().spans(&mg.mesh, &r)
        }
        Geom::Blobs(b) => b.spans(&Ray {
            o: p.inv.transform_point3(ray.o),
            d: p.inv.transform_vector3(ray.d),
        }),
        Geom::Picture(_) => Vec::new(),
    }
}

/// A stretch of a line, `t0..t1`, with the outward normal at each end.
#[derive(Clone, Copy, Debug)]
struct Iv {
    t0: f32,
    n0: Vec3,
    t1: f32,
    n1: Vec3,
}

impl Iv {
    const ALL: Iv = Iv {
        t0: f32::NEG_INFINITY,
        n0: Vec3::ZERO,
        t1: f32::INFINITY,
        n1: Vec3::ZERO,
    };

    /// Keeps the part with `n·p <= h`; `n` need not be unit.
    fn clip(mut self, r: &Ray, n: Vec3, h: f32) -> Option<Iv> {
        let den = n.dot(r.d);
        let num = h - n.dot(r.o);
        if den == 0.0 {
            if num < 0.0 {
                return None;
            }
        } else {
            let t = num / den;
            if den < 0.0 {
                if t > self.t0 {
                    self.t0 = t;
                    self.n0 = n.normalize();
                }
            } else if t < self.t1 {
                self.t1 = t;
                self.n1 = n.normalize();
            }
        }
        (self.t0 < self.t1).then_some(self)
    }

    fn span(self, r: &Ray) -> Span {
        let hit = |t: f32, n: Vec3, away: Vec3| {
            if t.is_finite() {
                Hit {
                    t,
                    n,
                    local: r.at(t),
                    tag: 0,
                }
            } else {
                // An end at infinity: no real surface; face back along the ray.
                Hit {
                    t,
                    n: away.normalize_or(Vec3::Y),
                    local: r.o,
                    tag: 0,
                }
            }
        };
        Span {
            enter: hit(self.t0, self.n0, -r.d),
            exit: self.t1.is_finite().then(|| hit(self.t1, self.n1, r.d)),
        }
    }
}

/// Where `a t² + 2 b t + c <= 0`: up to two stretches (a < 0 gives two
/// endless ones). `grad` gives the outward normal direction at a point.
fn quadric(r: &Ray, a: f32, b: f32, c: f32, grad: impl Fn(Vec3) -> Vec3) -> [Option<Iv>; 2] {
    let n_at = |t: f32| grad(r.at(t)).normalize_or(Vec3::Y);
    if a == 0.0 {
        if b == 0.0 {
            return [(c <= 0.0).then_some(Iv::ALL), None];
        }
        let t = -c / (2.0 * b);
        let mut iv = Iv::ALL;
        if b > 0.0 {
            iv.t1 = t;
            iv.n1 = n_at(t);
        } else {
            iv.t0 = t;
            iv.n0 = n_at(t);
        }
        return [Some(iv), None];
    }
    let disc = b * b - a * c;
    if disc <= 0.0 {
        // Outside everywhere (a > 0; a tangent graze counts as a miss),
        // or inside everywhere (a < 0).
        return [(a < 0.0).then_some(Iv::ALL), None];
    }
    // Numerically stable roots.
    let q = -(b + b.signum() * disc.sqrt());
    let (r1, r2) = if q == 0.0 {
        (0.0, 0.0)
    } else {
        let (x, y) = (q / a, c / q);
        (x.min(y), x.max(y))
    };
    if a > 0.0 {
        if r1 >= r2 {
            return [None, None];
        }
        [
            Some(Iv {
                t0: r1,
                n0: n_at(r1),
                t1: r2,
                n1: n_at(r2),
            }),
            None,
        ]
    } else {
        [
            Some(Iv {
                t1: r1,
                n1: n_at(r1),
                ..Iv::ALL
            }),
            Some(Iv {
                t0: r2,
                n0: n_at(r2),
                ..Iv::ALL
            }),
        ]
    }
}

/// A convex solid bounded by planes `n·p <= h`.
fn planes(r: &Ray, ps: &[(Vec3, f32)]) -> Vec<Span> {
    ps.iter()
        .try_fold(Iv::ALL, |iv, &(n, h)| iv.clip(r, n, h))
        .map(|iv| vec![iv.span(r)])
        .unwrap_or_default()
}

/// A thin shape in the plane y = 0: one span with enter == exit, normal +y.
fn flat(r: &Ray, inside: impl Fn(Vec3) -> bool) -> Vec<Span> {
    if r.d.y == 0.0 {
        return Vec::new();
    }
    let t = -r.o.y / r.d.y;
    let p = r.at(t);
    let local = Vec3::new(p.x, 0.0, p.z);
    if !t.is_finite() || !inside(local) {
        return Vec::new();
    }
    let h = Hit {
        t,
        n: Vec3::Y,
        local,
        tag: 0,
    };
    vec![Span {
        enter: h,
        exit: Some(h),
    }]
}

/// Torus with major radius 1 about y and tube radius `minor`:
/// (|p|² + 1 − r²)² − 4(x² + z²) <= 0. Solved in f64.
fn torus(r: &Ray, minor: f32) -> Vec<Span> {
    let rr = f64::from(minor.abs());
    let d = r.d.as_dvec3();
    let dl = d.length();
    if dl == 0.0 || !dl.is_finite() {
        return Vec::new();
    }
    let d = d / dl;
    // Start from the point nearest the centre, so the roots sit near 0.
    let o0 = r.o.as_dvec3();
    let tc = -o0.dot(d);
    let o = o0 + d * tc;
    if o.length() > 1.0 + rr {
        return Vec::new();
    }
    let k = o.dot(o) + 1.0 - rr * rr;
    let h = o.dot(d); // ≈ 0, kept for exactness
    let dxz = d.x * d.x + d.z * d.z;
    let oxz = o.x * d.x + o.z * d.z;
    let pxz = o.x * o.x + o.z * o.z;
    // c[i] is the coefficient of s^i.
    let c = [
        k * k - 4.0 * pxz,
        4.0 * h * k - 8.0 * oxz,
        4.0 * h * h + 2.0 * k - 4.0 * dxz,
        4.0 * h,
        1.0,
    ];
    let f = |s: f64| (((c[4] * s + c[3]) * s + c[2]) * s + c[1]) * s + c[0];
    let df = |s: f64| ((4.0 * c[4] * s + 3.0 * c[3]) * s + 2.0 * c[2]) * s + c[1];
    let (mut roots, n) = quartic(c[3], c[2], c[1], c[0]);
    let roots = &mut roots[..n];
    for s in roots.iter_mut() {
        for _ in 0..4 {
            let g = df(*s);
            if g == 0.0 {
                break;
            }
            let step = f(*s) / g;
            *s -= step;
            if step.abs() < 1e-14 {
                break;
            }
        }
    }
    roots.sort_by(f64::total_cmp);
    // Inside stretches between neighbouring roots; this survives doubled,
    // spurious or missed tangent roots. Adjacent stretches are merged.
    let mut ivs: Vec<(f64, f64)> = Vec::new();
    for w in roots.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b > a && f(0.5 * (a + b)) < 0.0 {
            match ivs.last_mut() {
                Some(last) if last.1 == a => last.1 = b,
                _ => ivs.push((a, b)),
            }
        }
    }
    let hit = |s: f64| {
        let p = o + d * s;
        let g = p * (p.dot(p) + 1.0 - rr * rr) - 2.0 * DVec3::new(p.x, 0.0, p.z);
        let t = ((s + tc) / dl) as f32;
        Hit {
            t,
            n: g.normalize_or(DVec3::Y).as_vec3(),
            local: r.at(t),
            tag: 0,
        }
    };
    ivs.into_iter()
        .map(|(a, b)| Span {
            enter: hit(a),
            exit: Some(hit(b)),
        })
        .collect()
}

/// Real roots of x² + b x + c.
fn quadratic(b: f64, c: f64) -> ([f64; 2], usize) {
    let disc = b * b - 4.0 * c;
    if disc < 0.0 {
        return ([0.0; 2], 0);
    }
    let q = -0.5 * (b + b.signum() * disc.sqrt());
    if q == 0.0 {
        return ([0.0, 0.0], 2);
    }
    ([q, c / q], 2)
}

/// Real roots of x³ + a x² + b x + c (Cardano, trigonometric when three).
fn cubic(a: f64, b: f64, c: f64) -> ([f64; 3], usize) {
    let p = (b - a * a / 3.0) / 3.0;
    let q = 0.5 * (2.0 * a * a * a / 27.0 - a * b / 3.0 + c);
    let disc = q * q + p * p * p;
    let shift = a / 3.0;
    let (mut r, n) = if disc < 0.0 {
        let phi = (-q / (-p * p * p).sqrt()).clamp(-1.0, 1.0).acos() / 3.0;
        let m = 2.0 * (-p).sqrt();
        let third = std::f64::consts::FRAC_PI_3;
        (
            [
                m * phi.cos(),
                -m * (phi + third).cos(),
                -m * (phi - third).cos(),
            ],
            3,
        )
    } else {
        let sd = disc.sqrt();
        ([(sd - q).cbrt() - (sd + q).cbrt(), 0.0, 0.0], 1)
    };
    for x in &mut r[..n] {
        *x -= shift;
    }
    (r, n)
}

/// Real roots of x⁴ + a x³ + b x² + c x + d (Ferrari). Roots may be
/// slightly off or repeated near tangencies; callers polish them.
fn quartic(a: f64, b: f64, c: f64, d: f64) -> ([f64; 4], usize) {
    // Depressed: y⁴ + p y² + q y + r, x = y − a/4.
    let a2 = a * a;
    let p = b - 3.0 * a2 / 8.0;
    let q = a2 * a / 8.0 - a * b / 2.0 + c;
    let r = -3.0 * a2 * a2 / 256.0 + a2 * b / 16.0 - a * c / 4.0 + d;
    let mut out = [0.0; 4];
    let mut n = 0;
    if q.abs() < 1e-12 {
        // Biquadratic: y² = z.
        let (zs, zn) = quadratic(p, r);
        for &z in &zs[..zn] {
            if z >= 0.0 {
                out[n] = z.sqrt();
                out[n + 1] = -z.sqrt();
                n += 2;
            }
        }
    } else {
        // Resolvent cubic; its largest real root keeps u and v real.
        let (zs, zn) = cubic(-0.5 * p, -r, 0.5 * r * p - q * q / 8.0);
        let z = zs[..zn].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let u = (z * z - r).max(0.0).sqrt();
        let v = (2.0 * z - p).max(0.0).sqrt();
        let v = if q < 0.0 { -v } else { v };
        for (bq, cq) in [(v, z - u), (-v, z + u)] {
            let (ys, yn) = quadratic(bq, cq);
            out[n..n + yn].copy_from_slice(&ys[..yn]);
            n += yn;
        }
    }
    for x in &mut out[..n] {
        *x -= a / 4.0;
    }
    (out, n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Transform;

    #[test]
    fn stretch_bounds_turns_sizes_and_skews() {
        let at = Transform {
            pos: Vec3::new(3.0, -1.0, 2.0),
            turn: Vec3::new(20.0, -70.0, 35.0),
            size: Vec3::new(0.5, -3.0, 1.5),
        };
        assert!((stretch(&at.matrix()) - 3.0).abs() < 1e-5);
        // A sized parent over a turned child: columns shorter than the
        // largest stretch (2), which the bound still covers.
        let m =
            Mat4::from_scale(Vec3::new(2.0, 1.0, 1.0)) * Mat4::from_rotation_z(45f32.to_radians());
        assert!(m.x_axis.truncate().length() < 1.9);
        let k = stretch(&m);
        assert!(k >= 2.0 - 1e-5, "{k}");
        for d in [Vec3::X, Vec3::Y, Vec3::new(1.0, 1.0, 0.0).normalize()] {
            assert!(m.transform_vector3(d).length() <= k + 1e-5);
        }
    }

    const EPS: f32 = 1e-4;

    fn ray(o: [f32; 3], d: [f32; 3]) -> Ray {
        Ray {
            o: Vec3::from(o),
            d: Vec3::from(d).normalize(),
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).abs().max_element() < 1e-4
    }

    #[track_caller]
    fn one_span(shape: &Shape, r: &Ray) -> Span {
        let s = intersect(shape, r);
        assert_eq!(s.len(), 1, "{shape:?} {r:?}: {s:?}");
        s[0]
    }

    #[track_caller]
    fn check(h: &Hit, t: f32, n: Vec3) {
        assert!(close(h.t, t), "t {} != {t}", h.t);
        assert!(near(h.n, n), "n {} != {n}", h.n);
    }

    #[test]
    fn sphere_hit_front_and_back() {
        let s = one_span(&Shape::Sphere, &ray([0., 0., -5.], [0., 0., 1.]));
        check(&s.enter, 4.0, Vec3::NEG_Z);
        check(&s.exit.unwrap(), 6.0, Vec3::Z);
        assert!(near(s.enter.local, Vec3::NEG_Z));
    }

    #[test]
    fn sphere_miss() {
        assert!(intersect(&Shape::Sphere, &ray([0., 1.01, -5.], [0., 0., 1.])).is_empty());
        assert!(intersect(&Shape::Sphere, &ray([0., 0., -5.], [0., 1., 0.])).is_empty());
    }

    #[test]
    fn cube_hits_face_normals() {
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            for sign in [1.0, -1.0] {
                let n = axis * sign;
                // From outside the +n face, slightly off-centre, heading in.
                let o = n * 5.0 + Vec3::splat(0.3) * (Vec3::ONE - axis);
                let s = one_span(&Shape::Cube, &Ray { o, d: -n });
                check(&s.enter, 4.0, n);
                check(&s.exit.unwrap(), 6.0, -n);
            }
        }
        assert!(intersect(&Shape::Cube, &ray([1.01, 0., -5.], [0., 0., 1.])).is_empty());
    }

    #[test]
    fn cylinder_side_and_caps() {
        let c = Shape::Cylinder;
        let s = one_span(&c, &ray([-5., 0.5, 0.], [1., 0., 0.]));
        check(&s.enter, 4.0, Vec3::NEG_X);
        check(&s.exit.unwrap(), 6.0, Vec3::X);
        let s = one_span(&c, &ray([0.3, 5., 0.2], [0., -1., 0.]));
        check(&s.enter, 4.0, Vec3::Y);
        check(&s.exit.unwrap(), 6.0, Vec3::NEG_Y);
        // Enters the side, leaves through the top cap.
        let s = one_span(&c, &ray([-2., -1., 0.], [1., 1., 0.]));
        assert!(close(s.enter.t, 2f32.sqrt()));
        assert!(near(s.enter.n, Vec3::NEG_X));
        check(&s.exit.unwrap(), 2.0 * 2f32.sqrt(), Vec3::Y);
        assert!(intersect(&c, &ray([0., 1.01, -5.], [0., 0., 1.])).is_empty());
        assert!(intersect(&c, &ray([1.01, 5., 0.], [0., -1., 0.])).is_empty());
    }

    #[test]
    fn cone_tip_and_base() {
        let c = Shape::Cone;
        // Down the axis: in at the tip, out through the base.
        let s = one_span(&c, &ray([0., 5., 0.], [0., -1., 0.]));
        assert!(close(s.enter.t, 4.0));
        assert!((s.enter.n.length() - 1.0).abs() < 1e-4);
        check(&s.exit.unwrap(), 6.0, Vec3::NEG_Y);
        // Across at y = 0, where the radius is 0.5: sloped side normals.
        let s = one_span(&c, &ray([-5., 0., 0.], [1., 0., 0.]));
        let slope = Vec3::new(-2.0, 1.0, 0.0).normalize();
        check(&s.enter, 4.5, slope);
        check(&s.exit.unwrap(), 5.5, Vec3::new(2.0, 1.0, 0.0).normalize());
        // Up from below through the base cap, out of the side.
        let s = one_span(&c, &ray([0.5, -5., 0.], [0., 1., 0.]));
        check(&s.enter, 4.0, Vec3::NEG_Y);
        check(&s.exit.unwrap(), 5.0, Vec3::new(2.0, 1.0, 0.0).normalize());
        // Above the tip, and beside the top: misses (no upper nappe).
        assert!(intersect(&c, &ray([-5., 1.5, 0.], [1., 0., 0.])).is_empty());
        assert!(intersect(&c, &ray([-5., 0.9, 0.2], [1., 0., 0.])).is_empty());
        assert!(intersect(&c, &ray([0., 3., 0.], [0.0, -1.0, 0.0])).len() == 1);
    }

    #[test]
    fn torus_through_hole_misses() {
        let t = Shape::Torus { minor: 0.25 };
        assert!(intersect(&t, &ray([0., 5., 0.], [0., -1., 0.])).is_empty());
        // Through the tube from above instead: one span.
        let s = one_span(&t, &ray([1., 5., 0.], [0., -1., 0.]));
        check(&s.enter, 4.75, Vec3::Y);
        check(&s.exit.unwrap(), 5.25, Vec3::NEG_Y);
    }

    #[test]
    fn torus_side_two_spans() {
        let t = Shape::Torus { minor: 0.25 };
        let s = intersect(&t, &ray([-5., 0., 0.], [1., 0., 0.]));
        assert_eq!(s.len(), 2, "{s:?}");
        check(&s[0].enter, 3.75, Vec3::NEG_X);
        check(&s[0].exit.unwrap(), 4.25, Vec3::X);
        check(&s[1].enter, 5.75, Vec3::NEG_X);
        check(&s[1].exit.unwrap(), 6.25, Vec3::X);
        // Off-axis and oblique, the hits still lie on the surface.
        let r = ray([-4., 0.1, -3.], [1., 0.02, 0.8]);
        let s = intersect(&t, &r);
        assert!(!s.is_empty());
        for sp in &s {
            for h in [sp.enter, sp.exit.unwrap()] {
                let p = r.at(h.t);
                let q = (p.x * p.x + p.z * p.z).sqrt() - 1.0;
                assert!(((q * q + p.y * p.y).sqrt() - 0.25).abs() < 1e-4);
                assert!((h.n.length() - 1.0).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn solids_agree_with_point_samples() {
        type Solid = (Shape, fn(Vec3) -> bool);
        let solids: [Solid; 5] = [
            (Shape::Sphere, |p| p.length() < 1.0),
            (Shape::Cube, |p| p.abs().max_element() < 1.0),
            (Shape::Cylinder, |p| {
                p.x * p.x + p.z * p.z < 1.0 && p.y.abs() < 1.0
            }),
            (Shape::Cone, |p| {
                (p.x * p.x + p.z * p.z).sqrt() < (1.0 - p.y) / 2.0 && p.y > -1.0
            }),
            (Shape::Pyramid, |p| {
                p.x.abs().max(p.z.abs()) < (1.0 - p.y) / 2.0 && p.y > -1.0
            }),
        ];
        let mut seed = 0x9e37_79b9_u32;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        for (shape, solid) in solids {
            for _ in 0..300 {
                // Origins both outside and inside the shape.
                let o = Vec3::new(rnd(), rnd(), rnd()) * 3.0;
                let r = Ray {
                    o,
                    d: Vec3::new(rnd(), rnd(), rnd()).normalize_or(Vec3::X),
                };
                let spans = intersect(&shape, &r);
                assert!(spans.len() <= 1, "{shape:?} {r:?} {spans:?}");
                for i in -1000..1000 {
                    let tt = i as f32 * 0.005;
                    let edge = |s: &Span| {
                        (s.enter.t - tt).abs() < 2e-3 || (s.exit.unwrap().t - tt).abs() < 2e-3
                    };
                    if spans.iter().any(edge) {
                        continue;
                    }
                    let in_span = spans
                        .iter()
                        .any(|s| s.enter.t < tt && tt < s.exit.unwrap().t);
                    assert_eq!(solid(r.at(tt)), in_span, "{shape:?} {r:?} t {tt} {spans:?}");
                }
            }
        }
    }

    #[test]
    fn torus_agrees_with_point_samples() {
        // Deterministic random rays aimed near the torus; every sample point
        // along the ray must be inside exactly when it lies within a span.
        let mut seed = 0x2545_f491_u32;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        for minor in [0.05f32, 0.3, 0.6, 0.95] {
            let t = Shape::Torus { minor };
            for _ in 0..300 {
                let o = Vec3::new(rnd(), rnd(), rnd()).normalize_or(Vec3::X) * 4.0;
                let aim = Vec3::new(rnd(), rnd() * 0.5, rnd()) * 1.5;
                let r = Ray {
                    o,
                    d: (aim - o).normalize(),
                };
                let spans = intersect(&t, &r);
                for sp in &spans {
                    let e = sp.exit.unwrap();
                    assert!(sp.enter.t < e.t);
                    for h in [sp.enter, e] {
                        let p = r.at(h.t);
                        let q = (p.x * p.x + p.z * p.z).sqrt() - 1.0;
                        assert!(((q * q + p.y * p.y).sqrt() - minor).abs() < 1e-3);
                    }
                }
                for i in 0..2000 {
                    let tt = i as f32 * 0.005;
                    let near_edge = spans.iter().any(|s| {
                        (s.enter.t - tt).abs() < 2e-3 || (s.exit.unwrap().t - tt).abs() < 2e-3
                    });
                    if near_edge {
                        continue;
                    }
                    let p = r.at(tt);
                    let q = (p.x * p.x + p.z * p.z).sqrt() - 1.0;
                    let solid = q * q + p.y * p.y < minor * minor;
                    let in_span = spans
                        .iter()
                        .any(|s| s.enter.t < tt && tt < s.exit.unwrap().t);
                    assert_eq!(solid, in_span, "minor {minor} {r:?} t {tt} {spans:?}");
                }
            }
        }
    }

    #[test]
    fn pyramid_apex_and_base() {
        let p = Shape::Pyramid;
        let s = one_span(&p, &ray([0., 5., 0.], [0., -1., 0.]));
        assert!(close(s.enter.t, 4.0));
        check(&s.exit.unwrap(), 6.0, Vec3::NEG_Y);
        // At y = 0 the half-width is 0.5.
        let s = one_span(&p, &ray([-5., 0., 0.], [1., 0., 0.]));
        check(&s.enter, 4.5, Vec3::new(-2.0, 1.0, 0.0).normalize());
        check(&s.exit.unwrap(), 5.5, Vec3::new(2.0, 1.0, 0.0).normalize());
        let s = one_span(&p, &ray([0., 0., -5.], [0., 0., 1.]));
        check(&s.enter, 4.5, Vec3::new(0.0, 1.0, -2.0).normalize());
        // The base reaches the corners, which a cone wouldn't.
        let s = one_span(&p, &ray([0.9, -5., 0.9], [0., 1., 0.]));
        check(&s.enter, 4.0, Vec3::NEG_Y);
        assert!(intersect(&p, &ray([0., 1.01, -5.], [0., 0., 1.])).is_empty());
    }

    #[test]
    fn disc_inside_radius_only() {
        let d = Shape::Disc;
        let s = one_span(&d, &ray([0.6, 5., 0.6], [0., -1., 0.]));
        check(&s.enter, 5.0, Vec3::Y);
        assert_eq!(s.exit, Some(s.enter));
        assert!(near(s.enter.local, Vec3::new(0.6, 0.0, 0.6)));
        // Outside the radius (but inside the square's corner): miss.
        assert!(intersect(&d, &ray([0.8, 5., 0.8], [0., -1., 0.])).is_empty());
        // Edge-on: miss.
        assert!(intersect(&d, &ray([-5., 0., 0.], [1., 0., 0.])).is_empty());
    }

    #[test]
    fn square_one_sided_thin() {
        let q = Shape::Square;
        let s = one_span(&q, &ray([0.8, 5., 0.8], [0., -1., 0.]));
        check(&s.enter, 5.0, Vec3::Y);
        assert_eq!(s.exit, Some(s.enter));
        // From below it still hits, with the same geometric normal.
        let s = one_span(&q, &ray([0.8, -3., -0.8], [0., 1., 0.]));
        check(&s.enter, 3.0, Vec3::Y);
        assert_eq!(s.exit, Some(s.enter));
        assert!(intersect(&q, &ray([1.1, 5., 0.], [0., -1., 0.])).is_empty());
        // first_hit never reports a flat shape as entered from inside.
        let p = Prepared::new(1, &Geom::Prim(q), Mat4::IDENTITY);
        assert!(p.flat);
        let (h, inside) = first_hit(
            &p,
            &Geom::Prim(q),
            &ray([0., -3., 0.], [0., 1., 0.]),
            EPS,
            1e9,
        )
        .unwrap();
        assert!(close(h.t, 3.0) && !inside);
    }

    #[test]
    fn ground_from_above_and_below() {
        let g = Shape::Ground;
        assert_eq!(bound(&g), None);
        let s = one_span(&g, &ray([1., 5., 2.], [0., -1., 0.]));
        check(&s.enter, 5.0, Vec3::Y);
        assert_eq!(s.exit, None);
        // From below, looking up: inside, the plane is the exit.
        let s = one_span(&g, &ray([1., -5., 2.], [0., 1., 0.]));
        assert!(s.enter.t < 0.0);
        check(&s.exit.unwrap(), 5.0, Vec3::Y);
        // Above, looking up: nothing ahead.
        let p = Prepared::new(1, &Geom::Prim(g), Mat4::IDENTITY);
        assert!(
            first_hit(
                &p,
                &Geom::Prim(g),
                &ray([0., 5., 0.], [0., 1., 0.]),
                EPS,
                1e9
            )
            .is_none()
        );
        let (h, inside) = first_hit(
            &p,
            &Geom::Prim(g),
            &ray([0., 5., 0.], [0., -1., 0.]),
            EPS,
            1e9,
        )
        .unwrap();
        assert!(close(h.t, 5.0) && !inside);
        let (h, inside) = first_hit(
            &p,
            &Geom::Prim(g),
            &ray([0., -5., 0.], [0., 1., 0.]),
            EPS,
            1e9,
        )
        .unwrap();
        assert!(close(h.t, 5.0) && inside);
        check(&h, 5.0, Vec3::Y);
    }

    #[test]
    fn water_plane_at_height() {
        let w = Shape::Water;
        // Turn and size are ignored for the endless planes; only pos.y counts.
        let at = Transform {
            pos: Vec3::new(3.0, -0.5, 7.0),
            turn: Vec3::new(30.0, 40.0, 50.0),
            size: Vec3::new(2.0, 0.1, 5.0),
        };
        let p = Prepared::new(9, &Geom::Prim(w), at.matrix());
        assert_eq!(p.world_bound, None);
        let r = ray([0., 4.5, 0.], [0., -3., 4.]);
        let (h, inside) = first_hit(&p, &Geom::Prim(w), &r, EPS, 1e9).unwrap();
        assert!(!inside);
        check(&h, 25.0 / 3.0, Vec3::Y);
        assert!(close(r.at(h.t).y, -0.5));
        // Pattern space is the world point lifted to the plane's height.
        assert!(near(h.local, r.at(h.t) + Vec3::new(0.0, 0.5, 0.0)));
        // t_max cuts it off.
        assert!(first_hit(&p, &Geom::Prim(w), &r, EPS, 8.0).is_none());
    }

    #[test]
    fn transformed_sphere_world_t() {
        // Stretched to 2 along x, then turned 90° about y (so the long axis
        // lies along world z), then moved to (1, 2, 3):
        // (x-1)² + (y-2)² + (z-3)²/4 <= 1.
        let at = Transform {
            pos: Vec3::new(1.0, 2.0, 3.0),
            turn: Vec3::new(0.0, 90.0, 0.0),
            size: Vec3::new(2.0, 1.0, 1.0),
        };
        let shape = Shape::Sphere;
        let p = Prepared::new(4, &Geom::Prim(shape), at.matrix());
        let (c, r) = p.world_bound.unwrap();
        assert!(near(c, at.pos) && close(r, 2.0));
        // Along +x at z = 4: (x-1)² <= 3/4.
        let ry = ray([-5., 2., 4.], [1., 0., 0.]);
        let (h, inside) = first_hit(&p, &Geom::Prim(shape), &ry, EPS, 1e9).unwrap();
        assert!(!inside);
        let x = 1.0 - 0.75f32.sqrt();
        assert!(close(h.t, x + 5.0), "{}", h.t);
        let n = Vec3::new(x - 1.0, 0.0, (4.0 - 3.0) / 4.0).normalize();
        assert!(near(h.n, n), "{} vs {n}", h.n);
        assert!((h.n.length() - 1.0).abs() < 1e-5);
        assert!(h.n.dot(ry.d) < 0.0);
        // Along the long axis: in at z = 1, out at z = 5.
        let ry = ray([1., 2., -5.], [0., 0., 1.]);
        let (h, _) = first_hit(&p, &Geom::Prim(shape), &ry, EPS, 1e9).unwrap();
        check(&h, 6.0, Vec3::NEG_Z);
        // A miss well clear of the bound.
        assert!(
            first_hit(
                &p,
                &Geom::Prim(shape),
                &ray([-5., 5., 4.], [1., 0., 0.]),
                EPS,
                1e9
            )
            .is_none()
        );
    }

    #[test]
    fn inside_origin_reports_inside() {
        let at = Transform {
            pos: Vec3::new(0.0, 1.0, 0.0),
            ..Transform::default()
        };
        for shape in [Shape::Sphere, Shape::Cube, Shape::Cylinder] {
            let p = Prepared::new(2, &Geom::Prim(shape), at.matrix());
            let (h, inside) = first_hit(
                &p,
                &Geom::Prim(shape),
                &ray([0., 1., 0.], [1., 0., 0.]),
                EPS,
                1e9,
            )
            .unwrap();
            assert!(inside, "{shape:?}");
            check(&h, 1.0, Vec3::X);
        }
        // Just past the exit: nothing.
        let p = Prepared::new(2, &Geom::Prim(Shape::Sphere), at.matrix());
        assert!(
            first_hit(
                &p,
                &Geom::Prim(Shape::Sphere),
                &ray([1.01, 1., 0.], [1., 0., 0.]),
                EPS,
                1e9
            )
            .is_none()
        );
        // Behind the ray start, the torus's second span is still found.
        let t = Shape::Torus { minor: 0.25 };
        let p = Prepared::new(3, &Geom::Prim(t), Mat4::IDENTITY);
        let (h, inside) = first_hit(
            &p,
            &Geom::Prim(t),
            &ray([-1., 0., 0.], [1., 0., 0.]),
            EPS,
            1e9,
        )
        .unwrap();
        assert!(inside);
        check(&h, 0.25, Vec3::X);
        let (h, inside) = first_hit(
            &p,
            &Geom::Prim(t),
            &ray([0., 0., 0.], [1., 0., 0.]),
            EPS,
            1e9,
        )
        .unwrap();
        assert!(!inside);
        check(&h, 0.75, Vec3::NEG_X);
    }

    #[test]
    fn bounds_contain_shapes() {
        for (shape, pts) in [
            (Shape::Cube, vec![Vec3::ONE, -Vec3::ONE]),
            (Shape::Cone, vec![Vec3::Y, Vec3::new(1.0, -1.0, 0.0)]),
            (
                Shape::Pyramid,
                vec![
                    Vec3::Y,
                    Vec3::new(1.0, -1.0, 1.0),
                    Vec3::new(-1.0, -1.0, -1.0),
                ],
            ),
            (
                Shape::Torus { minor: 0.5 },
                vec![Vec3::new(1.5, 0.0, 0.0), Vec3::new(1.0, 0.5, 0.0)],
            ),
            (Shape::Square, vec![Vec3::new(1.0, 0.0, 1.0)]),
        ] {
            let (c, r) = bound(&shape).unwrap();
            for q in pts {
                assert!((q - c).length() <= r + 1e-5, "{shape:?} {q}");
            }
        }
    }
}
