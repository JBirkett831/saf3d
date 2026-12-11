use std::{io, path::Path};

use super::material::{Material, Pattern, Rgb, srgb_hex};

#[allow(clippy::too_many_arguments)]
fn m(
    name: &str,
    c: u32,
    c2: u32,
    pattern: Pattern,
    scale: f32,
    gloss: f32,
    shine: f32,
    mirror: f32,
    clear: f32,
    bend: f32,
    bump: f32,
    metal: bool,
) -> Material {
    let colour: Rgb = srgb_hex(c);
    Material {
        name: name.to_string(),
        colour,
        colour2: srgb_hex(c2),
        pattern,
        pattern_scale: scale,
        gloss,
        shine,
        mirror,
        clear,
        bend,
        bump,
        metal,
        blur: 0.0,
        texture: None,
        layers: Vec::new(),
        volume: None,
    }
}

/// The built-in material presets, in menu order.
pub fn builtin_presets() -> Vec<Material> {
    use Pattern::*;
    vec![
        m(
            "Chrome", 0xf4f4f6, 0xf4f4f6, None, 1.0, 1.0, 400.0, 0.9, 0.0, 1.5, 0.0, true,
        ),
        m(
            "Gold", 0xffc850, 0xffc850, None, 1.0, 0.9, 200.0, 0.6, 0.0, 1.5, 0.0, true,
        ),
        m(
            "Brass", 0xd4a843, 0xb08a30, Noise, 6.0, 0.8, 120.0, 0.4, 0.0, 1.5, 0.05, true,
        ),
        m(
            "Copper", 0xd9805a, 0xb5603c, Noise, 5.0, 0.8, 150.0, 0.45, 0.0, 1.5, 0.05, true,
        ),
        m(
            "Glass", 0xf2fbff, 0xf2fbff, None, 1.0, 1.0, 300.0, 0.08, 0.95, 1.5, 0.0, false,
        ),
        m(
            "Water", 0x3a8fb7, 0x6cc0dd, Noise, 3.0, 1.0, 250.0, 0.2, 0.9, 1.33, 0.15, false,
        ),
        m(
            "Ice", 0xcfeeff, 0xe8f8ff, Noise, 2.0, 0.9, 200.0, 0.1, 0.8, 1.31, 0.05, false,
        ),
        m(
            "Marble", 0xf0ede6, 0x555a66, Marble, 1.5, 0.7, 120.0, 0.12, 0.0, 1.5, 0.0, false,
        ),
        m(
            "Wood", 0xb9783c, 0x7a4624, Wood, 1.0, 0.3, 40.0, 0.0, 0.0, 1.5, 0.05, false,
        ),
        m(
            "Plastic", 0xd42a2a, 0xd42a2a, None, 1.0, 0.8, 80.0, 0.05, 0.0, 1.5, 0.0, false,
        ),
        m(
            "Rubber", 0x2a2a2c, 0x2a2a2c, None, 1.0, 0.1, 10.0, 0.0, 0.0, 1.5, 0.0, false,
        ),
        m(
            "Rock", 0x8a8780, 0x55524c, Stone, 2.0, 0.1, 15.0, 0.0, 0.0, 1.5, 0.5, false,
        ),
        m(
            "Sand", 0xd9c08a, 0xc4a870, Noise, 8.0, 0.05, 10.0, 0.0, 0.0, 1.5, 0.2, false,
        ),
        m(
            "Snow", 0xf6f8fb, 0xdde6f0, Noise, 6.0, 0.3, 30.0, 0.0, 0.0, 1.5, 0.15, false,
        ),
        m(
            "Grass", 0x4a8a2e, 0x2f6a1c, Noise, 10.0, 0.05, 10.0, 0.0, 0.0, 1.5, 0.3, false,
        ),
        m(
            "Checker", 0x000000, 0xffffff, Checker, 1.0, 0.4, 60.0, 0.0, 0.0, 1.5, 0.0, false,
        ),
    ]
}

pub fn preset(name: &str) -> Option<Material> {
    builtin_presets().into_iter().find(|p| p.name == name)
}

const USER_FILE: &str = "presets.json";

/// Materials the owner kept, from `<root>/presets.json`. Missing or damaged: none.
pub fn user_presets(root: &Path) -> Vec<Material> {
    read_user(root).unwrap_or_default()
}

fn read_user(root: &Path) -> io::Result<Vec<Material>> {
    match std::fs::read_to_string(root.join(USER_FILE)) {
        Ok(t) => serde_json::from_str(&t).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Keep `m` as a user preset; one with the same name is replaced. A damaged
/// file is an error and is left as it is.
pub fn save_user_preset(root: &Path, m: &Material) -> io::Result<()> {
    use std::io::Write;
    let mut all = read_user(root)?;
    match all.iter_mut().find(|p| p.name == m.name) {
        Some(p) => *p = m.clone(),
        None => all.push(m.clone()),
    }
    std::fs::create_dir_all(root)?;
    let tmp = root.join(format!("{USER_FILE}.tmp.{}", std::process::id()));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(serde_json::to_string_pretty(&all)?.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, root.join(USER_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_preset_replace_by_name() {
        let dir = tempfile::tempdir().unwrap();
        assert!(user_presets(dir.path()).is_empty());
        let mut a = preset("Gold").unwrap();
        a.name = "Mine".into();
        save_user_preset(dir.path(), &a).unwrap();
        let mut other = preset("Rock").unwrap();
        other.name = "Other".into();
        save_user_preset(dir.path(), &other).unwrap();
        a.gloss = 0.123;
        save_user_preset(dir.path(), &a).unwrap();
        let got = user_presets(dir.path());
        assert_eq!(got.len(), 2);
        assert_eq!(got.iter().find(|m| m.name == "Mine"), Some(&a));
        // Damaged file: read as none, and never overwritten.
        std::fs::write(dir.path().join("presets.json"), "{ nope").unwrap();
        assert!(user_presets(dir.path()).is_empty());
        assert!(save_user_preset(dir.path(), &a).is_err());
        assert_eq!(
            std::fs::read(dir.path().join("presets.json")).unwrap(),
            b"{ nope"
        );
    }
}
