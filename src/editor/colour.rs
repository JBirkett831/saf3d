//! Colour wheel maths (from Safyre Image's colour tools) and the step
//! between the scene's linear colours and the 8-bit sRGB the wheel shows.

use crate::scene::Rgb;
use std::f32::consts::TAU;

/// Hue (0..1, wraps), saturation and value (0..1) to RGB.
pub fn hsv_to_rgb([h, s, v]: [f32; 3]) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let f = h - h.floor();
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match h as u32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let u = |c: f32| (c * 255.0).round() as u8;
    [u(r), u(g), u(b)]
}

/// RGB to hue (0..1), saturation and value (0..1).
pub fn rgb_to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|c| c as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    [h, s, max]
}

/// Where on a colour wheel of radius 1 a hue and saturation sit, from its
/// centre (red to the right, turning anticlockwise on screen).
pub fn wheel_spot(h: f32, s: f32) -> (f32, f32) {
    let a = h * TAU;
    (s * a.cos(), -s * a.sin())
}

/// The hue and saturation at `d` from a wheel's centre (radius 1).
pub fn wheel_at(d: (f32, f32)) -> (f32, f32) {
    let h = (-d.1).atan2(d.0) / TAU;
    (h.rem_euclid(1.0), (d.0 * d.0 + d.1 * d.1).sqrt().min(1.0))
}

fn encode(c: f32) -> u8 {
    let c = if c.is_nan() { 0.0 } else { c.clamp(0.0, 1.0) };
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// A linear colour as the 8-bit sRGB the wheel shows.
pub fn to_srgb8(c: Rgb) -> [u8; 3] {
    c.map(encode)
}

/// 8-bit sRGB to a linear colour.
pub fn from_srgb8(c: [u8; 3]) -> Rgb {
    crate::scene::material::srgb_hex(
        (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb8_round_trips() {
        for v in 0..=255u8 {
            let c = [v, 255 - v, v / 2];
            assert_eq!(to_srgb8(from_srgb8(c)), c);
        }
    }

    #[test]
    fn hsv_round_trips() {
        for c in [[255, 0, 0], [12, 200, 77], [128, 128, 128], [0, 0, 0]] {
            assert_eq!(hsv_to_rgb(rgb_to_hsv(c)), c);
        }
        let (h, s) = wheel_at(wheel_spot(0.3, 0.8));
        assert!((h - 0.3).abs() < 1e-5 && (s - 0.8).abs() < 1e-5);
    }
}
