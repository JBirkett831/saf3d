//! Procedural patterns.
use super::noise::{fbm, noise3};
use super::surface::layer_mix;
use crate::scene::material::{Drive, Material, Pattern, Rgb};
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
            // Nudged so a surface lying on a cell face (the ground at y = 0)
            // stays in one cell; unnudged, its hits land either side by a
            // rounding error and the colour flips pixel by pixel.
            let cell = |v: f32| (v + 1e-3).floor() as i64;
            let s = cell(p.x) + cell(p.y) + cell(p.z);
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
/// the pattern is None or a hard-edged Checker) scaled by `m.bump`, and
/// by each Bump layer's field scaled by how much of it there is; unit
/// length. With no bump returns `n` unchanged.
pub fn bumped_normal(m: &Material, local: Vec3, n: Vec3) -> Vec3 {
    let layers = || m.layers.iter().filter(|l| l.drives == Drive::Bump);
    if m.bump <= 0.0 && layers().next().is_none() {
        return n;
    }
    let mut out = n;
    if m.bump > 0.0 {
        let q = local / m.pattern_scale.max(1e-3);
        out -= tilt(m.pattern, q, n) * (m.bump * 0.3);
    }
    for l in layers() {
        let k = layer_mix(l, local);
        if k > 0.0 {
            out -= tilt(l.pattern, local / l.scale.max(1e-3), n) * (k * 0.3);
        }
    }
    let len = out.length();
    if len > 1e-6 { out / len } else { n }
}

/// The part of `pattern`'s bump field gradient at `q` across unit `n`.
fn tilt(pattern: Pattern, q: Vec3, n: Vec3) -> Vec3 {
    let field = |p: Vec3| match pattern {
        Pattern::None | Pattern::Checker => 0.5 + 0.5 * fbm(p * 2.0, 3),
        pat => pattern_mix(pat, p),
    };
    const H: f32 = 1e-3;
    let g = Vec3::new(
        field(q + Vec3::X * H) - field(q - Vec3::X * H),
        field(q + Vec3::Y * H) - field(q - Vec3::Y * H),
        field(q + Vec3::Z * H) - field(q - Vec3::Z * H),
    ) / (2.0 * H);
    g - n * g.dot(n)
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

    /// A flat ground lies on y = 0, a checker cell edge; hit points land a
    /// hair either side of it, and must not flip colour (white dots).
    #[test]
    fn checker_is_steady_on_a_cell_face() {
        for (x, z) in [(0.3, 0.7), (1.6, 0.2), (-2.4, 5.5)] {
            let above = pattern_mix(Pattern::Checker, Vec3::new(x, 1e-6, z));
            let below = pattern_mix(Pattern::Checker, Vec3::new(x, -1e-6, z));
            assert_eq!(above, below, "at ({x}, {z})");
        }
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

    #[test]
    fn bump_layer_tilts_normal() {
        use crate::scene::material::{Drive, Layer};
        let n = Vec3::new(1.0, 2.0, -0.5).normalize();
        let with = |drives, amount, base: f32| {
            let mut m = mat(Pattern::None, base);
            m.layers.push(Layer {
                pattern: Pattern::Noise,
                drives,
                amount,
                scale: 1.0,
                colour: [0.0; 3],
            });
            m
        };
        let tilt = |m: &Material| {
            (0..50)
                .map(|i| {
                    let f = i as f32;
                    let p = Vec3::new(0.37 + f * 0.173, 0.21 + f * 0.091, 0.93 - f * 0.127);
                    let r = bumped_normal(m, p, n);
                    assert!((r.length() - 1.0).abs() < 1e-4);
                    r.dot(n).clamp(-1.0, 1.0).acos()
                })
                .sum::<f32>()
        };
        // With no bump of its own, a Bump layer tilts the normal, more
        // with more of it.
        let full = tilt(&with(Drive::Bump, 1.0, 0.0));
        assert!(full > 1e-3, "{full}");
        assert!(full > tilt(&with(Drive::Bump, 0.3, 0.0)));
        // None of it, or a layer that changes something else, doesn't.
        for m in [with(Drive::Bump, 0.0, 0.0), with(Drive::Gloss, 1.0, 0.0)] {
            let p = Vec3::new(0.37, 0.21, 0.93);
            assert!((bumped_normal(&m, p, n) - n).length() < 1e-6);
        }
        // It adds to the material's own bump.
        let own = mat(Pattern::None, 0.5);
        let both = with(Drive::Bump, 1.0, 0.5);
        let p = Vec3::new(0.37, 0.21, 0.93);
        assert_ne!(bumped_normal(&own, p, n), bumped_normal(&both, p, n));
        assert_eq!(
            bumped_normal(&with(Drive::Gloss, 1.0, 0.5), p, n),
            bumped_normal(&own, p, n)
        );
    }
}
