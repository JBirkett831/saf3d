//! The scene model: pure data, no rendering.

pub mod effects;
pub mod lights;
pub mod material;
pub mod presets;
pub mod sky;
pub mod terrain;
pub mod text;

pub use effects::Effects;
use glam::{Mat3, Mat4, Vec3};
pub use lights::{Gel, Lamp, LampShape};
pub use material::{Drive, Layer, MAX_LAYERS, Mapping, Material, Pattern, Rgb, Texture, Volume};
use serde::{Deserialize, Serialize};
pub use sky::Sky;
use std::collections::{HashMap, HashSet};
use std::fmt;
pub use terrain::{
    Brush, RockSpec, Style, TerrainLook, TerrainSpec, TreeKind, TreeSpec, band_weights,
};
pub use text::{Align, BEVEL_STYLES, Bevel, BevelStyle, LogoSpec, PictureSpec, TextSpec};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Sphere,
    Cube,
    Cylinder,
    Cone,
    Torus {
        minor: f32,
    },
    Pyramid,
    Disc,
    Square,
    /// Radius 1 in object space; fuses with its sibling blobs.
    Blob {
        /// 0.1..2.
        #[serde(default = "default_strength")]
        strength: f32,
    },
    Ground,
    Water,
    /// `pos.y - size.y <= y <= pos.y`, endless in x and z.
    Slab,
    /// An endless horizontal slab of cloud.
    CloudPlane,
}

fn default_strength() -> f32 {
    1.0
}

/// How an object in a group takes part in the group's solid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Combine {
    #[default]
    Normal,
    Cuts,
    Joins,
    KeepsOverlap,
}

/// One part of a model file in the asset folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelSpec {
    /// An `.obj`, `.glb` or `.gltf` asset.
    pub asset: String,
    pub part: u32,
}

// A terrain carries three materials; objects are few, so the size is fine.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ObjectKind {
    Shape(Shape),
    Light(Lamp),
    Text(TextSpec),
    Logo(LogoSpec),
    Picture(PictureSpec),
    Terrain(TerrainSpec),
    /// No geometry: its Transform carries its children.
    Group,
    Model(ModelSpec),
    Rock(RockSpec),
    Tree(TreeSpec),
}

impl ObjectKind {
    /// Everything but a light or a group has a surface and a material.
    pub fn is_body(&self) -> bool {
        !matches!(self, ObjectKind::Light(_) | ObjectKind::Group)
    }

    /// A closed solid, so it can be filled with a material's volume: not
    /// a flat shape, a picture, Ground, Water or a cloud plane.
    pub fn holds_volume(&self) -> bool {
        match self {
            ObjectKind::Shape(s) => !matches!(
                s,
                Shape::Disc | Shape::Square | Shape::Ground | Shape::Water | Shape::CloudPlane
            ),
            ObjectKind::Text(_) | ObjectKind::Logo(_) | ObjectKind::Terrain(_) => true,
            ObjectKind::Model(_) | ObjectKind::Rock(_) | ObjectKind::Tree(_) => true,
            ObjectKind::Light(_) | ObjectKind::Group | ObjectKind::Picture(_) => false,
        }
    }

    /// It can take part in its group's solid (cut, join or keep overlap):
    /// a closed body of its own. Flat shapes, pictures and the endless
    /// Ground, Water, Slab and Clouds can't (a slab is closed, but endless:
    /// left out too), nor can lights; a group can when it has booleans of
    /// its own (see `trace::csg`).
    pub fn can_combine(&self) -> bool {
        match self {
            ObjectKind::Shape(s) => !matches!(
                s,
                Shape::Disc
                    | Shape::Square
                    | Shape::Ground
                    | Shape::Water
                    | Shape::Slab
                    | Shape::CloudPlane
            ),
            ObjectKind::Text(_)
            | ObjectKind::Logo(_)
            | ObjectKind::Model(_)
            | ObjectKind::Rock(_)
            | ObjectKind::Tree(_)
            | ObjectKind::Terrain(_) => true,
            ObjectKind::Light(_) | ObjectKind::Group | ObjectKind::Picture(_) => false,
        }
    }

    /// A volume in its material does something: it fills a closed solid,
    /// or it is a cloud plane's cloud.
    pub fn uses_volume(&self) -> bool {
        self.holds_volume() || matches!(self, ObjectKind::Shape(Shape::CloudPlane))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub pos: Vec3,
    /// Degrees, applied Y then X then Z.
    pub turn: Vec3,
    pub size: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Transform {
            pos: Vec3::ZERO,
            turn: Vec3::ZERO,
            size: Vec3::ONE,
        }
    }
}

impl Transform {
    /// Object space to world: T * Rz * Rx * Ry * S.
    pub fn matrix(&self) -> Mat4 {
        let r = Mat3::from_rotation_z(self.turn.z.to_radians())
            * Mat3::from_rotation_x(self.turn.x.to_radians())
            * Mat3::from_rotation_y(self.turn.y.to_radians());
        Mat4::from_translation(self.pos) * Mat4::from_mat3(r) * Mat4::from_scale(self.size)
    }

    pub fn inverse(&self) -> Mat4 {
        self.matrix().inverse()
    }

    /// Sets the size, keeping every axis at least 0.001 long (sign kept).
    pub fn set_size(&mut self, s: Vec3) {
        let fix = |c: f32| {
            if c.abs() < 0.001 {
                0.001_f32.copysign(c)
            } else {
                c
            }
        };
        self.size = Vec3::new(fix(s.x), fix(s.y), fix(s.z));
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: u64,
    pub name: String,
    pub kind: ObjectKind,
    pub at: Transform,
    pub material: Material,
    pub visible: bool,
    /// The group this object is in; its Transform is then local to it.
    #[serde(default)]
    pub parent: Option<u64>,
    /// How it takes part in its group's solid.
    #[serde(default)]
    pub combine: Combine,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub pos: Vec3,
    /// Degrees; 0 looks toward -z, positive turns toward +x.
    pub yaw: f32,
    /// Degrees; positive looks up.
    pub pitch: f32,
    /// Vertical field of view, degrees 10..120.
    pub fov: f32,
}

impl Camera {
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        Vec3::new(sy * cp, sp, -cy * cp)
    }

    /// (right, up, forward): a pixel ray is `forward + u*right + v*up`, u,v in -1..1.
    pub fn ray_basis(&self, aspect: f32) -> (Vec3, Vec3, Vec3) {
        let f = self.forward();
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let right = Vec3::new(cy, 0.0, sy);
        let up = right.cross(f);
        let t = (self.fov.to_radians() / 2.0).tan();
        (right * t * aspect, up * t, f)
    }

    pub fn look_at(pos: Vec3, target: Vec3, fov: f32) -> Camera {
        let d = (target - pos).normalize_or(-Vec3::Z);
        Camera {
            pos,
            yaw: d.x.atan2(-d.z).to_degrees(),
            pitch: d.y.clamp(-1.0, 1.0).asin().to_degrees(),
            fov,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Draft,
    Good,
    Best,
}

impl Quality {
    pub fn samples(self) -> u32 {
        match self {
            Quality::Draft => 1,
            Quality::Good => 4,
            Quality::Best => 16,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SceneError {
    NewerVersion(u32),
    Damaged(String),
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SceneError::NewerVersion(v) => write!(f, "This scene is from a newer version ({v})."),
            SceneError::Damaged(e) => write!(f, "This scene file is damaged: {e}"),
        }
    }
}

impl std::error::Error for SceneError {}

/// ((first × second) × …): a chain's matrices from the top down; identity
/// for none.
fn top_down(mut ms: impl Iterator<Item = Mat4>) -> Mat4 {
    let Some(first) = ms.next() else {
        return Mat4::IDENTITY;
    };
    ms.fold(first, |m, down| m * down)
}

/// Per-object placement from [`Scene::layout`], indexed like
/// `Scene::objects`.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    index: HashMap<u64, usize>,
    /// Object space to world.
    pub world: Vec<Mat4>,
    /// It and every group above it are visible.
    pub shown: Vec<bool>,
    /// The id of the group (or object) at the top of its chain.
    pub top: Vec<u64>,
}

impl Layout {
    /// Where object `id` is in `Scene::objects` (and these tables).
    pub fn index(&self, id: u64) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// Object `id`'s top-level object; `id` itself if it's missing.
    pub fn top_of(&self, id: u64) -> u64 {
        self.index(id).map_or(id, |i| self.top[i])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub version: u32,
    pub name: String,
    pub objects: Vec<Object>,
    pub camera: Camera,
    pub sky: Sky,
    pub render_size: (u32, u32),
    pub quality: Quality,
    #[serde(default)]
    pub effects: Effects,
    #[serde(default)]
    next_id: u64,
}

fn tex(m: &Material) -> Option<&str> {
    m.texture.as_ref().map(|t| t.asset.as_str())
}

impl Scene {
    /// The asset files its objects name: logos, pictures and terrain
    /// heights (shown or hidden).
    pub fn asset_names(&self) -> impl Iterator<Item = &str> {
        self.objects.iter().flat_map(|o| {
            let own = match &o.kind {
                ObjectKind::Logo(l) => Some(l.asset.as_str()),
                ObjectKind::Picture(p) => Some(p.asset.as_str()),
                ObjectKind::Terrain(t) => Some(t.heights.as_str()),
                ObjectKind::Model(m) => Some(m.asset.as_str()),
                _ => None,
            };
            let leaves = match &o.kind {
                ObjectKind::Tree(t) => tex(&t.leaves),
                _ => None,
            };
            let bands = match &o.kind {
                ObjectKind::Terrain(t) => [
                    Some(&t.look.flats),
                    Some(&t.look.cliffs),
                    Some(&t.look.peaks),
                ],
                _ => [None; 3],
            };
            own.into_iter()
                .chain(tex(&o.material))
                .chain(leaves)
                .chain(bands.into_iter().flatten().filter_map(tex))
        })
    }

    pub fn add(&mut self, kind: ObjectKind, at: Transform, material: Material) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let name = match &kind {
            ObjectKind::Shape(Shape::Torus { .. }) => "Torus".to_string(),
            ObjectKind::Shape(Shape::CloudPlane) => "Clouds".to_string(),
            ObjectKind::Shape(Shape::Blob { .. }) => "Blob".to_string(),
            ObjectKind::Shape(s) => format!("{s:?}"),
            ObjectKind::Light(l) => match l.shape {
                LampShape::Point => "Light",
                LampShape::Spot { .. } => "Spot light",
                LampShape::Square { .. } => "Square light",
                LampShape::Area { .. } => "Area light",
            }
            .to_string(),
            ObjectKind::Text(_) => "Text".to_string(),
            ObjectKind::Logo(_) => "Logo".to_string(),
            ObjectKind::Picture(_) => "Picture".to_string(),
            ObjectKind::Terrain(_) => "Terrain".to_string(),
            ObjectKind::Group => "Group".to_string(),
            ObjectKind::Model(_) => "Model".to_string(),
            ObjectKind::Rock(_) => "Rock".to_string(),
            ObjectKind::Tree(_) => "Tree".to_string(),
        };
        self.objects.push(Object {
            id,
            name,
            kind,
            at,
            material,
            visible: true,
            parent: None,
            combine: Combine::Normal,
        });
        id
    }

    pub fn get(&self, id: u64) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    /// `id`'s parent, if that is another object that exists.
    pub fn parent_of(&self, id: u64) -> Option<u64> {
        let p = self.get(id)?.parent?;
        (p != id && self.get(p).is_some()).then_some(p)
    }

    /// `id`, then its parent, and so on up to the top. A missing parent or
    /// a cycle ends the chain there.
    pub fn ancestry(&self, id: u64) -> Vec<u64> {
        let mut chain = vec![id];
        while let Some(p) = self.parent_of(*chain.last().expect("not empty")) {
            if chain.contains(&p) {
                break;
            }
            chain.push(p);
        }
        chain
    }

    /// The product of a chain's matrices (nearest first in `chain`),
    /// multiplied from the top down: ((top × next) × …) × nearest, as
    /// [`Layout`] builds it. Starting from the top's own matrix (not
    /// identity × it) keeps a top-level object's world matrix bit for bit
    /// its `at.matrix()`, signed zeros too.
    fn chain_matrix(&self, chain: &[u64]) -> Mat4 {
        top_down(
            chain
                .iter()
                .rev()
                .filter_map(|a| self.get(*a))
                .map(|o| o.at.matrix()),
        )
    }

    /// Object space to world through every group above `id`. Identity if
    /// `id` is missing.
    pub fn world_matrix(&self, id: u64) -> Mat4 {
        self.chain_matrix(&self.ancestry(id))
    }

    /// The frame `id`'s Transform is in: the world matrix of the groups
    /// above it (identity at the top).
    pub fn parent_matrix(&self, id: u64) -> Mat4 {
        self.chain_matrix(&self.ancestry(id)[1..])
    }

    /// Whether `id` shows: it and every group above it are visible.
    pub fn shown(&self, id: u64) -> bool {
        self.get(id).is_some()
            && self
                .ancestry(id)
                .iter()
                .all(|a| self.get(*a).is_none_or(|o| o.visible))
    }

    /// The group (or object) at the top of `id`'s chain. A damaged chain
    /// that loops tops out where it joins the loop: each object in a loop
    /// is its own top (and keeps its bead).
    pub fn top_level(&self, id: u64) -> u64 {
        let last = *self.ancestry(id).last().expect("not empty");
        // The chain stopped short of a parent only because of a loop.
        self.parent_of(last).unwrap_or(last)
    }

    /// Every object's world matrix, whether it shows and its top-level
    /// object, in one pass: what `world_matrix`, `shown` and `top_level`
    /// give, bit for bit, without their scans. For per-frame use.
    pub fn layout(&self) -> Layout {
        let n = self.objects.len();
        let mut index = HashMap::with_capacity(n);
        for (i, o) in self.objects.iter().enumerate() {
            index.entry(o.id).or_insert(i);
        }
        // Each object's parent, as `parent_of` sees it.
        let up: Vec<Option<usize>> = self
            .objects
            .iter()
            .map(|o| {
                o.parent
                    .filter(|p| *p != o.id)
                    .and_then(|p| index.get(&p).copied())
            })
            .collect();
        let own = |i: usize| self.objects[i].at.matrix();
        let mut world = vec![Mat4::IDENTITY; n];
        let mut shown = vec![false; n];
        let mut top = vec![0u64; n];
        // 0 not yet, 1 on this walk, 2 done.
        let mut state = vec![0u8; n];
        let mut path = Vec::new();
        for start in 0..n {
            // Up to something done, the top, or a loop.
            path.clear();
            let mut cur = Some(start);
            let mut looped = None;
            while let Some(c) = cur {
                match state[c] {
                    2 => break,
                    1 => {
                        looped = path.iter().position(|p| *p == c);
                        break;
                    }
                    _ => {
                        state[c] = 1;
                        path.push(c);
                        cur = up[c];
                    }
                }
            }
            let mut rest = path.len();
            // A loop's members: their own tops, each matrix its own chain
            // round the loop.
            if let Some(at) = looped {
                for &m in &path[at..] {
                    let mut chain = vec![m];
                    while let Some(p) = up[*chain.last().expect("not empty")]
                        && !chain.contains(&p)
                    {
                        chain.push(p);
                    }
                    world[m] = top_down(chain.iter().rev().map(|c| own(*c)));
                    shown[m] = chain.iter().all(|c| self.objects[*c].visible);
                    top[m] = self.objects[m].id;
                }
                rest = at;
            }
            // The rest, from the top down.
            for &i in path[..rest].iter().rev() {
                let o = &self.objects[i];
                match up[i] {
                    Some(p) => {
                        world[i] = world[p] * own(i);
                        shown[i] = shown[p] && o.visible;
                        top[i] = top[p];
                    }
                    None => {
                        world[i] = own(i);
                        shown[i] = o.visible;
                        top[i] = o.id;
                    }
                }
            }
            for &i in &path {
                state[i] = 2;
            }
        }
        Layout {
            index,
            world,
            shown,
            top,
        }
    }

    /// The objects directly in group `id`, in scene order.
    pub fn children(&self, id: u64) -> Vec<u64> {
        self.objects
            .iter()
            .filter(|o| o.parent == Some(id) && o.id != id)
            .map(|o| o.id)
            .collect()
    }

    /// Everything under `id`, nearest first (each level in scene order);
    /// each once, even in a cycle.
    pub fn descendants(&self, id: u64) -> Vec<u64> {
        let mut kids: HashMap<u64, Vec<u64>> = HashMap::new();
        for o in &self.objects {
            if let Some(p) = o.parent
                && p != o.id
            {
                kids.entry(p).or_default().push(o.id);
            }
        }
        let mut seen = HashSet::from([id]);
        let mut out: Vec<u64> = Vec::new();
        let mut i = 0;
        let mut at = id;
        loop {
            for c in kids.get(&at).into_iter().flatten() {
                if seen.insert(*c) {
                    out.push(*c);
                }
            }
            let Some(&next) = out.get(i) else {
                return out;
            };
            i += 1;
            at = next;
        }
    }

    /// Removes `id` and everything under it.
    pub fn remove(&mut self, id: u64) {
        let mut gone = self.descendants(id);
        gone.push(id);
        self.objects.retain(|o| !gone.contains(&o.id));
    }

    /// Copies `id` and everything under it, with new ids and the same
    /// structure; the copy sits beside the original, 1 along x. Returns the
    /// copy of `id`.
    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let top = self.get(id)?.clone();
        let mut copies = vec![top];
        for d in self.descendants(id) {
            copies.extend(self.get(d).cloned());
        }
        let ids: Vec<(u64, u64)> = copies
            .iter()
            .enumerate()
            .map(|(i, o)| (o.id, self.next_id + i as u64))
            .collect();
        self.next_id += copies.len() as u64;
        for (i, o) in copies.iter_mut().enumerate() {
            o.id = ids[i].1;
            if i > 0 {
                o.parent = o
                    .parent
                    .and_then(|p| ids.iter().find(|(old, _)| *old == p).map(|(_, n)| *n));
            }
        }
        let new = &mut copies[0];
        new.name = format!("{} copy", new.name);
        new.at.pos.x += 1.0;
        let new = new.id;
        self.objects.extend(copies);
        Some(new)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("scene serializes")
    }

    pub fn from_json(s: &str) -> Result<Scene, SceneError> {
        let v: serde_json::Value =
            serde_json::from_str(s).map_err(|e| SceneError::Damaged(e.to_string()))?;
        if let Some(ver) = v.get("version").and_then(|x| x.as_u64())
            && ver > 6
        {
            return Err(SceneError::NewerVersion(ver.min(u64::from(u32::MAX)) as u32));
        }
        let mut sc: Scene =
            serde_json::from_value(v).map_err(|e| SceneError::Damaged(e.to_string()))?;
        sc.version = 6;
        let min_next = sc.objects.iter().map(|o| o.id + 1).max().unwrap_or(0);
        sc.next_id = sc.next_id.max(min_next);
        Ok(sc)
    }
}

pub fn new_scene() -> Scene {
    let mut s = Scene {
        version: 6,
        name: "Untitled scene".to_string(),
        objects: Vec::new(),
        camera: Camera::look_at(Vec3::new(0.0, 2.2, 7.0), Vec3::new(0.0, 1.0, 0.0), 45.0),
        sky: Sky::default(),
        render_size: (1920, 1080),
        quality: Quality::Good,
        effects: Effects::default(),
        next_id: 1,
    };
    let sand = presets::preset("Sand").expect("Sand preset");
    s.add(ObjectKind::Shape(Shape::Ground), Transform::default(), sand);
    let chrome = presets::preset("Chrome").expect("Chrome preset");
    let at = Transform {
        pos: Vec3::new(0.0, 1.0, 0.0),
        ..Transform::default()
    };
    s.add(ObjectKind::Shape(Shape::Sphere), at, chrome);
    s
}

#[cfg(test)]
mod tests;
