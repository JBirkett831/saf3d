//! Volumes: fog and smoke filling a closed shape. A volume has no surface;
//! rays pass through it, losing light by Beer–Lambert and picking up the
//! sun's and moon's light scattered toward them (single scattering, an
//! even phase function) and the sky's ambient light.

use super::noise::fbm;
use super::sample::{self, rand2};
use super::shapes::spans;
use super::{Ctx, Obj, Ray, Tracer};
use crate::scene::Volume;
use crate::scene::material::Rgb;
use glam::Vec3;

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
/// the sun and the moon.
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
            for k in 0..3 {
                light[k] += c[k] * t[k] * PHASE;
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
    fn volume_spans(&self, ray: &Ray, t_lo: f32, t_hi: f32) -> impl Iterator<Item = (f32, f32)> {
        spans(&self.p, &self.geom, ray)
            .into_iter()
            .filter_map(move |sp| {
                let a = sp.enter.t.max(t_lo);
                let b = sp.exit.map_or(CAP, |e| e.t).min(CAP).min(t_hi);
                (b > a).then_some((a, b))
            })
    }

    /// The object's volume density at a world point.
    fn density(&self, v: &Volume, x: Vec3) -> f32 {
        density_at(v, self.p.inv.transform_point3(x))
    }
}

impl Tracer {
    /// What the volume objects do to `ray` from its origin to `t_end` (the
    /// nearest surface, or infinity): the light let through and the light
    /// scattered in. Each span it crosses is marched in turn, nearest
    /// first; overlapping ones are taken one after the other.
    pub(super) fn through_volumes(
        &self,
        ray: &Ray,
        t_end: f32,
        depth: u32,
        ctx: Ctx,
    ) -> (Rgb, Rgb) {
        let mut segs: Vec<(f32, f32, usize)> = Vec::new();
        for &i in &self.vols {
            segs.extend(
                self.objs[i]
                    .volume_spans(ray, 0.0, t_end)
                    .map(|(a, b)| (a, b, i)),
            );
        }
        segs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut through = [1.0f32; 3];
        let mut s = [0.0f32; 3];
        for (k, (a, b, i)) in segs.into_iter().enumerate() {
            let o = &self.objs[i];
            let Some(v) = &o.vol else { continue };
            let field = |x: Vec3| o.density(v, x);
            let stream = sample::VOLUME.wrapping_add(k as u32);
            let (t, sc) = march(self, ray, a, b, &field, v.colour, depth, ctx, stream);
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
        let field = |x: Vec3| o.density(v, x);
        let tau: f32 = o
            .volume_spans(ray, t_min, dist)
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
            texs: Vec::new(),
            vol: Some(vol.clone()),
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
        let tau = optical_depth(&ray, a, b, &|x| o.density(&vol, x));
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
