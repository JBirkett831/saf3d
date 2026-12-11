//! Procedural terrain: six styles of noise, normalised to 0..1.

use glam::Vec3;
use rayon::prelude::*;

use super::{Heights, Style};
use crate::trace::noise::noise3;

/// A seed as a point offset in the noise domain.
pub(crate) fn seed_offset(seed: u32) -> Vec3 {
    let mut s = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    let mut next = || {
        s ^= s >> 15;
        s = s.wrapping_mul(0x2C1B_3C6D);
        s ^= s >> 12;
        s = s.wrapping_mul(0x297A_2D39);
        s ^= s >> 15;
        (s & 0xFFFF) as f32 / 65535.0 * 200.0
    };
    Vec3::new(next(), next(), next())
}

/// fbm with a given persistence, -1..1.
fn fbm_p(p: Vec3, oct: u32, pers: f32) -> f32 {
    let (mut sum, mut amp, mut norm, mut q) = (0.0, 1.0, 0.0, p);
    for _ in 0..oct {
        sum += amp * noise3(q);
        norm += amp;
        amp *= pers;
        q = q * 2.0 + Vec3::new(17.3, 31.7, 5.1);
    }
    sum / norm
}

/// Ridged multifractal, about 0..1.
fn ridged(p: Vec3, oct: u32, pers: f32) -> f32 {
    let (mut sum, mut amp, mut norm, mut q, mut w) = (0.0, 1.0, 0.0, p, 1.0f32);
    for _ in 0..oct {
        let r = 1.0 - noise3(q).abs();
        let r = r * r * w;
        sum += amp * r;
        norm += amp;
        w = (r * 2.0).clamp(0.0, 1.0);
        amp *= pers;
        q = q * 2.0 + Vec3::new(17.3, 31.7, 5.1);
    }
    sum / norm
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A `res` grid of `style` terrain, 0..1. Roughness 0..1 sets detail.
pub fn generate(style: Style, res: u32, roughness: f32, seed: u32) -> Heights {
    let res = res.max(2);
    let r = roughness.clamp(0.0, 1.0);
    let oct = (3.0 + 5.0 * r).round() as u32;
    let pers = 0.35 + 0.3 * r;
    let off = seed_offset(seed);
    let n = (res - 1) as f32;
    let mut h = vec![0.0f32; res as usize * res as usize];
    h.par_chunks_mut(res as usize)
        .enumerate()
        .for_each(|(j, row)| {
            let z = -1.0 + 2.0 * j as f32 / n;
            for (i, out) in row.iter_mut().enumerate() {
                let x = -1.0 + 2.0 * i as f32 / n;
                *out = raw(style, x, z, off, oct, pers);
            }
        });
    if style == Style::Islands {
        // Sea level at 0.3: everything under it is water.
        let top = h.iter().fold(0.0f32, |a, &v| a.max(v));
        let lo = 0.3 * top;
        let span = (top - lo).max(1e-9);
        for v in &mut h {
            *v = ((*v - lo) / span).clamp(0.0, 1.0);
        }
    } else {
        let (lo, hi) = h
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, g), &v| (l.min(v), g.max(v)));
        let span = (hi - lo).max(1e-9);
        for v in &mut h {
            *v = ((*v - lo) / span).clamp(0.0, 1.0);
        }
    }
    Heights { res, h }
}

fn raw(style: Style, x: f32, z: f32, off: Vec3, oct: u32, pers: f32) -> f32 {
    let at = |s: f32| Vec3::new(x, 0.0, z) * s + off;
    match style {
        Style::Hills => fbm_p(at(2.0), oct, pers),
        Style::Mountains => ridged(at(2.5), oct, pers),
        Style::Ridges => ridged(at(4.0), oct, pers).powi(2),
        Style::Dunes => {
            // Long crests across x, stretched along z.
            let w = fbm_p(Vec3::new(x * 1.5, 0.0, z * 0.4) + off, oct, pers);
            (x * 8.0 + off.x + 2.0 * w).sin().abs().powf(0.7)
        }
        Style::Islands => {
            let f = fbm_p(at(2.5), oct, pers) * 0.5 + 0.5;
            f * (1.0 - (x * x + z * z)).clamp(0.0, 1.0)
        }
        Style::Terraces => {
            let t = (fbm_p(at(2.0), oct, pers) * 0.5 + 0.5).clamp(0.0, 1.0) * 6.0;
            let (f, fr) = (t.floor(), t.fract());
            f + smoothstep(0.5 - 0.075, 0.5 + 0.075, fr)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_spans_0_to_1() {
        for s in Style::ALL {
            let g = generate(s, 128, 0.5, 3);
            assert_eq!(g.h.len(), 128 * 128);
            let lo = g.h.iter().cloned().fold(f32::MAX, f32::min);
            let hi = g.h.iter().cloned().fold(f32::MIN, f32::max);
            assert!(
                lo.abs() < 1e-6 && (hi - 1.0).abs() < 1e-6,
                "{s:?} {lo} {hi}"
            );
        }
    }

    #[test]
    fn same_seed_same_heights() {
        for s in Style::ALL {
            let a = generate(s, 128, 0.5, 7);
            assert_eq!(a, generate(s, 128, 0.5, 7));
            assert_ne!(a, generate(s, 128, 0.5, 8), "{s:?}");
        }
    }

    #[test]
    fn islands_edges_are_sea() {
        let g = generate(Style::Islands, 128, 0.5, 1);
        for k in 0..128 {
            for (i, j) in [(k, 0), (k, 127), (0, k), (127, k)] {
                assert_eq!(g.at(i, j), 0.0);
            }
        }
    }

    #[test]
    fn terraces_have_flats() {
        let g = generate(Style::Terraces, 256, 0.5, 1);
        let mut flat = 0;
        for j in 0..255 {
            for i in 0..255 {
                let d = (g.at(i + 1, j) - g.at(i, j))
                    .abs()
                    .max((g.at(i, j + 1) - g.at(i, j)).abs());
                if d < 0.01 {
                    flat += 1;
                }
            }
        }
        let frac = flat as f32 / (255.0 * 255.0);
        assert!(frac >= 0.4, "flat fraction {frac}");
    }

    #[test]
    #[ignore = "release timing"]
    fn make_new_512_speed() {
        let t = std::time::Instant::now();
        let g = generate(Style::Mountains, 512, 0.5, 1);
        let ms = t.elapsed().as_millis();
        println!("512 generate: {ms} ms");
        assert_eq!(g.h.len(), 512 * 512);
        assert!(ms <= 150, "{ms} ms");
    }
}
