//! The colour wheel, the dark-to-bright strip under it, and the sun dome:
//! the pictures the renderer needs for them, and where they sit.

use std::sync::Arc;

use crate::{
    editor::{
        ColourFor, Editor, SHADE_W, Target, WHEEL_R,
        colour::{hsv_to_rgb, wheel_at, wheel_spot},
        dome_point,
    },
    ui::{
        balls::Pic,
        build::{B, PAD},
        layout::pill_at,
        scene::{Area, Item},
    },
};

pub const WHEEL_KEY: &str = "wheel";
pub const SHADE_KEY: &str = "shade";
/// The sun dome's radius (logical px).
pub const DOME_R: f32 = 40.0;

/// A `side`×`side` colour wheel at full value; clear outside the circle.
pub fn wheel_rgba(side: u32) -> Vec<u8> {
    let mut out = vec![0u8; (side * side * 4) as usize];
    let r = side as f32 / 2.0;
    for y in 0..side {
        for x in 0..side {
            let d = ((x as f32 + 0.5 - r) / r, (y as f32 + 0.5 - r) / r);
            let len = (d.0 * d.0 + d.1 * d.1).sqrt();
            if len > 1.0 + 1.0 / r {
                continue;
            }
            let (h, s) = wheel_at(d);
            let c = hsv_to_rgb([h, s, 1.0]);
            let a = ((1.0 + 1.0 / r - len) * r).clamp(0.0, 1.0);
            let i = ((y * side + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], (a * 255.0) as u8]);
        }
    }
    out
}

/// A `w`×1 strip from black to the hue and saturation `h`, `s` at full value.
pub fn shade_rgba(w: u32, h: f32, s: f32) -> Vec<u8> {
    (0..w)
        .flat_map(|x| {
            let c = hsv_to_rgb([h, s, x as f32 / (w - 1).max(1) as f32]);
            [c[0], c[1], c[2], 255]
        })
        .collect()
}

/// The wheel and strip pictures for the open picker (none when it's shut),
/// for a display at `scale` physical pixels per logical one. The app hands
/// them to `put_image` and keeps their keys.
pub fn pics(ed: &Editor, scale: f32) -> Vec<Pic> {
    let Some(which) = ed.picker else {
        return Vec::new();
    };
    let Some([h, s, _]) = ed.hsv_of(which) else {
        return Vec::new();
    };
    let side = (2.0 * WHEEL_R * scale).round().max(2.0) as u32;
    let q = |f: f32| (f * 1000.0).round() as u64;
    vec![
        Pic {
            key: WHEEL_KEY.into(),
            version: u64::from(side),
            w: side,
            h: side,
            // Always bright: the strip below sets how dark.
            rgba: Arc::new(wheel_rgba(side)),
        },
        Pic {
            key: SHADE_KEY.into(),
            version: q(h) * 10_000 + q(s),
            w: 128,
            h: 1,
            rgba: Arc::new(shade_rgba(128, h, s)),
        },
    ]
}

impl B<'_> {
    /// The colour wheel and, under it, the strip, in a pill beside `at`.
    pub(super) fn colour_wheel(&mut self, at: (f32, f32), which: ColourFor) {
        let (Some([h, s, v]), Some(colour)) = (self.ed.hsv_of(which), self.ed.colour_of(which))
        else {
            return;
        };
        let size = (2.0 * WHEEL_R + 2.0 * PAD, 2.0 * WHEEL_R + 2.0 * PAD + 24.0);
        let c = pill_at(at, size, self.ed.win);
        self.pill(c, size);
        // Whole pixels: the click target carries the centre as integers.
        let (cx, cy) = (c.0.round(), (c.1 - size.1 / 2.0 + PAD + WHEEL_R).round());
        self.s.items.push(Item::Image {
            x: cx,
            y: cy,
            w: 2.0 * WHEEL_R,
            h: 2.0 * WHEEL_R,
            key: WHEEL_KEY.into(),
            round: true,
            alpha: 1.0,
        });
        let spot = wheel_spot(h, s);
        self.marker(cx + spot.0 * WHEEL_R, cy + spot.1 * WHEEL_R, colour);
        self.s.targets.push((
            Area::Circle {
                x: cx,
                y: cy,
                r: WHEEL_R + 4.0,
            },
            Target::Wheel(which, cx as i32, cy as i32),
        ));
        let (x0, sy) = ((c.0 - SHADE_W / 2.0).round(), cy + WHEEL_R + PAD + 6.0);
        self.s.items.push(Item::Image {
            x: x0 + SHADE_W / 2.0,
            y: sy,
            w: SHADE_W,
            h: 10.0,
            key: SHADE_KEY.into(),
            round: false,
            alpha: 1.0,
        });
        self.marker(x0 + v * SHADE_W, sy, colour);
        self.s.targets.push((
            Area::Rect {
                x: x0 - 6.0,
                y: sy - 10.0,
                w: SHADE_W + 12.0,
                h: 20.0,
            },
            Target::Shade(which, x0 as i32, SHADE_W as i32),
        ));
    }

    /// A round marker: black rim, white ring, the colour inside.
    fn marker(&mut self, x: f32, y: f32, colour: [u8; 3]) {
        for (r, rgba) in [
            (7.0, [17, 17, 17, 255]),
            (5.5, [255, 255, 255, 255]),
            (4.0, [colour[0], colour[1], colour[2], 255]),
        ] {
            self.s.items.push(Item::Dot {
                x,
                y,
                r,
                rgba,
                alpha: 1.0,
            });
        }
    }

    /// The sun dome (the sky from above, the zenith in the middle) centred
    /// at `c`. Pressing or dragging on it sets the sun's angle round and
    /// its height (nearer the rim is lower).
    pub(super) fn sun_dome(&mut self, c: (f32, f32)) {
        let Some(s) = &self.ed.scene else { return };
        // Whole pixels: the click target carries the centre as integers.
        let c = (c.0.round(), c.1.round());
        for (r, rgba) in [
            (DOME_R + 1.0, [17, 17, 17, 255]),
            (DOME_R, [246, 246, 244, 255]),
            (DOME_R * 0.5 + 0.6, [85, 85, 85, 255]),
            (DOME_R * 0.5 - 0.6, [246, 246, 244, 255]),
        ] {
            self.s.items.push(Item::Dot {
                x: c.0,
                y: c.1,
                r,
                rgba,
                alpha: 1.0,
            });
        }
        let sun = self.ed.colour_of(ColourFor::Sun).unwrap_or([255, 255, 255]);
        let at = dome_point(s.sky.sun_azimuth, s.sky.sun_elevation, c, DOME_R);
        // The marker is the one dot of this radius: tests find it by it.
        for (r, rgba) in [
            (7.0, [17, 17, 17, 255]),
            (5.5, [sun[0], sun[1], sun[2], 255]),
        ] {
            self.s.items.push(Item::Dot {
                x: at.0,
                y: at.1,
                r,
                rgba,
                alpha: 1.0,
            });
        }
        self.s.targets.push((
            Area::Circle {
                x: c.0,
                y: c.1,
                r: DOME_R + 6.0,
            },
            Target::SunDome(c.0 as i32, c.1 as i32, DOME_R as i32),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shade_runs_black_to_full() {
        let s = shade_rgba(128, 0.0, 1.0);
        assert_eq!(&s[0..4], [0, 0, 0, 255]);
        assert_eq!(&s[127 * 4..], [255, 0, 0, 255]);
    }
}
