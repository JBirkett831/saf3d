//! The editor's own icons (the tools, bulb, scene cube, group, arrows), drawn from small
//! built-in SVGs into alpha masks, coloured when drawn.

use super::text::Raster;

const STROKE: &str = r##"fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round""##;

/// The SVG body for icon `name` (24×24 box).
fn body(name: &str) -> Option<&'static str> {
    Some(match name {
        "move" => {
            "<path d='M12 3v18M3 12h18M12 3l-3 3M12 3l3 3M12 21l-3-3M12 21l3-3M3 12l3-3M3 12l3 3M21 12l-3-3M21 12l-3 3'/>"
        }
        "select" => "<path d='M6 3l13 7.5-5.5 1.5L10.5 18z'/><path d='M13.5 12l4 6'/>",
        "picture" => {
            "<rect x='3' y='5' width='18' height='14' rx='2'/><path d='M3 16l5-5 4 4 3-3 6 6'/><circle cx='16' cy='9' r='1.5'/>"
        }
        "turn" => "<path d='M19 12a7 7 0 1 1-2.05-4.95'/><path d='M19 4.5V8h-3.5'/>",
        "size" => {
            "<rect x='3.5' y='9.5' width='11' height='11' rx='1'/><path d='M9 4.5h10.5V15'/><path d='M13.5 10.5l6-6'/>"
        }
        "camera" => {
            "<rect x='3' y='7' width='13' height='11' rx='2'/><path d='M16 11l5-3v8l-5-3'/>"
        }
        "sun" => {
            "<circle cx='12' cy='12' r='4'/><path d='M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.3 5.3l2.1 2.1M16.6 16.6l2.1 2.1M5.3 18.7l2.1-2.1M16.6 7.4l2.1-2.1'/>"
        }
        "bulb" => {
            "<path d='M9 18.5h6M10 21.5h4'/><path d='M12 2.5a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 2.5z'/>"
        }
        "scene" => {
            "<path d='M12 3l8 4.5v9L12 21l-8-4.5v-9z'/><path d='M12 12l8-4.5M12 12L4 7.5M12 12v9'/>"
        }
        "group" => {
            "<path d='M3 7.5V3h4.5M16.5 3H21v4.5M21 16.5V21h-4.5M7.5 21H3v-4.5'/><circle cx='9.5' cy='9.5' r='3'/><rect x='11.5' y='11.5' width='6' height='6' rx='1'/>"
        }
        "plus" => "<path d='M12 5v14M5 12h14'/>",
        "mountain" => {
            "<path d='M2.5 19.5l6.5-12 4 6.5 2.5-3.5 6 9z'/><path d='M7.2 10.8l1.8 1.2 1.6-1.2'/>"
        }
        "up" => "<path d='M6 15l6-6 6 6'/>",
        "down" => "<path d='M6 9l6 6 6-6'/>",
        "open" => "<path d='M3 7h6l2 2h10v10H3z'/>",
        "close" => "<path d='M7 7l10 10M17 7L7 17'/>",
        _ => return None,
    })
}

/// Icon `name` at `size` px: white, with coverage in alpha.
pub fn load(name: &str, size: u32) -> Option<Raster> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g {STROKE}>{}</g></svg>"#,
        body(name)?
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let k = size as f32 / 24.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    let mut rgba = pixmap.take();
    for p in rgba.as_chunks_mut::<4>().0 {
        *p = [255, 255, 255, p[3]];
    }
    Some(Raster {
        width: size,
        height: size,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws() {
        for n in [
            "move", "select", "picture", "plus", "up", "down", "open", "close", "turn", "size",
            "camera", "sun", "bulb", "scene", "mountain", "group",
        ] {
            let r = load(n, 32).unwrap_or_else(|| panic!("{n}"));
            assert!(
                r.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 128),
                "{n} is blank"
            );
        }
        assert!(load("nope", 32).is_none());
    }
}
