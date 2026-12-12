use super::{balls::*, build::build, scene::*};
use crate::{
    editor::*,
    io::store::Store,
    scene::{
        Brush, Mapping, Material, ObjectKind, Pattern, PictureSpec, Shape, Style, TerrainSpec,
        TextSpec,
    },
    trace::Frame,
};
use std::time::{Duration, Instant};

const WIN: (f32, f32) = (800.0, 600.0);

fn ed() -> (Editor, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    e.on(Input::Resize(WIN), None);
    (e, dir)
}

fn open() -> (Editor, tempfile::TempDir) {
    let (mut e, d) = ed();
    e.new_scene_here();
    (e, d)
}

fn sphere(e: &Editor) -> u64 {
    shape_id(e, Shape::Sphere)
}

fn shape_id(e: &Editor, s: Shape) -> u64 {
    e.scene
        .as_ref()
        .unwrap()
        .objects
        .iter()
        .find(|o| o.kind == ObjectKind::Shape(s))
        .unwrap()
        .id
}

fn texts(s: &Scene<Target>) -> Vec<String> {
    s.items
        .iter()
        .filter_map(|i| match i {
            Item::Label { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn has(s: &Scene<Target>, t: Target) -> bool {
    s.targets.iter().any(|(_, x)| *x == t)
}

/// `want` appear among the labels, each starting one of them, in this order.
fn in_order(s: &Scene<Target>, want: &[&str]) {
    let got = texts(s);
    let mut from = 0;
    for w in want {
        let at = got[from..]
            .iter()
            .position(|t| t.starts_with(w))
            .unwrap_or_else(|| panic!("{w:?} missing (in order) from {got:?}"));
        from += at + 1;
    }
}

fn inside_oval(p: (f32, f32), win: (f32, f32)) -> bool {
    let (rx, ry) = (FRAME * win.0 / 2.0, FRAME * win.1 / 2.0);
    ((p.0 - win.0 / 2.0) / rx).powi(2) + ((p.1 - win.1 / 2.0) / ry).powi(2) <= 1.0 + 1e-4
}

fn frame(pass: u32, passes: u32, done: bool) -> Frame {
    Frame {
        w: 32,
        h: 18,
        rgba: vec![200; 32 * 18 * 4],
        pass,
        passes,
        progress: if done {
            1.0
        } else {
            pass as f32 / passes as f32
        },
        done,
    }
}

#[test]
fn scene_menu_order() {
    let (mut e, _d) = open();
    e.menu = Some(Target::SceneBead);
    let s = build(&e, WIN);
    assert_eq!(
        texts(&s),
        [
            "Back to gallery",
            "New",
            "Rename",
            "Render",
            "Render size…",
            "Effects…",
            "Save PNG…",
            "Export model…",
            "Undo",
            "Redo"
        ]
    );
    let order: Vec<_> = s
        .targets
        .iter()
        .filter_map(|(_, t)| match t {
            Target::SceneMenu(a) => Some(*a),
            _ => None,
        })
        .collect();
    assert_eq!(order, SceneAction::MENU);
}

#[test]
fn add_menu_order() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Add));
    let s = build(&e, WIN);
    assert_eq!(
        texts(&s),
        [
            "Sphere",
            "Cube",
            "Cylinder",
            "Cone",
            "Torus",
            "Pyramid",
            "Disc",
            "Square",
            "Blob",
            "Rock",
            "Tree",
            "Ground",
            "Water",
            "Slab",
            "Clouds",
            "Terrain",
            "Light",
            "Spot light",
            "Square light",
            "Area light",
            "Text",
            "Logo…",
            "Picture…",
            "Model…"
        ]
    );
    let order: Vec<_> = s
        .targets
        .iter()
        .filter_map(|(_, t)| match t {
            Target::Add(a) => Some(*a),
            _ => None,
        })
        .collect();
    assert_eq!(order, AddItem::MENU);
}

#[test]
fn object_menu_order() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.menu = Some(Target::Object(id));
    let s = build(&e, WIN);
    assert_eq!(
        texts(&s),
        [
            "Duplicate",
            "Replicate…",
            "Randomize…",
            "Rename",
            "Hide",
            "Edit material",
            "Export…",
            "Delete"
        ]
    );
    for a in ObjectAction::menu(&ObjectKind::Shape(Shape::Sphere), false) {
        assert!(has(&s, Target::ObjectMenu(id, a)), "{a:?}");
    }
    e.scene.as_mut().unwrap().get_mut(id).unwrap().visible = false;
    assert_eq!(texts(&build(&e, WIN))[4], "Show");
    // Ground: no Export…; a light: neither Edit material nor Export….
    let g = shape_id(&e, Shape::Ground);
    e.menu = Some(Target::Object(g));
    assert_eq!(
        texts(&build(&e, WIN)),
        [
            "Duplicate",
            "Replicate…",
            "Randomize…",
            "Rename",
            "Hide",
            "Edit material",
            "Delete"
        ]
    );
    let l = e.scene.as_mut().unwrap().add(
        ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 5.0, 20.0)),
        Default::default(),
        Material::default(),
    );
    e.menu = Some(Target::Object(l));
    let s = build(&e, WIN);
    assert_eq!(texts(&s), ["Duplicate", "Rename", "Hide", "Delete"]);
    assert!(!has(&s, Target::ObjectMenu(l, ObjectAction::Export)));
    assert!(!has(&s, Target::ObjectMenu(l, ObjectAction::EditMaterial)));
}

#[test]
fn tool_beads_have_names_and_shortcuts_on_hover() {
    let (mut e, _d) = open();
    e.menu = None;
    e.hover = Some(Target::Tool(Tool::Turn));
    let s = build(&e, WIN);
    assert!(
        texts(&s).contains(&"Turn  R".to_string()),
        "{:?}",
        texts(&s)
    );
    for t in Tool::ALL {
        assert!(has(&s, Target::Tool(t)));
    }
    // Black and white only: icons for each tool exist.
    for name in [
        "select", "turn", "size", "plus", "mountain", "camera", "sun",
    ] {
        assert!(
            s.items
                .iter()
                .any(|i| matches!(i, Item::Icon { name: n, .. } if *n == name)),
            "{name}"
        );
    }
}

#[test]
fn sun_dome_round_trip() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Sky));
    for (az, el) in [(120.0f32, 30.0f32), (0.0, 80.0), (270.0, 5.0), (45.0, 0.0)] {
        {
            let sky = &mut e.scene.as_mut().unwrap().sky;
            (sky.sun_azimuth, sky.sun_elevation) = (az, el);
        }
        let s = build(&e, WIN);
        let (x, y, r) = s
            .targets
            .iter()
            .find_map(|(_, t)| match t {
                Target::SunDome(x, y, r) => Some((*x, *y, *r)),
                _ => None,
            })
            .expect("the dome");
        let (c, r) = ((x as f32, y as f32), r as f32);
        // The marker is drawn where the sun is.
        let spot = dome_point(az, el, c, r);
        assert!(
            s.items
                .iter()
                .any(|i| matches!(i, Item::Dot { x, y, r: 7.0, .. }
                if (x - spot.0).abs() < 1e-3 && (y - spot.1).abs() < 1e-3)),
            "marker at {spot:?}"
        );
        // And pressing there gives the angles back.
        let (a, l) = dome_angles(c, r, spot);
        assert!((l - el).abs() < 1e-3, "{el} vs {l}");
        if el < 89.0 {
            assert!(((a - az + 180.0).rem_euclid(360.0) - 180.0).abs() < 1e-3);
        }
        // Pressing the dome through the editor sets the sun.
        let mut e2 = open().0;
        e2.set_tool(Some(Tool::Sky));
        e2.on(
            Input::Down {
                at: spot,
                button: Button::Primary,
                mods: Mods::default(),
            },
            Some(Target::SunDome(x, y, r as i32)),
        );
        let sky = &e2.scene.as_ref().unwrap().sky;
        assert!((sky.sun_elevation - el).abs() < 1e-2);
    }
}

#[test]
fn render_view_shows_progress_and_stop() {
    let (mut e, _d) = open();
    assert!(e.render.accept(1, frame(2, 5, false)));
    assert!((e.render.progress() - 0.4).abs() < 1e-6);
    let s = build(&e, WIN);
    assert!(
        texts(&s).contains(&"Rendering… 40 %".to_string()),
        "{:?}",
        texts(&s)
    );
    assert!(texts(&s).contains(&"Stop".to_string()));
    assert!(has(&s, Target::Control(Control::RenderStop)));
    assert!(!has(&s, Target::Control(Control::RenderSave)));
    // The preview draws the frame itself: no picture is named for it.
    assert!(!s.items.iter().any(|i| matches!(i, Item::Image { .. })));
    // No tools while rendering.
    assert!(!has(&s, Target::Tool(Tool::Select)));
    // Done: save and back.
    assert!(e.render.accept(1, frame(5, 5, true)));
    let s = build(&e, WIN);
    assert!(texts(&s).contains(&"Save PNG…".to_string()));
    assert!(texts(&s).contains(&"Back to editing".to_string()));
    assert!(has(&s, Target::Control(Control::RenderSave)));
    assert!(has(&s, Target::Control(Control::RenderBack)));
    assert!(!has(&s, Target::Control(Control::RenderStop)));
    // Before any frame it says 0 %.
    let (mut e, _d) = open();
    e.render.running = true;
    e.render.showing = true;
    assert!(texts(&build(&e, WIN)).contains(&"Rendering… 0 %".to_string()));
}

#[test]
fn gallery_lists_recent() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    let mut ids = Vec::new();
    for _ in 0..2 {
        let id = store.create();
        store.save(&id, &crate::scene::new_scene(), None).unwrap();
        ids.push(id);
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut e = Editor::new(Store::new(dir.path().to_path_buf()));
    e.on(Input::Resize(WIN), None);
    let s = build(&e, WIN);
    assert!(has(&s, Target::Start(StartAction::New)));
    assert!(texts(&s).contains(&"New".to_string()));
    for (n, r) in e.recent.iter().enumerate() {
        assert!(has(&s, Target::Recent(n)));
        let key = format!("recent:{}", r.id.0);
        assert!(
            s.items
                .iter()
                .any(|i| matches!(i, Item::Image { key: k, .. } if *k == key)),
            "{key}"
        );
        assert!(!has(&s, Target::Forget(n)), "× only on hover");
    }
    // No editing beads in the gallery.
    assert!(!has(&s, Target::Tool(Tool::Select)));
    e.hover = Some(Target::Recent(1));
    let s = build(&e, WIN);
    assert!(texts(&s).contains(&e.recent[1].name));
    assert!(has(&s, Target::Forget(1)));
}

#[test]
fn every_bead_and_pill_is_inside_the_oval() {
    for win in [(800.0f32, 600.0f32), (960.0, 680.0), (1200.0, 800.0)] {
        let (mut e, _d) = open();
        e.on(Input::Resize(win), None);
        let id = sphere(&e);
        let torus = e.scene.as_mut().unwrap().add(
            ObjectKind::Shape(Shape::Torus { minor: 0.3 }),
            Default::default(),
            crate::scene::presets::preset("Gold").unwrap(),
        );
        let light = e.scene.as_mut().unwrap().add(
            ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 5.0, 20.0)),
            Default::default(),
            crate::scene::presets::preset("Gold").unwrap(),
        );
        let text = e.scene.as_mut().unwrap().add(
            ObjectKind::Text(TextSpec {
                text: "Two\nlines".into(),
                ..Default::default()
            }),
            Default::default(),
            crate::scene::presets::preset("Gold").unwrap(),
        );
        let ground = e.scene.as_mut().unwrap().add(
            ObjectKind::Terrain(TerrainSpec::new("none.png".into(), 256)),
            Default::default(),
            Material::default(),
        );
        e.selected = Some(id);
        type State = Box<dyn Fn(&mut Editor)>;
        let mut states: Vec<State> = vec![Box::new(|_| {})];
        for t in Tool::ALL {
            states.push(Box::new(move |e| e.set_tool(Some(t))));
        }
        states.push(Box::new(|e| {
            e.set_tool(Some(Tool::Select));
            e.material_open = true;
        }));
        states.push(Box::new(|e| {
            e.set_tool(Some(Tool::Select));
            e.material_open = true;
            e.picker = Some(ColourFor::Surface2);
            e.naming_preset = Some("Mine".into());
        }));
        states.push(Box::new(|e| {
            e.set_tool(Some(Tool::Sky));
            e.picker = Some(ColourFor::SkyTop);
        }));
        // The sky pill at its tallest: every switch on, a wheel open.
        states.push(Box::new(|e| {
            let k = &mut e.scene.as_mut().unwrap().sky;
            (k.moon, k.stars, k.rainbow, k.clouds3d) = (true, true, true, true);
            e.picker = Some(ColourFor::Sun);
        }));
        states.push(Box::new(|e| {
            e.picker = None;
        }));
        states.push(Box::new(move |e| {
            e.selected = Some(torus);
        }));
        states.push(Box::new(move |e| {
            e.selected = Some(light);
            e.picker = Some(ColourFor::Light);
        }));
        states.push(Box::new(move |e| {
            e.set_tool(Some(Tool::Select));
            e.selected = Some(text);
        }));
        states.push(Box::new(move |e| {
            e.set_tool(Some(Tool::Select));
            e.selected = Some(text);
            e.families = (0..40).map(|i| format!("Family {i}")).collect();
            e.font_search = Some(FontSearch::default());
        }));
        states.push(Box::new(move |e| {
            e.font_search = None;
            e.selected = Some(id);
        }));
        // The Terrain tool with nothing selected, then over a terrain, its
        // material pill for a band, and its wheel.
        states.push(Box::new(|e| {
            e.selected = None;
            e.set_tool(Some(Tool::Terrain));
        }));
        states.push(Box::new(move |e| {
            e.selected = Some(ground);
            e.set_tool(Some(Tool::Terrain));
        }));
        states.push(Box::new(move |e| {
            e.selected = Some(ground);
            e.set_tool(Some(Tool::Terrain));
            e.material_open = true;
            e.material_for = MaterialFor::Peaks;
            e.picker = Some(ColourFor::Surface);
        }));
        states.push(Box::new(move |e| {
            e.selected = Some(ground);
            e.set_tool(Some(Tool::Select));
        }));
        states.push(Box::new(move |e| {
            e.selected = Some(id);
            e.sizes_open = true;
        }));
        states.push(Box::new(|e| {
            e.sizes_open = false;
            e.effects_open = true;
            let f = &mut e.scene.as_mut().unwrap().effects;
            (f.soft_shadows, f.blurred_reflections) = (true, true);
            (f.depth_blur, f.sky_light) = (true, true);
        }));
        states.push(Box::new(|e| {
            e.effects_open = false;
            e.menu = Some(Target::SceneBead);
        }));
        states.push(Box::new(move |e| e.menu = Some(Target::Object(id))));
        states.push(Box::new(move |e| {
            e.renaming = Some((RenameOf::Object(id), "Ball".into()))
        }));
        // Many selected (the Align row) on the tallest pill, the group
        // menu, and the Replicate and Randomize pills.
        states.push(Box::new(move |e| {
            e.renaming = None;
            e.menu = None;
            e.set_tool(Some(Tool::Select));
            e.selected = Some(text);
            e.also = vec![id, torus, light];
        }));
        states.push(Box::new(move |e| e.menu = Some(Target::Object(id))));
        states.push(Box::new(|e| {
            e.menu = None;
            e.scene_tool = Some(SceneTool::Replicate);
        }));
        states.push(Box::new(|e| e.scene_tool = Some(SceneTool::Randomize)));
        states.push(Box::new(|e| {
            e.selected = None;
            e.also.clear();
            e.scene_tool = Some(SceneTool::Replicate);
        }));
        for (n, st) in states.iter().enumerate() {
            st(&mut e);
            let s = build(&e, win);
            for i in &s.items {
                match *i {
                    Item::Bead { x, y, r, .. } => {
                        assert!(inside_oval((x, y), win), "bead {x},{y} state {n} {win:?}");
                        let _ = r;
                    }
                    Item::Pill { x, y, w, h, .. } => {
                        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                            let p = (x + sx * w / 2.0, y + sy * h / 2.0);
                            assert!(
                                inside_oval(p, win),
                                "pill {x},{y} {w}x{h} state {n} {win:?}"
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn object_beads_show_balls_and_bulbs() {
    let (mut e, _d) = open();
    let light = e.scene.as_mut().unwrap().add(
        ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 5.0, 20.0)),
        Default::default(),
        Material {
            ..crate::scene::presets::preset("Gold").unwrap()
        },
    );
    e.selected = Some(light);
    let s = build(&e, WIN);
    let sc = e.scene.as_ref().unwrap();
    for o in &sc.objects {
        assert!(has(&s, Target::Object(o.id)), "{}", o.name);
        if let ObjectKind::Shape(_) = o.kind {
            let key = ball_key(&o.material);
            assert!(
                s.items
                    .iter()
                    .any(|i| matches!(i, Item::Image { key: k, w, .. } if *k == key && *w > 10.0)),
                "{} has its ball",
                o.name
            );
        }
    }
    assert!(
        s.items
            .iter()
            .any(|i| matches!(i, Item::Icon { name: "bulb", .. }))
    );
    // The selected one is marked.
    assert!(
        s.items
            .iter()
            .any(|i| matches!(i, Item::Bead { selected: true, .. }))
    );
}

#[test]
fn object_pill_rows() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.set_tool(Some(Tool::Select));
    // Nothing selected: a hint.
    assert!(texts(&build(&e, WIN)).iter().any(|t| t.contains("select")));
    e.selected = Some(id);
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Sphere",
            "Position",
            "X ",
            "Y ",
            "Z ",
            "Turn",
            "Size",
            "Edit material",
        ],
    );
    for c in [
        Control::PosX,
        Control::PosY,
        Control::PosZ,
        Control::TurnX,
        Control::TurnY,
        Control::TurnZ,
        Control::SizeX,
        Control::SizeY,
        Control::SizeZ,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    assert!(has(&s, Target::ObjectMenu(id, ObjectAction::EditMaterial)));
    assert!(!texts(&s).iter().any(|t| t.starts_with("Thickness")));
    // Torus.
    let t = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Torus { minor: 0.3 }),
        Default::default(),
        crate::scene::presets::preset("Gold").unwrap(),
    );
    e.selected = Some(t);
    let s = build(&e, WIN);
    assert!(texts(&s).iter().any(|t| t.starts_with("Thickness")));
    assert!(has(&s, Target::Control(Control::TorusMinor)));
    // Light.
    let l = e.scene.as_mut().unwrap().add(
        ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 5.0, 20.0)),
        Default::default(),
        crate::scene::presets::preset("Gold").unwrap(),
    );
    e.selected = Some(l);
    let s = build(&e, WIN);
    in_order(&s, &["Position", "Strength", "Range", "Color"]);
    assert!(has(&s, Target::Control(Control::Colour(ColourFor::Light))));
    assert!(!has(&s, Target::ObjectMenu(l, ObjectAction::EditMaterial)));
    assert!(!has(&s, Target::Control(Control::TurnX)));
    // A number being typed shows a cursor.
    e.entering = Some((Control::PosX, "12".into()));
    assert!(texts(&build(&e, WIN)).iter().any(|t| t.contains("12|")));
}

#[test]
fn material_pill_copy_and_controls() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    let mut mine = crate::scene::presets::preset("Gold").unwrap();
    mine.name = "Mine".into();
    e.user_presets.push(mine);
    let s = build(&e, (1200.0, 800.0));
    in_order(
        &s,
        &[
            "Color",
            "Second color",
            "Pattern",
            "None",
            "Checker",
            "Marble",
            "Wood",
            "Stone",
            "Noise",
            "Clouds",
            "Rust",
            "Stripes",
            "Rings",
            "Pattern size",
            "Gloss",
            "Shine",
            "Mirror",
            "Reflection blur",
            "See-through",
            "Bend",
            "Bump",
            "Save as preset…",
        ],
    );
    // Presets: the 16 built-ins, then the owner's.
    let presets: Vec<_> = s
        .targets
        .iter()
        .filter_map(|(_, t)| match t {
            Target::Control(Control::Preset(i)) => Some(*i),
            _ => None,
        })
        .collect();
    assert_eq!(presets, (0..17).collect::<Vec<_>>());
    for p in [
        Pattern::None,
        Pattern::Checker,
        Pattern::Marble,
        Pattern::Wood,
        Pattern::Stone,
        Pattern::Noise,
        Pattern::Clouds,
        Pattern::Rust,
        Pattern::Stripes,
        Pattern::Rings,
    ] {
        assert!(has(&s, Target::Control(Control::Pattern(p))), "{p:?}");
    }
    for c in [
        Control::Colour(ColourFor::Surface),
        Control::Colour(ColourFor::Surface2),
        Control::PatternScale,
        Control::Gloss,
        Control::Shine,
        Control::Mirror,
        Control::ReflectionBlur,
        Control::Clear,
        Control::Bend,
        Control::Bump,
        Control::SavePreset,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // The live preview ball, 96 px.
    assert!(s.items.iter().any(
        |i| matches!(i, Item::Image { key, w, h, round: true, .. } if key == PREVIEW_KEY && *w == 96.0 && *h == 96.0)
    ));
    // Naming a preset shows what's typed.
    e.naming_preset = Some("Sh".into());
    assert!(texts(&build(&e, WIN)).iter().any(|t| t.contains("Sh|")));
}

/// Every pill's corners in `s` are inside the drop's oval.
fn pills_inside(s: &Scene<Target>, win: (f32, f32), what: &str) {
    for i in &s.items {
        if let Item::Pill { x, y, w, h, .. } = *i {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let p = (x + sx * w / 2.0, y + sy * h / 2.0);
                assert!(inside_oval(p, win), "{what}: pill {x},{y} {w}x{h} {win:?}");
            }
        }
    }
}

#[test]
fn material_pill_rows() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    // One button row after Reflection blur opens the Picture pill.
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Reflection blur",
            "Picture…",
            "See-through",
            "Save as preset…",
        ],
    );
    let open_it = Target::Control(Control::Sub(MaterialSub::Picture));
    assert!(has(&s, open_it));
    for c in [
        Control::TexturePick,
        Control::TextureRemove,
        Control::TextureScale,
        Control::TextureMapping(Mapping::Box),
    ] {
        assert!(!has(&s, Target::Control(c)), "{c:?}");
    }
    // Without a picture.
    e.material_sub = Some(MaterialSub::Picture);
    let s = build(&e, WIN);
    assert_eq!(texts(&s), ["No picture yet", "Choose picture…"]);
    assert!(has(&s, Target::Control(Control::TexturePick)));
    assert!(!texts(&s).iter().any(|t| t.starts_with("Reflection blur")));
    // With one: its name, Remove, the Mapping chips and Picture scale.
    e.set_texture("Bricks.png", "00000000000000aa-1.png".into());
    let s = build(&e, WIN);
    assert_eq!(
        texts(&s),
        [
            "Bricks",
            "Remove",
            "Mapping",
            "Flat",
            "Box",
            "Cylinder",
            "Sphere",
            "Picture scale  1.00"
        ]
    );
    for c in [
        Control::TexturePick,
        Control::TextureRemove,
        Control::TextureScale,
        Control::TextureMapping(Mapping::Flat),
        Control::TextureMapping(Mapping::Box),
        Control::TextureMapping(Mapping::Cylinder),
        Control::TextureMapping(Mapping::Sphere),
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // Only the mapping in use is lit (Box by default).
    let lit: Vec<_> = s
        .items
        .iter()
        .zip(s.items.iter().skip(1))
        .filter_map(|(a, b)| match (a, b) {
            (Item::Pill { alpha, .. }, Item::Label { text, .. }) if *alpha == 0.9 => {
                Some(text.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(lit, ["Box"]);
    // Both pills, at their tallest, inside the drop at every size; and
    // for a terrain band too.
    let ter = e.scene.as_mut().unwrap().add(
        ObjectKind::Terrain(TerrainSpec::new("none.png".into(), 256)),
        Default::default(),
        Material::default(),
    );
    for win in [(800.0, 600.0), (960.0, 680.0), (1200.0, 800.0)] {
        e.on(Input::Resize(win), None);
        for (sel, tool, band) in [
            (id, Tool::Select, MaterialFor::Object),
            (ter, Tool::Terrain, MaterialFor::Peaks),
        ] {
            e.selected = Some(sel);
            e.set_tool(Some(tool));
            e.material_open = true;
            e.material_for = band;
            pills_inside(&build(&e, win), win, "material");
            e.material_sub = Some(MaterialSub::Picture);
            pills_inside(&build(&e, win), win, "picture");
        }
    }
}

#[test]
fn sky_pill_copy() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Sky));
    let s = build(&e, (1200.0, 800.0));
    in_order(
        &s,
        &[
            "Sky top",
            "Horizon",
            "Sun color",
            "Sun strength",
            "Haze",
            "Fog  ",
            "Fog height",
            "Clouds",
            "Cloud height",
            "Cloud scale  1.0",
            "Ambient",
        ],
    );
    for c in [
        Control::Colour(ColourFor::SkyTop),
        Control::Colour(ColourFor::SkyHorizon),
        Control::Colour(ColourFor::Sun),
        Control::SunStrength,
        Control::Haze,
        Control::Fog,
        Control::FogHeight,
        Control::CloudCover,
        Control::CloudHeight,
        Control::CloudScale,
        Control::Ambient,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // R76: with every switch on, the pill stays inside the drop.
    let k = &mut e.scene.as_mut().unwrap().sky;
    (k.moon, k.stars, k.rainbow, k.clouds3d) = (true, true, true, true);
    for win in [(800.0, 600.0), (960.0, 680.0), (1200.0, 800.0)] {
        e.on(Input::Resize(win), None);
        pills_inside(&build(&e, win), win, "sky");
    }
}

#[test]
fn sky_pill_new_rows() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Sky));
    let s = build(&e, WIN);
    // The new rows come after Ambient; the switches are off.
    in_order(
        &s,
        &[
            "Ambient",
            "Time of day  8.4 h",
            "Sun glow  0.00",
            "Moon",
            "Stars",
            "Rainbow",
            "3D clouds",
        ],
    );
    for c in [
        Control::TimeOfDay,
        Control::SunGlow,
        Control::Moon,
        Control::Stars,
        Control::Rainbow,
        Control::Clouds3d,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    for c in [
        Control::MoonPhase,
        Control::StarDensity,
        Control::RainbowStrength,
        Control::CloudThickness,
        Control::CloudDensity,
    ] {
        assert!(!has(&s, Target::Control(c)), "{c:?} while off");
    }
    // Each switch on shows its number under it.
    let k = &mut e.scene.as_mut().unwrap().sky;
    (k.moon, k.stars, k.rainbow, k.clouds3d) = (true, true, true, true);
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Ambient",
            "Time of day",
            "Sun glow",
            "Moon",
            "Moon phase  1.00",
            "Stars",
            "Star density  0.50",
            "Rainbow",
            "Rainbow strength  0.60",
            "3D clouds",
            "Cloud thickness  30",
            "Cloud density  0.150",
        ],
    );
    let k = &mut e.scene.as_mut().unwrap().sky;
    k.stars = false;
    let s = build(&e, WIN);
    assert!(has(&s, Target::Control(Control::MoonPhase)));
    assert!(!has(&s, Target::Control(Control::StarDensity)));
}

#[test]
fn camera_pill_copy() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Camera));
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Look through camera",
            "Set camera to this view",
            "Field of view",
            "Front",
            "Top",
            "Side",
        ],
    );
    assert!(has(&s, Target::Control(Control::LookThrough)));
    assert!(has(&s, Target::Control(Control::CameraFromView)));
    assert!(has(&s, Target::Control(Control::Fov)));
    for q in [
        crate::view::Quick::Front,
        crate::view::Quick::Top,
        crate::view::Quick::Side,
    ] {
        assert!(has(&s, Target::Control(Control::QuickView(q))));
    }
}

#[test]
fn render_size_pill_copy() {
    let (mut e, _d) = open();
    e.sizes_open = true;
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "1920 × 1080",
            "1280 × 720",
            "1080 × 1080",
            "3840 × 2160",
            "Width",
            "Height",
            "Draft",
            "Good",
            "Best",
        ],
    );
    for i in 0..4 {
        assert!(has(&s, Target::Control(Control::SizePreset(i))));
    }
    assert!(has(&s, Target::Control(Control::RenderW)));
    assert!(has(&s, Target::Control(Control::RenderH)));
    for q in [
        crate::scene::Quality::Draft,
        crate::scene::Quality::Good,
        crate::scene::Quality::Best,
    ] {
        assert!(has(&s, Target::Control(Control::Quality(q))));
    }
}

#[test]
fn colour_wheel_targets_are_whole_pixels() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Sky));
    e.picker = Some(ColourFor::SkyTop);
    let s = build(&e, (1200.0, 800.0));
    let wheel = s.targets.iter().find_map(|(a, t)| match t {
        Target::Wheel(ColourFor::SkyTop, x, y) => Some((*a, *x, *y)),
        _ => None,
    });
    let (_, x, y) = wheel.expect("wheel");
    assert!(s.items.iter().any(
        |i| matches!(i, Item::Image { key, x: ix, y: iy, round: true, .. }
        if key == super::wheel::WHEEL_KEY && *ix == x as f32 && *iy == y as f32)
    ));
    assert!(
        s.targets.iter().any(
            |(_, t)| matches!(t, Target::Shade(ColourFor::SkyTop, _, w) if *w == SHADE_W as i32)
        )
    );
    // The pictures the renderer needs for it.
    let pics = super::wheel::pics(&e, 2.0);
    let keys: Vec<_> = pics.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(keys, [super::wheel::WHEEL_KEY, super::wheel::SHADE_KEY]);
    assert_eq!(pics[0].w, (2.0 * WHEEL_R * 2.0) as u32);
    assert_eq!(pics[0].rgba.len(), (pics[0].w * pics[0].h * 4) as usize);
    // Centre of the wheel is white; the rim is clear outside.
    let c = (pics[0].w / 2 * pics[0].w + pics[0].w / 2) as usize * 4;
    assert!(
        pics[0].rgba[c..c + 4].iter().all(|v| *v >= 245),
        "white in the middle"
    );
    assert_eq!(pics[0].rgba[3], 0, "corner is clear");
    e.picker = None;
    assert!(super::wheel::pics(&e, 2.0).is_empty());
}

// ---- Balls -------------------------------------------------------------

#[test]
fn ball_keys_follow_the_look_not_the_name() {
    let a = crate::scene::presets::preset("Gold").unwrap();
    let mut b = a.clone();
    b.name = "Other".into();
    assert_eq!(material_key(&a), material_key(&b));
    assert_eq!(ball_key(&a), ball_key(&b));
    b.gloss = 0.123;
    assert_ne!(material_key(&a), material_key(&b));
    let mut c = a.clone();
    c.pattern = Pattern::Rust;
    assert_ne!(material_key(&a), material_key(&c));
    // A volume, and each of its settings, change the ball.
    let mut v = a.clone();
    v.volume = Some(crate::scene::Volume {
        density: 1.0,
        colour: [1.0; 3],
        patchiness: 0.5,
    });
    let mut keys = vec![material_key(&a), material_key(&v)];
    for f in [
        |v: &mut crate::scene::Volume| v.density = 2.0,
        |v: &mut crate::scene::Volume| v.colour[1] = 0.5,
        |v: &mut crate::scene::Volume| v.patchiness = 0.1,
    ] {
        let mut w = v.clone();
        f(w.volume.as_mut().unwrap());
        keys.push(material_key(&w));
    }
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), n, "{keys:?}");
}

/// A quick stand-in for `material_ball` that notes which thread drew.
fn painter() -> (
    Paint,
    std::sync::Arc<std::sync::Mutex<Vec<std::thread::ThreadId>>>,
) {
    let threads = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let t = threads.clone();
    let paint: Paint = std::sync::Arc::new(move |m: &Material, side: u32| {
        t.lock().unwrap().push(std::thread::current().id());
        let c = (material_key(m) & 0xff) as u8;
        [c, c, c, 255].repeat((side * side) as usize)
    });
    (paint, threads)
}

/// Sync until `done` holds for the pictures (a few seconds at most).
fn sync_until(balls: &mut Balls, e: &Editor, done: impl Fn(&[Pic]) -> bool) -> Vec<Pic> {
    let t0 = Instant::now();
    loop {
        let pics = balls.sync(e, Instant::now());
        if done(&pics) {
            return pics;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "balls never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn object_keys(e: &Editor) -> Vec<String> {
    e.scene
        .as_ref()
        .unwrap()
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Shape(_)))
        .map(|o| ball_key(&o.material))
        .collect()
}

fn has_all(pics: &[Pic], keys: &[String]) -> bool {
    keys.iter().all(|k| pics.iter().any(|p| &p.key == k))
}

#[test]
fn thumbs_are_64px_and_cached() {
    let (e, _d) = open();
    let mut balls = Balls::new(|| {});
    let keys = object_keys(&e);
    let pics = sync_until(&mut balls, &e, |p| has_all(p, &keys));
    for k in &keys {
        let p = pics.iter().find(|p| &p.key == k).unwrap();
        assert_eq!((p.w, p.h), (64, 64));
        assert_eq!(p.rgba.len(), 64 * 64 * 4);
    }
    let t0 = Instant::now();
    let again = balls.sync(&e, t0);
    let (a, b) = (
        &pics[0],
        again.iter().find(|p| p.key == pics[0].key).unwrap(),
    );
    assert!(std::sync::Arc::ptr_eq(&a.rgba, &b.rgba), "not drawn twice");
    assert!(balls.wake_in(t0).is_none());
    // No preview unless the material pill is open.
    assert!(pics.iter().all(|p| p.key != PREVIEW_KEY));
}

#[test]
fn balls_are_drawn_on_the_worker_only() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    let woke = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woke.clone();
    let (paint, threads) = painter();
    let mut balls = Balls::with_paint(
        move || {
            w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        },
        paint,
    );
    // The first sync only asks: nothing is drawn here, nothing is ready.
    let first = balls.sync(&e, Instant::now());
    assert!(
        first.is_empty(),
        "{:?}",
        first.iter().map(|p| &p.key).collect::<Vec<_>>()
    );
    let mut keys = object_keys(&e);
    keys.extend(
        crate::scene::presets::builtin_presets()
            .iter()
            .map(ball_key),
    );
    sync_until(&mut balls, &e, |p| {
        has_all(p, &keys) && p.iter().any(|p| p.key == PREVIEW_KEY)
    });
    let me = std::thread::current().id();
    let drawn = threads.lock().unwrap().clone();
    assert!(!drawn.is_empty());
    assert!(drawn.iter().all(|t| *t != me), "a ball was drawn in sync");
    assert!(woke.load(std::sync::atomic::Ordering::SeqCst) >= 1);
}

#[test]
fn preset_balls_survive_the_pill_closing() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    let (paint, threads) = painter();
    let mut balls = Balls::with_paint(|| {}, paint);
    let presets: Vec<String> = crate::scene::presets::builtin_presets()
        .iter()
        .map(ball_key)
        .collect();
    let all: Vec<String> = presets.iter().cloned().chain(object_keys(&e)).collect();
    sync_until(&mut balls, &e, |p| {
        has_all(p, &all) && p.iter().any(|p| p.key == PREVIEW_KEY)
    });
    let n = threads.lock().unwrap().len();
    // Shut, then open again: every preset ball is there at once, undrawn.
    e.material_open = false;
    let shut = balls.sync(&e, Instant::now());
    let objects = object_keys(&e);
    assert!(
        shut.iter()
            .all(|p| !presets.contains(&p.key) || objects.contains(&p.key))
    );
    e.material_open = true;
    let pics = balls.sync(&e, Instant::now());
    assert!(has_all(&pics, &presets));
    std::thread::sleep(Duration::from_millis(50));
    balls.sync(&e, Instant::now());
    let thumbs_drawn = threads.lock().unwrap().len() - n;
    // Only the preview (asked again on reopening) may have been drawn.
    assert!(thumbs_drawn <= 1, "{thumbs_drawn} drawn again");
}

#[test]
fn mid_drag_beads_keep_their_ball() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    let (paint, threads) = painter();
    let mut balls = Balls::with_paint(|| {}, paint);
    let keys = object_keys(&e);
    // Everything drawn, the preview too: nothing is left in hand.
    let before = sync_until(&mut balls, &e, |p| {
        has_all(p, &keys) && p.iter().any(|p| p.key == PREVIEW_KEY)
    });
    let old = before
        .iter()
        .find(|p| p.key == ball_key(&e.scene.as_ref().unwrap().get(id).unwrap().material))
        .unwrap()
        .clone();
    // Drag the Gloss number: the editor is busy and the look changes.
    let at = (400.0, 300.0);
    e.on(
        Input::Down {
            at,
            button: Button::Primary,
            mods: Mods::default(),
        },
        Some(Target::Control(Control::Gloss)),
    );
    assert!(e.busy());
    e.on(Input::Move { at: (340.0, 300.0) }, None);
    let new_key = ball_key(&e.scene.as_ref().unwrap().get(id).unwrap().material);
    assert_ne!(new_key, old.key);
    std::thread::sleep(Duration::from_millis(30));
    let n = threads.lock().unwrap().len();
    let pics = balls.sync(&e, Instant::now());
    std::thread::sleep(Duration::from_millis(30));
    // Its old ball shows under the new key, and no bead ball was asked.
    let p = pics
        .iter()
        .find(|p| p.key == new_key)
        .expect("still a ball");
    assert!(std::sync::Arc::ptr_eq(&p.rgba, &old.rgba));
    assert_eq!(p.version, old.version);
    // (The preview waits out its debounce, so nothing at all is drawn.)
    assert_eq!(
        threads.lock().unwrap().len() - n,
        0,
        "a ball was drawn mid-drag"
    );
    // Let go: now the new look is drawn.
    e.on(
        Input::Up {
            at: (340.0, 300.0),
            button: Button::Primary,
        },
        None,
    );
    assert!(!e.busy());
    let new_key = ball_key(&e.scene.as_ref().unwrap().get(id).unwrap().material);
    sync_until(&mut balls, &e, |p| {
        p.iter()
            .any(|p| p.key == new_key && p.version != old.version)
    });
}

#[test]
fn preview_drops_the_last_objects_ball() {
    let (mut e, _d) = open();
    let a = sphere(&e);
    let b = shape_id(&e, Shape::Ground);
    e.selected = Some(a);
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    let (paint, _) = painter();
    let mut balls = Balls::with_paint(|| {}, paint);
    let look = |e: &Editor, id| material_key(&e.scene.as_ref().unwrap().get(id).unwrap().material);
    let pics = sync_until(&mut balls, &e, |p| p.iter().any(|p| p.key == PREVIEW_KEY));
    let p = pics.iter().find(|p| p.key == PREVIEW_KEY).unwrap();
    assert_eq!(p.version, look(&e, a));
    // Another object: the old ball is gone at once, the new one follows.
    e.selected = Some(b);
    let pics = balls.sync(&e, Instant::now());
    assert!(
        pics.iter().all(|p| p.key != PREVIEW_KEY),
        "stale preview shown"
    );
    let pics = sync_until(&mut balls, &e, |p| p.iter().any(|p| p.key == PREVIEW_KEY));
    let p = pics.iter().find(|p| p.key == PREVIEW_KEY).unwrap();
    assert_eq!(p.version, look(&e, b));
}

#[test]
fn preview_renders_off_thread_and_waits_150ms() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    let woke = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woke.clone();
    let mut balls = Balls::new(move || {
        w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    let t0 = Instant::now();
    // The first one goes at once (there is nothing to show yet).
    assert!(balls.sync(&e, t0).iter().all(|p| p.key != PREVIEW_KEY));
    assert_eq!(balls.asked(), 1);
    // The preview that isn't `old` yet (an old one stays up meanwhile).
    let wait = |balls: &mut Balls, e: &Editor, t: Instant, old: Option<u64>| loop {
        if let Some(p) = balls.sync(e, t).into_iter().find(|p| p.key == PREVIEW_KEY)
            && Some(p.version) != old
        {
            return p;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let first = wait(&mut balls, &e, t0, None);
    assert_eq!((first.w, first.h), (96, 96));
    assert!(
        woke.load(std::sync::atomic::Ordering::SeqCst) >= 1,
        "the loop was woken"
    );
    // A change waits out the debounce; more changes restart it.
    e.set_number(Control::Gloss, 50.0);
    let t1 = t0 + Duration::from_secs(1);
    balls.sync(&e, t1);
    assert_eq!(balls.asked(), 1);
    assert_eq!(balls.wake_in(t1), Some(DEBOUNCE));
    e.set_number(Control::Gloss, 40.0);
    let t2 = t1 + Duration::from_millis(100);
    balls.sync(&e, t2);
    assert_eq!(balls.asked(), 1, "restarted");
    balls.sync(&e, t2 + Duration::from_millis(149));
    assert_eq!(balls.asked(), 1);
    assert_eq!(
        balls.wake_in(t2 + Duration::from_millis(149)),
        Some(Duration::from_millis(1))
    );
    let t3 = t2 + DEBOUNCE;
    balls.sync(&e, t3);
    assert_eq!(balls.asked(), 2);
    let second = wait(&mut balls, &e, t3, Some(first.version));
    assert_ne!(first.version, second.version);
    // Pill shut: nothing more is asked.
    e.material_open = false;
    balls.sync(&e, t3 + Duration::from_secs(5));
    assert_eq!(balls.asked(), 2);
    assert!(balls.wake_in(t3).is_none());
}

// ---- Text, logos and pictures ------------------------------------------------

fn add_kind(e: &mut Editor, kind: ObjectKind) -> u64 {
    let id = e.scene.as_mut().unwrap().add(
        kind,
        Default::default(),
        crate::scene::presets::preset("Gold").unwrap(),
    );
    e.selected = Some(id);
    e.set_tool(Some(Tool::Select));
    id
}

fn text_kind(text: &str) -> ObjectKind {
    ObjectKind::Text(TextSpec {
        text: text.into(),
        font: "Some Font".into(),
        ..Default::default()
    })
}

#[test]
fn line_rows_only_for_multiline() {
    let (mut e, _d) = open();
    let id = add_kind(&mut e, text_kind("Hello"));
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Text  Hello",
            "Font  Some Font",
            "Bold",
            "Italic",
            "Depth",
            "Front bevel",
            "Flat",
            "Round",
            "Chisel",
            "Step",
            "Size",
            "Back bevel",
            "Flat",
            "Round",
            "Chisel",
            "Step",
            "Size",
            "Letter spacing",
            "Position",
            "Turn",
            "Size",
            "Edit material",
        ],
    );
    let t = texts(&s);
    assert!(!t.iter().any(|x| x.starts_with("Line spacing")), "{t:?}");
    assert!(!t.iter().any(|x| x.starts_with("Align")), "{t:?}");
    for c in [
        Control::TextEdit,
        Control::Font,
        Control::Bold,
        Control::Italic,
        Control::Depth,
        Control::BevelSize(Side::Front),
        Control::BevelSize(Side::Back),
        Control::LetterSpacing,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    for side in [Side::Front, Side::Back] {
        for st in crate::scene::BEVEL_STYLES {
            assert!(has(&s, Target::Control(Control::BevelStyle(side, st))));
        }
    }
    // Two lines: line spacing and align, and the first line with "…".
    if let ObjectKind::Text(t) = &mut e.scene.as_mut().unwrap().get_mut(id).unwrap().kind {
        t.text = "Hello\nthere".into();
    }
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Text  Hello…",
            "Letter spacing",
            "Line spacing",
            "Align",
            "Left",
            "Center",
            "Right",
            "Position",
        ],
    );
    assert!(has(&s, Target::Control(Control::LineSpacing)));
    for a in [
        crate::scene::Align::Left,
        crate::scene::Align::Center,
        crate::scene::Align::Right,
    ] {
        assert!(has(&s, Target::Control(Control::Align(a))));
    }
    // While typing, the row shows what's typed, with a cursor.
    e.typing = Some("Hel".into());
    assert!(texts(&build(&e, WIN)).iter().any(|t| t == "Text  Hel|"));
}

#[test]
fn logo_and_picture_pills() {
    let (mut e, _d) = open();
    add_kind(
        &mut e,
        ObjectKind::Logo(crate::scene::LogoSpec {
            asset: "0000000000000000-1.svg".into(),
            depth: 0.3,
            front: TextSpec::default().front,
            back: TextSpec::default().back,
        }),
    );
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Depth",
            "Front bevel",
            "Size",
            "Back bevel",
            "Size",
            "Position",
            "Edit material",
        ],
    );
    assert!(!has(&s, Target::Control(Control::Font)));
    assert!(!has(&s, Target::Control(Control::LetterSpacing)));
    add_kind(
        &mut e,
        ObjectKind::Picture(PictureSpec {
            asset: "0000000000000000-1.png".into(),
            aspect: 1.0,
        }),
    );
    let s = build(&e, WIN);
    in_order(&s, &["Position", "Turn", "Size", "Edit material"]);
    assert!(!has(&s, Target::Control(Control::Depth)));
    assert!(!texts(&s).iter().any(|t| t.contains("bevel")));
}

#[test]
fn font_list_shows_matches() {
    let (mut e, _d) = open();
    add_kind(&mut e, text_kind("Hi"));
    e.families = vec!["Inter".into(), "Noto Sans".into(), "Some Font".into()];
    e.font_search = Some(FontSearch::default());
    let s = build(&e, WIN);
    in_order(
        &s,
        &["Type to search fonts", "Inter", "Noto Sans", "Some Font"],
    );
    for i in 0..3 {
        assert!(has(&s, Target::FontPick(i)));
    }
    assert!(has(&s, Target::FontSearch));
    e.font_search = Some(FontSearch {
        query: "zz".into(),
        first: 0,
    });
    let s = build(&e, WIN);
    in_order(&s, &["Search: zz|", "No fonts match"]);
    assert!(!has(&s, Target::FontPick(0)));
}

#[test]
fn object_beads_for_text_logo_and_picture() {
    let (mut e, _d) = open();
    let t = add_kind(&mut e, text_kind("Hi"));
    let p = add_kind(
        &mut e,
        ObjectKind::Picture(PictureSpec {
            asset: "00000000000000aa-7.png".into(),
            aspect: 1.0,
        }),
    );
    let s = build(&e, WIN);
    let images: Vec<String> = s
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Image { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    let sc = e.scene.as_ref().unwrap();
    assert!(images.contains(&ball_key(&sc.get(t).unwrap().material)));
    assert!(images.contains(&"pic:00000000000000aa-7.png".to_string()));
    assert!(has(&s, Target::Object(p)));
}

#[test]
fn picture_beads_show_the_picture() {
    crate::io::assets::test_dir();
    let (mut e, _d) = open();
    // 8 × 4: red on the left half, blue on the right.
    let mut px = Vec::new();
    for _ in 0..4 {
        for x in 0..8 {
            px.extend(if x < 4 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            });
        }
    }
    let asset = crate::io::assets::put(&crate::io::png::encode_png(8, 4, &px), "png").unwrap();
    add_kind(
        &mut e,
        ObjectKind::Picture(PictureSpec {
            asset: asset.clone(),
            aspect: 2.0,
        }),
    );
    let (paint, _) = painter();
    let mut balls = Balls::with_paint(|| {}, paint);
    let key = format!("pic:{asset}");
    let pics = sync_until(&mut balls, &e, |p| p.iter().any(|p| p.key == key));
    let pic = pics.iter().find(|p| p.key == key).unwrap();
    assert_eq!((pic.w, pic.h), (THUMB, THUMB));
    assert_eq!(pic.rgba.len(), (THUMB * THUMB * 4) as usize);
    // The middle square: red left, blue right.
    let at = |x: u32, y: u32| &pic.rgba[((y * THUMB + x) * 4) as usize..][..4];
    assert_eq!(at(4, 32), [255, 0, 0, 255]);
    assert_eq!(at(THUMB - 4, 32), [0, 0, 255, 255]);
    // Kept, not decoded again.
    let again = balls.sync(&e, Instant::now());
    let b = again.iter().find(|p| p.key == key).unwrap();
    assert!(std::sync::Arc::ptr_eq(&pic.rgba, &b.rgba));
}

// ---- Terrains (stage 3) ---------------------------------------------------------

fn add_terrain_kind(e: &mut Editor) -> u64 {
    let id = e.scene.as_mut().unwrap().add(
        ObjectKind::Terrain(TerrainSpec::new("none.png".into(), 256)),
        Default::default(),
        Material::default(),
    );
    e.selected = Some(id);
    e.set_tool(Some(Tool::Terrain));
    id
}

#[test]
fn terrain_pill_rows() {
    let (mut e, _d) = open();
    // No terrain selected: one line.
    e.set_tool(Some(Tool::Terrain));
    assert_eq!(texts(&build(&e, WIN)), ["Select a terrain to sculpt it"]);
    e.selected = Some(sphere(&e));
    assert_eq!(texts(&build(&e, WIN)), ["Select a terrain to sculpt it"]);
    let id = add_terrain_kind(&mut e);
    let s = build(&e, WIN);
    let want = [
        "Brush",
        "Raise",
        "Lower",
        "Smooth",
        "Flatten",
        "Roughen",
        "Brush size",
        "Strength",
        "Style",
        "Hills",
        "Mountains",
        "Ridges",
        "Dunes",
        "Islands",
        "Terraces",
        "Roughness",
        "Seed",
        "Make new",
        "Water erosion",
        "Thermal erosion",
        "Erosion amount",
        "Resolution",
        "128",
        "256",
        "512",
        "1024",
        "Symmetric lattice",
        "Import heightmap…",
        "Look",
        "Flats",
        "Cliffs",
        "Peaks",
        "Cliff slope",
        "Snow line",
    ];
    in_order(&s, &want);
    assert_eq!(texts(&s).len(), want.len(), "{:?}", texts(&s));
    let t = texts(&s);
    assert!(t.contains(&"Brush size  0.15".to_string()), "{t:?}");
    assert!(t.contains(&"Seed  1".to_string()), "{t:?}");
    assert!(t.contains(&"Cliff slope  60°".to_string()), "{t:?}");
    assert!(t.contains(&"Snow line  0.75".to_string()), "{t:?}");
    for b in Brush::ALL {
        assert!(has(&s, Target::Control(Control::TerrainBrush(b))), "{b:?}");
    }
    for st in Style::ALL {
        assert!(
            has(&s, Target::Control(Control::TerrainStyle(st))),
            "{st:?}"
        );
    }
    for r in [128, 256, 512, 1024] {
        assert!(has(&s, Target::Control(Control::TerrainRes(r))), "{r}");
    }
    for c in [
        Control::BrushSize,
        Control::BrushStrength,
        Control::Roughness,
        Control::Seed,
        Control::MakeNew,
        Control::WaterErode,
        Control::ThermalErode,
        Control::ErosionAmount,
        Control::ImportHeightmap,
        Control::Look(MaterialFor::Flats),
        Control::Look(MaterialFor::Cliffs),
        Control::Look(MaterialFor::Peaks),
        Control::CliffSlope,
        Control::SnowLine,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // The chosen brush, style and resolution are lit.
    let lit = s
        .items
        .iter()
        .filter(|i| matches!(i, Item::Pill { alpha, .. } if *alpha == 0.9))
        .count();
    assert_eq!(lit, 3, "Raise, Mountains and 256");
    // Symmetric lattice is one toggle line: unlit and turning it on, then
    // lit and turning it off.
    assert!(has(&s, Target::Control(Control::Lattice(true))));
    assert!(!has(&s, Target::Control(Control::Lattice(false))));
    assert!(!self::lit(&s).contains(&"Symmetric lattice"));
    if let Some(ObjectKind::Terrain(t)) = e.scene.as_mut().unwrap().get_mut(id).map(|o| &mut o.kind)
    {
        t.symmetric = true;
    }
    let on = build(&e, WIN);
    assert!(has(&on, Target::Control(Control::Lattice(false))));
    assert!(!has(&on, Target::Control(Control::Lattice(true))));
    assert!(self::lit(&on).contains(&"Symmetric lattice"));
    // A Look row opens the material pill for that band.
    e.material_open = true;
    e.material_for = MaterialFor::Cliffs;
    let s = build(&e, (1200.0, 800.0));
    in_order(&s, &["Color", "Second color", "Pattern", "Save as preset…"]);
    // It names the band it edits first, as the object pill names its object.
    in_order(&s, &["Cliffs", "Rock", "Color"]);
    e.material_for = MaterialFor::Peaks;
    in_order(&build(&e, (1200.0, 800.0)), &["Peaks", "Snow", "Color"]);
    let _ = id;
}

#[test]
fn terrain_object_pill_has_look_rows_for_edit_material() {
    let (mut e, _d) = open();
    let id = add_terrain_kind(&mut e);
    e.set_tool(Some(Tool::Select));
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Terrain", "Position", "Turn", "Size", "Flats", "Cliffs", "Peaks",
        ],
    );
    assert!(!texts(&s).iter().any(|t| t == "Edit material"));
    assert!(!has(&s, Target::ObjectMenu(id, ObjectAction::EditMaterial)));
    assert!(has(&s, Target::Control(Control::Look(MaterialFor::Cliffs))));
}

#[test]
fn terrain_bead_shows_its_flats() {
    let (mut e, _d) = open();
    let id = add_terrain_kind(&mut e);
    let ObjectKind::Terrain(t) = &e.scene.as_ref().unwrap().get(id).unwrap().kind else {
        unreachable!()
    };
    let key = ball_key(&t.look.flats);
    let s = build(&e, WIN);
    assert!(
        s.items
            .iter()
            .any(|i| matches!(i, Item::Image { key: k, .. } if *k == key))
    );
}

#[test]
fn beads_show_top_level_only() {
    let (mut e, _d) = open();
    let s = e.scene.as_mut().unwrap();
    let g = s.add(ObjectKind::Group, Default::default(), Material::default());
    let kid = s.add(
        ObjectKind::Shape(Shape::Cube),
        Default::default(),
        Material::default(),
    );
    s.get_mut(kid).unwrap().parent = Some(g);
    let b = build(&e, WIN);
    assert!(has(&b, Target::Object(g)));
    assert!(has(&b, Target::Object(sphere(&e))));
    assert!(!has(&b, Target::Object(kid)), "children have no bead");
    assert!(
        b.items
            .iter()
            .any(|i| matches!(i, Item::Icon { name: "group", .. }))
    );
    // A selected child marks its group's bead.
    e.selected = Some(kid);
    let b = build(&e, WIN);
    assert!(
        b.items
            .iter()
            .any(|i| matches!(i, Item::Bead { selected: true, .. }))
    );
}

/// 2000 cubes in 20 groups (plus the new scene's two), for timing.
fn big_grouped() -> (Editor, tempfile::TempDir) {
    let (mut e, d) = open();
    let s = e.scene.as_mut().unwrap();
    for _ in 0..20 {
        let g = s.add(ObjectKind::Group, Default::default(), Material::default());
        for _ in 0..100 {
            let c = s.add(
                ObjectKind::Shape(Shape::Cube),
                Default::default(),
                Material::default(),
            );
            s.get_mut(c).unwrap().parent = Some(g);
        }
    }
    (e, d)
}

#[test]
#[ignore = "timing: cargo test --release -- --ignored --nocapture group_timing"]
fn group_timing() {
    let (e, _d) = big_grouped();
    let s = e.scene.as_ref().unwrap();
    let n = 20;
    let t = Instant::now();
    for _ in 0..n {
        let mut k = 0usize;
        for o in &s.objects {
            k += usize::from(s.shown(o.id));
            k += s.world_matrix(o.id).w_axis.x as usize;
            k += s.top_level(o.id) as usize;
        }
        std::hint::black_box(k);
    }
    println!("per-object queries: {:?} / pass", t.elapsed() / n);
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(s.layout());
    }
    println!("layout table: {:?} / pass", t.elapsed() / n);
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(build(&e, WIN));
    }
    println!("bead build: {:?} / frame", t.elapsed() / n);
}

// ---- Multi-select and the scene tools (stage 4a) --------------------------------

#[test]
fn group_menu_items() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    let g = shape_id(&e, Shape::Ground);
    // Two selected, and the menu is on one of them: Group.
    e.selected = Some(id);
    e.also = vec![g];
    e.menu = Some(Target::Object(id));
    let s = build(&e, WIN);
    in_order(&s, &["Duplicate", "Group", "Replicate…", "Randomize…"]);
    assert!(has(&s, Target::ObjectMenu(id, ObjectAction::Group)));
    assert!(!texts(&s).iter().any(|t| t == "Ungroup"));
    // On something outside the selection: no Group.
    let l = e.scene.as_mut().unwrap().add(
        ObjectKind::Light(crate::scene::Lamp::point([1.0; 3], 5.0, 20.0)),
        Default::default(),
        Material::default(),
    );
    e.menu = Some(Target::Object(l));
    assert_eq!(
        texts(&build(&e, WIN)),
        ["Duplicate", "Rename", "Hide", "Delete"]
    );
    // A group: Ungroup, Replicate… and Randomize…, no material.
    let grp =
        e.scene
            .as_mut()
            .unwrap()
            .add(ObjectKind::Group, Default::default(), Material::default());
    e.selected = None;
    e.also.clear();
    e.menu = Some(Target::Object(grp));
    assert_eq!(
        texts(&build(&e, WIN)),
        [
            "Duplicate",
            "Ungroup",
            "Replicate…",
            "Randomize…",
            "Rename",
            "Hide",
            "Export…",
            "Delete"
        ]
    );
    assert!(has(
        &build(&e, WIN),
        Target::ObjectMenu(grp, ObjectAction::Export)
    ));
}

#[test]
fn group_select_pill_has_no_material() {
    let (mut e, _d) = open();
    let grp =
        e.scene
            .as_mut()
            .unwrap()
            .add(ObjectKind::Group, Default::default(), Material::default());
    e.set_tool(Some(Tool::Select));
    e.selected = Some(grp);
    let s = build(&e, WIN);
    in_order(&s, &["Group", "Position", "Turn", "Size"]);
    assert!(!texts(&s).iter().any(|t| t == "Edit material"));
    assert!(!has(
        &s,
        Target::ObjectMenu(grp, ObjectAction::EditMaterial)
    ));
}

#[test]
fn align_row_with_two_or_more() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.set_tool(Some(Tool::Select));
    e.selected = Some(id);
    let s = build(&e, WIN);
    assert!(!texts(&s).iter().any(|t| t == "Align"));
    e.also = vec![shape_id(&e, Shape::Ground)];
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Sphere", "Position", "Align", "Left", "Center X", "Right", "Bottom", "Center Y",
            "Top", "Back", "Center Z", "Front",
        ],
    );
    use crate::editor::scene_tools::Edge;
    for axis in 0..3 {
        for edge in [Edge::Min, Edge::Center, Edge::Max] {
            assert!(has(&s, Target::Control(Control::AlignTo(axis, edge))));
        }
    }
    // A group and a thing in it are one root: no Align row.
    let grp =
        e.scene
            .as_mut()
            .unwrap()
            .add(ObjectKind::Group, Default::default(), Material::default());
    e.scene.as_mut().unwrap().get_mut(id).unwrap().parent = Some(grp);
    e.selected = Some(grp);
    e.also = vec![id];
    assert!(!texts(&build(&e, WIN)).iter().any(|t| t == "Align"));
    e.scene.as_mut().unwrap().get_mut(id).unwrap().parent = None;
    e.selected = Some(id);
    e.also = vec![shape_id(&e, Shape::Ground)];
    let s = build(&e, WIN);
    // Both beads are marked.
    let marked = s
        .items
        .iter()
        .filter(|i| matches!(i, Item::Bead { selected: true, .. }))
        .count();
    assert_eq!(marked, 2);
}

#[test]
fn replicate_pill_copy() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    e.scene_tool = Some(SceneTool::Replicate);
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Copies",
            "Move",
            "X ",
            "Y ",
            "Z ",
            "Turn",
            "X ",
            "Y ",
            "Z ",
            "Size",
            "X ",
            "Y ",
            "Z ",
            "Make copies",
        ],
    );
    assert!(texts(&s).iter().any(|t| t == "Copies  3"));
    for c in [
        Control::Copies,
        Control::RepMove(0),
        Control::RepMove(2),
        Control::RepTurn(1),
        Control::RepSize(0),
        Control::RepSize(2),
        Control::MakeCopies,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // It replaces the tool's pill.
    assert!(!has(&s, Target::Control(Control::PosX)));
}

#[test]
fn randomize_pill_copy() {
    let (mut e, _d) = open();
    e.selected = Some(sphere(&e));
    e.scene_tool = Some(SceneTool::Randomize);
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Move amount",
            "Turn amount",
            "Size amount",
            "Seed",
            "Scatter",
        ],
    );
    for c in [
        Control::ScatterMove,
        Control::ScatterTurn,
        Control::ScatterSize,
        Control::ScatterSeed,
        Control::Scatter,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
}

#[test]
fn light_pill_rows() {
    use crate::scene::{Gel, Lamp, LampShape};
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let add = |e: &mut Editor, shape| {
        let l = e.scene.as_mut().unwrap().add(
            ObjectKind::Light(Lamp {
                shape,
                ..Lamp::default()
            }),
            Default::default(),
            Material::default(),
        );
        e.selected = Some(l);
        l
    };
    // A point light: no Turn, no Gel.
    add(&mut e, LampShape::Point);
    let s = build(&e, WIN);
    in_order(
        &s,
        &["Position", "Strength", "Range", "Color", "Shadow softness"],
    );
    assert!(!has(&s, Target::Control(Control::TurnX)));
    assert!(!texts(&s).iter().any(|t| t.starts_with("Gel")));
    assert!(!has(&s, Target::Control(Control::LightCone)));
    // A spot: Turn, Cone, Softness, then the Gel chips.
    let spot = add(&mut e, LampShape::SPOT);
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Position",
            "Turn",
            "Strength",
            "Range",
            "Color",
            "Cone  45°",
            "Softness  0.20",
            "Shadow softness",
            "Gel",
            "None",
            "Checker",
            "Marble",
            "Wood",
            "Stone",
            "Noise",
            "Clouds",
            "Rust",
            "Stripes",
            "Rings",
        ],
    );
    assert!(has(&s, Target::Control(Control::TurnX)));
    assert!(!has(&s, Target::Control(Control::SizeX)));
    assert!(!has(&s, Target::Control(Control::LightWidth)));
    // No gel: no Gel scale. Picking one shows it.
    assert!(!texts(&s).iter().any(|t| t.starts_with("Gel scale")));
    let click = |e: &mut Editor, t| {
        let at = (0.0, 0.0);
        let button = Button::Primary;
        e.on(
            Input::Down {
                at,
                button,
                mods: Mods::default(),
            },
            Some(t),
        );
        e.on(Input::Up { at, button }, None);
    };
    click(&mut e, Target::Control(Control::Gel(Pattern::Stripes)));
    let l = |e: &Editor| match &e.scene.as_ref().unwrap().get(spot).unwrap().kind {
        ObjectKind::Light(l) => l.clone(),
        _ => unreachable!(),
    };
    assert!(matches!(
        l(&e).gel,
        Some(Gel {
            pattern: Pattern::Stripes,
            ..
        })
    ));
    let s = build(&e, WIN);
    assert!(texts(&s).iter().any(|t| t.starts_with("Gel scale")));
    click(&mut e, Target::Control(Control::Gel(Pattern::None)));
    assert_eq!(l(&e).gel, None);
    // Numbers write into the lamp, held to their ranges.
    e.set_number(Control::LightCone, 400.0);
    e.set_number(Control::LightSoftness, 0.5);
    assert_eq!(
        l(&e).shape,
        LampShape::Spot {
            cone: 170.0,
            softness: 0.5
        }
    );
    // A square light has the same rows.
    add(&mut e, LampShape::SQUARE);
    in_order(&build(&e, WIN), &["Turn", "Cone", "Softness", "Gel"]);
    // An area light: Width and Height in place of Cone and Softness.
    let area = add(&mut e, LampShape::AREA);
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Turn", "Strength", "Range", "Color", "Width", "Height", "Gel",
        ],
    );
    assert!(!has(&s, Target::Control(Control::LightCone)));
    // Always soft (R55): no Shadow softness row, and nothing to set.
    assert!(!texts(&s).iter().any(|t| t.starts_with("Shadow softness")));
    assert!(!has(&s, Target::Control(Control::ShadowSoftness)));
    e.set_number(Control::LightWidth, 0.01);
    e.set_number(Control::LightHeight, 3.0);
    e.set_number(Control::ShadowSoftness, 0.25);
    let ObjectKind::Light(a) = &e.scene.as_ref().unwrap().get(area).unwrap().kind else {
        unreachable!()
    };
    assert_eq!(
        a.shape,
        LampShape::Area {
            width: 0.05,
            height: 3.0
        }
    );
    assert_eq!(a.shadow_softness, 0.0);
}

#[test]
fn effects_pill_copy() {
    let (mut e, _d) = open();
    e.effects_open = true;
    let s = build(&e, WIN);
    // All off: the four switches, no numbers.
    assert_eq!(
        texts(&s),
        [
            "Soft shadows",
            "Blurred reflections",
            "Depth blur",
            "Sky light"
        ]
    );
    for c in [
        Control::SoftShadows,
        Control::BlurredReflections,
        Control::DepthBlur,
        Control::SkyLight,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // Each on shows its numbers under it.
    let f = &mut e.scene.as_mut().unwrap().effects;
    (f.soft_shadows, f.depth_blur, f.sky_light) = (true, true, true);
    let s = build(&e, WIN);
    assert_eq!(
        texts(&s),
        [
            "Soft shadows",
            "Sun size  1.0°",
            "Blurred reflections",
            "Depth blur",
            "Blur  0.20",
            "Focus distance  6.0",
            "Sky light",
            "Sky light amount  0.50",
        ]
    );
    for c in [
        Control::SunSize,
        Control::Aperture,
        Control::Focus,
        Control::SkyLightAmount,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // Only the ones that are on.
    e.scene.as_mut().unwrap().effects.depth_blur = false;
    let s = build(&e, WIN);
    assert!(!has(&s, Target::Control(Control::Aperture)));
    assert!(!has(&s, Target::Control(Control::Focus)));
    assert!(has(&s, Target::Control(Control::SunSize)));
}

/// Click control `c`.
fn press(e: &mut Editor, c: Control) {
    let t = Some(Target::Control(c));
    e.on(
        Input::Down {
            at: (0.0, 0.0),
            button: Button::Primary,
            mods: Mods::default(),
        },
        t,
    );
    e.on(
        Input::Up {
            at: (0.0, 0.0),
            button: Button::Primary,
        },
        None,
    );
}

/// The lit rows' text in `s`.
fn lit(s: &Scene<Target>) -> Vec<&str> {
    s.items
        .iter()
        .zip(s.items.iter().skip(1))
        .filter_map(|(a, b)| match (a, b) {
            (Item::Pill { alpha, .. }, Item::Label { text, .. }) if *alpha == 0.9 => {
                Some(text.as_str())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn layers_pill_copy_and_inside_oval() {
    use crate::scene::Drive;
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    // The material pill: Picture… and Layers… (n) share the row after
    // Reflection blur (R65).
    let s = build(&e, WIN);
    in_order(
        &s,
        &["Reflection blur", "Picture…", "Layers… (0)", "See-through"],
    );
    assert!(has(&s, Target::Control(Control::Sub(MaterialSub::Layers))));
    assert!(has(&s, Target::Control(Control::Sub(MaterialSub::Picture))));
    // No layers yet.
    e.material_sub = Some(MaterialSub::Layers);
    let s = build(&e, WIN);
    assert_eq!(texts(&s), ["No layers yet", "Add layer"]);
    assert!(has(&s, Target::Control(Control::LayerAdd)));
    // One layer: its rows, then Add layer.
    press(&mut e, Control::LayerAdd);
    let s = build(&e, WIN);
    assert_eq!(
        texts(&s),
        [
            "Layer 1",
            "Remove",
            "Pattern",
            "Checker",
            "Marble",
            "Wood",
            "Stone",
            "Noise",
            "Clouds",
            "Rust",
            "Stripes",
            "Rings",
            "Changes",
            "Color",
            "Gloss",
            "Mirror",
            "See-through",
            "Bump",
            "Amount  1.00",
            "Layer scale  1.00",
            "Color",
            "Add layer",
        ]
    );
    assert_eq!(lit(&s), ["Noise", "Color"]);
    let mut want = vec![
        Control::LayerRemove(0),
        Control::LayerAmount(0),
        Control::LayerScale(0),
        Control::Colour(ColourFor::Layer(0)),
        Control::LayerAdd,
    ];
    want.extend(
        super::pills::PATTERNS[1..]
            .iter()
            .map(|(p, _)| Control::LayerPattern(0, *p)),
    );
    want.extend(
        [
            Drive::Colour,
            Drive::Gloss,
            Drive::Mirror,
            Drive::Clear,
            Drive::Bump,
        ]
        .map(|d| Control::LayerDrive(0, d)),
    );
    for c in want {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    assert!(!has(
        &s,
        Target::Control(Control::LayerPattern(0, Pattern::None))
    ));
    // The Color chip shows only while the layer changes the color.
    press(&mut e, Control::LayerDrive(0, Drive::Gloss));
    let s = build(&e, WIN);
    assert!(!has(
        &s,
        Target::Control(Control::Colour(ColourFor::Layer(0)))
    ));
    assert_eq!(texts(&s).iter().filter(|t| *t == "Color").count(), 1);
    assert_eq!(lit(&s), ["Noise", "Gloss"]);
    press(&mut e, Control::LayerDrive(0, Drive::Colour));
    // Four: no Add layer.
    for _ in 0..3 {
        press(&mut e, Control::LayerAdd);
    }
    let s = build(&e, WIN);
    assert!(!texts(&s).iter().any(|t| t == "Add layer"));
    assert!(!has(&s, Target::Control(Control::LayerAdd)));
    in_order(&s, &["Layer 1", "Layer 2", "Layer 3", "Layer 4"]);
    for i in 0..4 {
        for c in [
            Control::LayerRemove(i),
            Control::LayerAmount(i),
            Control::LayerScale(i),
            Control::Colour(ColourFor::Layer(i)),
        ] {
            assert!(has(&s, Target::Control(c)), "{c:?}");
        }
    }
    // Four layers (each with its Color chip), with the last one's wheel
    // open, inside the drop at every size; a terrain band's too.
    let ter = e.scene.as_mut().unwrap().add(
        ObjectKind::Terrain(TerrainSpec::new("none.png".into(), 256)),
        Default::default(),
        Material::default(),
    );
    let four = e.edited_material().unwrap().layers.clone();
    e.scene.as_mut().unwrap().get_mut(ter).unwrap().kind =
        match e.scene.as_ref().unwrap().get(ter).unwrap().kind.clone() {
            ObjectKind::Terrain(mut t) => {
                t.look.peaks.layers = four;
                ObjectKind::Terrain(t)
            }
            k => k,
        };
    for win in [(800.0, 600.0), (960.0, 680.0), (1200.0, 800.0)] {
        e.on(Input::Resize(win), None);
        for (sel, tool, band) in [
            (id, Tool::Select, MaterialFor::Object),
            (ter, Tool::Terrain, MaterialFor::Peaks),
        ] {
            e.selected = Some(sel);
            e.set_tool(Some(tool));
            e.material_open = true;
            e.material_for = band;
            let s = build(&e, win);
            assert!(texts(&s).iter().any(|t| t == "Layers… (4)"));
            pills_inside(&s, win, "material");
            e.material_sub = Some(MaterialSub::Layers);
            let s = build(&e, win);
            assert!(texts(&s).iter().any(|t| t == "Layer 4"), "{win:?}");
            pills_inside(&s, win, "layers");
            e.picker = Some(ColourFor::Layer(3));
            let s = build(&e, win);
            assert!(
                s.targets
                    .iter()
                    .any(|(_, t)| matches!(t, Target::Wheel(ColourFor::Layer(3), ..))),
                "{win:?}"
            );
            pills_inside(&s, win, "layers + wheel");
            e.picker = None;
        }
    }
}

#[test]
fn volume_pill_copy_and_inside_oval() {
    let (mut e, _d) = open();
    let id = sphere(&e);
    e.selected = Some(id);
    e.set_tool(Some(Tool::Select));
    e.material_open = true;
    // Volume… is the third cell of the row after Reflection blur.
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Reflection blur",
            "Picture…",
            "Layers… (0)",
            "Volume…",
            "See-through",
        ],
    );
    // The cells share the row, Layers… (n) the widest (its count).
    let cell = |sub| {
        s.targets
            .iter()
            .find_map(|(a, t)| match (a, t) {
                (Area::Rect { x, w, .. }, Target::Control(Control::Sub(s))) if *s == sub => {
                    Some((*x, *w))
                }
                _ => None,
            })
            .unwrap()
    };
    let (p, l, v) = (
        cell(MaterialSub::Picture),
        cell(MaterialSub::Layers),
        cell(MaterialSub::Volume),
    );
    assert!(l.1 > p.1 && l.1 > v.1 && l.1 >= 76.0, "{p:?} {l:?} {v:?}");
    assert!((p.0 + p.1 - l.0).abs() < 1e-3 && (l.0 + l.1 - v.0).abs() < 1e-3);
    // Off: only the toggle.
    e.material_sub = Some(MaterialSub::Volume);
    let s = build(&e, WIN);
    assert_eq!(texts(&s), ["Volume"]);
    assert!(lit(&s).is_empty());
    assert!(has(&s, Target::Control(Control::Volume)));
    // On: Density, Volume color and Patchiness.
    press(&mut e, Control::Volume);
    let s = build(&e, WIN);
    assert_eq!(
        texts(&s),
        [
            "Volume",
            "Density  1.00",
            "Volume color",
            "Patchiness  0.50"
        ]
    );
    assert_eq!(lit(&s), ["Volume"]);
    for c in [
        Control::Volume,
        Control::VolumeDensity,
        Control::Patchiness,
        Control::Colour(ColourFor::Volume),
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    // On, with its wheel open, inside the drop at every size; a terrain
    // band's too.
    let ter = e.scene.as_mut().unwrap().add(
        ObjectKind::Terrain(TerrainSpec::new("none.png".into(), 256)),
        Default::default(),
        Material::default(),
    );
    let vol = e.edited_material().unwrap().volume.clone();
    if let ObjectKind::Terrain(t) = &mut e.scene.as_mut().unwrap().get_mut(ter).unwrap().kind {
        t.look.flats.volume = vol;
    }
    for win in [(800.0, 600.0), (960.0, 680.0), (1200.0, 800.0)] {
        e.on(Input::Resize(win), None);
        for (sel, tool, band) in [
            (id, Tool::Select, MaterialFor::Object),
            (ter, Tool::Terrain, MaterialFor::Flats),
        ] {
            e.selected = Some(sel);
            e.set_tool(Some(tool));
            e.material_open = true;
            e.material_for = band;
            e.material_sub = None;
            pills_inside(&build(&e, win), win, "material");
            e.material_sub = Some(MaterialSub::Volume);
            let s = build(&e, win);
            assert!(texts(&s).iter().any(|t| t == "Volume color"), "{win:?}");
            pills_inside(&s, win, "volume");
            e.picker = Some(ColourFor::Volume);
            let s = build(&e, win);
            assert!(
                s.targets
                    .iter()
                    .any(|(_, t)| matches!(t, Target::Wheel(ColourFor::Volume, ..))),
                "{win:?}"
            );
            pills_inside(&s, win, "volume + wheel");
            e.picker = None;
        }
    }
}

/// Volume… shows only for what can hold a volume: a closed shape, or a
/// terrain's Flats (R67); the other two cells then share the row.
#[test]
fn volume_cell_only_for_closed_shapes() {
    let (mut e, _d) = open();
    let mut ids = Vec::new();
    for kind in [
        ObjectKind::Shape(Shape::Disc),
        ObjectKind::Shape(Shape::Ground),
        ObjectKind::Shape(Shape::Water),
    ] {
        ids.push(
            e.scene
                .as_mut()
                .unwrap()
                .add(kind, Default::default(), Material::default()),
        );
    }
    let ter = e.scene.as_mut().unwrap().add(
        ObjectKind::Terrain(TerrainSpec::new("none.png".into(), 256)),
        Default::default(),
        Material::default(),
    );
    let show = |e: &mut Editor, id, tool, band| {
        e.selected = Some(id);
        e.set_tool(Some(tool));
        e.material_open = true;
        e.material_sub = None;
        e.material_for = band;
        let s = build(e, WIN);
        let cells: Vec<f32> = s
            .targets
            .iter()
            .filter_map(|(a, t)| match (a, t) {
                (Area::Rect { w, .. }, Target::Control(Control::Sub(_))) => Some(*w),
                _ => None,
            })
            .collect();
        let shown = texts(&s).iter().any(|t| t == "Volume…");
        assert_eq!(
            shown,
            has(&s, Target::Control(Control::Sub(MaterialSub::Volume)))
        );
        (shown, cells)
    };
    for id in ids {
        let (shown, cells) = show(&mut e, id, Tool::Select, MaterialFor::Object);
        assert!(!shown, "{id}");
        // Picture… and Layers… (n) fill the row between them.
        assert_eq!(cells.len(), 2);
        assert!(
            (cells.iter().sum::<f32>() - 200.0).abs() < 1e-3,
            "{cells:?}"
        );
        assert!(cells[1] > cells[0]);
    }
    for band in [MaterialFor::Cliffs, MaterialFor::Peaks] {
        assert!(!show(&mut e, ter, Tool::Terrain, band).0, "{band:?}");
    }
    let (shown, cells) = show(&mut e, ter, Tool::Terrain, MaterialFor::Flats);
    assert!(shown && cells.len() == 3);
    let id = sphere(&e);
    assert!(show(&mut e, id, Tool::Select, MaterialFor::Object).0);
}

/// Picture… shows only where a picture can show: not on a Picture object
/// (its own picture) nor on what has no surface, a volume-filled shape or
/// a cloud plane, where Layers… goes too (M2). What's left shares the row.
#[test]
fn picture_and_layers_cells_only_with_a_surface() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let smoke = Material {
        volume: Some(crate::scene::Volume {
            density: 1.0,
            colour: [0.5; 3],
            patchiness: 0.5,
        }),
        ..Material::default()
    };
    let mut add = |kind, m: Material| e.scene.as_mut().unwrap().add(kind, Default::default(), m);
    let pic = add(
        ObjectKind::Picture(PictureSpec {
            asset: "0000000000000000-1.png".into(),
            aspect: 1.0,
        }),
        Material::default(),
    );
    let ball = add(ObjectKind::Shape(Shape::Sphere), smoke.clone());
    let clouds = add(ObjectKind::Shape(Shape::CloudPlane), smoke);
    let bare_clouds = add(ObjectKind::Shape(Shape::CloudPlane), Material::default());
    let plain = add(ObjectKind::Shape(Shape::Sphere), Material::default());
    let cells = |e: &mut Editor, id| {
        e.selected = Some(id);
        e.material_open = true;
        e.material_sub = None;
        let s = build(e, WIN);
        s.targets
            .iter()
            .filter_map(|(a, t)| match (a, t) {
                (Area::Rect { w, .. }, Target::Control(Control::Sub(sub))) => Some((*sub, *w)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let subs = |c: &[(MaterialSub, f32)]| c.iter().map(|c| c.0).collect::<Vec<_>>();
    let full = |c: &[(MaterialSub, f32)]| (c.iter().map(|c| c.1).sum::<f32>() - 200.0).abs() < 1e-3;
    let c = cells(&mut e, pic);
    assert_eq!(subs(&c), [MaterialSub::Layers]);
    assert!(full(&c), "{c:?}");
    for id in [ball, clouds, bare_clouds] {
        let c = cells(&mut e, id);
        assert_eq!(subs(&c), [MaterialSub::Volume], "{id}");
        assert!(full(&c), "{c:?}");
    }
    let c = cells(&mut e, plain);
    assert_eq!(
        subs(&c),
        [
            MaterialSub::Picture,
            MaterialSub::Layers,
            MaterialSub::Volume
        ]
    );
    // A Picture or Layers pill left open where it's hidden shows the
    // material pill.
    for sub in [MaterialSub::Picture, MaterialSub::Layers] {
        e.selected = Some(ball);
        e.material_sub = Some(sub);
        let s = build(&e, WIN);
        assert!(texts(&s).iter().any(|t| t == "Volume…"), "{sub:?}");
    }
}

#[test]
fn slab_and_clouds_pill_has_thickness_only() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    for shape in [Shape::Slab, Shape::CloudPlane] {
        let id = e.scene.as_mut().unwrap().add(
            ObjectKind::Shape(shape),
            Default::default(),
            crate::scene::presets::preset("Water").unwrap(),
        );
        e.selected = Some(id);
        let s = build(&e, WIN);
        in_order(&s, &["Position", "Thickness", "Edit material"]);
        assert!(has(&s, Target::Control(Control::SizeY)));
        for c in [
            Control::TurnX,
            Control::SizeX,
            Control::SizeZ,
            Control::TorusMinor,
        ] {
            assert!(!has(&s, Target::Control(c)), "{shape:?} {c:?}");
        }
        // Ground keeps none.
        let g = shape_id(&e, Shape::Ground);
        e.selected = Some(g);
        let s = build(&e, WIN);
        assert!(!has(&s, Target::Control(Control::SizeY)));
        assert!(!texts(&s).iter().any(|t| t.starts_with("Thickness")));
    }
}

#[test]
fn flat_members_hide_combine_row() {
    use crate::scene::{Combine, Transform};
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let chips = [
        (Combine::Normal, "Normal"),
        (Combine::Cuts, "Cuts"),
        (Combine::Joins, "Joins"),
        (Combine::KeepsOverlap, "Keeps overlap"),
    ];
    let shows = |e: &Editor, id: u64| {
        let mut e2 = Editor::new(Store::new(std::env::temp_dir()));
        e2.on(Input::Resize(WIN), None);
        e2.scene = e.scene.clone();
        e2.set_tool(Some(Tool::Select));
        e2.selected = Some(id);
        let s = build(&e2, WIN);
        let n = chips
            .iter()
            .filter(|(c, _)| has(&s, Target::Control(Control::Combine(*c))))
            .count();
        assert!(n == 0 || n == 4, "{n} chips");
        n == 4
    };
    let ball = sphere(&e);
    // At the top: no row.
    assert!(!shows(&e, ball));
    let sc = e.scene.as_mut().unwrap();
    let mut add = |kind: ObjectKind| sc.add(kind, Transform::default(), Material::default());
    let disc = add(ObjectKind::Shape(Shape::Disc));
    let square = add(ObjectKind::Shape(Shape::Square));
    let slab = add(ObjectKind::Shape(Shape::Slab));
    let water = add(ObjectKind::Shape(Shape::Water));
    let clouds = add(ObjectKind::Shape(Shape::CloudPlane));
    let pic = add(ObjectKind::Picture(PictureSpec {
        asset: "p.png".into(),
        aspect: 1.0,
    }));
    let cube = add(ObjectKind::Shape(Shape::Cube));
    let text = add(ObjectKind::Text(TextSpec::default()));
    let light = add(ObjectKind::Light(crate::scene::Lamp::default()));
    let plain = add(ObjectKind::Group);
    let inner = add(ObjectKind::Shape(Shape::Sphere));
    let g = add(ObjectKind::Group);
    for k in [
        ball, disc, square, slab, water, clouds, pic, cube, text, light, plain,
    ] {
        sc.get_mut(k).unwrap().parent = Some(g);
    }
    sc.get_mut(inner).unwrap().parent = Some(plain);
    // In a group: closed bodies show it, in this order, Normal lit.
    // A slab too: closed top and bottom (R82).
    for k in [ball, cube, text, slab] {
        assert!(shows(&e, k), "{k}");
    }
    e.selected = Some(ball);
    let s = build(&e, WIN);
    in_order(&s, &["Combine", "Normal", "Cuts", "Joins", "Keeps overlap"]);
    assert!(lit(&s).contains(&"Normal"));
    assert!(!lit(&s).contains(&"Cuts"));
    // Flat and endless things, pictures and lights don't.
    for k in [disc, square, water, clouds, pic, light] {
        assert!(!shows(&e, k), "{k}");
    }
    // A sub-group only once it has booleans of its own.
    assert!(!shows(&e, plain));
    e.scene.as_mut().unwrap().get_mut(inner).unwrap().combine = Combine::Joins;
    assert!(shows(&e, plain));
    // A flat member marked anyway (an old file) is drawn as Normal: the
    // group isn't a solid for it.
    let sc = e.scene.as_mut().unwrap();
    sc.get_mut(disc).unwrap().combine = Combine::Cuts;
    let plan = crate::trace::csg::Plan::new(sc);
    let i = sc.objects.iter().position(|o| o.id == disc).unwrap();
    assert_eq!(plan.role[i], Combine::Normal);
}

/// A blob's pill: Strength before its material; in a group, Combine too.
#[test]
fn blob_pill_has_strength() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let b = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Blob { strength: 1.0 }),
        Default::default(),
        crate::scene::presets::preset("Plastic").unwrap(),
    );
    e.selected = Some(b);
    let s = build(&e, WIN);
    in_order(
        &s,
        &["Position", "Turn", "Size", "Strength", "Edit material"],
    );
    assert!(has(&s, Target::Control(Control::BlobStrength)));
    assert!(!has(
        &s,
        Target::Control(Control::Combine(crate::scene::Combine::Cuts))
    ));
    let g = e.scene.as_mut().unwrap().add(
        ObjectKind::Group,
        Default::default(),
        crate::scene::presets::preset("Plastic").unwrap(),
    );
    e.scene.as_mut().unwrap().get_mut(b).unwrap().parent = Some(g);
    let s = build(&e, WIN);
    in_order(&s, &["Combine", "Strength", "Edit material"]);
    assert!(has(
        &s,
        Target::Control(Control::Combine(crate::scene::Combine::Cuts))
    ));
    // A sphere has no Strength.
    e.selected = Some(sphere(&e));
    assert!(!has(
        &build(&e, WIN),
        Target::Control(Control::BlobStrength)
    ));
}

/// A rock's pill: Seed, Roughness, Sharpness and New rock before its
/// material; in a group, Combine too.
#[test]
fn rock_pill_copy() {
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    let r = e.scene.as_mut().unwrap().add(
        ObjectKind::Rock(Default::default()),
        Default::default(),
        crate::scene::presets::preset("Rock").unwrap(),
    );
    e.selected = Some(r);
    let s = build(&e, WIN);
    in_order(
        &s,
        &[
            "Position",
            "Turn",
            "Size",
            "Seed",
            "Roughness",
            "Sharpness",
            "New rock",
            "Edit material",
        ],
    );
    for c in [
        Control::RockSeed,
        Control::RockRoughness,
        Control::RockSharpness,
        Control::NewRock,
    ] {
        assert!(has(&s, Target::Control(c)), "{c:?}");
    }
    let g = e.scene.as_mut().unwrap().add(
        ObjectKind::Group,
        Default::default(),
        crate::scene::presets::preset("Plastic").unwrap(),
    );
    e.scene.as_mut().unwrap().get_mut(r).unwrap().parent = Some(g);
    let s = build(&e, WIN);
    in_order(&s, &["Combine", "Seed", "New rock", "Edit material"]);
    // A sphere has none of it.
    e.selected = Some(sphere(&e));
    assert!(!has(&build(&e, WIN), Target::Control(Control::RockSeed)));
}

/// A tree's pill: Kind chips, its numbers, Bark and Leaves swatches (each
/// opening the material pill for that part, named) and New tree; inside
/// the oval at every window size, with either part's material pill open.
#[test]
fn tree_pill_copy_and_inside_oval() {
    use crate::scene::{TreeKind, TreeSpec};
    for win in [(800.0f32, 600.0f32), (960.0, 680.0), (1200.0, 800.0), WIN] {
        let (mut e, _d) = open();
        e.on(Input::Resize(win), None);
        e.set_tool(Some(Tool::Select));
        let t = e.scene.as_mut().unwrap().add(
            ObjectKind::Tree(TreeSpec::default()),
            Default::default(),
            crate::scene::presets::preset("Wood").unwrap(),
        );
        e.selected = Some(t);
        let g = e.scene.as_mut().unwrap().add(
            ObjectKind::Group,
            Default::default(),
            crate::scene::presets::preset("Plastic").unwrap(),
        );
        let s = build(&e, win);
        in_order(
            &s,
            &[
                "Position",
                "Turn",
                "Size",
                "Kind",
                "Leafy",
                "Conifer",
                "Palm",
                "Seed",
                "Height",
                "Trunk",
                "Branches",
                "Leaf size",
                "Leaf density",
                "Bark",
                "Leaves",
                "New tree",
            ],
        );
        assert!(!texts(&s).iter().any(|t| t == "Edit material"));
        for c in [
            Control::TreeKind(TreeKind::Leafy),
            Control::TreeKind(TreeKind::Conifer),
            Control::TreeKind(TreeKind::Palm),
            Control::TreeSeed,
            Control::TreeHeight,
            Control::TreeTrunk,
            Control::TreeBranches,
            Control::TreeLeafSize,
            Control::TreeLeafDensity,
            Control::Look(MaterialFor::Bark),
            Control::Look(MaterialFor::Leaves),
            Control::NewTree,
        ] {
            assert!(has(&s, Target::Control(c)), "{c:?}");
        }
        let inside = |e: &Editor, what: &str| {
            for i in &build(e, win).items {
                if let Item::Pill { x, y, w, h, .. } = *i {
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let p = (x + sx * w / 2.0, y + sy * h / 2.0);
                        assert!(inside_oval(p, win), "{what}: pill {x},{y} {w}x{h} {win:?}");
                    }
                }
            }
        };
        inside(&e, "tree pill");
        // In a group: Combine too, and the pill still fits.
        e.scene.as_mut().unwrap().get_mut(t).unwrap().parent = Some(g);
        let s = build(&e, win);
        in_order(
            &s,
            &["Combine", "Kind", "Leaf density", "Leaves", "New tree"],
        );
        inside(&e, "tree pill in a group");
        // Each swatch opens the material pill for its part, named.
        for (part, name) in [(MaterialFor::Bark, "Bark"), (MaterialFor::Leaves, "Leaves")] {
            press(&mut e, Control::Look(part));
            assert!(e.material_open && e.material_for == part);
            let s = build(&e, win);
            assert!(texts(&s).iter().any(|t| t == name), "{name} named");
            inside(&e, name);
            e.material_open = false;
        }
        // Leaves have no Volume… (a volume fills the whole tree, from its bark).
        press(&mut e, Control::Look(MaterialFor::Leaves));
        assert!(!e.volume_editable() && e.layers_editable() && e.picture_editable());
        press(&mut e, Control::Look(MaterialFor::Bark));
        assert!(e.volume_editable());
    }
    // A sphere has none of it.
    let (mut e, _d) = open();
    e.set_tool(Some(Tool::Select));
    e.selected = Some(sphere(&e));
    assert!(!has(&build(&e, WIN), Target::Control(Control::TreeSeed)));
}

/// Dragging an object bead: a ghost of it follows the pointer, and the
/// bead it would drop onto is drawn dark; nothing of the kind otherwise.
#[test]
fn bead_drag_ghost_and_drop_ring() {
    let (mut e, _d) = open();
    let a = sphere(&e);
    let b = e.scene.as_mut().unwrap().add(
        ObjectKind::Shape(Shape::Cube),
        Default::default(),
        Material::default(),
    );
    let bead_at = |s: &Scene<Target>, id: u64| {
        s.targets
            .iter()
            .find_map(|(area, t)| match (area, t) {
                (Area::Circle { x, y, .. }, Target::Object(o)) if *o == id => Some((*x, *y)),
                _ => None,
            })
            .unwrap()
    };
    let beads = |s: &Scene<Target>| {
        s.items
            .iter()
            .filter_map(|i| match i {
                Item::Bead {
                    x,
                    y,
                    selected,
                    alpha,
                    ..
                } => Some(((*x, *y), *selected, *alpha)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let s = build(&e, WIN);
    let (pa, pb) = (bead_at(&s, a), bead_at(&s, b));
    let n = beads(&s).len();
    e.on(
        Input::Down {
            at: pa,
            button: Button::Primary,
            mods: Mods::default(),
        },
        Some(Target::Object(a)),
    );
    // Held without moving: no ghost.
    assert_eq!(beads(&build(&e, WIN)).len(), n);
    // Midway, over nothing: a ghost under the pointer, B not dark.
    let mid = ((pa.0 + pb.0) / 2.0 - 40.0, (pa.1 + pb.1) / 2.0);
    e.on(Input::Move { at: mid }, None);
    let s = build(&e, WIN);
    let got = beads(&s);
    assert_eq!(got.len(), n + 1);
    let ghost = got.iter().find(|(p, ..)| *p == mid).expect("a ghost");
    assert!(ghost.2 < 1.0, "the ghost is faint");
    assert!(got.iter().any(|(p, sel, _)| *p == pb && !sel));
    // Over B: B's ring is dark, and B doesn't fade under the pointer.
    e.on(Input::Move { at: pb }, Some(Target::Object(b)));
    let s = build(&e, WIN);
    let (_, sel, alpha) = *beads(&s).iter().find(|(p, ..)| *p == pb).unwrap();
    assert!(sel && alpha == 1.0, "{sel} {alpha}");
    // Let go on B: grouped, so the two beads are one.
    e.on(
        Input::Up {
            at: pb,
            button: Button::Primary,
        },
        Some(Target::Object(b)),
    );
    assert_eq!(beads(&build(&e, WIN)).len(), n - 1, "grouped: one bead");
}

/// The owner's "terrain editor doesn't work": a press with the Terrain
/// tool only dabbed once (a centimetre) and the brush then stepped only
/// when the pointer moved, so a press held still did nothing. Held, it now
/// keeps sculpting each frame (`hold_stroke`, which the app calls per
/// frame), through the real flow: add a terrain, T, press on it, hold.
#[test]
fn terrain_brush_held_still_keeps_sculpting() {
    crate::io::assets::test_dir();
    let (mut e, _d) = open();
    let win = (960.0, 680.0);
    e.on(Input::Resize(win), None);
    let add = Some(Target::Add(AddItem::Terrain));
    e.on(
        Input::Down {
            at: (0.0, 0.0),
            button: Button::Primary,
            mods: Mods::default(),
        },
        add,
    );
    e.on(
        Input::Up {
            at: (0.0, 0.0),
            button: Button::Primary,
        },
        add,
    );
    let (id, _) = e.selected_terrain().expect("the new terrain is selected");
    e.on(
        Input::Key {
            key: Key::Char('t'),
            mods: Mods::default(),
            down: true,
        },
        None,
    );
    assert_eq!(e.tool, Some(Tool::Terrain));
    assert!(!e.hold_stroke(), "no stroke yet");
    let heights = |e: &Editor| match &e.scene.as_ref().unwrap().get(id).unwrap().kind {
        ObjectKind::Terrain(t) => crate::terrain::load(&t.heights).unwrap(),
        _ => unreachable!(),
    };
    let before = heights(&e);
    // The terrain's middle, on screen and clear of every pill.
    let m = e.scene.as_ref().unwrap().world_matrix(id);
    let top = before.sample(0.0, 0.0);
    let at = e
        .view
        .to_screen(m.transform_point3(glam::Vec3::new(0.0, top, 0.0)), win)
        .expect("the terrain is in view");
    let on = hit(&build(&e, win), at.0, at.1);
    assert_eq!(on, None, "a pill covers the terrain");
    e.on(Input::Move { at }, on);
    e.on(
        Input::Down {
            at,
            button: Button::Primary,
            mods: Mods::default(),
        },
        on,
    );
    assert_eq!(e.live_terrain().map(|l| l.0), Some(id), "no stroke");
    // Held still for a few frames: no pointer motion at all.
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(30));
        assert!(e.hold_stroke());
    }
    e.on(
        Input::Up {
            at,
            button: Button::Primary,
        },
        on,
    );
    assert!(e.live_terrain().is_none());
    assert!(!e.hold_stroke());
    let after = heights(&e);
    let rise = before
        .h
        .iter()
        .zip(&after.h)
        .map(|(a, b)| b - a)
        .fold(0.0f32, f32::max);
    // The press's own dab alone is about 0.004; 120 ms held at strength
    // 0.5 is about 0.03 more.
    assert!(rise > 0.02, "held still, the brush did nothing: {rise}");
}
