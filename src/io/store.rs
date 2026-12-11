//! Kept scenes: saved by the app so the owner never handles project files.
//! One folder per scene: `scenes/<id>/scene.json` and `thumb.png`.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use super::png::{decode_png, encode_png};
use crate::{
    scene::{Scene, SceneError},
    trace::Frame,
};

/// How many kept scenes the gallery shows.
pub const RECENT: usize = 24;
const THUMB_W: u32 = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Id(pub String);

impl Id {
    /// Only names this store makes (hex and dashes), so an id can never
    /// point outside the scenes folder.
    pub(super) fn valid(&self) -> bool {
        !self.0.is_empty() && self.0.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub id: Id,
    pub name: String,
    pub changed: SystemTime,
}

/// Holding a kept scene open (see [`Store::claim`]).
pub struct Claim {
    _file: std::fs::File,
}

/// Saves made by this process (names scratch folders apart).
static SAVES: AtomicU64 = AtomicU64::new(0);
/// One swap of a saved folder at a time.
static SWAP: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    /// The data folder (scenes and user presets live under it).
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn dir(&self, id: &Id, suffix: &str) -> PathBuf {
        self.root.join("scenes").join(format!("{}{suffix}", id.0))
    }

    /// `$XDG_DATA_HOME/saf3d` (else `~/.local/share/saf3d`).
    pub fn default_root() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            })
            .join("saf3d")
    }

    fn scenes(&self) -> PathBuf {
        self.root.join("scenes")
    }

    /// A new scene's id (nothing is written until it's saved).
    pub fn create(&self) -> Id {
        use std::hash::{BuildHasher, Hasher};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(now.as_nanos());
        h.write_u32(std::process::id());
        Id(format!("{:x}-{:016x}", now.as_millis(), h.finish()))
    }

    /// Keep `scene` as `id`, with `thumb` (the last finished render) scaled
    /// to 256 px wide; without one the previous thumbnail stays. Written
    /// into a scratch folder of its own, then swapped in (one swap at a
    /// time), so a crash or a second save leaves either the old scene or
    /// the new one, never half.
    pub fn save(&self, id: &Id, scene: &Scene, thumb: Option<&Frame>) -> io::Result<()> {
        if !id.valid() {
            return Err(io::Error::other("bad scene id"));
        }
        let n = SAVES.fetch_add(1, Ordering::Relaxed);
        let me = std::process::id();
        let (main, old) = (self.dir(id, ""), self.dir(id, ".old"));
        let tmp = self.dir(id, &format!(".tmp.{me}.{n}"));
        self.clear_stale(id, me);
        std::fs::create_dir_all(&tmp)?;
        let r = self.fill(&tmp, id, scene, thumb).and_then(|()| {
            let _swap = SWAP.lock().unwrap_or_else(|e| e.into_inner());
            if main.exists() {
                if old.exists() {
                    std::fs::remove_dir_all(&old)?;
                }
                std::fs::rename(&main, &old)?;
            }
            std::fs::rename(&tmp, &main)?;
            if old.exists() {
                std::fs::remove_dir_all(&old)?;
            }
            Ok(())
        });
        if r.is_err() {
            let _ = std::fs::remove_dir_all(&tmp);
        }
        r
    }

    /// Scratch folders left by drops that died mid-save (never this
    /// process's own: one may be filling right now).
    fn clear_stale(&self, id: &Id, me: u32) {
        let Ok(rd) = std::fs::read_dir(self.scenes()) else {
            return;
        };
        let mine = format!("{}.tmp.{me}.", id.0);
        let any = format!("{}.tmp", id.0);
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(&any) && !name.starts_with(&mine) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    fn fill(&self, tmp: &Path, id: &Id, scene: &Scene, thumb: Option<&Frame>) -> io::Result<()> {
        write_synced(&tmp.join("scene.json"), scene.to_json().as_bytes())?;
        match thumb {
            Some(f) => {
                let (w, h, px) = scaled(f, THUMB_W);
                write_synced(&tmp.join("thumb.png"), &encode_png(w, h, &px))?;
            }
            None => {
                if let Some(d) = self.complete(id) {
                    let _ = std::fs::copy(d.join("thumb.png"), tmp.join("thumb.png"));
                }
            }
        }
        Ok(())
    }

    /// Hold scene `id` for this drop: refused while another drop (any
    /// process) holds it. Let go when the claim is dropped.
    pub fn claim(&self, id: &Id) -> io::Result<Claim> {
        if !id.valid() {
            return Err(io::Error::other("bad scene id"));
        }
        std::fs::create_dir_all(self.scenes())?;
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.scenes().join(format!("{}.lock", id.0)))?;
        rustix::fs::flock(&f, rustix::fs::FlockOperation::NonBlockingLockExclusive)
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "open in another drop"))?;
        Ok(Claim { _file: f })
    }

    /// The folder holding the last complete save of `id`.
    fn complete(&self, id: &Id) -> Option<PathBuf> {
        if !id.valid() {
            return None;
        }
        [self.dir(id, ""), self.dir(id, ".old")]
            .into_iter()
            .find(|d| d.join("scene.json").is_file())
    }

    fn read(dir: &Path) -> io::Result<Scene> {
        let text = std::fs::read_to_string(dir.join("scene.json"))?;
        Scene::from_json(&text).map_err(|e: SceneError| io::Error::other(e))
    }

    pub fn load(&self, id: &Id) -> io::Result<Scene> {
        let dir = self
            .complete(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such scene"))?;
        Self::read(&dir)
    }

    /// Kept scenes, last changed first; at most [`RECENT`]. Damaged ones
    /// and ones from a newer version are left out (and left alone).
    pub fn recent(&self) -> Vec<Recent> {
        let Ok(rd) = std::fs::read_dir(self.scenes()) else {
            return Vec::new();
        };
        let mut seen = std::collections::HashSet::new();
        let mut out: Vec<Recent> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let id = Id(name.trim_end_matches(".old").to_string());
                if name.contains(".tmp") || name.ends_with(".lock") || !seen.insert(id.0.clone()) {
                    return None;
                }
                let dir = self.complete(&id)?;
                let scene = Self::read(&dir).ok()?;
                let changed = std::fs::metadata(dir.join("scene.json"))
                    .and_then(|m| m.modified())
                    .unwrap_or(UNIX_EPOCH);
                Some(Recent {
                    id,
                    name: scene.name,
                    changed,
                })
            })
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.changed));
        out.truncate(RECENT);
        out
    }

    /// Throw scene `id` away for good.
    pub fn forget(&self, id: &Id) {
        if !id.valid() {
            return;
        }
        for s in ["", ".old"] {
            let _ = std::fs::remove_dir_all(self.dir(id, s));
        }
        self.clear_stale(id, 0);
        let _ = std::fs::remove_file(self.scenes().join(format!("{}.lock", id.0)));
    }

    /// A small preview of `id`: width, height, sRGB RGBA bytes.
    /// `id` has a thumbnail kept already.
    pub fn has_thumb(&self, id: &Id) -> bool {
        self.complete(id)
            .is_some_and(|d| d.join("thumb.png").is_file())
    }

    pub fn thumb(&self, id: &Id) -> Option<(u32, u32, Vec<u8>)> {
        decode_png(&std::fs::read(self.complete(id)?.join("thumb.png")).ok()?)
    }
}

/// `f` shrunk (box average) to `width` px wide; kept as is if already narrower.
fn scaled(f: &Frame, width: u32) -> (u32, u32, Vec<u8>) {
    if f.w <= width || f.w == 0 {
        return (f.w, f.h, f.rgba.clone());
    }
    let h = (u64::from(f.h) * u64::from(width) / u64::from(f.w)).max(1) as u32;
    let mut out = Vec::with_capacity((width * h * 4) as usize);
    for y in 0..h {
        let y0 = (u64::from(y) * u64::from(f.h) / u64::from(h)) as u32;
        let y1 = ((u64::from(y + 1) * u64::from(f.h) / u64::from(h)) as u32).clamp(y0 + 1, f.h);
        for x in 0..width {
            let x0 = (u64::from(x) * u64::from(f.w) / u64::from(width)) as u32;
            let x1 =
                ((u64::from(x + 1) * u64::from(f.w) / u64::from(width)) as u32).clamp(x0 + 1, f.w);
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * f.w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(f.rgba[i + c]);
                    }
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    (width, h, out)
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::new_scene;

    fn frame(w: u32, h: u32) -> Frame {
        Frame {
            w,
            h,
            rgba: vec![200; (w * h * 4) as usize],
            pass: 1,
            passes: 1,
            progress: 1.0,
            done: true,
        }
    }

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        (dir, s)
    }

    fn set_age(s: &Store, id: &Id, secs: u64) {
        let f = std::fs::File::options()
            .write(true)
            .open(s.dir(id, "").join("scene.json"))
            .unwrap();
        f.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn save_load_round_trip() {
        let (_d, s) = store();
        let id = s.create();
        let mut sc = new_scene();
        sc.name = "Beach".into();
        s.save(&id, &sc, Some(&frame(512, 288))).unwrap();
        assert_eq!(s.load(&id).unwrap(), sc);
        let (w, h, px) = s.thumb(&id).unwrap();
        assert_eq!((w, h), (256, 144));
        assert_eq!(px.len(), 256 * 144 * 4);
        assert_eq!(s.recent()[0].name, "Beach");
    }

    #[test]
    fn interrupted_save_keeps_previous() {
        let (_d, s) = store();
        let id = s.create();
        let sc = new_scene();
        s.save(&id, &sc, None).unwrap();
        // A drop died mid-save: half-written scratch folder.
        let tmp = s.dir(&id, ".tmp.99999.0");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("scene.json"), "{ half").unwrap();
        assert_eq!(s.load(&id).unwrap(), sc);
        assert_eq!(s.recent().len(), 1);
        // Died between the two renames: only `.old` is whole.
        std::fs::rename(s.dir(&id, ""), s.dir(&id, ".old")).unwrap();
        assert_eq!(s.load(&id).unwrap(), sc);
        // The next save clears the stale scratch folder.
        let mut sc2 = sc.clone();
        sc2.name = "Next".into();
        s.save(&id, &sc2, None).unwrap();
        assert!(!tmp.exists());
        assert_eq!(s.load(&id).unwrap(), sc2);
    }

    #[test]
    fn recent_newest_first() {
        let (_d, s) = store();
        let (a, b, c) = (s.create(), s.create(), s.create());
        for (id, n, age) in [(&a, "A", 300), (&b, "B", 500), (&c, "C", 100)] {
            let mut sc = new_scene();
            sc.name = n.into();
            s.save(id, &sc, None).unwrap();
            set_age(&s, id, age);
        }
        let names: Vec<_> = s.recent().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["B", "A", "C"]);
        s.forget(&b);
        assert_eq!(s.recent().len(), 2);
    }

    #[test]
    fn bad_scene_skipped_and_untouched() {
        let (_d, s) = store();
        let good = s.create();
        s.save(&good, &new_scene(), None).unwrap();
        let newer = new_scene()
            .to_json()
            .replace("\"version\": 3", "\"version\": 4");
        let mut files = Vec::new();
        for (i, text) in ["{ not json", newer.as_str()].into_iter().enumerate() {
            let dir = s.root.join("scenes").join(format!("{i}abc"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("scene.json"), text).unwrap();
            files.push((dir.join("scene.json"), text.as_bytes().to_vec()));
        }
        let r = s.recent();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, good);
        for (p, bytes) in files {
            assert_eq!(std::fs::read(p).unwrap(), bytes);
        }
    }

    #[test]
    fn claim_one_drop_only() {
        let (_d, s) = store();
        let id = s.create();
        let c = s.claim(&id).unwrap();
        assert_eq!(
            s.claim(&id).err().map(|e| e.kind()),
            Some(io::ErrorKind::WouldBlock)
        );
        drop(c);
        assert!(s.claim(&id).is_ok());
        assert!(s.claim(&Id("../x".into())).is_err());
    }
}
