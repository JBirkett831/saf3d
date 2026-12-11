//! The scene model: pure data, no rendering.

pub mod material;
pub mod presets;
pub mod sky;
pub mod terrain;
pub mod text;

use glam::{Mat3, Mat4, Vec3};
pub use material::{Material, Pattern, Rgb};
use serde::{Deserialize, Serialize};
pub use sky::Sky;
use std::fmt;
pub use terrain::{Brush, Style, TerrainLook, TerrainSpec, band_weights};
pub use text::{Align, BEVEL_STYLES, Bevel, BevelStyle, LogoSpec, PictureSpec, TextSpec};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Sphere,
    Cube,
    Cylinder,
    Cone,
    Torus { minor: f32 },
    Pyramid,
    Disc,
    Square,
    Ground,
    Water,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointLight {
    pub colour: Rgb,
    pub strength: f32,
    pub range: f32,
}

// A terrain carries three materials; objects are few, so the size is fine.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ObjectKind {
    Shape(Shape),
    Light(PointLight),
    Text(TextSpec),
    Logo(LogoSpec),
    Picture(PictureSpec),
    Terrain(TerrainSpec),
}

impl ObjectKind {
    /// Everything but a light has a surface and a material.
    pub fn is_body(&self) -> bool {
        !matches!(self, ObjectKind::Light(_))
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
    next_id: u64,
}

impl Scene {
    /// The asset files its objects name: logos, pictures and terrain
    /// heights (shown or hidden).
    pub fn asset_names(&self) -> impl Iterator<Item = &str> {
        self.objects.iter().filter_map(|o| match &o.kind {
            ObjectKind::Logo(l) => Some(l.asset.as_str()),
            ObjectKind::Picture(p) => Some(p.asset.as_str()),
            ObjectKind::Terrain(t) => Some(t.heights.as_str()),
            _ => None,
        })
    }

    pub fn add(&mut self, kind: ObjectKind, at: Transform, material: Material) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let name = match &kind {
            ObjectKind::Shape(Shape::Torus { .. }) => "Torus".to_string(),
            ObjectKind::Shape(s) => format!("{s:?}"),
            ObjectKind::Light(_) => "Light".to_string(),
            ObjectKind::Text(_) => "Text".to_string(),
            ObjectKind::Logo(_) => "Logo".to_string(),
            ObjectKind::Picture(_) => "Picture".to_string(),
            ObjectKind::Terrain(_) => "Terrain".to_string(),
        };
        self.objects.push(Object {
            id,
            name,
            kind,
            at,
            material,
            visible: true,
        });
        id
    }

    pub fn get(&self, id: u64) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.objects.retain(|o| o.id != id);
    }

    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let mut o = self.get(id)?.clone();
        o.id = self.next_id;
        self.next_id += 1;
        o.name = format!("{} copy", o.name);
        o.at.pos.x += 1.0;
        let new = o.id;
        self.objects.push(o);
        Some(new)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("scene serializes")
    }

    pub fn from_json(s: &str) -> Result<Scene, SceneError> {
        let v: serde_json::Value =
            serde_json::from_str(s).map_err(|e| SceneError::Damaged(e.to_string()))?;
        if let Some(ver) = v.get("version").and_then(|x| x.as_u64())
            && ver > 3
        {
            return Err(SceneError::NewerVersion(ver.min(u64::from(u32::MAX)) as u32));
        }
        let mut sc: Scene =
            serde_json::from_value(v).map_err(|e| SceneError::Damaged(e.to_string()))?;
        sc.version = 3;
        let min_next = sc.objects.iter().map(|o| o.id + 1).max().unwrap_or(0);
        sc.next_id = sc.next_id.max(min_next);
        Ok(sc)
    }
}

pub fn new_scene() -> Scene {
    let mut s = Scene {
        version: 3,
        name: "Untitled scene".to_string(),
        objects: Vec::new(),
        camera: Camera::look_at(Vec3::new(0.0, 2.2, 7.0), Vec3::new(0.0, 1.0, 0.0), 45.0),
        sky: Sky::default(),
        render_size: (1920, 1080),
        quality: Quality::Good,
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
