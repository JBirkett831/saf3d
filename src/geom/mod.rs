//! 2D and 3D geometry built from text, logos and pictures.

pub mod bvh;
pub mod extrude;
pub mod outline;
pub mod picture;

pub use bvh::Bvh;
pub use picture::Picture;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use glam::{Vec2, Vec3};

use crate::io::assets;
use crate::mesh::Mesh;
use crate::scene::{ObjectKind, Scene, Shape};

/// What the tracer, the preview and export see of an object.
#[derive(Clone, Debug)]
pub enum Geom {
    Prim(Shape),
    Mesh(Arc<MeshGeom>),
    Picture(Arc<PictureGeom>),
}

/// An extruded text or logo, in object space.
#[derive(Debug)]
pub struct MeshGeom {
    pub mesh: Mesh,
    pub bvh: Bvh,
    /// The cache key: FNV-1a of the kind's JSON.
    pub key: u64,
}

/// A picture quad in the XY plane at z = 0, `half` its half-size.
#[derive(Debug)]
pub struct PictureGeom {
    pub pic: Picture,
    pub half: Vec2,
    pub key: u64,
}

impl PictureGeom {
    /// Texture coordinates of object-space point `local`: u across, v down.
    pub fn uv(&self, local: Vec3) -> (f32, f32) {
        (
            (local.x / self.half.x + 1.0) * 0.5,
            (1.0 - local.y / self.half.y) * 0.5,
        )
    }

    /// Linear RGB and alpha of the picture at `local`.
    pub fn texel_at(&self, local: Vec3) -> [f32; 4] {
        let (u, v) = self.uv(local);
        self.pic.texel(u, v)
    }
}

/// The geometry cache holds at most this many texts, logos and pictures.
const CACHE_MAX: usize = 32;

/// Key → (last use, geometry).
struct Cache {
    map: HashMap<u64, (u64, Geom)>,
    clock: u64,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with_cache<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let c = guard.get_or_insert_with(|| Cache {
        map: HashMap::new(),
        clock: 0,
    });
    c.clock += 1;
    f(c)
}

/// The geometry of `kind`: `None` for lights, and for a logo or picture
/// whose asset is missing or can't be read. Texts, logos and pictures are
/// built once and cached by FNV-1a of the kind's JSON; the cache keeps the
/// 32 most recently used.
pub fn geom_of(kind: &ObjectKind) -> Option<Geom> {
    match kind {
        ObjectKind::Shape(s) => return Some(Geom::Prim(*s)),
        ObjectKind::Light(_) => return None,
        _ => {}
    }
    let key = assets::fnv1a(serde_json::to_string(kind).ok()?.as_bytes());
    let hit = with_cache(|c| {
        let now = c.clock;
        c.map.get_mut(&key).map(|e| {
            e.0 = now;
            e.1.clone()
        })
    });
    if hit.is_some() {
        return hit;
    }
    // Built outside the lock: a long text or logo mustn't hold up others.
    let g = build(kind, key)?;
    with_cache(|c| {
        c.map.insert(key, (c.clock, g.clone()));
        while c.map.len() > CACHE_MAX {
            let oldest = c.map.iter().min_by_key(|(_, e)| e.0).map(|(k, _)| *k);
            if let Some(k) = oldest {
                c.map.remove(&k);
            }
        }
    });
    Some(g)
}

fn build(kind: &ObjectKind, key: u64) -> Option<Geom> {
    let mesh = |mesh: Mesh| {
        let bvh = Bvh::new(&mesh);
        Geom::Mesh(Arc::new(MeshGeom { mesh, bvh, key }))
    };
    let read = |name: &str| std::fs::read(assets::path(name)?).ok();
    Some(match kind {
        ObjectKind::Text(t) => mesh(extrude::extrude(
            &outline::text_outline(t),
            t.depth,
            t.front,
            t.back,
        )),
        ObjectKind::Logo(l) => {
            let svg = outline::svg_outline(&read(&l.asset)?).ok()?;
            mesh(extrude::extrude(&svg.outline, l.depth, l.front, l.back))
        }
        ObjectKind::Picture(p) => {
            let pic = Picture::decode(&read(&p.asset)?)?;
            let a = pic.aspect();
            let half = if a >= 1.0 {
                Vec2::new(1.0, 1.0 / a)
            } else {
                Vec2::new(a, 1.0)
            };
            Geom::Picture(Arc::new(PictureGeom { pic, half, key }))
        }
        ObjectKind::Shape(_) | ObjectKind::Light(_) => return None,
    })
}

/// Whether a logo or picture in `scene` (shown or hidden) names an asset
/// that isn't in the asset folder.
pub fn missing_assets(scene: &Scene) -> bool {
    scene.objects.iter().any(|o| match &o.kind {
        ObjectKind::Logo(l) => assets::path(&l.asset).is_none(),
        ObjectKind::Picture(p) => assets::path(&p.asset).is_none(),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::TextSpec;

    fn text(s: &str) -> ObjectKind {
        ObjectKind::Text(TextSpec {
            text: s.to_string(),
            ..TextSpec::default()
        })
    }

    #[test]
    fn same_kind_shares_one_geometry() {
        let (Some(Geom::Mesh(a)), Some(Geom::Mesh(b))) =
            (geom_of(&text("cache me")), geom_of(&text("cache me")))
        else {
            panic!("text is a mesh");
        };
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!a.mesh.tri.is_empty());
        let Some(Geom::Mesh(c)) = geom_of(&text("cache me too")) else {
            panic!()
        };
        assert_ne!(a.key, c.key);
        assert!(matches!(
            geom_of(&ObjectKind::Shape(Shape::Cube)),
            Some(Geom::Prim(Shape::Cube))
        ));
    }

    #[test]
    fn picture_quad_keeps_the_aspect() {
        assets::test_dir();
        let png = crate::io::png::encode_png(4, 2, &[200u8; 32]);
        let asset = assets::put(&png, "png").unwrap();
        let kind = ObjectKind::Picture(crate::scene::PictureSpec { asset, aspect: 2.0 });
        let Some(Geom::Picture(p)) = geom_of(&kind) else {
            panic!("a picture")
        };
        assert_eq!(p.half, Vec2::new(1.0, 0.5));
        assert_eq!(p.uv(Vec3::new(-1.0, 0.5, 0.0)), (0.0, 0.0));
        assert_eq!(p.uv(Vec3::new(1.0, -0.5, 0.0)), (1.0, 1.0));
    }
}
