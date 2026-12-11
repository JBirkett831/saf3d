//! Seeded samplers for soft lights and the render effects. Every number
//! comes from a hash of the pixel, its sample, the ray depth and a stream,
//! so a render is the same on any number of threads.

use glam::{Vec2, Vec3};
use std::f32::consts::{FRAC_PI_4, TAU};

/// Streams for [`rand2`]: lamp `k`'s cell `i` draws from
/// `LAMP + k * 256 + i` (`i` < 16: a grid is at most 4×4).
pub const LAMP: u32 = 0x0100_0000;
/// The sun's cell `i` (soft shadows): `SUN + i`. Lamps stay below this
/// while there are fewer than 65536 of them.
pub const SUN: u32 = 0x0200_0000;
/// A blurred mirror's jitter.
pub const MIRROR: u32 = 0x0300_0000;
/// The lens point for depth blur.
pub const LENS: u32 = 0x0400_0000;
/// Sky light ray `i`: `SKY + i` (`i` < 16).
pub const SKY: u32 = 0x0500_0000;
/// The moon's cell `i` (soft shadows): `MOON + i`.
pub const MOON: u32 = 0x0600_0000;
/// The jitter of the `i`th volume span a ray marches: `VOLUME + i`.
pub const VOLUME: u32 = 0x0700_0000;
/// The jitter of the sky's 3D cloud deck (one span a ray).
pub const DECK: u32 = 0x0800_0000;

/// A well-mixed 32-bit hash.
pub(crate) fn hash(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    v ^= v >> 16;
    v
}

/// Top 24 bits as a number in 0..1.
pub(crate) fn unit(v: u32) -> f32 {
    (v >> 8) as f32 / (1u32 << 24) as f32
}

/// Two numbers in 0..1 for pixel (`px`, `py`), sample `s`, ray `depth`
/// and `stream`.
pub fn rand2(px: u32, py: u32, s: u32, depth: u32, stream: u32) -> (f32, f32) {
    let a = hash(
        px ^ hash(
            py.wrapping_add(0x9e37_79b9)
                ^ hash(
                    s.wrapping_add(0x85eb_ca6b)
                        ^ hash(depth.wrapping_add(0xc2b2_ae35) ^ hash(stream ^ 0x27d4_eb2f)),
                ),
        ),
    );
    let b = hash(a ^ 0x68e3_1da4);
    (unit(a), unit(b))
}

/// Cell `i` (row-major) of an `n`×`n` grid over the unit square, the point
/// `jitter` (0..1 each way) across it.
pub fn square_grid(n: u32, i: u32, jitter: (f32, f32)) -> (f32, f32) {
    let n = n.max(1);
    let k = n as f32;
    (
        ((i % n) as f32 + jitter.0) / k,
        ((i / n % n) as f32 + jitter.1) / k,
    )
}

/// The unit square onto the unit disc, keeping areas (Shirley's
/// concentric map).
pub fn disc(u: f32, v: f32) -> Vec2 {
    let (a, b) = (2.0 * u - 1.0, 2.0 * v - 1.0);
    if a == 0.0 && b == 0.0 {
        return Vec2::ZERO;
    }
    let (r, phi) = if a.abs() > b.abs() {
        (a, FRAC_PI_4 * (b / a))
    } else {
        (b, 2.0 * FRAC_PI_4 - FRAC_PI_4 * (a / b))
    };
    Vec2::new(r * phi.cos(), r * phi.sin())
}

/// Two unit vectors square to unit `n` and to each other.
pub fn basis(n: Vec3) -> (Vec3, Vec3) {
    let a = if n.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
    let t = n.cross(a).normalize();
    (t, n.cross(t))
}

/// A direction within `half_angle` (radians) of unit `dir`, spread evenly
/// over the cone's solid angle.
pub fn cone(dir: Vec3, half_angle: f32, u: f32, v: f32) -> Vec3 {
    let cos_max = half_angle.cos();
    let c = 1.0 - u * (1.0 - cos_max);
    let s = (1.0 - c * c).max(0.0).sqrt();
    let phi = TAU * v;
    let (t, b) = basis(dir);
    (dir * c + (t * phi.cos() + b * phi.sin()) * s).normalize()
}

/// A direction in the hemisphere round unit `n`, cosine weighted.
pub fn cosine_hemisphere(n: Vec3, u: f32, v: f32) -> Vec3 {
    let d = disc(u, v);
    let z = (1.0 - d.length_squared()).max(0.0).sqrt();
    let (t, b) = basis(n);
    (t * d.x + b * d.y + n * z).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rand2_is_seeded_and_spread() {
        assert_eq!(rand2(3, 4, 5, 1, 9), rand2(3, 4, 5, 1, 9));
        let mut seen = std::collections::HashSet::new();
        let mut sum = 0.0;
        for k in 0..1000u32 {
            let args = [(k, 0, 0, 0, 0), (0, k, 0, 0, 0), (0, 0, k, 0, 0)];
            for (px, py, s, d, st) in args.into_iter().chain([(0, 0, 0, k, 0), (0, 0, 0, 0, k)]) {
                let (a, b) = rand2(px, py, s, d, st);
                assert!((0.0..1.0).contains(&a) && (0.0..1.0).contains(&b));
                seen.insert((a.to_bits(), b.to_bits()));
                sum += a + b;
            }
        }
        // Each argument changes the numbers; they average a half.
        assert!(seen.len() > 4990, "{}", seen.len());
        assert!((sum / 10_000.0 - 0.5).abs() < 0.02, "{}", sum / 10_000.0);
    }

    #[test]
    fn grid_cells_cover_the_square() {
        for n in 1..=4 {
            for i in 0..n * n {
                let (u, v) = square_grid(n, i, (0.5, 0.5));
                let k = n as f32;
                assert_eq!(((u * k) as u32, (v * k) as u32), (i % n, i / n));
            }
        }
        assert_eq!(square_grid(2, 3, (0.0, 0.0)), (0.5, 0.5));
    }

    #[test]
    fn disc_inside_unit_and_even() {
        let mut inner = 0;
        for i in 0..100 {
            for j in 0..100 {
                let p = disc((i as f32 + 0.5) / 100.0, (j as f32 + 0.5) / 100.0);
                assert!(p.length() <= 1.0 + 1e-5);
                if p.length() < 0.5 {
                    inner += 1;
                }
            }
        }
        // A quarter of the area is within radius ½.
        assert!((inner as f32 / 10_000.0 - 0.25).abs() < 0.01, "{inner}");
    }

    #[test]
    fn cone_within_angle() {
        let dir = Vec3::new(0.3, -1.0, 0.2).normalize();
        let half = 10f32.to_radians();
        let mut widest: f32 = 0.0;
        for i in 0..400 {
            let (u, v) = rand2(i, 0, 0, 0, 0);
            let d = cone(dir, half, u, v);
            assert!((d.length() - 1.0).abs() < 1e-4);
            widest = widest.max(d.dot(dir).clamp(-1.0, 1.0).acos());
        }
        assert!(widest <= half + 1e-4 && widest > 0.8 * half, "{widest}");
        assert!((cone(dir, half, 0.0, 0.3) - dir).length() < 1e-5);
    }

    #[test]
    fn cosine_hemisphere_faces_n() {
        let n = Vec3::new(-0.2, 0.5, 0.9).normalize();
        let mut mean = 0.0;
        for i in 0..2000 {
            let (u, v) = rand2(i, 7, 0, 0, 0);
            let d = cosine_hemisphere(n, u, v);
            assert!((d.length() - 1.0).abs() < 1e-4);
            assert!(d.dot(n) >= -1e-5);
            mean += d.dot(n);
        }
        // E[cos θ] = 2/3 for cosine weighting.
        assert!(
            (mean / 2000.0 - 2.0 / 3.0).abs() < 0.03,
            "{}",
            mean / 2000.0
        );
    }
}
