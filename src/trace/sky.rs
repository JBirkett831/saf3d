//! Sky colour for a direction: gradient, sun, clouds, haze and fog.

use super::noise::fbm;
use super::ray::Ray;
use crate::scene::material::Rgb;
use crate::scene::sky::Sky;
use glam::Vec3;

/// Sun disc angular radius, degrees.
pub(super) const SUN_RADIUS_DEG: f32 = 0.53;
/// Effective path length (world units) used to haze a sky ray at the horizon.
const SKY_HAZE_LENGTH: f32 = 4000.0;
/// Fog optical depth scale: density 1 over this many units is ~63 % fog.
const FOG_LENGTH: f32 = 30.0;

pub struct SkyShade {
    sky: Sky,
    dir: Vec3,
    light: Rgb,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

impl SkyShade {
    pub fn new(sky: &Sky) -> SkyShade {
        let az = sky.sun_azimuth.to_radians();
        let el = sky.sun_elevation.to_radians();
        let dir = Vec3::new(az.sin() * el.cos(), el.sin(), az.cos() * el.cos());
        // Dim to nothing by -2 degrees; redden toward the horizon.
        let dim = smoothstep(-2.0, 8.0, sky.sun_elevation);
        let warm = smoothstep(0.0, 35.0, sky.sun_elevation);
        let tint = mix([1.0, 0.45, 0.2], [1.0; 3], warm);
        let light = [
            sky.sun_colour[0] * sky.sun_strength * tint[0] * dim,
            sky.sun_colour[1] * sky.sun_strength * tint[1] * dim,
            sky.sun_colour[2] * sky.sun_strength * tint[2] * dim,
        ];
        SkyShade {
            sky: sky.clone(),
            dir,
            light,
        }
    }

    pub fn sun_dir(&self) -> Vec3 {
        self.dir
    }

    pub fn sun_light(&self) -> Rgb {
        self.light
    }

    pub fn ambient(&self) -> Rgb {
        let m = mix(self.sky.top, self.sky.horizon, 0.5);
        [
            m[0] * self.sky.ambient,
            m[1] * self.sky.ambient,
            m[2] * self.sky.ambient,
        ]
    }

    /// Colour seen along unit direction `d` from origin `o`. Clouds are anchored in the world.
    pub fn background(&self, o: Vec3, d: Vec3) -> Rgb {
        let s = &self.sky;
        let mut c = if d.y >= 0.0 {
            mix(s.horizon, s.top, d.y.powf(0.6))
        } else {
            mix(
                s.horizon,
                [s.horizon[0] * 0.6, s.horizon[1] * 0.6, s.horizon[2] * 0.6],
                -d.y,
            )
        };

        // Clouds: a flat layer at cloud_height.
        let t = (s.cloud_height - o.y) / d.y;
        if d.y.abs() > 0.01 && t > 0.0 && s.cloud_cover > 0.0 {
            let scale = 40.0 * s.cloud_scale.max(1e-3);
            let p = Vec3::new((o.x + d.x * t) / scale, 0.37, (o.z + d.z * t) / scale);
            let density = 0.5 + 0.5 * fbm(p, 5);
            // The density sits near 0.5 (about 0.38 to 0.64 for 90 % of the
            // sky), so this edge leaves about `cloud_cover` of it clouded.
            let edge = 0.5 + 0.3 * (0.5 - s.cloud_cover);
            let a = smoothstep(edge - 0.05, edge + 0.05, density);
            let h = s.cloud_height.abs().max(1.0);
            let fade = 1.0 - smoothstep(10.0 * h, 40.0 * h, t);
            let a = a * fade * 0.95;
            let amb = self.ambient();
            let lit = [
                s.cloud_colour[0] * (amb[0] * 0.6 + self.light[0] * 0.7),
                s.cloud_colour[1] * (amb[1] * 0.6 + self.light[1] * 0.7),
                s.cloud_colour[2] * (amb[2] * 0.6 + self.light[2] * 0.7),
            ];
            c = mix(c, lit, a);
        }

        // Sun disc and glow.
        let ang = d.dot(self.dir).clamp(-1.0, 1.0).acos();
        let r = SUN_RADIUS_DEG.to_radians();
        let disc = 1.0 - smoothstep(r * 0.85, r * 1.15, ang);
        let glow = 0.30 * (-ang * 14.0).exp() + 0.03 * (-ang * 5.0).exp();
        let above = smoothstep(-0.02, 0.0, d.y);
        let k = (disc * 8.0 + glow) * above;
        [
            c[0] + self.light[0] * k,
            c[1] + self.light[1] * k,
            c[2] + self.light[2] * k,
        ]
    }

    /// Haze by distance and fog by height, applied to colour `c` seen along `ray` out to `t`
    /// (`t` may be infinite for sky).
    pub fn atmosphere(&self, c: Rgb, ray: &Ray, t: f32) -> Rgb {
        let s = &self.sky;
        let mut c = c;
        if s.haze > 0.0 {
            let teff = if t.is_finite() {
                t.max(0.0)
            } else {
                SKY_HAZE_LENGTH * (1.0 - ray.d.y.max(0.0)).powi(4)
            };
            let a = 1.0 - (-s.haze * teff / 150.0).exp();
            c = mix(c, s.haze_colour, a);
        }
        if s.fog > 0.0 {
            let a = self.fog_amount(ray, t);
            c = mix(c, s.fog_colour, a);
        }
        c
    }

    fn fog_amount(&self, ray: &Ray, t: f32) -> f32 {
        let s = &self.sky;
        let fh = s.fog_height;
        if fh <= 0.0 || t <= 0.0 {
            return 0.0;
        }
        let (y0, dy) = (ray.o.y, ray.d.y);
        // Length of the ray, capped so that infinite sky rays and downward rays stay finite.
        let t = if t.is_finite() { t } else { 2000.0 };
        // Part of [0, t] where y < fog_height.
        let (lo, hi) = if dy.abs() < 1e-6 {
            if y0 < fh { (0.0, t) } else { return 0.0 }
        } else {
            let tc = (fh - y0) / dy;
            if dy > 0.0 {
                (0.0, tc.min(t))
            } else {
                (tc.max(0.0), t)
            }
        };
        let len = hi - lo;
        if len <= 0.0 {
            return 0.0;
        }
        let ya = (y0 + dy * lo).clamp(0.0, fh);
        let yb = (y0 + dy * hi).clamp(0.0, fh);
        let density = s.fog * (fh - 0.5 * (ya + yb)) / fh.max(1e-3);
        1.0 - (-density * len / FOG_LENGTH).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> Sky {
        Sky {
            sun_elevation: -30.0,
            cloud_cover: 0.0,
            haze: 0.0,
            fog: 0.0,
            ..Sky::default()
        }
    }
    fn close(a: Rgb, b: Rgb, e: f32) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < e)
    }
    fn lum(c: Rgb) -> f32 {
        c[0] + c[1] + c[2]
    }

    #[test]
    fn zenith_is_top_colour() {
        let s = flat();
        let c = SkyShade::new(&s).background(Vec3::ZERO, Vec3::Y);
        assert!(close(c, s.top, 1e-4), "{c:?}");
    }

    #[test]
    fn horizon_is_horizon_colour() {
        let s = flat();
        let sh = SkyShade::new(&s);
        assert!(close(sh.background(Vec3::ZERO, Vec3::X), s.horizon, 1e-4));
        // and the gradient actually moves between them
        let mid = sh.background(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0).normalize());
        assert!(!close(mid, s.top, 1e-2) && !close(mid, s.horizon, 1e-2));
        // below the horizon is darker than the horizon
        let below = sh.background(Vec3::ZERO, Vec3::NEG_Y);
        assert!(lum(below) < lum(s.horizon) * 0.8);
    }

    #[test]
    fn looking_at_sun_is_bright() {
        let s = Sky::default();
        let sh = SkyShade::new(&s);
        let at = sh.background(Vec3::ZERO, sh.sun_dir());
        let off = Vec3::new(
            (s.sun_azimuth.to_radians() + 0.0).sin(),
            0.0,
            s.sun_azimuth.to_radians().cos(),
        );
        // 30 degrees away in elevation
        let away_el = (s.sun_elevation - 30.0).to_radians();
        let away = Vec3::new(off.x * away_el.cos(), away_el.sin(), off.z * away_el.cos());
        assert!(lum(at) > lum(sh.background(Vec3::ZERO, away)) * 3.0);
        assert!(at.iter().all(|&v| v > 1.0), "{at:?}");
    }

    #[test]
    fn sun_dir_matches_azimuth_elevation() {
        let mk = |az, el| {
            let s = Sky {
                sun_azimuth: az,
                sun_elevation: el,
                ..Sky::default()
            };
            SkyShade::new(&s).sun_dir()
        };
        assert!((mk(0.0, 0.0) - Vec3::Z).length() < 1e-5);
        assert!((mk(90.0, 0.0) - Vec3::X).length() < 1e-5);
        assert!((mk(0.0, 90.0) - Vec3::Y).length() < 1e-5);
        assert!((mk(180.0, 0.0) + Vec3::Z).length() < 1e-5);
        let d = mk(45.0, 30.0);
        assert!((d.length() - 1.0).abs() < 1e-5 && (d.y - 0.5).abs() < 1e-5);
    }

    fn cloud_dirs() -> Vec<Vec3> {
        (0..40)
            .map(|i| {
                let a = i as f32 * 0.7;
                Vec3::new(a.sin(), 0.3 + (i % 5) as f32 * 0.1, a.cos()).normalize()
            })
            .collect()
    }

    #[test]
    fn no_clouds_when_cover_zero() {
        let s = flat();
        let sh = SkyShade::new(&s);
        let base = SkyShade::new(&flat());
        for d in cloud_dirs() {
            assert_eq!(sh.background(Vec3::ZERO, d), base.background(Vec3::ZERO, d));
            // pure gradient: no cloud white mixed in
            assert!(sh.background(Vec3::ZERO, d)[0] <= s.horizon[0].max(s.top[0]) + 1e-4);
        }
    }

    #[test]
    fn clouds_appear_when_cover_one() {
        let clear = SkyShade::new(&flat());
        let over = SkyShade::new(&Sky {
            cloud_cover: 1.0,
            ..flat()
        });
        let differing = cloud_dirs()
            .iter()
            .filter(|&&d| {
                !close(
                    clear.background(Vec3::ZERO, d),
                    over.background(Vec3::ZERO, d),
                    1e-3,
                )
            })
            .count();
        assert!(differing >= 30, "only {differing} of 40 differ");
        // determinism
        let d = cloud_dirs()[3];
        assert_eq!(
            over.background(Vec3::ZERO, d),
            over.background(Vec3::ZERO, d)
        );
        // more cover, more cloud
        let some = SkyShade::new(&Sky {
            cloud_cover: 0.4,
            ..flat()
        });
        let n = |sh: &SkyShade| {
            cloud_dirs()
                .iter()
                .filter(|&&d| {
                    !close(
                        clear.background(Vec3::ZERO, d),
                        sh.background(Vec3::ZERO, d),
                        1e-3,
                    )
                })
                .count()
        };
        assert!(n(&some) < n(&over));
    }

    /// Cover is about the share of the sky that is visibly cloudy.
    #[test]
    fn cover_is_share_of_sky_clouded() {
        // A darker sky, sun up: clouds show as clearly lighter.
        let base = Sky {
            horizon: [0.3, 0.4, 0.5],
            top: [0.3, 0.4, 0.5],
            sun_elevation: 35.0,
            ..flat()
        };
        let clear = SkyShade::new(&base);
        let share = |cover: f32| {
            let sh = SkyShade::new(&Sky {
                cloud_cover: cover,
                ..base.clone()
            });
            let o = Vec3::new(0.0, 1.0, 0.0);
            let (mut cloudy, mut all) = (0, 0);
            // Points on the layer (y = 60) near enough not to fade.
            for i in -40..=40 {
                for j in -40..=40 {
                    let p = Vec3::new(i as f32 * 7.3, 60.0, j as f32 * 6.9);
                    let d = (p - o).normalize();
                    let (c, b) = (sh.background(o, d), clear.background(o, d));
                    all += 1;
                    if c[0] - b[0] > 0.2 {
                        cloudy += 1;
                    }
                }
            }
            cloudy as f32 / all as f32
        };
        let (s10, s40, s80) = (share(0.1), share(0.4), share(0.8));
        assert!((0.02..0.2).contains(&s10), "cover 0.1: {s10}");
        assert!((0.25..0.6).contains(&s40), "cover 0.4: {s40}");
        assert!(s80 > 0.65, "cover 0.8: {s80}");
    }

    #[test]
    fn clouds_are_world_anchored() {
        let base = Sky {
            horizon: [0.3, 0.4, 0.5],
            top: [0.3, 0.4, 0.5],
            ..flat()
        };
        let clear = SkyShade::new(&base);
        let over = SkyShade::new(&Sky {
            cloud_cover: 1.0,
            ..base.clone()
        });
        // Two origins, aimed at the same point on the cloud plane (y = 60).
        let mut hits = 0;
        for i in 0..12 {
            let p = Vec3::new(40.0 + i as f32 * 37.0, 60.0, -90.0 + i as f32 * 23.0);
            let (a, b) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(30.0, 10.0, -20.0));
            let (da, db) = ((p - a).normalize(), (p - b).normalize());
            let ca = over.background(a, da);
            let cb = over.background(b, db);
            assert!(close(ca, cb, 1e-3), "{ca:?} vs {cb:?}");
            if !close(ca, clear.background(a, da), 1e-3) {
                hits += 1;
            }
        }
        assert!(hits >= 8, "only {hits} cloudy");
        // From above the layer: looking down sees it, looking up does not.
        let o = Vec3::new(5.0, 100.0, 5.0);
        let (mut down, mut up) = (0, 0);
        for i in 0..12 {
            let a = i as f32 * 0.5;
            let dn = Vec3::new(a.sin(), -0.9, a.cos()).normalize();
            let upd = Vec3::new(dn.x, 0.9, dn.z).normalize();
            if !close(over.background(o, dn), clear.background(o, dn), 1e-3) {
                down += 1;
            }
            if !close(over.background(o, upd), clear.background(o, upd), 1e-3) {
                up += 1;
            }
        }
        assert!(down >= 8, "down {down}");
        assert_eq!(up, 0);
    }

    fn ray(o: Vec3, d: Vec3) -> Ray {
        Ray { o, d }
    }

    #[test]
    fn haze_grows_with_distance() {
        let s = Sky {
            haze: 0.5,
            ..flat()
        };
        let sh = SkyShade::new(&s);
        let r = ray(Vec3::new(0.0, 2.0, 0.0), Vec3::X);
        let c = [0.1, 0.1, 0.1];
        let mut prev = sh.atmosphere(c, &r, 0.0);
        assert!(close(prev, c, 1e-6));
        for t in [10.0, 50.0, 200.0, 1000.0, 10000.0] {
            let v = sh.atmosphere(c, &r, t);
            // haze_colour is brighter than c, so every channel rises strictly
            assert!((0..3).all(|i| v[i] > prev[i]), "t={t}: {v:?} <= {prev:?}");
            prev = v;
        }
        assert!(close(prev, s.haze_colour, 0.05));
        // no haze, no change
        let none = SkyShade::new(&flat());
        assert_eq!(none.atmosphere(c, &r, 500.0), c);
        // sky (infinite t): hazier at the horizon than overhead
        let up = ray(Vec3::ZERO, Vec3::Y);
        let hor = ray(Vec3::ZERO, Vec3::X);
        let cu = sh.atmosphere(s.top, &up, f32::INFINITY);
        let ch = sh.atmosphere(s.top, &hor, f32::INFINITY);
        assert!(close(cu, s.top, 1e-3));
        assert!(close(ch, s.haze_colour, 0.05));
    }

    #[test]
    fn fog_only_below_fog_height() {
        let s = Sky {
            fog: 0.8,
            fog_height: 10.0,
            fog_colour: [0.9, 0.2, 0.2],
            ..flat()
        };
        let sh = SkyShade::new(&s);
        let c = [0.1, 0.1, 0.1];
        let above = ray(Vec3::new(0.0, 20.0, 0.0), Vec3::X);
        assert_eq!(sh.atmosphere(c, &above, 500.0), c);
        let low = ray(Vec3::new(0.0, 1.0, 0.0), Vec3::X);
        let v = sh.atmosphere(c, &low, 500.0);
        assert!(v[0] > 0.5 && v[1] < 0.3, "{v:?}");
        // longer through fog, thicker
        let v2 = sh.atmosphere(c, &low, 50.0);
        assert!(v[0] > v2[0] && v2[0] > c[0]);
        // rising out of the fog stops accumulating
        let rise = ray(
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 1.0).normalize(),
        );
        let a = sh.atmosphere(c, &rise, 100.0);
        let b = sh.atmosphere(c, &rise, 10000.0);
        assert!(close(a, b, 1e-3));
        // fog at the ground is thicker than higher up
        let hi = ray(Vec3::new(0.0, 8.0, 0.0), Vec3::X);
        assert!(sh.atmosphere(c, &hi, 100.0)[0] < sh.atmosphere(c, &low, 100.0)[0]);
    }

    #[test]
    fn low_sun_is_warmer() {
        let at = |el| {
            SkyShade::new(&Sky {
                sun_elevation: el,
                sun_colour: [1.0; 3],
                ..Sky::default()
            })
            .sun_light()
        };
        let (hi, lo, set, gone) = (at(60.0), at(4.0), at(-1.0), at(-5.0));
        assert!(lo[0] / lo[2] > hi[0] / hi[2] * 1.3);
        assert!(lum(lo) < lum(hi));
        assert!(lum(set) < lum(lo));
        assert!(lum(gone) < 1e-4);
        assert!(lum(hi) > 1.0);
    }

    #[test]
    fn ambient_is_scaled_sky_mix() {
        let s = Sky::default();
        let a = SkyShade::new(&s).ambient();
        for i in 0..3 {
            let want = s.ambient * (s.top[i] + s.horizon[i]) * 0.5;
            assert!((a[i] - want).abs() < 1e-5);
        }
    }
}
