//! The ray tracer: a prepared scene (`Tracer`), Whitted shading (`shade.rs`),
//! and the progressive multi-core render.

pub mod blob;
pub mod csg;
pub mod noise;
pub mod pattern;
pub mod ray;
pub mod sample;
mod shade;
pub mod shapes;
pub mod sky;
pub mod surface;
pub mod volume;

pub use ray::{Hit, Ray, Span};
pub use shapes::{Prepared, bound, first_hit, intersect};

use crate::geom::{Geom, Picture, geom_of, texture_of};
use crate::scene::material::{Material, Pattern, Rgb, Volume};
use crate::scene::presets::preset;
use crate::scene::{
    Camera, LampShape, ObjectKind, Quality, Scene, Shape, TerrainLook, Transform, band_weights,
};
use glam::{Mat3, Mat4, Vec3};
use rayon::prelude::*;
use sample::hash;
use sky::SkyShade;
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Rays stop bouncing at this depth.
pub const MAX_DEPTH: u32 = 8;

/// One visible body, ready to trace.
struct Obj {
    p: Prepared,
    geom: Geom,
    m: Material,
    /// A terrain's look, which replaces `m`.
    look: Option<TerrainLook>,
    /// The terrain is a symmetric lattice: its bands go by |y|.
    lattice: bool,
    /// A tree's leaves, which replace `m` on its leaf triangles.
    leaves: Option<Material>,
    /// The picture textures its material (or terrain bands) name that
    /// could be read, by asset name. Empty without a texture.
    texs: Vec<(String, Arc<Picture>)>,
    /// The medium filling it (a closed shape whose material, or a
    /// terrain's Flats, has a volume): it has no surface then.
    vol: Option<Volume>,
    /// Part of a solid ([`csg::Solid`]): traced only through it.
    member: bool,
}

impl csg::Leaves for [Obj] {
    fn leaf(&self, i: usize) -> (&Prepared, &Geom) {
        (&self[i].p, &self[i].geom)
    }
}

impl Obj {
    /// The material at `hit` (world normal, object-space point): the
    /// object's own, a tree's leaves on a leaf triangle, or a terrain's
    /// band for the hit's height and slope. A terrain's sides and bottom
    /// are cliffs.
    fn material(&self, hit: &Hit) -> Cow<'_, Material> {
        if let Some(leaves) = &self.leaves
            && hit.tag == crate::geom::tree::LEAF
        {
            return Cow::Borrowed(leaves);
        }
        let Some(look) = &self.look else {
            return Cow::Borrowed(&self.m);
        };
        // Back to object space: the top faces +y there, the sides level
        // and the bottom -y. (A top this steep is a cliff anyway.)
        let up = (Mat3::from_mat4(self.p.m).transpose() * hit.n).normalize_or_zero();
        // A lattice's lower half faces -y: its height and slope mirror.
        let (up_y, n_y, h) = if self.lattice {
            (up.y.abs(), hit.n.y.abs(), hit.local.y.abs())
        } else {
            (up.y, hit.n.y, hit.local.y)
        };
        if up_y <= 1e-4 {
            return Cow::Borrowed(&look.cliffs);
        }
        let slope = n_y.clamp(-1.0, 1.0).acos().to_degrees();
        match band_weights(h, slope, look) {
            (0.0, 0.0) => Cow::Borrowed(&look.flats),
            (1.0, _) => Cow::Borrowed(&look.cliffs),
            (_, 1.0) => Cow::Borrowed(&look.peaks),
            _ => Cow::Owned(look.material_at(h, slope)),
        }
    }

    /// Material `m` at `hit`: a picture's own colour, or the material's
    /// (its texture, else its colour with its pattern); then its layers.
    fn surface(&self, m: &Material, hit: &Hit) -> surface::Surface {
        match &self.geom {
            Geom::Picture(pg) => {
                let t = pg.texel_at(hit.local);
                surface::Surface::plain(m, [t[0], t[1], t[2]]).layered(m, hit.local)
            }
            _ => {
                let Some(t) = &m.texture else {
                    return surface::surface_at(m, hit.local, hit.n, None);
                };
                let pic = self.texs.iter().find(|(n, _)| *n == t.asset);
                surface::surface_at(m, hit.local, self.normal_in(hit), pic.map(|p| &*p.1))
            }
        }
    }

    /// `hit`'s normal in object space (not unit): the world one back
    /// through the object's turn and size. An endless plane or slab
    /// ignores those, so its world normal is its own.
    fn normal_in(&self, hit: &Hit) -> Vec3 {
        match self.geom {
            Geom::Prim(Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane) => hit.n,
            _ => Mat3::from_mat4(self.p.m).transpose() * hit.n,
        }
    }
}

/// The readable pictures that `m`'s texture, a terrain's bands and a
/// tree's leaves name.
fn textures_for(
    m: &Material,
    look: Option<&TerrainLook>,
    leaves: Option<&Material>,
) -> Vec<(String, Arc<Picture>)> {
    let bands = look.map(|l| [&l.flats, &l.cliffs, &l.peaks]);
    let mut out: Vec<(String, Arc<Picture>)> = Vec::new();
    let all = std::iter::once(m)
        .chain(bands.into_iter().flatten())
        .chain(leaves);
    for m in all {
        if let Some(t) = &m.texture
            && !out.iter().any(|(n, _)| *n == t.asset)
            && let Some(pic) = texture_of(&t.asset)
        {
            out.push((t.asset.clone(), pic));
        }
    }
    out
}

/// How a lamp's light leaves it.
#[derive(Clone, Copy)]
enum Beam {
    Point,
    /// A round (or, `square`, a square) cone: full light within `inner`
    /// radians of the axis, none past `outer`.
    Cone {
        inner: f32,
        outer: f32,
        square: bool,
    },
    /// A rectangle spanned by `ex` and `ez` (world, full width and
    /// height) round the lamp's position.
    Area {
        ex: Vec3,
        ez: Vec3,
    },
}

/// A light: colour already scaled by strength.
struct Lamp {
    pos: Vec3,
    colour: Rgb,
    range: f32,
    beam: Beam,
    /// The light's own x, y and z axes in the world, unit length; it
    /// shines along −y.
    axes: Mat3,
    /// Radius of the sphere sampled for soft shadows (0: a point).
    soft: f32,
    /// The gel's pattern and scale.
    gel: Option<(Pattern, f32)>,
}

impl Lamp {
    fn new(l: &crate::scene::Lamp, world: Mat4, soft_shadows: bool) -> Lamp {
        let axis = |v: glam::Vec4, or: Vec3| v.truncate().normalize_or(or);
        let axes = Mat3::from_cols(
            axis(world.x_axis, Vec3::X),
            axis(world.y_axis, Vec3::Y),
            axis(world.z_axis, Vec3::Z),
        );
        let cone = |cone: f32, softness: f32, square: bool| {
            let outer = (cone.clamp(5.0, 170.0) * 0.5).to_radians();
            Beam::Cone {
                inner: outer * (1.0 - softness.clamp(0.0, 1.0)),
                outer,
                square,
            }
        };
        let beam = match l.shape {
            LampShape::Point => Beam::Point,
            LampShape::Spot { cone: c, softness } => cone(c, softness, false),
            LampShape::Square { cone: c, softness } => cone(c, softness, true),
            LampShape::Area { width, height } => Beam::Area {
                ex: world.x_axis.truncate() * width.max(0.0),
                ez: world.z_axis.truncate() * height.max(0.0),
            },
        };
        let soft = match beam {
            Beam::Area { .. } => 0.0,
            _ if soft_shadows => l.shadow_softness.clamp(0.0, 1.0) * 0.5,
            _ => 0.0,
        };
        let gel = match (&l.gel, beam) {
            (_, Beam::Point) | (None, _) => None,
            (Some(g), _) => Some((g.pattern, g.scale.max(1e-3))),
        };
        Lamp {
            pos: world.w_axis.truncate(),
            colour: l.colour.map(|c| c * l.strength),
            range: l.range.max(1e-3),
            beam,
            axes,
            soft,
            gel,
        }
    }

    /// The share of the light leaving toward world direction `d` (unit,
    /// from the light): the cone's fade times the gel; 0 for none.
    fn beam_toward(&self, d: Vec3) -> f32 {
        if let Beam::Point = self.beam {
            return 1.0;
        }
        let local = self.axes.transpose() * d;
        let down = -local.y;
        let fade = match self.beam {
            Beam::Point => 1.0,
            Beam::Cone {
                inner,
                outer,
                square,
            } => {
                if down <= 0.0 {
                    return 0.0;
                }
                let angle = if square {
                    local.x.abs().max(local.z.abs()).atan2(down)
                } else {
                    down.clamp(-1.0, 1.0).acos()
                };
                if angle >= outer {
                    return 0.0;
                }
                if angle <= inner {
                    1.0
                } else {
                    let t = (angle - inner) / (outer - inner);
                    1.0 - t * t * (3.0 - 2.0 * t)
                }
            }
            Beam::Area { .. } => {
                if down <= 0.0 {
                    return 0.0;
                }
                1.0
            }
        };
        let pass = match self.gel {
            None => 1.0,
            // White to black (R52): the pattern in light and shade, in
            // the lamp's colour. On the plane y = −1.
            Some((pattern, scale)) => {
                let q = Vec3::new(local.x / down, -1.0, local.z / down) / scale;
                1.0 - pattern::pattern_mix(pattern, q)
            }
        };
        fade * pass
    }
}

/// Where a ray's samples come from: its pixel, the pixel's sample, and
/// the soft-light grid side for the render's quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ctx {
    pub px: u32,
    pub py: u32,
    pub s: u32,
    /// Lights are sampled over a `grid`×`grid` grid.
    pub grid: u32,
}

impl Ctx {
    /// Sample `s` of pixel (`px`, `py`) in a render of `samples` per
    /// pixel: Draft (1) has a 2×2 light grid, Good (4) 3×3, Best (16) 4×4.
    pub fn new(px: u32, py: u32, s: u32, samples: u32) -> Ctx {
        let grid = match samples {
            0..=1 => 2,
            2..=4 => 3,
            _ => 4,
        };
        Ctx { px, py, s, grid }
    }
}

/// The render effects that are on, ready to trace. `None` (or false)
/// draws no samples, so a render with every effect off is unchanged.
#[derive(Clone, Copy, Default)]
struct Fx {
    /// Half the sun's angular size, radians (soft shadows).
    sun_half: Option<f32>,
    /// Mirrors with a blur jitter their rays.
    blurred: bool,
    /// Lens radius and focus distance (depth blur).
    lens: Option<(f32, f32)>,
    /// Sky light amount.
    sky_light: Option<f32>,
}

impl Fx {
    fn new(e: &crate::scene::Effects) -> Fx {
        Fx {
            sun_half: (e.soft_shadows && e.sun_size > 0.0)
                .then(|| (e.sun_size.clamp(0.0, 90.0) * 0.5).to_radians()),
            blurred: e.blurred_reflections,
            lens: (e.depth_blur && e.aperture > 0.0)
                .then(|| (e.aperture.clamp(0.0, 1.0) * 0.1, e.focus.max(1e-3))),
            sky_light: e.sky_light.then(|| e.sky_light_amount.clamp(0.0, 1.0)),
        }
    }
}

/// A scene prepared for tracing at one picture size.
pub struct Tracer {
    objs: Vec<Obj>,
    /// The groups with booleans, each traced as one solid of its members
    /// (which are in `objs`, marked).
    solids: Vec<csg::Solid>,
    /// Indices into `objs` of the Ground and Water half-spaces.
    planes: Vec<usize>,
    /// Indices into `objs` of the volume objects.
    vols: Vec<usize>,
    /// The sky's 3D clouds, while they're on.
    deck: Option<volume::Deck>,
    lamps: Vec<Lamp>,
    sky: SkyShade,
    sun_on: bool,
    /// The moon's direction and light, while it gives any.
    moon: Option<(Vec3, Rgb)>,
    fx: Fx,
    cam: Vec3,
    right: Vec3,
    up: Vec3,
    fwd: Vec3,
    w: f32,
    h: f32,
}

impl Tracer {
    /// Prepares `scene` for a `size` picture. Hidden objects (or ones in a
    /// hidden group) are skipped; each is placed by its world matrix.
    pub fn new(scene: &Scene, size: (u32, u32)) -> Tracer {
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let mut objs = Vec::new();
        let mut lamps = Vec::new();
        let lay = scene.layout();
        let plan = csg::Plan::new(scene);
        // Each object's index in `objs`, for the solids.
        let mut obj_at = vec![None; scene.objects.len()];
        for (i, o) in scene.objects.iter().enumerate() {
            if !lay.shown[i] {
                continue;
            }
            let world = lay.world[i];
            match &o.kind {
                ObjectKind::Light(l) => lamps.push(Lamp::new(l, world, scene.effects.soft_shadows)),
                // A logo, picture or terrain whose asset is missing is left out.
                kind => {
                    if let Some(geom) = geom_of(kind) {
                        let look = match kind {
                            ObjectKind::Terrain(t) => Some(t.look.clone()),
                            _ => None,
                        };
                        let leaves = match kind {
                            ObjectKind::Tree(t) => Some(t.leaves.clone()),
                            _ => None,
                        };
                        // A terrain's own material isn't used: its Flats is.
                        let vol = kind
                            .uses_volume()
                            .then(|| look.as_ref().map_or(&o.material, |l| &l.flats))
                            .and_then(|m| m.volume.clone());
                        // A cloud plane is only its cloud: without a
                        // volume there's nothing.
                        if vol.is_none() && matches!(kind, ObjectKind::Shape(Shape::CloudPlane)) {
                            continue;
                        }
                        obj_at[i] = Some(objs.len());
                        objs.push(Obj {
                            p: Prepared::new(o.id, &geom, world),
                            geom,
                            texs: textures_for(&o.material, look.as_ref(), leaves.as_ref()),
                            m: o.material.clone(),
                            look,
                            lattice: matches!(kind, ObjectKind::Terrain(t) if t.symmetric),
                            leaves,
                            vol,
                            member: plan.member(i),
                        });
                    }
                }
            }
        }
        // Blobs fuse: a set traces as one body, the first blob's (its
        // material, its part in a solid).
        for set in blob::sets(scene, &lay, |i| lay.shown[i]) {
            let first = set.members[0];
            let o = &scene.objects[first];
            let geom = Geom::Blobs(set.blobs);
            obj_at[first] = Some(objs.len());
            objs.push(Obj {
                p: Prepared::new(o.id, &geom, set.world),
                geom,
                texs: textures_for(&o.material, None, None),
                m: o.material.clone(),
                look: None,
                lattice: false,
                leaves: None,
                vol: o.material.volume.clone(),
                member: plan.member(first),
            });
        }
        let mut solids = Vec::new();
        if !plan.is_empty() {
            for g in plan.tops() {
                let leaf = |i: usize| obj_at[i];
                if let Some(mut s) = csg::Solid::build(&plan, scene, g, &leaf, objs.as_slice()) {
                    s.filled = objs[s.first].vol.is_some();
                    solids.push(s);
                }
            }
        }
        let planes = (0..objs.len())
            .filter(|&i| matches!(objs[i].geom, Geom::Prim(Shape::Ground | Shape::Water)))
            .collect();
        let vols = (0..objs.len())
            .filter(|&i| objs[i].vol.is_some() && !objs[i].member)
            .collect();
        let sky = SkyShade::new(&scene.sky);
        let sun_on = sky.sun_light().iter().any(|c| *c > 0.0);
        let moon = sky
            .moon_light()
            .iter()
            .any(|c| *c > 0.0)
            .then(|| (sky.moon_dir(), sky.moon_light()));
        let (right, up, fwd) = scene.camera.ray_basis(w / h);
        Tracer {
            objs,
            solids,
            planes,
            vols,
            deck: volume::Deck::new(&scene.sky),
            lamps,
            sky,
            sun_on,
            moon,
            fx: Fx::new(&scene.effects),
            cam: scene.camera.pos,
            right,
            up,
            fwd,
            w,
            h,
        }
    }

    #[cfg(test)]
    pub(crate) fn nearest_hit(&self, ray: &Ray) -> Option<(u64, f32)> {
        self.nearest(ray).map(|(i, h, _)| (self.objs[i].p.id, h.t))
    }

    /// The nearest hit's object id, the hit, and whether the ray was inside.
    #[cfg(test)]
    pub(crate) fn nearest_detail(&self, ray: &Ray) -> Option<(u64, Hit, bool)> {
        self.nearest(ray)
            .map(|(i, h, inside)| (self.objs[i].p.id, h, inside))
    }

    /// The surface colour where `ray` first hits, unlit.
    #[cfg(test)]
    pub(crate) fn hit_colour(&self, ray: &Ray) -> Option<Rgb> {
        let (i, h, _) = self.nearest(ray)?;
        let o = &self.objs[i];
        Some(o.surface(&o.material(&h), &h).colour)
    }

    /// The camera ray through picture point (`fx`, `fy`), in pixels from the top left.
    pub fn camera_ray(&self, fx: f32, fy: f32) -> Ray {
        let u = 2.0 * fx / self.w - 1.0;
        let v = 1.0 - 2.0 * fy / self.h;
        Ray {
            o: self.cam,
            d: (self.fwd + self.right * u + self.up * v).normalize_or(self.fwd),
        }
    }

    /// `ray` from a point on the lens instead (depth blur, sample `ctx`),
    /// aimed at where it meets the plane `focus` in front of the camera.
    fn through_lens(&self, ray: Ray, ctx: Ctx) -> Ray {
        let Some((radius, focus)) = self.fx.lens else {
            return ray;
        };
        let (u, v) = sample::rand2(ctx.px, ctx.py, ctx.s, 0, sample::LENS);
        let o = sample::disc(u, v) * radius;
        let along = ray.d.dot(self.fwd).max(1e-3);
        let aim = ray.o + ray.d * (focus / along);
        let from = ray.o + self.right.normalize_or_zero() * o.x + self.up.normalize_or_zero() * o.y;
        Ray {
            o: from,
            d: (aim - from).normalize_or(ray.d),
        }
    }

    /// Linear colour of pixel (x, y): one centred sample, or `samples` jittered
    /// over a √n×√n grid seeded from (x, y, sample).
    pub fn pixel(&self, x: u32, y: u32, samples: u32) -> Rgb {
        let n = (samples.max(1) as f32).sqrt().round().max(1.0) as u32;
        if n == 1 {
            let ctx = Ctx::new(x, y, 0, samples);
            let ray = self.through_lens(self.camera_ray(x as f32 + 0.5, y as f32 + 0.5), ctx);
            return self.shade_with(&ray, ctx);
        }
        let mut sum = [0.0f32; 3];
        for j in 0..n {
            for i in 0..n {
                let (jx, jy) = jitter(x, y, j * n + i);
                let fx = x as f32 + (i as f32 + jx) / n as f32;
                let fy = y as f32 + (j as f32 + jy) / n as f32;
                let ctx = Ctx::new(x, y, j * n + i, samples);
                let ray = self.through_lens(self.camera_ray(fx, fy), ctx);
                let c = self.shade_with(&ray, ctx);
                for k in 0..3 {
                    sum[k] += c[k];
                }
            }
        }
        let k = 1.0 / (n * n) as f32;
        sum.map(|c| c * k)
    }
}

/// Two numbers in 0..1 for sample `s` of pixel (x, y).
fn jitter(x: u32, y: u32, s: u32) -> (f32, f32) {
    let a = hash(x ^ hash(y.wrapping_add(0x9e37_79b9) ^ hash(s.wrapping_add(0x85eb_ca6b))));
    let b = hash(a ^ 0x68e3_1da4);
    let f = |v: u32| (v >> 8) as f32 / (1u32 << 24) as f32;
    (f(a), f(b))
}

fn to_srgb(c: f32) -> u8 {
    let c = if c.is_nan() { 0.0 } else { c.clamp(0.0, 1.0) };
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// A picture in progress: sRGB RGBA, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// 1-based pass that produced this frame.
    pub pass: u32,
    pub passes: u32,
    /// Share of the whole render's work done when this frame went out
    /// (by samples traced); 1.0 only on the last frame.
    pub progress: f32,
    pub done: bool,
}

const TILE: u32 = 32;
/// During the final pass, frames go out about this often.
const FRAME_EVERY: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
struct Tile {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Traces `tiles` in parallel, each pixel block `block`×`block` filled from one
/// pixel's colour. `None` if `stop` was set (looked at every row of blocks,
/// so a slow tile doesn't hold up a stop).
fn run_tiles(
    t: &Tracer,
    tiles: &[Tile],
    block: u32,
    samples: u32,
    size: (u32, u32),
    stop: &AtomicBool,
) -> Option<Vec<Vec<u8>>> {
    tiles
        .par_iter()
        .map(|tile| {
            let mut out = vec![255u8; (tile.w * tile.h * 4) as usize];
            for by in (tile.y..tile.y + tile.h).step_by(block as usize) {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                for bx in (tile.x..tile.x + tile.w).step_by(block as usize) {
                    let sx = (bx + block / 2).min(size.0 - 1);
                    let sy = (by + block / 2).min(size.1 - 1);
                    let c = t.pixel(sx, sy, samples).map(to_srgb);
                    for y in by..(by + block).min(tile.y + tile.h) {
                        for x in bx..(bx + block).min(tile.x + tile.w) {
                            let i = (((y - tile.y) * tile.w + (x - tile.x)) * 4) as usize;
                            out[i..i + 3].copy_from_slice(&c);
                        }
                    }
                }
            }
            Some(out)
        })
        .collect()
}

fn blit(frame: &mut Frame, tiles: &[Tile], data: &[Vec<u8>]) {
    for (tile, d) in tiles.iter().zip(data) {
        let row = (tile.w * 4) as usize;
        for y in 0..tile.h {
            let dst = (((tile.y + y) * frame.w + tile.x) * 4) as usize;
            let src = (y * tile.w * 4) as usize;
            frame.rgba[dst..dst + row].copy_from_slice(&d[src..src + row]);
        }
    }
}

/// Renders progressively: ⅛, ¼ and ½ resolution blocks, then full resolution at
/// one sample, then (Good/Best) a final pass at the quality's samples, sent in
/// bands of tile rows about every 250 ms. `on_frame` runs on this thread after
/// each step; the last frame has `done`. Returns `None` if `stop` is set.
pub fn render(
    scene: &Scene,
    size: (u32, u32),
    quality: Quality,
    stop: &AtomicBool,
    on_frame: impl FnMut(&Frame),
) -> Option<Frame> {
    render_every(scene, size, quality, stop, FRAME_EVERY, on_frame)
}

/// [`render`], with final-pass frames at most every `every` (tests pass
/// zero: a frame per band, however fast the machine).
pub(crate) fn render_every(
    scene: &Scene,
    size: (u32, u32),
    quality: Quality,
    stop: &AtomicBool,
    every: Duration,
    mut on_frame: impl FnMut(&Frame),
) -> Option<Frame> {
    let (w, h) = (size.0.max(1), size.1.max(1));
    let size = (w, h);
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let tracer = Tracer::new(scene, size);
    let samples = quality.samples();
    let passes = if samples > 1 { 5 } else { 4 };
    let mut frame = Frame {
        w,
        h,
        rgba: vec![255; (w * h * 4) as usize],
        pass: 0,
        passes,
        progress: 0.0,
        done: false,
    };
    // Work by samples per pixel: a pass of `b`×`b` blocks costs 1/b², the
    // final pass `samples`.
    let blocks = [8u32, 4, 2, 1];
    let total = blocks.iter().map(|b| 1.0 / (b * b) as f32).sum::<f32>()
        + if samples > 1 { samples as f32 } else { 0.0 };
    let mut work = 0.0;
    let mut tiles = Vec::new();
    for y in (0..h).step_by(TILE as usize) {
        for x in (0..w).step_by(TILE as usize) {
            tiles.push(Tile {
                x,
                y,
                w: TILE.min(w - x),
                h: TILE.min(h - y),
            });
        }
    }
    for (pass, block) in (1..).zip(blocks) {
        let data = run_tiles(&tracer, &tiles, block, 1, size, stop)?;
        blit(&mut frame, &tiles, &data);
        work += 1.0 / (block * block) as f32;
        frame.pass = pass;
        frame.done = pass == passes;
        frame.progress = if frame.done { 1.0 } else { work / total };
        on_frame(&frame);
    }
    if samples > 1 {
        // Bands of whole tile rows, big enough to keep every thread busy.
        let per_row = w.div_ceil(TILE) as usize;
        let rows_per_band = (8 * rayon::current_num_threads()).div_ceil(per_row).max(1);
        let bands: Vec<&[Tile]> = tiles.chunks(per_row * rows_per_band).collect();
        let mut last = Instant::now();
        frame.pass = passes;
        for (i, band) in bands.iter().enumerate() {
            let data = run_tiles(&tracer, band, 1, samples, size, stop)?;
            blit(&mut frame, band, &data);
            let px: u32 = band.iter().map(|t| t.w * t.h).sum();
            work += samples as f32 * px as f32 / (w * h) as f32;
            let end = i + 1 == bands.len();
            if end || last.elapsed() >= every {
                frame.done = end;
                frame.progress = if end { 1.0 } else { (work / total).min(0.999) };
                on_frame(&frame);
                last = Instant::now();
            }
        }
    }
    Some(frame)
}

/// A preview of `m`: a ball on a small checker floor under the default sky,
/// as an opaque `side`×`side` sRGB RGBA image.
pub fn material_ball(m: &Material, side: u32) -> Vec<u8> {
    let side = side.max(1);
    let mut s = crate::scene::new_scene();
    s.objects.clear();
    s.camera = Camera::look_at(Vec3::new(0.0, 2.1, 4.4), Vec3::new(0.0, 0.8, 0.0), 40.0);
    // Sun from the front left, so the ball's face is lit.
    s.sky.sun_azimuth = -40.0;
    s.sky.sun_elevation = 40.0;
    let mut floor = preset("Checker").expect("Checker preset");
    floor.colour = crate::scene::material::srgb_hex(0x3c3c40);
    floor.colour2 = crate::scene::material::srgb_hex(0xe4e4e0);
    floor.pattern_scale = 0.25;
    s.add(
        ObjectKind::Shape(Shape::Square),
        Transform {
            size: Vec3::new(2.6, 1.0, 2.6),
            ..Transform::default()
        },
        floor,
    );
    s.add(
        ObjectKind::Shape(Shape::Sphere),
        Transform {
            pos: Vec3::new(0.0, 1.0, 0.0),
            ..Transform::default()
        },
        m.clone(),
    );
    let t = Tracer::new(&s, (side, side));
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let c = t.pixel(x, y, 4);
            out.extend(c.map(to_srgb));
            out.push(255);
        }
    }
    out
}

/// The standard test picture: the new scene plus glass, gold, marble, a torus
/// and water, under haze and clouds.
pub fn reference_scene() -> Scene {
    let mut s = crate::scene::new_scene();
    s.name = "Reference".to_string();
    let p = |name: &str| preset(name).expect("built-in preset");
    let at = |pos: Vec3, turn: Vec3, size: Vec3| Transform { pos, turn, size };
    s.add(
        ObjectKind::Shape(Shape::Sphere),
        at(Vec3::new(-2.3, 0.8, 1.0), Vec3::ZERO, Vec3::splat(0.8)),
        p("Glass"),
    );
    s.add(
        ObjectKind::Shape(Shape::Cube),
        at(
            Vec3::new(2.4, 0.7, 0.4),
            Vec3::new(0.0, 30.0, 0.0),
            Vec3::splat(0.7),
        ),
        p("Gold"),
    );
    s.add(
        ObjectKind::Shape(Shape::Cylinder),
        at(
            Vec3::new(-1.5, 1.0, -2.2),
            Vec3::ZERO,
            Vec3::new(0.6, 1.0, 0.6),
        ),
        p("Marble"),
    );
    s.add(
        ObjectKind::Shape(Shape::Torus { minor: 0.3 }),
        at(
            Vec3::new(1.9, 1.05, -2.2),
            Vec3::new(90.0, 0.0, 0.0),
            Vec3::splat(0.8),
        ),
        p("Plastic"),
    );
    // Water is an endless plane at y = 0.05 (x and z are ignored by the tracer);
    // z = -6 only puts its handle "beyond" the other objects in the editor.
    s.add(
        ObjectKind::Shape(Shape::Water),
        at(Vec3::new(0.0, 0.05, -6.0), Vec3::ZERO, Vec3::ONE),
        p("Water"),
    );
    // A little lower and tipped up, so the clouds show above the horizon.
    s.camera =
        crate::scene::Camera::look_at(Vec3::new(0.0, 1.6, 7.5), Vec3::new(0.0, 2.0, 0.0), 46.0);
    s.sky.haze = 0.2;
    s.sky.cloud_cover = 0.4;
    s
}

#[cfg(test)]
mod tests;
