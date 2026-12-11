//! Whitted shading: local light with sharp shadows, mirror reflection, and
//! refraction with a Schlick Fresnel term.

use super::pattern::{bumped_normal, surface_colour};
use super::{Hit, MAX_DEPTH, Ray, Tracer, first_hit};
use crate::geom::Geom;
use crate::scene::material::Rgb;
use glam::Vec3;

/// Secondary rays start this far off the surface.
const EPS: f32 = 1e-3;
/// Hits nearer than this along a ray are ignored.
const T_MIN: f32 = 1e-4;
/// Rays that can add less than this to the pixel are not traced.
const MIN_WEIGHT: f32 = 1.0 / 512.0;

fn mul(a: Rgb, b: Rgb) -> Rgb {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

fn scale(a: Rgb, k: f32) -> Rgb {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn add(a: &mut Rgb, b: Rgb) {
    for i in 0..3 {
        a[i] += b[i];
    }
}

fn reflect(d: Vec3, n: Vec3) -> Vec3 {
    d - 2.0 * d.dot(n) * n
}

/// Snell refraction of unit `d` through unit `n` (facing against `d`), `eta` =
/// n1/n2. `None` on total internal reflection.
fn refract(d: Vec3, n: Vec3, eta: f32) -> Option<Vec3> {
    let c = -d.dot(n);
    let k = 1.0 - eta * eta * (1.0 - c * c);
    (k >= 0.0).then(|| (eta * d + (eta * c - k.sqrt()) * n).normalize_or(d))
}

fn schlick(cos: f32, n1: f32, n2: f32) -> f32 {
    let r0 = ((n1 - n2) / (n1 + n2)).powi(2);
    r0 + (1.0 - r0) * (1.0 - cos.clamp(0.0, 1.0)).powi(5)
}

impl Tracer {
    /// Linear colour seen along `ray` (unit direction), `depth` bounces in.
    pub fn shade(&self, ray: &Ray, depth: u32) -> Rgb {
        self.trace(ray, depth, 1.0)
    }

    /// The nearest hit: object index, hit, and whether the ray was inside.
    pub(super) fn nearest(&self, ray: &Ray) -> Option<(usize, Hit, bool)> {
        let mut best = None;
        let mut t_max = f32::INFINITY;
        for (i, o) in self.objs.iter().enumerate() {
            if let Some((h, inside)) = first_hit(&o.p, &o.geom, ray, T_MIN, t_max) {
                t_max = h.t;
                best = Some((i, h, inside));
            }
        }
        best
    }

    /// A ray that hits nothing sees the sky; one starting under a Ground or
    /// Water plane (the camera below it, or a ray sunk into deep water) sees
    /// that plane's material, darkened.
    fn miss(&self, ray: &Ray) -> Rgb {
        for &i in &self.planes {
            let o = &self.objs[i];
            let y = o.p.m.w_axis.y;
            if ray.o.y < y {
                let local = ray.o - Vec3::new(0.0, y, 0.0);
                let sun = scale(self.sky.sun_light(), 0.25 * self.sky.sun_dir().y.max(0.0));
                let mut light = self.sky.ambient();
                add(&mut light, sun);
                return mul(surface_colour(&o.m, local), light);
            }
        }
        let c = self.sky.background(ray.o, ray.d);
        self.sky.atmosphere(c, ray, f32::INFINITY)
    }

    /// How much light gets from the start of `ray` to `dist` along it: opaque
    /// objects block it, see-through ones pass `clear × colour` each.
    fn transmit(&self, ray: &Ray, dist: f32) -> Rgb {
        let mut tr = [1.0f32; 3];
        for o in &self.objs {
            if let Some((h, _)) = first_hit(&o.p, &o.geom, ray, T_MIN, dist) {
                let m = o.material(&h);
                let clear = m.clear.clamp(0.0, 1.0);
                if clear <= 0.0 {
                    return [0.0; 3];
                }
                tr = mul(tr, scale(o.colour(&m, h.local), clear));
                if tr.iter().all(|c| *c < 1e-4) {
                    return [0.0; 3];
                }
            }
        }
        tr
    }

    /// `shade`, skipping secondary rays that would add less than `MIN_WEIGHT`
    /// to a pixel already weighted by `weight`.
    fn trace(&self, ray: &Ray, depth: u32, weight: f32) -> Rgb {
        let Some((i, hit, inside)) = self.nearest(ray) else {
            return self.miss(ray);
        };
        let o = &self.objs[i];
        let m = &*o.material(&hit);
        let p = ray.at(hit.t);
        let surf = o.colour(m, hit.local);
        let amb = self.sky.ambient();
        if depth >= MAX_DEPTH {
            return self.sky.atmosphere(mul(amb, surf), ray, hit.t);
        }

        // The geometric normal on the ray's side, then bumped.
        let nf = if hit.n.dot(ray.d) > 0.0 {
            -hit.n
        } else {
            hit.n
        };
        let mut n = bumped_normal(m, hit.local, nf);
        if n.dot(ray.d) > -1e-3 {
            n = nf;
        }
        let off = |d: Vec3| {
            if d.dot(nf) >= 0.0 {
                p + nf * EPS
            } else {
                p - nf * EPS
            }
        };

        let mirror = m.mirror.clamp(0.0, 1.0);
        let clear = m.clear.clamp(0.0, 1.0);
        let kd = (1.0 - mirror) * (1.0 - clear);
        let t_amt = clear * (1.0 - mirror);

        // Fresnel split of the see-through part.
        let mut fresnel = 0.0;
        let mut through = None;
        if t_amt > 0.0 {
            let cos_i = -ray.d.dot(n);
            let bend = m.bend.max(1.0);
            if o.p.flat {
                // A thin sheet: the ray leaves as it came in.
                fresnel = schlick(cos_i, 1.0, bend);
                through = Some(ray.d);
            } else {
                let (n1, n2) = if inside { (bend, 1.0) } else { (1.0, bend) };
                match refract(ray.d, n, n1 / n2) {
                    Some(t) => {
                        let cos = if n1 > n2 { -t.dot(n) } else { cos_i };
                        fresnel = schlick(cos, n1, n2);
                        through = Some(t);
                    }
                    None => fresnel = 1.0,
                }
            }
        }
        let refl_w = mirror + t_amt * fresnel;
        let trans_w = t_amt * (1.0 - fresnel);

        // Local light: ambient, then each light's diffuse and highlight.
        let mut c = [0.0f32; 3];
        if kd > 0.0 || m.gloss > 0.0 {
            let v = -ray.d;
            let mut diffuse = amb;
            let mut spec = [0.0f32; 3];
            let sun = self
                .sun_on
                .then(|| (self.sky.sun_dir(), self.sky.sun_light(), f32::INFINITY));
            let lamps = self.lamps.iter().map(|l| {
                let to = l.pos - p;
                let d = to.length();
                let fall = 1.0 / (1.0 + (d / l.range).powi(2));
                (to / d.max(1e-6), scale(l.colour, fall), d)
            });
            // A picture is a two-sided card (R34): lit from whichever side
            // the light is on.
            let card = matches!(o.geom, Geom::Picture(_));
            for (l, colour, dist) in sun.into_iter().chain(lamps) {
                let (nf, n) = if card && nf.dot(l) < 0.0 {
                    (-nf, -n)
                } else {
                    (nf, n)
                };
                if nf.dot(l) <= 0.0 {
                    continue;
                }
                let tr = self.transmit(
                    &Ray {
                        o: p + nf * EPS,
                        d: l,
                    },
                    dist,
                );
                if tr == [0.0; 3] {
                    continue;
                }
                let lc = mul(colour, tr);
                add(&mut diffuse, scale(lc, n.dot(l).max(0.0)));
                if m.gloss > 0.0 {
                    let hv = (l + v).normalize_or_zero();
                    let s = m.gloss * n.dot(hv).max(0.0).powf(m.shine.max(1.0));
                    add(&mut spec, scale(lc, s));
                }
            }
            c = scale(mul(diffuse, surf), kd);
            add(&mut c, spec);
        }

        if refl_w > 0.0 && weight * refl_w > MIN_WEIGHT {
            let mut r = reflect(ray.d, n);
            if r.dot(nf) <= 0.0 {
                r = reflect(ray.d, nf);
            }
            let rc = self.trace(&Ray { o: off(r), d: r }, depth + 1, weight * refl_w);
            let tint = if m.metal { surf } else { [1.0; 3] };
            add(&mut c, mul(rc, scale(tint, mirror)));
            add(&mut c, scale(rc, t_amt * fresnel));
        }

        if let Some(t) = through
            && weight * trans_w > MIN_WEIGHT
        {
            let tc = self.trace(&Ray { o: off(t), d: t }, depth + 1, weight * trans_w);
            // Coloured once, on the way in.
            let tint = if inside { [1.0; 3] } else { surf };
            add(&mut c, mul(tc, scale(tint, trans_w)));
        }

        self.sky.atmosphere(c, ray, hit.t)
    }
}
