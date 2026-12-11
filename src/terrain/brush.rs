//! Sculpting brushes: rate-based edits around a point. Only the cells in the
//! brush's bounding box are read or written, so a stroke step on a 512 grid
//! stays cheap enough to run every frame.

use glam::{Vec2, Vec3};

use super::generate::seed_offset;
use super::{Brush, Heights};
use crate::trace::noise::noise3;

/// Raise and Lower move this far per second at full strength.
const LIFT: f32 = 0.5;
/// Roughen's noise amplitude per second at full strength.
const ROUGH: f32 = 0.05;
/// Roughen's noise features per unit of object width.
const ROUGH_FREQ: f32 = 12.0;
/// Smooth and Flatten move `strength * falloff` of the way per frame at this
/// frame rate; other `dt`s scale that rate.
const REF_FPS: f32 = 60.0;

fn falloff(d: f32, r: f32) -> f32 {
    // smoothstep(1, 0, d / r)
    let t = (1.0 - d / r).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One step of `brush` at object `centre` (x, z in -1..1). `size` is the
/// radius as a fraction of the terrain's width; `dt` is the seconds since the
/// last step. Flatten moves towards `flatten_to`; the others ignore it.
#[allow(clippy::too_many_arguments)]
pub fn stroke(
    h: &mut Heights,
    brush: Brush,
    centre: Vec2,
    size: f32,
    strength: f32,
    dt: f32,
    seed: u32,
    flatten_to: f32,
) {
    let r = size * 2.0;
    let ok = r > 0.0 && dt.is_finite() && dt > 0.0 && strength.is_finite() && centre.is_finite();
    if !ok || (brush == Brush::Flatten && flatten_to.is_nan()) {
        return;
    }
    let res = h.res as usize;
    let n = (h.res - 1) as f32;
    let to_cell = |v: f32| (v + 1.0) * 0.5 * n;
    let (lo, hi) = (centre - Vec2::splat(r), centre + Vec2::splat(r));
    if hi.x < -1.0 || hi.y < -1.0 || lo.x > 1.0 || lo.y > 1.0 {
        return;
    }
    let i0 = to_cell(lo.x).ceil().max(0.0) as usize;
    let j0 = to_cell(lo.y).ceil().max(0.0) as usize;
    let i1 = (to_cell(hi.x).floor().min(n) as usize).min(res - 1);
    let j1 = (to_cell(hi.y).floor().min(n) as usize).min(res - 1);
    if i0 > i1 || j0 > j1 {
        return;
    }
    let pos = |i: usize, j: usize| Vec2::new(-1.0 + 2.0 * i as f32 / n, -1.0 + 2.0 * j as f32 / n);
    let ease = |f: f32| (strength * f * dt * REF_FPS).clamp(0.0, 1.0);
    match brush {
        Brush::Raise | Brush::Lower | Brush::Roughen | Brush::Flatten => {
            let sign = if brush == Brush::Lower { -1.0 } else { 1.0 };
            let off = seed_offset(seed);
            let target = flatten_to.clamp(0.0, 1.0);
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let p = pos(i, j);
                    let f = falloff(p.distance(centre), r);
                    if f <= 0.0 {
                        continue;
                    }
                    let c = &mut h.h[j * res + i];
                    let v = match brush {
                        Brush::Flatten => *c + (target - *c) * ease(f),
                        Brush::Roughen => {
                            let q = Vec3::new(p.x, 0.0, p.y) * ROUGH_FREQ + off;
                            *c + noise3(q) * strength * ROUGH * dt * f
                        }
                        _ => *c + sign * strength * LIFT * dt * f,
                    };
                    *c = v.clamp(0.0, 1.0);
                }
            }
        }
        Brush::Smooth => {
            // Read neighbours from a copy of the box (plus a one-cell rim) so
            // the result doesn't depend on scan order.
            let (bi0, bj0) = (i0.saturating_sub(1), j0.saturating_sub(1));
            let (bi1, bj1) = ((i1 + 1).min(res - 1), (j1 + 1).min(res - 1));
            let w = bi1 - bi0 + 1;
            let mut src = Vec::with_capacity(w * (bj1 - bj0 + 1));
            for j in bj0..=bj1 {
                src.extend_from_slice(&h.h[j * res + bi0..=j * res + bi1]);
            }
            let at = |i: usize, j: usize| src[(j - bj0) * w + (i - bi0)];
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let f = falloff(pos(i, j).distance(centre), r);
                    if f <= 0.0 {
                        continue;
                    }
                    let (mut sum, mut cnt) = (0.0, 0.0);
                    for jj in j.saturating_sub(1)..=(j + 1).min(res - 1) {
                        for ii in i.saturating_sub(1)..=(i + 1).min(res - 1) {
                            sum += at(ii, jj);
                            cnt += 1.0;
                        }
                    }
                    let c = &mut h.h[j * res + i];
                    *c = (*c + (sum / cnt - *c) * ease(f)).clamp(0.0, 1.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Style;
    use crate::terrain::generate::generate;

    /// Cell (i, j) at the grid point nearest object x, z.
    fn cell(h: &Heights, x: f32, z: f32) -> (u32, u32) {
        let n = (h.res - 1) as f32;
        (
            ((x + 1.0) * 0.5 * n).round() as u32,
            ((z + 1.0) * 0.5 * n).round() as u32,
        )
    }

    fn variance(v: &[f32]) -> f32 {
        let m = v.iter().sum::<f32>() / v.len() as f32;
        v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32
    }

    /// Heights of the cells within object radius `r` of the centre.
    fn disc(h: &Heights, r: f32) -> Vec<f32> {
        let n = (h.res - 1) as f32;
        let mut out = Vec::new();
        for j in 0..h.res {
            for i in 0..h.res {
                let (x, z) = (-1.0 + 2.0 * i as f32 / n, -1.0 + 2.0 * j as f32 / n);
                if (x * x + z * z).sqrt() < r {
                    out.push(h.at(i, j));
                }
            }
        }
        out
    }

    #[test]
    fn raise_lifts_centre_most() {
        let mut h = Heights::flat(129, 0.2);
        stroke(&mut h, Brush::Raise, Vec2::ZERO, 0.15, 1.0, 0.1, 1, 0.0);
        let (ci, cj) = cell(&h, 0.0, 0.0);
        let c = h.at(ci, cj);
        assert!((c - 0.25).abs() < 1e-4, "centre {c}");
        let (mi, mj) = cell(&h, 0.15, 0.0);
        let mid = h.at(mi, mj);
        assert!(mid > 0.2 && mid < c, "mid {mid}");
        let (oi, oj) = cell(&h, 0.5, 0.0);
        assert_eq!(h.at(oi, oj), 0.2, "outside the radius");
        assert!(h.h.iter().all(|&v| v <= c));
        // Rate-based: half the dt is half the lift.
        let mut a = Heights::flat(129, 0.2);
        stroke(&mut a, Brush::Raise, Vec2::ZERO, 0.15, 1.0, 0.05, 1, 0.0);
        assert!((a.at(ci, cj) - 0.225).abs() < 1e-4);
        // Clamped at 1.
        let mut t = Heights::flat(129, 0.99);
        stroke(&mut t, Brush::Raise, Vec2::ZERO, 0.15, 1.0, 1.0, 1, 0.0);
        assert!(t.h.iter().all(|&v| v <= 1.0));
    }

    #[test]
    fn lower_never_below_zero() {
        let mut h = Heights::flat(129, 0.05);
        for _ in 0..20 {
            stroke(&mut h, Brush::Lower, Vec2::ZERO, 0.2, 1.0, 0.1, 1, 0.0);
        }
        let (ci, cj) = cell(&h, 0.0, 0.0);
        assert_eq!(h.at(ci, cj), 0.0);
        assert!(h.h.iter().all(|&v| (0.0..=0.05).contains(&v)));
    }

    #[test]
    fn smooth_reduces_variance() {
        let mut h = generate(Style::Ridges, 128, 1.0, 4);
        let before = variance(&disc(&h, 0.2));
        for _ in 0..10 {
            stroke(
                &mut h,
                Brush::Smooth,
                Vec2::ZERO,
                0.2,
                1.0,
                1.0 / 60.0,
                1,
                0.0,
            );
        }
        let after = variance(&disc(&h, 0.2));
        assert!(after < before * 0.9, "{before} -> {after}");
        let mut far = generate(Style::Ridges, 128, 1.0, 4);
        let g = far.clone();
        stroke(
            &mut far,
            Brush::Smooth,
            Vec2::new(0.8, 0.8),
            0.05,
            1.0,
            0.1,
            1,
            0.0,
        );
        let (oi, oj) = cell(&far, -0.5, -0.5);
        assert_eq!(far.at(oi, oj), g.at(oi, oj));
    }

    #[test]
    fn flatten_moves_to_target() {
        let mut h = generate(Style::Hills, 128, 0.5, 2);
        let target = 0.4;
        let (ci, cj) = cell(&h, 0.0, 0.0);
        let d0 = (h.at(ci, cj) - target).abs();
        stroke(
            &mut h,
            Brush::Flatten,
            Vec2::ZERO,
            0.2,
            0.5,
            1.0 / 60.0,
            1,
            target,
        );
        let d1 = (h.at(ci, cj) - target).abs();
        assert!(d1 < d0 || d0 == 0.0, "{d0} -> {d1}");
        for _ in 0..200 {
            stroke(
                &mut h,
                Brush::Flatten,
                Vec2::ZERO,
                0.2,
                1.0,
                1.0 / 60.0,
                1,
                target,
            );
        }
        assert!((h.at(ci, cj) - target).abs() < 1e-3);
        // Never past the target.
        assert!(disc(&h, 0.05).iter().all(|&v| (v - target).abs() < 1e-3));
    }

    #[test]
    fn roughen_is_seeded() {
        let base = Heights::flat(128, 0.5);
        let run = |seed| {
            let mut h = base.clone();
            stroke(&mut h, Brush::Roughen, Vec2::ZERO, 0.3, 1.0, 0.5, seed, 0.0);
            h
        };
        let a = run(3);
        assert_ne!(a, base, "roughen changes the heights");
        assert_eq!(a, run(3), "same seed, same result");
        assert_ne!(a, run(4), "other seed, other result");
        assert!(variance(&disc(&a, 0.3)) > 0.0);
        assert!(a.h.iter().all(|&v| (0.0..=1.0).contains(&v)));
    }

    #[test]
    fn brush_at_edge_and_on_turned_terrain() {
        let base = generate(Style::Hills, 64, 1.0, 5);
        let n = 63.0;
        for b in Brush::ALL {
            let mut h = base.clone();
            stroke(&mut h, b, Vec2::new(1.0, 1.0), 0.1, 1.0, 0.5, 1, 0.3);
            assert_ne!(h, base, "{b:?} does something at the corner");
            for j in 0..64 {
                for i in 0..64 {
                    let (x, z) = (-1.0 + 2.0 * i as f32 / n, -1.0 + 2.0 * j as f32 / n);
                    if x < 0.75 || z < 0.75 {
                        assert_eq!(h.at(i, j), base.at(i, j), "{b:?} touched ({i}, {j})");
                    }
                }
            }
            // Off the grid nothing changes (a turned terrain's centre can
            // land anywhere in object space).
            for c in [
                Vec2::new(3.0, 0.0),
                Vec2::new(0.0, -3.0),
                Vec2::new(-1.5, 1.5),
                Vec2::splat(f32::NAN),
                Vec2::splat(1e30),
            ] {
                let mut o = base.clone();
                stroke(&mut o, b, c, 0.2, 1.0, 0.5, 1, 0.3);
                assert_eq!(o, base, "{b:?} at {c}");
            }
        }
    }

    #[test]
    #[ignore = "release timing"]
    fn stroke_speed_512() {
        let mut h = generate(Style::Mountains, 512, 0.5, 1);
        let n = 200;
        let t = std::time::Instant::now();
        for _ in 0..n {
            stroke(
                &mut h,
                Brush::Raise,
                Vec2::new(0.1, -0.2),
                0.15,
                0.5,
                1.0 / 60.0,
                1,
                0.0,
            );
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
        println!("512 Raise stroke, size 0.15: {us:.1} us per call");
        assert!(us < 2000.0, "{us} us");
    }
}
