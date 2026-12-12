//! The 3D edit view under the UI: sky, meshes, ground grid, selection
//! outline, light dots, gizmos, the camera's frame guide and the render
//! overlay. Shading is a quick stand-in for the tracer's (same sky, sun,
//! lamps and haze; mirror and glass faked), in linear light with sRGB out.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::anyhow;
use glam::{Mat3, Mat4, Vec2, Vec3};
use glow::HasContext;

use crate::editor::gizmo::Handle;
use crate::geom::blob_mesh::blob_mesh;
use crate::geom::terrain_mesh::{slab, terrain_mesh};
use crate::geom::tree;
use crate::geom::{Geom, Picture, geom_key, geom_of, texture_of};
use crate::mesh::{Mesh, mesh_for};
use crate::scene::{
    Combine, Drive, LampShape, Layout, Mapping, Material, Object, ObjectKind, Pattern, Rgb, Scene,
    Shape, TerrainLook,
};
use crate::terrain::{self, Heights};
use crate::trace::blob::{self, Blobs};
use crate::trace::shapes::layer_thickness;
use crate::trace::sky::SkyShade;
use crate::trace::{Frame, csg};
use crate::view::{View, render_rect};

/// Put in front of every shader source.
const HEADER: &str = "#version 300 es\nprecision highp float;\n";

const PREVIEW_VERT: &str = include_str!("shaders/preview.vert");
const PREVIEW_FRAG: &str = include_str!("shaders/preview.frag");
const SKY_FRAG: &str = include_str!("shaders/sky.frag");
const LINE_FRAG: &str = include_str!("shaders/line.frag");

/// Uniforms every program has (from preview.vert).
const VERT_UNIFORMS: [&str; 11] = [
    "mvp",
    "model",
    "normal_mat",
    "cam",
    "outline",
    "flat_outline",
    "centre",
    "uv_per_unit",
    "terrain",
    "heights",
    "lattice",
];
/// From sky.frag's shared part.
const SKY_SHARED: [&str; 11] = [
    "sun_dir",
    "sun_light",
    "sky_top",
    "sky_horizon",
    "haze",
    "haze_colour",
    "sun_glow",
    "moon_dir",
    "moon_phase",
    "star_density",
    "rainbow",
];
const SKY_ONLY: [&str; 4] = ["viewport", "cam_right", "cam_up", "cam_fwd"];
const MESH_ONLY: [&str; 30] = [
    "kind",
    "opacity",
    "albedo",
    "gloss",
    "shine",
    "mirror",
    "clear",
    "metal",
    "ambient",
    "lamps",
    "lamp_pos",
    "lamp_colour",
    "lamp_range",
    "lamp_dir",
    "lamp_side",
    "lamp_cone",
    "fade_r",
    "grid_far",
    "textured",
    "tex",
    "flats",
    "cliffs",
    "peaks",
    "band_gloss",
    "band_shine",
    "cliff_slope",
    "snow_line",
    "mapping",
    "tex_scale",
    "body_tex",
];
const LINE_ONLY: [&str; 4] = ["colour", "textured", "rect", "tex"];

/// The preview's lamp arrays, flat (three floats per vec3).
#[derive(Default)]
struct LampUniforms {
    pos: Vec<f32>,
    /// Colour × strength; a gel's mean (½) tints it.
    colour: Vec<f32>,
    range: Vec<f32>,
    /// The light's −y in the world (where a cone points), unit.
    dir: Vec<f32>,
    /// The light's x in the world (a square cone's side), unit.
    side: Vec<f32>,
    /// (shape, half-angle in radians, softness): shape 0 shines every
    /// way, 1 in a round cone, 2 in a square one. An area light is a
    /// point at its centre shining down its −y half, fading toward the
    /// sides.
    cone: Vec<f32>,
}

/// The first [`MAX_LAMPS`] shown lights as the mesh shader takes them.
fn lamp_uniforms(scene: &Scene, lay: &Layout) -> LampUniforms {
    let mut u = LampUniforms::default();
    for (i, o) in scene.objects.iter().enumerate() {
        let ObjectKind::Light(l) = &o.kind else {
            continue;
        };
        if !lay.shown[i] || u.range.len() >= MAX_LAMPS {
            continue;
        }
        let m = lay.world[i];
        let point = l.shape == LampShape::Point;
        let tint = if l.gel.is_some() && !point { 0.5 } else { 1.0 };
        let half = |cone: f32| (cone.clamp(5.0, 170.0) * 0.5).to_radians();
        let cone = match l.shape {
            LampShape::Point => [0.0; 3],
            LampShape::Spot { cone, softness } => [1.0, half(cone), softness.clamp(0.0, 1.0)],
            LampShape::Square { cone, softness } => [2.0, half(cone), softness.clamp(0.0, 1.0)],
            LampShape::Area { .. } => [1.0, std::f32::consts::FRAC_PI_2, 1.0],
        };
        u.pos.extend(m.w_axis.truncate().to_array());
        u.colour.extend(l.colour.map(|c| c * l.strength * tint));
        u.range.push(l.range.max(1e-3));
        u.dir
            .extend((-m.y_axis.truncate().normalize_or(Vec3::Y)).to_array());
        u.side
            .extend(m.x_axis.truncate().normalize_or(Vec3::X).to_array());
        u.cone.extend(cone);
    }
    u
}

/// A mesh not drawn for this many frames is freed.
const KEEP_FRAMES: u64 = 120;

/// Point lights the preview shades with (the rest are left out).
const MAX_LAMPS: usize = 8;

/// The chrome's three tones, sRGB.
const INK: [f32; 3] = [17.0 / 255.0, 17.0 / 255.0, 17.0 / 255.0];
const GREY: [f32; 3] = [85.0 / 255.0, 85.0 / 255.0, 85.0 / 255.0];
const PAPER: [f32; 3] = [246.0 / 255.0, 246.0 / 255.0, 244.0 / 255.0];

/// Outline of the selection, logical px.
const OUTLINE_PX: f32 = 2.5;
/// Gizmo line width, and when hovered, logical px; the halo adds this.
const GIZMO_W: f32 = 2.0;
const GIZMO_HOVER_W: f32 = 3.5;
const HALO: f32 = 2.0;
/// Light dot radius, logical px.
const DOT_R: f32 = 5.0;

/// (name, vertex source, fragment source, uniforms looked up) per program.
fn sources() -> [(&'static str, String, String, Vec<&'static str>); 4] {
    let vert = format!("{HEADER}{PREVIEW_VERT}");
    let with = |extra: &[&'static str], shared: bool| {
        let mut u = VERT_UNIFORMS.to_vec();
        if shared {
            u.extend(SKY_SHARED);
        }
        u.extend(extra);
        u
    };
    [
        (
            "sky",
            vert.clone(),
            format!("{HEADER}#define SKY_MAIN\n{SKY_FRAG}"),
            with(&SKY_ONLY, true),
        ),
        (
            "mesh",
            vert.clone(),
            format!("{HEADER}{SKY_FRAG}{PREVIEW_FRAG}"),
            with(&MESH_ONLY, true),
        ),
        // Pictures: the same, cut out by their alpha.
        (
            "mesh_cut",
            vert.clone(),
            format!("{HEADER}#define CUTOUT\n{SKY_FRAG}{PREVIEW_FRAG}"),
            with(&MESH_ONLY, true),
        ),
        (
            "line",
            vert,
            format!("{HEADER}{LINE_FRAG}"),
            with(&LINE_ONLY, false),
        ),
    ]
}

/// Which uploaded mesh an object draws with: one per shape variant, the
/// torus one per thickness (to 0.001), one flat square for Square, Ground
/// and Water, texts, logos and pictures by their geometry's key, a tree's
/// bark and leaves by its geometry's key and the part's tag, and terrains
/// one fixed grid per resolution (their heights are a texture).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MeshKey {
    Sphere,
    Cube,
    Cylinder,
    Cone,
    Torus(i32),
    Pyramid,
    Disc,
    Square,
    Geom(u64),
    /// The triangles of geometry `.0` tagged `.1`.
    Part(u64, u8),
    TerrainGrid(u32),
    /// A lattice's half: the grid's top and skirt, no bottom; drawn twice.
    TerrainLattice(u32),
}

/// `None` for lights, groups, terrains (drawn by `grid_key`), trees (drawn
/// in parts, `Preview::ensure_part`) and a kind that can't be keyed.
fn mesh_key(kind: &ObjectKind) -> Option<MeshKey> {
    let s = match kind {
        ObjectKind::Shape(s) => s,
        ObjectKind::Light(_) | ObjectKind::Group | ObjectKind::Terrain(_) | ObjectKind::Tree(_) => {
            return None;
        }
        k => return geom_key(k).map(MeshKey::Geom),
    };
    Some(match s {
        Shape::Sphere => MeshKey::Sphere,
        Shape::Cube => MeshKey::Cube,
        Shape::Cylinder => MeshKey::Cylinder,
        Shape::Cone => MeshKey::Cone,
        Shape::Torus { minor } => MeshKey::Torus((minor * 1000.0).round() as i32),
        Shape::Pyramid => MeshKey::Pyramid,
        Shape::Disc => MeshKey::Disc,
        Shape::Square | Shape::Ground | Shape::Water => MeshKey::Square,
        Shape::Slab | Shape::CloudPlane => MeshKey::Cube,
        // Drawn by its fused set (`blob_draws`).
        Shape::Blob { .. } => return None,
    })
}

/// The grid mesh a terrain with heights `h` draws with.
fn grid_key(h: &Heights, lattice: bool) -> MeshKey {
    grid_key_res(h.res.max(2), lattice)
}

fn grid_key_res(res: u32, lattice: bool) -> MeshKey {
    if lattice {
        MeshKey::TerrainLattice(res)
    } else {
        MeshKey::TerrainGrid(res)
    }
}

/// A terrain's fixed slab for any heights of side `res`: the slab of a
/// grid at height 1, so y is 1 where the height applies (top and skirt
/// top) and 0 on the base. The top's normals are zero: the vertex shader
/// takes its height and normal from the heights texture.
fn grid_mesh(res: u32, lattice: bool) -> Mesh {
    let res = res.max(2);
    let flat = Heights::flat(res, 1.0);
    let mut m = if lattice {
        slab(&flat, false)
    } else {
        terrain_mesh(&flat)
    };
    m.normal[..res as usize * res as usize].fill(Vec3::ZERO);
    m
}

/// Whether `h` has its res × res heights, at least 2 a side.
fn heights_fit(h: &Heights) -> bool {
    h.res >= 2 && h.h.len() == h.res as usize * h.res as usize
}

/// A picture's quad: `half` its half-size, facing +z, with the tracer's
/// texture coordinates (u across, v down).
pub(crate) fn picture_quad(half: Vec2) -> Mesh {
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    Mesh {
        pos: corners
            .iter()
            .map(|&(x, y)| Vec3::new(x * half.x, y * half.y, 0.0))
            .collect(),
        normal: vec![Vec3::Z; 4],
        tri: vec![[0, 1, 2], [0, 2, 3]],
        uv: corners
            .iter()
            .map(|&(x, y)| [(x + 1.0) * 0.5, (1.0 - y) * 0.5])
            .collect(),
        tag: Vec::new(),
    }
}

/// The colour the preview paints a material: the colour, or with a
/// pattern the two colours' mean (a pattern's average mix is 0.5); then
/// tinted by each Color layer's average (half its amount).
fn albedo(m: &Material) -> [f32; 3] {
    let mut c = if m.pattern == Pattern::None {
        m.colour
    } else {
        std::array::from_fn(|i| (m.colour[i] + m.colour2[i]) * 0.5)
    };
    for l in m.layers.iter().filter(|l| l.drives == Drive::Colour) {
        let k = l.amount.clamp(0.0, 1.0) * 0.5;
        c = std::array::from_fn(|i| c[i] + (l.colour[i] - c[i]) * k);
    }
    c
}

/// Lines `pts` as triangles `w` px wide, each segment capped square so
/// joins have no gaps.
fn thick_line(pts: &[(f32, f32)], w: f32, out: &mut Vec<[f32; 3]>) {
    let hw = w / 2.0;
    for s in pts.windows(2) {
        let (a, b) = (s[0], s[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1e-4 {
            continue;
        }
        let (ux, uy) = (dx / len * hw, dy / len * hw);
        let (nx, ny) = (-uy, ux);
        let p = |x: f32, y: f32| [x, y, 0.0];
        let a0 = p(a.0 - ux + nx, a.1 - uy + ny);
        let a1 = p(a.0 - ux - nx, a.1 - uy - ny);
        let b0 = p(b.0 + ux + nx, b.1 + uy + ny);
        let b1 = p(b.0 + ux - nx, b.1 + uy - ny);
        out.extend([a0, a1, b0, b0, a1, b1]);
    }
}

fn disc(c: (f32, f32), r: f32, out: &mut Vec<[f32; 3]>) {
    const N: usize = 20;
    for i in 0..N {
        let a0 = i as f32 / N as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / N as f32 * std::f32::consts::TAU;
        out.extend([
            [c.0, c.1, 0.0],
            [c.0 + r * a0.cos(), c.1 + r * a0.sin(), 0.0],
            [c.0 + r * a1.cos(), c.1 + r * a1.sin(), 0.0],
        ]);
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32, out: &mut Vec<[f32; 3]>) {
    let (x1, y1) = (x + w, y + h);
    out.extend([
        [x, y, 0.0],
        [x1, y, 0.0],
        [x, y1, 0.0],
        [x, y1, 0.0],
        [x1, y, 0.0],
        [x1, y1, 0.0],
    ]);
}

/// A gizmo handle's tone: x ink, y grey, z paper; the middle ones ink.
fn handle_tone(h: Handle) -> [f32; 3] {
    match h {
        Handle::Axis(i) | Handle::Ring(i) | Handle::SizeBox(i) => [INK, GREY, PAPER][i.min(2)],
        Handle::Body | Handle::SizeAll | Handle::Brush => INK,
    }
}

struct Prog {
    program: glow::Program,
    names: Vec<&'static str>,
    loc: HashMap<&'static str, glow::UniformLocation>,
}

impl Prog {
    fn build(
        gl: &glow::Context,
        name: &str,
        vert: &str,
        frag: &str,
        names: Vec<&'static str>,
    ) -> anyhow::Result<Prog> {
        // SAFETY: the context is current on this thread; every object made
        // here is used only with it.
        unsafe {
            let program = gl.create_program().map_err(|e| anyhow!(e))?;
            let mut shaders = Vec::new();
            for (kind, src) in [(glow::VERTEX_SHADER, vert), (glow::FRAGMENT_SHADER, frag)] {
                let s = gl.create_shader(kind).map_err(|e| anyhow!(e))?;
                gl.shader_source(s, src);
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(anyhow!("{name} shader: {}", gl.get_shader_info_log(s)));
                }
                gl.attach_shader(program, s);
                shaders.push(s);
            }
            gl.bind_attrib_location(program, 0, "pos");
            gl.bind_attrib_location(program, 1, "nrm");
            gl.bind_attrib_location(program, 2, "uv");
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(anyhow!("{name} link: {}", gl.get_program_info_log(program)));
            }
            for s in shaders {
                gl.detach_shader(program, s);
                gl.delete_shader(s);
            }
            // Uniforms the compiler dropped as unused have no location.
            let loc = names
                .iter()
                .filter_map(|n| Some((*n, gl.get_uniform_location(program, n)?)))
                .collect();
            Ok(Prog {
                program,
                names,
                loc,
            })
        }
    }

    fn u(&self, n: &'static str) -> Option<&glow::UniformLocation> {
        debug_assert!(self.names.contains(&n), "uniform {n} not in the list");
        self.loc.get(n)
    }

    fn mat4(&self, gl: &glow::Context, n: &'static str, m: &Mat4) {
        // SAFETY: context current; the location belongs to this program,
        // which is in use.
        unsafe { gl.uniform_matrix_4_f32_slice(self.u(n), false, &m.to_cols_array()) }
    }

    fn mat3(&self, gl: &glow::Context, n: &'static str, m: &Mat3) {
        // SAFETY: as `mat4`.
        unsafe { gl.uniform_matrix_3_f32_slice(self.u(n), false, &m.to_cols_array()) }
    }

    fn vec3(&self, gl: &glow::Context, n: &'static str, v: impl Into<Vec3>) {
        let v = v.into();
        // SAFETY: as `mat4`.
        unsafe { gl.uniform_3_f32(self.u(n), v.x, v.y, v.z) }
    }

    fn f32(&self, gl: &glow::Context, n: &'static str, v: f32) {
        // SAFETY: as `mat4`.
        unsafe { gl.uniform_1_f32(self.u(n), v) }
    }

    fn i32(&self, gl: &glow::Context, n: &'static str, v: i32) {
        // SAFETY: as `mat4`.
        unsafe { gl.uniform_1_i32(self.u(n), v) }
    }

    fn vec4(&self, gl: &glow::Context, n: &'static str, v: [f32; 4]) {
        // SAFETY: as `mat4`.
        unsafe { gl.uniform_4_f32(self.u(n), v[0], v[1], v[2], v[3]) }
    }

    fn use_it(&self, gl: &glow::Context) {
        // SAFETY: context current; the program belongs to it.
        unsafe { gl.use_program(Some(self.program)) }
    }
}

struct GpuMesh {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ebo: glow::Buffer,
    count: i32,
    /// A picture's texture (premultiplied sRGB, mipmapped).
    tex: Option<glow::Texture>,
    /// A picture's change in uv per object-space x and y; zero otherwise.
    uv_per_unit: [f32; 2],
    /// The last frame that drew it.
    seen: u64,
}

/// A terrain's heights on the GPU: R32F, `res` a side, sampled texel for
/// texel.
struct HeightTex {
    tex: glow::Texture,
    res: u32,
    /// The last frame that drew it.
    seen: u64,
}

/// A material's picture texture on the GPU: SRGB8_ALPHA8, mipmapped,
/// repeating.
struct BodyTex {
    tex: glow::Texture,
    /// The last frame that drew it.
    seen: u64,
}

/// The render frame on the GPU, with its frame count and size.
struct FrameTex {
    key: u64,
    tex: glow::Texture,
    w: u32,
    h: u32,
}

pub struct Preview {
    sky: Prog,
    /// The mesh program in use, and its twin: one built with pictures'
    /// cut-outs (`discard`), one without. Apple's GPUs skip hidden pixels
    /// only for shaders that can't discard, so all but pictures draw with
    /// the one without (50 trees at scale 2: 16 ms a frame to 9).
    mesh: Prog,
    twin: Prog,
    /// Whether `mesh` is the one with cut-outs.
    cutting: bool,
    line: Prog,
    meshes: HashMap<MeshKey, GpuMesh>,
    /// Kept terrain heights, by the terrain's geometry key.
    heights: HashMap<u64, HeightTex>,
    /// Material picture textures, by asset name.
    textures: HashMap<String, BodyTex>,
    /// Texture assets that couldn't be read or uploaded, and the frame
    /// each failed: not tried again for `KEEP_FRAMES` frames.
    tex_failed: HashMap<String, u64>,
    /// The heights of a stroke under way, uploaded every frame. Kept
    /// between strokes (at most 4 MB), so a stroke's first frame doesn't
    /// make it anew; replaced when the resolution changes.
    live: Option<HeightTex>,
    /// 3D frames drawn, to free meshes that go unused.
    frames: u64,
    /// Meshes, and (by `MeshKey::Geom` of the terrain's geometry key)
    /// terrain heights, that couldn't be made.
    failed: Failed,
    /// Screen-space marks, rebuilt each draw: positions only.
    flat_vao: glow::VertexArray,
    flat_vbo: glow::Buffer,
    frame: Option<FrameTex>,
}

/// Keys whose mesh couldn't be made (a missing or unreadable asset, a
/// failed upload) and the frame each failed: not tried again for
/// `KEEP_FRAMES` frames.
#[derive(Default)]
struct Failed(HashMap<MeshKey, u64>);

impl Failed {
    fn waiting(&self, key: MeshKey, now: u64) -> bool {
        self.0.get(&key).is_some_and(|&at| now - at < KEEP_FRAMES)
    }

    fn add(&mut self, key: MeshKey, now: u64) {
        self.0.insert(key, now);
    }

    /// Forgets failures old enough to try again.
    fn sweep(&mut self, now: u64) {
        self.0.retain(|_, at| now - *at < KEEP_FRAMES);
    }
}

/// Body `o`'s model matrix from its `world` matrix: that; for an endless
/// plane, its top at its world height, out to `reach` around the eye; for
/// a slab (top at its height) or cloud plane (bottom at its height), a
/// box as thick as it is and as wide as a plane.
pub(crate) fn model_of(o: &Object, world: Mat4, eye: Vec3, reach: f32) -> Mat4 {
    let at = |y: f32, half: f32| {
        Mat4::from_translation(Vec3::new(eye.x, y, eye.z))
            * Mat4::from_scale(Vec3::new(reach, half, reach))
    };
    let (y, th) = (world.w_axis.y, layer_thickness(&world));
    match o.kind {
        ObjectKind::Shape(Shape::Ground | Shape::Water) => at(y, 1.0),
        ObjectKind::Shape(Shape::Slab) => at(y - th / 2.0, th / 2.0),
        ObjectKind::Shape(Shape::CloudPlane) => at(y + th / 2.0, th / 2.0),
        _ => world,
    }
}

/// Everything `selected` and everything in each: drawn as selected.
fn selection(scene: &Scene, selected: &[u64]) -> HashSet<u64> {
    let mut v = HashSet::new();
    for id in selected {
        if v.insert(*id) {
            v.extend(scene.descendants(*id));
        }
    }
    v
}

/// A fused set of blobs to draw: its mesh (in its parent's space), placed
/// by its parent, in its first blob's material.
struct BlobDraw {
    blobs: Arc<Blobs>,
    world: Mat4,
    /// The first blob's index in `Scene::objects`.
    first: usize,
    /// Any of its blobs is selected (or in something selected).
    selected: bool,
}

/// The shown blobs' fused sets, as the tracer fuses them.
fn blob_draws(scene: &Scene, lay: &Layout, chosen: &HashSet<u64>) -> Vec<BlobDraw> {
    blob::sets(scene, lay, |i| lay.shown[i])
        .into_iter()
        .map(|set| BlobDraw {
            selected: set
                .members
                .iter()
                .any(|i| chosen.contains(&scene.objects[*i].id)),
            first: set.members[0],
            world: set.world,
            blobs: set.blobs,
        })
        .collect()
}

/// One body to draw this frame.
struct Item<'a> {
    key: MeshKey,
    model: Mat4,
    m: &'a Material,
    /// A terrain's heights texture and look (which replaces `m`).
    terrain: Option<(glow::Texture, &'a TerrainLook)>,
    /// `m`'s picture texture, when it has one that could be uploaded.
    tex: Option<glow::Texture>,
    plane: bool,
    flat: bool,
    selected: bool,
    /// Distance from the eye, for sorting see-through ones.
    dist: f32,
    /// A volume's colour and alpha (see [`volume_look`]).
    vol: Option<(Rgb, f32)>,
}

impl Item<'_> {
    /// Drawn blended, after the solid ones: volumes, and see-through
    /// materials (a terrain only with a volume).
    fn glassy(&self) -> bool {
        self.vol.is_some() || (self.terrain.is_none() && see_through(self.m))
    }
}

impl Preview {
    pub fn new(gl: &glow::Context) -> anyhow::Result<Preview> {
        let [sky, mesh, cut, line] = sources();
        let sky = Prog::build(gl, sky.0, &sky.1, &sky.2, sky.3)?;
        let mesh = Prog::build(gl, mesh.0, &mesh.1, &mesh.2, mesh.3)?;
        let twin = Prog::build(gl, cut.0, &cut.1, &cut.2, cut.3)?;
        let line = Prog::build(gl, line.0, &line.1, &line.2, line.3)?;
        // SAFETY: context current; objects made here are used only with it.
        let (flat_vao, flat_vbo) = unsafe {
            let vao = gl.create_vertex_array().map_err(|e| anyhow!(e))?;
            gl.bind_vertex_array(Some(vao));
            let vbo = gl.create_buffer().map_err(|e| anyhow!(e))?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 12, 0);
            gl.bind_vertex_array(None);
            (vao, vbo)
        };
        // Constant uniforms: the sky and lines draw in screen space.
        for p in [&sky, &line] {
            p.use_it(gl);
            p.mat4(gl, "model", &Mat4::IDENTITY);
            p.mat3(gl, "normal_mat", &Mat3::IDENTITY);
            p.f32(gl, "outline", 0.0);
        }
        // Terrain heights sit on texture unit 1, pictures and the render
        // on 0.
        for p in [&sky, &mesh, &twin, &line] {
            p.use_it(gl);
            p.i32(gl, "heights", 1);
        }
        // (Uniforms go to the program in use.)
        line.i32(gl, "tex", 0);
        for p in [&mesh, &twin] {
            p.use_it(gl);
            p.i32(gl, "tex", 0);
            // Material picture textures on unit 2.
            p.i32(gl, "body_tex", 2);
            p.i32(gl, "mapping", -1);
        }
        sky.use_it(gl);
        sky.mat4(gl, "mvp", &Mat4::IDENTITY);
        Ok(Preview {
            sky,
            mesh,
            twin,
            cutting: false,
            line,
            meshes: HashMap::new(),
            heights: HashMap::new(),
            textures: HashMap::new(),
            tex_failed: HashMap::new(),
            live: None,
            frames: 0,
            failed: Failed::default(),
            flat_vao,
            flat_vbo,
            frame: None,
        })
    }

    /// Draw the 3D view over the whole `win` (logical px, `phys` physical).
    /// `gizmo` comes from `gizmo::handles`; `hovered` is drawn thicker.
    /// `guide` is the render frame guide while looking through the camera.
    /// With `render` (its `RenderState::frames` count and the frame), the
    /// finished (or in-progress) render shows instead. `live` is the
    /// terrain being stroked and its heights so far (`Editor::live_terrain`).
    /// Leaves depth testing and culling off for the UI pass.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        gl: &glow::Context,
        scene: &Scene,
        selected: &[u64],
        view: &View,
        win: (f32, f32),
        phys: (u32, u32),
        gizmo: &[(Handle, Vec<(f32, f32)>)],
        hovered: Option<Handle>,
        guide: Option<(f32, f32, f32, f32)>,
        render: Option<(u64, &Frame)>,
        live: Option<(u64, &Heights)>,
    ) {
        let win = (win.0.max(1.0), win.1.max(1.0));
        // SAFETY: context current.
        unsafe {
            gl.viewport(0, 0, phys.0 as i32, phys.1 as i32);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
        }
        let ortho = Mat4::orthographic_rh_gl(0.0, win.0, win.1, 0.0, -1.0, 1.0);
        if let Some((key, f)) = render {
            self.line.use_it(gl);
            self.line.mat4(gl, "mvp", &ortho);
            self.line.i32(gl, "textured", 0);
            let mut v = Vec::new();
            rect(0.0, 0.0, win.0, win.1, &mut v);
            self.marks(gl, &v, PAPER, 1.0);
            self.render_frame(gl, key, f, win);
            return;
        }

        let shade = SkyShade::new(&scene.sky);
        let eye = view.to_camera().pos;
        let (right, up, fwd) = view.basis(win);
        let vp = view.view_proj(win);

        // Sky.
        self.sky.use_it(gl);
        Self::sky_uniforms(gl, &self.sky, scene, &shade, eye);
        // SAFETY: context current; location from the sky program, in use.
        unsafe {
            gl.uniform_2_f32(
                self.sky.u("viewport"),
                phys.0.max(1) as f32,
                phys.1.max(1) as f32,
            )
        };
        self.sky.vec3(gl, "cam_right", right);
        self.sky.vec3(gl, "cam_up", up);
        self.sky.vec3(gl, "cam_fwd", fwd);
        let mut v = Vec::new();
        rect(-1.0, -1.0, 2.0, 2.0, &mut v);
        self.flat_draw(gl, &v);

        // Meshes.
        self.frames += 1;
        let mut items = Vec::new();
        let reach = (view.dist * 50.0).max(200.0);
        // One pass for every object's place, not a scan per object.
        let lay = scene.layout();
        let chosen = selection(scene, selected);
        let plan = csg::Plan::new(scene);
        for (i, o) in scene.objects.iter().enumerate() {
            if !lay.shown[i] {
                continue;
            }
            let plane = matches!(
                o.kind,
                ObjectKind::Shape(Shape::Ground | Shape::Water | Shape::Slab | Shape::CloudPlane)
            );
            // Cutters and overlaps show see-through, over a volume's look.
            let vol = combine_look(&plan, i).or_else(|| volume_look(&o.kind, &o.material));
            // A cloud plane is only its cloud (as traced).
            if vol.is_none() && matches!(o.kind, ObjectKind::Shape(Shape::CloudPlane)) {
                continue;
            }
            let model = model_of(o, lay.world[i], eye, reach);
            let dist = (model.w_axis.truncate() - eye).length();
            // A tree draws its bark in its material and its leaves in
            // theirs, each part its own mesh.
            if let ObjectKind::Tree(t) = &o.kind {
                for (tag, m) in [(tree::BARK, &o.material), (tree::LEAF, &t.leaves)] {
                    let Some(key) = self.ensure_part(gl, &o.kind, tag) else {
                        continue;
                    };
                    let tex = match &m.texture {
                        Some(t) => self.ensure_texture(gl, &t.asset),
                        None => None,
                    };
                    items.push(Item {
                        key,
                        model,
                        m,
                        terrain: None,
                        tex,
                        plane: false,
                        flat: false,
                        selected: chosen.contains(&o.id),
                        vol,
                        dist,
                    });
                }
                continue;
            }
            // Lights, and logos, pictures and terrains whose asset is
            // missing, have none.
            let (key, terrain) = match &o.kind {
                ObjectKind::Terrain(t) => {
                    let Some((key, tex)) = self.ensure_terrain(gl, o.id, &o.kind, live) else {
                        continue;
                    };
                    (key, Some((tex, &t.look)))
                }
                kind => {
                    let Some(key) = self.ensure(gl, kind) else {
                        continue;
                    };
                    (key, None)
                }
            };
            // Pictures show their own picture; terrains their bands.
            let tex = match (&o.kind, &o.material.texture) {
                (ObjectKind::Picture(_) | ObjectKind::Terrain(_), _) | (_, None) => None,
                (_, Some(t)) => self.ensure_texture(gl, &t.asset),
            };
            items.push(Item {
                key,
                model,
                m: &o.material,
                terrain,
                tex,
                plane,
                flat: matches!(
                    o.kind,
                    ObjectKind::Shape(Shape::Disc | Shape::Square) | ObjectKind::Picture(_)
                ),
                selected: chosen.contains(&o.id),
                vol,
                // See-through planes go under everything else see-through.
                dist: if plane { f32::INFINITY } else { dist },
            });
        }
        // Each fused set of blobs: its mesh once, as its first blob.
        for d in blob_draws(scene, &lay, &chosen) {
            let o = &scene.objects[d.first];
            let blobs = d.blobs;
            // Built here, not through the geometry cache: a drag makes a
            // new mesh every frame, which mustn't push out texts, logos
            // and terrains. The GPU copy is kept by the set's key.
            let Some(key) = self.ensure_with(MeshKey::Geom(blobs.key), || {
                let mesh = blob_mesh(&blobs);
                // Too weak to show: nothing to draw.
                (!mesh.tri.is_empty()).then(|| upload(gl, &mesh, None))
            }) else {
                continue;
            };
            let tex = match &o.material.texture {
                Some(t) => self.ensure_texture(gl, &t.asset),
                None => None,
            };
            let (lo, hi) = blobs.bounds();
            items.push(Item {
                key,
                model: d.world,
                m: &o.material,
                terrain: None,
                tex,
                plane: false,
                flat: false,
                selected: d.selected,
                vol: combine_look(&plan, d.first).or_else(|| volume_look(&o.kind, &o.material)),
                dist: (d.world.transform_point3((lo + hi) * 0.5) - eye).length(),
            });
        }
        // Meshes unused for a while (old texts, torus thicknesses…) go.
        let now = self.frames;
        self.meshes.retain(|_, m| {
            let keep = now - m.seen < KEEP_FRAMES;
            if !keep {
                // SAFETY: the objects belong to this context.
                unsafe {
                    gl.delete_vertex_array(m.vao);
                    gl.delete_buffer(m.vbo);
                    gl.delete_buffer(m.ebo);
                    if let Some(t) = m.tex {
                        gl.delete_texture(t);
                    }
                }
            }
            keep
        });
        self.heights.retain(|_, t| {
            let keep = now - t.seen < KEEP_FRAMES;
            if !keep {
                // SAFETY: the texture belongs to this context.
                unsafe { gl.delete_texture(t.tex) };
            }
            keep
        });
        self.textures.retain(|_, t| {
            let keep = now - t.seen < KEEP_FRAMES;
            if !keep {
                // SAFETY: the texture belongs to this context.
                unsafe { gl.delete_texture(t.tex) };
            }
            keep
        });
        self.failed.sweep(now);
        self.tex_failed.retain(|_, at| now - *at < KEEP_FRAMES);

        let (mut glassy, mut solid): (Vec<_>, Vec<_>) = items.into_iter().partition(Item::glassy);
        glassy.sort_by(|a, b| b.dist.total_cmp(&a.dist));
        // Pictures last, so the program changes once.
        solid.sort_by_key(|it| self.cuts_out(it));

        // Both mesh programs get the frame's uniforms.
        for cut in [true, false] {
            self.cut_outs(gl, cut);
            Self::sky_uniforms(gl, &self.mesh, scene, &shade, eye);
            self.mesh.mat4(gl, "mvp", &vp);
            self.mesh.vec3(gl, "ambient", shade.ambient());
            self.lamps(gl, scene, &lay);
        }
        // World units per logical px at unit depth.
        let per_px = 2.0 * view.half_tan(win) / win.1;
        // SAFETY: context current.
        unsafe {
            gl.clear_depth_f32(1.0);
            gl.depth_mask(true);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LESS);
            gl.disable(glow::BLEND);
        }
        for it in &solid {
            self.cut_outs(gl, self.cuts_out(it));
            self.shape(gl, it, reach, per_px);
        }

        // Grid at y = 0, over the ground (pulled toward the eye a little).
        let grid_far = (view.dist * 6.0).clamp(30.0, 2000.0);
        // SAFETY: context current.
        unsafe {
            gl.enable(glow::BLEND);
            gl.depth_mask(false);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(-1.0, -4.0);
        }
        if let Some(sq) = self
            .ensure(gl, &ObjectKind::Shape(Shape::Square))
            .and_then(|k| self.meshes.get(&k))
        {
            let model = Mat4::from_translation(Vec3::new(eye.x, 0.0, eye.z))
                * Mat4::from_scale(Vec3::new(grid_far, 1.0, grid_far));
            self.mesh.i32(gl, "kind", 2);
            self.mesh.i32(gl, "terrain", 0);
            self.mesh.f32(gl, "grid_far", grid_far);
            self.mesh.mat4(gl, "model", &model);
            self.mesh.mat3(gl, "normal_mat", &Mat3::IDENTITY);
            self.mesh.f32(gl, "outline", 0.0);
            draw_mesh(gl, sq);
        }
        // SAFETY: context current.
        unsafe { gl.disable(glow::POLYGON_OFFSET_FILL) };

        // See-through shapes, far to near, over everything solid.
        for it in &glassy {
            self.cut_outs(gl, self.cuts_out(it));
            if it.selected {
                // The body's depth first (no colour), so the dark outline
                // hull survives only at the rim and doesn't show through
                // the glass; the body then draws at that same depth.
                // SAFETY: context current.
                unsafe {
                    gl.depth_mask(true);
                    gl.color_mask(false, false, false, false);
                }
                self.body(gl, it, reach);
                // SAFETY: context current.
                // (Alpha stays off: the window stays opaque; see
                // `Renderer::clear`.)
                unsafe { gl.color_mask(true, true, true, false) };
                self.outline(gl, it, per_px);
                // SAFETY: context current.
                unsafe {
                    gl.depth_mask(false);
                    gl.depth_func(glow::LEQUAL);
                }
                self.body(gl, it, reach);
                // SAFETY: context current.
                unsafe { gl.depth_func(glow::LESS) };
            } else {
                self.body(gl, it, reach);
            }
        }
        // SAFETY: context current.
        unsafe {
            gl.depth_mask(true);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
        }

        // Screen-space marks.
        self.line.use_it(gl);
        self.line.mat4(gl, "mvp", &ortho);
        self.line.i32(gl, "textured", 0);
        for (i, o) in scene.objects.iter().enumerate() {
            let ObjectKind::Light(l) = &o.kind else {
                continue;
            };
            if !lay.shown[i] {
                continue;
            }
            let pos = lay.world[i].w_axis.truncate();
            let Some(c) = view.to_screen(pos, win) else {
                continue;
            };
            let ring = if chosen.contains(&o.id) { 3.5 } else { 2.0 };
            let mut v = Vec::new();
            disc(c, DOT_R + ring, &mut v);
            self.marks(gl, &v, INK, 1.0);
            v.clear();
            disc(c, DOT_R, &mut v);
            let lin = Vec3::from(l.colour);
            let max = lin.max_element().max(1e-6);
            // The light's hue at full brightness, sRGB.
            let s = (lin / max).to_array().map(|c| c.powf(1.0 / 2.2));
            self.marks(gl, &v, s, 1.0);
        }
        if let Some((x, y, w, h)) = guide {
            // Darken what the camera won't see; a paper line round its frame.
            let mut v = Vec::new();
            rect(0.0, 0.0, win.0, y, &mut v);
            rect(0.0, y + h, win.0, win.1 - y - h, &mut v);
            rect(0.0, y, x, h, &mut v);
            rect(x + w, y, win.0 - x - w, h, &mut v);
            self.marks(gl, &v, INK, 0.35);
            let border = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
            v.clear();
            thick_line(&border, 3.0, &mut v);
            self.marks(gl, &v, INK, 0.6);
            v.clear();
            thick_line(&border, 1.0, &mut v);
            self.marks(gl, &v, PAPER, 1.0);
        }
        for (h, pts) in gizmo {
            let w = if hovered == Some(*h) {
                GIZMO_HOVER_W
            } else {
                GIZMO_W
            };
            let tone = handle_tone(*h);
            let halo = if tone == PAPER { INK } else { PAPER };
            let mut v = Vec::new();
            thick_line(pts, w + HALO, &mut v);
            self.marks(gl, &v, halo, 0.8);
            v.clear();
            thick_line(pts, w, &mut v);
            self.marks(gl, &v, tone, 1.0);
        }
        // SAFETY: context current.
        unsafe {
            gl.front_face(glow::CCW);
            gl.bind_vertex_array(None);
        }
    }

    /// Upload `kind`'s mesh (and a picture's texture) if it isn't yet, and
    /// mark it used this frame. Its key, or `None` for a light, a missing
    /// or unreadable asset or a failed upload (tried again after a while).
    fn ensure(&mut self, gl: &glow::Context, kind: &ObjectKind) -> Option<MeshKey> {
        let key = mesh_key(kind)?;
        self.ensure_with(key, || {
            Some(match geom_of(kind)? {
                Geom::Prim(s) => upload(gl, &mesh_for(&s), None),
                Geom::Mesh(g) => upload(gl, &g.mesh, None),
                Geom::Blobs(b) => upload(gl, &blob_mesh(&b), None),
                Geom::Picture(g) => upload(gl, &picture_quad(g.half), Some(&g.pic)).map(|mut m| {
                    m.uv_per_unit = [0.5 / g.half.x, -0.5 / g.half.y];
                    m
                }),
            })
        })
    }

    /// The part of mesh `kind` (a tree) tagged `tag`, uploaded as its own
    /// mesh if it isn't yet, and marked used this frame; `None` if it has
    /// no such triangles.
    fn ensure_part(&mut self, gl: &glow::Context, kind: &ObjectKind, tag: u8) -> Option<MeshKey> {
        let key = MeshKey::Part(geom_key(kind)?, tag);
        self.ensure_with(key, || match geom_of(kind)? {
            Geom::Mesh(g) => {
                let part = g.mesh.part(tag);
                (!part.tri.is_empty()).then(|| upload(gl, &part, None))
            }
            _ => None,
        })
    }

    /// `key`'s mesh, made by `make` (`None`: nothing to make) if it isn't
    /// uploaded yet and hasn't failed lately, and marked used this frame.
    fn ensure_with(
        &mut self,
        key: MeshKey,
        make: impl FnOnce() -> Option<anyhow::Result<GpuMesh>>,
    ) -> Option<MeshKey> {
        let now = self.frames;
        if let Some(m) = self.meshes.get_mut(&key) {
            m.seen = now;
            return Some(key);
        }
        if self.failed.waiting(key, now) {
            return None;
        }
        let Some(up) = make() else {
            self.failed.add(key, now);
            return None;
        };
        match up {
            Ok(mut m) => {
                m.seen = now;
                self.meshes.insert(key, m);
                Some(key)
            }
            Err(err) => {
                eprintln!("saf3d: preview mesh: {err:#}");
                self.failed.add(key, now);
                None
            }
        }
    }

    /// A terrain's grid mesh and heights texture, marked used this frame:
    /// the stroke's heights (uploaded afresh) when `live` is this object's,
    /// else its kept heights (uploaded once). `None` when the heights are
    /// missing or unreadable, or an upload failed.
    fn ensure_terrain(
        &mut self,
        gl: &glow::Context,
        id: u64,
        kind: &ObjectKind,
        live: Option<(u64, &Heights)>,
    ) -> Option<(MeshKey, glow::Texture)> {
        let now = self.frames;
        let lattice = matches!(kind, ObjectKind::Terrain(t) if t.symmetric);
        let (tex, grid) = match live {
            Some((lid, h)) if lid == id => {
                // The last stroke's texture when it's the same size.
                let reuse = match self.live.take() {
                    Some(t) if t.res == h.res => Some(t.tex),
                    Some(t) => {
                        // SAFETY: the texture belongs to this context.
                        unsafe { gl.delete_texture(t.tex) };
                        None
                    }
                    None => None,
                };
                // A stroke grid always fills res² (a bug otherwise).
                debug_assert!(heights_fit(h), "live terrain grid doesn't fill its res");
                let t = put_heights(gl, reuse, h)?;
                self.live = Some(HeightTex {
                    tex: t,
                    res: h.res,
                    seen: now,
                });
                (t, grid_key(h, lattice))
            }
            _ => {
                let ObjectKind::Terrain(spec) = kind else {
                    return None;
                };
                let key = geom_key(kind)?;
                let memo = MeshKey::Geom(key);
                if let Some(t) = self.heights.get_mut(&key) {
                    t.seen = now;
                    (t.tex, grid_key_res(t.res, lattice))
                } else if self.failed.waiting(memo, now) {
                    return None;
                } else {
                    let up = terrain::load(&spec.heights)
                        .and_then(|h| Some((put_heights(gl, None, &h)?, h)));
                    let Some((t, h)) = up else {
                        self.failed.add(memo, now);
                        return None;
                    };
                    self.heights.insert(
                        key,
                        HeightTex {
                            tex: t,
                            res: h.res,
                            seen: now,
                        },
                    );
                    (t, grid_key(&h, lattice))
                }
            }
        };
        let (MeshKey::TerrainGrid(res) | MeshKey::TerrainLattice(res)) = grid else {
            return None;
        };
        let grid = self.ensure_with(grid, || Some(upload(gl, &grid_mesh(res, lattice), None)))?;
        Some((grid, tex))
    }

    /// Picture texture asset `name`, uploaded if it isn't yet, and marked
    /// used this frame. `None` when it's missing or unreadable or the
    /// upload failed (tried again after a while).
    fn ensure_texture(&mut self, gl: &glow::Context, name: &str) -> Option<glow::Texture> {
        let now = self.frames;
        if let Some(t) = self.textures.get_mut(name) {
            t.seen = now;
            return Some(t.tex);
        }
        if self
            .tex_failed
            .get(name)
            .is_some_and(|&at| now - at < KEEP_FRAMES)
        {
            return None;
        }
        let up = texture_of(name).and_then(|p| put_texture(gl, &p));
        let Some(tex) = up else {
            self.tex_failed.insert(name.to_string(), now);
            return None;
        };
        self.textures
            .insert(name.to_string(), BodyTex { tex, seen: now });
        Some(tex)
    }

    /// A terrain's heights texture (unit 1) for the next body or outline,
    /// or none.
    fn terrain(&self, gl: &glow::Context, it: &Item) {
        let p = &self.mesh;
        p.i32(gl, "terrain", i32::from(it.terrain.is_some()));
        if let Some((tex, _)) = it.terrain {
            // SAFETY: context current; the texture belongs to it. Unit 0 is
            // left active for everything else.
            unsafe {
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.active_texture(glow::TEXTURE0);
            }
        }
    }

    /// A picture's texture, or none, for the next body or outline.
    fn texture(&self, gl: &glow::Context, gm: &GpuMesh) {
        let p = &self.mesh;
        p.i32(gl, "textured", i32::from(gm.tex.is_some()));
        let [u, v] = gm.uv_per_unit;
        // SAFETY: context current; the mesh program is in use and the
        // texture belongs to this context.
        unsafe {
            gl.uniform_2_f32(p.u("uv_per_unit"), u, v);
            if let Some(t) = gm.tex {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
            }
        }
    }

    fn sky_uniforms(gl: &glow::Context, p: &Prog, scene: &Scene, sh: &SkyShade, eye: Vec3) {
        let s = &scene.sky;
        p.vec3(gl, "sun_dir", sh.sun_dir());
        p.vec3(gl, "sun_light", sh.sun_light());
        p.vec3(gl, "sky_top", sh.top());
        p.vec3(gl, "sky_horizon", sh.horizon());
        p.f32(gl, "haze", s.haze);
        p.vec3(gl, "haze_colour", sh.haze_colour());
        p.vec3(gl, "cam", eye);
        p.f32(gl, "sun_glow", sh.glow());
        let (moon, phase) = sh.moon().unwrap_or((Vec3::Y, -1.0));
        p.vec3(gl, "moon_dir", moon);
        p.f32(gl, "moon_phase", phase);
        p.f32(gl, "star_density", sh.stars());
        p.f32(gl, "rainbow", sh.rainbow());
    }

    fn lamps(&self, gl: &glow::Context, scene: &Scene, lay: &Layout) {
        let u = lamp_uniforms(scene, lay);
        let p = &self.mesh;
        p.i32(gl, "lamps", u.range.len() as i32);
        if !u.range.is_empty() {
            // SAFETY: context current; the mesh program is in use and the
            // arrays hold at most MAX_LAMPS entries, its array size.
            unsafe {
                gl.uniform_3_f32_slice(p.u("lamp_pos"), &u.pos);
                gl.uniform_3_f32_slice(p.u("lamp_colour"), &u.colour);
                gl.uniform_1_f32_slice(p.u("lamp_range"), &u.range);
                gl.uniform_3_f32_slice(p.u("lamp_dir"), &u.dir);
                gl.uniform_3_f32_slice(p.u("lamp_side"), &u.side);
                gl.uniform_3_f32_slice(p.u("lamp_cone"), &u.cone);
            }
        }
    }

    /// Whether `it` is a picture, cut out by its alpha.
    fn cuts_out(&self, it: &Item) -> bool {
        self.meshes.get(&it.key).is_some_and(|g| g.tex.is_some())
    }

    /// Put the mesh program with cut-outs (`on`), or the one without, in
    /// use as `mesh`.
    fn cut_outs(&mut self, gl: &glow::Context, on: bool) {
        if self.cutting != on {
            std::mem::swap(&mut self.mesh, &mut self.twin);
            self.cutting = on;
        }
        self.mesh.use_it(gl);
    }

    /// A solid shape: its outline first when selected, then the body.
    fn shape(&self, gl: &glow::Context, it: &Item, reach: f32, per_px: f32) {
        if it.selected {
            self.outline(gl, it, per_px);
        }
        self.body(gl, it, reach);
    }

    /// Faces wind the other way under a mirroring (negative) size.
    fn front_face(gl: &glow::Context, model: &Mat4) {
        let mirrored = model.determinant() < 0.0;
        // SAFETY: context current.
        unsafe { gl.front_face(if mirrored { glow::CW } else { glow::CCW }) }
    }

    fn body(&self, gl: &glow::Context, it: &Item, reach: f32) {
        let Some(gm) = self.meshes.get(&it.key) else {
            return;
        };
        let p = &self.mesh;
        let m = it.m;
        p.i32(gl, "kind", 0);
        p.f32(gl, "outline", 0.0);
        p.mat4(gl, "model", &it.model);
        p.mat3(
            gl,
            "normal_mat",
            &Mat3::from_mat4(it.model).inverse().transpose(),
        );
        if let Some((_, look)) = it.terrain {
            // The bands' colour, gloss and shine; a terrain is drawn
            // without mirror or glass (the stand-in for the tracer), and
            // opaque unless it holds a volume.
            let bands = [&look.flats, &look.cliffs, &look.peaks];
            match it.vol {
                // A volume terrain: all its colour, matte (and see-through
                // by `opacity`).
                Some((colour, _)) => {
                    for band in ["flats", "cliffs", "peaks"] {
                        p.vec3(gl, band, colour);
                    }
                    p.vec3(gl, "band_gloss", [0.0; 3]);
                }
                None => {
                    p.vec3(gl, "flats", albedo(bands[0]));
                    p.vec3(gl, "cliffs", albedo(bands[1]));
                    p.vec3(gl, "peaks", albedo(bands[2]));
                    p.vec3(gl, "band_gloss", bands.map(|b| b.gloss.clamp(0.0, 1.0)));
                }
            }
            p.vec3(gl, "band_shine", bands.map(|b| b.shine));
            p.f32(gl, "cliff_slope", look.cliff_slope);
            p.f32(gl, "snow_line", look.snow_line);
            p.f32(gl, "mirror", 0.0);
            p.f32(gl, "clear", 0.0);
            p.f32(gl, "metal", 0.0);
        } else if let Some((colour, _)) = it.vol {
            // A volume: its colour, matte, no mirror or glass.
            p.vec3(gl, "albedo", colour);
            p.f32(gl, "gloss", 0.0);
            p.f32(gl, "shine", 1.0);
            p.f32(gl, "mirror", 0.0);
            p.f32(gl, "clear", 0.0);
            p.f32(gl, "metal", 0.0);
        } else {
            p.vec3(gl, "albedo", albedo(m));
            p.f32(gl, "gloss", m.gloss.clamp(0.0, 1.0));
            p.f32(gl, "shine", m.shine);
            p.f32(gl, "mirror", m.mirror.clamp(0.0, 1.0));
            p.f32(gl, "clear", m.clear.clamp(0.0, 1.0));
            p.f32(gl, "metal", if m.metal { 1.0 } else { 0.0 });
        }
        // A volume (a terrain's too) is see-through at its own alpha.
        p.f32(gl, "opacity", it.vol.map_or(-1.0, |v| v.1));
        p.f32(gl, "fade_r", if it.plane { reach } else { 0.0 });
        self.texture(gl, gm);
        self.terrain(gl, it);
        match (it.tex.filter(|_| it.vol.is_none()), &m.texture) {
            (Some(tex), Some(t)) => {
                p.i32(gl, "mapping", mapping_of(t.mapping));
                p.f32(gl, "tex_scale", t.scale.max(1e-3));
                // SAFETY: context current; the texture belongs to it. Unit 0
                // is left active for everything else.
                unsafe {
                    gl.active_texture(glow::TEXTURE2);
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.active_texture(glow::TEXTURE0);
                }
            }
            _ => p.i32(gl, "mapping", -1),
        }
        Self::front_face(gl, &it.model);
        // SAFETY: context current.
        unsafe {
            if it.flat || it.plane {
                gl.disable(glow::CULL_FACE);
            } else {
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::BACK);
            }
        }
        self.draw_item(gl, it, gm);
    }

    /// Draws `gm`: a lattice's half twice, the second mirrored in y = 0
    /// (the shader flips y and the normals; the winding flips back here).
    fn draw_item(&self, gl: &glow::Context, it: &Item, gm: &GpuMesh) {
        draw_mesh(gl, gm);
        if matches!(it.key, MeshKey::TerrainLattice(_)) {
            let p = &self.mesh;
            p.i32(gl, "lattice", 1);
            let mirrored = it.model.determinant() < 0.0;
            // SAFETY: context current.
            unsafe { gl.front_face(if mirrored { glow::CCW } else { glow::CW }) }
            draw_mesh(gl, gm);
            p.i32(gl, "lattice", 0);
        }
    }

    /// The selection's dark outline: the shape grown a few pixels, back
    /// faces only (flat shapes: grown in their plane, just behind; a
    /// picture's cut-out grown by as much).
    fn outline(&self, gl: &glow::Context, it: &Item, per_px: f32) {
        if it.plane {
            return;
        }
        let Some(gm) = self.meshes.get(&it.key) else {
            return;
        };
        let p = &self.mesh;
        p.i32(gl, "kind", 1);
        p.f32(gl, "outline", OUTLINE_PX * per_px);
        p.f32(gl, "flat_outline", if it.flat { 1.0 } else { 0.0 });
        p.vec3(gl, "centre", it.model.w_axis.truncate());
        p.mat4(gl, "model", &it.model);
        p.mat3(
            gl,
            "normal_mat",
            &Mat3::from_mat4(it.model).inverse().transpose(),
        );
        self.texture(gl, gm);
        self.terrain(gl, it);
        Self::front_face(gl, &it.model);
        // SAFETY: context current.
        unsafe {
            gl.disable(glow::BLEND);
            if it.flat {
                gl.disable(glow::CULL_FACE);
            } else {
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::FRONT);
            }
        }
        self.draw_item(gl, it, gm);
        p.f32(gl, "outline", 0.0);
        // SAFETY: context current. See-through shapes draw blended.
        unsafe {
            if it.glassy() {
                gl.enable(glow::BLEND);
            }
        }
    }

    /// Flat marks in one colour (line program in use, `mvp` set).
    fn marks(&self, gl: &glow::Context, v: &[[f32; 3]], c: [f32; 3], a: f32) {
        self.line.vec4(gl, "colour", [c[0], c[1], c[2], a]);
        self.flat_draw(gl, v);
    }

    fn flat_draw(&self, gl: &glow::Context, v: &[[f32; 3]]) {
        if v.is_empty() {
            return;
        }
        let bytes: Vec<u8> = v.iter().flatten().flat_map(|f| f.to_ne_bytes()).collect();
        // SAFETY: context current; the VAO and buffer belong to it, and the
        // buffer holds exactly `v.len()` positions.
        unsafe {
            gl.bind_vertex_array(Some(self.flat_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.flat_vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STREAM_DRAW);
            gl.draw_arrays(glow::TRIANGLES, 0, v.len() as i32);
        }
    }

    /// The render, fitted in the oval's open middle (line program in use).
    /// `key` changes whenever the frame does (`RenderState::frames`).
    fn render_frame(&mut self, gl: &glow::Context, key: u64, f: &Frame, win: (f32, f32)) {
        if f.w == 0 || f.h == 0 || f.rgba.len() != (f.w * f.h * 4) as usize {
            return;
        }
        // SAFETY: context current; the texture belongs to it and the pixel
        // slice is w*h*4 bytes (checked above).
        unsafe {
            let fresh = match &self.frame {
                Some(t) if t.key == key => None,
                Some(t) if t.w == f.w && t.h == f.h => Some((t.tex, false)),
                _ => {
                    if let Some(t) = self.frame.take() {
                        gl.delete_texture(t.tex);
                    }
                    match gl.create_texture() {
                        Ok(tex) => Some((tex, true)),
                        Err(e) => {
                            eprintln!("saf3d: render texture: {e}");
                            return;
                        }
                    }
                }
            };
            if let Some((tex, new)) = fresh {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                if new {
                    for (k, v) in [
                        (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                        (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                        (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                        (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                    ] {
                        gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                    }
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        f.w as i32,
                        f.h as i32,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(&f.rgba)),
                    );
                } else {
                    gl.tex_sub_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        0,
                        0,
                        f.w as i32,
                        f.h as i32,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(&f.rgba)),
                    );
                }
                self.frame = Some(FrameTex {
                    key,
                    tex,
                    w: f.w,
                    h: f.h,
                });
            }
        }
        let Some(t) = &self.frame else { return };
        let (x, y, w, h) = render_rect(win, (f.w, f.h));
        let mut v = Vec::new();
        rect(x - 1.0, y - 1.0, w + 2.0, h + 2.0, &mut v);
        self.marks(gl, &v, GREY, 1.0);
        v.clear();
        rect(x, y, w, h, &mut v);
        // SAFETY: context current; the texture belongs to it.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
        }
        self.line.i32(gl, "textured", 1);
        self.line.vec4(gl, "rect", [x, y, w, h]);
        self.line.vec4(gl, "colour", [1.0; 4]);
        self.flat_draw(gl, &v);
        self.line.i32(gl, "textured", 0);
        // SAFETY: context current.
        unsafe { gl.bind_vertex_array(None) };
    }
}

/// How the preview shows a volume object (one with a volume that can hold
/// it): see-through in the volume's colour, alpha `1 − exp(−density·0.5)`.
/// A terrain keeps its bands.
fn volume_look(kind: &ObjectKind, m: &Material) -> Option<(Rgb, f32)> {
    let v = match kind {
        // A terrain's own material isn't used: its Flats is, as traced.
        ObjectKind::Terrain(t) => t.look.flats.volume.as_ref()?,
        k if k.uses_volume() => m.volume.as_ref()?,
        _ => return None,
    };
    Some((v.colour, 1.0 - (-v.density.max(0.0) * 0.5).exp()))
}

/// A cutter draws see-through red, an overlap see-through blue (as
/// [`volume_look`]'s colour and alpha), so what they shape stays in view.
pub(crate) fn combine_look(plan: &csg::Plan, i: usize) -> Option<(Rgb, f32)> {
    match plan.tint(i)? {
        Combine::Cuts => Some((CUTS_TINT, 0.25)),
        Combine::KeepsOverlap => Some((OVERLAP_TINT, 0.25)),
        _ => None,
    }
}

/// The preview's cutter red and overlap blue (linear).
const CUTS_TINT: Rgb = [0.85, 0.06, 0.05];
const OVERLAP_TINT: Rgb = [0.05, 0.2, 0.85];

/// Drawn blended, after the solid shapes.
fn see_through(m: &Material) -> bool {
    m.clear > 0.0 && m.mirror < 1.0
}

/// Uploads `m` (no uv: zeros), with `pic` as its texture if given.
fn upload(gl: &glow::Context, m: &Mesh, pic: Option<&Picture>) -> anyhow::Result<GpuMesh> {
    let verts: Vec<u8> = m
        .pos
        .iter()
        .zip(&m.normal)
        .enumerate()
        .flat_map(|(i, (p, n))| {
            let uv = m.uv.get(i).copied().unwrap_or_default();
            [p.x, p.y, p.z, n.x, n.y, n.z, uv[0], uv[1]]
        })
        .flat_map(f32::to_ne_bytes)
        .collect();
    let idx: Vec<u8> = m
        .tri
        .iter()
        .flatten()
        .flat_map(|i| i.to_ne_bytes())
        .collect();
    if pic.is_some_and(|p| !picture_fits(p)) {
        return Err(anyhow!("picture size doesn't match its pixels"));
    }
    // SAFETY: context current; objects made here are used only with it,
    // and all of them are deleted again if any can't be made.
    unsafe {
        let (vao, vbo, ebo) = (
            gl.create_vertex_array(),
            gl.create_buffer(),
            gl.create_buffer(),
        );
        let tex = pic.map(|_| gl.create_texture()).transpose();
        let (Ok(vao), Ok(vbo), Ok(ebo), Ok(tex)) = (&vao, &vbo, &ebo, &tex) else {
            if let Ok(a) = vao {
                gl.delete_vertex_array(a);
            }
            for b in [vbo, ebo].into_iter().flatten() {
                gl.delete_buffer(b);
            }
            if let Ok(Some(t)) = tex {
                gl.delete_texture(t);
            }
            return Err(anyhow!("couldn't make the GL objects for a preview mesh"));
        };
        let (vao, vbo, ebo, tex) = (*vao, *vbo, *ebo, *tex);
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &verts, glow::STATIC_DRAW);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 32, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, 32, 12);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, 32, 24);
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &idx, glow::STATIC_DRAW);
        gl.bind_vertex_array(None);
        if let (Some(t), Some(p)) = (tex, pic) {
            fill_picture(gl, t, p);
        }
        Ok(GpuMesh {
            vao,
            vbo,
            ebo,
            count: (m.tri.len() * 3) as i32,
            tex,
            uv_per_unit: [0.0; 2],
            seen: 0,
        })
    }
}

/// Uploads `h` (which must `heights_fit`) as R32F: into `tex` when given
/// (already `h.res` a side), else into a new texture. The texture, or
/// `None` when `h` doesn't fit or no texture could be made.
fn put_heights(
    gl: &glow::Context,
    tex: Option<glow::Texture>,
    h: &Heights,
) -> Option<glow::Texture> {
    if !heights_fit(h) {
        if let Some(t) = tex {
            // SAFETY: the texture belongs to this context.
            unsafe { gl.delete_texture(t) };
        }
        eprintln!("saf3d: preview: terrain heights don't match their size");
        return None;
    }
    // SAFETY: an f32 slice viewed as its bytes (u8 has no alignment or
    // validity needs); the view lives no longer than `h`.
    let bytes: &[u8] = unsafe {
        std::slice::from_raw_parts(h.h.as_ptr().cast::<u8>(), std::mem::size_of_val(&h.h[..]))
    };
    let res = h.res as i32;
    // SAFETY: context current; the texture belongs to it, and `bytes` is
    // res × res floats (`heights_fit`). Rows are whole floats, so any
    // unpack alignment fits.
    unsafe {
        let (tex, fresh) = match tex {
            Some(t) => (t, false),
            None => match gl.create_texture() {
                Ok(t) => (t, true),
                Err(e) => {
                    eprintln!("saf3d: preview: terrain texture: {e}");
                    return None;
                }
            },
        };
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        let px = glow::PixelUnpackData::Slice(Some(bytes));
        if fresh {
            // Float textures aren't filterable in GLES 3; the shader reads
            // texel for texel anyway.
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R32F as i32,
                res,
                res,
                0,
                glow::RED,
                glow::FLOAT,
                px,
            );
        } else {
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                res,
                res,
                glow::RED,
                glow::FLOAT,
                px,
            );
        }
        gl.active_texture(glow::TEXTURE0);
        Some(tex)
    }
}

/// The shader's number for `m` (see `mapping` in preview.frag).
fn mapping_of(m: Mapping) -> i32 {
    match m {
        Mapping::Flat => 0,
        Mapping::Box => 1,
        Mapping::Cylinder => 2,
        Mapping::Sphere => 3,
    }
}

/// Uploads picture texture `p` on unit 2 as SRGB8_ALPHA8 (so it filters
/// and reads in linear light; its alpha is ignored), mipmapped, repeating. `None` when `p` doesn't fit or no
/// texture could be made.
fn put_texture(gl: &glow::Context, p: &Picture) -> Option<glow::Texture> {
    if !picture_fits(p) {
        eprintln!("saf3d: preview: picture texture size doesn't match its pixels");
        return None;
    }
    // SAFETY: context current; the texture belongs to it, and the pixel
    // slice is w*h*4 bytes (`picture_fits`).
    unsafe {
        let tex = match gl.create_texture() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("saf3d: preview: picture texture: {e}");
                return None;
            }
        };
        gl.active_texture(glow::TEXTURE2);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::REPEAT),
            (glow::TEXTURE_WRAP_T, glow::REPEAT),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        }
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::SRGB8_ALPHA8 as i32,
            p.w as i32,
            p.h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&p.rgba)),
        );
        gl.generate_mipmap(glow::TEXTURE_2D);
        gl.active_texture(glow::TEXTURE0);
        Some(tex)
    }
}

/// Whether `p`'s pixels are its width × height, and it has some.
fn picture_fits(p: &Picture) -> bool {
    p.w > 0 && p.h > 0 && p.rgba.len() == p.w as usize * p.h as usize * 4
}

/// Fills `tex` with `p` (which `picture_fits`), mipmapped, colour
/// premultiplied by alpha so filtering doesn't bleed in the colour of
/// clear pixels (the shader divides it out).
fn fill_picture(gl: &glow::Context, tex: glow::Texture, p: &Picture) {
    let mut px = p.rgba.clone();
    for c in px.as_chunks_mut::<4>().0 {
        let a = u32::from(c[3]);
        for v in &mut c[..3] {
            *v = ((u32::from(*v) * a + 127) / 255) as u8;
        }
    }
    // SAFETY: context current; the texture belongs to it, and the pixel
    // slice is w*h*4 bytes (`picture_fits`).
    unsafe {
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        }
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            p.w as i32,
            p.h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&px)),
        );
        gl.generate_mipmap(glow::TEXTURE_2D);
    }
}

fn draw_mesh(gl: &glow::Context, m: &GpuMesh) {
    // SAFETY: context current; the VAO holds the mesh's buffers and
    // `count` indices.
    unsafe {
        gl.bind_vertex_array(Some(m.vao));
        gl.draw_elements(glow::TRIANGLES, m.count, glow::UNSIGNED_INT, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Picture, PictureGeom};
    use crate::scene::TextSpec;
    use crate::terrain::Heights;

    #[test]
    fn slabs_and_clouds_draw_as_wide_boxes() {
        use crate::scene::{Transform, Volume};
        let k = |s| mesh_key(&ObjectKind::Shape(s));
        assert_eq!(k(Shape::Slab), k(Shape::Cube));
        assert_eq!(k(Shape::CloudPlane), k(Shape::Cube));
        assert!(!mesh_for(&Shape::Slab).tri.is_empty());
        let mut s = crate::scene::new_scene();
        let at = Transform {
            pos: Vec3::new(4.0, 3.0, -1.0),
            turn: Vec3::new(0.0, 30.0, 0.0),
            size: Vec3::new(5.0, 2.0, 5.0),
        };
        let slab = s.add(
            ObjectKind::Shape(Shape::Slab),
            at.clone(),
            Material::default(),
        );
        let cloud = s.add(
            ObjectKind::Shape(Shape::CloudPlane),
            at,
            Material::default(),
        );
        let lay = s.layout();
        let eye = Vec3::new(10.0, 1.0, 20.0);
        let box_of = |id| {
            let i = lay.index(id).unwrap();
            let m = model_of(&s.objects[i], lay.world[i], eye, 200.0);
            (
                m.transform_point3(Vec3::NEG_ONE),
                m.transform_point3(Vec3::ONE),
            )
        };
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-3;
        // Round the eye, plane-wide; a slab hangs below its height, a
        // cloud plane stands on it; turn is ignored.
        let (lo, hi) = box_of(slab);
        assert!(near(lo, Vec3::new(-190.0, 1.0, -180.0)), "{lo}");
        assert!(near(hi, Vec3::new(210.0, 3.0, 220.0)), "{hi}");
        let (lo, hi) = box_of(cloud);
        assert!(near(lo, Vec3::new(-190.0, 3.0, -180.0)), "{lo}");
        assert!(near(hi, Vec3::new(210.0, 5.0, 220.0)), "{hi}");
        // A cloud plane is see-through white; without its cloud, nothing.
        let m = Material {
            volume: Some(Volume {
                density: 1.0,
                colour: [1.0; 3],
                patchiness: 0.6,
            }),
            ..Material::default()
        };
        let (c, a) = volume_look(&ObjectKind::Shape(Shape::CloudPlane), &m).unwrap();
        assert_eq!(c, [1.0; 3]);
        assert!((a - (1.0 - (-0.5f32).exp())).abs() < 1e-6);
        let plain = Material::default();
        assert_eq!(
            volume_look(&ObjectKind::Shape(Shape::CloudPlane), &plain),
            None
        );
        // A slab holds a volume like any closed shape.
        assert!(volume_look(&ObjectKind::Shape(Shape::Slab), &m).is_some());
    }

    #[test]
    fn every_selected_thing_and_whats_in_it_is_drawn_selected() {
        let mut s = crate::scene::new_scene();
        let a = s.add(
            ObjectKind::Shape(Shape::Sphere),
            Default::default(),
            Default::default(),
        );
        let b = s.add(
            ObjectKind::Shape(Shape::Cube),
            Default::default(),
            Default::default(),
        );
        let g = s.add(ObjectKind::Group, Default::default(), Default::default());
        let c = s.add(
            ObjectKind::Shape(Shape::Cone),
            Default::default(),
            Default::default(),
        );
        s.get_mut(c).unwrap().parent = Some(g);
        let other = s.add(
            ObjectKind::Shape(Shape::Torus { minor: 0.3 }),
            Default::default(),
            Default::default(),
        );
        assert_eq!(selection(&s, &[]), HashSet::new());
        assert_eq!(selection(&s, &[a, b, g]), HashSet::from([a, b, g, c]));
        assert!(!selection(&s, &[a, g]).contains(&other));
    }

    #[test]
    fn colour_layers_tint_the_preview_albedo() {
        use crate::scene::Layer;
        let mut m = Material {
            colour: [1.0, 0.0, 0.0],
            ..Material::default()
        };
        assert_eq!(albedo(&m), [1.0, 0.0, 0.0]);
        let layer = |drives, amount| Layer {
            pattern: Pattern::Noise,
            drives,
            amount,
            scale: 1.0,
            colour: [0.0, 0.0, 1.0],
        };
        // Other drives don't show.
        m.layers.push(layer(Drive::Gloss, 1.0));
        assert_eq!(albedo(&m), [1.0, 0.0, 0.0]);
        m.layers.push(layer(Drive::Colour, 1.0));
        assert_eq!(albedo(&m), [0.5, 0.0, 0.5]);
        m.layers.push(layer(Drive::Colour, 0.5));
        assert_eq!(albedo(&m), [0.375, 0.0, 0.625]);
    }

    #[test]
    fn volumes_draw_see_through_in_their_colour() {
        use crate::scene::{ObjectKind, Volume};
        let m = Material {
            volume: Some(Volume {
                density: 2.0,
                colour: [0.2, 0.4, 0.6],
                patchiness: 0.5,
            }),
            ..Material::default()
        };
        let (c, a) = volume_look(&ObjectKind::Shape(Shape::Sphere), &m).unwrap();
        assert_eq!(c, [0.2, 0.4, 0.6]);
        assert!((a - (1.0 - (-1.0f32).exp())).abs() < 1e-6, "{a}");
        // Only closed shapes hold one; a plain material has none.
        assert_eq!(volume_look(&ObjectKind::Shape(Shape::Disc), &m), None);
        assert_eq!(volume_look(&ObjectKind::Shape(Shape::Water), &m), None);
        let plain = Material::default();
        assert_eq!(volume_look(&ObjectKind::Shape(Shape::Sphere), &plain), None);
        // A terrain's comes from its Flats, not its own material.
        let mut t = crate::scene::TerrainSpec::new("none.png".into(), 256);
        assert_eq!(volume_look(&ObjectKind::Terrain(t.clone()), &m), None);
        t.look.flats.volume = m.volume.clone();
        assert_eq!(
            volume_look(&ObjectKind::Terrain(t), &plain),
            Some(([0.2, 0.4, 0.6], a))
        );
        // The shader takes it as the alpha.
        assert!(MESH_ONLY.contains(&"opacity"));
        assert!(PREVIEW_FRAG.contains("if (opacity >= 0.0)"));
    }

    /// A fused set draws once, as its first blob, placed by its parent;
    /// it shows selected with any of its blobs; its mesh is keyed by its
    /// blobs' placements and strengths (not their materials).
    #[test]
    fn blob_sets_draw_once_as_their_first_blob() {
        use crate::scene::{ObjectKind, Transform};
        let mut s = crate::scene::new_scene();
        s.objects.clear();
        let blob = |s: &mut Scene, x: f32| {
            let at = Transform {
                pos: Vec3::new(x, 0.0, 0.0),
                ..Transform::default()
            };
            s.add(
                ObjectKind::Shape(Shape::Blob { strength: 1.0 }),
                at,
                Material::default(),
            )
        };
        let (a, b) = (blob(&mut s, 0.0), blob(&mut s, 1.2));
        s.add(
            ObjectKind::Shape(Shape::Sphere),
            Transform::default(),
            Material::default(),
        );
        let g = s.add(
            ObjectKind::Group,
            Transform {
                pos: Vec3::new(0.0, 3.0, 0.0),
                ..Transform::default()
            },
            Material::default(),
        );
        let (c, d) = (blob(&mut s, 0.0), blob(&mut s, 1.0));
        for k in [c, d] {
            s.get_mut(k).unwrap().parent = Some(g);
        }
        let at = |s: &Scene, id| s.objects.iter().position(|o| o.id == id).unwrap();
        let draws = |s: &Scene, sel: &[u64]| blob_draws(s, &s.layout(), &selection(s, sel));
        let all = draws(&s, &[]);
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].first, all[1].first), (at(&s, a), at(&s, c)));
        assert_eq!(all[0].world, Mat4::IDENTITY);
        assert_eq!(all[1].world, s.world_matrix(g));
        assert!(all.iter().all(|d| !d.selected));
        let sel =
            |s: &Scene, ids: &[u64]| draws(s, ids).iter().map(|d| d.selected).collect::<Vec<_>>();
        assert_eq!(sel(&s, &[b]), [true, false]);
        assert_eq!(sel(&s, &[g]), [false, true]);
        // Keyed by placement and strength only.
        let key = |s: &Scene| draws(s, &[])[0].blobs.key;
        let k0 = key(&s);
        s.get_mut(a).unwrap().material.colour = [0.1, 0.9, 0.1];
        assert_eq!(key(&s), k0);
        s.get_mut(b).unwrap().at.pos.x = 1.3;
        let k1 = key(&s);
        assert_ne!(k1, k0);
        s.get_mut(b).unwrap().kind = ObjectKind::Shape(Shape::Blob { strength: 1.5 });
        assert_ne!(key(&s), k1);
        // Moving the group moves the set, not its mesh.
        let kg = draws(&s, &[])[1].blobs.key;
        s.get_mut(g).unwrap().at.pos.x = 5.0;
        assert_eq!(draws(&s, &[])[1].blobs.key, kg);
        // A hidden blob drops out.
        s.get_mut(a).unwrap().visible = false;
        let all = draws(&s, &[]);
        assert_eq!(all[0].first, at(&s, b));
        assert_eq!(all[0].blobs.len(), 1);
    }

    #[test]
    fn cutters_red_overlaps_blue_see_through() {
        use crate::scene::{Combine, ObjectKind, Transform};
        let mut s = crate::scene::new_scene();
        let mut add = |k| s.add(k, Transform::default(), Material::default());
        let (a, b, c, d) = (
            add(ObjectKind::Shape(Shape::Cube)),
            add(ObjectKind::Shape(Shape::Sphere)),
            add(ObjectKind::Shape(Shape::Cone)),
            add(ObjectKind::Shape(Shape::Disc)),
        );
        let (sub, x) = (add(ObjectKind::Group), add(ObjectKind::Shape(Shape::Cube)));
        let g = add(ObjectKind::Group);
        let set = |s: &mut Scene, id, up, c| {
            let o = s.get_mut(id).unwrap();
            o.parent = Some(up);
            o.combine = c;
        };
        set(&mut s, a, g, Combine::Joins);
        set(&mut s, b, g, Combine::Cuts);
        set(&mut s, c, g, Combine::KeepsOverlap);
        set(&mut s, d, g, Combine::Cuts);
        set(&mut s, sub, g, Combine::Cuts);
        set(&mut s, x, sub, Combine::Joins);
        let plan = csg::Plan::new(&s);
        let look = |id| combine_look(&plan, s.objects.iter().position(|o| o.id == id).unwrap());
        assert_eq!(look(a), None);
        assert_eq!(look(b), Some((CUTS_TINT, 0.25)));
        assert_eq!(look(c), Some((OVERLAP_TINT, 0.25)));
        // A flat thing can't cut: drawn as itself.
        assert_eq!(look(d), None);
        // A joined part of a cutting sub-group cuts.
        assert_eq!(look(x), Some((CUTS_TINT, 0.25)));
        const { assert!(CUTS_TINT[0] > 5.0 * CUTS_TINT[2] && OVERLAP_TINT[2] > 4.0 * OVERLAP_TINT[0]) };
    }

    #[test]
    fn preview_shaders_compile_source_has_main() {
        for (name, vert, frag, uniforms) in sources() {
            for src in [&vert, &frag] {
                assert!(src.starts_with("#version 300 es\n"), "{name}: version");
                assert!(src.contains("void main"), "{name}: no main");
            }
            for u in uniforms {
                let declared = [&vert, &frag].iter().any(|s| {
                    s.lines().any(|l| {
                        let l = l.trim_start();
                        l.starts_with("uniform ")
                            && l.split(|c: char| !c.is_alphanumeric() && c != '_')
                                .any(|w| w == u)
                    })
                });
                assert!(declared, "{name}: uniform {u} not declared");
            }
        }
        // A uniform in both stages is declared alike (GLSL ES defaults int
        // to highp in vertex shaders and mediump in fragment ones, and a
        // mismatch fails to link).
        let decl = |src: &str| -> Vec<(String, String)> {
            src.lines()
                .filter(|l| l.starts_with("uniform "))
                .map(|l| {
                    let l = l.split("//").next().unwrap().trim().trim_end_matches(';');
                    let name = l.rsplit(' ').next().unwrap();
                    (name.split('[').next().unwrap().to_string(), l.to_string())
                })
                .collect()
        };
        for frag in [PREVIEW_FRAG, SKY_FRAG, LINE_FRAG] {
            for (name, v) in decl(PREVIEW_VERT) {
                for (_, f) in decl(frag).into_iter().filter(|(n, _)| *n == name) {
                    assert_eq!(v, f, "uniform {name} declared differently");
                    assert!(
                        !v.starts_with("uniform int") && !v.starts_with("uniform ivec"),
                        "uniform {name}: an int in both stages needs a precision"
                    );
                }
            }
        }
        // Samplers default to lowp in the vertex stage (`precision highp
        // float` doesn't cover them), which may read terrain heights at
        // fp16: every sampler the vertex shader reads is highp.
        for (name, v) in decl(PREVIEW_VERT) {
            if v.contains("sampler") {
                assert!(
                    v.starts_with("uniform highp sampler"),
                    "vertex sampler {name} needs highp"
                );
            }
        }
        assert!(decl(PREVIEW_VERT).iter().any(|(n, _)| n == "heights"));
        // The sky's own main is only built into the sky pass.
        assert!(SKY_FRAG.contains("#ifdef SKY_MAIN"));
        // Pictures are cut out by their alpha.
        assert!(PREVIEW_FRAG.contains("discard"));
    }

    #[test]
    fn only_the_cut_out_mesh_program_can_discard() {
        // Apple's GPUs skip hidden pixels only for shaders that can't
        // discard: everything but pictures draws with the program without.
        let [_, mesh, cut, _] = sources();
        assert_eq!((mesh.0, cut.0), ("mesh", "mesh_cut"));
        let live = |src: &str| -> String {
            // The source the compiler keeps: CUTOUT blocks only if defined.
            let on = src.contains("#define CUTOUT");
            let mut keep = vec![true];
            let mut out = String::new();
            for l in src.lines() {
                match l.trim() {
                    "#ifdef CUTOUT" => keep.push(on && keep[keep.len() - 1]),
                    "#endif" if keep.len() > 1 => {
                        keep.pop();
                    }
                    _ if *keep.last().unwrap() => {
                        out.push_str(l);
                        out.push('\n');
                    }
                    _ => {}
                }
            }
            out
        };
        assert!(!live(&mesh.2).contains("discard"));
        assert_eq!(live(&cut.2).matches("discard").count(), 2);
        assert_eq!(mesh.3, cut.3);
        assert_eq!(mesh.1, cut.1);
    }

    #[test]
    fn meshes_keyed_per_variant_and_torus_thickness() {
        let k = |s| mesh_key(&ObjectKind::Shape(s));
        assert_eq!(k(Shape::Ground), k(Shape::Square));
        assert_eq!(k(Shape::Water), k(Shape::Square));
        assert_ne!(k(Shape::Sphere), k(Shape::Cube));
        let t = |minor| k(Shape::Torus { minor });
        assert_eq!(t(0.25), t(0.2501));
        assert_ne!(t(0.25), t(0.3));
        // Texts (and logos and pictures) key by their geometry.
        let text = |s: &str| {
            mesh_key(&ObjectKind::Text(TextSpec {
                text: s.to_string(),
                ..TextSpec::default()
            }))
        };
        assert!(matches!(text("Saf3D"), Some(MeshKey::Geom(_))));
        assert_eq!(text("Saf3D"), text("Saf3D"));
        assert_ne!(text("Saf3D"), text("Saf3E"));
        assert_ne!(text("Saf3D"), k(Shape::Cube));
        // Lights have no mesh.
        assert_eq!(
            mesh_key(&ObjectKind::Light(crate::scene::Lamp::point(
                [1.0; 3], 1.0, 1.0
            ))),
            None
        );
    }

    #[test]
    fn terrain_grid_keyed_by_res() {
        // One grid per resolution, whatever the heights.
        let (a, b, c) = (
            Heights::flat(64, 0.2),
            Heights::flat(64, 0.7),
            Heights::flat(128, 0.2),
        );
        assert_eq!(grid_key(&a, false), MeshKey::TerrainGrid(64));
        assert_eq!(grid_key(&a, false), grid_key(&b, false));
        assert_ne!(grid_key(&a, false), grid_key(&c, false));
        // Terrains are off the generic geometry path.
        let t = ObjectKind::Terrain(crate::scene::TerrainSpec::new("x.png".into(), 64));
        assert_eq!(mesh_key(&t), None);
        // The grid is the slab's shape: the top (zero normals) rises to
        // the height, the skirt's top too, and the rest stays on the base.
        let res = 8;
        let g = grid_mesh(res, false);
        let top = (res * res) as usize;
        let slab = crate::geom::terrain_mesh::terrain_mesh(&Heights::flat(res, 1.0));
        assert_eq!((g.pos.len(), g.tri.len()), (slab.pos.len(), slab.tri.len()));
        assert!(g.normal[..top].iter().all(|n| *n == Vec3::ZERO));
        assert!(g.pos[..top].iter().all(|p| p.y == 1.0));
        assert!(
            g.normal[top..]
                .iter()
                .all(|n| (n.length() - 1.0).abs() < 1e-6)
        );
        assert!(g.pos.iter().all(|p| p.y == 0.0 || p.y == 1.0));
        assert!(g.pos.iter().any(|p| p.y == 0.0));
        let n = g.pos.len() as u32;
        assert!(g.tri.iter().flatten().all(|&i| i < n));
    }

    #[test]
    fn lattice_grid_has_no_bottom_and_flips_in_shader() {
        let res = 8;
        let (half, full) = (grid_mesh(res, true), grid_mesh(res, false));
        assert_ne!(
            grid_key(&Heights::flat(res, 0.5), true),
            grid_key(&Heights::flat(res, 0.5), false)
        );
        // The bottom fan (a centre and a ring) and its triangles are gone.
        assert!(half.tri.len() < full.tri.len() && half.pos.len() < full.pos.len());
        assert!(half.normal.iter().all(|n| n.y >= 0.0), "no -y bottom");
        assert!(VERT_UNIFORMS.contains(&"lattice"));
        assert!(PREVIEW_VERT.contains("uniform highp int lattice;"));
        assert!(PREVIEW_VERT.contains("on.y = -on.y;"));
    }

    /// The window stays opaque (alpha 1): the frame's one alpha write is
    /// the clear, and every colour mask after it leaves alpha off, so see-
    /// through materials blend over the scene, not over the desktop.
    #[test]
    fn alpha_is_written_only_by_the_clear() {
        let ui = include_str!("mod.rs");
        // (Built from parts, so this test's own text doesn't count.)
        let alpha_on = format!("color_mask({}true)", "true, ".repeat(3));
        let mask = ui.find(&alpha_on).unwrap();
        let clear = ui.find(".clear(glow::COLOR_BUFFER_BIT)").unwrap();
        let off = ui[clear..]
            .find("color_mask(true, true, true, false)")
            .unwrap();
        assert!(
            mask < clear && off < 80,
            "the clear doesn't turn alpha off after"
        );
        assert_eq!(ui.matches(&alpha_on).count(), 1);
        for (name, src) in [
            ("preview.rs", include_str!("preview.rs")),
            ("text.rs", include_str!("text.rs")),
            ("icons.rs", include_str!("icons.rs")),
            ("gpu.rs", include_str!("gpu.rs")),
        ] {
            assert!(
                !src.contains(&alpha_on),
                "{name} turns alpha writes back on"
            );
        }
    }

    #[test]
    fn terrain_band_uniforms_in_shader() {
        let band = [
            "flats",
            "cliffs",
            "peaks",
            "band_gloss",
            "band_shine",
            "cliff_slope",
            "snow_line",
        ];
        for u in band {
            assert!(MESH_ONLY.contains(&u), "{u} not looked up");
            assert!(
                PREVIEW_FRAG
                    .lines()
                    .any(|l| l.starts_with("uniform ") && l.contains(&format!(" {u};"))),
                "{u} not declared"
            );
        }
        for u in ["terrain", "heights"] {
            assert!(VERT_UNIFORMS.contains(&u), "{u} not looked up");
        }
        // The tracer's band_weights, mix order flats, cliffs, peaks.
        for part in [
            "smoothstep(cliff_slope - 5.0, cliff_slope + 5.0, slope)",
            "smoothstep(snow_line - 0.05, snow_line + 0.05, v_height) * (1.0 - wc)",
            "mix(mix(flats, cliffs, wc), peaks, wp)",
        ] {
            assert!(PREVIEW_FRAG.contains(part), "frag lacks {part}");
        }
        assert!(PREVIEW_VERT.contains("texelFetch(heights"));
    }

    #[test]
    fn lamp_uniforms_carry_cones_and_gel_tint() {
        use crate::scene::{Gel, Lamp, LampShape, Transform};
        let mut s = crate::scene::new_scene();
        s.objects.clear();
        let add = |s: &mut Scene, shape, gel: bool, turn: Vec3| {
            let lamp = Lamp {
                shape,
                gel: gel.then_some(Gel {
                    pattern: Pattern::Checker,
                    scale: 1.0,
                }),
                ..Lamp::point([1.0, 0.5, 0.25], 2.0, 5.0)
            };
            let at = Transform {
                pos: Vec3::new(1.0, 3.0, 0.0),
                turn,
                ..Transform::default()
            };
            s.add(ObjectKind::Light(lamp), at, Material::default());
        };
        add(&mut s, LampShape::Point, true, Vec3::ZERO);
        add(&mut s, LampShape::SPOT, true, Vec3::new(0.0, 0.0, 90.0));
        add(&mut s, LampShape::SQUARE, false, Vec3::ZERO);
        add(&mut s, LampShape::AREA, false, Vec3::ZERO);
        let u = lamp_uniforms(&s, &s.layout());
        assert_eq!(u.range.len(), 4);
        // A point light ignores its gel; the spot's gel tints by its mean (½).
        assert_eq!(&u.colour[0..3], &[2.0, 1.0, 0.5]);
        assert_eq!(&u.colour[3..6], &[1.0, 0.5, 0.25]);
        assert_eq!(&u.colour[6..9], &[2.0, 1.0, 0.5]);
        // Shape code, half-angle (radians), softness.
        assert_eq!(u.cone[0], 0.0);
        let half = 22.5f32.to_radians();
        assert_eq!(&u.cone[3..6], &[1.0, half, 0.2]);
        assert_eq!(&u.cone[6..9], &[2.0, half, 0.2]);
        // An area light: a point at its centre shining down its −y half.
        assert_eq!(&u.cone[9..12], &[1.0, std::f32::consts::FRAC_PI_2, 1.0]);
        assert_eq!(&u.pos[9..12], &[1.0, 3.0, 0.0]);
        // Turned 90° about z, the spot's −y points along +x.
        let d = Vec3::from_slice(&u.dir[3..6]);
        assert!((d - Vec3::X).length() < 1e-5, "{d:?}");
        assert!((Vec3::from_slice(&u.dir[6..9]) + Vec3::Y).length() < 1e-6);
        assert!((Vec3::from_slice(&u.side[6..9]) - Vec3::X).length() < 1e-6);
        for name in ["lamp_dir", "lamp_side", "lamp_cone"] {
            assert!(MESH_ONLY.contains(&name), "{name} not looked up");
            assert!(
                PREVIEW_FRAG.contains(&format!("uniform vec3 {name}[8];")),
                "{name} not declared"
            );
        }
    }

    #[test]
    fn failed_keys_wait_before_another_try() {
        let k = MeshKey::Geom(7);
        let mut f = Failed::default();
        assert!(!f.waiting(k, 10));
        f.add(k, 10);
        assert!(f.waiting(k, 11) && f.waiting(k, 10 + KEEP_FRAMES - 1));
        assert!(!f.waiting(k, 10 + KEEP_FRAMES));
        assert!(!f.waiting(MeshKey::Geom(8), 11));
        f.sweep(10 + KEEP_FRAMES);
        assert!(f.0.is_empty());
    }

    #[test]
    fn pictures_checked_before_upload() {
        let pic = |w, h, n| Picture {
            w,
            h,
            rgba: vec![0; n],
        };
        assert!(picture_fits(&pic(2, 3, 24)));
        assert!(!picture_fits(&pic(2, 3, 23)));
        assert!(!picture_fits(&pic(0, 3, 0)));
    }

    #[test]
    fn picture_quad_matches_the_tracers_uv() {
        let half = Vec2::new(1.0, 0.5);
        let q = picture_quad(half);
        assert_eq!((q.pos.len(), q.uv.len(), q.tri.len()), (4, 4, 2));
        let pg = PictureGeom {
            pic: Picture {
                w: 1,
                h: 1,
                rgba: vec![0; 4],
            },
            half,
            key: 0,
        };
        for (p, uv) in q.pos.iter().zip(&q.uv) {
            assert_eq!(p.z, 0.0);
            assert_eq!(p.x.abs(), half.x);
            assert_eq!(p.y.abs(), half.y);
            assert_eq!(pg.uv(*p), (uv[0], uv[1]));
        }
        // Counter-clockwise seen from +z, the way its normals face.
        for t in &q.tri {
            let [a, b, c] = t.map(|i| q.pos[i as usize]);
            assert!((b - a).cross(c - a).z > 0.0);
            assert!(t.iter().all(|&i| q.normal[i as usize] == Vec3::Z));
        }
    }
}
