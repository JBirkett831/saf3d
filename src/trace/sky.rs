//! Sky colour for a direction: gradient (darkening toward night), stars,
//! moon, clouds, sun, glow and rainbow; then haze and fog.

use super::noise::fbm;
use super::ray::Ray;
use super::sample::{hash, unit};
use crate::scene::material::Rgb;
use crate::scene::sky::Sky;
use glam::Vec3;

/// Sun disc angular radius, degrees.
pub(super) const SUN_RADIUS_DEG: f32 = 0.53;
/// Effective path length (world units) used to haze a sky ray at the horizon.
const SKY_HAZE_LENGTH: f32 = 4000.0;
/// Fog optical depth scale: density 1 over this many units is ~63 % fog.
const FOG_LENGTH: f32 = 30.0;

/// Moon disc angular radius, degrees (a disc 0.5° across).
pub(super) const MOON_RADIUS_DEG: f32 = 0.25;
/// Sun glow falls by e over this many degrees from the sun.
const GLOW_DEG: f32 = 6.0;
/// The night sky (linear): overhead, and at the horizon.
const NIGHT_TOP: Rgb = [0.0015, 0.0025, 0.010];
const NIGHT_HORIZON: Rgb = [0.006, 0.010, 0.026];
/// The full moon's light: cool, and this strong.
const MOON_COLOUR: Rgb = [0.75, 0.85, 1.0];
const MOON_STRENGTH: f32 = 0.08;
/// The moon's lit face and its dark side.
const MOON_FACE: Rgb = [1.3, 1.32, 1.4];
const EARTHSHINE: Rgb = [0.010, 0.012, 0.016];
/// Stars: cells along a side of each cube face, the share of cells with a
/// star at density 1, a star's radius (degrees) and the field's seed.
const STAR_CELLS: f32 = 300.0;
const STAR_SHARE: f32 = 0.04;
const STAR_RADIUS_DEG: f32 = 0.06;
const STAR_SEED: u32 = 0x5a3d_57a5;
/// The primary bow: its radius round the anti-solar point, its width
/// (degrees), and how bright it is at full strength (also in sky.frag).
const RAINBOW_DEG: f32 = 42.0;
const RAINBOW_WIDTH_DEG: f32 = 2.0;
const RAINBOW_BRIGHT: f32 = 1.0;

/// The moon, when its switch is on.
struct Moon {
    dir: Vec3,
    phase: f32,
    light: Rgb,
    /// Across and up its disc, unit.
    right: Vec3,
    up: Vec3,
}

pub struct SkyShade {
    sky: Sky,
    dir: Vec3,
    light: Rgb,
    /// The sky's colours, darkened toward night blue as the sun sets.
    top: Rgb,
    horizon: Rgb,
    haze_colour: Rgb,
    fog_colour: Rgb,
    moon: Option<Moon>,
    /// Star density; 0 when they're off.
    stars: f32,
    /// The bow's strength now: 0 when it's off or the sun is out of range.
    rainbow: f32,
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

/// Rec. 709 luminance of linear `c`.
fn luma(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Unit direction for azimuth `az` and elevation `el`, degrees.
fn direction(az: f32, el: f32) -> Vec3 {
    let (az, el) = (az.to_radians(), el.to_radians());
    Vec3::new(az.sin() * el.cos(), el.sin(), az.cos() * el.cos())
}

/// The star (if any) of the seeded field seen along unit `d`, for
/// `density` 0..1: each cube-face cell holds at most one, kept off its
/// edges so it is whole within the cell.
fn star(d: Vec3, density: f32) -> Rgb {
    let a = d.abs();
    let (face, u, v) = if a.x >= a.y && a.x >= a.z {
        (u32::from(d.x < 0.0), d.y / a.x, d.z / a.x)
    } else if a.y >= a.z {
        (2 + u32::from(d.y < 0.0), d.x / a.y, d.z / a.y)
    } else {
        (4 + u32::from(d.z < 0.0), d.x / a.z, d.y / a.z)
    };
    let cell = |w: f32| {
        ((w * 0.5 + 0.5) * STAR_CELLS)
            .floor()
            .clamp(0.0, STAR_CELLS - 1.0)
    };
    let (gu, gv) = (cell(u), cell(v));
    let h = hash((gu as u32).wrapping_add(hash(
        (gv as u32).wrapping_add(hash(face.wrapping_add(STAR_SEED))),
    )));
    if unit(h) >= density * STAR_SHARE {
        return [0.0; 3];
    }
    let (h2, h3) = (hash(h ^ 0x68e3_1da4), hash(h ^ 0x1b87_3593));
    let (h4, h5) = (hash(h2 ^ 0x85eb_ca6b), hash(h3 ^ 0xc2b2_ae35));
    let at = |g: f32, r: u32| (g + 0.35 + 0.3 * unit(r)) / STAR_CELLS * 2.0 - 1.0;
    let (su, sv) = (at(gu, h2), at(gv, h3));
    let s = match face {
        0 => Vec3::new(1.0, su, sv),
        1 => Vec3::new(-1.0, su, sv),
        2 => Vec3::new(su, 1.0, sv),
        3 => Vec3::new(su, -1.0, sv),
        4 => Vec3::new(su, sv, 1.0),
        _ => Vec3::new(su, sv, -1.0),
    }
    .normalize();
    let r = STAR_RADIUS_DEG.to_radians();
    let ang = (d - s).length();
    if ang >= r {
        return [0.0; 3];
    }
    // Mostly faint, a few bright; bluish to yellowish.
    let k = (1.0 - smoothstep(0.0, r, ang)) * (0.25 + 1.75 * unit(h4).powi(3));
    let tint = mix([0.75, 0.85, 1.0], [1.0, 0.9, 0.75], unit(h5));
    tint.map(|c| c * k)
}

/// The bow's colour `t` across it: violet (0, inside) to red (1, outside),
/// all about as bright.
fn bow_colour(t: f32) -> Rgb {
    let h = 4.5 * (1.0 - t.clamp(0.0, 1.0));
    let ch = |n: f32| {
        let k = (n + h) % 6.0;
        1.0 - (k.min(4.0 - k).clamp(0.0, 1.0))
    };
    let c = [ch(5.0), ch(3.0), ch(1.0)];
    let sum = c[0] + c[1] + c[2];
    c.map(|v| v * 1.5 / sum)
}

impl SkyShade {
    pub fn new(sky: &Sky) -> SkyShade {
        let dir = direction(sky.sun_azimuth, sky.sun_elevation);
        // Dim to nothing by -2 degrees; redden toward the horizon.
        let dim = smoothstep(-2.0, 8.0, sky.sun_elevation);
        let warm = smoothstep(0.0, 35.0, sky.sun_elevation);
        let tint = mix([1.0, 0.45, 0.2], [1.0; 3], warm);
        let light = [
            sky.sun_colour[0] * sky.sun_strength * tint[0] * dim,
            sky.sun_colour[1] * sky.sun_strength * tint[1] * dim,
            sky.sun_colour[2] * sky.sun_strength * tint[2] * dim,
        ];
        // Night: from the sun at 0° to full at -12°.
        let night = smoothstep(0.0, 12.0, -sky.sun_elevation);
        let dark = |c: Rgb, to: Rgb| if night > 0.0 { mix(c, to, night) } else { c };
        let moon = sky.moon.then(|| {
            let el = -sky.sun_elevation;
            let dir = direction(sky.sun_azimuth + 180.0, el);
            let phase = sky.moon_phase.clamp(0.0, 1.0);
            let k = MOON_STRENGTH * phase * smoothstep(0.0, 6.0, el);
            let right = Vec3::Y.cross(dir).normalize_or(Vec3::X);
            Moon {
                dir,
                phase,
                light: MOON_COLOUR.map(|c| c * k),
                right,
                up: dir.cross(right),
            }
        });
        let el = sky.sun_elevation;
        let rainbow = if sky.rainbow {
            sky.rainbow_strength.clamp(0.0, 1.0)
                * (sky.haze.max(0.0) + sky.fog.max(0.0) + 0.3).min(1.0)
                * smoothstep(0.0, 2.0, el)
                * (1.0 - smoothstep(40.0, 42.0, el))
        } else {
            0.0
        };
        SkyShade {
            sky: sky.clone(),
            dir,
            light,
            top: dark(sky.top, NIGHT_TOP),
            horizon: dark(sky.horizon, NIGHT_HORIZON),
            haze_colour: dark(sky.haze_colour, NIGHT_HORIZON),
            fog_colour: dark(sky.fog_colour, NIGHT_HORIZON),
            moon,
            stars: if sky.stars {
                sky.star_density.clamp(0.0, 1.0)
            } else {
                0.0
            },
            rainbow,
        }
    }

    pub fn sun_dir(&self) -> Vec3 {
        self.dir
    }

    pub fn sun_light(&self) -> Rgb {
        self.light
    }

    /// Where the moon is (unit), whether or not it's on.
    pub fn moon_dir(&self) -> Vec3 {
        let s = &self.sky;
        self.moon.as_ref().map_or_else(
            || direction(s.sun_azimuth + 180.0, -s.sun_elevation),
            |m| m.dir,
        )
    }

    /// The moon's light: none while it's off or under the horizon.
    pub fn moon_light(&self) -> Rgb {
        self.moon.as_ref().map_or([0.0; 3], |m| m.light)
    }

    /// The moon's direction and phase, when it's on.
    pub fn moon(&self) -> Option<(Vec3, f32)> {
        self.moon.as_ref().map(|m| (m.dir, m.phase))
    }

    /// The sky colour overhead, darkened for the night.
    pub fn top(&self) -> Rgb {
        self.top
    }

    /// The sky colour at the horizon, darkened for the night.
    pub fn horizon(&self) -> Rgb {
        self.horizon
    }

    /// The haze colour, darkened for the night.
    pub fn haze_colour(&self) -> Rgb {
        self.haze_colour
    }

    /// Star density; 0 while they're off.
    pub fn stars(&self) -> f32 {
        self.stars
    }

    /// The bow's strength now (0: none).
    pub fn rainbow(&self) -> f32 {
        self.rainbow
    }

    /// The sun's glow, 0..1.
    pub fn glow(&self) -> f32 {
        self.sky.glow.clamp(0.0, 1.0)
    }

    pub fn ambient(&self) -> Rgb {
        let m = mix(self.top, self.horizon, 0.5);
        [
            m[0] * self.sky.ambient,
            m[1] * self.sky.ambient,
            m[2] * self.sky.ambient,
        ]
    }

    /// Colour seen along unit direction `d` from origin `o`. Clouds are anchored in the world.
    pub fn background(&self, o: Vec3, d: Vec3) -> Rgb {
        self.look(o, d, true)
    }

    /// The sky as sky light sees it: no sun or moon disc (they're direct
    /// light already, and would leave specks) and no stars.
    pub fn diffuse(&self, o: Vec3, d: Vec3) -> Rgb {
        self.look(o, d, false)
    }

    /// The moon's disc along `d` over sky `c`.
    fn moon_disc(&self, m: &Moon, c: Rgb, d: Vec3) -> Rgb {
        let r = MOON_RADIUS_DEG.to_radians();
        let ang = (d - m.dir).length();
        let a = (1.0 - smoothstep(r * 0.85, r * 1.15, ang)) * smoothstep(-0.02, 0.0, d.y);
        if a <= 0.0 {
            return c;
        }
        // A ball lit from `phase`: from in front (full) to behind (new).
        let (x, y) = (d.dot(m.right) / r, d.dot(m.up) / r);
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        let th = std::f32::consts::PI * (1.0 - m.phase);
        // One-sided, so a new moon's limb (where the light grazes) stays dark.
        let lit = smoothstep(0.0, 0.16, x * th.sin() + z * th.cos());
        let face = [0, 1, 2].map(|i| EARTHSHINE[i] + MOON_FACE[i] * lit);
        mix(c, face, a)
    }

    /// The flat cloud layer's colour: lit by the ambient light, the sun
    /// and the moon.
    pub fn cloud_lit(&self) -> Rgb {
        let s = &self.sky;
        let amb = self.ambient();
        let mut sun = self.light;
        if let Some(m) = &self.moon {
            sun = [0, 1, 2].map(|i| sun[i] + m.light[i]);
        }
        [
            s.cloud_colour[0] * (amb[0] * 0.6 + sun[0] * 0.7),
            s.cloud_colour[1] * (amb[1] * 0.6 + sun[1] * 0.7),
            s.cloud_colour[2] * (amb[2] * 0.6 + sun[2] * 0.7),
        ]
    }

    /// `background`, with the sun and moon discs and the stars (`points`)
    /// or without.
    fn look(&self, o: Vec3, d: Vec3, points: bool) -> Rgb {
        let s = &self.sky;
        let mut c = if d.y >= 0.0 {
            mix(self.horizon, self.top, d.y.powf(0.6))
        } else {
            mix(
                self.horizon,
                [
                    self.horizon[0] * 0.6,
                    self.horizon[1] * 0.6,
                    self.horizon[2] * 0.6,
                ],
                -d.y,
            )
        };

        // Stars, where the sky is dark enough; then the moon.
        if points && self.stars > 0.0 && d.y > 0.0 {
            let vis = (1.0 - smoothstep(0.05, 0.1, luma(c))) * smoothstep(0.0, 0.02, d.y);
            if vis > 0.0 {
                let st = star(d, self.stars);
                c = [0, 1, 2].map(|i| c[i] + st[i] * vis);
            }
        }
        if points && let Some(m) = &self.moon {
            c = self.moon_disc(m, c, d);
        }

        // Clouds: a flat layer at cloud_height (3D clouds are the tracer's).
        let t = (s.cloud_height - o.y) / d.y;
        if !s.clouds3d && d.y.abs() > 0.01 && t > 0.0 && s.cloud_cover > 0.0 {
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
            c = mix(c, self.cloud_lit(), a);
        }

        // Sun disc and glow.
        let ang = d.dot(self.dir).clamp(-1.0, 1.0).acos();
        let above = smoothstep(-0.02, 0.0, d.y);
        let glow = 0.30 * (-ang * 14.0).exp() + 0.03 * (-ang * 5.0).exp();
        let mut k = if points {
            let r = SUN_RADIUS_DEG.to_radians();
            let disc = 1.0 - smoothstep(r * 0.85, r * 1.15, ang);
            (disc * 8.0 + glow) * above
        } else {
            glow * above
        };
        if s.glow > 0.0 {
            k += s.glow.min(1.0) * (-ang / GLOW_DEG.to_radians()).exp() * above;
        }
        // The bow, round the point opposite the sun, lit by the sun.
        if self.rainbow > 0.0 && d.y > 0.0 {
            let from = (-d.dot(self.dir)).clamp(-1.0, 1.0).acos().to_degrees();
            let t = (from - (RAINBOW_DEG - 0.5 * RAINBOW_WIDTH_DEG)) / RAINBOW_WIDTH_DEG;
            if t > 0.0 && t < 1.0 {
                let b = self.rainbow * RAINBOW_BRIGHT * (std::f32::consts::PI * t).sin() * above;
                let col = bow_colour(t);
                c = [0, 1, 2].map(|i| c[i] + self.light[i] * col[i] * b);
            }
        }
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
            c = mix(c, self.haze_colour, a);
        }
        if s.fog > 0.0 {
            let a = self.fog_amount(ray, t);
            c = mix(c, self.fog_colour, a);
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

    /// No sun (none of its light), clouds, haze or fog.
    fn flat() -> Sky {
        Sky {
            sun_strength: 0.0,
            cloud_cover: 0.0,
            haze: 0.0,
            fog: 0.0,
            ..Sky::default()
        }
    }
    /// No clouds, haze or fog; the sun at `el`.
    fn flat_up(el: f32) -> Sky {
        Sky {
            sun_elevation: el,
            ..flat()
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

    /// With 3D clouds on the flat layer is gone (the tracer marches the
    /// deck instead), from the background and the sky light alike.
    #[test]
    fn clouds3d_drop_the_flat_layer() {
        let clear = SkyShade::new(&flat());
        let deck = SkyShade::new(&Sky {
            cloud_cover: 1.0,
            clouds3d: true,
            ..flat()
        });
        for d in cloud_dirs() {
            assert_eq!(
                deck.background(Vec3::ZERO, d),
                clear.background(Vec3::ZERO, d)
            );
            assert_eq!(deck.diffuse(Vec3::ZERO, d), clear.diffuse(Vec3::ZERO, d));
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
            sun_strength: 1.0,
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

    /// The new sky features are off by default, with R47's values ready
    /// for when they're switched on; old scenes load the same; and their
    /// numbers change nothing while their switches are off.
    #[test]
    fn defaults_unchanged() {
        let d = Sky::default();
        assert_eq!(d.time, None);
        assert_eq!(d.glow, 0.0);
        assert!(!d.moon && !d.stars && !d.rainbow);
        assert_eq!(
            (d.moon_phase, d.star_density, d.rainbow_strength),
            (1.0, 0.5, 0.6)
        );
        // A stage 3 sky (no new fields) loads with the same values.
        let mut v = serde_json::to_value(&d).unwrap();
        let m = v.as_object_mut().unwrap();
        for k in [
            "time",
            "glow",
            "moon",
            "moon_phase",
            "stars",
            "star_density",
            "rainbow",
            "rainbow_strength",
        ] {
            assert!(m.remove(k).is_some(), "{k}");
        }
        let old: Sky = serde_json::from_value(v).unwrap();
        assert_eq!(old, d);
        // Numbers without their switches draw nothing.
        let base = SkyShade::new(&d);
        let tweaked = SkyShade::new(&Sky {
            moon_phase: 0.3,
            star_density: 1.0,
            rainbow_strength: 1.0,
            time: Some(9.0),
            ..d.clone()
        });
        for i in 0..400 {
            let a = i as f32 * 0.37;
            let dir = Vec3::new(a.sin(), (i as f32 * 0.013).sin(), a.cos()).normalize();
            assert_eq!(
                base.background(Vec3::ZERO, dir),
                tweaked.background(Vec3::ZERO, dir)
            );
        }
        assert_eq!(base.ambient(), tweaked.ambient());
        assert_eq!(base.moon_light(), [0.0; 3]);
        // A sky that's up is not darkened.
        assert_eq!(base.top(), d.top);
        assert_eq!(base.horizon(), d.horizon);
    }

    /// Directions round the zenith, about 0.02° apart.
    fn sky_patch() -> Vec<Vec3> {
        let mut v = Vec::new();
        for i in 0..300 {
            for j in 0..300 {
                let (x, z) = (i as f32 - 150.0, j as f32 - 150.0);
                v.push(Vec3::new(x * 3.5e-4, 1.0, z * 3.5e-4 + 0.2).normalize());
            }
        }
        v
    }

    #[test]
    fn night_is_dark_and_starry() {
        let day = SkyShade::new(&flat_up(35.0));
        let night = SkyShade::new(&flat_up(-20.0));
        let dusk = SkyShade::new(&flat_up(-6.0));
        let up = |sh: &SkyShade| lum(sh.background(Vec3::ZERO, Vec3::Y));
        assert!(up(&night) < 0.05 * up(&day), "{} {}", up(&night), up(&day));
        assert!(up(&night) < up(&dusk) && up(&dusk) < up(&day));
        // Night blue: more blue than red.
        let n = night.background(Vec3::ZERO, Vec3::Y);
        assert!(n[2] > n[0] * 1.5, "{n:?}");
        // The ambient darkens with the sky; the horizon too.
        assert!(lum(night.ambient()) < 0.05 * lum(day.ambient()));
        assert!(lum(night.background(Vec3::ZERO, Vec3::X)) < 0.1 * lum(day.horizon()));
        // Just under the horizon is not yet full night, nor at 0°.
        assert_eq!(SkyShade::new(&flat_up(0.0)).top(), flat_up(0.0).top);
        // Stars: points on the night sky, none by day.
        let count = |s: Sky| {
            let sh = SkyShade::new(&s);
            let plain = SkyShade::new(&Sky {
                stars: false,
                ..s.clone()
            });
            sky_patch()
                .iter()
                .filter(|&&d| {
                    lum(sh.background(Vec3::ZERO, d)) > lum(plain.background(Vec3::ZERO, d)) + 0.05
                })
                .count()
        };
        let starry = |el: f32, density: f32| Sky {
            stars: true,
            star_density: density,
            ..flat_up(el)
        };
        let (some, more) = (count(starry(-20.0, 0.5)), count(starry(-20.0, 1.0)));
        assert!(some > 0, "no stars");
        assert!(more > some, "{more} vs {some}");
        // Points, not a wash: well under 1% of the patch.
        assert!(more < 900, "{more}");
        assert_eq!(count(starry(35.0, 1.0)), 0, "stars by day");
        assert_eq!(count(starry(-20.0, 0.0)), 0);
        // Seeded: the same every time.
        let a = SkyShade::new(&starry(-20.0, 1.0));
        let b = SkyShade::new(&starry(-20.0, 1.0));
        for d in sky_patch().iter().step_by(97) {
            assert_eq!(a.background(Vec3::ZERO, *d), b.background(Vec3::ZERO, *d));
        }
    }

    /// Direction for azimuth and elevation, degrees.
    fn dir_at(az: f32, el: f32) -> Vec3 {
        let (az, el) = (az.to_radians(), el.to_radians());
        Vec3::new(az.sin() * el.cos(), el.sin(), az.cos() * el.cos())
    }

    #[test]
    fn moon_disc_where_expected() {
        let s = Sky {
            sun_azimuth: 100.0,
            sun_elevation: -20.0,
            moon: true,
            moon_phase: 1.0,
            ..flat_up(-20.0)
        };
        let sh = SkyShade::new(&s);
        // Opposite the sun's azimuth, at minus its elevation.
        assert!((sh.moon_dir() - dir_at(280.0, 20.0)).length() < 1e-4);
        let sky = lum(SkyShade::new(&Sky {
            moon: false,
            ..s.clone()
        })
        .background(Vec3::ZERO, sh.moon_dir()));
        let at = lum(sh.background(Vec3::ZERO, sh.moon_dir()));
        assert!(at > sky + 1.0, "{at} vs {sky}");
        // A disc of 0.5°: lit at 0.2° off the middle, plain sky at 0.35°.
        for (off, lit) in [(0.2, true), (0.35, false)] {
            let d = dir_at(280.0, 20.0 + off);
            let v = lum(sh.background(Vec3::ZERO, d));
            assert_eq!(v > sky + 0.5, lit, "{off}°: {v}");
        }
        // A new moon is dark; a half moon lit on one side only.
        let phase = |p: f32| {
            SkyShade::new(&Sky {
                moon_phase: p,
                ..s.clone()
            })
        };
        assert!(lum(phase(0.0).background(Vec3::ZERO, sh.moon_dir())) < sky + 0.1);
        let half = phase(0.5);
        let side = |az: f32| lum(half.background(Vec3::ZERO, dir_at(280.0 + az, 20.0)));
        assert!((side(0.15) > sky + 0.5) != (side(-0.15) > sky + 0.5));
        // Cool light, 0.08 × phase, while it's up.
        let l = sh.moon_light();
        assert!(l[2] > l[0], "{l:?}");
        assert!(l.iter().all(|&c| c > 0.0 && c <= 0.08 + 1e-6), "{l:?}");
        let hl = half.moon_light();
        assert!((lum(hl) - 0.5 * lum(l)).abs() < 1e-5);
        // Under the horizon (the sun up): no light and no disc.
        let down = SkyShade::new(&Sky {
            sun_elevation: 30.0,
            ..s.clone()
        });
        assert_eq!(down.moon_light(), [0.0; 3]);
        let plain = SkyShade::new(&Sky {
            moon: false,
            sun_elevation: 30.0,
            ..s.clone()
        });
        let md = down.moon_dir();
        assert_eq!(
            down.background(Vec3::ZERO, md),
            plain.background(Vec3::ZERO, md)
        );
        // Off: no disc, no light.
        let off = SkyShade::new(&Sky {
            moon: false,
            ..s.clone()
        });
        assert_eq!(off.moon_light(), [0.0; 3]);
        assert!((lum(off.background(Vec3::ZERO, sh.moon_dir())) - sky).abs() < 1e-6);
    }

    /// (Rainbow sky − plain sky) at `ang`° from the anti-solar point,
    /// straight up from it.
    fn bow_at(s: &Sky, ang: f32) -> Rgb {
        let on = SkyShade::new(s);
        let off = SkyShade::new(&Sky {
            rainbow: false,
            ..s.clone()
        });
        let d = dir_at(s.sun_azimuth + 180.0, -s.sun_elevation + ang);
        let (a, b) = (on.background(Vec3::ZERO, d), off.background(Vec3::ZERO, d));
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    #[test]
    fn rainbow_angle_42() {
        let s = Sky {
            sun_elevation: 10.0,
            sun_strength: 1.0,
            rainbow: true,
            rainbow_strength: 1.0,
            haze: 0.3,
            ..flat_up(10.0)
        };
        // Brightest about 42° out.
        let peak = (300..=540)
            .map(|i| i as f32 * 0.1)
            .max_by(|a, b| lum(bow_at(&s, *a)).total_cmp(&lum(bow_at(&s, *b))))
            .unwrap();
        assert!((peak - 42.0).abs() < 0.8, "peak at {peak}°");
        // 2° wide: nothing at 38° or 46°.
        for a in [30.0, 38.0, 46.0, 50.0] {
            assert!(lum(bow_at(&s, a)).abs() < 1e-5, "{a}°");
        }
        // Red outside, violet inside.
        let (out, inn) = (bow_at(&s, 42.8), bow_at(&s, 41.2));
        assert!(out[0] > out[2], "outside {out:?}");
        assert!(inn[2] > inn[0], "inside {inn:?}");
        // Haze and fog strengthen it; the strength scales it.
        let clear = Sky {
            haze: 0.0,
            ..s.clone()
        };
        assert!(lum(bow_at(&clear, 42.0)) < lum(bow_at(&s, 42.0)));
        assert!(lum(bow_at(&clear, 42.0)) > 0.0);
        let weak = Sky {
            rainbow_strength: 0.5,
            ..s.clone()
        };
        assert!((lum(bow_at(&weak, 42.0)) - 0.5 * lum(bow_at(&s, 42.0))).abs() < 1e-4);
        // Only with the sun between 0° and 42°.
        for el in [-5.0, 45.0, 60.0] {
            let t = Sky {
                sun_elevation: el,
                ..s.clone()
            };
            let max = (300..=540)
                .map(|i| lum(bow_at(&t, i as f32 * 0.1)).abs())
                .fold(0.0, f32::max);
            assert!(max < 1e-5, "sun at {el}°: {max}");
        }
    }

    /// A new moon's limb is no brighter than the sky round it.
    #[test]
    fn new_moon_has_no_bright_rim() {
        let s = Sky {
            sun_azimuth: 100.0,
            moon: true,
            moon_phase: 0.0,
            ..flat_up(-20.0)
        };
        let sh = SkyShade::new(&s);
        let plain = SkyShade::new(&Sky {
            moon: false,
            ..s.clone()
        });
        let r = MOON_RADIUS_DEG;
        for k in [0.0, 0.5, 0.9, 1.0, 1.05] {
            for side in [0.0f32, 90.0, 180.0, 270.0] {
                let a = side.to_radians();
                let d = dir_at(
                    280.0 + k * r * a.cos() / 20f32.to_radians().cos(),
                    20.0 + k * r * a.sin(),
                );
                let (v, sky) = (
                    lum(sh.background(Vec3::ZERO, d)),
                    lum(plain.background(Vec3::ZERO, d)),
                );
                assert!(v < 2.0 * sky.max(0.01), "{k}r at {side}°: {v} vs sky {sky}");
            }
        }
        // A full moon is lit right out to its edge's fade.
        let full = SkyShade::new(&Sky {
            moon_phase: 1.0,
            ..s.clone()
        });
        let edge = lum(full.background(Vec3::ZERO, dir_at(280.0, 20.0 + 0.8 * r)));
        assert!(edge > 3.0, "{edge}");
    }

    /// Sky light's view of the sky: no moon disc and no stars.
    #[test]
    fn diffuse_has_no_moon_or_stars() {
        let s = Sky {
            sun_azimuth: 100.0,
            moon: true,
            stars: true,
            star_density: 1.0,
            ..flat_up(-20.0)
        };
        let sh = SkyShade::new(&s);
        let bare = SkyShade::new(&Sky {
            moon: false,
            stars: false,
            ..s.clone()
        });
        let md = sh.moon_dir();
        assert!(lum(sh.background(Vec3::ZERO, md)) > lum(bare.background(Vec3::ZERO, md)) + 1.0);
        assert_eq!(sh.diffuse(Vec3::ZERO, md), bare.background(Vec3::ZERO, md));
        for d in sky_patch().iter().step_by(7) {
            assert_eq!(sh.diffuse(Vec3::ZERO, *d), bare.background(Vec3::ZERO, *d));
        }
    }

    #[test]
    fn glow_brightens_near_sun() {
        let s = Sky {
            sun_colour: [1.0, 0.5, 0.25],
            ..flat_up(20.0)
        };
        let s = Sky {
            sun_strength: 1.0,
            ..s
        };
        let off = SkyShade::new(&s);
        let on = SkyShade::new(&Sky {
            glow: 1.0,
            ..s.clone()
        });
        let half = SkyShade::new(&Sky {
            glow: 0.5,
            ..s.clone()
        });
        let gain = |sh: &SkyShade, ang: f32| {
            let d = dir_at(s.sun_azimuth, s.sun_elevation + ang);
            let (a, b) = (sh.background(Vec3::ZERO, d), off.background(Vec3::ZERO, d));
            [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
        };
        let near = gain(&on, 3.0);
        // glow × exp(−angle / 6°) in the sun's colour.
        let want = (-3.0f32 / 6.0).exp();
        let light = on.sun_light();
        for i in 0..3 {
            assert!(
                (near[i] - light[i] * want).abs() < 2e-3,
                "{near:?} vs {light:?}"
            );
        }
        assert!(near[0] > near[2] * 2.0, "the sun's colour: {near:?}");
        let far = lum(gain(&on, 12.0)) / lum(near);
        assert!((far - (-1.5f32).exp()).abs() < 0.02, "{far}");
        assert!(lum(gain(&on, 60.0)) < 1e-3);
        assert!((lum(gain(&half, 3.0)) - 0.5 * lum(near)).abs() < 1e-4);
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
