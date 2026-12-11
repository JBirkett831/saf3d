//! Seedless 3D gradient noise.
use glam::Vec3;

/// Fixed 256-entry permutation, built at compile time from a fixed LCG
/// shuffle (Fisher-Yates). No seed, no RNG crate: same table everywhere.
const PERM: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = i as u8;
        i += 1;
    }
    let mut state: u32 = 0x9E37_79B9;
    let mut i = 255;
    while i > 0 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let j = ((state >> 8) as usize) % (i + 1);
        t.swap(i, j);
        i -= 1;
    }
    t
};

fn perm(i: i32) -> usize {
    usize::from(PERM[(i & 255) as usize])
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Dot of the offset with one of 12 edge-direction gradients chosen by hash.
fn grad(h: usize, x: f32, y: f32, z: f32) -> f32 {
    match h % 12 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        _ => -y - z,
    }
}

/// Gradient noise, -1..1, zero at lattice points.
pub fn noise3(p: Vec3) -> f32 {
    let f = p.floor();
    let (xi, yi, zi) = (f.x as i32, f.y as i32, f.z as i32);
    let (x, y, z) = (p.x - f.x, p.y - f.y, p.z - f.z);
    let (u, v, w) = (fade(x), fade(y), fade(z));
    let h = |dx: i32, dy: i32, dz: i32| perm(perm(perm(xi + dx) as i32 + yi + dy) as i32 + zi + dz);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let l = |dx: i32, dy: i32, dz: i32| {
        grad(h(dx, dy, dz), x - dx as f32, y - dy as f32, z - dz as f32)
    };
    let r = lerp(
        lerp(
            lerp(l(0, 0, 0), l(1, 0, 0), u),
            lerp(l(0, 1, 0), l(1, 1, 0), u),
            v,
        ),
        lerp(
            lerp(l(0, 0, 1), l(1, 0, 1), u),
            lerp(l(0, 1, 1), l(1, 1, 1), u),
            v,
        ),
        w,
    );
    r.clamp(-1.0, 1.0)
}

/// Sum of `noise3` at doubling frequency and halving amplitude, divided by
/// the sum of amplitudes so it stays within -1..1.
pub fn fbm(p: Vec3, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut q) = (0.0, 1.0, 0.0, p);
    for _ in 0..octaves.max(1) {
        sum += amp * noise3(q);
        norm += amp;
        amp *= 0.5;
        // Offset each octave so lattice zeros don't line up.
        q = q * 2.0 + Vec3::new(17.3, 31.7, 5.1);
    }
    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(n: usize) -> impl Iterator<Item = Vec3> {
        (0..n).map(|i| {
            let f = i as f32;
            Vec3::new(
                (f * 0.137).sin() * 40.0,
                (f * 0.071).cos() * 40.0,
                f * 0.0113 - 50.0,
            )
        })
    }

    #[test]
    fn noise_range_and_determinism() {
        for p in pts(10_000) {
            let a = noise3(p);
            assert!((-1.0..=1.0).contains(&a), "{a} at {p}");
            assert_eq!(a, noise3(p));
            let f = fbm(p, 5);
            assert!((-1.0..=1.0).contains(&f), "{f}");
        }
    }

    #[test]
    fn noise_is_continuous() {
        for p in pts(2_000) {
            for d in [Vec3::X, Vec3::Y, Vec3::Z] {
                assert!((noise3(p) - noise3(p + d * 1e-3)).abs() < 0.01);
            }
        }
    }

    #[test]
    fn noise_varies_and_is_zero_at_lattice() {
        let v: Vec<f32> = pts(10_000).map(noise3).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
        assert!(sd > 0.1, "sd {sd}");
        for p in [
            Vec3::ZERO,
            Vec3::new(3.0, -2.0, 7.0),
            Vec3::new(-5.0, 4.0, 1.0),
        ] {
            assert_eq!(noise3(p), 0.0);
        }
    }
}
