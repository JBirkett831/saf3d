//! Erosion: thermal slumping and droplet water erosion. Both run in a fixed
//! order with a seeded generator, so the same input gives the same output.

use super::Heights;

/// Thermal: a step steeper than this many heights per cell, times 1/res,
/// slumps.
const TALUS: f32 = 0.6;

/// Water: droplets per cell at amount 1.
const DROPS: f32 = 0.25;
const LIFETIME: u32 = 30;
const INERTIA: f32 = 0.05;
const CAPACITY: f32 = 4.0;
const MIN_CAPACITY: f32 = 0.01;
const DEPOSIT: f32 = 0.3;
const ERODE: f32 = 0.3;
const EVAPORATE: f32 = 0.01;
const GRAVITY: f32 = 4.0;
const RADIUS: i32 = 3;

/// Slumps every step steeper than the talus angle: each cell gives half its
/// excess over the talus to its lowest of four neighbours.
/// `round(20 + 180 * amount)` sweeps in row-major order.
pub fn thermal(h: &mut Heights, amount: f32) {
    let res = h.res as usize;
    let talus = TALUS / h.res as f32;
    let iters = (20.0 + 180.0 * amount.clamp(0.0, 1.0)).round() as u32;
    let g = &mut h.h;
    for _ in 0..iters {
        let mut moved = false;
        for j in 0..res {
            for i in 0..res {
                let k = j * res + i;
                let mut low = k;
                if i > 0 && g[k - 1] < g[low] {
                    low = k - 1;
                }
                if i + 1 < res && g[k + 1] < g[low] {
                    low = k + 1;
                }
                if j > 0 && g[k - res] < g[low] {
                    low = k - res;
                }
                if j + 1 < res && g[k + res] < g[low] {
                    low = k + res;
                }
                let excess = g[k] - g[low] - talus;
                if excess > 0.0 {
                    let m = excess * 0.5;
                    g[k] -= m;
                    g[low] += m;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
}

/// A small seeded generator (xorshift32 over a mixed seed).
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Rng {
        let s = seed.wrapping_mul(0x9E37_79B9) ^ 0x6A09_E667;
        Rng(if s == 0 { 1 } else { s })
    }

    /// 0..1, never 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Height and downhill-facing gradient (dh/dx, dh/dz per cell), bilinear.
/// `x`, `z` are cell coordinates with `x, z` in `0..res-1`.
fn height_grad(g: &[f32], res: usize, x: f32, z: f32) -> (f32, f32, f32) {
    let (i, j) = (x as usize, z as usize);
    let (u, v) = (x - i as f32, z - j as f32);
    let k = j * res + i;
    let (nw, ne, sw, se) = (g[k], g[k + 1], g[k + res], g[k + res + 1]);
    let gx = (ne - nw) * (1.0 - v) + (se - sw) * v;
    let gz = (sw - nw) * (1.0 - u) + (se - ne) * u;
    let ht = nw * (1.0 - u) * (1.0 - v) + ne * u * (1.0 - v) + sw * (1.0 - u) * v + se * u * v;
    (ht, gx, gz)
}

/// Droplet hydraulic erosion: `round(res² * 0.25 * amount)` droplets start
/// at seeded spots, run downhill for up to 30 steps, pick up sediment where
/// they speed up (spread over a radius-3 brush) and drop it where they slow
/// or climb. Sediment still carried when a droplet dies is lost, so the
/// total volume never grows.
pub fn water(h: &mut Heights, amount: f32, seed: u32) {
    let res = h.res as usize;
    if res < 2 {
        return;
    }
    let drops = (h.res as f32 * h.res as f32 * DROPS * amount.clamp(0.0, 1.0)).round() as u32;
    // The radius-3 brush: offsets and weights max(0, r - d), normalised.
    let mut brush: Vec<(i32, i32, f32)> = Vec::new();
    for dz in -RADIUS..=RADIUS {
        for dx in -RADIUS..=RADIUS {
            let w = RADIUS as f32 - ((dx * dx + dz * dz) as f32).sqrt();
            if w > 0.0 {
                brush.push((dx, dz, w));
            }
        }
    }
    let total: f32 = brush.iter().map(|b| b.2).sum();
    for b in &mut brush {
        b.2 /= total;
    }
    let lim = (res - 1) as f32;
    let g = &mut h.h;
    let mut rng = Rng::new(seed);
    for _ in 0..drops {
        let (mut x, mut z) = (rng.next() * lim, rng.next() * lim);
        let (mut dx, mut dz) = (0.0f32, 0.0f32);
        let (mut speed, mut water, mut sediment) = (1.0f32, 1.0f32, 0.0f32);
        for _ in 0..LIFETIME {
            let (ci, cj) = (x as usize, z as usize);
            let (u, v) = (x - ci as f32, z - cj as f32);
            let (ht, gx, gz) = height_grad(g, res, x, z);
            dx = dx * INERTIA - gx * (1.0 - INERTIA);
            dz = dz * INERTIA - gz * (1.0 - INERTIA);
            let len = (dx * dx + dz * dz).sqrt();
            if len < 1e-12 || !len.is_finite() {
                break;
            }
            dx /= len;
            dz /= len;
            x += dx;
            z += dz;
            if !(x >= 0.0 && x < lim && z >= 0.0 && z < lim) {
                break;
            }
            let dh = height_grad(g, res, x, z).0 - ht;
            let cap = (-dh * speed * water * CAPACITY).max(MIN_CAPACITY);
            let k = cj * res + ci;
            if sediment > cap || dh > 0.0 {
                // Fill the pit behind on a climb, else drop a share of the
                // excess, bilinearly at the old spot.
                let d = if dh > 0.0 {
                    dh.min(sediment)
                } else {
                    (sediment - cap) * DEPOSIT
                };
                sediment -= d;
                for (kk, w) in [
                    (k, (1.0 - u) * (1.0 - v)),
                    (k + 1, u * (1.0 - v)),
                    (k + res, (1.0 - u) * v),
                    (k + res + 1, u * v),
                ] {
                    g[kk] = (g[kk] + d * w).min(1.0);
                }
            } else {
                let e = ((cap - sediment) * ERODE).min(-dh);
                for &(ox, oz, w) in &brush {
                    let (bi, bj) = (ci as i32 + ox, cj as i32 + oz);
                    if bi < 0 || bj < 0 || bi >= res as i32 || bj >= res as i32 {
                        continue;
                    }
                    let c = &mut g[bj as usize * res + bi as usize];
                    let take = (e * w).min(*c);
                    *c -= take;
                    sediment += take;
                }
            }
            speed = (speed * speed + dh * GRAVITY).max(0.0).sqrt();
            water *= 1.0 - EVAPORATE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Style;
    use crate::terrain::generate::generate;

    fn volume(h: &Heights) -> f64 {
        h.h.iter().map(|&v| f64::from(v)).sum()
    }

    fn max_step(h: &Heights) -> f32 {
        let mut m = 0.0f32;
        for j in 0..h.res {
            for i in 0..h.res {
                if i + 1 < h.res {
                    m = m.max((h.at(i + 1, j) - h.at(i, j)).abs());
                }
                if j + 1 < h.res {
                    m = m.max((h.at(i, j + 1) - h.at(i, j)).abs());
                }
            }
        }
        m
    }

    /// Flat ground with local steep features: a spike, a cliff block and
    /// per-cell jitter.
    fn rough_ground() -> Heights {
        let mut h = Heights::flat(128, 0.4);
        for j in 0..128u32 {
            for i in 0..128u32 {
                let k = (j * 128 + i) as usize;
                let n = (i.wrapping_mul(73_856_093) ^ j.wrapping_mul(19_349_663)) % 1000;
                h.h[k] += (n as f32 / 1000.0 - 0.5) * 0.04;
                if (40..52).contains(&i) && (70..82).contains(&j) {
                    h.h[k] += 0.1;
                }
            }
        }
        h.h[20 * 128 + 90] = 0.95;
        h
    }

    #[test]
    fn thermal_limits_slopes() {
        let mut h = rough_ground();
        let v0 = volume(&h);
        let talus = 0.6 / 128.0;
        assert!(max_step(&h) > talus + 1e-3, "the test terrain starts steep");
        thermal(&mut h, 1.0);
        let m = max_step(&h);
        assert!(m <= talus + 1e-3, "max step {m}, talus {talus}");
        let v1 = volume(&h);
        assert!((v1 - v0).abs() <= v0 * 0.001, "{v0} -> {v1}");
        assert!(h.h.iter().all(|v| (0.0..=1.0).contains(v)));
        let mut a = rough_ground();
        thermal(&mut a, 1.0);
        assert_eq!(a, h, "deterministic");
        // A whole mountain range can't slump flat in 200 sweeps, but its
        // cliffs get much gentler and the volume stays.
        let g = generate(Style::Mountains, 128, 0.5, 1);
        let mut m = g.clone();
        thermal(&mut m, 1.0);
        assert!(
            max_step(&m) < max_step(&g) * 0.1,
            "{} -> {}",
            max_step(&g),
            max_step(&m)
        );
        assert!((volume(&m) - volume(&g)).abs() <= volume(&g) * 0.001);
    }

    #[test]
    fn water_carves_channels() {
        let g = generate(Style::Mountains, 128, 0.5, 1);
        let mut h = g.clone();
        water(&mut h, 0.5, 7);
        let moved: f32 = h.h.iter().zip(&g.h).map(|(a, b)| (a - b).abs()).sum();
        assert!(moved > 0.0, "nothing moved");
        assert!(h.h.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        assert!(volume(&h) <= volume(&g) * 1.001, "volume grew");
        let mut a = g.clone();
        water(&mut a, 0.5, 7);
        assert_eq!(a, h, "deterministic");
        let mut b = g.clone();
        water(&mut b, 0.5, 8);
        assert_ne!(b, h, "seeded");
    }

    #[test]
    #[ignore = "release timing"]
    fn erosion_speed_512() {
        let g = generate(Style::Mountains, 512, 0.5, 1);
        let mut h = g.clone();
        let t = std::time::Instant::now();
        water(&mut h, 1.0, 1);
        let w = t.elapsed().as_secs_f64();
        let mut h = g.clone();
        let t = std::time::Instant::now();
        thermal(&mut h, 1.0);
        let th = t.elapsed().as_secs_f64();
        println!("512 water (amount 1): {w:.3} s; thermal (amount 1): {th:.3} s");
        assert!(w <= 3.0, "water {w} s");
        assert!(th <= 1.0, "thermal {th} s");
    }
}
