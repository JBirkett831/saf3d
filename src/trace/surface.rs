//! What a material looks like at one point: its colour from a picture
//! texture or its pattern, then its layers.

use super::pattern::{pattern_mix, surface_colour};
use crate::geom::Picture;
use crate::scene::material::{Drive, Layer, Mapping, Material, Rgb, Texture};
use glam::Vec3;
use std::f32::consts::{PI, TAU};

/// A material at one surface point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub colour: Rgb,
    pub gloss: f32,
    pub mirror: f32,
    pub clear: f32,
}

impl Surface {
    /// `m`'s own gloss, mirror and see-through, in `colour`.
    pub fn plain(m: &Material, colour: Rgb) -> Surface {
        Surface {
            colour,
            gloss: m.gloss,
            mirror: m.mirror,
            clear: m.clear,
        }
    }

    /// With `m`'s layers laid over it, in order, at object-space point
    /// `local`: each mixes in by its pattern times its amount. Bump layers
    /// are [`super::pattern::bumped_normal`]'s.
    pub fn layered(mut self, m: &Material, local: Vec3) -> Surface {
        for l in &m.layers {
            let k = layer_mix(l, local);
            let up = |v: &mut f32| *v += (1.0 - *v) * k;
            match l.drives {
                Drive::Colour => {
                    for (c, to) in self.colour.iter_mut().zip(l.colour) {
                        *c += (to - *c) * k;
                    }
                }
                Drive::Gloss => up(&mut self.gloss),
                Drive::Mirror => up(&mut self.mirror),
                Drive::Clear => up(&mut self.clear),
                Drive::Bump => {}
            }
        }
        self
    }
}

/// How much of layer `l` there is at object-space point `local`: its
/// pattern at `local / scale`, times its amount.
pub fn layer_mix(l: &Layer, local: Vec3) -> f32 {
    pattern_mix(l.pattern, local / l.scale.max(1e-3)) * l.amount.clamp(0.0, 1.0)
}

/// The texture point (u, v), each 0..1 with v running down the picture,
/// for object-space point `p` with object-space normal `n` (any length;
/// only Box uses it). Flat, Box and Cylinder tile, so the picture repeats.
///
/// Box uses the plane of the face whose axis has the largest |n|, mapped
/// as Flat and turned so the picture reads the right way round seen from
/// outside that face: +z is Flat itself, the top has −z up.
pub fn texture_uv(t: &Texture, p: Vec3, n: Vec3) -> (f32, f32) {
    let s = t.scale.max(1e-3);
    let down = |b: f32| ((1.0 - b / s) * 0.5).rem_euclid(1.0);
    let flat = |a: f32, b: f32| (((a / s + 1.0) * 0.5).rem_euclid(1.0), down(b));
    let sign = |x: f32| if x < 0.0 { -1.0 } else { 1.0 };
    let around = || (p.x.atan2(p.z) / TAU + 0.5).rem_euclid(1.0);
    match t.mapping {
        Mapping::Flat => flat(p.x, p.y),
        Mapping::Box => {
            let a = n.abs();
            if a.x >= a.y && a.x >= a.z {
                flat(-p.z * sign(n.x), p.y)
            } else if a.y >= a.z {
                flat(p.x, -p.z * sign(n.y))
            } else {
                flat(p.x * sign(n.z), p.y)
            }
        }
        Mapping::Cylinder => (around(), down(p.y)),
        Mapping::Sphere => {
            let r = p.length();
            let v = if r > 0.0 {
                (p.y / r).clamp(-1.0, 1.0).acos() / PI
            } else {
                0.5
            };
            (around(), v)
        }
    }
}

/// The surface of `m` at object-space point `local` with object-space
/// normal `n_obj`. `tex` is `m.texture`'s picture: when there is one, its
/// colour replaces the material's (alpha ignored); without it (no texture,
/// or its file missing or unreadable) the colour is the material's own,
/// patterned. Then its layers.
pub fn surface_at(m: &Material, local: Vec3, n_obj: Vec3, tex: Option<&Picture>) -> Surface {
    let colour = match (&m.texture, tex) {
        (Some(t), Some(pic)) => {
            let (u, mut v) = texture_uv(t, local, n_obj);
            if t.mapping == Mapping::Sphere {
                // The poles take the top and bottom rows, not a blend with
                // the other edge wrapped round.
                let half = 0.5 / pic.h as f32;
                v = v.clamp(half, 1.0 - half);
            }
            pic.texel_tiled(u, v)
        }
        _ => surface_colour(m, local),
    };
    let s = Surface::plain(m, colour);
    if m.layers.is_empty() {
        return s;
    }
    s.layered(m, local)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(mapping: Mapping, scale: f32) -> Texture {
        Texture {
            asset: String::new(),
            mapping,
            scale,
            name: String::new(),
        }
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    #[track_caller]
    fn check(t: &Texture, p: [f32; 3], n: [f32; 3], want: (f32, f32)) {
        let got = texture_uv(t, Vec3::from(p), Vec3::from(n));
        assert!(
            close(got, want),
            "{:?} at {p:?} {n:?}: {got:?}, want {want:?}",
            t.mapping
        );
    }

    #[test]
    fn flat_box_cylinder_sphere_mapping_uv() {
        let z = [0.0, 0.0, 1.0];
        // Flat: the XY plane, (−1, 1) the top left; tiled.
        let flat = tex(Mapping::Flat, 1.0);
        check(&flat, [0.0, 0.0, 0.3], z, (0.5, 0.5));
        check(&flat, [-1.0, 1.0, 0.0], [1.0, 0.0, 0.0], (0.0, 0.0));
        check(&flat, [0.5, -0.5, 0.0], z, (0.75, 0.75));
        check(&flat, [3.0, 0.0, 0.0], z, (0.0, 0.5));
        check(&flat, [-0.5, 2.5, 0.0], z, (0.25, 0.25));
        check(&tex(Mapping::Flat, 2.0), [1.0, 0.0, 0.0], z, (0.75, 0.5));

        // Box: the face of the largest |n|, in its own plane.
        let bx = tex(Mapping::Box, 1.0);
        check(&bx, [0.5, -0.5, 1.0], z, (0.75, 0.75));
        check(&bx, [0.5, -0.5, -1.0], [0.0, 0.0, -1.0], (0.25, 0.75));
        check(&bx, [1.0, 0.5, -0.5], [1.0, 0.0, 0.0], (0.75, 0.25));
        check(&bx, [-1.0, 0.5, -0.5], [-1.0, 0.0, 0.0], (0.25, 0.25));
        check(&bx, [0.5, 1.0, 0.5], [0.0, 1.0, 0.0], (0.75, 0.75));
        check(&bx, [0.5, 1.0, 0.5], [0.2, 0.9, -0.1], (0.75, 0.75));
        // Any length of normal: only its direction counts.
        check(&bx, [1.0, 0.5, -0.5], [7.0, 0.5, 0.0], (0.75, 0.25));

        // Cylinder: round the y axis from −z, down y; tiled down.
        let cyl = tex(Mapping::Cylinder, 1.0);
        check(&cyl, [0.0, 0.0, 1.0], z, (0.5, 0.5));
        check(&cyl, [1.0, 0.5, 0.0], z, (0.75, 0.25));
        check(&cyl, [-1.0, -0.5, 0.0], z, (0.25, 0.75));
        check(&cyl, [0.0, 0.0, -1.0], z, (0.0, 0.5));
        check(
            &tex(Mapping::Cylinder, 2.0),
            [1.0, 1.0, 0.0],
            z,
            (0.75, 0.25),
        );

        // Sphere: the same way round, pole to pole; scale doesn't matter.
        for s in [1.0, 3.0] {
            let sph = tex(Mapping::Sphere, s);
            check(&sph, [0.0, 2.0, 0.0], z, (0.5, 0.0));
            check(&sph, [0.0, -1.0, 0.0], z, (0.5, 1.0));
            check(&sph, [1.0, 0.0, 0.0], z, (0.75, 0.5));
            check(&sph, [0.0, 0.0, 0.0], z, (0.5, 0.5));
        }
    }

    #[test]
    fn sphere_poles_take_the_edge_rows() {
        // Red over blue: the top pole is all red, the bottom all blue (not
        // a blend wrapped round from the other edge).
        let pic = Picture {
            w: 1,
            h: 2,
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let m = Material {
            texture: Some(tex(Mapping::Sphere, 1.0)),
            ..Material::default()
        };
        let at = |p: Vec3| surface_at(&m, p, p, Some(&pic)).colour;
        assert_eq!(at(Vec3::Y), [1.0, 0.0, 0.0]);
        assert_eq!(at(Vec3::NEG_Y), [0.0, 0.0, 1.0]);
        let mid = at(Vec3::X);
        assert!((mid[0] - 0.5).abs() < 1e-5 && (mid[2] - 0.5).abs() < 1e-5);
    }

    fn layer(pattern: crate::scene::Pattern, drives: Drive, amount: f32, colour: Rgb) -> Layer {
        Layer {
            pattern,
            drives,
            amount,
            scale: 1.0,
            colour,
        }
    }

    #[test]
    fn layer_colour_lerps_by_pattern() {
        use crate::scene::Pattern::Checker;
        let (red, green, blue) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let mut m = Material {
            colour: red,
            ..Material::default()
        };
        m.layers.push(layer(Checker, Drive::Colour, 1.0, blue));
        let at = |m: &Material, p: [f32; 3]| surface_at(m, Vec3::from(p), Vec3::Z, None);
        // Where the checker is 0 the colour stays; where it's 1 it's the
        // layer's.
        let (low, high) = ([0.5, 0.5, 0.5], [1.5, 0.5, 0.5]);
        assert_eq!(at(&m, low).colour, red);
        assert_eq!(at(&m, high).colour, blue);
        // Only the colour changes.
        let s = at(&m, high);
        assert_eq!((s.gloss, s.mirror, s.clear), (m.gloss, m.mirror, m.clear));
        // Amount scales the mix.
        m.layers[0].amount = 0.25;
        assert_eq!(at(&m, high).colour, [0.75, 0.0, 0.25]);
        // The layer's own scale: the pattern at p / scale.
        m.layers[0] = Layer {
            scale: 2.0,
            ..layer(Checker, Drive::Colour, 1.0, blue)
        };
        assert_eq!(at(&m, high).colour, red, "1.5 / 2 is in the first cell");
        assert_eq!(at(&m, [2.5, 0.5, 0.5]).colour, blue);
        // In order: a second layer over the first.
        m.layers[0].scale = 1.0;
        m.layers.push(layer(Checker, Drive::Colour, 0.5, green));
        assert_eq!(at(&m, high).colour, [0.0, 0.5, 0.5]);
        // Over a picture's colour too.
        let pic = Picture {
            w: 1,
            h: 1,
            rgba: vec![0, 255, 0, 255],
        };
        m.layers.truncate(1);
        m.texture = Some(tex(Mapping::Flat, 1.0));
        let on = |p: [f32; 3]| surface_at(&m, Vec3::from(p), Vec3::Z, Some(&pic)).colour;
        assert_eq!(on(low), green);
        assert_eq!(on(high), blue);
    }

    #[test]
    fn surface_without_a_picture_is_the_pattern_colour() {
        let m = Material {
            pattern: crate::scene::Pattern::Marble,
            colour2: [0.1, 0.2, 0.3],
            texture: Some(tex(Mapping::Flat, 1.0)),
            ..Material::default()
        };
        let p = Vec3::new(0.3, 0.7, -0.2);
        assert_eq!(
            surface_at(&m, p, Vec3::Y, None).colour,
            surface_colour(&m, p)
        );
    }
}
