//! Volumes: fog and smoke filling a closed shape. A volume has no surface;
//! rays pass through it, losing light by Beer–Lambert and picking up the
//! sun's and moon's light scattered toward them (single scattering, an
//! even phase function) and the sky's ambient light.

use super::csg::Solid;
use super::noise::{fbm, noise3};
use super::sample::{self, rand2};
use super::shapes::{Prepared, local_point, spans};
use super::{Ctx, Obj, Ray, Tracer};
use crate::geom::Geom;
use crate::scene::material::{Material, Rgb};
use crate::scene::{Shape, Sky, Volume};
use glam::{Mat4, Vec3};

/// A span with no exit (an open mesh) is marched to this far along the ray.
pub const CAP: f32 = 1000.0;
/// Shadow rays take this many steps through each volume they cross.
pub const SHADOW_STEPS: u32 = 8;
/// Marching stops once less than this share of the light gets through.
pub const T_STOP: f32 = 1e-3;
/// The even (isotropic) phase function for the sun and moon (R68): 1/4π,
/// times π for the tracer's units (a lit white Lambert surface gives back
/// L = E, not E/π). So a thin medium sends out, over every direction, at
/// most the light it stops. The ambient light is already a radiance from
/// all round, so it scatters at 1.
pub const PHASE: f32 = 0.25;

/// A volume's density per world unit at object-space point `p`:
/// `density × lerp(1, fbm(p·2)·0.5 + 0.5, patchiness)`.
pub fn density_at(v: &Volume, p: Vec3) -> f32 {
    let d = v.density.max(0.0);
    let patch = v.patchiness.clamp(0.0, 1.0);
    if patch <= 0.0 {
        return d;
    }
    let f = fbm(p * 2.0, 4) * 0.5 + 0.5;
    d * (1.0 + (f - 1.0) * patch)
}

/// Clouds scatter light many times over (R70): they add [`CLOUD_OCTAVES`]
/// sun and moon in-scatter terms, octave k with its shadow's extinction
/// scaled by `CLOUD_A^k` and its share by `CLOUD_B^k` (each at [`PHASE`]).
/// Other volumes take 1 octave: single scattering.
///
/// R70: the cloud octaves trade strict energy for the classic white-topped
/// look (sunlit tops near white, bases softly grey). The shares sum to
/// about 3.7, so thin wisps may scatter more light than they stop; smoke
/// and fog keep R68's single octave, which never does.
pub const CLOUD_OCTAVES: u32 = 6;
/// See [`CLOUD_OCTAVES`].
pub const CLOUD_A: f32 = 0.5;
/// See [`CLOUD_OCTAVES`].
pub const CLOUD_B: f32 = 0.8;

/// Clouds thin out from 0.6 × [`CAP`] to nothing at the cap, `t` along
/// the ray from its origin (R72): no hard edge where far spans are cut.
pub fn cap_fade(t: f32) -> f32 {
    1.0 - smoothstep(0.6 * CAP, CAP, t)
}

/// A cloud plane's puffs are about this big, in world units.
pub const CLOUD_PUFF: f32 = 8.0;

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much cloud (0..1) there is at `p` (already divided by the puff
/// size) at height `h` (0 at the layer's bottom, 1 at its top): stage 1's
/// flat cloud cover, in 3D. `cover` is about the share of the sky
/// clouded; puffs thin out toward the top and bottom, so they round off.
pub fn cloud_shape(p: Vec3, cover: f32, h: f32) -> f32 {
    if !(0.0..=1.0).contains(&h) {
        return 0.0;
    }
    // As the flat layer: the density sits near 0.5, so this edge leaves
    // about `cover` of it clouded; raised toward the faces.
    let mid = 4.0 * h * (1.0 - h);
    let edge = 0.5 + 0.3 * (0.5 - cover.clamp(0.0, 1.0)) + 0.15 * (1.0 - mid);
    let (lo, hi) = (edge - 0.05, edge + 0.05);
    // `0.5 + 0.5 × fbm(p, 5)`, octave by octave, stopping once what's left
    // (each octave is within ±its amplitude) can't bring it off 0 or 1.
    const NORM: f32 = 1.0 + 0.5 + 0.25 + 0.125 + 0.0625;
    let (mut sum, mut amp, mut q) = (0.0f32, 1.0f32, p);
    for k in 0..5 {
        sum += amp * noise3(q);
        amp *= 0.5;
        q = q * 2.0 + Vec3::new(17.3, 31.7, 5.1);
        if k < 4 {
            // The amplitudes still to come, plus a little for rounding.
            let rest = 2.0 * amp - 0.0625 + 1e-4;
            if 0.5 + 0.5 * (sum + rest) / NORM < lo {
                return 0.0;
            }
            if 0.5 + 0.5 * (sum - rest) / NORM > hi {
                return 1.0;
            }
        }
    }
    smoothstep(lo, hi, 0.5 + 0.5 * sum / NORM)
}

/// Steps per span for the render's quality (by its light grid): 16 at
/// Draft, 32 at Good, 64 at Best.
pub fn steps(ctx: Ctx) -> u32 {
    match ctx.grid {
        0..=2 => 16,
        3 => 32,
        _ => 64,
    }
}

/// What a medium does to `ray` between `t0` and `t1`: how much of the light
/// from beyond gets through, and the light it scatters toward the ray's
/// origin. `density` is per world unit at a world point; `colour` is the
/// share of the light each bit of it scatters (black only absorbs). The
/// steps are jittered by one draw from `stream`; each casts a shadow ray to
/// the sun and the moon. `octaves` above 1 adds multiple scattering, as
/// clouds do (see [`CLOUD_OCTAVES`]); the transmittance along `ray` is the
/// same either way.
#[allow(clippy::too_many_arguments)]
pub(super) fn march(
    tr: &Tracer,
    ray: &Ray,
    t0: f32,
    t1: f32,
    density: &dyn Fn(Vec3) -> f32,
    colour: Rgb,
    depth: u32,
    ctx: Ctx,
    stream: u32,
    octaves: u32,
) -> (Rgb, Rgb) {
    let n = steps(ctx);
    let dt = (t1 - t0) / n as f32;
    if !(dt > 0.0 && dt.is_finite()) {
        return ([1.0; 3], [0.0; 3]);
    }
    let (j, _) = rand2(ctx.px, ctx.py, ctx.s, depth, stream);
    let amb = tr.sky.ambient();
    let sun = tr.sun_on.then(|| (tr.sky.sun_dir(), tr.sky.sun_light()));
    let mut through = 1.0f32;
    let mut s = [0.0f32; 3];
    for i in 0..n {
        let x = ray.at(t0 + (i as f32 + j) * dt);
        let sigma = density(x);
        if sigma <= 0.0 {
            continue;
        }
        let step = (-sigma * dt).exp();
        let mut light = amb;
        for (l, c) in sun.into_iter().chain(tr.moon) {
            let t = tr.transmit(&Ray { o: x, d: l }, f32::INFINITY);
            if octaves <= 1 {
                for k in 0..3 {
                    light[k] += c[k] * t[k] * PHASE;
                }
            } else {
                // exp(−a^o·τ) is the shadow's transmittance to the a^o.
                let (mut a, mut b) = (1.0f32, 1.0f32);
                for _ in 0..octaves {
                    for k in 0..3 {
                        light[k] += c[k] * b * t[k].powf(a) * PHASE;
                    }
                    a *= CLOUD_A;
                    b *= CLOUD_B;
                }
            }
        }
        // Scattered share of what this step stops: colour × (1 − step).
        let w = through * (1.0 - step);
        for k in 0..3 {
            s[k] += colour[k] * light[k] * w;
        }
        through *= step;
        if through < T_STOP {
            break;
        }
    }
    ([through; 3], s)
}

/// The optical depth (∫ density) of `ray` from `t0` to `t1`, by the midpoint
/// rule over [`SHADOW_STEPS`] steps (no samples drawn).
pub(super) fn optical_depth(ray: &Ray, t0: f32, t1: f32, density: &dyn Fn(Vec3) -> f32) -> f32 {
    let dt = (t1 - t0) / SHADOW_STEPS as f32;
    if !(dt > 0.0 && dt.is_finite()) {
        return 0.0;
    }
    (0..SHADOW_STEPS)
        .map(|i| density(ray.at(t0 + (i as f32 + 0.5) * dt)).max(0.0) * dt)
        .sum()
}

impl Obj {
    /// Where `ray` is inside this volume object, clipped to `t_lo..t_hi`
    /// (an exitless span ends at [`CAP`]).
    pub(super) fn volume_spans(
        &self,
        ray: &Ray,
        t_lo: f32,
        t_hi: f32,
    ) -> impl Iterator<Item = (f32, f32)> {
        spans(&self.p, &self.geom, ray)
            .into_iter()
            .filter_map(move |sp| {
                let a = sp.enter.t.max(t_lo);
                let b = sp.exit.map_or(CAP, |e| e.t).min(CAP).min(t_hi);
                (b > a).then_some((a, b))
            })
    }

    /// The object's volume density at world point `x` on `ray`. A cloud
    /// plane's is its cloud: [`cloud_shape`] with cover `1 − patchiness`
    /// (patchiness 0 is overcast), times the density, faded out toward
    /// the cap along `ray` ([`cap_fade`]).
    fn density(&self, v: &Volume, ray: &Ray, x: Vec3) -> f32 {
        match self.geom {
            Geom::Prim(Shape::CloudPlane) => self.cloud(v, ray, x, CLOUD_PUFF),
            _ => density_at(v, local_point(&self.p, &self.geom, x)),
        }
    }

    /// A cloud plane's density at `x` with puffs about `puff` across.
    fn cloud(&self, v: &Volume, ray: &Ray, x: Vec3, puff: f32) -> f32 {
        let p = local_point(&self.p, &self.geom, x);
        let h = p.y / self.p.m.y_axis.y;
        let cover = 1.0 - v.patchiness.clamp(0.0, 1.0);
        let t = (x - ray.o).length() / ray.d.length();
        v.density.max(0.0) * cloud_shape(p / puff, cover, h) * cap_fade(t)
    }
}

/// The sky's 3D clouds (`Sky::clouds3d`): a cloud plane from
/// `cloud_height` up `cloud_thickness`, of cover `cloud_cover`, density
/// `cloud_density` and colour `cloud_colour`, its puffs as wide as the
/// flat layer's (40 × `cloud_scale`). It replaces the flat layer.
pub(super) struct Deck {
    obj: Obj,
    vol: Volume,
    puff: f32,
}

impl Deck {
    /// The deck for `sky`; `None` with the switch off, or with no cover or
    /// density (nothing to draw).
    pub(super) fn new(sky: &Sky) -> Option<Deck> {
        if !sky.clouds3d || sky.cloud_cover <= 0.0 || sky.cloud_density <= 0.0 {
            return None;
        }
        let geom = Geom::Prim(Shape::CloudPlane);
        let m = Mat4::from_translation(Vec3::new(0.0, sky.cloud_height, 0.0))
            * Mat4::from_scale(Vec3::new(1.0, sky.cloud_thickness.max(1e-3), 1.0));
        let vol = Volume {
            density: sky.cloud_density,
            colour: sky.cloud_colour,
            patchiness: 1.0 - sky.cloud_cover.clamp(0.0, 1.0),
        };
        Some(Deck {
            obj: Obj {
                p: Prepared::new(0, &geom, m),
                geom,
                m: Material::default(),
                look: None,
                lattice: false,
                leaves: None,
                texs: Vec::new(),
                // Its volume is the deck's own `vol`.
                vol: None,
                member: false,
            },
            vol,
            puff: 40.0 * sky.cloud_scale.max(1e-3),
        })
    }

    fn density(&self, ray: &Ray, x: Vec3) -> f32 {
        self.obj.cloud(&self.vol, ray, x, self.puff)
    }

    /// The share of light the deck lets through along `ray` from `t_min`
    /// to `dist`: [`SHADOW_STEPS`] steps, no light scattered in.
    pub(super) fn transmit(&self, ray: &Ray, t_min: f32, dist: f32) -> f32 {
        let tau: f32 = self
            .obj
            .volume_spans(ray, t_min, dist)
            .map(|(a, b)| optical_depth(ray, a, b, &|x| self.density(ray, x)))
            .sum();
        (-tau).exp()
    }
}

impl Tracer {
    /// What the volume objects and the sky's 3D clouds do to `ray` from its
    /// origin to `t_end` (the nearest surface, or infinity): the light let
    /// through and the light scattered in. Each span it crosses is marched
    /// in turn, nearest first; overlapping ones are taken one after the
    /// other. The deck draws from its own stream, [`sample::DECK`].
    pub(super) fn through_volumes(
        &self,
        ray: &Ray,
        t_end: f32,
        depth: u32,
        ctx: Ctx,
    ) -> (Rgb, Rgb) {
        // `None`: the sky's deck.
        let mut segs: Vec<(f32, f32, Option<usize>)> = Vec::new();
        for &i in &self.vols {
            segs.extend(
                self.objs[i]
                    .volume_spans(ray, 0.0, t_end)
                    .map(|(a, b)| (a, b, Some(i))),
            );
        }
        for s in self.solids.iter().filter(|s| s.filled) {
            segs.extend(
                s.volume_spans(self.objs.as_slice(), ray, 0.0, t_end)
                    .into_iter()
                    .map(|(a, b)| (a, b, Some(s.first))),
            );
        }
        if let Some(d) = &self.deck {
            segs.extend(
                d.obj
                    .volume_spans(ray, 0.0, t_end)
                    .map(|(a, b)| (a, b, None)),
            );
        }
        segs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut through = [1.0f32; 3];
        let mut s = [0.0f32; 3];
        // The object volumes' spans, counted for their streams.
        let mut k = 0u32;
        for (a, b, i) in segs {
            let (t, sc) = match (i, &self.deck) {
                (Some(i), _) => {
                    let stream = sample::VOLUME.wrapping_add(k);
                    k += 1;
                    let o = &self.objs[i];
                    let Some(v) = &o.vol else { continue };
                    let field = |x: Vec3| o.density(v, ray, x);
                    let octaves = match o.geom {
                        Geom::Prim(Shape::CloudPlane) => CLOUD_OCTAVES,
                        _ => 1,
                    };
                    let (t, sc) = march(
                        self, ray, a, b, &field, v.colour, depth, ctx, stream, octaves,
                    );
                    // In the haze and fog out to where the ray enters it.
                    (t, self.hazed(sc, t[0], ray, a))
                }
                (None, Some(d)) => {
                    let field = |x: Vec3| d.density(ray, x);
                    let (t, sc) = march(
                        self,
                        ray,
                        a,
                        b,
                        &field,
                        d.vol.colour,
                        depth,
                        ctx,
                        sample::DECK,
                        CLOUD_OCTAVES,
                    );
                    // Against the sky, the sky's own haze (as the flat
                    // layer); in front of a surface, that out to `a`.
                    let at = if t_end.is_finite() { a } else { f32::INFINITY };
                    (t, self.hazed(sc, t[0], ray, at))
                }
                (None, None) => continue,
            };
            for c in 0..3 {
                s[c] += through[c] * sc[c];
                through[c] *= t[c];
            }
            if through.iter().all(|c| *c < T_STOP) {
                break;
            }
        }
        (through, s)
    }

    /// A volume's scattered light `sc` (letting `through` of what's behind
    /// pass) seen through the haze and fog out to `at` along `ray`, as the
    /// flat cloud layer was: composited before the atmosphere, so that with
    /// what's behind (already hazed) it comes to `atmosphere(through ×
    /// behind + sc)`. With no haze or fog it is `sc` exactly.
    fn hazed(&self, sc: Rgb, through: f32, ray: &Ray, at: f32) -> Rgb {
        // The atmosphere is c ↦ A·c + B: B lights the cloud's share.
        let b = self.sky.atmosphere([0.0; 3], ray, at);
        let one = self.sky.atmosphere([1.0; 3], ray, at);
        [0, 1, 2].map(|c| sc[c] * (one[c] - b[c]) + b[c] * (1.0 - through))
    }

    /// The share of light a volume object `o` lets through along `ray`, from
    /// just off its start to `dist`.
    pub(super) fn volume_transmit(
        &self,
        o: &Obj,
        v: &Volume,
        ray: &Ray,
        t_min: f32,
        dist: f32,
    ) -> f32 {
        let field = |x: Vec3| o.density(v, ray, x);
        let tau: f32 = o
            .volume_spans(ray, t_min, dist)
            .map(|(a, b)| optical_depth(ray, a, b, &field))
            .sum();
        (-tau).exp()
    }

    /// [`Tracer::volume_transmit`] for a solid filled by its first leaf's
    /// volume: through the solid's stretches.
    pub(super) fn solid_transmit(&self, s: &Solid, ray: &Ray, t_min: f32, dist: f32) -> f32 {
        let o = &self.objs[s.first];
        let Some(v) = &o.vol else { return 1.0 };
        let field = |x: Vec3| o.density(v, ray, x);
        let tau: f32 = s
            .volume_spans(self.objs.as_slice(), ray, t_min, dist)
            .into_iter()
            .map(|(a, b)| optical_depth(ray, a, b, &field))
            .sum();
        (-tau).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn density_follows_patchiness() {
        let v = |patchiness| Volume {
            density: 2.0,
            colour: [1.0; 3],
            patchiness,
        };
        let p = Vec3::new(0.3, -1.2, 0.7);
        assert_eq!(density_at(&v(0.0), p), 2.0);
        let full = density_at(&v(1.0), p);
        assert!((full - 2.0 * (fbm(p * 2.0, 4) * 0.5 + 0.5)).abs() < 1e-6);
        let half = density_at(&v(0.5), p);
        assert!((half - (2.0 + full) / 2.0).abs() < 1e-5, "{half} {full}");
    }

    #[test]
    fn cloud_shape_softer_at_faces() {
        let mean = |h: f32, cover: f32| {
            (0..400)
                .map(|i| {
                    let p = Vec3::new(0.37 * (i % 20) as f32, h, 0.41 * (i / 20) as f32);
                    cloud_shape(p, cover, h)
                })
                .sum::<f32>()
                / 400.0
        };
        assert_eq!(cloud_shape(Vec3::ZERO, 1.0, -0.01), 0.0);
        assert_eq!(cloud_shape(Vec3::ZERO, 1.0, 1.01), 0.0);
        for cover in [0.4, 1.0] {
            let (mid, face) = (mean(0.5, cover), mean(0.02, cover));
            assert!(mid > face + 0.1, "cover {cover}: {mid} vs {face}");
        }
        // More cover, more cloud.
        assert!(mean(0.5, 0.8) > mean(0.5, 0.3) + 0.2);
        // The early stop changes nothing: the plain formula, exactly.
        for i in 0..20_000 {
            let f = i as f32;
            let p = Vec3::new((f * 0.137).sin() * 9.0, (f * 0.071).cos() * 3.0, f * 0.003);
            let (cover, h) = ((f * 0.29).sin() * 0.5 + 0.5, (f * 0.013).fract());
            let mid = 4.0 * h * (1.0 - h);
            let edge = 0.5 + 0.3 * (0.5 - cover) + 0.15 * (1.0 - mid);
            let plain = smoothstep(edge - 0.05, edge + 0.05, 0.5 + 0.5 * fbm(p, 5));
            assert_eq!(cloud_shape(p, cover, h), plain, "{p} {cover} {h}");
        }
    }

    #[test]
    fn steps_by_quality() {
        let at = |samples| steps(Ctx::new(0, 0, 0, samples));
        assert_eq!([at(1), at(4), at(16)], [16, 32, 64]);
    }

    #[test]
    fn exitless_span_stops_at_cap() {
        use crate::geom::{Geom, MeshGeom};
        use crate::mesh::Mesh;
        use crate::scene::Material;
        use glam::Mat4;
        use std::sync::Arc;
        // One triangle facing +z: a ray down −z enters and never leaves.
        let mesh = Mesh {
            pos: vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            normal: vec![Vec3::Z; 3],
            tri: vec![[0, 1, 2]],
            uv: Vec::new(),
            tag: Vec::new(),
        };
        let geom = Geom::Mesh(Arc::new(MeshGeom::new(mesh, 1)));
        let vol = Volume {
            density: 0.5,
            colour: [1.0; 3],
            patchiness: 0.0,
        };
        let o = Obj {
            p: super::super::Prepared::new(1, &geom, Mat4::IDENTITY),
            geom,
            m: Material::default(),
            look: None,
            lattice: false,
            leaves: None,
            texs: Vec::new(),
            vol: Some(vol.clone()),
            member: false,
        };
        let ray = Ray {
            o: Vec3::new(0.0, 0.0, 5.0),
            d: Vec3::NEG_Z,
        };
        let all: Vec<_> = o.volume_spans(&ray, 0.0, f32::INFINITY).collect();
        assert_eq!(all.len(), 1);
        assert!((all[0].0 - 5.0).abs() < 1e-4 && all[0].1 == CAP, "{all:?}");
        // A nearer surface cuts it short.
        let short: Vec<_> = o.volume_spans(&ray, 0.0, 50.0).collect();
        assert_eq!(short.len(), 1);
        assert_eq!(short[0].1, 50.0);
        // Its optical depth is finite: 0.5 × (1000 − 5).
        let (a, b) = all[0];
        let tau = optical_depth(&ray, a, b, &|x| o.density(&vol, &ray, x));
        assert!(
            tau.is_finite() && (tau - 0.5 * (CAP - 5.0)).abs() < 0.1,
            "{tau}"
        );
    }

    #[test]
    fn optical_depth_of_even_medium() {
        let ray = Ray {
            o: Vec3::ZERO,
            d: Vec3::X,
        };
        let tau = optical_depth(&ray, 1.0, 3.5, &|_| 0.8);
        assert!((tau - 2.0).abs() < 1e-5, "{tau}");
        assert_eq!(optical_depth(&ray, 2.0, 2.0, &|_| 0.8), 0.0);
    }
}
