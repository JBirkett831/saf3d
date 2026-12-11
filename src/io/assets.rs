//! Pictures, SVGs and models a scene uses, kept in one folder beside the scenes.
//! Files are named by content (`<hash>-<length>.<ext>`), written once and
//! never changed, so scenes only need to remember the name.

use std::{
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, SystemTime},
};

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Sets the asset folder. The first call wins.
pub fn init(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// The asset folder (the default data folder's `assets` if `init` wasn't
/// called; in tests, always a temp folder, never the owner's).
pub fn dir() -> PathBuf {
    #[cfg(not(test))]
    let fallback = || super::Store::default_root().join("assets");
    #[cfg(test)]
    let fallback = || test_path().clone();
    DIR.get_or_init(fallback).clone()
}

/// FNV-1a, 64 bits. Written out so names stay stable across Rust versions.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Keeps `bytes` in the asset folder and returns the file name.
pub fn put(bytes: &[u8], ext: &str) -> io::Result<String> {
    if !is_asset_ext(ext) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad extension"));
    }
    let name = format!("{:016x}-{}.{ext}", fnv1a(bytes), bytes.len());
    let dir = dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(&name);
    if path.exists() {
        // In use again: young again, so a sweep (this drop's or another's)
        // doesn't take it before the scene that uses it is kept.
        touch(&name)?;
    } else {
        super::png::write_atomic(&path, bytes)?;
    }
    Ok(name)
}

/// Makes asset `name` young again, so no sweep (this drop's or another's)
/// takes it for 7 days: for an asset an open scene, or one of its undo
/// steps, names. A missing one is left missing.
pub fn touch(name: &str) -> io::Result<()> {
    let p = path(name).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    std::fs::File::options()
        .append(true)
        .open(p)?
        .set_modified(SystemTime::now())
}

/// The kinds of file kept: logos, pictures and terrain heights, models.
fn is_asset_ext(ext: &str) -> bool {
    matches!(ext, "svg" | "png" | "obj" | "glb" | "gltf")
}

/// `<16 hex>-<digits>.<svg|png|obj|glb|gltf>`: no folders, no `..`.
fn is_asset_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let Some((hash, len)) = stem.split_once('-') else {
        return false;
    };
    is_asset_ext(ext)
        && hash.len() == 16
        && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && !len.is_empty()
        && len.bytes().all(|b| b.is_ascii_digit())
}

/// The file for asset `name`; `None` if it isn't an asset name or is missing.
pub fn path(name: &str) -> Option<PathBuf> {
    if !is_asset_name(name) {
        return None;
    }
    let p = dir().join(name);
    p.is_file().then_some(p)
}

/// The text of every scene folder's scene.json, including `.old` and
/// `.tmp.*` folders mid-save, plus `presets.json`. `None` if any can't be
/// read (or a scene's isn't there yet): it might name any asset.
fn scene_texts(store_root: &Path) -> Option<Vec<String>> {
    let mut texts = Vec::new();
    match std::fs::read_dir(store_root.join("scenes")) {
        Ok(rd) => {
            for e in rd {
                let e = e.ok()?;
                if e.file_type().ok()?.is_dir() {
                    texts.push(std::fs::read_to_string(e.path().join("scene.json")).ok()?);
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return None,
    }
    // User presets keep whole materials, textures included (R78).
    match std::fs::read_to_string(store_root.join("presets.json")) {
        Ok(t) => texts.push(t),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return None,
    }
    Some(texts)
}

/// Removes assets older than `older_than` that no kept scene or user
/// preset names. Returns how many it removed. If any scene or the presets
/// can't be read, it removes nothing.
pub fn sweep(store_root: &Path, older_than: Duration) -> usize {
    let Ok(rd) = std::fs::read_dir(dir()) else {
        return 0;
    };
    let Some(scenes) = scene_texts(store_root) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !is_asset_name(&name) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > older_than));
        if old
            && !scenes.iter().any(|s| s.contains(&name))
            && std::fs::remove_file(e.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// For tests: the asset folder becomes one temp folder, made once and kept.
#[cfg(test)]
pub fn test_dir() {
    init(test_path().clone());
}

#[cfg(test)]
fn test_path() -> &'static PathBuf {
    static T: OnceLock<PathBuf> = OnceLock::new();
    T.get_or_init(|| tempfile::tempdir().expect("tempdir").keep())
}

/// For tests: makes file `p` `secs` seconds old.
#[cfg(test)]
pub(crate) fn age(p: &Path, secs: i64) {
    use rustix::fs::{AtFlags, CWD, Timespec, Timestamps, utimensat};
    let t = Timespec {
        tv_sec: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
            - secs,
        tv_nsec: 0,
    };
    let ts = Timestamps {
        last_access: t,
        last_modification: t,
    };
    utimensat(CWD, p, &ts, AtFlags::empty()).unwrap();
}

/// Sweeps share the test asset folder: one at a time, so one test's sweep
/// can't take another's aged assets.
#[cfg(test)]
pub(crate) static SWEEPS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn name_ok(n: &str) -> bool {
        let (h, rest) = n.split_once('-').unwrap();
        let (len, ext) = rest.split_once('.').unwrap();
        h.len() == 16
            && h.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            && !len.is_empty()
            && len.bytes().all(|b| b.is_ascii_digit())
            && ext == "png"
    }

    #[test]
    fn put_is_content_addressed() {
        test_dir();
        let a = put(b"hello", "png").unwrap();
        assert_eq!(a, put(b"hello", "png").unwrap());
        assert!(name_ok(&a), "{a}");
        assert!(a.contains("-5."));
        assert_ne!(a, put(b"hellp", "png").unwrap());
        assert_eq!(std::fs::read(path(&a).unwrap()).unwrap(), b"hello");
    }

    #[test]
    fn put_keeps_models_and_refuses_other_kinds() {
        test_dir();
        for ext in ["obj", "glb", "gltf"] {
            let n = put(format!("model {ext}").as_bytes(), ext).unwrap();
            assert!(n.ends_with(&format!(".{ext}")), "{n}");
            assert!(path(&n).is_some(), "{n}");
        }
        for ext in ["jpg", "mtl", "", "png/x"] {
            assert!(put(b"x", ext).is_err(), "{ext}");
        }
        assert_eq!(path("0000000000000000-1.mtl"), None);
    }

    #[test]
    fn path_refuses_odd_names() {
        test_dir();
        assert_eq!(path("../x.png"), None);
        assert_eq!(path("a/b.png"), None);
        assert_eq!(path("zz.png"), None);
        assert_eq!(path("0000000000000000-1.png"), None, "missing file");
    }

    #[test]
    fn sweep_keeps_referenced_and_young() {
        test_dir();
        let _one = SWEEPS.lock().unwrap_or_else(|e| e.into_inner());
        let day = 86_400;
        let kept = put(b"referenced asset", "svg").unwrap();
        let gone = put(b"old unnamed asset", "svg").unwrap();
        let young = put(b"young unnamed asset", "svg").unwrap();
        for n in [&kept, &gone] {
            age(&path(n).unwrap(), 10 * day);
        }
        age(&path(&young).unwrap(), day);
        // Kept long ago and added again (an unsaved scene uses it now):
        // putting it again makes it young, so the sweep spares it.
        let again = put(b"old asset added again", "svg").unwrap();
        age(&path(&again).unwrap(), 10 * day);
        assert_eq!(put(b"old asset added again", "svg").unwrap(), again);
        let root = tempfile::tempdir().unwrap();
        let sd = root.path().join("scenes/1abc");
        std::fs::create_dir_all(&sd).unwrap();
        std::fs::write(sd.join("scene.json"), format!("{{\"asset\": \"{kept}\"}}")).unwrap();
        let n = sweep(root.path(), Duration::from_secs(7 * 86_400));
        assert!(n >= 1);
        assert!(path(&kept).is_some());
        assert!(path(&young).is_some());
        assert!(path(&again).is_some(), "added again: young");
        assert!(path(&gone).is_none());
    }

    /// A scene folder whose scene.json can't be read (mid-save, or
    /// damaged) may name any asset: the sweep keeps everything.
    #[test]
    fn sweep_keeps_all_if_a_scene_is_unreadable() {
        test_dir();
        let day = 86_400;
        let week = Duration::from_secs(7 * day as u64);
        let mk = |sub: &str| {
            let root = tempfile::tempdir().unwrap();
            let ok = root.path().join("scenes/1abc");
            std::fs::create_dir_all(&ok).unwrap();
            std::fs::write(ok.join("scene.json"), "{}").unwrap();
            std::fs::create_dir_all(root.path().join("scenes").join(sub)).unwrap();
            root
        };
        let _one = SWEEPS.lock().unwrap_or_else(|e| e.into_inner());
        // (scene folder, scene.json is there but unreadable)
        let cases = [
            ("2def", true),
            ("2def.old", true),
            ("2def.tmp.1.0", true),
            ("3fed", false),
            ("3fed.tmp.1.0", false),
        ];
        for (sub, unreadable) in cases {
            let a = put(format!("asset of {sub}").as_bytes(), "svg").unwrap();
            age(&path(&a).unwrap(), 10 * day);
            let root = mk(sub);
            if unreadable {
                // A folder where scene.json should be: reading it fails.
                let sd = root.path().join("scenes").join(sub);
                std::fs::create_dir_all(sd.join("scene.json")).unwrap();
            }
            assert_eq!(sweep(root.path(), week), 0, "{sub}");
            assert!(path(&a).is_some(), "{sub}: kept");
        }
    }

    /// A texture kept only in a user preset (R78) survives the sweep, and
    /// a presets.json that can't be read keeps everything.
    #[test]
    fn sweep_keeps_preset_textures() {
        test_dir();
        let _one = SWEEPS.lock().unwrap_or_else(|e| e.into_inner());
        let week = Duration::from_secs(7 * 86_400);
        let a = put(b"texture kept in a preset", "png").unwrap();
        age(&path(&a).unwrap(), 10 * 86_400);
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("presets.json"),
            format!("[{{\"texture\": {{\"asset\": \"{a}\"}}}}]"),
        )
        .unwrap();
        sweep(root.path(), week);
        assert!(path(&a).is_some(), "named by a preset: kept");

        let b = put(b"texture beside an unreadable preset file", "png").unwrap();
        age(&path(&b).unwrap(), 10 * 86_400);
        let root = tempfile::tempdir().unwrap();
        // A folder where presets.json should be: reading it fails.
        std::fs::create_dir_all(root.path().join("presets.json")).unwrap();
        assert_eq!(sweep(root.path(), week), 0);
        assert!(path(&b).is_some(), "presets unreadable: kept");
    }

    /// Tests never see the real data folder, even without `test_dir`.
    #[test]
    fn test_builds_never_use_the_real_folder() {
        let d = dir();
        assert!(d.starts_with(std::env::temp_dir()), "{}", d.display());
        assert_ne!(d, super::super::Store::default_root().join("assets"));
    }
}
