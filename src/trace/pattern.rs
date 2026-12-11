//! Procedural patterns.
use super::noise::{fbm, noise3};
use crate::scene::material::{Material, Pattern, Rgb};
use glam::Vec3;

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Blend factor of a pattern at `p`: 0 = `colour`, 1 = `colour2`.
/// `p` is object-space position already divided by the pattern scale.
pub fn pattern_mix(pattern: Pattern, p: Vec3) -> f32 {
    let v = match pattern {
        Pattern::None => 0.0,
        Pattern::Checker => {
            let s = p.x.floor() as i64 + p.y.floor() as i64 + p.z.floor() as i64;
            if s.rem_euclid(2) == 0 { 0.0 } else { 1.0 }
        }
        Pattern::Stripes => 0.5 + 0.5 * (std::f32::consts::PI * p.x).sin(),
        Pattern::Rings => {
            let r = (p.x * p.x + p.z * p.z).sqrt();
            0.5 + 0.5 * (std::f32::consts::TAU * r).sin()
        }
        Pattern::Marble => {
            let s = (p.x * 3.0 + fbm(p, 5) * 6.0).sin();
            // Thin dark veins on a pale body.
            let vein = 1.0 - s.abs();
            0.5 + 0.5 * s * 0.6 + 0.4 * vein.powi(8)
        }
        Pattern::Wood => {
            let q = p + Vec3::new(
                noise3(p * 0.7) * 0.4,
                0.0,
                noise3(p * 0.7 + Vec3::splat(9.1)) * 0.4,
            );
            let r = (q.x * q.x + q.z * q.z).sqrt() * 4.0 + fbm(p * 1.5, 3) * 0.8;
            let ring = r - r.floor();
            smoothstep(0.0, 0.7, ring) * (1.0 - smoothstep(0.85, 1.0, ring)) * 0.8
                + 0.2 * (0.5 + 0.5 * fbm(p * Vec3::new(8.0, 0.5, 8.0), 2))
        }
        Pattern::Stone => {
            let n = 0.5 + 0.5 * fbm(p * 1.5, 4);
            let blotch = smoothstep(0.42, 0.58, n);
            let grain = 0.5 + 0.5 * noise3(p * 12.0);
            blotch * 0.8 + grain * 0.2
        }
        Pattern::Noise => 0.5 + 0.5 * fbm(p, 4),
        Pattern::Clouds => smoothstep(0.25, 0.85, 0.5 + 0.5 * fbm(p * 0.6, 5)),
        Pattern::Rust => {
            let n = 0.5 + 0.5 * fbm(p * 1.2, 4);
            let patch = smoothstep(0.5, 0.65, n);
            let fleck = 0.5 + 0.5 * noise3(p * 9.0);
            (patch * (0.7 + 0.3 * fleck)).clamp(0.0, 1.0)
        }
    };
    v.clamp(0.0, 1.0)
}

/// Colour of the surface at `local` (object space). The pattern point is
/// `local / pattern_scale`, so a bigger scale means bigger features.
pub fn surface_colour(m: &Material, local: Vec3) -> Rgb {
    if m.pattern == Pattern::None {
        return m.colour;
    }
    let t = pattern_mix(m.pattern, local / m.pattern_scale.max(1e-3));
    std::array::from_fn(|i| m.colour[i] + (m.colour2[i] - m.colour[i]) * t)
}

/// `n` tilted by the gradient of the bump field (the pattern, or fbm when
/// the pattern is None or a hard-edged Checker) scaled by `m.bump`; unit
/// length. With bump 0 returns `n` unchanged.
pub fn bumped_normal(m: &Material, local: Vec3, n: Vec3) -> Vec3 {
    if m.bump <= 0.0 {
        return n;
    }
    let q = local / m.pattern_scale.max(1e-3);
    let field = |p: Vec3| match m.pattern {
        Pattern::None | Pattern::Checker => 0.5 + 0.5 * fbm(p * 2.0, 3),
        pat => pattern_mix(pat, p),
    };
    const H: f32 = 1e-3;
    let g = Vec3::new(
        field(q + Vec3::X * H) - field(q - Vec3::X * H),
        field(q + Vec3::Y * H) - field(q - Vec3::Y * H),
        field(q + Vec3::Z * H) - field(q - Vec3::Z * H),
    ) / (2.0 * H);
    let tangent = g - n * g.dot(n);
    let out = n - tangent * (m.bump * 0.3);
    let len = out.length();
    if len > 1e-6 { out / len } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::presets::preset;

    const ALL: [Pattern; 10] = [
        Pattern::None,
        Pattern::Checker,
        Pattern::Marble,
        Pattern::Wood,
        Pattern::Stone,
        Pattern::Noise,
        Pattern::Clouds,
        Pattern::Rust,
        Pattern::Stripes,
        Pattern::Rings,
    ];

    fn mat(p: Pattern, bump: f32) -> Material {
        let mut m = preset("Plastic").unwrap();
        m.pattern = p;
        m.bump = bump;
        m
    }

    #[test]
    fn checker_alternates() {
        let a = pattern_mix(Pattern::Checker, Vec3::new(0.5, 0.5, 0.5));
        let b = pattern_mix(Pattern::Checker, Vec3::new(1.5, 0.5, 0.5));
        let c = pattern_mix(Pattern::Checker, Vec3::new(1.5, 1.5, 0.5));
        assert_ne!(a, b);
        assert_eq!(a, c);
    }

    #[test]
    fn stripes_period_one_unit() {
        let p = Vec3::new(0.3, 0.7, 0.2);
        let a = pattern_mix(Pattern::Stripes, p);
        let b = pattern_mix(Pattern::Stripes, p + Vec3::X * 2.0);
        assert!((a - b).abs() < 1e-4);
        assert!((pattern_mix(Pattern::Stripes, Vec3::new(0.5, 0.0, 0.0)) - 1.0).abs() < 1e-5);
        assert!(pattern_mix(Pattern::Stripes, Vec3::new(1.5, 0.0, 0.0)) < 1e-5);
    }

    #[test]
    fn pattern_none_is_colour() {
        let m = mat(Pattern::None, 0.0);
        assert_eq!(pattern_mix(Pattern::None, Vec3::splat(3.3)), 0.0);
        assert_eq!(surface_colour(&m, Vec3::splat(3.3)), m.colour);
    }

    #[test]
    fn all_patterns_in_0_1() {
        for pat in ALL {
            for i in 0..10_000 {
                let f = i as f32;
                let p = Vec3::new(
                    (f * 0.137).sin() * 9.0,
                    f * 0.003 - 15.0,
                    (f * 0.071).cos() * 9.0,
                );
                let v = pattern_mix(pat, p);
                assert!((0.0..=1.0).contains(&v), "{pat:?} {v}");
            }
        }
    }

    #[test]
    fn bump_zero_keeps_normal() {
        let n = Vec3::new(0.0, 1.0, 0.0);
        for pat in ALL {
            let r = bumped_normal(&mat(pat, 0.0), Vec3::new(0.3, 0.2, 0.9), n);
            assert!((r - n).length() < 1e-6);
        }
    }

    #[test]
    fn bumped_normal_is_unit() {
        let n = Vec3::new(1.0, 2.0, -0.5).normalize();
        for pat in ALL {
            let r = bumped_normal(&mat(pat, 1.0), Vec3::new(0.37, 0.21, 0.93), n);
            assert!((r.length() - 1.0).abs() < 1e-4, "{pat:?}");
        }
    }

    #[test]
    fn patterns_vary() {
        for pat in ALL.into_iter().filter(|p| *p != Pattern::None) {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for i in 0..10_000 {
                let f = i as f32;
                let p = Vec3::new(
                    (f * 0.137).sin() * 9.0,
                    f * 0.003 - 15.0,
                    (f * 0.071).cos() * 9.0,
                );
                let v = pattern_mix(pat, p);
                lo = lo.min(v);
                hi = hi.max(v);
            }
            assert!(hi - lo > 0.2, "{pat:?} range {lo}..{hi}");
        }
    }

    #[test]
    fn bump_tilts_and_grows_with_bump() {
        let n = Vec3::new(1.0, 2.0, -0.5).normalize();
        let angle = |pat, bump, p| {
            bumped_normal(&mat(pat, bump), p, n)
                .dot(n)
                .clamp(-1.0, 1.0)
                .acos()
        };
        for pat in ALL.into_iter().filter(|p| *p != Pattern::None) {
            let (mut a1, mut a03) = (0.0, 0.0);
            for i in 0..50 {
                let f = i as f32;
                let p = Vec3::new(0.37 + f * 0.173, 0.21 + f * 0.091, 0.93 - f * 0.127);
                a1 += angle(pat, 1.0, p);
                a03 += angle(pat, 0.3, p);
            }
            assert!(a1 > 1e-3, "{pat:?} bump 1 does not change the normal");
            assert!(a1 > a03, "{pat:?} angle {a1} not > {a03}");
        }
    }
}
