//! Whitted shading: local light with sharp shadows, mirror reflection, and
//! refraction with a Schlick Fresnel term; and the render effects (soft sun,
//! blurred mirrors, sky light) that soften them.

use super::pattern::bumped_normal;
use super::sample::{self, rand2, square_grid};
use super::sky::MOON_RADIUS_DEG;
use super::volume::T_STOP;
use super::{Beam, Ctx, Hit, Lamp, MAX_DEPTH, Obj, Ray, Tracer, first_hit};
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

/// Calls `light(direction, colour, distance)` for each sample of `lamp`
/// seen from `p`: one for a point, spot or square light, or a grid of them
/// over an area light or (with soft shadows) a light's sphere.
fn lamp_light(
    lamp: &Lamp,
    k: u32,
    p: Vec3,
    depth: u32,
    ctx: Ctx,
    light: &mut impl FnMut(Vec3, Rgb, f32),
) {
    let fall = |d: f32| 1.0 / (1.0 + (d / lamp.range).powi(2));
    let to = lamp.pos - p;
    let d = to.length();
    let dir = to / d.max(1e-6);
    let beam = lamp.beam_toward(-dir);
    if beam <= 0.0 {
        return;
    }
    let colour = scale(lamp.colour, beam);
    let n = ctx.grid.clamp(1, 4);
    let w = 1.0 / (n * n) as f32;
    let cell = |i: u32| {
        let stream = sample::LAMP
            .wrapping_add(k.wrapping_mul(256))
            .wrapping_add(i);
        square_grid(n, i, rand2(ctx.px, ctx.py, ctx.s, depth, stream))
    };
    match lamp.beam {
        Beam::Area { ex, ez } => {
            // A Lambert emitter facing −y.
            let up = lamp.axes.y_axis;
            for i in 0..n * n {
                let (u, v) = cell(i);
                let to = lamp.pos + ex * (u - 0.5) + ez * (v - 0.5) - p;
                let d = to.length();
                let l = to / d.max(1e-6);
                let cos = l.dot(up);
                if cos > 0.0 {
                    light(l, scale(colour, fall(d) * cos * w), d);
                }
            }
        }
        _ if lamp.soft > 0.0 && d > 1e-6 => {
            // Over the sphere's disc as seen from `p`.
            let (t, b) = sample::basis(dir);
            for i in 0..n * n {
                let (u, v) = cell(i);
                let o = sample::disc(u, v) * lamp.soft;
                let to = to + t * o.x + b * o.y;
                let d = to.length();
                light(to / d.max(1e-6), scale(colour, fall(d) * w), d);
            }
        }
        _ => light(dir, scale(colour, fall(d)), d),
    }
}

/// Calls `light` for a light `colour` from far away along unit `l`: once,
/// or (`half`, soft shadows) over a grid of n×n cells of a disc `half`
/// radians across, drawing from `stream`.
fn far_light(
    l: Vec3,
    colour: Rgb,
    half: Option<f32>,
    stream: u32,
    depth: u32,
    ctx: Ctx,
    light: &mut impl FnMut(Vec3, Rgb, f32),
) {
    match half {
        Some(half) => {
            let n = ctx.grid.clamp(1, 4);
            let colour = scale(colour, 1.0 / (n * n) as f32);
            for i in 0..n * n {
                let r = rand2(ctx.px, ctx.py, ctx.s, depth, stream + i);
                let (u, v) = square_grid(n, i, r);
                light(sample::cone(l, half, u, v), colour, f32::INFINITY);
            }
        }
        None => light(l, colour, f32::INFINITY),
    }
}

/// Light `tr` through `o`'s surface at `hit`: times its colour and
/// see-through. False when nothing gets through.
fn pass_through(o: &Obj, h: &Hit, tr: &mut Rgb) -> bool {
    let m = o.material(h);
    // Only a layer can change the see-through: without one,
    // an opaque hit needs no colour.
    let layered = (!m.layers.is_empty()).then(|| o.surface(&m, h));
    let clear = layered.map_or(m.clear, |s| s.clear).clamp(0.0, 1.0);
    if clear <= 0.0 {
        return false;
    }
    let colour = layered.unwrap_or_else(|| o.surface(&m, h)).colour;
    *tr = mul(*tr, scale(colour, clear));
    !tr.iter().all(|c| *c < 1e-4)
}

impl Tracer {
    /// Linear colour seen along `ray` (unit direction), `depth` bounces in,
    /// as sample 0 of pixel (0, 0) at Draft.
    pub fn shade(&self, ray: &Ray, depth: u32) -> Rgb {
        self.trace(ray, depth, 1.0, Ctx::new(0, 0, 0, 1))
    }

    /// Linear colour seen along camera `ray`, drawing samples from `ctx`.
    pub fn shade_with(&self, ray: &Ray, ctx: Ctx) -> Rgb {
        self.trace(ray, 0, 1.0, ctx)
    }

    /// The nearest hit: object index, hit, and whether the ray was inside.
    pub(super) fn nearest(&self, ray: &Ray) -> Option<(usize, Hit, bool)> {
        let mut best = None;
        let mut t_max = f32::INFINITY;
        for (i, o) in self.objs.iter().enumerate() {
            // A volume has no surface; a solid's members are traced in it.
            if o.vol.is_some() || o.member {
                continue;
            }
            if let Some((h, inside)) = first_hit(&o.p, &o.geom, ray, T_MIN, t_max) {
                t_max = h.t;
                best = Some((i, h, inside));
            }
        }
        for s in &self.solids {
            if s.filled {
                continue;
            }
            if let Some((i, h, inside)) = s.first_hit(self.objs.as_slice(), ray, T_MIN, t_max) {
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
                if let Some((l, moon)) = self.moon {
                    add(&mut light, scale(moon, 0.25 * l.y.max(0.0)));
                }
                let hit = Hit {
                    t: 0.0,
                    n: Vec3::Y,
                    local,
                    tag: 0,
                };
                return mul(o.surface(&o.m, &hit).colour, light);
            }
        }
        let c = self.sky.background(ray.o, ray.d);
        self.sky.atmosphere(c, ray, f32::INFINITY)
    }

    /// How much light gets from the start of `ray` to `dist` along it: opaque
    /// objects block it, see-through ones pass `clear × colour` each, and
    /// volumes and the sky's 3D clouds `exp(−optical depth)`.
    pub(super) fn transmit(&self, ray: &Ray, dist: f32) -> Rgb {
        let tr = self.transmit_objects(ray, dist);
        match &self.deck {
            Some(d) if tr != [0.0; 3] => scale(tr, d.transmit(ray, T_MIN, dist)),
            _ => tr,
        }
    }

    /// [`Tracer::transmit`] through the scene's objects alone.
    fn transmit_objects(&self, ray: &Ray, dist: f32) -> Rgb {
        let mut tr = [1.0f32; 3];
        for o in &self.objs {
            if o.member {
                continue;
            }
            if let Some(v) = &o.vol {
                let k = self.volume_transmit(o, v, ray, T_MIN, dist);
                if k < 1.0 {
                    tr = scale(tr, k);
                    if tr.iter().all(|c| *c < 1e-4) {
                        return [0.0; 3];
                    }
                }
                continue;
            }
            if let Some((h, _)) = first_hit(&o.p, &o.geom, ray, T_MIN, dist)
                && !pass_through(o, &h, &mut tr)
            {
                return [0.0; 3];
            }
        }
        for s in &self.solids {
            if s.filled {
                let k = self.solid_transmit(s, ray, T_MIN, dist);
                if k < 1.0 {
                    tr = scale(tr, k);
                    if tr.iter().all(|c| *c < 1e-4) {
                        return [0.0; 3];
                    }
                }
                continue;
            }
            if let Some((i, h, _)) = s.first_hit(self.objs.as_slice(), ray, T_MIN, dist)
                && !pass_through(&self.objs[i], &h, &mut tr)
            {
                return [0.0; 3];
            }
        }
        tr
    }

    /// The sky's light reaching `p` on a surface facing unit `nf`: the
    /// mean of the sky along cosine-weighted rays (4, 8 or 16 by the
    /// quality's grid), each blocked or tinted by what's in its way. The
    /// sky's 3D clouds are cheap there: what they stop of the sky (8
    /// steps) is made up by the flat layer's lit cloud colour.
    pub(super) fn sky_light(&self, p: Vec3, nf: Vec3, depth: u32, ctx: Ctx) -> Rgb {
        // Columns × rows of the stratified rays.
        let (a, b) = match ctx.grid {
            0..=2 => (2, 2),
            3 => (4, 2),
            _ => (4, 4),
        };
        let o = p + nf * EPS;
        let mut c = [0.0f32; 3];
        for i in 0..a * b {
            let (u, v) = rand2(ctx.px, ctx.py, ctx.s, depth, sample::SKY + i);
            let u = ((i % a) as f32 + u) / a as f32;
            let v = ((i / a) as f32 + v) / b as f32;
            let d = sample::cosine_hemisphere(nf, u, v);
            let ray = Ray { o, d };
            let tr = self.transmit_objects(&ray, f32::INFINITY);
            if tr != [0.0; 3] {
                // Without the sun and moon discs: they're direct light
                // already (and would leave specks).
                let mut sky = self.sky.diffuse(o, d);
                if let Some(deck) = &self.deck {
                    let k = deck.transmit(&ray, T_MIN, f32::INFINITY);
                    let lit = self.sky.cloud_lit();
                    sky = [0, 1, 2].map(|i| sky[i] * k + lit[i] * (1.0 - k));
                }
                add(&mut c, mul(sky, tr));
            }
        }
        scale(c, 1.0 / (a * b) as f32)
    }

    /// `shade`, skipping secondary rays that would add less than `MIN_WEIGHT`
    /// to a pixel already weighted by `weight`. Volumes on the way to the
    /// nearest surface (or the sky) dim what is beyond and add their own
    /// scattered light.
    fn trace(&self, ray: &Ray, depth: u32, weight: f32, ctx: Ctx) -> Rgb {
        let near = self.nearest(ray);
        if self.vols.is_empty() && self.deck.is_none() && !self.solids.iter().any(|s| s.filled) {
            return match near {
                Some(n) => self.surface_light(ray, depth, weight, ctx, n),
                None => self.miss(ray),
            };
        }
        let t_end = near.as_ref().map_or(f32::INFINITY, |n| n.1.t);
        let (through, mut c) = self.through_volumes(ray, t_end, depth, ctx);
        let k = through.iter().fold(0.0f32, |a, b| a.max(*b));
        if k < T_STOP {
            return c;
        }
        let beyond = match near {
            Some(n) => self.surface_light(ray, depth, weight * k, ctx, n),
            None => self.miss(ray),
        };
        add(&mut c, mul(through, beyond));
        c
    }

    /// The light leaving the nearest hit `(i, hit, inside)` of `ray` back
    /// along it.
    fn surface_light(
        &self,
        ray: &Ray,
        depth: u32,
        weight: f32,
        ctx: Ctx,
        (i, hit, inside): (usize, Hit, bool),
    ) -> Rgb {
        let o = &self.objs[i];
        let m = &*o.material(&hit);
        let p = ray.at(hit.t);
        let sf = o.surface(m, &hit);
        let surf = sf.colour;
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

        let mirror = sf.mirror.clamp(0.0, 1.0);
        let clear = sf.clear.clamp(0.0, 1.0);
        let gloss = sf.gloss;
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
        if kd > 0.0 || gloss > 0.0 {
            let v = -ray.d;
            // Sky light (when on) replaces the even ambient.
            let mut diffuse = match self.fx.sky_light {
                Some(amount) => scale(self.sky_light(p, nf, depth, ctx), amount),
                None => amb,
            };
            let mut spec = [0.0f32; 3];
            let sun = self
                .sun_on
                .then(|| (self.sky.sun_dir(), self.sky.sun_light()));
            // A picture is a two-sided card (R34): lit from whichever side
            // the light is on.
            let card = matches!(o.geom, Geom::Picture(_));
            // Light `colour` arriving along unit `l` from `dist` away.
            let mut light = |l: Vec3, colour: Rgb, dist: f32| {
                let (nf, n) = if card && nf.dot(l) < 0.0 {
                    (-nf, -n)
                } else {
                    (nf, n)
                };
                if nf.dot(l) <= 0.0 {
                    return;
                }
                let tr = self.transmit(
                    &Ray {
                        o: p + nf * EPS,
                        d: l,
                    },
                    dist,
                );
                if tr == [0.0; 3] {
                    return;
                }
                let lc = mul(colour, tr);
                add(&mut diffuse, scale(lc, n.dot(l).max(0.0)));
                if gloss > 0.0 {
                    let hv = (l + v).normalize_or_zero();
                    let s = gloss * n.dot(hv).max(0.0).powf(m.shine.max(1.0));
                    add(&mut spec, scale(lc, s));
                }
            };
            if let Some((l, colour)) = sun {
                far_light(
                    l,
                    colour,
                    self.fx.sun_half,
                    sample::SUN,
                    depth,
                    ctx,
                    &mut light,
                );
            }
            // The moon: with soft shadows on, over its own disc.
            if let Some((l, colour)) = self.moon {
                let half = self.fx.sun_half.map(|_| MOON_RADIUS_DEG.to_radians());
                far_light(l, colour, half, sample::MOON, depth, ctx, &mut light);
            }
            for (k, lamp) in self.lamps.iter().enumerate() {
                lamp_light(lamp, k as u32, p, depth, ctx, &mut light);
            }
            c = scale(mul(diffuse, surf), kd);
            add(&mut c, spec);
        }

        if refl_w > 0.0 && weight * refl_w > MIN_WEIGHT {
            let mut r = reflect(ray.d, n);
            if r.dot(nf) <= 0.0 {
                r = reflect(ray.d, nf);
            }
            // A blurred mirror: anywhere in a cone of blur·20° round it,
            // but never into the surface.
            if self.fx.blurred && m.blur > 0.0 {
                let half = (m.blur.clamp(0.0, 1.0) * 10.0).to_radians();
                let (u, v) = rand2(ctx.px, ctx.py, ctx.s, depth, sample::MIRROR);
                let j = sample::cone(r, half, u, v);
                if j.dot(nf) > 0.0 {
                    r = j;
                }
            }
            let rc = self.trace(&Ray { o: off(r), d: r }, depth + 1, weight * refl_w, ctx);
            let tint = if m.metal { surf } else { [1.0; 3] };
            add(&mut c, mul(rc, scale(tint, mirror)));
            add(&mut c, scale(rc, t_amt * fresnel));
        }

        if let Some(t) = through
            && weight * trans_w > MIN_WEIGHT
        {
            let tc = self.trace(&Ray { o: off(t), d: t }, depth + 1, weight * trans_w, ctx);
            // Coloured once, on the way in.
            let tint = if inside { [1.0; 3] } else { surf };
            add(&mut c, mul(tc, scale(tint, trans_w)));
        }

        self.sky.atmosphere(c, ray, hit.t)
    }
}
